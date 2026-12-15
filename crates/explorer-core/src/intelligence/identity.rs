//! Identifies the program listening on Ollama's loopback port before any
//! fragment is sent to it.
//!
//! A loopback address proves nothing by itself: an SSH tunnel, a proxy or any
//! other program of the user can listen on 127.0.0.1:11434 and forward the
//! text elsewhere, and a matching UID only says who started it. Only `/proc`
//! and `/etc/passwd` are read, so no administrator privileges are needed.
//!
//! Accepted without asking:
//! - a process of the user whose executable is named `ollama` and, like its
//!   folder, belongs to root and is writable only by root (a system package);
//! - the `ollama` system account running inside `system.slice/ollama.service`.
//!   Only root or that account can own its socket.
//!
//! Anything else (root-owned forwarders such as `docker-proxy`, user-writable
//! binaries, unknown accounts, hidden processes) is reported and needs the
//! user's consent for that exact socket.
//!
//! The listener can be replaced between that check and the connection, so
//! [`bind`] repeats it for the connection itself before the first byte is
//! sent: the server end of that very socket must belong to the program that
//! was identified. This reduces the risk; it is not authentication. Root, or
//! code of the user able to control the identified Ollama process, can still
//! intercept the traffic.
use serde_json::{json, Value};
use std::{
    ffi::OsStr,
    fs,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const PORT: u16 = 11434;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Identity {
    pub(super) verified: bool,
    pub(super) description: String,
    /// Changes whenever the listening socket or its process changes, so a
    /// consent never carries over to a restarted or different listener.
    pub(super) key: String,
    /// Who may hold the server end of a connection, per listening socket.
    peers: Vec<Peer>,
    port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Peer {
    uid: u32,
    /// Processes of Tanatl's user holding the listening socket. Empty for
    /// another account, whose processes cannot be linked to sockets.
    pids: Vec<u32>,
}

/// A listener fragments may be sent to: identified, or accepted by the user
/// for that exact socket. Each connection is still checked with [`bind`].
#[derive(Debug)]
pub(super) struct Admitted {
    pub(super) description: String,
    verified: bool,
    peers: Vec<Peer>,
    pub(super) port: u16,
}

impl Identity {
    pub(super) fn json(&self) -> Value {
        json!({"ok":1,"verified":self.verified,"description":self.description,"key":self.key})
    }
}

struct Host<'a> {
    proc: &'a Path,
    passwd: &'a Path,
    /// Effective UID of Tanatl.
    me: u32,
    /// Owner expected for system binaries (root outside the tests).
    system: u32,
    port: u16,
}

fn system(port: u16) -> Host<'static> {
    Host {
        proc: Path::new("/proc"),
        passwd: Path::new("/etc/passwd"),
        me: rustix::process::geteuid().as_raw(),
        system: 0,
        port,
    }
}

pub(super) fn current() -> Result<Identity, String> {
    identify(&system(PORT))
}

/// The listener of another port, for tests with real sockets.
#[cfg(test)]
pub(super) fn current_on(port: u16) -> Result<Identity, String> {
    identify(&system(port))
}

/// The listener's identity, or a refusal that says why nothing was sent.
pub(super) fn admit(identity: Identity, consent: Option<&str>) -> Result<Admitted, String> {
    if identity.verified || consent == Some(identity.key.as_str()) {
        Ok(Admitted {
            description: identity.description,
            verified: identity.verified,
            peers: identity.peers,
            port: identity.port,
        })
    } else {
        Err(format!(
            "Tanatl no pudo verificar que el servicio de 127.0.0.1:{} sea Ollama ({}). No se envió ningún fragmento.",
            identity.port, identity.description
        ))
    }
}

/// Confirms who accepted the connection whose client end is
/// 127.0.0.1:`local`, before any byte is sent on it. The listener may have
/// been replaced since it was identified; a connection nobody can vouch for
/// is refused.
pub(super) fn bind(admitted: &Admitted, local: u16) -> Result<(), String> {
    bind_on(
        &system(admitted.port),
        admitted,
        local,
        Duration::from_secs(1),
    )
}

