#[cfg(any(target_os = "macos", target_os = "ios"))]
#[path = "../src/events.rs"]
#[allow(unused_imports)] // The harness-free target omits events.rs's libtest functions.
mod events;
#[path = "../src/gpu.rs"]
mod gpu;
#[path = "../../../pxui/tools/t/window_harness.rs"]
#[allow(clippy::type_complexity)] // Shared test registry signatures.
#[rustfmt::skip] // Keep the shared harness's upstream formatting.
mod harness;

fn release_keepalive() {} // This target creates no shared GPU device.

fn cloud_identity_reads_reject_the_initial_thread() {
    assert!(lw_apple_sys::cloud::current_identity().is_err());
}

fn cached_server_track_advances_and_seeks_offline_with_an_uncached_next_track() {
    use lw_apple_sys::preferences::{AppPaths, Preferences};
    use lw_bin::{
        controller::{Command, Controller},
        library::LibraryWorker,
    };
    use lw_core::{FileAvailability, FileState, Song, playback::Phase};
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };

    let base = std::env::temp_dir().join(format!("lw-server-seek-{}", std::process::id()));
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(base.clone());
    let documents = base.join("Documents");
    std::fs::create_dir_all(documents.join("Music")).unwrap();
    std::fs::write(
        documents.join("Music/first.m4a"),
        include_bytes!("../../../Tests/LocalWaveDataTests/Fixtures/tagged-m4a.m4a"),
    )
    .unwrap();
    extern "C" fn wake() {}
    let mut controller = Controller::open(
        move || {
            let mut library = LibraryWorker::open(
                &base.join("library.sqlite"),
                Preferences::open(Some(&format!("lw-server-seek-{}", std::process::id())))?,
                AppPaths {
                    documents,
                    caches: base.join("Caches"),
                    temporary: base.join("tmp"),
                    test_database: None,
                },
                lw_bin::library::headless_table_styles(),
            )?;
            library.save_settings(&lw_core::preferences::Settings {
                download_ahead: true,
                simulate_no_network: true,
                ..Default::default()
            })?;
            let user = library.current_sources()?.user.id;
            let (source, _) = library
                .repository
                .register_remote_source(user, "https://music@example.invalid/", 1.0)
                .map_err(std::io::Error::other)?;
            for (index, relative) in ["first", "second"].into_iter().enumerate() {
                library
                    .repository
                    .upsert_song(
                        &Song {
                            song_key: index as i64 + 1,
                            title: relative.into(),
                            source_id: source.id,
                            relative_path: Some(relative.into()),
                            source_availability: Some(FileAvailability::InCloud),
                            local_file_path: (index == 0).then(|| "Music/first.m4a".into()),
                            file_state: if index == 0 {
                                FileState::Copied
                            } else {
                                FileState::BookmarkOnly
                            },
                            file_extension: (index == 0).then(|| "m4a".into()),
                            ..Song::default()
                        },
                        1.0,
                    )
                    .map_err(std::io::Error::other)?;
            }
            Ok(library)
        },
        wake,
    )
    .unwrap();
    fn wait(controller: &mut Controller, ready: impl Fn(&Controller) -> bool) {
        let deadline = Instant::now() + Duration::from_millis(650);
        while !ready(controller) {
            controller.run_loop(Duration::from_millis(2));
            controller.poll().unwrap();
            assert!(Instant::now() < deadline, "{:?}", controller.status());
        }
    }
    wait(&mut controller, |player| {
        player.catalog().row_index(2).is_some()
    });
    controller.command(Command::Volume(0.0)).unwrap();
    controller
        .command(Command::Configure {
            songs: Arc::from([1, 2]),
            start: 0,
            autoplay: true,
            context: None,
        })
        .unwrap();
    wait(&mut controller, |player| {
        player.status().phase == Phase::Playing && player.status().position > 0.02
    });
    assert_eq!(controller.native_snapshot().queued[1], 0);
    let target = controller.status().duration / 2.0;
    controller.command(Command::Seek(target)).unwrap();
    wait(&mut controller, |player| {
        player.native_snapshot().position >= target && player.status().position >= target
    });
    assert_eq!(controller.status().current.unwrap().song_id, 1);
    let catalog = controller.catalog();
    assert_eq!(
        catalog.row(catalog.row_index(2).unwrap()).state,
        FileState::BookmarkOnly
    );
}

