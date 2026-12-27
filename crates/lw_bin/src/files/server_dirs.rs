//! OpenSubsonic's indexed releases are grouped for Folders without inventing file paths or querying the server.
use super::{Directory, Entry, FileAvailability, Glyph, LibraryWorker, Location, format};
use lw_core::{Song, Source, context::PlaybackContext};
use std::{
    collections::{BTreeMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    io,
    sync::Arc,
};

const ROOT: i64 = -1;

struct Folder {
    id: i64,
    parent: Option<i64>,
    name: String,
    tracks: Vec<usize>,
    children: Vec<usize>,
}

/// Use the grouping key so membership changes cannot move an open page to another release.
fn folder_id(key: impl Hash, used: &mut HashSet<i64>) -> io::Result<i64> {
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    let id = i64::MIN + (hasher.finish() >> 1) as i64;
    if used.insert(id) {
        Ok(id)
    } else {
        Err(io::Error::other("Could not identify the server folder."))
    }
}

fn folders(songs: &[Song], name: &str) -> io::Result<Vec<Folder>> {
    let mut groups = BTreeMap::<&str, BTreeMap<(&str, Option<i64>), Vec<usize>>>::new();
    for (index, song) in songs.iter().enumerate() {
        let artist = song.album_artist.trim();
        let album = song.album.trim();
        let artist = if artist.is_empty() {
            song.artist.trim()
        } else {
            artist
        };
        let artist = if artist.is_empty() {
            "Unknown artist"
        } else {
            artist
        };
        let album = if album.is_empty() {
            "Unknown album"
        } else {
            album
        };
        groups
            .entry(artist)
            .or_default()
            .entry((album, song.release_year))
            .or_default()
            .push(index);
    }
    let mut root = Folder {
        id: ROOT,
        parent: None,
        name: name.into(),
        tracks: Vec::new(),
        children: Vec::new(),
    };
    let mut dirs = Vec::new();
    let mut used = HashSet::from([ROOT]);
    let folded = |text: &str| text.trim_start_matches("The ").to_lowercase();
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by_cached_key(|(artist, _)| folded(artist));
    for (artist, albums) in groups {
        let artist_id = folder_id((artist, None::<(&str, Option<i64>)>), &mut used)?;
        let mut dir = Folder {
            id: artist_id,
            parent: Some(ROOT),
            name: artist.into(),
            tracks: Vec::new(),
            children: Vec::new(),
        };
        let mut albums: Vec<_> = albums.into_iter().collect();
        albums.sort_by_cached_key(|((title, year), _)| (*year, folded(title)));
        let mut names = BTreeMap::<&str, usize>::new();
        for ((title, _), _) in &albums {
            *names.entry(title).or_default() += 1;
        }
        for ((title, year), mut tracks) in albums {
            let id = folder_id((artist, Some((title, year))), &mut used)?;
            tracks.sort_by_key(|&index| {
                let song = &songs[index];
                (song.disc_number, song.track_number, song.id)
            });
            let name = match year {
                Some(year) if names[title] > 1 => format!("{title} ({year})"),
                _ => title.into(),
            };
            dir.children.push(dirs.len());
            dir.tracks.extend(&tracks);
            dirs.push(Folder {
                id,
                parent: Some(artist_id),
                name,
                tracks,
                children: Vec::new(),
            });
        }
        root.children.push(dirs.len());
        root.tracks.extend(&dir.tracks);
        dirs.push(dir);
    }
    dirs.push(root);
    Ok(dirs)
}

pub(super) fn locate(
    library: &LibraryWorker,
    user: i64,
    source: i64,
    song: i64,
) -> io::Result<Location> {
    let songs = library
        .repository
        .songs_in_source(source)
        .map_err(io::Error::other)?;
    let dirs = folders(&songs, "")?;
    let parent = dirs
        .iter()
        .find(|dir| {
            dir.id != ROOT
                && dir.children.is_empty()
                && dir
                    .tracks
                    .iter()
                    .any(|&index| songs[index].id == Some(song))
        })
        .map(|dir| dir.id)
        .ok_or_else(|| io::Error::other("This album is no longer in the library."))?;
    Ok(Location {
        user,
        source,
        parent: Some(parent),
    })
}

pub(super) fn directory(
    library: &LibraryWorker,
    source: &Source,
    location: Location,
) -> io::Result<Directory> {
    let songs = library
        .repository
        .songs_in_source(location.source)
        .map_err(io::Error::other)?;
    let states = library.song_states(&songs);
    let root = crate::library::subsonic::address(source).0;
    let dirs = folders(&songs, root)?;
    let parent = location
        .parent
        .filter(|&parent| parent != source.path_id)
        .unwrap_or(ROOT);
    let page = dirs.iter().find(|dir| dir.id == parent).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "This server folder is no longer in the library.",
        )
    })?;
    let bytes = |tracks: &[usize]| {
        tracks
            .iter()
            .filter_map(|&index| songs[index].file_size)
            .fold(0_i64, |total, size| total.saturating_add(size.max(0)))
    };
    let ids = |tracks: &[usize]| -> Arc<[i64]> {
        tracks.iter().filter_map(|&index| songs[index].id).collect()
    };
    let count = |tracks: &[usize], kind| {
        tracks
            .iter()
            .filter(|&&index| states[index].0 == kind)
            .count()
    };
    let offline = count(&page.tracks, FileAvailability::OnDevice);
    let cloud = count(&page.tracks, FileAvailability::InCloud);
    let mut filters = [Vec::new(), Vec::new()];
    let mut entries = Vec::new();
    let mut filter_row = |index: usize, tracks: &[usize]| {
        for (out, kind) in filters
            .iter_mut()
            .zip([FileAvailability::OnDevice, FileAvailability::InCloud])
        {
            if count(tracks, kind) > 0 {
                out.push(index as u32);
            }
        }
    };
    for &child in &page.children {
        let child = &dirs[child];
        filter_row(entries.len(), &child.tracks);
        let total = child
            .tracks
            .iter()
            .filter_map(|&index| songs[index].duration)
            .sum();
        let description = format!("Folder · {}", lw_ui::catalog::songs(child.tracks.len()));
        let kept = !child.tracks.is_empty() && child.tracks.iter().all(|index| states[*index].1);
        entries.push(Entry {
            id: child.id,
            name: lw_ui::clip_owned(child.name.clone()),
            directory: true,
            kept,
            kind: description.clone(),
            detail: description,
            size: format::bytes(bytes(&child.tracks)),
            time: format::folder_minutes(total),
            glyph: (!child.tracks.is_empty()).then(|| Glyph {
                state: lw_core::FileState::Copied,
                availability: Some(
                    if count(&child.tracks, FileAvailability::OnDevice) == child.tracks.len() {
                        FileAvailability::OnDevice
                    } else {
                        FileAvailability::InCloud
                    },
                ),
                pinned: kept,
            }),
            songs: ids(&child.tracks),
            ..Entry::default()
        });
    }
    if page.id != ROOT && page.children.is_empty() {
        for (number, &index) in page.tracks.iter().enumerate() {
            let song = &songs[index];
            let Some(id) = song.id else { continue };
            filter_row(entries.len(), &[index]);
            let (availability, pinned) = states[index];
            let extension = song.file_extension.as_deref().unwrap_or_default();
            let mut name = song.track_number.filter(|&track| track > 0).map_or_else(
                || song.title.clone(),
                |track| format!("{track:02} - {}", song.title),
            );
            if !extension.is_empty() {
                name.push('.');
                name.push_str(extension);
            }
            let time = song.duration.map_or_else(String::new, format::duration);
            entries.push(Entry {
                id,
                name: lw_ui::clip_owned(name),
                number: (number + 1).to_string(),
                audio: true,
                kind: if extension.is_empty() {
                    "Audio".into()
                } else {
                    format!("{extension} audio")
                },
                size: song.file_size.map_or_else(|| "—".into(), format::megabytes),
                detail: time.clone(),
                time,
                song: Some(id),
                glyph: Some(Glyph {
                    state: song.file_state,
                    availability: Some(availability),
                    pinned,
                }),
                ..Entry::default()
            });
        }
    }
    let title = lw_ui::clip_owned(page.name.clone());
    let breadcrumb = match page
        .parent
        .and_then(|id| dirs.iter().find(|dir| dir.id == id))
    {
        Some(dir) if dir.id != ROOT => format!("{root} / {} / {}", dir.name, page.name),
        Some(_) => format!("{root} / {}", page.name),
        None => String::new(),
    };
    let mut summary = format!(
        "{} · {}",
        lw_ui::catalog::songs(page.tracks.len()),
        format::bytes(bytes(&page.tracks))
    );
    if offline > 0 {
        summary.push_str(&format!(" · {offline} offline"));
    }
    Ok(Directory {
        location: Location {
            parent: Some(page.id),
            ..location
        },
        source_root: source.path_id,
        up: page.parent,
        context: Arc::new(PlaybackContext::Folder {
            source_id: location.source,
            path_id: None,
            name: title.clone(),
        }),
        title,
        breadcrumb: lw_ui::clip_owned(breadcrumb),
        detail: format!("{} items", entries.len()),
        summary,
        songs: ids(&page.tracks),
        kept: !page.tracks.is_empty() && page.tracks.iter().all(|&index| states[index].1),
        entries,
        filters,
        filter_counts: [
            page.tracks.len().to_string(),
            offline.to_string(),
            cloud.to_string(),
        ],
        ..Directory::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_album_editions_and_sorts_tracks_without_using_server_paths() {
        let song = |id, year, track| Song {
            id: Some(id),
            album_artist: "The Ensemble".into(),
            album: "Record".into(),
            release_year: Some(year),
            track_number: Some(track),
            ..Song::default()
        };
        let songs = [song(11, 2024, 2), song(21, 2025, 1), song(12, 2024, 1)];
        let dirs = folders(&songs, "Music server").unwrap();
        let [first, second, artist, root] = &dirs[..] else {
            panic!("expected releases, artist and root")
        };
        assert_eq!(
            (first.name.as_str(), second.name.as_str()),
            ("Record (2024)", "Record (2025)")
        );
        assert_eq!(first.tracks, [2, 0]);
        assert_eq!(first.parent, Some(artist.id));
        assert_eq!(artist.parent, Some(root.id));
        assert_ne!(artist.id, first.id);
        assert_eq!(root.tracks.len(), songs.len());
    }

    fn with_server(test: &str, check: impl FnOnce(LibraryWorker, Source, i64) + Send) {
        use lw_apple_sys::preferences::{AppPaths, Preferences};
        let base =
            std::env::temp_dir().join(format!("lw-server-folder-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let result = std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let preferences =
                        Preferences::open(Some(&format!("localwave.folder-{test}-test"))).unwrap();
                    preferences.set_no_network(true);
                    let mut library = LibraryWorker::open(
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
                    let user = library.current_sources().unwrap().user.id;
                    let (source, _) = library
                        .repository
                        .register_remote_source(user, "https://listener@music.example.test/", 100.0)
                        .unwrap();
                    check(library, source, user);
                })
                .join()
        });
        std::fs::remove_dir_all(base).unwrap();
        if let Err(payload) = result {
            std::panic::resume_unwind(payload);
        }
    }

    #[test]
    fn open_server_folder_stays_with_its_release_until_it_disappears() {
        with_server("retag", |mut library, source, user| {
            let mut song = |song_key, title: &str| {
                library
                    .repository
                    .upsert_song(
                        &Song {
                            title: title.into(),
                            artist: "The Ensemble".into(),
                            album_artist: "The Ensemble".into(),
                            album: "Original".into(),
                            song_key,
                            source_id: source.id,
                            relative_path: Some(title.into()),
                            ..Song::default()
                        },
                        100.0,
                    )
                    .unwrap()
                    .id
                    .unwrap()
            };
            let oldest = song(11, "One");
            let other = song(12, "Two");
            let location = locate(&library, user, source.id.unwrap(), oldest).unwrap();
            let mut snapshot = super::super::Snapshot::default();
            assert!(super::super::answer(
                &mut library,
                &mut snapshot,
                super::super::UiRequest::Browse(location)
            ));
            assert_eq!(
                &*snapshot.directory.as_ref().unwrap().songs,
                &[oldest, other]
            );
            for (id, title) in [(oldest, "One"), (other, "Two")] {
                library
                    .repository
                    .edit_song_metadata(
                        id,
                        [title, "The Ensemble", "Different release", "The Ensemble"],
                        None,
                        None,
                        101.0,
                    )
                    .unwrap();
                super::super::refresh_after_job(&mut library, &mut snapshot);
                if id == oldest {
                    let reopened = snapshot.directory.as_ref().unwrap();
                    assert_eq!(reopened.title, "Original");
                    assert_eq!(&*reopened.songs, &[other]);
                }
            }
            assert!(snapshot.directory.is_none());
            assert!(snapshot.back_directory.is_none());
            assert!(snapshot.message.contains("no longer in the library"));
        });
    }

    #[test]
    fn server_folder_saturates_large_metadata_totals() {
        with_server("size", |mut library, source, user| {
            for (song_key, title) in [(1, "One"), (2, "Two")] {
                library
                    .repository
                    .upsert_song(
                        &Song {
                            title: title.into(),
                            artist: "The Ensemble".into(),
                            album_artist: "The Ensemble".into(),
                            album: "Record".into(),
                            song_key,
                            source_id: source.id,
                            relative_path: Some(title.into()),
                            file_size: Some(5_000_000_000_000_000_000),
                            duration: Some(f64::MAX),
                            ..Song::default()
                        },
                        100.0,
                    )
                    .unwrap();
            }
            let root = directory(
                &library,
                &source,
                Location {
                    user,
                    source: source.id.unwrap(),
                    parent: None,
                },
            )
            .unwrap();
            let [artist] = root.entries.as_slice() else {
                panic!("expected one artist folder")
            };
            assert_eq!(artist.size, format::bytes(i64::MAX));
            assert_eq!(artist.time, format!("{} min", u64::MAX));
            assert_eq!(
                root.summary,
                format!("2 songs · {}", format::bytes(i64::MAX))
            );
        });
    }
}
