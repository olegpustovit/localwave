//! The album page's header, 8/24-point padded 240-point artwork bottom-aligned with the metadata block.
//! The summary is prepared with the collection. It leads with Swift's 40-point Back row
//! and has 52-point Play, Shuffle and Keep offline keys. The summary ends with the first song's format; a right click on the
//! header opens the page menu, which has "Show in folder".
use super::compact::list::{Offline, PLAY_KEY, PLAY_PRIMARY, offline_key};
use super::library_tow::Follower;
use super::*;
use lw_core::context::PlaybackContext;

const BACK: f32 = 40.0;
const KEYS: f32 = 52.0;
const ALBUM_META: f32 = 18.2 + 40.8 + 6.0 + 25.2 + 12.0 + 18.2;
const ALBUM_KEYS: f32 = 358.0;
/// Keep offline's words need more than a third of the keys.
const OFFLINE_KEY: f32 = 126.0;

const ART: f32 = 240.0;
const ALBUM_SIDE_INSET: f32 = 32.0;
const ALBUM_GAP: f32 = 32.0;
const NARROW_ART: f32 = 160.0;
const KEYS_GAP: f32 = 8.0;
const ALBUM_PLAY_MIN: f32 = 74.0;
const ALBUM_SHUFFLE_MIN: f32 = 93.0;
const ALBUM_KEYS_MIN: f32 = ALBUM_PLAY_MIN + ALBUM_SHUFFLE_MIN + OFFLINE_KEY + 16.0;

/// Fixed leading height of an album's section list.
pub(super) fn height(_width: f32) -> f32 {
    BACK + 8.0 + ART + 24.0
}
/// The desktop back key (`localwave-button` / `KEY`): 89 by 40, Swift's 16-point chevron 4 points before "Back", 26 points in, at the
/// row's foot (its 19.6-point line ends the 40-point row), secondary with no plate.
pub(super) const BACK_KEY: pxui::Button = pxui::Button::DEFAULT
    .variant(super::theme::variant::KEY)
    .size(Size::Px(89.0), Size::Px(BACK))
    .pad(Edges::ZERO.l(26.0).t(BACK - 19.6))
    .gap(4.0)
    .icon(icon_drawing(Icon::Back))
    .icon_size(16.0)
    .label(BODY_DIM)
    .look(&DIM_LOOKS);
fn back_row(ui: &mut Ui, intent: &mut Option<Intent>) {
    let row = ui.node("back-row", Node::column().w(Size::Grow).h_px(BACK));
    ui.within(&row, &mut |ui| {
        if ui.button("back", "Back", &BACK_KEY).clicked {
            *intent = Some(Intent::Back);
        }
    });
}
/// An album's artist line: `size` points in a `line_height`-point line, secondary, ellipsised.
pub(super) const fn artist_line(size: f32, line_height: f32) -> Label {
    Label::BODY
        .size(size)
        .line_height(line_height)
        .lines(1)
        .ellipsis()
        .color(SECONDARY)
        .grow()
}

#[derive(Clone, Copy)]
pub(super) struct KeepPress {
    album: u64,
    snapshot: usize,
    pub(super) until: f64,
    status: Offline,
}

pub(super) fn keep_status(
    state: &ShellState,
    catalog: &Catalog,
    album: &crate::catalog::Collection,
    downloads: &crate::Downloads,
) -> Offline {
    state
        .album_keep
        .get()
        .filter(|press| press.album == album.key)
        .map_or_else(
            || Offline::of(catalog, album, downloads),
            |press| press.status,
        )
}

pub(super) fn keep_pressed(
    ui: &mut Ui,
    state: &ShellState,
    catalog: &Catalog,
    player: &PlayerView<'_>,
) -> Option<Query> {
    if !matches!(state.route, Route::Album(_)) {
        return None;
    }
    let album = state
        .collection(catalog)
        .filter(|album| !album.rows.is_empty())?;
    let keeping = keep_status(state, catalog, album, &player.downloads) == Offline::No;
    let far = if keeping {
        album
            .rows
            .iter()
            .filter(|&&i| catalog.row(i).availability != Some(lw_core::FileAvailability::OnDevice))
            .count()
    } else {
        0
    };
    state.album_keep.set(Some(KeepPress {
        album: album.key,
        snapshot: std::sync::Arc::as_ptr(&catalog.library) as usize,
        until: ui.now() + 1.0,
        status: match (keeping, far) {
            (false, _) => Offline::No,
            (true, 0) => Offline::Kept,
            _ => Offline::Downloading(0.0),
        },
    }));
    ui.request_frame();
    match (keeping, far) {
        (false, _) => Query::new("No longer kept offline"),
        (true, 0) => Query::new("Kept offline"),
        _ if player.settings.simulate_no_network
            || player
                .files
                .is_some_and(|files| files.unreachable_server.is_some()) =>
        {
            Query::new("Downloads when you are online again")
        }
        _ => Query::new(
            artist_page::Text::of(format_args!(
                "Downloading {far} {}",
                if far == 1 { "song" } else { "songs" }
            ))
            .as_str(),
        ),
    }
}