fn shuffle_all_preserves_catalog_payload_and_configures_a_real_native_queue() {
    // Installing native audio items requires the initial-thread integration host; the source is muted.
    use lw_apple_sys::preferences::{AppPaths, Preferences};
    use lw_bin::{
        controller::{Command, Controller},
        library::LibraryWorker,
    };
    use std::{
        sync::{Arc, mpsc},
        time::{Duration, Instant},
    };
    let base = std::env::temp_dir().join(format!("lw-shuffle-all-{}", std::process::id()));
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(base.clone());
    let path = base.join("Documents/Added Files/track.m4a");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        include_bytes!("../../../Tests/LocalWaveDataTests/Fixtures/tagged-m4a.m4a"),
    )
    .unwrap();
    let worker_base = base.clone();
    let suite = format!("localwave.shuffle-all.{}", std::process::id());
    let worker_suite = suite.clone();
    let (send, receive) = mpsc::sync_channel(1);
    extern "C" fn wake() {}
    let mut controller = Controller::open(
        move || {
            let mut library = LibraryWorker::open(
                &worker_base.join("library.sqlite"),
                Preferences::open(Some(&worker_suite))?,
                AppPaths {
                    documents: worker_base.join("Documents"),
                    caches: worker_base.join("Caches"),
                    temporary: worker_base.join("tmp"),
                    test_database: None,
                },
                lw_bin::library::headless_table_styles(),
            )?;
            let user = library.current_sources()?.user;
            for path_id in 1..=2 {
                library
                    .repository
                    .create_source(&lw_core::Source {
                        user_id: user.id,
                        dir_path: format!("/empty source {path_id}"),
                        path_id,
                        ..Default::default()
                    })
                    .map_err(std::io::Error::other)?;
            }
            let mut ids = Vec::new();
            for id in 1..=4 {
                let song = library
                    .repository
                    .upsert_song(
                        &lw_core::Song {
                            song_key: id,
                            path_hash: id,
                            title: format!("Shuffle {id}"),
                            artist: "Artist".into(),
                            local_file_path: Some("Added Files/track.m4a".into()),
                            file_state: lw_core::FileState::Copied,
                            ..Default::default()
                        },
                        1.0,
                    )
                    .map_err(std::io::Error::other)?;
                ids.push(song.id.unwrap());
            }
            send.send(ids).map_err(std::io::Error::other)?;
            Ok(library)
        },
        wake,
    )
    .unwrap();
    let ids = receive.recv_timeout(Duration::from_secs(1)).unwrap();
    let original: Arc<[i64]> = Arc::from([ids[0], ids[0], ids[1], ids[2], ids[3]]);
    let before = original.to_vec();
    let mut expected = before.clone();
    lw_core::queue::shuffle_songs(&mut expected, 42);
    controller.command(Command::Volume(0.0)).unwrap();
    let revision = controller
        .command(Command::ShuffleAll {
            songs: original.clone(),
            seed: 42,
            context: None,
        })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        controller.run_loop(Duration::from_millis(1));
        controller.poll().unwrap();
        if controller.status().processed_command >= revision
            && controller.native_snapshot().token != 0
            && controller.catalog().queue.as_ref().is_some_and(|queue| {
                queue
                    .entries
                    .iter()
                    .map(|entry| entry.song_id)
                    .eq(expected.iter().copied())
            })
        {
            break;
        }
        assert!(Instant::now() < deadline, "{:?}", controller.status());
    }
    assert_eq!(original.as_ref(), before);
    assert!(controller.status().fault.is_none());
    assert!(controller.status().wants_playback);
    assert!(
        !controller.status().shuffled,
        "fresh shuffled input keeps Swift's Configure semantics"
    );
    assert_eq!(controller.status().current_index, Some(0));
    assert_eq!(controller.native_snapshot().volume, 0.0);
    assert_eq!(
        controller.catalog().library_subtitle,
        "4 songs across 2 sources · 0.0 MB",
        "empty registered sources count too"
    );
    assert_eq!(
        *controller.catalog().queue.as_ref().unwrap().context,
        lw_core::context::PlaybackContext::Library
    );
    drop(controller);
    std::thread::spawn(move || {
        let library = LibraryWorker::open(
            &base.join("library.sqlite"),
            Preferences::open(Some(&suite)).unwrap(),
            AppPaths {
                documents: base.join("Documents"),
                caches: base.join("Caches"),
                temporary: base.join("tmp"),
                test_database: None,
            },
            lw_bin::library::headless_table_styles(),
        )
        .unwrap();
        let saved = library.load_player_state().unwrap();
        assert_eq!(saved.song_ids, expected);
        assert_eq!(saved.current_index, 0);
        assert_eq!(
            library.playback_context(saved.context_data.as_deref()),
            lw_core::context::PlaybackContext::Library
        );
    })
    .join()
    .unwrap();
}

