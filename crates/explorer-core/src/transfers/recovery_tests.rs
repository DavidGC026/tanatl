use super::*;
use std::{os::unix::fs::symlink, process::Command};

fn open(root: &Path) -> TransferManager {
    TransferManager::open(
        Arc::new(crate::history::History::default()),
        Some(root.join("journal")),
    )
    .unwrap()
}
fn fixture() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    for child in ["in", "out"] {
        fs::create_dir(temp.path().join(child)).unwrap();
    }
    fs::write(temp.path().join("in/report"), b"the selected original").unwrap();
    temp
}
#[test]
fn crash_child() {
    let Some(root) = std::env::var_os("TANATL_TEST_TX_ROOT") else {
        return;
    };
    let root = PathBuf::from(root);
    let destination = std::env::var_os("TANATL_TEST_DEST")
        .map(PathBuf::from)
        .unwrap();
    let action = std::env::var("TANATL_TEST_ACTION").unwrap();
    if matches!(
        action.as_str(),
        "automation" | "organize" | "rename" | "tag" | "createFolder"
    ) {
        let core = test_core(&root);
        let mut spec = spec(&root);
        match action.as_str() {
            "organize" => spec["action"] = json!("byExtension"),
            "rename" => {
                spec["action"] = json!("rename");
                spec["argument"] = json!("arch-");
                spec["destination"] = Value::Null;
            }
            "tag" => {
                spec["action"] = json!("tag");
                spec["argument"] = json!("archivo");
                spec["destination"] = Value::Null;
            }
            "createFolder" => spec["action"] = json!("createFolder"),
            _ => {}
        }
        let authorize = matches!(action.as_str(), "organize" | "rename");
        let id = core.call("automationSave", json!([spec])).unwrap()["id"].clone();
        let preview = crate::automation::simulate(
            &core,
            &serde_json::from_value(spec).unwrap(),
            &AtomicBool::new(false),
            |_, _| {},
        )
        .unwrap();
        core.call(
            "automationRun",
            json!([preview["runToken"], id, 1, authorize]),
        )
        .unwrap();
        thread::sleep(Duration::from_secs(5));
        panic!("No se interrumpió la regla");
    }
    if action == "reopen" {
        let _core = test_core(&root);
        for _ in 0..500 {
            thread::sleep(Duration::from_millis(10));
        }
        panic!("La limpieza no alcanzó la fase solicitada");
    }
    let manager = open(&root);
    if action == "retry" {
        retry(&manager).unwrap();
    } else {
        manager
        .start(
            &json!({"action":action,"destination":destination,"sources":[root.join("in/report")]}),
        )
        .unwrap();
    }
    for _ in 0..500 {
        thread::sleep(Duration::from_millis(10));
    }
    panic!("La fase solicitada no se alcanzó");
}
fn crash(root: &Path, dest: &Path, action: &str, phase: &str) {
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "transfers::recovery_tests::crash_child",
            "--nocapture",
        ])
        .env("TANATL_TEST_TX_ROOT", root)
        .env("TANATL_TEST_DEST", dest)
        .env("TANATL_TEST_ACTION", action)
        .env("TANATL_TEST_CRASH_AT", phase)
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(83),
        "{phase} · {}",
        String::from_utf8_lossy(&output.stderr)
    );
}
fn wait(m: &TransferManager, expected: &str) -> Value {
    super::tests::wait_state(m, "transfer-1", expected)
}
fn retry(m: &TransferManager) -> Result<Value, String> {
    m.call("transferRetry", &[json!("transfer-1")]).unwrap()
}
#[test]
fn real_exit_at_publication_is_reconciled_once_even_with_concurrent_windows() {
    for phase in ["PublicationGap", "DestinationPublished"] {
        let temp = fixture();
        let root = temp.path();
        crash(root, &root.join("out"), "copy", phase);
        let manager = open(root);
        let secondary = open(root);
        assert!(secondary.start(&json!({"sources":[root.join("in/report")],"destination":root.join("out"),"action":"copy"})).is_err());
        let (a, b) = thread::scope(|s| {
            let a = s.spawn(|| retry(&manager));
            (retry(&manager), a.join().unwrap())
        });
        assert_ne!(a.is_ok(), b.is_ok());
        assert_eq!(wait(&manager, "completed")["results"][0]["recovered"], true);
        assert!(retry(&manager).is_err());
        assert!(!root.join("journal/transfer-1.json").exists());
        assert_eq!(
            fs::read(root.join("out/report")).unwrap(),
            fs::read(root.join("in/report")).unwrap()
        );
        drop(manager);
        assert!(super::tests::list(&open(root)).is_empty());
    }
}
// Called while the loopback SSHFS integration fixture owns a mounted filesystem.
pub(crate) fn interrupted_sshfs_move_requires_review(mount: &Path) {
    let destination = tempfile::tempdir_in(mount).unwrap();
    let temp = fixture();
    let root = temp.path();
    crash(root, destination.path(), "move", "Prepared");
    let manager = open(root);
    retry(&manager).unwrap();
    wait(&manager, "review");
    drop(manager);
    let reopened = open(root);
    assert_eq!(super::tests::list(&reopened)[0]["state"], "review");
    assert!(retry(&reopened).is_err());
    assert_eq!(
        fs::read(root.join("in/report")).unwrap(),
        b"the selected original"
    );
    assert_eq!(fs::read_dir(destination.path()).unwrap().count(), 0);
}
#[test]
fn changed_entries_mounts_and_symlinks_require_review_after_process_exit() {
    for change in [
        "source",
        "contents",
        "sourceLink",
        "ancestor",
        "dst",
        "mount",
        "foreignPublished",
        "collision",
    ] {
        let temp = fixture();
        let root = temp.path();
        let src = root.join("in/report");
        let dest = root.join("out");
        crash(
            root,
            &dest,
            "copy",
            if change == "foreignPublished" {
                "PublicationGap"
            } else {
                "Prepared"
            },
        );
        match change {
            "source" => {
                fs::rename(&src, root.join("old")).unwrap();
                fs::write(&src, b"the selected original").unwrap();
            }
            "contents" => fs::write(&src, b"the tampered original").unwrap(),
            "sourceLink" => {
                fs::rename(&src, root.join("old")).unwrap();
                symlink(root.join("old"), &src).unwrap();
            }
            "ancestor" => {
                fs::rename(root.join("in"), root.join("old")).unwrap();
                symlink(root.join("old"), root.join("in")).unwrap();
            }
            "dst" => {
                fs::rename(&dest, root.join("old")).unwrap();
                fs::create_dir(&dest).unwrap();
            }
            "mount" => {
                let dir = root.join("journal");
                let mut saved = crate::storage::load(&dir, "transfer-1", Value::Null).unwrap();
                saved["ledger"]["destination"]["mount"] = json!(0);
                crate::storage::save(&dir, "transfer-1", &saved).unwrap();
            }
            "foreignPublished" => {
                fs::rename(dest.join("report"), root.join("old")).unwrap();
                fs::copy(&src, dest.join("report")).unwrap();
            }
            "collision" => fs::write(dest.join("report"), b"already exists").unwrap(),
            _ => unreachable!(),
        }
        let m = open(root);
        retry(&m).unwrap();
        if change == "collision" {
            wait(&m, "conflict");
            assert_eq!(fs::read(dest.join("report")).unwrap(), b"already exists");
        } else {
            wait(&m, "review");
            assert!(retry(&m).is_err());
        }
        assert!(src.exists());
        assert_eq!(
            dest.join("report").exists(),
            matches!(change, "foreignPublished" | "collision")
        );
    }
}
#[test]
fn early_exit_and_legacy_records_never_guess_publication() {
    for phase in [
        "Prepared",
        "Running",
        "TemporaryCreated",
        "ContentVerified",
        "legacy",
    ] {
        let temp = fixture();
        let root = temp.path();
        crash(
            root,
            &root.join("out"),
            "copy",
            if phase == "legacy" { "Prepared" } else { phase },
        );
        if phase == "legacy" {
            let dir = root.join("journal");
            let mut r = crate::storage::load(&dir, "transfer-1", Value::Null).unwrap();
            r.as_object_mut().unwrap().remove("version");
            r.as_object_mut().unwrap().remove("ledger");
            r["action"] = json!("move");
            crate::storage::save(&dir, "transfer-1", &r).unwrap();
        }
        let m = open(root);
        if phase == "legacy" {
            wait(&m, "review");
            assert!(retry(&m).is_err());
        } else {
            retry(&m).unwrap();
            wait(
                &m,
                if matches!(phase, "Prepared" | "Running" | "ContentVerified") {
                    "completed"
                } else {
                    "review"
                },
            );
        }
        assert!(root.join("in/report").exists());
        assert_eq!(
            root.join("out/report").exists(),
            matches!(phase, "Prepared" | "Running" | "ContentVerified")
        );
    }
}
#[test]
fn move_across_distinct_volumes_does_not_delete_after_publication_gap() {
    use std::os::unix::fs::MetadataExt;
    let temp = fixture();
    let root = temp.path();
    let dest = tempfile::tempdir_in("/dev/shm").unwrap();
    assert_ne!(
        fs::metadata(root).unwrap().dev(),
        fs::metadata(dest.path()).unwrap().dev()
    );
    crash(root, dest.path(), "move", "PublicationGap");
    let m = open(root);
    retry(&m).unwrap();
    wait(&m, "review");
    assert_eq!(
        fs::read(root.join("in/report")).unwrap(),
        fs::read(dest.path().join("report")).unwrap()
    );
}
#[test]
fn interrupted_post_rename_cannot_reapply_move() {
    let temp = fixture();
    let root = temp.path();
    crash(root, &root.join("out"), "move", "SourceRemoved");
    let m = open(root);
    retry(&m).unwrap();
    wait(&m, "review");
    assert!(!root.join("in/report").exists());
    assert_eq!(
        fs::read(root.join("out/report")).unwrap(),
        b"the selected original"
    );
}

