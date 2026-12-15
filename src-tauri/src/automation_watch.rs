//! Desktop-lifetime triggers. An idle installation owns neither a thread nor a watch.
use explorer_core::{
    automation::{subscriptions, trigger, Subscription, TriggerMode},
    ExplorerCore,
};
use notify::{
    event::{AccessKind, AccessMode},
    EventKind, RecursiveMode, Watcher,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

const QUIET: Duration = Duration::from_secs(3);
const MAX_BURST: Duration = Duration::from_secs(15);
const RETRY: Duration = Duration::from_secs(30);

#[derive(Clone, Copy)]
struct Pending {
    at: Instant,
    latest: Instant,
    retry: bool,
}
impl Pending {
    fn event(at: Instant) -> Self {
        Self {
            at,
            latest: at + MAX_BURST - QUIET,
            retry: false,
        }
    }
    fn retry(now: Instant) -> Self {
        Self {
            at: now + RETRY,
            latest: now + RETRY,
            retry: true,
        }
    }
    fn merge(&mut self, at: Instant) {
        if !self.retry {
            self.at = at.min(self.latest);
        }
    }
}
#[derive(Default)]
struct Wake {
    due: Mutex<BTreeMap<u64, Pending>>,
    changed: Condvar,
    stop: AtomicBool,
}
impl Wake {
    fn schedule(&self, id: u64, at: Instant) {
        self.due
            .lock()
            .unwrap()
            .entry(id)
            .and_modify(|t| t.merge(at))
            .or_insert(Pending::event(at));
        self.changed.notify_one();
    }
}
struct Active {
    subscriptions: Arc<Vec<Subscription>>,
    wake: Arc<Wake>,
    _watcher: Option<notify::RecommendedWatcher>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Drop for Active {
    fn drop(&mut self) {
        {
            let _guard = self.wake.due.lock().unwrap();
            self.wake.stop.store(true, Ordering::Release);
        }
        self.wake.changed.notify_all();
        if let Some(worker) = self.thread.take() {
            let _ = worker.join();
        }
    }
}
#[derive(Default)]
pub(crate) struct Registry(Mutex<Option<Active>>);
impl Registry {
    pub(crate) fn reload(&self, core: Arc<ExplorerCore>) -> Result<(), String> {
        let mut slot = self.0.lock().unwrap();
        let rules = Arc::new(subscriptions(&core)?);
        // An unrelated manual rule edit must not discard pending events or
        // unregister unchanged watches. Revisions include authorization changes.
        if slot.as_ref().is_some_and(|a| {
            a.subscriptions
                .iter()
                .map(|r| (r.id, r.revision))
                .eq(rules.iter().map(|r| (r.id, r.revision)))
        }) {
            return Ok(());
        }
        if rules.is_empty() {
            slot.take();
            return Ok(());
        }
        let wake = Arc::new(Wake::default());
        let mut dirs = BTreeSet::new();
        for rule in rules.iter() {
            if rule.mode == TriggerMode::Change {
                dirs.extend(rule.sources.iter().cloned());
            }
        }
        let watcher = if dirs.is_empty() {
            None
        } else {
            let (events, specs) = (wake.clone(), rules.clone());
            let mut watcher =
                notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
                    let event = result.as_ref().ok();
                    if event.is_some_and(|e| {
                        !e.need_rescan()
                            && !matches!(
                                e.kind,
                                EventKind::Create(_)
                                    | EventKind::Modify(_)
                                    | EventKind::Remove(_)
                                    | EventKind::Access(AccessKind::Close(AccessMode::Write))
                            )
                    }) {
                        return;
                    }
                    for spec in specs.iter().filter(|s| s.mode == TriggerMode::Change) {
                        if event.is_none_or(|e| {
                            e.need_rescan()
                                || e.paths.is_empty()
                                || e.paths.iter().any(|p| {
                                    spec.sources.iter().any(|s| p == s || p.parent() == Some(s))
                                })
                        }) {
                            events.schedule(spec.id, Instant::now() + QUIET);
                        }
                    }
                })
                .map_err(|e| e.to_string())?;
            for path in dirs {
                watcher
                    .watch(&path, RecursiveMode::NonRecursive)
                    .map_err(|e| format!("No se pudo observar {} · {e}", path.display()))?;
            }
            Some(watcher)
        };
        // Install the replacement watches first. Retain deadlines only for
        // the exact grants still present, after the old worker has stopped.
        let old = slot
            .take()
            .map(|a| (a.wake.clone(), a.subscriptions.clone()));
        {
            let mut due = wake.due.lock().unwrap();
            for rule in rules.iter() {
                let previous = old.as_ref().and_then(|(events, specs)| {
                    specs
                        .iter()
                        .find(|r| r.id == rule.id && r.revision == rule.revision)?;
                    events.due.lock().unwrap().get(&rule.id).copied()
                });
                if let Some(pending) = previous {
                    due.insert(rule.id, pending);
                } else if rule.pending {
                    due.insert(rule.id, Pending::retry(Instant::now()));
                } else if rule.mode == TriggerMode::Scheduled {
                    due.insert(
                        rule.id,
                        Pending::event(Instant::now() + Duration::from_secs(rule.minutes * 60)),
                    );
                }
            }
        }
        let (timer, specs) = (wake.clone(), rules.clone());
        let thread = thread::Builder::new()
            .name("tanatl-automatizacion".into())
            .spawn(move || dispatch(&core, &specs, &timer))
            .map_err(|e| e.to_string())?;
        *slot = Some(Active {
            subscriptions: rules,
            wake,
            _watcher: watcher,
            thread: Some(thread),
        });
        Ok(())
    }
    pub(crate) fn opened(&self, path: &Path) {
        if let Some(active) = self.0.lock().unwrap().as_ref() {
            for spec in active
                .subscriptions
                .iter()
                .filter(|s| s.mode == TriggerMode::Open && s.sources.iter().any(|p| p == path))
            {
                active.wake.schedule(spec.id, Instant::now() + QUIET);
            }
        }
    }
}
fn dispatch(core: &ExplorerCore, rules: &[Subscription], timer: &Wake) {
    let mut due = timer.due.lock().unwrap();
    loop {
        if timer.stop.load(Ordering::Acquire) {
            return;
        }
        let now = Instant::now();
        if let Some(rule) = rules
            .iter()
            .filter(|r| due.get(&r.id).is_some_and(|t| t.at <= now))
            .min_by_key(|r| due[&r.id].at)
        {
            due.remove(&rule.id);
            drop(due);
            let retry = match trigger(core, rule, &timer.stop) {
                Ok(retry) => retry,
                Err(e) => {
                    eprintln!("Automatización {} · {e}", rule.id);
                    false
                }
            };
            due = timer.due.lock().unwrap();
            if retry || timer.stop.load(Ordering::Acquire) {
                due.insert(rule.id, Pending::retry(Instant::now()));
            } else if rule.mode == TriggerMode::Scheduled {
                due.insert(
                    rule.id,
                    Pending::event(Instant::now() + Duration::from_secs(rule.minutes * 60)),
                );
            }
            continue;
        }
        due = if let Some(next) = due.values().map(|t| t.at).min() {
            timer
                .changed
                .wait_timeout(due, next.saturating_duration_since(now))
                .unwrap()
                .0
        } else {
            timer.changed.wait(due).unwrap()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    #[test]
    fn repeated_events_cannot_starve_other_rules_or_skip_backoff() {
        let now = Instant::now();
        let wake = Wake::default();
        wake.schedule(1, now + QUIET);
        wake.due.lock().unwrap().insert(2, Pending::retry(now));
        for n in 1..100 {
            for id in [1, 2] {
                wake.schedule(id, now + QUIET + Duration::from_secs(n));
            }
        }
        let due = wake.due.lock().unwrap();
        assert_eq!(due[&1].at, now + MAX_BURST);
        assert_eq!(due[&2].at, now + RETRY);
    }

    #[test]
    fn waiting_grant_survives_reopen_and_is_revoked_on_disable() {
        let temp = std::env::temp_dir().join(format!("tanatl-wait-{}", getrandom::u64().unwrap()));
        fs::create_dir(&temp).unwrap();
        let source = temp.join("in");
        let dest = temp.join("out");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&dest).unwrap();
        let app = || {
            Arc::new(
                ExplorerCore::with_dirs(temp.join("home"), temp.join("cfg"), temp.join("cache"))
                    .unwrap(),
            )
        };
        let core = app();
        let spec = json!({"version":1,"name":"waiting","description":"","sources":[source],"destination":dest,"kind":"file","any":false,"conditions":[],"excluded":[],"action":"copy","limit":20,"priority":5});
        let id = core.call("automationSave", json!([spec])).unwrap()["id"].clone();
        let cancel = AtomicBool::new(false);
        let preview = explorer_core::automation::simulate(
            &core,
            &serde_json::from_value(spec).unwrap(),
            &cancel,
            |_, _| {},
        )
        .unwrap();
        core.call("automationMode",json!([{"token":preview["runToken"],"mode":"change","minutes":1,"confirmed":true},id,1])).unwrap();
        fs::write(source.join("item"), b"pending").unwrap();
        if std::env::var_os("TANATL_QA_REAL_PRESSURE").is_none() {
            core.resources.fixture_memory(256);
        }
        let rule = subscriptions(&core).unwrap().remove(0);
        assert!(trigger(&core, &rule, &cancel).unwrap());
        assert_eq!(
            core.call("automationList", json!([])).unwrap()["rules"][0]["waiting"],
            "resources"
        );
        assert!(!dest.join("item").exists());
        drop(core);
        let core = app();
        let scheduler = Registry::default();
        scheduler.reload(core.clone()).unwrap();
        assert!(
            scheduler
                .0
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .wake
                .due
                .lock()
                .unwrap()[&rule.id]
                .retry
        );
        core.call("automationMode", json!([{"mode":"manual"},id,2]))
            .unwrap();
        scheduler.reload(core.clone()).unwrap();
        assert!(scheduler.0.lock().unwrap().is_none());
        assert!(core.call("automationList", json!([])).unwrap()["rules"][0]["waiting"].is_null());
        assert!(trigger(&core, &rule, &cancel).is_err());
        assert!(!dest.join("item").exists());
        drop(core);
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn memory_pressure_defers_background_work() {
        let resources = explorer_core::performance::Resources::default();
        resources.fixture_memory(768);
        assert_eq!(resources.describe(Path::new("/"))["limited"], true);
        resources.fixture_memory(2048);
        assert_eq!(resources.describe(Path::new("/"))["limited"], true);
    }

    #[test]
    #[ignore = "Requires an isolated VM under real pressure and a controller that releases it"]
    fn concurrent_rules_resume_once_after_pressure() {
        let signal = std::env::var_os("TANATL_QA_PRESSURE_SIGNAL").expect("VM controller");
        let temp =
            std::env::temp_dir().join(format!("tanatl-recover-{}", getrandom::u64().unwrap()));
        fs::create_dir(&temp).unwrap();
        let core = Arc::new(
            ExplorerCore::with_dirs(temp.join("home"), temp.join("cfg"), temp.join("cache"))
                .unwrap(),
        );
        let scheduler = Registry::default();
        assert_eq!(core.resources.describe(Path::new("/"))["limited"], true);
        for i in 0..2 {
            let src = temp.join(format!("src{i}"));
            let dst = temp.join(format!("dst{i}"));
            fs::create_dir(&src).unwrap();
            fs::create_dir(&dst).unwrap();
            let rule = json!({"version":1,"name":format!("Regla {i}"),"description":"","sources":[src],"destination":dst,
                "kind":"file","any":false,"conditions":[],"excluded":[],"action":"copy","limit":20,"priority":5});
            let id = core.call("automationSave", json!([rule])).unwrap()["id"].clone();
            let preview = explorer_core::automation::simulate(
                &core,
                &serde_json::from_value(rule).unwrap(),
                &AtomicBool::new(false),
                |_, _| {},
            )
            .unwrap();
            core.call("automationMode",json!([{"token":preview["runToken"],"mode":"change","minutes":1,"confirmed":true},id,1])).unwrap();
            scheduler.reload(core.clone()).unwrap();
            for n in 0..16 {
                fs::write(src.join("file"), format!("{i}-{n}")).unwrap();
            }
        }
        let wait = |limit: Duration, check: fn(&serde_json::Value) -> bool| {
            let start = Instant::now();
            loop {
                let result = core.call("automationList", json!([])).unwrap();
                if check(&result) {
                    break;
                }
                assert!(start.elapsed() < limit, "{result}");
                thread::sleep(Duration::from_millis(100));
            }
        };
        wait(MAX_BURST, |r| {
            r["rules"]
                .as_array()
                .unwrap()
                .iter()
                .all(|s| s["waiting"] == "resources")
        });
        for i in 0..2 {
            assert!(!temp.join(format!("dst{i}/file")).exists());
        }
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(signal)
            .unwrap();
        // First sample, 45 seconds of stabilization, then two serialized jobs.
        wait(RETRY * 5, |r| {
            r["runs"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|s| s["state"] == "completed")
                .count()
                == 2
        });
        for i in 0..2 {
            assert_eq!(
                fs::read_to_string(temp.join(format!("dst{i}/file"))).unwrap(),
                format!("{i}-15")
            );
        }
        let result = core.call("automationList", json!([])).unwrap();
        assert_eq!(result["runs"].as_array().unwrap().len(), 2);
        assert!(result["rules"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["waiting"].is_null()));
        drop(scheduler);
        drop(core);
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn native_change_open_and_schedule_copy_once_and_stop_on_disable() {
        let temp = std::env::temp_dir().join(format!(
            "tanatl-triggers-{}",
            hex::encode(getrandom::u64().unwrap().to_le_bytes())
        ));
        fs::create_dir(&temp).unwrap();
        let core = Arc::new(
            ExplorerCore::with_dirs(temp.join("home"), temp.join("cfg"), temp.join("cache"))
                .unwrap(),
        );
        // The test exercises real notify, timers and transfers. Avoid tying
        // their deadline to the host's 45 s pressure recovery period.
        core.resources.fixture_memory(2048);
        let scheduler = Registry::default();
        for mode in ["change", "open", "scheduled"] {
            let source = temp.join(format!("in-{mode}"));
            let dest = temp.join(format!("out-{mode}"));
            fs::create_dir(&source).unwrap();
            fs::create_dir(&dest).unwrap();
            let spec = json!({"version":1,"name":mode,"description":"","sources":[source],"destination":dest,"kind":"file","any":false,"conditions":[],"excluded":[],"action":"copy","limit":20,"priority":5});
            let id = core.call("automationSave", json!([spec])).unwrap()["id"].clone();
            let preview = explorer_core::automation::simulate(
                &core,
                &serde_json::from_value(spec).unwrap(),
                &AtomicBool::new(false),
                |_, _| {},
            )
            .unwrap();
            let opts =
                json!({"token":preview["runToken"],"mode":mode,"minutes":1,"confirmed":true});
            core.call("automationMode", json!([opts, id, 1])).unwrap();
            scheduler.reload(core.clone()).unwrap();
            fs::write(source.join("uno"), mode.as_bytes()).unwrap();
            if mode == "change" {
                let before = scheduler.0.lock().unwrap().as_ref().unwrap().wake.clone();
                scheduler.reload(core.clone()).unwrap();
                assert!(Arc::ptr_eq(
                    &before,
                    &scheduler.0.lock().unwrap().as_ref().unwrap().wake
                ));
            }
            if mode == "open" {
                scheduler.opened(&source);
                scheduler.opened(&source);
            }
            if mode == "scheduled" {
                let slot = scheduler.0.lock().unwrap();
                let active = slot.as_ref().unwrap();
                let deadline = active.wake.due.lock().unwrap()[&id.as_u64().unwrap()];
                assert!(
                    deadline.at.saturating_duration_since(Instant::now()) > Duration::from_secs(58)
                );
                if std::env::var_os("TANATL_QA_REAL_INTERVAL").is_none() {
                    active
                        .wake
                        .schedule(id.as_u64().unwrap(), Instant::now() + QUIET);
                }
            }
            let limit = Instant::now()
                + Duration::from_secs(
                    if mode == "scheduled" && std::env::var_os("TANATL_QA_REAL_INTERVAL").is_some()
                    {
                        100
                    } else {
                        45
                    },
                );
            loop {
                let runs = core.call("automationList", json!([])).unwrap();
                if runs["runs"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|r| r["ruleId"] == id && r["state"] == "completed")
                {
                    break;
                }
                assert!(Instant::now() < limit, "{mode}: {runs}");
                thread::sleep(Duration::from_millis(50));
            }
            assert_eq!(fs::read(dest.join("uno")).unwrap(), mode.as_bytes());
            let runs = core.call("automationList", json!([])).unwrap();
            assert_eq!(
                runs["runs"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|run| run["ruleId"] == id)
                    .count(),
                1
            );
            core.call("setToolEnabled", json!(["automation", false]))
                .unwrap();
            scheduler.reload(core.clone()).unwrap();
            assert!(scheduler.0.lock().unwrap().is_none());
            core.call("setToolEnabled", json!(["automation", true]))
                .unwrap();
            core.call("automationMode", json!([{"mode":"manual"},id,2]))
                .unwrap();
            scheduler.reload(core.clone()).unwrap();
            assert!(scheduler.0.lock().unwrap().is_none());
        }
        drop(core);
        fs::remove_dir_all(temp).unwrap();
    }
}
