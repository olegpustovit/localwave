//! Server credentials, managed downloads and coordinated backup on the library worker.
use super::{Remote, Server, SyncSummary, backup_candidates, backup_path, object, response, sync};
use crate::json::Json;
use crate::library::{LibraryWorker, check, db, text};
use lw_apple_sys::{audio, copy, http, keychain};
use lw_core::{Song, Source};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SERVICE: &str = "app.localwave.subsonic";
const MAX_JSON: usize = 32 * 1024 * 1024;

struct HttpRemote<'a> {
    cancelled: &'a AtomicBool,
    deadline: Option<Instant>,
}

impl Remote for HttpRemote<'_> {
    fn get(&mut self, url: &str) -> io::Result<Vec<u8>> {
        match self.deadline {
            Some(deadline) => http::get_until(url, MAX_JSON, self.cancelled, deadline),
            None => http::get(url, MAX_JSON, self.cancelled),
        }
    }
}

pub(in crate::library) type Download<'a> =
    dyn FnMut(&Source, &str, &Path, &AtomicBool, &mut dyn FnMut(u64)) -> io::Result<u64> + 'a;

pub(in crate::library) fn delete_password(id: i64) -> io::Result<()> {
    keychain::delete(SERVICE, &id.to_string())
}

pub(in crate::library) fn download(
    source: &Source,
    remote_id: &str,
    destination: &Path,
    cancelled: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> io::Result<u64> {
    let server = load_server(source)?;
    let url = server.url("download", &[("id", remote_id)], &Server::salt()?);
    http::download(&url, destination, cancelled, progress)
}

fn load_server(source: &Source) -> io::Result<Server> {
    let id = server_id(source)?;
    let password = keychain::load(SERVICE, &id.to_string())?.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "Server password is missing; add the server again",
        )
    })?;
    Server::from_source(&source.dir_path, password)
}

fn server_id(source: &Source) -> io::Result<i64> {
    source
        .id
        .filter(|_| source.source_type.as_deref() == Some("subsonic"))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "Expected a saved server source",
            )
        })
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

#[derive(Debug, Default)]
pub struct BackupSummary {
    pub copied: usize,
    pub skipped: usize,
    pub scan_timed_out: bool,
}

impl LibraryWorker {
    pub fn add_server(
        &mut self,
        expected_user: i64,
        url: &str,
        username: &str,
        password: String,
        cancelled: &AtomicBool,
    ) -> io::Result<Source> {
        let server = Server::new(url, username, password)?;
        let mut remote = HttpRemote {
            cancelled,
            deadline: None,
        };
        self.add_server_with(
            expected_user,
            &server,
            cancelled,
            &mut remote,
            |worker, user| worker.current_source_user(user).map(drop),
            |id, password| keychain::store(SERVICE, &id.to_string(), password),
        )
    }

    fn add_server_with(
        &mut self,
        expected_user: i64,
        server: &Server,
        cancelled: &AtomicBool,
        remote: &mut dyn Remote,
        mut validate_account: impl FnMut(&mut Self, i64) -> io::Result<()>,
        store: impl FnOnce(i64, &str) -> io::Result<()>,
    ) -> io::Result<Source> {
        check(cancelled)?;
        if self.preferences.no_network() {
            return Err(io::ErrorKind::NotConnected.into());
        }
        response(server, remote, "ping", &[])?;
        check(cancelled)?;
        validate_account(self, expected_user)?;
        check(cancelled)?;
        let (source, created) = self
            .repository
            .register_remote_source(expected_user, &server.source_dir(), now())
            .map_err(db)?;
        let id = server_id(&source)?;
        if let Err(error) = store(id, &server.password) {
            if created {
                self.repository
                    .delete_source_with_locations(&source, &[])
                    .map_err(db)?;
            }
            return Err(error);
        }
        let source = self
            .repository
            .set_current_source(expected_user, id)
            .map_err(db)?;
        sync(
            &mut self.repository,
            &source,
            server,
            remote,
            cancelled,
            now(),
            &mut |_| {},
        )?;
        self.repository
            .source(id)
            .map_err(db)?
            .ok_or_else(|| io::Error::other("This server source was removed"))
    }

