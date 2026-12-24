//! What the phone needs to know about this computer, and what the computer lacks.
use crate::ExplorerCore;
use serde_json::Value;
use std::{
    fs,
    net::{SocketAddr, TcpStream, ToSocketAddrs},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

pub(crate) struct Place {
    pub name: String,
    pub user: String,
    pub home: PathBuf,
    /// Tailscale first: it also works away from home.
    pub addresses: Vec<String>,
    /// Where this computer reaches its own SSH server.
    pub local: String,
    pub port: u16,
    /// What sshd runs for the temporary key.
    pub program: String,
    /// `authorized_keys` is somewhere else or keys are disabled.
    unsupported: Option<String>,
}

impl Place {
    pub fn here(core: &ExplorerCore) -> Self {
        let config = server_config(Path::new("/etc/ssh"));
        let addresses = addresses();
        let mut place = Self {
            name: fs::read_to_string("/proc/sys/kernel/hostname")
                .map(|name| name.trim().chars().take(60).collect())
                .unwrap_or_else(|_| "PC".into()),
            user: gio::glib::user_name().to_string_lossy().into(),
            home: core.home_dir.clone(),
            local: "127.0.0.1".into(),
            port: config.port,
            program: program(),
            unsupported: config.problem,
            addresses,
        };
        // A server that listens on some addresses only does not answer on the loopback.
        if !answers(&place.local, place.port) {
            if let Some(own) = place.addresses.iter().find(|own| answers(own, place.port)) {
                place.local = own.clone();
            }
        }
        #[cfg(test)]
        super::tests::adjust(&mut place);
        place
    }

    pub fn answers(&self) -> bool {
        answers(&self.local, self.port)
    }

    pub fn server_installed(&self) -> bool {
        ["/usr/bin/sshd", "/usr/sbin/sshd"]
            .iter()
            .any(|path| Path::new(path).is_file())
    }

    /// Why this computer cannot be linked even with everything installed.
    pub fn problem(&self) -> Option<String> {
        if self.user == "root" {
            return Some("Abre Tanatl con tu usuario, no como administrador.".into());
        }
        if self.program.is_empty() {
            return Some(
                "Instala Tanatl en una carpeta del sistema para conectar un celular.".into(),
            );
        }
        self.unsupported.clone()
    }

    /// The keys that the server itself shows, one per type, as `ssh-ed25519 AAAA…`.
    pub fn host_keys(&self) -> Vec<String> {
        let output = Command::new("ssh-keyscan")
            .args(["-T", "5", "-t", "ed25519,ecdsa,rsa", "-p"])
            .arg(self.port.to_string())
            .args(["--", &self.local])
            .stdin(Stdio::null())
            .output();
        let text = output.map(|output| output.stdout).unwrap_or_default();
        let mut keys: Vec<String> = String::from_utf8_lossy(&text)
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| Some(line.split_once(' ')?.1.to_owned()))
            .collect();
        // A phone prefers these. RSA only makes the code larger when there is another.
        keys.sort_by_key(|key| (key.starts_with("ssh-rsa"), !key.starts_with("ssh-ed25519")));
        if keys.first().is_some_and(|key| !key.starts_with("ssh-rsa")) {
            keys.retain(|key| !key.starts_with("ssh-rsa"));
        }
        keys
    }

    /// Installs what is missing with the package manager of the system.
    pub fn setup(&self, running: bool) -> Option<String> {
        let desktop = crate::desktop_link::status();
        let mut packages = Vec::new();
        let install = |name: &str| crate::tmux::installed(name);
        let (manager, server, service) = if install("pacman") {
            ("pacman -S --needed", "openssh", "sshd")
        } else if install("apt-get") {
            ("apt-get install", "openssh-server", "ssh")
        } else if install("dnf") {
            ("dnf install", "openssh-server", "sshd")
        } else if install("zypper") {
            ("zypper install", "openssh", "sshd")
        } else {
            return None;
        };
        if !self.server_installed() {
            packages.push(server);
        }
        if !install("tmux") {
            packages.push("tmux");
        }
        if desktop["supported"] == true && desktop["installed"] != true {
            packages.push("wayvnc");
        }
        let mut steps = Vec::new();
        if !packages.is_empty() {
            steps.push(format!("sudo {manager} {}", packages.join(" ")));
        }
        if !running {
            steps.push(format!("sudo systemctl enable --now {service}"));
            if firewall() {
                steps.push(self.open_port());
            }
        }
        (!steps.is_empty()).then(|| steps.join(" && "))
    }

    pub fn open_port(&self) -> String {
        format!("sudo ufw allow {}/tcp", self.port)
    }

    /// Folder of this session that no other user can enter.
    pub fn private_folder(&self) -> Result<PathBuf, String> {
        let folder = private_path();
        match fs::DirBuilder::new().mode(0o700).create(&folder) {
            Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => {
                return Err(format!("No se pudo preparar la conexión: {error}"));
            }
            _ => (),
        }
        let meta = fs::symlink_metadata(&folder).map_err(|error| error.to_string())?;
        if !meta.is_dir()
            || meta.uid() != rustix::process::getuid().as_raw()
            || meta.mode() & 0o077 != 0
        {
            return Err(format!("Revisa los permisos de {}.", folder.display()));
        }
        Ok(folder)
    }
}