fn removing_a_source_keeps_current_native_item_metadata_and_cache_lease_until_retirement() {
    // Native paused-item installation and AppKit callbacks require the initial-thread integration host.
    use lw_apple_sys::preferences::{AppPaths, Preferences};
    use lw_bin::{
        controller::{Command, Controller},
        library::LibraryWorker,
    };
    use std::{
        sync::{Arc, mpsc},
        time::{Duration, Instant},
    };
    let base = std::env::temp_dir().join(format!("lw-source-player-{}", std::process::id()));
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(base.clone());
    let path = base.join("Documents/Added Files/track.m4a");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        include_bytes!("../../../Tests/LocalWaveDataTests/Fixtures/tagged-m4a.m4a"),
    )
    .unwrap();
    let path = path.canonicalize().unwrap();
    let suite = format!("localwave.source-player.{}", std::process::id());
    let factory_base = base.clone();
    let factory_suite = suite.clone();
    let (send, receive) = mpsc::sync_channel(1);
    extern "C" fn wake() {}
    let mut controller = Controller::open(
        move || {
            let mut library = LibraryWorker::open(
                &factory_base.join("library.sqlite"),
                Preferences::open(Some(&factory_suite))?,
                AppPaths {
                    documents: factory_base.join("Documents"),
                    caches: factory_base.join("Caches"),
                    temporary: factory_base.join("tmp"),
                    test_database: None,
                },
                lw_bin::library::headless_table_styles(),
            )?;
            let user = library
                .repository
                .get_or_create_user(-1)
                .map_err(std::io::Error::other)?;
            let source = library
                .repository
                .create_source(&lw_core::Source {
                    user_id: user.id,
                    dir_path: "/Original music".into(),
                    path_id: 77,
                    ..Default::default()
                })
                .map_err(std::io::Error::other)?;
            let song = library
                .repository
                .upsert_song(
                    &lw_core::Song {
                        song_key: 1,
                        source_id: source.id,
                        title: "Retained current item".into(),
                        artist: "Retained artist".into(),
                        local_file_path: Some("Added Files/track.m4a".into()),
                        file_state: lw_core::FileState::Copied,
                        ..Default::default()
                    },
                    1.0,
                )
                .map_err(std::io::Error::other)?;
            send.send((song.id.unwrap(), source))
                .map_err(std::io::Error::other)?;
            Ok(library)
        },
        wake,
    )
    .unwrap();
    let (id, source) = receive.recv_timeout(Duration::from_secs(1)).unwrap();
    controller
        .command(Command::Configure {
            songs: Arc::from([id]),
            start: 0,
            autoplay: false,
            context: None,
        })
        .unwrap();
    let until = |controller: &mut Controller, deleted: bool| {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            controller.run_loop(Duration::from_millis(1));
            controller.poll().unwrap();
            if controller.native_snapshot().token != 0
                && controller.status().title.as_ref() == "Retained current item"
                && (!deleted || controller.catalog().row_index(id).is_none())
            {
                break;
            }
            assert!(Instant::now() < deadline, "{:?}", controller.status());
        }
    };
    until(&mut controller, false);
    let native = controller.native_snapshot();
    let database = base.join("library.sqlite");
    std::thread::spawn(move || {
        let mut repository = lw_core::LibraryRepository::open(database.to_str().unwrap()).unwrap();
        repository
            .delete_source_with_locations(&source, &[])
            .unwrap();
    })
    .join()
    .unwrap();
    controller.command(Command::RefreshCatalog).unwrap();
    until(&mut controller, true);
    assert_eq!(controller.native_snapshot().token, native.token);
    assert_eq!(controller.native_snapshot().occurrence, native.occurrence);
    assert_eq!(controller.status().artist.as_ref(), "Retained artist");
    assert!(controller.status().fault.is_none());
    let inspect_suite = suite.clone();
    let inspect_path = path.clone();
    std::thread::spawn(move || {
        let preferences = Preferences::open(Some(&inspect_suite)).unwrap();
        assert!(
            preferences
                .cache_protection()
                .path_protected(&inspect_path)
                .unwrap()
        );
    })
    .join()
    .unwrap();
    assert!(path.is_file());
    drop(controller);
    std::thread::spawn(move || {
        let preferences = Preferences::open(Some(&suite)).unwrap();
        assert!(
            !preferences
                .cache_protection()
                .path_protected(&path)
                .unwrap()
        );
    })
    .join()
    .unwrap();
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn native_folder_dialog_delivery_matches_owner_and_handles_cancel_failure_once() {
    // Initial-thread AppKit/SDL startup can exceed one second; no real picker or timed wait is used.
    let mut window = pxui_sdl::Window::open_with(
        "LocalWave folder delivery check",
        800,
        600,
        false,
        true,
        true,
    )
    .unwrap();
    let mut events = Vec::with_capacity(32);
    assert!(window.pump(&mut events));
    let chosen = sdl3_sys::test_util::dialog_reserve();
    let mut pending = Some((i64::from(chosen), events::FolderPurpose::Add(42)));
    assert!(sdl3_sys::test_util::dialog_finish(
        chosen,
        Some(&["/Music/名前"])
    ));
    assert!(sdl3_sys::wait_event_timeout(0));
    events.clear();
    assert!(window.pump(&mut events));
    assert_eq!(
        events::folder_selection(&mut pending, &mut events),
        Some(Ok(Some((
            events::FolderPurpose::Add(42),
            "/Music/名前".into()
        ))))
    );
    assert!(events::folder_selection(&mut pending, &mut events).is_none());
    let audio = sdl3_sys::test_util::dialog_reserve();
    let mut audio_pending = Some((i64::from(audio), 42));
    assert!(sdl3_sys::test_util::dialog_finish(
        audio,
        Some(&["/Music/名前.flac", "/Music/Björk.m4a"])
    ));
    assert!(sdl3_sys::wait_event_timeout(0));
    events.clear();
    assert!(window.pump(&mut events));
    assert_eq!(
        events::audio_selection(&mut audio_pending, &mut events),
        Some(Ok(Some((
            42,
            vec!["/Music/名前.flac".into(), "/Music/Björk.m4a".into()]
        ))))
    );
    assert!(events::audio_selection(&mut audio_pending, &mut events).is_none());
    let target = lw_ui::files::Target {
        user: 42,
        source: 7,
        root: 99,
    };
    for purpose in [
        events::FolderPurpose::Reconnect(target),
        events::FolderPurpose::Backup(target),
    ] {
        let id = sdl3_sys::test_util::dialog_reserve();
        pending = Some((i64::from(id), purpose));
        assert!(sdl3_sys::test_util::dialog_finish(
            id,
            Some(&["/Music/Selected"])
        ));
        events.clear();
        assert!(window.pump(&mut events));
        assert_eq!(
            events::folder_selection(&mut pending, &mut events),
            Some(Ok(Some((purpose, "/Music/Selected".into()))))
        );
    }
    for failed in [false, true] {
        let id = sdl3_sys::test_util::dialog_reserve();
        pending = Some((i64::from(id), events::FolderPurpose::Add(43)));
        assert!(if failed {
            sdl3_sys::test_util::dialog_fail(id)
        } else {
            sdl3_sys::test_util::dialog_finish(id, Some(&[]))
        });
        assert!(sdl3_sys::wait_event_timeout(0));
        events.clear();
        assert!(window.pump(&mut events));
        let result = events::folder_selection(&mut pending, &mut events).unwrap();
        if failed {
            assert!(result.is_err());
        } else {
            assert_eq!(result, Ok(None));
        }
        assert!(pending.is_none());
    }
    assert!(sdl3_sys::test_util::push_event_trace());
    events.clear();
    let _ = window.pump(&mut events);
    let mut drop = events::FileDrop::default();
    let mut received = None;
    for event in &mut events {
        if let Some(outcome) = drop.event(event, Some(42)) {
            received = Some(outcome.unwrap());
        }
    }
    assert_eq!(
        received,
        Some(events::DroppedFiles {
            user: Some(42),
            paths: vec!["/tmp/žaba.png".into()]
        })
    );
    assert!(!drop.hovered());
    window.destroy().unwrap();
}

