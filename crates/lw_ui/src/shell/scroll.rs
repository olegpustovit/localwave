use std::cell::Cell;

use pxui::{Handle, Key, Ui};

use super::{Catalog, Route, ShellState, Sort};

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Position([f32; 2]);

#[derive(Clone, Copy, Default)]
struct Pane {
    list: Option<Handle>,
    offset: f32,
}

/// Back entries keep positions in points independently of the lifetime of pxui's list nodes.
#[derive(Default)]
pub(super) struct PageScroll([Cell<Pane>; 2]);

impl PageScroll {
    pub(super) fn position(&self) -> Position {
        Position(self.0.each_ref().map(|pane| pane.get().offset))
    }

    pub(super) fn restore(&mut self, position: Position) {
        self.0 = position
            .0
            .map(|offset| Cell::new(Pane { list: None, offset }));
    }

    pub(super) fn waiting_for_projection(
        &self,
        ui: &Ui,
        catalog: &Catalog,
        state: &ShellState,
    ) -> bool {
        let pane = self.0[usize::from(ui.view_size().width < super::compact::BREAKPOINT)].get();
        if pane.list.is_some() || pane.offset == 0.0 {
            return false;
        }
        let scope = catalog.scope(state.route);
        let applied = catalog
            .view
            .as_ref()
            .filter(|view| Some(view.request.scope) == scope);
        applied.map_or(
            state.route == Route::Find || state.sort != Sort::Original,
            |view| {
                view.request.sort != state.sort
                    || view.request.ascending != state.ascending
                    || (state.route == Route::Find && view.request.query != state.query)
            },
        )
    }

    pub(super) fn mount(&self, ui: &mut Ui, list: Handle) {
        let pane = &self.0[usize::from(ui.view_size().width < super::compact::BREAKPOINT)];
        let previous = pane.get();
        if previous.list.is_some_and(|old| {
            old.ui == list.ui
                && old.box_key == list.box_key
                && old.box_slot == list.box_slot
                && old.generation == list.generation
        }) {
            return;
        }
        let offset = if previous.list.is_none_or(|old| old.box_key == list.box_key) {
            previous.offset
        } else {
            0.0
        };
        if ui.scroll(&list).settled != offset {
            ui.set_scroll_offset(&list, offset);
        }
        pane.set(Pane {
            list: Some(list),
            offset,
        });
    }

