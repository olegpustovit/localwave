//! Blocking HTTPS on the calling worker. Native delegates never call Rust callbacks.
use crate::bookmarks::failure;
use std::ffi::{CString, c_char, c_void};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};

#[repr(C)]
#[derive(Default)]
struct RawResult {
    body: *mut u8,
    size: u64,
}

impl Drop for RawResult {
    fn drop(&mut self) {
        unsafe { lw_free_string(self.body.cast()) };
    }
}

unsafe extern "C" {
    fn lw_http_get(
        url: *const c_char,
        max_bytes: usize,
        destination: *const c_char,
        temporary: *mut c_char,
        should_stop: extern "C" fn(*mut c_void) -> i32,
        progress: extern "C" fn(*mut c_void, u64) -> i32,
        user: *mut c_void,
        result: *mut RawResult,
        error: *mut *mut c_char,
    ) -> i32;
    fn lw_free_string(text: *mut c_char);
}

/// Fetch a bounded HTTPS response on a worker thread. Only HTTP 200 succeeds; a server that does not answer is
/// `HostUnreachable`.
pub fn get(url: &str, max_bytes: usize, cancelled: &AtomicBool) -> io::Result<Vec<u8>> {
    get_body(url, max_bytes, cancelled, None)
}

/// Fetch with a monotonic deadline, including time spent waiting for the server.
pub fn get_until(
    url: &str,
    max_bytes: usize,
    cancelled: &AtomicBool,
    deadline: std::time::Instant,
) -> io::Result<Vec<u8>> {
    get_body(url, max_bytes, cancelled, Some(deadline))
}

fn get_body(
    url: &str,
    max_bytes: usize,
    cancelled: &AtomicBool,
    deadline: Option<std::time::Instant>,
) -> io::Result<Vec<u8>> {
    let result = transfer(url, max_bytes, None, cancelled, deadline, &mut |_| {})?;
    if result.size == 0 {
        return Ok(Vec::new());
    }
    // The native shim returns an owned buffer of this length, bounded by max_bytes.
    Ok(unsafe { std::slice::from_raw_parts(result.body, result.size as usize) }.to_vec())
}

/// Stream an HTTPS response to a temporary file and atomically rename it to destination.
/// Progress runs on the calling worker, including a final report before the rename.
pub fn download(
    url: &str,
    destination: &Path,
    cancelled: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> io::Result<u64> {
    Ok(transfer(url, 0, Some(destination), cancelled, None, progress)?.size)
}

fn transfer(
    url: &str,
    max_bytes: usize,
    destination: Option<&Path>,
    cancelled: &AtomicBool,
    deadline: Option<std::time::Instant>,
    progress: &mut dyn FnMut(u64),
) -> io::Result<RawResult> {
    struct Callbacks<'a> {
        cancelled: &'a AtomicBool,
        deadline: Option<std::time::Instant>,
        progress: &'a mut dyn FnMut(u64),
        panic: Option<Box<dyn std::any::Any + Send>>,
    }
    extern "C" fn should_stop(raw: *mut c_void) -> i32 {
        let callbacks = unsafe { &*raw.cast::<Callbacks<'_>>() };
        (callbacks.cancelled.load(Ordering::Relaxed)
            || callbacks
                .deadline
                .is_some_and(|deadline| std::time::Instant::now() >= deadline)) as i32
    }
    extern "C" fn report(raw: *mut c_void, bytes: u64) -> i32 {
        let callbacks = unsafe { &mut *raw.cast::<Callbacks<'_>>() };
        callbacks.panic =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (callbacks.progress)(bytes)))
                .err();
        callbacks.panic.is_none() as i32
    }

    let url = CString::new(url).map_err(invalid_input)?;
    let (destination, mut temporary) = if let Some(path) = destination {
        let parent = path
            .parent()
            .filter(|_| path.file_name().is_some())
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "Expected a file destination")
            })?;
        let destination = CString::new(path.as_os_str().as_bytes()).map_err(invalid_input)?;
        let template = parent.join(".localwave-http.XXXXXX");
        let template = CString::new(template.as_os_str().as_bytes()).map_err(invalid_input)?;
        (Some(destination), template.into_bytes_with_nul())
    } else {
        (None, Vec::new())
    };
    if cancelled.load(Ordering::Relaxed) {
        return Err(io::Error::from(io::ErrorKind::Interrupted));
    }
    if deadline.is_some_and(|deadline| std::time::Instant::now() >= deadline) {
        return Err(io::ErrorKind::TimedOut.into());
    }
    crate::require_worker_thread()?;
    let mut callbacks = Callbacks {
        cancelled,
        deadline,
        progress,
        panic: None,
    };
    let mut result = RawResult::default();
    let mut error = ptr::null_mut();
    let status = unsafe {
        lw_http_get(
            url.as_ptr(),
            max_bytes.min(isize::MAX as usize),
            destination
                .as_ref()
                .map_or(ptr::null(), |path| path.as_ptr()),
            temporary.as_mut_ptr().cast(),
            should_stop,
            report,
            ptr::from_mut(&mut callbacks).cast(),
            &mut result,
            &mut error,
        )
    };
    if status == 1 {
        return Ok(result);
    }
    let error = failure(error);
    if let Some(panic) = callbacks.panic {
        std::panic::resume_unwind(panic);
    }
    Err(match status {
        -1 if !cancelled.load(Ordering::Relaxed)
            && deadline.is_some_and(|deadline| std::time::Instant::now() >= deadline) =>
        {
            io::ErrorKind::TimedOut.into()
        }
        -1 => io::Error::new(io::ErrorKind::Interrupted, error),
        -2 => io::Error::new(io::ErrorKind::InvalidInput, error),
        -3 => io::Error::new(io::ErrorKind::HostUnreachable, error),
        _ => error,
    })
}

