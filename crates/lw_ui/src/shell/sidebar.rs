use super::*;
use crate::Intent;
use crate::catalog::{Catalog, Route};
use lw_core::context::PlaybackContext;

pub(super) const WIDTH: f32 = 231.0;
pub(super) const BREAKPOINT: f32 = 900.0;
const CHROME_KEY: pxui::IconButton = icon_key(32.0, 32.0).look(&ICON_DIM_LOOKS);

pub(super) fn shelf(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    height: f32,
    player: &PlayerView<'_>,
    intent: &mut Option<Intent>,
) -> Handle {
    let offline = offline::Offline::from(player);
    let selected_source = (state.route == Route::Files && !state.settings_visible)
        .then(|| {
            player
                .files
                .and_then(|files| files.directory.as_ref())
                .map(|dir| dir.location.source)
                .or_else(|| match catalog.source_rows.as_slice() {
                    [source] => Some(source.location.source),
                    _ => None,
                })
        })
        .flatten();
    let carry = if ui.carrying().is_some() {
        crate::hash((1u8, ui.frame_index()))
    } else {
        u64::from(state.carried.get()) * 2
    };
    let factor = row_fit(height, row_count(catalog) + usize::from(offline.is_some()));
    let revision = (
        state.revision,
        catalog.all.is_some(),
        carry,
        factor.to_bits(),
        height.to_bits(),
        offline,
        selected_source,
    );
    let shelf = ui.view_of("sidebar", &revision, |ui| {
        ui.row(Node::row().h(Size::Grow).look(PAPER_FILL), |ui| {
            ui.column(Node::column().w_px(WIDTH).h(Size::Grow), |ui| {
                sidebar(
                    ui,
                    catalog,
                    state,
                    height,
                    factor,
                    offline,
                    selected_source,
                    intent,
                );
            });
            rule(ui, "sidebar-divider", true);
        });
    });
    if let Some(mut motion) = state.side_motion.get()
        && let Some(start) = motion.print_start
    {
        use crate::motion::{TOW, beat, window};
        let age = (ui.now() - start) as f32;
        for (i, key) in state.side_groups.get().into_iter().enumerate() {
            if let Some(group) = ui.box_of_key(Key::Resolved(key)) {
                let index = [0, 1, 2, 3, 3, 4][i];
                let p = if ui.tokens().reduced_motion {
                    1.0
                } else {
                    TOW.progress(age, beat(index))
                };
                ui.set_view(
                    &group,
                    &pxui::ViewTransform::DEFAULT
                        .offset(-24.0 * (index + 1) as f32 * (1.0 - p), 0.0)
                        .opacity(window(p, 0.1, 0.7)),
                );
            }
        }
        if age >= TOW.seconds + beat(4) || ui.tokens().reduced_motion {
            motion.print_start = None;
            state.side_motion.set(Some(motion));
        } else {
            ui.request_frame();
        }
    }
    shelf
}

#[derive(Clone, Copy)]
pub(super) struct Motion {
    pub(super) narrow: bool,
    open: bool,
    reduced: bool,
    start: f64,
    print_start: Option<f64>,
    glide: crate::motion::Glide,
}

impl Motion {
    pub(super) fn toward(self, open: bool, now: f64) -> Self {
        use crate::motion::{REDUCED, TOW, Timing};
        if self.open == open {
            return self;
        }
        let age = (now - self.start) as f32;
        let timing = if self.reduced {
            Timing::new(REDUCED, 6.0)
        } else if open {
            TOW
        } else {
            TOW.quicker(0.8)
        };
        Self {
            open,
            start: now,
            print_start: if open && !self.reduced && age >= self.glide.duration() {
                Some(now)
            } else {
                self.print_start
            },
            glide: self.glide.take_over(age, timing, f32::from(open)),
            ..self
        }
    }
}

/// A kept sidebar reverses from the current pose when the key is pressed again.
pub(super) fn progress(ui: &mut Ui, state: &ShellState, narrow: bool, open: bool) -> f32 {
    use crate::motion::{Glide, TOW};
    let now = ui.now();
    let reduced = ui.tokens().reduced_motion;
    let target = f32::from(open);
    let motion = match state.side_motion.get() {
        Some(old) if old.narrow == narrow && old.reduced == reduced => old.toward(open, now),
        _ => Motion {
            narrow,
            open,
            reduced,
            start: now,
            print_start: None,
            glide: Glide::new(TOW, target, None, target),
        },
    };
    state.side_motion.set(Some(motion));
    let age = (now - motion.start) as f32;
    if age < motion.glide.duration() {
        ui.request_frame();
    }
    motion.glide.at(age).place.clamp(0.0, 1.0)
}

pub(super) fn cover_progress(ui: &Ui, state: &ShellState) -> Option<(bool, f32)> {
    let motion = state.side_motion.get()?;
    let age = (ui.now() - motion.start) as f32;
    (!motion.narrow && !motion.reduced && age < motion.glide.duration())
        .then(|| (motion.open, motion.glide.at(age).place.clamp(0.0, 1.0)))
}