#[test]
#[ignore = "ejecutar dentro de un espacio de nombres de montaje privado"]
fn replacing_mount_with_bind_of_same_directory_requires_review() {
    assert_eq!(
        std::env::var("TANATL_PRIVATE_MOUNT_TEST").as_deref(),
        Ok("1")
    );
    let root = fixture();
    let dest = root.path().join("out");
    crash(root.path(), &dest, "copy", "Prepared");
    let run = Command::new("mount")
        .arg("--bind")
        .arg(&dest)
        .arg(&dest)
        .status()
        .unwrap();
    assert!(run.success());
    let before = fs::metadata(&dest).unwrap();
    let m = open(root.path());
    let result = retry(&m);
    match result {
        Ok(_) => {
            wait(&m, "review");
        }
        Err(e) => assert!(e.contains("mont")),
    }
    assert!(!dest.join("report").exists() && before.is_dir());
    assert!(Command::new("umount")
        .arg(&dest)
        .status()
        .unwrap()
        .success());
}

fn test_core(root: &Path) -> crate::ExplorerCore {
    crate::ExplorerCore::with_dirs(root.join("home"), root.join("config"), root.join("cache"))
        .unwrap()
}
fn spec(root: &Path) -> Value {
    json!({"version":1,"name":"Informe","description":"","sources":[root.join("in")],"destination":root.join("out"),"kind":"file","any":false,"conditions":[],"excluded":[],"action":"copy","limit":10,"priority":5})
}
#[test]
fn crashed_rule_revalidates_revision_before_acknowledging_the_published_copy() {
    for changed in [true, false] {
        let temp = fixture();
        let root = temp.path();
        fs::File::options()
            .write(true)
            .open(root.join("in/report"))
            .unwrap()
            .set_modified(std::time::SystemTime::now() - Duration::from_secs(10))
            .unwrap();
        crash(root, &root.join("out"), "automation", "PublicationGap");
        let core = test_core(root);
        if changed {
            let mut edited = spec(root);
            edited["conditions"] = json!([{"type":"minBytes","value":100000}]);
            core.call("automationSave", json!([edited, 1, 1])).unwrap();
        }
        core.call("transferRetry", json!(["transfer-1"])).unwrap();
        let expected = if changed { "review" } else { "completed" };
        super::tests::wait_state(&core.transfers, "transfer-1", expected);
        assert_eq!(
            fs::read(root.join("out/report")).unwrap(),
            fs::read(root.join("in/report")).unwrap()
        );
        assert_eq!(
            core.call("automationList", json!([])).unwrap()["runs"][0]["state"],
            expected
        );
    }
}

