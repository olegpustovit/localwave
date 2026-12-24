//! Materialization and eviction share the serialized LibraryWorker. Change pin/active/queued
//! protection only through native Preferences setters under the recursive cache guard, so retained
//! protection generations remain valid. Preserve Added Files, original files and protected paths
//! during trimming. Reuse unchanged cache-summary Arcs; do not bypass this contract with direct
//! defaults writes.
//!
use super::{LibraryWorker, check, database_error, db, subsonic, text};
use lw_apple_sys::bookmarks::Access;
use lw_apple_sys::preferences::{CacheProtection, Preferences};
use lw_core::cache::{self, EvictionIO, File, Owner};
use lw_core::{FileState, LibraryRepository, Song};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::UNIX_EPOCH;

#[derive(Debug, Default)]
pub struct CopySummary {
    pub copied: usize,
    pub skipped: usize,
    pub failed: Vec<(i64, io::Error)>,
}

pub(super) fn music_root(documents: &Path) -> io::Result<PathBuf> {
    if !documents.is_absolute() {
        return Err(io::Error::other("Cache documents path must be absolute"));
    }
    let documents = match documents.canonicalize() {
        Ok(path) => path,
        Err(error) if error.kind() == io::ErrorKind::NotFound => documents.to_owned(),
        Err(error) => return Err(error),
    };
    let root = documents.join("Music");
    match root.symlink_metadata() {
        Ok(metadata) if !metadata.is_dir() || metadata.file_type().is_symlink() => {
            return Err(io::Error::other(
                "Managed Music cache must be a real directory",
            ));
        }
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    Ok(root)
}
fn files(root: &Path) -> io::Result<Vec<File>> {
    let directory = match std::fs::read_dir(root) {
        Ok(directory) => directory,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(error) => return Err(error),
    };
    let mut files = Vec::new();
    for entry in directory {
        let entry = entry?;
        if !entry.file_type()?.is_file()
            || entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "partial")
        {
            continue;
        }
        let metadata = entry.metadata()?;
        let last_use = metadata
            .modified()
            .map(|time| match time.duration_since(UNIX_EPOCH) {
                Ok(elapsed) => elapsed.as_secs_f64(),
                Err(error) => -error.duration().as_secs_f64(),
            })
            .unwrap_or(f64::MIN);
        files.push(File {
            path: entry.path(),
            bytes: metadata.len(),
            last_use,
        });
    }
    Ok(files)
}

struct Evict<'a> {
    repository: &'a LibraryRepository,
    preferences: &'a Preferences,
    protection: CacheProtection,
    owners: HashMap<PathBuf, Vec<Owner>>,
    root: PathBuf,
}
impl EvictionIO for Evict<'_> {
    fn remove_if_unprotected(&mut self, file: &File) -> io::Result<bool> {
        {
            let _guard = self.preferences.cache_guard();
            if !self.protection.is_current() {
                self.protection = self.preferences.cache_protection();
            }
            let owners = self.owners.get(&file.path);
            if self.protection.path_protected(&file.path)?
                || owners.is_some_and(|owners| {
                    owners
                        .iter()
                        .any(|owner| self.protection.owner_protected(owner.song_id))
                })
            {
                return Ok(false);
            }
            if file.path.parent() != Some(self.root.as_path()) {
                return Err(io::Error::other(
                    "Cache eviction escaped the managed Music directory",
                ));
            }
            let root = self.root.symlink_metadata()?;
            if !root.is_dir()
                || root.file_type().is_symlink()
                || self.root.canonicalize()? != self.root
            {
                return Err(io::Error::other(
                    "Managed Music cache moved during eviction",
                ));
            }
            match file.path.symlink_metadata() {
                Ok(metadata) if !metadata.is_file() || metadata.file_type().is_symlink() => {
                    return Ok(false);
                }
                Ok(_) => match std::fs::remove_file(&file.path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error),
                },
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        if let Some(owners) = self.owners.get(&file.path) {
            for owner in owners {
                if self
                    .repository
                    .update_cached_file(
                        owner.song_id,
                        None,
                        FileState::BookmarkOnly,
                        owner.state,
                        Some(&owner.stored_path),
                    )
                    .map_err(db)?
                {
                    self.preferences
                        .set_cache_version(owner.song_id, None, None, None)?;
                }
            }
        }
        Ok(true)
    }
}

