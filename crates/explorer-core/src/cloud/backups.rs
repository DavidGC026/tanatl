//! Recovery for synchronized folders.
//!
//! Every bisync run moves the local versions it replaces or deletes into a
//! new folder under `copias/` (rclone `--backup-dir1`). The cloud side relies
//! on the provider's own trash and versions: Tanatl does not create folders in
//! the account. Runs are recorded in a bounded history, and a dry run of the
//! same command reports what a synchronization would delete or replace.
//!
//! The folders can change between a dry run and the run itself. A run is
//! therefore simulated again right before it executes and compared with the
//! plan the user approved, and its own log is compared with that simulation
//! afterwards. Between that last simulation and the run only rclone's
//! `--max-delete` and the local backups protect the files; on the cloud side,
//! recovery depends on what the provider offers. After a run that did not
//! finish, rclone rebuilds the next one from older listings and a dry run
//! cannot anticipate it: such a run needs its own confirmation.
use chrono::{DateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs,
    io::Read,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

/// Backups made since 0.12.0, one folder per run.
pub(super) const BACKUPS: &str = "copias";
/// Backups of the first synchronization before 0.12.0.
const INITIAL: &str = "copias-iniciales";
const HISTORY: &str = "historial";
const HISTORY_LIMIT: usize = 200;
/// The last plan shown to the user, named by a one-time token.
const SIMULATION: &str = "simulacion";
/// Free space left on the backups' filesystem besides the backup itself.
const SPACE_MARGIN: u64 = 64 << 20;
/// Files deleted in one run, on either side, above which an automatic run
/// stops and a manual one needs confirmation. rclone's `--max-delete` is a
/// percentage in bisync, so large folders need this absolute limit too.
pub(super) const MASS_DELETE: usize = 20;
pub(super) const RETENTION_DAYS: u32 = 30;
pub(super) const LIMIT_MB: u64 = 1024;
/// Names kept per category in a plan or history entry.
pub(super) const LISTED: usize = 50;

pub(super) fn retention_days() -> u32 {
    RETENTION_DAYS
}
pub(super) fn limit_mb() -> u64 {
    LIMIT_MB
}

/// What a bisync run changes, read from its JSON log. Path1 is this PC.
#[derive(Default, Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Plan {
    pub(super) local_deleted: Vec<String>,
    pub(super) local_replaced: Vec<String>,
    pub(super) remote_deleted: Vec<String>,
    pub(super) remote_replaced: Vec<String>,
    pub(super) copied: usize,
    /// The log exceeded its limit: counts are lower bounds.
    pub(super) truncated: bool,
}

