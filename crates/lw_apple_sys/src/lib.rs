//! Shared services compile for macOS and iOS. Keep target-specific bookmark options (implicit scope
//! on Swift iOS) and artwork paths inside the shim. Appearance/reduced-motion monitoring belongs to
//! pxui_sdl. Clang runtime selection belongs to metal_sys; never force clang_rt.osx into iOS.
//! Linux implements the same C interface (platform.h) in src/linux; the Rust policy here is shared.
//! Native-service diagnostics use isolated temporary files/private media fixtures.
//!
//! Safe access to native platform services.
pub use lw_sqlite as sqlite;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
pub mod collation;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
pub mod bookmarks;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
pub mod audio;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
pub mod scan;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
pub mod preferences;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
pub mod cloud;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
pub mod history;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
pub mod artwork;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
pub mod copy;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
pub mod http;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
pub mod keychain;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
pub mod profile;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
pub mod context;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
pub mod waveform;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
pub mod session;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
pub mod player;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
pub mod media;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
pub mod observer;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
pub fn require_worker_thread() -> std::io::Result<()> {
    unsafe extern "C" {
        fn lw_is_main_thread() -> i32;
    }
    if unsafe { lw_is_main_thread() } != 0 {
        Err(std::io::Error::other(
            "Library I/O must run on a worker thread",
        ))
    } else {
        Ok(())
    }
}

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
pub mod window;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "linux"))]
pub fn normalized_file_url(path: &str) -> std::io::Result<String> {
    use std::ffi::{CStr, CString, c_char};
    unsafe extern "C" {
        fn lw_normalized_file_url(path: *const c_char) -> *mut c_char;
        fn lw_free_string(text: *mut c_char);
    }
    let path = CString::new(path).map_err(|_| std::io::Error::other("File path contains NUL"))?;
    let raw = unsafe { lw_normalized_file_url(path.as_ptr()) };
    if raw.is_null() {
        return Err(std::io::Error::other("Expected an absolute file path"));
    }
    let result = unsafe { CStr::from_ptr(raw) }
        .to_str()
        .map(str::to_owned)
        .map_err(std::io::Error::other);
    unsafe {
        lw_free_string(raw);
    }
    result
}