/// sshd starts `tanatl --link-phone` in another session of the same user.
pub(super) fn private_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| format!("/run/user/{}", rustix::process::getuid().as_raw()).into())
        .join("tanatl")
}

/// Only root can read the rules of ufw, but not whether it is on.
pub(super) fn firewall() -> bool {
    fs::read_to_string("/etc/ufw/ufw.conf")
        .is_ok_and(|text| text.lines().any(|line| line.trim() == "ENABLED=yes"))
}

/// The path goes inside a quoted option that the login shell reads.
fn program() -> String {
    let path = std::env::current_exe().unwrap_or_default();
    let path = path.to_string_lossy();
    // An update replaces the program while it runs.
    let path = path.strip_suffix(" (deleted)").unwrap_or(&path);
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"/._-+".contains(&b);
    if path.starts_with('/') && path.bytes().all(plain) && Path::new(path).is_file() {
        path.into()
    } else {
        String::new()
    }
}

fn answers(host: &str, port: u16) -> bool {
    (host, port)
        .to_socket_addrs()
        .ok()
        .and_then(|mut found| found.next())
        .is_some_and(|address: SocketAddr| {
            TcpStream::connect_timeout(&address, Duration::from_millis(700)).is_ok()
        })
}

struct Config {
    port: u16,
    problem: Option<String>,
}

/// Only root can ask sshd for its configuration, so this reads the files. The first
/// value of each option wins, and what is inside `Match` does not count.
fn server_config(folder: &Path) -> Config {
    let mut port = None;
    let mut files = None;
    let mut keys = None;
    let mut parts: Vec<_> = fs::read_dir(folder.join("sshd_config.d"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|kind| kind == "conf"))
        .collect();
    parts.sort();
    parts.push(folder.join("sshd_config"));
    for part in parts {
        for line in fs::read_to_string(part).unwrap_or_default().lines() {
            let mut words = line
                .split(|c: char| c.is_whitespace() || c == '=')
                .filter(|word| !word.is_empty());
            let (Some(option), Some(value)) = (words.next(), words.next()) else {
                continue;
            };
            match option.to_ascii_lowercase().as_str() {
                "match" => break,
                "port" if port.is_none() => port = value.parse().ok(),
                "authorizedkeysfile" if files.is_none() => {
                    files = Some(std::iter::once(value).chain(words).any(|file| {
                        matches!(
                            file.trim_matches('"'),
                            ".ssh/authorized_keys" | "%h/.ssh/authorized_keys"
                        )
                    }));
                }
                "pubkeyauthentication" if keys.is_none() => {
                    keys = Some(!value.eq_ignore_ascii_case("no"));
                }
                _ => (),
            }
        }
    }
    let problem = if files == Some(false) {
        Some("sshd guarda las llaves permitidas en otra parte (AuthorizedKeysFile). Tanatl solo trabaja con ~/.ssh/authorized_keys.")
    } else if keys == Some(false) {
        Some("sshd no acepta llaves (PubkeyAuthentication no). Actívalas para conectar un celular.")
    } else {
        None
    };
    Config {
        port: port.unwrap_or(22),
        problem: problem.map(str::to_owned),
    }
}

