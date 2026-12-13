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
    fn archive_entry_size(e: Handle) -> i64;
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
    bytes: u64,
}
impl<'a> Budget<'a> {
    pub(super) fn new(cancel: &'a AtomicBool) -> Self {
        Self {
            cancel,
            deadline: Instant::now() + Duration::from_secs(600),
            entries: 50_000,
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

fn output(root: &File, path: &Path, dir: bool) -> io::Result<Option<File>> {
    let invalid = || io::Error::other("Ruta no válida en el archivo comprimido");
    if path.as_os_str().is_empty()
        || path.as_os_str().len() > 4096
        || path.components().count() > 64
    {
        return Err(invalid());
    }
    let mut parent = root.try_clone()?;
    let mut components = path.components().peekable();
    let flags = OFlags::NOFOLLOW | OFlags::CLOEXEC;
    while let Some(part) = components.next() {
        let name = match part {
            Component::CurDir => continue,
            Component::Normal(n) => n,
            _ => return Err(invalid()),
        };
        if components.peek().is_none() && !dir {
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
        match mkdirat(&parent, name, Mode::from_raw_mode(0o700)) {
            Ok(()) | Err(rustix::io::Errno::EXIST) => (),
            Err(e) => return Err(e.into()),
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
    Ok(None)
}

pub(super) fn unpack(path: &Path, root: &File, budget: &mut Budget) -> io::Result<()> {
    budget.check()?;
    let source = File::options()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
        .open(path)?;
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
    let mut buffer = vec![0u8; 128 * 1024];
    loop {
        budget.check()?;
        let mut entry = std::ptr::null_mut();
        // SAFETY: only inspect a successful, non-null header. Its pathname
        // is copied before any subsequent call which could invalidate it.
        let (name, is_dir, size) = unsafe {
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
                archive_entry_size(entry),
            )
        };
        budget.entries = budget
            .entries
            .checked_sub(1)
            .ok_or_else(|| io::Error::other("Demasiadas entradas"))?;
        let size = u64::try_from(size).map_err(|_| corrupt())?;
        budget.space(root, size)?;
        if is_dir && size != 0 {
            return Err(corrupt());
        }
        let Some(mut out) = output(root, Path::new(&name), is_dir)? else {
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
            let chunk = buffer.get(..n as usize).ok_or_else(corrupt)?;
            budget.space(root, n as u64)?;
            budget.bytes -= n as u64;
            written += n as u64;
            out.write_all(chunk)?;
        }
        if size != 0 && size != written {
            return Err(corrupt());
        }
        out.sync_all()?;
    }
    budget.check()
}

#[cfg(test)]
mod tests {
    use super::*;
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
