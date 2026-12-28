use super::*;

#[test]
fn phone_library_and_find_slide_without_warm_allocations() {
    mem_sys::set_peer(pxui::library_counter);
    let catalog = crate::tests::prepared(
        (0..200)
            .map(|id| lw_core::Song {
                id: Some(id),
                title: format!("Track {id:05}"),
                artist: "Example artist".into(),
                album: format!("Album {:02}", id % 20),
                cover_art_path: Some(format!("CoverArt/{:02}.png", id % 20)),
                duration: Some(240.0),
                ..Default::default()
            })
            .collect(),
    );
    // Each cover has a distinct texture run in the display list. This test never submits it to a GPU.
    let textures = [0_u8; 20];
    let mut images = crate::artwork::Images::default();
    for (row, texture) in textures.iter().enumerate() {
        let image = pxui::Image {
            mtl_texture: std::ptr::from_ref(texture).cast_mut().cast(),
            width: 512,
            height: 512,
            format: pxui::Image::FORMAT_RGBA8,
            ..Default::default()
        };
        images.store(
            crate::artwork::Want::new(catalog.row(row).cover_art_id, 512).unwrap(),
            Some(image),
        );
    }
    let mut state = ShellState::default();
    state.apply(Intent::Navigate(Route::Albums));
    let player = PlayerView {
        current_id: Some(0),
        title: "Track 00000",
        artist: "Example artist",
        album: "Album 00",
        initialized: true,
        duration: 240.0,
        artwork: Some(&images),
        ..Default::default()
    };
    let mut ui = crate::test_ui(pxui::Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    ui.verify_views(false);
    // Match the warm-up and tab-switch cadence of motion-phone-page.
    for tick in 0_usize..182 {
        mem_sys::local_reset();
        let phase = tick.saturating_sub(2) % 40;
        if tick >= 2 && matches!(phase, 0 | 20) {
            state.apply(Intent::Navigate(if phase == 0 {
                Route::Find
            } else {
                Route::Albums
            }));
        }
        let settles =
            2 * (tick.saturating_sub(2) / 40) + usize::from(phase >= 18) + usize::from(phase >= 38);
        let now = 1.0 + tick as f64 * 0.01625 + settles as f64 * 0.28;
        tests::frame(
            &mut ui,
            &catalog,
            &state,
            &player,
            tick as f64 * 0.01625,
            390.0,
            now,
        );
        if tick >= 82 {
            assert_eq!(
                mem_sys::local_alloc_count(),
                0,
                "{:?} phase {phase}, frame {tick}",
                state.route
            );
        }
        if state.route == Route::Find {
            assert!(
                !ui.a11y_nodes()
                    .iter()
                    .any(|node| ui.a11y_name_of(node) == "Album 00")
            );
        }
    }
}
