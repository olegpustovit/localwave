//! Server credentials, managed downloads and coordinated backup on the library worker.
use super::{Remote, Server, SyncSummary, backup_candidates, backup_path, object, response, sync};
use crate::json::Json;
use crate::library::{LibraryWorker, check, db, text};
use lw_apple_sys::{artwork, audio, copy, http, keychain, preferences::Preferences};
use lw_core::{LibraryRepository, Song, Source};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, atomic::AtomicBool};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SERVICE: &str = "app.localwave.subsonic";
const MAX_JSON: usize = 32 * 1024 * 1024;
const MAX_COVER: usize = 4 * 1024 * 1024;
const COVERS_PER_BATCH: usize = 4;

struct HttpRemote<'a> {
    cancelled: &'a AtomicBool,
    deadline: Option<Instant>,
}

impl Remote for HttpRemote<'_> {
    fn get(&mut self, url: &str) -> io::Result<Vec<u8>> {
        if url
            .split_once("/rest/")
            .is_some_and(|(_, method)| method.starts_with("getCoverArt?"))
        {
            return http::get_until(
                url,
                MAX_COVER,
                self.cancelled,
                Instant::now() + Duration::from_secs(5),
            );
        }
        match self.deadline {
            Some(deadline) => http::get_until(url, MAX_JSON, self.cancelled, deadline),
            None => http::get(url, MAX_JSON, self.cancelled),
        }
    }
    fn covers(&mut self, urls: &[String]) -> Vec<io::Result<Vec<u8>>> {
        std::thread::scope(|scope| {
            let deadline = Instant::now() + Duration::from_secs(5);
            let cancelled = self.cancelled;
            let handles: Vec<_> = urls
                .iter()
                .map(|url| {
                    std::thread::Builder::new()
                        .name("localwave-cover".into())
                        .spawn_scoped(scope, move || {
                            http::get_until(url, MAX_COVER, cancelled, deadline)
                        })
                })
                .collect();
            handles
                .into_iter()
                .map(|handle| {
                    handle.and_then(|thread| {
                        thread
                            .join()
                            .unwrap_or_else(|_| Err(io::Error::other("Cover download failed")))
                    })
                })
                .collect()
        })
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
    let server = load_server(source, true)?;
    let url = server.url("download", &[("id", remote_id)], &Server::salt()?);
    http::download(&url, destination, cancelled, progress)
}

pub(in crate::library) fn open_playback(
    source: &Source,
    remote_id: &str,
    fallback: bool,
    token: u64,
    occurrence: u64,
    cancelled: &AtomicBool,
) -> io::Result<lw_apple_sys::player::Prepared> {
    open_playback_with(
        &load_server(source, true)?,
        remote_id,
        fallback,
        token,
        occurrence,
        cancelled,
    )
}

fn open_playback_with(
    server: &Server,
    remote_id: &str,
    fallback: bool,
    token: u64,
    occurrence: u64,
    cancelled: &AtomicBool,
) -> io::Result<lw_apple_sys::player::Prepared> {
    let salt = Server::salt()?;
    let url = if fallback {
        server.url("download", &[("id", remote_id)], &salt)
    } else {
        server.url("stream", &[("id", remote_id), ("format", "raw")], &salt)
    };
    lw_apple_sys::player::Prepared::open_remote(&url, token, occurrence, cancelled)
}

fn load_server(source: &Source, allow_prompt: bool) -> io::Result<Server> {
    let id = server_id(source)?;
    let mut server = Server::from_source(&source.dir_path, String::new())?;
    server.password = keychain::load_with_prompt(SERVICE, &id.to_string(), allow_prompt)?
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "Server password is missing; add the server again",
            )
        })?;
    Ok(server)
}

