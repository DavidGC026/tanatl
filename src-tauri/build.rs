use std::process::Command;

/// Commit embedded in diagnostics. Packagers building outside Git set
/// `TANATL_COMMIT`; a checkout reports `<hash>` or `<hash>-modificado`.
fn commit() -> String {
    if let Ok(commit) = std::env::var("TANATL_COMMIT") {
        let commit = commit.trim();
        if !commit.is_empty()
            && commit.len() <= 64
            && commit
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '+'))
        {
            return commit.to_owned();
        }
    }
    let git = |args: &[&str]| {
        Command::new("git")
            .args(["-c", "core.fsmonitor=false"])
            .args(args)
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
    };
    let Some(hash) = git(&["rev-parse", "--short=12", "HEAD"]).filter(|h| !h.is_empty()) else {
        return "desconocido".into();
    };
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"])
        .is_some_and(|changes| !changes.is_empty());
    if dirty {
        format!("{hash}-modificado")
    } else {
        hash
    }
}

fn main() {
    println!("cargo:rerun-if-env-changed=TANATL_COMMIT");
    for path in ["../.git/HEAD", "../.git/index", "../.git/refs/heads"] {
        if std::path::Path::new(path).exists() {
            println!("cargo:rerun-if-changed={path}");
        }
    }
    println!("cargo:rustc-env=TANATL_COMMIT={}", commit());
    tauri_build::build()
}
