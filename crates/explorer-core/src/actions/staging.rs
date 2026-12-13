//! Pin the private workspace. Never recursively remove a replacement at its old name.
use std::{
    fs::{self, File},
    io,
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    },
    path::{Path, PathBuf},
};

fn open(path: &Path) -> io::Result<File> {
    use rustix::fs::OFlags;
    File::options()
        .read(true)
        .custom_flags((OFlags::DIRECTORY | OFlags::NOFOLLOW).bits() as i32)
        .open(path)
}

fn same(path: &Path, fd: &File) -> bool {
    fs::symlink_metadata(path)
        .and_then(|m| {
            fd.metadata()
                .map(|other| (m.dev(), m.ino()) == (other.dev(), other.ino()))
        })
        .unwrap_or(false)
}

pub(super) struct Stage {
    path: PathBuf,
    workspace: File,
    pub payload: PathBuf,
    pub root: File,
    pub published: bool,
}

impl Stage {
    pub fn new(parent: &Path) -> io::Result<Self> {
        let path = tempfile::Builder::new()
            .prefix(".tanatl-extraer-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in(parent)?
            .keep();
        let workspace = open(&path)?;
        let payload = PathBuf::from(format!("/proc/self/fd/{}/contenido", workspace.as_raw_fd()));
        if let Err(e) = fs::DirBuilder::new().create(&payload) {
            if same(&path, &workspace) {
                let _ = fs::remove_dir(&path);
            }
            return Err(e);
        }
        let root = open(&payload)?;
        Ok(Self {
            path,
            workspace,
            payload,
            root,
            published: false,
        })
    }
    pub fn intact(&self) -> bool {
        same(&self.path, &self.workspace) && same(&self.payload, &self.root)
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        if !same(&self.path, &self.workspace) {
            return;
        }
        if same(&self.payload, &self.root) {
            if self.published {
                let _ = fs::remove_dir(&self.payload);
            } else {
                let _ = fs::remove_dir_all(&self.payload);
            }
        }
        // Never walk unexpected siblings, even on cancellation or I/O errors.
        let _ = fs::remove_dir(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cleanup_leaves_replacements_untouched() {
        for replace_inner in [false, true] {
            let t = tempfile::tempdir().unwrap();
            let stage = Stage::new(t.path()).unwrap();
            let path = if replace_inner {
                stage.path.join("contenido")
            } else {
                stage.path.clone()
            };
            fs::rename(&path, t.path().join("moved")).unwrap();
            fs::create_dir(&path).unwrap();
            fs::write(path.join("personal"), b"safe").unwrap();
            assert!(!stage.intact());
            drop(stage);
            assert_eq!(fs::read(path.join("personal")).unwrap(), b"safe");
        }
    }
}
