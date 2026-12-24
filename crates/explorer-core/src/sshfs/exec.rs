//! Short commands and terminals on a saved SSH server. They use the host key the
//! user confirmed for SSHFS and the same credentials: passwords only travel through
//! a private terminal, never in arguments or the environment.
use super::{
    failure, host_options, key_options, process, process::Running, storage_directory, trust,
    Location, Request,
};
use crate::ExplorerCore;
use rustix::{fs::OFlags, pty, termios};
use serde_json::Value;
use std::{
    fs::{File, OpenOptions},
    io::{ErrorKind, Read, Write},
    os::unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

/// Everything before this mark is noise from the account's shell startup files.
pub(crate) const MARK: &str = "@@tanatl:";

/// Runs a POSIX script and returns what it printed after the first mark. The script
/// is a constant of Tanatl plus names already validated by the caller; it cannot
/// contain quotes or backslashes that the account's own shell would reinterpret.
pub(crate) fn run(
    core: &ExplorerCore,
    server: &Value,
    script: &str,
    timeout: Duration,
) -> Result<String, Value> {
    if script.contains(['\'', '\\']) {
        return Err(failure("badinput"));
    }
    let loc = Location::parse(server, true)?;
    let _request = Request::acquire()?;
    let directory = storage_directory(core)?;
    let key = trust::check(&directory, &loc)?;
    let mut ssh = client(&directory, &loc, &key);
    ssh.args(["-T", "-n", "-o", "LogLevel=ERROR"]);
    let mut prompt = None;
    let mut running = if loc.password.is_empty() {
        key_options(core, &loc, &mut ssh)?;
        ssh.args([
            "-o",
            "BatchMode=yes",
            "-o",
            "PreferredAuthentications=publickey",
        ]);
        destination(&mut ssh, &loc, script);
        Running::spawn(&mut ssh, None)
    } else {
        ssh.args([
            "-o",
            "NumberOfPasswordPrompts=1",
            "-o",
            "PubkeyAuthentication=no",
            "-o",
            "PreferredAuthentications=password",
        ]);
        destination(&mut ssh, &loc, script);
        // ssh reads passwords from its controlling terminal, so it gets one of its own.
        let (control, terminal) = private_terminal().ok_or_else(|| failure("config"))?;
        prompt = Some((control, Vec::new(), false));
        let mut session = Command::new("setsid");
        session
            .arg("--ctty")
            .arg(ssh.get_program())
            .args(ssh.get_args());
        Running::spawn_on_terminal(&mut session, terminal)
    }
    .map_err(|code| failure(&code))?;
    let deadline = Instant::now() + timeout;
    let status = loop {
        if let Some((control, seen, answered)) = &mut prompt {
            if !answer(control, seen, answered, &loc.password) {
                running.stop();
                return Err(failure("auth"));
            }
        }
        if running.overflowed() {
            running.stop();
            return Err(failure("limit"));
        }
        match running.poll() {
            Ok(Some(status)) => break status,
            Err(_) => return Err(failure("offline")),
            _ if Instant::now() >= deadline => {
                running.stop();
                return Err(failure("timeout"));
            }
            _ => thread::sleep(Duration::from_millis(20)),
        }
    };
    let drain = Instant::now() + Duration::from_millis(300);
    while !running.drained() && Instant::now() < drain {
        thread::sleep(Duration::from_millis(2));
    }
    let output = running.bytes();
    let text = String::from_utf8_lossy(&output);
    if let Some(start) = text.find(MARK) {
        return Ok(text[start..].to_owned());
    }
    // 255 is ssh's own failure; anything else came from an account without a shell.
    Err(failure(&if status.code() == Some(255) {
        process::classify(&output)
    } else {
        "noshell".into()
    }))
}

/// Arguments of an interactive session for the integrated terminal, where the user
/// answers any password or passphrase prompt. A persistent one opens in tmux.
pub(crate) fn terminal(
    core: &ExplorerCore,
    server: &Value,
    persistent: bool,
) -> Result<Vec<String>, Value> {
    let loc = Location::parse(server, true)?;
    let _request = Request::acquire()?;
    let directory = storage_directory(core)?;
    let key = trust::check(&directory, &loc)?;
    let mut ssh = client(&directory, &loc, &key);
    if !loc.identity.is_empty() {
        key_options(core, &loc, &mut ssh)?;
    }
    ssh.arg("-t");
    if persistent {
        destination(&mut ssh, &loc, crate::tmux::REMOTE);
    } else {
        ssh.args(["-l", &loc.user, "--", &loc.host]);
    }
    std::iter::once(ssh.get_program())
        .chain(ssh.get_args())
        .map(|arg| arg.to_str().map(str::to_owned))
        .collect::<Option<_>>()
        .ok_or_else(|| failure("config"))
}

fn client(directory: &Path, loc: &Location, key: &trust::HostKey) -> Command {
    let mut ssh = Command::new("ssh");
    ssh.args(["-F", "/dev/null", "-a", "-x", "-p", &loc.port.to_string()]);
    for option in host_options(directory, key) {
        ssh.arg("-o").arg(option);
    }
    ssh
}

fn destination(ssh: &mut Command, loc: &Location, script: &str) {
    ssh.args(["-l", &loc.user, "--", &loc.host])
        .arg(format!("exec sh -c '{script}'"));
}

fn private_terminal() -> Option<(File, File)> {
    let control = pty::openpt(pty::OpenptFlags::RDWR | pty::OpenptFlags::NOCTTY).ok()?;
    pty::grantpt(&control).ok()?;
    pty::unlockpt(&control).ok()?;
    let name = pty::ptsname(&control, Vec::new()).ok()?;
    let terminal = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(OFlags::NOCTTY.bits() as i32)
        .open(std::ffi::OsStr::from_bytes(name.as_bytes()))
        .ok()?;
    // ssh turns echo off while it reads; never echo the answer before that either.
    let mut mode = termios::tcgetattr(&terminal).ok()?;
    mode.local_modes.remove(termios::LocalModes::ECHO);
    termios::tcsetattr(&terminal, termios::OptionalActions::Now, &mode).ok()?;
    let flags = rustix::fs::fcntl_getfl(&control).ok()?;
    rustix::fs::fcntl_setfl(&control, flags | OFlags::NONBLOCK).ok()?;
    Some((File::from(control), terminal))
}

/// ssh discards what was typed before its prompt, so the password waits for it.
fn answer(control: &mut File, seen: &mut Vec<u8>, answered: &mut bool, password: &str) -> bool {
    let mut buffer = [0; 512];
    loop {
        match control.read(&mut buffer) {
            Ok(0) => return true,
            Ok(count) if !*answered && seen.len() < 4096 => {
                seen.extend_from_slice(&buffer[..count])
            }
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            // Nothing pending, or ssh already closed the terminal.
            Err(_) => break,
        }
    }
    if !*answered && String::from_utf8_lossy(seen).contains("assword:") {
        *answered = true;
        return control
            .write_all(password.as_bytes())
            .and_then(|()| control.write_all(b"\n"))
            .is_ok();
    }
    true
}

/// Bytes (total, used, available) of a mounted remote folder. A separate process
/// queries it: `statvfs` on a dead server would block this one.
pub(crate) fn space(path: &Path) -> Option<(u64, u64, u64)> {
    let output = Running::spawn(
        Command::new("stat")
            .args(["-f", "--format=%S %b %f %a", "--"])
            .arg(path),
        None,
    )
    .and_then(|process| process.finish(Duration::from_secs(5)))
    .ok()?;
    let fields: Vec<u64> = std::str::from_utf8(&output)
        .ok()?
        .split_whitespace()
        .map(|field| field.parse().ok())
        .collect::<Option<_>>()?;
    let [size, blocks, free, available] = fields[..] else {
        return None;
    };
    Some((
        blocks.checked_mul(size)?,
        blocks.saturating_sub(free).checked_mul(size)?,
        available.checked_mul(size)?,
    ))
}