fn invalid_input(_: std::ffi::NulError) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "HTTPS argument contains NUL")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expired_deadline_stops_before_requesting_https() {
        let cancelled = AtomicBool::new(false);
        let deadline = std::time::Instant::now();
        assert_eq!(
            get_until("https://example.test/", 8, &cancelled, deadline)
                .unwrap_err()
                .kind(),
            io::ErrorKind::TimedOut
        );
    }

    #[test]
    fn rejects_invalid_urls_and_destinations() {
        let flag = AtomicBool::new(false);
        for url in [
            "https://host/\0",
            "http://host/",
            "https:///path",
            "relative",
        ] {
            assert_eq!(
                get(url, 8, &flag).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
        for path in ["", "/", "track\0.flac"] {
            assert_eq!(
                download(
                    "https://host/",
                    Path::new(path),
                    &flag,
                    &mut |_| unreachable!()
                )
                .unwrap_err()
                .kind(),
                io::ErrorKind::InvalidInput
            );
        }
    }

    #[test]
    fn honours_cancellation_before_starting() {
        let flag = AtomicBool::new(true);
        let url = "https://localwave.invalid/track";
        assert_eq!(
            get(url, 8, &flag).unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
        assert_eq!(
            download(url, Path::new("track.flac"), &flag, &mut |_| unreachable!())
                .unwrap_err()
                .kind(),
            io::ErrorKind::Interrupted
        );
    }
}

#[cfg(all(test, feature = "interop-test", target_os = "linux"))]
#[test]
fn fixture_limits_status_and_cancellation_preserve_existing_download() {
    let cancelled = AtomicBool::new(false);
    let url = "https://localwave.invalid/track";
    assert_eq!(get(url, 6, &cancelled).unwrap(), b"abcdef");
    assert!(
        get(url, 5, &cancelled)
            .unwrap_err()
            .to_string()
            .contains("byte limit")
    );
    assert!(
        get("https://localwave.invalid/missing", 6, &cancelled)
            .unwrap_err()
            .to_string()
            .contains("HTTP status 404")
    );
    let dir = std::env::temp_dir().join(format!("lw-download-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("song");
    std::fs::write(&path, b"existing").unwrap();
    let error = download(url, &path, &cancelled, &mut |_| {
        cancelled.store(true, Ordering::Relaxed)
    })
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert_eq!(std::fs::read(&path).unwrap(), b"existing");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}