pub(super) fn titlebar(
    ui: &mut Ui,
    narrow: bool,
    open: bool,
    state: &ShellState,
    intent: &mut Option<Intent>,
) {
    let apple = ui.platform() == pxui::Platform::Apple;
    let mods = Mods::CTRL.with(if apple { Mods::META } else { Mods::SHIFT });
    let name = if open { "Hide sidebar" } else { "Show sidebar" };
    let toggle = ui.icon_button(
        "sidebar-toggle",
        pxui::Icon::Draw(draw_sidebar, 0),
        name,
        &CHROME_KEY,
    );
    ui.tooltip(
        &toggle.handle,
        match (open, apple) {
            (true, true) => "Hide sidebar  ⌃⌘S",
            (false, true) => "Show sidebar  ⌃⌘S",
            (true, false) => "Hide sidebar  Ctrl+Shift+S",
            (false, false) => "Show sidebar  Ctrl+Shift+S",
        },
    );
    ui.set_role(
        &toggle.handle,
        Role::Button,
        pxui::A11yStates::ENABLED
            .with(pxui::A11yStates::EXPANDABLE)
            .with(if open {
                pxui::A11yStates::EXPANDED
            } else {
                pxui::A11yStates::NONE
            }),
    );
    if toggle.clicked
        || (state.shortcuts_available()
            && !ui.text_input_focused()
            && (ui.key_pressed(KeyCode::Char('s'), mods)
                || ui.key_pressed(KeyCode::Char('S'), mods)))
    {
        *intent = Some(if narrow {
            Intent::SidebarOverlay(!open)
        } else {
            Intent::Setting(lw_core::preferences::Change::ToggleSidebar)
        });
    }
    if !open {
        let search = ui.icon_button(
            "titlebar-search",
            icon_sized(Icon::Search, 16.0),
            "Search",
            &CHROME_KEY,
        );
        state.search_plate.anchor(search.handle);
        if search.clicked {
            *intent = Some(Intent::ShowCommands);
        }
    }
    if narrow && open && state.shortcuts_available() && ui.key_pressed(KeyCode::Escape, Mods::ANY) {
        *intent = Some(Intent::SidebarOverlay(false));
    }
}

fn draw_sidebar(paint: &mut pxui::Paint<'_>, rect: Rect, color: Rgba, _: u32) {
    crate::icons::sidebar(
        paint,
        Rect::new(
            rect.x + (rect.w - 18.0) * 0.5,
            rect.y + (rect.h - 18.0) * 0.5,
            18.0,
            18.0,
        ),
        color,
    );
}

pub(super) fn overlay_shade(
    ui: &mut Ui,
    bounds: Rect,
    progress: f32,
    active: bool,
    intent: &mut Option<Intent>,
) {
    let shade = if ui.tokens().is_dark() {
        &SCRIM_DARK_FILL
    } else {
        &SCRIM_LIGHT_FILL
    };
    let revision = (
        [bounds.x, bounds.y, bounds.w, bounds.h].map(f32::to_bits),
        active,
    );
    let slot = ui.node(
        "sidebar-scrim",
        Node::stack()
            .w_px(bounds.w)
            .h_px(bounds.h)
            .at(bounds.x, bounds.y)
            .z(1),
    );
    ui.within(&slot, &mut |ui| {
        let view = ui.view_of("sidebar-shade", &revision, |ui| {
            let paper = container(
                ui,
                "ink",
                Axis::Stack,
                Size::Px(bounds.w),
                Size::Px(bounds.h),
                shade,
            );
            ui.within(&paper, &mut |ui| {
                let style = pxui::Button::DEFAULT
                    .size(Size::Px(bounds.w), Size::Px(bounds.h))
                    .look(&BARE)
                    .name("Dismiss sidebar");
                let close = ui.button_content("dismiss-sidebar", &style, |_, _| {});
                if active && close.clicked {
                    *intent = Some(Intent::SidebarOverlay(false));
                }
            });
        });
        ui.set_view(&view, &pxui::ViewTransform::DEFAULT.opacity(progress));
    });
}

const PADDING: f32 = 14.0;
const TOP: f32 = 28.0;
const SEARCH_GAP: f32 = 12.0;
const GROUP_HEIGHT: f32 = 2.0 + 14.0 + 16.8 + 6.0;
const OFFLINE_HEIGHT: f32 = 14.0 + 16.8;
const METER_HEIGHT: f32 = 10.0 + 4.0;
const SHORTCUTS_HEIGHT: f32 = 10.0 + 16.8 + 4.0;
/// A Swift group label: 12-point medium secondary text 8 points in, 14 above and 6 below, after the menu's 2-point spacing.
const GROUP: Label = TEXT_12.weight(500).grow().color(SECONDARY);
fn group_heading(ui: &mut Ui, title: &'static str) {
    ui.column(Node::column().w(Size::Grow).h_px(GROUP_HEIGHT), |ui| {
        ui.label_at(
            "heading".into(),
            Rect::new(8.0, 16.0, INNER_WIDTH, 16.8),
            title,
            GROUP,
        )
        .unwrap();
    });
}
/// The Library group's rows: title and route.
const LIBRARY: [(&str, Route); 3] = [
    ("Albums", Route::Albums),
    ("Artists", Route::Artists),
    ("Songs", Route::Songs),
];
/// The Library group: sidebar rows (each carries the menu's 2-point spacing above it), as tall as its three rows.
const SIDE: pxui::SelectionList = pxui::SelectionList::DEFAULT
    .variant(variant::SIDE_ROW)
    .bare()
    .fit();
