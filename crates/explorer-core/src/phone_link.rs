//! «Conectar celular»: pairs a phone with this computer over its own SSH server.
//!
//! The code on the screen holds a key that is accepted for five minutes and can only
//! run `tanatl --link-phone`, which hands the public key of the phone to this process.
//! Nothing else listens on the network. The user compares six digits and accepts here;
//! only then does the key of the phone enter `authorized_keys`.
mod keys_file;
mod place;

use crate::{string_arg, ExplorerCore};
use base64::{
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE_NO_PAD},
    Engine,
};
use keys_file::KeysFile;
use place::Place;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Condvar, Mutex},
    thread,
    time::{Duration, Instant},
};

const MINUTES: i64 = 5;
const LINE_LIMIT: u64 = 4096;
const TICK: Duration = Duration::from_millis(200);
/// Everything before this mark is noise from the account's shell startup files.
const MARK: &str = "@@tanatl:link";
/// Comments in `authorized_keys` that belong to Tanatl.
const TEMPORARY: &str = "tanatl-enlace:";
const PHONE: &str = "tanatl:";

#[derive(Default)]
pub(crate) struct State {
    current: Mutex<Option<Arc<Link>>>,
    /// One change of `authorized_keys` at a time.
    file: Mutex<()>,
}

struct Link {
    id: String,
    place: Place,
    socket: PathBuf,
    deadline: Instant,
    step: Mutex<Step>,
    changed: Condvar,
}
struct Step {
    /// Grows with each change, so the interface can wait for the next one.
    version: u64,
    now: Now,
}
#[derive(Clone)]
enum Now {
    Waiting,
    Asking(Phone),
    Accepted(Value),
    Rejected,
    Closed,
}
#[derive(Clone)]
struct Phone {
    name: String,
    /// `ssh-ed25519 AAAA…`, without comment.
    key: String,
    code: String,
}

pub(crate) fn call(
    core: &ExplorerCore,
    method: &str,
    args: &[Value],
) -> Option<Result<Value, String>> {
    Some(match method {
        "phoneStatus" => Ok(status(&Place::here(core))),
        "phoneStart" => start(core, Place::here(core)),
        "phoneWait" => wait(core, args),
        "phoneAnswer" => answer(core, args),
        "phoneCancel" => cancel(core, args),
        "phoneRemove" => remove(core, args),
        _ => return None,
    })
}

// ── What this computer has ──

fn status(place: &Place) -> Value {
    let file = KeysFile::new(&place.home);
    let phones: Vec<_> = file
        .lines()
        .unwrap_or_default()
        .iter()
        .filter_map(|line| phone_line(line))
        .collect();
    let running = place.answers();
    json!({
        "ok": 1,
        "ssh": running,
        "installed": place.server_installed(),
        "tmux": crate::tmux::installed("tmux"),
        "addresses": place.addresses,
        "desktop": crate::desktop_link::status(),
        "problem": place.problem(),
        "command": place.setup(running),
        "firewall": place::firewall().then(|| place.open_port()),
        "phones": phones,
    })
}

/// The keys that Tanatl added. Any other line belongs to the user and is not shown.
fn phone_line(line: &str) -> Option<Value> {
    let mut fields = line.split_whitespace();
    let kind = fields.next().filter(|kind| *kind == "ssh-ed25519")?;
    let blob = fields.next()?;
    let (added, name) = fields.next()?.strip_prefix(PHONE)?.split_once(':')?;
    Some(json!({"name":name.replace('_', " "),"added":added,"key":format!("{kind} {blob}")}))
}

/// The command that installs what is missing, for the integrated terminal. The
/// interface never chooses it.
pub fn setup_command(core: &ExplorerCore) -> Option<String> {
    let place = Place::here(core);
    place.setup(place.answers())
}

// ── One connection ──

