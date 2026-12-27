use super::*;
use pxui::{Appearance, Event, FrameIn, Platform};

#[test]
fn desktop_title_sort_passes_view_verification() {
    let catalog = crate::tests::prepared(
        ["Second track", "First track"]
            .into_iter()
            .enumerate()
            .map(|(i, title)| lw_core::Song {
                id: Some(i as i64 + 1),
                title: title.into(),
                ..Default::default()
            })
            .collect(),
    );
    let player = PlayerView::default();
    for (appearance, dark) in [(Appearance::Light, false), (Appearance::Dark, true)] {
        let mut state = ShellState::default();
        let mut ui = crate::test_ui(Platform::Other, None, &[crate::FONT, crate::MONO]);
        let mut theme =
            pxui::ThemeHandle::parse(if dark { crate::DARK } else { crate::LIGHT }).unwrap();
        crate::apply_palette(&mut theme, dark);
        ui.set_theme(&theme).unwrap();
        ui.set_a11y(true);
        ui.verify_views(true);
        let frame = FrameIn::new(1440.0, 900.0).appearance(appearance);
        let draw = |ui: &mut Ui, state: &ShellState, catalog: &Catalog, time, events: &[Event]| {
            let mut intent = None;
            crate::testing::frame(ui, &frame.time(time).events(events), &mut |ui| {
                shell(ui, &player, 0.0, catalog, state, &mut intent)
            })
            .unwrap();
            intent
        };
        draw(&mut ui, &state, &catalog, 1.0, &[]);
        draw(&mut ui, &state, &catalog, 1.8, &[]);
        let header = pxui::testing::find(&ui, Role::ColumnHeader, "Sort by Title").unwrap();
        let (x, y) = (
            f64::from(header.x + header.w / 2.0),
            f64::from(header.y + header.h / 2.0),
        );
        for (time, kind) in [(2.0, Event::POINTER_MOVED), (2.039, Event::POINTER_PRESSED)] {
            assert_eq!(
                draw(
                    &mut ui,
                    &state,
                    &catalog,
                    time,
                    &[Event::pointer(kind, 0, x, y)]
                ),
                None
            );
        }
        let intent = draw(
            &mut ui,
            &state,
            &catalog,
            2.04,
            &[Event::pointer(Event::POINTER_RELEASED, 0, x, y)],
        );
        assert_eq!(intent, Some(Intent::SortBy(Some((Sort::Title, true)))));
        state.apply(intent.unwrap());
        draw(&mut ui, &state, &catalog, 2.05, &[]);
        let mut sorted = catalog.clone();
        sorted.project(state.request(&catalog).unwrap(), vec![1, 0]);
        sorted.prepare_remap(&catalog);
        state.refresh(&catalog, &sorted);
        draw(&mut ui, &state, &sorted, 2.7, &[]);
        assert!(pxui::testing::find(&ui, Role::ColumnHeader, "Sort by Title, ascending").is_some());
        assert_eq!(state.collection(&sorted).unwrap().ids.as_ref(), &[2, 1]);
    }
}
