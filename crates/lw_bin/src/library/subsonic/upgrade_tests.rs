use super::{Remote, Server, sync};
use crate::library::{LibraryWorker, headless_table_styles};
use lw_apple_sys::{
    history::Record,
    preferences::{AppPaths, Preferences},
};
use lw_core::{FileState, Source, preferences::PlayerState};
use std::{
    collections::VecDeque,
    fs, io,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};

const PING: &str = r#"{"subsonic-response":{"status":"ok","openSubsonic":true}}"#;
const SCAN: &str = r#"{"subsonic-response":{"status":"ok","scanStatus":{"scanning":false,"count":2,"lastScan":2}}}"#;
const EMPTY: &str = r#"{"subsonic-response":{"status":"ok","searchResult3":{}}}"#;

fn song(id: &str) -> String {
    format!(
        r#"{{"subsonic-response":{{"status":"ok","searchResult3":{{"song":[{{"id":"{id}","title":"Track {id}","artist":"Maker","album":"Records","artists":[{{"id":"person","name":"Maker"}}],"suffix":"flac"}}]}}}}}}"#
    )
}

struct Pages(VecDeque<io::Result<String>>);
impl Remote for Pages {
    fn get(&mut self, _: &str) -> io::Result<Vec<u8>> {
        self.0
            .pop_front()
            .expect("unexpected server request")
            .map(String::into_bytes)
    }
}

fn replies(after_first_page: Option<io::Error>) -> Pages {
    let mut pages = VecDeque::from([Ok(PING.into()), Ok(SCAN.into()), Ok(song("one"))]);
    if let Some(error) = after_first_page {
        pages.push_back(Err(error));
    } else {
        pages.extend([Ok(song("two")), Ok(EMPTY.into()), Ok(SCAN.into())]);
    }
    Pages(pages)
}

