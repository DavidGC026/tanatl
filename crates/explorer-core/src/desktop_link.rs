//! The desktop of this computer for the linked phones. wayvnc listens on a private
//! socket instead of a port, so only this user reaches it, and from outside only
//! through SSH with `tanatl --desktop-link`.
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::Duration,
};

const SERVICE: &str = "tanatl-escritorio.service";
/// Everything before this mark is noise from the account's shell startup files.
const MARK: &str = "@@tanatl:vnc";
/// Desktops with the wlroots protocols that wayvnc needs.
const SUPPORTED: &[&str] = &["hyprland", "sway", "river", "wayfire", "labwc", "niri"];

fn systemctl(args: &[&str]) -> bool {
    Command::new("systemctl")
        .args(["--user", "--quiet"])
        .args(args)
        .arg(SERVICE)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

pub(crate) fn status() -> Value {
    let supported = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|names| {
        names
            .split(':')
            .any(|name| SUPPORTED.contains(&name.to_ascii_lowercase().as_str()))
    });
    let installed = supported && crate::tmux::installed("wayvnc");
    json!({
        "supported": supported,
        "installed": installed,
        "on": installed && systemctl(&["is-enabled"]),
        "running": installed && systemctl(&["is-active"]),
    })
}

/// Starts it now and with each session, or stops both.
pub(crate) fn share(on: bool) -> Result<Value, String> {
    let done = if on {
        systemctl(&["enable", "--now"])
    } else {
        systemctl(&["disable", "--now"])
    };
    let status = status();
    if !done || status["running"] != json!(on) {
        return Err(if on {
            "No se pudo compartir el escritorio. Revisa «systemctl --user status tanatl-escritorio»."
        } else {
            "No se pudo dejar de compartir el escritorio."
        }
        .into());
    }
    Ok(json!({"ok":1,"desktop":status}))
}

fn socket() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| format!("/run/user/{}", rustix::process::getuid().as_raw()).into())
        .join("tanatl-escritorio/vnc.sock")
}

/// `tanatl --desktop-link`: joins the SSH channel of the phone with the desktop.
pub fn relay() -> Result<(), String> {
    let mut stream =
        UnixStream::connect(socket()).map_err(|_| "El escritorio no se está compartiendo.")?;
    println!("{MARK}");
    join(&mut stream)
}

/// Copies both ways between the standard streams and a socket until one side ends.
pub(crate) fn join(stream: &mut UnixStream) -> Result<(), String> {
    let mut sending = stream.try_clone().map_err(|error| error.to_string())?;
    thread::spawn(move || {
        let _ = copy(&mut std::io::stdin().lock(), &mut sending);
        // The other end may still have something to say after the last byte from here.
        let _ = sending.shutdown(Shutdown::Write);
        thread::sleep(Duration::from_secs(3));
        let _ = sending.shutdown(Shutdown::Both);
    });
    copy(stream, &mut std::io::stdout().lock()).map_err(|error| error.to_string())
}

/// `io::copy` may wait to fill its buffer. Here each key press must arrive at once.
fn copy(from: &mut impl Read, to: &mut impl Write) -> std::io::Result<()> {
    let mut buffer = vec![0; 64 * 1024];
    loop {
        match from.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(count) => {
                to.write_all(&buffer[..count])?;
                to.flush()?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => (),
            Err(error) => return Err(error),
        }
    }
}
