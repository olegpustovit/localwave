//! Hide stale-query results, retain editor focus through worker replies and reset scrolling on
//! query changes. Bounded UTF-8 query/chip edits preserve casing and reject overflow visibly
//! without truncating or losing accepted text. Actual playback starts invalidate Unplayed; overview
//! browse clears stale Find projections.
//!
//! The Play all/Keep offline toolbar uses 30-point buttons, 8-point gaps, 10-point side padding,
//! 16/18-point icons and 15-point bottom padding including its full-width rule. Ceil 13-point Host
//! label widths to physical pixels with distinct identities. Animate retained backgrounds for 140
//! ms without key-style scale. Clone prepared eligible ID Arcs into TogglePins; disable
//! stale/empty/blocked actions and leave copies/preferences on the worker.
//!
use super::*;
mod draft;
pub(super) use draft::Draft;
mod home;
mod plate;
pub(super) use home::home;
mod replies;
mod results;
mod resume;
pub(super) use plate::{SearchOpening, SearchPlate};
pub(super) use replies::{ReplyMotion, fade_reply};
pub use results::SearchPlayback;
pub(super) use results::{
    GROUPS, Hit, discovery_results, hit_key, location_mark, order, result_tabs,
};
pub(super) use resume::{Listening, ResumeHistory};

/// The three Find layers enter independently when its tab replaces another root tab.
pub(super) fn tab_enter(ui: &mut Ui, view: &Handle, state: &ShellState, layer: usize) {
    use crate::motion::{TOW, beat, window};
    use pxui::{Keyframes, theme::Curve, ui::Keyframe};
    if ui.tokens().reduced_motion
        || state.skip_compact_entry
        || state.entry_side == 0.0
        || ui.state(view, i64::MIN) == state.entry_revision as i64
    {
        return;
    }
    ui.set_state(view, state.entry_revision as i64);
    let delay = beat(layer);
    let distance = state.entry_side * [44.0, 78.0, 112.0][layer];
    let alpha = Curve::Table {
        duration: TOW.seconds,
        count: 16,
        positions: std::array::from_fn(|i| i as f32 / 15.0),
        values: std::array::from_fn(|i| {
            window(TOW.progress(TOW.seconds * i as f32 / 15.0, 0.0), 0.15, 0.7)
        }),
    };
    // Separate axis targets keep opacity from replacing the translation curve at shared stops.
    ui.animate_keys(
        view,
        &[
            Keyframe::offset_x(0.0, distance),
            Keyframe::opacity(0.0, 0.0),
            Keyframe::offset_x(delay, distance).curve(TOW.curve()),
            Keyframe::opacity(delay, 0.0).curve(alpha),
            Keyframe::offset_x(delay + TOW.seconds, 0.0).curve(TOW.curve()),
            Keyframe::opacity(delay + TOW.seconds, 1.0).curve(alpha),
        ],
        &Keyframes::DEFAULT,
    );
}

pub(super) fn search_title(
    ui: &mut Ui,
    title: &str,
    style: Label,
    line: f32,
    spans: &[pxui::TextSpan],
) -> Handle {
    if spans.is_empty() {
        return ui.label(title, style);
    }
    let node = ui.node(
        "marked-title",
        Node::row()
            .w(Size::Grow)
            .h_px(line)
            .role(Role::Label)
            .look(text_look(style)),
    );
    let _ = ui.text_line_box(&node, title, style, spans);
    node
}

/// The Keep offline tool key, checked while `kept`.
pub(super) fn keep_offline(kept: bool) -> pxui::Button<'static> {
    TOOL.icon(icon_drawing(if kept { Icon::Kept } else { Icon::Offline }))
        .icon_size(18.0)
        .selected(kept)
}