fn media_commands_wait_for_controller_capacity_without_losing_accepted_events() {
    use lw_apple_sys::preferences::{AppPaths, Preferences};
    use lw_bin::{
        controller::{Command, Controller, Status},
        library::LibraryWorker,
    };
    use std::{
        sync::{Arc, mpsc},
        time::{Duration, Instant},
    };
    let base = std::env::temp_dir().join(format!("lw-media-{}", std::process::id()));
    std::fs::create_dir_all(&base).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(base.clone());
    let worker_base = base.clone();
    let (release, blocked) = mpsc::sync_channel(1);
    extern "C" fn wake() {}
    let mut controller = Controller::open(
        move || {
            blocked.recv().map_err(std::io::Error::other)?;
            LibraryWorker::open(
                &worker_base.join("library.sqlite"),
                Preferences::open(Some(&format!(
                    "com.olegpustovit.localwave.media-{}",
                    std::process::id()
                )))?,
                AppPaths {
                    documents: worker_base.join("Documents"),
                    caches: worker_base.join("Caches"),
                    temporary: worker_base.join("tmp"),
                    test_database: None,
                },
                lw_bin::library::headless_table_styles(),
            )
        },
        wake,
    )
    .unwrap();
    struct Release(std::sync::mpsc::SyncSender<()>);
    impl Drop for Release {
        fn drop(&mut self) {
            let _ = self.0.try_send(());
        }
    }
    let release = Release(release);
    controller.enable_media_controls(false).unwrap();
    for _ in 0..32 {
        controller.command(Command::DismissNotice).unwrap();
    }
    let status = Status {
        phase: lw_core::playback::Phase::Paused,
        queue_len: 1,
        title: Arc::from("Isolated"),
        ..Default::default()
    };
    let media = controller.media_controls().unwrap();
    media.sync(&status).unwrap();
    for _ in 0..32 {
        assert_eq!(media.native.inject(1, 0.0), 0);
    }
    assert_eq!(media.native.inject(1, 0.0), 200);
    controller.poll().unwrap();
    assert_eq!(
        controller
            .media_controls()
            .unwrap()
            .native
            .peek()
            .unwrap()
            .kind,
        1,
        "busy worker must not consume the remote head"
    );
    release.0.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        controller.poll().unwrap();
        if controller.status().processed_command >= 64 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "accepted remote commands were lost"
        );
        std::thread::yield_now();
    }
    assert!(controller.media_controls().unwrap().native.peek().is_none());
    assert_eq!(controller.status().queue_len, 0);
}

