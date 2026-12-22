//! A saved endpoint represents one server. SMB shares are entered on demand;
//! SSHFS mounts the remote filesystem root once.
use crate::{network, sshfs, storage, ExplorerCore};
use gio::{glib, prelude::*};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};

mod removal;
mod secrets;
pub(crate) use removal::registry_lock;
use removal::remove_server;

const CONFIG: &str = "network-servers";
const APP: &str = "com.dvguzman.tanatl";
#[derive(Default)]
pub(crate) struct State {
    passwords: Mutex<HashMap<String, String>>,
    warnings: Mutex<Vec<String>>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Server {
    id: String,
    name: String,
    #[serde(rename = "type")]
    kind: String,
    host: String,
    port: u16,
    user: String,
    domain: String,
    identity: String,
    wallet: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    generation: String,
    policy: String,
    #[serde(default)]
    favorite: bool,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    tailnet: Option<String>,

    #[serde(default)]
    recent: Vec<String>,
    #[serde(default)]
    pins: Vec<FolderPin>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FolderPin {
    share: String,
    parts: Vec<String>,
}
impl FolderPin {
    fn validate(&self, server: &Server) -> Result<(), String> {
        let component = |s: &str| {
            !s.is_empty() && s.len() <= 255 && !matches!(s, "." | "..") && !s.contains(['/', '\0'])
        };
        let valid_share = if server.kind == "sshfs" {
            self.share == "/"
        } else {
            component(&self.share)
                && !self.share.contains('\\')
                && !self.share.chars().any(char::is_control)
        };
        if !valid_share
            || self.parts.len() > 256
            || !self.parts.iter().all(|p| component(p))
            || self.parts.iter().map(|p| p.len() + 1).sum::<usize>() > 4096
        {
            return Err("Ruta de carpeta de red inválida.".into());
        }
        Ok(())
    }
    fn parse(server: &Server, value: &Value) -> Result<Self, String> {
        let pin: Self =
            serde_json::from_value(value.clone()).map_err(|_| "Carpeta de red inválida.")?;
        pin.validate(server)?;
        Ok(pin)
    }
    fn resolve(&self, mount: &Path) -> Result<PathBuf, String> {
        let root = fs::canonicalize(mount).map_err(|_| "El montaje ya no está disponible.")?;
        let path = self
            .parts
            .iter()
            .fold(root.clone(), |path, part| path.join(part));
        let path = fs::canonicalize(path)
            .map_err(|_| "La carpeta de red ya no existe o no está disponible.")?;
        if !path.starts_with(&root) || !path.is_dir() {
            return Err("La carpeta debe estar dentro del recurso de red.".into());
        }
        Ok(path)
    }
}
fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str, String> {
    let value = v[key].as_str().unwrap_or("");
    if value.len() > 255 || value.chars().any(char::is_control) {
        return Err("Campo de conexión no válido.".into());
    }
    Ok(value)
}
fn profile(v: &Value) -> Result<Server, String> {
    let kind = text(v, "type")?;
    if !matches!(kind, "smb" | "sshfs") {
        return Err("Protocolo no compatible.".into());
    }
    let host = network::validate_host(text(v, "host")?)?.to_lowercase();
    let user = text(v, "user")?;
    let domain = if kind == "sshfs" {
        ""
    } else {
        text(v, "domain")?
    };
    let port = v["port"]
        .as_u64()
        .unwrap_or(if kind == "sshfs" { 22 } else { 445 });
    if !(1..=65535).contains(&port) {
        return Err("Puerto no válido.".into());
    }
    let name = text(v, "name")?;
    let identity = text(v, "identity")?;
    if !identity.is_empty() && (kind != "sshfs" || v["wallet"] == true) {
        return Err("Las llaves corresponden al acceso SSHFS por clave pública.".into());
    }
    let id = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&(kind, &host, port, user, domain)).unwrap())
    );
    Ok(Server {
        id,
        name: if name.trim().is_empty() {
            host.clone()
        } else {
            name.trim().into()
        },
        kind: kind.into(),
        host,
        port: port as u16,
        user: user.into(),
        domain: domain.into(),
        identity: identity.into(),
        generation: String::new(),
        wallet: v["wallet"] == true,
        policy: policy(v["policy"].as_str().unwrap_or("open"))?,
        favorite: false,
        tags: vec![],
        tailnet: None,
        recent: vec![],
        pins: vec![],
    })
}
fn policy(p: &str) -> Result<String, String> {
    if matches!(p, "manual" | "open" | "login") {
        Ok(p.into())
    } else {
        Err("Modo de conexión no válido.".into())
    }
}
fn read(core: &ExplorerCore) -> Result<Vec<Server>, String> {
    let data = storage::load(&core.config_dir, CONFIG, json!([]))?;
    let list = data.as_array().ok_or("Lista de equipos no válida.")?;
    if list.len() > 128 {
        return Err("Demasiados equipos en la configuración.".into());
    }
    list.iter()
        .map(|v| {
            let s: Server =
                serde_json::from_value(v.clone()).map_err(|_| "Equipo guardado no válido.")?;
            if s.id != profile(v)?.id || !secrets::valid(&s.key()) {
                return Err("La identidad del equipo guardado cambió. Revisa el acceso.".into());
            }
            if s.pins.len() > 128 || s.pins.iter().any(|p| p.validate(&s).is_err()) {
                return Err("La lista de carpetas ancladas es inválida.".into());
            }
            Ok(s)
        })
        .collect()
}
fn update(
    core: &ExplorerCore,
    edit: impl FnOnce(&mut Vec<Server>) -> Result<(), String>,
) -> Result<(), String> {
    let mut servers = read(core)?;
    edit(&mut servers)?;
    storage::save(&core.config_dir, CONFIG, &json!(servers))?;
    configure_login(core, servers.iter().any(|s| s.policy == "login"))?;
    Ok(())
}
fn configure_login(core: &ExplorerCore, enabled: bool) -> Result<(), String> {
    let dir = core
        .config_dir
        .parent()
        .ok_or("Carpeta de configuración inválida")?
        .join("autostart");
    let path = dir.join("com.dvguzman.tanatl-network.desktop");
    if enabled {
        const DESKTOP: &[u8] = b"[Desktop Entry]\nType=Application\nName=Tanatl - Red\nTryExec=tanatl\nExec=tanatl --mount-network-at-login\nNoDisplay=true\nTerminal=false\n";
        if fs::read(&path).is_ok_and(|data| data == DESKTOP) {
            return Ok(());
        }
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let mut tmp = tempfile::NamedTempFile::new_in(&dir).map_err(|e| e.to_string())?;
        tmp.write_all(DESKTOP)
            .and_then(|_| tmp.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        tmp.persist(path).map_err(|e| e.to_string())?;
    } else if let Err(e) = fs::remove_file(path) {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(e.to_string());
        }
        return Ok(());
    }
    fs::File::open(dir)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())
}
// Legacy links are per share. Match the entire account, never just a path or host.
fn belongs_to(loc: &Value, server: &Server) -> bool {
    let field = |key: &str| loc[key].as_str().unwrap_or("");
    let domain = |d: &str| {
        if d.is_empty() {
            "WORKGROUP".to_owned()
        } else {
            d.to_owned()
        }
    };
    let ssh = server.kind == "sshfs";
    loc["type"].as_str().unwrap_or("smb") == server.kind
        && field("host")
            .trim_end_matches('.')
            .eq_ignore_ascii_case(server.host.trim_end_matches('.'))
        && loc["port"].as_u64().unwrap_or(if ssh { 22 } else { 445 }) == u64::from(server.port)
        && field("user") == server.user
        && (ssh || domain(field("domain")).eq_ignore_ascii_case(&domain(&server.domain)))
}

