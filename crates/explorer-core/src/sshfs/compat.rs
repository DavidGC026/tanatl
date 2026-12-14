//! A version is an admission hint only. The actual publication still has to
//! succeed with RENAME_NOREPLACE, including on servers with unusual semantics.
use super::*;
const NOTICE: &str = "SSHFS en modo de solo lectura. Para publicar sin sobrescribir necesitas SSHFS 3.7.7 o posterior y un servidor compatible. Tras actualizar, desconecta y vuelve a conectar.";

fn supports_noreplace(output: &[u8]) -> bool {
    let Some(v) = std::str::from_utf8(output).ok().and_then(|s| {
        s.lines()
            .find_map(|l| l.trim().strip_prefix("SSHFS version "))
    }) else {
        return false;
    };
    let mut numbers = v.split('.');
    let mut next = || numbers.next().and_then(|s| s.parse::<u32>().ok());
    match (next(), next(), next()) {
        (Some(a), Some(b), Some(c)) => (a, b, c) >= (3, 7, 7),
        _ => false,
    }
}

pub(super) fn client_writable() -> bool {
    Running::spawn(Command::new("sshfs").arg("--version"), None)
        .and_then(|p| p.finish(Duration::from_secs(2)))
        .is_ok_and(|b| supports_noreplace(&b))
}

pub(super) fn mode(path: &Path, source: &str) -> Option<bool> {
    fs::read_to_string("/proc/self/mountinfo")
        .ok()?
        .lines()
        .find_map(|l| {
            let (left, right) = l.split_once(" - ")?;
            let mut r = right.split_ascii_whitespace();
            let mut f = left.split_ascii_whitespace();
            if r.next()? != "fuse.sshfs"
                || r.next()? != source
                || Path::new(&unescape_mount(f.nth(4)?)) != path
            {
                return None;
            }
            Some(f.next()?.split(',').any(|o| o == "ro"))
        })
}

pub(super) fn describe(mut result: Value, path: &Path, source: &str) -> Value {
    if mode(path, source) == Some(true) {
        result["readOnly"] = json!(true);
        result["mountWarning"] = json!(NOTICE);
    }
    result
}

pub(crate) fn publication_error(path: &Path, error: std::io::Error) -> std::io::Error {
    if matches!(error.raw_os_error(), Some(22 | 95 | 30 | 38)) {
        // Resolve /proc/self/fd anchors only on the error path.
        let dir = path.canonicalize().unwrap_or_else(|_| path.to_owned());
        if mount_entries()
            .iter()
            .any(|(root, _)| dir.starts_with(root))
        {
            return std::io::Error::new(error.kind(),format!("El montaje SSHFS no permite esta publicación segura. Revisa los permisos, SSHFS 3.7.7 o posterior y la compatibilidad del servidor SFTP con la operación solicitada. {error}"));
        }
    }
    error
}

#[test]
fn only_clients_with_the_required_rename_flag_are_writable() {
    for v in [
        "SSHFS version 3.7.3",
        "SSHFS version 3.7.6",
        "FUSE library version 3.17.2",
        "SSHFS version 3.7.7-rc1",
        "",
    ] {
        assert!(!supports_noreplace(v.as_bytes()));
    }
    for v in [
        "SSHFS version 3.7.7",
        "SSHFS version 3.7.10",
        "other\nSSHFS version 4.0.0\n",
    ] {
        assert!(supports_noreplace(v.as_bytes()));
    }
}
