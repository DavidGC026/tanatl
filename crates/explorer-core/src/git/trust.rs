//! Session permission for Git commands that may execute configured programs.
use super::{read, root, ExplorerCore};
use crate::transfers::journal::{folder, Identity};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub(super) struct Grant {
    root: Identity,
    git_dir: Identity,
    common: Identity,
    configuration: [u8; 32],
}
impl Grant {
    fn current(dir: &Path) -> Result<Self, String> {
        let identity = |path: &Path| {
            folder(path)
                .and_then(|fd| Identity::fd(&fd))
                .map_err(|e| e.to_string())
        };
        let git_directory = |args: &[&str]| {
            let bytes = read(dir, args)?;
            use std::os::unix::ffi::OsStrExt;
            let path = PathBuf::from(std::ffi::OsStr::from_bytes(
                bytes.strip_suffix(b"\n").unwrap_or(&bytes),
            ));
            identity(&path)
        };
        let root = identity(dir)?;
        let git_dir = git_directory(&["rev-parse", "--absolute-git-dir"])?;
        let common = git_directory(&["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
        if [&root, &git_dir, &common]
            .into_iter()
            .any(|id| !id.recoverable())
        {
            return Err(
                "Para autorizar Git se necesitan identidades verificables en montajes locales"
                    .into(),
            );
        }
        // Git parses includes and conditional includes without running configured helpers.
        // Persist neither their contents nor their digest outside this process.
        let options = read(
            dir,
            &[
                "config",
                "--null",
                "--show-origin",
                "--show-scope",
                "--includes",
                "--list",
            ],
        )
        .map_err(|_| "No se pudo comprobar la configuración efectiva del repositorio")?;
        Ok(Self {
            root,
            git_dir,
            common,
            configuration: Sha256::digest(options).into(),
        })
    }
    fn matches(&self, actual: &Self) -> bool {
        self.root.directory_matches(&actual.root)
            && self.git_dir.directory_matches(&actual.git_dir)
            && self.common.directory_matches(&actual.common)
            && self.configuration == actual.configuration
    }
}

pub(super) fn granted(core: &ExplorerCore, dir: &Path) -> bool {
    let grant = core.git.grants.lock().unwrap().get(dir).cloned();
    grant.is_some_and(|grant| Grant::current(dir).is_ok_and(|actual| grant.matches(&actual)))
}

pub(super) fn require(core: &ExplorerCore, dir: &Path) -> Result<(), String> {
    if granted(core, dir) {
        Ok(())
    } else {
        Err("Autoriza el repositorio en el panel Git para acceder al árbol de trabajo o ejecutar operaciones. Si cambió su configuración, vuelve a revisarlo".into())
    }
}

pub(crate) fn set(core: &ExplorerCore, folder: &Path, options: &Value) -> Result<Value, String> {
    super::require_enabled(core)?;
    let dir = root(folder)?.ok_or("Repositorio no disponible")?;
    if options["root"].as_str().map(Path::new) != Some(dir.as_path()) {
        return Err("Cambió la raíz del repositorio".into());
    }
    match options["enabled"].as_bool() {
        Some(true) if options["confirmed"] == true => {
            let grant = Grant::current(&dir)?;
            let mut grants = core.git.grants.lock().unwrap();
            if grants.len() >= 32 && !grants.contains_key(&dir) {
                return Err("Revoca la autorización de otro repositorio antes de continuar".into());
            }
            grants.insert(dir.clone(), grant);
        }
        Some(false) => {
            core.git.grants.lock().unwrap().remove(&dir);
        }
        _ => return Err("Confirma la autorización para esta sesión".into()),
    }
    super::invalidate(core, &dir);
    Ok(json!({"ok":1}))
}