/// The Lists group: the sidebar rows, scrolling, "+ New list" after the last. A song carried over a playlist row lights it in the
/// selected fill (the other lists are `NO_DROP` rows).
const SIDE_LISTS: pxui::SelectionList = pxui::SelectionList::DEFAULT
    .variant(variant::SIDE_ROW)
    .bare()
    .drop_look(SELECTED_FILL);
/// A sidebar row's title (ink while its row is selected) and its count (the UI face's tabular digits, at the row's end).
const SIDE_TITLE: Label = TEXT_14.grow().color(SECONDARY);
const SIDE_COUNT: Label = TEXT_12.tabular().color(SECONDARY);
/// A source row retains its selected fill even when the pointer rests on it.
const SOURCE_SELECTED: States = States::of(SELECTED_FILL);
const SOURCE_ROW: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::ROW)
    .size(Size::Grow, Size::Grow)
    .align(Justify::Start)
    .pad(Edges::new(8.0, 0.0, 8.0, 0.0))
    .look(&SIDE_ROW_LOOKS);
/// A source that needs reconnecting, 6 points after its name.
const RECONNECT: pxui::Badge = pxui::Badge::DEFAULT.variant(variant::BADGE);
/// A "+ label" action row (Add music or server, New list): Swift's 16-point plus, 8 points to its label, 8 in.
const ADD_ROW: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::ROW)
    .size(Size::Grow, Size::Grow)
    .align(Justify::Start)
    .pad(Edges::new(8.0, 0.0, 8.0, 0.0))
    .look(&BARE)
    .icon(icon_drawing(Icon::Plus))
    .icon_size(16.0)
    .gap(8.0)
    .label(TEXT_14.color(SECONDARY));
/// The Search row: the panel fill, Swift's 16-point lens 8 points before "Search", "⌘K" at its end.
const SEARCH: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::ROW)
    .size(Size::Grow, Size::Grow)
    .align(Justify::Start)
    .pad(Edges::new(10.0, 0.0, 10.0, 0.0))
    .look(&SEARCH_ROW_LOOKS)
    .icon(icon_drawing(Icon::Search))
    .icon_size(16.0)
    .gap(8.0)
    .label(TEXT_14.grow().color(SECONDARY))
    .accessory(crate::commands::label("⌘K", "Ctrl+K"))
    .accessory_label(MONO_11.color(SECONDARY));
/// The shortcuts key: "?" in Geist Mono 11 on the panel fill in a hairline box, 5 points before "shortcuts".
const SHORTCUT_KEY: Label = MONO_11.color(SECONDARY);
/// The offline space meter.
const METER: pxui::Progress = pxui::Progress::DEFAULT.variant(variant::METER);

/// Swift's sidebar fit for `height` points and `rows` rows: rows and Search shrink together (to 62 percent at most) so every
/// group fits above the meter; 32-point rows and a 34-point Search at full size.
pub(super) fn row_fit(height: f32, rows: usize) -> f32 {
    let fixed = 252.0 + (5 + rows) as f32 * 2.0;
    ((height - fixed) / (rows as f32 * 32.0 + 34.0)).clamp(0.875, 1.0)
}

/// One sidebar row slot `h` points high under the menu's 2-point spacing.
fn slot(ui: &mut Ui, key: &'static str, h: f32, build: &mut dyn FnMut(&mut Ui)) {
    ui.id(key, |ui| {
        ui.column(
            Node::column()
                .w(Size::Grow)
                .h_px(h + 2.0)
                .padding(Edges::ZERO.t(2.0)),
            |ui| build(ui),
        );
    });
}

/// The sidebar's rows: Library's three, the sources and Add, the lists and New list (Swift's `rows`).
pub(super) fn row_count(catalog: &Catalog) -> usize {
    3 + catalog.source_rows.len() + 1 + catalog.collections.len() + 1
}

