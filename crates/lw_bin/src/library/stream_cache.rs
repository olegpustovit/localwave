//! Only the transfer and staging run off the playback worker. Publish into Music and SQLite together
//! under the cache guard, after checking the song/import version and source identity.
use super::{LibraryWorker, cache::music_root, check, db, subsonic};
use lw_apple_sys::copy::CopiedFile;
use lw_core::{Song, Source};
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
    pub(crate) fn download(self, cancelled: &AtomicBool) -> io::Result<StreamCacheCopy> {
        self.download_with(cancelled, &mut subsonic::download)
    }

    pub(super) fn download_with(
        self,
        cancelled: &AtomicBool,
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
            &mut |_| {},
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
    pub(crate) fn save_stream_cache(&self, copy: StreamCacheCopy) -> io::Result<Option<i64>> {
        let StreamCacheCopy {
            job, file, salt, ..
        } = &copy;
        if self.preferences.no_network() || music_root(&self.paths.documents)? != job.music {
            return Ok(None);
        }
        let id = job.song.id.unwrap();
        let name = format!("{}-{salt}.{}", job.remote_id, job.extension);
        let stored = format!("Music/{name}");
        let path = job.music.join(name);
        let _guard = self.preferences.cache_guard();
        // Both paths are in the same cache directory tree. Avoid overwriting any existing copy.
        fs::hard_link(&file.path, &path)?;
        match self
            .repository
            .save_stream_cache(&job.song, &stored, &job.source, &job.remote_id)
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