pub(in crate::library) fn fetch_lyrics(
    source: &Source,
    id: &str,
    title: &str,
    artist: &str,
    cancelled: &AtomicBool,
) -> io::Result<lw_core::discovery::Lyrics> {
    let server = load_server(source, false)?;
    struct LyricsRemote<'a>(&'a AtomicBool, Instant);
    impl Remote for LyricsRemote<'_> {
        fn get(&mut self, url: &str) -> io::Result<Vec<u8>> {
            http::get_until(url, 1024 * 1024, self.0, self.1)
        }
    }
    let mut remote = LyricsRemote(cancelled, Instant::now() + Duration::from_secs(5));
    super::discovery::remote_lyrics(&server, &mut remote, id, title, artist)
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

fn fill_server_covers(
    repository: &LibraryRepository,
    documents: &Path,
    source: i64,
    server: &Server,
    remote: &mut dyn Remote,
    mut priority: impl FnMut() -> lw_ui::catalog::CoverPriority,
    mut permitted: impl FnMut() -> io::Result<()>,
    mut changed: impl FnMut(bool),
) -> io::Result<()> {
    let mut dirty = false;
    let mut restored = false;
    let mut last_publish = None;
    let result = (|| {
        let mut pending = repository
            .remote_album_covers(source)
            .map_err(db)?
            .into_iter()
            .map(|album| (album.first_song, album))
            .collect::<std::collections::BTreeMap<_, _>>();
        while !pending.is_empty() {
            permitted()?;
            let visible = priority();
            let mut albums = Vec::with_capacity(COVERS_PER_BATCH);
            for id in visible
                .into_iter()
                .flatten()
                .filter_map(|(id, owner)| (owner == source).then_some(id))
            {
                if let Some(album) = pending.remove(&id) {
                    albums.push(album);
                }
                if albums.len() == COVERS_PER_BATCH {
                    break;
                }
            }
            while albums.len() < COVERS_PER_BATCH {
                let Some((_, album)) = pending.pop_first() else {
                    break;
                };
                albums.push(album);
            }
            let mut urls = Vec::with_capacity(COVERS_PER_BATCH);
            let mut fetch = Vec::with_capacity(COVERS_PER_BATCH);
            for album in albums {
                let stored = album.stored_path.as_deref().filter(|path| {
                    lw_core::file_access::source_file(documents, path)
                        .is_ok_and(|file| file.is_file())
                });
                if let Some(path) = stored {
                    if !album.complete {
                        dirty |= repository
                            .save_remote_album_cover(source, &album, path)
                            .map_err(db)?;
                    }
                    continue;
                }
                urls.push(server.url(
                    "getCoverArt",
                    &[("id", &album.remote_id), ("size", "600")],
                    &Server::salt()?,
                ));
                fetch.push(album);
            }
            let replies = remote.covers(&urls);
            permitted()?;
            for (album, result) in fetch.into_iter().zip(replies) {
                let Some(path) = result
                    .and_then(|bytes| artwork::store(documents, &bytes))
                    .ok()
                    .flatten()
                else {
                    continue;
                };
                restored |= album.stored_path.as_deref() == Some(path.as_str());
                dirty |= repository
                    .save_remote_album_cover(source, &album, &path)
                    .map_err(db)?;
            }
            if (dirty || restored)
                && last_publish.is_none_or(|last: Instant| last.elapsed() >= Duration::from_secs(1))
            {
                changed(std::mem::take(&mut restored));
                dirty = false;
                last_publish = Some(Instant::now());
            }
        }
        Ok(())
    })();
    if dirty || restored {
        changed(restored);
    }
    result
}

#[derive(Debug, Default)]
pub struct BackupSummary {
    pub copied: usize,
    pub skipped: usize,
    pub scan_timed_out: bool,
}

