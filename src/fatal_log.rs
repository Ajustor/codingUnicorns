//! A trace of the crashes the panic hook never sees.
//!
//! A panic is written to `crash.log` by the panic hook. Some failures end the process
//! without a panic: a stack overflow, an allocation that fails ("memory allocation of N
//! bytes failed"), a fault in native code. Rust prints the first two on stderr, which a
//! windowed app doesn't have, and the app asks Windows not to report faults
//! (`SetErrorMode`), so they left no trace at all.
//!
//! [`install`] gives such failures somewhere to go: without a console, stderr goes to
//! `<config dir>/coding-unicorns/stderr.log`, and on Windows an unhandled-exception filter
//! writes the exception code and address there. [`note`] keeps one short line about what
//! the app was doing (the last LSP message read), written along with a fault.

use std::path::PathBuf;
use std::sync::Mutex;

/// Past this size the log starts over at the next launch.
const MAX_LOG_BYTES: u64 = 512 * 1024;
/// Longest [`note`] kept.
const NOTE_CAP: usize = 160;

/// The last [`note`]: a fixed buffer, so the fault filter reads it without allocating.
static NOTE: Mutex<([u8; NOTE_CAP], usize)> = Mutex::new(([0; NOTE_CAP], 0));

/// Where stderr goes when there is no console.
pub fn path() -> Option<PathBuf> {
    dirs_next::config_dir().map(|c| c.join("coding-unicorns").join("stderr.log"))
}

/// Remember what the app is doing, to be written with a fault. Cheap: one lock, one copy.
pub fn note(msg: &str) {
    if let Ok(mut g) = NOTE.lock() {
        let (buf, len) = &mut *g;
        *len = store(buf, msg);
    }
}

/// Copy `msg` into `buf`, cut to its size on a char boundary; returns the length.
fn store(buf: &mut [u8; NOTE_CAP], msg: &str) -> usize {
    let mut n = msg.len().min(NOTE_CAP);
    while !msg.is_char_boundary(n) {
        n -= 1;
    }
    buf[..n].copy_from_slice(&msg.as_bytes()[..n]);
    n
}

/// The last note, if any (written to `crash.log` with a panic).
pub fn last_note() -> Option<String> {
    let g = NOTE.lock().ok()?;
    (g.1 > 0).then(|| String::from_utf8_lossy(&g.0[..g.1]).into_owned())
}

/// Send stderr to the log when there is no console, and catch fatal exceptions.
pub fn install() {
    #[cfg(windows)]
    win::install();
}

/// The header line written at each launch.
fn header() -> String {
    let unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!(
        "\n=== Coding Unicorns {} (pid {}) started @ unix:{unix} ===\n",
        env!("CARGO_PKG_VERSION"),
        std::process::id()
    )
}

/// Open the log for appending, starting it over when it grew past [`MAX_LOG_BYTES`].
fn open_log(path: &std::path::Path) -> Option<std::fs::File> {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let too_big = std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_LOG_BYTES);
    std::fs::OpenOptions::new()
        .create(true)
        .append(!too_big)
        .write(true)
        .truncate(too_big)
        .open(path)
        .ok()
}

/// Write `n` as `0x…` hex into `out` from `at`; returns the new position. No allocation.
fn put_hex(out: &mut [u8], mut at: usize, n: u64) -> usize {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    for &b in b"0x" {
        if at < out.len() {
            out[at] = b;
            at += 1;
        }
    }
    let mut started = false;
    for shift in (0..16).rev() {
        let d = ((n >> (shift * 4)) & 0xf) as usize;
        if d != 0 || started || shift == 0 {
            started = true;
            if at < out.len() {
                out[at] = DIGITS[d];
                at += 1;
            }
        }
    }
    at
}

/// Copy `s` into `out` from `at`; returns the new position.
fn put(out: &mut [u8], at: usize, s: &[u8]) -> usize {
    let n = s.len().min(out.len().saturating_sub(at));
    out[at..at + n].copy_from_slice(&s[..n]);
    at + n
}

