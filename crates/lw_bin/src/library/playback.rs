//! Prepare native items on this worker and transfer ownership before main-thread installation. Six
//! preparation leases cover current/upcoming plus one replacement batch; apply backpressure beyond
//! that. Release a token only after its native item is removed. Adopt a new active token or
//! acknowledge native stop before releasing the active file. Deliver each physical item's actual
//! Started event to record_playback_start before retiring its lease. Recency touches are best
//! effort and apply only to regular managed Music files.
//!
//! Leases retain the prepared Song snapshot. Failure/recovery writes compare ID, key, path hash,
//! dates, state, cached path, source/path/bookmark, size and availability in one guarded UPDATE;
//! preserve metadata, paths, Favorites, membership and FTS. Match native failures by token,
//! generation and occurrence, never by fetching the newest row. Update only the lease's state after
//! a successful write so the same physical item can fail again after recovery.
//!
//! Cancellation, backpressure, invalid requests, offline simulation and typed SQLite errors are not
//! file failures. Preserve cache-commit database errors through fallback selection: fault the
//! session without traversing the queue. Rejected state writes preserve the original file error and
//! cache-protection cleanup. Already-local Failed files recover on actual native Started; verified
//! materialization retains Copied semantics. Coalesce changes through take_playback_file_changes.
//! Compare prepared canonical path/import version against the row before leasing; replacements
//! retry instead of opening old bytes for a new row.
//! Enrich deferred tags on the selected lease after submitting native playback intent.
//! HTTPS items have no local path until a separate worker stages their cache copy.
//!
use super::{LibraryWorker, check, database_error, db, subsonic};
use lw_apple_sys::{audio, player::Prepared};
use lw_core::Song;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

pub struct PreparedPlayback {
    pub item: Prepared,
    pub song: Song,
    pub path: Option<PathBuf>,
}

pub(super) struct Lease {
    song_id: i64,
    expected: Song,
    path: Option<PathBuf>,
    remote: Option<(lw_core::Source, String)>,
    fallback: bool,
    counted: bool,
    tags_pending: bool,
}

impl LibraryWorker {
    pub(crate) fn remote_playback(&self, token: u64) -> bool {
        self.playback_files
            .get(&token)
            .is_some_and(|lease| lease.path.is_none())
    }

    pub(crate) fn retry_remote_playback(&self, token: u64) -> bool {
        self.playback_files
            .get(&token)
            .is_some_and(|lease| lease.path.is_none() && !lease.fallback && !lease.counted)
    }

    pub(crate) fn take_stream_cache(
        &mut self,
        token: u64,
    ) -> io::Result<Option<super::stream_cache::StreamCacheJob>> {
        let Some(lease) = self
            .playback_files
            .get_mut(&token)
            .filter(|lease| lease.counted)
        else {
            return Ok(None);
        };
        let Some((source, remote_id)) = lease.remote.take() else {
            return Ok(None);
        };
        let extension = self
            .repository
            .remote_song_suffix(source.id.unwrap(), &remote_id)
            .map_err(db)?
            .or_else(|| lease.expected.file_extension.clone())
            .ok_or_else(|| io::Error::other("Server audio format is missing"))?;
        Ok(Some(super::stream_cache::StreamCacheJob {
            song: lease.expected.clone(),
            source,
            remote_id,
            extension,
            music: super::cache::music_root(&self.paths.documents)?,
        }))
    }

    pub fn playback_song(&self, token: u64) -> Option<&Song> {
        self.playback_files.get(&token).map(|lease| &lease.expected)
    }

    pub fn take_playback_file_changes(&mut self) -> bool {
        std::mem::take(&mut self.playback_file_changes)
    }

    pub(crate) fn playback_tags_pending(&self, token: u64) -> bool {
        self.playback_files
            .get(&token)
            .is_some_and(|lease| lease.tags_pending)
    }

    pub(crate) fn enrich_playback_tags(
        &mut self,
        token: u64,
        now: f64,
        cancelled: &AtomicBool,
    ) -> bool {
        let Some(lease) = self
            .playback_files
            .get_mut(&token)
            .filter(|lease| lease.tags_pending)
        else {
            return false;
        };
        let result = (|| -> io::Result<Option<Song>> {
            check(cancelled)?;
            let Some(path) = lease.path.as_deref() else {
                return Ok(None);
            };
            let song = &lease.expected;
            let (Some(source_id), Some(relative)) = (song.source_id, song.relative_path.as_deref())
            else {
                return Ok(None);
            };
            let Some(source) = self.repository.source(source_id).map_err(db)? else {
                return Ok(None);
            };
            let Some(indexed) = self
                .repository
                .source_path(source_id, relative)
                .map_err(db)?
            else {
                return Ok(None);
            };
            if !indexed.is_audio()
                || !lw_core::models::valid_relative_path(relative)
                || path.parent() != Some(&super::cache::music_root(&self.paths.documents)?)
            {
                return Ok(None);
            }
            let root = super::file_path(&source.dir_path)?;
            let original = root.join(relative);
            // The resolved bookmark can spell the same Darwin root with or without /private.
            let alias = original
                .strip_prefix("/private/var")
                .map(|suffix| std::path::Path::new("/var").join(suffix))
                .or_else(|_| {
                    original
                        .strip_prefix("/var")
                        .map(|suffix| std::path::Path::new("/private/var").join(suffix))
                });
            if song.path_hash != super::hash(&original)?
                && !alias
                    .is_ok_and(|alias| super::hash(&alias).is_ok_and(|hash| hash == song.path_hash))
            {
                return Ok(None);
            }
            let (audio, tags_read) = super::files::read_audio(
                path,
                &indexed.name,
                &self.paths.documents,
                true,
                cancelled,
            )?;
            if !tags_read
                || path.file_stem().and_then(|stem| stem.to_str())
                    != Some(lw_core::import::hex_digest(&audio.sha256).as_str())
            {
                return Ok(None);
            }
            check(cancelled)?;
            self.repository
                .enrich_deferred_song(song, &source, &indexed, audio, now)
                .map_err(db)
        })();
        lease.tags_pending = false;
        match result {
            Ok(Some(song)) => {
                lease.expected = song;
                true
            }
            Ok(None) => false,
            Err(error) => {
                if error.kind() == io::ErrorKind::Interrupted {
                    lease.tags_pending = true;
                } else {
                    eprintln!("LocalWave playback metadata: {error}");
                }
                false
            }
        }
    }

