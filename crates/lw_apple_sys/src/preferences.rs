//! Native Preferences setters and the recursive cache guard own protection generation changes.
//! file_path preserves /var versus /private/var spelling while normalizing dot components, because
//! source-root identity must match indexed-child parent keys.
//!
//! Native preference and sandbox locations; construct and use on the library worker.
use std::ffi::{CStr, CString, c_char, c_void};
use std::io;
use std::marker::PhantomData;
use std::path::PathBuf;
use std::ptr;
use std::rc::Rc;

#[repr(C)]
#[derive(Default)]
struct Bytes {
    data: *mut u8,
    len: usize,
}
unsafe extern "C" {
    #[cfg(target_os = "linux")]
    fn lw_preferences_save_failed(raw: *mut c_void) -> i32;
    fn lw_preferences_open(suite: *const c_char) -> *mut c_void;
    fn lw_preferences_set_no_network(raw: *mut c_void, disabled: i32);
    fn lw_preferences_no_network(raw: *mut c_void) -> i32;
    fn lw_cache_lock();
    fn lw_cache_unlock();
    fn lw_cache_generation() -> u64;
    fn lw_preferences_cache_snapshot(raw: *mut c_void) -> *mut c_void;
    fn lw_preferences_cache_owner_protected(raw: *mut c_void, song: i64) -> i32;
    fn lw_preferences_cache_path_protected(raw: *mut c_void, path: *const c_char) -> i32;
    fn lw_preferences_cache_limit(raw: *mut c_void) -> u64;
    fn lw_preferences_set_cache_limit(raw: *mut c_void, gigabytes: i64);
    fn lw_preferences_set_cache_protection(
        raw: *mut c_void,
        song: i64,
        active: *const c_char,
        queued: *const *const c_char,
        count: usize,
    );
    fn lw_preferences_bookmark(raw: *mut c_void, hash: i64, bytes: *mut Bytes) -> i32;
    fn lw_preferences_set_bookmark(raw: *mut c_void, hash: i64, data: *const u8, len: usize);
    fn lw_preferences_release(raw: *mut c_void);
    fn lw_preferences_import_snapshot(raw: *mut c_void) -> *mut c_void;
    fn lw_preferences_pinned(raw: *mut c_void, song: i64) -> i32;
    fn lw_preferences_cache_matches(
        raw: *mut c_void,
        song: i64,
        path: *const c_char,
        modified: f64,
        size: i64,
    ) -> i32;
    fn lw_preferences_set_pins(raw: *mut c_void, songs: *const i64, count: usize, pinned: i32);
    fn lw_preferences_set_cache_version(
        raw: *mut c_void,
        song: i64,
        path: *const c_char,
        modified: f64,
        size: i64,
    );
    fn lw_app_path(slot: u32) -> *mut c_char;
    #[cfg(not(target_os = "linux"))]
    fn lw_bundle_version() -> *mut c_char;
    fn lw_file_path(value: *const c_char) -> *mut c_char;
    fn lw_free_string(value: *mut c_char);
}

fn string(value: &str) -> io::Result<CString> {
    CString::new(value).map_err(|_| io::Error::other("Preference or path contains NUL"))
}
fn path(raw: *mut c_char) -> io::Result<PathBuf> {
    if raw.is_null() {
        return Err(io::Error::other("Expected an absolute local file location"));
    }
    let result = unsafe { CStr::from_ptr(raw) }
        .to_str()
        .map(PathBuf::from)
        .map_err(io::Error::other);
    unsafe { lw_free_string(raw) };
    result
}

#[cfg(target_os = "linux")]
pub fn bundle_version() -> Option<String> {
    Some(env!("CARGO_PKG_VERSION").into())
}

#[cfg(not(target_os = "linux"))]
pub fn bundle_version() -> Option<String> {
    let raw = unsafe { lw_bundle_version() };
    if raw.is_null() {
        return None;
    }
    let version = unsafe { CStr::from_ptr(raw) }
        .to_str()
        .ok()
        .map(str::to_owned);
    unsafe { lw_free_string(raw) };
    version
}

