use super::super::tests::shared;
use super::*;
use crate::library::LibraryWorker;
use lw_apple_sys::preferences::{AppPaths, Preferences};
use lw_core::{LibraryRepository, Song};
use std::{
    io,
    time::{Duration, Instant},
};

#[test]
fn review_lookup_does_not_displace_an_accepted_lyric_import() {
    let name = format!("lw-lyrics-mailbox-{}", std::process::id());
    let suite = format!("localwave.{name}");
    let root = std::env::temp_dir().join(name);
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(root.clone());
    let documents = root.join("Documents");
    std::fs::create_dir_all(&documents).unwrap();
    let path = root.join("library.sqlite");
    let mut repo = LibraryRepository::open(path.to_str().unwrap()).unwrap();
    for id in 1..=2 {
        repo.upsert_song(
            &Song {
                song_key: id,
                path_hash: id,
                title: format!("Fixture {id}"),
                ..Default::default()
            },
            1.,
        )
        .unwrap();
    }
    let owner = shared();
    let import = |text: &[u8]| Request {
        song: 1,
        force: true,
        bytes: Some(text.to_vec()),
        selection: None,
    };
    owner
        .send_lyrics(import(b"Text selected by the listener"))
        .unwrap();
    let busy = owner.send_lyrics(import(b"Must not replace the queued import"));
    assert_eq!(busy.unwrap_err().kind(), io::ErrorKind::WouldBlock);
    owner
        .send_lyrics(Request {
            song: 2,
            force: false,
            bytes: None,
            selection: None,
        })
        .unwrap();

    let worker = owner.clone();
    let join = std::thread::spawn(move || {
        Worker::run(
            move || {
                LibraryWorker::open(
                    &path,
                    Preferences::open(Some(&suite))?,
                    AppPaths {
                        documents,
                        caches: root.join("Caches"),
                        temporary: root.join("tmp"),
                        test_database: None,
                    },
                    crate::library::headless_table_styles(),
                )
            },
            worker,
        )
    });
    let deadline = Instant::now() + Duration::from_secs(2);
    let (lookup_completed, import_completed) = loop {
        let stored = repo.discovery_lyrics().unwrap();
        if stored.contains_key(&2) || Instant::now() >= deadline {
            break (stored.contains_key(&2), stored.contains_key(&1));
        }
        std::thread::yield_now();
    };
    // Closing before a new dequeue must still flush the accepted import.
    let queued = owner.send_lyrics(import(b"Saved on shutdown"));
    owner.inbox.lock().unwrap().closed = true;
    owner.changed.notify_one();
    join.join().unwrap();
    assert!(lookup_completed, "automatic lookup did not complete");
    assert!(
        import_completed,
        "automatic lookup completed, while the accepted import never saved"
    );
    queued.unwrap();
    assert_eq!(
        repo.discovery_lyrics().unwrap().get(&1),
        Some(&Lyrics::Plain("Saved on shutdown".into()))
    );
}