pub(super) fn settle_keep(ui: &mut Ui, state: &ShellState, catalog: &Catalog) {
    let Some(mut press) = state.album_keep.get() else {
        return;
    };
    let left = press.until - ui.now();
    let album = state
        .collection(catalog)
        .filter(|album| album.key == press.album);
    if left <= 0.0 || album.is_none() {
        state.album_keep.set(None);
        return;
    }
    let snapshot = std::sync::Arc::as_ptr(&catalog.library) as usize;
    if press.snapshot != snapshot {
        let pinned = album
            .unwrap()
            .rows
            .iter()
            .all(|&row| catalog.row(row).pinned);
        if pinned == (press.status != Offline::No) {
            state.album_keep.set(None);
            return;
        }
        press.snapshot = snapshot;
        state.album_keep.set(Some(press));
    }
    ui.repaint_after(left);
}

pub(super) fn header(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    player: &PlayerView<'_>,
    width: f32,
    intent: &mut Option<Intent>,
) {
    let Some(group) = state.collection(catalog) else {
        return;
    };
    let Route::Album(index) = state.route else {
        return;
    };
    let revision = crate::hash((
        state.entry_revision,
        index,
        std::sync::Arc::as_ptr(&catalog.library) as usize,
        width.to_bits(),
        player.downloads,
        state.album_keep.get().map(|press| press.until.to_bits()),
        state.library_tow.floating_album_keys(ui, state.route),
        player.artwork.map_or(0, crate::artwork::Images::revision),
    ));
    let page = ui.column(Node::column().h_px(height(width)), |ui| {
        ui.view_of("page-heading", &revision, |ui| {
            let offline = keep_status(state, catalog, group, &player.downloads);
            let column = container(
                ui,
                "detail-page",
                Axis::Column,
                Size::Grow,
                Size::Grow,
                &PAPER_FILL,
            );
            ui.within(&column, &mut |ui| {
                let back = albums::landing(ui, "back-place", albums::TITLE_PLACE, |ui| {
                    back_row(ui, intent);
                });
                state.library_tow.follow(state.route, Follower::Home, &back);
                let inner = width - 2.0 * ALBUM_SIDE_INSET;
                let narrow = inner - ART - ALBUM_GAP < ALBUM_KEYS_MIN;
                ui.column(
                    Node::column()
                        .w(Size::Grow)
                        .h_px(8.0 + ART + 24.0)
                        .padding(Edges::new(ALBUM_SIDE_INSET, 8.0, ALBUM_SIDE_INSET, 24.0)),
                    |ui| {
                        let (size, height) = if narrow {
                            (NARROW_ART.min(inner * 0.4), ART - KEYS - KEYS_GAP)
                        } else {
                            (ART, ART)
                        };
                        ui.row(
                            Node::row()
                                .w(Size::Grow)
                                .h_px(height)
                                .gap(ALBUM_GAP)
                                .align(Align::End),
                            |ui| {
                                header_body(
                                    ui,
                                    catalog,
                                    state,
                                    player,
                                    (index, group),
                                    (size, (inner - size - ALBUM_GAP).max(1.0), narrow),
                                    offline,
                                    intent,
                                );
                            },
                        );
                        if narrow {
                            spacer(ui, "buttons-gap", KEYS_GAP);
                            place_keys(ui, state, group, offline, inner.min(ALBUM_KEYS), intent);
                        }
                    },
                );
            });
        });
    });
    if intent.is_none()
        && let Some(at) = ui.context_at(&page)
    {
        // the page menu opens 200 points left of its key
        *intent = Some(Intent::Artist(crate::ArtistAction::Menu(
            crate::Target::Album(index),
            (at.x + 200.0, at.y),
        )));
    }
}