pub fn file_path(value: &str) -> io::Result<PathBuf> {
    path(unsafe { lw_file_path(string(value)?.as_ptr()) })
}

pub struct Preferences {
    raw: *mut c_void,
    _thread: PhantomData<Rc<()>>,
}
impl Preferences {
    pub(crate) fn from_raw(raw: *mut c_void) -> io::Result<Self> {
        if raw.is_null() {
            return Err(io::Error::other("Could not open native preferences"));
        }
        Ok(Self {
            raw,
            _thread: PhantomData,
        })
    }
    pub fn cache_guard(&self) -> CacheGuard<'_> {
        unsafe { lw_cache_lock() };
        CacheGuard {
            _owner: PhantomData,
        }
    }
    /// Cache protection writers use these setters so generation changes invalidate retained snapshots.
    pub fn cache_protection(&self) -> CacheProtection {
        let _guard = self.cache_guard();
        CacheProtection {
            raw: unsafe { lw_preferences_cache_snapshot(self.raw) },
            generation: unsafe { lw_cache_generation() },
            _thread: PhantomData,
        }
    }
    pub fn set_cache_limit(&self, gigabytes: i64) -> io::Result<()> {
        if ![2, 4, 8, 16, 32].contains(&gigabytes) {
            return Err(io::Error::other("Unsupported offline cache limit"));
        }
        let _guard = self.cache_guard();
        unsafe { lw_preferences_set_cache_limit(self.raw, gigabytes) };
        self.saved()
    }
    pub fn set_cache_protection(
        &self,
        active_song: Option<i64>,
        active_path: Option<&std::path::Path>,
        queued_paths: &[PathBuf],
    ) -> io::Result<()> {
        let canonical = |path: &std::path::Path| {
            let path = path.canonicalize()?;
            string(
                path.to_str()
                    .ok_or_else(|| io::Error::other("Cache path is not UTF-8"))?,
            )
        };
        let active = active_path.map(canonical).transpose()?;
        let queued = queued_paths
            .iter()
            .map(|path| canonical(path))
            .collect::<io::Result<Vec<_>>>()?;
        let pointers: Vec<_> = queued.iter().map(|path| path.as_ptr()).collect();
        let _guard = self.cache_guard();
        unsafe {
            lw_preferences_set_cache_protection(
                self.raw,
                active_song.unwrap_or(-1),
                active.as_ref().map_or(ptr::null(), |path| path.as_ptr()),
                pointers.as_ptr(),
                pointers.len(),
            )
        };
        self.saved()
    }
    pub(crate) fn saved(&self) -> io::Result<()> {
        #[cfg(target_os = "linux")]
        if unsafe { lw_preferences_save_failed(self.raw) } != 0 {
            return Err(io::Error::other("Could not save LocalWave preferences"));
        }
        Ok(())
    }
    pub(crate) fn raw(&self) -> *mut c_void {
        self.raw
    }
    pub fn set_no_network(&self, disabled: bool) {
        unsafe { lw_preferences_set_no_network(self.raw, disabled as i32) };
    }
    pub fn no_network(&self) -> bool {
        unsafe { lw_preferences_no_network(self.raw) != 0 }
    }
    pub fn import_snapshot(&self) -> ImportPreferences {
        let _guard = self.cache_guard();
        ImportPreferences {
            raw: unsafe { lw_preferences_import_snapshot(self.raw) },
            _thread: PhantomData,
        }
    }
    pub fn set_pinned(&self, song_id: i64, pinned: bool) {
        self.set_pins(&[song_id], pinned);
    }
    pub fn set_pins(&self, songs: &[i64], pinned: bool) {
        let _ = self.try_set_pins(songs, pinned);
    }
    pub fn try_set_pins(&self, songs: &[i64], pinned: bool) -> io::Result<()> {
        if songs.is_empty() {
            return Ok(());
        }
        let _guard = self.cache_guard();
        unsafe { lw_preferences_set_pins(self.raw, songs.as_ptr(), songs.len(), pinned as i32) };
        self.saved()
    }
    pub fn set_cache_version(
        &self,
        song_id: i64,
        cache: Option<&std::path::Path>,
        modified: Option<f64>,
        size: Option<i64>,
    ) -> io::Result<()> {
        if modified.is_some_and(|date| !date.is_finite()) || size.is_some_and(|size| size < 0) {
            return Err(io::Error::other("Invalid cached source version"));
        }
        let cache = cache
            .map(|path| {
                let path = path.canonicalize()?;
                string(
                    path.to_str()
                        .ok_or_else(|| io::Error::other("Cache path is not UTF-8"))?,
                )
            })
            .transpose()?;
        let _guard = self.cache_guard();
        unsafe {
            lw_preferences_set_cache_version(
                self.raw,
                song_id,
                cache.as_ref().map_or(ptr::null(), |path| path.as_ptr()),
                modified.unwrap_or(f64::NAN),
                size.unwrap_or(-1),
            )
        };
        self.saved()
    }
    /// None selects the shipping app's standard defaults; tests use an isolated suite.
    pub fn open(suite: Option<&str>) -> io::Result<Self> {
        if suite.is_some_and(str::is_empty) {
            return Err(io::Error::other("Preference suite must not be empty"));
        }
        let suite = suite.map(string).transpose()?;
        let raw = unsafe {
            lw_preferences_open(suite.as_ref().map_or(ptr::null(), |value| value.as_ptr()))
        };
        if raw.is_null() {
            return Err(io::Error::other("Could not open native preferences"));
        }
        Ok(Self {
            raw,
            _thread: PhantomData,
        })
    }
    pub fn bookmark(&self, path_hash: i64) -> io::Result<Option<Vec<u8>>> {
        let mut bytes = Bytes::default();
        match unsafe { lw_preferences_bookmark(self.raw, path_hash, &mut bytes) } {
            0 => Ok(None),
            1 => {
                let data = unsafe { std::slice::from_raw_parts(bytes.data, bytes.len) }.to_vec();
                unsafe { lw_free_string(bytes.data.cast()) };
                Ok(Some(data))
            }
            _ => Err(io::Error::other("Native bookmark exceeds its memory limit")),
        }
    }
    pub fn set_bookmark(&self, path_hash: i64, bookmark: Option<&[u8]>) -> io::Result<()> {
        if bookmark.is_some_and(|data| data.len() > 64 * 1024 * 1024) {
            return Err(io::Error::other("Bookmark exceeds its memory limit"));
        }
        let (data, len) = bookmark.map_or((ptr::null(), 0), |data| (data.as_ptr(), data.len()));
        unsafe { lw_preferences_set_bookmark(self.raw, path_hash, data, len) };
        self.saved()
    }
}
impl Drop for Preferences {
    fn drop(&mut self) {
        unsafe { lw_preferences_release(self.raw) };
    }
}