fn start(core: &ExplorerCore, place: Place) -> Result<Value, String> {
    if let Some(problem) = place.problem() {
        return Err(problem);
    }
    let mut current = core.phones.current.lock().unwrap();
    if let Some(old) = current.take() {
        close(core, &old, Now::Closed);
    }
    let hosts = place.host_keys();
    if hosts.is_empty() {
        return Err("El acceso SSH de este equipo no responde.".into());
    }
    if place.addresses.is_empty() {
        return Err("Este equipo no está conectado a ninguna red.".into());
    }
    let folder = place.private_folder()?;
    let id = random_id()?;
    let secret = tempfile::Builder::new()
        .prefix("llave-")
        .tempdir_in(&folder)
        .map_err(|error| error.to_string())?;
    let key = temporary_key(secret.path())?;
    let socket = folder.join(format!("{id}.sock"));
    let listener = UnixListener::bind(&socket).map_err(|error| error.to_string())?;
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))
        .and_then(|()| listener.set_nonblocking(true))
        .map_err(|error| error.to_string())?;

    let expires = chrono::Utc::now() + chrono::Duration::minutes(MINUTES);
    let text = json!({
        "v": 1, "id": id, "name": place.name, "user": place.user,
        "at": place.addresses, "port": place.port, "host": fingerprints(&hosts),
        "key": URL_SAFE_NO_PAD.encode(key.seed), "until": expires.timestamp(),
    });
    let text = format!("tanatl-pc:{text}");
    let picture = picture(&text)?;
    let line = format!(
        "restrict,command=\"{} --link-phone {id}\",expiry-time=\"{}\" {} {TEMPORARY}{id}",
        place.program,
        expires.format("%Y%m%d%H%M%SZ"),
        key.public
    );
    let link = Arc::new(Link {
        id: id.clone(),
        socket,
        deadline: Instant::now() + Duration::from_secs(MINUTES as u64 * 60),
        step: Mutex::new(Step {
            version: 0,
            now: Now::Waiting,
        }),
        changed: Condvar::new(),
        place,
    });
    let listening = link.clone();
    thread::spawn(move || listen(&listening, &listener));
    let added = {
        let _guard = core.phones.file.lock().unwrap();
        KeysFile::new(&link.place.home).change(|lines| {
            lines.retain(|line| !is_temporary(line));
            lines.push(line);
        })
    };
    // A code that cannot work is worse than an error here.
    let checked = added.and_then(|()| check(&link, &secret.path().join("llave"), &hosts));
    drop(secret);
    if let Err(error) = checked {
        close(core, &link, Now::Closed);
        return Err(error);
    }
    *current = Some(link);
    Ok(json!({
        "ok": 1, "id": id, "text": text, "picture": picture,
        "seconds": MINUTES * 60, "version": 0,
    }))
}

struct TemporaryKey {
    public: String,
    seed: [u8; 32],
}

fn temporary_key(folder: &Path) -> Result<TemporaryKey, String> {
    let file = folder.join("llave");
    let made = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "", "-f"])
        .arg(&file)
        .stdin(Stdio::null())
        .output()
        .map_err(|_| "Falta OpenSSH en este equipo.")?;
    if !made.status.success() {
        return Err("No se pudo crear la llave temporal.".into());
    }
    let private = fs::read_to_string(&file).map_err(|error| error.to_string())?;
    let public = fs::read_to_string(file.with_extension("pub")).map_err(|e| e.to_string())?;
    let public = public.split_whitespace().take(2).collect::<Vec<_>>();
    Ok(TemporaryKey {
        seed: seed(&private).ok_or("No se pudo leer la llave temporal.")?,
        public: public.join(" "),
    })
}

/// The 32 secret bytes of an unencrypted Ed25519 key in the format of OpenSSH.
fn seed(private: &str) -> Option<[u8; 32]> {
    let body: String = private
        .lines()
        .filter(|line| !line.starts_with("-----"))
        .collect();
    let bytes = STANDARD.decode(body).ok()?;
    let mut rest = bytes.strip_prefix(b"openssh-key-v1\0")?;
    for _ in 0..3 {
        field(&mut rest)?;
    }
    rest = rest.strip_prefix(&[0, 0, 0, 1])?;
    field(&mut rest)?;
    let mut secret = field(&mut rest)?.get(8..)?;
    if field(&mut secret)? != b"ssh-ed25519" {
        return None;
    }
    field(&mut secret)?;
    field(&mut secret)?.get(..32)?.try_into().ok()
}

fn field<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (size, tail) = rest.split_first_chunk::<4>()?;
    let (value, tail) = tail.split_at_checked(u32::from_be_bytes(*size) as usize)?;
    *rest = tail;
    Some(value)
}

fn fingerprints(hosts: &[String]) -> Vec<String> {
    hosts
        .iter()
        .filter_map(|line| STANDARD.decode(line.split_whitespace().nth(1)?).ok())
        .map(|blob| STANDARD_NO_PAD.encode(Sha256::digest(blob)))
        .collect()
}