#[test]
fn interruption_of_recovery_does_not_repeat_publication() {
    for phase in [
        "RecoveryIntent",
        "PublicationGap",
        "DeletedAfterRecoveryLink",
    ] {
        let temp = fixture();
        let root = temp.path();
        let dest = root.join("out");
        crash(root, &dest, "copy", "ContentVerified");
        crash(
            root,
            &dest,
            "retry",
            if phase == "DeletedAfterRecoveryLink" {
                "PublicationGap"
            } else {
                phase
            },
        );
        if phase == "DeletedAfterRecoveryLink" {
            fs::remove_file(dest.join("report")).unwrap();
        }
        let m = open(root);
        retry(&m).unwrap();
        wait(
            &m,
            if phase == "PublicationGap" {
                "completed"
            } else {
                "review"
            },
        );
        assert_eq!(dest.join("report").exists(), phase == "PublicationGap");
        assert!(root.join("in/report").exists());
    }
}
#[test]
fn retained_source_after_cross_volume_crash_is_identified_and_left_intact() {
    let temp = fixture();
    let root = temp.path();
    let dest = tempfile::tempdir_in("/dev/shm").unwrap();
    crash(root, dest.path(), "move", "RetirementGap");
    let ledger = crate::storage::load(&root.join("journal"), "transfer-1", Value::Null).unwrap();
    let retention = ledger["ledger"]["items"][root.join("in/report").to_str().unwrap()]
        ["retention"]
        .as_str()
        .unwrap();
    let copy = root.join("in").join(retention).join("source");
    let m = open(root);
    retry(&m).unwrap();
    let report = wait(&m, "review");
    assert!(report["error"].as_str().unwrap().contains(retention));
    assert_eq!(
        fs::read(&copy).unwrap(),
        fs::read(dest.path().join("report")).unwrap()
    );
}
#[test]
fn inode_number_reuse_does_not_override_birth_or_mount_uncertainty() {
    let temp = fixture();
    let file = temp.path().join("in/report");
    let before = Selection::read(&file).unwrap();
    let mut raw = json!(before);
    raw["entry"]["birth"] = json!([1234567, 98765]);
    let reused: Selection = serde_json::from_value(raw.clone()).unwrap();
    assert!(!before.agrees(&reused));
    raw["entry"]["birth"] = Value::Null;
    let uncertain: Selection = serde_json::from_value(raw).unwrap();
    assert!(!uncertain.entry.recoverable());
}

