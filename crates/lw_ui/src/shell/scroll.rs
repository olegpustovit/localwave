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
pub(super) struct PageScroll {
    panes: [Cell<Pane>; 2],
    #[cfg(any(target_os = "ios", test))]
    top: Option<(Handle, f32, f64)>,
}

impl PageScroll {
    pub(super) fn position(&self) -> Position {
        Position(self.panes.each_ref().map(|pane| pane.get().offset))
    }

    pub(super) fn restore(&mut self, position: Position) {
        self.panes = position
            .0
            .map(|offset| Cell::new(Pane { list: None, offset }));
        #[cfg(any(target_os = "ios", test))]
        self.cancel_top();
    }

    pub(super) fn waiting_for_projection(
        &self,
        ui: &Ui,
        catalog: &Catalog,
        state: &ShellState,
    ) -> bool {
        let pane = self.panes[usize::from(ui.view_size().width < super::compact::BREAKPOINT)].get();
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
        let pane = &self.panes[usize::from(ui.view_size().width < super::compact::BREAKPOINT)];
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
        let pane = &self.panes[usize::from(ui.view_size().width < super::compact::BREAKPOINT)];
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

#[cfg(any(target_os = "ios", test))]
impl PageScroll {
    pub(super) fn scrollable_page(&self, ui: &Ui) -> Option<(Handle, f32)> {
        let pane = self.panes[usize::from(ui.view_size().width < super::compact::BREAKPOINT)].get();
        let list = pane.list?;
        if ui.rect(&list).h <= 0.0 {
            return None;
        }
        let position = ui.scroll(&list).painted;
        (position > 0.0).then_some((list, position))
    }

    pub(super) fn cancel_top(&mut self) {
        self.top = None;
    }

    pub(super) fn animating_top(&self) -> bool {
        self.top.is_some()
    }

    pub(super) fn scroll_to_top(
        &mut self,
        ui: &mut Ui,
        now: f64,
        requested: bool,
        reduced_motion: bool,
    ) -> bool {
        let Some((list, painted)) = self.scrollable_page(ui) else {
            self.cancel_top();
            return false;
        };
        if requested {
            self.top = Some((list, painted, now));
        }
        let Some((owner, from, start)) = self.top else {
            return false;
        };
        if list.box_key != owner.box_key
            || list.box_slot != owner.box_slot
            || list.generation != owner.generation
        {
            self.cancel_top();
            return false;
        }
        let remaining = if reduced_motion {
            0.0
        } else {
            (1.0 - (now - start) / 0.35).clamp(0.0, 1.0)
        };
        let density = ui.density();
        let offset = (from * (remaining as f32).powi(3) * density).round() / density;
        ui.set_scroll_offset(&list, offset);
        if offset == 0.0 {
            self.cancel_top();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Catalog, ShellState, shell};
    use crate::{Intent, PlayerView, catalog::Route};
    use pxui::ui::{SectionList, SectionPart};
    use pxui::{FrameIn, Key, Platform, Ui};

    #[test]
    fn status_bar_scroll_rebuilds_the_retained_list_until_it_reaches_the_top() {
        let mut ui = crate::test_ui(Platform::Apple, Some(18), &[crate::FONT]);
        ui.set_a11y(true);
        ui.verify_views(false);
        let mut page = super::PageScroll::default();
        let draw = |ui: &mut Ui, page: &super::PageScroll, time| {
            crate::testing::frame(ui, &FrameIn::new(390.0, 844.0).time(time), &mut |ui| {
                ui.view_of("page", &0, |ui| {
                    let list = ui.section_list(
                        "tracks",
                        &SectionList::new(1_000).row_h(40.0),
                        &|row| row as i64,
                        &mut |ui, part, _| {
                            if let SectionPart::Row(row) = part {
                                ui.label(
                                    if row == 0 { "First track" } else { "Track" },
                                    pxui::Label::DEFAULT,
                                );
                            }
                        },
                    );
                    page.mount(ui, list.handle);
                });
            })
            .unwrap();
        };
        draw(&mut ui, &page, 0.0);
        let list = page.panes[1].get().list.unwrap();
        let first_track_visible = |ui: &Ui| {
            ui.a11y_nodes()
                .iter()
                .any(|node| ui.a11y_name_of(node) == "First track")
        };
        for (start, reduced_motion) in [(1.0, false), (2.0, true)] {
            ui.set_scroll_offset(&list, 3_000.0);
            draw(&mut ui, &page, start);
            assert!(!first_track_visible(&ui));
            assert!(page.scroll_to_top(&mut ui, start, true, reduced_motion));
            if !reduced_motion {
                assert!(page.animating_top());
                assert!(page.scroll_to_top(&mut ui, start + 0.1, false, false));
                draw(&mut ui, &page, start + 0.1);
                assert!((0.0..3_000.0).contains(&ui.scroll(&list).settled));
                assert!(!first_track_visible(&ui));
                assert!(page.scroll_to_top(&mut ui, start + 0.35, false, false));
            }
            draw(&mut ui, &page, start + 0.35);
            assert_eq!(ui.scroll(&list).settled, 0.0);
            assert!(first_track_visible(&ui));
            assert!(!page.animating_top());
        }
    }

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
                let pane = &state.page_scroll.panes[usize::from(compact)];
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
                    // the phone's player is a sheet over its page; the desktop's Settings replace theirs
                    assert_eq!(
                        ui.box_of_key(Key::Resolved(list.box_key)).is_some(),
                        compact
                    );
                    assert!(state.apply(close));
                    draw(&mut ui, &state, &projected);
                    assert_eq!(
                        state.page_scroll.panes[usize::from(compact)].get().offset,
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
                    let pending = state.page_scroll.panes[usize::from(compact)].get();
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