    /// The caller verifies this leased token against the native event's generation and occurrence.
    pub fn record_playback_failure(&mut self, token: u64) -> io::Result<bool> {
        let Some(lease) = self.playback_files.get_mut(&token) else {
            return Ok(false);
        };
        let changed = self
            .repository
            .mark_playback_failed(&lease.expected)
            .map_err(db)?;
        self.playback_file_changes |= changed;
        if changed {
            lease.expected.file_state = lw_core::FileState::Failed;
        }
        Ok(changed)
    }
    fn remember_preparation_failure(
        &mut self,
        expected: &Song,
        error: &io::Error,
        cancelled: &AtomicBool,
    ) {
        if cancelled.load(std::sync::atomic::Ordering::SeqCst) || !file_failure(error) {
            return;
        }
        match self.repository.mark_playback_failed(expected) {
            Ok(changed) => self.playback_file_changes |= changed,
            Err(error) => eprintln!("LocalWave file failure state: {error}"),
        }
    }
    pub fn may_prepare_ahead(&mut self, song_id: i64, now: f64) -> io::Result<bool> {
        if !now.is_finite() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let Some(song) = self.repository.get_song(song_id).map_err(db)? else {
            return Ok(false);
        };
        if self.load_settings().download_ahead && !self.preferences.no_network() {
            return Ok(true);
        }
        let mut grant = None;
        // Unconfirmed or inaccessible future files defer until selected; they must not trigger a download.
        Ok(matches!(
            self.readable_song_file(&song, now, &mut grant),
            Ok(Some(_))
        ))
    }
    /// Called for an actual native start, before acknowledging retirement of that physical token.
    pub fn record_playback_start(&mut self, token: u64, now: f64) -> io::Result<bool> {
        if !now.is_finite() || now < 0.0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid playback date",
            ));
        }
        let Some(lease) = self.playback_files.get_mut(&token) else {
            return Ok(false);
        };
        if lease.counted {
            return Ok(false);
        }
        self.preferences.record_playback(lease.song_id, now)?;
        lease.counted = true;
        if lease.path.is_none() {
            return Ok(true);
        }
        match self.repository.recover_playback_file(&lease.expected) {
            Ok(changed) => {
                self.playback_file_changes |= changed;
                if changed {
                    lease.expected.file_state = lw_core::FileState::Copied;
                }
            }
            Err(error) => eprintln!("LocalWave file recovery state: {error}"),
        }
        // Recency must never prevent playback or count the same start twice after an IO error.
        if let (Some(path), Ok(root)) =
            (&lease.path, super::cache::music_root(&self.paths.documents))
        {
            lw_apple_sys::history::touch_cache_file(path, &root, now);
        }
        Ok(true)
    }
    /// The Now panel's metadata block for `song`, formatted here so frames only draw it.
    pub fn now_info(&self, song: i64) -> Option<Arc<lw_ui::now_info::NowInfo>> {
        let row = self.repository.get_song(song).ok()??;
        let source = row
            .source_id
            .and_then(|id| self.repository.source(id).ok().flatten())
            .and_then(|source| {
                if source.source_type.as_deref() == Some("subsonic") {
                    return Some(subsonic::address(&source).0.to_owned());
                }
                let path = super::file_path(&source.dir_path).ok()?;
                let name = path.file_name()?;
                Some(name.to_string_lossy().into_owned())
            });
        let plays = self.playback_history().get(song).plays;
        Some(Arc::new(lw_ui::now_info::NowInfo::new(
            &row,
            source.as_deref(),
            plays,
        )))
    }
    pub fn playback_history(&self) -> lw_apple_sys::history::History {
        self.preferences.history()
    }
    /// Release only after the main thread has removed the corresponding native item.
    pub fn release_playback(&mut self, token: u64) -> io::Result<bool> {
        if self.active_playback == Some(token) {
            return Err(io::Error::other(
                "Stop or adopt another item before releasing the active playback file",
            ));
        }
        let Some(lease) = self.playback_files.remove(&token) else {
            return Ok(false);
        };
        if let Err(error) = self.sync_playback_protection() {
            self.playback_files.insert(token, lease);
            return Err(error);
        }
        Ok(true)
    }
    pub fn set_active_playback(&mut self, token: Option<u64>) -> io::Result<()> {
        if token.is_some_and(|token| !self.playback_files.contains_key(&token)) {
            return Err(io::Error::other("Unknown active playback token"));
        }
        let previous = self.active_playback;
        self.active_playback = token;
        if let Err(error) = self.sync_playback_protection() {
            self.active_playback = previous;
            return Err(error);
        }
        Ok(())
    }
    /// The native player must be stopped before clearing the final cache leases.
    pub fn release_all_playback(&mut self) -> io::Result<()> {
        self.preferences.set_cache_protection(None, None, &[])?;
        self.active_playback = None;
        self.playback_files.clear();
        Ok(())
    }
    fn materialize_for_playback(
        &mut self,
        song: &Song,
        now: f64,
        cancelled: &AtomicBool,
    ) -> io::Result<PlaybackFile> {
        let (server, remote_id) = if let Some(server) = self.server_source(song)? {
            let id = song
                .relative_path
                .clone()
                .ok_or_else(|| io::Error::other("Server song ID is missing"))?;
            (server, id)
        } else {
            match self.materialize_local(song, now, cancelled, &mut |_, _| {}) {
                Ok((copied, true)) => return Ok(PlaybackFile::Local(copied.path)),
                Ok((_, false)) => return Err(stale_playback()),
                Err(error)
                    if error.kind() == io::ErrorKind::Interrupted || database_error(&error) =>
                {
                    return Err(error);
                }
                Err(error) => self.remote_twin(song)?.ok_or(error)?,
            }
        };
        if self.preferences.no_network() {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "This song is unavailable offline",
            ));
        }
        Ok(PlaybackFile::Remote(server, remote_id))
    }
    fn sync_playback_protection(&self) -> io::Result<()> {
        let active = self
            .active_playback
            .and_then(|token| self.playback_files.get(&token));
        let paths: Vec<_> = self
            .playback_files
            .values()
            .filter_map(|lease| lease.path.clone())
            .collect();
        self.preferences.set_cache_protection(
            active.map(|lease| lease.song_id),
            active.and_then(|lease| lease.path.as_deref()),
            &paths,
        )
    }
    pub fn prepare_playback(
        &mut self,
        song_id: i64,
        token: u64,
        occurrence: u64,
        now: f64,
        cancelled: &AtomicBool,
    ) -> io::Result<PreparedPlayback> {
        self.prepare_playback_endpoint(song_id, token, occurrence, now, cancelled, false)
    }

    pub(crate) fn prepare_playback_endpoint(
        &mut self,
        song_id: i64,
        token: u64,
        occurrence: u64,
        now: f64,
        cancelled: &AtomicBool,
        fallback: bool,
    ) -> io::Result<PreparedPlayback> {
        self.prepare_playback_with(
            song_id,
            token,
            occurrence,
            now,
            cancelled,
            fallback,
            |source, remote_id| {
                subsonic::open_playback(source, remote_id, fallback, token, occurrence, cancelled)
            },
        )
    }

    pub(super) fn prepare_playback_with(
        &mut self,
        song_id: i64,
        token: u64,
        occurrence: u64,
        now: f64,
        cancelled: &AtomicBool,
        fallback: bool,
        open_remote: impl FnOnce(&lw_core::Source, &str) -> io::Result<Prepared>,
    ) -> io::Result<PreparedPlayback> {
        check(cancelled)?;
        if token == 0
            || occurrence == 0
            || !now.is_finite()
            || self.playback_files.contains_key(&token)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid or duplicate playback request",
            ));
        }
        // Current + two upcoming files, plus one replacement batch awaiting native retirement.
        if self.playback_files.len() == 6 {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let song = self
            .repository
            .get_song(song_id)
            .map_err(db)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "This song was removed"))?;
        let file = (|| -> io::Result<PlaybackFile> {
            let docs = self.paths.documents.canonicalize().ok();
            let candidate = song
                .local_file_path
                .as_ref()
                .map(|stored| {
                    if std::path::Path::new(stored).is_absolute() {
                        Ok(PathBuf::from(stored))
                    } else {
                        lw_core::file_access::source_file(&self.paths.documents, stored)
                    }
                })
                .transpose();
            let candidate = match candidate {
                Ok(candidate) => candidate,
                Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                Err(error) => return Err(error),
            };
            let local = candidate
                .and_then(|path| path.canonicalize().ok())
                .filter(|path| path.is_file());
            let path = if let Some(local) = local {
                let attempt = (|| -> io::Result<PathBuf> {
                    let private = docs.as_ref().is_some_and(|docs| local.starts_with(docs));
                    let info = audio::probe(&local, private)?;
                    if self.preferences.no_network()
                        && info.availability != audio::Availability::OnDevice
                    {
                        return Err(io::ErrorKind::NotConnected.into());
                    }
                    if info.availability == audio::Availability::InCloud
                        || (info.provider && info.availability == audio::Availability::Unknown)
                    {
                        return Err(io::Error::new(
                            io::ErrorKind::NotConnected,
                            "Playback file is not confirmed local",
                        ));
                    }
                    if private {
                        return Ok(local);
                    }
                    let copied = lw_apple_sys::copy::copy(
                        &local,
                        &super::cache::music_root(&self.paths.documents)?,
                        &self.preferences,
                        cancelled,
                    )?;
                    check(cancelled)?;
                    if !self.save_materialized(&song, &copied)? {
                        return Err(io::Error::new(
                            io::ErrorKind::Interrupted,
                            "Song cache changed during playback preparation",
                        ));
                    }
                    Ok(copied.path)
                })();
                match attempt {
                    Err(error)
                        if error.kind() != io::ErrorKind::Interrupted
                            && !database_error(&error)
                            && (song.bookmark.is_some()
                                || (song.source_id.is_some() && song.relative_path.is_some())) =>
                    {
                        return self.materialize_for_playback(&song, now, cancelled);
                    }
                    result => result?,
                }
            } else {
                return self.materialize_for_playback(&song, now, cancelled);
            };
            Ok(PlaybackFile::Local(path))
        })()
        .inspect_err(|error| self.remember_preparation_failure(&song, error, cancelled))?;
        check(cancelled)?;
        let (path, remote) = match file {
            PlaybackFile::Local(path) => (
                Some(path.canonicalize().inspect_err(|error| {
                    self.remember_preparation_failure(&song, error, cancelled)
                })?),
                None,
            ),
            PlaybackFile::Remote(server, id) => (None, Some((server, id))),
        };
        let latest = self
            .repository
            .get_song(song_id)
            .map_err(db)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "This song was removed"))?;
        let stored = latest.local_file_path.as_deref().and_then(|stored| {
            if std::path::Path::new(stored).is_absolute() {
                std::fs::canonicalize(stored).ok()
            } else {
                lw_core::file_access::source_file(&self.paths.documents, stored).ok()
            }
        });
        if latest.song_key != song.song_key
            || latest.created_at != song.created_at
            || latest.updated_at != song.updated_at
            || latest.file_size != song.file_size
            || match &path {
                Some(path) => stored.as_ref() != Some(path),
                None => latest != song,
            }
        {
            self.playback_file_changes = true;
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Song cache changed during playback preparation",
            ));
        }
        self.playback_file_changes |=
            latest.file_state != song.file_state || latest.local_file_path != song.local_file_path;
        let song = latest;
        self.playback_files.insert(
            token,
            Lease {
                song_id,
                expected: song.clone(),
                path: path.clone(),
                remote: remote.clone(),
                fallback,
                counted: false,
                tags_pending: path.is_some() && song.has_deferred_tags(),
            },
        );
        if let Err(error) = self.sync_playback_protection() {
            self.playback_files.remove(&token);
            return Err(error);
        }
        let item = if let Some((server, remote_id)) = remote {
            open_remote(&server, &remote_id)
        } else {
            Prepared::open(path.as_deref().unwrap(), token, occurrence, true, cancelled)
        };
        match item {
            Ok(item) => Ok(PreparedPlayback { item, song, path }),
            Err(error) => {
                self.playback_files.remove(&token);
                self.sync_playback_protection()?;
                self.remember_preparation_failure(&song, &error, cancelled);
                Err(error)
            }
        }
    }
}