impl Plan {
    pub(super) fn deleted(&self) -> usize {
        self.local_deleted.len() + self.remote_deleted.len()
    }
    pub(super) fn massive(&self) -> bool {
        self.truncated || self.deleted() > MASS_DELETE
    }
    fn destructive(&self) -> [(&'static str, &[String]); 4] {
        [
            ("se elimina de esta PC", &self.local_deleted),
            ("se reemplaza en esta PC", &self.local_replaced),
            ("se elimina de la nube", &self.remote_deleted),
            ("se reemplaza en la nube", &self.remote_replaced),
        ]
    }
    /// Deletions and replacements in this plan that `approved` did not show.
    /// New files are not listed: copying them loses nothing. An incomplete
    /// list cannot be checked unless it is exactly the approved one.
    pub(super) fn beyond(&self, approved: Option<&Plan>) -> Vec<String> {
        let mut unseen = Vec::new();
        if self.truncated && approved != Some(self) {
            unseen.push("la lista de cambios está incompleta".to_owned());
        }
        for (index, (label, names)) in self.destructive().into_iter().enumerate() {
            let seen: HashSet<&String> = approved
                .map(|a| a.destructive()[index].1.iter().collect())
                .unwrap_or_default();
            unseen.extend(
                names
                    .iter()
                    .filter(|name| !seen.contains(name))
                    .map(|name| format!("{label}: {name}")),
            );
        }
        unseen
    }
    /// Counts plus the first names of each category.
    pub(super) fn summary(&self) -> Value {
        let names = |list: &[String]| json!(list.iter().take(LISTED).collect::<Vec<_>>());
        json!({
            "localDeleted": self.local_deleted.len(),
            "localReplaced": self.local_replaced.len(),
            "remoteDeleted": self.remote_deleted.len(),
            "remoteReplaced": self.remote_replaced.len(),
            "copied": self.copied,
            "truncated": self.truncated,
            "massive": self.massive(),
            "files": {
                "localDeleted": names(&self.local_deleted),
                "localReplaced": names(&self.local_replaced),
                "remoteDeleted": names(&self.remote_deleted),
                "remoteReplaced": names(&self.remote_replaced),
            },
        })
    }
}

/// Reads the per-file differences bisync reports before applying them, e.g.
/// `- Path2    File was deleted          - informe.txt`. A change detected on
/// one side is applied to the other.
pub(super) fn plan(log: &[u8], truncated: bool) -> Plan {
    let mut plan = Plan {
        truncated,
        ..Plan::default()
    };
    for line in String::from_utf8_lossy(log).lines() {
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(message) = entry["msg"].as_str() else {
            continue;
        };
        let message = plain(message);
        let Some(rest) = message.trim_start().strip_prefix("- Path") else {
            continue;
        };
        let local_changed = match rest.as_bytes().first() {
            Some(b'1') => true,
            Some(b'2') => false,
            _ => continue,
        };
        let rest = rest[1..].trim_start();
        let (kind, detail) = if let Some(detail) = rest.strip_prefix("File is new") {
            ("new", detail)
        } else if let Some(detail) = rest.strip_prefix("File was deleted") {
            ("deleted", detail)
        } else if let Some(detail) = rest.strip_prefix("File changed") {
            ("changed", detail)
        } else {
            continue;
        };
        let Some((_, name)) = detail.split_once(" - ") else {
            continue;
        };
        let name = name.trim().to_owned();
        match (kind, local_changed) {
            ("new", _) => plan.copied += 1,
            ("deleted", true) => plan.remote_deleted.push(name),
            ("deleted", false) => plan.local_deleted.push(name),
            ("changed", true) => plan.remote_replaced.push(name),
            (_, _) => plan.local_replaced.push(name),
        }
    }
    plan
}

/// What the user saw before confirming a run.
#[derive(Debug, PartialEq)]
pub(super) enum Approval {
    Plan(Plan),
    /// Resuming a run that did not finish, whose changes no dry run can show.
    Unverified,
}

/// Keeps what was shown to the user: a plan, or none when it cannot be
/// known. The token returned with it is the only confirmation a manual run
/// accepts, and it approves one run.
pub(super) fn remember(work: &Path, plan: Option<&Plan>) -> Result<String, String> {
    let mut seed = [0u8; 16];
    fs::File::open("/dev/urandom")
        .and_then(|mut random| random.read_exact(&mut seed))
        .map_err(|e| e.to_string())?;
    let token: String = seed.iter().map(|b| format!("{b:02x}")).collect();
    crate::storage::save(work, SIMULATION, &json!({"token":token,"plan":plan}))?;
    Ok(token)
}

/// What was approved with `token`, if it is still the last thing shown.
pub(super) fn approved(work: &Path, token: Option<&str>) -> Option<Approval> {
    let token = token?;
    let stored = crate::storage::load(work, SIMULATION, Value::Null).ok()?;
    if stored["token"] != token {
        return None;
    }
    match &stored["plan"] {
        Value::Null => Some(Approval::Unverified),
        plan => serde_json::from_value(plan.clone())
            .ok()
            .map(Approval::Plan),
    }
}

pub(super) fn forget(work: &Path) {
    let _ = crate::storage::save(work, SIMULATION, &Value::Null);
}

/// Refuses a run whose backup might not fit. On the same filesystem rclone
/// moves the replaced and deleted files into the backup; elsewhere it copies
/// them first. Either way some room is kept free.
pub(super) fn space(local: &Path, work: &Path, plan: &Plan) -> Result<(), String> {
    let device = |path: &Path| {
        fs::metadata(path)
            .map(|meta| meta.dev())
            .map_err(|e| e.to_string())
    };
    let copied: u64 = if device(local)? == device(work)? {
        0
    } else {
        plan.local_deleted
            .iter()
            .chain(&plan.local_replaced)
            .filter_map(|name| fs::symlink_metadata(local.join(name)).ok())
            .filter(fs::Metadata::is_file)
            .map(|meta| meta.len())
            .sum()
    };
    let (free, needed) = (free_space(work)?, copied + SPACE_MARGIN);
    if free < needed {
        return Err(format!(
            "No hay espacio para guardar las copias de esta sincronización: se necesitan {} MB libres y quedan {} MB. Libera espacio y vuelve a intentarlo.",
            needed.div_ceil(1 << 20),
            free >> 20
        ));
    }
    Ok(())
}

#[cfg(test)]
thread_local! {
    /// Free bytes reported to `space` in this test thread.
    pub(super) static FREE_SPACE: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

fn free_space(dir: &Path) -> Result<u64, String> {
    #[cfg(test)]
    if let Some(free) = FREE_SPACE.get() {
        return Ok(free);
    }
    let stat = rustix::fs::statvfs(dir)
        .map_err(|e| format!("No se pudo comprobar el espacio libre · {e}"))?;
    Ok(stat.f_bavail.saturating_mul(stat.f_frsize))
}

/// Removes terminal colour sequences that some rclone versions keep in JSON logs.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// A new, empty backup folder for one run.
pub(super) fn create(work: &Path, now: DateTime<Utc>) -> Result<PathBuf, String> {
    let dir = work.join(BACKUPS);
    fs::DirBuilder::new()
        .recursive(true)
        .create(&dir)
        .map_err(|e| e.to_string())?;
    tempfile::Builder::new()
        .prefix(&format!("{}-", now.format("%Y%m%dT%H%M%SZ")))
        .tempdir_in(dir)
        .map(tempfile::TempDir::keep)
        .map_err(|e| e.to_string())
}

/// Keeps the folder only if the run moved files into it.
pub(super) fn keep_if_used(backup: &Path) -> Option<String> {
    if files(backup).next().is_some() {
        return name(backup);
    }
    remove_empty(backup);
    None
}

fn remove_empty(dir: &Path) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            remove_empty(&entry.path());
        }
    }
    // Fails, and keeps the folder, if anything is left inside.
    let _ = fs::remove_dir(dir);
}

