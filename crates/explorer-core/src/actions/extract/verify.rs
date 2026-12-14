//! The worker has exited. Inspect the private tree through the original directory
//! descriptor, without opening any payload for I/O or trusting d_type.
use super::*;
use rustix::fs::Dir;
use std::{ffi::OsString, fs::Metadata, os::unix::fs::MetadataExt};

pub(in crate::actions) struct Single {
    pub name: OsString,
    pub metadata: Metadata,
}

fn invalid() -> io::Error {
    io::Error::other("Salida de extracción no válida o modificada. No se publicó el contenido.")
}

pub(in crate::actions) fn unchanged(a: &Metadata, b: &Metadata) -> bool {
    a.dev() == b.dev()
        && a.ino() == b.ino()
        && a.mode() == b.mode()
        && a.nlink() == b.nlink()
        && a.len() == b.len()
        && (a.ctime(), a.ctime_nsec()) == (b.ctime(), b.ctime_nsec())
        && (a.mtime(), a.mtime_nsec()) == (b.mtime(), b.mtime_nsec())
}

// Counts charged by the worker are upper bounds, never authority to expand
// the batch budget. An implicit parent uses a node but not an archive header.
pub(super) struct Charge {
    pub nodes: usize,
    pub entries: usize,
    pub bytes: u64,
}

impl Charge {
    fn walk(
        &mut self,
        dir: &File,
        before: &Metadata,
        depth: usize,
        budget: &Budget,
        single: &mut Option<Single>,
    ) -> io::Result<()> {
        let mut count = 0;
        for item in Dir::read_from(dir)? {
            budget.check()?;
            let item = item?;
            let name = item.file_name();
            if matches!(name.to_bytes(), b"." | b"..") {
                continue;
            }
            if depth >= 64 {
                return Err(invalid());
            }
            self.nodes = self.nodes.checked_sub(1).ok_or_else(invalid)?;
            count += 1;
            let child = File::from(openat(
                dir,
                name,
                OFlags::PATH | OFlags::CLOEXEC | OFlags::NOFOLLOW,
                Mode::empty(),
            )?);
            let meta = child.metadata()?;
            if meta.dev() != before.dev() || meta.mode() & (0o7022 | budget.mask) != 0 {
                return Err(invalid());
            }
            if meta.is_dir() {
                let nested = File::from(openat(
                    &child,
                    ".",
                    OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::RDONLY | OFlags::CLOEXEC,
                    Mode::empty(),
                )?);
                self.walk(&nested, &meta, depth + 1, budget, single)?;
            } else if meta.is_file() && meta.nlink() == 1 {
                self.bytes = self.bytes.checked_sub(meta.len()).ok_or_else(invalid)?;
                self.entries = self.entries.checked_sub(1).ok_or_else(invalid)?;
            } else {
                return Err(invalid());
            }
            if depth == 0 {
                *single = (count == 1).then(|| Single {
                    name: OsStr::from_bytes(name.to_bytes()).to_owned(),
                    metadata: meta,
                });
            }
        }
        if count == 0 {
            if depth == 0 {
                return Err(io::Error::other("El archivo está vacío"));
            }
            self.entries = self.entries.checked_sub(1).ok_or_else(invalid)?;
        }
        if !unchanged(before, &dir.metadata()?) {
            return Err(invalid());
        }
        Ok(())
    }

    pub(super) fn verify(mut self, root: &File, budget: &Budget) -> io::Result<Option<Single>> {
        budget.check()?;
        let meta = root.metadata()?;
        if !meta.is_dir() || meta.mode() & 0o7077 != 0 {
            return Err(invalid());
        }
        let mut single = None;
        self.walk(root, &meta, 0, budget, &mut single)?;
        if self.nodes != 0 || self.bytes != 0 {
            return Err(invalid());
        }
        budget.check()?;
        Ok(single)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::{
            fs::{symlink, PermissionsExt},
            net::UnixListener,
        },
    };

    fn charge(nodes: usize, entries: usize, bytes: u64) -> Charge {
        Charge {
            nodes,
            entries,
            bytes,
        }
    }

    #[test]
    fn rejects_invalid_worker_tree_without_following_or_opening_special_nodes() {
        let temp = tempfile::tempdir().unwrap();
        let outside = temp.path().join("outside");
        fs::write(&outside, b"keep").unwrap();
        let cancel = AtomicBool::new(false);
        let mut budget = Budget::new(&cancel);
        budget.mask = 0;
        for kind in [
            "symlink", "hardlink", "fifo", "socket", "setuid", "setgid", "writable",
        ] {
            {
                let stage = crate::actions::staging::Stage::new(temp.path()).unwrap();
                fs::write(stage.payload.join("regular"), b"ok").unwrap();
                let nested = stage.payload.join("dir");
                fs::create_dir(&nested).unwrap();
                let item = nested.join("item");
                let size = match kind {
                    "symlink" => {
                        symlink(&outside, &item).unwrap();
                        0
                    }
                    "hardlink" => {
                        fs::hard_link(&outside, &item).unwrap();
                        4
                    }
                    "fifo" => {
                        rustix::fs::mkfifoat(rustix::fs::CWD, &item, Mode::RUSR).unwrap();
                        0
                    }
                    "socket" => {
                        drop(UnixListener::bind(&item).unwrap());
                        0
                    }
                    _ => {
                        fs::write(&item, b"x").unwrap();
                        let mode = match kind {
                            "setuid" => 0o4755,
                            "setgid" => 0o2755,
                            _ => 0o666,
                        };
                        fs::set_permissions(&item, fs::Permissions::from_mode(mode)).unwrap();
                        1
                    }
                };
                assert!(
                    charge(3, 3, 2 + size).verify(&stage.root, &budget).is_err(),
                    "{kind}"
                );
            }
            assert_eq!(fs::read(&outside).unwrap(), b"keep");
            assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
        }
    }

    #[test]
    fn checks_worker_accounting_depth_identity_and_cancellation() {
        let temp = tempfile::tempdir().unwrap();
        let stage = crate::actions::staging::Stage::new(temp.path()).unwrap();
        let cancel = AtomicBool::new(false);
        let mut budget = Budget::new(&cancel);
        budget.mask = 0;
        let item = stage.payload.join("file");
        fs::write(&item, b"123").unwrap();
        for wrong in [
            charge(0, 1, 3),
            charge(1, 0, 3),
            charge(1, 1, 2),
            charge(2, 1, 3),
            charge(1, 1, 4),
        ] {
            assert!(wrong.verify(&stage.root, &budget).is_err());
        }
        let single = charge(1, 1, 3)
            .verify(&stage.root, &budget)
            .unwrap()
            .unwrap();
        fs::rename(&item, stage.payload.join("other")).unwrap();
        fs::write(&item, b"123").unwrap();
        assert!(!unchanged(
            &single.metadata,
            &fs::symlink_metadata(&item).unwrap()
        ));
        cancel.store(true, Ordering::Release);
        assert!(charge(2, 2, 6).verify(&stage.root, &budget).is_err());
        cancel.store(false, Ordering::Release);
        let nested = stage.payload.join("d/".repeat(64));
        fs::create_dir_all(&nested).unwrap();
        assert!(charge(66, 3, 6).verify(&stage.root, &budget).is_ok());
        fs::write(nested.join("over"), b"").unwrap();
        assert!(charge(67, 3, 6).verify(&stage.root, &budget).is_err());
    }
}
