//! Keep the atomic syscall as the only way to rename. On SSHFS the SFTP
//! server must implement the same contract. OpenSSH can use link(2) only
//! for regular files on filesystems with hard links.
use rustix::fs::{self, AtFlags, FileType, Mode, OFlags, RenameFlags, StatxFlags};
use std::{
    io,
    os::fd::{AsFd, AsRawFd},
    path::Path,
};

fn sshfs(parent: impl AsFd) -> io::Result<bool> {
    const FUSE_SUPER_MAGIC: u64 = 0x65735546;
    if fs::fstatfs(&parent)?.f_type as u64 != FUSE_SUPER_MAGIC {
        return Ok(false);
    }
    // Match the kernel mount, not a path prefix or an untrusted fsname.
    let id = fs::statx(parent, "", AtFlags::EMPTY_PATH, StatxFlags::MNT_ID)?;
    let unknown =
        || io::Error::other("No se pudo identificar el montaje FUSE para la publicación segura");
    if id.stx_mask & StatxFlags::MNT_ID.bits() == 0 {
        return Err(unknown());
    }
    let mounts = std::fs::read_to_string("/proc/self/mountinfo")?;
    let prefix = format!("{} ", id.stx_mnt_id);
    let (_, info) = mounts
        .lines()
        .find(|line| line.starts_with(&prefix))
        .and_then(|line| line.split_once(" - "))
        .ok_or_else(unknown)?;
    Ok(info.starts_with("fuse.sshfs "))
}

fn require_links(parent: impl AsFd) -> io::Result<()> {
    // Probe only in a private directory on the destination mount, never
    // link or change the user's source. No probe on browse or login.
    let dir = format!("/proc/self/fd/{}", parent.as_fd().as_raw_fd());
    let probe = tempfile::Builder::new()
        .prefix(".tanatl-link-")
        .rand_bytes(16)
        .tempfile_in(&dir)
        .map_err(|e| super::publication_error(Path::new(&dir), e))?;
    // Only unlink the new name if this operation actually created it.
    // Do not recursively remove anything in a shared directory.
    let peer = probe.path().with_extension("probe");
    let unsupported = |e| {
        io::Error::new(
        io::ErrorKind::Unsupported,
        format!("No se pudo comprobar el soporte de enlaces duros en SSHFS. Se conservó el origen: {e}"),
    )
    };
    std::fs::hard_link(probe.path(), &peer).map_err(unsupported)?;
    std::fs::remove_file(peer)?;
    probe.close()
}

pub(crate) fn rename_noreplace(
    from: impl AsFd,
    source: impl AsRef<Path>,
    to: impl AsFd,
    target: impl AsRef<Path>,
) -> io::Result<()> {
    let target = target.as_ref();
    let name = target
        .file_name()
        .ok_or_else(|| io::Error::other("Destino de publicación inválido"))?;
    let base = target.parent().unwrap_or(Path::new(""));
    let opened;
    let parent = if !base.as_os_str().is_empty() || to.as_fd().as_raw_fd() == fs::CWD.as_raw_fd() {
        let path = if base.as_os_str().is_empty() {
            Path::new(".")
        } else {
            base
        };
        opened = fs::openat(
            to,
            path,
            OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        opened.as_fd()
    } else {
        to.as_fd()
    };
    let remote = sshfs(parent)?;
    if remote {
        let src = fs::statat(&from, source.as_ref(), AtFlags::SYMLINK_NOFOLLOW)?;
        if FileType::from_raw_mode(src.st_mode) != FileType::RegularFile {
            return Err(io::Error::new(io::ErrorKind::Unsupported,
                "SSHFS no garantiza la publicación sin sobrescritura de carpetas, enlaces o archivos especiales. Se conservó el origen."));
        }
        require_links(parent)?;
    }
    fs::renameat_with(from, source.as_ref(), parent, name, RenameFlags::NOREPLACE).map_err(|e| {
        if remote {
            super::publication_error(
                Path::new(&format!("/proc/self/fd/{}", parent.as_raw_fd())),
                e.into(),
            )
        } else {
            e.into()
        }
    })
}

#[cfg(test)]
pub(super) fn collisions(left: &Path, right: &Path) {
    // Two independent mounts, one new fixture directory. A collision must
    // preserve the losing source and never change the winner's bytes.
    let dir = tempfile::tempdir_in(left).unwrap();
    let peer = right.join(dir.path().file_name().unwrap());
    for i in 0..8 {
        let a = dir.path().join(format!("a{i}"));
        let b = peer.join(format!("b{i}"));
        std::fs::write(&a, b"A").unwrap();
        std::fs::write(&b, b"B").unwrap();
        let winner = format!("winner{i}");
        let gate = std::sync::Barrier::new(2);
        let publish = |path: &Path| {
            gate.wait();
            rename_noreplace(fs::CWD, path, fs::CWD, path.with_file_name(&winner))
        };
        let (first, second) = std::thread::scope(|s| {
            let t = s.spawn(|| publish(&a));
            let second = publish(&b);
            (t.join().unwrap(), second)
        });
        assert_ne!(first.is_ok(), second.is_ok(), "{first:?} {second:?}");
        let (won, lost, x, y) = if first.is_ok() {
            (&a, &b, b"A", b"B")
        } else {
            (&b, &a, b"B", b"A")
        };
        assert_eq!(std::fs::read(won.with_file_name(&winner)).unwrap(), x);
        assert_eq!(std::fs::read(lost).unwrap(), y);
        assert!(!won.exists());
    }
    let a = dir.path().join("first");
    let b = peer.join("second");
    std::fs::create_dir(&a).unwrap();
    std::fs::create_dir(&b).unwrap();
    let gate = std::sync::Barrier::new(2);
    let publish = |path: &Path| {
        gate.wait();
        rename_noreplace(fs::CWD, path, fs::CWD, path.with_file_name("folder"))
    };
    std::thread::scope(|s| {
        let t = s.spawn(|| publish(&a));
        let second = publish(&b);
        for result in [t.join().unwrap(), second] {
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Unsupported);
        }
    });
    assert!(a.is_dir() && b.is_dir() && !peer.join("folder").exists());
}
