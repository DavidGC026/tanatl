//! Session permission for Git commands that may execute configured programs.
use super::{read, root, ExplorerCore};
use crate::transfers::journal::{folder, Identity};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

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

/// Configuration keys whose value Git may run as a program.
fn program(key: &str, value: &str) -> bool {
    let first = key.split('.').next().unwrap_or_default();
    let last = key.rsplit('.').next().unwrap_or_default();
    match first {
        "filter" => matches!(last, "clean" | "smudge" | "process"),
        "diff" => matches!(last, "command" | "textconv"),
        "merge" => last == "driver",
        "credential" => last == "helper",
        "gpg" => last == "program",
        "alias" => value.starts_with('!'),
        "pager" => true,
        "remote" => matches!(last, "uploadpack" | "receivepack" | "vcs"),
        "sequence" => last == "editor",
        "uploadpack" => last == "packobjectshook",
        "core" => match last {
            "fsmonitor" => !matches!(value, "" | "false" | "0" | "no" | "off"),
            other => matches!(
                other,
                "sshcommand"
                    | "hookspath"
                    | "pager"
                    | "editor"
                    | "askpass"
                    | "gitproxy"
                    | "alternaterefscommand"
            ),
        },
        _ => false,
    }
}

/// What authorizing would let Git run: executable hooks and configured
/// programs. Confirming requires the `digest` of exactly this listing.
fn review(dir: &Path) -> Result<Value, String> {
    let listing = read(
        dir,
        &["config", "--null", "--show-scope", "--includes", "--list"],
    )
    .map_err(|_| "No se pudo comprobar la configuración efectiva del repositorio")?;
    let mut programs = Vec::new();
    let mut conditional = false;
    let mut hooks_path = None;
    let mut fields = listing.split(|b| *b == 0);
    while let (Some(scope), Some(entry)) = (fields.next(), fields.next()) {
        // `command`: the options Tanatl itself passes to inspect safely.
        if scope == b"command" {
            continue;
        }
        let entry = String::from_utf8_lossy(entry);
        let (key, value) = entry.split_once('\n').unwrap_or((&entry, ""));
        let key = key.to_ascii_lowercase();
        conditional |= key.starts_with("includeif.");
        if key == "core.hookspath" {
            hooks_path = Some(PathBuf::from(value));
        }
        if program(&key, value) {
            programs.push(json!({"scope":String::from_utf8_lossy(scope),"key":key,"value":value}));
        }
    }
    let hooks_dir = match hooks_path {
        Some(path) => path,
        None => {
            let common = read(dir, &["rev-parse", "--git-common-dir"])?;
            PathBuf::from(String::from_utf8_lossy(&common).trim()).join("hooks")
        }
    };
    let hooks_dir = dir.join(hooks_dir);
    let mut hooks: Vec<String> = fs::read_dir(&hooks_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            entry
                .metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| !name.ends_with(".sample"))
        .collect();
    hooks.sort();
    let mut digest = Sha256::new();
    digest.update(&listing);
    digest.update(hooks_dir.as_os_str().as_encoded_bytes());
    for hook in &hooks {
        digest.update([0]);
        digest.update(hook.as_bytes());
    }
    let digest: String = digest
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    hooks.truncate(64);
    programs.truncate(64);
    Ok(
        json!({"ok":1,"hooks":hooks,"hooksDir":hooks_dir,"programs":programs,
        "conditional":conditional,"digest":digest}),
    )
}

pub(crate) fn set(core: &ExplorerCore, folder: &Path, options: &Value) -> Result<Value, String> {
    super::require_enabled(core)?;
    let dir = root(folder)?.ok_or("Repositorio no disponible")?;
    if options["root"].as_str().map(Path::new) != Some(dir.as_path()) {
        return Err("Cambió la raíz del repositorio".into());
    }
    if options["review"] == true {
        return review(&dir);
    }
    match options["enabled"].as_bool() {
        Some(true) if options["confirmed"] == true => {
            // The user confirmed a listing: it must still be the current one.
            if options["reviewed"].as_str() != review(&dir)?["digest"].as_str() {
                return Err("Los hooks o la configuración Git cambiaron después de revisarlos. Vuelve a revisarlos antes de autorizar.".into());
            }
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
