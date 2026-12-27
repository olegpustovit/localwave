use lw_core::{LibraryRepository, Source, discovery::Lyrics, remote::RemoteSong};
use std::sync::atomic::AtomicBool;

fn song(id: &str) -> RemoteSong {
    RemoteSong {
        credits: Default::default(),
        id: id.into(),
        title: id.into(),
        artist: "Example band".into(),
        album: "Example album".into(),
        album_artist: "Example band".into(),
        track: None,
        disc_number: None,
        year: None,
        duration: Some(120.0),
        size: None,
        suffix: "flac".into(),
        sampling_rate: None,
        bit_depth: None,
        bitrate_kbps: None,
        cover_art: None,
        path: None,
    }
}
fn fixture() -> (LibraryRepository, Source) {
    let mut repo = LibraryRepository::open(":memory:").unwrap();
    let source = repo
        .create_source(&Source {
            dir_path: "https://old.example.test?user=fixture".into(),
            source_type: Some("subsonic".into()),
            created_at: 1.,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        repo.publish_remote_scan(
            &source,
            &[vec![song("past"), song("other")]],
            2,
            Some(2.),
            3.,
            &AtomicBool::new(false)
        )
        .unwrap(),
        Some(0)
    );
    let source = repo.source(source.id.unwrap()).unwrap().unwrap();
    (repo, source)
}

#[test]
fn review_empty_lookup_does_not_replace_manually_imported_lyrics() {
    let (mut repo, _) = fixture();
    let track = repo.get_song(1).unwrap().unwrap();
    let lyrics = Lyrics::Plain("Text selected by the listener".into());
    assert!(
        repo.save_song_lyrics(&track, None, &lyrics, Some("Imported file"))
            .unwrap()
    );
    // The lyrics worker saves successful results even when neither lookup finds a lyric.
    assert!(
        !repo
            .save_song_lyrics(&track, None, &Lyrics::None, None)
            .unwrap()
    );
    assert!(
        !repo
            .save_song_lyrics(
                &track,
                None,
                &Lyrics::Plain("Automatic text".into()),
                Some("Music server")
            )
            .unwrap()
    );
    assert_eq!(repo.discovery_lyrics().unwrap().get(&1), Some(&lyrics));
    assert_eq!(
        repo.discovery_lyric_sources().unwrap().get(&1),
        Some(&"Imported file")
    );
    let replacement = Lyrics::Plain("New text selected by the listener".into());
    assert!(
        repo.save_song_lyrics(&track, None, &replacement, Some("Imported file"))
            .unwrap()
    );
    assert_eq!(repo.discovery_lyrics().unwrap().get(&1), Some(&replacement));
    repo.save_lyrics(1, &Lyrics::None).unwrap();
    assert!(
        repo.save_song_lyrics(
            &track,
            None,
            &Lyrics::Plain("Automatic text".into()),
            Some("Music server")
        )
        .unwrap()
    );
}
#[test]
fn review_old_lyric_reply_after_an_address_edit_is_rejected() {
    let (mut repo, source) = fixture();
    let request = repo.get_song(1).unwrap().unwrap();
    let next = repo
        .move_remote_source(&source, "https://new.example.test?user=fixture", 4.)
        .unwrap();
    assert_eq!(next.id, source.id);
    let lyrics = Lyrics::Plain("Old server reply".into());
    assert!(
        !repo
            .save_song_lyrics(&request, Some(&source), &lyrics, Some("Music server"))
            .unwrap()
    );
    assert!(repo.discovery_lyrics().unwrap().is_empty());
    let restored = repo
        .move_remote_source(&next, &source.dir_path, 5.)
        .unwrap();
    assert!(
        !repo
            .save_song_lyrics(&request, Some(&source), &lyrics, Some("Music server"))
            .unwrap()
    );
    assert!(
        repo.save_song_lyrics(&request, Some(&restored), &lyrics, Some("Music server"))
            .unwrap()
    );
}