impl LibraryWorker {
    /// Swift's single-column `isFavorite` write, after confirming the song still exists.
    pub fn set_favorite(&mut self, id: i64, on: bool) -> io::Result<()> {
        if self.repository.get_songs(&[id]).map_err(db)?.is_empty() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "Song was removed"));
        }
        self.repository.set_favorite(id, on).map_err(db)
    }
    /// Metadata editor save: song row and FTS5 entry in one transaction.
    pub fn edit_metadata(&mut self, edit: &lw_ui::MetadataEdit, now: f64) -> io::Result<()> {
        let (year, track) = edit.numbers().ok_or(io::ErrorKind::InvalidInput)?;
        self.repository
            .edit_song_metadata(
                edit.song,
                [
                    edit.title.as_str().trim(),
                    edit.artist.as_str().trim(),
                    edit.album.as_str().trim(),
                    edit.album_artist.as_str().trim(),
                ],
                year,
                track,
                now,
            )
            .map_err(db)
    }
    /// Library rows only (songs, FTS, list memberships); original files are never touched.
    pub fn delete_song(&mut self, id: i64) -> io::Result<()> {
        self.repository.delete_song(id).map_err(db)
    }
    /// Swift's `addToList`: one transaction; duplicates and members already present are skipped.
    pub fn add_to_list(&mut self, list: i64, ids: &[i64]) -> io::Result<()> {
        self.repository.add_playlist_songs(list, ids).map_err(db)
    }
    /// Create a list (empty, or with `ids` in one transaction).
    pub fn create_list(&mut self, name: &str, ids: &[i64], now: f64) -> io::Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.repository
            .create_playlist_with_songs(name, ids, now)
            .map(drop)
            .map_err(db)
    }
    pub fn rename_list(&mut self, list: i64, name: &str, now: f64) -> io::Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.repository
            .rename_playlist(list, name, now)
            .map(drop)
            .map_err(db)
    }
    pub fn delete_list(&mut self, list: i64) -> io::Result<()> {
        self.repository.delete_playlist(list).map_err(db)
    }
    pub fn reorder_list(&mut self, list: i64, order: &[i64]) -> io::Result<()> {
        self.repository.reorder_playlist(list, order).map_err(db)
    }
    pub fn remove_from_list(&mut self, list: i64, ids: &[i64]) -> io::Result<()> {
        self.repository.remove_playlist_songs(list, ids).map_err(db)
    }
    /// Swift's `markSongForCopy` for a failed row; the copy queue then retries it.
    pub fn retry_download(&mut self, id: i64) -> io::Result<()> {
        if self.repository.get_songs(&[id]).map_err(db)?.is_empty() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "Song was removed"));
        }
        self.repository.mark_song_for_copy(id).map_err(db)
    }
    /// The file under its source's held security-scoped grant; never a portable path.
    pub fn reveal_target(&mut self, id: i64, now: f64) -> io::Result<PathBuf> {
        let song = self
            .repository
            .get_songs(&[id])
            .map_err(db)?
            .pop()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Song was removed"))?;
        let (Some(source), Some(relative)) = (song.source_id, song.relative_path) else {
            return Err(io::Error::other("This song has no source folder"));
        };
        let path = self.source_file(source, &relative, now)?;
        path.symlink_metadata()?;
        Ok(path)
    }
    pub fn reveal_song(&mut self, id: i64, now: f64) -> io::Result<()> {
        let path = self.reveal_target(id, now)?;
        lw_apple_sys::window::reveal(&path)
    }
    /// Swift's `LWSourceFileSharing.prepare`: coordinated copies under each source's held grant,
    /// one numbered folder per song so equal file names never collide. Any failure removes the batch.
    pub fn prepare_share(&mut self, ids: &[i64], now: f64) -> io::Result<Vec<PathBuf>> {
        if ids.is_empty() {
            return Err(io::Error::other("No songs were selected to share."));
        }
        let base = self.paths.temporary.join("LocalWave Share");
        std::fs::create_dir_all(&base)?;
        // shortcut: pickers cannot report completion here, so batches are swept a day later.
        for old in std::fs::read_dir(&base)?.flatten() {
            let stale = old
                .metadata()
                .and_then(|info| info.modified())
                .ok()
                .and_then(|time| time.elapsed().ok())
                .is_some_and(|age| age.as_secs() > 86_400);
            if stale {
                let _ = std::fs::remove_dir_all(old.path());
            }
        }
        let batch = base.join(format!(
            "{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |time| time.as_nanos())
        ));
        let cancelled = AtomicBool::new(false);
        let result = ids
            .iter()
            .enumerate()
            .map(|(index, id)| {
                let source = self.reveal_target(*id, now)?;
                let folder = batch.join(index.to_string());
                std::fs::create_dir_all(&folder)?;
                lw_apple_sys::copy::copy_named(&source, &folder, &self.preferences, &cancelled)
                    .map(|copied| copied.path)
            })
            .collect::<io::Result<Vec<_>>>();
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&batch);
        }
        result
    }
    pub fn share_songs(&mut self, ids: &[i64], anchor: (f32, f32), now: f64) -> io::Result<()> {
        let files = self.prepare_share(ids, now)?;
        lw_apple_sys::window::share(&files, anchor)
    }
    /// Swift's bulk pin toggle: persist one preference update and queue uncopied songs together.
    pub fn toggle_pins(&mut self, ids: &[i64]) -> io::Result<bool> {
        if ids.is_empty() || ids.len() > 1_000_000 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let ids = ids
            .iter()
            .copied()
            .collect::<std::collections::HashSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let songs = self.repository.get_songs(&ids).map_err(db)?;
        if songs.len() != ids.len() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "Some selected songs were removed",
            ));
        }
        let mut sources = HashMap::new();
        for song in &songs {
            if let Some(id) = song.source_id
                && let std::collections::hash_map::Entry::Vacant(entry) = sources.entry(id)
            {
                entry.insert(self.repository.source(id).map_err(db)?);
            }
        }
        let mut grants = HashMap::new();
        let ids = songs
            .iter()
            .filter(|song| {
                !song
                    .source_id
                    .and_then(|id| sources.get(&id))
                    .and_then(|source| source.as_ref())
                    .is_some_and(|source| source.sync_error.is_some())
                    || super::find::availability(self, song, &sources, &mut grants)
                        == lw_core::FileAvailability::OnDevice
            })
            .map(|song| song.id.unwrap())
            .collect::<Vec<_>>();
        if ids.is_empty() {
            return Err(io::Error::other(
                "Reconnect this music source before keeping its songs offline",
            ));
        }
        let _guard = self.preferences.cache_guard();
        let before = self.preferences.import_snapshot();
        let pinned = !ids.iter().all(|id| before.pinned(*id));
        if pinned {
            self.repository.mark_songs_for_copy(&ids).map_err(db)?;
        } else {
            self.repository.forget_songs_for_copy(&ids).map_err(db)?;
        }
        self.preferences.try_set_pins(&ids, pinned)?;
        Ok(pinned)
    }

    /// Cached bytes and the configured limit (Swift's Offline space meter).
    pub fn cache_usage(&self) -> io::Result<(u64, u64)> {
        Ok((
            self.cached_byte_count()?,
            self.preferences.cache_protection().limit_bytes(),
        ))
    }
    pub fn cached_byte_count(&self) -> io::Result<u64> {
        cache::total_bytes(&files(&music_root(&self.paths.documents)?)?)
    }
    pub fn enforce_cache_limit(&self) -> io::Result<cache::Eviction> {
        self.enforce_cache_bytes(self.preferences.cache_protection().limit_bytes())
    }
    pub fn enforce_cache_bytes(&self, max_bytes: u64) -> io::Result<cache::Eviction> {
        let root = music_root(&self.paths.documents)?;
        let mut files = files(&root)?;
        let total = cache::total_bytes(&files)?;
        if total <= max_bytes {
            return Ok(cache::Eviction {
                files: 0,
                remaining_bytes: total,
            });
        }
        let mut owners: HashMap<PathBuf, Vec<Owner>> = HashMap::new();
        for owner in self.repository.cache_owners().map_err(db)? {
            let stored = Path::new(&owner.stored_path);
            let path = if stored.is_absolute() {
                stored.to_owned()
            } else {
                self.paths.documents.join(stored)
            };
            let path = match path.canonicalize() {
                Ok(path) => path,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            if path.parent() == Some(root.as_path()) {
                owners.entry(path).or_default().push(owner);
            }
        }
        let mut eviction = Evict {
            repository: &self.repository,
            preferences: &self.preferences,
            protection: self.preferences.cache_protection(),
            owners,
            root,
        };
        cache::evict(&mut files, max_bytes, &mut eviction)
    }

    /// Materialization and eviction are serialized on this worker; never invoke either on a frame.
    pub fn process_copy_queue(
        &mut self,
        now: f64,
        cancelled: &AtomicBool,
        progress: &mut dyn FnMut(i64, u64),
    ) -> io::Result<CopySummary> {
        self.process_copy_queue_with(now, cancelled, progress, &mut subsonic::download)
    }

    fn process_copy_queue_with(
        &mut self,
        now: f64,
        cancelled: &AtomicBool,
        progress: &mut dyn FnMut(i64, u64),
        download: &mut subsonic::Download<'_>,
    ) -> io::Result<CopySummary> {
        check(cancelled)?;
        if !now.is_finite() {
            return Err(io::Error::other("Copy date must be finite"));
        }
        let songs = self.repository.songs_needing_copy().map_err(db)?;
        let pinned = self.preferences.import_snapshot();
        let mut summary = CopySummary::default();
        for song in songs {
            check(cancelled)?;
            let id = song
                .id
                .ok_or_else(|| io::Error::other("Unsaved copy request"))?;
            if song.file_state == FileState::Failed && !pinned.pinned(id) {
                summary.skipped += 1;
                continue;
            }
            match self.materialize_song_with(&song, now, cancelled, progress, download) {
                Ok((_, true)) => summary.copied += 1,
                Ok((_, false)) => summary.skipped += 1,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => return Err(error),
                Err(error) if database_error(&error) => return Err(error),
                Err(error) if error.kind() == io::ErrorKind::NotConnected => summary.skipped += 1,
                Err(error) => {
                    self.repository
                        .update_cached_file(
                            id,
                            song.local_file_path.as_deref(),
                            FileState::Failed,
                            song.file_state,
                            song.local_file_path.as_deref(),
                        )
                        .map_err(db)?;
                    summary.failed.push((id, error));
                }
            }
        }
        self.enforce_cache_limit()?;
        Ok(summary)
    }

    pub(super) fn materialize_song_with(
        &mut self,
        song: &Song,
        now: f64,
        cancelled: &AtomicBool,
        progress: &mut dyn FnMut(i64, u64),
        download: &mut subsonic::Download<'_>,
    ) -> io::Result<(lw_apple_sys::copy::CopiedFile, bool)> {
        check(cancelled)?;
        let directory = music_root(&self.paths.documents)?;
        if let Some(server) = self.server_source(song)? {
            let remote_id = song
                .relative_path
                .as_deref()
                .ok_or_else(|| io::Error::other("Server song ID is missing"))?;
            return self.materialize_remote(
                song, &server, remote_id, &directory, cancelled, progress, download,
            );
        }
        match self.materialize_local(song, now, cancelled, progress) {
            Err(error) if error.kind() != io::ErrorKind::Interrupted && !database_error(&error) => {
                if let Some((server, remote_id)) = self.remote_twin(song)? {
                    return self.materialize_remote(
                        song, &server, &remote_id, &directory, cancelled, progress, download,
                    );
                }
                Err(error)
            }
            result => result,
        }
    }

    pub(super) fn server_source(&self, song: &Song) -> io::Result<Option<lw_core::Source>> {
        Ok(song
            .source_id
            .map(|id| self.repository.source(id))
            .transpose()
            .map_err(db)?
            .flatten()
            .filter(|source| source.source_type.as_deref() == Some("subsonic")))
    }

    pub(super) fn remote_twin(&self, song: &Song) -> io::Result<Option<(lw_core::Source, String)>> {
        if let Some((source_id, remote_id)) = self
            .repository
            .remote_song_for_key(song.song_key)
            .map_err(db)?
            && let Some(server) = self.repository.source(source_id).map_err(db)?
            && server.source_type.as_deref() == Some("subsonic")
        {
            return Ok(Some((server, remote_id)));
        }
        Ok(None)
    }

    pub(super) fn materialize_local(
        &mut self,
        song: &Song,
        now: f64,
        cancelled: &AtomicBool,
        progress: &mut dyn FnMut(i64, u64),
    ) -> io::Result<(lw_apple_sys::copy::CopiedFile, bool)> {
        check(cancelled)?;
        let id = song
            .id
            .ok_or_else(|| io::Error::other("Unsaved copy request"))?;
        let directory = music_root(&self.paths.documents)?;
        let mut legacy = None;
        let source = match (song.source_id, &song.relative_path) {
            (Some(source), Some(relative)) => self.source_file(source, relative, now),
            _ => Err(io::Error::other("No source folder is available")),
        };
        let mut copy = |source: &Path| {
            lw_apple_sys::copy::copy_with(
                source,
                &directory,
                &self.preferences,
                cancelled,
                &mut |bytes| {
                    progress(id, bytes);
                    Ok(())
                },
            )
        };
        let copied = source
            .and_then(|source| copy(&source))
            .or_else(|source_error| {
                if source_error.kind() == io::ErrorKind::Interrupted
                    || database_error(&source_error)
                {
                    return Err(source_error);
                }
                let Some(bookmark) = song.bookmark.as_deref() else {
                    return Err(source_error);
                };
                let access = Access::resolve(bookmark)?;
                let copied = copy(access.path())?;
                legacy = Some(access);
                Ok(copied)
            })?;
        check(cancelled)?;
        let saved = self.save_materialized(song, &copied)?;
        if saved
            && let (Some(expected), Some(renewed)) = (
                song.bookmark.as_deref(),
                legacy.as_ref().and_then(Access::renewed_bookmark),
            )
        {
            self.repository
                .renew_song_bookmark(id, expected, renewed)
                .map_err(db)?;
        }
        Ok((copied, saved))
    }

    fn materialize_remote(
        &self,
        song: &Song,
        server: &lw_core::Source,
        remote_id: &str,
        directory: &Path,
        cancelled: &AtomicBool,
        progress: &mut dyn FnMut(i64, u64),
        download: &mut subsonic::Download<'_>,
    ) -> io::Result<(lw_apple_sys::copy::CopiedFile, bool)> {
        if self.preferences.no_network() {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let extension = self
            .repository
            .remote_song_suffix(server.id.unwrap(), remote_id)
            .map_err(db)?
            .or_else(|| song.file_extension.clone())
            .ok_or_else(|| io::Error::other("Server audio format is missing"))?;
        let id = song.id.unwrap();
        let copied = subsonic::download_to_cache(
            server,
            remote_id,
            &extension,
            directory,
            cancelled,
            &mut |bytes| progress(id, bytes),
            download,
        )?;
        let saved = check(cancelled).and_then(|()| self.save_materialized(song, &copied));
        if !matches!(saved, Ok(true)) {
            // A preference failure can follow a successful row update; leave its referenced file in place.
            let referenced = self
                .repository
                .get_song(id)
                .ok()
                .flatten()
                .and_then(|song| song.local_file_path)
                .is_some_and(|path| {
                    self.paths
                        .documents
                        .join(path)
                        .canonicalize()
                        .ok()
                        .as_deref()
                        == Some(&copied.path)
                });
            if !referenced {
                let _ = std::fs::remove_file(&copied.path);
            }
        }
        Ok((copied, saved?))
    }

    pub(super) fn save_materialized(
        &self,
        song: &Song,
        copied: &lw_apple_sys::copy::CopiedFile,
    ) -> io::Result<bool> {
        let id = song
            .id
            .ok_or_else(|| io::Error::other("Unsaved copy request"))?;
        let filename = copied
            .path
            .file_name()
            .ok_or_else(|| io::Error::other("Copied file has no name"))?;
        let relative = Path::new("Music").join(filename);
        let _guard = self.preferences.cache_guard();
        let saved = self
            .repository
            .update_cached_file(
                id,
                Some(text(&relative)?),
                FileState::Copied,
                song.file_state,
                song.local_file_path.as_deref(),
            )
            .map_err(db)?;
        if saved {
            self.preferences.set_cache_version(
                id,
                Some(&copied.path),
                copied.modified,
                copied.size,
            )?;
        }
        Ok(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lw_apple_sys::preferences::AppPaths;
    use lw_core::Source;
    use std::fs;
    use std::sync::atomic::Ordering;
    use std::time::{Duration, SystemTime};

    #[test]
    fn remote_download_queue_handles_success_cancel_http_failure_and_missing_local_original() {
        let root = std::env::temp_dir().join(format!("lw-server-copy-{}", std::process::id()));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let documents = root.join("Documents");
        fs::create_dir_all(&documents).unwrap();
        let mut worker = LibraryWorker::open(
            &root.join("library.sqlite"),
            Preferences::open(Some(&format!("lw-server-copy-{}", std::process::id()))).unwrap(),
            AppPaths {
                documents: documents.clone(),
                caches: root.join("Caches"),
                temporary: root.join("tmp"),
                test_database: None,
            },
            crate::library::headless_table_styles(),
        )
        .unwrap();
        let local = worker
            .repository
            .create_source(&Source {
                dir_path: root.join("Missing").to_str().unwrap().into(),
                ..Source::default()
            })
            .unwrap();
        let local_song = worker
            .repository
            .upsert_song(
                &Song {
                    song_key: lw_core::song_key("", "Fallback", ""),
                    title: "Fallback".into(),
                    source_id: local.id,
                    relative_path: Some("lost.m4a".into()),
                    ..Song::default()
                },
                1.0,
            )
            .unwrap();
        let source = worker
            .repository
            .create_source(&Source {
                dir_path: "https://user@example.test/".into(),
                source_type: Some("subsonic".into()),
                ..Source::default()
            })
            .unwrap();
        let cancelled = AtomicBool::new(false);
        let remote_song = |id: &str, title: &str| subsonic::RemoteSong {
            id: id.into(),
            title: title.into(),
            artist: String::new(),
            album: String::new(),
            album_artist: String::new(),
            track: None,
            disc_number: None,
            year: None,
            duration: None,
            size: None,
            suffix: "flac".into(),
            sampling_rate: None,
            bit_depth: None,
            cover_art: None,
            path: None,
        };
        worker
            .repository
            .publish_remote_scan(
                &source,
                &[vec![
                    remote_song("first", "First"),
                    remote_song("fallback", "Fallback"),
                ]],
                2,
                Some(1.0),
                1.0,
                &cancelled,
            )
            .unwrap();
        let source_id = source.id.unwrap();
        let remote_id = worker
            .repository
            .song_at_source_path(source_id, "first")
            .unwrap()
            .unwrap()
            .id
            .unwrap();
        worker.repository.mark_song_for_copy(remote_id).unwrap();
        let fail = |_: &Source, _: &str, path: &Path, _: &AtomicBool, _: &mut dyn FnMut(u64)| {
            fs::write(path, b"unfinished")?;
            Err(io::Error::other("HTTP status 503"))
        };
        let mut fail = fail;
        let job = worker.next_download(None, &|_| false).unwrap().unwrap();
        assert_eq!(job.song().id, Some(remote_id));
        assert!(
            job.download_with(&cancelled, &mut |_| {}, &mut fail)
                .is_err()
        );
        worker.fail_download(remote_id).unwrap();
        let state = |worker: &LibraryWorker| {
            let song = worker.repository.get_song(remote_id).unwrap();
            song.unwrap().file_state
        };
        assert_eq!(state(&worker), FileState::Failed);
        assert!(
            worker.next_download(None, &|_| false).unwrap().is_none(),
            "a failed song is tried again only while it is kept"
        );
        worker.repository.mark_song_for_copy(remote_id).unwrap();
        worker
            .repository
            .forget_songs_for_copy(&[remote_id])
            .unwrap();
        assert_eq!(state(&worker), FileState::BookmarkOnly);
        let mut download = |server: &Source,
                            id: &str,
                            path: &Path,
                            _: &AtomicBool,
                            progress: &mut dyn FnMut(u64)| {
            assert_eq!(server.id, Some(source_id));
            assert_eq!(path.file_name().unwrap(), format!("{id}.flac").as_str());
            fs::write(path, b"audio bytes")?;
            progress(11);
            Ok(11)
        };
        let local_id = local_song.id.unwrap();
        worker.repository.mark_song_for_copy(local_id).unwrap();
        assert_eq!(
            worker
                .process_copy_queue_with(
                    3.0,
                    &cancelled,
                    &mut |_, _| cancelled.store(true, Ordering::Relaxed),
                    &mut download
                )
                .unwrap_err()
                .kind(),
            io::ErrorKind::Interrupted
        );
        let song = worker.repository.get_song(local_id).unwrap().unwrap();
        assert_eq!(song.file_state, FileState::CopyPending);
        assert!(!documents.join("Music/fallback.flac").exists());
        cancelled.store(false, Ordering::Relaxed);
        let mut progress = Vec::new();
        assert_eq!(
            worker
                .process_copy_queue_with(
                    4.0,
                    &cancelled,
                    &mut |id, bytes| progress.push((id, bytes)),
                    &mut download
                )
                .unwrap()
                .copied,
            1
        );
        assert_eq!(progress, [(local_id, 11)]);
        let song = worker.repository.get_song(local_id).unwrap().unwrap();
        assert_eq!(song.file_state, FileState::Copied);
        assert_eq!(
            fs::read(documents.join(song.local_file_path.unwrap())).unwrap(),
            b"audio bytes"
        );
        assert_eq!(song.source_id, local.id);
    }

    #[test]
    fn worker_copies_only_requests_retries_pins_and_evicts_only_unprotected_managed_files() {
        let root = std::env::temp_dir().join(format!(
            "lw-cache-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let documents = root.join("Documents");
        let music = documents.join("Music");
        let added = documents.join("Added Files");
        fs::create_dir_all(&music).unwrap();
        fs::create_dir_all(&added).unwrap();
        let original = added.join("original.flac");
        fs::write(&original, [7; 100]).unwrap();
        let prefs = Preferences::open(Some(&format!(
            "localwave-cache-test-{}",
            std::process::id()
        )))
        .unwrap();
        let mut worker = LibraryWorker::open(
            &root.join("library.sqlite"),
            prefs,
            AppPaths {
                documents: documents.clone(),
                caches: root.join("Caches"),
                temporary: root.join("tmp"),
                test_database: None,
            },
            crate::library::headless_table_styles(),
        )
        .unwrap();
        let mut songs = Vec::new();
        for (index, name) in ["old", "recent", "pinned", "active", "queued"]
            .into_iter()
            .enumerate()
        {
            let path = music.join(format!("{name}.flac"));
            fs::write(&path, [index as u8; 4]).unwrap();
            fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_times(
                    fs::FileTimes::new()
                        .set_modified(UNIX_EPOCH + Duration::from_secs(index as u64)),
                )
                .unwrap();
            songs.push(
                worker
                    .repository
                    .upsert_song(
                        &Song {
                            song_key: index as i64 + 1,
                            title: name.into(),
                            bookmark: Some(vec![42]),
                            local_file_path: Some(format!("Music/{name}.flac")),
                            file_state: FileState::Copied,
                            ..Song::default()
                        },
                        100.0,
                    )
                    .unwrap(),
            );
        }
        let alias = worker
            .repository
            .upsert_song(
                &Song {
                    song_key: 99,
                    title: "Other owner".into(),
                    local_file_path: songs[2].local_file_path.clone(),
                    file_state: FileState::Copied,
                    ..Song::default()
                },
                100.0,
            )
            .unwrap();
        let unowned = music.join("not-yet-in-database.flac");
        fs::write(&unowned, [8, 8, 8]).unwrap();
        fs::write(music.join("unfinished.partial"), [0; 100]).unwrap();
        fs::create_dir_all(music.join("Folder")).unwrap();
        fs::write(music.join("Folder/original.flac"), [6; 100]).unwrap();
        std::os::unix::fs::symlink(&original, music.join("original-link.flac")).unwrap();
        let protection = worker.preferences.cache_protection();
        worker.preferences.set_pinned(songs[2].id.unwrap(), true);
        assert!(!protection.is_current());
        let managed = music.canonicalize().unwrap();
        let protected_path = managed.join("pinned.flac");
        let mut eviction = Evict {
            repository: &worker.repository,
            preferences: &worker.preferences,
            protection,
            root: managed,
            owners: HashMap::from([(
                protected_path.clone(),
                vec![Owner {
                    song_id: songs[2].id.unwrap(),
                    stored_path: "Music/pinned.flac".into(),
                    state: FileState::Copied,
                }],
            )]),
        };
        assert!(
            !eviction
                .remove_if_unprotected(&File {
                    path: protected_path,
                    bytes: 4,
                    last_use: 2.0
                })
                .unwrap()
        );
        drop(eviction);
        worker
            .preferences
            .set_cache_protection(songs[3].id, Some(&unowned), &[music.join("queued.flac")])
            .unwrap();
        assert_eq!(worker.cached_byte_count().unwrap(), 23);
        let evicted = worker.enforce_cache_bytes(19).unwrap();
        assert_eq!((evicted.files, evicted.remaining_bytes), (1, 19));
        assert!(!music.join("old.flac").exists());
        let old = worker
            .repository
            .get_song(songs[0].id.unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(old.local_file_path, None);
        assert_eq!(old.file_state, FileState::BookmarkOnly);
        assert_eq!(old.bookmark, Some(vec![42]));
        let evicted = worker.enforce_cache_bytes(0).unwrap();
        assert_eq!((evicted.files, evicted.remaining_bytes), (1, 15));
        for name in [
            "pinned.flac",
            "active.flac",
            "queued.flac",
            "not-yet-in-database.flac",
        ] {
            assert!(music.join(name).exists());
        }
        assert_eq!(
            worker
                .repository
                .get_song(alias.id.unwrap())
                .unwrap()
                .unwrap()
                .local_file_path,
            songs[2].local_file_path
        );
        assert_eq!(fs::read(&original).unwrap(), [7; 100]);
        assert!(music.join("unfinished.partial").exists());
        assert!(music.join("Folder/original.flac").exists());
        let source = worker
            .repository
            .create_source(&Source {
                dir_path: text(&added).unwrap().into(),
                bookmark: Some(lw_apple_sys::bookmarks::create(&added).unwrap()),
                created_at: 100.0,
                ..Source::default()
            })
            .unwrap()
            .id
            .unwrap();
        let pending = worker
            .repository
            .upsert_song(
                &Song {
                    song_key: 1000,
                    title: "Pending".into(),
                    source_id: Some(source),
                    relative_path: Some("original.flac".into()),
                    ..Song::default()
                },
                100.0,
            )
            .unwrap();
        let cancelled = AtomicBool::new(false);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs_f64();
        assert_eq!(
            worker
                .process_copy_queue(now, &cancelled, &mut |_, _| {})
                .unwrap()
                .copied,
            0
        );
        worker
            .repository
            .mark_song_for_copy(pending.id.unwrap())
            .unwrap();
        let mut reported = 0;
        assert_eq!(
            worker
                .process_copy_queue(now, &cancelled, &mut |id, bytes| {
                    assert_eq!(id, pending.id.unwrap());
                    reported = bytes;
                })
                .unwrap()
                .copied,
            1
        );
        assert_eq!(reported, 100);
        let copied = worker
            .repository
            .get_song(pending.id.unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(copied.file_state, FileState::Copied);
        let copied_path = documents.join(copied.local_file_path.unwrap());
        assert_eq!(fs::read(&copied_path).unwrap(), [7; 100]);
        let version = lw_apple_sys::audio::probe(&original, false).unwrap();
        assert_eq!(
            worker
                .preferences
                .import_snapshot()
                .cache_matches(
                    pending.id.unwrap(),
                    &copied_path,
                    version.modified,
                    version.size
                )
                .unwrap(),
            Some(true)
        );
        fs::copy(&original, added.join("duplicate.flac")).unwrap();
        let duplicate = worker
            .repository
            .upsert_song(
                &Song {
                    song_key: 1001,
                    title: "Duplicate".into(),
                    source_id: Some(source),
                    relative_path: Some("duplicate.flac".into()),
                    file_state: FileState::CopyPending,
                    ..Song::default()
                },
                100.0,
            )
            .unwrap();
        let before = worker.cached_byte_count().unwrap();
        assert_eq!(
            worker
                .process_copy_queue(now, &cancelled, &mut |_, _| {})
                .unwrap()
                .copied,
            1
        );
        assert_eq!(worker.cached_byte_count().unwrap(), before);
        let bookmark = lw_apple_sys::bookmarks::create(&original).unwrap();
        let legacy = worker
            .repository
            .upsert_song(
                &Song {
                    song_key: 1004,
                    title: "Legacy file bookmark".into(),
                    bookmark: Some(bookmark.clone()),
                    file_state: FileState::CopyPending,
                    ..Song::default()
                },
                100.0,
            )
            .unwrap();
        assert_eq!(
            worker
                .process_copy_queue(now, &cancelled, &mut |_, _| {})
                .unwrap()
                .copied,
            1
        );
        assert_eq!(worker.cached_byte_count().unwrap(), before);
        assert_eq!(
            worker
                .repository
                .get_song(legacy.id.unwrap())
                .unwrap()
                .unwrap()
                .bookmark,
            Some(bookmark)
        );
        let bytes = vec![11; 768 * 1024 + 37];
        fs::write(added.join("cancel.flac"), &bytes).unwrap();
        let cancel_song = worker
            .repository
            .upsert_song(
                &Song {
                    song_key: 1002,
                    title: "Cancel".into(),
                    source_id: Some(source),
                    relative_path: Some("cancel.flac".into()),
                    file_state: FileState::CopyPending,
                    ..Song::default()
                },
                100.0,
            )
            .unwrap();
        assert_eq!(
            worker
                .process_copy_queue(now, &cancelled, &mut |_, _| cancelled
                    .store(true, Ordering::Relaxed))
                .unwrap_err()
                .kind(),
            io::ErrorKind::Interrupted
        );
        assert_eq!(
            worker
                .repository
                .get_song(cancel_song.id.unwrap())
                .unwrap()
                .unwrap()
                .file_state,
            FileState::CopyPending
        );
        assert_eq!(
            fs::read_dir(&music)
                .unwrap()
                .filter(|entry| entry
                    .as_ref()
                    .unwrap()
                    .path()
                    .extension()
                    .is_some_and(|ext| ext == "partial"))
                .count(),
            1
        );
        cancelled.store(false, Ordering::Relaxed);
        assert_eq!(
            worker
                .process_copy_queue(now, &cancelled, &mut |_, _| {})
                .unwrap()
                .copied,
            1
        );
        let missing = worker
            .repository
            .upsert_song(
                &Song {
                    song_key: 1003,
                    title: "Missing".into(),
                    source_id: Some(source),
                    relative_path: Some("missing.flac".into()),
                    file_state: FileState::CopyPending,
                    ..Song::default()
                },
                100.0,
            )
            .unwrap();
        assert_eq!(
            worker
                .process_copy_queue(now, &cancelled, &mut |_, _| {})
                .unwrap()
                .failed
                .len(),
            1
        );
        assert_eq!(
            worker
                .repository
                .get_song(missing.id.unwrap())
                .unwrap()
                .unwrap()
                .file_state,
            FileState::Failed
        );
        assert_eq!(
            worker
                .process_copy_queue(now, &cancelled, &mut |_, _| {})
                .unwrap()
                .skipped,
            1
        );
        worker.preferences.set_pinned(missing.id.unwrap(), true);
        assert_eq!(
            worker
                .process_copy_queue(now, &cancelled, &mut |_, _| {})
                .unwrap()
                .failed
                .len(),
            1
        );
        fs::copy(&original, added.join("missing.flac")).unwrap();
        assert_eq!(
            worker
                .process_copy_queue(now, &cancelled, &mut |_, _| {})
                .unwrap()
                .copied,
            1
        );
        worker.preferences.set_pinned(missing.id.unwrap(), false);
        worker.preferences.set_pinned(songs[2].id.unwrap(), false);
        worker
            .preferences
            .set_cache_protection(None, None, &[])
            .unwrap();
        assert_eq!(worker.enforce_cache_bytes(0).unwrap().remaining_bytes, 0);
        assert_eq!(worker.cached_byte_count().unwrap(), 0);
        assert_eq!(
            worker
                .repository
                .get_song(duplicate.id.unwrap())
                .unwrap()
                .unwrap()
                .file_state,
            FileState::BookmarkOnly
        );
        assert_eq!(fs::read(&original).unwrap(), [7; 100]);
        assert_eq!(fs::read(added.join("cancel.flac")).unwrap(), bytes);
        let moved = documents.join("Old Music");
        fs::rename(&music, &moved).unwrap();
        std::os::unix::fs::symlink(&added, &music).unwrap();
        assert!(worker.enforce_cache_bytes(0).is_err());
        assert_eq!(fs::read(&original).unwrap(), [7; 100]);
    }
}