pub(super) fn toolbar(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    intent: &mut Option<Intent>,
) {
    let collection = state.collection(catalog);
    let summary = state.find_view(catalog).and_then(|view| view.find.as_ref());
    let tools = ui.node("find-tools", Node::column().w(Size::Grow).h_px(45.0));
    ui.within(&tools, &mut |ui| {
        // keyed: the tests look the buttons' parts up by key under it
        let buttons = ui.node("buttons", Node::row().w(Size::Grow).h_px(30.0).gap(8.0));
        ui.within(&buttons, &mut |ui| {
            if ui
                .button(
                    "play-all",
                    "Play all",
                    &TOOL
                        .icon(icon_drawing(Icon::Play))
                        .icon_size(16.0)
                        .disabled(!collection.is_some_and(|group| !group.ids.is_empty())),
                )
                .clicked
            {
                *intent = Some(Intent::PlayRow(0));
            }
            let kept = summary.is_some_and(|value| value.pinned);
            if ui
                .button(
                    "keep-offline",
                    if kept { "Kept offline" } else { "Keep offline" },
                    &keep_offline(kept)
                        .disabled(!summary.is_some_and(|value| !value.eligible.is_empty())),
                )
                .clicked
            {
                *intent = Some(Intent::TogglePins);
            }
        });
    });
    ui.canvas_over(&tools, move |paint, rect| {
        paint.fill(
            Rect::new(rect.x - 32.0, rect.y + rect.h - 1.0, rect.w + 64.0, 1.0),
            Fill::new(Rgba::token(LINE)).fractional(),
        )
    });
}

impl ShellState {
    pub(super) fn update_find_back_label(&mut self) {
        let text = self.find_draft.text.as_str().trim();
        let mut label = Query::new(if text.is_empty() { "Find" } else { "Search:" }).unwrap();
        if !text.is_empty() && !label.append(text) {
            label = self.find_draft.text;
        }
        self.find_back_label = label;
    }

    pub(super) fn find_back_label(&self) -> &str {
        let label = self.find_back_label.as_str();
        if label.is_empty() { "Find" } else { label }
    }

    pub fn restore_recent_searches(&mut self, recent: crate::browse::RecentSearches) {
        self.recent_searches = recent;
    }

    pub fn take_recent_searches_change(&mut self) -> Option<crate::browse::RecentSearches> {
        std::mem::take(&mut self.recent_searches_changed).then_some(self.recent_searches)
    }

    pub fn remember_search(&mut self, query: Query) {
        let text = query.as_str().trim();
        if text.chars().take(2).count() < 2 {
            return;
        }
        let query = Query::new(text).unwrap();
        let last = self.recent_searches.len() - 1;
        let existing = self
            .recent_searches
            .iter()
            .position(|old| *old == query)
            .unwrap_or(last);
        if existing == 0 {
            return;
        }
        self.recent_searches_changed = true;
        self.recent_searches[..=existing].rotate_right(1);
        self.recent_searches[0] = query;
    }
}

const PRESET_FILTERS: [(&str, &str); 5] = [
    ("offline", "On this device"),
    ("unplayed", "Not played"),
    ("is:remix", "Remixes"),
    ("is:lyrics", "With lyrics"),
    ("flac", "FLAC"),
];

fn custom_chips(
    ui: &mut Ui,
    query: Query,
    style: &pxui::Checkbox,
    changed: &mut impl FnMut(Option<Query>),
) -> bool {
    let mut own_year = false;
    for (i, (token, kind, value)) in draft::custom_filters(&query).enumerate() {
        let prefix = if kind.eq_ignore_ascii_case("by") {
            "By "
        } else if kind.eq_ignore_ascii_case("remix") {
            "Remix by "
        } else {
            ""
        };
        own_year |= kind.eq_ignore_ascii_case("year");
        let mut label = [0; crate::browse::MAX_QUERY_BYTES + 12];
        let label = if kind.eq_ignore_ascii_case("mp3") {
            "MP3"
        } else if kind.eq_ignore_ascii_case("m4a") {
            "M4A"
        } else {
            let end = prefix.len() + value.len();
            label[..prefix.len()].copy_from_slice(prefix.as_bytes());
            label[prefix.len()..end].copy_from_slice(value.as_bytes());
            std::str::from_utf8(&label[..end]).unwrap_or(value)
        };
        if ui.checkbox(Key::Id(i as i64), label, true, style).changed {
            changed(draft::remove(&query, token));
        }
    }
    own_year
}

