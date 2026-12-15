//! Optional Git panel. Reading local references and updating a remote are distinct actions.
mod trust;
use crate::{
    local_command,
    performance::{Budget, Priority},
    ExplorerCore,
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    os::unix::process::CommandExt,
    path::{Component, Path, PathBuf},
    process::Command,
    sync::{atomic::AtomicBool, Mutex},
    time::{Duration, Instant},
};
pub(crate) use trust::set as set_trust;

#[derive(Default)]
pub(crate) struct State {
    cache: Mutex<BTreeMap<PathBuf, (Instant, Value)>>,
    busy: Mutex<BTreeSet<PathBuf>>,
    grants: Mutex<BTreeMap<PathBuf, trust::Grant>>,
}
const LIMIT: usize = 4 << 20;
#[derive(Clone, Copy)]
enum Invocation {
    Inspect,
    Local,
    Remote,
}
fn command(path: &Path, args: &[&str], mode: Invocation) -> Command {
    let mut cmd = Command::new("/usr/bin/git");
    for (key, _) in std::env::vars_os() {
        let key_text = key.to_string_lossy();
        if key_text.starts_with("GIT_")
            && !(matches!(mode, Invocation::Remote)
                && matches!(
                    key_text.as_ref(),
                    "GIT_SSH" | "GIT_SSH_COMMAND" | "GIT_SSH_VARIANT" | "GIT_ASKPASS"
                ))
        {
            cmd.env_remove(key);
        }
    }
    cmd.current_dir(path)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env(
            "GIT_ALLOW_PROTOCOL",
            if matches!(mode, Invocation::Remote) {
                "https:ssh"
            } else {
                ""
            },
        )
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args([
            "--no-pager",
            "--literal-pathspecs",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "color.ui=false",
            "-c",
            "diff.ignoreSubmodules=all",
            "-c",
            "submodule.recurse=false",
            "-c",
            "maintenance.auto=false",
            "-c",
            "gc.auto=0",
            "-c",
            "http.followRedirects=false",
        ]);
    if matches!(mode, Invocation::Inspect) {
        cmd.args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.alternateRefsCommand=",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "log.showSignature=false",
        ]);
    }
    cmd.args(args);
    #[cfg(test)]
    TEST_ENV.with_borrow(|vars| cmd.envs(vars.iter().cloned()));
    cmd
}
#[cfg(test)]
thread_local! {
    /// Variables for the Git processes started by this test thread: a local
    /// SSH stand-in and trace output.
    static TEST_ENV: std::cell::RefCell<Vec<(String, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}
/// Settings for the local work of a remote operation: indexing a received
/// pack, compressing one to send and writing the worktree. By default Git
/// uses a thread per core and keeps up to 96 MiB of delta bases per thread,
/// outside the performance budget, while these operations hold only a
/// network slot. One CPU is left for interactive work, as admission does;
/// the Light profile, or any profile under pressure, uses a single thread.
fn local_limits(budget: &Budget) -> Vec<String> {
    let threads = budget.cpu.saturating_sub(1).max(1);
    let cache_mib = if threads == 1 { 32 } else { 64 };
    [
        format!("pack.threads={threads}"),
        format!("index.threads={threads}"),
        // The worktree is written under one local slot.
        "checkout.workers=1".into(),
        format!("core.deltaBaseCacheLimit={cache_mib}m"),
        format!("pack.windowMemory={cache_mib}m"),
        format!("pack.deltaCacheSize={cache_mib}m"),
        "fetch.parallel=1".into(),
    ]
    .into_iter()
    .flat_map(|setting| ["-c".to_owned(), setting])
    .collect()
}
/// Runs a remote operation, or the local phase that follows it, within the
/// budget's limits and at a lower CPU priority than navigation.
fn bounded(
    path: &Path,
    args: &[&str],
    cancel: &AtomicBool,
    mode: Invocation,
    budget: &Budget,
) -> Result<Vec<u8>, String> {
    let limits = local_limits(budget);
    let all: Vec<&str> = limits
        .iter()
        .map(String::as_str)
        .chain(args.iter().copied())
        .collect();
    let mut cmd = command(path, &all, mode);
    // setpriority is async-signal-safe.
    unsafe {
        cmd.pre_exec(|| {
            rustix::process::nice(5)?;
            Ok(())
        });
    }
    finish(cmd, cancel, mode)
}
fn git(
    path: &Path,
    args: &[&str],
    cancel: &AtomicBool,
    mode: Invocation,
) -> Result<Vec<u8>, String> {
    finish(command(path, args, mode), cancel, mode)
}
fn finish(mut cmd: Command, cancel: &AtomicBool, mode: Invocation) -> Result<Vec<u8>, String> {
    let remote = matches!(mode, Invocation::Remote);
    let r = local_command::run(
        &mut cmd,
        Duration::from_secs(if remote { 300 } else { 30 }),
        LIMIT,
        cancel,
    )?;
    if !r.status.success() {
        if remote {
            return Err(format!("Git terminó con {}. Comprueba la conexión, permisos y referencia y actualiza el panel",r.status));
        }
        return Err(String::from_utf8_lossy(&r.stderr)
            .chars()
            .take(1500)
            .collect());
    }
    Ok(r.stdout)
}
fn read(path: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    git(path, args, &AtomicBool::new(false), Invocation::Inspect)
}
fn require_enabled(core: &ExplorerCore) -> Result<(), String> {
    if crate::tool_registry::enabled(core, "git")? {
        Ok(())
    } else {
        Err("Panel Git desactivado".into())
    }
}
pub(crate) fn short_status(core: &ExplorerCore, path: &Path) -> Result<Value, String> {
    require_enabled(core)?;
    let dir = root(path)?.ok_or("Carpeta sin repositorio")?;
    if !trust::granted(core, &dir) {
        let refs = reference_state(&dir);
        return Ok(
            json!({"text":format!("{} · inspección de referencias", refs["branch"].as_str().unwrap_or("Git"))}),
        );
    }
    let bytes = read(
        path,
        &[
            "-c",
            "core.quotepath=false",
            "-c",
            "status.relativePaths=true",
            "status",
            "--short",
            "--branch",
            "--no-renames",
            "--ignore-submodules=all",
            "--",
            ".",
        ],
    )?;
    Ok(json!({"text":String::from_utf8_lossy(&bytes)}))
}
fn root(path: &Path) -> Result<Option<PathBuf>, String> {
    if !path.is_absolute() || !path.is_dir() {
        return Err("Elige una carpeta existente".into());
    }
    if !path
        .ancestors()
        .any(|p| p.join(".git").symlink_metadata().is_ok())
    {
        return Ok(None);
    }
    let out = read(path, &["rev-parse", "--show-toplevel"])?;
    use std::os::unix::ffi::OsStrExt;
    let result = PathBuf::from(std::ffi::OsStr::from_bytes(
        out.strip_suffix(b"\n").unwrap_or(&out),
    ));
    if !result.is_absolute() {
        return Err("La raíz de Git no es una ruta absoluta".into());
    }
    if result.to_str().is_none() {
        return Err("La raíz de Git contiene un nombre no representable en UTF-8".into());
    }
    Ok(Some(result))
}
fn reference_state(dir: &Path) -> Value {
    let value = |args: &[&str], fallback: &str| {
        read(dir, args)
            .ok()
            .map(|bytes| String::from_utf8_lossy(&bytes).trim_end().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| fallback.into())
    };
    let branch = value(
        &["symbolic-ref", "--quiet", "--short", "HEAD"],
        "(detached)",
    );
    let oid = value(&["rev-parse", "--verify", "HEAD"], "(initial)");
    json!({"ok":1,"root":dir,"branch":branch,"oid":oid,"summary":format!("{branch} · inspección de referencias"),
        "rows":[],"count":0,"dirty":null,"staged":false,"conflicts":false})
}
fn status(dir: &Path) -> Result<Value, String> {
    let data = read(
        dir,
        &[
            "status",
            "--porcelain=v2",
            "--branch",
            "--ahead-behind",
            "--untracked-files=all",
            "--ignored=matching",
            "--no-renames",
            "--ignore-submodules=all",
            "-z",
        ],
    )?;
    use sha2::{Digest, Sha256};
    let mut fingerprint = Sha256::new();
    // A fetch moves remote-tracking refs and with them the ahead/behind
    // counts. The fingerprint covers what writes depend on (HEAD, branch,
    // upstream, index and worktree), so a pull can check it after its fetch.
    for record in data
        .split(|b| *b == 0)
        .filter(|r| !r.starts_with(b"# branch.ab "))
    {
        fingerprint.update(record);
        fingerprint.update([0]);
    }
    fingerprint.update(read(
        dir,
        &[
            "diff",
            "--cached",
            "--raw",
            "--no-abbrev",
            "-z",
            "--no-ext-diff",
            "--no-renames",
            "--",
        ],
    )?);
    let review = format!("{:x}", fingerprint.finalize());
    let mut branch = "";
    let mut oid = "";
    let mut upstream = "";
    let (mut ahead, mut behind) = (0, 0);
    let mut rows = Vec::new();
    let (mut dirty, mut conflicted, mut staged, mut count) = (false, false, false, 0);
    for record in data.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        if record.starts_with(b"# ") {
            let h = std::str::from_utf8(record).unwrap_or("");
            if let Some(s) = h.strip_prefix("# branch.head ") {
                branch = s;
            }
            if let Some(s) = h.strip_prefix("# branch.oid ") {
                oid = s;
            }
            if let Some(s) = h.strip_prefix("# branch.upstream ") {
                upstream = s;
            }
            if let Some(s) = h.strip_prefix("# branch.ab ") {
                let mut n = s
                    .split_whitespace()
                    .map(|v| v.trim_start_matches(['+', '-']).parse::<u64>().unwrap_or(0));
                ahead = n.next().unwrap_or(0);
                behind = n.next().unwrap_or(0);
            }
            continue;
        }
        let (kind, fields) = match record[0] {
            b'1' => ("tracked", 9),
            b'u' => ("conflict", 11),
            b'?' => ("new", 2),
            b'!' => ("ignored", 2),
            _ => return Err("Formato de estado Git desconocido".into()),
        };
        let f: Vec<_> = record.splitn(fields, |b| *b == b' ').collect();
        if f.len() != fields {
            return Err("Registro Git incompleto".into());
        }
        let xy = if fields > 2 {
            std::str::from_utf8(f[1]).map_err(|e| e.to_string())?
        } else {
            ""
        };
        dirty |= kind != "ignored";
        conflicted |= kind == "conflict";
        staged |= kind == "tracked" && !xy.starts_with('.');
        count += 1;
        if rows.len() < 1000 {
            let name = f[fields - 1];
            rows.push(json!({"path":String::from_utf8_lossy(name),"addressable":std::str::from_utf8(name).is_ok(),"kind":kind,"xy":xy}));
        }
    }
    Ok(
        json!({"ok":1,"review":review,"root":dir,"branch":branch,"oid":oid,"upstream":upstream,"ahead":ahead,"behind":behind,"dirty":dirty,"conflicts":conflicted,"staged":staged,"rows":rows,"count":count,"summary":format!("{} · {} · {}",dir.display(),branch,if dirty {"Con cambios"}else{"Limpio"})}),
    )
}
fn lines(dir: &Path, args: &[&str]) -> Result<Vec<String>, String> {
    Ok(String::from_utf8_lossy(&read(dir, args)?)
        .lines()
        .take(500)
        .map(str::to_owned)
        .collect())
}
fn tuples(dir: &Path, args: &[&str], width: usize) -> Result<Vec<Vec<String>>, String> {
    let data = read(dir, args)?;
    let data = data.strip_suffix(&[0]).unwrap_or(&data);
    if data.is_empty() {
        return Ok(Vec::new());
    }
    let fields: Vec<_> = data.split(|b| *b == 0).collect();
    if fields.len() % width != 0 {
        return Err("Historial de Git incompleto".into());
    }
    Ok(fields
        .chunks_exact(width)
        .map(|group| {
            group
                .iter()
                .map(|f| String::from_utf8_lossy(f).into_owned())
                .collect()
        })
        .collect())
}
pub fn invalidate(core: &ExplorerCore, folder: &Path) {
    core.git
        .cache
        .lock()
        .unwrap()
        .retain(|r, _| !folder.starts_with(r) && !r.starts_with(folder));
}
pub(crate) fn panel(core: &ExplorerCore, path: &Path, refresh: bool) -> Result<Value, String> {
    require_enabled(core)?;
    let Some(dir) = root(path)? else {
        return Ok(json!({"ok":1,"root":null,"summary":"Carpeta sin repositorio"}));
    };
    let trusted = trust::granted(core, &dir);
    if let Some((time, data)) = core.git.cache.lock().unwrap().get(&dir) {
        if !refresh && time.elapsed() < Duration::from_secs(3) && data["trusted"] == trusted {
            return Ok(data.clone());
        }
    }
    let mut v = if trusted {
        status(&dir)?
    } else {
        reference_state(&dir)
    };
    v["trusted"] = json!(trusted);
    v["commits"] = if v["oid"] == "(initial)" {
        json!([])
    } else {
        json!(tuples(
            &dir,
            &[
                "log",
                "-40",
                "-z",
                "--no-show-signature",
                "--format=%H%x00%an%x00%aI%x00%s",
                "--"
            ],
            4
        )?)
    };
    v["branches"] = json!(lines(
        &dir,
        &[
            "for-each-ref",
            "--count=500",
            "--format=%(refname)",
            "refs/heads",
            "refs/remotes"
        ]
    )?);
    v["remotes"] = json!(lines(&dir, &["remote"])?);
    v["stashes"] = json!(tuples(
        &dir,
        &["stash", "list", "-40", "-z", "--format=%gd%x00%H%x00%gs"],
        3
    )?);
    let mut cache = core.git.cache.lock().unwrap();
    if cache.len() >= 24 {
        if let Some(old) = cache
            .iter()
            .min_by_key(|(_, v)| v.0)
            .map(|(k, _)| k.clone())
        {
            cache.remove(&old);
        }
    }
    cache.insert(dir, (Instant::now(), v.clone()));
    Ok(v)
}
fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str, String> {
    v[key]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 4096 && !s.contains('\0'))
        .ok_or_else(|| format!("Falta el valor de {key}"))
}
fn name(v: &str) -> Result<&str, String> {
    if v.starts_with('-') || v.is_empty() || v.chars().any(char::is_control) {
        return Err("Nombre Git inválido".into());
    }
    Ok(v)
}
fn relative(s: &str) -> Result<&str, String> {
    let path = Path::new(s);
    if s.is_empty()
        || !path
            .components()
            .all(|c| matches!(c,Component::Normal(n) if n!=".git"))
    {
        return Err("Ruta de trabajo inválida".into());
    }
    Ok(s)
}
fn oid(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}
pub(crate) fn detail(core: &ExplorerCore, path: &Path, opts: &Value) -> Result<Value, String> {
    require_enabled(core)?;
    let dir = root(path)?.ok_or("Repositorio no disponible")?;
    let content = match text(opts, "view")? {
        "visual" => {
            use std::io::Read;
            let file = relative(text(opts, "file")?)?;
            let blob = format!(":{file}");
            let left = read(&dir, &["cat-file", "blob", &blob])?;
            let relative = Path::new(file);
            let parent = crate::transfers::journal::folder(
                &dir.join(relative.parent().unwrap_or(Path::new(""))),
            )
            .map_err(|e| e.to_string())?;
            use std::os::fd::AsRawFd;
            let anchored = PathBuf::from(format!("/proc/self/fd/{}", parent.as_raw_fd()))
                .join(relative.file_name().ok_or("Ruta de trabajo inválida")?);
            let input = crate::analysis::regular_file(&anchored).map_err(|e| e.to_string())?;
            let mut right = Vec::new();
            input
                .take((256 << 10) + 1)
                .read_to_end(&mut right)
                .map_err(|e| e.to_string())?;
            return crate::visual_compare::git_text(&left, &right);
        }
        "commit" => {
            let id = text(opts, "oid")?;
            if !oid(id) {
                return Err("Commit inválido".into());
            }
            let files = read(
                &dir,
                &[
                    "diff-tree",
                    "-r",
                    "--root",
                    "-m",
                    "--no-commit-id",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--name-only",
                    "-z",
                    id,
                    "--",
                ],
            )?;
            return Ok(
                json!({"ok":1,"files":files.split(|b|*b==0).filter(|p|!p.is_empty()).take(1000).map(|p|String::from_utf8_lossy(p)).collect::<Vec<_>>() }),
            );
        }
        "diff" | "staged" => {
            if opts["view"] == "diff" {
                trust::require(core, &dir)?;
            }
            let file = relative(text(opts, "file")?)?;
            let mut args = vec!["diff", "--no-ext-diff", "--no-textconv", "--no-renames"];
            if opts["view"] == "staged" {
                args.push("--cached");
            }
            args.extend(["--", file]);
            read(&dir, &args)?
        }
        "commitDiff" => {
            let id = text(opts, "oid")?;
            if !oid(id) {
                return Err("Commit inválido".into());
            }
            let file = relative(text(opts, "file")?)?;
            read(
                &dir,
                &[
                    "show",
                    "--format=",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--no-renames",
                    id,
                    "--",
                    file,
                ],
            )?
        }
        _ => return Err("Vista Git desconocida".into()),
    };
    Ok(json!({"ok":1,"text":String::from_utf8_lossy(&content)}))
}
fn remote_url(url: &str) -> bool {
    if url.starts_with('-')
        || url.chars().any(char::is_whitespace)
        || url.chars().any(char::is_control)
    {
        return false;
    }
    if let Some(rest) = url.strip_prefix("https://") {
        return !rest.split('/').next().unwrap_or("").contains('@')
            && rest.contains('/')
            && !url.contains(['?', '#']);
    }
    if let Some(rest) = url.strip_prefix("ssh://") {
        let host = rest.split('/').next().unwrap_or("");
        return !host.split_once('@').is_some_and(|(u, _)| u.contains(':')) && rest.contains('/');
    }
    url.split_once(':').is_some_and(|(host, path)| {
        !path.is_empty() && host.contains('@') && !host.contains('/') && !path.starts_with(':')
    })
}
pub fn operate(
    core: &ExplorerCore,
    path: &Path,
    opts: &Value,
    cancel: &AtomicBool,
) -> Result<Value, String> {
    require_enabled(core)?;
    if opts["confirmed"] != true {
        return Err("Confirma la operación Git".into());
    }
    let op = text(opts, "action")?;
    let existing = root(path)?;
    let dir = existing
        .as_deref()
        .unwrap_or(path)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    {
        let mut busy = core.git.busy.lock().unwrap();
        if !busy.insert(dir.clone()) {
            return Err("Otra ventana está operando sobre este repositorio".into());
        }
    }
    let result = (|| {
        if matches!(op, "init" | "clone") {
            if existing.is_some() {
                return Err("Elige una carpeta situada fuera de un repositorio".into());
            }
            if op == "init" {
                git(
                    &dir,
                    &["init", "--template=", "--", "."],
                    cancel,
                    Invocation::Local,
                )?;
            } else {
                let url = text(opts, "url")?;
                let leaf = name(text(opts, "folder")?)?;
                if !remote_url(url)
                    || Path::new(leaf).file_name() != Some(leaf.as_ref())
                    || dir.join(leaf).symlink_metadata().is_ok()
                {
                    return Err(
                        "La clonación requiere HTTPS o SSH y un nombre nuevo dentro de la carpeta"
                            .into(),
                    );
                }
                let budget = core.resources.budget();
                bounded(
                    &dir,
                    &[
                        "-c",
                        "core.hooksPath=/dev/null",
                        "clone",
                        "--template=",
                        "--no-recurse-submodules",
                        "--no-checkout",
                        "--",
                        url,
                        leaf,
                    ],
                    cancel,
                    Invocation::Remote,
                    &budget,
                )?;
                // The download held a network slot only. Writing the files is
                // local storage work and waits for a slot like any analysis.
                // An empty repository, or a remote HEAD naming no branch, has
                // nothing to write, as with a plain clone.
                let target = dir.join(leaf);
                if read(&target, &["rev-parse", "--verify", "-q", "HEAD^{commit}"]).is_ok() {
                    let unfinished = |e: String| {
                        format!("Se descargó el repositorio, pero no se extrajeron sus archivos: {e}. Elimina la carpeta «{leaf}» y vuelve a clonarlo")
                    };
                    let _permit = core
                        .resources
                        .acquire(Priority::Active, &[target.as_path()], Some(cancel))
                        .map_err(unfinished)?;
                    // With no index yet, checkout writes HEAD's tree.
                    bounded(
                        &target,
                        &["-c", "core.hooksPath=/dev/null", "checkout", "-q"],
                        cancel,
                        Invocation::Local,
                        &budget,
                    )
                    .map_err(unfinished)?;
                }
            }
            return Ok(json!({"ok":1}));
        }
        if existing.is_none() || Some(dir.as_path()) != opts["root"].as_str().map(Path::new) {
            return Err("Cambió la raíz del repositorio".into());
        }
        trust::require(core, &dir)?;
        let state = status(&dir)?;
        if state["oid"] != opts["oid"]
            || state["branch"] != opts["branch"]
            || state["review"] != opts["review"]
        {
            return Err("Cambió HEAD. Actualiza el panel".into());
        }
        let args = match op {
            "stage" | "unstage" => {
                let file = relative(text(opts, "file")?)?;
                let r = state["rows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|r| {
                        r["path"] == file && r["addressable"] == true && r["kind"] != "ignored"
                    })
                    .ok_or("El archivo cambió. Actualiza el panel")?;
                if r["xy"] != opts["xy"] || r["kind"] != opts["kind"] {
                    return Err("El estado del archivo cambió".into());
                }
                if op == "stage" {
                    vec!["add", "--", file]
                } else if state["oid"] == "(initial)" {
                    vec!["rm", "--cached", "--", file]
                } else {
                    vec!["restore", "--staged", "--", file]
                }
            }
            "commit" => {
                if state["conflicts"] == true || state["staged"] != true {
                    return Err(
                        "Prepara los archivos y resuelve los conflictos antes del commit".into(),
                    );
                }
                vec!["commit", "-m", text(opts, "message")?]
            }
            "branch" | "switch" => {
                let branch = name(text(opts, "value")?)?;
                read(&dir, &["check-ref-format", "--branch", branch])?;
                if op == "branch" {
                    vec!["branch", "--", branch]
                } else {
                    if state["dirty"] == true {
                        return Err("Guarda los cambios antes de cambiar de rama".into());
                    }
                    vec![
                        "switch",
                        "--no-guess",
                        "--no-overwrite-ignore",
                        "--",
                        branch,
                    ]
                }
            }
            "stash" => {
                if state["dirty"] != true || state["conflicts"] == true {
                    return Err(
                        "Revisa los cambios y los conflictos antes de guardar un stash".into(),
                    );
                }
                vec![
                    "stash",
                    "push",
                    "--include-untracked",
                    "-m",
                    text(opts, "message")?,
                ]
            }
            "apply" => {
                let id = text(opts, "value")?;
                if !oid(id)
                    || state["dirty"] == true
                    || !tuples(&dir, &["stash", "list", "-40", "-z", "--format=%H"], 1)?
                        .iter()
                        .any(|r| r[0] == id)
                {
                    return Err("Revisa el stash y guarda los cambios pendientes".into());
                }
                vec!["stash", "apply", id]
            }
            "fetch" | "pull" | "push" => {
                let selected = name(text(opts, "remote")?)?;
                if !lines(&dir, &["remote"])?.iter().any(|r| r == selected) {
                    return Err("Remoto desconocido".into());
                }
                let mut check = vec!["remote", "get-url", "--all"];
                if op == "push" {
                    check.push("--push");
                }
                check.extend(["--", selected]);
                let urls = lines(&dir, &check)
                    .map_err(|_| "No se pudo comprobar el destino del remoto")?;
                if urls.len() != 1 || !remote_url(&urls[0]) {
                    return Err("Autoriza un remoto con una sola URL HTTPS o SSH sin credenciales integradas".into());
                }
                trust::require(core, &dir)?;
                let budget = core.resources.budget();
                if op == "fetch" {
                    bounded(
                        &dir,
                        &[
                            "fetch",
                            "--no-prune",
                            "--no-recurse-submodules",
                            "--",
                            selected,
                        ],
                        cancel,
                        Invocation::Remote,
                        &budget,
                    )?;
                    return Ok(json!({"ok":1}));
                }
                let branch = name(text(&state, "branch")?)?;
                if branch == "(detached)" || state["conflicts"] == true {
                    return Err("Selecciona una rama local y resuelve los conflictos".into());
                }
                if op == "pull" {
                    if state["dirty"] == true {
                        return Err("Guarda los cambios antes de incorporar la rama remota".into());
                    }
                    bounded(
                        &dir,
                        &[
                            "fetch",
                            "--no-prune",
                            "--no-tags",
                            "--no-recurse-submodules",
                            "--",
                            selected,
                            branch,
                        ],
                        cancel,
                        Invocation::Remote,
                        &budget,
                    )?;
                    let fetched = read(&dir, &["rev-parse", "--verify", "FETCH_HEAD^{commit}"])?;
                    let fetched = std::str::from_utf8(&fetched)
                        .map_err(|e| e.to_string())?
                        .trim_end();
                    trust::require(core, &dir)?;
                    if !oid(fetched) || status(&dir)?["review"] != state["review"] {
                        return Err(
                            "Cambió el repositorio durante fetch. Actualiza el panel".into()
                        );
                    }
                    // Updating the worktree is local storage work.
                    let _permit =
                        core.resources
                            .acquire(Priority::Active, &[dir.as_path()], Some(cancel))?;
                    bounded(
                        &dir,
                        &[
                            "merge",
                            "--ff-only",
                            "--no-autostash",
                            "--no-overwrite-ignore",
                            fetched,
                        ],
                        cancel,
                        Invocation::Local,
                        &budget,
                    )?;
                    return Ok(json!({"ok":1}));
                }
                let refspec = format!("HEAD:refs/heads/{branch}");
                bounded(
                    &dir,
                    &[
                        "push",
                        "--no-force",
                        "--no-mirror",
                        "--no-follow-tags",
                        "--recurse-submodules=no",
                        "--",
                        selected,
                        &refspec,
                    ],
                    cancel,
                    Invocation::Remote,
                    &budget,
                )?;
                return Ok(json!({"ok":1}));
            }
            _ => return Err("Operación Git no disponible".into()),
        };
        trust::require(core, &dir)?;
        git(&dir, &args, cancel, Invocation::Local)?;
        Ok(json!({"ok":1}))
    })();
    invalidate(core, &dir);
    core.git.busy.lock().unwrap().remove(&dir);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;
    fn command(dir: &Path, args: &[&str]) -> std::process::Output {
        Command::new("git")
            .current_dir(dir)
            .args(args)
            .env("LC_ALL", "C")
            .output()
            .unwrap()
    }
    fn setup() -> (tempfile::TempDir, ExplorerCore, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("repo");
        fs::create_dir(&dir).unwrap();
        let core = ExplorerCore::with_dirs(
            tmp.path().join("home"),
            tmp.path().join("cfg"),
            tmp.path().join("cache"),
        )
        .unwrap();
        operate(
            &core,
            &dir,
            &json!({"action":"init","confirmed":true}),
            &AtomicBool::new(false),
        )
        .unwrap();
        for (k, v) in [
            ("user.name", "Tanatl QA"),
            ("user.email", "qa@example.invalid"),
            ("commit.gpgsign", "false"),
            ("core.hooksPath", "/dev/null"),
        ] {
            assert!(command(&dir, &["config", "--local", k, v]).status.success());
        }
        (tmp, core, dir)
    }
    fn grant(core: &ExplorerCore, dir: &Path) {
        let reviewed = set_trust(core, dir, &json!({"root":dir,"review":true})).unwrap();
        set_trust(
            core,
            dir,
            &json!({"root":dir,"enabled":true,"confirmed":true,"reviewed":reviewed["digest"]}),
        )
        .unwrap();
    }
    #[test]
    fn authorizing_lists_hooks_and_programs_and_binds_to_that_listing() {
        let (_temp, core, dir) = setup();
        assert!(
            command(&dir, &["config", "--local", "--unset", "core.hooksPath"])
                .status
                .success()
        );
        let hooks = dir.join(".git/hooks");
        fs::create_dir_all(&hooks).unwrap();
        fs::write(hooks.join("pre-commit"), "#!/bin/sh\n").unwrap();
        fs::set_permissions(hooks.join("pre-commit"), fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(hooks.join("post-merge.sample"), "#!/bin/sh\n").unwrap();
        fs::write(hooks.join("notas.txt"), "no ejecutable").unwrap();
        for (k, v) in [
            ("filter.lfs.clean", "programa-limpieza %f"),
            ("credential.helper", "!ayudante-trampa"),
            ("core.sshCommand", "ssh-trampa"),
            ("diff.bin.textconv", "convertidor"),
            ("alias.st", "status"),
            ("includeIf.onbranch:main.path", "rama.config"),
        ] {
            assert!(command(&dir, &["config", "--local", k, v]).status.success());
        }
        let review = set_trust(&core, &dir, &json!({"root":dir,"review":true})).unwrap();
        assert_eq!(review["hooks"], json!(["pre-commit"]));
        let keys: Vec<_> = review["programs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["key"].as_str().unwrap().to_owned())
            .collect();
        for key in [
            "filter.lfs.clean",
            "credential.helper",
            "core.sshcommand",
            "diff.bin.textconv",
        ] {
            assert!(keys.iter().any(|k| k == key), "{key}: {keys:?}");
        }
        // Tanatl's own inspection options and harmless aliases are not listed.
        assert!(
            !keys
                .iter()
                .any(|k| k == "core.fsmonitor" || k == "alias.st"),
            "{keys:?}"
        );
        assert_eq!(review["conditional"], true);
        // Without the reviewed listing, or after it changes, nothing is granted.
        assert!(set_trust(
            &core,
            &dir,
            &json!({"root":dir,"enabled":true,"confirmed":true})
        )
        .is_err());
        fs::write(hooks.join("post-checkout"), "#!/bin/sh\n").unwrap();
        fs::set_permissions(
            hooks.join("post-checkout"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        let stale = set_trust(
            &core,
            &dir,
            &json!({"root":dir,"enabled":true,"confirmed":true,"reviewed":review["digest"]}),
        )
        .unwrap_err();
        assert!(stale.contains("cambiaron"), "{stale}");
        assert!(!panel(&core, &dir, true).unwrap()["trusted"]
            .as_bool()
            .unwrap());
        grant(&core, &dir);
        assert!(panel(&core, &dir, true).unwrap()["trusted"]
            .as_bool()
            .unwrap());
    }
    fn op(core: &ExplorerCore, dir: &Path, action: &str, extras: Value) -> Result<Value, String> {
        let state = panel(core, dir, true)?;
        let mut args = json!({"action":action,"confirmed":true,"root":dir,"oid":state["oid"],"branch":state["branch"],"review":state["review"]});
        for (k, v) in extras.as_object().unwrap() {
            args[k] = v.clone();
        }
        operate(core, dir, &args, &AtomicBool::new(false))
    }
    /// Processes in a trace2 event file: argv and the configuration each one saw.
    fn traced(file: &Path) -> Vec<(String, BTreeMap<String, String>)> {
        let mut processes: BTreeMap<String, (String, BTreeMap<String, String>)> = BTreeMap::new();
        for line in fs::read_to_string(file).unwrap().lines() {
            let event: Value = serde_json::from_str(line).unwrap();
            let entry = processes
                .entry(event["sid"].as_str().unwrap().to_owned())
                .or_default();
            match event["event"].as_str() {
                Some("start") => {
                    entry.0 = event["argv"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(" ");
                }
                Some("def_param") => {
                    entry.1.insert(
                        event["param"].as_str().unwrap().to_owned(),
                        event["value"].as_str().unwrap().to_owned(),
                    );
                }
                _ => {}
            }
        }
        processes.into_values().collect()
    }
    /// Waits for `ready` while `task` runs; a task that ends first failed to wait.
    fn wait_until<T: std::fmt::Debug>(
        task: std::thread::ScopedJoinHandle<'_, T>,
        mut ready: impl FnMut() -> bool,
    ) -> std::thread::ScopedJoinHandle<'_, T> {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !ready() {
            if task.is_finished() {
                panic!("terminó sin esperar: {:?}", task.join().unwrap());
            }
            assert!(Instant::now() < deadline, "tiempo agotado");
            std::thread::sleep(Duration::from_millis(20));
        }
        task
    }
    /// A bare repository reached through a local SSH stand-in: clone, pull
    /// and push run for real without a network. In the Light profile Git uses
    /// one thread and bounded caches, and writing the worktree waits for the
    /// local slot that any other analysis would need.
    #[test]
    fn remote_operations_keep_their_local_work_within_the_profile() {
        const TEST: &str = "remote_operations_keep_their_local_work_within_the_profile";
        if !crate::test_support::tools(TEST, &["git", "sh"]) {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path();
        let ok = |dir: &Path, args: &[&str]| {
            let out = command(dir, args);
            assert!(
                out.status.success(),
                "{args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        };
        let identity = [
            "-c",
            "user.name=Autor",
            "-c",
            "user.email=autor@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ];
        let commit = |dir: &Path, message: &str| {
            ok(dir, &[&identity[..], &["commit", "-qam", message]].concat());
        };
        ok(base, &["init", "-q", "--bare", "central.git"]);
        let central = base.join("central.git");
        ok(&central, &["symbolic-ref", "HEAD", "refs/heads/main"]);
        let author = base.join("autor");
        fs::create_dir(&author).unwrap();
        ok(&author, &["init", "-q", "-b", "main"]);
        for i in 0..300 {
            let lines: String = (0..200 + i).map(|n| format!("línea {n}\n")).collect();
            fs::write(author.join(format!("f{i:03}.txt")), lines).unwrap();
        }
        ok(&author, &["add", "."]);
        ok(
            &author,
            &[&identity[..], &["commit", "-qm", "uno"]].concat(),
        );
        for i in 0..300 {
            let path = author.join(format!("f{i:03}.txt"));
            fs::write(&path, fs::read_to_string(&path).unwrap() + "cambio\n").unwrap();
        }
        commit(&author, "dos");
        // Deltas make the receiving side index and resolve them.
        ok(&author, &["repack", "-adfq"]);
        ok(&author, &["push", "-q", central.to_str().unwrap(), "main"]);

        let ssh = base.join("ssh-local");
        fs::write(
            &ssh,
            "#!/bin/sh\n# Runs the remote command here.\nexec sh -c \"$2\"\n",
        )
        .unwrap();
        fs::set_permissions(&ssh, fs::Permissions::from_mode(0o755)).unwrap();
        let trace = base.join("traza.json");
        let env = vec![
            ("GIT_SSH_COMMAND".to_owned(), ssh.display().to_string()),
            ("GIT_SSH_VARIANT".to_owned(), "simple".to_owned()),
            ("GIT_TRACE2_EVENT".to_owned(), trace.display().to_string()),
            (
                "GIT_TRACE2_CONFIG_PARAMS".to_owned(),
                "pack.threads,index.threads,checkout.workers,core.deltaBaseCacheLimit,pack.windowMemory".to_owned(),
            ),
        ];
        let core = ExplorerCore::with_dirs(base.join("home"), base.join("cfg"), base.join("cache"))
            .unwrap();
        core.resources.configure(&json!({"performance":"light"}));
        let budget = core.resources.budget();
        assert_eq!(budget.cpu, 1);
        let workspace = base.join("trabajo");
        fs::create_dir(&workspace).unwrap();
        let url = format!("yo@localhost:{}", central.display());
        let clone = |folder: &str, cancel: &AtomicBool| {
            TEST_ENV.set(env.clone());
            operate(
                &core,
                &workspace,
                &json!({"action":"clone","confirmed":true,"url":url,"folder":folder}),
                cancel,
            )
        };
        let waiting = || core.resources.describe(&workspace)["waiting"] == 1;

        // Downloaded with a network slot; the files wait for the local one.
        let target = workspace.join("copia");
        let held = core.resources.acquire(Priority::Active, &[], None).unwrap();
        std::thread::scope(|scope| {
            let cloning = wait_until(
                scope.spawn(|| clone("copia", &AtomicBool::new(false))),
                waiting,
            );
            assert!(target.join(".git").is_dir());
            assert!(!target.join("f000.txt").exists());
            drop(held);
            cloning.join().unwrap().unwrap();
        });
        assert_eq!(fs::read_dir(&target).unwrap().count(), 301);
        assert!(command(&target, &["status", "--porcelain"])
            .stdout
            .is_empty());

        // Cancelled while waiting: nothing is written and the user is told.
        let held = core.resources.acquire(Priority::Active, &[], None).unwrap();
        let cancel = AtomicBool::new(false);
        let cancelled = std::thread::scope(|scope| {
            let cloning = wait_until(scope.spawn(|| clone("cancelada", &cancel)), waiting);
            cancel.store(true, std::sync::atomic::Ordering::Release);
            cloning.join().unwrap()
        });
        drop(held);
        let error = cancelled.unwrap_err();
        assert!(error.contains("no se extrajeron sus archivos"), "{error}");
        assert!(!workspace.join("cancelada/f000.txt").exists());

        // Pull: the fast-forward that rewrites files waits for the local slot.
        for (k, v) in [
            ("user.name", "Tanatl QA"),
            ("user.email", "qa@example.invalid"),
            ("commit.gpgsign", "false"),
        ] {
            ok(&target, &["config", "--local", k, v]);
        }
        grant(&core, &target);
        fs::write(author.join("f000.txt"), "versión nueva\n").unwrap();
        commit(&author, "tres");
        ok(&author, &["push", "-q", central.to_str().unwrap(), "main"]);
        let held = core.resources.acquire(Priority::Active, &[], None).unwrap();
        std::thread::scope(|scope| {
            let pulling = scope.spawn(|| {
                TEST_ENV.set(env.clone());
                op(&core, &target, "pull", json!({"remote":"origin"}))
            });
            let pulling = wait_until(pulling, || core.resources.describe(&target)["waiting"] == 1);
            assert_ne!(
                fs::read_to_string(target.join("f000.txt")).unwrap(),
                "versión nueva\n"
            );
            drop(held);
            pulling.join().unwrap().unwrap();
        });
        assert_eq!(
            fs::read_to_string(target.join("f000.txt")).unwrap(),
            "versión nueva\n"
        );

        // Push compresses what it sends within the same limits.
        fs::write(target.join("nuevo.txt"), "desde la copia\n").unwrap();
        ok(&target, &["add", "nuevo.txt"]);
        ok(&target, &["commit", "-qm", "cuatro"]);
        TEST_ENV.set(env.clone());
        op(&core, &target, "push", json!({"remote":"origin"})).unwrap();
        TEST_ENV.set(Vec::new());
        let pushed = command(&central, &["log", "-1", "--format=%s", "main"]).stdout;
        assert_eq!(String::from_utf8_lossy(&pushed).trim(), "cuatro");

        // Every local Git process saw the Light profile's limits. The remote
        // side (the stand-in server) runs with its own configuration.
        let processes = traced(&trace);
        let with = |name: &str| {
            processes
                .iter()
                .filter(|(argv, params)| argv.contains(name) && !params.is_empty())
                .collect::<Vec<_>>()
        };
        for name in ["index-pack", " checkout", "merge", "pack-objects"] {
            let seen = with(name);
            assert!(!seen.is_empty(), "{name}: {processes:?}");
            for (argv, params) in seen {
                assert_eq!(
                    params.get("pack.threads").map(String::as_str),
                    Some("1"),
                    "{argv}"
                );
                assert_eq!(
                    params.get("checkout.workers").map(String::as_str),
                    Some("1"),
                    "{argv}"
                );
                assert_eq!(
                    params.get("core.deltabasecachelimit").map(String::as_str),
                    Some("32m"),
                    "{argv}"
                );
                assert_eq!(
                    params.get("pack.windowmemory").map(String::as_str),
                    Some("32m"),
                    "{argv}"
                );
            }
        }

        // And ran at a lower CPU priority than the explorer.
        let nice = |stat: &str| -> i32 {
            stat.rsplit_once(") ")
                .unwrap()
                .1
                .split(' ')
                .nth(16)
                .unwrap()
                .parse()
                .unwrap()
        };
        let own = nice(&fs::read_to_string("/proc/self/stat").unwrap());
        let child = bounded(
            &target,
            &["-c", "alias.prioridad=!cat /proc/self/stat", "prioridad"],
            &AtomicBool::new(false),
            Invocation::Local,
            &budget,
        )
        .unwrap();
        assert_eq!(nice(&String::from_utf8_lossy(&child)), (own + 5).min(19));
    }
    #[test]
    fn trust_is_explicit_session_bound_and_sensitive_to_configuration_changes() {
        let (temp, core, dir) = setup();
        fs::write(dir.join("sample.txt"), "fixture").unwrap();
        assert!(!panel(&core, &dir, true).unwrap()["trusted"]
            .as_bool()
            .unwrap());
        assert!(op(
            &core,
            &dir,
            "stage",
            json!({"file":"sample.txt","kind":"new","xy":""})
        )
        .is_err());
        assert!(set_trust(&core, &dir, &json!({"root":dir,"enabled":true})).is_err());
        grant(&core, &dir);
        assert!(panel(&core, &dir, false).unwrap()["trusted"]
            .as_bool()
            .unwrap());
        assert!(command(
            &dir,
            &["config", "--local", "core.hooksPath", "hooks-revisados"]
        )
        .status
        .success());
        assert_eq!(panel(&core, &dir, false).unwrap()["trusted"], false);
        grant(&core, &dir);
        let second = ExplorerCore::with_dirs(
            temp.path().join("home"),
            temp.path().join("cfg-b"),
            temp.path().join("cache-b"),
        )
        .unwrap();
        assert_eq!(panel(&second, &dir, true).unwrap()["trusted"], false);
        set_trust(&core, &dir, &json!({"root":dir,"enabled":false})).unwrap();
        assert_eq!(panel(&core, &dir, true).unwrap()["trusted"], false);
    }

    #[test]
    fn inspection_disables_configured_programs_and_rejects_unrepresentable_roots() {
        use std::os::unix::ffi::OsStrExt;

        let (temp, core, dir) = setup();
        for key in ["core.fsmonitor", "log.showSignature"] {
            assert_eq!(read(&dir, &["config", "--get", key]).unwrap(), b"false\n");
        }

        let moved = temp.path().join(std::ffi::OsStr::from_bytes(b"repo-\xff"));
        fs::rename(&dir, &moved).unwrap();
        assert!(panel(&core, &moved, true).unwrap_err().contains("UTF-8"));
    }

    // H2 (auditoría 2026-12-07): sin autorización, ninguna ruta del panel puede
    // ejecutar programas configurados por el repositorio.
    #[test]
    fn untrusted_inspection_never_runs_repository_programs() {
        use std::os::unix::fs::PermissionsExt;
        let (temp, core, dir) = setup();
        let marks = temp.path().join("marks");
        fs::create_dir(&marks).unwrap();
        fs::write(dir.join("tracked.txt"), "uno\n").unwrap();
        fs::write(dir.join("staged.txt"), "dos\n").unwrap();
        assert!(command(&dir, &["add", "tracked.txt"]).status.success());
        assert!(command(&dir, &["commit", "-qm", "inicial"])
            .status
            .success());
        assert!(command(&dir, &["add", "staged.txt"]).status.success());
        let head = String::from_utf8(command(&dir, &["rev-parse", "HEAD"]).stdout).unwrap();
        let head = head.trim();
        let trap = |name: &str| {
            let script = temp.path().join(format!("trap-{name}"));
            fs::write(
                &script,
                format!("#!/bin/sh\ntouch '{}'\ncat\n", marks.join(name).display()),
            )
            .unwrap();
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
            script.display().to_string()
        };
        let custom_hooks = temp.path().join("custom-hooks");
        for hooks in [dir.join(".git/hooks"), custom_hooks.clone()] {
            fs::create_dir_all(&hooks).unwrap();
            for hook in [
                "pre-commit",
                "post-checkout",
                "post-index-change",
                "reference-transaction",
                "fsmonitor-watchman",
                "pre-auto-gc",
                "post-rewrite",
            ] {
                fs::copy(trap(&format!("hook-{hook}")), hooks.join(hook)).unwrap();
            }
        }
        let hooks_path = custom_hooks.display().to_string();
        let credential = format!("!{}", trap("credential"));
        for (key, value) in [
            ("core.hooksPath", hooks_path.as_str()),
            ("core.fsmonitor", &trap("fsmonitor")),
            ("filter.trap.clean", &trap("clean")),
            ("filter.trap.smudge", &trap("smudge")),
            ("filter.trap.process", &trap("process")),
            ("diff.trap.textconv", &trap("textconv")),
            ("diff.trap.command", &trap("diff-command")),
            ("diff.external", &trap("diff-external")),
            ("core.pager", &trap("pager")),
            ("pager.log", &trap("pager-log")),
            ("gpg.program", &trap("gpg")),
            ("gpg.ssh.program", &trap("gpg-ssh")),
            ("log.showSignature", "true"),
            ("core.alternateRefsCommand", &trap("alternate-refs")),
            ("core.sshCommand", &trap("ssh")),
            ("credential.helper", credential.as_str()),
            ("core.editor", &trap("editor")),
            ("sequence.editor", &trap("sequence-editor")),
        ] {
            assert!(command(&dir, &["config", "--local", key, value])
                .status
                .success());
        }
        fs::write(dir.join(".gitattributes"), "* filter=trap diff=trap\n").unwrap();
        // Same size: Git must hash the file (through the filter) to compare it.
        fs::write(dir.join("tracked.txt"), "UNO\n").unwrap();
        fs::write(dir.join("untracked.txt"), "nuevo\n").unwrap();

        assert!(!trust::granted(&core, &dir));
        let state = panel(&core, &dir, true).unwrap();
        assert_eq!(state["trusted"], false);
        assert_eq!(state["commits"].as_array().unwrap().len(), 1);
        assert!(short_status(&core, &dir).unwrap()["text"]
            .as_str()
            .unwrap()
            .contains("inspección de referencias"));
        for view in [
            json!({"view":"visual","file":"tracked.txt"}),
            json!({"view":"commit","oid":head}),
            json!({"view":"staged","file":"staged.txt"}),
            json!({"view":"commitDiff","oid":head,"file":"tracked.txt"}),
        ] {
            detail(&core, &dir, &view).unwrap();
        }
        assert!(detail(&core, &dir, &json!({"view":"diff","file":"tracked.txt"})).is_err());
        assert!(op(
            &core,
            &dir,
            "stage",
            json!({"file":"tracked.txt","kind":"tracked","xy":".M"})
        )
        .is_err());
        let ran: Vec<_> = fs::read_dir(&marks)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert!(ran.is_empty(), "programas ejecutados: {ran:?}");

        // The traps are live: an ordinary `git status` runs the configured filter
        // (the long-running `process` driver takes precedence over `clean`).
        command(&dir, &["status", "--porcelain"]);
        assert!(["process", "clean", "fsmonitor"]
            .iter()
            .any(|mark| marks.join(mark).exists()));
    }

    #[test]
    fn staged_index_working_tree_commits_stash_and_offline_remote() {
        let (_tmp, core, dir) = setup();
        grant(&core, &dir);
        let file = "informe [1].txt";
        fs::write(dir.join(file), "uno\n").unwrap();
        op(
            &core,
            &dir,
            "stage",
            json!({"file":file,"kind":"new","xy":""}),
        )
        .unwrap();
        op(
            &core,
            &dir,
            "unstage",
            json!({"file":file,"kind":"tracked","xy":"A."}),
        )
        .unwrap();
        op(
            &core,
            &dir,
            "stage",
            json!({"file":file,"kind":"new","xy":""}),
        )
        .unwrap();
        op(&core, &dir, "commit", json!({"message":"Primer informe"})).unwrap();
        let view = panel(&core, &dir, true).unwrap();
        assert_eq!(view["dirty"], false);
        assert_eq!(view["commits"][0][1], "Tanatl QA");
        assert_eq!(
            detail(&core, &dir, &json!({"view":"commit","oid":view["oid"]})).unwrap()["files"],
            json!([file])
        );
        op(&core, &dir, "branch", json!({"value":"revision"})).unwrap();
        fs::write(dir.join(file), "dos\n").unwrap();
        assert!(op(&core, &dir, "switch", json!({"value":"revision"})).is_err());
        assert!(
            detail(&core, &dir, &json!({"view":"visual","file":file})).unwrap()["rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["kind"] == "changed")
        );
        op(
            &core,
            &dir,
            "stash",
            json!({"message":"Cambios conservados"}),
        )
        .unwrap();
        let view = panel(&core, &dir, true).unwrap();
        let stash = &view["stashes"][0][1];
        assert!(oid(stash.as_str().unwrap()));
        op(&core, &dir, "switch", json!({"value":"revision"})).unwrap();
        op(&core, &dir, "apply", json!({"value":stash})).unwrap();
        assert_eq!(fs::read_to_string(dir.join(file)).unwrap(), "dos\n");
        assert!(op(&core, &dir, "apply", json!({"value":stash})).is_err());
        assert!(command(
            &dir,
            &["remote", "add", "offline", "ssh://localhost:1/unavailable"]
        )
        .status
        .success());
        assert!(!trust::granted(&core, &dir));
        grant(&core, &dir);
        assert!(op(&core, &dir, "fetch", json!({"remote":"offline"})).is_err());
        assert_eq!(fs::read_to_string(dir.join(file)).unwrap(), "dos\n");
    }
    #[test]
    fn merge_conflict_and_old_index_are_detected_before_writes() {
        let (_tmp, core, dir) = setup();
        grant(&core, &dir);
        fs::write(dir.join("x"), "base").unwrap();
        assert!(command(&dir, &["add", "x"]).status.success());
        assert!(command(&dir, &["commit", "-m", "base"]).status.success());
        let main = panel(&core, &dir, true).unwrap()["branch"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(command(&dir, &["switch", "-c", "other"]).status.success());
        fs::write(dir.join("x"), "other").unwrap();
        assert!(command(&dir, &["commit", "-am", "other"]).status.success());
        assert!(command(&dir, &["switch", &main]).status.success());
        fs::write(dir.join("x"), "main").unwrap();
        assert!(command(&dir, &["add", "x"]).status.success());
        let previous = panel(&core, &dir, true).unwrap();
        fs::write(dir.join("x"), "main2").unwrap();
        assert!(command(&dir, &["add", "x"]).status.success());
        assert!(operate(&core,&dir,&json!({"action":"commit","confirmed":true,"root":dir,"branch":main,"oid":previous["oid"],"review":previous["review"],"message":"stale"}),&AtomicBool::new(false)).is_err());
        assert!(command(&dir, &["commit", "-m", "main"]).status.success());
        assert!(!command(&dir, &["merge", "other"]).status.success());
        let v = panel(&core, &dir, true).unwrap();
        assert_eq!(v["conflicts"], true);
        assert_eq!(v["rows"][0]["kind"], "conflict");
        assert!(op(&core, &dir, "commit", json!({"message":"unresolved"})).is_err());
    }
}