fn bind_on(host: &Host, admitted: &Admitted, local: u16, wait: Duration) -> Result<(), String> {
    let deadline = Instant::now() + wait;
    loop {
        match accepted(host.proc, host.port, local)? {
            // Until it is accepted, the server end has no descriptor to inspect.
            Some((uid, inode)) if uid != host.me || inode != 0 => {
                return served_by(host, admitted, uid, inode)
            }
            found if Instant::now() >= deadline => {
                return Err(format!(
                    "{}. No se envió ningún fragmento.",
                    if found.is_some() {
                        "Ollama no aceptó la conexión a tiempo para confirmar qué programa la atiende"
                    } else {
                        "No se encontró la conexión con Ollama en la tabla del sistema"
                    }
                ))
            }
            _ => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}

/// The server end belongs to the identified listener's account and, for
/// Tanatl's own user, every process holding it is one that held the listener
/// (and still passes the Ollama checks when the listener was verified).
fn served_by(host: &Host, admitted: &Admitted, uid: u32, inode: u64) -> Result<(), String> {
    let other = |what: String| {
        Err(format!(
            "La conexión la atendió un programa distinto del que se identificó ({what}). No se envió ningún fragmento."
        ))
    };
    let Some(peer) = admitted.peers.iter().find(|peer| peer.uid == uid) else {
        return other(format!("UID {uid}"));
    };
    if uid != host.me {
        return Ok(());
    }
    let (ok, text, pids) = own(host, inode);
    if pids.is_empty()
        || !pids.iter().all(|pid| peer.pids.contains(pid))
        || admitted.verified && !ok
    {
        return other(text);
    }
    Ok(())
}

/// `(uid, inode)` of the server end of the loopback connection from
/// 127.0.0.1:`local` to `port`: the kernel copies the listener's owner to it,
/// and accepting it gives it the accepting process's.
fn accepted(proc: &Path, port: u16, local: u16) -> Result<Option<(u32, u64)>, String> {
    let (port, local) = (format!("{port:04X}"), format!("{local:04X}"));
    for (table, address) in [
        ("tcp", "0100007F"),
        // A dual-stack listener sees the IPv4-mapped address.
        ("tcp6", "0000000000000000FFFF00000100007F"),
    ] {
        let text = match fs::read_to_string(proc.join("net").join(table)) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && table == "tcp6" => {
                continue
            }
            Err(error) => return Err(format!("No se pudo leer la tabla de conexiones · {error}")),
        };
        let (server, client) = (format!("{address}:{port}"), format!("{address}:{local}"));
        for line in text.lines().skip(1) {
            let fields: Vec<&str> = line.split_whitespace().collect();
            if fields.len() < 10 || fields[3] != "01" || fields[1] != server || fields[2] != client
            {
                continue;
            }
            if let (Ok(uid), Ok(inode)) = (fields[7].parse(), fields[9].parse()) {
                return Ok(Some((uid, inode)));
            }
        }
    }
    Ok(None)
}

fn identify(host: &Host) -> Result<Identity, String> {
    let sockets = listeners(host.proc, host.port)?;
    if sockets.is_empty() {
        return Err(format!(
            "Ollama no está escuchando en 127.0.0.1:{}",
            host.port
        ));
    }
    let mut verified = true;
    let mut parts = Vec::new();
    let mut keys = Vec::new();
    let mut peers = Vec::new();
    for (uid, inode) in sockets {
        let (ok, text, pids) = if uid == host.me {
            own(host, inode)
        } else {
            service(host, uid)
        };
        verified &= ok;
        if !parts.contains(&text) {
            parts.push(text);
        }
        keys.push(format!("{uid}:{inode}:{pids:?}"));
        peers.push(Peer {
            uid,
            pids: if uid == host.me { pids } else { Vec::new() },
        });
    }
    Ok(Identity {
        verified,
        description: parts.join(" · "),
        key: keys.join(","),
        peers,
        port: host.port,
    })
}

/// `(uid, inode)` of every listening socket that accepts 127.0.0.1:`port`.
fn listeners(proc: &Path, port: u16) -> Result<Vec<(u32, u64)>, String> {
    let port = format!("{port:04X}");
    let tables: [(&str, &[&str]); 2] = [
        ("tcp", &["0100007F", "00000000"]),
        // `::` (dual stack) and `::ffff:127.0.0.1`.
        (
            "tcp6",
            &[
                "00000000000000000000000000000000",
                "0000000000000000FFFF00000100007F",
            ],
        ),
    ];
    let mut found = Vec::new();
    for (table, addresses) in tables {
        let text = match fs::read_to_string(proc.join("net").join(table)) {
            Ok(text) => text,
            // IPv6 can be disabled.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && table == "tcp6" => {
                continue
            }
            Err(error) => return Err(format!("No se pudo leer la tabla de conexiones · {error}")),
        };
        for line in text.lines().skip(1) {
            let fields: Vec<&str> = line.split_whitespace().collect();
            if fields.len() < 10 || fields[3] != "0A" {
                continue;
            }
            let accepts = fields[1]
                .split_once(':')
                .is_some_and(|(address, p)| p == port && addresses.contains(&address));
            if let (true, Ok(uid), Ok(inode)) = (accepts, fields[7].parse(), fields[9].parse()) {
                if inode != 0 {
                    found.push((uid, inode));
                }
            }
        }
    }
    found.sort_unstable();
    found.dedup();
    Ok(found)
}

