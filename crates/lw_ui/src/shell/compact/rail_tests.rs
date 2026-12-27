use super::*;

#[test]
fn phone_rails_fit_below_both_headers_and_keep_the_last_touch_target() {
    let catalog = crate::tests::prepared(
        (0..54)
            .map(|index| {
                let letter = if index < 2 {
                    '#'
                } else {
                    (b'A' + ((index - 2) / 2) as u8) as char
                };
                lw_core::Song {
                    id: Some(index + 1),
                    title: format!("{letter} song {index:02}"),
                    artist: format!("{letter} artist {index:02}"),
                    album: format!("Release {index:02}"),
                    ..Default::default()
                }
            })
            .collect(),
    );
    let player = PlayerView {
        initialized: true,
        current_id: Some(1),
        ..Default::default()
    };
    for (width, height) in [(375.0, 667.0), (375.0, 812.0), (390.0, 844.0)] {
        for (route, header, target_width) in [
            (Route::Songs, "Title", 28.0),
            (Route::Artists, "Sort artists", 36.0),
        ] {
            let mut state = ShellState::default();
            state.apply(Intent::Navigate(route));
            state.sort = crate::browse::Sort::Title;
            state.apply(Intent::ArtistEveryone(true));
            let mut ui =
                crate::test_ui(pxui::Platform::Apple, Some(18), &[crate::FONT, crate::MONO]);
            ui.set_a11y(true);
            let draw = |ui: &mut Ui, time, events: &[pxui::Event]| {
                crate::testing::frame(
                    ui,
                    &pxui::FrameIn::new(width, height)
                        .time(time)
                        .environment(pxui::Environment::new([59.0, 0.0, 34.0, 0.0]))
                        .events(events),
                    &mut |ui| shell(ui, &player, 0.0, &catalog, &state, &mut None),
                )
                .unwrap();
            };
            draw(&mut ui, 1.0, &[]);
            draw(&mut ui, 2.0, &[]);
            let rail_node = |ui: &Ui| {
                *ui.a11y_nodes()
                    .iter()
                    .find(|node| {
                        ui.a11y_name_of(node) == "Section index"
                    })
                    .unwrap_or_else(|| panic!("missing section index for {route:?} at {height} with {} artists and {} artist sections", catalog.artists.len(), catalog.artist_index.0.len()))
            };
            let rail = rail_node(&ui).rect;
            let header = ui
                .a11y_nodes()
                .iter()
                .find(|node| ui.a11y_name_of(node) == header)
                .unwrap()
                .rect;
            let deck = ui
                .a11y_nodes()
                .iter()
                .find(|node| node.is_role(Role::Tab) && ui.a11y_name_of(node) == "Library")
                .unwrap()
                .rect;
            assert!(
                rail.y >= header.y + header.h,
                "{route:?} {height}: {rail:?} overlaps {header:?}"
            );
            assert!(
                rail.y + rail.h <= deck.y - 64.0,
                "{route:?} {height}: {rail:?} overlaps the mini player"
            );
            assert_eq!(rail.w, target_width);
            assert!(rail.h > 0.0 && rail.h <= 27.0 * 17.0);
            for (phase, y, time) in [
                (0, rail.y + 2.0, 3.0),
                (1, rail.y + rail.h - 2.0, 3.1),
                (2, rail.y + rail.h - 2.0, 3.2),
            ] {
                let touch = pxui::Touch::new(
                    1,
                    1,
                    [f64::from(rail.x + rail.w / 2.0), f64::from(y)],
                    time,
                    1.0,
                    phase,
                );
                let mut event = pxui::Event::new(pxui::Event::TOUCH);
                event.text.ptr = (&touch as *const pxui::Touch).cast();
                event.text.len = std::mem::size_of::<pxui::Touch>();
                draw(&mut ui, time, &[event]);
            }
            assert_eq!(
                ui.a11y_value_of(&rail_node(&ui)),
                Some("Z"),
                "{route:?} {height}"
            );
        }
    }
}
