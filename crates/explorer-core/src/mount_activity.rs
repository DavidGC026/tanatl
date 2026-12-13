//! Weak registrations live for exactly as long as the corresponding job.
//! Admission shares the transfer lifecycle lock with unmount.
use crate::ExplorerCore;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, Weak,
    },
};
#[derive(Default)]
pub(crate) struct Activity {
    tools: Mutex<Vec<Weak<Vec<PathBuf>>>>,
    requests: Mutex<Vec<(String, Weak<AtomicBool>)>>,
}
impl Activity {
    pub(crate) fn register(&self, id: &str, stop: &Arc<AtomicBool>) {
        let mut pending = self.requests.lock().unwrap();
        pending.retain(|(_, flag)| flag.strong_count() != 0);
        pending.push((id.to_owned(), Arc::downgrade(stop)));
    }
    pub(crate) fn cancel(&self, id: &str) {
        self.requests.lock().unwrap().retain(|(key, flag)| {
            let Some(flag) = flag.upgrade() else {
                return false;
            };
            if key == id {
                flag.store(true, Ordering::Release);
                return false;
            }
            true
        });
    }
}

impl ExplorerCore {
    #[must_use]
    pub fn track_tool_paths(&self, paths: &[&Path]) -> Arc<Vec<PathBuf>> {
        let _guard = self.network_lifecycle.lock().unwrap();
        let paths = Arc::new(
            paths
                .iter()
                .filter(|p| p.is_absolute())
                .map(|p| p.to_path_buf())
                .collect(),
        );
        let mut tools = self.activity.tools.lock().unwrap();
        tools.retain(|v| v.strong_count() != 0);
        tools.push(Arc::downgrade(&paths));
        paths
    }
    pub(crate) fn mount_busy(&self, path: &Path) -> bool {
        self.transfers.uses_path(path)
            || self
                .activity
                .tools
                .lock()
                .unwrap()
                .iter()
                .filter_map(Weak::upgrade)
                .any(|paths| {
                    paths
                        .iter()
                        .any(|p| p.starts_with(path) || path.starts_with(p))
                })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn cancel_only_requested_profile_and_hold_mount_until_tools_finish() {
        let t = tempfile::tempdir().unwrap();
        let core = ExplorerCore::with_dirs(
            t.path().join("h"),
            t.path().join("c"),
            t.path().join("cache"),
        )
        .unwrap();
        let first = Arc::new(AtomicBool::new(false));
        let second = Arc::new(AtomicBool::new(false));
        core.activity.register("a", &first);
        core.activity.register("b", &second);
        core.activity.cancel("a");
        assert!(first.load(Ordering::Acquire));
        assert!(!second.load(Ordering::Acquire));
        let job = core.track_tool_paths(&[Path::new("/nas/a.zip"), Path::new("/disk/b")]);
        let result = core
            .call("netUnmount", json!([{"type":"sshfs","path":"/nas"}]))
            .unwrap();
        assert_eq!(result["code"], "busy");
        assert!(!core.mount_busy(Path::new("/nas2")));
        drop(job);
        assert!(!core.mount_busy(Path::new("/nas")));
    }
}
