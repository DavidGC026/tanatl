//! Read-only health report of a Linux server over SSH, plus the logs and restarts
//! the user asks for. Nothing is installed on the server: it runs one POSIX script
//! with the tools already there, and what is missing is reported as unavailable.
use crate::{
    network,
    sshfs::{
        self,
        exec::{self, MARK},
    },
    ExplorerCore,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Duration,
};

const LIMIT: usize = 200;

// Double quotes only: `exec::run` wraps the script in single quotes.
const PROBE: &str = r##"
export LC_ALL=C PATH="$PATH:/usr/local/bin:/usr/local/sbin:/usr/sbin:/sbin"
exec 2>/dev/null
m() { echo; echo "@@tanatl:$1"; }
t() { if command -v timeout >/dev/null; then timeout 5 "$@"; else "$@"; fi; }
m host; uname -n
m kernel; uname -sr
m os; head -c 2048 /etc/os-release
m dsm; head -c 1024 /etc.defaults/VERSION
m cpu; head -n 1 /proc/stat; sleep 1; head -n 1 /proc/stat
m cpus; getconf _NPROCESSORS_ONLN || grep -c ^processor /proc/cpuinfo
m uptime; cat /proc/uptime
m load; cat /proc/loadavg
m memory; head -n 60 /proc/meminfo
m disks; { t df -P -k -l || t df -P -k; } | head -c 12000
m readonly; while read -r d p f o r; do case "$o" in ro|ro,*) echo "$p";; esac; done < /proc/mounts | head -c 12000
m raid; head -c 6000 /proc/mdstat
m pools; if command -v zpool >/dev/null; then t zpool list -H -o name,health | head -n 50; fi
m units; if [ -d /run/systemd/system ]; then echo "#systemd"; t systemctl list-units --failed --plain --no-legend --no-pager | head -n 50; fi
m containers
for c in docker podman; do
  if command -v $c >/dev/null; then
    if o=$(t $c ps -a --format "{{.Names}}|{{.State}}|{{.Status}}|{{.Image}}"); then echo "#$c"; echo "$o" | head -n 200 | head -c 20000; else echo "!$c"; fi
    break
  fi
done
m reboot; if [ -e /run/reboot-required ] || [ -e /var/run/reboot-required ]; then echo yes; fi
m end
exit 0
"##;

pub(crate) fn call(
    core: &ExplorerCore,
    method: &str,
    server: &Value,
    args: &[Value],
) -> Result<Value, String> {
    let reply = |result: Result<Value, Value>| Ok(result.unwrap_or_else(|failure| failure));
    match method {
        "serverHealth" => {
            reply(exec::run(core, server, PROBE, Duration::from_secs(40)).map(|text| report(&text)))
        }
        "serverTerminal" => {
            let persistent = args.last().is_some_and(|o| o["persistent"] == true);
            // Only a saved key can come back alone after a cut.
            let keyed = server["identity"]
                .as_str()
                .is_some_and(|key| !key.is_empty());
            reply(
                exec::terminal(core, server, persistent)
                    .map(|argv| json!({"ok":1,"argv":argv,"persistent":persistent,"keyed":keyed})),
            )
        }
        "serverLog" => {
            let target = Target::parse(args)?;
            reply(
                exec::run(core, server, &target.log(), Duration::from_secs(25)).map(|text| {
                    let log = text.split_once('\n').map_or("", |(_, log)| log).trim_end();
                    json!({"ok":1,"log":log})
                }),
            )
        }
        "serverRestart" => {
            let target = Target::parse(args)?;
            reply(
                exec::run(core, server, &target.restart(), Duration::from_secs(90))
                    .map(|text| restarted(&text)),
            )
        }
        _ => Err(format!("Operación no disponible: {method}")),
    }
}

