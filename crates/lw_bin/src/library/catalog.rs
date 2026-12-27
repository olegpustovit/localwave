//! Prepare the shared immutable label arena, ID index, orders, queue/context payloads, summaries
//! and widths on this worker. Read songs/playlists in one snapshot, establishing it before
//! data_version. Refresh same-connection edits explicitly; retain the last good catalog on failure
//! and invalidate current metadata on success. Import/edit commits request refresh. Frames borrow
//! catalogs and clone existing Arcs.
//!
//! Find membership is distinct, in original library order. String sorting uses native localized
//! natural keys, song ID ascending ties and unknown durations last in either direction.
//! Album/artist summaries, captions (including year), source labels and preferred bundled-font
//! widths are worker-prepared after leaving the snapshot. Album Year uses its first ordered track;
//! Size follows Added ordering; Artist strips only exact "The ". Sorting preserves album
//! identity/navigation generations.
//!
use super::LibraryWorker;
use lw_apple_sys::collation::Key;
use lw_core::{LibraryRepository, context::PlaybackContext};
use lw_ui::browse::{Request, Scope, Sort};
use lw_ui::catalog::{AlbumFolder, Catalog, Library, SourceRow};
use lw_ui::files::Location;
use std::cmp::Ordering;
use std::io;

fn load(
    worker: &LibraryWorker,
    repository: &LibraryRepository,
    count: usize,
    identity: i64,
    history: impl FnMut(i64) -> (i64, Option<f64>),
) -> lw_sqlite::Result<Catalog> {
    let mut songs = repository.search_songs("", count, 0)?;
    // Swift lists the library in insertion order (`insertionSongs`, and its id-order hydration of the page); dates order only Recently added
    songs.sort_by_key(|song| song.id);
    let mut existing_covers = std::collections::HashMap::new();
    for song in &mut songs {
        if let Some(path) = song.cover_art_path.as_ref()
            && !*existing_covers.entry(path.clone()).or_insert_with(|| {
                let file = std::path::Path::new(path);
                if file.is_absolute() {
                    file.is_file()
                } else {
                    lw_core::file_access::source_file(&worker.paths.documents, path)
                        .is_ok_and(|file| file.is_file())
                }
            })
        {
            song.cover_art_path = None;
        }
    }
    let user = repository.user(identity)?;
    let sources = user
        .as_ref()
        .map(|user| repository.sources(user.id))
        .transpose()?
        .unwrap_or_default();
    // a source that needs reconnecting blocks its songs (Swift's `stateKey` "blocked")
    let blocked: Vec<(i64, String)> = sources
        .iter()
        .filter(|source| source.sync_error.is_some())
        // the folder's own name, as its Folders card shows it
        .filter_map(|source| {
            Some((
                source.id?,
                lw_apple_sys::preferences::file_path(&source.dir_path)
                    .ok()?
                    .file_name()?
                    .to_string_lossy()
                    .into_owned(),
            ))
        })
        .collect();
    let server_sources: std::collections::HashSet<_> = sources
        .iter()
        .filter_map(|source| {
            (source.source_type.as_deref() == Some("subsonic")).then_some(source.id?)
        })
        .collect();
    let sources_by_id = sources
        .iter()
        .filter_map(|source| Some((source.id?, Some(source.clone()))))
        .collect();
    let mut grants = std::collections::HashMap::new();
    let on_device = songs
        .iter()
        .filter_map(|song| {
            (super::find::availability(worker, song, &sources_by_id, &mut grants)
                == lw_core::FileAvailability::OnDevice)
                .then_some(song.id?)
        })
        .collect();
    let lyrics = repository
        .discovery_lyrics()?
        .into_iter()
        .map(|(id, lyrics)| (id, std::sync::Arc::new(lyrics)))
        .collect();
    let mut catalog = Catalog::with_library(Library::with_discovery(
        songs,
        &blocked,
        repository.discovery_credits()?,
        lyrics,
        Some(&on_device),
        history,
    ));
    let source_count = user
        .as_ref()
        .map(|user| repository.source_count(user.id))
        .transpose()?
        .unwrap_or(0);
    let library = std::sync::Arc::make_mut(&mut catalog.library);
    library.set_source_count(source_count);
    std::sync::Arc::make_mut(&mut library.discovery).lyrics_sources =
        repository.discovery_lyric_sources()?;
    let cover_keys: Vec<_> = library
        .albums
        .iter()
        .map(|album| {
            album
                .rows
                .iter()
                .filter_map(|row| {
                    let row = library.row(*row);
                    let source = row
                        .source_id
                        .filter(|source| server_sources.contains(source))?;
                    Some((row.id, source))
                })
                .min()
        })
        .collect();
    for (release, key) in std::sync::Arc::make_mut(&mut library.discovery)
        .releases
        .iter_mut()
        .zip(cover_keys)
    {
        release.remote_cover_song = key;
    }
    if let Some(user) = user {
        let mut source_roots = std::collections::HashMap::new();
        for source in sources {
            let Some(id) = source.id else { continue };
            let is_server = source.source_type.as_deref() == Some("subsonic");
            let name = if is_server {
                super::subsonic::address(&source).0.to_owned()
            } else {
                lw_apple_sys::preferences::file_path(&source.dir_path)
                    .ok()
                    .and_then(|path| {
                        path.file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                    })
                    .unwrap_or_else(|| "Music folder".into())
            };
            source_roots.insert(id, (source.path_id, name.clone()));
            library.source_rows.push(SourceRow {
                root: source.path_id,
                location: Location {
                    user: user.id,
                    source: id,
                    parent: None,
                },
                name: lw_ui::clip(&name).to_owned(),
                count: source
                    .total_paths
                    .map(|count| count.to_string())
                    .unwrap_or_default(),
                reconnect: !is_server && source.sync_error.is_some(),
            });
        }
        // Swift's album "Folder" link: the first track's indexed parent directory (one query).
        let firsts: Vec<i64> = library
            .albums
            .iter()
            .filter_map(|album| album.rows.first().map(|row| library.row(*row).id))
            .collect();
        let folders: std::collections::HashMap<_, _> = repository
            .song_folders(&firsts)?
            .into_iter()
            .map(|(song, source, parent, relative)| (song, (source, parent, relative)))
            .collect();
        let mut targets = Vec::with_capacity(library.albums.len());
        for album in &library.albums {
            let first = album.rows.first().map(|row| library.row(*row).id);
            targets.push(first.and_then(|id| folders.get(&id)).and_then(
                |(source, parent, relative)| {
                    let (root, name) = source_roots.get(source)?;
                    let at_root = parent == root || relative.as_deref().is_none_or(str::is_empty);
                    Some(AlbumFolder {
                        label: lw_ui::clip_owned(match relative.as_deref().filter(|_| !at_root) {
                            Some(relative) => format!("{name} / {relative}"),
                            None => name.clone(),
                        }),
                        location: Location {
                            user: user.id,
                            source: *source,
                            parent: (!at_root).then_some(*parent),
                        },
                    })
                },
            ));
        }
        for (album, target) in library.albums.iter_mut().zip(targets) {
            album.folder = target;
        }
    }
    for list in repository.playlists()? {
        let rows = repository
            .playlist_songs(list.id)?
            .into_iter()
            .filter_map(|song| catalog.row_index(song.id?))
            .collect();
        catalog.add_collection(
            &list.name,
            rows,
            PlaybackContext::Playlist {
                id: list.id,
                name: list.name.clone(),
            },
        );
    }
    Ok(catalog)
}