enum PlaybackFile {
    Local(PathBuf),
    Remote(lw_core::Source, String),
}

fn stale_playback() -> io::Error {
    io::Error::new(
        io::ErrorKind::Interrupted,
        "Song cache changed during playback preparation",
    )
}

fn file_failure(error: &io::Error) -> bool {
    !matches!(
        error.kind(),
        io::ErrorKind::Interrupted
            | io::ErrorKind::WouldBlock
            | io::ErrorKind::NotConnected
            | io::ErrorKind::InvalidInput
    ) && !database_error(error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lw_apple_sys::preferences::{AppPaths, Preferences};
    use lw_core::{FileState, Source};
    use std::path::Path;
    use std::sync::atomic::Ordering;
    #[test]
    fn playback_failure_classification_keeps_cancellation_backpressure_offline_and_sql_errors_distinct()
     {
        for kind in [
            io::ErrorKind::Interrupted,
            io::ErrorKind::WouldBlock,
            io::ErrorKind::NotConnected,
            io::ErrorKind::InvalidInput,
        ] {
            assert!(!file_failure(&io::Error::from(kind)));
        }
        assert!(!file_failure(&db(lw_sqlite::Error::invalid(
            "database error"
        ))));
        for kind in [
            io::ErrorKind::NotFound,
            io::ErrorKind::PermissionDenied,
            io::ErrorKind::InvalidData,
        ] {
            assert!(file_failure(&io::Error::from(kind)));
        }
        assert!(file_failure(&io::Error::other(
            "Native audio decoder rejected the file"
        )));
    }

    #[test]
    fn playback_enriches_new_and_previously_materialized_provider_tracks_in_place() {
        let base = std::env::temp_dir().join(format!("lw-deferred-tags-{}", std::process::id()));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(base.clone());
        let original = base.join("Originals");
        std::fs::create_dir_all(&original).unwrap();
        let original = original.canonicalize().unwrap();
        let documents = base.join("Documents");
        std::fs::create_dir_all(&documents).unwrap();
        let mut worker = LibraryWorker::open(
            &base.join("library.sqlite"),
            Preferences::open(Some(&format!(
                "localwave.deferred-tags.{}",
                std::process::id()
            )))
            .unwrap(),
            AppPaths {
                documents,
                caches: base.join("Caches"),
                temporary: base.join("tmp"),
                test_database: None,
            },
            crate::library::headless_table_styles(),
        )
        .unwrap();
        let repo = &mut worker.repository;
        let user = repo.get_or_create_user(-1).unwrap();
        let source = repo
            .create_source(&Source {
                dir_path: original.to_str().unwrap().into(),
                path_id: super::super::hash(&original).unwrap(),
                user_id: user.id,
                bookmark: Some(lw_apple_sys::bookmarks::create(&original).unwrap()),
                ..Source::default()
            })
            .unwrap()
            .id
            .unwrap();
        let list = repo.create_playlist("Keep", 1.0).unwrap();
        let cancel = AtomicBool::new(false);
        let fixture =
            include_bytes!("../../../../Tests/LocalWaveDataTests/Fixtures/tagged-m4a.m4a");
        for (index, name) in ["Deferred m4a.m4a", "Cached m4a.m4a"]
            .into_iter()
            .enumerate()
        {
            let input = original.join(name);
            std::fs::write(&input, fixture).unwrap();
            let path_hash = super::super::hash(&input).unwrap();
            let repo = &mut worker.repository;
            repo.upsert_source_paths(&[lw_core::SourcePath {
                source_id: source,
                path_id: path_hash,
                name: name.into(),
                relative_path: name.into(),
                ..Default::default()
            }])
            .unwrap();
            let id = repo
                .upsert_song(
                    &Song {
                        song_key: lw_core::hash_string(&format!("source:{source}/{name}")),
                        artist: "Unknown Artist".into(),
                        title: lw_core::import::fallback_title(name).into(),
                        album: "Unknown Album".into(),
                        album_artist: "Unknown Artist".into(),
                        path_hash,
                        source_id: Some(source),
                        relative_path: Some(name.into()),
                        source_availability: Some(lw_core::FileAvailability::InCloud),
                        ..Song::default()
                    },
                    1.0,
                )
                .unwrap()
                .id
                .unwrap();
            repo.set_favorite(id, true).unwrap();
            repo.add_playlist_songs(list.id, &[id]).unwrap();
            let token = index as u64 * 2 + 1;
            let mut prepared = worker
                .prepare_playback(id, token, token, 2.0, &cancel)
                .unwrap();
            assert!(prepared.song.has_deferred_tags());
            let token = if index == 1 {
                drop(prepared);
                worker.release_playback(token).unwrap();
                std::fs::remove_file(input).unwrap();
                let token = token + 1;
                prepared = worker
                    .prepare_playback(id, token, token, 3.0, &cancel)
                    .unwrap();
                token
            } else {
                token
            };
            assert_eq!(prepared.song.file_state, FileState::Copied);
            cancel.store(true, Ordering::Relaxed);
            assert!(!worker.enrich_playback_tags(token, 4.0, &cancel));
            assert!(worker.playback_tags_pending(token));
            cancel.store(false, Ordering::Relaxed);
            assert!(worker.enrich_playback_tags(token, 4.0, &cancel));
            assert!(!worker.enrich_playback_tags(token, 5.0, &cancel));
            let song = worker.playback_song(token).unwrap();
            assert_eq!(song.id, Some(id));
            assert_eq!(song.title, "M4A Fixture");
            assert_eq!(song.artist, "LocalWave Tests");
            assert_eq!(song.album, "M4A Album");
            assert_eq!(song.album_artist, "AAC Ensemble");
            assert_eq!(song.release_year, Some(2025));
            assert_eq!((song.track_number, song.disc_number), (Some(3), Some(2)));
            assert!(song.duration.unwrap() > 0.9);
            assert!(song.cover_art_path.is_some());
            assert_eq!(song.is_favorite, 1);
            assert_eq!(song.local_file_path, prepared.song.local_file_path);
            assert_eq!(song.source_availability, prepared.song.source_availability);
            assert!(!song.has_deferred_tags());
            let repo = &worker.repository;
            assert!(repo.matching_song_ids("M4A Fixture").unwrap().contains(&id));
            assert!(
                !repo
                    .matching_song_ids(lw_core::import::fallback_title(name))
                    .unwrap()
                    .contains(&id)
            );
            assert_eq!(repo.playlist_songs(list.id).unwrap()[index].id, Some(id));
            let indexed = repo.source_path(source, name).unwrap().unwrap();
            let digest = lw_core::import::hex_digest(indexed.file_hash_sha256.as_deref().unwrap());
            assert_eq!(
                prepared
                    .path
                    .as_ref()
                    .unwrap()
                    .file_stem()
                    .unwrap()
                    .to_str(),
                Some(digest.as_str())
            );
            drop(prepared);
            worker.release_playback(token).unwrap();
        }
    }

    #[test]
    fn playback_materializes_bookmarks_and_leases_duplicate_files_until_native_retirement() {
        let base = std::env::temp_dir().join(format!(
            "lw-playback-files-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let original = base.join("Originals");
        std::fs::create_dir_all(&original).unwrap();
        std::fs::create_dir_all(base.join("Documents/Added Files")).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(base.clone());
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../Tests/LocalWaveDataTests/Fixtures/tagged-m4a.m4a");
        let input = original.join("track.m4a");
        std::fs::copy(&fixture, &input).unwrap();
        let suite = format!(
            "com.olegpustovit.localwave.playback-{}",
            base.file_name().unwrap().to_str().unwrap()
        );
        let preferences = Preferences::open(Some(&suite)).unwrap();
        let second = Preferences::open(Some(&suite)).unwrap();
        let mut worker = LibraryWorker::open(
            &base.join("library.sqlite"),
            preferences,
            AppPaths {
                documents: base.join("Documents"),
                caches: base.join("Caches"),
                temporary: base.join("tmp"),
                test_database: None,
            },
            crate::library::headless_table_styles(),
        )
        .unwrap();
        let user = worker.repository.get_or_create_user(1).unwrap();
        let source = worker
            .repository
            .create_source(&Source {
                dir_path: super::super::text(&original).unwrap().into(),
                path_id: super::super::hash(&original).unwrap(),
                user_id: user.id,
                bookmark: Some(lw_apple_sys::bookmarks::create(&original).unwrap()),
                ..Source::default()
            })
            .unwrap()
            .id
            .unwrap();
        let song = worker
            .repository
            .upsert_song(
                &Song {
                    song_key: 1,
                    source_id: Some(source),
                    relative_path: Some("track.m4a".into()),
                    title: "Preserved title".into(),
                    ..Song::default()
                },
                1.0,
            )
            .unwrap();
        let id = song.id.unwrap();
        worker.repository.set_favorite(id, true).unwrap();
        let list = worker.repository.create_playlist("Keep", 1.0).unwrap();
        worker
            .repository
            .add_playlist_songs(list.id, &[id])
            .unwrap();
        let cancel = AtomicBool::new(false);
        let first = worker.prepare_playback(id, 100, 1, 2.0, &cancel).unwrap();
        assert!(
            first
                .path
                .as_ref()
                .unwrap()
                .starts_with(worker.paths.documents.canonicalize().unwrap().join("Music"))
        );
        assert_eq!(first.song.file_state, FileState::Copied);
        assert_eq!(first.song.is_favorite, 1);
        assert_eq!(first.song.title, "Preserved title");
        assert_eq!(
            worker.repository.playlist_songs(list.id).unwrap()[0].id,
            Some(id)
        );
        assert!(
            second
                .cache_protection()
                .path_protected(first.path.as_deref().unwrap())
                .unwrap()
        );
        assert_eq!(worker.enforce_cache_bytes(0).unwrap().files, 0);
        assert_eq!(worker.playback_history().get(id).plays, 0);
        let history = worker.playback_history();
        mem_sys::local_reset();
        for _ in 0..10000 {
            std::hint::black_box(history.get(id));
        }
        assert_eq!(mem_sys::local_alloc_count(), 0);
        let original_modified = input.metadata().unwrap().modified().unwrap();
        assert!(worker.record_playback_start(100, 100.125).unwrap());
        assert!(!worker.record_playback_start(100, 101.0).unwrap());
        assert_eq!(
            worker.playback_history().get(id),
            lw_apple_sys::history::Record {
                plays: 1,
                last_played: Some(100.125)
            }
        );
        assert_eq!(
            first
                .path
                .as_ref()
                .unwrap()
                .metadata()
                .unwrap()
                .modified()
                .unwrap()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs_f64(),
            100.125
        );
        assert_eq!(
            input.metadata().unwrap().modified().unwrap(),
            original_modified
        );
        worker.set_active_playback(Some(100)).unwrap();
        let duplicate = worker.prepare_playback(id, 101, 2, 2.0, &cancel).unwrap();
        assert_eq!(duplicate.path, first.path);
        assert_eq!(worker.playback_history().get(id).plays, 1);
        assert!(worker.record_playback_start(101, 102.5).unwrap());
        assert_eq!(worker.playback_history().get(id).plays, 2);
        assert!(worker.record_playback_start(101, f64::NAN).is_err());
        assert!(worker.release_playback(100).is_err());
        worker.set_active_playback(Some(101)).unwrap();
        assert!(worker.release_playback(100).unwrap());
        assert!(!worker.record_playback_start(100, 103.0).unwrap());
        assert_eq!(worker.enforce_cache_bytes(0).unwrap().files, 0);
        worker.set_active_playback(None).unwrap();
        worker.release_playback(101).unwrap();
        assert_eq!(worker.enforce_cache_bytes(0).unwrap().files, 1);
        assert!(!first.path.as_ref().unwrap().exists());
        drop((first, duplicate));
        let legacy = worker
            .repository
            .upsert_song(
                &Song {
                    song_key: 2,
                    bookmark: Some(lw_apple_sys::bookmarks::create(&input).unwrap()),
                    ..Song::default()
                },
                3.0,
            )
            .unwrap();
        let prepared = worker
            .prepare_playback(legacy.id.unwrap(), 102, 3, 3.0, &cancel)
            .unwrap();
        assert_eq!(prepared.song.file_state, FileState::Copied);
        drop(prepared);
        worker.release_playback(102).unwrap();
        let direct = worker
            .repository
            .upsert_song(
                &Song {
                    song_key: 3,
                    local_file_path: Some(super::super::text(&input).unwrap().into()),
                    file_state: FileState::Copied,
                    ..Song::default()
                },
                3.0,
            )
            .unwrap();
        let prepared = worker
            .prepare_playback(direct.id.unwrap(), 103, 4, 3.0, &cancel)
            .unwrap();
        assert_ne!(prepared.path.as_deref(), Some(input.as_path()));
        assert!(input.exists());
        drop(prepared);
        worker.release_playback(103).unwrap();
        let added = worker.paths.documents.join("Added Files/track.m4a");
        std::fs::copy(&input, &added).unwrap();
        let private = worker
            .repository
            .upsert_song(
                &Song {
                    song_key: 4,
                    local_file_path: Some("Added Files/track.m4a".into()),
                    file_state: FileState::Copied,
                    ..Song::default()
                },
                3.0,
            )
            .unwrap();
        let prepared = worker
            .prepare_playback(private.id.unwrap(), 104, 5, 3.0, &cancel)
            .unwrap();
        assert_eq!(prepared.path, Some(added.canonicalize().unwrap()));
        let added_modified = added.metadata().unwrap().modified().unwrap();
        assert!(worker.record_playback_start(104, 105.0).unwrap());
        assert_eq!(
            added.metadata().unwrap().modified().unwrap(),
            added_modified
        );
        drop(prepared);
        worker.release_playback(104).unwrap();
        let broken = worker.paths.documents.join("Added Files/broken.m4a");
        std::fs::write(&broken, b"not audio").unwrap();
        let bad = worker
            .repository
            .upsert_song(
                &Song {
                    song_key: 5,
                    local_file_path: Some("Added Files/broken.m4a".into()),
                    file_state: FileState::Copied,
                    ..Song::default()
                },
                3.0,
            )
            .unwrap();
        assert!(
            worker
                .prepare_playback(bad.id.unwrap(), 105, 6, 3.0, &cancel)
                .is_err()
        );
        assert!(worker.playback_files.is_empty());
        assert_eq!(
            worker
                .repository
                .get_song(bad.id.unwrap())
                .unwrap()
                .unwrap()
                .file_state,
            FileState::Failed
        );
        assert_eq!(std::fs::read(&broken).unwrap(), b"not audio");
        assert!(worker.take_playback_file_changes());
        assert!(!worker.take_playback_file_changes());
        let before_cancel = worker.repository.get_song(id).unwrap();
        cancel.store(true, Ordering::Relaxed);
        assert_eq!(
            worker
                .prepare_playback(id, 106, 7, 3.0, &cancel)
                .err()
                .unwrap()
                .kind(),
            io::ErrorKind::Interrupted
        );
        assert_eq!(worker.repository.get_song(id).unwrap(), before_cancel);
        assert!(!worker.take_playback_file_changes());
        cancel.store(false, Ordering::Relaxed);
        let provider = base.join("Library/CloudStorage/Provider");
        std::fs::create_dir_all(&provider).unwrap();
        std::fs::copy(&input, provider.join("track.m4a")).unwrap();
        let cloud = worker
            .repository
            .create_source(&Source {
                dir_path: super::super::text(&provider).unwrap().into(),
                path_id: super::super::hash(&provider).unwrap(),
                user_id: user.id,
                bookmark: Some(lw_apple_sys::bookmarks::create(&provider).unwrap()),
                ..Source::default()
            })
            .unwrap()
            .id
            .unwrap();
        let cloud = worker
            .repository
            .upsert_song(
                &Song {
                    song_key: 6,
                    source_id: Some(cloud),
                    relative_path: Some("track.m4a".into()),
                    ..Song::default()
                },
                3.0,
            )
            .unwrap();
        worker.preferences.set_no_network(true);
        let mut settings = worker.load_settings();
        settings.download_ahead = false;
        worker.save_settings(&settings).unwrap();
        assert!(!worker.may_prepare_ahead(cloud.id.unwrap(), 3.0).unwrap());
        assert!(worker.may_prepare_ahead(private.id.unwrap(), 3.0).unwrap());
        assert!(worker.may_prepare_ahead(id, 3.0).unwrap());
        settings.download_ahead = true;
        worker.save_settings(&settings).unwrap();
        assert!(
            worker
                .prepare_playback(cloud.id.unwrap(), 107, 8, 3.0, &cancel)
                .is_err()
        );
        assert!(worker.playback_files.is_empty());
        assert_eq!(
            worker
                .repository
                .get_song(cloud.id.unwrap())
                .unwrap()
                .unwrap()
                .file_state,
            FileState::BookmarkOnly
        );
        assert!(!worker.take_playback_file_changes());
        let fallback = worker
            .repository
            .upsert_song(
                &Song {
                    song_key: 7,
                    source_id: Some(source),
                    relative_path: Some("track.m4a".into()),
                    local_file_path: Some(
                        provider.join("track.m4a").to_string_lossy().into_owned(),
                    ),
                    file_state: FileState::Copied,
                    ..Song::default()
                },
                3.0,
            )
            .unwrap();
        let prepared = worker
            .prepare_playback(fallback.id.unwrap(), 108, 9, 3.0, &cancel)
            .unwrap();
        assert!(
            prepared
                .path
                .as_ref()
                .unwrap()
                .starts_with(worker.paths.documents.canonicalize().unwrap())
        );
        drop(prepared);
        worker.release_playback(108).unwrap();
        for token in 110..116 {
            drop(
                worker
                    .prepare_playback(private.id.unwrap(), token, token, 3.0, &cancel)
                    .unwrap(),
            );
        }
        assert_eq!(
            worker
                .prepare_playback(private.id.unwrap(), 116, 116, 3.0, &cancel)
                .err()
                .unwrap()
                .kind(),
            io::ErrorKind::WouldBlock
        );
        worker.release_all_playback().unwrap();
        worker.preferences.set_no_network(false);
        let moved_child = worker
            .repository
            .upsert_song(
                &Song {
                    song_key: 8,
                    source_id: Some(source),
                    relative_path: Some("missing-relative.m4a".into()),
                    bookmark: Some(lw_apple_sys::bookmarks::create(&input).unwrap()),
                    ..Song::default()
                },
                3.0,
            )
            .unwrap();
        let prepared = worker
            .prepare_playback(moved_child.id.unwrap(), 117, 117, 3.0, &cancel)
            .unwrap();
        assert!(prepared.path.as_ref().unwrap().is_file());
        assert_eq!(second.history().get(id).plays, 2);
        drop(prepared);
        worker.release_playback(117).unwrap();

        let prepared = worker
            .prepare_playback(private.id.unwrap(), 120, 120, 3.0, &cancel)
            .unwrap();
        worker.take_playback_file_changes();
        assert!(worker.record_playback_failure(120).unwrap());
        assert!(!worker.record_playback_failure(120).unwrap());
        assert!(worker.take_playback_file_changes());
        assert_eq!(
            worker
                .repository
                .get_song(private.id.unwrap())
                .unwrap()
                .unwrap()
                .file_state,
            FileState::Failed
        );
        drop(prepared);
        worker.release_playback(120).unwrap();
        assert!(!worker.record_playback_failure(120).unwrap());
        let retried = worker
            .prepare_playback(private.id.unwrap(), 121, 121, 3.0, &cancel)
            .unwrap();
        assert_eq!(
            retried.song.file_state,
            FileState::Failed,
            "preparation alone must not clear a failure"
        );
        assert!(!worker.take_playback_file_changes());
        assert!(worker.record_playback_start(121, 106.0).unwrap());
        assert_eq!(
            worker
                .repository
                .get_song(private.id.unwrap())
                .unwrap()
                .unwrap()
                .file_state,
            FileState::Copied
        );
        assert!(worker.take_playback_file_changes());
        assert!(!worker.record_playback_start(121, 107.0).unwrap());
        assert!(!worker.take_playback_file_changes());
        assert!(
            worker.record_playback_failure(121).unwrap(),
            "a recovered physical item can fail again"
        );
        assert_eq!(
            worker
                .repository
                .get_song(private.id.unwrap())
                .unwrap()
                .unwrap()
                .file_state,
            FileState::Failed
        );
        assert!(worker.take_playback_file_changes());
        drop(retried);
        worker.release_playback(121).unwrap();

        let prepared = worker
            .prepare_playback(private.id.unwrap(), 122, 122, 3.0, &cancel)
            .unwrap();
        assert!(worker.record_playback_start(122, 108.0).unwrap());
        assert!(worker.take_playback_file_changes());
        assert!(
            worker
                .repository
                .update_cached_file(
                    private.id.unwrap(),
                    Some("Added Files/replaced.m4a"),
                    FileState::Copied,
                    FileState::Copied,
                    private.local_file_path.as_deref()
                )
                .unwrap()
        );
        assert!(
            !worker.record_playback_failure(122).unwrap(),
            "retired native errors must preserve a replacement cache pointer"
        );
        assert!(!worker.take_playback_file_changes());
        drop(prepared);
        worker.release_playback(122).unwrap();

        let external = base.join("external-broken.m4a");
        std::fs::write(&external, b"not audio").unwrap();
        let replacement = worker
            .repository
            .upsert_song(
                &Song {
                    song_key: 99,
                    local_file_path: Some(external.to_str().unwrap().into()),
                    file_state: FileState::Copied,
                    ..Song::default()
                },
                3.0,
            )
            .unwrap();
        let peer =
            lw_sqlite::Connection::open(base.join("library.sqlite").to_str().unwrap()).unwrap();
        peer.execute_batch(&format!("CREATE TRIGGER replace_preparing_cache AFTER UPDATE OF localFilePath ON songs WHEN NEW.id={} BEGIN UPDATE songs SET localFilePath='Added Files/track.m4a' WHERE id=NEW.id; END;", replacement.id.unwrap())).unwrap();
        let error = worker
            .prepare_playback(replacement.id.unwrap(), 123, 123, 3.0, &cancel)
            .err()
            .unwrap();
        assert_eq!(
            error.kind(),
            io::ErrorKind::Interrupted,
            "a replaced cache must retry before opening old bytes: {error}"
        );
        let latest = worker
            .repository
            .get_song(replacement.id.unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(
            latest.local_file_path.as_deref(),
            Some("Added Files/track.m4a")
        );
        assert_eq!(latest.file_state, FileState::Copied);
        assert!(worker.playback_files.is_empty());
        assert!(worker.take_playback_file_changes());
        peer.execute_batch("DROP TRIGGER replace_preparing_cache")
            .unwrap();

        let cache_write = worker
            .repository
            .upsert_song(
                &Song {
                    song_key: 100,
                    source_id: Some(source),
                    relative_path: Some("missing-fallback.m4a".into()),
                    local_file_path: Some(input.to_str().unwrap().into()),
                    file_state: FileState::Copied,
                    ..Song::default()
                },
                3.0,
            )
            .unwrap();
        peer.execute_batch(&format!("CREATE TRIGGER reject_cache_pointer BEFORE UPDATE OF localFilePath ON songs WHEN NEW.id={} BEGIN SELECT RAISE(ABORT,'injected cache pointer failure'); END;", cache_write.id.unwrap())).unwrap();
        let error = worker
            .prepare_playback(cache_write.id.unwrap(), 125, 125, 3.0, &cancel)
            .err()
            .unwrap();
        assert!(
            database_error(&error),
            "a failed cache commit must not fall back and turn into a file error: {error}"
        );
        assert_eq!(
            worker.repository.get_song(cache_write.id.unwrap()).unwrap(),
            Some(cache_write)
        );
        assert!(!worker.take_playback_file_changes());
        assert!(worker.playback_files.is_empty());
        peer.execute_batch("DROP TRIGGER reject_cache_pointer")
            .unwrap();

        assert!(
            worker
                .repository
                .update_cached_file(
                    bad.id.unwrap(),
                    bad.local_file_path.as_deref(),
                    FileState::Copied,
                    FileState::Failed,
                    bad.local_file_path.as_deref()
                )
                .unwrap()
        );
        peer.execute_batch("CREATE TRIGGER reject_failure_state BEFORE UPDATE OF fileState ON songs WHEN NEW.fileState=3 BEGIN SELECT RAISE(ABORT,'injected file-state write failure'); END;").unwrap();
        let error = worker
            .prepare_playback(bad.id.unwrap(), 124, 124, 3.0, &cancel)
            .err()
            .unwrap();
        assert!(file_failure(&error));
        assert!(
            !error
                .to_string()
                .contains("injected file-state write failure"),
            "keep the original decode error"
        );
        assert_eq!(
            worker
                .repository
                .get_song(bad.id.unwrap())
                .unwrap()
                .unwrap()
                .file_state,
            FileState::Copied
        );
        assert!(worker.playback_files.is_empty());
        assert!(!worker.take_playback_file_changes());
        peer.execute_batch("DROP TRIGGER reject_failure_state")
            .unwrap();
    }
}