/// A service or container named by the interface. The name goes into a script, so
/// only the characters systemd and container engines use for names are accepted.
enum Target {
    Unit(String),
    Container(&'static str, String),
}
impl Target {
    fn parse(args: &[Value]) -> Result<Self, String> {
        let name = crate::string_arg(args, 2)?;
        if name.len() > 200
            || !name.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"@._:-".contains(&b))
        {
            return Err("Este nombre no se puede usar desde aquí. Abre la terminal.".into());
        }
        match crate::string_arg(args, 1)? {
            "unit" => Ok(Self::Unit(name.into())),
            "docker" => Ok(Self::Container("docker", name.into())),
            "podman" => Ok(Self::Container("podman", name.into())),
            _ => Err("Elige un servicio o contenedor.".into()),
        }
    }
    fn log(&self) -> String {
        let command = match self {
            Self::Unit(name) => format!("journalctl -u {name} -n 200 --no-pager -o short-iso"),
            Self::Container(engine, name) => format!("{engine} logs --tail 200 {name}"),
        };
        format!("{ENVIRONMENT}echo \"{MARK}log\"; {command} 2>&1 | tail -c 48000; exit 0")
    }
    fn restart(&self) -> String {
        let command = match self {
            // Never prompts: without permission it fails and says so.
            Self::Unit(name) => format!(
                "if [ \"$(id -u)\" = 0 ]; then systemctl restart {name}; else sudo -n systemctl restart {name}; fi"
            ),
            Self::Container(engine, name) => format!("{engine} restart {name}"),
        };
        format!(
            "{ENVIRONMENT}o=$({command} 2>&1); r=$?; echo \"{MARK}$r\"; echo \"$o\" | head -c 600; exit 0"
        )
    }
}
const ENVIRONMENT: &str =
    "export LC_ALL=C PATH=\"$PATH:/usr/local/bin:/usr/local/sbin:/usr/sbin:/sbin\"; ";

fn restarted(text: &str) -> Value {
    let (code, detail) = text.split_once('\n').unwrap_or((text, ""));
    if code.trim() == format!("{MARK}0") {
        return json!({"ok":1});
    }
    let detail = detail.trim();
    let error = if detail.contains("sudo:") {
        "Tu usuario no puede reiniciar servicios sin escribir su contraseña. Abre la terminal y usa sudo systemctl restart.".to_owned()
    } else if detail.is_empty() {
        "El servidor no pudo completar el reinicio.".into()
    } else {
        format!("El servidor no pudo completar el reinicio · {detail}")
    };
    json!({"ok":0,"code":"restart","error":error})
}

pub(crate) fn mount_space(core: &ExplorerCore, path: &str) -> Result<Value, String> {
    let path = PathBuf::from(path);
    // Only exact mounts: any other path belongs to `folderSpace`.
    let listed = |mounts: &[Value]| {
        mounts
            .iter()
            .any(|m| m["path"].as_str().map(Path::new) == Some(path.as_path()))
    };
    if !listed(&sshfs::list_mounted(core)) && !listed(&network::list_mounted()) {
        return Err("Esta carpeta de red ya no está conectada.".into());
    }
    match exec::space(&path) {
        Some((total, used, free)) if total > 0 => {
            Ok(json!({"ok":1,"total":total,"used":used,"free":free}))
        }
        _ => Err("El equipo no informó el espacio de esta carpeta.".into()),
    }
}

fn sections(text: &str) -> HashMap<&str, Vec<&str>> {
    let mut found: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut current = None;
    for line in text.lines() {
        if let Some(name) = line.strip_prefix(MARK) {
            // Repeated marks can only come from the server's own data: keep the first.
            current = (!found.contains_key(name)).then_some(name);
            if let Some(name) = current {
                found.insert(name, Vec::new());
            }
        } else if let Some(name) = current.filter(|_| !line.trim().is_empty()) {
            found.get_mut(name).unwrap().push(line);
        }
    }
    found
}

fn report(text: &str) -> Value {
    let found = sections(text);
    let lines = |name: &str| found.get(name).map(Vec::as_slice).unwrap_or_default();
    let first = |name: &str| lines(name).first().map(|line| line.trim());
    let number = |name: &str| -> Option<f64> {
        first(name)?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
            .filter(|n: &f64| n.is_finite())
    };
    let (memory, swap) = memory(lines("memory"));
    let load: Vec<f64> = first("load")
        .unwrap_or_default()
        .split_whitespace()
        .take(3)
        .filter_map(|n| n.parse().ok())
        .collect();
    json!({
        "ok": 1,
        "hostname": first("host"),
        "os": system_name(lines("os"), lines("dsm")),
        "kernel": first("kernel"),
        "uptime": number("uptime").map(|s| s as u64),
        "load": load,
        "cpus": number("cpus").map(|n| n as u64),
        "cpu": cpu(lines("cpu")),
        "memory": memory,
        "swap": swap,
        "disks": disks(lines("disks"), lines("readonly")),
        "arrays": arrays(lines("raid")),
        "pools": lines("pools").iter().filter_map(|line| {
            let mut fields = line.split_whitespace();
            Some(json!({"name":fields.next()?,"health":fields.next()?}))
        }).collect::<Vec<_>>(),
        "units": units(lines("units")),
        "containers": containers(lines("containers")),
        "reboot": first("reboot") == Some("yes"),
        // The server closed the connection, or a tool hung, before the script ended.
        "partial": !found.contains_key("end"),
    })
}