#[test]
fn corrupt_special_and_future_records_leave_the_other_jobs_available() {
    let temp = fixture();
    let root = temp.path();
    crash(root, &root.join("out"), "copy", "Prepared");
    let dir = root.join("journal");
    fs::write(dir.join("transfer-2.json"), b"{").unwrap();
    let mut future = journal::load(&dir, "transfer-1").unwrap();
    future["version"] = json!(100);
    crate::storage::save(&dir, "transfer-3", &future).unwrap();
    symlink(dir.join("transfer-1.json"), dir.join("transfer-4.json")).unwrap();
    rustix::fs::mkfifoat(
        rustix::fs::CWD,
        dir.join("transfer-5.json"),
        rustix::fs::Mode::RUSR,
    )
    .unwrap();
    let m = open(root);
    let list = m.call("transferList", &[]).unwrap().unwrap();
    assert_eq!(list["recoveryErrors"].as_array().unwrap().len(), 4);
    retry(&m).unwrap();
    wait(&m, "completed");
    assert!(root.join("out/report").exists());
}

#[test]
fn a_fork_inherited_descriptor_cannot_keep_the_closed_queue_locked() {
    let root = fixture();
    let m = open(root.path());
    let inherited = match &*m.shared.lease.lock().unwrap() {
        Lease::Held(fd) => fd.try_clone().unwrap(),
        _ => panic!("la cola debe tener el diario"),
    };
    drop(m);
    let next = open(root.path());
    assert!(next.available());
    drop(inherited);
}

