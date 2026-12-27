use super::{Json, integer, nonempty};
use lw_core::discovery::{ArtistCredit, Credits, ReleaseKind};

// Limits apply only to optional extension metadata. An invalid credit cannot discard an audio row.
fn credit(person: &Json) -> Option<ArtistCredit> {
    let name = field(person.str("name"))?;
    Some(ArtistCredit {
        id: field(person.str("id")),
        name,
    })
}
fn field(value: &str) -> Option<String> {
    nonempty(value)
        .filter(|value| value.len() <= 4096 && !value.contains('\0'))
        .map(str::to_owned)
}

pub(super) fn credits(row: &Json) -> Credits {
    Credits {
        display_artist: field(row.str("displayArtist")).unwrap_or_default(),
        remixers_complete: false,
        artists: row
            .items("artists")
            .iter()
            .take(128)
            .filter_map(credit)
            .collect(),
        album_artists: row
            .items("albumArtists")
            .iter()
            .take(128)
            .filter_map(credit)
            .collect(),
        remixers: row
            .items("contributors")
            .iter()
            .take(256)
            .filter(|item| item.str("role").eq_ignore_ascii_case("remixer"))
            .filter_map(|item| credit(item.get("artist")?))
            .collect(),
        genres: row
            .items("genres")
            .iter()
            .take(32)
            .map(|genre| genre.str("name"))
            .chain(row.str("genre").split([';', '•']))
            .map(str::trim)
            .filter(|tag| !tag.is_empty() && tag.len() <= 256 && !tag.contains(['\n', '\0']))
            .map(str::to_owned)
            .collect(),
        release_types: row
            .items("releaseTypes")
            .iter()
            .take(32)
            .filter_map(|item| match item {
                Json::Str(tag) => ReleaseKind::from_tag(tag),
                _ => None,
            })
            .collect(),
        release_track_count: ["songCount", "trackCount"].into_iter().find_map(|key| {
            usize::try_from(integer(row, key)?)
                .ok()
                .filter(|count| *count > 0)
        }),
    }
}

pub(super) fn album_facts(row: &Json) -> Option<(String, Credits)> {
    let id = field(row.str("id"))?;
    let mut album = credits(row);
    // AlbumID3 calls these artists; in a Child response that field is track credit.
    album.album_artists = std::mem::take(&mut album.artists);
    if row.flag("isCompilation") && !album.release_types.contains(&ReleaseKind::Compilation) {
        album.release_types.push(ReleaseKind::Compilation);
    }
    Some((id, album))
}