fn random_id() -> Result<String, String> {
    let mut bytes = [0; 16];
    fs::File::open("/dev/urandom")
        .and_then(|mut source| source.read_exact(&mut bytes))
        .map_err(|error| error.to_string())?;
    Ok(URL_SAFE_NO_PAD.encode(bytes).replace(['-', '_'], "x"))
}

/// Rows of the QR code, one character per square.
fn picture(text: &str) -> Result<Vec<String>, String> {
    let code = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Low)
        .map_err(|_| "Este equipo tiene demasiadas direcciones de red.")?;
    Ok((0..code.size())
        .map(|y| {
            (0..code.size())
                .map(|x| if code.get_module(x, y) { '1' } else { '0' })
                .collect()
        })
        .collect())
}

/// Enters this computer with the temporary key, as the phone will do.
fn check(link: &Link, key: &Path, hosts: &[String]) -> Result<(), String> {
    let known = key.with_file_name("conocidos");
    let lines: String = hosts
        .iter()
        .map(|host| format!("tanatl {host}\n"))
        .collect();
    fs::write(&known, lines).map_err(|error| error.to_string())?;
    let mut child = Command::new("ssh")
        .args(["-F", "/dev/null", "-T", "-p", &link.place.port.to_string()])
        .arg("-i")
        .arg(key)
        .args(["-o", "IdentitiesOnly=yes", "-o", "IdentityAgent=none"])
        .args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=6"])
        .args([
            "-o",
            "StrictHostKeyChecking=yes",
            "-o",
            "HostKeyAlias=tanatl",
        ])
        .args(["-o", "GlobalKnownHostsFile=/dev/null", "-o"])
        .arg(format!("UserKnownHostsFile=\"{}\"", known.display()))
        .args(["-l", &link.place.user, "--", &link.place.local, "tanatl"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Falta OpenSSH en este equipo.")?;
    if let Some(mut input) = child.stdin.take() {
        let _ = input.write_all(b"{\"check\":true}\n");
        let _ = input.flush();
        let end = Instant::now() + Duration::from_secs(12);
        while Instant::now() < end && matches!(child.try_wait(), Ok(None)) {
            thread::sleep(Duration::from_millis(20));
        }
    }
    let _ = child.kill();
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if String::from_utf8_lossy(&output.stdout).contains("\"state\":\"ready\"") {
        return Ok(());
    }
    Err("El acceso SSH de este equipo está activo, pero no dejó entrar a tu usuario con una llave. Revisa los permisos de tu carpeta personal y la configuración de sshd (PubkeyAuthentication, AllowUsers).".into())
}

/// Attends the phones until the user decides or the code expires.
fn listen(link: &Arc<Link>, listener: &UnixListener) {
    while Instant::now() < link.deadline && !link.over() {
        match listener.accept() {
            Ok((stream, _)) => {
                let link = link.clone();
                thread::spawn(move || {
                    let _ = attend(&link, stream);
                });
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => thread::sleep(TICK),
            Err(_) => break,
        }
    }
    let _ = fs::remove_file(&link.socket);
    link.set(|now| (!now.over()).then_some(Now::Closed));
}

impl Now {
    fn over(&self) -> bool {
        matches!(self, Self::Accepted(_) | Self::Rejected | Self::Closed)
    }
}
impl Link {
    fn over(&self) -> bool {
        self.step.lock().unwrap().now.over()
    }
    fn now(&self) -> Now {
        self.step.lock().unwrap().now.clone()
    }
    /// Changes the step if `next` gives one. Says whether it did.
    fn set(&self, next: impl FnOnce(&Now) -> Option<Now>) -> bool {
        let mut step = self.step.lock().unwrap();
        let Some(now) = next(&step.now) else {
            return false;
        };
        step.now = now;
        step.version += 1;
        self.changed.notify_all();
        true
    }
}

fn attend(link: &Link, mut stream: UnixStream) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut line = String::new();
    BufReader::new((&stream).take(LINE_LIMIT)).read_line(&mut line)?;
    let request: Value = serde_json::from_str(&line).unwrap_or_default();
    if request["check"] == true {
        return stream.write_all(b"{\"state\":\"ready\"}\n");
    }
    let Some(phone) = Phone::read(&link.id, &request) else {
        return stream.write_all(b"{\"state\":\"invalid\"}\n");
    };
    let own = phone.key.clone();
    if !link.set(|now| matches!(now, Now::Waiting).then(|| Now::Asking(phone))) {
        return stream.write_all(b"{\"state\":\"busy\"}\n");
    }
    stream.write_all(b"{\"state\":\"waiting\"}\n")?;
    stream.set_read_timeout(Some(TICK))?;
    loop {
        let reply = match link.now() {
            Now::Accepted(details) => details,
            Now::Rejected => json!({"state":"rejected"}),
            Now::Closed => json!({"state":"expired"}),
            _ => match stream.read(&mut [0; 64]) {
                Err(error)
                    if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
                {
                    continue
                }
                Ok(count) if count > 0 => continue,
                // The phone left before the answer, so another try can use the same code.
                _ => {
                    if link.set(|now| {
                        matches!(now, Now::Asking(phone) if phone.key == own)
                            .then_some(Now::Waiting)
                    }) {
                        return Ok(());
                    }
                    // The answer arrived meanwhile.
                    continue;
                }
            },
        };
        return stream.write_all(format!("{reply}\n").as_bytes());
    }
}

impl Phone {
    fn read(id: &str, request: &Value) -> Option<Self> {
        let mut fields = request["key"].as_str()?.split(' ');
        let (kind, text) = (fields.next()?, fields.next()?);
        let blob = STANDARD.decode(text).ok()?;
        let mut rest = blob.as_slice();
        let valid = request["v"] == 1
            && kind == "ssh-ed25519"
            && fields.next().is_none()
            && field(&mut rest)? == kind.as_bytes()
            && field(&mut rest)?.len() == 32
            && rest.is_empty();
        let name: String = request["name"]
            .as_str()?
            .chars()
            .map(|c| if c.is_whitespace() { ' ' } else { c })
            .filter(|c| c.is_alphanumeric() || " .-()".contains(*c))
            .take(40)
            .collect();
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        valid.then(|| Self {
            name: if name.is_empty() {
                "Celular".into()
            } else {
                name
            },
            key: format!("{kind} {text}"),
            code: code(id, &blob),
        })
    }
}

/// Six digits that both screens calculate on their own. Another key gives other digits.
fn code(id: &str, blob: &[u8]) -> String {
    let digest = Sha256::new()
        .chain_update(b"tanatl-pc-1\0")
        .chain_update(id.as_bytes())
        .chain_update(b"\0")
        .chain_update(blob)
        .finalize();
    let number = digest[..8]
        .iter()
        .fold(0_u64, |number, byte| number << 8 | u64::from(*byte));
    format!("{:06}", number % 1_000_000)
}

/// Waits for something newer than the version that the interface already shows.
fn wait(core: &ExplorerCore, args: &[Value]) -> Result<Value, String> {
    let link = find(core, args)?;
    let seen = args.get(1).and_then(Value::as_u64).unwrap_or_default();
    let step = link.step.lock().unwrap();
    let step = link
        .changed
        .wait_while(step, |step| step.version <= seen && !step.now.over())
        .unwrap();
    let mut reply = match &step.now {
        Now::Waiting => json!({"state":"waiting"}),
        Now::Asking(phone) => json!({"state":"asking","name":phone.name,"code":phone.code}),
        Now::Accepted(_) => json!({"state":"accepted"}),
        Now::Rejected => json!({"state":"rejected"}),
        Now::Closed => json!({"state":"closed"}),
    };
    let expired = matches!(step.now, Now::Closed);
    reply["ok"] = json!(1);
    reply["version"] = json!(step.version);
    drop(step);
    if expired {
        forget(core, &link);
        clean(core, &link.place.home);
    }
    Ok(reply)
}

fn find(core: &ExplorerCore, args: &[Value]) -> Result<Arc<Link>, String> {
    let id = string_arg(args, 0)?;
    core.phones
        .current
        .lock()
        .unwrap()
        .as_ref()
        .filter(|link| link.id == id)
        .cloned()
        .ok_or_else(|| "Este código ya no está activo.".into())
}

fn answer(core: &ExplorerCore, args: &[Value]) -> Result<Value, String> {
    let link = find(core, args)?;
    let code = string_arg(args, 1)?;
    let accept = args.get(2) == Some(&json!(true));
    let Now::Asking(phone) = link.now() else {
        return Err("El celular ya no está esperando. Inténtalo de nuevo.".into());
    };
    // The answer is for the phone that the user saw, not for one that came later.
    if phone.code != code {
        return Err("Llegó la petición de otro equipo. Revisa el código.".into());
    }
    if !accept {
        close(core, &link, Now::Rejected);
        forget(core, &link);
        return Ok(json!({"ok":1}));
    }
    let line = format!(
        "{} {PHONE}{}:{}",
        phone.key,
        chrono::Local::now().format("%Y-%m-%d"),
        phone.name.replace(' ', "_")
    );
    {
        let _guard = core.phones.file.lock().unwrap();
        KeysFile::new(&link.place.home).change(|lines| {
            lines.retain(|old| !is_temporary(old) && !has_key(old, &phone.key));
            lines.push(line);
        })?;
    }
    let desktop = crate::desktop_link::status();
    let details = json!({
        "state": "accepted",
        "tmux": crate::tmux::installed("tmux"),
        "desktop": desktop["on"] == true,
    });
    let sent = link.set(|now| {
        matches!(now, Now::Asking(now) if now.key == phone.key).then_some(Now::Accepted(details))
    });
    forget(core, &link);
    if !sent {
        // It left in the last moment. A key that nobody uses must not stay.
        let _guard = core.phones.file.lock().unwrap();
        KeysFile::new(&link.place.home)
            .change(|lines| lines.retain(|old| !has_key(old, &phone.key)))?;
        return Err("El celular se desconectó antes de terminar. Inténtalo de nuevo.".into());
    }
    Ok(json!({"ok":1}))
}

fn cancel(core: &ExplorerCore, args: &[Value]) -> Result<Value, String> {
    if let Ok(link) = find(core, args) {
        close(core, &link, Now::Closed);
        forget(core, &link);
    }
    Ok(json!({"ok":1}))
}

fn close(core: &ExplorerCore, link: &Link, end: Now) {
    link.set(|now| (!now.over()).then_some(end));
    clean(core, &link.place.home);
}

fn forget(core: &ExplorerCore, link: &Link) {
    let mut current = core.phones.current.lock().unwrap();
    if current.as_ref().is_some_and(|now| now.id == link.id) {
        *current = None;
    }
}

fn is_temporary(line: &str) -> bool {
    line.split_whitespace()
        .next_back()
        .is_some_and(|comment| comment.starts_with(TEMPORARY))
}
fn has_key(line: &str, key: &str) -> bool {
    phone_line(line).is_some_and(|phone| phone["key"] == key)
}

fn clean(core: &ExplorerCore, home: &Path) {
    let _guard = core.phones.file.lock().unwrap();
    let file = KeysFile::new(home);
    if file
        .lines()
        .is_ok_and(|lines| lines.iter().any(|line| is_temporary(line)))
    {
        let _ = file.change(|lines| lines.retain(|line| !is_temporary(line)));
    }
}

/// Removes the temporary keys and the sockets of a Tanatl that ended without warning.
/// The keys had expired or were about to.
pub fn sweep(core: &ExplorerCore) {
    clean(core, &core.home_dir);
    let Ok(files) = fs::read_dir(place::private_path()) else {
        return;
    };
    for path in files.flatten().map(|file| file.path()) {
        // Only an abandoned socket refuses the connection.
        let abandoned = path.extension().is_some_and(|end| end == "sock")
            && UnixStream::connect(&path)
                .is_err_and(|error| error.kind() == ErrorKind::ConnectionRefused);
        if abandoned {
            let _ = fs::remove_file(path);
        }
    }
}

/// Ends the pending code when the window that shows it closes.
pub fn stop(core: &ExplorerCore) {
    let link = core.phones.current.lock().unwrap().take();
    if let Some(link) = link {
        close(core, &link, Now::Closed);
        let _ = fs::remove_file(&link.socket);
    }
}

fn remove(core: &ExplorerCore, args: &[Value]) -> Result<Value, String> {
    let key = string_arg(args, 0)?;
    let _guard = core.phones.file.lock().unwrap();
    KeysFile::new(&core.home_dir)
        .change(|lines| lines.retain(|line| !has_key(line, key)))
        .map(|()| json!({"ok":1}))
}

// ── The other side: what sshd runs for the temporary key ──

/// `tanatl --link-phone ID`: joins the phone with the window that shows the code.
pub fn relay(id: &str) -> Result<(), String> {
    println!("{MARK}");
    let gone = || {
        println!("{}", json!({"state":"expired"}));
        "El código ya no está activo.".to_owned()
    };
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(gone());
    }
    let socket = place::private_path().join(format!("{id}.sock"));
    let mut stream = UnixStream::connect(socket).map_err(|_| gone())?;
    crate::desktop_link::join(&mut stream)
}

#[cfg(test)]
mod tests;
