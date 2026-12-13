//! All mutations run under network-servers.lock. The durable server list is
//! the commit point. The journal contains only candidate key identifiers.
use super::*;
use std::{collections::BTreeSet, io::Read};
const FILE: &str = "network-secrets";
const WARN:&str="Queda una contraseña pendiente de limpieza. Desbloquea el llavero y vuelve a abrir Red para reintentar.";

impl Server {
    pub(super) fn key(&self) -> String {
        if self.generation.is_empty() {
            self.id.clone()
        } else {
            format!("{}-{}", self.id, self.generation)
        }
    }
}
pub(super) fn valid(key: &str) -> bool {
    let (id, gen) = key
        .split_once('-')
        .map_or((key, None), |(id, g)| (id, Some(g)));
    id.len() == 64
        && id.bytes().all(|c| c.is_ascii_hexdigit())
        && gen.is_none_or(|g| g.len() == 32 && g.bytes().all(|c| c.is_ascii_hexdigit()))
}

fn load(core: &ExplorerCore) -> Result<BTreeSet<String>, String> {
    let keys: BTreeSet<String> =
        serde_json::from_value(storage::load(&core.config_dir, FILE, json!([]))?)
            .map_err(|_| "Diario del llavero dañado. Se conservan los datos.")?;
    if keys.iter().any(|k| !valid(k)) {
        return Err("Identificador del llavero no válido.".into());
    }
    Ok(keys)
}
pub(super) fn reserve(
    core: &ExplorerCore,
    keys: impl IntoIterator<Item = String>,
) -> Result<(), String> {
    let mut pending = load(core)?;
    pending.extend(keys);
    if pending.len() > 1024 {
        return Err(WARN.into());
    }
    storage::save(&core.config_dir, FILE, &json!(pending))?;
    Ok(())
}

// Never discard either version if the new configuration cannot be read or
// its rename has not reached stable storage. Replaying clear is idempotent.
pub(super) fn settle(
    core: &ExplorerCore,
    id: Option<&str>,
    mut clear: impl FnMut(&str) -> Result<(), String>,
) -> Result<(), String> {
    let mut queue = load(core)?;
    if queue.is_empty() {
        return Ok(());
    }
    let active: BTreeSet<_> = read(core)?
        .iter()
        .filter(|s| s.wallet)
        .map(Server::key)
        .collect();
    fs::File::open(&core.config_dir)
        .and_then(|d| d.sync_all())
        .map_err(|e| e.to_string())?;
    let mut failed = false;
    let mut attempts = 0;
    queue.retain(|key| {
        if active.contains(key) {
            return false;
        }
        if id.is_some_and(|i| !key.starts_with(i)) {
            return true;
        }
        if failed || attempts >= 2 {
            failed = true;
            return true;
        }
        attempts += 1;
        failed = clear(key).is_err();
        failed
    });
    storage::save(&core.config_dir, FILE, &json!(queue))?;
    if failed {
        Err(WARN.into())
    } else {
        Ok(())
    }
}
pub(super) fn retry(core: &ExplorerCore) {
    if settle(core, None, |k| match super::wallet_state(k) {
        Some((false, false)) => Ok(()),
        Some((true, false)) => clear_wallet(k),
        _ => Err(WARN.into()),
    })
    .is_err()
    {
        core.servers.warnings.lock().unwrap().push(WARN.into());
    }
}

