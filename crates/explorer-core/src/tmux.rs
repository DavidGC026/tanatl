//! Terminal sessions that outlive the window. They use the same names as Tanatl for
//! Android and iPhone, so a phone opens the session that was left on this computer.
use std::{
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

const BASE: &str = "tanatl";

/// A session that keeps running, with or without a window that shows it.
pub struct Live {
    pub name: String,
    pub directory: PathBuf,
    shell: u32,
}
impl Live {
    /// The program in front of the shell, if there is one.
    pub fn running(&self) -> Option<String> {
        let stat = fs::read_to_string(format!("/proc/{}/stat", self.shell)).ok()?;
        // The name of the process can contain spaces and parentheses: state, parent,
        // group, session, terminal and foreground group follow the last one.
        let mut fields = stat.rsplit_once(')')?.1.split_whitespace().skip(2);
        let own: i32 = fields.next()?.parse().ok()?;
        let front: i32 = fields.nth(2)?.parse().ok()?;
        if front <= 0 || front == own {
            return None;
        }
        let name = fs::read_to_string(format!("/proc/{front}/comm")).unwrap_or_default();
        Some(match name.trim() {
            "" => "un programa".into(),
            name => name.into(),
        })
    }
}

/// `tanatl`, `tanatl-2`, `tanatl-3`…
fn number(name: &str) -> Option<u32> {
    if name == BASE {
        return Some(1);
    }
    let digits = name.strip_prefix(BASE)?.strip_prefix('-')?;
    digits
        .parse()
        .ok()
        .filter(|n: &u32| *n > 1 && n.to_string() == digits)
}

fn name(number: u32) -> String {
    if number == 1 {
        BASE.into()
    } else {
        format!("{BASE}-{number}")
    }
}

pub fn is_name(name: &str) -> bool {
    number(name).is_some()
}

pub fn free_name(live: &[Live]) -> String {
    (1..)
        .map(name)
        .find(|name| live.iter().all(|session| session.name != *name))
        .unwrap_or_else(|| BASE.into())
}

/// Tanatl may have been started from a terminal that is itself inside tmux.
fn tmux() -> Command {
    let mut command = Command::new("tmux");
    command
        .env_remove("TMUX")
        .env_remove("TMUX_PANE")
        .arg("-u")
        .stdin(Stdio::null());
    command
}

/// The sessions of Tanatl in order, or `None` when this computer has no tmux.
pub fn sessions() -> Option<Vec<Live>> {
    // Without a server it fails, which means that nothing is running.
    let output = tmux()
        .args([
            "list-sessions",
            "-F",
            "#{session_name}|#{pane_pid}|#{pane_current_path}",
        ])
        .output()
        .ok()?;
    Some(parse(&output))
}

fn parse(output: &Output) -> Vec<Live> {
    let mut live: Vec<_> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let mut fields = line.splitn(3, '|');
            let name = fields.next().filter(|name| is_name(name))?;
            Some(Live {
                name: name.into(),
                shell: fields.next()?.parse().ok()?,
                directory: fields.next()?.into(),
            })
        })
        .collect();
    live.sort_by_key(|session| number(&session.name));
    live
}

/// Starts a session without a window. The first one also starts the tmux server, which
/// gets a scope of its own: the desktop may end everything that Tanatl started when
/// Tanatl closes.
pub fn create(name: &str, directory: &Path, first: bool) -> Result<(), String> {
    let mut session = tmux();
    session
        .args(["new-session", "-d", "-s", name, "-c"])
        .arg(directory);
    if first {
        let mut scope = Command::new("systemd-run");
        scope
            .args(["--user", "--scope", "--quiet", "--collect", "--"])
            .arg(session.get_program())
            .args(session.get_args())
            .env_remove("TMUX")
            .env_remove("TMUX_PANE")
            .stdin(Stdio::null());
        if scope.output().is_ok_and(|output| output.status.success()) {
            return Ok(());
        }
    }
    let output = session.output().map_err(|error| error.to_string())?;
    // Another device can open the same session at the same time.
    if output.status.success() || exists(name) {
        return Ok(());
    }
    Err(format!(
        "No se pudo iniciar la terminal: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}

fn exists(name: &str) -> bool {
    tmux()
        .args(["has-session", "-t", &format!("={name}")])
        .output()
        .is_ok_and(|output| output.status.success())
}

/// Ends a session and the programs in it.
pub fn end(name: &str) -> Result<(), String> {
    if !is_name(name) {
        return Err("Esta terminal no es de Tanatl.".into());
    }
    let output = tmux()
        .args(["kill-session", "-t", &format!("={name}")])
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() || !exists(name) {
        Ok(())
    } else {
        Err("No se pudo terminar la sesión.".into())
    }
}

/// Shows a session in a terminal emulator. The options only change this session, except
/// the copy command, which tmux keeps for all of them and is left alone if the user has
/// one.
pub fn attach(name: &str) -> Vec<OsString> {
    let mut argv: Vec<OsString> = [
        "/usr/bin/env",
        "-u",
        "TMUX",
        "-u",
        "TMUX_PANE",
        "tmux",
        "-u",
        "-T",
        "256,RGB",
        "new-session",
        "-A",
        "-s",
        name,
        ";",
        "set",
        "mouse",
        "on",
        ";",
        "set",
        "status",
        "off",
    ]
    .map(OsString::from)
    .into();
    if let Some(copy) = copy_command() {
        argv.extend(
            [
                ";",
                "if",
                "-F",
                "#{||:#{==:#{copy-command},},#{m:*TANATL_COPY=1*,#{copy-command}}}",
                &format!("set -s copy-command \"{copy}\""),
            ]
            .map(OsString::from),
        );
    }
    argv
}

/// What the mouse selects goes to the clipboard of the desktop. The session can come from
/// a phone, whose environment knows nothing about this desktop.
fn copy_command() -> Option<String> {
    let safe = |name: &str| {
        std::env::var(name).ok().filter(|value| {
            !value.is_empty()
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/._:-".contains(&b))
        })
    };
    if let Some(display) = safe("WAYLAND_DISPLAY").filter(|_| installed("wl-copy")) {
        let runtime = safe("XDG_RUNTIME_DIR")?;
        return Some(format!(
            "env TANATL_COPY=1 XDG_RUNTIME_DIR={runtime} WAYLAND_DISPLAY={display} wl-copy"
        ));
    }
    let display = safe("DISPLAY").filter(|_| installed("xclip"))?;
    Some(format!(
        "env TANATL_COPY=1 DISPLAY={display} xclip -selection clipboard -in"
    ))
}

pub(crate) fn installed(program: impl AsRef<OsStr>) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|folder| folder.join(program.as_ref()).is_file())
    })
}

/// Runs on a server after `ssh -t`: returns to the session that a phone also uses, or
/// opens the usual shell. `exec::run` explains why it has no quotes or backslashes that
/// the account's own shell could reinterpret.
pub(crate) const REMOTE: &str = r##"p=$PATH; PATH="$PATH:/usr/local/bin:/opt/homebrew/bin:/home/linuxbrew/.linuxbrew/bin:/opt/local/bin:$HOME/.local/bin"; t=$(command -v tmux); PATH=$p; if [ -n "$t" ]; then exec "$t" -u new-session -A -s tanatl ";" set mouse on; fi; echo "Este servidor no tiene tmux: si se corta la conexión, se detiene lo que esté corriendo."; echo; exec "${SHELL:-/bin/sh}" -l"##;

#[cfg(test)]
mod tests;
