//! A single roll-forward intent, serialized by network-servers.lock. The legacy
//! list must reach disk before the server (the key to its associations) goes.
use super::*;

pub(super) const FILE: &str = "network-removal";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    version: u8,
    epoch: u64,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pending: Option<Intent>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Intent {
    id: String,
    wallet: bool,
    #[serde(default)]
    versioned: bool,
}

pub(crate) struct Guard {
    _file: fs::File,
    pub(crate) epoch: u64,
}

fn record(core: &ExplorerCore) -> Result<Record, String> {
    let blocked = |reason: &str| {
        format!(
        "Red y Conexiones bloqueadas para proteger tus perfiles. network-removal.json {reason}. Cierra Tanatl y respalda la configuración completa. No borres el diario. Consulta NETWORK_CRASH_RECOVERY.md."
    )
    };
    let value = storage::load(
        &core.config_dir,
        FILE,
        json!({"version":1,"epoch":0,"pending":null}),
    )
    .map_err(|_| blocked("no se puede leer"))?;
    let r: Record =
        serde_json::from_value(value).map_err(|_| blocked("tiene un formato incorrecto"))?;
    if r.version != 1
        || r.pending.as_ref().is_some_and(|p| {
            r.epoch == 0 || p.id.len() != 64 || !p.id.bytes().all(|b| b.is_ascii_hexdigit())
        })
    {
        return Err(blocked("contiene una versión o una intención incompatible"));
    }
    Ok(r)
}