impl LibraryWorker {
    pub(crate) fn spawn_server_covers(
        &self,
        cancelled: Arc<AtomicBool>,
        mut next_source: impl FnMut() -> Option<i64> + Send + 'static,
        mut priority: impl FnMut() -> lw_ui::catalog::CoverPriority + Send + 'static,
        mut changed: impl FnMut(bool) + Send + 'static,
    ) -> io::Result<JoinHandle<()>> {
        let database = self.database.clone();
        let documents = self.paths.documents.clone();
        std::thread::Builder::new()
            .name("localwave-server-covers".into())
            .spawn(move || {
                // Open the independent connection only when a server sync requests artwork.
                let Some(first) = next_source() else { return };
                let opened = (|| {
                    Ok((
                        LibraryRepository::open(text(&database)?).map_err(db)?,
                        Preferences::current()?,
                    ))
                })();
                let Ok::<_, io::Error>((repository, preferences)) = opened else {
                    return;
                };
                let permitted = || {
                    check(&cancelled)?;
                    if preferences.no_network() {
                        return Err(io::ErrorKind::NotConnected.into());
                    }
                    Ok(())
                };
                let mut remote = HttpRemote {
                    cancelled: &cancelled,
                    deadline: None,
                };
                for id in std::iter::once(first).chain(std::iter::from_fn(next_source)) {
                    if permitted().is_ok()
                        && let Ok(Some(source)) = repository.source(id)
                        && let Ok(server) = load_server(&source, false)
                    {
                        let _ = fill_server_covers(
                            &repository,
                            &documents,
                            id,
                            &server,
                            &mut remote,
                            &mut priority,
                            permitted,
                            &mut changed,
                        );
                    }
                }
            })
    }

