use super::*;

#[test]
fn favorites_explain_automatic_updates_and_only_offer_select_with_songs() {
    let catalogs = [false, true].map(|favorite| {
        crate::tests::prepared(vec![lw_core::Song {
            id: Some(1),
            title: "A song".into(),
            is_favorite: i64::from(favorite),
            duration: Some(120.0),
            ..Default::default()
        }])
    });
    for (width, height) in [(375.0, 812.0), (1024.0, 768.0)] {
        for (favorite, catalog) in [false, true].into_iter().zip(&catalogs) {
            let mut ui =
                crate::test_ui(pxui::Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
            ui.set_a11y(true);
            let mut state = ShellState::default();
            state.apply(Intent::Navigate(Route::Collection(0)));
            let frame = pxui::FrameIn::new(width, height).reduced_motion(true);
            for _ in 0..2 {
                crate::testing::frame(&mut ui, &frame, &mut |ui| {
                    shell(ui, &PlayerView::default(), 0.0, catalog, &state, &mut None)
                })
                .unwrap();
            }
            let contains = |name| {
                ui.a11y_nodes()
                    .iter()
                    .any(|node| ui.a11y_name_of(node) == name)
            };
            let (summary, select) = match (width < 400.0, favorite) {
                (true, false) => ("0 songs · updates itself", false),
                (true, true) => ("1 song · updates itself", true),
                (false, false) => ("0 min · updates itself", false),
                (false, true) => ("2 min · updates itself", false),
            };
            assert!(contains(summary), "{width}: {summary}");
            assert_eq!(contains("Select"), select, "{width}: {summary}");
            if width < 400.0 {
                assert!(contains("List actions"));
            }
        }
    }
}
