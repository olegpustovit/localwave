use super::{ArtistCredit, Credits, LyricLine, Lyrics, ReleaseKind};
use crate::{LibraryRepository, repository::required};
use lw_sqlite::Value::{Integer, Null, Text};
use lw_sqlite::{Connection, Result};
use std::collections::HashMap;

pub(crate) fn store_credits(db: &Connection, song: i64, data: &Credits) -> Result<()> {
    db.execute(
        "DELETE FROM lw_discovery_credit WHERE songId=?",
        &[Integer(song)],
    )?;
    if *data == Credits::default() {
        db.execute(
            "DELETE FROM lw_discovery_song WHERE songId=?",
            &[Integer(song)],
        )?;
        return Ok(());
    }
    let types = data
        .release_types
        .iter()
        .map(|kind| kind.label())
        .collect::<Vec<_>>()
        .join("\n");
    db.execute(
        "INSERT OR REPLACE INTO lw_discovery_song(songId,displayArtist,releaseTypes,releaseTrackCount,genres,remixersComplete) VALUES (?,?,?,?,?,?)",
        &[
            Integer(song),
            Text(&data.display_artist),
            Text(&types),
            data.release_track_count
                .and_then(|count| i64::try_from(count).ok())
                .map_or(Null, Integer),
            Text(&data.genres.join("\n")),
            Integer(i64::from(data.remixers_complete)),
        ],
    )?;
    for (role, artists) in [
        (0, &data.artists),
        (1, &data.album_artists),
        (2, &data.remixers),
    ] {
        for (index, artist) in artists.iter().enumerate() {
            db.execute(
                "INSERT INTO lw_discovery_credit VALUES (?,?,?,?,?)",
                &[
                    Integer(song),
                    Integer(role),
                    Integer(index as i64),
                    artist.id.as_deref().map_or(Null, Text),
                    Text(&artist.name),
                ],
            )?;
        }
    }
    Ok(())
}

pub(crate) fn store_lyrics(
    db: &Connection,
    song: i64,
    lyrics: &Lyrics,
    source: Option<&str>,
) -> Result<()> {
    if matches!(lyrics, Lyrics::Loading | Lyrics::Error(_)) {
        return Ok(());
    }
    db.execute(
        "DELETE FROM lw_discovery_lyrics WHERE songId=?",
        &[Integer(song)],
    )?;
    let write = |position, start, text, stanza_start| {
        db.execute(
        "INSERT INTO lw_discovery_lyrics(songId,position,startMs,text,source,stanzaStart) SELECT ?,?,?,?,?,? WHERE EXISTS(SELECT 1 FROM songs WHERE id=?)",
        &[Integer(song), Integer(position), start, Text(text), source.map_or(Null, Text), Integer(i64::from(stanza_start)), Integer(song)],
    )
    };
    match lyrics {
        Lyrics::Synced(lines) => {
            for (index, line) in lines.iter().enumerate() {
                write(
                    index as i64,
                    Integer(i64::try_from(line.start_ms).unwrap_or(i64::MAX)),
                    &line.text,
                    line.stanza_start,
                )?;
            }
        }
        Lyrics::Plain(text) => {
            write(0, Null, text, false)?;
        }
        Lyrics::None => {
            write(-1, Null, "", false)?;
        }
        Lyrics::Loading | Lyrics::Error(_) => unreachable!(),
    }
    Ok(())
}

pub(crate) fn store_imported_lyrics(
    db: &Connection,
    song: i64,
    lyrics: &Lyrics,
    source: &str,
) -> Result<()> {
    if !has_manual_lyrics(db, song)? {
        store_lyrics(db, song, lyrics, Some(source))?;
    }
    Ok(())
}

fn has_manual_lyrics(db: &Connection, song: i64) -> Result<bool> {
    let mut manual = false;
    db.query(
        "SELECT 1 FROM lw_discovery_lyrics WHERE songId=? AND source='Imported file' LIMIT 1",
        &[Integer(song)],
        &mut |_| {
            manual = true;
            Ok(())
        },
    )?;
    Ok(manual)
}

impl LibraryRepository {
    pub fn save_discovery_credits(&mut self, song: i64, data: &Credits) -> Result<()> {
        self.db.transaction(|db| {
            let mut exists = false;
            db.query(
                "SELECT 1 FROM songs WHERE id=?",
                &[Integer(song)],
                &mut |_| {
                    exists = true;
                    Ok(())
                },
            )?;
            if !exists {
                return Err(lw_sqlite::Error::invalid(
                    "The song is no longer in the library",
                ));
            }
            store_credits(db, song, data)
        })
    }

