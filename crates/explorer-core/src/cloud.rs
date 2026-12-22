mod auth;
mod backups;
use crate::{storage, string_arg, ExplorerCore};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    io::{self, Read},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Default)]
pub(crate) struct State {
    config: Option<PathBuf>,
    login: std::sync::Mutex<Option<auth::Login>>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pair {
    id: String,
    account: String,
    provider: String,
    remote: String,
    local: PathBuf,
    device: u64,
    inode: u64,
    automatic: bool,
    last_attempt: i64,
    last_success: i64,
    error: String,
    #[serde(default = "backups::retention_days")]
    retention_days: u32,
    #[serde(default = "backups::limit_mb")]
    backup_limit_mb: u64,
    /// Warning that does not stop synchronizing, such as backups above the limit.
    #[serde(default)]
    notice: String,
}

fn root(core: &ExplorerCore) -> PathBuf {
    core.config_dir.join("cloud")
}
fn lock_file(path: &Path) -> Result<fs::File, String> {
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(path)
        .map_err(|e| e.to_string())
}
fn registry(core: &ExplorerCore) -> Result<fs::File, String> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(root(core))
        .map_err(|e| e.to_string())?;
    let file = lock_file(&root(core).join("folders.lock"))?;
    file.lock().map_err(|e| e.to_string())?;
    Ok(file)
}
fn lease(core: &ExplorerCore, id: &str) -> Result<Option<fs::File>, String> {
    if id.is_empty() || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
        return Err("Identificador de carpeta inválido.".into());
    }
    let file = lock_file(&root(core).join(format!("{id}.lock")))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(e)) => Err(e.to_string()),
    }
}
const DISABLED: &str = "Activa la sincronización en la nube en Ajustes de Tanatl.";
fn enabled(core: &ExplorerCore) -> Result<bool, String> {
    Ok(storage::load(&root(core), "preferences", Value::Null)?["enabled"] == true)
}
fn require_enabled(core: &ExplorerCore) -> Result<(), String> {
    if enabled(core)? {
        Ok(())
    } else {
        Err(DISABLED.into())
    }
}
fn set_enabled(core: &ExplorerCore, args: &[Value]) -> Result<Value, String> {
    let enabled = args
        .first()
        .and_then(Value::as_bool)
        .ok_or("Indica si la nube está activada.")?;
    let _guard = registry(core)?;
    let result = storage::save(&root(core), "preferences", &json!({"enabled":enabled}))?;
    if !enabled {
        *core.cloud.login.lock().unwrap() = None;
    }
    Ok(result)
}
fn pairs(core: &ExplorerCore) -> Result<Vec<Pair>, String> {
    serde_json::from_value(storage::load(&root(core), "folders", json!([]))?)
        .map_err(|_| "No se pudieron leer las carpetas de Nube.".into())
}
fn save(core: &ExplorerCore, all: &[Pair]) -> Result<(), String> {
    fs::create_dir_all(root(core)).map_err(|e| e.to_string())?;
    storage::save(&root(core), "folders", &json!(all)).map(|_| ())
}
fn rclone(core: &ExplorerCore) -> Command {
    let mut c = Command::new("rclone");
    if let Some(config) = &core.cloud.config {
        c.arg("--config").arg(config);
    }
    c.args([
        "--ask-password=false",
        "--contimeout",
        "10s",
        "--timeout",
        "1m",
        "--retries",
        "1",
        "--low-level-retries",
        "2",
    ])
    .stdin(Stdio::null());
    c
}
fn read_output(mut stream: impl Read, limit: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    stream
        .by_ref()
        .take((limit + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        io::copy(&mut stream, &mut io::sink())?;
    }
    Ok(bytes)
}
fn execute(c: Command) -> Result<Vec<u8>, String> {
    execute_with(c, 64 * 1024).map(|(stdout, _)| stdout)
}
/// bisync writes its JSON log to stderr; it is kept up to `log_limit` bytes.
const LOG_LIMIT: usize = 8 * 1024 * 1024;
fn execute_with(mut c: Command, log_limit: usize) -> Result<(Vec<u8>, Vec<u8>), String> {
    let mut child = c
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                "Instala rclone para conectar Google Drive o Nextcloud.".to_owned()
            } else {
                e.to_string()
            }
        })?;
    const LIMIT: usize = 12 * 1024 * 1024;
    let (stdout, stderr) = std::thread::scope(|scope| {
        let err = child.stderr.take().unwrap();
        let reading = scope.spawn(move || read_output(err, log_limit));
        let stdout = read_output(child.stdout.take().unwrap(), LIMIT);
        (stdout, reading.join().expect("stderr reader"))
    });
    let status = child.wait().map_err(|e| e.to_string())?;
    let stdout = stdout.map_err(|e| e.to_string())?;
    let stderr = stderr.map_err(|e| e.to_string())?;
    if status.success() {
        return if stdout.len() <= LIMIT {
            Ok((stdout, stderr))
        } else {
            Err("La lista de la nube es demasiado grande para mostrarla.".into())
        };
    }
    // Upstream diagnostics may contain remote URLs and user data. Return only known categories.
    let err = String::from_utf8_lossy(&stderr).to_lowercase();
    let msg = if err.contains("unknown flag") {
        "Actualiza rclone para usar las opciones de sincronización de Tanatl."
    } else if err.contains("--max-delete") || err.contains("too many deletes") {
        "Se detuvo la sincronización por la cantidad de archivos que se eliminarían. Revisa ambas carpetas."
    } else if err.contains("safety abort") {
        "Se detuvo la sincronización porque cambiaron todos los archivos de un lado. Revisa ambas carpetas."
    } else if err.contains("cannot find prior") {
        "No se puede reanudar: falta el historial de la última sincronización completa. Revisa ambas carpetas y vuelve a vincularlas para empezar de nuevo."
    } else if err.contains("must run --resync") {
        // With `--recover`, the next run can usually resume from older listings.
        "La sincronización se detuvo sin terminar. Revisa ambas carpetas y vuelve a sincronizar manualmente para reanudarla."
    } else if err.contains("401") || err.contains("403") || err.contains("invalid_grant") {
        "El servicio rechazó el acceso. Revisa la autorización de la cuenta en rclone."
    } else if err.contains("support about") {
        "Este servicio no informa cuánto espacio tiene disponible."
    } else if err.contains("lock file") {
        "Hay una sincronización pendiente para estas carpetas. Espera antes de reintentar."
    } else if err.contains("password") && err.contains("config") {
        "Desbloquea tu configuración de rclone antes de usar Nube."
    } else {
        "rclone no pudo completar la operación. Revisa la conexión, los permisos y la carpeta remota."
    };
    Err(msg.into())
}
fn safe_name(n: &str) -> bool {
    !n.trim().is_empty()
        && !n.starts_with('-')
        && !n
            .chars()
            .any(|c| c.is_control() || matches!(c, ':' | '/' | '\\' | ','))
}
fn account_list(core: &ExplorerCore) -> Result<Vec<Value>, String> {
    let mut c = rclone(core);
    c.args(["listremotes", "--json"]);
    let rows: Vec<Value> = serde_json::from_slice(&execute(c)?)
        .map_err(|_| "rclone no devolvió una lista de cuentas válida.")?;
    let mut accounts: Vec<_> = rows
        .into_iter()
        .filter_map(|v| {
            let n = v["name"].as_str()?;
            let t = v["type"].as_str()?;
            (safe_name(n) && matches!(t, "drive" | "webdav"))
                .then(|| json!({"name":n,"provider":t}))
        })
        .collect();
    for (name, provider) in auth::profiles(core)? {
        accounts.retain(|item| item["name"] != name);
        accounts.push(json!({"name":name,"provider":provider}));
    }
    Ok(accounts)
}
fn provider(core: &ExplorerCore, name: &str) -> Result<String, String> {
    account_list(core)?
        .into_iter()
        .find(|a| a["name"] == name)
        .and_then(|a| a["provider"].as_str().map(str::to_owned))
        .ok_or("La cuenta ya no está disponible en rclone.".into())
}
fn remote_path(v: &Value) -> Result<&str, String> {
    let s = v.as_str().ok_or("Indica una carpeta remota.")?;
    if !s.is_empty()
        && (s.chars().any(char::is_control)
            || s.split('/').any(|p| p.is_empty() || p == ".." || p == "."))
    {
        return Err("La carpeta remota debe ser relativa a la cuenta.".into());
    }
    Ok(s)
}
fn flags(c: &mut Command, provider: &str) {
    if provider == "drive" {
        c.args(["--drive-skip-gdocs", "--drive-skip-shortcuts"]);
    }
}
fn location(account: &str, path: &str) -> String {
    format!("{account}:{path}")
}
fn folder_list(core: &ExplorerCore, args: &[Value]) -> Result<Value, String> {
    let account = string_arg(args, 0)?;
    let path = remote_path(args.get(1).ok_or("Falta la ruta.")?)?;
    let mut c = auth::account_command(core, account)?;
    flags(&mut c, &provider(core, account)?);
    c.args([
        "lsjson",
        "--dirs-only",
        "--no-modtime",
        "--no-mimetype",
        "--",
    ])
    .arg(location(account, path));
    let entries: Vec<Value> =
        serde_json::from_slice(&execute(c)?).map_err(|_| "No se pudieron leer las subcarpetas.")?;
    let mut folders: Vec<_> = entries
        .iter()
        .filter_map(|e| e["Name"].as_str())
        .filter(|n| !n.is_empty() && !n.contains('/') && remote_path(&json!(n)).is_ok())
        .collect();
    folders.sort_unstable();
    folders.dedup();
    Ok(json!({"ok":1,"folders":folders}))
}

