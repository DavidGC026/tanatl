//! Only the parent can publish. Isolate potentially blocking libarchive calls
//! in the installed executable before initializing the desktop or user state.
use super::*;
use std::{
    os::fd::AsFd,
    process::{Command, Stdio},
};
const FLAG: &str = "--tanatl-internal-extract";

pub fn archive_worker() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(OsStr::new(FLAG)) {
        ISOLATE.store(true, Ordering::Release);
        return;
    }
    let result = (|| -> io::Result<_> {
        let bad = || io::Error::other("Extracción interna no válida");
        let mut limit = |max: u64| {
            args.next()
                .and_then(|a| a.to_str()?.parse::<u64>().ok())
                .filter(|n| *n <= max)
                .ok_or_else(bad)
        };
        let cancel = AtomicBool::new(false);
        let mut budget = Budget::new(&cancel);
        budget.entries = limit(50000)? as usize;
        budget.nodes = limit(50000)? as usize;
        budget.bytes = limit(8 << 30)?;
        let cwd = std::env::current_dir()?;
        if cwd.file_name() != Some(OsStr::new("contenido"))
            || !cwd
                .parent()
                .and_then(|p| p.file_name())
                .is_some_and(|s| s.as_bytes().starts_with(b".tanatl-extraer-"))
            || std::fs::read_dir(".")?.next().is_some()
        {
            return Err(bad());
        }
        // Keep decompressor dictionaries and internal metadata bounded too.
        use rustix::process::{getrlimit, setrlimit, Resource};
        let mut address = getrlimit(Resource::As);
        address.current = Some(address.current.unwrap_or(u64::MAX).min(1536 << 20));
        setrlimit(Resource::As, address)?;
        let source = File::from(io::stdin().as_fd().try_clone_to_owned()?);
        let root = File::open(".")?;
        let error = stream(source, &root, &mut budget)
            .err()
            .map(|e| e.to_string());
        Ok((budget.entries, budget.nodes, budget.bytes, error))
    })();
    match result {
        Ok(response) => println!("{}", serde_json::to_string(&response).unwrap()),
        Err(_) => std::process::exit(1),
    }
    std::process::exit(0)
}

pub(super) fn launch(source: File, root: &File, budget: &mut Budget) -> io::Result<()> {
    let mut cmd = Command::new("/proc/self/exe");
    cmd.arg(FLAG)
        .arg(budget.entries.to_string())
        .arg(budget.nodes.to_string())
        .arg(budget.bytes.to_string())
        .current_dir(format!("/proc/self/fd/{}", root.as_raw_fd()));
    let remaining = budget.deadline.saturating_duration_since(Instant::now());
    // Without a valid accounting response there is no budget for further files.
    let limits = (budget.entries, budget.nodes, budget.bytes);
    budget.entries = 0;
    budget.nodes = 0;
    budget.bytes = 0;
    let output = crate::local_command::run_with_input(
        &mut cmd,
        remaining,
        4096,
        budget.cancel,
        Stdio::from(source),
    )
    .map_err(io::Error::other)?;
    budget.check()?;
    if !output.status.success() {
        return Err(io::Error::other("Se interrumpió el proceso de extracción"));
    }
    let (entries, nodes, bytes, error): (usize, usize, u64, Option<String>) =
        serde_json::from_slice(&output.stdout)?;
    if entries > limits.0 || nodes > limits.1 || bytes > limits.2 {
        return Err(io::Error::other("Límites de extracción inválidos"));
    }
    budget.entries = entries;
    budget.nodes = nodes;
    budget.bytes = bytes;
    if let Some(e) = error {
        return Err(io::Error::other(e));
    }
    Ok(())
}