fn native_media_callbacks_metadata_artwork_and_warm_delivery_are_isolated_and_bounded() {
    use lw_bin::controller::Status;
    use lw_core::{Song, playback::Phase, queue::Entry};
    use lw_ui::artwork::{Request, Want};
    use std::sync::Arc;
    assert_eq!(
        lw_apple_sys::media::verify_callbacks(),
        0,
        "native callback stage"
    );
    extern "C" fn wake() {}
    let mut media = lw_bin::media::Media::open(false, wake).unwrap();
    assert_eq!(media.native.inject(1, 0.0), 110);
    let mut status = Status {
        current: Some(Entry { id: 1, song_id: 7 }),
        queue_len: 2,
        generation: 9,
        phase: Phase::Paused,
        title: Arc::from("Track 🎵"),
        artist: Arc::from("Artist"),
        album: Arc::from("Album"),
        position: 1.25,
        duration: 30.0,
        ..Default::default()
    };
    let catalog = prepared_catalog(vec![Song {
        id: Some(7),
        title: status.title.to_string(),
        cover_art_path: Some("cover.png".into()),
        ..Default::default()
    }]);
    let cover = catalog.row(0).cover_art_id;
    media.sync(&status).unwrap();
    media.artwork(&catalog, 0, std::iter::empty()).unwrap();
    let mut request = Request::default();
    for id in 2..=9 {
        assert!(request.insert(Want::new(id, 512).unwrap(), "other.png"));
    }
    media.request_artwork(&mut request);
    assert_eq!(request.wants().len(), 8);
    assert_eq!(
        request.wants()[0].id(),
        cover,
        "Now Playing must not starve behind a full visible packet"
    );
    let ready = lw_bin::library::ArtworkReady {
        epoch: 0,
        revision: 10,
        artwork_id: Want::new(cover, 256).unwrap(),
        thumbnail: Some(lw_apple_sys::artwork::Thumbnail {
            width: 2,
            height: 1,
            pixels: vec![255, 0, 0, 255, 0, 128, 255, 128],
        }),
    };
    media.artwork(&catalog, 0, std::iter::once(&ready)).unwrap();
    assert_eq!(media.native.state().artwork_width, 2);
    let baseline = media.native.state();
    mem_sys::local_reset();
    for _ in 0..1000 {
        media.sync(&status).unwrap();
        media.artwork(&catalog, 0, std::iter::once(&ready)).unwrap();
        let mut request = Request::default();
        media.request_artwork(&mut request);
        assert!(request.wants().is_empty());
        assert!(media.native.peek().is_none());
    }
    assert_eq!(mem_sys::local_alloc_count(), 0);
    assert_eq!(
        media.native.state(),
        baseline,
        "quiet polls must not republish metadata"
    );
    for kind in 1..=7 {
        assert_eq!(media.native.inject(kind, 3.5), 0);
    }
    for kind in 1..=7 {
        let head = media.native.peek().unwrap();
        assert_eq!(head.kind, kind);
        assert_eq!(
            media.native.peek(),
            Some(head),
            "backpressure must retain the head"
        );
        media.native.acknowledge();
    }
    assert!(media.native.peek().is_none());
    assert_eq!(media.native.inject(7, f64::NAN), 200);
    status.position += 0.001;
    media.sync(&status).unwrap();
    assert_eq!(
        media.native.state().updates,
        baseline.updates + 1,
        "small paused seeks must publish"
    );
    assert_eq!(
        media.native.state().artwork_width,
        2,
        "clock changes must retain artwork"
    );
    status.phase = Phase::Playing;
    media.sync(&status).unwrap();
    mem_sys::local_reset();
    for _ in 0..1000 {
        media.sync(&status).unwrap();
    }
    assert_eq!(mem_sys::local_alloc_count(), 0);
    status.position += 5.0;
    media.sync(&status).unwrap();
    assert_eq!(media.native.state().position, status.position);
    media.artwork(&catalog, 1, std::iter::once(&ready)).unwrap();
    assert_eq!(
        media.native.state().artwork_width,
        0,
        "old-epoch artwork must be cleared"
    );
    status.phase = Phase::Stopped;
    media.sync(&status).unwrap();
    assert_eq!(media.native.state().song, 0);
    assert_eq!(media.native.state().playback_state, 3);
    status.queue_len = 0;
    media.sync(&status).unwrap();
    assert_eq!(media.native.inject(1, 0.0), 110);
}