fn organization_fixture() -> tempfile::TempDir {
    let temp = fixture();
    let root = temp.path();
    fs::remove_file(root.join("in/report")).unwrap();
    for file in [root.join("in/a.txt"), root.join("in/z.txt")] {
        fs::write(&file, file.file_name().unwrap().as_encoded_bytes()).unwrap();
        fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(std::time::SystemTime::now() - Duration::from_secs(10))
            .unwrap();
    }
    temp
}

#[test]
fn nested_folder_publication_is_reconciled_without_moving_a_completed_entry_twice() {
    for phase in [
        "FolderIntent",
        "FolderStaged",
        "FolderPublicationGap",
        "ItemCompleted",
    ] {
        let temp = organization_fixture();
        let root = temp.path();
        let dest = root.join("out");
        crash(root, &dest, "organize", phase);
        if phase == "ItemCompleted" {
            assert!(dest.join("txt/a.txt").is_file());
            assert!(!root.join("in/a.txt").exists());
        } else {
            assert!(root.join("in/a.txt").is_file());
        }
        let folder_before_retry = journal::folder(&dest.join("txt"))
            .and_then(|dir| Identity::fd(&dir))
            .ok();
        let core = test_core(root);
        core.call("transferRetry", json!(["transfer-1"])).unwrap();
        tests::wait_state(&core.transfers, "transfer-1", "completed");
        assert!(core.call("transferRetry", json!(["transfer-1"])).is_err());
        for name in ["a.txt", "z.txt"] {
            assert_eq!(
                fs::read(dest.join("txt").join(name)).unwrap(),
                name.as_bytes()
            );
            assert!(!root.join("in").join(name).exists());
        }
        if let Some(before) = folder_before_retry {
            assert!(before.directory_matches(
                &Identity::fd(&journal::folder(&dest.join("txt")).unwrap()).unwrap()
            ));
        }
        assert_eq!(fs::read_dir(&dest).unwrap().count(), 1);
        let runs = core.call("automationList", json!([])).unwrap();
        assert_eq!(runs["runs"][0]["processed"], 2);
    }
}

#[test]
fn ambiguous_organization_interruption_preserves_sources_and_requires_review() {
    for phase in ["FolderCreated", "FolderPublicationGap", "PublicationGap"] {
        let temp = organization_fixture();
        let root = temp.path();
        let dest = root.join("out");
        crash(root, &dest, "organize", phase);
        if phase == "FolderPublicationGap" {
            fs::rename(dest.join("txt"), dest.join("old")).unwrap();
            fs::create_dir(dest.join("txt")).unwrap();
            fs::write(dest.join("txt/a.txt"), b"other user data").unwrap();
        }
        let core = test_core(root);
        core.call("transferRetry", json!(["transfer-1"])).unwrap();
        tests::wait_state(&core.transfers, "transfer-1", "review");
        assert!(core.call("transferRetry", json!(["transfer-1"])).is_err());
        assert!(root.join("in/a.txt").exists() && root.join("in/z.txt").exists());
        let target = dest.join("txt/a.txt");
        match phase {
            "FolderCreated" => assert!(!target.exists()),
            "FolderPublicationGap" => assert_eq!(fs::read(target).unwrap(), b"other user data"),
            _ => assert_eq!(fs::read(target).unwrap(), b"a.txt"),
        }
    }
}