/// Quota of an account. Fields the service does not report are null: Nextcloud
/// accounts without a limit, for example, have no total.
fn usage(core: &ExplorerCore, account: &str) -> Result<Value, String> {
    let kind = provider(core, account)?;
    let mut c = auth::account_command(core, account)?;
    c.args(["--timeout", "20s", "about", "--json", "--"])
        .arg(location(account, ""));
    let reply: Value = serde_json::from_slice(&execute(c)?)
        .map_err(|_| "rclone no devolvió el espacio de la cuenta.")?;
    let mut result = quota(&reply);
    result["account"] = json!(account);
    result["provider"] = json!(kind);
    Ok(result)
}
/// Services omit what they do not measure: absent is `null`, never zero.
fn quota(quota: &Value) -> Value {
    let bytes = |key: &str| quota[key].as_u64();
    let (used, free) = (bytes("used"), bytes("free"));
    let total = bytes("total").or_else(|| Some(used?.saturating_add(free?)));
    json!({"ok":1,"total":total,"used":used,"free":free,"trashed":bytes("trashed")})
}

fn overlaps(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}
fn add(core: &ExplorerCore, args: &[Value]) -> Result<Value, String> {
    let account = string_arg(args, 0)?;
    let remote = remote_path(args.get(1).ok_or("Falta la carpeta remota.")?)?;
    let provider = provider(core, account)?;
    let src = Path::new(string_arg(args, 2)?);
    if !src.is_absolute() {
        return Err("Elige una carpeta local.".into());
    }
    let local = fs::canonicalize(src).map_err(|_| "La carpeta local no está disponible.")?;
    let meta = fs::metadata(&local).map_err(|e| e.to_string())?;
    if !meta.is_dir()
        || core.home_dir.starts_with(&local)
        || [&core.config_dir, &core.cache_dir]
            .iter()
            .any(|p| overlaps(&local, p))
        || [".ssh", ".gnupg", ".config", ".local/share/keyrings"]
            .iter()
            .any(|p| overlaps(&local, &core.home_dir.join(p)))
    {
        return Err("Elige una carpeta de archivos distinta de las carpetas de configuración o del sistema.".into());
    }
    let _guard = registry(core)?;
    let mut all = pairs(core)?;
    require_enabled(core)?;
    if all.iter().any(|p| {
        overlaps(&p.local, &local)
            || (p.account == account && overlaps(Path::new(&p.remote), Path::new(remote)))
    }) {
        return Err("Ya hay una sincronización que incluye esa carpeta local o remota.".into());
    }
    fs::create_dir_all(root(core)).map_err(|e| e.to_string())?;
    let work = tempfile::Builder::new()
        .prefix("sync-")
        .tempdir_in(root(core))
        .map_err(|e| e.to_string())?;
    let id = work
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();
    all.push(Pair {
        id: id.clone(),
        account: account.into(),
        provider,
        remote: remote.into(),
        local,
        device: meta.dev(),
        inode: meta.ino(),
        automatic: false,
        last_attempt: 0,
        last_success: 0,
        error: String::new(),
        retention_days: backups::RETENTION_DAYS,
        backup_limit_mb: backups::LIMIT_MB,
        notice: String::new(),
    });
    save(core, &all)?;
    let _ = work.keep();
    Ok(json!({"ok":1,"id":id}))
}
/// Checks that both folders are still the linked ones; returns the remote.
fn verified(core: &ExplorerCore, p: &Pair) -> Result<String, String> {
    let meta = fs::metadata(&p.local).map_err(|_| "La carpeta local no está disponible.")?;
    if meta.dev() != p.device
        || meta.ino() != p.inode
        || fs::canonicalize(&p.local).ok().as_ref() != Some(&p.local)
    {
        return Err("La carpeta local fue reemplazada o desmontada. Revisa su ubicación.".into());
    }
    if provider(core, &p.account)? != p.provider {
        return Err("Cambió el tipo de cuenta. Revisa el vínculo.".into());
    }
    let remote = location(&p.account, &p.remote);
    let mut stat = auth::account_command(core, &p.account)?;
    flags(&mut stat, &p.provider);
    stat.args(["lsjson", "--stat", "--no-modtime", "--no-mimetype", "--"])
        .arg(&remote);
    let info: Value = serde_json::from_slice(&execute(stat)?)
        .map_err(|_| "No se pudo verificar la carpeta remota.")?;
    if info["IsDir"] != true {
        return Err("La carpeta remota ya no está disponible.".into());
    }
    Ok(remote)
}
/// Temporary file rclone writes before renaming it into place. One left by an
/// interrupted run would otherwise be synchronized as a new file.
const PARTIAL: &str = "*.[0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f].partial";
/// rclone keeps its lock after being killed, and refuses every run until the
/// lock expires. Callers hold the pair's lease, so no other run of this app
/// is active: a lock whose process is no longer rclone is stale. A lock of a
/// running rclone, or one that cannot be checked, is kept.
fn release_stale_locks(work: &Path) {
    for entry in fs::read_dir(work).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "lck") {
            continue;
        }
        let Some(pid) = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|lock| lock["PID"].as_str()?.parse::<u32>().ok())
        else {
            continue;
        };
        let stale = match fs::read(format!("/proc/{pid}/cmdline")) {
            Ok(cmd) => !cmd.windows(6).any(|w| w == b"rclone"),
            Err(e) => e.kind() == io::ErrorKind::NotFound,
        };
        if stale {
            let _ = fs::remove_file(&path);
        }
    }
}
fn bisync(core: &ExplorerCore, p: &Pair, work: &Path) -> Result<Command, String> {
    release_stale_locks(work);
    let mut c = auth::account_command(core, &p.account)?;
    flags(&mut c, &p.provider);
    // `-v`: real runs log their per-file differences at the info level.
    c.args([
        "--use-json-log",
        "--color",
        "NEVER",
        "-v",
        "bisync",
        "--workdir",
    ])
    .arg(work)
    .args([
        "--max-lock",
        "5m",
        "--resilient",
        "--recover",
        "--max-delete",
        "50",
        "--create-empty-src-dirs",
        "--conflict-resolve",
        "none",
        "--conflict-loser",
        "num",
        "--exclude",
        PARTIAL,
    ]);
    Ok(c)
}
/// What the next synchronization would delete or replace, without changing
/// either side. Only for folders already synchronized once.
fn preview_pair(core: &ExplorerCore, p: &Pair) -> Result<backups::Plan, String> {
    if p.last_success == 0 {
        return Err("La primera sincronización conserva las versiones de la nube y guarda en una copia los archivos locales que reemplace.".into());
    }
    let remote = verified(core, p)?;
    let mut c = bisync(core, p, &root(core).join(&p.id))?;
    c.arg("--dry-run")
        .arg("--")
        .arg(&p.local)
        .arg(&remote)
        .stdout(Stdio::null());
    let (_, log) = execute_with(c, LOG_LIMIT)?;
    Ok(backups::plan(&log, log.len() > LOG_LIMIT))
}
struct Outcome {
    plan: backups::Plan,
    backup: Option<String>,
}
#[cfg(test)]
thread_local! {
    /// Test hooks: a backup folder rclone cannot write, and a throttled run
    /// that can be interrupted.
    static READ_ONLY_BACKUP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static SLOW_RUN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Changes the folders after the last dry run, before the run itself.
    static BEFORE_RUN: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}