pub struct CacheGuard<'a> {
    _owner: PhantomData<&'a Preferences>,
}
impl Drop for CacheGuard<'_> {
    fn drop(&mut self) {
        unsafe { lw_cache_unlock() };
    }
}
pub struct CacheProtection {
    raw: *mut c_void,
    generation: u64,
    _thread: PhantomData<Rc<()>>,
}
impl CacheProtection {
    /// Hold cache_guard while checking this and deleting a file.
    pub fn is_current(&self) -> bool {
        self.generation == unsafe { lw_cache_generation() }
    }
    pub fn owner_protected(&self, song: i64) -> bool {
        unsafe { lw_preferences_cache_owner_protected(self.raw, song) != 0 }
    }
    pub fn path_protected(&self, path: &std::path::Path) -> io::Result<bool> {
        let path = string(
            path.to_str()
                .ok_or_else(|| io::Error::other("Cache path is not UTF-8"))?,
        )?;
        Ok(unsafe { lw_preferences_cache_path_protected(self.raw, path.as_ptr()) != 0 })
    }
    pub fn limit_bytes(&self) -> u64 {
        unsafe { lw_preferences_cache_limit(self.raw) }
    }
}
impl Drop for CacheProtection {
    fn drop(&mut self) {
        unsafe { lw_preferences_release(self.raw) };
    }
}