fn worker_artwork_uploads_render_warm_and_refresh_without_replaying_covers() {
    // ImageIO, real GPU presentation and its frame fences require this main-thread integration process.
    if !compositor() {
        return;
    }
    mem_sys::set_peer(pxui::library_counter);
    // Linux Graphics never draws a hidden window.
    let mut window = lw_bin::host::Window::open_with(
        "LocalWave artwork check",
        1440,
        872,
        false,
        cfg!(not(target_os = "linux")),
        true,
    )
    .unwrap();
    let mut ui = pxui::Ui::new(
        &pxui::UiDesc::new(pxui::Platform::Apple)
            .font_size(15.0)
            .fonts(&[pxui::FontData(lw_ui::FONT), pxui::FontData(lw_ui::MONO)]),
    )
    .expect("pxui Ui");
    let mut theme = pxui::ThemeHandle::default();
    lw_ui::apply_palette(&mut theme, pxui::theme::Tokens::DEFAULT.is_dark());
    ui.set_theme(&theme).unwrap();
    let mut graphics = gpu::Graphics::open(&mut window, &mut ui).unwrap();
    static DECODED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    extern "C" fn wake() {
        DECODED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        lw_bin::host::wake();
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../Tests/LocalWaveDataTests/Fixtures/artwork-rgba.png");
    let path = path.to_str().unwrap();
    let mut worker = lw_bin::library::ArtworkWorker::open(
        Some(std::path::Path::new(path).parent().unwrap().to_owned()),
        wake,
    )
    .unwrap();
    let catalog = prepared_catalog(vec![lw_core::Song {
        id: Some(7),
        title: "Covered song".into(),
        album: "Covered album".into(),
        cover_art_path: Some(path.into()),
        ..Default::default()
    }]);
    let mut state = lw_ui::ShellState::default();
    state.apply(lw_ui::Intent::Navigate(lw_ui::catalog::Route::Albums));
    gpu::sync_artwork(
        &mut graphics,
        std::sync::Arc::as_ptr(&catalog.library) as usize,
        None,
    )
    .unwrap();
    gpu::configure_artwork(&mut graphics, 1440.0, 872.0, 1.0).unwrap();
    // the catalog's cover, then filler ids up to a full packet
    let ids: Vec<usize> = std::iter::once(catalog.row(0).cover_art_id)
        .chain(1..)
        .take(lw_ui::artwork::REQUEST_CAPACITY)
        .collect();
    for &id in &ids {
        graphics.images().get(id, path, 360.0, None);
    }
    let mut request = lw_ui::artwork::Request::default();
    graphics.images().requests(None, &mut request);
    worker.request(&request).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
    while DECODED.load(std::sync::atomic::Ordering::SeqCst) < lw_ui::artwork::REQUEST_CAPACITY {
        assert!(
            std::time::Instant::now() < deadline,
            "artwork worker timed out"
        );
        std::thread::yield_now();
    }
    assert!(worker.poll());
    assert_eq!(
        worker.ready_images().count(),
        lw_ui::artwork::REQUEST_CAPACITY
    );
    gpu::sync_artwork(
        &mut graphics,
        std::sync::Arc::as_ptr(&catalog.library) as usize,
        worker.ready_images(),
    )
    .unwrap();

    // each 8x4 cover carries its 4x2, 2x1 and 1x1 mip levels
    assert_eq!(
        graphics.resident_image_bytes(),
        (8 * 4 + 4 * 2 + 2 + 1) * 4 * lw_ui::artwork::REQUEST_CAPACITY
    );
    for frame in 0..24 {
        mem_sys::local_reset();
        assert!(
            !gpu::sync_artwork(
                &mut graphics,
                std::sync::Arc::as_ptr(&catalog.library) as usize,
                worker.ready_images()
            )
            .unwrap()
        );
        let player = lw_ui::PlayerView {
            artwork: Some(graphics.images()),
            waveform: Some(&[0.5; 512]),
            revision: frame,
            current_id: Some(7),
            initialized: true,
            title: "Covered song",
            ..Default::default()
        };
        lw_ui::testing::frame(
            &mut ui,
            &pxui::FrameIn::new(1440.0, 872.0).time(frame as f64 * 0.02),
            &mut |ui| lw_ui::shell(ui, &player, frame as f64, &catalog, &state, &mut None),
        )
        .unwrap();
        invited(&mut window);
        assert!(graphics.draw(&mut window, &ui, None).unwrap());
        assert!(
            ui.layers()
                .map(|layer| layer
                    .instances
                    .iter()
                    .filter(|instance| instance.kind == pxui::draw::kind::IMAGE)
                    .count())
                .sum::<usize>()
                >= 2,
            "album and Now panel must contain actual image draws"
        );
        // The first ten clocks visit every digit before measuring the warm glyph/image paths.
        if frame >= 10 {
            // pxui's Vulkan queue keeps its last 16 GPU times; the 17th draw grows that list to its final size.
            let history = cfg!(target_os = "linux") && frame == 16;
            assert_eq!(
                mem_sys::local_alloc_count(),
                if history { 1 } else { 0 },
                "warm artwork build, glyphs, image wrappers and native draw"
            );
        }
        let mut request = lw_ui::artwork::Request::default();
        graphics.images().requests(None, &mut request);
        assert!(request.wants().is_empty());
    }
    graphics.sync_images(42).unwrap();
    assert!(!gpu::sync_artwork(&mut graphics, 42, worker.ready_images()).unwrap());
    for &id in &ids {
        assert!(
            graphics.images().quality(id).is_none(),
            "a replayed batch must not resurrect evicted covers"
        );
    }
    for frame in 0..3 {
        let player = lw_ui::PlayerView {
            artwork: Some(graphics.images()),
            revision: 30 + frame,
            ..Default::default()
        };
        lw_ui::testing::frame(
            &mut ui,
            &pxui::FrameIn::new(1440.0, 872.0).time(1.0 + frame as f64 * 0.02),
            &mut |ui| lw_ui::shell(ui, &player, frame as f64, &catalog, &state, &mut None),
        )
        .unwrap();
        let image_quads: usize = ui
            .layers()
            .map(|layer| {
                layer
                    .instances
                    .iter()
                    .filter(|instance| instance.kind == pxui::draw::kind::IMAGE)
                    .count()
            })
            .sum();
        assert_eq!(
            image_quads, 0,
            "cleared artwork must not leave image instances"
        );
        invited(&mut window);
        assert!(graphics.draw(&mut window, &ui, None).unwrap());
    }
    drop(worker);
    lw_bin::host::close(graphics).unwrap();
    window.destroy().unwrap();
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn native_window_resizes_enables_zoom_and_measures_titlebar_clearance() {
    // Native AppKit/SDL startup and window geometry require a main-thread integration process.
    let mut window =
        pxui_sdl::Window::open_with("LocalWave chrome check", 800, 600, false, true, true).unwrap();
    window.set_resizable(true).unwrap();
    let chrome = pxui_host::Chrome::open(window.token().unwrap(), (320.0, 480.0)).unwrap();
    for (width, height) in [(800, 600), (1000, 720), (640, 480), (390, 844), (320, 480)] {
        window.resize(width, height).unwrap();
        let state = chrome.snapshot().unwrap();
        assert_eq!(
            (
                state.resizable,
                state.zoom_enabled,
                state.full_size_content,
                state.full_screen_primary
            ),
            (1, 1, 1, 1),
            "{state:?}"
        );
        assert!(state.top_inset > 0.0 && state.top_inset < 80.0, "{state:?}");
        assert_eq!(window.extent().logical, (width, height));
        assert_eq!(
            (state.content_width, state.content_height),
            (width as f64, height as f64)
        );
    }
    window.destroy().unwrap();
    assert!(
        chrome.snapshot().is_err(),
        "invalidated native tokens cannot be queried"
    );
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn system_preferences_use_appkit_notifications_and_cached_warm_reads() {
    extern "C" fn wake() {}
    let mut window =
        pxui_sdl::Window::open_with("LocalWave preferences check", 320, 240, false, true, true)
            .unwrap();
    let environment = window.preferences(wake).unwrap();
    let cover = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../Tests/LocalWaveDataTests/Fixtures/artwork-rgba.png");
    assert!(
        lw_apple_sys::artwork::thumbnail(&cover, 32).is_err(),
        "image decoding must never run on the UI thread"
    );
    let first = environment.snapshot();
    assert!((1..=2).contains(&first.appearance) && first.reduced_motion <= 1);
    for _ in 0..20 {
        mem_sys::local_reset();
        assert_eq!(environment.snapshot(), first);
        assert_eq!(
            mem_sys::local_alloc_count(),
            0,
            "cached AppKit reads allocate nothing"
        );
    }
    assert!(
        sdl3_sys::preferences::verify_notifications(),
        "appearance KVO, workspace notifications, duplicate suppression and observer teardown"
    );
    drop(environment);
    window.destroy().unwrap();
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
// SDL startup and real event routing require a main-thread integration process, bounded by cargo t.
fn real_numeric_input_and_ui_build_allocate_nothing_when_warm() {
    let mut position;
    mem_sys::set_peer(pxui::library_counter);
    let mut window =
        pxui_sdl::Window::open_with("LocalWave input check", 1440, 872, false, true, true).unwrap();
    let mut ui = pxui::Ui::new(
        &pxui::UiDesc::new(pxui::Platform::Apple)
            .font_size(15.0)
            .fonts(&[pxui::FontData(lw_ui::FONT), pxui::FontData(lw_ui::MONO)]),
    )
    .expect("pxui Ui");
    let mut theme = pxui::ThemeHandle::default();
    lw_ui::apply_palette(&mut theme, pxui::theme::Tokens::DEFAULT.is_dark());
    ui.set_theme(&theme).unwrap();
    ui.set_a11y(true);
    let mut incoming = Vec::with_capacity(256);
    let mut encoded = pxui_host::Events::default();
    let mut platform = pxui_host::Platform::default();
    let catalog = prepared_catalog(Vec::new());
    let state = lw_ui::ShellState::default();
    let mut player = lw_ui::PlayerView {
        waveform: Some(&[0.5; 512]),
        revision: 0,
        title: "Input check",
        context: "Library",
        message: "",
        playing: false,
        initialized: true,
        duration: 300.0,
        ..lw_ui::PlayerView::default()
    };
    for frame in 0..120 {
        if frame == 20 {
            mem_sys::local_reset();
        }
        incoming.clear();
        assert!(sdl3_sys::test_util::push_numeric_trace());
        assert!(platform.pump(&mut window, &mut incoming).unwrap());
        assert!(window.take_failure().is_none());
        if frame >= 20 {
            assert_eq!(mem_sys::local_alloc_count(), 0, "SDL pump allocated");
        }
        let wire = encoded.encode(&incoming);
        if frame >= 20 {
            assert_eq!(mem_sys::local_alloc_count(), 0, "event encoding allocated");
        }
        player.revision = frame;
        position = frame as f64;
        player.playing = frame % 2 == 0;
        player.context = if player.playing {
            "Favorites"
        } else {
            "Library"
        };
        player.message = if player.playing {
            "Unavailable track skipped"
        } else {
            ""
        };
        let mut intent = None;
        lw_ui::testing::frame(
            &mut ui,
            &{
                let mut frame = pxui::FrameIn::new(1440.0, 872.0).time(frame as f64);
                frame = frame.events(&wire[..]);
                frame
            },
            &mut |ui| lw_ui::shell(ui, &player, position, &catalog, &state, &mut intent),
        )
        .unwrap();
        if frame >= 20 {
            assert_eq!(mem_sys::local_alloc_count(), 0, "UI input/build allocated");
        }
        platform.apply(&mut window, &ui).unwrap();
        if frame >= 20 {
            assert_eq!(mem_sys::local_alloc_count(), 0, "platform output allocated");
        }
    }
    let allocations = mem_sys::local_alloc_count();
    assert_eq!(
        allocations, 0,
        "native SDL input through app encoding and UI build allocated after warming"
    );
    window.destroy().unwrap();
}

/// Linux windows open only in the private compositor the caller vouches for, never on the desktop.
fn compositor() -> bool {
    let private = cfg!(not(target_os = "linux"))
        || std::env::var_os("LOCALWAVE_TEST_COMPOSITOR").is_some_and(|value| value == "1");
    if !private {
        println!("RAYS_TEST_SKIP: set LOCALWAVE_TEST_COMPOSITOR=1 inside a headless compositor");
    }
    private
}

/// Waits out the Wayland frame in flight; other hosts wait inside the draw.
fn invited(window: &mut lw_bin::host::Window) {
    #[cfg(target_os = "linux")]
    {
        let deadline = window.time() + 1.0;
        while !window.frame_ready() {
            assert!(window.time() < deadline, "no frame callback");
            window.wait(Some(deadline));
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = window;
}

#[cfg(target_os = "linux")]
fn linux_loop_paces_frames_sleeps_when_idle_wakes_from_workers_and_finishes_once() {
    use lw_bin::host::{Schedule, Signal, run_with_density, wake};
    use std::{cell::RefCell, rc::Rc, time::Duration};
    if !compositor() {
        return;
    }
    #[derive(Default)]
    struct Seen {
        frames: usize,
        draws: usize,
        idle: Option<(f64, usize)>,
        woken: bool,
        finishes: usize,
    }
    let seen = Rc::new(RefCell::new(Seen::default()));
    let log = seen.clone();
    let mut parts = None;
    let result = run_with_density(
        "LocalWave loop check",
        320,
        240,
        true,
        Box::new(move |window, signal| {
            let mut seen = log.borrow_mut();
            match signal {
                Signal::Initialize => {
                    let mut ui = pxui::Ui::new(&pxui::UiDesc::DEFAULT).unwrap();
                    let graphics = gpu::Graphics::open(window, &mut ui).unwrap();
                    parts = Some((graphics, ui, pxui_host::Platform::default(), Vec::new()));
                    return Ok(Schedule::NextFrame);
                }
                Signal::Finish => {
                    seen.finishes += 1;
                    let (graphics, ..) = parts.take().unwrap();
                    lw_bin::host::close(graphics).unwrap();
                    assert!(
                        window.visible().is_ok(),
                        "resources close before the window"
                    );
                    return Ok(Schedule::Exit);
                }
                Signal::Frame => {}
                other => panic!("{other:?} in a visible window"),
            }
            let (graphics, ui, platform, events) = parts.as_mut().unwrap();
            events.clear();
            assert!(lw_bin::host::pump(platform, window, events).unwrap());
            seen.frames += 1;
            if seen.draws < 4 {
                assert!(window.frame_ready(), "a frame is sent only when invited");
                let text = format!("Frame {}", seen.draws);
                ui.frame(&pxui::FrameIn::new(320.0, 240.0), &mut |ui| {
                    ui.label(&text, pxui::Label::DEFAULT);
                })
                .unwrap();
                seen.draws += usize::from(graphics.draw(window, ui, None).unwrap());
                return Ok(Schedule::NextFrame);
            }
            let now = window.time();
            let Some((until, frames)) = seen.idle else {
                seen.idle = Some((now + 0.3, seen.frames));
                return Ok(Schedule::WaitUntil(Some(now + 0.3)));
            };
            if now < until {
                return Ok(Schedule::WaitUntil(Some(until)));
            }
            // The last present's callback and stray compositor events may wake it, never a poll.
            assert!(
                seen.frames - frames < 6,
                "{} idle wakes",
                seen.frames - frames
            );
            if !seen.woken {
                seen.woken = true;
                std::thread::spawn(|| {
                    std::thread::sleep(Duration::from_millis(20));
                    assert!(wake());
                });
                return Ok(Schedule::WaitUntil(None));
            }
            Err("stop".into())
        }),
    );
    assert_eq!(
        result,
        Err("stop".into()),
        "a callback error survives cleanup"
    );
    let seen = seen.borrow();
    assert_eq!((seen.draws, seen.woken, seen.finishes), (4, true, 1));
}

fn main() {
    harness::run(&[
        #[cfg(target_os = "linux")]
        (
            "linux_loop_paces_frames_sleeps_when_idle_wakes_from_workers_and_finishes_once",
            linux_loop_paces_frames_sleeps_when_idle_wakes_from_workers_and_finishes_once,
        ),
        (
            "shuffle_all_preserves_catalog_payload_and_configures_a_real_native_queue",
            shuffle_all_preserves_catalog_payload_and_configures_a_real_native_queue,
        ),
        (
            "removing_a_source_keeps_current_native_item_metadata_and_cache_lease_until_retirement",
            removing_a_source_keeps_current_native_item_metadata_and_cache_lease_until_retirement,
        ),
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        (
            "native_folder_dialog_delivery_matches_owner_and_handles_cancel_failure_once",
            native_folder_dialog_delivery_matches_owner_and_handles_cancel_failure_once,
        ),
        (
            "cloud_identity_reads_reject_the_initial_thread",
            cloud_identity_reads_reject_the_initial_thread,
        ),
        (
            "cached_server_track_advances_and_seeks_offline_with_an_uncached_next_track",
            cached_server_track_advances_and_seeks_offline_with_an_uncached_next_track,
        ),
        (
            "media_commands_wait_for_controller_capacity_without_losing_accepted_events",
            media_commands_wait_for_controller_capacity_without_losing_accepted_events,
        ),
        (
            "native_media_callbacks_metadata_artwork_and_warm_delivery_are_isolated_and_bounded",
            native_media_callbacks_metadata_artwork_and_warm_delivery_are_isolated_and_bounded,
        ),
        (
            "worker_artwork_uploads_render_warm_and_refresh_without_replaying_covers",
            worker_artwork_uploads_render_warm_and_refresh_without_replaying_covers,
        ),
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        (
            "native_window_resizes_enables_zoom_and_measures_titlebar_clearance",
            native_window_resizes_enables_zoom_and_measures_titlebar_clearance,
        ),
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        (
            "system_preferences_use_appkit_notifications_and_cached_warm_reads",
            system_preferences_use_appkit_notifications_and_cached_warm_reads,
        ),
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        (
            "real_numeric_input_and_ui_build_allocate_nothing_when_warm",
            real_numeric_input_and_ui_build_allocate_nothing_when_warm,
        ),
    ]);
}

fn prepared_catalog(songs: Vec<lw_core::Song>) -> lw_ui::catalog::Catalog {
    let mut catalog = lw_ui::catalog::Catalog::new(songs);
    catalog
        .prepare_tables(&lw_ui::catalog::TableStyles::resolve(
            &pxui::Ui::new(
                &pxui::UiDesc::new(pxui::Platform::Apple)
                    .font_size(15.0)
                    .fonts(&[pxui::FontData(lw_ui::FONT), pxui::FontData(lw_ui::MONO)]),
            )
            .expect("pxui Ui"),
        ))
        .unwrap();
    catalog
}