pub(super) fn merge_album(
    song: &mut Credits,
    album: &Credits,
    budget: &mut usize,
) -> std::io::Result<()> {
    if song.album_artists.is_empty() {
        let bytes = album
            .album_artists
            .iter()
            .map(|artist| {
                std::mem::size_of::<ArtistCredit>()
                    + artist.name.len()
                    + artist.id.as_ref().map_or(0, String::len)
            })
            .sum();
        super::charge_scan_bytes(budget, bytes)?;
        song.album_artists.clone_from(&album.album_artists);
    }
    if song.release_types.is_empty() {
        super::charge_scan_bytes(
            budget,
            std::mem::size_of_val(album.release_types.as_slice()),
        )?;
        song.release_types.clone_from(&album.release_types);
    }
    song.release_track_count = song.release_track_count.or(album.release_track_count);
    if song.genres.is_empty() {
        let bytes = album
            .genres
            .iter()
            .map(|name| std::mem::size_of::<String>() + name.len())
            .sum();
        super::charge_scan_bytes(budget, bytes)?;
        song.genres.clone_from(&album.genres);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_credits_and_ignores_invalid_optional_entries() {
        let row = crate::json::parse(r#"{"displayArtist":"One feat. Two","artists":[{"id":"a","name":"One"},false,{"name":"\u0000"}],"albumArtists":[{"id":"b","name":"Two"}],"contributors":[{"role":"composer","artist":{"name":"Ignore"}},{"role":"remixer","artist":{"id":"r","name":"Three"}}],"releaseTypes":["album","live",{}],"songCount":7}"#).unwrap();
        let parsed = credits(&row);
        assert_eq!(parsed.display_artist, "One feat. Two");
        assert_eq!(
            parsed.artists,
            [ArtistCredit {
                id: Some("a".into()),
                name: "One".into()
            }]
        );
        assert_eq!(parsed.album_artists[0].id.as_deref(), Some("b"));
        assert_eq!(parsed.remixers[0].name, "Three");
        assert_eq!(
            parsed.release_types,
            [ReleaseKind::Album, ReleaseKind::Live]
        );
        assert_eq!(parsed.release_track_count, Some(7));
        assert_eq!(credits(&Json::Null), Credits::default());
    }
}

pub(super) fn remote_lyrics(
    server: &super::Server,
    remote: &mut dyn super::Remote,
    id: &str,
    title: &str,
    artist: &str,
) -> std::io::Result<lw_core::discovery::Lyrics> {
    use lw_core::discovery::{LyricLine, Lyrics, MAX_LYRIC_BYTES, MAX_LYRIC_LINES};
    let extended = super::response(server, remote, "getLyricsBySongId", &[("id", id)]);
    if let Ok(response) = &extended {
        let mut plain = None;
        for entry in response
            .get("lyricsList")
            .into_iter()
            .flat_map(|list| list.items("structuredLyrics"))
            .take(32)
        {
            let lines = entry.items("line");
            let synced = entry.flag("synced");
            let mut size = if synced {
                0
            } else {
                lines.len().saturating_sub(1)
            };
            if lines.is_empty()
                || lines.len() > MAX_LYRIC_LINES
                || lines.iter().any(|line| {
                    size = size.saturating_add(line.str("value").len());
                    !matches!(line.get("value"), Some(Json::Str(value)) if !value.contains('\0'))
                        || size > MAX_LYRIC_BYTES
                })
            {
                continue;
            }
            if synced {
                let offset = entry.num("offset").clamp(-86_400_000.0, 86_400_000.0) as i64;
                let mut lines = lines
                    .iter()
                    .filter_map(|line| {
                        Some(LyricLine {
                            start_ms: u64::try_from(integer(line, "start")?)
                                .ok()?
                                .saturating_add_signed(-offset),
                            stanza_start: false,
                            text: line.str("value").to_owned(),
                        })
                    })
                    .collect::<Vec<_>>();
                if lines.iter().any(|line| !line.text.trim().is_empty()) {
                    lines.sort_by_key(|line| line.start_ms);
                    return Ok(Lyrics::Synced(lines));
                }
            } else if plain.is_none() {
                let text = lines
                    .iter()
                    .map(|line| line.str("value"))
                    .collect::<Vec<_>>()
                    .join("\n");
                if !text.trim().is_empty() {
                    plain = Some(Lyrics::Plain(text));
                }
            }
        }
        if let Some(plain) = plain {
            return Ok(plain);
        }
    }
    let legacy = super::response(
        server,
        remote,
        "getLyrics",
        &[("artist", artist), ("title", title)],
    );
    match legacy {
        Ok(result) => lw_core::discovery::parse_lyrics(
            result
                .get("lyrics")
                .map_or("", |lyrics| lyrics.str("value"))
                .as_bytes(),
        ),
        Err(_) if extended.is_ok() => Ok(Lyrics::None),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod lyrics_tests {
    use super::*;
    use lw_core::discovery::{LyricLine, Lyrics};
    use std::{collections::VecDeque, io};

    struct Stub(VecDeque<(&'static str, &'static str)>);
    impl super::super::Remote for Stub {
        fn get(&mut self, url: &str) -> io::Result<Vec<u8>> {
            let (method, body) = self.0.pop_front().unwrap();
            assert!(url.contains(method));
            Ok(body.as_bytes().to_vec())
        }
    }

    #[test]
    fn plain_lyrics_count_the_newlines_inserted_between_remote_lines() {
        struct Oversized(String);
        impl super::super::Remote for Oversized {
            fn get(&mut self, url: &str) -> io::Result<Vec<u8>> {
                if url.contains("getLyricsBySongId") {
                    Ok(std::mem::take(&mut self.0).into_bytes())
                } else {
                    Ok(br#"{"subsonic-response":{"status":"ok"}}"#.to_vec())
                }
            }
        }
        let server =
            super::super::Server::new("https://example.test/", "music", "password".into()).unwrap();
        let size = lw_core::discovery::MAX_LYRIC_BYTES - 1;
        let mut remote = Oversized(format!(
            r#"{{"subsonic-response":{{"status":"ok","lyricsList":{{"structuredLyrics":[{{"synced":false,"line":[{{"value":"{}"}},{{"value":"b"}}]}}]}}}}}}"#,
            "a".repeat(size),
        ));
        assert!(matches!(
            remote_lyrics(&server, &mut remote, "track", "Title", "Artist"),
            Ok(Lyrics::None)
        ));
    }

    #[test]
    fn lyrics_prefer_valid_synced_lines_and_fall_back_for_legacy_servers() {
        let server =
            super::super::Server::new("https://example.test/", "music", "password".into()).unwrap();
        let mut synced = Stub([("getLyricsBySongId", r#"{"subsonic-response":{"status":"ok","lyricsList":{"structuredLyrics":[
            {"synced":false,"line":[{"value":"Fictional alternate line"}]},
            {"synced":true,"offset":100,"line":[{"start":2000,"value":"Second made-up line"},{"start":-2,"value":"Invalid"},{"start":100,"value":"First made-up line"}]}
        ]}}}"#)].into());
        assert_eq!(
            remote_lyrics(&server, &mut synced, "track", "Title", "Artist").unwrap(),
            Lyrics::Synced(vec![
                LyricLine {
                    start_ms: 0,
                    stanza_start: false,
                    text: "First made-up line".into()
                },
                LyricLine {
                    start_ms: 1900,
                    stanza_start: false,
                    text: "Second made-up line".into()
                },
            ])
        );
        let mut legacy = Stub([
            ("getLyricsBySongId", r#"{"subsonic-response":{"status":"failed","error":{"code":70,"message":"Unsupported"}}}"#),
            ("getLyrics?", r#"{"subsonic-response":{"status":"ok","lyrics":{"value":"A fictional plain line"}}}"#),
        ].into());
        assert_eq!(
            remote_lyrics(&server, &mut legacy, "track", "Title", "Artist").unwrap(),
            Lyrics::Plain("A fictional plain line".into())
        );
        let mut broken = Stub([("getLyricsBySongId", "{broken"), ("getLyrics?", "[]")].into());
        assert!(remote_lyrics(&server, &mut broken, "track", "Title", "Artist").is_err());
    }
}

#[cfg(test)]
mod album_tests {
    use super::*;

    #[test]
    fn sync_joins_album_records_to_songs_by_server_id() {
        use super::super::{Remote, Server, sync};
        use lw_core::{LibraryRepository, Source};
        use std::{collections::VecDeque, io, sync::atomic::AtomicBool};
        struct Fixture(VecDeque<&'static str>);
        impl Remote for Fixture {
            fn get(&mut self, _: &str) -> io::Result<Vec<u8>> {
                Ok(self.0.pop_front().unwrap().as_bytes().to_vec())
            }
        }
        let mut repository = LibraryRepository::open(":memory:").unwrap();
        let server = Server::new("https://example.test/", "music", "password".into()).unwrap();
        let source = repository
            .create_source(&Source {
                dir_path: server.source_dir(),
                source_type: Some("subsonic".into()),
                ..Source::default()
            })
            .unwrap();
        let ping = r#"{"subsonic-response":{"status":"ok","openSubsonic":true}}"#;
        let scan = r#"{"subsonic-response":{"status":"ok","scanStatus":{"scanning":false,"count":1,"lastScan":2}}}"#;
        let page = r#"{"subsonic-response":{"status":"ok","searchResult3":{"song":[{"id":"s1","albumId":"a1","title":"Track","artist":"Guest","album":"Theme","suffix":"flac"}],"album":[{"id":"a0"}]}}}"#;
        let next = r#"{"subsonic-response":{"status":"ok","searchResult3":{"album":[{"id":"a1","artists":[{"id":"m1","name":"Maker"}],"songCount":8,"releaseTypes":["soundtrack"]}]}}}"#;
        let end = r#"{"subsonic-response":{"status":"ok","searchResult3":{}}}"#;
        let mut remote = Fixture([ping, scan, page, next, end, scan].into());
        sync(
            &mut repository,
            &source,
            &server,
            &mut remote,
            &AtomicBool::new(false),
            3.0,
            &mut |_, _| {},
        )
        .unwrap();
        let song = repository.search_songs("", 1, 0).unwrap().pop().unwrap();
        let facts = repository
            .discovery_credits()
            .unwrap()
            .remove(&song.id.unwrap())
            .unwrap();
        assert_eq!(facts.album_artists[0].id.as_deref(), Some("m1"));
        assert_eq!(facts.release_track_count, Some(8));
        assert_eq!(facts.release_types, [ReleaseKind::Soundtrack]);
    }

    #[test]
    fn album_id3_keeps_release_size_and_specific_type() {
        let json = crate::json::parse(r#"{"id":"release-1","artists":[{"id":"x","name":"Ensemble"}],"songCount":8,"releaseTypes":["album","soundtrack"],"genres":[{"name":"Film music"}]}"#).unwrap();
        let (id, album) = album_facts(&json).unwrap();
        assert_eq!(id, "release-1");
        let mut song = Credits::default();
        assert!(merge_album(&mut song, &album, &mut 1).is_err());
        assert!(song.album_artists.is_empty());
        merge_album(&mut song, &album, &mut 512).unwrap();
        assert_eq!(song.release_track_count, Some(8));
        assert_eq!(
            song.release_types,
            [ReleaseKind::Album, ReleaseKind::Soundtrack]
        );
        assert_eq!(song.album_artists[0].id.as_deref(), Some("x"));
        assert_eq!(song.genres, ["Film music"]);
    }
}