fn name(backup: &Path) -> Option<String> {
    let parent = backup.parent()?.file_name()?.to_str()?;
    let own = backup.file_name()?.to_str()?;
    Some(format!("{parent}/{own}"))
}

/// Regular files below `dir`, without following links.
fn files(dir: &Path) -> impl Iterator<Item = (PathBuf, fs::Metadata)> {
    let dir = dir.to_path_buf();
    let mut stack = vec![dir.clone()];
    std::iter::from_fn(move || {
        while let Some(current) = stack.pop() {
            let Ok(meta) = fs::symlink_metadata(&current) else {
                continue;
            };
            if meta.is_dir() {
                stack.extend(
                    fs::read_dir(&current)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .map(|e| e.path()),
                );
            } else if current != dir {
                return Some((current, meta));
            }
        }
        None
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Backup {
    pub(super) name: String,
    pub(super) path: PathBuf,
    pub(super) created: i64,
    pub(super) bytes: u64,
    pub(super) files: usize,
}

/// Backups of a pair, newest first.
pub(super) fn list(work: &Path) -> Vec<Backup> {
    let mut all = Vec::new();
    for folder in [BACKUPS, INITIAL] {
        for entry in fs::read_dir(work.join(folder))
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !meta.is_dir() {
                continue;
            }
            let created = entry
                .file_name()
                .to_str()
                .and_then(|n| n.get(..16))
                .and_then(|stamp| {
                    chrono::NaiveDateTime::parse_from_str(stamp, "%Y%m%dT%H%M%SZ").ok()
                })
                .map_or(meta.mtime(), |time| {
                    Utc.from_utc_datetime(&time).timestamp()
                });
            let (mut bytes, mut count) = (0, 0);
            for (_, meta) in files(&path) {
                bytes += meta.size();
                count += 1;
            }
            let Some(name) = name(&path) else { continue };
            all.push(Backup {
                name,
                path,
                created,
                bytes,
                files: count,
            });
        }
    }
    all.sort_by(|a, b| b.created.cmp(&a.created).then(b.name.cmp(&a.name)));
    all
}

/// The backup with that exact name; never a path built from user input.
pub(super) fn find(work: &Path, name: &str) -> Result<Backup, String> {
    list(work)
        .into_iter()
        .find(|b| b.name == name)
        .ok_or_else(|| "Esa copia ya no existe.".into())
}

/// Backups older than the retention period. The newest one is always kept.
pub(super) fn expired(all: &[Backup], retention_days: u32, now: i64) -> Vec<Backup> {
    let limit = now - i64::from(retention_days) * 86_400;
    all.iter()
        .skip(1)
        .filter(|b| b.created < limit)
        .cloned()
        .collect()
}

pub(super) fn total(all: &[Backup]) -> u64 {
    all.iter().map(|b| b.bytes).sum()
}

pub(super) fn over_limit(all: &[Backup], limit_mb: u64) -> Option<String> {
    let bytes = total(all);
    (bytes > limit_mb.saturating_mul(1 << 20)).then(|| {
        format!(
            "Las copias de esta carpeta ocupan {} MB, más que el límite de {limit_mb} MB. Revisa y elimina las que ya no necesites.",
            bytes.div_ceil(1 << 20)
        )
    })
}

/// Paths of the files in a backup, relative to it, for restoring them.
pub(super) fn relative_files(dir: &Path, limit: usize) -> Result<Vec<PathBuf>, String> {
    let mut list = Vec::new();
    for (path, _) in files(dir) {
        if list.len() == limit {
            return Err(format!(
                "La copia tiene más de {limit} archivos. Ábrela y copia las carpetas que necesites."
            ));
        }
        list.push(
            path.strip_prefix(dir)
                .map_err(|e| e.to_string())?
                .to_path_buf(),
        );
    }
    list.sort();
    Ok(list)
}

pub(super) fn remove(backup: &Backup) -> Result<(), String> {
    fs::remove_dir_all(&backup.path).map_err(|e| format!("No se pudo eliminar la copia · {e}"))
}

pub(super) fn history(work: &Path) -> Result<Vec<Value>, String> {
    match crate::storage::load(work, HISTORY, json!([]))? {
        Value::Array(list) => Ok(list),
        _ => Ok(Vec::new()),
    }
}

/// Appends an entry, keeping the most recent ones.
pub(super) fn record(work: &Path, entry: Value) -> Result<(), String> {
    let mut all = history(work)?;
    all.push(entry);
    let excess = all.len().saturating_sub(HISTORY_LIMIT);
    all.drain(..excess);
    crate::storage::save(work, HISTORY, &json!(all)).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log(lines: &[&str]) -> Vec<u8> {
        lines
            .iter()
            .map(|m| json!({"level":"notice","msg":m}).to_string() + "\n")
            .collect::<String>()
            .into_bytes()
    }

    #[test]
    fn bisync_differences_become_a_plan_per_side() {
        let plan = plan(
            &log(&[
                "- Path1    File is new               - nuevo.txt",
                "- \u{1b}[34mPath2\u{1b}[0m    \u{1b}[31mFile was deleted\u{1b}[0m          - \u{1b}[36minforme - final.txt\u{1b}[0m",
                "- Path2    File changed: size (larger), time (newer) - datos/tabla.csv",
                "- Path1    File was deleted          - borrador.txt",
                "- Path1    File changed: time (newer) - notas.md",
                "- Path1    Queue delete              - /pc/otro.txt",
                "Bisync successful",
            ]),
            false,
        );
        assert_eq!(plan.copied, 1);
        assert_eq!(plan.local_deleted, ["informe - final.txt"]);
        assert_eq!(plan.local_replaced, ["datos/tabla.csv"]);
        assert_eq!(plan.remote_deleted, ["borrador.txt"]);
        assert_eq!(plan.remote_replaced, ["notas.md"]);
        assert!(!plan.massive());
        let many: Vec<String> = (0..=MASS_DELETE)
            .map(|i| format!("- Path2    File was deleted - f{i}.txt"))
            .collect();
        let refs: Vec<&str> = many.iter().map(String::as_str).collect();
        assert!(super::plan(&log(&refs), false).massive());
        assert!(super::plan(b"", true).massive());
        let harmless = super::plan(&log(&["- Path1    File is new - a"]), false);
        assert_eq!((harmless.deleted(), harmless.copied), (0, 1));
    }

    #[test]
    fn retention_keeps_the_newest_and_warns_above_the_limit() {
        let tmp = tempfile::tempdir().unwrap();
        let work = tmp.path();
        let now = Utc::now();
        let old = create(work, now - chrono::Duration::days(40)).unwrap();
        fs::create_dir_all(old.join("sub")).unwrap();
        fs::write(old.join("sub/a.txt"), vec![0; 3 << 20]).unwrap();
        let recent = create(work, now - chrono::Duration::days(2)).unwrap();
        fs::write(recent.join("b.txt"), b"b").unwrap();
        let empty = create(work, now).unwrap();
        assert_eq!(keep_if_used(&empty), None);
        assert!(!empty.exists());
        assert_eq!(keep_if_used(&recent).as_deref(), name(&recent).as_deref());
        let all = list(work);
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].files, 1);
        assert_eq!(all[1].bytes, 3 << 20);
        let gone = expired(&all, 30, now.timestamp());
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].path, old);
        // Even an expired backup survives if it is the only one.
        assert!(expired(&all[1..], 30, now.timestamp()).is_empty());
        assert!(over_limit(&all, 2).is_some());
        assert!(over_limit(&all, 4).is_none());
        assert!(find(work, "../../etc").is_err());
        assert_eq!(find(work, &all[0].name).unwrap().path, recent);
    }

    #[test]
    fn only_deletions_and_replacements_the_user_saw_are_approved() {
        let seen = Plan {
            local_deleted: vec!["a.txt".into()],
            remote_replaced: vec!["b.txt".into()],
            copied: 2,
            ..Plan::default()
        };
        assert!(seen.beyond(Some(&seen)).is_empty());
        // Fewer changes, or more new files, need no new confirmation.
        let smaller = Plan {
            copied: 9,
            ..Plan::default()
        };
        assert!(smaller.beyond(Some(&seen)).is_empty());
        // The same name in another category is a different change.
        let moved = Plan {
            remote_deleted: vec!["a.txt".into()],
            local_deleted: vec!["a.txt".into()],
            ..Plan::default()
        };
        assert_eq!(moved.beyond(Some(&seen)), ["se elimina de la nube: a.txt"]);
        assert_eq!(seen.beyond(None).len(), 2);
        let truncated = Plan {
            truncated: true,
            ..seen.clone()
        };
        assert!(!truncated.beyond(Some(&seen)).is_empty());
        assert!(truncated.beyond(Some(&truncated)).is_empty());

        let tmp = tempfile::tempdir().unwrap();
        let token = remember(tmp.path(), Some(&seen)).unwrap();
        assert_eq!(
            approved(tmp.path(), Some(&token)),
            Some(Approval::Plan(seen.clone()))
        );
        assert_eq!(approved(tmp.path(), Some("otro")), None);
        assert_eq!(approved(tmp.path(), None), None);
        let newer = remember(tmp.path(), None).unwrap();
        assert_ne!(newer, token);
        assert_eq!(approved(tmp.path(), Some(&token)), None);
        assert_eq!(
            approved(tmp.path(), Some(&newer)),
            Some(Approval::Unverified)
        );
        forget(tmp.path());
        assert_eq!(approved(tmp.path(), Some(&newer)), None);
    }

    #[test]
    fn backups_need_room_for_what_they_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let plan = Plan {
            local_replaced: vec!["grande.bin".into()],
            ..Plan::default()
        };
        fs::write(tmp.path().join("grande.bin"), vec![0; 1 << 20]).unwrap();
        FREE_SPACE.set(Some(SPACE_MARGIN - 1));
        let refused = space(tmp.path(), tmp.path(), &plan).unwrap_err();
        assert!(refused.contains("No hay espacio"), "{refused}");
        FREE_SPACE.set(Some(SPACE_MARGIN));
        assert!(space(tmp.path(), tmp.path(), &plan).is_ok());
        FREE_SPACE.set(None);
        assert!(space(tmp.path(), tmp.path(), &plan).is_ok());
    }

    #[test]
    fn history_is_bounded() {
        let tmp = tempfile::tempdir().unwrap();
        for i in 0..HISTORY_LIMIT + 5 {
            record(tmp.path(), json!({"n": i})).unwrap();
        }
        let all = history(tmp.path()).unwrap();
        assert_eq!(all.len(), HISTORY_LIMIT);
        assert_eq!(all[0]["n"], 5);
    }
}
