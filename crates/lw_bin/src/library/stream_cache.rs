//! Only the transfer and staging run off the playback worker. Publish into Music and SQLite together
//! under the cache guard, after checking the song/import version and source identity.
use super::{LibraryWorker, cache::music_root, check, db, subsonic};
use lw_apple_sys::copy::CopiedFile;
use lw_core::{FileState, Song, Source};
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

pub(crate) struct StreamCacheJob {
    pub(super) song: Song,
    pub(super) source: Source,
    pub(super) remote_id: String,
    pub(super) extension: String,
    pub(super) music: PathBuf,
}

pub(crate) struct StreamCacheCopy {
    job: StreamCacheJob,
    stage: PathBuf,
    file: CopiedFile,
    salt: String,
}

impl Drop for StreamCacheCopy {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.file.path);
        let _ = fs::remove_dir(&self.stage);
    }
}

impl StreamCacheJob {
    pub(crate) fn song(&self) -> &Song {
        &self.song
    }
    pub(crate) fn download(
        self,
        cancelled: &AtomicBool,
        progress: &mut dyn FnMut(u64),
    ) -> io::Result<StreamCacheCopy> {
        self.download_with(cancelled, progress, &mut subsonic::download)
    }

    pub(super) fn download_with(
        self,
        cancelled: &AtomicBool,
        progress: &mut dyn FnMut(u64),
        download: &mut subsonic::Download<'_>,
    ) -> io::Result<StreamCacheCopy> {
        check(cancelled)?;
        let salt = subsonic::Server::salt()?;
        let stage = self.music.join(format!(".stream-{salt}"));
        fs::create_dir_all(&self.music)?;
        fs::create_dir(&stage)?;
        match subsonic::download_to_cache(
            &self.source,
            &self.remote_id,
            &self.extension,
            &stage,
            cancelled,
            progress,
            download,
        ) {
            Ok(file) => {
                let copy = StreamCacheCopy {
                    job: self,
                    stage,
                    file,
                    salt,
                };
                // Subsonic can return HTTP 200 with a JSON error instead of audio.
                lw_apple_sys::player::Prepared::open(&copy.file.path, 1, 1, true, cancelled)?;
                Ok(copy)
            }
            Err(error) => {
                let _ = fs::remove_dir(&stage);
                Err(error)
            }
        }
    }
}

impl LibraryWorker {
    /// The next kept server song still to download, `first` (the playing song) ahead of the others.
    pub(crate) fn next_download(
        &self,
        first: Option<i64>,
        skip: &dyn Fn(i64) -> bool,
    ) -> io::Result<Option<StreamCacheJob>> {
        let kept = self.preferences.import_snapshot();
        let songs = self.repository.songs_needing_download(first).map_err(db)?;
        let Some(song) = songs.into_iter().find(|song| {
            let id = song.id.unwrap();
            !skip(id) && (song.file_state != FileState::Failed || kept.pinned(id))
        }) else {
            return Ok(None);
        };
        let source = self
            .server_source(&song)?
            .ok_or_else(|| io::Error::other("The song's server was removed"))?;
        let remote_id = song
            .relative_path
            .clone()
            .ok_or_else(|| io::Error::other("Server song ID is missing"))?;
        let extension = self
            .repository
            .remote_song_suffix(source.id.unwrap(), &remote_id)
            .map_err(db)?
            .or_else(|| song.file_extension.clone())
            .ok_or_else(|| io::Error::other("Server audio format is missing"))?;
        Ok(Some(StreamCacheJob {
            song,
            source,
            remote_id,
            extension,
            music: music_root(&self.paths.documents)?,
        }))
    }
    /// A kept song whose download failed for good offers Retry; one no longer waiting stays as it is.
    pub(crate) fn fail_download(&self, id: i64) -> io::Result<()> {
        if let Some(song) = self.repository.get_song(id).map_err(db)?
            && song.file_state == FileState::CopyPending
        {
            let path = song.local_file_path.as_deref();
            self.repository
                .update_cached_file(id, path, FileState::Failed, song.file_state, path)
                .map_err(db)?;
        }
        Ok(())
    }
    pub(crate) fn save_stream_cache(&self, copy: StreamCacheCopy) -> io::Result<Option<i64>> {
        let StreamCacheCopy {
            job, file, salt, ..
        } = &copy;
        if self.preferences.no_network() || music_root(&self.paths.documents)? != job.music {
            return Ok(None);
        }
        let id = job.song.id.unwrap();
        // Keeping the song, or its last copy failing, during the transfer changes only its state: the file still fits.
        let Some(song) = self.repository.get_song(id).map_err(db)?.filter(|song| {
            song.file_state != FileState::Copied
                && (song.song_key, song.path_hash, song.source_id)
                    == (job.song.song_key, job.song.path_hash, job.song.source_id)
                && song.relative_path == job.song.relative_path
        }) else {
            return Ok(None);
        };
        let name = format!("{}-{salt}.{}", job.remote_id, job.extension);
        let stored = format!("Music/{name}");
        let path = job.music.join(name);
        let _guard = self.preferences.cache_guard();
        // Both paths are in the same cache directory tree. Avoid overwriting any existing copy.
        fs::hard_link(&file.path, &path)?;
        match self
            .repository
            .save_stream_cache(&song, &stored, &job.source, &job.remote_id)
            .map_err(db)
        {
            Ok(true) => {
                self.preferences
                    .set_cache_version(id, Some(&path), file.modified, file.size)?;
                Ok(Some(id))
            }
            result => {
                let _ = fs::remove_file(path);
                result.map(|_| None)
            }
        }
    }
}