fn sort(catalog: &Catalog, rows: &mut [usize], column: Sort, ascending: bool) -> io::Result<()> {
    if column == Sort::Original {
        return Ok(());
    }
    if column == Sort::AlphabeticalTitle {
        rows.sort_by_cached_key(|&index| {
            let row = catalog.row(index);
            (lw_core::discovery::alphabetical_key(row.title), row.id)
        });
        if !ascending {
            rows.reverse();
        }
    } else if column == Sort::Duration {
        rows.sort_unstable_by(|a, b| {
            let (a, b) = (catalog.row(*a), catalog.row(*b));
            match (a.seconds, b.seconds) {
                (Some(a_time), Some(b_time)) => {
                    let comparison = a_time.total_cmp(&b_time);
                    (if ascending {
                        comparison
                    } else {
                        comparison.reverse()
                    })
                    .then(a.id.cmp(&b.id))
                }
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => a.id.cmp(&b.id),
            }
        });
    } else {
        let mut keys = Vec::with_capacity(rows.len());
        for index in rows.iter().copied() {
            let row = catalog.row(index);
            let value = match column {
                Sort::Title => row.title,
                Sort::Artist => row.artist,
                Sort::Album => row.album,
                Sort::Format => row.format,
                _ => unreachable!(),
            };
            keys.push((index, Key::new(value)?));
        }
        keys.sort_unstable_by(|(a, a_key), (b, b_key)| {
            let comparison = a_key.compare(b_key);
            (if ascending {
                comparison
            } else {
                comparison.reverse()
            })
            .then(catalog.row(*a).id.cmp(&catalog.row(*b).id))
        });
        for (out, (index, _)) in rows.iter_mut().zip(keys) {
            *out = index;
        }
    }
    Ok(())
}