#[test]
fn organization_restores_history_when_the_last_result_is_durable() {
    let temp = organization_fixture();
    let root = temp.path();
    fs::remove_file(root.join("in/z.txt")).unwrap();
    let dest = root.join("out");
    crash(root, &dest, "organize", "ItemCompleted");
    for _ in 0..2 {
        let core = test_core(root);
        assert!(core.call("transferRetry", json!(["transfer-1"])).is_err());
        let transfer = tests::wait_state(&core.transfers, "transfer-1", "completed");
        assert_eq!(
            transfer["results"][0]["target"],
            json!(dest.join("txt/a.txt"))
        );
        let runs = core.call("automationList", json!([])).unwrap();
        assert_eq!(runs["runs"].as_array().unwrap().len(), 1);
        assert_eq!(runs["runs"][0]["processed"], 1);
        assert!(!root.join("in/a.txt").exists());
        assert_eq!(fs::read(dest.join("txt/a.txt")).unwrap(), b"a.txt");
    }
}

#[test]
fn edits_resume_after_intent_publication_and_durable_partial_completion() {
    for (action, phase) in [
        ("rename", "EditIntent"),
        ("rename", "EditPublicationGap"),
        ("rename", "ItemCompleted"),
        ("tag", "EditPublicationGap"),
        ("tag", "ItemCompleted"),
        ("createFolder", "FolderPublicationGap"),
    ] {
        let temp = organization_fixture();
        let root = temp.path();
        crash(root, &root.join("out"), action, phase);
        let core = test_core(root);
        core.call("transferRetry", json!(["transfer-1"])).unwrap();
        tests::wait_state(&core.transfers, "transfer-1", "completed");
        let runs = core.call("automationList", json!([])).unwrap();
        assert_eq!(runs["runs"][0]["processed"], 2);
        for name in ["a.txt", "z.txt"] {
            let source = root.join("in").join(name);
            match action {
                "rename" => {
                    assert!(!source.exists());
                    assert_eq!(
                        fs::read(root.join("in").join(format!("arch-{name}"))).unwrap(),
                        name.as_bytes()
                    );
                }
                "tag" => {
                    let mut buf = [0u8; 256];
                    let len = rustix::fs::lgetxattr(
                        &source,
                        crate::automation::TAG_ATTRIBUTE,
                        &mut buf[..],
                    )
                    .unwrap();
                    assert_eq!(&buf[..len], b"archivo");
                }
                _ => {
                    assert!(root
                        .join("out")
                        .join(name.trim_end_matches(".txt"))
                        .is_dir());
                    assert!(source.is_file());
                }
            }
        }
    }
}

#[test]
fn replaced_rename_result_is_never_adopted_with_an_equal_hash() {
    let temp = organization_fixture();
    let root = temp.path();
    crash(root, &root.join("out"), "rename", "EditPublicationGap");
    let output = root.join("in/arch-a.txt");
    fs::rename(&output, root.join("old")).unwrap();
    fs::write(&output, b"a.txt").unwrap();
    let core = test_core(root);
    core.call("transferRetry", json!(["transfer-1"])).unwrap();
    tests::wait_state(&core.transfers, "transfer-1", "review");
    assert_eq!(fs::read(output).unwrap(), b"a.txt");
    assert!(root.join("in/z.txt").is_file());
}