fn remember_group(ui: &mut Ui, state: &ShellState, index: usize, group: Handle) {
    if index < 4 {
        ui.set_node_layout(&group, &Node::column().w(Size::Grow).h(Size::Fit));
    }
    let mut groups = state.side_groups.get();
    groups[index] = group.box_key;
    state.side_groups.set(groups);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_overview_marks_its_only_source_current() {
        let mut catalog = crate::tests::prepared(Vec::new());
        std::sync::Arc::get_mut(&mut catalog.library)
            .unwrap()
            .source_rows
            .push(crate::catalog::SourceRow {
                root: 1,
                location: crate::files::Location {
                    source: 1,
                    ..Default::default()
                },
                name: "Music server".into(),
                count: "0".into(),
                reconnect: false,
            });
        let mut state = ShellState::default();
        state.apply(Intent::Navigate(Route::Files));
        let mut ui = crate::test_ui(pxui::Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let draw = |ui: &mut Ui, catalog: &Catalog| {
            crate::testing::frame(ui, &pxui::FrameIn::new(1440.0, 900.0), &mut |ui| {
                shelf(
                    ui,
                    catalog,
                    &state,
                    796.0,
                    &PlayerView::default(),
                    &mut None,
                );
            })
            .unwrap();
            let source = ui
                .a11y_nodes()
                .iter()
                .find(|node| node.is_role(Role::Button) && ui.a11y_name_of(node) == "Music server")
                .unwrap();
            source.states & pxui::A11yStates::SELECTED.bits() != 0
        };
        assert!(draw(&mut ui, &catalog));
        let mut other = catalog.source_rows[0].clone();
        other.root = 2;
        other.location.source = 2;
        other.name = "Other source".into();
        std::sync::Arc::get_mut(&mut catalog.library)
            .unwrap()
            .source_rows
            .push(other);
        assert!(!draw(&mut ui, &catalog));
    }

    #[test]
    fn accepted_toggle_moves_at_release_and_survives_an_older_acknowledgment() {
        let state = ShellState::default();
        let mut ui = crate::test_ui(pxui::Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        let draw = |ui: &mut Ui, time, saved_open| {
            let mut shown = None;
            crate::testing::frame(
                ui,
                &pxui::FrameIn::new(1440.0, 900.0).time(time),
                &mut |ui| {
                    let open = state
                        .sidebar_pending
                        .get()
                        .map_or(saved_open, |(_, hidden)| !hidden);
                    shown = Some(progress(ui, &state, false, open));
                },
            )
            .unwrap();
            shown.unwrap()
        };
        assert_eq!(draw(&mut ui, 0.9, true), 1.0);
        state.preview_sidebar(11, 1.0, false);
        let at_sixty = draw(&mut ui, 1.06, true);
        let want = 1.0 - crate::motion::TOW.quicker(0.8).progress(0.06, 0.0);
        assert!((at_sixty - want).abs() < 0.001);
        state.preview_sidebar(12, 1.06, false);
        state.confirm_sidebar(11);
        assert_eq!(state.sidebar_pending.get(), Some((12, false)));
        assert!((draw(&mut ui, 1.06, false) - at_sixty).abs() < 0.001);
        state.confirm_sidebar(12);
        assert_eq!(draw(&mut ui, 2.0, true), 1.0);
    }

    #[test]
    fn resting_sidebar_list_rows_recolor_and_keep_their_selection_targets() {
        let title = "A long playlist name with plenty of text";
        let mut catalog = crate::tests::prepared(vec![lw_core::Song {
            id: Some(1),
            title: "A track".into(),
            ..Default::default()
        }]);
        catalog.add_collection(
            title,
            vec![0],
            PlaybackContext::Playlist {
                id: 1,
                name: title.into(),
            },
        );
        let library = std::sync::Arc::make_mut(&mut catalog.library);
        library.offline_usage = "2.5 / 8 GB".into();
        library.offline_fraction = 0.3125;
        let state = ShellState::default();
        let player = PlayerView::default();
        let mut ui = crate::test_ui(pxui::Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        ui.verify_views(false);
        let theme = |dark| {
            let mut theme =
                pxui::ThemeHandle::parse(if dark { crate::DARK } else { crate::LIGHT }).unwrap();
            crate::apply_palette(&mut theme, dark);
            theme.animate_swap(false);
            theme
        };
        let (light, dark) = (theme(false), theme(true));
        let draw = |ui: &mut Ui, appearance, height| {
            let mut intent = None;
            crate::testing::frame(
                ui,
                &pxui::FrameIn::new(1440.0, height)
                    .appearance(appearance)
                    .scale(2.0),
                &mut |ui| {
                    shelf(ui, &catalog, &state, height - 104.0, &player, &mut intent);
                },
            )
            .unwrap();
            intent
        };
        let find = |ui: &Ui| {
            *ui.a11y_nodes()
                .iter()
                .find(|node| node.is_role(Role::ListItem) && ui.a11y_name_of(node) == title)
                .unwrap()
        };
        let snapshot = |ui: &Ui| {
            ui.layers()
                .flat_map(|layer| layer.instances.iter())
                .filter(|instance| **instance != pxui::draw::Instance::DEFAULT)
                .copied()
                .collect::<Vec<_>>()
        };
        ui.set_theme(&light).unwrap();
        draw(&mut ui, pxui::Appearance::Light, 900.0);
        assert!(ui.rebuilt_named("row") > 0);
        for _ in 0..2 {
            draw(&mut ui, pxui::Appearance::Light, 900.0);
        }
        let row = find(&ui);
        let sources = pxui::testing::find(&ui, Role::Label, "Sources").unwrap();
        let add = pxui::testing::find(&ui, Role::Button, "Add music or server").unwrap();
        assert!((add.y - sources.y - (GROUP_HEIGHT + 2.0 - 16.0)).abs() < 0.001);
        let meter = pxui::testing::find(&ui, Role::Progress, "Offline space").unwrap();
        let lists = pxui::testing::find(&ui, Role::List, "Lists").unwrap();
        let expected_y = lists.y + 34.0 * (catalog.collections.len() - 1) as f32;
        assert!((row.rect.y - expected_y).abs() < 0.001);
        for (theme, appearance) in [
            (&dark, pxui::Appearance::Dark),
            (&light, pxui::Appearance::Light),
        ] {
            ui.set_theme(theme).unwrap();
            draw(&mut ui, appearance, 900.0);
            assert_eq!(ui.rebuilt_named("row"), 0, "{appearance:?}");
            for view in [
                "library-group",
                "sources-heading",
                "lists-heading",
                "sidebar-footer",
            ] {
                assert_eq!(ui.rebuilt_named(view), 0, "{view} {appearance:?}");
            }
            assert_eq!(find(&ui).rect, row.rect);
            assert_eq!(
                pxui::testing::find(&ui, Role::Progress, "Offline space"),
                Some(meter)
            );
            assert_eq!(find(&ui).id, row.id);
            let kept = snapshot(&ui);
            ui.verify_views(true);
            draw(&mut ui, appearance, 900.0);
            assert!(kept == snapshot(&ui), "recolor must match a fresh build");
            ui.verify_views(false);
        }
        for height in [888.0, 876.0, 900.0] {
            draw(&mut ui, pxui::Appearance::Light, height);
            assert_eq!(ui.rebuilt_named("row"), 0, "{height}");
            // The virtual viewport changes height while rows that still fit keep their positions.
            let resized = pxui::testing::find(&ui, Role::List, "Lists").unwrap();
            assert!((resized.h - (lists.h + height - 900.0)).abs() < 0.001);
            assert_eq!(find(&ui).rect, row.rect);
        }
        let fitted_height = 600.0;
        assert!(row_fit(fitted_height - 104.0, row_count(&catalog)) < 1.0);
        draw(&mut ui, pxui::Appearance::Light, fitted_height);
        assert!(ui.rebuilt_named("row") > 0);
        draw(&mut ui, pxui::Appearance::Light, 900.0);
        assert_eq!(find(&ui).rect, row.rect);
        ui.inject_a11y(&[pxui::A11yAction {
            id: row.id,
            action_code: 1,
            ..Default::default()
        }]);
        assert_eq!(
            draw(&mut ui, pxui::Appearance::Light, 900.0),
            Some(Intent::Navigate(Route::Collection(
                catalog.collections.len() - 1
            )))
        );
    }

    #[test]
    fn shelf_groups_arrive_in_order_and_keep_their_resting_spacing() {
        let state = ShellState::default();
        let catalog = Catalog::default();
        let mut ui = crate::test_ui(pxui::Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let draw = |ui: &mut Ui, time, open| {
            crate::testing::frame(
                ui,
                &pxui::FrameIn::new(1440.0, 900.0).time(time),
                &mut |ui| {
                    progress(ui, &state, false, open);
                    ui.column(Node::column().w_px(500.0).h_px(796.0).pad_x(100.0), |ui| {
                        shelf(
                            ui,
                            &catalog,
                            &state,
                            796.0,
                            &PlayerView::default(),
                            &mut None,
                        );
                    });
                },
            )
            .unwrap();
        };
        let read = |ui: &Ui| {
            [
                pxui::testing::find(ui, Role::Button, "Search").unwrap(),
                pxui::testing::find(ui, Role::ListItem, "Albums").unwrap(),
            ]
        };
        draw(&mut ui, 1.0, false);
        draw(&mut ui, 1.01, false);
        let [search, albums] = read(&ui);
        assert!((albums.y - search.y - (34.0 + SEARCH_GAP + GROUP_HEIGHT + 2.0)).abs() < 0.1);
        draw(&mut ui, 2.0, true);
        draw(&mut ui, 2.12, true);
        let [new_search, new_albums] = read(&ui);
        assert!(
            new_albums.x - albums.x < new_search.x - search.x,
            "Search {search:?} → {new_search:?}; Albums {albums:?} → {new_albums:?}"
        );
        draw(&mut ui, 2.7, true);
        assert_eq!(read(&ui), [search, albums]);
    }
}

/// The sidebar at Swift's fit `factor` (`row_fit`) of its 32-point rows and 34-point Search.
fn sidebar(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    height: f32,
    factor: f32,
    offline: Option<offline::Offline>,
    selected_source: Option<i64>,
    intent: &mut Option<Intent>,
) {
    let row = 32.0 * factor;
    let source_rows = catalog.source_rows.len() + usize::from(offline.is_some());
    let fixed = 2.0 * PADDING
        + TOP
        + 34.0 * factor
        + 2.0
        + SEARCH_GAP
        + 3.0 * GROUP_HEIGHT
        + (LIBRARY.len() + source_rows + 1) as f32 * (row + 2.0)
        + OFFLINE_HEIGHT
        + METER_HEIGHT
        + SHORTCUTS_HEIGHT;
    let route = if state.settings_visible {
        None
    } else {
        Some(state.route)
    };
    // a new route (or list count) selects its row in either group and none in the other; otherwise the rows hold, so every
    // build of the frame a click selects a row builds the same rows until its route follows
    let shown = Some((route, catalog.collections.len()));
    if state.side_route.replace(shown) != shown {
        let mut library = state.side_library.borrow_mut();
        library.rows.clear();
        library.rows.extend(LIBRARY.iter().map(|&(_, r)| {
            if route == Some(r) {
                pxui::ListState::SELECTED
            } else {
                0
            }
        }));
        let mut lists = state.side_lists.borrow_mut();
        lists.rows.clear();
        lists.rows.resize(catalog.collections.len(), 0);
        if let Some(Route::Collection(i)) = route
            && let Some(flags) = lists.rows.get_mut(i)
        {
            *flags = pxui::ListState::SELECTED;
        }
    }
    ui.column(
        Node::column()
            .w(Size::Grow)
            .h(Size::Grow)
            .padding(Edges::ZERO.l(10.0).t(PADDING).r(10.0).b(PADDING)),
        |ui| {
            let leading = ui.node(
                "leading",
                Node::column().w(Size::Grow).h_px(
                    TOP + 34.0 * factor
                        + 2.0
                        + SEARCH_GAP
                        + 3.0 * GROUP_HEIGHT
                        + (LIBRARY.len() + source_rows + 1) as f32 * (row + 2.0),
                ),
            );
            ui.within(&leading, &mut |ui| {
                ui.view_of(
                    "sidebar-groups",
                    &(
                        std::sync::Arc::as_ptr(&catalog.library) as usize,
                        route,
                        factor.to_bits(),
                        offline,
                        selected_source,
                    ),
                    |ui| {
                        ui.retain_view_on_resize();
                        spacer(ui, "sidebar-top", TOP);
                        let group = ui.view_of("search-group", &crate::motion::always(), |ui| {
                            slot(ui, "search-slot", 34.0 * factor, &mut |ui| {
                                let search = ui.button("search", "Search", &SEARCH);
                                state.search_plate.anchor(search.handle);
                                if search.clicked {
                                    *intent = Some(Intent::ShowCommands);
                                }
                            });
                            spacer(ui, "search-gap", SEARCH_GAP);
                        });
                        remember_group(ui, state, 0, group);
                        let library_revision = (
                            std::sync::Arc::as_ptr(&catalog.library) as usize,
                            route,
                            row.to_bits(),
                        );
                        let group = ui.view_of("library-group", &library_revision, |ui| {
                            ui.retain_palette_paint();
                            group_heading(ui, "Library");
                            let counts = [
                                &catalog.album_count,
                                &catalog.artist_count,
                                &catalog.song_count,
                            ];
                            let library = ui.selection_list(
                                "library",
                                LIBRARY.len(),
                                &|i| i as i64,
                                &mut state.side_library.borrow_mut(),
                                &SIDE.row_h(row + 2.0),
                                &mut |ui, part, cell| {
                                    if let SectionPart::Row(i) = part {
                                        ui.a11y_name(&cell.handle, LIBRARY[i].0);
                                        if cell.enabled
                                            && !cell.hovered
                                            && !cell.held
                                            && !cell.focused
                                        {
                                            cell.look(ui, &BARE);
                                            let fill = Rgba::token(if cell.selected {
                                                SELECTED
                                            } else {
                                                PAPER
                                            });
                                            ui.canvas(&cell.handle, move |paint, rect| {
                                                paint.fill(rect, Fill::new(fill));
                                            });
                                        }
                                        list_copy(
                                            ui,
                                            LIBRARY[i].0,
                                            counts[i],
                                            row,
                                            0.0,
                                            cell.selected,
                                        );
                                    }
                                },
                            );
                            ui.a11y_name(&library.handle, "Library");
                            if let Some(i) = library.selected.or(library.activated) {
                                *intent = Some(Intent::Navigate(LIBRARY[i].1));
                            }
                        });
                        remember_group(ui, state, 1, group);
                        let group = ui.view_of("sources-group", &crate::motion::always(), |ui| {
                            let heading = ui.view_of("sources-heading", &(), |ui| {
                                ui.retain_palette_paint();
                                group_heading(ui, "Sources");
                            });
                            ui.set_node_layout(
                                &heading,
                                &Node::column().w(Size::Grow).h_px(GROUP_HEIGHT),
                            );
                            for source in &catalog.source_rows {
                                ui.id(Key::Id(source.location.source), |ui| {
                                    slot(ui, "source", row, &mut |ui| {
                                        let selected =
                                            selected_source == Some(source.location.source);
                                        let button = ui.button_content(
                                            "row",
                                            &SOURCE_ROW.name(&source.name).selected(selected).look(
                                                if selected {
                                                    &SOURCE_SELECTED
                                                } else {
                                                    &SIDE_ROW_LOOKS
                                                },
                                            ),
                                            |ui, _| {
                                                ui.label(
                                                    &source.name,
                                                    SIDE_TITLE
                                                        .color(if selected {
                                                            INK
                                                        } else {
                                                            SECONDARY
                                                        })
                                                        .w(if source.reconnect {
                                                            Size::Fit
                                                        } else {
                                                            Size::Grow
                                                        }),
                                                );
                                                if source.reconnect {
                                                    ui.node("badge-gap", Node::DEFAULT.w_px(6.0));
                                                    ui.badge(
                                                        "reconnect",
                                                        "Reconnect",
                                                        "Reconnect",
                                                        &RECONNECT,
                                                    );
                                                    ui.node(
                                                        "badge-end",
                                                        Node::DEFAULT.w(Size::Grow),
                                                    );
                                                }
                                                ui.label(&source.count, SIDE_COUNT);
                                            },
                                        );
                                        if selected {
                                            ui.set_role(
                                                &button.handle,
                                                Role::Button,
                                                pxui::A11yStates::ENABLED
                                                    .with(pxui::A11yStates::SELECTED),
                                            );
                                        }
                                        if button.secondary {
                                            *intent = Some(Intent::SourceMenu(
                                                crate::files::Target {
                                                    user: source.location.user,
                                                    source: source.location.source,
                                                    root: source.root,
                                                },
                                                ui.signal(&button.handle).pointer,
                                            ));
                                        } else if button.clicked {
                                            *intent = Some(Intent::Files(
                                                crate::files::Request::Browse(source.location),
                                            ));
                                        }
                                    })
                                });
                            }
                            if let Some(offline) = offline {
                                slot(ui, "offline-slot", row, &mut |ui| {
                                    let (title, action) = offline.action();
                                    let bar = ui.button_content(
                                        "retry-network",
                                        &SOURCE_ROW.name(title),
                                        |ui, _| {
                                            ui.label(offline.text(false), SIDE_TITLE.color(INK));
                                            ui.label(title, SIDE_COUNT);
                                        },
                                    );
                                    offline::enter(ui, &bar.handle);
                                    if bar.clicked {
                                        offline.recover(state, action, intent);
                                    }
                                });
                            }
                            slot(ui, "add-slot", row, &mut |ui| {
                                let add = ui.button("add-music", "Add music or server", &ADD_ROW);
                                if add.clicked {
                                    state.popup_pressed.set(Some(ui.rect(&add.handle)));
                                    *intent = Some(Intent::ShowAddMusic);
                                }
                            });
                        });
                        remember_group(ui, state, 2, group);
                        let group = ui.view_of("lists-heading", &(), |ui| {
                            ui.retain_palette_paint();
                            group_heading(ui, "Lists");
                        });
                        remember_group(ui, state, 3, group);
                    },
                );
            });
            let playlist = |i: usize| match &*catalog.collections[i].context {
                PlaybackContext::Playlist { id, .. } => Some(*id),
                _ => None,
            };
            let collections = &catalog.collections;
            let mut side_lists = state.side_lists.borrow_mut();
            // only playlists take a song
            for (i, flags) in side_lists.rows.iter_mut().enumerate() {
                *flags = if playlist(i).is_some() {
                    *flags & !pxui::ListState::NO_DROP
                } else {
                    *flags | pxui::ListState::NO_DROP
                };
            }
            let list_height = (height - fixed).max(0.0);
            let list_revision = (
                std::sync::Arc::as_ptr(&catalog.library) as usize,
                route,
                row.to_bits(),
                (ui.carrying().is_some() || state.carried.get()).then(crate::motion::always),
            );
            side_lists.revision = Some(crate::hash(list_revision));
            let viewport = ui.node(
                "list-viewport",
                Node::column().w(Size::Grow).h_px(list_height),
            );
            let lists_revision = (list_revision, list_height.to_bits());
            ui.within(&viewport, &mut |ui| {
                let group = ui.view_of("lists-group", &lists_revision, |ui| {
                    let lists = ui.selection_list(
                        "lists",
                        collections.len(),
                        &|i| collections[i].key as i64,
                        &mut side_lists,
                        &SIDE_LISTS.row_h(row + 2.0).trail(row + 2.0),
                        &mut |ui, part, cell| match part {
                            SectionPart::Row(i) => {
                                ui.retain_view_on_resize();
                                let collection = &collections[i];
                                // The retained row has a separate placement box for the menu gap.
                                let layout = ui.node_layout(&cell.handle).margin(Edges::ZERO);
                                ui.set_node_layout(&cell.handle, &layout);
                                ui.a11y_name(&cell.handle, &collection.title);
                                let resting = cell.enabled
                                    && !cell.hovered
                                    && !cell.held
                                    && !cell.selected
                                    && !cell.focused
                                    && ui.carrying().is_none();
                                if resting {
                                    cell.look(ui, &BARE);
                                    ui.canvas(&cell.handle, |paint, rect| {
                                        paint.fill(rect, Fill::new(Rgba::token(PAPER)));
                                    });
                                    ui.retain_palette_paint();
                                }
                                list_copy(
                                    ui,
                                    &collection.title,
                                    &collection.count,
                                    row,
                                    2.0,
                                    cell.selected,
                                );
                                if let Some(list) = playlist(i)
                                    && let Some((true, song)) =
                                        super::songs::song_drop(ui, &cell.handle)
                                {
                                    drag_song::land_at(state, Some(ui.rect(&cell.handle)));
                                    *intent = Some(Intent::AddToList { song, list });
                                }
                            }
                            SectionPart::Trailing => slot(ui, "new-slot", row, &mut |ui| {
                                let button = ui.button("new-list", "New list", &ADD_ROW);
                                if let Some((dropped, song)) = songs::song_drop(ui, &button.handle)
                                {
                                    if dropped {
                                        drag_song::land_at(state, Some(ui.rect(&button.handle)));
                                        *intent = Some(Intent::NewList(Some(song)));
                                    } else {
                                        ui.style(
                                            &button.handle,
                                            &States::of(SELECTED_FILL),
                                            State::default(),
                                        );
                                    }
                                } else if button.clicked {
                                    state.popup_pressed.set(Some(ui.rect(&button.handle)));
                                    *intent = Some(Intent::NewList(None));
                                }
                            }),
                            _ => {}
                        },
                    );
                    ui.a11y_name(&lists.handle, "Lists");
                    if let Some(i) = lists.selected.or(lists.activated) {
                        *intent = Some(Intent::Navigate(Route::Collection(i)));
                    }
                    if let (Some(i), Some(row)) = (lists.secondary, lists.row)
                        && let Some(list) = playlist(i)
                    {
                        *intent = Some(Intent::ListMenu(list, ui.signal(&row).pointer));
                    }
                });
                remember_group(ui, state, 4, group);
            });
            let footer = ui.node(
                "footer",
                Node::column()
                    .w(Size::Grow)
                    .h_px(OFFLINE_HEIGHT + METER_HEIGHT + SHORTCUTS_HEIGHT),
            );
            ui.within(&footer, &mut |ui| {
                let group = ui.view_of(
                    "sidebar-footer",
                    &(
                        std::sync::Arc::as_ptr(&catalog.library) as usize,
                        catalog.offline_fraction.to_bits(),
                    ),
                    |ui| {
                        ui.retain_palette_paint();
                        ui.retain_view_on_resize();
                        ui.column(Node::column().w(Size::Grow).h_px(OFFLINE_HEIGHT), |ui| {
                            let label = MONO_12.color(SECONDARY);
                            let usage_width =
                                fitted_width(ui, &catalog.offline_usage, label).min(INNER_WIDTH);
                            let label_width = INNER_WIDTH - usage_width;
                            ui.label_at(
                                "label".into(),
                                Rect::new(8.0, 14.0, label_width, 16.8),
                                "Offline",
                                TEXT_12.color(SECONDARY),
                            )
                            .unwrap();
                            if usage_width > 0.0 {
                                ui.label_at(
                                    "usage".into(),
                                    Rect::new(8.0 + label_width, 14.0, usage_width, 16.8),
                                    &catalog.offline_usage,
                                    label,
                                )
                                .unwrap();
                            }
                        });
                        ui.progress(
                            "offline",
                            "Offline space",
                            Some(catalog.offline_fraction),
                            &METER,
                        );
                        ui.row(
                            Node::row()
                                .w(Size::Grow)
                                .h_px(SHORTCUTS_HEIGHT)
                                .padding(Edges::ZERO.t(10.0).l(8.0).r(8.0).b(4.0))
                                .justify(Justify::SpaceBetween),
                            |ui| {
                                for (key, title, command, action) in [
                                    (
                                        "shortcuts",
                                        "Keyboard shortcuts",
                                        "?",
                                        Intent::ShowShortcuts,
                                    ),
                                    (
                                        "settings",
                                        "Settings",
                                        crate::commands::label("⌘,", "Ctrl+,"),
                                        Intent::ShowSettings,
                                    ),
                                ] {
                                    let response =
                                        ui.button_content(key, &SHORTCUTS.name(title), |ui, _| {
                                            shortcut_ink(ui, command, key);
                                        });
                                    if action == Intent::ShowShortcuts {
                                        state.shortcuts_key.set(Some(response.handle));
                                    }
                                    if response.clicked {
                                        *intent = Some(action);
                                    }
                                }
                            },
                        );
                    },
                );
                remember_group(ui, state, 5, group);
            });
        },
    );
}

// The shelf has 10-point side insets, and each row adds 8.
const INNER_WIDTH: f32 = WIDTH - 2.0 * (10.0 + 8.0);

fn fitted_width(ui: &mut Ui, text: &str, style: Label) -> f32 {
    let density = ui.density();
    let natural = ui.text_service().width(text, style, None).unwrap_or(0.0);
    (natural * density).ceil() / density
}

fn list_copy(ui: &mut Ui, title: &str, count: &str, row: f32, gap: f32, selected: bool) {
    let title_style = SIDE_TITLE.color(if selected { INK } else { SECONDARY });
    let count_width = fitted_width(ui, count, SIDE_COUNT).min(INNER_WIDTH);
    let before_count = INNER_WIDTH - count_width;
    ui.column(Node::column().w(Size::Grow).h_px(row + gap), |ui| {
        for (key, text, style, x, w) in [
            ("title", title, title_style, 0.0, before_count),
            ("count", count, SIDE_COUNT, before_count, count_width),
        ] {
            if w <= 0.0 || text.is_empty() {
                continue;
            }
            let h = style.fields().height.unwrap();
            ui.label_at(
                key.into(),
                Rect::new(x, gap + (row - h) * 0.5, w, h),
                text,
                style,
            )
            .unwrap();
        }
    });
}

fn shortcut_ink(ui: &mut Ui, command: &str, label: &str) {
    let key_width = fitted_width(ui, command, SHORTCUT_KEY);
    let plate = ui.node(
        "shortcut-plate",
        Node::row().w_px(key_width + 12.0).h_px(17.4),
    );
    ui.canvas(&plate, |paint, rect| {
        paint.fill(rect, Fill::new(Rgba::token(PANEL)));
        paint.stroke(
            Rect::new(rect.x + 0.5, rect.y + 0.5, rect.w - 1.0, rect.h - 1.0),
            pxui::Stroke::new(Rgba::token(LINE)),
        );
    });
    ui.within(&plate, &mut |ui| {
        ui.label_at(
            "key".into(),
            Rect::new(6.0, 1.0, key_width, 15.4),
            command,
            SHORTCUT_KEY,
        )
        .unwrap();
    });
    let style = TEXT_12.color(SECONDARY);
    let w = fitted_width(ui, label, style);
    ui.column(Node::column().w_px(w).h_px(16.8), |ui| {
        ui.label_at("label".into(), Rect::new(0.0, 0.0, w, 16.8), label, style)
            .unwrap();
    });
}

/// The shortcuts row's key and label, 5 points apart, as tall as the label's line.
const SHORTCUTS: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::ROW)
    .size(Size::Fit, Size::Px(16.8))
    .align(Justify::Start)
    .gap(5.0)
    .look(&BARE);