/// A socket owned by Tanatl's own user: every process holding it must be a
/// system-installed Ollama.
fn own(host: &Host, inode: u64) -> (bool, String, Vec<u32>) {
    let pids = holders(host.proc, inode);
    if pids.is_empty() {
        return (
            false,
            "un proceso de tu usuario que Tanatl no pudo identificar".into(),
            pids,
        );
    }
    let mut verified = true;
    let mut texts = Vec::new();
    for &pid in &pids {
        let base = host.proc.join(pid.to_string());
        let exe = fs::read_link(base.join("exe")).ok();
        let mut text = format!("PID {pid}");
        match &exe {
            Some(path) => text += &format!(" · {}", path.display()),
            None => text += " · programa desconocido",
        }
        if let Some(unit) = unit(&base) {
            text += &format!(" · {unit}");
        }
        match exe.as_deref().map(|path| binary(path, host.system)) {
            Some(Ok(())) => text.insert_str(0, "Ollama · "),
            Some(Err(reason)) => {
                verified = false;
                text += &format!(": {reason}");
            }
            None => verified = false,
        }
        texts.push(text);
    }
    (verified, texts.join(" · "), pids)
}

fn binary(path: &Path, system: u32) -> Result<(), &'static str> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if name.ends_with(" (deleted)") {
        return Err("el programa se reemplazó mientras se ejecutaba; reinicia Ollama");
    }
    if name != "ollama" {
        return Err("no es Ollama");
    }
    for part in [Some(path), path.parent()].into_iter().flatten() {
        let trusted =
            fs::metadata(part).is_ok_and(|meta| meta.uid() == system && meta.mode() & 0o022 == 0);
        if !trusted {
            return Err("el programa no pertenece al sistema y otro programa de tu usuario podría modificarlo");
        }
    }
    Ok(())
}

/// Processes with an open descriptor for the socket. Only processes of the
/// same user are visible; the rest are skipped.
fn holders(proc: &Path, inode: u64) -> Vec<u32> {
    let target = format!("socket:[{inode}]");
    let mut pids = Vec::new();
    for entry in fs::read_dir(proc).into_iter().flatten().flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        let holds = fs::read_dir(entry.path().join("fd"))
            .into_iter()
            .flatten()
            .flatten()
            .any(|fd| fs::read_link(fd.path()).is_ok_and(|t| t.as_os_str() == target.as_str()));
        if holds {
            pids.push(pid);
        }
    }
    pids.sort_unstable();
    pids
}