    pub fn discovery_credits(&self) -> Result<HashMap<i64, Credits>> {
        let mut credits = HashMap::new();
        self.db.query(
            "SELECT songId,displayArtist,releaseTypes,releaseTrackCount,genres,remixersComplete FROM lw_discovery_song",
            &[],
            &mut |row| {
                credits.insert(
                    required(row.integer(0)?)?,
                    Credits {
                        display_artist: required(row.text(1)?)?.to_owned(),
                        release_types: required(row.text(2)?)?
                            .lines()
                            .filter_map(ReleaseKind::from_tag)
                            .collect(),
                        remixers_complete: row.integer(5)? == Some(1),
                    genres: required(row.text(4)?)?.lines().map(str::to_owned).collect(),
                    release_track_count: row
                            .integer(3)?
                            .and_then(|count| usize::try_from(count).ok()),
                        ..Credits::default()
                    },
                );
                Ok(())
            },
        )?;
        self.db.query("SELECT songId,role,artistId,name FROM lw_discovery_credit ORDER BY songId,role,position", &[], &mut |row| {
            if let Some(data) = credits.get_mut(&required(row.integer(0)?)?) {
                let artists = match row.integer(1)? {
                    Some(0) => &mut data.artists,
                    Some(1) => &mut data.album_artists,
                    Some(2) => &mut data.remixers,
                    _ => return Ok(()),
                };
                artists.push(ArtistCredit { id: row.text(2)?.map(str::to_owned), name: required(row.text(3)?)?.to_owned() });
            }
            Ok(())
        })?;
        Ok(credits)
    }

    pub fn save_lyrics(&mut self, song: i64, lyrics: &Lyrics) -> Result<()> {
        self.db
            .transaction(|db| store_lyrics(db, song, lyrics, None))
    }

    pub fn has_manual_song_lyrics(&self, song: i64) -> Result<bool> {
        has_manual_lyrics(&self.db, song)
    }

    pub fn save_song_lyrics(
        &mut self,
        expected: &crate::Song,
        expected_source: Option<&crate::Source>,
        lyrics: &Lyrics,
        source: Option<&str>,
    ) -> Result<bool> {
        self.db.transaction(|db| {
            let id = required(expected.id)?;
            let Some(song) = crate::repository::get_song(db, id)? else {
                return Ok(false);
            };
            if song.song_key != expected.song_key
                || song.path_hash != expected.path_hash
                || song.relative_path != expected.relative_path
                || song.source_id != expected.source_id
            {
                return Ok(false);
            }
            if let Some(expected) = expected_source {
                let source_id = required(expected.id)?;
                if song.source_id != Some(source_id)
                    || !crate::catalog::source(db, source_id)?.is_some_and(|current| {
                        current.dir_path == expected.dir_path
                            && current.path_id == expected.path_id
                            && current.user_id == expected.user_id
                            && current.created_at == expected.created_at
                            && current.source_type == expected.source_type
                            && current.bookmark == expected.bookmark
                            && current.updated_at == expected.updated_at
                    })
                {
                    return Ok(false);
                }
            }
            if source != Some("Imported file") && has_manual_lyrics(db, id)? {
                return Ok(false);
            }
            store_lyrics(db, id, lyrics, source)?;
            Ok(true)
        })
    }

