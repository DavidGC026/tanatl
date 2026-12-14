//! Read-only libarchive adapter. No extraction callbacks or shell filters.
//! Only Tanatl creates files, relative to an open private staging directory.
use rustix::fs::{mkdirat, openat, Mode, OFlags};
use std::{
    ffi::{c_char, c_int, c_void, CStr, OsStr},
    fs::File,
    io::{self, Write},
    os::{
        fd::AsRawFd,
        unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    },
    path::{Component, Path},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

type Handle = *mut c_void;
// Linux libarchive 3 ABI (archive.h, archive_entry.h). The handle never
// escapes this module. An entry is borrowed only until the next header.
#[link(name = "libarchive.so.13", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn archive_read_new() -> Handle;
    fn archive_read_support_filter_gzip(a: Handle) -> c_int;
    fn archive_read_support_filter_bzip2(a: Handle) -> c_int;
    fn archive_read_support_filter_xz(a: Handle) -> c_int;
    fn archive_read_support_filter_zstd(a: Handle) -> c_int;
    fn archive_read_support_format_all(a: Handle) -> c_int;
    fn archive_read_open_fd(a: Handle, fd: c_int, block: usize) -> c_int;
    fn archive_read_next_header(a: Handle, entry: *mut Handle) -> c_int;
    fn archive_entry_pathname(e: Handle) -> *const c_char;
    fn archive_entry_hardlink(e: Handle) -> *const c_char;
    fn archive_entry_symlink(e: Handle) -> *const c_char;
    fn archive_entry_filetype(e: Handle) -> u32;
    fn archive_entry_perm(e: Handle) -> u32;
    fn archive_entry_size(e: Handle) -> i64;
    fn archive_entry_size_is_set(e: Handle) -> c_int;
    fn archive_read_data(a: Handle, buffer: *mut c_void, size: usize) -> isize;
    fn archive_read_free(a: Handle) -> c_int;
}
struct Reader(Handle);
impl Drop for Reader {
    fn drop(&mut self) {
        // SAFETY: one successful allocation, no other owner.
        unsafe {
            archive_read_free(self.0);
        }
    }
}

pub(super) struct Budget<'a> {
    cancel: &'a AtomicBool,
    deadline: Instant,
    entries: usize,
    mask: u32,
    nodes: usize,
    #[cfg(test)]
    after_write: Option<fn(&mut Budget) -> io::Result<()>>,
    bytes: u64,
}
impl<'a> Budget<'a> {
    pub(super) fn new(cancel: &'a AtomicBool) -> Self {
        Self {
            cancel,
            deadline: Instant::now() + Duration::from_secs(600),
            entries: 50_000,
            // Reading the process mask avoids temporarily changing it in other threads.
            mask: std::fs::read_to_string("/proc/self/status")
                .ok()
                .and_then(|s| {
                    u32::from_str_radix(s.lines().find_map(|l| l.strip_prefix("Umask:"))?.trim(), 8)
                        .ok()
                })
                .unwrap_or(0o077)
                & 0o777,
            nodes: 50_000,
            #[cfg(test)]
            after_write: None,
            bytes: 8 << 30,
        }
    }
    pub(super) fn check(&self) -> io::Result<()> {
        if self.cancel.load(Ordering::Acquire) {
            return Err(io::Error::other("Extracción cancelada"));
        }
        if Instant::now() >= self.deadline {
            return Err(io::Error::other("Tiempo de extracción agotado"));
        }
        Ok(())
    }
    fn mode(&self, perm: u32) -> Mode {
        Mode::from_raw_mode(perm & 0o755 & !self.mask)
    }
    pub(super) fn group_mode(&self, root: &File) -> io::Result<()> {
        rustix::fs::fchmod(root, self.mode(0o755))?;
        root.sync_all()
    }
    fn space(&self, dir: &File, n: u64) -> io::Result<()> {
        let fs = rustix::fs::fstatvfs(dir)?;
        let free = fs.f_bavail.saturating_mul(fs.f_frsize);
        if n > self.bytes || free < n.saturating_add(32 << 20) {
            return Err(io::Error::other(
                "Se supera el límite de extracción o el espacio disponible",
            ));
        }
        Ok(())
    }
}