#[allow(clippy::too_many_arguments)]
fn header_body(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    player: &PlayerView<'_>,
    (index, group): (usize, &crate::catalog::Collection),
    (size, room, narrow): (f32, f32, bool),
    offline: Offline,
    intent: &mut Option<Intent>,
) {
    let place = Node::stack().w_px(size).h_px(size);
    let art = albums::landing(ui, "artwork-place", place, |ui| {
        let art = container(
            ui,
            "artwork",
            Axis::Stack,
            Size::Px(size),
            Size::Px(size),
            &PANEL_FILL,
        );
        albums::cover(ui, &art, catalog, group, size, player.artwork);
        ui.a11y_name(&art, "Album artwork");
    });
    let format = format_of(catalog, group);
    let summary_text =
        format.map(|format| artist_page::Text::of(format_args!("{} · {format}", group.summary)));
    let words = summary_text
        .as_ref()
        .map_or(group.summary.as_str(), |text| text.as_str());
    let summary_style = CAPTION.wrap().lines(2).w_px(room);
    let lines = ui
        .text_service()
        .measure(words, summary_style, Some(room))
        .map_or(1, |metrics| metrics.lines.clamp(1, 2));
    let (title_style, title_extra) = if narrow {
        let style = ALBUM_TITLE.wrap().lines(2).w_px(room);
        let lines = ui
            .text_service()
            .measure(&group.title, style, Some(room))
            .map_or(1, |metrics| metrics.lines.clamp(1, 2));
        (style.h_px(40.8 * lines as f32), 40.8 * (lines - 1) as f32)
    } else {
        (ALBUM_TITLE, 0.0)
    };
    let meta = ALBUM_META
        + 18.2 * (lines - 1) as f32
        + title_extra
        + if narrow { 0.0 } else { 20.0 + KEYS };
    ui.column(Node::column().w(Size::Grow).h_px(meta), |ui| {
        let release = catalog.library.discovery.releases.get(index);
        let kind = release.map_or("Album", |release| release.kind.label());
        let kind = albums::landing(ui, "kind", albums::TITLE_PLACE, |ui| {
            ui.label(kind, SUMMARY);
        });
        state
            .library_tow
            .follow(state.route, Follower::HomeDetail, &kind);
        let title = albums::landing(ui, "title-place", albums::TITLE_PLACE, |ui| {
            ui.label(&group.title, title_style);
        });
        state
            .library_tow
            .land(ui, state.route, &art, &title, (40.0, ALBUM_TITLE));
        if let PlaybackContext::Album { artist, .. } = group.context.as_ref()
            && !artist.is_empty()
        {
            spacer(ui, "artist-gap", 6.0);
            let byline = albums::landing(ui, "artist-place", albums::TITLE_PLACE, |ui| {
                albums::byline(
                    ui,
                    &catalog.album_credit_lines[index],
                    (false, true),
                    artist_line(18.0, 25.2),
                    room,
                    &state.library_tow,
                    intent,
                );
            });
            state
                .library_tow
                .follow(state.route, Follower::Note(0), &byline);
        }
        spacer(ui, "summary-gap", 12.0);
        let summary = albums::landing(ui, "summary", albums::TITLE_PLACE, |ui| {
            if lines > 1 {
                ui.label(words, summary_style.h_px(lines as f32 * 18.2));
            } else {
                ui.row(Node::row().w(Size::Grow).h_px(18.2).gap(3.4), |ui| {
                    ui.label(&group.summary, CAPTION);
                    if let Some(format) = format {
                        ui.label("·", CAPTION.role(Role::Unknown));
                        ui.label(format, MONO_DIM);
                    }
                });
            }
        });
        state
            .library_tow
            .follow(state.route, Follower::Note(1), &summary);
        if !narrow {
            spacer(ui, "buttons-gap", 20.0);
            place_keys(ui, state, group, offline, room.min(ALBUM_KEYS), intent);
        }
    });
}

fn place_keys(
    ui: &mut Ui,
    state: &ShellState,
    group: &crate::catalog::Collection,
    offline: Offline,
    width: f32,
    intent: &mut Option<Intent>,
) {
    if state.library_tow.floating_album_keys(ui, state.route) {
        let bar = ui.node("play-keys", Node::column().w_px(width).h_px(KEYS));
        state.library_tow.album_keys(bar, Some(width));
    } else {
        keys(ui, group, offline, width, intent);
    }
}

/// An album's format is its first song's.
pub(super) fn format_of<'a>(
    catalog: &'a Catalog,
    group: &crate::catalog::Collection,
) -> Option<&'a str> {
    let row = catalog.row(*group.rows.first()?);
    (!row.format.is_empty()).then_some(row.format)
}