fn system_name(os: &[&str], dsm: &[&str]) -> Option<String> {
    let value = |lines: &[&str], key: &str| {
        lines.iter().find_map(|line| {
            let (name, value) = line.split_once('=')?;
            let value = value.trim().trim_matches(['"', '\'']);
            (name == key && !value.is_empty()).then(|| value.to_owned())
        })
    };
    value(dsm, "productversion")
        .map(|version| format!("Synology DSM {version}"))
        .or_else(|| value(os, "PRETTY_NAME"))
        .or_else(|| value(os, "NAME"))
}

/// Busy percentage between two samples of `/proc/stat`.
fn cpu(lines: &[&str]) -> Option<f64> {
    let sample = |line: &&str| -> Option<(u64, u64)> {
        let fields: Vec<u64> = line
            .strip_prefix("cpu ")?
            .split_whitespace()
            .take(8)
            .map(|n| n.parse().ok())
            .collect::<Option<_>>()?;
        // idle + iowait
        Some((fields.iter().sum(), fields.get(3)? + fields.get(4)?))
    };
    let [before, after] = lines else { return None };
    let ((total, idle), (total_after, idle_after)) = (sample(before)?, sample(after)?);
    let elapsed = total_after.checked_sub(total).filter(|n| *n > 0)?;
    let idle = idle_after.saturating_sub(idle).min(elapsed);
    Some(((elapsed - idle) as f64 / elapsed as f64 * 1000.0).round() / 10.0)
}

fn memory(lines: &[&str]) -> (Value, Value) {
    let field = |name: &str| -> Option<u64> {
        lines.iter().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            (key == name)
                .then(|| value.split_whitespace().next()?.parse::<u64>().ok())
                .flatten()
                .and_then(|kib| kib.checked_mul(1024))
        })
    };
    let usage = |total: Option<u64>, free: Option<u64>| match (total, free) {
        (Some(total), Some(free)) if total > 0 => {
            json!({"total":total,"used":total.saturating_sub(free)})
        }
        _ => Value::Null,
    };
    // Kernels older than 3.14, still common on NAS, do not report MemAvailable.
    let available = field("MemAvailable").or_else(|| {
        Some(
            field("MemFree")?
                .saturating_add(field("Buffers").unwrap_or(0))
                .saturating_add(field("Cached").unwrap_or(0)),
        )
    });
    (
        usage(field("MemTotal"), available),
        usage(field("SwapTotal"), field("SwapFree")),
    )
}

