//! Independent lyric jobs with bounded text and live access to original files.
use super::{LibraryWorker, check, db, subsonic};
use lw_apple_sys::{audio, bookmarks::Access, preferences::file_path};
use lw_core::{
    Song, Source,
    discovery::{Lyrics, MAX_LYRIC_BYTES, parse_lyrics},
};
use std::{
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

pub(crate) struct LyricsJob {
    pub song: Song,
    pub source: Option<Source>,
    cached: Option<PathBuf>,
    grant: Option<Vec<u8>>,
    network: bool,
    bytes: Option<Vec<u8>>,
}

impl LibraryWorker {
    pub(crate) fn lyrics_job(
        &self,
        id: i64,
        bytes: Option<Vec<u8>>,
    ) -> io::Result<Option<LyricsJob>> {
        let Some(song) = self.repository.get_song(id).map_err(db)? else {
            return Ok(None);
        };
        let source = song
            .source_id
            .map(|id| self.repository.source(id))
            .transpose()
            .map_err(db)?
            .flatten();
        let grant = source
            .as_ref()
            .filter(|source| source.source_type.as_deref() != Some("subsonic"))
            .and_then(|source| {
                source.bookmark.clone().or_else(|| {
                    let root = file_path(&source.dir_path).ok()?;
                    self.preferences
                        .bookmark(super::hash(&root).ok()?)
                        .ok()
                        .flatten()
                })
            });
        let cached = song.local_file_path.as_deref().and_then(|path| {
            if Path::new(path).is_absolute() {
                Some(path.into())
            } else {
                lw_core::file_access::source_file(&self.paths.documents, path).ok()
            }
        });
        Ok(Some(LyricsJob {
            song,
            source,
            cached,
            grant,
            network: !self.preferences.no_network(),
            bytes,
        }))
    }
}

impl LyricsJob {
    pub fn run(mut self, cancelled: &AtomicBool) -> io::Result<(Lyrics, Option<&'static str>)> {
        check(cancelled)?;
        if let Some(bytes) = self.bytes.take() {
            return Ok((parse_lyrics(&bytes)?, Some("Imported file")));
        }
        let remote_error = if let Some(source) = self
            .source
            .as_ref()
            .filter(|source| source.source_type.as_deref() == Some("subsonic"))
        {
            let id = self
                .song
                .relative_path
                .as_deref()
                .ok_or_else(|| io::Error::other("Missing server song ID"))?;
            if self.network {
                match subsonic::fetch_lyrics(
                    source,
                    id,
                    &self.song.title,
                    &self.song.artist,
                    cancelled,
                ) {
                    Ok(lyrics) if lyrics != Lyrics::None => {
                        return Ok((lyrics, Some("Music server")));
                    }
                    Ok(_) => None,
                    Err(error) => Some(error),
                }
            } else {
                Some(io::ErrorKind::NotConnected.into())
            }
        } else {
            None
        };
        check(cancelled)?;
        if let (Some(grant), Some(relative)) = (&self.grant, &self.song.relative_path) {
            let local = Access::resolve(grant).and_then(|grant| {
                let path = lw_core::file_access::source_file(grant.path(), relative)?;
                local_lyrics(&path, false, cancelled)
            });
            match local {
                Ok(found) if found.0 != Lyrics::None => return Ok(found),
                Err(error) if self.cached.is_none() => return Err(error),
                _ => {}
            }
        } else if let Some(bookmark) = &self.song.bookmark {
            match Access::resolve(bookmark)
                .and_then(|grant| local_lyrics(grant.path(), false, cancelled))
            {
                Ok(found) if found.0 != Lyrics::None => return Ok(found),
                Err(error) if self.cached.is_none() => return Err(error),
                _ => {}
            }
        }
        if let Some(path) = self.cached.as_ref() {
            let found = local_lyrics(path, true, cancelled)?;
            if found.0 != Lyrics::None {
                return Ok(found);
            }
        }
        if let Some(error) = remote_error {
            return Err(error);
        }
        Ok((Lyrics::None, None))
    }
}

fn local_lyrics(
    path: &Path,
    cached: bool,
    cancelled: &AtomicBool,
) -> io::Result<(Lyrics, Option<&'static str>)> {
    check(cancelled)?;
    if let Some(lyrics) = sidecar_lyrics(path, cached)? {
        return Ok((lyrics, Some("Lyrics beside audio")));
    }
    if !path.is_file() || !readable(path, cached) {
        return Err(io::ErrorKind::NotFound.into());
    }
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("flac"))
    {
        return Ok((Lyrics::None, None));
    }
    let mut lyrics = Lyrics::None;
    audio::read_with(path, cached, cancelled, &mut |readable| {
        if let Some(metadata) = lw_core::flac::Metadata::read(&mut File::open(readable)?)? {
            lyrics = lw_core::discovery::embedded_lyrics(&metadata.comments).unwrap_or_default();
        }
        Ok(())
    })?;
    let label = (lyrics != Lyrics::None).then_some("Embedded lyrics");
    Ok((lyrics, label))
}

pub(super) fn sidecar_lyrics(path: &Path, cached: bool) -> io::Result<Option<Lyrics>> {
    if let Some(parent) = path.parent().and_then(|p| p.canonicalize().ok()) {
        for extension in ["lrc", "txt"] {
            let sidecar = path.with_extension(extension);
            let Some(name) = sidecar.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let Ok(file) = lw_core::file_access::source_file(&parent, name) else {
                continue;
            };
            if !file.is_file() || !readable(&file, cached) {
                continue;
            }
            let mut bytes = Vec::new();
            File::open(file)?
                .take((MAX_LYRIC_BYTES + 1) as u64)
                .read_to_end(&mut bytes)?;
            let text = parse_lyrics(&bytes)?;
            if text != Lyrics::None {
                return Ok(Some(text));
            }
        }
    }
    Ok(None)
}

fn readable(path: &Path, cached: bool) -> bool {
    audio::probe(path, cached).is_ok_and(|info| {
        info.availability == audio::Availability::OnDevice
            || info.availability == audio::Availability::Unknown && !info.provider
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_local_sidecars_and_rejects_escaping_links() {
        let base = std::env::temp_dir().join(format!("lw-lyrics-sidecars-{}", std::process::id()));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        std::fs::create_dir_all(base.join("Album")).unwrap();
        let _cleanup = Cleanup(base.clone());
        let audio = base.join("Album/Song.flac");
        std::fs::write(audio.with_extension("lrc"), "[00:02.02]First made-up line").unwrap();
        let found = sidecar_lyrics(&audio, false).unwrap().unwrap();
        assert!(matches!(found, Lyrics::Synced(lines) if lines[0].start_ms == 2020));
        std::fs::remove_file(audio.with_extension("lrc")).unwrap();
        std::fs::write(base.join("Outside.lrc"), "[00:00.01]Outside made-up line").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(base.join("Outside.lrc"), audio.with_extension("lrc")).unwrap();
        assert_eq!(sidecar_lyrics(&audio, false).unwrap(), None);
    }
}