    pub fn sync_server(
        &mut self,
        source: &Source,
        cancelled: &AtomicBool,
        progress: &mut dyn FnMut(usize),
    ) -> io::Result<SyncSummary> {
        check(cancelled)?;
        if self.preferences.no_network() {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let source = self.owned_source(source.user_id, server_id(source)?)?;
        let server = load_server(&source)?;
        let mut remote = HttpRemote {
            cancelled,
            deadline: None,
        };
        sync(
            &mut self.repository,
            &source,
            &server,
            &mut remote,
            cancelled,
            now(),
            progress,
        )
    }

    pub fn backup_server(
        &mut self,
        source: &Source,
        destination_root: &Path,
        cancelled: &AtomicBool,
        progress: &mut dyn FnMut(usize),
    ) -> io::Result<BackupSummary> {
        check(cancelled)?;
        if self.preferences.no_network() {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let source = self.owned_source(source.user_id, server_id(source)?)?;
        let server = load_server(&source)?;
        let mut summary =
            self.copy_server_candidates(&source, destination_root, cancelled, progress)?;
        let deadline = Instant::now() + Duration::from_secs(120);
        let mut remote = HttpRemote {
            cancelled,
            deadline: Some(deadline),
        };
        summary.scan_timed_out = !wait_for_scan(&server, &mut remote, cancelled, || {
            let remaining = deadline.saturating_duration_since(Instant::now());
            std::thread::sleep(remaining.min(Duration::from_millis(250)));
            Instant::now() < deadline
        })?;
        if !summary.scan_timed_out {
            remote.deadline = None;
            sync(
                &mut self.repository,
                &source,
                &server,
                &mut remote,
                cancelled,
                now(),
                &mut |_| {},
            )?;
        }
        Ok(summary)
    }

    fn copy_server_candidates(
        &mut self,
        source: &Source,
        destination_root: &Path,
        cancelled: &AtomicBool,
        progress: &mut dyn FnMut(usize),
    ) -> io::Result<BackupSummary> {
        let root = destination_root.canonicalize()?;
        if !root.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotADirectory,
                "Expected a backup folder",
            ));
        }
        let mut summary = BackupSummary::default();
        for (index, song) in backup_candidates(&self.repository, server_id(source)?)?
            .into_iter()
            .enumerate()
        {
            check(cancelled)?;
            let original = self.backup_original(&song)?;
            let name = original
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(|| io::Error::other("Backup file name is not UTF-8"))?;
            let relative = backup_path(&song, name);
            let mut directory = root.clone();
            for name in relative.parent().unwrap().iter() {
                directory.push(name);
                match fs::create_dir(&directory) {
                    Ok(()) => {}
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                    Err(error) => return Err(error),
                }
                if !directory.symlink_metadata()?.file_type().is_dir() {
                    return Err(io::Error::other(
                        "Backup path must contain real directories",
                    ));
                }
            }
            let destination = directory.join(relative.file_name().unwrap());
            let copied = match destination.symlink_metadata() {
                Ok(_) => false,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    copy::copy_to(&original, &destination, &self.preferences, cancelled)?.is_some()
                }
                Err(error) => return Err(error),
            };
            summary.copied += usize::from(copied);
            summary.skipped += usize::from(!copied);
            progress(index + 1);
        }
        check(cancelled)?;
        Ok(summary)
    }

    fn backup_original(&mut self, song: &Song) -> io::Result<PathBuf> {
        if let Some(path) = song.local_file_path.as_deref() {
            let path = Path::new(path);
            let added = self.paths.documents.canonicalize()?.join("Added Files");
            let relative = path
                .strip_prefix("Added Files")
                .or_else(|_| path.strip_prefix(&added));
            if let Ok(relative) = relative {
                let original = lw_core::file_access::source_file(&added, text(relative)?)?;
                if added.symlink_metadata()?.file_type().is_dir() && original.is_file() {
                    return Ok(original);
                }
            }
        }
        if let (Some(source), Some(relative)) = (song.source_id, song.relative_path.as_deref()) {
            return self.source_file(source, relative, now());
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            "Original song file is unavailable",
        ))
    }
}

fn wait_for_scan(
    server: &Server,
    remote: &mut dyn Remote,
    cancelled: &AtomicBool,
    mut wait: impl FnMut() -> bool,
) -> io::Result<bool> {
    let result = (|| {
        check(cancelled)?;
        response(server, remote, "startScan", &[])?;
        loop {
            check(cancelled)?;
            let status = response(server, remote, "getScanStatus", &[])?;
            match object(&status, "scanStatus")?.get("scanning") {
                Some(Json::Bool(false)) => return Ok(true),
                Some(Json::Bool(true)) if wait() => {}
                Some(Json::Bool(true)) => return Ok(false),
                _ => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Missing Subsonic scan state",
                    ));
                }
            }
        }
    })();
    check(cancelled)?;
    match result {
        Err(error) if error.kind() == io::ErrorKind::TimedOut => Ok(false),
        other => other,
    }
}