pub(crate) fn registry_lock(core: &ExplorerCore) -> Result<Guard, String> {
    let file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(core.config_dir.join("network-servers.lock"))
        .map_err(|e| e.to_string())?;
    file.lock().map_err(|e| e.to_string())?;
    let r = record(core)?;
    if let Some(intent) = r.pending {
        let warnings = finish(
            core,
            r.epoch,
            &intent,
            |_| Err("pendiente".into()),
            |_| Ok(()),
        )?;
        core.servers.warnings.lock().unwrap().extend(warnings);
    }
    Ok(Guard {
        _file: file,
        epoch: r.epoch,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Stage {
    Intent,
    Locations,
    Servers,
    Login,
    Wallet,
    Complete,
}

pub(super) fn remove_server(
    core: &ExplorerCore,
    guard: &Guard,
    s: &Server,
    clear: impl FnMut(&str) -> Result<(), String>,
) -> Result<Value, String> {
    begin(core, guard, s, clear, |_| Ok(()))
}

fn begin(
    core: &ExplorerCore,
    guard: &Guard,
    s: &Server,
    clear: impl FnMut(&str) -> Result<(), String>,
    mut checkpoint: impl FnMut(Stage) -> Result<(), String>,
) -> Result<Value, String> {
    // Check malformed input before the commit point. Never journal passwords or paths.
    let servers = read(core)?;
    let mut matches = servers.iter().filter(|p| p.id == s.id).peekable();
    if matches.peek().is_none() {
        return Err("El perfil ya no existe.".into());
    }
    let _ = storage::load(&core.config_dir, "networks", json!({"locations":[]}))?;
    let epoch = guard
        .epoch
        .checked_add(1)
        .ok_or("Se agotaron las revisiones de Red")?;
    let intent = Intent {
        id: s.id.clone(),
        versioned: true,
        wallet: matches.any(|p| p.wallet),
    };
    checkpoint(Stage::Intent)?;
    storage::save(
        &core.config_dir,
        FILE,
        &json!({"version":1,"epoch":epoch,"pending":intent}),
    )?;
    let warnings = finish(core, epoch, &intent, clear, checkpoint)?;
    Ok(json!({"ok":1,"warnings":warnings}))
}

fn finish(
    core: &ExplorerCore,
    epoch: u64,
    intent: &Intent,
    clear: impl FnMut(&str) -> Result<(), String>,
    mut checkpoint: impl FnMut(Stage) -> Result<(), String>,
) -> Result<Vec<String>, String> {
    let result = (|| -> Result<_, String> {
        let mut servers = read(core)?;
        // A pending RC1 deletion may already have removed the server record.
        if intent.wallet && !intent.versioned {
            secrets::reserve(core, [intent.id.clone()])?;
        }
        if let Some(s) = servers.iter().find(|p| p.id == intent.id) {
            let mut links = storage::load(&core.config_dir, "networks", json!({"locations":[]}))?;
            let rows = links["locations"]
                .as_array_mut()
                .ok_or("Accesos de red inválidos")?;
            let count = rows.len();
            rows.retain(|l| !belongs_to(l, s));
            checkpoint(Stage::Locations)?;
            if rows.len() != count {
                storage::save(&core.config_dir, "networks", &links)?;
            }
            if intent.wallet {
                secrets::reserve(
                    core,
                    servers
                        .iter()
                        .filter(|p| p.id == intent.id && p.wallet)
                        .map(Server::key),
                )?;
            }
            servers.retain(|p| p.id != intent.id);
            checkpoint(Stage::Servers)?;
            storage::save(&core.config_dir, CONFIG, &json!(servers))?;
        }
        core.activity.cancel(&intent.id);
        core.servers.passwords.lock().unwrap().remove(&intent.id);
        let mut warnings = vec![];
        checkpoint(Stage::Login)?;
        if configure_login(core, servers.iter().any(|s| s.policy == "login")).is_err() {
            warnings.push("No se pudo actualizar el inicio automático. El perfil eliminado ya no se conectará.".to_owned());
        }
        checkpoint(Stage::Wallet)?;
        if intent.wallet && secrets::settle(core, Some(&intent.id), clear).is_err() {
            warnings.push(format!("Perfil eliminado. No se pudo confirmar el borrado de la contraseña. Desbloquea el llavero y revisa la entrada de Tanatl con identificador {} en el gestor de contraseñas.",intent.id));
        }
        checkpoint(Stage::Complete)?;
        storage::save(
            &core.config_dir,
            FILE,
            &json!({"version":1,"epoch":epoch,"pending":null}),
        )?;
        Ok(warnings)
    })();
    result.map_err(|e|format!("Eliminación pendiente en Red. Comprueba el espacio y los permisos y vuelve a abrir Red para completar la operación. {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    const STEPS: [Stage; 6] = [
        Stage::Intent,
        Stage::Locations,
        Stage::Servers,
        Stage::Login,
        Stage::Wallet,
        Stage::Complete,
    ];

    fn app(path: &Path) -> ExplorerCore {
        ExplorerCore::with_dirs(path.join("home"), path.join("cfg"), path.join("cache")).unwrap()
    }
    fn seed(core: &ExplorerCore) -> Server {
        let old = json!({"type":"sshfs","user":"remove","host":"offline.invalid","policy":"login"});
        let keep = json!({"type":"sshfs","user":"keep","host":"offline.invalid"});
        let s = profile(&old).unwrap();
        let guard = registry_lock(core).unwrap();
        update(core, |rows| {
            rows.extend([s.clone(), profile(&keep)?, s.clone()]);
            Ok(())
        })
        .unwrap();
        storage::save(
            &core.config_dir,
            "networks",
            &json!({"locations":[old,keep,old]}),
        )
        .unwrap();
        drop(guard);
        s
    }
    fn verify(path: &Path, committed: bool) {
        for _ in 0..2 {
            let core = app(path);
            let rows = read(&core).unwrap();
            let links = storage::load(&core.config_dir, "networks", Value::Null).unwrap();
            let names = if committed {
                vec!["keep"]
            } else {
                vec!["remove", "keep", "remove"]
            };
            assert_eq!(
                rows.iter().map(|p| p.user.as_str()).collect::<Vec<_>>(),
                names
            );
            assert_eq!(
                links["locations"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|p| p["user"].as_str().unwrap())
                    .collect::<Vec<_>>(),
                names
            );
            assert_eq!(
                path.join("autostart/com.dvguzman.tanatl-network.desktop")
                    .exists(),
                !committed
            );
            assert!(record(&core).unwrap().pending.is_none());
        }
    }

    #[test]
    fn crash_child() {
        let Ok(stage) = std::env::var("TANATL_TEST_REMOVAL_CRASH") else {
            return;
        };
        // The parent supplies a newly created, empty working directory.
        let path = std::env::current_dir().unwrap();
        assert!(path.read_dir().unwrap().next().is_none());
        let core = app(&path);
        let s = seed(&core);
        let guard = registry_lock(&core).unwrap();
        begin(
            &core,
            &guard,
            &s,
            |_| panic!("unexpected credential"),
            |point| {
                if stage == format!("{point:?}") {
                    rustix::process::kill_process(
                        rustix::process::getpid(),
                        rustix::process::Signal::KILL,
                    )
                    .unwrap();
                }
                Ok(())
            },
        )
        .unwrap();
    }

    #[test]
    fn process_death_and_write_errors_recover_every_boundary() {
        for step in STEPS {
            let temp = tempfile::tempdir().unwrap();
            let status = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "network_servers::removal::tests::crash_child"])
                .env("TANATL_TEST_REMOVAL_CRASH", format!("{step:?}"))
                .current_dir(temp.path())
                .status()
                .unwrap();
            assert_eq!(status.signal(), Some(9));
            verify(temp.path(), step != Stage::Intent);
            let other = tempfile::tempdir().unwrap();
            {
                let core = app(other.path());
                let s = seed(&core);
                let guard = registry_lock(&core).unwrap();
                let e = begin(
                    &core,
                    &guard,
                    &s,
                    |_| panic!("unexpected credential"),
                    |point| {
                        if step == point {
                            return Err(std::io::Error::from_raw_os_error(28).to_string());
                        }
                        Ok(())
                    },
                )
                .unwrap_err();
                assert!(e.contains("28"));
            }
            verify(other.path(), step != Stage::Intent);
        }
    }
    #[test]
    fn stale_requests_cannot_modify_a_recreated_account() {
        let temp = tempfile::tempdir().unwrap();
        let core = app(temp.path());
        let s = seed(&core);
        let old = core.call("loadCfg", json!(["networks"])).unwrap();
        core.call("netServerRemove", json!([s.id])).unwrap();
        let snapshot = json!({"expectedEpoch":0});
        assert!(core
            .call("netServerSave", json!([s, null, null, snapshot]))
            .is_err());
        core.call("netServerSave", json!([s])).unwrap();
        assert!(core
            .call("netServerRemove", json!([s.id, snapshot]))
            .is_err());
        assert!(core.call("saveCfg", json!(["networks", old, old])).is_err());
        assert_eq!(read(&core).unwrap().len(), 2);
        assert!(core.call("saveCfg", json!([FILE, {}])).is_err());
        fs::write(core.config_dir.join("network-removal.json"), b"{").unwrap();
        assert!(core.call("netServers", json!([])).is_err());
        assert!(core.call("netServerRemove", json!([s.id])).is_err());
        assert_eq!(read(&core).unwrap().len(), 2);
    }

    #[test]
    fn invalid_journal_blocks_both_managers_without_changing_any_profile() {
        let tmp = tempfile::tempdir().unwrap();
        let core = app(tmp.path());
        let server = seed(&core);
        let path = core.config_dir.join("network-removal.json");
        let profiles = core.config_dir.join("network-servers.json");
        let saved = fs::read(&profiles).unwrap();
        for damaged in ["{", "{}", r#"{"version":9,"epoch":3,"pending":null}"#] {
            fs::write(&path, damaged).unwrap();
            let reopened = app(tmp.path());
            for (cmd, args) in [
                ("netServers", json!([])),
                ("desktopTool", json!(["connectionList", "/", {}])),
                ("loadCfg", json!(["networks"])),
                ("netServerRemove", json!([server.id])),
            ] {
                let message = reopened.call(cmd, args).unwrap_err();
                assert!(
                    message.contains("Red y Conexiones")
                        && message.contains("network-removal.json"),
                    "{cmd}: {message}"
                );
            }
            assert_eq!(fs::read_to_string(&path).unwrap(), damaged);
            assert_eq!(fs::read(&profiles).unwrap(), saved);
        }
    }

    #[test]
    fn simultaneous_writers_preserve_unrelated_profiles() {
        let tmp = tempfile::tempdir().unwrap();
        let core = app(tmp.path());
        let s = seed(&core);
        std::thread::scope(|scope| {
            for i in 0..8 {
                let core = &core;
                scope.spawn(move || {
                    core.call(
                        "netServerSave",
                        json!([{"type":"smb","host":format!("host{i}.invalid")}]),
                    )
                    .unwrap();
                });
            }
            core.call("netServerRemove", json!([s.id])).unwrap();
        });
        assert_eq!(read(&core).unwrap().len(), 9);
        assert!(get(&core, &s.id).is_err());
    }

    #[test]
    #[ignore = "Requires an empty, dedicated 256 KiB tmpfs in the disposable VM"]
    fn isolated_full_volume_recovers_after_freeing_space() {
        let path = std::env::var("TANATL_TEST_SMALL_TMPFS").unwrap();
        let stats = rustix::fs::statvfs(path.as_str()).unwrap();
        assert!(stats.f_blocks * stats.f_frsize <= 256 * 1024);
        let temp = tempfile::tempdir_in(&path).unwrap();
        let core = app(temp.path());
        let s = seed(&core);
        let lock = registry_lock(&core).unwrap();
        let fill = temp.path().join("fill");
        let error = begin(&core, &lock, &s, clear_wallet, |step| {
            if step == Stage::Locations {
                let e = fs::write(&fill, vec![0; 300 * 1024]).unwrap_err();
                assert_eq!(e.raw_os_error(), Some(28));
            }
            Ok(())
        })
        .unwrap_err();
        assert!(error.contains("28"));
        drop(lock);
        drop(core);
        let blocked = app(temp.path());
        assert!(blocked.call("netServers", json!([])).is_err());
        drop(blocked);
        fs::remove_file(fill).unwrap();
        verify(temp.path(), true);
    }

    #[test]
    #[ignore = "Requires a disposable, unlocked Secret Service and a private D-Bus"]
    fn isolated_secret_service_credential_cleanup() {
        assert_eq!(
            std::env::var("TANATL_TEST_SECRET_SERVICE").as_deref(),
            Ok("disposable")
        );
        let temp = tempfile::tempdir().unwrap();
        let core = app(temp.path());
        for state in ["present", "missing", "locked"] {
            let spec = json!({"type":"smb","host":"offline.invalid","user":format!("{}-{state}",temp.path().file_name().unwrap().to_string_lossy()),"wallet":true,"pass":"qa-only"});
            let s = profile(&spec).unwrap();
            core.call("netServerSave", json!([spec])).unwrap();
            let s = get(&core, &s.id).unwrap();
            assert!(wallet("lookup", &s, None).is_ok_and(|p| p == "qa-only"));
            if state == "present" {
                let mut replacement = s.clone();
                let failed = secrets::change(
                    &core,
                    Some(&s),
                    &mut replacement,
                    "qa-new",
                    |n, p| wallet("store", n, Some(p)).map(|_| ()),
                    |_| Err("ENOSPC".into()),
                    clear_wallet,
                );
                assert!(failed.is_err());
                assert!(wallet("lookup", &replacement, None).is_err());
                assert_eq!(wallet("lookup", &s, None).unwrap(), "qa-only");
            }
            if state == "missing" {
                clear_wallet(&s.key()).unwrap();
            }
            if state == "locked" {
                let out = Command::new("gdbus")
                    .args([
                        "call",
                        "--session",
                        "--dest",
                        "org.freedesktop.secrets",
                        "--object-path",
                        "/org/freedesktop/secrets",
                        "--method",
                        "org.freedesktop.Secret.Service.Lock",
                        "['/org/freedesktop/secrets/collection/login']",
                    ])
                    .output()
                    .unwrap();
                assert!(
                    out.status.success()
                        && String::from_utf8_lossy(&out.stdout).contains("/collection/login")
                );
            }
            let result = core.call("netServerRemove", json!([s.id])).unwrap();
            assert_eq!(result["ok"], 1);
            assert_eq!(
                result["warnings"].as_array().unwrap().is_empty(),
                state == "present"
            );
            assert!(read(&app(temp.path())).unwrap().is_empty());
            if state == "present" {
                assert!(wallet("lookup", &s, None).is_err());
            }
        }
    }
}