// H1 (auditoría 2026-12-07): el diario no debe quedar inaccesible para siempre.
#[test]
fn a_second_window_regains_the_journal_once_the_first_releases_it() {
    let temp = fixture();
    let root = temp.path();
    fs::create_dir(root.join("out2")).unwrap();
    // An interrupted job the second window must recover when it gets the journal.
    crash(root, &root.join("out"), "copy", "Prepared");
    let first = open(root);
    let second = open(root);
    let copy =
        json!({"action":"copy","destination":root.join("out2"),"sources":[root.join("in/report")]});
    assert!(!second.available());
    assert!(second.start(&copy).is_err());
    assert!(super::tests::list(&second).is_empty());
    drop(first);
    assert!(second.available(), "el diario liberado debe poder tomarse");
    let recovered = super::tests::list(&second);
    assert_eq!(recovered.len(), 1);
    assert_eq!(recovered[0]["id"], "transfer-1");
    let started = second.start(&copy).unwrap();
    assert_eq!(
        started["id"], "transfer-2",
        "no se reutilizan identificadores"
    );
    super::tests::wait_state(&second, "transfer-2", "completed");
    let list = second.call("transferList", &[]).unwrap().unwrap();
    assert_eq!(list["recoveryErrors"], json!([]));
    // The recovered job can still be resumed by its new owner.
    retry(&second).unwrap();
    wait(&second, "completed");
}

#[test]
fn the_network_login_helper_never_takes_the_transfer_journal() {
    let temp = fixture();
    let root = temp.path();
    let helper = crate::ExplorerCore::with_dirs_for_network_login(
        root.join("home"),
        root.join("config"),
        root.join("cache"),
    )
    .unwrap();
    assert!(!helper.transfers.available());
    assert!(helper
        .call("transferStart", json!([{"action":"copy","destination":root.join("out"),"sources":[root.join("in/report")]}]))
        .is_err());
    let gui = test_core(root);
    let started = gui
        .call("transferStart", json!([{"action":"copy","destination":root.join("out"),"sources":[root.join("in/report")]}]))
        .unwrap();
    let id = started["id"].as_str().unwrap().to_owned();
    super::tests::wait_state(&gui.transfers, &id, "completed");
    assert_eq!(
        helper.call("transferList", json!([])).unwrap()["jobs"],
        json!([])
    );
    drop(helper);
    assert!(gui.transfers.available());
}