type Directories = std::collections::BTreeMap<std::path::PathBuf, u32>;

fn output(
    dirs: &mut Directories,
    perm: u32,
    root: &File,
    path: &Path,
    dir: bool,
    budget: &mut Budget,
) -> io::Result<Option<File>> {
    let invalid = || io::Error::other("Ruta no válida en el archivo comprimido");
    if path.as_os_str().is_empty()
        || path.as_os_str().len() > 4096
        || path.components().count() > 64
    {
        return Err(invalid());
    }
    let mut relative = std::path::PathBuf::new();
    let mut parent = root.try_clone()?;
    let mut components = path.components().peekable();
    let flags = OFlags::NOFOLLOW | OFlags::CLOEXEC;
    while let Some(part) = components.next() {
        let name = match part {
            Component::CurDir => continue,
            Component::Normal(n) => n,
            _ => return Err(invalid()),
        };
        budget.check()?;
        let charge = || io::Error::other("Demasiados elementos al extraer");
        if components.peek().is_none() && !dir {
            budget.nodes = budget.nodes.checked_sub(1).ok_or_else(charge)?;
            return Ok(Some(
                openat(
                    &parent,
                    name,
                    flags | OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL,
                    Mode::from_raw_mode(0o600),
                )?
                .into(),
            ));
        }
        relative.push(name);
        if budget.nodes > 0 {
            match mkdirat(&parent, name, Mode::from_raw_mode(0o700)) {
                Ok(()) => {
                    budget.nodes -= 1;
                    dirs.insert(relative.clone(), 0o755);
                }
                Err(rustix::io::Errno::EXIST) => (),
                Err(e) => return Err(e.into()),
            }
        }
        parent = openat(
            &parent,
            name,
            flags | OFlags::DIRECTORY | OFlags::RDONLY,
            Mode::empty(),
        )?
        .into();
    }
    if !dir {
        return Err(invalid());
    }
    if !relative.as_os_str().is_empty() {
        *dirs.get_mut(&relative).ok_or_else(invalid)? = perm;
    }
    Ok(None)
}

pub(super) mod verify;
pub(super) fn unpack(
    path: &Path,
    root: &File,
    budget: &mut Budget,
) -> io::Result<Option<verify::Single>> {
    budget.check()?;
    let source = File::options()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
        .open(path)?;
    let before = (budget.nodes, budget.entries, budget.bytes);
    if !cfg!(test) || ISOLATE.load(Ordering::Acquire) {
        worker::launch(source, root, budget)?;
    } else {
        stream(source, root, budget)?;
    }
    verify::Charge {
        nodes: before.0 - budget.nodes,
        entries: before.1 - budget.entries,
        bytes: before.2 - budget.bytes,
    }
    .verify(root, budget)
}
static ISOLATE: AtomicBool = AtomicBool::new(false);
mod worker;
pub use worker::archive_worker;

