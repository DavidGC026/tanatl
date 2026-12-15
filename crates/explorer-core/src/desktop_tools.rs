use crate::{storage, string_arg, ExplorerCore};
use gio::prelude::*;
use serde_json::{json, Value};
use std::{
    fs::{self, OpenOptions},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

pub(crate) fn call(
    core: &ExplorerCore,
    method: &str,
    args: &[Value],
) -> Option<Result<Value, String>> {
    Some(match method {
        "desktopTool" => run(core, args),
        "toolPreference" => preference(core, args),
        _ => return None,
    })
}

fn preference(core: &ExplorerCore, args: &[Value]) -> Result<Value, String> {
    let section = string_arg(args, 0)?;
    if !matches!(
        section,
        "workspaces" | "custom-actions" | "conversion-profiles"
    ) {
        return Err("Preferencia desconocida".into());
    }
    let key = string_arg(args, 1)?.trim();
    if key.is_empty() || key.len() > 128 {
        return Err("El nombre debe tener entre 1 y 128 bytes".into());
    }
    let _guard = core.tool_preferences.lock().unwrap();
    let mut data = storage::load(&core.config_dir, section, json!({}))?;
    let map = data.as_object_mut().ok_or("Configuración inválida")?;
    match args.get(2) {
        Some(Value::Null) => {
            map.remove(key);
        }
        Some(value) => {
            if !map.contains_key(key) && map.len() >= 100 {
                return Err("Se alcanzó el límite de 100 entradas".into());
            }
            map.insert(key.to_string(), value.clone());
        }
        None => return Err("Falta el valor".into()),
    }
    storage::save(&core.config_dir, section, &data)
}

fn run(core: &ExplorerCore, args: &[Value]) -> Result<Value, String> {
    let mode = string_arg(args, 0)?;
    if mode == "nfs" {
        return mount_system(string_arg(args, 1)?, "nfs", None);
    }
    let path = Path::new(string_arg(args, 1)?);
    if !path.is_absolute() {
        return Err("Selecciona una ruta absoluta".into());
    }
    match mode {
        "connectionList" | "connectionSave" | "connectionRemove" | "connectionMount" => {
            crate::connections::profile_call(core, mode, args.get(2).unwrap_or(&Value::Null))
        }
        "git" => crate::git::short_status(core, path),
        "gitPanel" => crate::git::panel(
            core,
            path,
            args.get(2).is_some_and(|v| v["refresh"] == true),
        ),
        "gitTrust" => {
            crate::git::set_trust(core, path, args.get(2).ok_or("Falta la autorización Git")?)
        }
        "gitDetail" => crate::git::detail(core, path, args.get(2).ok_or("Falta la selección Git")?),
        "versions" => {
            let mut versions = Vec::new();
            for base in path.ancestors() {
                let snapshots = base.join(".snapshots");
                let Ok(items) = fs::read_dir(snapshots) else {
                    continue;
                };
                for item in items {
                    let item = item.map_err(|e| e.to_string())?;
                    let Ok(number) = item.file_name().to_string_lossy().parse::<u64>() else {
                        continue;
                    };
                    let old = item
                        .path()
                        .join("snapshot")
                        .join(path.strip_prefix(base).unwrap());
                    if old.exists() {
                        versions.push((number, old))
                    }
                }
                if !versions.is_empty() {
                    break;
                }
            }
            versions.sort_unstable_by_key(|row| std::cmp::Reverse(row.0));
            Ok(json!({"versions":versions}))
        }
        "tagGet" | "tagSet" => {
            const NAME: &str = "user.tanatl.tag";
            if mode == "tagSet" {
                let value = string_arg(args, 2)?.trim();
                if value.len() > 256 {
                    return Err("La etiqueta supera los 256 bytes".into());
                }
                rustix::fs::lsetxattr(
                    path,
                    NAME,
                    value.as_bytes(),
                    rustix::fs::XattrFlags::empty(),
                )
                .map_err(|e| e.to_string())?;
                return Ok(json!({"ok":1}));
            }
            let mut buf = [0u8; 256];
            let n = match rustix::fs::lgetxattr(path, NAME, &mut buf[..]) {
                Ok(n) => n,
                Err(rustix::io::Errno::NODATA) => 0,
                Err(e) => return Err(e.to_string()),
            };
            Ok(json!({"tag":String::from_utf8_lossy(&buf[..n])}))
        }
        "access" | "mode" | "owner" | "acl" => {
            let fd = OpenOptions::new()
                .read(true)
                .custom_flags(
                    (rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32,
                )
                .open(path)
                .map_err(|e| e.to_string())?;
            let m = fd.metadata().map_err(|e| e.to_string())?;
            if !m.is_file() && !m.is_dir() {
                return Err("Selecciona un archivo regular o una carpeta".into());
            }
            if mode == "mode" {
                let bits = u32::from_str_radix(string_arg(args, 2)?, 8)
                    .ok()
                    .filter(|n| *n <= 0o7777)
                    .ok_or("Modo octal inválido")?;
                fd.set_permissions(fs::Permissions::from_mode(bits))
                    .map_err(|e| e.to_string())?;
                return Ok(json!({"ok":1}));
            }
            let mut cmd = match mode {
                "owner" => {
                    let mut cmd = Command::new("chown");
                    cmd.arg("--").arg(string_arg(args, 2)?);
                    cmd
                }
                "acl" => {
                    let mut cmd = Command::new("setfacl");
                    cmd.arg("-m").arg(string_arg(args, 2)?).arg("--");
                    cmd
                }
                _ => {
                    let mut cmd = Command::new("getfacl");
                    cmd.args(["-c", "--"]);
                    cmd
                }
            };
            let result = cmd.arg("/proc/self/fd/0").stdin(fd).output();
            if mode == "access" {
                return Ok(
                    json!({"mode":format!("{:o}",m.mode()&0o7777),"uid":m.uid(),"gid":m.gid(),
                    "acl":match result{Ok(r) if r.status.success()=>String::from_utf8_lossy(&r.stdout).into_owned(),_=>"ACL no disponible".into()}}),
                );
            }
            let output = result.map_err(|e| e.to_string())?;
            if !output.status.success() {
                return Err(String::from_utf8_lossy(&output.stderr).into_owned());
            }
            Ok(json!({"ok":1}))
        }
        "forge" | "share" | "dvg" | "custom" => {
            let program = match crate::tool_registry::program(mode) {
                Some(command) => command.to_owned(),
                None => {
                    let actions = storage::load(&core.config_dir, "custom-actions", json!({}))?;
                    let key = string_arg(args, 2)?;
                    actions
                        .get(key)
                        .and_then(Value::as_str)
                        .filter(|s| Path::new(s).is_absolute())
                        .ok_or("Selecciona un ejecutable para esta acción")?
                        .to_owned()
                }
            };
            let mut cmd = Command::new(&program);
            if mode != "dvg" {
                cmd.arg(path);
            }
            let mut child = cmd
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("{program}: {e}"))?;
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            Ok(json!({"ok":1}))
        }
        _ => Err("Herramienta desconocida".into()),
    }
}

fn mount_uri(address: &str, scheme: &str) -> Result<url::Url, String> {
    let mut uri = url::Url::parse(address).map_err(|e| e.to_string())?;
    if !matches!(scheme, "nfs" | "sftp" | "davs")
        || uri.scheme() != scheme
        || uri.host().is_none()
        || (scheme == "nfs" && !uri.username().is_empty())
        || uri.password().is_some()
        || uri.query().is_some()
        || uri.fragment().is_some()
    {
        return Err("URI de montaje no válida".into());
    }
    // GVfs registers the NFS mount without the default port. Keep the
    // stored profile and its hash stable, normalize only the transport URI.
    if scheme == "nfs" && uri.port() == Some(2049) {
        uri.set_port(None).map_err(|_| "Puerto NFS no válido")?;
    }
    Ok(uri)
}

pub(crate) fn mount_system(
    address: &str,
    scheme: &str,
    stop: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
) -> Result<Value, String> {
    let uri = mount_uri(address, scheme)?;
    let file = gio::File::for_uri(uri.as_str());
    let mount = crate::network::gio_wait_controlled(
        Duration::from_secs(20),
        stop.clone(),
        |cancel, done| {
            file.mount_enclosing_volume(
                gio::MountMountFlags::NONE,
                gio::MountOperation::NONE,
                Some(cancel),
                done,
            );
        },
    );
    if let Err(error) = mount {
        if error.kind::<gio::IOErrorEnum>().is_some_and(|kind| {
            matches!(
                kind,
                gio::IOErrorEnum::TimedOut
                    | gio::IOErrorEnum::HostUnreachable
                    | gio::IOErrorEnum::NetworkUnreachable
                    | gio::IOErrorEnum::ConnectionRefused
            )
        }) {
            return Ok(
                json!({"ok":0,"code":"offline","error":"El servidor no respondió a la conexión."}),
            );
        }
        if !error.matches(gio::IOErrorEnum::AlreadyMounted) {
            return Err(format!(
                "No se pudo montar el recurso {scheme} mediante GVfs: {error}"
            ));
        }
    }
    // As with SMB, the GMount reply can precede publication in gvfsd-fuse.
    let path = published_path(stop.as_deref(), Duration::from_secs(5), || {
        file.path().filter(|p| p.is_dir())
    })?;
    Ok(json!({"ok":1,"path":path}))
}

fn published_path(
    stop: Option<&std::sync::atomic::AtomicBool>,
    budget: Duration,
    mut probe: impl FnMut() -> Option<std::path::PathBuf>,
) -> Result<std::path::PathBuf, String> {
    let until = std::time::Instant::now() + budget;
    loop {
        if stop.is_some_and(|s| s.load(std::sync::atomic::Ordering::Acquire)) {
            return Err(
                "Conexión cancelada. El montaje compartido puede seguir activo en Red.".into(),
            );
        }
        if let Some(path) = probe() {
            return Ok(path);
        }
        let remaining = until.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            return Err("GVfs conectó, pero no expuso la carpeta local. Comprueba gvfs-fuse y los montajes de Red.".into());
        }
        std::thread::sleep(remaining.min(Duration::from_millis(50)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gvfs_publication_can_arrive_late_or_be_cancelled() {
        let mut replies = [None, Some("/mounted".into())].into_iter();
        assert_eq!(
            published_path(None, Duration::from_secs(1), || replies.next().unwrap()).unwrap(),
            Path::new("/mounted")
        );
        assert!(published_path(None, Duration::ZERO, || None).is_err());
        let stopped = std::sync::atomic::AtomicBool::new(true);
        assert!(
            published_path(Some(&stopped), Duration::from_secs(1), || panic!(
                "cancelled"
            ))
            .unwrap_err()
            .contains("cancelada")
        );
    }
    #[test]
    fn gvfs_nfs_identity_omits_only_the_default_transport_port() {
        assert_eq!(
            mount_uri("nfs://127.0.0.1:2049/tmp/a%20b", "nfs")
                .unwrap()
                .as_str(),
            "nfs://127.0.0.1/tmp/a%20b"
        );
        assert_eq!(
            mount_uri("nfs://[::1]:3049/tmp/nfs", "nfs").unwrap().port(),
            Some(3049)
        );
        assert_eq!(
            mount_uri("sftp://qa@127.0.0.1:2049/tmp", "sftp")
                .unwrap()
                .port(),
            Some(2049)
        );
        assert!(mount_uri("nfs://user@127.0.0.1:2049/tmp", "nfs").is_err());
    }

    #[test]
    fn labels_permissions_and_workspaces_round_trip_through_core() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let path = root.join("a file");
        let app =
            ExplorerCore::with_dirs(root.into(), root.join("config"), root.join("cache")).unwrap();
        fs::write(&path, "fixture").unwrap();
        app.call("desktopTool", json!(["tagSet", path, "obra"]))
            .unwrap();
        assert_eq!(
            app.call("desktopTool", json!(["tagGet", path])).unwrap()["tag"],
            "obra"
        );
        app.call("desktopTool", json!(["mode", path, "640"]))
            .unwrap();
        assert_eq!(
            app.call("desktopTool", json!(["access", path])).unwrap()["mode"],
            "640"
        );
        app.call(
            "toolPreference",
            json!(["workspaces","obra",{"tabs":[{"path":root}]}]),
        )
        .unwrap();
        assert_eq!(
            app.call("loadCfg", json!(["workspaces", {}])).unwrap()["obra"]["tabs"][0]["path"],
            json!(root)
        );
        assert!(app
            .call("desktopTool", json!(["nfs", "file:///tmp"]))
            .is_err());
    }
}