// H4 (auditoría 2026-12-07): una caída después de registrar la finalización no
// debe dejar para siempre el enlace testigo oculto en el destino.
fn stage_leftovers(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(".fluent-transfer-")
        })
        .collect()
}
fn completed_after_crash(action: &str) -> (tempfile::TempDir, PathBuf) {
    let temp = if action == "organize" {
        organization_fixture()
    } else {
        fixture()
    };
    let root = temp.path();
    if action == "automation" {
        fs::File::options()
            .write(true)
            .open(root.join("in/report"))
            .unwrap()
            .set_modified(std::time::SystemTime::now() - Duration::from_secs(10))
            .unwrap();
    }
    crash(root, &root.join("out"), action, "ItemCompleted");
    let inner = if action == "organize" {
        root.join("out/txt")
    } else {
        root.join("out")
    };
    assert_eq!(
        stage_leftovers(&inner).len(),
        1,
        "la caída debe dejar el testigo"
    );
    (temp, inner)
}
fn published(inner: &Path) -> PathBuf {
    fs::read_dir(inner)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| !p.file_name().unwrap().to_string_lossy().starts_with('.'))
        .unwrap()
}
fn wait_for(mut done: impl FnMut() -> bool) -> bool {
    let deadline = std::time::Instant::now() + Duration::from_secs(8);
    while std::time::Instant::now() < deadline {
        if done() {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    done()
}
#[test]
fn witness_left_by_a_crash_after_completion_is_released_on_restore() {
    use std::os::unix::fs::MetadataExt;
    for action in ["automation", "organize"] {
        let (temp, inner) = completed_after_crash(action);
        let root = temp.path();
        let core = test_core(root);
        let manager = &core.transfers;
        assert!(
            wait_for(|| stage_leftovers(&inner).is_empty()),
            "{action}: testigo sin liberar"
        );
        // The organize rule moves two files: the crash left the second pending.
        let job = wait(
            manager,
            if action == "organize" {
                "saved"
            } else {
                "completed"
            },
        );
        assert!(job["error"].is_null(), "{action}: {job}");
        let output = published(&inner);
        let expected: &[u8] = if action == "organize" {
            b"a.txt"
        } else {
            b"the selected original"
        };
        assert_eq!(fs::read(&output).unwrap(), expected);
        assert_eq!(fs::metadata(&output).unwrap().nlink(), 1);
        // The release is recorded durably in the journal entry.
        let journal = root.join("config/transfers/transfer-1.json");
        assert!(
            wait_for(|| fs::read(&journal)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
                .is_some_and(|record| {
                    let items = record["ledger"]["items"].as_object().unwrap();
                    let completed: Vec<_> = items
                        .values()
                        .filter(|item| item["phase"] == "completed")
                        .collect();
                    !completed.is_empty()
                        && completed
                            .iter()
                            .all(|item| item["witness_released"] == true)
                })),
            "{action}: limpieza sin registrar"
        );
        if action == "organize" {
            retry(manager).unwrap();
            wait(manager, "completed");
            assert!(stage_leftovers(&inner).is_empty());
            assert_eq!(fs::read(inner.join("z.txt")).unwrap(), b"z.txt");
        }
    }
}
#[test]
fn interrupted_witness_release_is_retried_idempotently() {
    for point in ["WitnessUnlinked", "WitnessReleased"] {
        let (temp, inner) = completed_after_crash("automation");
        let root = temp.path();
        crash(root, &root.join("out"), "reopen", point);
        let core = test_core(root);
        let manager = &core.transfers;
        assert!(
            wait_for(|| stage_leftovers(&inner).is_empty()),
            "{point}: testigo sin liberar"
        );
        let job = wait(manager, "completed");
        assert!(job["error"].is_null(), "{point}: {job}");
        assert_eq!(
            fs::read(published(&inner)).unwrap(),
            b"the selected original"
        );
    }
}
#[test]
fn foreign_or_replaced_entries_are_never_removed_by_the_release() {
    use std::os::unix::fs::MetadataExt;
    // A foreign file inside the stage: our link goes, the folder and file stay.
    let (temp, inner) = completed_after_crash("automation");
    let root = temp.path();
    let stage = stage_leftovers(&inner).remove(0);
    fs::write(stage.join("ajeno.txt"), b"de otra persona").unwrap();
    let core = test_core(root);
    let manager = &core.transfers;
    wait(manager, "completed");
    assert!(wait_for(|| list_error(manager).is_some()));
    assert!(list_error(manager)
        .unwrap()
        .contains("Revisa la carpeta de recuperación"));
    assert_eq!(
        fs::read(stage.join("ajeno.txt")).unwrap(),
        b"de otra persona"
    );
    assert_eq!(
        fs::read(published(&inner)).unwrap(),
        b"the selected original"
    );
    drop(core);

    // The published name now holds another file: the witness is the only link to
    // the published content, so it must stay.
    let (temp, inner) = completed_after_crash("automation");
    let root = temp.path();
    let stage = stage_leftovers(&inner).remove(0);
    let output = published(&inner);
    fs::write(root.join("sustituto"), b"otro contenido").unwrap();
    fs::rename(root.join("sustituto"), &output).unwrap();
    let core = test_core(root);
    let manager = &core.transfers;
    wait(manager, "completed");
    assert!(wait_for(|| list_error(manager).is_some()));
    assert!(list_error(manager)
        .unwrap()
        .contains("ya no es el archivo publicado"));
    let witness = stage.join(".tanatl-witness");
    assert_eq!(fs::read(&witness).unwrap(), b"the selected original");
    assert_eq!(fs::metadata(&witness).unwrap().nlink(), 1);
}
fn list_error(manager: &TransferManager) -> Option<String> {
    super::tests::list(manager)
        .into_iter()
        .find(|job| job["id"] == "transfer-1")
        .and_then(|job| job["error"].as_str().map(str::to_owned))
}