/// The line written for a fatal exception, built without allocating (the stack may be
/// nearly exhausted): `FATAL exception 0xc00000fd (stack overflow) at module+0x1a0b00b`.
fn fault_line(out: &mut [u8], code: u32, offset: u64, note: &[u8]) -> usize {
    let mut at = put(out, 0, b"=== FATAL exception ");
    at = put_hex(out, at, code as u64);
    let name: &[u8] = match code {
        0xc000_00fd => b" (stack overflow)",
        0xc000_0005 => b" (access violation)",
        0xc000_0409 => b" (fast fail / abort)",
        0xc000_0017 => b" (out of memory)",
        0xc000_001d => b" (illegal instruction)",
        0xc000_0094 => b" (integer divide by zero)",
        _ => b"",
    };
    at = put(out, at, name);
    at = put(out, at, b" at module+");
    at = put_hex(out, at, offset);
    at = put(out, at, b" ===\nlast note: ");
    at = put(out, at, if note.is_empty() { b"(none)" } else { note });
    put(out, at, b"\n")
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::os::windows::io::IntoRawHandle as _;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const STD_ERROR_HANDLE: u32 = -12i32 as u32;
    /// Let the next handler (the default: end the process) run.
    const EXCEPTION_CONTINUE_SEARCH: i32 = 0;

    /// The raw handle faults are written to (0: none).
    static LOG: AtomicUsize = AtomicUsize::new(0);

    #[repr(C)]
    struct ExceptionRecord {
        code: u32,
        flags: u32,
        record: *mut ExceptionRecord,
        address: *mut c_void,
    }

    #[repr(C)]
    struct ExceptionPointers {
        record: *mut ExceptionRecord,
        context: *mut c_void,
    }

    type Filter = unsafe extern "system" fn(*const ExceptionPointers) -> i32;

    extern "system" {
        fn GetStdHandle(which: u32) -> *mut c_void;
        fn SetStdHandle(which: u32, handle: *mut c_void) -> i32;
        fn SetUnhandledExceptionFilter(filter: Option<Filter>) -> Option<Filter>;
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
        fn WriteFile(
            file: *mut c_void,
            buf: *const u8,
            len: u32,
            written: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
    }

    pub(super) fn install() {
        // SAFETY: plain Win32 calls on this process's own std handles.
        unsafe {
            let current = GetStdHandle(STD_ERROR_HANDLE);
            let no_console = current.is_null() || current as isize == -1;
            if no_console {
                if let Some(file) = super::path().and_then(|p| super::open_log(&p)) {
                    use std::io::Write as _;
                    let mut file = file;
                    let _ = file.write_all(super::header().as_bytes());
                    // Leaked on purpose: stderr for the rest of the process.
                    let handle = file.into_raw_handle();
                    SetStdHandle(STD_ERROR_HANDLE, handle);
                    LOG.store(handle as usize, Ordering::SeqCst);
                }
            } else {
                LOG.store(current as usize, Ordering::SeqCst);
            }
            SetUnhandledExceptionFilter(Some(on_fault));
        }
    }

    /// Runs on the faulting thread, maybe with little stack left: no allocation, no
    /// blocking lock.
    unsafe extern "system" fn on_fault(info: *const ExceptionPointers) -> i32 {
        let handle = LOG.load(Ordering::SeqCst);
        if handle == 0 || info.is_null() || (*info).record.is_null() {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        let record = &*(*info).record;
        let base = GetModuleHandleW(std::ptr::null()) as u64;
        let offset = (record.address as u64).wrapping_sub(base);
        let mut note = [0u8; super::NOTE_CAP];
        let mut note_len = 0;
        if let Ok(g) = super::NOTE.try_lock() {
            note[..g.1].copy_from_slice(&g.0[..g.1]);
            note_len = g.1;
        }
        let mut line = [0u8; 512];
        let n = super::fault_line(&mut line, record.code, offset, &note[..note_len]);
        let mut written = 0u32;
        WriteFile(
            handle as *mut c_void,
            line.as_ptr(),
            n as u32,
            &mut written,
            std::ptr::null_mut(),
        );
        EXCEPTION_CONTINUE_SEARCH
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(code: u32, offset: u64, note: &str) -> String {
        let mut out = [0u8; 512];
        let n = fault_line(&mut out, code, offset, note.as_bytes());
        String::from_utf8(out[..n].to_vec()).unwrap()
    }

    #[test]
    fn a_fault_line_names_the_code_offset_and_note() {
        assert_eq!(
            line(0xc00000fd, 0x1a0b00b, "lsp: reading 12 bytes"),
            "=== FATAL exception 0xc00000fd (stack overflow) at module+0x1a0b00b ===\n\
             last note: lsp: reading 12 bytes\n"
        );
        assert_eq!(
            line(0x80000003, 0, ""),
            "=== FATAL exception 0x80000003 at module+0x0 ===\nlast note: (none)\n"
        );
    }

    #[test]
    fn a_fault_line_never_overruns_its_buffer() {
        let mut out = [0u8; 30];
        let n = fault_line(&mut out, 0xc0000005, u64::MAX, &[b'x'; 200]);
        assert_eq!(n, 30);
    }

    #[test]
    fn a_note_is_kept_and_cut_to_its_cap_on_a_char_boundary() {
        let mut buf = [0u8; NOTE_CAP];
        let n = store(&mut buf, "lsp: hover");
        assert_eq!(&buf[..n], b"lsp: hover");
        // 'a' then 2-byte chars: the cap falls inside one, so it is left out.
        let long = format!("a{}", "é".repeat(200));
        let n = store(&mut buf, &long);
        assert_eq!(n, NOTE_CAP - 1);
        assert!(std::str::from_utf8(&buf[..n]).is_ok());
    }

    #[test]
    fn the_log_starts_over_past_its_cap() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stderr.log");
        std::fs::write(&path, vec![b'a'; MAX_LOG_BYTES as usize + 1]).unwrap();
        {
            use std::io::Write as _;
            let mut f = open_log(&path).unwrap();
            f.write_all(b"new").unwrap();
        }
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        {
            use std::io::Write as _;
            let mut f = open_log(&path).unwrap();
            f.write_all(b"+more").unwrap();
        }
        assert_eq!(std::fs::read(&path).unwrap(), b"new+more");
    }
}
