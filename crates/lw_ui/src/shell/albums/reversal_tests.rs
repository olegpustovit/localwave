use super::*;
use pxui::{FrameIn, Platform};

#[test]
fn desktop_album_reversal_at_130_ms_stays_allocation_free() {
    mem_sys::set_peer(pxui::library_counter);
    let catalog = crate::tests::prepared(
        (1..=1_000)
            .map(|id| lw_core::Song {
                id: Some(id),
                title: format!("Track {id:05}"),
                artist: format!("Artist {}", id % 10),
                album: format!("Album {}", id % 100),
                cover_art_path: Some(format!("CoverArt/{}.png", id % 100)),
                duration: Some(240.0),
                file_extension: Some("m4a".into()),
                release_year: Some(2019),
                ..Default::default()
            })
            .collect(),
    );
    let mut images = crate::artwork::Images::default();
    for i in 0..catalog.len() {
        let id = catalog.row(i).cover_art_id;
        // This test checks the CPU paint list. No renderer dereferences the texture handles.
        let texture = std::ptr::without_provenance_mut(id + 1);
        let image = pxui::Image::rgba8(512, 512, texture, texture);
        images.store(crate::artwork::Want::new(id, 512).unwrap(), Some(image));
    }
    let peaks = [0.5; lw_core::waveform::PEAK_COUNT];
    let player = PlayerView {
        initialized: true,
        current_id: Some(1),
        duration: 240.0,
        artwork: Some(&images),
        waveform: Some(&peaks),
        ..Default::default()
    };
    let mut ui = crate::test_ui(Platform::Other, None, &[crate::FONT, crate::MONO]);
    ui.verify_views(false);
    ui.set_a11y(true);
    let mut state = ShellState::default();
    state.apply(Intent::Navigate(Route::Albums));
    // Match the motion workload: open at phase 2 and reverse eight 16.25 ms steps later.
    for i in 0usize..162 {
        let phase = i.checked_sub(2).map(|p| p % 40);
        let round = i.saturating_sub(2) / 40;
        let time = 1.0
            + i as f64 * 0.01625
            + (round + usize::from(phase.is_some_and(|p| p >= 38))) as f64 * 0.28;
        let events = phase.filter(|&p| p <= 1).map(|p| {
            let card = pxui::testing::find(&ui, Role::Button, "Album 0").unwrap();
            let (x, y) = (
                f64::from(card.x + card.w / 2.0),
                f64::from(card.y + card.h / 2.0),
            );
            [
                pxui::Event::pointer(pxui::Event::POINTER_MOVED, 0, x, y),
                pxui::Event::pointer(
                    if p == 0 {
                        pxui::Event::POINTER_PRESSED
                    } else {
                        pxui::Event::POINTER_RELEASED
                    },
                    0,
                    x,
                    y,
                ),
            ]
        });
        if phase == Some(10) {
            assert!(matches!(state.route, Route::Album(_)) && state.pages.travelling());
            state.apply(Intent::Back);
        }
        let frame = FrameIn::new(1440.0, 872.0).time(time);
        let frame = events.as_ref().map_or(frame, |events| frame.events(events));
        let mut intent = None;
        mem_sys::local_reset();
        crate::testing::frame(&mut ui, &frame, &mut |ui| {
            shell(ui, &player, i as f64, &catalog, &state, &mut intent)
        })
        .unwrap();
        if round >= 2 && phase == Some(10) {
            assert_eq!(
                mem_sys::local_alloc_count(),
                0,
                "first reverse frame, round {round}"
            );
            assert_eq!(state.route, Route::Albums);
        }
        if phase == Some(1) {
            assert!(matches!(intent, Some(Intent::Navigate(Route::Album(_)))));
        }
        if let Some(intent) = intent {
            state.apply(intent);
        }
    }
}
