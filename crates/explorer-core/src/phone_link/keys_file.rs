//! `~/.ssh/authorized_keys`: only whole lines of Tanatl change. The rest of the file,
//! its permissions and a symbolic link to it stay as they are.
use std::{
    fs,
    io::{ErrorKind, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};

const LIMIT: u64 = 1024 * 1024;

pub(super) struct KeysFile {
    path: PathBuf,
}

impl KeysFile {
    pub fn new(home: &Path) -> Self {
        Self {
            path: home.join(".ssh/authorized_keys"),
        }
    }

    /// Nothing when the file does not exist yet.
    fn read(&self) -> Result<Option<(PathBuf, fs::Metadata, String)>, String> {
        let real = match fs::canonicalize(&self.path) {
            Ok(real) => real,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(unreadable()),
        };
        let meta = fs::metadata(&real).map_err(|_| unreadable())?;
        if !meta.is_file() || meta.uid() != rustix::process::getuid().as_raw() {
            return Err("~/.ssh/authorized_keys no es un archivo tuyo.".into());
        }
        if meta.len() > LIMIT {
            return Err("~/.ssh/authorized_keys es demasiado grande.".into());
        }
        // Rewriting bytes that are not text could change a line of the user.
        let text = fs::read_to_string(&real).map_err(|_| unreadable())?;
        Ok(Some((real, meta, text)))
    }

    pub fn lines(&self) -> Result<Vec<String>, String> {
        let text = self.read()?.map(|(_, _, text)| text).unwrap_or_default();
        Ok(text.lines().map(str::to_owned).collect())
    }

    /// Replaces the file at once, or leaves it untouched when `edit` changes nothing.
    pub fn change(&self, edit: impl FnOnce(&mut Vec<String>)) -> Result<(), String> {
        let current = self.read()?;
        let text = current
            .as_ref()
            .map(|(_, _, text)| text.as_str())
            .unwrap_or_default();
        // `split` keeps carriage returns, unlike `lines`.
        let body = text.strip_suffix('\n').unwrap_or(text);
        let before: Vec<String> = if body.is_empty() {
            Vec::new()
        } else {
            body.split('\n').map(str::to_owned).collect()
        };
        let mut lines = before.clone();
        edit(&mut lines);
        if lines == before {
            return Ok(());
        }
        let (target, mode) = match &current {
            Some((real, meta, _)) => (real.clone(), meta.mode() & 0o777),
            None => {
                let folder = self.path.parent().ok_or_else(unreadable)?;
                match fs::DirBuilder::new().mode(0o700).create(folder) {
                    Err(error) if error.kind() != ErrorKind::AlreadyExists => {
                        return Err(format!("No se pudo crear ~/.ssh: {error}"));
                    }
                    _ => (self.path.clone(), 0o600),
                }
            }
        };
        let folder = target.parent().ok_or_else(unreadable)?;
        let mut next = lines.join("\n");
        if !next.is_empty() {
            next.push('\n');
        }
        let write = || -> std::io::Result<()> {
            let mut file = tempfile::Builder::new()
                .prefix(".authorized_keys-")
                .tempfile_in(folder)?;
            file.write_all(next.as_bytes())?;
            file.as_file()
                .set_permissions(fs::Permissions::from_mode(mode))?;
            file.as_file().sync_all()?;
            file.persist(&target)?;
            fs::File::open(folder)?.sync_all()
        };
        write().map_err(|error| format!("No se pudo guardar ~/.ssh/authorized_keys: {error}"))
    }
}

fn unreadable() -> String {
    "No se pudo leer ~/.ssh/authorized_keys.".into()
}