    /// Adds a server, or changes the address and sign-in of `edit`; an empty password then keeps the saved one.
    #[allow(clippy::too_many_arguments)]
    pub fn save_server(
        &mut self,
        expected_user: i64,
        edit: Option<i64>,
        url: &str,
        username: &str,
        password: String,
        cancelled: &AtomicBool,
        progress: &mut dyn FnMut(usize, Option<usize>),
    ) -> io::Result<Source> {
        let edit = edit
            .map(|id| self.owned_source(expected_user, id))
            .transpose()?;
        let password = match &edit {
            Some(source) if password.is_empty() => load_server(source, true)?.password,
            _ => password,
        };
        let server = Server::new(url, username, password)?;
        let mut remote = HttpRemote {
            cancelled,
            deadline: None,
        };
        self.add_server_with(
            expected_user,
            edit,
            &server,
            cancelled,
            &mut remote,
            |worker, user| worker.current_source_user(user).map(drop),
            |id, password| keychain::store(SERVICE, &id.to_string(), password),
            progress,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn add_server_with(
        &mut self,
        expected_user: i64,
        edit: Option<Source>,
        server: &Server,
        cancelled: &AtomicBool,
        remote: &mut dyn Remote,
        mut validate_account: impl FnMut(&mut Self, i64) -> io::Result<()>,
        store: impl FnOnce(i64, &str) -> io::Result<()>,
        progress: &mut dyn FnMut(usize, Option<usize>),
    ) -> io::Result<Source> {
        check(cancelled)?;
        if self.preferences.no_network() {
            return Err(io::ErrorKind::NotConnected.into());
        }
        response(server, remote, "ping", &[])?;
        check(cancelled)?;
        validate_account(self, expected_user)?;
        check(cancelled)?;
        let directory = server.source_dir();
        let (source, created) = match &edit {
            Some(source) => (
                self.repository
                    .move_remote_source(source, &directory, now()),
                false,
            ),
            None => self
                .repository
                .register_remote_source(expected_user, &directory, now())
                .map_or_else(
                    |error| (Err(error), false),
                    |(source, created)| (Ok(source), created),
                ),
        };
        let source = source.map_err(db)?;
        let id = server_id(&source)?;
        if let Err(error) = store(id, &server.password) {
            if created {
                self.repository
                    .delete_source_with_locations(&source, &[])
                    .map_err(db)?;
            } else if let Some(edit) = &edit {
                self.repository
                    .move_remote_source(&source, &edit.dir_path, now())
                    .map_err(db)?;
            }
            return Err(error);
        }
        let source = self
            .repository
            .set_current_source(expected_user, id)
            .map_err(db)?;
        self.sync_server_with(&source, server, remote, cancelled, progress)?;
        self.repository
            .source(id)
            .map_err(db)?
            .ok_or_else(|| io::Error::other("This server source was removed"))
    }

    pub fn sync_server(
        &mut self,
        source: &Source,
        allow_prompt: bool,
        cancelled: &AtomicBool,
        progress: &mut dyn FnMut(usize, Option<usize>),
    ) -> io::Result<SyncSummary> {
        check(cancelled)?;
        let source = self.owned_source(source.user_id, server_id(source)?)?;
        #[cfg(test)]
        if let Some(remote) = self.server_remote.as_deref_mut() {
            let server = Server::from_source(&source.dir_path, "fixture".into())?;
            return sync(
                &mut self.repository,
                &source,
                &server,
                remote,
                cancelled,
                now(),
                progress,
            );
        }
        let server = if self.preferences.no_network() {
            Err(io::ErrorKind::NotConnected.into())
        } else {
            load_server(&source, allow_prompt)
        }
        .inspect_err(|error| {
            let message = error.to_string();
            if source.sync_error.as_deref() != Some(&message) {
                let _ = self
                    .repository
                    .set_remote_sync_error(&source, Some(&message));
            }
        })?;
        let mut remote = HttpRemote {
            cancelled,
            deadline: None,
        };
        self.sync_server_with(&source, &server, &mut remote, cancelled, progress)
    }

    fn sync_server_with(
        &mut self,
        source: &Source,
        server: &Server,
        remote: &mut dyn Remote,
        cancelled: &AtomicBool,
        progress: &mut dyn FnMut(usize, Option<usize>),
    ) -> io::Result<SyncSummary> {
        sync(
            &mut self.repository,
            source,
            server,
            remote,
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
        let server = load_server(&source, true)?;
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
            self.sync_server_with(&source, &server, &mut remote, cancelled, &mut |_, _| {})?;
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
    const EMPTY_PAGE: &str = r#"{"subsonic-response":{"status":"ok","searchResult3":{}}}"#;
    const FAILED: &str = r#"{"subsonic-response":{"status":"failed","error":{"code":40,"message":"Wrong password"}}}"#;
    const SCANNING: &str =
        r#"{"subsonic-response":{"status":"ok","scanStatus":{"scanning":true}}}"#;
    const IDLE: &str = r#"{"subsonic-response":{"status":"ok","scanStatus":{"scanning":false}}}"#;
    const PAGE: &str = r#"{"subsonic-response":{"status":"ok","searchResult3":{"song":[{"id":"existing","title":"Present","suffix":"flac"},{"id":"serverOnly","title":"Server only","suffix":"flac"}]}}}"#;

    struct Stub<'a>(VecDeque<&'a str>);
    impl Remote for Stub<'_> {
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
    fn server_sync_delivers_album_cover_and_metadata_and_prepares_remote_audio() {
        use lw_core::{FileAvailability, FileState};

        const PAGE: &str = r#"{"subsonic-response":{"status":"ok","searchResult3":{"song":[
            {"id":"first","title":"Track One","artist":"Soloist","album":"Score","displayAlbumArtist":"Ensemble","track":37,"discNumber":2,"year":2026,"duration":118,"size":4936243,"suffix":"m4a","samplingRate":44100,"coverArt":"mf-first"},
            {"id":"second","title":"Track Two","artist":"Ensemble","album":"Score","track":38,"duration":119,"suffix":"m4a","coverArt":"mf-second"}
        ]}}}"#;
        const STATUS: &str = r#"{"subsonic-response":{"status":"ok","scanStatus":{"scanning":false,"count":2,"lastScan":2}}}"#;
        let mut fixture = fixture("covers");
        let worker = &mut fixture.1;
        let user = worker.current_sources().unwrap().user.id;
        let server = Server::new("https://example.test/", "music", "password".into()).unwrap();
        let cancelled = AtomicBool::new(false);
        let (source, _) = worker
            .repository
            .register_remote_source(user, &server.source_dir(), 1.0)
            .unwrap();
        // A pre-upgrade catalog can already have an unchanged scan stamp and no artwork.
        sync(
            &mut worker.repository,
            &source,
            &server,
            &mut Stub([OK, STATUS, PAGE, EMPTY_PAGE, STATUS].into()),
            &cancelled,
            2.0,
            &mut |_, _| {},
        )
        .unwrap();
        let source = worker
            .repository
            .source(source.id.unwrap())
            .unwrap()
            .unwrap();
        let mut covers = 0;
        struct CoverStub<'a>(&'a mut usize);
        impl Remote for CoverStub<'_> {
            fn get(&mut self, url: &str) -> io::Result<Vec<u8>> {
                assert!(url.contains("/rest/getCoverArt?"));
                assert!(url.contains("&size=600"));
                assert!(url.contains("&id=mf-second"));
                *self.0 += 1;
                Ok(include_bytes!(
                    "../../../../../Tests/LocalWaveDataTests/Fixtures/artwork-rgba.png"
                )
                .to_vec())
            }
        }
        assert!(
            worker
                .sync_server_with(
                    &source,
                    &server,
                    &mut Stub([OK, STATUS].into()),
                    &cancelled,
                    &mut |_, _| {}
                )
                .unwrap()
                .unchanged
        );
        let before = worker.catalog().unwrap();
        assert_eq!(before.albums[0].title, "Score");
        assert!(before.row(0).cover_art_path.is_none());
        let background = LibraryRepository::open(text(&worker.database).unwrap()).unwrap();
        let mut deliveries = 0;
        for _ in 0..2 {
            fill_server_covers(
                &background,
                &worker.paths.documents,
                source.id.unwrap(),
                &server,
                &mut CoverStub(&mut covers),
                Default::default,
                || Ok(()),
                |restored| {
                    assert!(!restored);
                    deliveries += 1;
                },
            )
            .unwrap();
        }
        assert_eq!((covers, deliveries), (1, 1));
        let songs = worker
            .repository
            .songs_in_source(source.id.unwrap())
            .unwrap();
        let [first, second] = songs.as_slice() else {
            panic!("expected two songs")
        };
        assert_eq!(
            (first.track_number, first.disc_number, first.release_year),
            (Some(37), Some(2), Some(2026))
        );
        assert_eq!(first.source_availability, Some(FileAvailability::InCloud));
        assert!(first.bookmark.is_none());
        let catalog = worker.catalog_view(Some(&before), None).unwrap();
        let id = first.id.unwrap();
        let row = catalog.row(catalog.row_index(id).unwrap());
        assert_eq!(
            (
                row.title,
                row.artist,
                row.album_artist,
                row.album,
                row.format,
                row.duration
            ),
            ("Track One", "Soloist", "Ensemble", "Score", "m4a", "1:58")
        );
        let cover = row.cover_art_path.unwrap();
        assert!(cover.starts_with("CoverArt/"));
        assert_eq!(second.cover_art_path.as_deref(), Some(cover));
        let thumb = worker.artwork_thumbnail(cover, 32).unwrap();
        assert_eq!((thumb.width, thumb.height), (8, 4));
        assert!(worker.load_settings().download_ahead);
        assert!(worker.may_prepare_ahead(id, 3.0).unwrap());
        let prepared = worker
            .prepare_playback_with(id, 1, 1, 3.0, &cancelled, false, |source, remote| {
                assert_eq!(source.source_type.as_deref(), Some("subsonic"));
                assert_eq!(remote, "first");
                open_playback_with(&server, remote, false, 1, 1, &cancelled)
            })
            .unwrap();
        assert_eq!(prepared.item.token(), 1);
        assert!(prepared.path.is_none());
        assert_eq!(prepared.song.file_state, FileState::BookmarkOnly);
        assert!(worker.retry_remote_playback(1));
        assert!(worker.take_stream_cache(1).unwrap().is_none());
        worker.set_active_playback(Some(1)).unwrap();
        assert!(worker.record_playback_start(1, 3.0).unwrap());
        assert!(!worker.record_playback_start(1, 3.0).unwrap());
        assert!(!worker.retry_remote_playback(1));
        let job = worker.take_stream_cache(1).unwrap().unwrap();
        // Keeping the song while it downloads must not waste the transfer.
        assert!(worker.toggle_pins(&[id]).unwrap());
        let waiting = worker.next_download(Some(id), &|_| false).unwrap();
        assert_eq!(waiting.unwrap().song().id, Some(id));
        assert!(
            worker
                .next_download(None, &|song| song == id)
                .unwrap()
                .is_none()
        );
        assert!(worker.take_stream_cache(1).unwrap().is_none());
        let copied = job
            .download_with(
                &cancelled,
                &mut |_| {},
                &mut |server, remote, destination, _, _| {
                    assert_eq!(server.id, source.id);
                    assert_eq!(remote, "first");
                    assert_eq!(destination.extension().unwrap(), "m4a");
                    let audio = include_bytes!(
                        "../../../../../Tests/LocalWaveDataTests/Fixtures/tagged-m4a.m4a"
                    );
                    fs::write(destination, audio)?;
                    Ok(audio.len() as u64)
                },
            )
            .unwrap();
        assert_eq!(worker.save_stream_cache(copied).unwrap(), Some(id));
        assert!(worker.remote_playback(1));
        assert!(!worker.record_playback_failure(1).unwrap());
        assert_eq!(worker.enforce_cache_bytes(0).unwrap().files, 0);

        worker.preferences.set_no_network(true);
        let cached = worker
            .prepare_playback_with(id, 2, 2, 3.0, &cancelled, false, |_, _| {
                panic!("a cached song must open a local item")
            })
            .unwrap();
        assert!(cached.path.as_ref().is_some_and(|path| path.is_file()));
        assert_eq!(cached.song.file_state, FileState::Copied);
        assert!(!worker.remote_playback(2));
        let offline = worker
            .prepare_playback_with(second.id.unwrap(), 3, 3, 3.0, &cancelled, false, |_, _| {
                panic!("offline playback must not construct a remote item")
            })
            .err()
            .unwrap();
        assert_eq!(offline.kind(), io::ErrorKind::NotConnected);
        assert_eq!(
            worker
                .repository
                .get_song(second.id.unwrap())
                .unwrap()
                .unwrap()
                .file_state,
            FileState::BookmarkOnly
        );
        worker.preferences.set_no_network(false);

        let revised = PAGE.replace("\"duration\":118", "\"duration\":120");
        let next_status = STATUS.replace("\"lastScan\":2", "\"lastScan\":4");
        assert!(
            !worker
                .sync_server_with(
                    &source,
                    &server,
                    &mut Stub([OK, &next_status, &revised, EMPTY_PAGE, &next_status].into()),
                    &cancelled,
                    &mut |_, _| {}
                )
                .unwrap()
                .unchanged
        );
        let updated = worker.repository.get_song(id).unwrap().unwrap();
        assert_eq!(updated.duration, Some(120.0));
        assert_eq!(updated.cover_art_path.as_deref(), Some(cover));
        assert_eq!(updated.file_state, FileState::Copied);

        fs::remove_file(worker.paths.documents.join(cover)).unwrap();
        fill_server_covers(
            &background,
            &worker.paths.documents,
            source.id.unwrap(),
            &server,
            &mut CoverStub(&mut covers),
            Default::default,
            || Ok(()),
            |restored| {
                assert!(restored);
                deliveries += 1;
            },
        )
        .unwrap();
        assert_eq!((covers, deliveries), (2, 2));
        assert!(worker.artwork_thumbnail(cover, 32).is_ok());
    }

    #[test]
    fn editing_a_server_moves_it_with_its_songs_and_a_failed_edit_changes_nothing() {
        let mut fixture = fixture("edit");
        let worker = &mut fixture.1;
        let user = worker.repository.get_or_create_user(-1).unwrap().id;
        let cancelled = AtomicBool::new(false);
        let save = |worker: &mut LibraryWorker,
                    edit: Option<&Source>,
                    host: &str,
                    answers: &[&'static str],
                    keychain: bool| {
            let server =
                Server::new(&format!("https://{host}/"), "music", "password".into()).unwrap();
            worker.add_server_with(
                user,
                edit.cloned(),
                &server,
                &cancelled,
                &mut Stub(answers.iter().copied().collect()),
                |_, _| Ok(()),
                |_, _| {
                    keychain
                        .then_some(())
                        .ok_or_else(|| io::Error::other("Keychain"))
                },
                &mut |_, _| {},
            )
        };
        const SYNC: [&str; 6] = [OK, OK, IDLE, PAGE, EMPTY_PAGE, IDLE];
        let old = save(worker, None, "old.test", &SYNC, true).unwrap();
        let other = save(worker, None, "other.test", &SYNC, true).unwrap();
        let id = old.id.unwrap();
        let songs = |worker: &LibraryWorker| {
            let mut songs = worker.repository.songs_in_source(id).unwrap();
            songs.sort_by_key(|song| song.id);
            songs
                .into_iter()
                .map(|song| (song.id, song.title, song.is_favorite))
                .collect::<Vec<_>>()
        };
        let favorite = songs(worker)[0].0.unwrap();
        worker.repository.set_favorite(favorite, true).unwrap();
        let before = songs(worker);
        assert_eq!((before.len(), before[0].2), (2, 1));

        // a refused password, a locked keychain and an address already in the library leave it where it was
        assert!(save(worker, Some(&old), "new.test", &[FAILED], true).is_err());
        assert!(save(worker, Some(&old), "new.test", &[OK], false).is_err());
        assert!(save(worker, Some(&old), "other.test", &[OK], true).is_err());
        let kept = worker.repository.source(id).unwrap().unwrap();
        assert_eq!(kept.dir_path, old.dir_path);
        assert_eq!(songs(worker), before);

        let moved = save(worker, Some(&old), "new.test", &SYNC, true).unwrap();
        assert_eq!(moved.id, old.id);
        assert_eq!(moved.dir_path, "https://music@new.test/");
        assert_eq!(songs(worker), before, "the same songs, Favorites kept");
        assert_eq!(worker.repository.sources(user).unwrap().len(), 2);
        assert!(
            worker
                .repository
                .source(other.id.unwrap())
                .unwrap()
                .is_some()
        );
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
                None,
                &server,
                &cancelled,
                &mut Stub([FAILED].into()),
                |_, _| panic!("Account checked before ping"),
                |_, _| panic!("Password stored before ping"),
                &mut |_, _| {},
            )
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "Subsonic error 40: Wrong username or password"
        );
        assert!(worker.repository.sources(user).unwrap().is_empty());
        let error = worker
            .add_server_with(
                user,
                None,
                &server,
                &cancelled,
                &mut Stub([OK].into()),
                |_, _| Ok(()),
                |_, _| Err(io::Error::other("Keychain unavailable")),
                &mut |_, _| {},
            )
            .unwrap_err();
        assert_eq!(error.to_string(), "Keychain unavailable");
        assert!(worker.repository.sources(user).unwrap().is_empty());
        let add = |worker: &mut LibraryWorker| {
            worker
                .add_server_with(
                    user,
                    None,
                    &server,
                    &cancelled,
                    &mut Stub([OK, OK, IDLE, PAGE, EMPTY_PAGE, IDLE].into()),
                    |_, _| Ok(()),
                    |id, password| {
                        assert!(id > 0);
                        assert_eq!(password, "password");
                        Ok(())
                    },
                    &mut |_, _| {},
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
    #[ignore = "10,000-song sync timing workload, run explicitly"]
    fn measure_server_sync_and_album_artwork() {
        use std::fmt::Write as _;

        struct LargeCatalog {
            next: usize,
            covers: usize,
            batches: usize,
        }
        impl Remote for LargeCatalog {
            fn get(&mut self, url: &str) -> io::Result<Vec<u8>> {
                let body = if url.contains("/rest/ping?") {
                    OK.into()
                } else if url.contains("/rest/getScanStatus?") {
                    r#"{"subsonic-response":{"status":"ok","scanStatus":{"scanning":false,"count":10000,"lastScan":2}}}"#.into()
                } else if url.contains("/rest/search3?") {
                    assert!(url.contains(&format!("&songOffset={}", self.next)));
                    let mut page = String::from(
                        r#"{"subsonic-response":{"status":"ok","searchResult3":{"song":["#,
                    );
                    let end = (self.next + 500).min(10_000);
                    for index in self.next..end {
                        if index != self.next {
                            page.push(',');
                        }
                        let album = index / 10;
                        write!(page, r#"{{"id":"song{index}","title":"Track {index}","artist":"Artist {album}","album":"Album {album}","suffix":"flac","coverArt":"cover{album}"}}"#).unwrap();
                    }
                    self.next = end;
                    page.push_str("]}}}");
                    page
                } else {
                    assert!(url.contains("/rest/getCoverArt?") && url.contains("&size=600"));
                    self.covers += 1;
                    return Ok(include_bytes!(
                        "../../../../../Tests/LocalWaveDataTests/Fixtures/artwork-rgba.png"
                    )
                    .to_vec());
                };
                Ok(body.into_bytes())
            }
            fn covers(&mut self, urls: &[String]) -> Vec<io::Result<Vec<u8>>> {
                assert!(urls.len() <= COVERS_PER_BATCH);
                if self.batches == 0 {
                    assert_eq!(urls.len(), COVERS_PER_BATCH);
                    assert!(urls[0].contains("&id=cover999"));
                }
                self.batches += 1;
                urls.iter().map(|url| self.get(url)).collect()
            }
        }

        let mut fixture = fixture("measure-covers");
        let worker = &mut fixture.1;
        let user = worker.current_sources().unwrap().user.id;
        let server = Server::new("https://example.test/", "music", "password".into()).unwrap();
        let (source, _) = worker
            .repository
            .register_remote_source(user, &server.source_dir(), 1.0)
            .unwrap();
        let mut remote = LargeCatalog {
            next: 0,
            covers: 0,
            batches: 0,
        };
        let start = Instant::now();
        let summary = worker
            .sync_server_with(
                &source,
                &server,
                &mut remote,
                &AtomicBool::new(false),
                &mut |_, _| {},
            )
            .unwrap();
        let sync_time = start.elapsed();
        assert_eq!((summary.songs, remote.covers), (10_000, 0));
        let owner = source.id.unwrap();
        let last = worker
            .repository
            .remote_album_covers(owner)
            .unwrap()
            .last()
            .unwrap()
            .first_song;
        let start = Instant::now();
        fill_server_covers(
            &worker.repository,
            &worker.paths.documents,
            source.id.unwrap(),
            &server,
            &mut remote,
            || {
                let mut visible = lw_ui::catalog::CoverPriority::default();
                visible[0] = Some((last, owner));
                visible
            },
            || Ok(()),
            |_| {},
        )
        .unwrap();
        let cover_time = start.elapsed();
        assert_eq!(remote.covers, 1_000);
        assert_eq!(remote.batches, 250);
        assert_eq!(
            worker
                .repository
                .songs_in_source(source.id.unwrap())
                .unwrap()
                .iter()
                .filter(|song| song.cover_art_path.is_some())
                .count(),
            10_000
        );
        eprintln!(
            "10,000 songs / 1,000 albums: catalog sync {sync_time:?}, background artwork {cover_time:?}"
        );
    }

    #[test]
    fn backup_copies_only_candidates_skips_existing_targets_and_rejects_symlink_directories() {
        use lw_core::import::{UNKNOWN_ALBUM, UNKNOWN_ARTIST};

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
                        song_key: lw_core::song_key(UNKNOWN_ARTIST, title, UNKNOWN_ALBUM),
                        artist: UNKNOWN_ARTIST.into(),
                        title: title.into(),
                        album: UNKNOWN_ALBUM.into(),
                        album_artist: UNKNOWN_ARTIST.into(),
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
            &mut Stub([OK, IDLE, PAGE, EMPTY_PAGE, IDLE].into()),
            &cancelled,
            1.0,
            &mut |_, _| {},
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