fn filter_key(ui: &mut Ui, key: &'static str, label: &'static str) -> pxui::Response {
    let phone = compact(ui);
    let style = pxui::Button::DEFAULT
        .variant(variant::KEY)
        .size(
            if label == "Filter" {
                Size::Px(68.0)
            } else {
                Size::Fit
            },
            Size::Px(if phone { 44.0 } else { 28.0 }),
        )
        .look(&BARE)
        .name(label);
    ui.button_content(key, &style, |ui, state| {
        ui.row(
            Node::row()
                .w(Size::Fit)
                .h_px(if phone { 32.0 } else { 28.0 })
                .pad_x(if phone { 12.0 } else { 10.0 })
                .align(Align::Center)
                .gap(6.0)
                .look(if state.hovered {
                    SELECTED_FILL
                } else {
                    PANEL_FILL
                }),
            |ui| {
                ui.label(label, TEXT_13.color(SECONDARY).role(Role::Unknown));
                let arrow = ui.node("down", Node::row().w_px(12.0).h_px(12.0));
                ui.canvas(&arrow, |paint, rect| {
                    let stroke = Stroke::new(Rgba::token(SECONDARY));
                    let mid = (rect.x + 6.0, rect.y + 8.0);
                    paint.line((rect.x + 2.5, rect.y + 4.5), mid, stroke);
                    paint.line(mid, (rect.x + 9.5, rect.y + 4.5), stroke);
                });
            },
        );
    })
}

/// The preset filters stay in the same order while toggling them.
pub(super) fn search_chips(
    ui: &mut Ui,
    catalog: &Catalog,
    query: Query,
    mut changed: impl FnMut(Option<Query>),
) {
    let style = &if compact(ui) {
        CHIP.variant(variant::FIND_FILTER)
    } else {
        CHIP
    };
    let own_year = custom_chips(ui, query, style, &mut changed);
    let years = &catalog.discovery.find_home.decades;
    if let Some(year) = years.iter().find(|year| query.has_token(&year.name)) {
        if ui.checkbox("year-active", &year.name, true, style).changed {
            changed(query.toggle_token(&year.name));
        }
    } else if !own_year && !years.is_empty() {
        let year = filter_key(ui, "year", "Year");
        if year.clicked {
            ui.set_state(&year.handle, i64::from(ui.state(&year.handle, 0) == 0));
        }
        if ui.state(&year.handle, 0) != 0 {
            // shortcut: the menu holds 24 decades, grow the menu if the catalog spans more.
            let mut options = [pxui::MenuItem::new(""); 24];
            let len = years.len().min(options.len());
            for (index, (option, year)) in options.iter_mut().zip(years).enumerate() {
                *option = pxui::MenuItem::new(&year.name).id(index as i64);
            }
            let rect = ui.rect(&year.handle);
            let result = action_menu::show(
                ui,
                "years",
                action_menu::key_anchor(ui, rect, songs::MENU),
                &options[..len],
                &songs::MENU.name("Year").max_h(300.0),
            );
            if let Some(year) = result.chosen_id.and_then(|id| years.get(id as usize)) {
                changed(query.toggle_token(&year.name));
            }
            if result.dismissed || result.chosen_id.is_some() {
                ui.set_state(&year.handle, 0);
            }
        }
    }
    for (token, label) in PRESET_FILTERS {
        if ui
            .checkbox(token, label, query.has_token(token), style)
            .changed
        {
            changed(query.toggle_token(token));
        }
    }
}

