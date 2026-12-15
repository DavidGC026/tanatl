//! Helpers for tests that depend on optional system programs.
//!
//! A missing program turns the test into an explicit omission: it is printed and
//! appended to `TANATL_SKIP_REPORT`, so a run can list what did not execute. A
//! program named in `TANATL_REQUIRE_TOOLS` (comma separated, set by CI for the
//! packages it installs) makes the test fail instead of being omitted.
use std::{fs::OpenOptions, io::Write, path::Path};

pub(crate) fn tools(test: &str, programs: &[&str]) -> bool {
    let missing: Vec<&str> = programs
        .iter()
        .copied()
        .filter(|program| !found(program))
        .collect();
    if missing.is_empty() {
        return true;
    }
    omitted(test, &format!("falta {}", missing.join(", ")), &missing)
}

/// Reports an omission caused by something other than a program (hardware,
/// filesystem features). `requirement` is matched against `TANATL_REQUIRE_TOOLS`.
pub(crate) fn omitted(test: &str, reason: &str, requirement: &[&str]) -> bool {
    let required = std::env::var("TANATL_REQUIRE_TOOLS").unwrap_or_default();
    if let Some(tool) = requirement
        .iter()
        .find(|tool| required.split(',').any(|r| r.trim() == **tool))
    {
        panic!("{test}: «{tool}» es obligatorio en esta ejecución (TANATL_REQUIRE_TOOLS)");
    }
    let line = format!("OMITIDA {test}: {reason}");
    eprintln!("{line}");
    if let Some(path) = std::env::var_os("TANATL_SKIP_REPORT") {
        if let Ok(mut report) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(report, "{line}");
        }
    }
    false
}

fn found(program: &str) -> bool {
    if program.contains('/') {
        Path::new(program).is_file()
    } else {
        gio::glib::find_program_in_path(program).is_some()
    }
}

#[test]
fn required_tools_fail_instead_of_being_omitted() {
    const TEST: &str = "test_support::required_tools_fail_instead_of_being_omitted";
    if std::env::var_os("TANATL_TEST_SUPPORT_CHILD").is_none() {
        let report = tempfile::NamedTempFile::new().unwrap();
        let run = |require: &str| {
            std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", TEST, "--nocapture"])
                .env("TANATL_TEST_SUPPORT_CHILD", "1")
                .env("TANATL_REQUIRE_TOOLS", require)
                .env("TANATL_SKIP_REPORT", report.path())
                .output()
                .unwrap()
        };
        assert!(run("").status.success());
        let text = std::fs::read_to_string(report.path()).unwrap();
        assert!(text.contains("OMITIDA prueba-de-ejemplo: falta tanatl-programa-inexistente"));
        assert!(!run("otro,tanatl-programa-inexistente").status.success());
        return;
    }
    assert!(tools("/bin/sh-es-absoluto", &["/bin/sh"]));
    assert!(!tools(
        "prueba-de-ejemplo",
        &["sh", "tanatl-programa-inexistente"]
    ));
}

/// Counts what each thread allocates and frees, so a test can measure the
/// memory a structure keeps without noise from tests running in parallel.
/// The footprint adds a 16-byte allocator header per block to the bytes
/// requested. Memory freed by another thread is not attributed back.
mod counting {
    use std::{
        alloc::{GlobalAlloc, Layout, System},
        cell::Cell,
    };

    const HEADER: isize = 16;
    thread_local! {
        static FOOTPRINT: Cell<(isize, isize)> = const { Cell::new((0, 0)) };
    }
    fn record(bytes: isize) {
        let _ = FOOTPRINT.try_with(|cell| {
            let (used, peak) = cell.get();
            let used = used + bytes;
            cell.set((used, peak.max(used)));
        });
    }
    pub(crate) struct Counting;
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            record(layout.size() as isize + HEADER);
            unsafe { System.alloc(layout) }
        }
        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            record(layout.size() as isize + HEADER);
            unsafe { System.alloc_zeroed(layout) }
        }
        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            record(-(layout.size() as isize + HEADER));
            unsafe { System.dealloc(ptr, layout) }
        }
        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            record(size as isize - layout.size() as isize);
            unsafe { System.realloc(ptr, layout, size) }
        }
    }
    #[global_allocator]
    static ALLOCATOR: Counting = Counting;

    /// Bytes this thread holds now.
    pub(crate) fn held() -> isize {
        FOOTPRINT.with(|cell| cell.get().0)
    }
    /// Measures the peak from now on; returns the current footprint.
    pub(crate) fn reset_peak() -> isize {
        FOOTPRINT.with(|cell| {
            let used = cell.get().0;
            cell.set((used, used));
            used
        })
    }
    pub(crate) fn peak() -> isize {
        FOOTPRINT.with(|cell| cell.get().1)
    }
}
pub(crate) use counting::{held, peak, reset_peak};