fn disks(lines: &[&str], readonly: &[&str]) -> Vec<Value> {
    // The kernel escapes spaces in mount points.
    let readonly: Vec<String> = readonly.iter().map(|p| p.replace("\\040", " ")).collect();
    let mut rows: Vec<(String, String, u64, u64, u64)> = Vec::new();
    for line in lines {
        let fields: Vec<&str> = line.split_whitespace().collect();
        // Device names can contain spaces: find `size used available NN%` instead.
        let Some(at) = (4..fields.len()).find(|&i| {
            fields[i].ends_with('%') && fields[i - 3..i].iter().all(|n| n.parse::<u64>().is_ok())
        }) else {
            continue;
        };
        let device = fields[..at - 3].join(" ");
        let mount = fields[at + 1..].join(" ");
        let bytes = |i: usize| fields[i].parse::<u64>().unwrap_or(0).saturating_mul(1024);
        let (total, used, free) = (bytes(at - 3), bytes(at - 2), bytes(at - 1));
        let virtual_device = matches!(
            device.as_str(),
            "tmpfs" | "devtmpfs" | "udev" | "shm" | "none" | "efivarfs" | "ramfs" | "squashfs"
        ) || device.starts_with("/dev/loop")
            || (device == "overlay" && mount != "/");
        if total == 0
            || virtual_device
            || mount.is_empty()
            || mount == "/boot/efi"
            || matches!(mount.as_str(), "/dev" | "/run")
            || [
                "/snap/",
                "/run/",
                "/dev/",
                "/sys/",
                "/proc/",
                "/var/lib/docker/",
            ]
            .iter()
            .any(|prefix| mount.starts_with(prefix))
        {
            continue;
        }
        // Subvolumes and bind mounts repeat the device: keep its shortest path.
        match rows.iter_mut().find(|row| row.0 == device) {
            Some(row) if mount.len() < row.1.len() => row.1 = mount,
            Some(_) => {}
            None => rows.push((device, mount, total, used, free)),
        }
    }
    rows.sort_by(|a, b| a.1.cmp(&b.1));
    rows.truncate(64);
    rows.into_iter()
        .map(|(device, mount, total, used, free)| {
            // Like df: space reserved for root is neither used nor available.
            let percent = (used as f64 / used.saturating_add(free).max(1) as f64 * 100.0).ceil();
            json!({"device":device,"mount":mount,"total":total,"used":used,"free":free,"percent":percent as u64,"readOnly":readonly.contains(&mount)})
        })
        .collect()
}

fn arrays(lines: &[&str]) -> Vec<Value> {
    let mut found = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let Some((name, detail)) = line.split_once(" : ").filter(|(n, _)| n.starts_with("md"))
        else {
            continue;
        };
        let rest: Vec<&str> = lines[i + 1..]
            .iter()
            .take_while(|l| l.starts_with(' '))
            .copied()
            .collect();
        let slots = rest
            .iter()
            .flat_map(|l| l.split_whitespace())
            .find_map(|word| {
                let word = word.strip_prefix('[')?.strip_suffix(']')?;
                (!word.is_empty() && word.bytes().all(|b| matches!(b, b'U' | b'_'))).then_some(word)
            });
        let level = detail.split_whitespace().find(|w| w.starts_with("raid"));
        // Synology and QNAP mirror their own system over every possible bay, so its
        // empty bays always look degraded. The data arrays are reported normally.
        if level == Some("raid1") && slots.is_some_and(|s| s.len() >= 8) {
            continue;
        }
        let progress = rest.iter().find_map(|l| {
            let kind = ["recovery", "resync", "reshape"]
                .into_iter()
                .find(|k| l.contains(k))?;
            Some((kind, l.split_whitespace().find(|w| w.ends_with('%'))))
        });
        let state = if progress.is_some_and(|(kind, _)| kind == "recovery") {
            "recovering"
        } else if slots.is_some_and(|s| s.contains('_')) || detail.contains("inactive") {
            "degraded"
        } else if progress.is_some() {
            "checking"
        } else {
            "ok"
        };
        found.push(json!({"name":name,"level":level,"state":state,"slots":slots,"progress":progress.and_then(|(_, p)| p)}));
    }
    found
}

fn units(lines: &[&str]) -> Value {
    if lines.first() != Some(&"#systemd") {
        return Value::Null;
    }
    lines[1..]
        .iter()
        .filter_map(|line| {
            let mut fields = line.trim_start_matches(['●', '*', ' ']).split_whitespace();
            let name = fields.next()?;
            Some(json!({"name":name,"description":fields.skip(3).collect::<Vec<_>>().join(" ")}))
        })
        .collect()
}

fn containers(lines: &[&str]) -> Value {
    let Some(first) = lines.first() else {
        return Value::Null;
    };
    if let Some(engine) = first.strip_prefix('!') {
        return json!({"engine":engine,"denied":true,"items":[]});
    }
    let Some(engine) = first.strip_prefix('#') else {
        return Value::Null;
    };
    let items: Vec<Value> = lines[1..]
        .iter()
        .take(LIMIT)
        .filter_map(|line| {
            let mut fields = line.splitn(4, '|');
            Some(json!({"name":fields.next()?,"state":fields.next()?,"status":fields.next()?,"image":fields.next()?}))
        })
        .collect();
    json!({"engine":engine,"denied":false,"items":items})
}

#[cfg(test)]
mod tests;