pub(super) fn page_filters(
    ui: &mut Ui,
    catalog: &Catalog,
    query: Query,
    max_width: f32,
    intent: &mut Option<Intent>,
) {
    let mut changed = |query: Option<Query>| {
        *intent = Some(query.map_or(Intent::SearchTooLong, Intent::Search));
    };
    let years = &catalog.discovery.find_home.decades;
    let active_year = years.iter().find(|year| query.has_token(&year.name));
    let has_chips = active_year.is_some()
        || draft::custom_filters(&query).next().is_some()
        || PRESET_FILTERS
            .iter()
            .any(|(token, _)| query.has_token(token));
    ui.row(
        Node::row()
            .w(Size::Fit)
            .max_w(max_width.max(68.0))
            .h_px(44.0)
            .align(Align::Center)
            .gap(8.0),
        |ui| {
            if has_chips {
                let active = ui.scroll_view(
                    "active-filters",
                    Node::row()
                        .w(Size::Fit)
                        .shrink(1.0)
                        .h_px(44.0)
                        .gap(8.0)
                        .align(Align::Center),
                    |ui| {
                        custom_chips(ui, query, &CHIP, &mut changed);
                        if let Some(year) = active_year
                            && ui.checkbox("year-active", &year.name, true, &CHIP).changed
                        {
                            changed(query.toggle_token(&year.name));
                        }
                        for (token, label) in PRESET_FILTERS {
                            if query.has_token(token)
                                && ui.checkbox(token, label, true, &CHIP).changed
                            {
                                changed(query.toggle_token(token));
                            }
                        }
                    },
                );
                ui.set_node_layout(&active, &ui.node_layout(&active).padding(Edges::ZERO));
                ui.style(&active, &BARE, State::default());
            }
            let key = filter_key(ui, "filter", "Filter");
            if key.clicked {
                ui.set_state(&key.handle, i64::from(ui.state(&key.handle, 0) == 0));
            }
            if ui.state(&key.handle, 0) == 0 {
                return;
            }
            // shortcut: the menu holds 24 decades, grow the menu if the catalog spans more.
            let mut decades = [MenuItem::new(""); 24];
            let len = years.len().min(decades.len());
            for (index, (item, year)) in decades.iter_mut().zip(years).enumerate() {
                *item = MenuItem::new(&year.name).id((index + PRESET_FILTERS.len()) as i64);
            }
            let mut items = [MenuItem::new(""); PRESET_FILTERS.len() + 1];
            items[0] = MenuItem::new("Year")
                .submenu(&decades[..len])
                .disabled(len == 0);
            for (i, (token, label)) in PRESET_FILTERS.into_iter().enumerate() {
                items[i + 1] = MenuItem::new(label)
                    .id(i as i64)
                    .checked(query.has_token(token));
            }
            let result = action_menu::show(
                ui,
                "filters",
                action_menu::key_anchor(ui, ui.rect(&key.handle), songs::MENU),
                &items,
                &songs::MENU.name("Filter"),
            );
            if let Some(index) = result.chosen_id.map(|id| id as usize) {
                if let Some(&(token, _)) = PRESET_FILTERS.get(index) {
                    changed(query.toggle_token(token));
                } else if let Some(year) = years.get(index - PRESET_FILTERS.len())
                    && !query.has_token(&year.name)
                {
                    let mut next = Some(query);
                    for (token, kind, _) in draft::custom_filters(&query) {
                        if kind.eq_ignore_ascii_case("year") {
                            next = next.and_then(|query| draft::remove(&query, token));
                        }
                    }
                    for year in years.iter().filter(|year| query.has_token(&year.name)) {
                        next = next.and_then(|query| query.toggle_token(&year.name));
                    }
                    changed(next.and_then(|query| query.toggle_token(&year.name)));
                }
            }
            if result.dismissed || result.chosen_id.is_some() {
                ui.set_state(&key.handle, 0);
            }
        },
    );
}

pub(super) fn filter_strip(
    ui: &mut Ui,
    catalog: &Catalog,
    query: Query,
    mut changed: impl FnMut(Option<Query>),
) {
    let strip = ui.scroll_view(
        "search-filters",
        Node::row()
            .w(Size::Grow)
            .h_px(56.0)
            .gap(if ui.view_size().width <= 375.0 {
                16.0
            } else {
                18.0
            })
            .align(Align::Center),
        |ui| {
            search_chips(ui, catalog, query, &mut changed);
        },
    );
    let layout = ui.node_layout(&strip).padding(Edges::ZERO);
    ui.set_node_layout(&strip, &layout);
    ui.style(&strip, &BARE, State::default());
}