fn clear_wallet(id: &str) -> Result<(), String> {
    let result = crate::local_command::run(
        Command::new("secret-tool").args(["clear", "application", APP, "server", id]),
        Duration::from_secs(15),
        4096,
        &std::sync::atomic::AtomicBool::new(false),
    );
    if result.is_ok_and(|out| out.status.success()) {
        Ok(())
    } else {
        Err("No se pudo confirmar el borrado. Revisa el llavero y vuelve a intentarlo.".into())
    }
}

fn wallet(action: &str, s: &Server, password: Option<&str>) -> Result<String, String> {
    let mut cmd = Command::new("secret-tool");
    cmd.arg(action);
    if action == "store" {
        cmd.arg(format!("--label=Tanatl · {}", s.name));
    }
    cmd.args(["application", APP, "server", &s.key()]);
    // The validated input fits in Linux PIPE_BUF. Never send secrets in argv.
    let input = if let Some(p) = password {
        let (reader, mut writer) =
            std::io::pipe().map_err(|_| "No se pudo abrir el canal del llavero.")?;
        writer
            .write_all(p.as_bytes())
            .map_err(|_| "No se pudo enviar el acceso al llavero.")?;
        Stdio::from(reader)
    } else {
        Stdio::null()
    };
    let out = crate::local_command::run_with_input(
        &mut cmd,
        Duration::from_secs(15),
        4097,
        &std::sync::atomic::AtomicBool::new(false),
        input,
    )
    .map_err(|_| "El llavero no respondió. Comprueba libsecret y desbloquea el llavero.")?;
    if !out.status.success() {
        return Err("Desbloquea el llavero o vuelve a introducir las credenciales.".into());
    }
    String::from_utf8(out.stdout)
        .map(|s| s.trim_end_matches('\n').to_owned())
        .map_err(|_| "Credencial no válida.".into())
}
// SearchItems reports locked matches separately, without requesting a desktop prompt.
fn wallet_ready(s: &Server) -> bool {
    wallet_state(&s.key()).is_some_and(|(open, _)| open)
}
fn wallet_state(key: &str) -> Option<(bool, bool)> {
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()?;
    let attrs = HashMap::from([("application", APP), ("server", key)]);
    bus.call_sync(
        Some("org.freedesktop.secrets"),
        "/org/freedesktop/secrets",
        "org.freedesktop.Secret.Service",
        "SearchItems",
        Some(&(attrs,).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        3000,
        gio::Cancellable::NONE,
    )
    .ok()
    .map(|r| {
        (
            r.child_value(0).n_children() > 0,
            r.child_value(1).n_children() > 0,
        )
    })
}
/// Profile with its password from this session or the wallet. `quiet` never asks
/// the desktop to unlock the wallet. The error is a response for the interface.
fn credentials(core: &ExplorerCore, s: &Server, quiet: bool) -> Result<Value, Value> {
    let mut loc = json!(s);
    let cached = core.servers.passwords.lock().unwrap().get(&s.id).cloned();
    if let Some(p) = cached {
        loc["pass"] = json!(p);
    } else if s.wallet {
        if quiet && !wallet_ready(s) {
            return Err(json!({"ok":0,"code":"wallet","error":"El llavero está bloqueado."}));
        }
        match wallet("lookup", s, None) {
            Ok(p) => loc["pass"] = json!(p),
            Err(e) => return Err(json!({"ok":0,"code":"wallet","error":e})),
        }
    } else if s.kind == "smb" && !s.user.is_empty() {
        return Err(
            json!({"ok":0,"code":"auth","error":"Introduce la contraseña de este equipo."}),
        );
    }
    Ok(loc)
}
fn open(
    core: &ExplorerCore,
    s: &Server,
    share: Option<&str>,
    quiet: bool,
    epoch: u64,
) -> Result<Value, String> {
    let mut loc = match credentials(core, s, quiet) {
        Ok(loc) => loc,
        Err(failure) => return Ok(failure),
    };
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let valid = || {
        let Ok(guard) = registry_lock(core) else {
            return false;
        };
        !stop.load(std::sync::atomic::Ordering::Acquire)
            && guard.epoch == epoch
            && get(core, &s.id).is_ok_and(|p| {
                p.identity == s.identity
                    && p.wallet == s.wallet
                    && p.generation == s.generation
                    && (!quiet || p.policy == "login")
            })
    };
    core.activity.register(&s.id, &stop);
    if !valid() {
        return Err("El equipo cambió durante la conexión.".into());
    }
    if s.kind == "sshfs" {
        loc["share"] = json!("/");
        let result = sshfs::controlled(core, "netMount", &[loc], &|_| valid()).unwrap()?;
        if result["code"] == "cancelled" {
            return Err(result["error"]
                .as_str()
                .unwrap_or("Conexión cancelada")
                .to_owned());
        }
        return Ok(result);
    }
    if let Some(name) = share {
        loc["share"] = json!(name);
    }
    let result = network::controlled(
        if share.is_some() {
            "netMount"
        } else {
            "netEnumShares"
        },
        &[loc],
        Some(stop.clone()),
    )
    .unwrap()?;
    if !valid() {
        return Err("Cambió el perfil. Si GVfs terminó la conexión compartida, seguirá visible en Red como montaje del sistema.".into());
    }
    Ok(result)
}
fn get(core: &ExplorerCore, id: &str) -> Result<Server, String> {
    read(core)?
        .into_iter()
        .find(|s| s.id == id)
        .ok_or("Este equipo ya no está guardado.".into())
}
pub(crate) fn call(
    core: &ExplorerCore,
    method: &str,
    args: &[Value],
) -> Option<Result<Value, String>> {
    if !matches!(
        method,
        "netServers"
            | "netServerSave"
            | "netServerDetails"
            | "netServerOpen"
            | "netPinSet"
            | "netFolderOpen"
            | "netServerPolicy"
            | "netServerForget"
            | "netRecentRemove"
            | "netServerRemove"
            | "serverHealth"
            | "serverLog"
            | "serverRestart"
            | "serverTerminal"
    ) {
        return None;
    }
    Some((|| {
        let guard = registry_lock(core)?;
        let epoch = guard.epoch;
        if method == "netServers" {
            secrets::retry(core);
            let servers = read(core)?;
            let warnings = std::mem::take(&mut *core.servers.warnings.lock().unwrap());
            return Ok(json!({"ok":1,"servers":servers,"epoch":epoch,"warnings":warnings}));
        }
        if args
            .last()
            .and_then(|o| o["expectedEpoch"].as_u64())
            .is_some_and(|e| e != epoch)
        {
            return Err(
                "La lista de equipos cambió durante la operación. Vuelve a abrir Red.".into(),
            );
        }
        if method == "netServerSave" {
            let v = args.first().ok_or("Falta el servidor.")?;
            if let Some(expected) = args.get(2).filter(|v| !v.is_null()) {
                if storage::locations(core, epoch)? != *expected {
                    return Err("Cambió el acceso heredado durante la conexión.".into());
                }
            }
            let mut s = profile(v)?;
            let peer = crate::connections::node_id(&v["tailnet"])?;
            s.tailnet = peer.clone();
            let pass = v["pass"].as_str().unwrap_or("");
            if pass.len() > 4096 || pass.chars().any(char::is_control) {
                return Err("Contraseña inválida.".into());
            }
            if !s.identity.is_empty() {
                crate::network_keys::identity_file(core, &s.identity)?;
            }
            if s.policy == "login"
                && !s.wallet
                && (s.kind == "smb" && !s.user.is_empty() || !pass.is_empty())
            {
                return Err("Guarda la contraseña en el llavero o usa una llave SSH para iniciar automáticamente.".into());
            }
            let mut all = read(core)?;
            let old = all.iter().find(|p| p.id == s.id).cloned();
            if old.is_none() && all.len() >= 128 {
                return Err("Se alcanzó el límite de equipos guardados.".into());
            }
            if let Some(expected) = args.get(1).and_then(Value::as_str) {
                if expected != s.id || old.is_none() {
                    return Err("El equipo se eliminó o cambió durante la conexión.".into());
                }
            }
            if let Some(existing) = old.as_ref() {
                s.favorite = existing.favorite;
                s.tags = existing.tags.clone();
                s.tailnet = peer.clone().or_else(|| existing.tailnet.clone());
                s.recent = existing.recent.clone();
                s.pins = existing.pins.clone();
            }
            secrets::change(
                core,
                old.as_ref(),
                &mut s,
                pass,
                |p, pw| wallet("store", p, Some(pw)).map(|_| ()),
                |next| {
                    if let Some(existing) = all.iter_mut().find(|p| p.id == next.id) {
                        *existing = next.clone();
                    } else {
                        all.push(next.clone());
                    }
                    storage::save(&core.config_dir, CONFIG, &json!(all))?;
                    if configure_login(core, all.iter().any(|p| p.policy == "login")).is_err() {
                        core.servers.warnings.lock().unwrap().push(
                            "Se guardó el equipo, pero no se pudo actualizar el inicio automático."
                                .into(),
                        );
                    }
                    Ok(())
                },
                clear_wallet,
            )?;
            let mut cache = core.servers.passwords.lock().unwrap();
            if s.wallet || !pass.is_empty() || !s.identity.is_empty() {
                cache.remove(&s.id);
            }
            if !s.wallet && !pass.is_empty() {
                cache.insert(s.id.clone(), pass.to_owned());
            }
            return Ok(json!({"ok":1,"server":s}));
        }
        let id = crate::string_arg(args, 0)?;
        let s = get(core, id)?;
        if method == "netServerRemove" {
            return remove_server(core, &guard, &s, clear_wallet);
        }
        if method.starts_with("server") {
            drop(guard);
            if s.kind != "sshfs" {
                return Err("Este equipo no tiene una conexión SSH.".into());
            }
            let quiet = args.last().is_some_and(|o| o["quiet"] == true);
            // The terminal asks for the password itself: nothing is read from the wallet.
            let loc = if method == "serverTerminal" {
                json!(s)
            } else {
                match credentials(core, &s, quiet) {
                    Ok(loc) => loc,
                    Err(failure) => return Ok(failure),
                }
            };
            let result = crate::server_health::call(core, method, &loc, args)?;
            if registry_lock(core)?.epoch != epoch {
                return Err("Cambió el perfil durante la consulta.".into());
            }
            return Ok(result);
        }
        // Release only for remote I/O. Recheck the generation before publishing its result.
        if matches!(method, "netServerOpen" | "netFolderOpen") {
            drop(guard);
        }
        if method == "netServerDetails" {
            let options = args.get(1).ok_or("Faltan las preferencias del equipo")?;
            let tags = crate::connections::tags(&options["tags"])?;
            let favorite = options["favorite"]
                .as_bool()
                .ok_or("Preferencia de favorito inválida")?;
            let node = crate::connections::node_id(&options["tailnet"])?;
            update(core, |all| {
                let server = all
                    .iter_mut()
                    .find(|s| s.id == id)
                    .ok_or("El equipo ya no está guardado")?;
                server.tags = tags;
                server.favorite = favorite;
                server.tailnet = node;
                Ok(())
            })?;
            return Ok(json!({"ok":1}));
        }
        if matches!(method, "netPinSet" | "netFolderOpen") {
            let pin = FolderPin::parse(&s, args.get(1).ok_or("Falta la carpeta.")?)?;
            if method == "netPinSet" {
                let add = args
                    .get(2)
                    .and_then(Value::as_bool)
                    .ok_or("Indica si quieres anclar la carpeta.")?;
                update(core, |all| {
                    let profile = all
                        .iter_mut()
                        .find(|p| p.id == id)
                        .ok_or("El equipo ya no está guardado.")?;
                    if !add {
                        profile.pins.retain(|p| p != &pin);
                    } else if !profile.pins.contains(&pin) {
                        if profile.pins.len() >= 128 {
                            return Err("El equipo ya tiene 128 carpetas ancladas.".into());
                        }
                        profile.pins.push(pin);
                    }
                    Ok(())
                })?;
                return Ok(json!({"ok":1}));
            }
            let mut result = open(core, &s, Some(&pin.share), false, epoch)?;
            if registry_lock(core)?.epoch != epoch {
                return Err("Cambió el perfil durante la conexión".into());
            }
            if result["ok"] == 1 {
                let _guard = core
                    .network_lifecycle
                    .lock()
                    .map_err(|_| "No se pudo verificar el montaje.")?;
                let root = result["mountPath"]
                    .as_str()
                    .ok_or("El equipo no devolvió un montaje.")?;
                require_mount(core, Path::new(root))?;
                result["path"] = json!(pin.resolve(Path::new(root))?);
            }
            return Ok(result);
        }
        if method == "netServerOpen" {
            let share = args.get(1).and_then(Value::as_str);
            let result = open(core, &s, share, false, epoch)?;
            let current = registry_lock(core)?;
            if current.epoch != epoch {
                return Err("Cambió el perfil durante la conexión".into());
            }
            if let Some(share) = share.filter(|_| result["ok"] == 1 && s.kind == "smb") {
                if !s.recent.iter().any(|n| n == share) {
                    update(core, |all| {
                        if let Some(p) = all.iter_mut().find(|p| p.id == id) {
                            if !p.recent.iter().any(|n| n == share) {
                                if p.recent.len() >= 64 {
                                    p.recent.remove(0);
                                }
                                p.recent.push(share.into())
                            }
                        }
                        Ok(())
                    })?
                }
            }
            return Ok(result);
        }
        if method == "netServerForget" {
            if s.wallet {
                secrets::reserve(core, [s.key()])?;
            }
            core.servers.passwords.lock().unwrap().remove(id);
        }
        update(core, |all| {
            if let Some(p) = all.iter_mut().find(|p| p.id == id) {
                if method == "netRecentRemove" {
                    let share = crate::string_arg(args, 1)?;
                    p.recent.retain(|name| name != share);
                } else if method == "netServerPolicy" {
                    let next = policy(crate::string_arg(args, 1)?)?;
                    let password_only = p.kind == "smb" && !p.user.is_empty()
                        || core.servers.passwords.lock().unwrap().contains_key(id);
                    if next == "login" && password_only && !p.wallet {
                        return Err("Recuerda la contraseña en el llavero antes de activar el montaje automático.".into());
                    }
                    p.policy = next;
                } else {
                    p.wallet = false;
                    p.generation.clear();
                    p.policy = "manual".into()
                }
            }
            Ok(())
        })?;
        if method == "netServerForget" && s.wallet {
            secrets::settle(core,Some(id),clear_wallet).map_err(|_| "Perfil desvinculado. Desbloquea el llavero y vuelve a abrir Red para completar el borrado.")?;
        }
        Ok(json!({"ok":1}))
    })())
}

// A disconnected SSHFS mount can leave an ordinary local directory behind.
pub(crate) fn require_mount(core: &ExplorerCore, root: &Path) -> Result<(), String> {
    let mounts = if root.starts_with(core.config_dir.join("sshfs/mounts")) {
        sshfs::list_mounted(core)
    } else {
        network::mounted_snapshot().map_err(|_| "No se pudo verificar el montaje de red.")?
    };
    if mounts
        .iter()
        .any(|m| m["path"].as_str().map(Path::new) == Some(root))
    {
        Ok(())
    } else {
        Err("El destino está desconectado. Vuelve a conectar la carpeta de red.".into())
    }
}

/// Longest time the login helper keeps retrying servers that are offline, time out
/// or wait for the wallet. Each attempt has its own network timeout as well.
const LOGIN_DEADLINE: Duration = Duration::from_secs(15 * 60);
const LOGIN_RETRIES: [u64; 4] = [5, 20, 60, 120];

/// Wait before the next login attempt: the scheduled retry, or the remaining time
/// until the deadline once retries are exhausted. `None` means give up now.
fn login_wait(retry: Option<u64>, deadline: Instant, now: Instant) -> Option<Duration> {
    let remaining = deadline
        .checked_duration_since(now)
        .filter(|d| !d.is_zero())?;
    Some(retry.map_or(remaining, |s| Duration::from_secs(s).min(remaining)))
}

pub(crate) fn login(core: &ExplorerCore) -> Result<(), String> {
    let guard = registry_lock(core)?;
    let mut pending: Vec<String> = read(core)?
        .into_iter()
        .filter(|p| p.policy == "login")
        .map(|p| p.id)
        .collect();
    drop(guard);
    if pending.is_empty() {
        return Ok(());
    }
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(core.config_dir.join("network-login.lock"))
        .map_err(|e| e.to_string())?;
    match lock.try_lock() {
        Ok(()) => (),
        Err(std::fs::TryLockError::WouldBlock) => return Ok(()),
        Err(e) => return Err(e.to_string()),
    }
    let events = glib::MainLoop::new(None, false);
    let monitor = gio::NetworkMonitor::default();
    let wake = events.clone();
    let network_signal = monitor.connect_network_changed(move |_, available| {
        if available {
            wake.quit()
        }
    });
    let config = gio::File::for_path(core.config_dir.join("network-servers.json"))
        .monitor_file(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE)
        .ok();
    if let Some(file) = &config {
        let wake = events.clone();
        file.connect_changed(move |_, _, _, _| wake.quit());
    }
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok();
    let wallet_signal = bus.as_ref().map(|bus| {
        let wake = events.clone();
        bus.signal_subscribe(
            Some("org.freedesktop.secrets"),
            Some("org.freedesktop.DBus.Properties"),
            Some("PropertiesChanged"),
            None,
            Some("org.freedesktop.Secret.Collection"),
            gio::DBusSignalFlags::NONE,
            move |_, _, _, _, _, _| wake.quit(),
        )
    });
    let mut delays = LOGIN_RETRIES.into_iter();
    let deadline = Instant::now() + LOGIN_DEADLINE;
    let mut outcome = Ok(());
    loop {
        pending.retain(|id| {
            let Ok(guard) = registry_lock(core) else {
                return false;
            };
            let Ok(s) = get(core, id) else { return false };
            let epoch = guard.epoch;
            drop(guard);
            if s.policy != "login" {
                return false;
            }
            let Ok(result) = open(core, &s, None, true, epoch) else {
                return false;
            };
            if result["ok"] != 1 {
                return matches!(
                    result["code"].as_str(),
                    Some("offline" | "timeout" | "wallet")
                );
            }
            if s.kind == "smb" {
                for share in &s.recent {
                    if result["shares"]
                        .as_array()
                        .is_some_and(|v| v.iter().any(|n| n == share))
                    {
                        if let Ok(r) = open(core, &s, Some(share), true, epoch) {
                            if r["ok"] != 1 {
                                return r["code"] == "offline";
                            }
                        }
                    }
                }
            }
            false
        });
        if pending.is_empty() {
            break;
        }
        // Retry transient startup races, then wait for desktop network, wallet or
        // profile changes until the deadline. Authentication and host identity
        // failures are terminal.
        let Some(wait) = login_wait(delays.next(), deadline, Instant::now()) else {
            outcome = Err(format!(
                "{} equipo(s) no se conectaron en {} minutos; ábrelos desde Red cuando estén disponibles.",
                pending.len(),
                LOGIN_DEADLINE.as_secs() / 60
            ));
            break;
        };
        let wake = events.clone();
        let timer = glib::timeout_source_new(wait, None, glib::Priority::DEFAULT, move || {
            wake.quit();
            glib::ControlFlow::Break
        });
        timer.attach(None);
        events.run();
        timer.destroy();
        std::thread::sleep(Duration::from_millis(500));
    }
    monitor.disconnect(network_signal);
    if let (Some(bus), Some(signal)) = (bus, wallet_signal) {
        bus.signal_unsubscribe(signal);
    }
    outcome
}

// Only called by the opt-in loopback fixtures with a private config and share.
#[cfg(test)]
pub(crate) fn verify_mounted_removal(core: &ExplorerCore, spec: &Value, mount: &Path) {
    let saved = core.call("netServerSave", json!([spec])).unwrap();
    let id = &saved["server"]["id"];
    let mut other = spec.clone();
    other["user"] = json!("retained");
    other["pass"] = json!("");
    core.call("netServerSave", json!([other])).unwrap();
    let mut f = tempfile::NamedTempFile::new_in(mount).unwrap();
    f.write_all(b"before").unwrap();
    f.as_file().sync_all().unwrap();
    assert_eq!(core.call("netServerRemove", json!([id])).unwrap()["ok"], 1);
    f.write_all(b"after").unwrap();
    f.as_file().sync_all().unwrap();
    assert_eq!(fs::read(f.path()).unwrap(), b"beforeafter");
    let reopened = ExplorerCore::with_dirs(
        core.home_dir.clone(),
        core.config_dir.clone(),
        core.cache_dir.clone(),
    )
    .unwrap();
    reopened.mount_network_at_login().unwrap();
    assert!(reopened
        .call("netListMounted", json!([]))
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .any(|entry| entry["path"] == json!(mount)));
    let rows = reopened.call("netServers", json!([])).unwrap();
    assert_eq!(rows["servers"].as_array().unwrap().len(), 1);
    assert_eq!(rows["servers"][0]["user"], "retained");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removal_survives_restart_and_stale_reconnect_without_touching_other_accounts() {
        for protocol in ["smb", "sshfs"] {
            let temp = tempfile::tempdir().unwrap();
            let app = || {
                ExplorerCore::with_dirs(
                    temp.path().join("home"),
                    temp.path().join("cfg"),
                    temp.path().join("cache"),
                )
                .unwrap()
            };
            let core = app();
            let spec =
                json!({"type":protocol,"host":"offline.invalid","user":"ana","pass":"fixture"});
            let id = core.call("netServerSave", json!([spec])).unwrap()["server"]["id"].clone();
            let other = json!({"type":protocol,"host":"offline.invalid","user":"liz"});
            core.call("netServerSave", json!([other])).unwrap();
            let legacy = json!({"locations":[spec,spec,other,{"host":"offline.invalid","user":"ana","domain":"OTRO","type":"smb"},{"host":"offline.invalid","user":"ana","port":2222,"type":protocol}]});
            core.call("saveCfg", json!(["networks", legacy, {"locations":[]}]))
                .unwrap();
            let before = core.call("loadCfg", json!(["networks"])).unwrap();
            let mut rows = read(&core).unwrap();
            rows[0].recent.push("docs".into());
            storage::save(&core.config_dir, CONFIG, &json!(rows)).unwrap();
            core.call("netRecentRemove", json!([id, "docs"])).unwrap();
            assert!(read(&core).unwrap()[0].recent.is_empty());
            core.call("netServerForget", json!([id])).unwrap();
            assert_eq!(read(&core).unwrap().len(), 2);
            assert!(core.servers.passwords.lock().unwrap().is_empty());
            core.call("netServerRemove", json!([id])).unwrap();
            assert!(core.call("netServerSave", json!([spec, id])).is_err());
            assert!(core
                .call("netServerSave", json!([spec, null, before]))
                .is_err());
            assert!(core
                .call("saveCfg", json!(["networks", legacy, before]))
                .is_err());
            drop(core);
            let reopened = app();
            assert_eq!(read(&reopened).unwrap().len(), 1);
            assert_eq!(read(&reopened).unwrap()[0].user, "liz");
            assert_eq!(
                reopened.call("loadCfg", json!(["networks"])).unwrap()["locations"]
                    .as_array()
                    .unwrap()
                    .len(),
                3
            );
        }
    }

    #[test]
    fn failed_wallet_clear_warns_after_commit_and_failed_storage_keeps_profile() {
        let tmp = tempfile::tempdir().unwrap();
        let core = ExplorerCore::with_dirs(
            tmp.path().join("home"),
            tmp.path().join("cfg"),
            tmp.path().join("cache"),
        )
        .unwrap();
        let s = profile(&json!({"type":"smb","host":"nas.invalid","wallet":true,"policy":"login"}))
            .unwrap();
        storage::save(&core.config_dir, CONFIG, &json!([s, s])).unwrap();
        let guard = registry_lock(&core).unwrap();
        let path = core.config_dir.join("networks.json");
        fs::write(&path, b"{").unwrap();
        assert!(remove_server(&core, &guard, &s, |_| panic!("must not clear")).is_err());
        assert_eq!(read(&core).unwrap().len(), 2);
        assert_eq!(fs::read(&path).unwrap(), b"{");
        fs::remove_file(&path).unwrap();
        // Exercise an actual failed temporary-file creation under an unprivileged uid.
        use std::os::unix::fs::PermissionsExt;
        let permissions = fs::metadata(&core.config_dir).unwrap().permissions();
        fs::set_permissions(&core.config_dir, fs::Permissions::from_mode(0o500)).unwrap();
        if tempfile::NamedTempFile::new_in(&core.config_dir).is_err() {
            assert!(remove_server(&core, &guard, &s, |_| panic!("must not clear")).is_err());
            assert_eq!(read(&core).unwrap().len(), 2);
        }
        fs::set_permissions(&core.config_dir, permissions).unwrap();
        let result = remove_server(&core, &guard, &s, |_| Err("locked".into())).unwrap();
        assert_eq!(result["warnings"].as_array().unwrap().len(), 1);
        assert!(read(&core).unwrap().is_empty());
        drop(guard);
        login(&core).unwrap();
    }

    #[test]
    fn login_retries_never_wait_past_the_deadline() {
        let now = Instant::now();
        let deadline = now + Duration::from_secs(90);
        assert_eq!(
            login_wait(Some(5), deadline, now),
            Some(Duration::from_secs(5))
        );
        assert_eq!(
            login_wait(Some(120), deadline, now),
            Some(Duration::from_secs(90))
        );
        // After the scheduled retries the helper waits for events, but only until
        // the deadline, and then gives up.
        assert_eq!(
            login_wait(None, deadline, now),
            Some(Duration::from_secs(90))
        );
        assert_eq!(login_wait(None, deadline, deadline), None);
        assert_eq!(
            login_wait(Some(5), deadline, deadline + Duration::from_secs(1)),
            None
        );
        let total: u64 = LOGIN_RETRIES.iter().sum();
        assert!(Duration::from_secs(total) < LOGIN_DEADLINE);
    }

    #[test]
    fn folder_pins_survive_reopening_and_profile_edits() {
        let temp = tempfile::tempdir().unwrap();
        let app = || {
            ExplorerCore::with_dirs(
                temp.path().join("home"),
                temp.path().join("cfg"),
                temp.path().join("cache"),
            )
            .unwrap()
        };
        let a = app();
        let server = json!({"type":"smb","host":"nas.local","user":"u"});
        let id = a.call("netServerSave", json!([server])).unwrap()["server"]["id"].clone();
        let pin = json!({"share":"Fotos","parts":["Familia","Año 2026"]});
        for _ in 0..2 {
            a.call("netPinSet", json!([id, pin, true])).unwrap();
        }
        a.call("netServerSave", json!([server])).unwrap();
        drop(a);
        let b = app();
        assert_eq!(
            b.call("netServers", json!([])).unwrap()["servers"][0]["pins"],
            json!([pin])
        );
        for bad in [
            json!({"share":"../Fotos","parts":[]}),
            json!({"share":"Fotos","parts":[".."]}),
            json!({"share":"Fotos","parts":["/tmp"]}),
        ] {
            assert!(b.call("netPinSet", json!([id, bad, true])).is_err());
        }
        b.call("netPinSet", json!([id, pin, false])).unwrap();
        assert_eq!(
            b.call("netServers", json!([])).unwrap()["servers"][0]["pins"],
            json!([])
        );
    }

    #[test]
    fn resolved_folder_stays_inside_the_mounted_share() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("share");
        fs::create_dir(&root).unwrap();
        std::os::unix::fs::symlink(temp.path(), root.join("outside")).unwrap();
        let pin = FolderPin {
            share: "Fotos".into(),
            parts: vec!["outside".into()],
        };
        assert!(pin.resolve(&root).is_err());
    }

    #[test]
    fn endpoint_credentials_are_scoped_to_protocol_port_user_and_domain() {
        let original = json!({"type":"smb", "host":"nas.local", "user":"owner"});
        let base = profile(&original).unwrap();
        for (field, value) in [
            ("type", json!("sshfs")),
            ("port", json!(1445)),
            ("user", json!("guest")),
            ("domain", json!("work")),
        ] {
            let mut other = original.clone();
            other[field] = value;
            assert_ne!(base.id, profile(&other).unwrap().id);
        }
        let mut same = original;
        same["host"] = json!("NAS.LOCAL");
        same["name"] = json!("Mi NAS");
        assert_eq!(base.id, profile(&same).unwrap().id);
    }

    #[test]
    fn saved_server_exposes_only_metadata_and_rejects_credential_redirection() {
        let temp = tempfile::tempdir().unwrap();
        let core = ExplorerCore::with_dirs(
            temp.path().join("home"),
            temp.path().join("config"),
            temp.path().join("cache"),
        )
        .unwrap();
        let saved = core.call("netServerSave",json!([{"type":"smb","host":"nas.local","user":"user","pass":"test-only","token":"test-only","policy":"open"}])).unwrap();
        assert!(!saved.to_string().contains("test-only"));
        let id = &saved["server"]["id"];
        assert!(core.call("netServerPolicy", json!([id, "login"])).is_err());
        assert!(core
            .call("saveCfg", json!([CONFIG,[{"pass":"test-only"}]]))
            .is_err());
        let mut data = storage::load(&core.config_dir, CONFIG, Value::Null).unwrap();
        assert!(!data.to_string().contains("test-only"));
        data[0]["host"] = json!("other.local");
        storage::save(&core.config_dir, CONFIG, &data).unwrap();
        assert!(core.call("netServerOpen", json!([id])).is_err());
    }

    #[test]
    fn autostart_follows_the_last_opted_in_server() {
        let temp = tempfile::tempdir().unwrap();
        let core = ExplorerCore::with_dirs(
            temp.path().join("home"),
            temp.path().join("config"),
            temp.path().join("cache"),
        )
        .unwrap();
        let desktop = temp
            .path()
            .join("autostart/com.dvguzman.tanatl-network.desktop");
        let mut ids = Vec::new();
        for host in ["one.local", "two.local"] {
            let result = core
                .call(
                    "netServerSave",
                    json!([{"type":"smb","host":host,"policy":"login"}]),
                )
                .unwrap();
            ids.push(result["server"]["id"].clone());
        }
        core.call("netServerPolicy", json!([ids[0], "open"]))
            .unwrap();
        assert!(desktop.is_file());
        core.call("netServerRemove", json!([ids[1]])).unwrap();
        assert!(!desktop.exists());
    }
}