pub(super) fn change(
    core: &ExplorerCore,
    old: Option<&Server>,
    next: &mut Server,
    pass: &str,
    store: impl FnOnce(&Server, &str) -> Result<(), String>,
    commit: impl FnOnce(&Server) -> Result<(), String>,
    clear: impl FnMut(&str) -> Result<(), String>,
) -> Result<(), String> {
    let previous = old.filter(|p| p.wallet);
    if next.wallet && pass.is_empty() {
        next.generation = previous
            .ok_or("Introduce la contraseña que quieres recordar.")?
            .generation
            .clone();
        return commit(next);
    }
    if !next.wallet && previous.is_none() {
        return commit(next);
    }
    if next.wallet {
        let mut bytes = [0u8; 16];
        fs::File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut bytes))
            .map_err(|e| e.to_string())?;
        next.generation = format!("{:032x}", u128::from_le_bytes(bytes));
    } else {
        next.generation.clear();
    }
    reserve(
        core,
        previous
            .map(Server::key)
            .into_iter()
            .chain(next.wallet.then(|| next.key())),
    )?;
    if next.wallet {
        // A timeout may still be followed by a late reply. Leave the durable
        // intent for a later reconciliation instead of assuming no write.
        store(next, pass)?;
    }
    let result = commit(next);
    if settle(core, Some(&next.id), clear).is_err() {
        core.servers.warnings.lock().unwrap().push(WARN.into());
        if let Err(e) = result {
            return Err(format!("{e} {WARN}"));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replacement_failures_and_recovery_never_clear_the_committed_key() {
        for fail in ["store", "write", "after", "locked", "success"] {
            let t = tempfile::tempdir().unwrap();
            let app = || {
                ExplorerCore::with_dirs(
                    t.path().join("h"),
                    t.path().join("c"),
                    t.path().join("tmp"),
                )
                .unwrap()
            };
            let core = app();
            let a = profile(&json!({"host":"one.invalid","type":"smb","wallet":true})).unwrap();
            let b = profile(&json!({"host":"two.invalid","type":"smb","wallet":true})).unwrap();
            storage::save(&core.config_dir, CONFIG, &json!([a, b])).unwrap();
            let guard = registry_lock(&core).unwrap();
            let mut n = a.clone();
            let keys = std::cell::RefCell::new(BTreeSet::from([a.key(), b.key()]));
            let result = change(
                &core,
                Some(&a),
                &mut n,
                "private-input",
                |s, _| {
                    assert!(load(&core)?.contains(&s.key()));
                    assert!(keys.borrow_mut().insert(s.key()));
                    if fail == "store" {
                        return Err("lost reply".into());
                    }
                    Ok(())
                },
                |s| {
                    if fail == "write" {
                        return Err("ENOSPC".into());
                    }
                    storage::save(&core.config_dir, CONFIG, &json!([s, b]))?;
                    if fail == "after" {
                        return Err("lost ack".into());
                    }
                    Ok(())
                },
                |k| {
                    if fail == "locked" {
                        return Err("locked".into());
                    }
                    assert!(keys.borrow_mut().remove(k));
                    Ok(())
                },
            );
            assert_eq!(result.is_ok(), matches!(fail, "success" | "locked"));
            drop(guard);
            for _ in 0..2 {
                let core = app();
                let _guard = registry_lock(&core).unwrap();
                settle(&core, None, |k| {
                    assert!(keys.borrow_mut().remove(k));
                    Ok(())
                })
                .unwrap();
                let active = get(&core, &a.id).unwrap().key();
                assert_eq!(
                    active,
                    if matches!(fail, "store" | "write") {
                        a.key()
                    } else {
                        n.key()
                    }
                );
                assert_eq!(*keys.borrow(), BTreeSet::from([active, b.key()]));
                for file in ["network-servers.json", "network-secrets.json"] {
                    assert!(!fs::read_to_string(core.config_dir.join(file))
                        .unwrap()
                        .contains("private-input"));
                }
            }
        }
    }

    #[test]
    fn full_registry_never_starts_a_secret_transaction() {
        let t = tempfile::tempdir().unwrap();
        let core =
            ExplorerCore::with_dirs(t.path().join("h"), t.path().join("c"), t.path().join("tmp"))
                .unwrap();
        let profiles: Vec<_> = (0..128)
            .map(|i| profile(&json!({"type":"smb","host":format!("nas{i}.invalid")})).unwrap())
            .collect();
        storage::save(&core.config_dir, CONFIG, &json!(profiles)).unwrap();
        let error = core
            .call(
                "netServerSave",
                json!([{"type":"smb","host":"extra.invalid","wallet":true,"pass":"test"}]),
            )
            .unwrap_err();
        assert!(error.contains("límite"));
        assert!(!core.config_dir.join("network-secrets.json").exists());
    }
}