pub(in crate::library) fn download_to_cache(
    source: &Source,
    remote_id: &str,
    extension: &str,
    directory: &Path,
    cancelled: &AtomicBool,
    progress: &mut dyn FnMut(u64),
    download: &mut Download<'_>,
) -> io::Result<copy::CopiedFile> {
    check(cancelled)?;
    if remote_id.is_empty()
        || !remote_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        || !extension.bytes().all(|b| b.is_ascii_alphanumeric())
        || !lw_core::models::supports_audio(&format!("x.{extension}"))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid remote audio filename",
        ));
    }
    fs::create_dir_all(directory)?;
    let reservation = |path: &Path| {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
    };
    let mut path = directory.join(format!("{remote_id}.{extension}"));
    match reservation(&path) {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            path = directory.join(format!("{remote_id}-{}.{extension}", Server::salt()?));
            reservation(&path)?;
        }
        Err(error) => return Err(error),
    }
    let result = (|| {
        let size = download(source, remote_id, &path, cancelled, progress)?;
        check(cancelled)?;
        let info = audio::probe(&path, true)?;
        if size == 0 || info.size != i64::try_from(size).ok() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Incomplete server audio download",
            ));
        }
        Ok(copy::CopiedFile {
            path: path.clone(),
            modified: info.modified,
            size: info.size,
        })
    })();
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use lw_apple_sys::preferences::{AppPaths, Preferences};
    use std::collections::VecDeque;

    const OK: &str = r#"{"subsonic-response":{"status":"ok"}}"#;
    const FAILED: &str = r#"{"subsonic-response":{"status":"failed","error":{"code":40,"message":"Wrong password"}}}"#;
    const SCANNING: &str =
        r#"{"subsonic-response":{"status":"ok","scanStatus":{"scanning":true}}}"#;
    const IDLE: &str = r#"{"subsonic-response":{"status":"ok","scanStatus":{"scanning":false}}}"#;
    const PAGE: &str = r#"{"subsonic-response":{"status":"ok","searchResult3":{"song":[{"id":"existing","title":"Present","suffix":"flac"},{"id":"serverOnly","title":"Server only","suffix":"flac"}]}}}"#;

    struct Stub(VecDeque<&'static str>);
    impl Remote for Stub {
        fn get(&mut self, _: &str) -> io::Result<Vec<u8>> {
            Ok(self
                .0
                .pop_front()
                .expect("Unexpected remote request")
                .as_bytes()
                .to_vec())
        }
    }

    struct Fixture(PathBuf, LibraryWorker);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn fixture(name: &str) -> Fixture {
        let root = std::env::temp_dir().join(format!("lw-server-{name}-{}", std::process::id()));
        let documents = root.join("Documents");
        fs::create_dir_all(documents.join("Added Files")).unwrap();
        let worker = LibraryWorker::open(
            &root.join("library.sqlite"),
            Preferences::open(Some(&format!("lw-server-{name}-{}", std::process::id()))).unwrap(),
            AppPaths {
                documents,
                caches: root.join("Caches"),
                temporary: root.join("tmp"),
                test_database: None,
            },
            crate::library::headless_table_styles(),
        )
        .unwrap();
        Fixture(root, worker)
    }

    #[test]
    fn server_registration_checks_ping_before_writes_and_rolls_back_keychain_failure() {
        let mut fixture = fixture("register");
        let worker = &mut fixture.1;
        let user = worker.repository.get_or_create_user(-1).unwrap().id;
        let server = Server::new("https://example.test/", "music", "password".into()).unwrap();
        let cancelled = AtomicBool::new(false);
        let error = worker
            .add_server_with(
                user,
                &server,
                &cancelled,
                &mut Stub([FAILED].into()),
                |_, _| panic!("Account checked before ping"),
                |_, _| panic!("Password stored before ping"),
            )
            .unwrap_err();
        assert_eq!(error.to_string(), "Subsonic error 40: Wrong password");
        assert!(worker.repository.sources(user).unwrap().is_empty());
        let error = worker
            .add_server_with(
                user,
                &server,
                &cancelled,
                &mut Stub([OK].into()),
                |_, _| Ok(()),
                |_, _| Err(io::Error::other("Keychain unavailable")),
            )
            .unwrap_err();
        assert_eq!(error.to_string(), "Keychain unavailable");
        assert!(worker.repository.sources(user).unwrap().is_empty());
        let add = |worker: &mut LibraryWorker| {
            worker
                .add_server_with(
                    user,
                    &server,
                    &cancelled,
                    &mut Stub([OK, OK, IDLE, PAGE].into()),
                    |_, _| Ok(()),
                    |id, password| {
                        assert!(id > 0);
                        assert_eq!(password, "password");
                        Ok(())
                    },
                )
                .unwrap()
        };
        let first = add(worker);
        assert_eq!(first.dir_path, "https://music@example.test/");
        assert!(first.is_current);
        assert_eq!(first.total_paths, Some(2));
        assert_eq!(add(worker).id, first.id);
        assert_eq!(worker.repository.sources(user).unwrap().len(), 1);
    }

    #[test]
    fn backup_copies_only_candidates_skips_existing_targets_and_rejects_symlink_directories() {
        let mut fixture = fixture("backup");
        let root = fixture.0.join("Share");
        fs::create_dir(&root).unwrap();
        let worker = &mut fixture.1;
        let server = Server::new("https://example.test/", "music", "password".into()).unwrap();
        let user = worker.repository.get_or_create_user(-1).unwrap().id;
        let (source, _) = worker
            .repository
            .register_remote_source(user, &server.source_dir(), 1.0)
            .unwrap();
        for (title, filename) in [
            ("Present", "present.flac"),
            ("Missing", "CON.flac"),
            ("Collision", "same.flac"),
        ] {
            let path = Path::new("Added Files").join(filename);
            fs::write(worker.paths.documents.join(&path), filename).unwrap();
            worker
                .repository
                .upsert_song(
                    &Song {
                        song_key: lw_core::song_key("", title, ""),
                        title: title.into(),
                        local_file_path: Some(text(&path).unwrap().into()),
                        ..Song::default()
                    },
                    1.0,
                )
                .unwrap();
        }
        let cancelled = AtomicBool::new(false);
        sync(
            &mut worker.repository,
            &source,
            &server,
            &mut Stub([OK, IDLE, PAGE].into()),
            &cancelled,
            1.0,
            &mut |_| {},
        )
        .unwrap();
        let destination = root.join("Unknown Artist/Unknown Album");
        fs::create_dir_all(&destination).unwrap();
        fs::write(destination.join("same.flac"), b"already backed up").unwrap();
        let summary = worker
            .copy_server_candidates(&source, &root, &cancelled, &mut |_| {})
            .unwrap();
        assert_eq!((summary.copied, summary.skipped), (1, 1));
        assert_eq!(
            fs::read(destination.join("CON_.flac")).unwrap(),
            b"CON.flac"
        );
        assert_eq!(
            fs::read(destination.join("same.flac")).unwrap(),
            b"already backed up"
        );
        assert!(!destination.join("present.flac").exists());
        assert_eq!(
            fs::read(worker.paths.documents.join("Added Files/CON.flac")).unwrap(),
            b"CON.flac"
        );
        assert_eq!(
            worker
                .copy_server_candidates(&source, &root, &cancelled, &mut |_| {})
                .unwrap()
                .copied,
            0
        );
        let outside = fixture.0.join("Outside");
        fs::create_dir(&outside).unwrap();
        let blocked = fixture.0.join("Blocked");
        fs::create_dir(&blocked).unwrap();
        std::os::unix::fs::symlink(&outside, blocked.join("Unknown Artist")).unwrap();
        assert!(
            worker
                .copy_server_candidates(&source, &blocked, &cancelled, &mut |_| {})
                .is_err()
        );
        assert_eq!(fs::read_dir(outside).unwrap().count(), 0);
    }

    #[test]
    fn scan_wait_stops_on_completion_deadline_or_cancellation() {
        let server = Server::new("https://example.test/", "music", "password".into()).unwrap();
        let cancelled = AtomicBool::new(false);
        assert!(
            wait_for_scan(
                &server,
                &mut Stub([OK, SCANNING, IDLE].into()),
                &cancelled,
                || true
            )
            .unwrap()
        );
        assert!(
            !wait_for_scan(
                &server,
                &mut Stub([OK, SCANNING].into()),
                &cancelled,
                || false
            )
            .unwrap()
        );
        assert_eq!(
            wait_for_scan(
                &server,
                &mut Stub([OK, SCANNING].into()),
                &cancelled,
                || {
                    cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
                    true
                }
            )
            .unwrap_err()
            .kind(),
            io::ErrorKind::Interrupted
        );
    }
}