pub(super) fn recent_searches(
    ui: &mut Ui,
    state: &ShellState,
    palette: bool,
    intent: &mut Option<Intent>,
) {
    let mut recent = state
        .recent_searches
        .iter()
        .copied()
        .take_while(|query| !query.as_str().is_empty())
        .peekable();
    if recent.peek().is_none() {
        ui.label("No searches yet", BODY_DIM);
        return;
    }
    let word = pxui::Button::DEFAULT
        .variant(variant::KEY)
        .size(Size::Fit, Size::Px(if palette { 28.0 } else { 44.0 }))
        .label(if palette {
            TEXT_14.color(INK)
        } else {
            TEXT_15.color(INK)
        })
        .look(&DIM_LOOKS);
    for (index, query) in recent.enumerate() {
        if ui
            .button(Key::Id(index as i64), query.as_str(), &word)
            .clicked
        {
            *intent = Some(if palette {
                Intent::CommandQuery(query)
            } else {
                Intent::Search(query)
            });
        }
    }
    if ui
        .button(
            "forget",
            "Clear",
            &word.label(if palette { TEXT_14 } else { TEXT_15 }),
        )
        .clicked
    {
        *intent = Some(Intent::ForgetSearches);
    }
}

/// Shows the releases for a work in the canonical order prepared by the catalog worker.
pub(super) fn versions(
    ui: &mut Ui,
    catalog: &Catalog,
    song: i64,
    at: (f32, f32),
    intent: &mut Option<Intent>,
) {
    let Some(versions) = catalog
        .row_index(song)
        .and_then(|row| catalog.discovery.versions.get(row))
    else {
        *intent = Some(Intent::CloseVersions);
        return;
    };
    // shortcut: the menu holds 256 versions, use a virtual results page if a work grows beyond it.
    let mut items = [pxui::MenuItem::new(""); 256];
    let count = versions.len().min(items.len());
    for (item, &row) in items.iter_mut().zip(versions.iter()) {
        let song = catalog.row(row);
        *item = pxui::MenuItem::new(if song.album.is_empty() {
            song.title
        } else {
            song.album
        })
        .id(song.id);
    }
    let menu = action_menu::show(
        ui,
        "find-versions",
        at,
        &items[..count],
        &songs::MENU.name("Versions").max_h(300.0),
    );
    if let Some(song) = menu.chosen_id {
        *intent = Some(Intent::ContinueListening { song, seconds: 0.0 });
    } else if menu.dismissed {
        *intent = Some(Intent::CloseVersions);
    }
}

#[cfg(test)]
pub(in crate::shell) mod tests {
    use super::*;
    use pxui::{A11yAction, FrameIn, Platform};