fn stream(source: File, root: &File, budget: &mut Budget) -> io::Result<()> {
    if !source.metadata()?.is_file() {
        return Err(io::Error::other("Selecciona un archivo regular"));
    }
    let corrupt = || io::Error::other("Archivo dañado o formato no compatible");
    // SAFETY: source stays open until Reader drops. Refuse optional external
    // decompressors (libarchive returns WARN instead of OK in that case).
    let reader = unsafe {
        let a = archive_read_new();
        if a.is_null() {
            return Err(corrupt());
        }
        let reader = Reader(a);
        if archive_read_support_filter_gzip(a) != 0
            || archive_read_support_filter_xz(a) != 0
            || archive_read_support_filter_bzip2(a) != 0
            || archive_read_support_filter_zstd(a) != 0
            || archive_read_support_format_all(a) != 0
            || archive_read_open_fd(a, source.as_raw_fd(), 65536) != 0
        {
            return Err(corrupt());
        }
        reader
    };
    let mut dirs = Directories::new();
    let mut buffer = vec![0u8; 128 * 1024];
    loop {
        budget.check()?;
        let mut entry = std::ptr::null_mut();
        // SAFETY: only inspect a successful, non-null header. Its pathname
        // is copied before any subsequent call which could invalidate it.
        let (name, is_dir, perm, size) = unsafe {
            match archive_read_next_header(reader.0, &mut entry) {
                1 => break,
                0 if !entry.is_null() => (),
                _ => return Err(corrupt()),
            }
            let kind = archive_entry_filetype(entry);
            if !matches!(kind, 0o040000 | 0o100000)
                || !archive_entry_hardlink(entry).is_null()
                || !archive_entry_symlink(entry).is_null()
            {
                return Err(io::Error::other(
                    "La extracción integrada rechaza enlaces y archivos especiales",
                ));
            }
            let raw = archive_entry_pathname(entry);
            if raw.is_null() {
                return Err(corrupt());
            }
            (
                OsStr::from_bytes(CStr::from_ptr(raw).to_bytes()).to_owned(),
                kind == 0o040000,
                archive_entry_perm(entry),
                (archive_entry_size_is_set(entry) != 0).then(|| archive_entry_size(entry)),
            )
        };
        budget.entries = budget
            .entries
            .checked_sub(1)
            .ok_or_else(|| io::Error::other("Demasiadas entradas"))?;
        let size = size.map(u64::try_from).transpose().map_err(|_| corrupt())?;
        budget.space(root, size.unwrap_or_default())?;
        if is_dir && size.unwrap_or_default() != 0 {
            return Err(corrupt());
        }
        let Some(mut out) = output(&mut dirs, perm, root, Path::new(&name), is_dir, budget)? else {
            continue;
        };
        let mut written = 0;
        loop {
            budget.check()?;
            // SAFETY: the buffer is writable for exactly buffer.len() bytes.
            let n =
                unsafe { archive_read_data(reader.0, buffer.as_mut_ptr().cast(), buffer.len()) };
            if n == 0 {
                break;
            }
            budget.check()?;
            let chunk = buffer.get(..n as usize).ok_or_else(corrupt)?;
            budget.space(root, n as u64)?;
            budget.bytes -= n as u64;
            written += n as u64;
            if size.is_some_and(|n| written > n) {
                return Err(corrupt());
            }
            out.write_all(chunk)?;
            #[cfg(test)]
            if let Some(f) = budget.after_write {
                f(budget)?;
            }
        }
        if size.is_some_and(|n| n != written) {
            return Err(corrupt());
        }
        rustix::fs::fchmod(&out, budget.mode(perm))?;
        out.sync_all()?;
        budget.check()?;
        budget.space(root, 0)?;
    }
    // Descendants first, so a read-only directory never prevents creation.
    for (path, perm) in dirs.into_iter().rev() {
        budget.check()?;
        let mut dir = root.try_clone()?;
        for name in path.iter() {
            dir = openat(
                &dir,
                name,
                OFlags::DIRECTORY | OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )?
            .into();
        }
        let mode = budget.mode(perm);
        if !mode.contains(Mode::RUSR | Mode::XUSR) {
            return Err(io::Error::other(
                "Carpeta sin acceso seguro para su propietario",
            ));
        }
        rustix::fs::fchmod(&dir, mode)?;
        dir.sync_all()?;
    }
    budget.check()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn streaming_limits_and_faults_never_publish_a_prefix() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("test.zip");
        let original = tmp.path().join("data");
        std::fs::write(&original, "original").unwrap();
        super::super::tests::write_zip(&source, &[("data", &"x".repeat(400_000))]);
        for case in 0..4 {
            let cancel = AtomicBool::new(false);
            let mut budget = Budget::new(&cancel);
            budget.after_write = Some(match case {
                0 => |b| {
                    b.bytes = 0;
                    Ok(())
                },
                1 => |b| {
                    b.cancel.store(true, Ordering::Release);
                    Ok(())
                },
                2 => |b| {
                    b.deadline = Instant::now();
                    Ok(())
                },
                _ => |_| Err(io::Error::from_raw_os_error(28)),
            });
            assert!(super::super::extract_one(&source, &mut budget).is_err());
            assert!(budget.bytes < 8 << 30);
            assert_eq!(std::fs::read(&original).unwrap(), b"original");
            assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 2);
        }
    }
    #[test]
    fn implicit_directories_and_depth_are_bounded() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("test.zip");
        for (path, nodes) in [
            ("a/b/data".to_string(), 2),
            ("a/".repeat(64) + "data", 50000),
        ] {
            super::super::tests::write_zip(&source, &[(&path, "1")]);
            let cancel = AtomicBool::new(false);
            let mut budget = Budget::new(&cancel);
            budget.nodes = nodes;
            assert!(super::super::extract_one(&source, &mut budget).is_err());
            assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 1);
        }
    }
    #[test]
    fn limits_and_cancellation_stop_before_publication() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("one.zip");
        super::super::tests::write_zip(&file, &[("data", "test")]);
        let root = File::open(tmp.path()).unwrap();
        let cancel = AtomicBool::new(false);
        for i in 0..4 {
            let mut budget = Budget::new(&cancel);
            match i {
                0 => budget.entries = 0,
                1 => budget.bytes = 3,
                2 => budget.deadline = Instant::now(),
                _ => cancel.store(true, Ordering::Release),
            }
            assert!(unpack(&file, &root, &mut budget).is_err());
            assert!(!tmp.path().join("data").exists());
        }
    }
}