impl LibraryWorker {
    pub fn catalog(&self) -> io::Result<Catalog> {
        self.catalog_view(None, None)
    }

    /// Reuse immutable labels; database changes and Find membership are read from one version.
    pub fn catalog_view(
        &self,
        current: Option<&Catalog>,
        request: Option<Request>,
    ) -> io::Result<Catalog> {
        self.catalog_view_cancellable(current, request, || false)
    }

    pub fn catalog_view_cancellable(
        &self,
        current: Option<&Catalog>,
        request: Option<Request>,
        cancelled: impl Fn() -> bool,
    ) -> io::Result<Catalog> {
        use super::find::check_browse;
        check_browse(&cancelled)?;
        let command_query = request.and_then(|request| request.commands);
        let command_query_changed = current
            .and_then(|catalog| catalog.commands.as_ref().map(|commands| commands.query))
            != command_query;
        let commands = request
            .and_then(|request| request.commands)
            .map(|query| super::commands::Commands::new(self, query))
            .transpose()?;
        let request = request.map(|mut request| {
            request.commands = None;
            request
        });
        let find = request
            .filter(|request| request.scope == Scope::Find)
            .map(|request| super::find::Find::new(self, request.query.as_str()))
            .transpose()?;
        let identity = lw_apple_sys::cloud::current_identity()?
            .as_deref()
            .map_or(-1, lw_core::hash_string);
        let history = self.playback_history();
        let record = |id| {
            let record = history.get(id);
            (record.plays, record.last_played)
        };
        let (mut catalog, mut rows, candidates, command_candidates) = self
            .repository
            .read_snapshot(|repository| {
                // Establish the SQLite read snapshot before stamping or reusing library data.
                let count = repository.song_count("")?;
                let version = repository.data_version()?;
                let mut catalog = match current.filter(|catalog| {
                    catalog.source_version == Some(version)
                        && catalog.source_identity == Some(identity)
                }) {
                    Some(catalog) => {
                        let mut catalog = catalog.clone();
                        catalog.prepare_discovery_history(record);
                        catalog
                    }
                    None => load(self, repository, count, identity, record)?,
                };
                catalog.source_version = Some(version);
                catalog.source_identity = Some(identity);
                catalog.prepare_most_played(&mut |id| history.get(id).plays);
                let pins = self.preferences.import_snapshot();
                catalog.prepare_smart_lists(
                    &mut |id| history.get(id).plays,
                    &mut |id| pins.pinned(id),
                    self.preferences.cache_protection().limit_bytes() >> 30,
                );
                let same_library = current.is_some_and(|previous| {
                    std::sync::Arc::ptr_eq(&previous.library, &catalog.library)
                });
                if !same_library {
                    catalog.last_find = None;
                } else if let Some(view) = catalog
                    .view
                    .as_ref()
                    .filter(|view| view.request.scope == Scope::Find)
                {
                    catalog.last_find = Some(view.clone());
                }
                let keep_view = command_query_changed
                    && same_library
                    && request.is_some_and(|request| {
                        catalog
                            .view
                            .as_ref()
                            .is_some_and(|view| view.request == request)
                    });
                if !keep_view {
                    catalog.view = None;
                }
                catalog.commands = None;
                let mut candidates = None;
                let rows = match request.map(|request| request.scope) {
                    _ if keep_view => None,
                    Some(Scope::Find) => {
                        candidates = Some(
                            find.as_ref()
                                .unwrap()
                                .prepare(repository, &catalog, &cancelled)?,
                        );
                        None
                    }
                    Some(Scope::Collection(key)) => catalog
                        .base_collection(key)
                        .filter(|_| request.unwrap().sort != Sort::Original)
                        .map(|group| group.rows.clone()),
                    Some(Scope::Overview) | None => None,
                };
                let command_candidates = commands
                    .as_ref()
                    .filter(|_| !cancelled())
                    .map(|commands| commands.prepare(repository, &catalog, &cancelled))
                    .transpose()?;
                Ok((catalog, rows, candidates, command_candidates))
            })
            .map_err(io::Error::other)?;
        check_browse(&cancelled)?;
        if catalog.artist_table.is_none() {
            let pins = self.preferences.import_snapshot();
            catalog.prepare_pins(&mut |id| pins.pinned(id));
            catalog
                .prepare_tables(&self.table_styles)
                .map_err(io::Error::other)?;
        }
        let summary = if let (Some(find), Some(candidates)) = (find, candidates) {
            let found = find.finish(self, &catalog, candidates, &cancelled)?;
            rows = Some(found.rows);
            Some(found.summary)
        } else {
            None
        };
        if let (Some(request), Some(rows)) = (request, rows.as_mut())
            && (request.scope == Scope::Find || request.sort != Sort::Original)
        {
            sort(&catalog, rows, request.sort, request.ascending)?;
            catalog.project(request, std::mem::take(rows));
            if let Some(view) = catalog.view.as_mut() {
                std::sync::Arc::make_mut(view).find = summary;
            }
        }
        if let (Some(commands), Some(prepared)) = (commands, command_candidates) {
            catalog.commands = Some(std::sync::Arc::new(
                commands.finish(self, &catalog, prepared, &cancelled)?,
            ));
        }
        check_browse(&cancelled)?;
        Ok(catalog)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lw_apple_sys::preferences::{AppPaths, Preferences};
    use lw_core::Song;
    use lw_ui::browse::Query;
    use lw_ui::catalog::Route;
    use std::sync::Arc;
    #[test]
    fn worker_views_share_labels_sort_naturally_keep_unknown_times_last_and_refresh_external_edits()
    {
        let base = std::env::temp_dir().join(format!("lw-browse-{}", std::process::id()));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(base.clone());
        std::fs::create_dir_all(&base).unwrap();
        let database = base.join("library.sqlite");
        let mut worker = LibraryWorker::open(
            &database,
            Preferences::open(Some(&format!(
                "com.olegpustovit.localwave.browse-{}",
                std::process::id()
            )))
            .unwrap(),
            AppPaths {
                documents: base.join("Documents"),
                caches: base.join("Caches"),
                temporary: base.join("tmp"),
                test_database: None,
            },
            crate::library::headless_table_styles(),
        )
        .unwrap();
        let mut ids = Vec::new();
        for (index, (title, duration)) in [
            ("Track 10", Some(100.0)),
            ("Track 2", Some(120.0)),
            ("Same", None),
            ("Same", Some(30.0)),
            ("Unknown", None),
        ]
        .into_iter()
        .enumerate()
        {
            ids.push(
                worker
                    .repository
                    .upsert_song(
                        &Song {
                            song_key: index as i64 + 1,
                            title: title.into(),
                            artist: "Artist".into(),
                            album: "Album".into(),
                            duration,
                            created_at: index as f64 + 1.0,
                            ..Song::default()
                        },
                        index as f64 + 1.0,
                    )
                    .unwrap()
                    .id
                    .unwrap(),
            );
        }
        let external = lw_sqlite::Connection::open(database.to_str().unwrap()).unwrap();
        external
            .execute(
                "INSERT INTO songs_fts(songId,title) VALUES (?,'Track 10')",
                &[lw_sqlite::Value::Integer(ids[0])],
            )
            .unwrap();
        worker.preferences.record_playback(ids[0], 100.0).unwrap();
        let catalog = worker.catalog().unwrap();
        let played_row = catalog.row_index(ids[0]).unwrap();
        assert_eq!(catalog.discovery.play_counts[played_row], 1);
        assert_eq!(catalog.discovery.artists[0].last_played, Some(100.0));
        let mut stale_identity = catalog.clone();
        stale_identity.source_identity = Some(i64::MAX);
        let refreshed_identity = worker.catalog_view(Some(&stale_identity), None).unwrap();
        assert!(
            !Arc::ptr_eq(&catalog.library, &refreshed_identity.library),
            "source ownership participates in catalog reuse"
        );
        assert_eq!(refreshed_identity.source_identity, catalog.source_identity);
        let scope = Scope::Collection(catalog.all.as_ref().unwrap().key);
        let original = catalog.collection(Route::Songs).unwrap().ids.clone();
        for (sort, ascending, expected) in [
            (
                Sort::Title,
                true,
                vec![ids[2], ids[3], ids[1], ids[0], ids[4]],
            ),
            (
                Sort::Title,
                false,
                vec![ids[4], ids[0], ids[1], ids[2], ids[3]],
            ),
            (
                Sort::Duration,
                true,
                vec![ids[3], ids[0], ids[1], ids[2], ids[4]],
            ),
            (
                Sort::Duration,
                false,
                vec![ids[1], ids[0], ids[3], ids[2], ids[4]],
            ),
        ] {
            let request = Request {
                commands: None,
                scope,
                query: Query::default(),
                sort,
                ascending,
            };
            let prepared = worker.catalog_view(Some(&catalog), Some(request)).unwrap();
            assert!(Arc::ptr_eq(&catalog.library, &prepared.library));
            assert_eq!(&*prepared.collection(Route::Songs).unwrap().ids, expected);
            assert_eq!(catalog.collection(Route::Songs).unwrap().ids, original);
        }
        let find = Request {
            commands: None,
            scope: Scope::Find,
            query: Query::new("track").unwrap(),
            sort: Sort::Original,
            ascending: true,
        };
        let prepared = worker.catalog_view(Some(&catalog), Some(find)).unwrap();
        assert_eq!(
            &*prepared.collection(Route::Find).unwrap().ids,
            [ids[0], ids[1]],
            "Find retains library order and deduplicates FTS matches"
        );
        assert!(Arc::ptr_eq(&catalog.library, &prepared.library));
        let detail = worker.catalog_view(Some(&prepared), None).unwrap();
        let cached = detail.last_find.as_ref().unwrap();
        assert!(Arc::ptr_eq(cached, prepared.view.as_ref().unwrap()));
        let mut shell = lw_ui::ShellState::default();
        shell.apply(lw_ui::Intent::Navigate(Route::Find));
        shell.apply(lw_ui::Intent::SearchResults(find.query));
        shell.sort = find.sort;
        shell.ascending = find.ascending;
        assert_eq!(&*shell.collection(&detail).unwrap().ids, [ids[0], ids[1]]);
        shell.apply(lw_ui::Intent::Search(Query::new("moved").unwrap()));
        assert!(shell.collection(&detail).is_none());
        let mut writer = LibraryRepository::open(database.to_str().unwrap()).unwrap();
        let mut changed = writer.get_song(ids[1]).unwrap().unwrap();
        changed.title = "Moved title".into();
        writer.upsert_song(&changed, 10.0).unwrap();
        let current = worker
            .catalog_view(
                Some(&detail),
                Some(Request {
                    query: Query::new("moved").unwrap(),
                    ..find
                }),
            )
            .unwrap();
        assert!(!Arc::ptr_eq(&prepared.library, &current.library));
        assert!(current.last_find.is_none());
        assert_eq!(&*current.collection(Route::Find).unwrap().ids, [ids[1]]);
        assert_eq!(
            current
                .row(current.collection(Route::Find).unwrap().rows[0])
                .title,
            "Moved title"
        );
        mem_sys::local_reset();
        for _ in 0..100 {
            let view = current.clone();
            assert!(Arc::ptr_eq(&current.library, &view.library));
        }
        assert_eq!(mem_sys::local_alloc_count(), 0);
        worker.preferences.record_playback(ids[0], 200.0).unwrap();
        let refreshed = worker.catalog_view(Some(&current), None).unwrap();
        assert_eq!(refreshed.discovery.play_counts[played_row], 2);
        assert_eq!(refreshed.discovery.artists[0].last_played, Some(200.0));
        assert_eq!(current.discovery.play_counts[played_row], 1);
    }
}