fn run_once(core: &ExplorerCore, p: &Pair) -> Result<Outcome, (String, Option<String>)> {
    let remote = verified(core, p).map_err(|e| (e, None))?;
    let work = root(core).join(&p.id);
    let backup = backups::create(&work, Utc::now()).map_err(|e| (e, None))?;
    #[cfg(test)]
    if READ_ONLY_BACKUP.get() {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&backup, fs::Permissions::from_mode(0o555)).unwrap();
    }
    let mut c = bisync(core, p, &work).map_err(|e| (e, None))?;
    #[cfg(test)]
    if SLOW_RUN.get() {
        c.args(["--bwlimit", "256k"]);
    }
    if p.last_success == 0 {
        c.args(["--resync-mode", "path2"]);
    }
    // Every run keeps the local versions it replaces or deletes.
    c.arg("--backup-dir1").arg(&backup);
    c.arg("--").arg(&p.local).arg(&remote).stdout(Stdio::null());
    let result = execute_with(c, LOG_LIMIT);
    // A failed run may already have moved files: its backup is kept too.
    let kept = backups::keep_if_used(&backup);
    match result {
        Ok((_, log)) => Ok(Outcome {
            plan: backups::plan(&log, log.len() > LOG_LIMIT),
            backup: kept,
        }),
        Err(error) => Err((error, kept)),
    }
}
/// Whether bisync's last run finished. It writes `.lst-new` listings while
/// it runs, and after a critical error it renames the listings of the last
/// finished run (`.lst`). With `--recover` the next run then starts from older
/// listings, and a dry run does not anticipate what it will change.
fn finished(work: &Path) -> bool {
    let names: Vec<String> = fs::read_dir(work)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    let has = |suffix: &str| names.iter().any(|name| name.ends_with(suffix));
    has(".path1.lst") && has(".path2.lst") && !has(".lst-new")
}
const UNFINISHED: &str = "La sincronización anterior no terminó y la simulación no puede anticipar qué cambiará al reanudarla. Sincroniza manualmente para revisarla; la automática seguirá detenida hasta entonces.";
const RESUME: &str = "La sincronización anterior no terminó. Al reanudarla se aplicarán los cambios pendientes desde la última sincronización completa, y la simulación no puede mostrarlos con certeza.";
/// Whether a later run may start, decided right before it.
enum Gate {
    /// Runs; the plan it is expected to follow, if a dry run can know it.
    Run(Option<backups::Plan>),
    /// Automatic run that would need the user: above the mass deletion
    /// limit, or resuming a run that did not finish.
    Blocked(String, Option<backups::Plan>),
    /// Manual run that would delete or replace files the user has not seen,
    /// or would resume a run that did not finish (no plan).
    Replan(Option<backups::Plan>),
    Failed(String),
}
/// An automatic run proceeds below the mass deletion limit. A manual one
/// proceeds only if every deletion and replacement was in the plan approved
/// with `approval`, the token of what the user confirmed: the folders may have
/// changed since. Resuming an unfinished run cannot be simulated, so it never
/// runs unattended and a manual one needs that specific confirmation.
fn authorize(
    core: &ExplorerCore,
    p: &Pair,
    work: &Path,
    automatic: bool,
    approval: Option<&str>,
) -> Gate {
    let approved = backups::approved(work, approval);
    if !finished(work) {
        return if automatic {
            Gate::Blocked(UNFINISHED.into(), None)
        } else if approved == Some(backups::Approval::Unverified) {
            Gate::Run(None)
        } else {
            Gate::Replan(None)
        };
    }
    let plan = match preview_pair(core, p) {
        Ok(plan) => plan,
        Err(error) => return Gate::Failed(error),
    };
    if automatic {
        return if plan.massive() {
            Gate::Blocked(mass_deletion(&plan), Some(plan))
        } else {
            Gate::Run(Some(plan))
        };
    }
    let seen = match &approved {
        Some(backups::Approval::Plan(seen)) => Some(seen),
        _ => None,
    };
    if plan.beyond(seen).is_empty() {
        Gate::Run(Some(plan))
    } else {
        Gate::Replan(Some(plan))
    }
}
fn mass_deletion(plan: &backups::Plan) -> String {
    format!(
        "Se detuvo la sincronización: eliminaría {}{} archivos. Revisa la simulación en Nube y confírmala si es correcta.",
        if plan.truncated { "más de " } else { "" },
        plan.deleted()
    )
}
fn run(core: &ExplorerCore, args: &[Value]) -> Result<Value, String> {
    let id = string_arg(args, 0)?;
    let automatic = args.get(1) == Some(&Value::Bool(true));
    // Token of the dry run the user saw and accepted.
    let approval = args.get(2).and_then(Value::as_str);
    let now = Utc::now().timestamp();
    let (p, _lease) = {
        let _guard = registry(core)?;
        if !enabled(core)? {
            return if automatic {
                Ok(json!({"ok":1,"skipped":true}))
            } else {
                Err(DISABLED.into())
            };
        }
        let mut all = pairs(core)?;
        let p = all
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or("Esta carpeta ya no está vinculada.")?;
        if automatic && (!p.automatic || p.last_success == 0 || now - p.last_attempt < 900) {
            return Ok(json!({"ok":1,"skipped":true}));
        }
        let guard = lease(core, id)?.ok_or("La carpeta ya se está sincronizando.")?;
        p.last_attempt = now;
        let copy = p.clone();
        save(core, &all)?;
        (copy, guard)
    };
    let work = root(core).join(&p.id);
    let mode = if p.last_success == 0 {
        "initial"
    } else if automatic {
        "automatic"
    } else {
        "manual"
    };
    let mut entry = json!({"time":now,"mode":mode});
    // Every later run is simulated right before it executes.
    let gate = if p.last_success == 0 {
        None
    } else {
        Some(authorize(core, &p, &work, automatic, approval))
    };
    let mut expected = None;
    let result = match gate {
        Some(Gate::Replan(plan)) => {
            // Nothing ran. The user confirms what would happen now.
            let token = backups::remember(&work, plan.as_ref())?;
            let reason = match &plan {
                None => RESUME.into(),
                Some(plan) if plan.massive() => mass_deletion(plan),
                Some(_) if approval.is_some() => {
                    "Las carpetas cambiaron desde la simulación. Revisa los cambios antes de sincronizar."
                        .into()
                }
                Some(_) => "Revisa lo que se eliminará o reemplazará antes de sincronizar.".into(),
            };
            return Ok(json!({"ok":1,"planChanged":true,"reason":reason,
                "plan":plan.as_ref().map(backups::Plan::summary),"unverified":plan.is_none(),"token":token}));
        }
        Some(Gate::Blocked(error, plan)) => {
            entry["result"] = json!("blocked");
            if let Some(plan) = plan {
                entry["plan"] = plan.summary();
            }
            Err(error)
        }
        Some(Gate::Failed(error)) => {
            entry["result"] = json!("error");
            Err(error)
        }
        gate => {
            if let Some(Gate::Run(plan)) = gate {
                expected = plan;
            }
            #[cfg(test)]
            if let Some(change) = BEFORE_RUN.take() {
                change();
            }
            // Without a plan, only the free margin can be checked.
            let room = backups::space(&p.local, &work, &expected.clone().unwrap_or_default());
            match room
                .map_err(|e| (e, None))
                .and_then(|()| run_once(core, &p))
            {
                Ok(outcome) => {
                    entry["result"] = json!("ok");
                    entry["plan"] = outcome.plan.summary();
                    entry["backup"] = json!(outcome.backup);
                    // What the run did, from its own log, against its simulation.
                    if let Some(expected) = &expected {
                        let beyond = outcome.plan.beyond(Some(expected));
                        if !beyond.is_empty() {
                            entry["diverged"] = json!(beyond.len());
                            entry["divergedFiles"] =
                                json!(beyond.iter().take(backups::LISTED).collect::<Vec<_>>());
                        }
                    }
                    Ok(outcome.backup)
                }
                Err((error, backup)) => {
                    entry["result"] = json!("error");
                    entry["backup"] = json!(backup);
                    Err(error)
                }
            }
        }
    };
    // A confirmation approves one run only.
    backups::forget(&work);
    if let Err(error) = &result {
        entry["error"] = json!(error);
    }
    // Retention applies only after a successful run, never to the newest backup.
    let mut notice = String::new();
    if result.is_ok() {
        let all = backups::list(&work);
        let mut pruned = Vec::new();
        for backup in backups::expired(&all, p.retention_days, now) {
            match backups::remove(&backup) {
                Ok(()) => pruned.push(backup.name),
                Err(error) => notice = error,
            }
        }
        if !pruned.is_empty() {
            entry["pruned"] = json!(pruned);
        }
        if let Some(warning) = backups::over_limit(&backups::list(&work), p.backup_limit_mb) {
            notice = warning;
        }
    }
    let recorded = backups::record(&work, entry.clone());
    let _guard = registry(core)?;
    let mut all = pairs(core)?;
    let p = all
        .iter_mut()
        .find(|p| p.id == id)
        .ok_or("Esta carpeta ya no está vinculada.")?;
    match &result {
        Ok(_) => {
            p.last_success = Utc::now().timestamp();
            p.error.clear();
            p.notice = notice;
        }
        Err(e) => p.error = e.clone(),
    }
    // The run changed files its simulation did not show: whatever changed in
    // between, nothing runs unattended until the user reviews it.
    if let Some(count) = entry["diverged"].as_u64() {
        p.automatic = false;
        p.notice = format!(
            "La sincronización cambió {count} archivos que no aparecían en la simulación. Se pausó la sincronización automática de esta carpeta: revisa «Copias e historial» antes de volver a activarla."
        );
    }
    if let Err(error) = recorded {
        p.notice = format!("No se pudo guardar el historial · {error}");
    }
    save(core, &all)?;
    match result {
        Ok(backup) => Ok(json!({"ok":1,"backup":backup,"plan":entry["plan"]})),
        Err(error) if automatic && entry["result"] == "blocked" => {
            Ok(json!({"ok":1,"skipped":true,"blocked":true,"error":error,"plan":entry["plan"]}))
        }
        Err(error) => Err(error),
    }
}
/// Backup, history and dry-run requests for one pair. They wait for no sync:
/// changing backups requires the pair's lease.
fn recovery(core: &ExplorerCore, method: &str, args: &[Value]) -> Result<Value, String> {
    require_enabled(core)?;
    let id = string_arg(args, 0)?;
    let p = {
        let _guard = registry(core)?;
        pairs(core)?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or("Esta carpeta ya no está vinculada.")?
    };
    let work = root(core).join(&p.id);
    match method {
        "cloudHistory" => {
            let mut list = backups::history(&work)?;
            list.reverse();
            Ok(json!({"ok":1,"entries":list}))
        }
        "cloudBackups" => {
            let all = backups::list(&work);
            Ok(
                json!({"ok":1,"backups":all,"totalBytes":backups::total(&all),
                "retentionDays":p.retention_days,"limitMb":p.backup_limit_mb,
                "warning":backups::over_limit(&all, p.backup_limit_mb)}),
            )
        }
        "cloudBackupFiles" => {
            let backup = backups::find(&work, string_arg(args, 1)?)?;
            let files = backups::relative_files(&backup.path, 5000)?;
            Ok(json!({"ok":1,"root":backup.path,"local":p.local,"files":files}))
        }
        _ => {
            let _lease = lease(core, id)?.ok_or("Espera a que termine la sincronización.")?;
            match method {
                "cloudPreview" => {
                    // After an unfinished run a dry run would show too little.
                    let plan = if p.last_success != 0 && !finished(&work) {
                        None
                    } else {
                        Some(preview_pair(core, &p)?)
                    };
                    let token = backups::remember(&work, plan.as_ref())?;
                    Ok(
                        json!({"ok":1,"plan":plan.as_ref().map(backups::Plan::summary),
                        "unverified":plan.is_none(),"token":token}),
                    )
                }
                "cloudBackupDelete" => {
                    let backup = backups::find(&work, string_arg(args, 1)?)?;
                    backups::remove(&backup)?;
                    backups::record(
                        &work,
                        json!({"time":Utc::now().timestamp(),"mode":"manual",
                        "result":"backupDeleted","pruned":[backup.name]}),
                    )?;
                    Ok(json!({"ok":1}))
                }
                // [id, retentionDays, limitMb, apply]: without `apply` only
                // lists the backups the new retention would delete.
                _ => {
                    let days = args
                        .get(1)
                        .and_then(Value::as_u64)
                        .filter(|d| (1..=3650).contains(d))
                        .ok_or("Elige una retención entre 1 y 3650 días.")?
                        as u32;
                    let limit = args
                        .get(2)
                        .and_then(Value::as_u64)
                        .filter(|mb| (1..=1 << 20).contains(mb))
                        .ok_or("Elige un límite entre 1 MB y 1 TB.")?;
                    let now = Utc::now().timestamp();
                    let doomed = backups::expired(&backups::list(&work), days, now);
                    if args.get(3) != Some(&Value::Bool(true)) {
                        return Ok(json!({"ok":1,"prune":doomed}));
                    }
                    let mut pruned = Vec::new();
                    for backup in &doomed {
                        backups::remove(backup)?;
                        pruned.push(backup.name.clone());
                    }
                    if !pruned.is_empty() {
                        backups::record(
                            &work,
                            json!({"time":now,"mode":"manual",
                            "result":"backupDeleted","pruned":pruned}),
                        )?;
                    }
                    let _guard = registry(core)?;
                    let mut all = pairs(core)?;
                    let pair = all
                        .iter_mut()
                        .find(|p| p.id == id)
                        .ok_or("Esta carpeta ya no está vinculada.")?;
                    pair.retention_days = days;
                    pair.backup_limit_mb = limit;
                    pair.notice =
                        backups::over_limit(&backups::list(&work), limit).unwrap_or_default();
                    save(core, &all)?;
                    Ok(json!({"ok":1,"pruned":pruned}))
                }
            }
        }
    }
}
fn edit(core: &ExplorerCore, method: &str, args: &[Value]) -> Result<Value, String> {
    if method == "cloudPairs" && !root(core).try_exists().map_err(|e| e.to_string())? {
        return Ok(json!({"ok":1,"enabled":false,"pairs":[]}));
    }
    let _guard = registry(core)?;
    let mut all = pairs(core)?;
    if method == "cloudPairs" {
        let list: Vec<_> = all
            .iter()
            .map(|p| {
                let mut v = json!(p);
                v["running"] = json!(lease(core, &p.id)?.is_none());
                let all = backups::list(&root(core).join(&p.id));
                v["backupCount"] = json!(all.len());
                v["backupBytes"] = json!(backups::total(&all));
                Ok::<_, String>(v)
            })
            .collect::<Result<_, _>>()?;
        return Ok(json!({"ok":1,"enabled":enabled(core)?,"pairs":list}));
    }
    require_enabled(core)?;
    let id = string_arg(args, 0)?;
    let index = all
        .iter()
        .position(|p| p.id == id)
        .ok_or("Esta carpeta ya no está vinculada.")?;
    if lease(core, id)?.is_none() {
        return Err("Espera a que termine la sincronización.".into());
    }
    if method == "cloudRemove" {
        all.remove(index);
    } else {
        let enabled = args
            .get(1)
            .and_then(Value::as_bool)
            .ok_or("Elige un modo de sincronización.")?;
        if enabled && all[index].last_success == 0 {
            return Err("Completa primero una sincronización manual.".into());
        }
        all[index].automatic = enabled;
    }
    save(core, &all)?;
    Ok(json!({"ok":1}))
}
pub(crate) fn call(
    core: &ExplorerCore,
    method: &str,
    args: &[Value],
) -> Option<Result<Value, String>> {
    // Browsing and the account wizard can invoke rclone before taking a registry lock.
    if matches!(
        method,
        "cloudAccounts"
            | "cloudSetupBegin"
            | "cloudSetup"
            | "cloudFolders"
            | "cloudAdd"
            | "cloudUsage"
    ) {
        if let Err(err) = require_enabled(core) {
            return Some(Err(err));
        }
    }
    Some(match method {
        "cloudSetEnabled" => set_enabled(core, args),
        "cloudAccounts" => account_list(core).map(|accounts| json!({"ok":1,"accounts":accounts})),
        "cloudSetupBegin" => auth::begin(core),
        "cloudSetup" => auth::setup(core, args),
        "cloudSetupCancel" => auth::cancel(core, string_arg(args, 0).unwrap_or("")),
        "cloudFolders" => folder_list(core, args),
        "cloudUsage" => usage(core, string_arg(args, 0).unwrap_or_default()),
        "cloudAdd" => add(core, args),
        "cloudRun" => run(core, args),
        "cloudPairs" | "cloudAutomatic" | "cloudRemove" => edit(core, method, args),
        "cloudPreview" | "cloudHistory" | "cloudBackups" | "cloudBackupFiles"
        | "cloudBackupDelete" | "cloudBackupPolicy" => recovery(core, method, args),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_distinguishes_unknown_from_empty() {
        let full = quota(&json!({"total":15,"used":9,"free":6,"trashed":1}));
        assert_eq!((&full["total"], &full["trashed"]), (&json!(15), &json!(1)));
        // Nextcloud reports used and free; the total follows from both.
        assert_eq!(quota(&json!({"used":9,"free":6}))["total"], 15);
        assert_eq!(quota(&json!({"used":0}))["used"], 0);
        for key in ["total", "used", "free", "trashed"] {
            assert!(quota(&json!({}))[key].is_null(), "{key}");
        }
        assert!(quota(&json!({"used":9}))["total"].is_null());
    }

    #[test]
    fn paths_and_account_names_remain_literal() {
        for invalid in ["/root", "../other", "a/./b", "a//b", "a/", "a\nb"] {
            assert!(remote_path(&json!(invalid)).is_err());
        }
        for valid in ["", "Mi carpeta/Documentos 2026", "Fotos & vídeos"] {
            assert_eq!(remote_path(&json!(valid)).unwrap(), valid);
        }
        for invalid in ["--config", ":local", "drive,token=x", "a/b", ""] {
            assert!(!safe_name(invalid));
        }
        assert!(safe_name("Mi Nextcloud"));
        assert!(overlaps(Path::new(""), Path::new("privado/a")));
        assert!(!overlaps(Path::new("fotos"), Path::new("fotos viejas")));
    }
    #[test]
    fn only_locks_of_finished_rclone_runs_are_released() {
        let tmp = tempfile::tempdir().unwrap();
        let lock = |name: &str, pid: &str| {
            let path = tmp.path().join(name);
            fs::write(&path, json!({"Session":"s","PID":pid}).to_string()).unwrap();
            path
        };
        // Not rclone: the test itself. A PID above the kernel limit never runs.
        let reused = lock("reutilizado.lck", &std::process::id().to_string());
        let gone = lock("terminado.lck", "4194305");
        let unknown = tmp.path().join("ilegible.lck");
        fs::write(&unknown, "no es JSON").unwrap();
        let other = lock("otro.txt", "4194305");
        // argv[0] = rclone without a shell: `exec -a` is a bash extension, and
        // /bin/sh is dash on Debian and Ubuntu (CI), where it fails at once.
        let mut sleeper = {
            use std::os::unix::process::CommandExt;
            Command::new("sleep")
                .arg0("rclone")
                .arg("30")
                .spawn()
                .unwrap()
        };
        let alive = lock("activo.lck", &sleeper.id().to_string());
        std::thread::sleep(std::time::Duration::from_millis(100));
        release_stale_locks(tmp.path());
        let _ = sleeper.kill();
        let _ = sleeper.wait();
        assert!(!reused.exists() && !gone.exists());
        assert!(unknown.exists() && other.exists() && alive.exists());
    }
    #[test]
    fn cloud_is_opt_in_and_the_choice_survives_restarting() {
        let dir = tempfile::tempdir().unwrap();
        let reopen = || {
            ExplorerCore::with_dirs(
                dir.path().join("home"),
                dir.path().join("config"),
                dir.path().join("cache"),
            )
            .unwrap()
        };
        let core = reopen();
        let status = || reopen().call("cloudPairs", json!([])).unwrap()["enabled"].clone();
        assert_eq!(status(), false);
        assert!(!root(&core).exists());
        for enabled in [true, false] {
            core.call("cloudSetEnabled", json!([enabled])).unwrap();
            assert_eq!(status(), enabled);
        }
    }
    #[test]
    fn due_and_concurrent_runs_do_not_contact_any_account() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let core =
            ExplorerCore::with_dirs(dir.join("home"), dir.join("settings"), dir.join("cache"))
                .unwrap();
        let mut p = Pair {
            id: "existing".into(),
            account: "unconfigured".into(),
            provider: "drive".into(),
            remote: String::new(),
            local: dir.join("folder"),
            device: 0,
            inode: 0,
            automatic: true,
            last_attempt: Utc::now().timestamp(),
            last_success: 1,
            error: String::new(),
            retention_days: backups::RETENTION_DAYS,
            backup_limit_mb: backups::LIMIT_MB,
            notice: String::new(),
        };
        save(&core, &[p.clone()]).unwrap();
        assert_eq!(
            core.call("cloudPairs", json!([])).unwrap()["enabled"],
            false
        );
        for cmd in [
            "cloudSetup",
            "cloudFolders",
            "cloudAccounts",
            "cloudAdd",
            "cloudRun",
            "cloudAutomatic",
            "cloudRemove",
        ] {
            assert_eq!(core.call(cmd, json!(["existing"])).unwrap_err(), DISABLED);
        }
        assert_eq!(
            core.call("cloudRun", json!(["existing", true])).unwrap()["skipped"],
            true
        );
        core.call("cloudSetEnabled", json!([true])).unwrap();
        assert_eq!(
            core.call("cloudRun", json!(["existing", true])).unwrap()["skipped"],
            true
        );
        let held = lease(&core, &p.id).unwrap().unwrap();
        assert!(core.call("cloudRun", json!(["existing"])).is_err());
        assert!(core.call("cloudRemove", json!(["existing"])).is_err());
        assert_eq!(
            core.call("cloudPairs", json!([])).unwrap()["pairs"][0]["running"],
            true
        );
        core.call("cloudSetEnabled", json!([false])).unwrap();
        let state = core.call("cloudPairs", json!([])).unwrap();
        assert_eq!(state["enabled"], false);
        assert_eq!(state["pairs"][0]["running"], true);
        assert_eq!(state["pairs"][0]["automatic"], true);
        drop(held);
        core.call("cloudSetEnabled", json!([true])).unwrap();
        p.last_success = 0;
        p.last_attempt = 0;
        save(&core, &[p]).unwrap();
        assert!(core
            .call("cloudAutomatic", json!(["existing", true]))
            .is_err());
        assert_eq!(
            core.call("cloudRun", json!(["existing", true])).unwrap()["skipped"],
            true
        );
    }

    /// `rclone serve webdav` over a temporary folder: no real account is used.
    struct Server(std::process::Child);
    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    fn disposable_webdav(dir: &Path) -> (Server, PathBuf, ExplorerCore) {
        let served = dir.join("servidor");
        fs::create_dir_all(served.join("datos")).unwrap();
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let server = Server(
            Command::new("rclone")
                // Without a directory cache the server sees edits made on disk.
                .args([
                    "--config",
                    "/dev/null",
                    "serve",
                    "webdav",
                    "--dir-cache-time",
                    "0s",
                    "--addr",
                ])
                .arg(format!("127.0.0.1:{port}"))
                .arg(&served)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
            assert!(std::time::Instant::now() < deadline, "WebDAV no arrancó");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let conf = dir.join("rclone.conf");
        fs::write(
            &conf,
            format!("[Prueba]\ntype = webdav\nvendor = owncloud\nurl = http://127.0.0.1:{port}/\n"),
        )
        .unwrap();
        let mut core =
            ExplorerCore::with_dirs(dir.join("home"), dir.join("config"), dir.join("cache"))
                .unwrap();
        core.cloud.config = Some(conf);
        (server, served.join("datos"), core)
    }

    #[test]
    fn later_syncs_keep_replaced_files_and_stop_mass_deletions() {
        if !crate::test_support::tools(
            "later_syncs_keep_replaced_files_and_stop_mass_deletions",
            &["rclone"],
        ) {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let (_server, remote, core) = disposable_webdav(tmp.path());
        let ipc = |name: &str, args: Value| {
            core.call(name, args)
                .unwrap_or_else(|e| panic!("{name}: {e}"))
        };
        ipc("cloudSetEnabled", json!([true]));
        let local = tmp.path().join("pc");
        fs::create_dir_all(local.join("lote")).unwrap();
        fs::write(local.join("informe.txt"), "versión local 1").unwrap();
        fs::write(local.join("borrar.txt"), "se borrará").unwrap();
        for i in 0..60 {
            fs::write(
                local.join(format!("lote/f{i:02}.txt")),
                format!("archivo {i}"),
            )
            .unwrap();
        }
        let id = ipc("cloudAdd", json!(["Prueba", "datos", local]))["id"]
            .as_str()
            .unwrap()
            .to_owned();
        ipc("cloudRun", json!([id]));
        assert_eq!(
            fs::read(remote.join("lote/f59.txt")).unwrap(),
            b"archivo 59"
        );

        // Later run: the cloud replaces one file and deletes another.
        fs::write(remote.join("informe.txt"), "versión remota 2, más larga").unwrap();
        fs::remove_file(remote.join("borrar.txt")).unwrap();
        // Unapproved deletions and replacements are shown first, never applied.
        let shown = ipc("cloudRun", json!([id]));
        assert_eq!(shown["planChanged"], true, "{shown}");
        assert_eq!(shown["plan"]["localReplaced"], 1, "{shown}");
        assert!(local.join("borrar.txt").exists());
        let done = ipc("cloudRun", json!([id, false, shown["token"]]));
        assert_eq!(done["plan"]["localReplaced"], 1, "{done}");
        assert_eq!(done["plan"]["localDeleted"], 1, "{done}");
        assert_eq!(
            fs::read(local.join("informe.txt")).unwrap(),
            "versión remota 2, más larga".as_bytes()
        );
        assert!(!local.join("borrar.txt").exists());
        let name = done["backup"]
            .as_str()
            .expect("copia de la ejecución")
            .to_owned();
        let files = ipc("cloudBackupFiles", json!([id, name]));
        let root = PathBuf::from(files["root"].as_str().unwrap());
        assert_eq!(
            fs::read(root.join("informe.txt")).unwrap(),
            "versión local 1".as_bytes()
        );
        assert_eq!(
            fs::read(root.join("borrar.txt")).unwrap(),
            "se borrará".as_bytes()
        );
        assert_eq!(files["files"], json!(["borrar.txt", "informe.txt"]));
        let history = ipc("cloudHistory", json!([id]))["entries"].clone();
        assert_eq!(history[0]["result"], "ok");
        assert_eq!(history[0]["backup"], json!(name));
        assert_eq!(
            history[0]["plan"]["files"]["localDeleted"],
            json!(["borrar.txt"])
        );

        // 25 of 61 files deleted in the cloud: below rclone's 50 %, above Tanatl's limit.
        for i in 0..25 {
            fs::remove_file(remote.join(format!("lote/f{i:02}.txt"))).unwrap();
        }
        ipc("cloudAutomatic", json!([id, true]));
        {
            let _registry = registry(&core).unwrap();
            let mut all = pairs(&core).unwrap();
            all[0].last_attempt -= 901;
            save(&core, &all).unwrap();
        }
        let automatic = ipc("cloudRun", json!([id, true]));
        assert_eq!(automatic["blocked"], true, "{automatic}");
        assert_eq!(fs::read_dir(local.join("lote")).unwrap().count(), 60);
        let pair = &ipc("cloudPairs", json!([]))["pairs"][0];
        assert!(
            pair["error"].as_str().unwrap().contains("eliminaría 25"),
            "{pair}"
        );
        let manual = ipc("cloudRun", json!([id]));
        assert_eq!(manual["planChanged"], true, "{manual}");
        assert!(
            manual["reason"].as_str().unwrap().contains("eliminaría 25"),
            "{manual}"
        );
        assert_eq!(fs::read_dir(local.join("lote")).unwrap().count(), 60);
        let shown = ipc("cloudPreview", json!([id]));
        let preview = shown["plan"].clone();
        assert_eq!(preview["localDeleted"], 25);
        assert_eq!(preview["massive"], true);
        assert_eq!(fs::read_dir(local.join("lote")).unwrap().count(), 60);
        let history = ipc("cloudHistory", json!([id]))["entries"].clone();
        assert_eq!(history[0]["result"], "blocked");

        // Confirmed after the preview: applied, and every deleted file is kept.
        // A bare `true` is not an approval.
        assert_eq!(
            ipc("cloudRun", json!([id, false, true]))["planChanged"],
            true
        );
        let shown = ipc("cloudPreview", json!([id]));
        let confirmed = ipc("cloudRun", json!([id, false, shown["token"]]));
        assert_eq!(fs::read_dir(local.join("lote")).unwrap().count(), 35);
        let second = confirmed["backup"].as_str().unwrap().to_owned();
        let kept = ipc("cloudBackupFiles", json!([id, second]))["files"].clone();
        assert_eq!(kept.as_array().unwrap().len(), 25);
        assert_eq!(kept[0], "lote/f00.txt");

        // Retention lists what it would delete before deleting it.
        let listed = ipc("cloudBackups", json!([id]));
        assert_eq!(listed["backups"].as_array().unwrap().len(), 2);
        let older = PathBuf::from(listed["backups"][1]["path"].as_str().unwrap());
        fs::rename(&older, older.with_file_name("20000101T000000Z-antigua")).unwrap();
        let preview = ipc("cloudBackupPolicy", json!([id, 30, 1024, false]));
        assert_eq!(preview["prune"].as_array().unwrap().len(), 1);
        assert_eq!(
            ipc("cloudBackups", json!([id]))["backups"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        let applied = ipc("cloudBackupPolicy", json!([id, 30, 1024, true]));
        assert_eq!(
            applied["pruned"],
            json!(["copias/20000101T000000Z-antigua"])
        );
        assert!(core
            .call("cloudBackupDelete", json!([id, "../../servidor"]))
            .is_err());
        ipc("cloudBackupDelete", json!([id, second]));
        assert_eq!(ipc("cloudBackups", json!([id]))["backups"], json!([]));
        assert!(local.join("lote/f59.txt").is_file());
    }

    /// Between the dry run the user approved and the run itself the folders
    /// can change; failures around the backup and interruptions must leave
    /// every local file recoverable.
    #[test]
    fn approved_plans_are_rechecked_and_runs_fail_safely() {
        const TEST: &str = "approved_plans_are_rechecked_and_runs_fail_safely";
        if !crate::test_support::tools(TEST, &["rclone"]) {
            return;
        }
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let (_server, remote, core) = disposable_webdav(tmp.path());
        let ipc = |name: &str, args: Value| {
            core.call(name, args)
                .unwrap_or_else(|e| panic!("{name}: {e}"))
        };
        ipc("cloudSetEnabled", json!([true]));
        let local = tmp.path().join("pc");
        fs::create_dir_all(local.join("resto")).unwrap();
        for name in ["a", "b", "c", "d", "extra"] {
            fs::write(
                local.join(format!("{name}.txt")),
                format!("{name} original"),
            )
            .unwrap();
        }
        for i in 0..20 {
            fs::write(
                local.join(format!("resto/r{i:02}.txt")),
                format!("resto {i}"),
            )
            .unwrap();
        }
        let id = ipc("cloudAdd", json!(["Prueba", "datos", local]))["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let work = root(&core).join(&id);
        ipc("cloudRun", json!([id]));
        let read = |path: PathBuf| fs::read_to_string(path).unwrap();

        // Approved: the cloud deletes a.txt. Then it also deletes b.txt and
        // replaces c.txt, and d.txt changes here.
        fs::remove_file(remote.join("a.txt")).unwrap();
        let approved = ipc("cloudPreview", json!([id]));
        assert_eq!(approved["plan"]["localDeleted"], 1, "{approved}");
        fs::remove_file(remote.join("b.txt")).unwrap();
        fs::write(remote.join("c.txt"), "c reemplazado en la nube").unwrap();
        fs::write(local.join("d.txt"), "d cambiado en esta PC, más largo").unwrap();
        let changed = ipc("cloudRun", json!([id, false, approved["token"]]));
        assert_eq!(changed["planChanged"], true, "{changed}");
        let plan = &changed["plan"];
        assert_eq!(
            (
                &plan["localDeleted"],
                &plan["localReplaced"],
                &plan["remoteReplaced"]
            ),
            (&json!(2), &json!(1), &json!(1)),
            "{changed}"
        );
        assert!(local.join("a.txt").exists() && local.join("b.txt").exists());
        assert_eq!(read(local.join("c.txt")), "c original");
        // The first token was replaced by the new simulation.
        assert_eq!(
            ipc("cloudRun", json!([id, false, approved["token"]]))["planChanged"],
            true
        );

        // No room for the backup: nothing runs.
        let shown = ipc("cloudPreview", json!([id]));
        backups::FREE_SPACE.set(Some(0));
        let full = core
            .call("cloudRun", json!([id, false, shown["token"]]))
            .unwrap_err();
        backups::FREE_SPACE.set(None);
        assert!(full.contains("No hay espacio"), "{full}");
        assert!(local.join("b.txt").exists());

        // The backup folder cannot be created: nothing runs.
        fs::create_dir_all(work.join(backups::BACKUPS)).unwrap();
        fs::set_permissions(
            work.join(backups::BACKUPS),
            fs::Permissions::from_mode(0o555),
        )
        .unwrap();
        let shown = ipc("cloudPreview", json!([id]));
        let refused = core.call("cloudRun", json!([id, false, shown["token"]]));
        fs::set_permissions(
            work.join(backups::BACKUPS),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        assert!(refused.is_err(), "{refused:?}");
        assert!(local.join("b.txt").exists());
        assert_eq!(read(local.join("c.txt")), "c original");

        // Applied once approved; every local version it replaced is kept.
        let shown = ipc("cloudPreview", json!([id]));
        let done = ipc("cloudRun", json!([id, false, shown["token"]]));
        assert_eq!(done["ok"], 1, "{done}");
        assert!(!local.join("a.txt").exists() && !local.join("b.txt").exists());
        assert_eq!(read(local.join("c.txt")), "c reemplazado en la nube");
        assert_eq!(
            read(remote.join("d.txt")),
            "d cambiado en esta PC, más largo"
        );
        let kept: Vec<String> = backups::list(&work)
            .iter()
            .flat_map(|b| backups::relative_files(&b.path, 100).unwrap())
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        for name in ["a.txt", "b.txt", "c.txt"] {
            assert!(kept.iter().any(|k| k == name), "{name} sin copia: {kept:?}");
        }

        // Changed after the last dry run: applied, but reported, and automatic
        // runs stop until the user reviews it.
        ipc("cloudAutomatic", json!([id, true]));
        let shown = ipc("cloudPreview", json!([id]));
        let extra = remote.join("extra.txt");
        BEFORE_RUN.set(Some(Box::new(move || fs::remove_file(extra).unwrap())));
        let raced = ipc("cloudRun", json!([id, false, shown["token"]]));
        assert_eq!(raced["ok"], 1, "{raced}");
        assert!(!local.join("extra.txt").exists());
        let pair = ipc("cloudPairs", json!([]))["pairs"][0].clone();
        assert_eq!(pair["automatic"], false, "{pair}");
        assert!(
            pair["notice"]
                .as_str()
                .unwrap()
                .contains("no aparecían en la simulación"),
            "{pair}"
        );
        let last = ipc("cloudHistory", json!([id]))["entries"][0].clone();
        assert_eq!(last["diverged"], 1, "{last}");
        let kept = backups::relative_files(
            &backups::find(&work, raced["backup"].as_str().unwrap())
                .unwrap()
                .path,
            10,
        )
        .unwrap();
        assert_eq!(kept, [PathBuf::from("extra.txt")]);

        // Interrupted while copying: the next run recovers, nothing is lost and
        // no partial file is synchronized.
        let big: Vec<u8> = (0..2 << 20).map(|i: u32| (i % 251) as u8).collect();
        fs::write(remote.join("grande.bin"), &big).unwrap();
        let interrupted = std::thread::scope(|scope| {
            let running = scope.spawn(|| {
                SLOW_RUN.set(true);
                core.call("cloudRun", json!([id]))
            });
            let marker = local.to_string_lossy().into_owned();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            let pid = loop {
                let found = fs::read_dir("/proc").unwrap().flatten().find_map(|entry| {
                    let cmd = fs::read(entry.path().join("cmdline")).ok()?;
                    let cmd = String::from_utf8_lossy(&cmd).replace('\0', " ");
                    (cmd.contains("bisync") && !cmd.contains("--dry-run") && cmd.contains(&marker))
                        .then(|| entry.file_name().to_string_lossy().into_owned())
                });
                if let Some(pid) = found {
                    break pid;
                }
                assert!(std::time::Instant::now() < deadline, "rclone no arrancó");
                std::thread::sleep(std::time::Duration::from_millis(20));
            };
            std::thread::sleep(std::time::Duration::from_millis(1500));
            Command::new("kill").args(["-9", &pid]).status().unwrap();
            running.join().unwrap()
        });
        assert!(interrupted.is_err(), "{interrupted:?}");
        // No dry run can show what resuming will change: it needs its own
        // confirmation, and the simulation offers no plan.
        assert!(!finished(&work));
        let resume = ipc("cloudRun", json!([id]));
        assert_eq!(
            (&resume["planChanged"], &resume["unverified"]),
            (&json!(true), &json!(true)),
            "{resume}"
        );
        let shown = ipc("cloudPreview", json!([id]));
        assert_eq!(
            (&shown["unverified"], &shown["plan"]),
            (&json!(true), &Value::Null)
        );
        let recovered = ipc("cloudRun", json!([id, false, shown["token"]]));
        assert_eq!(recovered["ok"], 1, "{recovered}");
        assert!(finished(&work));
        assert_eq!(fs::read(local.join("grande.bin")).unwrap(), big);
        let partial = |dir: &Path| {
            backups::relative_files(dir, 1000)
                .unwrap()
                .into_iter()
                .filter(|p| p.to_string_lossy().contains("partial"))
                .collect::<Vec<_>>()
        };
        assert_eq!(partial(&local), Vec::<PathBuf>::new());
        assert_eq!(partial(&remote), Vec::<PathBuf>::new());
        for i in 0..20 {
            assert_eq!(
                read(local.join(format!("resto/r{i:02}.txt"))),
                format!("resto {i}")
            );
            assert_eq!(
                read(remote.join(format!("resto/r{i:02}.txt"))),
                format!("resto {i}")
            );
        }

        // rclone cannot move a local version into the backup: it changes
        // nothing here and the run does not finish.
        fs::write(remote.join("c.txt"), "c, tercera versión de la nube").unwrap();
        fs::remove_file(remote.join("resto/r00.txt")).unwrap();
        let shown = ipc("cloudPreview", json!([id]));
        assert_eq!(shown["plan"]["localDeleted"], 1, "{shown}");
        READ_ONLY_BACKUP.set(true);
        let failed = core
            .call("cloudRun", json!([id, false, shown["token"]]))
            .unwrap_err();
        READ_ONLY_BACKUP.set(false);
        assert!(failed.contains("se detuvo sin terminar"), "{failed}");
        assert_eq!(read(local.join("c.txt")), "c reemplazado en la nube");
        assert_eq!(read(local.join("resto/r00.txt")), "resto 0");
        // Here rclone's dry run reports nothing, while resuming would apply
        // both changes: automatic runs stop and a manual one asks first.
        assert!(!finished(&work));
        ipc("cloudAutomatic", json!([id, true]));
        {
            let _registry = registry(&core).unwrap();
            let mut all = pairs(&core).unwrap();
            all[0].last_attempt -= 901;
            save(&core, &all).unwrap();
        }
        let automatic = ipc("cloudRun", json!([id, true]));
        assert_eq!(automatic["blocked"], true, "{automatic}");
        assert!(
            automatic["error"].as_str().unwrap().contains("no terminó"),
            "{automatic}"
        );
        let asked = ipc("cloudRun", json!([id]));
        assert_eq!(asked["unverified"], true, "{asked}");
        assert_eq!(read(local.join("c.txt")), "c reemplazado en la nube");
        assert_eq!(read(local.join("resto/r00.txt")), "resto 0");
        let resumed = ipc("cloudRun", json!([id, false, asked["token"]]));
        assert_eq!(resumed["ok"], 1, "{resumed}");
        assert_eq!(read(local.join("c.txt")), "c, tercera versión de la nube");
        assert!(!local.join("resto/r00.txt").exists());
        let copy = backups::find(&work, resumed["backup"].as_str().expect("copia")).unwrap();
        assert_eq!(read(copy.path.join("c.txt")), "c reemplazado en la nube");
        assert_eq!(read(copy.path.join("resto/r00.txt")), "resto 0");

        // Without any listing rclone cannot resume. Linking the folder again
        // starts over: the cloud's versions win, the local ones it replaces
        // are kept, and nothing is deleted.
        fs::write(remote.join("c.txt"), "c, cuarta versión de la nube").unwrap();
        fs::write(local.join("solo-local.txt"), "sólo en esta PC").unwrap();
        for entry in fs::read_dir(&work).unwrap().flatten() {
            if entry.file_name().to_string_lossy().contains(".lst") {
                fs::remove_file(entry.path()).unwrap();
            }
        }
        let asked = ipc("cloudRun", json!([id]));
        assert_eq!(asked["unverified"], true, "{asked}");
        let lost = core
            .call("cloudRun", json!([id, false, asked["token"]]))
            .unwrap_err();
        assert!(lost.contains("vuelve a vincularlas"), "{lost}");
        assert_eq!(read(local.join("c.txt")), "c, tercera versión de la nube");
        ipc("cloudRemove", json!([id]));
        let relinked = ipc("cloudAdd", json!(["Prueba", "datos", local]))["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let initial = ipc("cloudRun", json!([relinked]));
        assert_eq!(initial["ok"], 1, "{initial}");
        assert_eq!(read(local.join("c.txt")), "c, cuarta versión de la nube");
        assert_eq!(read(remote.join("solo-local.txt")), "sólo en esta PC");
        let copy = backups::find(
            &root(&core).join(&relinked),
            initial["backup"].as_str().expect("copia inicial"),
        )
        .unwrap();
        assert_eq!(
            read(copy.path.join("c.txt")),
            "c, tercera versión de la nube"
        );
    }

    // Opt in with an isolated rclone configuration and a disposable loopback WebDAV server.
    // The remote path is newly generated for every run, including with a real Nextcloud fixture.
    #[test]
    #[ignore = "requires FLUENT_CLOUD_FIXTURE_CONFIG containing the isolated NextcloudFixture account"]
    fn bisync_with_disposable_webdav_account() {
        let cfg = std::env::var_os("FLUENT_CLOUD_FIXTURE_CONFIG").expect("isolated test config");
        let dir = tempfile::tempdir().unwrap();
        let mut core = ExplorerCore::with_dirs(
            dir.path().join("home"),
            dir.path().join("config"),
            dir.path().join("cache"),
        )
        .unwrap();
        core.cloud.config = Some(PathBuf::from(cfg));
        let ipc = |name: &str, args: Value| core.call(name, args).unwrap();
        ipc("cloudSetEnabled", json!([true]));
        let cloud = ipc("cloudAccounts", json!([]));
        assert_eq!(cloud["accounts"].as_array().unwrap().len(), 2);
        assert!(cloud["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["provider"] == "drive"));
        let account = "NextcloudFixture";
        let folder = dir
            .path()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .trim_start_matches('.');
        let remote = location(account, folder);
        let src = dir.path().join("pc");
        fs::create_dir(&src).unwrap();
        let upstream = dir.path().join("remote");
        fs::create_dir_all(upstream.join("subcarpeta")).unwrap();
        fs::write(src.join("subir.txt"), "local").unwrap();
        fs::write(src.join("ambos.txt"), "original local").unwrap();
        fs::write(upstream.join("ambos.txt"), "versión remota inicial").unwrap();
        fs::write(upstream.join("subcarpeta/bajar.txt"), "remoto").unwrap();
        let cli = |args: &[&str]| {
            let mut c = rclone(&core);
            c.args(args);
            execute(c).unwrap()
        };
        cli(&["copy", upstream.to_str().unwrap(), &remote]);
        assert_eq!(
            ipc("cloudFolders", json!([account, folder]))["folders"],
            json!(["subcarpeta"])
        );
        let id = ipc("cloudAdd", json!([account, folder, src]))["id"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(core
            .call("cloudAdd", json!([account, folder, upstream]))
            .is_err());
        ipc("cloudRun", json!([id]));
        assert_eq!(
            fs::read(src.join("ambos.txt")).unwrap(),
            "versión remota inicial".as_bytes()
        );
        assert_eq!(
            fs::read(src.join("subcarpeta/bajar.txt")).unwrap(),
            b"remoto"
        );
        assert_eq!(cli(&["cat", &format!("{remote}/subir.txt")]), b"local");
        let backups = root(&core).join(&id).join(backups::BACKUPS);
        assert!(fs::read_dir(backups).unwrap().flatten().any(|e| fs::read(
            e.path().join("ambos.txt")
        )
        .ok()
        .as_deref()
            == Some(b"original local")));
        fs::write(src.join("ambos.txt"), "edición de la PC mucho más larga").unwrap();
        fs::write(upstream.join("ambos.txt"), "otra edición remota").unwrap();
        cli(&[
            "copyto",
            upstream.join("ambos.txt").to_str().unwrap(),
            &format!("{remote}/ambos.txt"),
        ]);
        ipc("cloudRun", json!([id]));
        let contents: Vec<_> = fs::read_dir(&src)
            .unwrap()
            .flatten()
            .filter_map(|e| fs::read(e.path()).ok())
            .collect();
        for version in ["edición de la PC mucho más larga", "otra edición remota"] {
            assert!(contents.iter().any(|v| v == version.as_bytes()));
        }
        fs::remove_file(src.join("subir.txt")).unwrap();
        ipc("cloudRun", json!([id]));
        assert!(!String::from_utf8(cli(&["lsf", &remote]))
            .unwrap()
            .lines()
            .any(|n| n == "subir.txt"));
        ipc("cloudAutomatic", json!([id, true]));
        assert_eq!(ipc("cloudRun", json!([id, true]))["skipped"], true);
        {
            let _registry = registry(&core).unwrap();
            let mut all = pairs(&core).unwrap();
            all[0].last_attempt -= 901;
            save(&core, &all).unwrap();
        }
        fs::write(src.join("automatico.txt"), "nuevo").unwrap();
        ipc("cloudRun", json!([id, true]));
        assert_eq!(cli(&["cat", &format!("{remote}/automatico.txt")]), b"nuevo");
        // Removing the root in the provider must never turn the PC into an empty mirror.
        cli(&["moveto", &remote, &format!("{remote}-movido")]);
        assert!(core.call("cloudRun", json!([id])).is_err());
        assert!(src.join("subcarpeta/bajar.txt").is_file());
        cli(&["moveto", &format!("{remote}-movido"), &remote]);
        ipc("cloudRemove", json!([id]));
        assert!(src.join("subcarpeta/bajar.txt").is_file());
        assert_eq!(
            cli(&["cat", &format!("{remote}/subcarpeta/bajar.txt")]),
            b"remoto"
        );
    }
}