/// Swift's playKeys: Play (ink), Shuffle and Keep offline.
pub(super) fn keys(
    ui: &mut Ui,
    group: &crate::catalog::Collection,
    offline: Offline,
    width: f32,
    intent: &mut Option<Intent>,
) {
    let room = width - OFFLINE_KEY - 16.0;
    let shuffle = (room * 0.5).max(ALBUM_SHUFFLE_MIN);
    let play = (room - shuffle).max(ALBUM_PLAY_MIN);
    ui.row(Node::row().w_px(width).h_px(KEYS).gap(8.0), |ui| {
        let enabled = !group.ids.is_empty();
        if ui
            .button(
                "play",
                "Play",
                &PLAY_PRIMARY
                    .size(Size::Px(play), Size::Px(KEYS))
                    .icon(icon_drawing(Icon::Play))
                    .icon_size(18.0)
                    .disabled(!enabled),
            )
            .clicked
        {
            *intent = Some(Intent::PlayRow(0));
        }
        if ui
            .button(
                "shuffle",
                "Shuffle",
                &PLAY_KEY
                    .size(Size::Px(shuffle), Size::Px(KEYS))
                    .icon(icon_drawing(Icon::Shuffle))
                    .icon_size(18.0)
                    .disabled(!enabled),
            )
            .clicked
        {
            *intent = Some(Intent::ShuffleCollection);
        }
        let style = PLAY_KEY.size(Size::Px(OFFLINE_KEY), Size::Px(KEYS));
        if offline_key(ui, offline, enabled, style) {
            *intent = Some(Intent::Page(crate::PageAction::KeepOffline));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use pxui::{FrameIn, Platform};

    fn song(id: i64, title: &str, album: &str, seconds: f64) -> lw_core::Song {
        lw_core::Song {
            id: Some(id),
            title: title.into(),
            artist: "Alice".into(),
            album: album.into(),
            release_year: Some(2019),
            duration: Some(seconds),
            ..Default::default()
        }
    }

    #[test]
    fn prepared_summaries_match_swift_wording() {
        let catalog = crate::tests::prepared(vec![
            song(1, "One", "A", 1800.0),
            song(2, "Two", "A", 1050.0),
            song(3, "Three", "B", 0.0),
        ]);
        let library = &catalog.library;
        assert_eq!(library.albums[0].summary, "2019 · 2 songs · 48 min");
        assert_eq!(library.albums[1].summary, "2019 · 1 song · 0 min");
        assert_eq!(library.artists[0].summary, "2 albums · 3 songs");
        assert_eq!(library.all.as_ref().unwrap().summary, "");
    }

    #[test]
    fn narrow_album_wraps_its_title_with_all_keys_clear_of_the_panel() {
        let catalog = crate::tests::prepared(
            (1..=25)
                .map(|id| lw_core::Song {
                    file_extension: Some("flac".into()),
                    ..song(id, "Work", "A collection of rare songs", 161.0)
                })
                .collect(),
        );
        let mut state = ShellState {
            panel_visible: true,
            ..Default::default()
        };
        state.apply(Intent::Navigate(Route::Album(0)));
        let player = PlayerView::default();
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let frame = FrameIn::new(1024.0, 768.0).reduced_motion(true);
        for _ in 0..3 {
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                shell(ui, &player, 0.0, &catalog, &state, &mut None)
            })
            .unwrap();
        }
        let found = |name| {
            ui.a11y_nodes()
                .iter()
                .find(|node| ui.a11y_name_of(node) == name && node.rect.y < 500.0)
                .unwrap_or_else(|| panic!("missing {name}"))
                .rect
        };
        let title = found("A collection of rare songs");
        assert!((title.h - 81.6).abs() < 0.1, "two title lines {title:?}");
        let play = found("Play");
        let shuffle = found("Shuffle");
        let offline = found("Keep offline");
        assert!(title.y + title.h < play.y);
        assert!(
            (play.y - 236.0).abs() < 0.1,
            "the key row stays at the bottom {play:?}"
        );
        assert_eq!((shuffle.y, offline.y), (play.y, play.y));
        assert!((offline.x + offline.w) <= 704.0 - ALBUM_SIDE_INSET);
    }

    #[test]
    fn keep_offline_answers_on_press_and_reconciles_with_delivery() {
        let catalog = crate::tests::prepared(vec![lw_core::Song {
            source_availability: Some(lw_core::FileAvailability::InCloud),
            ..song(11, "Cloud track", "A", 200.0)
        }]);
        let mut delivered = catalog.clone();
        delivered.prepare_pins(&mut |_| true);
        delivered
            .prepare_tables(&crate::test_table_styles())
            .unwrap();
        for width in [390.0, 1440.0] {
            let mut state = ShellState::default();
            state.apply(Intent::Navigate(Route::Album(0)));
            let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
            ui.verify_views(false);
            ui.set_a11y(true);
            let draw = |ui: &mut Ui, catalog: &Catalog, time| {
                let mut intent = None;
                crate::testing::frame(
                    ui,
                    &FrameIn::new(width, 844.0).time(time).reduced_motion(true),
                    &mut |ui| {
                        shell(
                            ui,
                            &PlayerView::default(),
                            0.0,
                            catalog,
                            &state,
                            &mut intent,
                        )
                    },
                )
                .unwrap();
                intent
            };
            let has = |ui: &Ui, title| ui.a11y_nodes().iter().any(|n| ui.a11y_name_of(n) == title);
            draw(&mut ui, &catalog, 1.0);
            let id = ui
                .a11y_nodes()
                .iter()
                .find(|n| ui.a11y_name_of(n) == "Keep offline")
                .unwrap()
                .id;
            ui.inject_a11y(&[pxui::A11yAction {
                id,
                action_code: 1,
                ..Default::default()
            }]);
            assert_eq!(
                draw(&mut ui, &catalog, 1.1),
                Some(Intent::Page(crate::PageAction::KeepOffline))
            );
            assert!(
                has(&ui, "Downloading 1 song"),
                "notice on the press frame at {width}"
            );
            draw(&mut ui, &catalog, 1.16);
            assert!(
                has(&ui, "Downloading"),
                "key feedback before delivery at {width}"
            );
            draw(&mut ui, &delivered, 1.2);
            assert!(state.album_keep.get().is_none());
            assert!(
                has(&ui, "Kept offline"),
                "the worker's value after delivery at {width}"
            );
        }
    }

    #[test]
    fn album_header_renders_actions_and_scoped_rows_without_warm_allocations() {
        mem_sys::set_peer(pxui::library_counter);
        let catalog = crate::tests::prepared(vec![
            song(1, "Opener", "A", 1800.0),
            song(2, "Closer", "A", 1080.0),
            song(3, "Other Album Song", "B", 60.0),
        ]);
        let player = PlayerView::default();
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let mut frame = FrameIn::new(1440.0, 872.0).reduced_motion(true);
        let mut state = ShellState::default();
        let run = |ui: &mut Ui, state: &ShellState, frame: &FrameIn, click: Option<&str>| {
            if let Some(name) = click {
                let id = ui
                    .a11y_nodes()
                    .iter()
                    .find(|node| ui.a11y_name_of(node) == name)
                    .unwrap_or_else(|| panic!("missing {name}"))
                    .id;
                ui.inject_a11y(&[pxui::A11yAction {
                    id,
                    action_code: 1,
                    ..Default::default()
                }]);
            }
            let mut intent = None;
            crate::testing::frame(ui, frame, &mut |ui| {
                shell(ui, &player, 0.0, &catalog, state, &mut intent)
            })
            .unwrap();
            intent
        };
        let has = |ui: &Ui, name: &str| ui.a11y_nodes().iter().any(|n| ui.a11y_name_of(n) == name);
        for (route, kind, title, summary, rows, other) in [(
            Route::Album(0),
            // up to three songs with no release tag
            "Single",
            "A",
            "2019 · 2 songs · 48 min",
            "Closer",
            "Other Album Song",
        )] {
            state.apply(Intent::Navigate(route));
            for _ in 0..3 {
                run(&mut ui, &state, &frame, None);
            }
            assert!(
                has(&ui, kind) && has(&ui, title) && has(&ui, summary),
                "{kind} header"
            );
            assert!(has(&ui, "Alice"));
            assert!(has(&ui, rows) && !has(&ui, other), "scoped rows");
            frame.wire.time += 0.1;
            assert_eq!(
                run(&mut ui, &state, &frame, Some("Play")),
                Some(Intent::PlayRow(0))
            );
            frame.wire.time += 0.1;
            assert_eq!(
                run(&mut ui, &state, &frame, Some("Shuffle")),
                Some(Intent::ShuffleCollection)
            );
            frame.wire.time += 0.1;
            assert_eq!(
                run(&mut ui, &state, &frame, Some("Back")),
                Some(Intent::Back)
            );
            frame.wire.time += 0.1;
            assert_eq!(
                run(&mut ui, &state, &frame, Some("Keep offline")),
                Some(Intent::Page(crate::PageAction::KeepOffline))
            );
            frame.wire.time += 0.1;
            assert_eq!(
                run(&mut ui, &state, &frame, Some("Alice")),
                Some(Intent::Navigate(Route::Artist(0)))
            );
            for cycle in 0..8 {
                mem_sys::local_reset();
                frame.wire.time += 0.1;
                run(&mut ui, &state, &frame, None);
                if cycle >= 3 {
                    assert_eq!(mem_sys::local_alloc_count(), 0, "warm {kind} detail frames");
                }
            }
        }
    }
}
