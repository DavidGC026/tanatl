use super::*;
use std::time::{Duration, Instant};

#[test]
fn names_match_the_phone() {
    assert_eq!(number("tanatl"), Some(1));
    assert_eq!(number("tanatl-2"), Some(2));
    for other in [
        "",
        "tanatl-",
        "tanatl-0",
        "tanatl-1",
        "tanatl-02",
        "tanatl-x",
        "tanatl2",
        "otra",
    ] {
        assert!(!is_name(other), "{other}");
    }
    let live = |names: &[&str]| -> Vec<Live> {
        names
            .iter()
            .map(|name| Live {
                name: (*name).into(),
                directory: PathBuf::new(),
                shell: 0,
            })
            .collect()
    };
    assert_eq!(free_name(&live(&[])), "tanatl");
    assert_eq!(free_name(&live(&["tanatl", "tanatl-3"])), "tanatl-2");
}

#[test]
fn the_remote_script_survives_any_login_shell() {
    assert!(!REMOTE.contains(['\'', '\\', '\n']));
}

/// The real tmux with a server of its own, never the one of the user.
#[test]
fn a_session_keeps_its_folder_and_its_program() {
    if !crate::test_support::tools("a_session_keeps_its_folder_and_its_program", &["tmux"]) {
        return;
    }
    // A process of its own, because the variable that selects the tmux server is global.
    const TEST: &str = "tmux::tests::a_session_keeps_its_folder_and_its_program";
    if std::env::var_os("TANATL_TMUX_CHILD").is_none() {
        let dir = tempfile::tempdir().unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST, "--nocapture"])
            .env("TANATL_TMUX_CHILD", "1")
            .env("TMUX_TMPDIR", dir.path())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("carpeta | ñ con espacios");
    fs::create_dir(&folder).unwrap();
    assert!(sessions().unwrap().is_empty());
    create("tanatl", &folder, false).unwrap();
    create("tanatl-2", dir.path(), false).unwrap();
    // The same name again is the same session, not an error.
    create("tanatl", dir.path(), false).unwrap();
    assert!(tmux()
        .args(["new-session", "-d", "-s", "personal"])
        .status()
        .unwrap()
        .success());

    let wait = |what: &str, ready: &dyn Fn(&[Live]) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let live = sessions().unwrap();
            if ready(&live) {
                return live;
            }
            assert!(Instant::now() < deadline, "{what}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let live = wait("the shells are idle", &|live| {
        live.iter().all(|session| session.running().is_none())
            && live.first().is_some_and(|first| first.directory == folder)
    });
    let names: Vec<_> = live.iter().map(|session| session.name.as_str()).collect();
    assert_eq!(names, ["tanatl", "tanatl-2"]);
    assert_eq!(free_name(&live), "tanatl-3");

    assert!(tmux()
        .args(["send-keys", "-t", "=tanatl:", "sleep 60", "Enter"])
        .status()
        .unwrap()
        .success());
    wait("the program in front", &|live| {
        live[0].running().as_deref() == Some("sleep") && live[1].running().is_none()
    });

    assert!(end("personal").is_err());
    end("tanatl").unwrap();
    end("tanatl").unwrap();
    let names: Vec<_> = sessions().unwrap().into_iter().map(|s| s.name).collect();
    assert_eq!(names, ["tanatl-2"]);
    assert!(exists("personal"));
    assert!(tmux().arg("kill-server").status().unwrap().success());
}