    pub(super) fn capture(&self, ui: &Ui) {
        let pane = &self.0[usize::from(ui.view_size().width < super::compact::BREAKPOINT)];
        let mut previous = pane.get();
        if let Some(old) = previous.list
            && let Some(list) = ui.box_of_key(Key::Resolved(old.box_key))
            && old.ui == list.ui
            && old.box_slot == list.box_slot
            && old.generation == list.generation
        {
            previous.offset = ui.scroll(&list).settled;
            pane.set(previous);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Catalog, ShellState, shell};
    use crate::{Intent, PlayerView, catalog::Route};
    use pxui::{FrameIn, Key, Platform, Ui};

    #[test]
    fn back_restores_virtual_scroll_on_first_frame() {
        mem_sys::set_peer(pxui::library_counter);
        let catalog = crate::tests::prepared(
            (0..160)
                .map(|id| lw_core::Song {
                    id: Some(id),
                    title: format!("Track {id:03}"),
                    artist: format!("Artist {id:03}"),
                    album: format!("Album {id:03}"),
                    ..Default::default()
                })
                .collect(),
        );
        for (width, compact) in [(390.0, true), (1440.0, false)] {
            let mut ui = crate::test_ui(Platform::Apple, Some(18), &[crate::FONT, crate::MONO]);
            ui.set_a11y(true);
            ui.verify_views(false);
            let player = PlayerView::default();
            let mut time = 0.0;
            let mut draw = |ui: &mut Ui, state: &ShellState, catalog: &Catalog| {
                time += 1.0 / 60.0;
                let frame = FrameIn::new(width, 844.0).reduced_motion(true).time(time);
                crate::testing::frame(ui, &frame, &mut |ui| {
                    shell(ui, &player, 0.0, catalog, state, &mut None)
                })
                .unwrap();
                state.capture_scroll(ui);
            };
            for (origin, detail, prefix, role) in [
                (Route::Albums, Route::Album(0), "Album ", pxui::Role::Button),
                (
                    Route::Artists,
                    Route::Artist(0),
                    "Artist ",
                    pxui::Role::Button,
                ),
                (
                    Route::Songs,
                    Route::Album(0),
                    "Track ",
                    pxui::Role::ListItem,
                ),
                (
                    Route::Find,
                    Route::Artist(0),
                    "Track ",
                    pxui::Role::ListItem,
                ),
            ] {
                let mut state = ShellState::default();
                assert!(state.apply(Intent::Navigate(origin)));
                let mut projected = catalog.clone();
                let waits_for_projection = matches!(origin, Route::Songs | Route::Find);
                if origin == Route::Find {
                    state.apply(Intent::SearchResults(
                        crate::browse::Query::new("Track").unwrap(),
                    ));
                    state.apply(Intent::FindShowAll);
                }
                if waits_for_projection {
                    state.apply(Intent::SortBy(Some((crate::browse::Sort::Title, false))));
                    projected.project(state.request(&catalog).unwrap(), (0..160).rev().collect());
                    projected.prepare_remap(&catalog);
                }
                draw(&mut ui, &state, &projected);
                let pane = &state.page_scroll.0[usize::from(compact)];
                let list = pane.get().list.unwrap();
                let list_rect = ui.rect(&list);
                let id = ui
                    .a11y_nodes()
                    .iter()
                    .find(|node| node.is_role(pxui::Role::List) && node.rect == list_rect)
                    .unwrap()
                    .id;
                ui.inject_a11y(&[pxui::A11yAction {
                    id,
                    action_code: 8,
                    payload: 1380.0,
                    ..Default::default()
                }]);
                draw(&mut ui, &state, &projected);
                let offset = pane.get().offset;
                assert_eq!(offset, 1380.0);
                let item = ui
                    .a11y_nodes()
                    .iter()
                    .find(|node| {
                        node.is_role(role)
                            && ui.a11y_name_of(node).starts_with(prefix)
                            && node.rect.y > list_rect.y + 80.0
                            && node.rect.y + node.rect.h < list_rect.y + list_rect.h
                    })
                    .unwrap();
                let (name, expected) = (ui.a11y_name_of(item).to_owned(), item.rect);
                assert!(
                    !name.ends_with("000"),
                    "{width}-point {origin:?} did not scroll"
                );
                if origin == Route::Albums {
                    let (show, close) = if compact {
                        (Intent::TogglePlayer, Intent::TogglePlayer)
                    } else {
                        (Intent::ShowSettings, Intent::CloseSettings)
                    };
                    assert!(state.apply(show));
                    draw(&mut ui, &state, &projected);
                    assert!(ui.box_of_key(Key::Resolved(list.box_key)).is_none());
                    assert!(state.apply(close));
                    draw(&mut ui, &state, &projected);
                    assert_eq!(
                        state.page_scroll.0[usize::from(compact)].get().offset,
                        offset
                    );
                }
                assert!(state.apply(Intent::Navigate(detail)));
                for _ in 0..241 {
                    draw(&mut ui, &state, &catalog);
                }
                assert!(ui.box_of_key(Key::Resolved(list.box_key)).is_none());
                assert!(state.apply(Intent::Back));
                assert_eq!(state.route, origin);
                if waits_for_projection {
                    draw(&mut ui, &state, &catalog);
                    let pending = state.page_scroll.0[usize::from(compact)].get();
                    assert!(pending.list.is_none());
                    assert_eq!(pending.offset, offset);
                    state.refresh(&catalog, &projected);
                }
                draw(&mut ui, &state, &projected);
                let restored = ui
                    .a11y_nodes()
                    .iter()
                    .find(|node| node.is_role(role) && ui.a11y_name_of(node) == name)
                    .unwrap_or_else(|| {
                        panic!("{width}-point {origin:?} did not immediately show {name}")
                    });
                assert_eq!(restored.rect, expected, "{width}-point {origin:?}");
                for _ in 0..4 {
                    draw(&mut ui, &state, &projected);
                }
                mem_sys::local_reset();
                draw(&mut ui, &state, &projected);
                assert_eq!(mem_sys::local_alloc_count(), 0, "{width}-point {origin:?}");
            }
        }
    }
}