#[test]
fn upgrading_and_retrying_keeps_the_queue_history_pins_and_cached_file() {
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let base = Cleanup(std::env::temp_dir().join(format!("lw-build-26-{}", std::process::id())));
    let documents = base.0.join("Documents");
    let db = base.0.join("library.sqlite");
    let audio = documents.join("Music/one.flac");
    fs::create_dir_all(audio.parent().unwrap()).unwrap();
    fs::write(&audio, b"synthetic existing cache").unwrap();
    let suite = format!("app.localwave.build-26-test-{}", std::process::id());
    let open = || {
        LibraryWorker::open(
            &db,
            Preferences::open(Some(&suite)).unwrap(),
            AppPaths {
                documents: documents.clone(),
                caches: base.0.join("Caches"),
                temporary: base.0.join("tmp"),
                test_database: None,
            },
            headless_table_styles(),
        )
        .unwrap()
    };
    let cancelled = AtomicBool::new(false);
    let mut worker = open();
    let server = Server::new("https://example.test/", "fixture", "password".into()).unwrap();
    let source = worker
        .repository
        .create_source(&Source {
            dir_path: server.source_dir(),
            source_type: Some("subsonic".into()),
            ..Default::default()
        })
        .unwrap();
    let id = source.id.unwrap();
    sync(
        &mut worker.repository,
        &source,
        &server,
        &mut replies(None),
        &cancelled,
        10.0,
        &mut |_, _| {},
    )
    .unwrap();
    let source = worker.repository.source(id).unwrap().unwrap();
    let track = |worker: &LibraryWorker, name| {
        worker
            .repository
            .song_at_source_path(id, name)
            .unwrap()
            .unwrap()
            .id
            .unwrap()
    };
    let (one, two) = (track(&worker, "one"), track(&worker, "two"));
    worker
        .repository
        .update_cached_file(
            one,
            Some("Music/one.flac"),
            FileState::Copied,
            FileState::BookmarkOnly,
            None,
        )
        .unwrap();
    worker.repository.set_favorite(one, true).unwrap();
    let list = worker
        .repository
        .create_playlist_with_songs("Keep", &[two, one], 11.0)
        .unwrap();
    let saved = PlayerState {
        song_ids: vec![two, one, two],
        current_index: 2,
        volume: Some(0.6),
        context_data: None,
    };
    worker.save_player_state(&saved).unwrap();
    worker.preferences.set_pinned(one, true);
    worker.preferences.record_playback(one, 12.5).unwrap();
    worker.preferences.record_playback(one, 32.5).unwrap();
    drop(worker);

    // Recreate the build 26 schema and force the next unchanged scan to read structured metadata.
    let before = lw_sqlite::Connection::open(db.to_str().unwrap()).unwrap();
    before.execute_batch("DROP TRIGGER lw_discovery_delete; DROP TABLE lw_discovery_lyrics; DROP TABLE lw_discovery_credit; DROP TABLE lw_discovery_song; UPDATE sources SET remoteSyncFormat=2;").unwrap();
    drop(before);
    let mut worker = open();
    assert!(!worker.repository.remote_sync_format_is_current(id).unwrap());
    assert!(worker.repository.discovery_credits().unwrap().is_empty());
    let assert_kept = |worker: &LibraryWorker| {
        assert_eq!(worker.load_player_state().unwrap(), saved);
        let restored = worker.repository.restore_queue(&saved).unwrap();
        assert_eq!(restored.current_index, Some(2));
        assert_eq!(
            restored
                .songs
                .iter()
                .map(|song| song.id.unwrap())
                .collect::<Vec<_>>(),
            [two, one, two]
        );
        assert!(worker.preferences.import_snapshot().pinned(one));
        assert!(!worker.preferences.import_snapshot().pinned(two));
        assert_eq!(
            worker.playback_history().get(one),
            Record {
                plays: 2,
                last_played: Some(32.5)
            }
        );
        let cached = worker.repository.get_song(one).unwrap().unwrap();
        assert_eq!(
            (
                cached.is_favorite,
                cached.file_state,
                cached.local_file_path.as_deref()
            ),
            (1, FileState::Copied, Some("Music/one.flac"))
        );
        assert_eq!(
            worker
                .repository
                .playlist_songs(list.id)
                .unwrap()
                .iter()
                .map(|s| s.id.unwrap())
                .collect::<Vec<_>>(),
            [two, one]
        );
        assert_eq!(fs::read(&audio).unwrap(), b"synthetic existing cache");
    };
    assert_kept(&worker);
    let mut progress = Vec::new();
    let cancelled_scan = sync(
        &mut worker.repository,
        &source,
        &server,
        &mut replies(None),
        &cancelled,
        40.0,
        &mut |count, total| {
            progress.push((count, total));
            cancelled.store(true, Ordering::Relaxed);
        },
    )
    .unwrap_err();
    assert_eq!(cancelled_scan.kind(), io::ErrorKind::Interrupted);
    assert_eq!(progress, [(1, Some(2))]);
    assert_eq!(worker.repository.source(id).unwrap(), Some(source));
    assert!(worker.repository.discovery_credits().unwrap().is_empty());
    assert_kept(&worker);
    cancelled.store(false, Ordering::Relaxed);
    for (kind, message) in [
        (io::ErrorKind::TimedOut, "Server timed out"),
        (io::ErrorKind::Other, "HTTP status 401"),
    ] {
        let source = worker.repository.source(id).unwrap().unwrap();
        let err = sync(
            &mut worker.repository,
            &source,
            &server,
            &mut replies(Some(io::Error::new(kind, message))),
            &cancelled,
            40.0,
            &mut |_, _| {},
        )
        .unwrap_err();
        assert_eq!(err.kind(), kind);
        let updated = worker.repository.source(id).unwrap().unwrap();
        assert_eq!(updated.last_synced_at, source.last_synced_at);
        assert_eq!(updated.total_paths, source.total_paths);
        assert_eq!(updated.sync_error.as_deref(), Some(message));
        assert!(worker.repository.discovery_credits().unwrap().is_empty());
        assert_kept(&worker);
    }
    let source = worker.repository.source(id).unwrap().unwrap();
    let summary = sync(
        &mut worker.repository,
        &source,
        &server,
        &mut replies(None),
        &cancelled,
        45.0,
        &mut |_, _| {},
    )
    .unwrap();
    assert!(summary.complete && !summary.unchanged);
    assert_eq!((summary.songs, summary.removed), (2, 0));
    assert!(
        worker
            .repository
            .source(id)
            .unwrap()
            .unwrap()
            .sync_error
            .is_none()
    );
    assert_eq!(
        worker.repository.discovery_credits().unwrap()[&one].artists[0]
            .id
            .as_deref(),
        Some("person")
    );
    assert_kept(&worker);
    worker.preferences.set_pinned(one, false);
}