/// Addresses that another device can use: real network cards, the default route and
/// Tailscale. Containers and virtual machines have networks of their own.
fn addresses() -> Vec<String> {
    let ip = |args: &[&str]| -> Value {
        Command::new("ip")
            .args(["-j", "-4"])
            .args(args)
            .stdin(Stdio::null())
            .output()
            .ok()
            .and_then(|output| serde_json::from_slice(&output.stdout).ok())
            .unwrap_or_default()
    };
    let route = ip(&["route", "show", "default"]);
    choose(&ip(&["address", "show", "up"]), &route, &|name| {
        Path::new("/sys/class/net")
            .join(name)
            .join("device")
            .exists()
    })
}

fn choose(cards: &Value, route: &Value, physical: &dyn Fn(&str) -> bool) -> Vec<String> {
    let rows = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let default: Vec<_> = rows(route)
        .iter()
        .filter_map(|row| row["dev"].as_str().map(str::to_owned))
        .collect();
    let mut found = Vec::new();
    for card in rows(cards) {
        let Some(name) = card["ifname"].as_str() else {
            continue;
        };
        let rank = if name.starts_with("tailscale") {
            0
        } else if default.iter().any(|dev| dev == name) {
            1
        } else if physical(name) {
            2
        } else {
            continue;
        };
        for address in rows(&card["addr_info"]) {
            if address["scope"] == "global" {
                if let Some(local) = address["local"].as_str() {
                    found.push((rank, local.to_owned()));
                }
            }
        }
    }
    found.sort();
    found.dedup();
    found.into_iter().map(|(_, local)| local).take(4).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn containers_are_not_a_way_in() {
        let card = |name: &str, ip: &str| json!({"ifname":name,"addr_info":[{"local":ip,"scope":"global"}]});
        let mut cards = vec![
            json!({"ifname":"lo","addr_info":[{"local":"127.0.0.1","scope":"host"}]}),
            card("wlan0", "192.0.2.8"),
            card("eth1", "198.51.100.2"),
            card("docker0", "172.17.0.1"),
            card("waydroid0", "192.168.240.1"),
            card("tailscale0", "100.64.0.9"),
        ];
        let route = json!([{"dst":"default","dev":"wlan0"}]);
        let physical = |name: &str| name == "wlan0" || name == "eth1";
        assert_eq!(
            choose(&json!(cards), &route, &physical),
            ["100.64.0.9", "192.0.2.8", "198.51.100.2"]
        );
        cards.truncate(1);
        assert!(choose(&json!(cards), &route, &physical).is_empty());
    }

    #[test]
    fn the_first_value_of_sshd_wins() {
        let dir = tempfile::tempdir().unwrap();
        let read = |main: &str, extra: &str| {
            fs::create_dir_all(dir.path().join("sshd_config.d")).unwrap();
            fs::write(dir.path().join("sshd_config"), main).unwrap();
            fs::write(dir.path().join("sshd_config.d/10.conf"), extra).unwrap();
            server_config(dir.path())
        };
        let usual = read("# Port 99\nAuthorizedKeysFile\t.ssh/authorized_keys\n", "");
        assert_eq!((usual.port, usual.problem), (22, None));
        let other = read(
            "Port 22\nMatch User x\nPubkeyAuthentication no\n",
            "Port=2222\n",
        );
        assert_eq!((other.port, other.problem), (2222, None));
        assert!(read("PubkeyAuthentication no\n", "").problem.is_some());
        assert!(read("AuthorizedKeysFile /etc/keys/%u\n", "")
            .problem
            .is_some());
        assert!(read(
            "AuthorizedKeysFile /etc/keys/%u %h/.ssh/authorized_keys\n",
            ""
        )
        .problem
        .is_none());
    }
}