#[cfg(test)]
mod permissions {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt, process::Command};
    #[test]
    fn safe_modes_zip_tar_and_compressed_tar() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let modes = [
            ("nested/run", 0o6755),
            ("notes", 0o666),
            ("readme", 0o444),
            ("unsafe", 0o7777),
        ];
        fs::create_dir_all(root.join("src/nested")).unwrap();
        for (name, mode) in modes {
            let path = root.join("src").join(name);
            fs::write(&path, b"data").unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        }
        fs::set_permissions(root.join("src/nested"), fs::Permissions::from_mode(0o555)).unwrap();
        for format in ["zip", "tar", "tar.gz"] {
            let archive = root.join(format!("bundle.{format}"));
            if format == "zip" {
                let mut zip = zip::ZipWriter::new(File::create(&archive).unwrap());
                for (name, mode) in modes {
                    zip.start_file(
                        name,
                        zip::write::SimpleFileOptions::default().unix_permissions(mode),
                    )
                    .unwrap();
                    zip.write_all(b"data").unwrap();
                }
                zip.finish().unwrap();
            } else {
                assert!(Command::new("tar")
                    .arg(if format == "tar" { "-cf" } else { "-czf" })
                    .arg(&archive)
                    .current_dir(root.join("src"))
                    .arg(".")
                    .status()
                    .unwrap()
                    .success());
            }
            for mask in [0o002, 0o077] {
                let stage = super::super::staging::Stage::new(root).unwrap();
                let cancel = AtomicBool::new(false);
                let mut b = Budget::new(&cancel);
                b.mask = mask;
                stream(File::open(&archive).unwrap(), &stage.root, &mut b).unwrap();
                let mode = |name: &str| {
                    fs::metadata(stage.payload.join(name))
                        .unwrap()
                        .permissions()
                        .mode()
                        & 0o7777
                };
                for (name, perm) in modes {
                    assert_eq!(mode(name), perm & 0o755 & !mask, "{format} {name}");
                }
                assert_eq!(
                    mode("nested"),
                    if format == "zip" { 0o755 } else { 0o555 } & !mask
                );
                drop(stage);
                assert!(!root
                    .read_dir()
                    .unwrap()
                    .flatten()
                    .any(|p| p.file_name().as_bytes().starts_with(b".tanatl-extraer-")));
            }
        }
        fs::set_permissions(root.join("src/nested"), fs::Permissions::from_mode(0o700)).unwrap();
    }
}