/// A socket owned by another account. Without privileges its process cannot
/// be linked to the socket, but only root or that account can own it.
fn service(host: &Host, uid: u32) -> (bool, String, Vec<u32>) {
    let account = account(host.passwd, uid);
    let name = account.clone().unwrap_or_else(|| format!("UID {uid}"));
    if uid == 0 {
        return (
            false,
            "un programa del administrador, como un contenedor o un reenvío de puertos, que Tanatl no puede identificar sin privilegios".into(),
            Vec::new(),
        );
    }
    if account.as_deref() != Some("ollama") || uid >= 1000 {
        return (
            false,
            format!("un programa de la cuenta {name}, que no es la cuenta de servicio de Ollama"),
            Vec::new(),
        );
    }
    let pids: Vec<u32> = processes(host.proc)
        .filter(|(_, base)| {
            effective_uid(base) == Some(uid)
                && unit_path(base)
                    .is_some_and(|path| path.ends_with("/system.slice/ollama.service"))
                && fs::read(base.join("cmdline")).is_ok_and(|cmd| {
                    let program = cmd.split(|b| *b == 0).next().unwrap_or_default();
                    Path::new(OsStr::from_bytes(program)).file_name() == Some("ollama".as_ref())
                })
        })
        .map(|(pid, _)| pid)
        .collect();
    if pids.is_empty() {
        return (
            false,
            format!("la cuenta ollama (UID {uid}), pero no se encontró el servicio ollama.service"),
            pids,
        );
    }
    (
        true,
        format!("Ollama · servicio del sistema ollama.service · cuenta ollama (UID {uid})"),
        pids,
    )
}

fn processes(proc: &Path) -> impl Iterator<Item = (u32, PathBuf)> {
    fs::read_dir(proc)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let pid = entry.file_name().to_str()?.parse().ok()?;
            Some((pid, entry.path()))
        })
}

