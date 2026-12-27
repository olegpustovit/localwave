//! OpenSubsonic's catalog is separate from the Swift-compatible song and source-path indexes.
use crate::catalog::{remove_missing_song, require_source_version};
use crate::models::{supports_audio, valid_relative_path};
use crate::repository::{query_songs, required, store_song};
use crate::{FileAvailability, FileState, LibraryRepository, Song, Source, hash_string, song_key};
use Value::{Integer, Null, Real, Text};
use lw_sqlite::{Connection, Error, Result, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

const SQLITE_INTERRUPT: i32 = 9;
// Bump when unchanged server data needs to be interpreted again.
const REMOTE_SYNC_FORMAT: i64 = 3;

pub struct RemoteSong {
    pub credits: crate::discovery::Credits,
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub track: Option<i64>,
    pub disc_number: Option<i64>,
    pub year: Option<i64>,
    pub duration: Option<f64>,
    pub size: Option<i64>,
    pub suffix: String,
    pub sampling_rate: Option<f64>,
    pub bit_depth: Option<i64>,
    pub bitrate_kbps: Option<i64>,
    pub cover_art: Option<String>,
    pub path: Option<String>,
}

impl RemoteSong {
    pub fn valid_id(id: &str) -> bool {
        id.len() <= 4096
            && valid_relative_path(id)
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    }

    pub fn is_supported(&self) -> bool {
        Self::valid_id(&self.id)
            && self.suffix.bytes().all(|b| b.is_ascii_alphanumeric())
            && supports_audio(&format!("x.{}", self.suffix))
            && self.size.is_none_or(|size| size >= 0)
    }
}

impl LibraryRepository {
    pub fn remote_sync_format_is_current(&self, source_id: i64) -> Result<bool> {
        let mut current = false;
        self.db.query(
            "SELECT 1 FROM sources WHERE id=? AND remoteSyncFormat=?",
            &[Integer(source_id), Integer(REMOTE_SYNC_FORMAT)],
            &mut |_| {
                current = true;
                Ok(())
            },
        )?;
        Ok(current)
    }

    pub fn remote_song_for_key(&self, song_key: i64) -> Result<Option<(i64, String)>> {
        let mut found = None;
        self.db.query(
            "SELECT sourceId,remoteId FROM remote_songs WHERE songKey=? ORDER BY sourceId,remoteId LIMIT 1",
            &[Integer(song_key)],
            &mut |row| {
                found = Some((required(row.integer(0)?)?, required(row.text(1)?)?.into()));
                Ok(())
            },
        )?;
        Ok(found)
    }

    pub fn remote_backup_candidates(&self, source_id: i64) -> Result<Vec<Song>> {
        query_songs(
            &self.db,
            "WHERE NOT EXISTS(SELECT 1 FROM sources src WHERE src.id=s.sourceId AND src.type='subsonic') AND NOT EXISTS(SELECT 1 FROM remote_songs r WHERE r.songKey=s.songKey AND r.sourceId=?) ORDER BY s.id",
            &[Integer(source_id)],
        )
    }

    pub fn remote_song_suffix(&self, source_id: i64, remote_id: &str) -> Result<Option<String>> {
        let mut suffix = None;
        self.db.query(
            "SELECT suffix FROM remote_songs WHERE sourceId=? AND remoteId=?",
            &[Integer(source_id), Text(remote_id)],
            &mut |row| {
                suffix = row.text(0)?.map(str::to_owned);
                Ok(())
            },
        )?;
        Ok(suffix)
    }

    /// One cover candidate and any previously saved artwork for each album in the scan.
    pub fn remote_album_covers(&self, source: i64) -> Result<Vec<RemoteAlbumCover>> {
        let mut albums = Vec::new();
        self.db.query(
            "SELECT COALESCE(NULLIF(s.albumArtist,''),s.artist),s.album,MAX(r.coverArt),
                    MAX(NULLIF(s.coverArtPath,'')),MAX(r.runId),COUNT(*)=COUNT(NULLIF(s.coverArtPath,'')),MIN(s.id)
             FROM songs s JOIN remote_songs r ON r.sourceId=s.sourceId AND r.remoteId=s.relativePath
             WHERE s.sourceId=? AND s.album<>''
             GROUP BY 1,2 HAVING MAX(r.coverArt) IS NOT NULL ORDER BY MIN(s.id)",
            &[Integer(source)],
            &mut |row| {
                albums.push(RemoteAlbumCover {
                    artist: required(row.text(0)?)?.into(),
                    album: required(row.text(1)?)?.into(),
                    remote_id: required(row.text(2)?)?.into(),
                    stored_path: row.text(3)?.map(str::to_owned),
                    run: required(row.integer(4)?)?,
                    complete: required(row.integer(5)?)? != 0,
                    first_song: required(row.integer(6)?)?,
                });
                Ok(())
            },
        )?;
        Ok(albums)
    }

    pub fn save_remote_album_cover(
        &self,
        source: i64,
        album: &RemoteAlbumCover,
        path: &str,
    ) -> Result<bool> {
        Ok(self.db.execute(
            "UPDATE songs AS s INDEXED BY lw_songs_album SET coverArtPath=? WHERE sourceId=? AND album=?
             AND COALESCE(NULLIF(albumArtist,''),artist)=? AND coverArtPath IS NOT ?
             AND (NULLIF(coverArtPath,'') IS NULL OR coverArtPath IS ?)
             AND EXISTS (SELECT 1 FROM remote_songs r
                         WHERE r.sourceId=s.sourceId AND r.remoteId=s.relativePath AND r.runId=?)",
            &[
                Text(path),
                Integer(source),
                Text(&album.album),
                Text(&album.artist),
                Text(path),
                album.stored_path.as_deref().map_or(Null, Text),
                Integer(album.run),
            ],
        )? > 0)
    }

    /// Convert a server date to the millisecond precision of the sources table.
    pub fn remote_scan_time(&self, timestamp: &str) -> Result<Option<f64>> {
        let mut time = None;
        self.db.query(
            "SELECT ROUND((julianday(?) - 2440587.5) * 86400000) / 1000",
            &[Text(timestamp)],
            &mut |row| {
                time = row.real(0)?;
                Ok(())
            },
        )?;
        Ok(time)
    }

    pub fn set_remote_sync_error(
        &mut self,
        expected: &Source,
        message: Option<&str>,
    ) -> Result<()> {
        self.db.transaction(|db| {
            let id = remote_source_id(db, expected)?;
            db.execute(
                "UPDATE sources SET syncError=? WHERE id=?",
                &[message.map_or(Null, Text), Integer(id)],
            )?;
            Ok(())
        })
    }

    /// Publish the batches atomically. First refreshes and unverified scans only merge.
    /// A None result means cancelled.
    pub fn publish_remote_scan(
        &mut self,
        expected: &Source,
        pages: &[Vec<RemoteSong>],
        scan_count: i64,
        last_scan: Option<f64>,
        now: f64,
        cancelled: &AtomicBool,
    ) -> Result<Option<usize>> {
        let mut keys = HashMap::new();
        for song in pages.iter().flatten() {
            if !song.is_supported() {
                return Err(Error::invalid("Invalid remote song"));
            }
            let key = song_key(&song.artist, &song.title, &song.album);
            if keys.insert(song.id.as_str(), key).is_some() {
                return Err(Error::invalid("Duplicate remote song ID"));
            }
        }
        let prune = match (expected.id, last_scan) {
            (Some(id), Some(_)) => self.remote_sync_format_is_current(id)?,
            _ => false,
        };
        let result = self.db.transaction(|db| {
            let id = remote_source_id(db, expected)?;
            let mut last_run = 0;
            db.query("SELECT COALESCE(MAX(runId),0) FROM remote_songs WHERE sourceId=?", &[Integer(id)], &mut |row| {
                last_run = required(row.integer(0)?)?;
                Ok(())
            })?;
            let run = last_run.checked_add(1).ok_or_else(|| Error::invalid("Remote scan identity exhausted"))?;
            for page in pages {
                check_cancelled(cancelled)?;
                db.execute_batch("SAVEPOINT remote_page")?;
                for song in page {
                    let key = keys[song.id.as_str()];
                    db.execute("INSERT INTO remote_songs(sourceId,remoteId,songKey,path,size,suffix,duration,coverArt,runId) VALUES (?,?,?,?,?,?,?,?,?) ON CONFLICT(sourceId,remoteId) DO UPDATE SET songKey=excluded.songKey,path=excluded.path,size=excluded.size,suffix=excluded.suffix,duration=excluded.duration,coverArt=excluded.coverArt,runId=excluded.runId", &[
                        Integer(id), Text(&song.id), Integer(key), song.path.as_deref().map_or(Null, Text),
                        song.size.map_or(Null, Integer), Text(&song.suffix), song.duration.map_or(Null, Real),
                        song.cover_art.as_deref().map_or(Null, Text), Integer(run),
                    ])?;
                    let saved = query_songs(db, "WHERE s.sourceId=? AND s.relativePath=? LIMIT 1", &[Integer(id), Text(&song.id)])?.pop();
                    // Refresh existing rows in place even when their new key matches another song.
                    if saved.is_none() && same_key_present(db, id, song.id.as_str(), key, &keys, prune)? {
                        continue;
                    }
                    let mut saved = saved.unwrap_or_else(|| Song {
                        path_hash: hash_string(&format!("{id}/{}", song.id)),
                        created_at: now,
                        source_id: Some(id),
                        relative_path: Some(song.id.clone()),
                        source_availability: Some(FileAvailability::InCloud),
                        ..Song::default()
                    });
                    saved.song_key = key;
                    saved.title.clone_from(&song.title);
                    saved.artist.clone_from(&song.artist);
                    saved.album.clone_from(&song.album);
                    saved.album_artist.clone_from(&song.album_artist);
                    saved.track_number = song.track;
                    saved.disc_number = song.disc_number;
                    saved.release_year = song.year;
                    saved.duration = song.duration;
                    saved.file_size = song.size;
                    saved.file_extension = Some(song.suffix.clone());
                    saved.sample_rate = song.sampling_rate;
                    saved.bit_depth = song.bit_depth;
                    saved.bitrate_kbps = song.bitrate_kbps;
                    let saved = store_song(db, &saved, now, &mut self.song_fts, false)?;
                    crate::discovery::store_credits(db, required(saved.id)?, &song.credits)?;
                }
                db.execute_batch("RELEASE remote_page")?;
            }
            check_cancelled(cancelled)?;
            let removed = if prune {
                db.execute("DELETE FROM remote_songs WHERE sourceId=? AND runId<>?", &[Integer(id), Integer(run)])?;
                prune_remote_songs(db, id)?
            } else {
                0
            };
            let stamp = now.max(expected.updated_at.unwrap_or(expected.created_at) + 0.001);
            let sync_format = last_scan.map_or(0, |_| REMOTE_SYNC_FORMAT);
            db.execute("UPDATE sources SET totalPaths=?,syncError=NULL,lastSyncedAt=strftime('%Y-%m-%dT%H:%M:%f',?,'unixepoch'),updatedAt=strftime('%Y-%m-%dT%H:%M:%f',?,'unixepoch'),remoteSyncFormat=? WHERE id=?", &[Integer(scan_count), last_scan.map_or(Null, Real), Real(stamp), Integer(sync_format), Integer(id)])?;
            check_cancelled(cancelled)?;
            Ok(removed)
        });
        self.song_fts.invalidate();
        match result {
            Err(error) if error.code == SQLITE_INTERRUPT => Ok(None),
            result => result.map(Some),
        }
    }
}

pub struct RemoteAlbumCover {
    pub artist: String,
    pub album: String,
    pub remote_id: String,
    pub stored_path: Option<String>,
    run: i64,
    pub complete: bool,
    pub first_song: i64,
}

fn check_cancelled(cancelled: &AtomicBool) -> Result<()> {
    if cancelled.load(Ordering::Relaxed) {
        Err(Error {
            code: SQLITE_INTERRUPT,
            message: "Remote scan cancelled".into(),
        })
    } else {
        Ok(())
    }
}

fn remote_source_id(db: &Connection, expected: &Source) -> Result<i64> {
    let source = require_source_version(db, expected)?;
    if source.source_type.as_deref() != Some("subsonic")
        || source.last_synced_at != expected.last_synced_at
        || source.total_paths != expected.total_paths
    {
        return Err(Error::invalid(
            "This server source changed during sync; try again",
        ));
    }
    required(source.id)
}

fn same_key_present(
    db: &Connection,
    id: i64,
    remote_id: &str,
    key: i64,
    keys: &HashMap<&str, i64>,
    complete: bool,
) -> Result<bool> {
    let mut present = false;
    db.query(
        "SELECT sourceId,relativePath,localFilePath IS NOT NULL FROM songs WHERE songKey=? AND NOT (sourceId IS ? AND relativePath IS ?)",
        &[Integer(key), Integer(id), Text(remote_id)],
        &mut |row| {
            // A vanished or retagged ID must not suppress a new row for its old key.
            present |= row.integer(0)? != Some(id)
                || row.integer(2)? == Some(1)
                || row.text(1)?.and_then(|path| keys.get(path)).map_or(!complete, |found| *found == key);
            Ok(())
        },
    )?;
    Ok(present)
}

fn prune_remote_songs(db: &Connection, source_id: i64) -> Result<usize> {
    let mut missing = Vec::new();
    db.query("SELECT s.id,s.isFavorite,EXISTS(SELECT 1 FROM playlist_songs WHERE songId=s.id),
        (SELECT g.id FROM songs g LEFT JOIN sources src ON src.id=g.sourceId
         WHERE g.songKey=s.songKey AND g.id<>s.id AND (g.localFilePath IS NOT NULL OR src.type IS NOT 'subsonic'
           OR EXISTS(SELECT 1 FROM remote_songs r WHERE r.sourceId=g.sourceId AND r.remoteId=g.relativePath))
         ORDER BY g.id LIMIT 1)
        FROM songs s WHERE s.sourceId=? AND s.localFilePath IS NULL AND s.fileState<>?
          AND NOT EXISTS(SELECT 1 FROM remote_songs r WHERE r.sourceId=s.sourceId AND r.remoteId=s.relativePath)",
        &[Integer(source_id), Integer(FileState::Copied as i64)], &mut |row| {
            missing.push((required(row.integer(0)?)?, row.integer(1)? == Some(1), row.integer(2)? == Some(1), row.integer(3)?));
            Ok(())
        })?;
    let mut removed = 0;
    for (id, favorite, listed, twin) in missing {
        removed += remove_missing_song(db, id, favorite, listed, twin)?;
    }
    Ok(removed)
}
