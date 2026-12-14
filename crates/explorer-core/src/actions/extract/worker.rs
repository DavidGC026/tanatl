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
        budget.mask = limit(0o777)? as u32;
        let cwd = std::env::current_dir()?;
        if cwd != Path::new("/out")
            || Path::new("/proc").exists()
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

const BWRAP: &str = "/usr/bin/bwrap";
const MISSING: &str = "Falta bubblewrap en /usr/bin/bwrap. Instálalo para extraer con aislamiento.";
const FLAGS: &str = "Esta instalación de bubblewrap necesita --bind-fd, --ro-bind-fd y --disable-userns. Instala un paquete con esas capacidades.";
const NAMESPACES: &str = "El sistema bloquea los espacios de nombres de bubblewrap. Consulta la política de aislamiento de la distribución.";
const FAILED: &str = "Error interno de extracción aislada. No se publicó el contenido.";

fn diagnose(help: Option<&[u8]>, stderr: &[u8]) -> &'static str {
    if let Some(help) = help {
        let options = String::from_utf8_lossy(help);
        if ["--bind-fd", "--ro-bind-fd", "--disable-userns"]
            .iter()
            .any(|flag| !options.split_ascii_whitespace().any(|word| word == *flag))
        {
            return FLAGS;
        }
    }
    let message = String::from_utf8_lossy(stderr).to_ascii_lowercase();
    if [
        "namespace",
        "unshare",
        "uid_map",
        "gid_map",
        "newuidmap",
        "newgidmap",
    ]
    .iter()
    .any(|hint| message.contains(hint))
    {
        return NAMESPACES;
    }
    FAILED
}

fn sandbox(root: &File) -> io::Result<Command> {
    use rustix::io::{fcntl_setfd, FdFlags};
    use std::os::unix::process::CommandExt;
    // Hand over pinned descriptors. Reopening a staging path by name would
    // allow a concurrent rename to redirect the only writable mount.
    let output = root.try_clone()?;
    let exe = File::open("/proc/self/exe")?;
    let mut cmd = Command::new(BWRAP);
    cmd.env_clear().current_dir("/").args([
        "--unshare-all",
        "--unshare-user",
        "--disable-userns",
        "--die-with-parent",
        "--cap-drop",
        "ALL",
        "--setenv",
        "LC_ALL",
        "C.UTF-8",
    ]);
    for path in [
        "/usr/lib",
        "/usr/lib64",
        "/lib",
        "/lib64",
        "/etc/ld.so.cache",
    ] {
        if Path::new(path).exists() {
            cmd.args(["--ro-bind", path, path]);
        }
    }
    cmd.arg("--ro-bind-fd")
        .arg(exe.as_raw_fd().to_string())
        .arg("/worker")
        .arg("--bind-fd")
        .arg(output.as_raw_fd().to_string())
        .arg("/out")
        .args(["--chdir", "/out", "--remount-ro", "/", "--", "/worker"]);
    // SAFETY: fcntl is async-signal-safe. Only the child clears CLOEXEC and
    // the closure owns both descriptors until after spawn.
    unsafe {
        cmd.pre_exec(move || {
            fcntl_setfd(&output, FdFlags::empty())?;
            fcntl_setfd(&exe, FdFlags::empty())?;
            Ok(())
        });
    }
    Ok(cmd)
}

pub(super) fn launch(source: File, root: &File, budget: &mut Budget) -> io::Result<()> {
    if matches!(std::fs::metadata(BWRAP), Err(e) if e.kind() == io::ErrorKind::NotFound) {
        return Err(io::Error::other(MISSING));
    }
    let mut cmd = sandbox(root)?;
    cmd.arg(FLAG)
        .arg(budget.entries.to_string())
        .arg(budget.nodes.to_string())
        .arg(budget.bytes.to_string())
        .arg(budget.mask.to_string());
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
    .map_err(|e| io::Error::other(format!("{FAILED} {e}")))?;
    budget.check()?;
    if !output.status.success() {
        // The extraction itself exercises both descriptor mounts. Only inspect
        // the installed options on failure, including on backported packages.
        let help = crate::local_command::run(
            Command::new(BWRAP).env_clear().arg("--help"),
            budget
                .deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_secs(2)),
            65536,
            budget.cancel,
        )
        .ok()
        .filter(|r| r.status.success());
        budget.check()?;
        return Err(io::Error::other(diagnose(
            help.as_ref().map(|r| r.stdout.as_slice()),
            &output.stderr,
        )));
    }
    let (entries, nodes, bytes, error): (usize, usize, u64, Option<String>) =
        serde_json::from_slice(&output.stdout).map_err(|_| io::Error::other(FAILED))?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        net::{TcpListener, TcpStream},
    };
    #[test]
    fn diagnose_capabilities_instead_of_version() {
        let backport = Some(b"0.9.0 --bind-fd FD --ro-bind-fd FD --disable-userns".as_slice());
        assert_eq!(
            diagnose(
                backport,
                b"bwrap: Creating new namespace failed: Operation not permitted"
            ),
            NAMESPACES
        );
        assert_eq!(diagnose(Some(b"--ro-bind-fd --disable-userns"), b""), FLAGS);
        assert_eq!(diagnose(Some(b"--bind-fd --disable-userns"), b""), FLAGS);
        assert_eq!(diagnose(backport, b"worker exited"), FAILED);
    }

    #[test]
    #[ignore = "requiere bubblewrap y espacios de nombres de Linux"]
    fn sandbox_denies_home_writes_and_host_network() {
        if std::env::current_exe().is_err() && std::env::current_dir().unwrap() == Path::new("/out")
        {
            assert!(std::env::var_os("HOME").is_none());
            for p in ["/home", "/root", "/proc", "/etc/passwd", "/tmp", "/run"] {
                assert!(!Path::new(p).exists(), "{p}");
            }
            assert!(fs::write("/escape", b"no").is_err());
            assert!(fs::write("/usr/lib/not-allowed", b"no").is_err());
            let mut input = String::new();
            io::stdin().read_line(&mut input).unwrap();
            let (addr, secret) = input.split_once(' ').unwrap();
            assert!(fs::read(secret).is_err());
            assert!(TcpStream::connect(addr).is_err());
            fs::write("ok", b"inside").unwrap();
            return;
        }
        let home = tempfile::tempdir_in(std::env::var_os("HOME").unwrap()).unwrap();
        let secret = home.path().join("private");
        fs::write(&secret, b"private").unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        TcpStream::connect(addr).unwrap();
        let input = home.path().join("input");
        fs::write(&input, format!("{addr} {}", secret.display())).unwrap();
        let out = tempfile::tempdir().unwrap();
        let mut cmd = sandbox(&File::open(out.path()).unwrap()).unwrap();
        let result = cmd
            .args([
                "--ignored",
                "--nocapture",
                "sandbox_denies_home_writes_and_host_network",
            ])
            .stdin(File::open(input).unwrap())
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        assert_eq!(fs::read(out.path().join("ok")).unwrap(), b"inside");
    }
}