fn effective_uid(base: &Path) -> Option<u32> {
    fs::read_to_string(base.join("status"))
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

fn unit_path(base: &Path) -> Option<String> {
    let text = fs::read_to_string(base.join("cgroup")).ok()?;
    let path = text
        .lines()
        .find_map(|line| line.strip_prefix("0::"))?
        .trim()
        .to_owned();
    Some(path)
}

fn unit(base: &Path) -> Option<String> {
    let path = unit_path(base)?;
    let last = path.rsplit('/').next()?;
    (last.ends_with(".service") || last.ends_with(".scope")).then(|| last.to_owned())
}

fn account(passwd: &Path, uid: u32) -> Option<String> {
    fs::read_to_string(passwd).ok()?.lines().find_map(|line| {
        let mut fields = line.split(':');
        let name = fields.next()?;
        (fields.nth(1)?.parse::<u32>().ok()? == uid).then(|| name.to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    const ME: u32 = 1000;
    const OLLAMA: u32 = 975;

    struct Fake {
        dir: tempfile::TempDir,
        system: u32,
    }

    impl Fake {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            fs::create_dir_all(dir.path().join("proc/net")).unwrap();
            // Linux always has the IPv4 table, even if empty.
            fs::write(
                dir.path().join("proc/net/tcp"),
                "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n",
            )
            .unwrap();
            fs::create_dir_all(dir.path().join("bin")).unwrap();
            fs::write(dir.path().join("bin/ollama"), b"").unwrap();
            fs::write(dir.path().join("bin/ssh"), b"").unwrap();
            fs::write(
                dir.path().join("passwd"),
                "root:x:0:0::/root:/bin/bash\nollama:x:975:975::/var/lib/ollama:/usr/bin/nologin\nnobody:x:65534:65534::/:/usr/bin/nologin\ndavid:x:1000:1000::/home/david:/bin/zsh\n",
            )
            .unwrap();
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
            // Files created here belong to the test user, who stands in for root.
            let system = fs::metadata(dir.path()).unwrap().uid();
            Self { dir, system }
        }
        fn path(&self, name: &str) -> PathBuf {
            self.dir.path().join(name)
        }
        fn listen(&self, table: &str, address: &str, uid: u32, inode: u64) {
            let file = self.path("proc/net").join(table);
            let mut text = fs::read_to_string(&file).unwrap_or_else(|_| {
                "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n".into()
            });
            text += &format!(
                "   0: {address}:2CAA 00000000:0000 0A 00000000:00000000 00:00000000 00000000 {uid:>5}        0 {inode} 1 0000000000000000 100 0 0 10 0\n"
            );
            fs::write(file, text).unwrap();
        }
        fn process(&self, pid: u32, exe: &str, inode: Option<u64>, cgroup: &str) {
            let base = self.path("proc").join(pid.to_string());
            fs::create_dir_all(base.join("fd")).unwrap();
            symlink(exe, base.join("exe")).unwrap();
            if let Some(inode) = inode {
                symlink(format!("socket:[{inode}]"), base.join("fd/3")).unwrap();
            }
            fs::write(base.join("cgroup"), format!("0::{cgroup}\n")).unwrap();
        }
        fn service(&self, pid: u32, uid: u32, program: &str, cgroup: &str) {
            let base = self.path("proc").join(pid.to_string());
            fs::create_dir_all(&base).unwrap();
            fs::write(
                base.join("status"),
                format!("Name:\tollama\nUid:\t{uid}\t{uid}\t{uid}\t{uid}\n"),
            )
            .unwrap();
            fs::write(base.join("cmdline"), format!("{program}\0serve\0")).unwrap();
            fs::write(base.join("cgroup"), format!("0::{cgroup}\n")).unwrap();
        }
        fn identify(&self) -> Result<Identity, String> {
            let proc = self.path("proc");
            let passwd = self.path("passwd");
            identify(&Host {
                proc: &proc,
                passwd: &passwd,
                me: ME,
                system: self.system,
                port: PORT,
            })
        }
        /// The server end of a connection from 127.0.0.1:`local`.
        fn connect(&self, table: &str, address: &str, local: u16, uid: u32, inode: u64) {
            let file = self.path("proc/net").join(table);
            let mut text = fs::read_to_string(&file).unwrap_or_else(|_| {
                "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n".into()
            });
            text += &format!(
                "   1: {address}:2CAA {address}:{local:04X} 01 00000000:00000000 00:00000000 00000000 {uid:>5}        0 {inode} 1 0000000000000000 20 4 30 10 -1\n"
            );
            fs::write(file, text).unwrap();
        }
        fn hold(&self, pid: u32, fd: u32, inode: u64) {
            symlink(
                format!("socket:[{inode}]"),
                self.path("proc")
                    .join(pid.to_string())
                    .join(format!("fd/{fd}")),
            )
            .unwrap();
        }
        fn bind(&self, admitted: &Admitted, local: u16) -> Result<(), String> {
            let proc = self.path("proc");
            let passwd = self.path("passwd");
            let host = Host {
                proc: &proc,
                passwd: &passwd,
                me: ME,
                system: self.system,
                port: PORT,
            };
            bind_on(&host, admitted, local, Duration::from_millis(50))
        }
    }

    const USER_UNIT: &str =
        "/user.slice/user-1000.slice/user@1000.service/app.slice/ollama.service";

    #[test]
    fn a_system_installed_ollama_of_the_user_is_accepted() {
        let fake = Fake::new();
        fake.listen("tcp", "0100007F", ME, 555);
        let exe = fake.path("bin/ollama");
        fake.process(42, exe.to_str().unwrap(), Some(555), USER_UNIT);
        let id = fake.identify().unwrap();
        assert!(id.verified, "{id:?}");
        assert!(id.description.starts_with("Ollama · PID 42"), "{id:?}");
        assert!(id.description.contains("ollama.service"), "{id:?}");
        assert_eq!(
            admit(id, None).unwrap().description.split(" · ").next(),
            Some("Ollama")
        );
    }

    #[test]
    fn a_matching_uid_alone_is_not_enough() {
        // An SSH tunnel (`ssh -L 11434:remoto:11434`) of the same user.
        let fake = Fake::new();
        fake.listen("tcp", "0100007F", ME, 555);
        fake.process(
            42,
            fake.path("bin/ssh").to_str().unwrap(),
            Some(555),
            "/user.slice/x.scope",
        );
        let id = fake.identify().unwrap();
        assert!(!id.verified);
        assert!(id.description.contains("no es Ollama"), "{id:?}");
        let refused = admit(id.clone(), None).unwrap_err();
        assert!(
            refused.contains("No se envió ningún fragmento"),
            "{refused}"
        );
        // A process of the user that cannot be found is not trusted either.
        let hidden = Fake::new();
        hidden.listen("tcp", "00000000", ME, 556);
        let id = hidden.identify().unwrap();
        assert!(!id.verified && id.description.contains("no pudo identificar"));
    }

    #[test]
    fn user_writable_replaced_or_shared_binaries_are_not_trusted() {
        let fake = Fake::new();
        fake.listen("tcp", "0100007F", ME, 555);
        let exe = fake.path("bin/ollama");
        fake.process(42, exe.to_str().unwrap(), Some(555), USER_UNIT);
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o666)).unwrap();
        let id = fake.identify().unwrap();
        assert!(
            !id.verified && id.description.contains("no pertenece al sistema"),
            "{id:?}"
        );
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(fake.path("bin"), fs::Permissions::from_mode(0o777)).unwrap();
        assert!(!fake.identify().unwrap().verified);
        fs::set_permissions(fake.path("bin"), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(fake.identify().unwrap().verified);

        let deleted = Fake::new();
        deleted.listen("tcp", "0100007F", ME, 555);
        let gone = format!("{} (deleted)", deleted.path("bin/ollama").display());
        deleted.process(42, &gone, Some(555), USER_UNIT);
        let id = deleted.identify().unwrap();
        assert!(
            !id.verified && id.description.contains("reemplazó"),
            "{id:?}"
        );

        // Another program holding the same socket can read its traffic.
        let shared = Fake::new();
        shared.listen("tcp", "0100007F", ME, 555);
        shared.process(
            42,
            shared.path("bin/ollama").to_str().unwrap(),
            Some(555),
            USER_UNIT,
        );
        shared.process(
            43,
            shared.path("bin/ssh").to_str().unwrap(),
            Some(555),
            USER_UNIT,
        );
        assert!(!shared.identify().unwrap().verified);
    }

    #[test]
    fn the_ollama_system_service_is_recognised_without_privileges() {
        let fake = Fake::new();
        fake.listen("tcp6", "00000000000000000000000000000000", OLLAMA, 700);
        fake.service(
            77,
            OLLAMA,
            "/usr/bin/ollama",
            "/system.slice/ollama.service",
        );
        let id = fake.identify().unwrap();
        assert!(id.verified, "{id:?}");
        assert!(id
            .description
            .contains("servicio del sistema ollama.service"));

        // The same account outside its unit, or another program, is not enough.
        let stray = Fake::new();
        stray.listen("tcp", "0100007F", OLLAMA, 700);
        stray.service(77, OLLAMA, "/usr/bin/socat", "/system.slice/ollama.service");
        stray.service(78, OLLAMA, "/usr/bin/ollama", "/user.slice/session-2.scope");
        assert!(!stray.identify().unwrap().verified);
    }

    #[test]
    fn root_forwarders_and_other_accounts_need_consent() {
        let docker = Fake::new();
        docker.listen("tcp", "00000000", 0, 800);
        let id = docker.identify().unwrap();
        assert!(
            !id.verified && id.description.contains("administrador"),
            "{id:?}"
        );

        let other = Fake::new();
        other.listen("tcp", "0100007F", 65534, 801);
        let id = other.identify().unwrap();
        assert!(!id.verified && id.description.contains("nobody"), "{id:?}");

        // Consent applies only to that exact socket.
        let key = id.key.clone();
        assert!(admit(id.clone(), Some(&key)).is_ok());
        assert!(admit(id, Some("0:1:[]")).is_err());
        other.listen("tcp", "0100007F", 65534, 802);
        let restarted = other.identify().unwrap();
        assert_ne!(restarted.key, key);
        assert!(admit(restarted, Some(&key)).is_err());
    }

    #[test]
    fn each_connection_must_be_served_by_the_identified_program() {
        let fake = Fake::new();
        fake.listen("tcp", "0100007F", ME, 555);
        let exe = fake.path("bin/ollama");
        fake.process(42, exe.to_str().unwrap(), Some(555), USER_UNIT);
        let admitted = admit(fake.identify().unwrap(), None).unwrap();
        // Ollama accepted the connection.
        fake.connect("tcp", "0100007F", 40000, ME, 600);
        fake.hold(42, 4, 600);
        fake.bind(&admitted, 40000).unwrap();

        // The listener was replaced after it was identified: a tunnel accepted.
        let ssh = fake.path("bin/ssh");
        fake.process(43, ssh.to_str().unwrap(), None, "/user.slice/x.scope");
        fake.connect("tcp", "0100007F", 40001, ME, 601);
        fake.hold(43, 4, 601);
        let refused = fake.bind(&admitted, 40001).unwrap_err();
        assert!(
            refused.contains("distinto") && refused.contains("No se envió ningún fragmento"),
            "{refused}"
        );
        // Ollama and another program share the accepted socket.
        fake.connect("tcp", "0100007F", 40002, ME, 602);
        fake.hold(42, 5, 602);
        fake.hold(43, 5, 602);
        assert!(fake.bind(&admitted, 40002).is_err());
        // Another account took the port.
        fake.connect("tcp", "0100007F", 40003, 65534, 0);
        assert!(fake
            .bind(&admitted, 40003)
            .unwrap_err()
            .contains("UID 65534"));
        // Not accepted yet: nothing tells who will read it.
        fake.connect("tcp", "0100007F", 40004, ME, 0);
        assert!(fake
            .bind(&admitted, 40004)
            .unwrap_err()
            .contains("no aceptó la conexión a tiempo"));
        assert!(fake
            .bind(&admitted, 40005)
            .unwrap_err()
            .contains("No se encontró la conexión"));
    }

    #[test]
    fn the_service_and_accepted_listeners_stay_bound_to_their_owner() {
        // The system service: only its account can own the server end.
        let service = Fake::new();
        service.listen("tcp6", "00000000000000000000000000000000", OLLAMA, 700);
        service.service(
            77,
            OLLAMA,
            "/usr/bin/ollama",
            "/system.slice/ollama.service",
        );
        let admitted = admit(service.identify().unwrap(), None).unwrap();
        let mapped = "0000000000000000FFFF00000100007F";
        service.connect("tcp6", mapped, 40010, OLLAMA, 0);
        service.bind(&admitted, 40010).unwrap();
        service.connect("tcp6", mapped, 40011, ME, 710);
        assert!(service.bind(&admitted, 40011).is_err());

        // A tunnel the user accepted: only that process may serve it.
        let tunnel = Fake::new();
        tunnel.listen("tcp", "0100007F", ME, 555);
        let ssh = tunnel.path("bin/ssh");
        tunnel.process(42, ssh.to_str().unwrap(), Some(555), "/user.slice/x.scope");
        let id = tunnel.identify().unwrap();
        let key = id.key.clone();
        let admitted = admit(id, Some(&key)).unwrap();
        tunnel.connect("tcp", "0100007F", 40020, ME, 600);
        tunnel.hold(42, 4, 600);
        tunnel.bind(&admitted, 40020).unwrap();
        tunnel.process(43, ssh.to_str().unwrap(), None, "/user.slice/y.scope");
        tunnel.connect("tcp", "0100007F", 40021, ME, 601);
        tunnel.hold(43, 4, 601);
        assert!(tunnel.bind(&admitted, 40021).is_err());
    }

    #[test]
    fn only_listeners_reachable_on_loopback_count() {
        let fake = Fake::new();
        // 192.168.1.1, an established connection and another port.
        fake.listen("tcp", "0101A8C0", ME, 900);
        let table = fake.path("proc/net/tcp");
        let text = fs::read_to_string(&table).unwrap()
            + "   1: 0100007F:2CAA 0100007F:9000 01 00000000:00000000 00:00000000 00000000  1000        0 901 1\n"
            + "   2: 0100007F:2CAB 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 902 1\n";
        fs::write(&table, text).unwrap();
        let missing = fake.identify().unwrap_err();
        assert!(missing.contains("no está escuchando"), "{missing}");
        fake.listen("tcp6", "0000000000000000FFFF00000100007F", ME, 903);
        assert!(fake.identify().is_ok());
    }

    #[test]
    fn the_real_proc_identifies_the_process_holding_the_socket() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let host = Host {
            proc: Path::new("/proc"),
            passwd: Path::new("/etc/passwd"),
            me: rustix::process::geteuid().as_raw(),
            system: 0,
            port,
        };
        let id = identify(&host).unwrap();
        // The test binary is not Ollama, so it is reported, not trusted.
        assert!(!id.verified);
        assert!(
            id.description
                .contains(&format!("PID {}", std::process::id())),
            "{id:?}"
        );
        // "Nothing listens" is covered with the simulated /proc: a test that
        // forks without exec may briefly inherit this socket.
        drop(listener);
    }
}