    #[test]
    fn phone_find_field_and_body_use_their_own_glide() {
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT]);
        let state = ShellState {
            entry_side: 1.0,
            ..Default::default()
        };
        let mut frame = FrameIn::new(390.0, 844.0);
        let mut parts = [None; 3];
        for (time, offsets) in [
            (0.0, [44.0, 78.0, 112.0]),
            (0.06, [30.25, 62.39, 102.09]),
            (0.12, [17.22, 36.36, 61.92]),
            (0.25, [4.25, 9.31, 16.40]),
        ] {
            frame.wire.time = time;
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                for (layer, part) in parts.iter_mut().enumerate() {
                    let view = ui.view_of(Key::Id(layer as i64), &0, |ui| {
                        *part = Some(ui.node("layer", Node::row().w_px(100.0).h_px(25.0)));
                    });
                    tab_enter(ui, &view, &state, layer);
                }
            })
            .unwrap();
            for (layer, (&part, expect)) in parts.iter().zip(offsets).enumerate() {
                let x = ui.rect(&part.unwrap()).x;
                assert!(
                    (x - expect).abs() < 0.35,
                    "{time}s layer {layer}: expected {expect}, got {x}"
                );
            }
        }
    }

    fn catalogs() -> [Catalog; 4] {
        let base = crate::tests::prepared(
            (1..=3)
                .map(|id| lw_core::Song {
                    id: Some(id),
                    title: format!("Track {id}"),
                    ..Default::default()
                })
                .collect(),
        );
        let request = Request {
            commands: None,
            scope: Scope::Find,
            query: Query::new("track").unwrap(),
            sort: Sort::Original,
            ascending: true,
        };
        let mut normal = base.clone();
        normal.project(request, vec![0, 1, 2]);
        let mut kept = base.clone();
        kept.prepare_pins(&mut |_| true);
        kept.prepare_tables(&crate::test_table_styles()).unwrap();
        kept.project(request, vec![0, 1, 2]);
        let mut blocked = normal.clone();
        std::sync::Arc::make_mut(blocked.view.as_mut().unwrap())
            .find
            .as_mut()
            .unwrap()
            .eligible = std::sync::Arc::from([]);
        let mut empty = base;
        empty.project(request, Vec::new());
        [normal, kept, blocked, empty]
    }
    fn build(
        ui: &mut Ui,
        catalog: &Catalog,
        state: &ShellState,
        intent: &mut Option<Intent>,
    ) -> Handle {
        let root = ui.node("root", Node::column().w_px(400.0).h_px(45.0).pad_x(32.0));
        ui.within(&root, &mut |ui| toolbar(ui, catalog, state, intent));
        root
    }
    thread_local! {
        /// The icon and label the tool body built last for Play all and Keep offline: neither has a key to look it up by.
        static PARTS: std::cell::Cell<[Option<(Handle, Handle)>; 2]> = const { std::cell::Cell::new([None; 2]) };
    }
    /// Records the icon and label `localwave-button` built for the tool named `text`.
    pub(in crate::shell) fn tool_built(text: &str, icon: Handle, copy: Handle) {
        let Some(slot) = ["Play all", "Keep offline", "Kept offline"]
            .iter()
            .position(|k| *k == text)
        else {
            return;
        };
        PARTS.with(|parts| {
            let mut all = parts.get();
            all[slot.min(1)] = Some((icon, copy));
            parts.set(all);
        });
    }
    /// The icon and label of `action` (play-all or keep-offline) from the last frame.
    fn parts(action: &str) -> (Handle, Handle) {
        let slot = ["play-all", "keep-offline"]
            .iter()
            .position(|k| *k == action)
            .unwrap();
        PARTS
            .with(|parts| parts.get()[slot])
            .expect("the tool was built")
    }
    #[test]
    fn find_tools_match_native_point_geometry_values_and_warm_action_routing() {
        mem_sys::set_peer(pxui::library_counter);
        let catalogs = catalogs();
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let mut state = ShellState::default();
        state.apply(Intent::Navigate(Route::Find));
        state.apply(Intent::Search(Query::new("track").unwrap()));
        for round in 0..8 {
            mem_sys::local_reset();
            for scale in [1.0, 2.0] {
                for (index, catalog) in catalogs.iter().enumerate() {
                    let mut intent = None;
                    let frame = FrameIn::new(400.0, 100.0).scale(scale).reduced_motion(true);
                    crate::testing::frame(&mut ui, &frame, &mut |ui| {
                        build(ui, catalog, &state, &mut intent);
                    })
                    .unwrap();
                    assert_eq!(
                        ui.a11y_nodes().len(),
                        2,
                        "button labels and vector icons are not duplicate accessible controls"
                    );
                    let play = ui
                        .a11y_nodes()
                        .iter()
                        .find(|node| ui.a11y_name_of(node) == "Play all")
                        .unwrap();
                    let label = if index == 1 {
                        "Kept offline"
                    } else {
                        "Keep offline"
                    };
                    let offline = ui
                        .a11y_nodes()
                        .iter()
                        .find(|node| ui.a11y_name_of(node) == label)
                        .unwrap();
                    let play_width = if scale == 1.0 { 84.0 } else { 83.5 };
                    let offline_width = if index == 1 {
                        if scale == 1.0 { 112.0 } else { 111.5 }
                    } else if scale == 1.0 {
                        115.0
                    } else {
                        114.5
                    };
                    assert_eq!(
                        play.rect,
                        Rect {
                            x: 32.0,
                            y: 0.0,
                            w: play_width,
                            h: 30.0
                        }
                    );
                    assert_eq!(
                        offline.rect,
                        Rect {
                            x: 32.0 + play_width + 8.0,
                            y: 0.0,
                            w: offline_width,
                            h: 30.0
                        }
                    );
                    assert_eq!(
                        offline.states & pxui::A11yStates::SELECTED.bits() != 0,
                        index == 1,
                        "Keep offline is selected while kept (`Button::selected`)"
                    );
                    let (play_id, offline_id) = (play.id, offline.id);
                    let enabled = pxui::A11yStates::ENABLED.bits();
                    assert_eq!(play.states & enabled != 0, index != 3);
                    assert_eq!(offline.states & enabled != 0, index < 2);
                    for (action, left, size) in [
                        ("play-all", 32.0, 16.0),
                        ("keep-offline", 32.0 + play_width + 8.0, 18.0),
                    ] {
                        let (icon, copy) = parts(action);
                        let icon = ui.rect(&icon);
                        assert_eq!(
                            icon,
                            Rect {
                                x: left + 10.0,
                                y: (30.0 - size) * 0.5,
                                w: size,
                                h: size
                            }
                        );
                        let copy = ui.rect(&copy);
                        assert!(
                            (copy.x - left - 10.0 - size - 6.0).abs() < 0.001
                                && (copy.y - 5.9).abs() < 0.001
                                && (copy.h - 18.2).abs() < 0.001,
                            "{action}: the copy sits 6 points after the icon in its 18.2-point line box at 5.9, got {copy:?}"
                        );
                    }
                    assert!(
                        ui.layers()
                            .flat_map(|layer| layer.instances.iter())
                            .any(|quad| quad.rect == [0.0, 44.0, 400.0, 45.0]
                                && quad.color == [0xDA, 0xDA, 0xDA, 255]),
                        "full-width rule is inside the 15-point bottom padding"
                    );
                    for (id, expected) in [
                        (
                            play_id,
                            if index == 3 {
                                None
                            } else {
                                Some(Intent::PlayRow(0))
                            },
                        ),
                        (
                            offline_id,
                            if index < 2 {
                                Some(Intent::TogglePins)
                            } else {
                                None
                            },
                        ),
                    ] {
                        ui.inject_a11y(&[A11yAction {
                            id,
                            action_code: 1,
                            ..Default::default()
                        }]);
                        crate::testing::frame(&mut ui, &frame, &mut |ui| {
                            build(ui, catalog, &state, &mut intent);
                        })
                        .unwrap();
                        assert_eq!(intent.take(), expected);
                    }
                }
            }
            state.apply(Intent::Search(Query::new("other").unwrap()));
            let frame = FrameIn::new(400.0, 100.0).reduced_motion(true);
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                build(ui, &catalogs[0], &state, &mut None);
            })
            .unwrap();
            assert!(
                ui.a11y_nodes()
                    .iter()
                    .all(|node| node.states & pxui::A11yStates::ENABLED.bits() == 0),
                "stale query responses cannot play or pin a newer search"
            );
            state.apply(Intent::Search(Query::new("track").unwrap()));
            if round >= 3 {
                assert_eq!(
                    mem_sys::local_alloc_count(),
                    0,
                    "warm Find tools, kept/blocked/empty states, densities and accessible actions"
                );
            }
        }
    }
    #[test]
    fn search_results_page_replaces_the_field_until_find_is_navigated_again() {
        let mut state = ShellState::default();
        state.apply(Intent::Navigate(Route::Find));
        state.apply(Intent::Search(Query::new("a").unwrap()));
        assert!(
            !state.find_results,
            "typing in the Find field keeps it editable"
        );
        state.apply(Intent::SearchResults(Query::new("cloud").unwrap()));
        assert!(state.find_results && state.query.as_str() == "cloud");
        state.apply(Intent::Navigate(Route::Find));
        assert!(!state.find_results && state.query.as_str() == "cloud");
    }
    #[test]
    fn find_tools_animate_only_backgrounds_and_settle_without_scaling_or_reshaping() {
        mem_sys::set_peer(pxui::library_counter);
        let catalogs = catalogs();
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let mut state = ShellState::default();
        state.apply(Intent::Navigate(Route::Find));
        state.apply(Intent::Search(Query::new("track").unwrap()));
        let mut frame = FrameIn::new(400.0, 100.0);
        for _ in 0..3 {
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                build(ui, &catalogs[0], &state, &mut None);
            })
            .unwrap();
        }
        let masks = ui
            .layers()
            .flat_map(|layer| layer.instances.iter())
            .filter(|quad| quad.kind == pxui::draw::kind::MASK)
            .copied()
            .collect::<Vec<_>>();
        let copy = parts("play-all").1;
        let original = ui.rect(&copy);
        for round in 0..8 {
            mem_sys::local_reset();
            let base = round as f64;
            let down = [
                pxui::Event::pointer(input::wire::POINTER_MOVED, 0, 70.0, 15.0),
                pxui::Event::pointer(input::wire::POINTER_PRESSED, 0, 70.0, 15.0),
            ];
            frame.wire.time = base;
            let mut frame = frame.events(&down[..]);
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                build(ui, &catalogs[0], &state, &mut None);
            })
            .unwrap();
            frame = frame.events(&[]);
            let mut settled_revision = None;
            for time in [0.07, 0.15, 0.3] {
                frame.wire.time = base + time;
                crate::testing::frame(&mut ui, &frame, &mut |ui| {
                    build(ui, &catalogs[0], &state, &mut None);
                })
                .unwrap();
                assert_eq!(
                    ui.rect(&copy),
                    original,
                    "native Find actions keep their text at full size while held"
                );
                assert!(
                    ui.layers()
                        .flat_map(|layer| layer.instances.iter())
                        .filter(|quad| quad.kind == pxui::draw::kind::MASK)
                        .copied()
                        .eq(masks.iter().copied()),
                    "background motion preserves cached glyph instances"
                );
                if let Some(previous) = settled_revision {
                    assert_eq!(
                        ui.draw_revision(),
                        previous,
                        "the 140ms native background transition stops changing after settling"
                    );
                }
                if time >= 0.14 {
                    settled_revision = Some(ui.draw_revision());
                }
            }
            let up = pxui::Event::pointer(input::wire::POINTER_RELEASED, 0, 70.0, 15.0);
            let mut frame = frame.events(std::slice::from_ref(&up));
            frame.wire.time = base + 0.4;
            let mut intent = None;
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                build(ui, &catalogs[0], &state, &mut intent);
            })
            .unwrap();
            assert_eq!(intent, Some(Intent::PlayRow(0)));
            frame = frame.events(&[]);
            for time in [0.47, 0.55] {
                frame.wire.time = base + time;
                crate::testing::frame(&mut ui, &frame, &mut |ui| {
                    build(ui, &catalogs[0], &state, &mut None);
                })
                .unwrap();
                assert_eq!(
                    ui.repaint_at().is_some(),
                    time < 0.54,
                    "the release transition draws for 140ms, then idles while hovered"
                );
            }
            let leave = pxui::Event::pointer(input::wire::POINTER_MOVED, 0, 390.0, 90.0);
            let mut frame = frame.events(std::slice::from_ref(&leave));
            frame.wire.time = base + 0.6;
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                build(ui, &catalogs[0], &state, &mut None);
            })
            .unwrap();
            frame = frame.events(&[]);
            frame.wire.time = base + 0.8;
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                build(ui, &catalogs[0], &state, &mut None);
            })
            .unwrap();
            assert!(ui.output().repaint_at.is_infinite());
            if round >= 3 {
                assert_eq!(
                    mem_sys::local_alloc_count(),
                    0,
                    "warm Find press/hover transitions"
                );
            }
        }
    }
}
