//! Manual Apple-runtime qualification; never opens the user's library or standard defaults.
//! The Keychain check requires an app with a valid data-protection Keychain entitlement.
use lw_apple_sys::{bookmarks, http, keychain, media};
use std::sync::atomic::{AtomicBool, Ordering};
use std::{io, path::Path};

fn verify_http(directory: &Path) -> io::Result<()> {
    let cancelled = AtomicBool::new(false);
    let url = "https://localwave.invalid/track";
    assert_eq!(http::get(url, 6, &cancelled)?, b"abcdef");
    assert!(http::get("https://localwave.invalid/empty", 0, &cancelled)?.is_empty());
    assert!(
        http::get(url, 5, &cancelled)
            .unwrap_err()
            .to_string()
            .contains("byte limit")
    );
    assert!(
        http::get("https://localwave.invalid/missing", 6, &cancelled)
            .unwrap_err()
            .to_string()
            .contains("HTTP status 404")
    );
    assert!(
        http::get("https://localwave.invalid/error", 6, &cancelled)
            .unwrap_err()
            .to_string()
            .contains("Fixture transport failure")
    );

    let destination = directory.join("download.flac");
    let mut reported = 0;
    let bytes = http::download(url, &destination, &cancelled, &mut |bytes| {
        assert!(bytes > reported);
        reported = bytes;
    })?;
    assert_eq!(bytes, 6);
    assert_eq!(reported, bytes);
    assert_eq!(std::fs::read(&destination)?, b"abcdef");
    std::fs::write(&destination, b"existing")?;
    assert_eq!(
        http::download(url, &destination, &cancelled, &mut |_| {
            cancelled.store(true, Ordering::Relaxed);
        })
        .unwrap_err()
        .kind(),
        io::ErrorKind::Interrupted
    );
    assert_eq!(std::fs::read(&destination)?, b"existing");
    assert_eq!(std::fs::read_dir(directory)?.count(), 2); // Bookmark fixture and completed download.
    Ok(())
}

fn verify_keychain() -> io::Result<()> {
    let service = "app.localwave.native-services-test";
    let account = format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let result = (|| -> io::Result<_> {
        assert_eq!(keychain::load(service, &account)?, None);
        keychain::store(service, &account, "first 密碼")?;
        let first = keychain::load(service, &account)?;
        keychain::store(service, &account, "")?;
        let replacement = keychain::load(service, &account)?;
        Ok((first, replacement))
    })();
    let cleanup = keychain::delete(service, &account);
    let (first, replacement) = result?;
    cleanup?;
    assert_eq!(first.as_deref(), Some("first 密碼"));
    assert_eq!(replacement.as_deref(), Some(""));
    assert_eq!(keychain::load(service, &account)?, None);
    keychain::delete(service, &account)
}

fn worker() -> io::Result<()> {
    lw_apple_sys::require_worker_thread()?;
    assert_eq!(lw_apple_sys::session::verify_activation(), 0);
    let directory =
        std::env::temp_dir().join(format!("localwave-native-services-{}", std::process::id()));
    std::fs::create_dir(&directory)?;
    let result = (|| {
        let path = directory.join("名前.flac");
        std::fs::write(&path, b"bookmark fixture")?;
        let bookmark = bookmarks::create(&path)?;
        let access = bookmarks::Access::resolve(&bookmark)?;
        assert_eq!(std::fs::read(access.path())?, b"bookmark fixture");
        assert_eq!(
            std::fs::canonicalize(access.path())?,
            std::fs::canonicalize(&path)?
        );
        assert!(bookmarks::Access::resolve(&[]).is_err());
        assert!(bookmarks::Access::resolve(&[1, 2, 3]).is_err());
        assert!(bookmarks::create(Path::new("relative/path")).is_err());
        verify_http(&directory)?;
        println!("LOCALWAVE_HTTP_OK");
        verify_keychain()
    })();
    std::fs::remove_dir_all(directory)?;
    result
}

fn main() -> io::Result<()> {
    assert!(lw_apple_sys::require_worker_thread().is_err());
    extern "C" fn wake() {}
    assert!(
        lw_apple_sys::session::Session::open(wake)?
            .activate()
            .is_err()
    );
    assert_eq!(lw_apple_sys::session::verify_notifications(), 0);
    assert_eq!(
        media::verify_callbacks(),
        0,
        "native media queue/artwork qualification"
    );
    std::thread::spawn(worker)
        .join()
        .expect("native service worker panicked")?;
    println!(
        "LOCALWAVE_NATIVE_SERVICES_OK platform={} media_callbacks=ok artwork_pixels=ok bookmark_roundtrip=ok audio_session_activation=ok audio_notifications=ok http=ok keychain_roundtrip=ok",
        std::env::consts::OS
    );
    Ok(())
}