/// One consistent preference view for an import; dictionary and pin lookups are constant-time.
pub struct ImportPreferences {
    raw: *mut c_void,
    _thread: PhantomData<Rc<()>>,
}
impl ImportPreferences {
    pub fn pinned(&self, song_id: i64) -> bool {
        unsafe { lw_preferences_pinned(self.raw, song_id) != 0 }
    }
    pub fn cache_matches(
        &self,
        song_id: i64,
        cache: &std::path::Path,
        modified: Option<f64>,
        size: Option<i64>,
    ) -> io::Result<Option<bool>> {
        let cache = match cache.canonicalize() {
            Ok(path) => path,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let cache = string(
            cache
                .to_str()
                .ok_or_else(|| io::Error::other("Cache path is not UTF-8"))?,
        )?;
        Ok(
            match unsafe {
                lw_preferences_cache_matches(
                    self.raw,
                    song_id,
                    cache.as_ptr(),
                    modified.unwrap_or(f64::NAN),
                    size.unwrap_or(-1),
                )
            } {
                -1 => None,
                value => Some(value != 0),
            },
        )
    }
}
impl Drop for ImportPreferences {
    fn drop(&mut self) {
        unsafe { lw_preferences_release(self.raw) };
    }
}

pub struct AppPaths {
    pub documents: PathBuf,
    pub caches: PathBuf,
    pub temporary: PathBuf,
    pub test_database: Option<PathBuf>,
}
impl AppPaths {
    pub fn load() -> io::Result<Self> {
        let documents = path(unsafe { lw_app_path(0) })?;
        let caches = path(unsafe { lw_app_path(1) })?;
        let temporary = path(unsafe { lw_app_path(2) })?;
        let test = unsafe { lw_app_path(3) };
        Ok(Self {
            documents,
            caches,
            temporary,
            test_database: if test.is_null() {
                None
            } else {
                Some(path(test)?)
            },
        })
    }
    /// The main bundle's resources (`Contents/Resources` on macOS, the bundle root on iOS); an unbundled binary's directory.
    pub fn resources() -> io::Result<PathBuf> {
        path(unsafe { lw_app_path(5) })
    }
    pub fn generated(&self) -> Vec<PathBuf> {
        let mut paths = vec![
            self.documents.join("CoverArt"),
            self.temporary.join("LocalWave Share"),
        ];
        if cfg!(target_os = "ios") {
            paths.push(self.documents.join("Music"));
        }
        for database in [
            Some(self.documents.join("musicApp29.sqlite")),
            Some(self.caches.join("waveforms.sqlite")),
            Some(self.caches.join("LocalWave/waveforms.sqlite")),
            self.test_database.clone(),
        ]
        .into_iter()
        .flatten()
        {
            paths.push(PathBuf::from(format!("{}-wal", database.display())));
            paths.push(PathBuf::from(format!("{}-shm", database.display())));
            paths.push(database);
        }
        paths
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_bookmarks_persist_across_handles_and_file_locations_are_strict() {
        let suite = format!(
            "com.olegpustovit.localwave.rust-test-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        );
        let preferences = Preferences::open(Some(&suite)).unwrap();
        preferences.set_bookmark(12, Some(&[0, 1, 0, 255])).unwrap();
        let second = Preferences::open(Some(&suite)).unwrap();
        assert_eq!(second.bookmark(12).unwrap(), Some(vec![0, 1, 0, 255]));
        second.set_bookmark(12, Some(&[])).unwrap();
        assert_eq!(preferences.bookmark(12).unwrap(), Some(vec![]));
        second.set_bookmark(12, None).unwrap();
        assert_eq!(preferences.bookmark(12).unwrap(), None);
        let cache = std::env::current_exe().unwrap().canonicalize().unwrap();
        assert_eq!(
            preferences.cache_protection().limit_bytes(),
            8 * 1_073_741_824
        );
        preferences.set_cache_limit(2).unwrap();
        assert_eq!(
            preferences.cache_protection().limit_bytes(),
            2 * 1_073_741_824
        );
        assert!(preferences.set_cache_limit(3).is_err());
        {
            let _guard = preferences.cache_guard();
            preferences
                .set_cache_protection(Some(43), Some(&cache), &[])
                .unwrap();
            let protection = preferences.cache_protection();
            assert!(protection.owner_protected(43));
            assert!(!protection.owner_protected(44));
            assert!(protection.path_protected(&cache).unwrap());
            preferences.set_cache_protection(None, None, &[]).unwrap();
            assert!(!protection.is_current());
            assert!(
                !preferences
                    .cache_protection()
                    .path_protected(&cache)
                    .unwrap()
            );
        }
        preferences.set_cache_limit(8).unwrap();
        preferences.set_pinned(42, true);
        preferences
            .set_cache_version(42, Some(&cache), Some(10.25), Some(12))
            .unwrap();
        let snapshot = preferences.import_snapshot();
        assert!(snapshot.pinned(42));
        assert_eq!(
            snapshot
                .cache_matches(42, &cache, Some(10.25), Some(12))
                .unwrap(),
            Some(true)
        );
        assert_eq!(
            snapshot
                .cache_matches(42, &cache, Some(10.5), Some(12))
                .unwrap(),
            Some(false)
        );
        assert_eq!(
            snapshot.cache_matches(42, &cache, None, Some(12)).unwrap(),
            Some(false)
        );
        assert_eq!(
            snapshot
                .cache_matches(42, std::path::Path::new("/other"), Some(10.25), Some(12))
                .unwrap(),
            None
        );
        preferences.set_pinned(42, false);
        preferences.set_cache_version(42, None, None, None).unwrap();
        assert!(snapshot.pinned(42));
        let fresh = preferences.import_snapshot();
        assert!(!fresh.pinned(42));
        assert_eq!(
            fresh
                .cache_matches(42, &cache, Some(10.25), Some(12))
                .unwrap(),
            None
        );
        assert_eq!(
            file_path(" file:///Music/Album%20One/../song.flac ").unwrap(),
            PathBuf::from("/Music/song.flac")
        );
        assert_eq!(
            file_path("/Music/Album One").unwrap(),
            PathBuf::from("/Music/Album One")
        );
        for spelling in ["/var/tmp/Added Files", "/private/var/tmp/Added Files"] {
            let parsed = file_path(spelling).unwrap();
            assert_eq!(parsed, PathBuf::from(spelling));
            assert_eq!(
                crate::normalized_file_url(parsed.to_str().unwrap()).unwrap(),
                crate::normalized_file_url(spelling).unwrap()
            );
        }
        for invalid in [
            "",
            "relative/path",
            "https://example.com/song.mp3",
            "file://remote/Music",
            "file:///Music?x",
            "file:///Music#x",
            "file:///Music/%00",
            "/bad\0path",
        ] {
            assert!(file_path(invalid).is_err(), "{invalid:?}");
        }
        let paths = AppPaths::load().unwrap();
        assert!(
            paths.documents.is_absolute()
                && paths.caches.is_absolute()
                && paths.temporary.is_absolute()
        );
        let generated = paths.generated();
        assert!(generated.contains(&paths.documents.join("musicApp29.sqlite-wal")));
        assert!(generated.contains(&paths.documents.join("CoverArt")));
        assert!(generated.contains(&paths.caches.join("LocalWave/waveforms.sqlite")));
        assert!(generated.contains(&paths.caches.join("LocalWave/waveforms.sqlite-wal")));
        assert!(generated.contains(&paths.caches.join("LocalWave/waveforms.sqlite-shm")));
        assert!(!generated.contains(&paths.documents.join("Music")));
    }
    #[test]
    fn bulk_pins_preserve_swift_keys_and_advance_protection_once_per_selection() {
        let preferences = Preferences::open(Some(&format!(
            "com.olegpustovit.localwave.bulk-pins-{}",
            std::process::id()
        )))
        .unwrap();
        let ids = (1..=1001).collect::<Vec<_>>();
        preferences.set_pins(&ids, false);
        let before = preferences.import_snapshot();
        let protection = preferences.cache_protection();
        preferences.set_pins(&ids, true);
        assert!(!protection.is_current());
        assert_eq!(
            preferences.cache_protection().generation,
            protection.generation.wrapping_add(1),
            "one protection generation for the entire selection"
        );
        let pinned = preferences.import_snapshot();
        assert!(
            ids.iter()
                .all(|id| pinned.pinned(*id) && !before.pinned(*id))
        );
        let protection = preferences.cache_protection();
        preferences.set_pins(&[], false);
        assert!(protection.is_current());
        preferences.set_pins(&[1, 1, 1001], false);
        let after = preferences.import_snapshot();
        assert!(!after.pinned(1) && !after.pinned(1001) && after.pinned(2));
        assert!(
            pinned.pinned(1),
            "retained snapshots keep the original pin generation"
        );
        preferences.set_pins(&ids, false);
    }
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn concurrent_profile_updates_preserve_history_and_reject_corrupt_storage() {
    const CHILD: &str = "LW_TEST_PRIVATE_CONFIG";
    if let Some(dir) = std::env::var_os(CHILD) {
        assert_eq!(std::env::var_os("XDG_CONFIG_HOME"), Some(dir.clone()));
        let owner = Preferences::open(None).unwrap();
        let mut writers = Vec::new();
        for _ in 0..4 {
            writers.push(std::thread::spawn(|| {
                let other = Preferences::open(None).unwrap();
                for _ in 0..4 {
                    other.record_playback(42, 10.0).unwrap();
                }
            }));
        }
        for writer in writers {
            writer.join().unwrap();
        }
        assert_eq!(owner.history().get(42).plays, 16);
        let path = PathBuf::from(dir).join("localwave/standard.gv");
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let other = Preferences::open(None).unwrap();
        owner.set_cache_limit(4).unwrap();
        let file = std::fs::File::open(&path).unwrap();
        owner.set_cache_limit(4).unwrap();
        assert_eq!(
            file.metadata().unwrap().ino(),
            path.metadata().unwrap().ino()
        );
        let protections = other.cache_protection();
        let parent = path.parent().unwrap();
        std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o500)).unwrap();
        assert!(owner.set_cache_limit(8).is_err());
        assert!(owner.set_bookmark(1, Some(b"new")).is_err());
        assert!(owner.set_cache_version(1, Some(&path), None, None).is_err());
        assert!(owner.save_player(&[1], 0, None, None).is_err());
        assert!(owner.save_player_volume(0.5).is_err());
        assert!(owner.save_player_index(1).is_err());
        assert!(owner.save_settings(&owner.load_settings()).is_err());
        assert!(owner.record_playback(42, 11.0).is_err());
        assert!(owner.try_set_pins(&[42], true).is_err());
        assert!(owner.set_cache_protection(Some(42), None, &[]).is_err());
        assert!(!protections.is_current());
        assert!(other.cache_protection().owner_protected(42));
        assert!(other.cache_protection().path_protected(&path).unwrap());
        std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700)).unwrap();
        owner.set_cache_protection(None, None, &[]).unwrap();
        assert!(!other.cache_protection().owner_protected(42));
        std::fs::write(&path, b"corrupt").unwrap();
        assert!(Preferences::open(None).is_err());
        owner.set_no_network(true);
        assert_eq!(std::fs::read(path).unwrap(), b"corrupt");
        return;
    }
    let dir = std::env::temp_dir().join(format!("lw-profile-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("concurrent_profile_updates_preserve_history_and_reject_corrupt_storage")
        .env(CHILD, &dir)
        .env("XDG_CONFIG_HOME", &dir)
        .status()
        .unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    assert!(status.success());
}