    pub fn discovery_lyric_sources(&self) -> Result<HashMap<i64, &'static str>> {
        let mut sources = HashMap::new();
        self.db.query(
            "SELECT songId,source FROM lw_discovery_lyrics WHERE position=0 AND source IS NOT NULL",
            &[],
            &mut |row| {
                let source = match row.text(1)? {
                    Some("Music server") => "Music server",
                    Some("Lyrics beside audio") => "Lyrics beside audio",
                    Some("Embedded lyrics") => "Embedded lyrics",
                    Some("Imported file") => "Imported file",
                    _ => return Ok(()),
                };
                sources.insert(required(row.integer(0)?)?, source);
                Ok(())
            },
        )?;
        Ok(sources)
    }

    pub fn discovery_lyrics(&self) -> Result<HashMap<i64, Lyrics>> {
        let mut lyrics = HashMap::new();
        self.db.query(
            "SELECT songId,position,startMs,text,stanzaStart FROM lw_discovery_lyrics ORDER BY songId,position",
            &[],
            &mut |row| {
                let id = required(row.integer(0)?)?;
                let text = required(row.text(3)?)?;
                match row.integer(2)?.and_then(|time| u64::try_from(time).ok()) {
                    Some(start_ms) => {
                        if let Lyrics::Synced(lines) = lyrics
                            .entry(id)
                            .or_insert_with(|| Lyrics::Synced(Vec::new()))
                        {
                            lines.push(LyricLine {
                                start_ms,
                                stanza_start: row.integer(4)? == Some(1),
                                text: text.to_owned(),
                            });
                        }
                    }
                    None => {
                        lyrics.insert(
                            id,
                            if row.integer(1)? == Some(-1) {
                                Lyrics::None
                            } else {
                                Lyrics::Plain(text.to_owned())
                            },
                        );
                    }
                }
                Ok(())
            },
        )?;
        Ok(lyrics)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FileState, Source, remote::RemoteSong};
    use std::sync::atomic::AtomicBool;

    #[test]
    fn build_26_resync_preserves_song_ids_favorites_playlists_and_cached_audio() {
        let mut repository = LibraryRepository::open(":memory:").unwrap();
        let source = repository
            .create_source(&Source {
                source_type: Some("subsonic".into()),
                ..Source::default()
            })
            .unwrap();
        let mut song = RemoteSong {
            credits: Credits::default(),
            id: "track-1".into(),
            title: "First".into(),
            artist: "Maker".into(),
            album: "Release".into(),
            album_artist: "Maker".into(),
            track: Some(5),
            disc_number: None,
            year: None,
            duration: None,
            size: None,
            suffix: "flac".into(),
            sampling_rate: None,
            bit_depth: None,
            bitrate_kbps: None,
            cover_art: None,
            path: None,
        };
        let cancel = AtomicBool::new(false);
        let mut pages = [vec![song]];
        repository
            .publish_remote_scan(&source, &pages, 1, Some(1.0), 2.0, &cancel)
            .unwrap();
        let id = repository.search_songs("", 1, 0).unwrap()[0].id.unwrap();
        let list = repository.create_playlist("Keep", 3.0).unwrap();
        repository.add_playlist_songs(list.id, &[id]).unwrap();
        repository.set_favorite(id, true).unwrap();
        let db = repository.db;
        db.execute_batch("DROP TRIGGER lw_discovery_delete; DROP TABLE lw_discovery_lyrics; DROP TABLE lw_discovery_credit; DROP TABLE lw_discovery_song;
            UPDATE sources SET remoteSyncFormat=2; UPDATE songs SET localFilePath='Music/first.flac', fileState=2;").unwrap();
        let mut upgraded = LibraryRepository::new(db).unwrap();
        let source = upgraded.source(source.id.unwrap()).unwrap().unwrap();
        assert!(
            !upgraded
                .remote_sync_format_is_current(source.id.unwrap())
                .unwrap()
        );
        song = pages[0].pop().unwrap();
        song.credits.display_artist = "Maker feat. Guest".into();
        song.credits.artists.push(ArtistCredit {
            id: Some("guest-1".into()),
            name: "Guest".into(),
        });
        song.credits.release_types = vec![ReleaseKind::Album];
        upgraded
            .publish_remote_scan(&source, &[vec![song]], 1, Some(1.0), 4.0, &cancel)
            .unwrap();
        let current = upgraded.get_song(id).unwrap().unwrap();
        assert_eq!(current.file_state, FileState::Copied);
        assert_eq!(current.local_file_path.as_deref(), Some("Music/first.flac"));
        assert_eq!(current.is_favorite, 1);
        assert_eq!(upgraded.playlist_songs(list.id).unwrap(), [current]);
        let facts = upgraded.discovery_credits().unwrap();
        assert_eq!(facts[&id].artists[0].id.as_deref(), Some("guest-1"));
        assert_eq!(facts[&id].display_artist, "Maker feat. Guest");
        assert_eq!(facts[&id].release_types, [ReleaseKind::Album]);
        let lyrics = Lyrics::Synced(vec![LyricLine {
            start_ms: 20,
            stanza_start: true,
            text: "A made-up line".into(),
        }]);
        upgraded.save_lyrics(id, &lyrics).unwrap();
        assert_eq!(
            upgraded.discovery_lyrics().unwrap().remove(&id),
            Some(lyrics)
        );
    }
}
