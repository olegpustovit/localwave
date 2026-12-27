use super::*;
use pxui::{FrameIn, Platform};

fn song(index: usize) -> lw_core::Song {
    lw_core::Song {
        id: Some(index as i64),
        track_number: Some(if index == 0 { 9 } else { 12 }),
        title: if index == 0 {
            "Quiet lights".into()
        } else {
            "An exceptionally long song title".into()
        },
        artist: if index == 0 {
            "The National".into()
        } else {
            "Another artist".into()
        },
        album: if index == 0 {
            "A midnight album".into()
        } else {
            "An earlier record".into()
        },
        file_extension: Some(if index == 0 {
            "FLAC".into()
        } else {
            "mp3".into()
        }),
        duration: Some(if index == 0 { 240.0 } else { 61.0 }),
        ..Default::default()
    }
}
fn catalog(count: usize) -> Catalog {
    crate::tests::prepared((0..count).map(song).collect())
}

#[test]
fn back_to_desktop_songs_animates_the_page_without_reprinting_rows() {
    let catalog = catalog(16);
    let player = PlayerView::default();
    let mut state = ShellState::default();
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let draw = |ui: &mut Ui, state: &ShellState, t| {
        crate::testing::frame(ui, &FrameIn::new(1440.0, 900.0).time(t), &mut |ui| {
            shell(ui, &player, 0.0, &catalog, state, &mut None);
        })
        .unwrap();
    };
    let spacing = |ui: &Ui| {
        let titles: Vec<_> = ui
            .a11y_nodes()
            .iter()
            .filter(|n| {
                n.is_role(Role::Label)
                    && matches!(
                        ui.a11y_name_of(n),
                        "Quiet lights" | "An exceptionally long song title"
                    )
            })
            .map(|n| n.rect.y)
            .collect();
        assert!(titles.len() > 5);
        titles[5] - titles[0]
    };
    draw(&mut ui, &state, 0.0);
    draw(&mut ui, &state, 1.0);
    let at_rest = spacing(&ui);
    state.apply(Intent::Navigate(Route::Artist(0)));
    draw(&mut ui, &state, 1.1);
    draw(&mut ui, &state, 2.0);
    state.apply(Intent::Back);
    draw(&mut ui, &state, 2.1);
    draw(&mut ui, &state, 2.22);
    assert!((spacing(&ui) - at_rest).abs() < 0.2);
}

#[test]
fn resting_song_rows_recolor_without_building_in_both_directions() {
    use lw_core::discovery::{ArtistCredit, Credits};
    let mut second = song(1);
    second.artist = "Second artist & Third artist".into();
    let mut catalog = Catalog::with_library(crate::catalog::Library::with_discovery(
        vec![song(0), second],
        &[],
        [(
            1,
            Credits {
                display_artist: "Second artist & Third artist".into(),
                artists: ["Second artist", "Third artist"]
                    .map(|name| ArtistCredit {
                        name: name.into(),
                        ..Default::default()
                    })
                    .into(),
                ..Default::default()
            },
        )]
        .into(),
        Default::default(),
        None,
        |_| (0, None),
    ));
    catalog.prepare_tables(&crate::test_table_styles()).unwrap();
    let state = ShellState::default();
    let player = PlayerView::default();
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let artist_links = |ui: &Ui| {
        for name in ["The National", "Second artist", "Third artist"] {
            let mut matching = ui
                .a11y_nodes()
                .iter()
                .filter(|n| ui.a11y_name_of(n) == name);
            assert!(
                matching.next().is_some_and(|node| node.is_role(Role::Link)),
                "{name}"
            );
            assert!(
                matching.next().is_none(),
                "duplicate accessibility name: {name}"
            );
        }
    };
    let theme = |dark| {
        let mut theme =
            pxui::ThemeHandle::parse(if dark { crate::DARK } else { crate::LIGHT }).unwrap();
        crate::apply_palette(&mut theme, dark);
        theme.animate_swap(false);
        theme
    };
    let (light, dark) = (theme(false), theme(true));
    let mut build = |ui: &mut Ui| shell(ui, &player, 0.0, &catalog, &state, &mut None);
    let snapshot = |ui: &Ui| {
        ui.layers()
            .flat_map(|layer| layer.instances.iter())
            .filter(|instance| **instance != pxui::draw::Instance::DEFAULT)
            .copied()
            .collect::<Vec<_>>()
    };
    ui.verify_views(false);
    ui.set_theme(&light).unwrap();
    let input = |appearance| FrameIn::new(1660.0, 872.0).appearance(appearance);
    for _ in 0..3 {
        crate::testing::frame(&mut ui, &input(pxui::Appearance::Light), &mut build).unwrap();
    }
    artist_links(&ui);
    let mut before = snapshot(&ui);
    for (theme, appearance) in [
        (&dark, pxui::Appearance::Dark),
        (&light, pxui::Appearance::Light),
    ] {
        ui.set_theme(theme).unwrap();
        crate::testing::frame(&mut ui, &input(appearance), &mut build).unwrap();
        assert_eq!(ui.rebuilt_named("song-visual"), 0, "{appearance:?}");
        assert_eq!(ui.rebuilt_named("song-heading"), 0, "{appearance:?}");
        let title = ui
            .a11y_nodes()
            .iter()
            .filter(|n| matches!(ui.a11y_name_of(n), "Sort by Title" | "Title"))
            .collect::<Vec<_>>();
        assert!(title.len() == 1 && title[0].is_role(Role::ColumnHeader));
        artist_links(&ui);
        let retained = snapshot(&ui);
        assert_ne!(retained, before);
        ui.verify_views(true);
        crate::testing::frame(&mut ui, &input(appearance), &mut build).unwrap();
        assert!(
            snapshot(&ui) == retained,
            "recolor must match a fresh build"
        );
        ui.verify_views(false);
        before = retained;
    }
}

#[test]
fn song_availability_moves_on_resize_without_rebuilding_the_mark() {
    let mut first = song(0);
    first.file_state = lw_core::FileState::Failed;
    let catalog = crate::tests::prepared(vec![first, song(1)]);
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    ui.verify_views(false);
    let state = ShellState::default();
    let player = PlayerView::default();
    let frame = |ui: &mut Ui, width| {
        crate::testing::frame(
            ui,
            &FrameIn::new(width, 872.0).reduced_motion(true),
            &mut |ui| shell(ui, &player, 0.0, &catalog, &state, &mut None),
        )
        .unwrap();
    };
    let mark = |ui: &Ui| {
        ui.a11y_nodes()
            .iter()
            .find(|node| ui.a11y_name_of(node) == "File unavailable — retry")
            .expect("the failed song's state glyph")
            .rect
    };
    for _ in 0..3 {
        frame(&mut ui, 1440.0);
    }
    let before = mark(&ui);
    frame(&mut ui, 1280.0);
    let after = mark(&ui);
    assert_eq!(ui.rebuilt_named("availability-view"), 0);
    let mut fresh = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    fresh.set_a11y(true);
    for _ in 0..3 {
        frame(&mut fresh, 1280.0);
    }
    let expected = mark(&fresh);
    assert_ne!(before.x, expected.x, "the status column moves on resize");
    assert_eq!(
        after, expected,
        "the retained mark follows the status column"
    );
    assert_eq!((after.w, after.h), (10.0, 10.0));
}

#[test]
fn song_table_matches_native_columns_baselines_and_fitted_durations_at_both_densities() {
    mem_sys::set_peer(pxui::library_counter);
    let catalog = catalog(2);
    let state = ShellState::default();
    let player = PlayerView::default();
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    for round in 0..6 {
        mem_sys::local_reset();
        for scale in [1.0, 2.0] {
            for width in [399.0, 400.0, 519.0, 520.0, 679.0, 680.0, 888.0] {
                crate::testing::frame(
                    &mut ui,
                    &FrameIn::new(width + 552.0, 872.0)
                        .scale(scale)
                        .reduced_motion(true),
                    &mut |ui| shell(ui, &player, 0.0, &catalog, &state, &mut None),
                )
                .unwrap();
                let row = ui
                    .a11y_nodes()
                    .iter()
                    .find(|node| {
                        node.is_role(Role::ListItem) && ui.a11y_name_of(node) == "Quiet lights"
                    })
                    .unwrap();
                assert!(
                    (row.rect.y - 142.9).abs() < 0.001 && (row.rect.w - width).abs() < 0.001,
                    "full-width song row: {:?}",
                    row.rect
                );
                // Swift's Mac table keeps On device and Time at their text's width when short of room (the simulator
                // wrapped "4:00" at 400 and 520): no row wraps at any width
                let wrapped = false;
                for (name, y, h) in [
                    ("1", if wrapped { 2.2 } else { 10.2 }, 18.2),
                    ("Quiet lights", if wrapped { 1.2 } else { 9.2 }, 19.6),
                    (
                        "4:00",
                        if wrapped { 3.2 } else { 11.2 },
                        if wrapped { 33.6 } else { 16.8 },
                    ),
                ] {
                    let label = ui
                        .a11y_nodes()
                        .iter()
                        .find(|node| node.is_role(Role::Label) && ui.a11y_name_of(node) == name)
                        .unwrap();
                    assert!(
                        (label.rect.y - row.rect.y - y).abs() < 0.001
                            && (label.rect.h - h).abs() < 0.001,
                        "native baseline box {name}: {:?}",
                        label.rect
                    );
                }
                let time = ui
                    .a11y_nodes()
                    .iter()
                    .find(|node| node.is_role(Role::Label) && ui.a11y_name_of(node) == "4:00")
                    .unwrap();
                let native_width = 29.0;
                assert!(
                    (time.rect.w - native_width).abs() < 0.001
                        && (time.rect.x + time.rect.w - (232.0 + width - 60.0)).abs() < 0.001,
                    "native trailing Text rounds its intrinsic width: {:?}",
                    time.rect
                );
                for (name, role, visible) in [
                    ("The National", Role::Link, width >= 400.0),
                    ("A midnight album", Role::Link, width >= 520.0),
                    ("FLAC", Role::Label, width >= 680.0),
                ] {
                    assert_eq!(
                        ui.a11y_nodes()
                            .iter()
                            .any(|node| node.is_role(role) && ui.a11y_name_of(node) == name),
                        visible
                    );
                }
                if width >= 520.0 {
                    let album = ui
                        .a11y_nodes()
                        .iter()
                        .find(|node| {
                            node.is_role(Role::Link) && ui.a11y_name_of(node) == "A midnight album"
                        })
                        .unwrap();
                    assert!(album.rect.w > 40.0, "album link has room for its text");
                }
                let action = ui
                    .a11y_nodes()
                    .iter()
                    .find(|node| {
                        node.is_role(Role::Button)
                            && ui.a11y_name_of(node) == "Actions for Quiet lights"
                    })
                    .unwrap();
                assert!(
                    (action.rect.x - (232.0 + width - 44.0)).abs() < 0.001 && action.rect.w == 32.0
                );
                if width == 888.0 {
                    let title = ui
                        .a11y_nodes()
                        .iter()
                        .find(|node| {
                            node.is_role(Role::ColumnHeader)
                                && ui.a11y_name_of(node) == "Sort by Title"
                        })
                        .unwrap();
                    // the heading is its whole column (U4a.6: a table_head cell), its title 8 in and 10 down
                    assert!(
                        (title.rect.x - 281.6).abs() < 0.01 && (title.rect.y - 105.6).abs() < 0.001,
                        "{:?}",
                        title.rect
                    );
                    assert!((time.rect.x - 1031.0).abs() < 0.001);
                }
            }
        }
        if round >= 3 {
            assert_eq!(
                mem_sys::local_alloc_count(),
                0,
                "warm responsive song table and 1x/2x fitting"
            );
        }
    }
}

thread_local! { static TIME_HEADING: std::cell::Cell<Option<pxui::Handle>> = const { std::cell::Cell::new(None) }; }
/// The heading body's Time label as it last built it (its position is pxui's layout of the body's structure).
pub(super) fn time_heading_built(label: pxui::Handle) {
    TIME_HEADING.with(|h| h.set(Some(label)));
}

/// `table_head.body = localwave-heading` (U4a.6): the trailing Time heading keeps Swift's pixel-rounded width and ends 8 points before
/// its column's end, 10 points down, at every responsive width and both densities.
#[test]
fn trailing_time_heading_matches_native_rounding_and_fractional_overflow() {
    let catalog = catalog(2);
    let table = catalog.all.as_ref().unwrap().song_table.as_ref().unwrap();
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    for scale in [1.0, 2.0] {
        for width in [
            399.0, 400.0, 519.0, 520.0, 679.0, 680.0, 888.0, 364.0, 364.1, 364.26, 364.3, 364.5,
        ] {
            let columns = table.columns(&catalog, width, None, Sort::Original, Route::Songs);
            let mut state = pxui::TableState::new();
            TIME_HEADING.with(|h| h.set(None));
            crate::testing::frame(
                &mut ui,
                &FrameIn::new(width, 100.0).scale(scale).reduced_motion(true),
                &mut |ui| {
                    ui.id("component", |ui| {
                        ui.column(Node::column().w_px(width).h(Size::Grow), |ui| {
                            let height = heading_height(ui, &catalog, columns, None);
                            ui.table_head(
                                "song-columns",
                                &heading_columns(columns),
                                &mut state,
                                &pxui::TableHead::DEFAULT
                                    .h_px(height)
                                    .variant(crate::shell::theme::variant::SONG_HEADING),
                            );
                        });
                    });
                },
            )
            .unwrap();
            let text = TIME_HEADING.with(|h| h.get()).unwrap();
            let rect = ui.rect(&text);
            // the Time column keeps its text's width at every width (Swift's Mac table), so "Time" never wraps
            let native = if scale == 1.0 { 28.0 } else { 27.5 };
            let end = columns[..=Column::Time as usize].iter().sum::<f32>() - 8.0;
            assert!(
                (rect.x - (end - native)).abs() < 0.001
                    && (rect.w - native).abs() < 0.001
                    && (rect.y - 10.0).abs() < 0.001,
                "native Time heading {width}/{scale}: {rect:?} (ends at {end})"
            );
        }
    }
}

#[test]
fn desktop_song_rows_stay_kept_when_only_viewport_height_changes() {
    let catalog = crate::tests::prepared(
        (1..=64)
            .map(|id| lw_core::Song {
                id: Some(id),
                title: format!("Song {id}"),
                artist: "Artist".into(),
                album: "Album".into(),
                ..Default::default()
            })
            .collect(),
    );
    let player = PlayerView::default();
    let state = ShellState::default();
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    ui.verify_views(false);
    let mut first_rect = None;
    for (i, height) in [920.0, 920.0, 880.0, 840.0].into_iter().enumerate() {
        let frame = FrameIn::new(1440.0, height)
            .time(i as f64)
            .reduced_motion(true);
        crate::testing::frame(&mut ui, &frame, &mut |ui| {
            shell(ui, &player, 0.0, &catalog, &state, &mut None)
        })
        .unwrap();
        let row = ui
            .a11y_nodes()
            .iter()
            .find(|node| node.is_role(Role::ListItem) && ui.a11y_name_of(node) == "Song 1")
            .expect("the first song stays visible");
        assert_eq!(row.rect, *first_rect.get_or_insert(row.rect));
        if i >= 2 {
            assert_eq!(ui.rebuilt_named("song-visual"), 0);
        }
    }
}

#[test]
fn resizing_a_song_title_that_fits_preserves_its_layout() {
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    ui.verify_views(false);
    let text = "Quiet lights";
    for (i, width) in [240.0, 240.0, 160.0, 280.0].into_iter().enumerate() {
        let layouts = ui.text_layout_count();
        crate::testing::frame(&mut ui, &FrameIn::new(480.0, 120.0), &mut |ui| {
            ui.label_at(
                "title".into(),
                Rect::new(8.0, 8.0, width, body_line_height(Column::Title)),
                text,
                body_label(Column::Title, false).color(INK),
            )
            .unwrap();
        })
        .unwrap();
        let label = pxui::testing::find(&ui, Role::Label, text).unwrap();
        assert_eq!(label.w, width);
        if i >= 2 {
            assert_eq!(ui.text_layout_count(), layouts);
        }
    }
}

#[test]
fn playback_changes_rebuild_only_affected_song_rows_and_keep_copy_cached() {
    mem_sys::set_peer(pxui::library_counter);
    let catalog = crate::tests::prepared(
        (0..8)
            .map(|id| lw_core::Song {
                id: Some(id),
                title: "Track".into(),
                artist: "Artist".into(),
                album: "Album".into(),
                duration: Some(240.0),
                ..Default::default()
            })
            .collect(),
    );
    let state = ShellState::default();
    let mut player = PlayerView {
        initialized: true,
        title: "Track",
        duration: 240.0,
        ..Default::default()
    };
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    // Asserts exact rebuild counts, which a verify pass inflates.
    ui.verify_views(false);
    ui.set_a11y(true);
    let mut frame = FrameIn::new(1440.0, 872.0);
    let mut previous = Some(1);
    let mut observed = 0;
    for tick in 0..80 {
        let (id, playing) = [(0, false), (0, true), (1, true), (1, false)][tick % 4];
        player.current_id = Some(id);
        player.playing = playing;
        player.revision = tick as u64;
        frame.wire.time = tick as f64;
        mem_sys::local_reset();
        crate::testing::frame(&mut ui, &frame, &mut |ui| {
            shell(ui, &player, 0.0, &catalog, &state, &mut None)
        })
        .unwrap();
        let _ = ui.output();
        observed += ui.rebuilt_named("song-visual");
        if tick >= 40 {
            assert_eq!(mem_sys::local_alloc_count(), 0, "playback update {tick}");
            let changed_song = previous != player.current_id;
            assert_eq!(
                ui.rebuilt_named("song-visual"),
                if changed_song { 2 } else { 1 },
                "only old/new current rows, tick {tick}"
            );
            // only the playing row keeps its text in a view of its own (U4a.6): a new song builds the new row's
            assert_eq!(
                ui.rebuilt_named("song-copy"),
                if changed_song { 1 } else { 0 },
                "play/pause keeps text, tick {tick}"
            );
            let indicator = ui
                .a11y_nodes()
                .iter()
                .find(|node| {
                    node.is_role(Role::Image)
                        && ui.a11y_name_of(node) == if playing { "Playing" } else { "Paused" }
                })
                .unwrap();
            let row = ui
                .a11y_nodes()
                .iter()
                .filter(|node| node.is_role(Role::ListItem) && ui.a11y_name_of(node) == "Track")
                .nth(id as usize)
                .unwrap();
            assert!(
                indicator.rect.y >= row.rect.y
                    && indicator.rect.y + indicator.rect.h <= row.rect.y + row.rect.h
            );
            assert_eq!(
                ui.a11y_nodes()
                    .iter()
                    .filter(|node| node.is_role(Role::Image)
                        && matches!(ui.a11y_name_of(node), "Playing" | "Paused"))
                    .count(),
                1
            );
        }
        previous = player.current_id;
    }
    assert!(
        observed > 0,
        "the rebuild counter must observe actual row builds"
    );
}

#[test]
fn retained_bars_match_native_phases_and_pending_copy_pulses_without_warm_builds() {
    mem_sys::set_peer(pxui::library_counter);
    let catalog = catalog(1);
    for scale in [1.0, 2.0] {
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        // Counts rebuilt views, and a verify pass rebuilds every kept view.
        ui.verify_views(false);
        let mut frame = FrameIn::new(100.0, 100.0).scale(scale);
        let mut song = catalog.row(0);
        song.state = lw_core::FileState::CopyPending;
        let mut build = |ui: &mut Ui| {
            // keyed nodes: the test looks the bars up by key below
            let indicator = ui.node("indicator", Node::column().w_px(14.0).h_px(11.0));
            ui.within(&indicator, &mut |ui| {
                ui.view_of("indicator", &0, |ui| {
                    row::equalizer(ui, true, true, song.id)
                });
            });
            let file_state = ui.node("file-state", Node::column().w_px(10.0).h_px(10.0));
            ui.within(&file_state, &mut |ui| {
                ui.view_of("file-state", &0, |ui| {
                    row::availability(ui, song, Some(0), true)
                });
            });
        };
        crate::testing::frame(&mut ui, &frame, &mut build).unwrap();
        crate::testing::frame(&mut ui, &frame, &mut build).unwrap();
        let indicator = pxui::ui::key_of(
            pxui::ui::key_of(pxui::ui::ROOT_KEY, "indicator"),
            "indicator",
        );
        let equalizer = pxui::ui::key_of(indicator, "equalizer");
        let bars = ["bar-0", "bar-1", "bar-2"].map(|key| {
            let position = pxui::ui::key_of(equalizer, key);
            let visual = pxui::ui::key_of(position, "bar");
            ui.box_of_key(pxui::Key::Resolved(pxui::ui::key_of(visual, "fill")))
                .unwrap()
        });
        let instances: Vec<_> = ui
            .layers()
            .flat_map(|layer| layer.instances.iter().copied())
            .collect();
        for tick in 1..61 {
            frame.wire.time = tick as f64 / 60.0;
            // The 30 Hz pending-copy loop and the equalizer share the faster visible tick.
            let sample = (tick / 2) as f64 / 30.0;
            mem_sys::local_reset();
            crate::testing::frame(&mut ui, &frame, &mut build).unwrap();
            assert_eq!(ui.repaint_at(), Some((tick / 2 + 1) as f64 / 30.0));
            for (index, bar) in bars.iter().enumerate() {
                let phase = (sample / 0.9 + index as f64 / 3.0).fract() as f32;
                let progress = if phase < 0.5 {
                    phase * 2.0
                } else {
                    (1.0 - phase) * 2.0
                };
                let curve = Curve::Bezier {
                    duration: 1.0,
                    points: [0.42, 0.0, 0.58, 1.0],
                };
                let rect = ui.rect(bar);
                assert!((rect.h - 11.0 * (0.4 + 0.6 * curve.at(progress))).abs() < 0.001);
                assert!(
                    (rect.x - index as f32 * 4.0).abs() < 0.001 && (rect.w - 2.0).abs() < 0.001
                );
                assert!((rect.y + rect.h - 11.0).abs() < 0.001);
            }
            assert_eq!(ui.output().rebuilt_views, 0);
            assert!(
                ui.layers()
                    .flat_map(|layer| layer.instances.iter().copied())
                    .eq(instances.iter().copied())
            );
            assert_eq!(mem_sys::local_alloc_count(), 0);
        }
        // Exercise the pending-state loop on its own, including removal and restart.
        let mut state_revision = 0;
        let mut last_draw = 0;
        for (time, pending, reduced, changed) in [
            (2.0, false, 0, true),
            (3.0, true, 0, true),
            (3.25, true, 0, true),
            (3.5, true, 0, true),
            (3.75, true, 0, true),
            (4.0, true, 0, true),
            (4.25, true, 1, true),
            (5.0, true, 1, false),
        ] {
            if !pending || time == 3.0 {
                state_revision += 1;
            }
            song.state = if pending {
                lw_core::FileState::CopyPending
            } else {
                lw_core::FileState::BookmarkOnly
            };
            frame.wire.time = time;
            frame.wire.reduced_motion = reduced;
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                let file_state = ui.node("file-state", Node::column().w_px(10.0).h_px(10.0));
                ui.within(&file_state, &mut |ui| {
                    ui.view_of("file-state", &state_revision, |ui| {
                        row::availability(ui, song, Some(0), true)
                    });
                });
            })
            .unwrap();
            assert_eq!(
                ui.draw_revision() != last_draw,
                changed,
                "pending pulse at {time}"
            );
            last_draw = ui.draw_revision();
            if reduced != 0 {
                assert!(ui.output().repaint_at.is_infinite());
            }
        }
    }
}

#[test]
fn playing_song_bars_promote_at_both_densities_and_return_when_paused() {
    let catalog = catalog(100);
    let state = ShellState::default();
    for density in [1.0, 2.0] {
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_promotion(true);
        let mut player = PlayerView {
            current_id: Some(0),
            playing: true,
            ..Default::default()
        };
        let mut frame = FrameIn::new(1440.0, 872.0).scale(density);
        for time in [0.0, 1.0, 2.0] {
            frame.wire.time = time;
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                shell(ui, &player, 0.0, &catalog, &state, &mut None)
            })
            .unwrap();
        }
        assert_eq!(ui.promoted().len(), 3, "{density}x: {:?}", ui.promoted());
        assert!(ui.promoted().iter().all(|bar| bar.hz == 20));
        player.playing = false;
        frame.wire.time += 0.1;
        crate::testing::frame(&mut ui, &frame, &mut |ui| {
            shell(ui, &player, 0.1, &catalog, &state, &mut None)
        })
        .unwrap();
        assert!(
            ui.promoted().is_empty(),
            "the paused bars belong to the canvas"
        );
    }
}

#[test]
fn playing_song_bars_animate_cached_text_scroll_and_stop_without_warm_allocations() {
    mem_sys::set_peer(pxui::library_counter);
    let catalog = catalog(100);
    let state = ShellState::default();
    let mut player = PlayerView {
        current_id: Some(0),
        playing: true,
        ..Default::default()
    };
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let mut frame = FrameIn::new(1440.0, 872.0);
    for time in [0.0, 1.0, 2.0] {
        frame.wire.time = time;
        crate::testing::frame(&mut ui, &frame, &mut |ui| {
            shell(ui, &player, 0.0, &catalog, &state, &mut None)
        })
        .unwrap();
    }
    let list = ui
        .a11y_nodes()
        .iter()
        .find(|node| node.is_role(Role::List) && node.rect.x >= 232.0)
        .unwrap()
        .id;
    ui.inject_a11y(&[pxui::A11yAction {
        id: list,
        action_code: 8,
        payload: 0.0,
        ..Default::default()
    }]);
    crate::testing::frame(&mut ui, &frame, &mut |ui| {
        shell(ui, &player, 0.0, &catalog, &state, &mut None)
    })
    .unwrap();
    // Settle the viewport once; animation frames must keep its content build count unchanged.
    crate::testing::frame(&mut ui, &frame, &mut |ui| {
        shell(ui, &player, 0.0, &catalog, &state, &mut None)
    })
    .unwrap();
    let viewport_rebuilds = ui.output().rebuilt_views;
    let glyphs: Vec<_> = ui
        .layers()
        .flat_map(|layer| layer.instances.iter())
        .filter(|i| i.kind == pxui::draw::kind::MASK)
        .copied()
        .collect();
    let mut previous = ui.draw_revision();
    let mut changes = 0;
    for tick in 1..121 {
        frame.wire.time = 2.0 + tick as f64 / 60.0;
        mem_sys::local_reset();
        crate::testing::frame(&mut ui, &frame, &mut |ui| {
            shell(ui, &player, 0.0, &catalog, &state, &mut None)
        })
        .unwrap();
        let revision = ui.draw_revision();
        changes += usize::from(revision != previous);
        previous = revision;
        assert!(
            ui.layers()
                .flat_map(|layer| layer.instances.iter())
                .filter(|i| i.kind == pxui::draw::kind::MASK)
                .copied()
                .eq(glyphs.iter().copied()),
            "animation preserves all cached glyph instances"
        );
        assert!(
            ui.output().rebuilt_views == viewport_rebuilds,
            "animation must keep the shell content build count constant: {}",
            ui.output().rebuilt_views
        );
        assert!(ui.output().repaint_at.is_finite());
        if tick >= 10 {
            assert_eq!(mem_sys::local_alloc_count(), 0, "warm playing indicator");
        }
    }
    assert!(changes > 60);
    player.playing = false;
    frame.wire.time += 1.0;
    crate::testing::frame(&mut ui, &frame, &mut |ui| {
        shell(ui, &player, 0.0, &catalog, &state, &mut None)
    })
    .unwrap();
    assert!(
        ui.output().repaint_at.is_infinite(),
        "paused indicator stops requesting frames"
    );
    player.playing = true;
    frame.wire.time += 1.0;
    frame.wire.reduced_motion = 1;
    crate::testing::frame(&mut ui, &frame, &mut |ui| {
        shell(ui, &player, 0.0, &catalog, &state, &mut None)
    })
    .unwrap();
    assert!(
        ui.output().repaint_at.is_infinite(),
        "reduced motion stops the indicator"
    );
    frame.wire.reduced_motion = 0;
    frame.wire.time += 1.0;
    crate::testing::frame(&mut ui, &frame, &mut |ui| {
        shell(ui, &player, 0.0, &catalog, &state, &mut None)
    })
    .unwrap();
    let list = ui
        .a11y_nodes()
        .iter()
        .find(|node| node.is_role(Role::List) && node.rect.x >= 232.0)
        .unwrap()
        .id;
    for delta in [130.0, -130.0] {
        ui.inject_a11y(&[pxui::A11yAction {
            id: list,
            action_code: 8,
            payload: delta,
            ..Default::default()
        }]);
        frame.wire.time += 1.0;
        crate::testing::frame(&mut ui, &frame, &mut |ui| {
            shell(ui, &player, 0.0, &catalog, &state, &mut None)
        })
        .unwrap();
        let heading = ui
            .a11y_nodes()
            .iter()
            .find(|node| {
                node.is_role(Role::Label)
                    && node.rect.x >= 232.0
                    && ui.a11y_name_of(node) == "Songs"
            })
            .unwrap();
        let column = ui
            .a11y_nodes()
            .iter()
            .find(|node| {
                node.is_role(Role::ColumnHeader) && ui.a11y_name_of(node) == "Sort by Title"
            })
            .unwrap();
        assert!((heading.rect.y - if delta > 0.0 { -102.0 } else { 28.0 }).abs() < 0.001);
        // the column heading (U4a.6: the whole table_head cell, its title 10 down) pins at the top
        assert!(
            (column.rect.y - if delta > 0.0 { 0.0 } else { 105.6 }).abs() < 0.001,
            "{:?}",
            column.rect
        );
        assert_eq!(
            ui.output().repaint_at.is_finite(),
            delta < 0.0,
            "the retained indicator restarts after leaving the opaque heading"
        );
    }
    ui.inject_a11y(&[pxui::A11yAction {
        id: list,
        action_code: 8,
        payload: 650.0,
        ..Default::default()
    }]);
    frame.wire.time += 1.0;
    crate::testing::frame(&mut ui, &frame, &mut |ui| {
        shell(ui, &player, 0.0, &catalog, &state, &mut None)
    })
    .unwrap();
    frame.wire.time += 1.0;
    crate::testing::frame(&mut ui, &frame, &mut |ui| {
        shell(ui, &player, 0.0, &catalog, &state, &mut None)
    })
    .unwrap();
    assert!(
        ui.output().repaint_at.is_infinite(),
        "an offscreen song cannot keep its animation timer awake"
    );
}

#[test]
fn song_actions_route_play_and_append_reject_stale_rows_and_reopen_without_allocations() {
    mem_sys::set_peer(pxui::library_counter);
    let catalog = catalog(2);
    let mut state = ShellState::default();
    let player = PlayerView::default();
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let mut frame = FrameIn::new(1440.0, 872.0).reduced_motion(true);
    let mut intent = None;
    crate::testing::frame(&mut ui, &frame, &mut |ui| {
        shell(ui, &player, 0.0, &catalog, &state, &mut intent)
    })
    .unwrap();
    for cycle in 0..8 {
        mem_sys::local_reset();
        for (label, expected) in [
            ("Play", Intent::PlayRow(0)),
            ("Add to queue", Intent::AppendSong(0)),
            ("Favorite", Intent::SetFavorite { song: 0, on: true }),
        ] {
            let actions = ui
                .a11y_nodes()
                .iter()
                .find(|node| {
                    node.is_role(Role::Button)
                        && ui.a11y_name_of(node) == "Actions for Quiet lights"
                })
                .unwrap()
                .id;
            ui.inject_a11y(&[pxui::A11yAction {
                id: actions,
                action_code: 1,
                ..Default::default()
            }]);
            frame.wire.time += 0.01;
            intent = None;
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                shell(ui, &player, 0.0, &catalog, &state, &mut intent)
            })
            .unwrap();
            assert!(matches!(intent, Some(Intent::SongMenu(0, 0, _, _))));
            state.apply(intent.take().unwrap());
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                shell(ui, &player, 0.0, &catalog, &state, &mut intent)
            })
            .unwrap();
            let item = ui
                .a11y_nodes()
                .iter()
                .find(|node| node.is_role(Role::MenuItem) && ui.a11y_name_of(node) == label)
                .unwrap()
                .id;
            ui.inject_a11y(&[pxui::A11yAction {
                id: item,
                action_code: 1,
                ..Default::default()
            }]);
            frame.wire.time += 0.01;
            intent = None;
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                shell(ui, &player, 0.0, &catalog, &state, &mut intent)
            })
            .unwrap();
            assert_eq!(intent, Some(expected));
            state.apply(Intent::CloseSongMenu);
            intent = None;
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                shell(ui, &player, 0.0, &catalog, &state, &mut intent)
            })
            .unwrap();
        }
        if cycle >= 3 {
            assert_eq!(mem_sys::local_alloc_count(), 0, "warm row action menus");
        }
    }
    let key = catalog.all.as_ref().unwrap().key;
    let mut changed = catalog.clone();
    changed.project(
        crate::browse::Request {
            commands: None,
            scope: Scope::Collection(key),
            query: Query::default(),
            sort: Sort::Title,
            ascending: true,
        },
        vec![1, 0],
    );
    state.apply(Intent::SongMenu(0, 0, key, (500.0, 200.0)));
    intent = None;
    crate::testing::frame(&mut ui, &frame, &mut |ui| {
        shell(ui, &player, 0.0, &changed, &state, &mut intent)
    })
    .unwrap();
    let item = ui
        .a11y_nodes()
        .iter()
        .find(|node| node.is_role(Role::MenuItem) && ui.a11y_name_of(node) == "Add to queue")
        .unwrap();
    assert_eq!(item.states & pxui::A11yStates::ENABLED.bits(), 0);
    ui.inject_a11y(&[pxui::A11yAction {
        id: item.id,
        action_code: 1,
        ..Default::default()
    }]);
    frame.wire.time += 0.01;
    intent = None;
    crate::testing::frame(&mut ui, &frame, &mut |ui| {
        shell(ui, &player, 0.0, &changed, &state, &mut intent)
    })
    .unwrap();
    assert_eq!(intent, None, "stale menu cannot append a different row");
    changed.prepare_remap(&catalog);
    state.refresh(&catalog, &changed);
    assert!(state.song_menu.is_none());
}
#[test]
fn availability_state_pop_matches_native_scale_and_preserves_song_identity_without_warm_allocations()
 {
    use lw_core::{FileState, Song};
    mem_sys::set_peer(pxui::library_counter);
    let catalogs = [FileState::BookmarkOnly, FileState::Copied].map(|state| {
        super::super::super::tests::prepared(vec![
            Song {
                id: Some(1),
                title: "First".into(),
                file_state: state,
                ..Default::default()
            },
            Song {
                id: Some(2),
                title: "Second".into(),
                file_state: FileState::Failed,
                ..Default::default()
            },
        ])
    });
    let mut catalogs = catalogs;
    let previous = catalogs[0].clone();
    catalogs[1].prepare_remap(&previous);
    let previous = catalogs[1].clone();
    catalogs[0].prepare_remap(&previous);
    let mut state = ShellState::default();
    let player = PlayerView::default();
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let mut frame = FrameIn::new(1440.0, 872.0);
    let glyph = |ui: &Ui| {
        ui.a11y_nodes()
            .iter()
            .find(|node| {
                node.is_role(Role::Image)
                    && matches!(
                        ui.a11y_name_of(node),
                        "Checking availability" | "On this device"
                    )
            })
            .unwrap()
            .rect
    };
    crate::testing::frame(&mut ui, &frame, &mut |ui| {
        shell(ui, &player, 0.0, &catalogs[0], &state, &mut None)
    })
    .unwrap();
    assert_eq!(glyph(&ui).w, 10.0, "first appearance does not pop");
    for cycle in 0..8 {
        mem_sys::local_reset();
        for next in [1, 0] {
            state.refresh(&catalogs[1 - next], &catalogs[next]);
            frame.wire.time += 1.0;
            let start = frame.wire.time;
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                shell(ui, &player, 0.0, &catalogs[next], &state, &mut None)
            })
            .unwrap();
            for progress in [0.0, 0.044, 0.205, 0.245, 0.472, 1.0] {
                frame.wire.time = start + f64::from(crate::motion::BASE * progress);
                crate::testing::frame(&mut ui, &frame, &mut |ui| {
                    shell(ui, &player, 0.0, &catalogs[next], &state, &mut None)
                })
                .unwrap();
                let expected = 10.0
                    * (0.3
                        + 0.7
                            * crate::motion::Timing::new(crate::motion::BASE, 6.0)
                                .curve()
                                .at(crate::motion::BASE * progress));
                assert!(
                    (glyph(&ui).w - expected).abs() < 0.002,
                    "availability glide at {progress}: {:?}, expected {expected}",
                    glyph(&ui)
                );
            }
        }
        if cycle >= 3 {
            assert_eq!(
                mem_sys::local_alloc_count(),
                0,
                "warm availability state transitions"
            );
        }
    }
    state.refresh(&catalogs[0], &catalogs[1]);
    frame.wire.reduced_motion = 1;
    frame.wire.time += 1.0;
    crate::testing::frame(&mut ui, &frame, &mut |ui| {
        shell(ui, &player, 0.0, &catalogs[1], &state, &mut None)
    })
    .unwrap();
    assert_eq!(
        glyph(&ui).w,
        10.0,
        "reduced motion keeps the natural glyph size"
    );
    assert!(ui.output().repaint_at.is_infinite());
}

/// Runs empty frames until everything requested so far is installed: the worker delivers a `Ui`'s
/// requests in order, so a sentinel requested last is installed after every earlier one.
fn settle(ui: &mut Ui, input: &FrameIn) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
    for probe in 0.. {
        let sentinel = format!("settle probe {probe}");
        ui.prewarm_text(&sentinel, &Label::BODY, 0.0).unwrap();
        // One frame flushes the requests, the next installs what the worker delivered meanwhile. Delivery
        // is not observable between frames, so the wait is 20 ms of yielding rather than a frame per poll
        // (each probe shapes a sentinel inline, and a fast poll would fill the text cache with them). A worker
        // starved past that wait costs another probe, so the probe count depends on machine load: probe
        // frames build nothing and bypass `testing::frame`, which keeps the fingerprint dump's frame count
        // and indices deterministic (they were 112 or 116 frames depending on load).
        ui.frame(input, &mut |_| {}).unwrap();
        let wait = std::time::Instant::now() + std::time::Duration::from_millis(20);
        while std::time::Instant::now() < wait {
            std::thread::yield_now();
        }
        ui.frame(input, &mut |_| {}).unwrap();
        let before = ui.text_layout_count();
        ui.text_service()
            .measure(&sentinel, Label::BODY, None)
            .unwrap();
        if ui.text_layout_count() == before {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the text worker did not deliver within a second"
        );
    }
}

#[test]
fn number_cells_never_wrap_their_digits() {
    // 100 rows: positions reach three digits in a column sized like Swift's (Geist Mono); "10" once wrapped to two lines.
    let catalog = crate::tests::prepared((0..100).map(song).collect());
    let collection = catalog.collection(Route::Songs).unwrap();
    let table = collection.song_table.as_ref().unwrap();
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    for width in [400.0, 888.0] {
        let widths = table.columns(&catalog, width, None, Sort::Original, Route::Songs);
        for (position, &index) in collection.rows.iter().enumerate() {
            let row = catalog.row(index);
            let layout = row_layout(
                &mut ui,
                &catalog,
                (index, &row),
                (position + 1, table.number_label(position)),
                false,
                (widths, 2.0),
                false,
            );
            assert_eq!(
                layout.sizes[Column::Number as usize].1,
                body_line_height(Column::Number),
                "row {} wrapped at {width}",
                position + 1
            );
            assert_eq!(layout.height, 38.0, "row {} grew at {width}", position + 1);
        }
    }
}

// About 0.3 s: twelve configurations each wait 20 ms for the text worker (see `settle`).
#[test]
fn prewarmed_song_cells_match_normal_wrapping_density_current_weight_and_album_numbers() {
    // One album of two songs: in every route each row's window prewarms the other row.
    let catalog = crate::tests::prepared(
        (0..2)
            .map(|index| lw_core::Song {
                artist: "The National".into(),
                album: "A midnight album".into(),
                ..song(index)
            })
            .collect(),
    );
    let mut overflowing = 0;
    for scale in [1.0, 1.5, 2.0] {
        for width in [400.0, 888.0] {
            for (route, current) in [
                (Route::Songs, None),
                (Route::Songs, Some(0)),
                (Route::Album(0), None),
            ] {
                let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
                let mut reference =
                    crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
                let input = FrameIn::new(1200.0, 300.0)
                    .scale(scale)
                    .reduced_motion(true);
                crate::testing::frame(&mut ui, &input, &mut |_| {}).unwrap();
                crate::testing::frame(&mut reference, &input, &mut |_| {}).unwrap();
                let collection = catalog.collection(route).unwrap();
                let widths = collection.song_table.as_ref().unwrap().columns(
                    &catalog,
                    width,
                    current,
                    Sort::Original,
                    route,
                );
                // Each window built one row; its prewarm requests the other (below, then above).
                let worker = pxui::TextWorker::new().unwrap();
                ui.set_text_worker(Some(&worker)).unwrap();
                for built in [0, 1] {
                    let window = crate::song_text::Window::new(
                        &catalog,
                        route,
                        widths,
                        ui.density(),
                        current.map(|index| catalog.row(index).id),
                        built,
                        built + 1,
                    );
                    assert_eq!(window.unwrap().rows(), 0..2);
                    crate::song_text::Prewarm::default().request(&mut ui, &catalog, window);
                }
                settle(&mut ui, &input);
                // A numeric cell wider than its column is measured at the column's width (UiText::measure, the
                // prewarmed layout) and drawn at its measured width: that layout serves the draw too.
                let overflow = collection
                    .rows
                    .iter()
                    .enumerate()
                    .flat_map(|(position, &index)| {
                        let current = current == Some(index);
                        let catalog = &catalog;
                        [Column::Number, Column::Time]
                            .into_iter()
                            .filter(move |&column| {
                                let available = (widths[column as usize]
                                    - if column == Column::Number { 40.0 } else { 16.0 })
                                .max(0.0);
                                widths[column as usize] > 0.0
                                    && !(column == Column::Number && current)
                                    && catalog.song_body_width(
                                        index,
                                        column,
                                        position + 1,
                                        matches!(route, Route::Album(_)),
                                    ) > available
                            })
                    })
                    .count();
                overflowing += overflow;
                let layouts = ui.text_layout_count();
                let mut build = |ui: &mut Ui| {
                    let density = ui.density();
                    for (position, &index) in collection.rows.iter().enumerate() {
                        let row = catalog.row(index);
                        let current = current == Some(index);
                        let numbered = matches!(route, Route::Album(_));
                        let number = collection
                            .song_table
                            .as_ref()
                            .unwrap()
                            .number_label(position);
                        let layout = row_layout(
                            ui,
                            &catalog,
                            (index, &row),
                            (position + 1, number),
                            numbered,
                            (widths, density),
                            current,
                        );
                        let root = ui.node(
                            Key::Id(position as i64),
                            Node::column().w_px(width).h_px(layout.height),
                        );
                        ui.within(&root, &mut |ui| {
                            for column in Column::ALL {
                                if widths[column as usize] <= 0.0
                                    || matches!(column, Column::Actions | Column::State)
                                    || (column == Column::Number && current)
                                {
                                    continue;
                                }
                                let (w, h) = layout.sizes[column as usize];
                                ui.label_at(
                                    (column as i64).into(),
                                    Rect {
                                        x: column as usize as f32 * 100.0,
                                        y: layout.y(baseline(column)),
                                        w,
                                        h,
                                    },
                                    body_value(&row, column, numbered, number),
                                    body_label(column, current).color(INK),
                                )
                                .unwrap();
                            }
                        });
                    }
                };
                crate::testing::frame(&mut ui, &input, &mut build).unwrap();
                assert_eq!(
                    ui.text_layout_count(),
                    layouts,
                    "prewarmed widths/styles must serve both measurement and node painting: {route:?} {width} {scale}x"
                );
                crate::testing::frame(&mut reference, &input, &mut build).unwrap();
                let actual = ui
                    .layers()
                    .flat_map(|layer| layer.instances.iter().copied())
                    .collect::<Vec<_>>();
                let expected = reference
                    .layers()
                    .flat_map(|layer| layer.instances.iter().copied())
                    .collect::<Vec<_>>();
                assert!(!actual.is_empty());
                assert_eq!(actual, expected);
            }
        }
    }
    assert!(overflowing > 0, "the narrow table overflows numeric cells");
    let window =
        crate::song_text::Window::new(&catalog, Route::Songs, [100.0; 8], 1.0, None, 0, usize::MAX)
            .unwrap();
    assert!(window.rows().len() <= crate::song_text::MAX_ROWS);
    assert!(window.matches(&catalog.clone(), Route::Songs));
    assert!(!window.matches(&catalog, Route::Find));
    assert!(!window.matches(&self::catalog(2), Route::Songs));
}

#[test]
fn track_menu_follows_prototype_order_enablement_submenu_and_right_click_without_allocations() {
    use lw_core::context::PlaybackContext;
    mem_sys::set_peer(pxui::library_counter);
    let mut catalog = crate::tests::prepared(vec![
        lw_core::Song {
            id: Some(1),
            title: "Quiet lights".into(),
            artist: "The National".into(),
            album: "A midnight album".into(),
            duration: Some(240.0),
            ..Default::default()
        },
        lw_core::Song {
            id: Some(2),
            title: "Second".into(),
            source_id: Some(5),
            relative_path: Some("second.flac".into()),
            file_state: lw_core::FileState::Failed,
            ..Default::default()
        },
    ]);
    for (id, name, rows) in [(7, "Morning", vec![0]), (8, "Night", vec![1])] {
        catalog.add_collection(
            name,
            rows,
            PlaybackContext::Playlist {
                id,
                name: name.into(),
            },
        );
    }
    let all = catalog.all.as_ref().unwrap().key;
    let slot = catalog
        .collections
        .iter()
        .position(|group| matches!(&*group.context, PlaybackContext::Playlist { id: 7, .. }))
        .unwrap();
    let morning = catalog.collections[slot].key;
    let player = PlayerView::default();
    let mut state = ShellState::default();
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let mut frame = FrameIn::new(1440.0, 872.0).reduced_motion(true);
    let mut intent = None;
    let run =
        |ui: &mut Ui, state: &ShellState, frame: &mut FrameIn, intent: &mut Option<Intent>| {
            frame.wire.time += 0.01;
            *intent = None;
            crate::testing::frame(ui, frame, &mut |ui| {
                shell(ui, &player, 0.0, &catalog, state, intent)
            })
            .unwrap();
        };
    let items = |ui: &Ui| -> Vec<(String, bool)> {
        ui.a11y_nodes()
            .iter()
            .filter(|node| node.is_role(Role::MenuItem))
            .map(|node| {
                (
                    ui.a11y_name_of(node).to_string(),
                    node.states & pxui::A11yStates::ENABLED.bits() != 0,
                )
            })
            .collect()
    };
    let activate = |ui: &mut Ui, name: &str| {
        let id = ui
            .a11y_nodes()
            .iter()
            .find(|node| node.is_role(Role::MenuItem) && ui.a11y_name_of(node) == name)
            .unwrap()
            .id;
        ui.inject_a11y(&[pxui::A11yAction {
            id,
            action_code: 1,
            ..Default::default()
        }]);
    };
    // Plain library row without a source: no Retry, no Remove, Show in Finder disabled.
    run(&mut ui, &state, &mut frame, &mut intent);
    state.apply(Intent::SongMenu(0, 1, all, (500.0, 200.0)));
    run(&mut ui, &state, &mut frame, &mut intent);
    let reveal = crate::commands::label("Show in Finder", "Show in file manager");
    let mut expected = vec![
        ("Play", true),
        ("Play next", true),
        ("Add to queue", true),
        ("Add to list", true),
        ("Go to album", true),
        ("Go to The National", true),
        ("Favorite", true),
        ("Keep offline", true),
        (reveal, false),
        ("Share…", false),
        ("Edit info…", true),
        ("Delete…", true),
    ];
    if cfg!(target_os = "linux") {
        expected.retain(|item| item.0 != "Share…");
    }
    if cfg!(target_os = "ios") {
        expected.retain(|item| item.0 != reveal);
    }
    let names = |items: &[(String, bool)]| {
        items
            .iter()
            .map(|(name, on)| (name.clone(), *on))
            .collect::<Vec<_>>()
    };
    let got = names(&items(&ui));
    let want: Vec<_> = expected
        .iter()
        .map(|(name, on)| (name.to_string(), *on))
        .collect();
    assert_eq!(got, want);
    // The labels sit 12 points inside the panel and the first row clears its top edge.
    let play = ui
        .a11y_nodes()
        .iter()
        .find(|node| node.is_role(Role::MenuItem) && ui.a11y_name_of(node) == "Play")
        .unwrap()
        .rect;
    let label = ui
        .layers()
        .flat_map(|layer| layer.instances.iter())
        .map(|instance| instance.rect)
        .filter(|r| {
            r[2] - r[0] < 20.0
                && r[0] >= play.x
                && r[0] < play.x + 60.0
                && r[1] >= play.y
                && r[3] <= play.y + play.h
        })
        .map(|r| r[0])
        .fold(f32::MAX, f32::min);
    assert!(
        (11.0..15.0).contains(&(label - play.x)),
        "menu label inset {}",
        label - play.x
    );
    // A disabled row reads grey, and the row under the pointer takes the selected fill.
    let row = |ui: &Ui, name: &str| {
        ui.a11y_nodes()
            .iter()
            .find(|node| node.is_role(Role::MenuItem) && ui.a11y_name_of(node) == name)
            .unwrap()
            .rect
    };
    let ink = |ui: &Ui, name: &str| {
        let row = row(ui, name);
        ui.layers()
            .flat_map(|layer| layer.instances.iter())
            .find(|i| {
                i.rect[2] - i.rect[0] < 20.0
                    && i.rect[0] >= row.x
                    && i.rect[0] < row.x + 60.0
                    && i.rect[1] >= row.y
                    && i.rect[3] <= row.y + row.h
            })
            .map(|i| i.color)
            .unwrap()
    };
    assert_ne!(ink(&ui, reveal), ink(&ui, "Play"), "disabled ink");
    let next = row(&ui, "Play next");
    let filled = |ui: &Ui| {
        ui.layers()
            .flat_map(|layer| layer.instances.iter())
            .any(|i| i.color == [0xD3, 0xD3, 0xD3, 255] && i.rect[1] == next.y)
    };
    assert!(!filled(&ui));
    let (events, wire) = (
        [pxui::Event::pointer(
            input::wire::POINTER_MOVED,
            0,
            f64::from(next.x + 20.0),
            f64::from(next.y + 18.0),
        )],
        frame.wire,
    );
    let mut hover = FrameIn::new(1440.0, 872.0)
        .reduced_motion(true)
        .events(&events);
    hover.wire.time = wire.time;
    run(&mut ui, &state, &mut hover, &mut intent);
    run(&mut ui, &state, &mut frame, &mut intent);
    assert!(filled(&ui), "hover fill");
    let routes = catalog.byline_routes(1).unwrap();
    for (label, want) in [
        ("Play", Intent::PlayRow(0)),
        ("Play next", Intent::PlayNext(1)),
        ("Add to queue", Intent::AppendSong(1)),
        ("Go to album", Intent::Navigate(routes[1])),
        ("Go to The National", Intent::Navigate(routes[0])),
        ("Keep offline", Intent::KeepOffline(1)),
    ] {
        activate(&mut ui, label);
        run(&mut ui, &state, &mut frame, &mut intent);
        assert_eq!(intent, Some(want), "{label}");
        state.apply(Intent::SongMenu(0, 1, all, (500.0, 200.0)));
        run(&mut ui, &state, &mut frame, &mut intent);
    }
    // Submenu: playlists from the catalog, then the add intent.
    activate(&mut ui, "Add to list");
    run(&mut ui, &state, &mut frame, &mut intent);
    assert_eq!(intent, Some(Intent::SongMenuLists));
    state.apply(Intent::SongMenuLists);
    run(&mut ui, &state, &mut frame, &mut intent);
    assert_eq!(
        items(&ui)
            .iter()
            .map(|item| item.0.as_str())
            .collect::<Vec<_>>(),
        ["New list…", "Morning", "Night"]
    );
    activate(&mut ui, "Night");
    run(&mut ui, &state, &mut frame, &mut intent);
    assert_eq!(intent, Some(Intent::AddToList { song: 1, list: 8 }));
    state.apply(Intent::CloseSongMenu);
    // A failed, sourced row offers Retry and an enabled Show in Finder.
    state.apply(Intent::SongMenu(1, 2, all, (500.0, 200.0)));
    run(&mut ui, &state, &mut frame, &mut intent);
    let failed = items(&ui);
    assert!(failed.iter().any(|item| item.0 == "Retry download"));
    assert!(failed.iter().any(|item| item.0 == reveal && item.1) || cfg!(target_os = "ios"));
    assert!(!failed.iter().any(|item| item.0 == "Remove from list"));
    activate(&mut ui, "Retry download");
    run(&mut ui, &state, &mut frame, &mut intent);
    assert_eq!(intent, Some(Intent::RetryDownload(2)));
    state.apply(Intent::SongMenu(1, 2, all, (500.0, 200.0)));
    run(&mut ui, &state, &mut frame, &mut intent);
    let order: Vec<_> = items(&ui).into_iter().map(|item| item.0).collect();
    let (retry, share) = (
        order.iter().position(|name| name == "Retry download"),
        order.iter().position(|name| name == "Share…"),
    );
    if cfg!(target_os = "linux") {
        assert_eq!(share, None, "Linux has no share sheet");
    } else {
        assert_eq!(share, retry.map(|index| index + 1), "Share follows Retry");
        assert!(items(&ui).iter().any(|item| item.0 == "Share…" && item.1));
        activate(&mut ui, "Share…");
        run(&mut ui, &state, &mut frame, &mut intent);
        assert_eq!(intent, Some(Intent::ShareSong(2, (500.0, 200.0))));
        // A share in flight disables the item, as Swift's `sharing` flag does.
        frame.wire.time += 0.01;
        crate::testing::frame(&mut ui, &frame, &mut |ui| {
            let busy = PlayerView {
                sharing: true,
                ..Default::default()
            };
            shell(ui, &busy, 0.0, &catalog, &state, &mut None)
        })
        .unwrap();
        assert!(items(&ui).iter().any(|item| item.0 == "Share…" && !item.1));
    }
    state.apply(Intent::CloseSongMenu);
    // Inside a playlist: Remove from list, and that list is not offered as a target.
    state.apply(Intent::SongMenu(0, 1, morning, (500.0, 200.0)));
    run(&mut ui, &state, &mut frame, &mut intent);
    assert_eq!(state.song_menu.map(|menu| menu.2), Some(morning));
    state.apply(Intent::CloseSongMenu);
    state.apply(Intent::Navigate(Route::Collection(slot)));
    state.apply(Intent::SongMenu(0, 1, morning, (500.0, 200.0)));
    run(&mut ui, &state, &mut frame, &mut intent);
    let order = items(&ui);
    let offline = order
        .iter()
        .position(|item| item.0 == "Keep offline")
        .unwrap();
    assert_eq!(order[offline + 1].0, "Remove from list");
    activate(&mut ui, "Remove from list");
    run(&mut ui, &state, &mut frame, &mut intent);
    assert_eq!(intent, Some(Intent::RemoveFromList { song: 1, list: 7 }));
    state.apply(Intent::SongMenu(0, 1, morning, (500.0, 200.0)));
    state.apply(Intent::SongMenuLists);
    run(&mut ui, &state, &mut frame, &mut intent);
    assert_eq!(
        items(&ui)
            .iter()
            .map(|item| item.0.as_str())
            .collect::<Vec<_>>(),
        ["New list…", "Night"]
    );
    state.apply(Intent::CloseSongMenu);
    // Secondary click on a row opens the menu at the pointer.
    run(&mut ui, &state, &mut frame, &mut intent);
    let row = ui
        .a11y_nodes()
        .iter()
        .find(|node| {
            node.is_role(Role::Button) && ui.a11y_name_of(node) == "Actions for Quiet lights"
        })
        .unwrap()
        .rect;
    let (x, y) = (f64::from(row.x - 200.0), f64::from(row.y + 16.0));
    let press = [
        pxui::Event::pointer(input::wire::POINTER_MOVED, 0, x, y),
        pxui::Event::pointer(input::wire::POINTER_PRESSED, 1, x, y),
        pxui::Event::pointer(input::wire::POINTER_RELEASED, 1, x, y),
    ];
    frame.wire.time += 0.01;
    intent = None;
    crate::testing::frame(
        &mut ui,
        &{
            let mut frame = frame;
            frame = frame.events(&press[..]);
            frame
        },
        &mut |ui| shell(ui, &player, 0.0, &catalog, &state, &mut intent),
    )
    .unwrap();
    assert!(
        matches!(intent, Some(Intent::SongMenu(_, 1, _, _))),
        "{intent:?}"
    );
    // Warm menu frames, including the playlist panel, allocate nothing.
    state.apply(intent.take().unwrap());
    for cycle in 0..8 {
        mem_sys::local_reset();
        state.apply(Intent::SongMenuLists);
        run(&mut ui, &state, &mut frame, &mut intent);
        state.apply(Intent::SongMenu(0, 1, all, (500.0, 200.0)));
        run(&mut ui, &state, &mut frame, &mut intent);
        if cycle >= 3 {
            assert_eq!(mem_sys::local_alloc_count(), 0, "warm track menu");
        }
    }
}

#[test]
fn desktop_add_to_list_prints_new_rows_on_the_same_menu() {
    let mut catalog = titled(4);
    catalog.add_collection(
        "Mix",
        vec![0],
        lw_core::context::PlaybackContext::Playlist {
            id: 7,
            name: "Mix".into(),
        },
    );
    let all = catalog.all.as_ref().unwrap().key;
    let song = catalog.all.as_ref().unwrap().ids[0];
    let mut state = ShellState::default();
    state.apply(Intent::Navigate(Route::Songs));
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    ui.verify_views(false);
    let draw = |ui: &mut Ui, state: &ShellState, time, events: &[pxui::Event]| {
        let mut intent = None;
        crate::testing::frame(
            ui,
            &FrameIn::new(1440.0, 900.0).time(time).events(events),
            &mut |ui| {
                shell(
                    ui,
                    &PlayerView::default(),
                    0.0,
                    &catalog,
                    state,
                    &mut intent,
                )
            },
        )
        .unwrap();
        intent
    };
    let find = |ui: &Ui, role: Role, name: &str| {
        *ui.a11y_nodes()
            .iter()
            .find(|node| node.is_role(role) && ui.a11y_name_of(node) == name)
            .unwrap()
    };
    draw(&mut ui, &state, 0.0, &[]);
    let trigger = Rect::new(682.0, 100.0, 18.0, 18.0);
    state.popup_pressed.set(Some(trigger));
    state.apply(Intent::SongMenu(0, song, all, (500.0, 120.0)));
    draw(&mut ui, &state, 0.01, &[]);
    draw(&mut ui, &state, 0.02, &[]);
    draw(&mut ui, &state, 0.8, &[]);
    let before = find(&ui, Role::Menu, "Song actions").rect;
    let row = find(&ui, Role::MenuItem, "Add to list");
    let (x, y) = (f64::from(row.rect.x + 10.0), f64::from(row.rect.y + 10.0));
    let event = |kind| pxui::Event::pointer(kind, 0, x, y);
    let step = draw(
        &mut ui,
        &state,
        0.81,
        &[
            event(input::wire::POINTER_MOVED),
            event(input::wire::POINTER_PRESSED),
            event(input::wire::POINTER_RELEASED),
        ],
    );
    assert_eq!(step, Some(Intent::SongMenuLists));
    state.apply(step.unwrap());
    assert_eq!(state.popup_origin, Some(trigger));
    assert!((state.song_menu_step_y - row.rect.y).abs() <= 1.0);
    draw(&mut ui, &state, 0.82, &[]);
    draw(&mut ui, &state, 0.85, &[]);
    let moving = find(&ui, Role::MenuItem, "New list…").rect;
    draw(&mut ui, &state, 1.4, &[]);
    let resting = find(&ui, Role::MenuItem, "New list…").rect;
    let after = find(&ui, Role::Menu, "Add to list").rect;
    assert_eq!(
        (before.x + before.w, before.y),
        (after.x + after.w, after.y)
    );
    assert!(after.h < before.h);
    assert!(
        moving.y > resting.y && (moving.x - resting.x).abs() < 0.1,
        "{moving:?} → {resting:?}"
    );
}

#[test]
fn list_management_dialogs_menu_confirmation_reorder_and_scrolling_panel() {
    use lw_core::context::PlaybackContext;
    mem_sys::set_peer(pxui::library_counter);
    let mut catalog = titled(4);
    let list = |id: i64| PlaybackContext::Playlist {
        id,
        name: String::new(),
    };
    catalog.add_collection("Mix", vec![0, 1, 2], list(7));
    for n in 0..20 {
        catalog.add_collection(&format!("List {n}"), vec![3], list(100 + n));
    }
    let all = catalog.all.as_ref().unwrap().key;
    let player = PlayerView::default();
    let mut state = ShellState::default();
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let mut time = 0.0;
    let mut run = |ui: &mut Ui, state: &ShellState, events: &[pxui::Event]| {
        time += 0.02;
        let frame = {
            let mut frame = FrameIn::new(1440.0, 872.0).time(time).reduced_motion(true);
            frame = frame.events(events);
            frame
        };
        let mut intent = None;
        crate::testing::frame(ui, &frame, &mut |ui| {
            shell(ui, &player, 0.0, &catalog, state, &mut intent)
        })
        .unwrap();
        intent
    };
    let find = |ui: &Ui, role: Role, name: &str| {
        ui.a11y_nodes()
            .iter()
            .find(|node| node.is_role(role) && ui.a11y_name_of(node) == name)
            .map(|node| (node.id, node.rect))
    };
    let activate = |ui: &mut Ui, role: Role, name: &str| {
        let (id, _) = find(ui, role, name).unwrap_or_else(|| panic!("no {name}"));
        ui.inject_a11y(&[pxui::A11yAction {
            id,
            action_code: 1,
            ..Default::default()
        }]);
    };
    let pointer = |kind, x: f32, y: f32, code| pxui::Event {
        kind,
        code,
        x: f64::from(x),
        y: f64::from(y),
        ..Default::default()
    };
    run(&mut ui, &state, &[]);
    // The sidebar lists scroll; New list ends them. Then the dialog refuses a blank name.
    for _ in 0..30 {
        run(
            &mut ui,
            &state,
            &[
                pointer(input::wire::POINTER_MOVED, 100.0, 450.0, 0),
                pxui::Event::pointer(input::wire::SCROLLED, 0, 0.0, -1.0),
            ],
        );
    }
    activate(&mut ui, Role::Button, "New list");
    assert_eq!(run(&mut ui, &state, &[]), Some(Intent::NewList(None)));
    state.apply(Intent::NewList(None));
    run(&mut ui, &state, &[]);
    activate(&mut ui, Role::Button, "Create");
    assert_eq!(run(&mut ui, &state, &[]), None, "blank name");
    assert!(
        ui.text_input_focused(),
        "a blank Create keeps focus in the name field"
    );
    let name = Query::new("  Road trip  ").unwrap();
    state.apply(Intent::EditPlaylistName(name));
    run(&mut ui, &state, &[]);
    activate(&mut ui, Role::Button, "Create");
    assert_eq!(
        run(&mut ui, &state, &[]),
        Some(Intent::CreateList { name, song: None })
    );
    activate(&mut ui, Role::Button, "Cancel");
    assert_eq!(run(&mut ui, &state, &[]), Some(Intent::CancelPlaylistName));
    state.apply(Intent::CancelPlaylistName);
    run(&mut ui, &state, &[]);
    assert!(find(&ui, Role::Button, "Create").is_none());

    // Track menu: New list… carries the song; every list is reachable by scrolling the panel.
    state.apply(Intent::SongMenu(1, 1, all, (500.0, 200.0)));
    run(&mut ui, &state, &[]);
    let (_, original) = find(&ui, Role::Menu, "Song actions").unwrap();
    activate(&mut ui, Role::MenuItem, "Add to list");
    assert_eq!(run(&mut ui, &state, &[]), Some(Intent::SongMenuLists));
    state.apply(Intent::SongMenuLists);
    run(&mut ui, &state, &[]);
    let (_, stepped) = find(&ui, Role::Menu, "Add to list").unwrap();
    assert_eq!(
        (original.x + original.w, original.y),
        (stepped.x + stepped.w, stepped.y)
    );
    assert!(find(&ui, Role::Menu, "Song actions").is_none());
    let (_, first) = find(&ui, Role::MenuItem, "New list…").unwrap();
    let bottom = first.y + 8.0 * 36.0 + 2.0;
    let last = |ui: &Ui| find(ui, Role::MenuItem, "List 19").map(|item| item.1);
    assert!(
        last(&ui).is_none_or(|rect| rect.y >= bottom),
        "starts below the fold"
    );
    let wheel = |y| pxui::Event {
        kind: input::wire::SCROLLED,
        x: f64::from(first.x + 20.0),
        y,
        ..Default::default()
    };
    let mut reached = None;
    for _ in 0..40 {
        run(
            &mut ui,
            &state,
            &[
                pointer(
                    input::wire::POINTER_MOVED,
                    first.x + 20.0,
                    first.y + 40.0,
                    0,
                ),
                wheel(-60.0),
            ],
        );
        reached = last(&ui).filter(|rect| rect.y + rect.h <= bottom && rect.y >= first.y);
        if reached.is_some() {
            break;
        }
    }
    reached.expect("the last list scrolls into the panel");
    for _ in 0..30 {
        run(&mut ui, &state, &[]);
    }
    let rect = last(&ui).unwrap();
    let (x, y) = (rect.x + 20.0, rect.y + rect.h * 0.5);
    let click = [
        pointer(input::wire::POINTER_MOVED, x, y, 0),
        pointer(input::wire::POINTER_PRESSED, x, y, 0),
        pointer(input::wire::POINTER_RELEASED, x, y, 0),
    ];
    run(&mut ui, &state, &click[..1]);
    run(&mut ui, &state, &click[1..2]);
    assert_eq!(
        run(&mut ui, &state, &click[2..]),
        Some(Intent::AddToList { song: 1, list: 119 })
    );
    // Back up to New list… with the same panel.
    for _ in 0..40 {
        run(
            &mut ui,
            &state,
            &[
                pointer(
                    input::wire::POINTER_MOVED,
                    first.x + 20.0,
                    first.y + 40.0,
                    0,
                ),
                wheel(60.0),
            ],
        );
    }
    activate(&mut ui, Role::MenuItem, "New list…");
    assert_eq!(run(&mut ui, &state, &[]), Some(Intent::NewList(Some(1))));
    state.apply(Intent::NewList(Some(1)));
    state.apply(Intent::EditPlaylistName(name));
    run(&mut ui, &state, &[]);
    activate(&mut ui, Role::Button, "Create");
    assert_eq!(
        run(&mut ui, &state, &[]),
        Some(Intent::CreateList {
            name,
            song: Some(1)
        })
    );
    state.apply(Intent::CancelPlaylistName);

    // Sidebar list menu: secondary press, Rename prefilled, Delete behind a confirmation.
    for _ in 0..30 {
        run(
            &mut ui,
            &state,
            &[
                pointer(input::wire::POINTER_MOVED, 100.0, 450.0, 0),
                pxui::Event::pointer(input::wire::SCROLLED, 0, 0.0, 1.0),
            ],
        );
    }
    run(&mut ui, &state, &[]);
    let (_, row) = find(&ui, Role::ListItem, "Mix").unwrap();
    let (x, y) = (row.x + 10.0, row.y + 10.0);
    let secondary = [
        pointer(input::wire::POINTER_MOVED, x, y, 0),
        pointer(input::wire::POINTER_PRESSED, x, y, 1),
    ];
    run(&mut ui, &state, &secondary[..1]);
    let opened = run(&mut ui, &state, &secondary[1..]);
    assert!(matches!(opened, Some(Intent::ListMenu(7, _))), "{opened:?}");
    state.apply(opened.unwrap());
    run(&mut ui, &state, &[]);
    let route = state.route;
    activate(&mut ui, Role::MenuItem, "Add to queue");
    let queue = Intent::ListAction(7, crate::PageAction::AddToQueue);
    assert_eq!(run(&mut ui, &state, &[]), Some(queue));
    assert!(!state.apply(queue));
    assert!(state.list_menu.is_none());
    assert_eq!(state.route, route);
    state.apply(opened.unwrap());
    run(&mut ui, &state, &[]);
    activate(&mut ui, Role::MenuItem, "Rename…");
    let rename = Intent::RenameListDialog(7, Query::new("Mix").unwrap());
    assert_eq!(run(&mut ui, &state, &[]), Some(rename));
    state.apply(rename);
    run(&mut ui, &state, &[]);
    activate(&mut ui, Role::Button, "Save");
    assert_eq!(
        run(&mut ui, &state, &[]),
        Some(Intent::RenameList {
            list: 7,
            name: Query::new("Mix").unwrap()
        })
    );
    state.apply(Intent::CancelPlaylistName);
    state.apply(Intent::ListMenu(7, (300.0, 300.0)));
    run(&mut ui, &state, &[]);
    activate(&mut ui, Role::MenuItem, "Delete list");
    assert_eq!(
        run(&mut ui, &state, &[]),
        Some(Intent::ConfirmDeleteList(7))
    );
    state.apply(Intent::ConfirmDeleteList(7));
    run(&mut ui, &state, &[]);
    activate(&mut ui, Role::Button, "Cancel");
    assert_eq!(run(&mut ui, &state, &[]), Some(Intent::CloseDeleteList));
    run(&mut ui, &state, &[]);
    activate(&mut ui, Role::Button, "Delete list");
    assert_eq!(run(&mut ui, &state, &[]), Some(Intent::DeleteList(7)));
    state.apply(Intent::CloseDeleteList);

    // Drag reorder in the list route emits the new position; sorted views offer no grips.
    let slot = catalog
        .collections
        .iter()
        .position(|group| matches!(&*group.context, PlaybackContext::Playlist { id: 7, .. }))
        .unwrap();
    state.apply(Intent::Navigate(Route::Collection(slot)));
    for _ in 0..3 {
        run(&mut ui, &state, &[]);
    }
    let grips: Vec<_> = ui
        .a11y_nodes()
        .iter()
        .filter(|node| ui.a11y_name_of(node) == "Reorder track")
        .map(|node| node.rect)
        .collect();
    assert_eq!(grips.len(), 3);
    let (from, to) = (grips[0], grips[2]);
    let (x, y0, y1) = (from.x + 10.0, from.y + 10.0, to.y + to.h * 0.8);
    assert_eq!(
        run(
            &mut ui,
            &state,
            &[pointer(input::wire::POINTER_MOVED, x, y0, 0)]
        ),
        None
    );
    assert_eq!(
        run(
            &mut ui,
            &state,
            &[pointer(input::wire::POINTER_PRESSED, x, y0, 0)]
        ),
        None
    );
    // U4a.6: the grip is the list's handle; the lifted row follows the pointer and the rows it passes make room
    for y in [(y0 + y1) / 2.0, y1] {
        assert_eq!(
            run(
                &mut ui,
                &state,
                &[pointer(input::wire::POINTER_MOVED, x, y, 0)]
            ),
            None
        );
    }
    assert_eq!(run(&mut ui, &state, &[]), None);
    assert_eq!(
        run(
            &mut ui,
            &state,
            &[pointer(input::wire::POINTER_RELEASED, x, y1, 0)]
        ),
        Some(Intent::MoveListRow { from: 0, to: 2 })
    );
    // Escape during a reorder drag is the drag's (pxui puts the row back, `Ui::reordering`), never the selection's; a plain held
    // press keeps macOS button semantics, so Escape still clears the selection while it is held
    let escape = pxui::Event::key(input::wire::KEY_PRESSED, input::Key::Escape.code());
    state.apply(Intent::Select(crate::Selection::Toggle(1)));
    for events in [
        [pointer(input::wire::POINTER_PRESSED, x, y0, 0)],
        [pointer(input::wire::POINTER_MOVED, x, y1, 0)],
        [escape],
    ] {
        assert_eq!(
            run(&mut ui, &state, &events),
            None,
            "a reorder drag spends Escape"
        );
    }
    assert_eq!(
        run(
            &mut ui,
            &state,
            &[pointer(input::wire::POINTER_RELEASED, x, y1, 0)]
        ),
        None,
        "a cancelled drag moves nothing"
    );
    let title = (from.x + 200.0, from.y + from.h / 2.0);
    run(
        &mut ui,
        &state,
        &[pointer(input::wire::POINTER_PRESSED, title.0, title.1, 0)],
    );
    assert_eq!(
        run(&mut ui, &state, &[escape]),
        Some(Intent::Select(crate::Selection::Clear)),
        "a held press leaves Escape to the selection"
    );
    run(
        &mut ui,
        &state,
        &[pointer(input::wire::POINTER_RELEASED, title.0, title.1, 0)],
    );
    state.apply(Intent::Select(crate::Selection::Clear));
    state.apply(Intent::SortBy(Some((crate::browse::Sort::Title, true))));
    for _ in 0..3 {
        run(&mut ui, &state, &[]);
    }
    assert!(find(&ui, Role::Button, "Reorder track").is_none());
    state.apply(Intent::Navigate(Route::Songs));

    // Warm frames with each dialog open allocate nothing.
    for cycle in 0..8 {
        mem_sys::local_reset();
        for open in [
            Intent::NewList(None),
            Intent::ListMenu(7, (300.0, 300.0)),
            Intent::ConfirmDeleteList(7),
        ] {
            state.apply(open);
            run(&mut ui, &state, &[]);
            state.apply(Intent::CancelPlaylistName);
            state.apply(Intent::CloseListMenu);
            state.apply(Intent::CloseDeleteList);
            run(&mut ui, &state, &[]);
        }
        if cycle >= 3 {
            assert_eq!(mem_sys::local_alloc_count(), 0, "warm list dialogs");
        }
    }
}

fn titled(count: i64) -> Catalog {
    crate::tests::prepared(
        (0..count)
            .map(|id| lw_core::Song {
                id: Some(id),
                title: format!("T{id}"),
                artist: "Artist".into(),
                album: "Album".into(),
                duration: Some(60.0),
                ..Default::default()
            })
            .collect(),
    )
}

#[test]
fn multi_selection_toggles_ranges_in_sort_order_and_rebuilds_only_changed_rows() {
    use crate::Selection;
    mem_sys::set_peer(pxui::library_counter);
    let mut catalog = titled(6);
    let key = catalog.all.as_ref().unwrap().key;
    // Displayed order is T5..T0, so index ranges differ from id ranges.
    catalog.project(
        crate::browse::Request {
            commands: None,
            scope: Scope::Collection(key),
            query: Query::default(),
            sort: Sort::Title,
            ascending: false,
        },
        vec![5, 4, 3, 2, 1, 0],
    );
    let mut state = ShellState::default();
    let player = PlayerView::default();
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    // Asserts exact rebuild counts, which a verify pass inflates.
    ui.verify_views(false);
    ui.set_a11y(true);
    let mut time = 0.0;
    let mut run = |ui: &mut Ui, state: &mut ShellState, events: &[pxui::Event]| {
        time += 0.02;
        let frame = {
            let mut frame = FrameIn::new(1440.0, 872.0).time(time).reduced_motion(true);
            frame = frame.events(events);
            frame
        };
        let mut intent = None;
        mem_sys::local_reset();
        crate::testing::frame(ui, &frame, &mut |ui| {
            shell(ui, &player, 0.0, &catalog, state, &mut intent)
        })
        .unwrap();
        if let Some(intent) = intent {
            state.apply(intent);
        }
        intent
    };
    let key_event = |kind, code: u32| pxui::Event {
        kind,
        code,
        ..Default::default()
    };
    let (meta, shift) = (input::Key::Meta.code(), input::Key::Shift.code());
    let tap = |ui: &mut Ui,
               state: &mut ShellState,
               run: &mut dyn FnMut(&mut Ui, &mut ShellState, &[pxui::Event]) -> Option<Intent>,
               code: u32| {
        let intent = run(ui, state, &[key_event(input::wire::KEY_PRESSED, code)]);
        run(ui, state, &[key_event(input::wire::KEY_RELEASED, code)]);
        intent
    };
    let click =
        |ui: &mut Ui,
         state: &mut ShellState,
         run: &mut dyn FnMut(&mut Ui, &mut ShellState, &[pxui::Event]) -> Option<Intent>,
         name: &str| {
            // a pointer click (the list reads Command and Shift held at the press, as AppKit does)
            let rect = ui
                .a11y_nodes()
                .iter()
                .find(|n| n.is_role(Role::ListItem) && ui.a11y_name_of(n) == name)
                .unwrap()
                .rect;
            let at = |kind| {
                pxui::Event::pointer(
                    kind,
                    0,
                    (rect.x + rect.w / 2.0) as f64,
                    (rect.y + rect.h / 2.0) as f64,
                )
            };
            run(ui, state, &[at(input::wire::POINTER_MOVED)]);
            run(ui, state, &[at(input::wire::POINTER_PRESSED)]);
            run(ui, state, &[at(input::wire::POINTER_RELEASED)])
        };
    let ids = |state: &ShellState| state.selected_song_ids(&catalog).collect::<Vec<_>>();
    run(&mut ui, &mut state, &[]);
    run(&mut ui, &mut state, &[]);

    // Plain click selects one row; no row's content rebuilds (U4a.6: the row body draws the selection from the list's state).
    assert_eq!(
        click(&mut ui, &mut state, &mut run, "T4"),
        Some(Intent::Selected(1))
    );
    assert_eq!(ids(&state), [4]);
    run(&mut ui, &mut state, &[]);
    assert_eq!(
        ui.rebuilt_named("song-visual"),
        0,
        "a selection rebuilds no row content"
    );
    run(&mut ui, &mut state, &[]);
    assert_eq!(
        mem_sys::local_alloc_count(),
        0,
        "warm frame with a selection"
    );

    // Cmd-click toggles on and off.
    run(
        &mut ui,
        &mut state,
        &[key_event(input::wire::KEY_PRESSED, meta)],
    );
    assert_eq!(
        click(&mut ui, &mut state, &mut run, "T1"),
        Some(Intent::Selected(4))
    );
    assert_eq!(ids(&state), [4, 1]);
    run(&mut ui, &mut state, &[]);
    assert_eq!(ui.rebuilt_named("song-visual"), 0);
    click(&mut ui, &mut state, &mut run, "T1");
    assert_eq!(ids(&state), [4]);
    run(
        &mut ui,
        &mut state,
        &[key_event(input::wire::KEY_RELEASED, meta)],
    );

    click(&mut ui, &mut state, &mut run, "T4");
    // Shift-click spans anchor (T4) to the target in the displayed order: T4, T3, T2.
    run(
        &mut ui,
        &mut state,
        &[key_event(input::wire::KEY_PRESSED, shift)],
    );
    click(&mut ui, &mut state, &mut run, "T2");
    run(
        &mut ui,
        &mut state,
        &[key_event(input::wire::KEY_RELEASED, shift)],
    );
    assert_eq!(ids(&state), [4, 3, 2]);

    // Shift+Down extends by one displayed row; plain Up moves a single selection.
    run(
        &mut ui,
        &mut state,
        &[key_event(input::wire::KEY_PRESSED, shift)],
    );
    tap(&mut ui, &mut state, &mut run, input::Key::ArrowDown.code());
    run(
        &mut ui,
        &mut state,
        &[key_event(input::wire::KEY_RELEASED, shift)],
    );
    assert_eq!(ids(&state), [4, 3, 2, 1]);
    tap(&mut ui, &mut state, &mut run, input::Key::ArrowUp.code());
    assert_eq!(ids(&state), [2]);
    assert_eq!(state.selected, Some(3));

    // Selection survives scrolling away and back; Cmd-A selects the collection; Esc clears.
    run(
        &mut ui,
        &mut state,
        &[key_event(input::wire::KEY_PRESSED, meta)],
    );
    // the focused list selects every row itself (U4a.6), naming its keyboard row
    assert_eq!(
        tap(&mut ui, &mut state, &mut run, 'a' as u32),
        Some(Intent::Selected(3))
    );
    run(
        &mut ui,
        &mut state,
        &[key_event(input::wire::KEY_RELEASED, meta)],
    );
    assert_eq!(ids(&state), [5, 4, 3, 2, 1, 0]);
    state.apply(Intent::Select(Selection::Toggle(0)));
    for _ in 0..3 {
        run(&mut ui, &mut state, &[]);
    }
    assert_eq!(mem_sys::local_alloc_count(), 0);
    assert_eq!(ids(&state), [4, 3, 2, 1, 0]);
    // the focused list's Return plays the whole selection; its Escape clears it (the list reports the change)
    assert_eq!(
        tap(&mut ui, &mut state, &mut run, input::Key::Enter.code()),
        Some(Intent::PlaySelection)
    );
    assert_eq!(
        tap(&mut ui, &mut state, &mut run, input::Key::Escape.code()),
        Some(Intent::Select(Selection::Clear))
    );
    assert!(ids(&state).is_empty());
}

#[test]
fn select_all_is_a_no_op_while_find_is_focused() {
    mem_sys::set_peer(pxui::library_counter);
    let mut catalog = titled(3);
    catalog.project(
        crate::browse::Request {
            commands: None,
            scope: Scope::Find,
            query: Query::default(),
            sort: Sort::Original,
            ascending: true,
        },
        vec![0, 1, 2],
    );
    let mut state = ShellState::default();
    state.apply(Intent::Navigate(Route::Find));
    let player = PlayerView::default();
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let mut time = 0.0;
    let mut run = |ui: &mut Ui, events: &[pxui::Event]| {
        time += 0.02;
        let frame = {
            let mut frame = FrameIn::new(1440.0, 872.0).time(time);
            frame = frame.events(events);
            frame
        };
        let mut intent = None;
        crate::testing::frame(ui, &frame, &mut |ui| {
            shell(ui, &player, 0.0, &catalog, &state, &mut intent)
        })
        .unwrap();
        intent
    };
    run(&mut ui, &[]);
    run(&mut ui, &[]);
    let field = ui
        .a11y_nodes()
        .iter()
        .find(|node| node.is_role(Role::TextField))
        .unwrap()
        .rect;
    let at = |kind| pxui::Event {
        kind,
        x: f64::from(field.x + field.w * 0.8),
        y: f64::from(field.y + field.h * 0.5),
        ..Default::default()
    };
    run(
        &mut ui,
        &[
            at(input::wire::POINTER_MOVED),
            at(input::wire::POINTER_PRESSED),
            at(input::wire::POINTER_RELEASED),
        ],
    );
    assert!(ui.text_input_focused());
    let key = |code: u32| pxui::Event {
        kind: input::wire::KEY_PRESSED,
        code,
        ..Default::default()
    };
    run(&mut ui, &[key(input::Key::Meta.code())]);
    assert_eq!(run(&mut ui, &[key('a' as u32)]), None);
}

#[test]
fn onboarding_and_route_empty_states_show_their_text_without_warm_allocations() {
    use lw_core::context::PlaybackContext;
    mem_sys::set_peer(pxui::library_counter);
    let mut empty = titled(0);
    std::sync::Arc::make_mut(&mut empty.library).set_source_count(0);
    let mut sourced = titled(0);
    std::sync::Arc::make_mut(&mut sourced.library).set_source_count(1);
    let mut filled = titled(2);
    filled.add_collection(
        "Quiet",
        Vec::new(),
        PlaybackContext::Playlist {
            id: 9,
            name: "Quiet".into(),
        },
    );
    filled.prepare_tables(&crate::test_table_styles()).unwrap();
    let list = filled
        .collections
        .iter()
        .position(|group| matches!(&*group.context, PlaybackContext::Playlist { id: 9, .. }))
        .unwrap();
    let folders = crate::files::Snapshot {
        account: Some(1),
        ..Default::default()
    };
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let time = std::cell::Cell::new(0.0);
    // Renders three warm frames; the last must not allocate. Returns the accessibility strings.
    let show = |ui: &mut Ui, catalog: &Catalog, state: &ShellState, player: &PlayerView<'_>| {
        let mut intent = None;
        for cycle in 0..4 {
            time.set(time.get() + 0.02);
            mem_sys::local_reset();
            crate::testing::frame(
                ui,
                &FrameIn::new(1440.0, 872.0)
                    .time(time.get())
                    .environment(pxui::Environment::new([59.0, 0.0, 34.0, 0.0]))
                    .reduced_motion(true),
                &mut |ui| shell(ui, player, 0.0, catalog, state, &mut intent),
            )
            .unwrap();
            if cycle == 3 {
                assert_eq!(mem_sys::local_alloc_count(), 0, "warm empty state");
            }
        }
        (ui.a11y_nodes().iter())
            .map(|node| ui.a11y_name_of(node).to_string())
            .collect::<Vec<_>>()
    };
    let has = |names: &[String], text: &str| names.iter().any(|name| name == text);
    let player = PlayerView::default();
    let mut state = ShellState::default();

    // No sources and no songs: onboarding with its three steps; unloaded sources never show it.
    let names = show(&mut ui, &empty, &state, &player);
    let counter = ui
        .a11y_nodes()
        .iter()
        .find(|node| ui.a11y_name_of(node) == "0 songs so far")
        .unwrap();
    assert!(
        counter.rect.y >= 59.0,
        "onboarding counter clears the safe area: {}",
        counter.rect.y
    );
    for text in [
        "Choose a folder",
        "Pick some files",
        "Explore the library",
        "0 songs so far",
        "Google Drive not in the list?",
        "Point it at a folder.",
        "Add a server",
        "Your files stay where they are. Nothing is uploaded.",
    ] {
        assert!(has(&names, text), "onboarding: {text}");
    }
    assert!(!has(
        &show(&mut ui, &titled(0), &state, &player),
        "Choose a folder"
    ));
    // Its primary action is the add-folder flow, shortcut and button alike.
    show(&mut ui, &empty, &state, &player);
    let button = ui
        .a11y_nodes()
        .iter()
        .find(|node| node.is_role(Role::Button) && ui.a11y_name_of(node) == "Choose a folder")
        .unwrap()
        .id;
    ui.inject_a11y(&[pxui::A11yAction {
        id: button,
        action_code: 1,
        ..Default::default()
    }]);
    let mut intent = None;
    crate::testing::frame(
        &mut ui,
        &FrameIn::new(1440.0, 872.0).time(9.0).reduced_motion(true),
        &mut |ui| shell(ui, &player, 0.0, &empty, &state, &mut intent),
    )
    .unwrap();
    assert_eq!(intent, Some(Intent::ChooseFolder));
    // The other actions and the Drive disclosure (collapsed until pressed).
    let press = |ui: &mut Ui, name: &str, time: f64| {
        show(ui, &empty, &ShellState::default(), &player);
        let id = (ui.a11y_nodes().iter())
            // the Drive disclosure's header is the widget's expandable heading
            .find(|node| {
                (node.is_role(Role::Button) || node.is_role(Role::Heading))
                    && ui.a11y_name_of(node) == name
            })
            .unwrap()
            .id;
        ui.inject_a11y(&[pxui::A11yAction {
            id,
            action_code: 1,
            ..Default::default()
        }]);
        let mut intent = None;
        let frame = FrameIn::new(1440.0, 872.0).time(time).reduced_motion(true);
        crate::testing::frame(ui, &frame, &mut |ui| {
            shell(
                ui,
                &player,
                0.0,
                &empty,
                &ShellState::default(),
                &mut intent,
            )
        })
        .unwrap();
        intent
    };
    assert_eq!(
        press(&mut ui, "Pick some files", 10.0),
        Some(Intent::ChooseAudio)
    );
    assert_eq!(
        press(&mut ui, "Explore the library", 11.0),
        Some(Intent::Navigate(Route::Albums))
    );
    assert_eq!(
        press(&mut ui, "Add a server", 11.5),
        Some(Intent::ShowAddServer)
    );
    let help = super::super::onboarding::DRIVE_HELP;
    assert!(!has(&show(&mut ui, &empty, &state, &player), help));
    assert_eq!(press(&mut ui, "Google Drive not in the list?", 12.0), None);
    assert!(has(&show(&mut ui, &empty, &state, &player), help));
    // The persisted `lwDidStart` flag suppresses onboarding for an empty library; a library that
    // gained a source asks once for the flag to be saved.
    let started = PlayerView {
        settings: lw_core::preferences::Settings {
            did_start: true,
            ..Default::default()
        },
        ..Default::default()
    };
    assert!(!has(
        &show(&mut ui, &empty, &state, &started),
        "Choose a folder"
    ));
    let mut intent = None;
    let frame = FrameIn::new(1440.0, 872.0).time(13.0).reduced_motion(true);
    crate::testing::frame(&mut ui, &frame, &mut |ui| {
        shell(ui, &player, 0.0, &sourced, &state, &mut intent)
    })
    .unwrap();
    assert_eq!(
        intent,
        Some(Intent::Setting(lw_core::preferences::Change::DidStart))
    );
    // Exploring leaves onboarding.
    state.apply(Intent::Navigate(Route::Albums));
    assert!(!has(
        &show(&mut ui, &empty, &state, &player),
        "Choose a folder"
    ));

    // A source without songs gets the library message on Songs, Albums and Artists.
    for route in [Route::Songs, Route::Albums, Route::Artists] {
        state.apply(Intent::Navigate(route));
        let names = show(&mut ui, &sourced, &state, &player);
        assert!(has(&names, onboarding::LIBRARY_EMPTY), "{route:?}");
    }
    // Find without a query offers its listening or shuffle suggestions.
    let find = &mut state;
    find.apply(Intent::Navigate(Route::Find));
    let request = find.request(&filled).unwrap();
    filled.project(request, Vec::new());
    assert!(has(
        &show(&mut ui, &filled, &*find, &player),
        "Shuffle everything"
    ));
    let lists = &mut state;
    lists.apply(Intent::Navigate(Route::Collection(list)));
    assert!(has(
        &show(&mut ui, &filled, &*lists, &player),
        "No songs here yet."
    ));
    // Queue and Files.
    let queue = &mut state;
    queue.apply(Intent::ShowQueue);
    filled.queue = Some(std::sync::Arc::new(crate::queue::Snapshot::new(
        1,
        std::sync::Arc::from([]),
        None,
        std::sync::Arc::new(PlaybackContext::Library),
        false,
    )));
    assert!(has(
        &show(&mut ui, &filled, &*queue, &player),
        "Queue is empty."
    ));
    let files = &mut state;
    files.apply(Intent::CloseQueue);
    files.apply(Intent::Navigate(Route::Files));
    let names = show(
        &mut ui,
        &filled,
        &*files,
        &PlayerView {
            files: Some(&folders),
            ..Default::default()
        },
    );
    assert!(has(&names, "Point it at a folder."));
}

#[test]
fn song_drag_carries_row_or_selection_and_drops_on_lists_and_up_next() {
    use lw_core::{context::PlaybackContext, queue::Entry};
    use std::{cell::Cell, sync::Arc};
    mem_sys::set_peer(pxui::library_counter);
    let mut catalog = titled(4);
    catalog.add_collection(
        "Mix",
        vec![0],
        PlaybackContext::Playlist {
            id: 7,
            name: String::new(),
        },
    );
    catalog.queue = Some(Arc::new(crate::queue::Snapshot::new(
        1,
        (1..=3).map(|id| Entry { id, song_id: 0 }).collect(),
        Some(0),
        Arc::new(PlaybackContext::Library),
        false,
    )));
    let player = PlayerView {
        initialized: true,
        title: "T0",
        duration: 60_000.0,
        ..Default::default()
    };
    let mut state = ShellState::default();
    state.apply(Intent::Navigate(Route::Songs));
    state.apply(Intent::Select(crate::Selection::Toggle(1)));
    state.apply(Intent::Select(crate::Selection::Toggle(3)));
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let mut time = 0.0;
    let damage = Cell::new([0.0f32; 4]);
    let mut run = |ui: &mut Ui, events: &[pxui::Event]| {
        time += 0.02;
        let frame = {
            let mut frame = FrameIn::new(1440.0, 872.0).time(time).reduced_motion(true);
            frame = frame.events(events);
            frame
        };
        let mut intent = None;
        mem_sys::local_reset();
        let out = crate::testing::frame(ui, &frame, &mut |ui| {
            shell(ui, &player, 0.0, &catalog, &state, &mut intent)
        })
        .unwrap();
        damage.set(if out.has_damage != 0 {
            out.damage
        } else {
            [0.0; 4]
        });
        intent
    };
    let find = |ui: &Ui, role: Role, name: &str| {
        ui.a11y_nodes()
            .iter()
            .find(|node| node.is_role(role) && ui.a11y_name_of(node) == name)
            .map(|node| node.rect)
            .unwrap_or_else(|| panic!("no {name}"))
    };
    let pointer = |kind, x: f32, y: f32| pxui::Event {
        kind,
        x: f64::from(x),
        y: f64::from(y),
        ..Default::default()
    };
    for _ in 0..3 {
        run(&mut ui, &[]);
    }
    let touches = |rect: Rect, damage: [f32; 4]| {
        damage[2] > 0.0
            && damage[0] < rect.x + rect.w
            && damage[0] + damage[2] > rect.x
            && damage[1] < rect.y + rect.h
            && damage[1] + damage[3] > rect.y
    };
    let centre = |rect: Rect| (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
    // Drag from the title, leaving the independent artist and album links clickable.
    macro_rules! drag {
        ($row:expr, $target:expr, $end:expr) => {{
            let (x, y) = centre(find(&ui, Role::Label, $row));
            let (tx, ty) = centre($target);
            run(&mut ui, &[pointer(input::wire::POINTER_MOVED, x, y)]);
            run(&mut ui, &[pointer(input::wire::POINTER_PRESSED, x, y)]);
            run(&mut ui, &[pointer(input::wire::POINTER_MOVED, x, y + 8.0)]);
            let kind = ui.carrying().map(|p| p.kind.to_owned());
            damage.set([0.0; 4]);
            run(&mut ui, &[pointer(input::wire::POINTER_MOVED, tx, ty)]);
            let mut repainted = touches($target, damage.get());
            run(&mut ui, &[]);
            repainted |= touches($target, damage.get());
            let intent = match $end {
                "drop" => run(&mut ui, &[pointer(input::wire::POINTER_RELEASED, tx, ty)]),
                _ => {
                    run(
                        &mut ui,
                        &[pxui::Event::key(
                            input::wire::KEY_PRESSED,
                            input::Key::Escape.code(),
                        )],
                    );
                    assert!(ui.carrying().is_none(), "Esc cancels the carry");
                    run(&mut ui, &[pointer(input::wire::POINTER_RELEASED, tx, ty)])
                }
            };
            run(&mut ui, &[]);
            (kind, repainted, intent)
        }};
    }
    let mix = find(&ui, Role::ListItem, "Mix");
    let up_next = find(&ui, Role::List, "Up next queue");
    // An unselected row carries just itself.
    let (kind, repainted, intent) = drag!("T2", mix, "drop");
    assert_eq!(kind.as_deref(), Some("localwave.song:2"));
    assert!(repainted, "hovered list repaints");
    assert_eq!(intent, Some(Intent::AddToList { song: 2, list: 7 }));
    // A selected row carries the id the drop resolves against the whole selection.
    let (kind, repainted, intent) = drag!("T1", up_next, "drop");
    assert_eq!(kind.as_deref(), Some("localwave.song:1"));
    assert!(repainted, "hovered Up next repaints");
    assert_eq!(intent, Some(Intent::AppendSong(1)));
    // Esc cancels; dropping on a library row does nothing.
    let (_, _, intent) = drag!("T2", mix, "esc");
    assert_eq!(intent, None);
    let t0 = find(&ui, Role::ListItem, "T0");
    let (_, _, intent) = drag!("T2", t0, "drop");
    assert_eq!(intent, None);
    // A carried song lights a playlist row it is over, never a smart list (only playlists take a song).
    // the lit fill is the sidebar row under the menu's 2-point spacing its list row carries
    let lit = |ui: &Ui, rect: Rect| {
        ui.layers().flat_map(|l| l.instances.iter()).any(|i| {
            i.color == [0xD3, 0xD3, 0xD3, 255]
                && i.rect[0] == rect.x
                && i.rect[2] == rect.x + rect.w
                && i.rect[1] >= rect.y - 0.5
                && i.rect[3] <= rect.y + rect.h + 2.5
                && i.rect[3] - i.rect[1] > 20.0
        })
    };
    let favorites = find(&ui, Role::ListItem, "Favorites");
    let (x, y) = centre(find(&ui, Role::Label, "T2"));
    run(&mut ui, &[pointer(input::wire::POINTER_MOVED, x, y)]);
    run(&mut ui, &[pointer(input::wire::POINTER_PRESSED, x, y)]);
    run(&mut ui, &[pointer(input::wire::POINTER_MOVED, x, y + 8.0)]);
    for (target, lights) in [(favorites, false), (mix, true)] {
        let (tx, ty) = centre(target);
        run(&mut ui, &[pointer(input::wire::POINTER_MOVED, tx, ty)]);
        run(&mut ui, &[]);
        let fills: Vec<_> = ui
            .layers()
            .flat_map(|l| l.instances.iter())
            .filter(|i| i.color == [0xD3, 0xD3, 0xD3, 255])
            .map(|i| i.rect)
            .collect();
        assert_eq!(
            lit(&ui, target),
            lights,
            "a song over {target:?} lights it: {lights} {fills:?}"
        );
    }
    run(
        &mut ui,
        &[pxui::Event::key(
            input::wire::KEY_PRESSED,
            input::Key::Escape.code(),
        )],
    );
    run(&mut ui, &[pointer(input::wire::POINTER_RELEASED, x, y)]);
    run(&mut ui, &[]);
    // Warm frames during a drag allocate nothing.
    let (x, y) = centre(find(&ui, Role::Label, "T2"));
    run(&mut ui, &[pointer(input::wire::POINTER_PRESSED, x, y)]);
    run(&mut ui, &[pointer(input::wire::POINTER_MOVED, x, y + 8.0)]);
    let (mx, my) = centre(up_next);
    run(&mut ui, &[pointer(input::wire::POINTER_MOVED, mx, my)]);
    for _ in 0..4 {
        run(&mut ui, &[]);
        assert_eq!(mem_sys::local_alloc_count(), 0, "warm frame during a drag");
    }
    ui.verify_views(false);
    run(&mut ui, &[]);
    assert_eq!(
        ui.rebuilt_named("now-bottom"),
        0,
        "a stationary song carry keeps the queue rows"
    );
}

#[test]
fn metadata_editor_opens_prefilled_saves_edited_fields_and_delete_confirms_without_allocations() {
    mem_sys::set_peer(pxui::library_counter);
    let catalog = crate::tests::prepared(vec![lw_core::Song {
        id: Some(1),
        title: "Quiet lights".into(),
        artist: "The National".into(),
        album: "A midnight album".into(),
        album_artist: "Various".into(),
        release_year: Some(2010),
        track_number: Some(3),
        ..Default::default()
    }]);
    let all = catalog.all.as_ref().unwrap().key;
    let player = PlayerView::default();
    let mut state = ShellState::default();
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let mut time = 0.0;
    let mut run = |ui: &mut Ui, state: &ShellState| {
        time += 0.02;
        let frame = FrameIn::new(1440.0, 872.0).time(time).reduced_motion(true);
        let mut intent = None;
        crate::testing::frame(ui, &frame, &mut |ui| {
            shell(ui, &player, 0.0, &catalog, state, &mut intent)
        })
        .unwrap();
        intent
    };
    let activate = |ui: &mut Ui, role: Role, name: &str| {
        let id = ui
            .a11y_nodes()
            .iter()
            .find(|node| node.is_role(role) && ui.a11y_name_of(node) == name)
            .unwrap_or_else(|| panic!("no {name}"))
            .id;
        ui.inject_a11y(&[pxui::A11yAction {
            id,
            action_code: 1,
            ..Default::default()
        }]);
    };
    let q = |text: &str| Query::new(text).unwrap();
    run(&mut ui, &state);
    state.apply(Intent::SongMenu(0, 1, all, (500.0, 200.0)));
    run(&mut ui, &state);
    activate(&mut ui, Role::MenuItem, "Edit info…");
    let opened = run(&mut ui, &state);
    let prefilled = crate::MetadataEdit {
        song: 1,
        title: q("Quiet lights"),
        artist: q("The National"),
        album: q("A midnight album"),
        album_artist: q("Various"),
        year: q("2010"),
        track: q("3"),
    };
    assert_eq!(opened, Some(Intent::OpenMetadata(prefilled)));
    state.apply(opened.unwrap());
    run(&mut ui, &state);
    run(&mut ui, &state); // the tall sheet settles to its centred position
    activate(&mut ui, Role::Button, "Cancel");
    assert_eq!(
        run(&mut ui, &state),
        Some(Intent::CloseMetadata),
        "Cancel emits no save"
    );
    state.apply(Intent::CloseMetadata);
    run(&mut ui, &state);

    // Save carries the edited fields; invalid numbers or a blank title refuse it.
    state.apply(Intent::OpenMetadata(prefilled));
    state.apply(Intent::MetadataField(0, q("Brand new")));
    state.apply(Intent::MetadataField(4, q("1999")));
    run(&mut ui, &state);
    activate(&mut ui, Role::Button, "Save");
    assert_eq!(
        run(&mut ui, &state),
        Some(Intent::SaveMetadata(crate::MetadataEdit {
            title: q("Brand new"),
            year: q("1999"),
            ..prefilled
        }))
    );
    for (field, text) in [(4, "20x0"), (5, "10000"), (0, "  ")] {
        state.apply(Intent::OpenMetadata(prefilled));
        state.apply(Intent::MetadataField(field, q(text)));
        run(&mut ui, &state);
        activate(&mut ui, Role::Button, "Save");
        assert_eq!(run(&mut ui, &state), None, "{text:?}");
    }
    state.apply(Intent::CloseMetadata);

    // Delete asks first; only the confirmation emits the command.
    state.apply(Intent::SongMenu(0, 1, all, (500.0, 200.0)));
    run(&mut ui, &state);
    activate(&mut ui, Role::MenuItem, "Delete…");
    assert_eq!(run(&mut ui, &state), Some(Intent::ConfirmDeleteSong(1)));
    state.apply(Intent::ConfirmDeleteSong(1));
    run(&mut ui, &state);
    activate(&mut ui, Role::Button, "Cancel");
    assert_eq!(run(&mut ui, &state), Some(Intent::CloseDeleteSong));
    run(&mut ui, &state);
    activate(&mut ui, Role::Button, "Delete song");
    assert_eq!(run(&mut ui, &state), Some(Intent::DeleteSong(1)));
    state.apply(Intent::CloseDeleteSong);

    for cycle in 0..8 {
        mem_sys::local_reset();
        for open in [
            Intent::OpenMetadata(prefilled),
            Intent::ConfirmDeleteSong(1),
        ] {
            state.apply(open);
            run(&mut ui, &state);
            state.apply(Intent::CloseMetadata);
            state.apply(Intent::CloseDeleteSong);
            run(&mut ui, &state);
        }
        if cycle >= 3 {
            assert_eq!(
                mem_sys::local_alloc_count(),
                0,
                "warm editor and delete dialogs"
            );
        }
    }
}

#[test]
fn arrow_selection_past_the_bottom_edge_scrolls_by_one_row_without_warm_allocations() {
    mem_sys::set_peer(pxui::library_counter);
    let catalog = titled(100);
    let mut state = ShellState::default();
    let player = PlayerView::default();
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let mut time = 0.0;
    let mut run = |ui: &mut Ui, state: &mut ShellState, events: &[pxui::Event]| {
        time += 0.02;
        let frame = {
            let mut frame = FrameIn::new(1440.0, 872.0).time(time).reduced_motion(true);
            frame = frame.events(events);
            frame
        };
        let mut intent = None;
        mem_sys::local_reset();
        crate::testing::frame(ui, &frame, &mut |ui| {
            shell(ui, &player, 0.0, &catalog, state, &mut intent)
        })
        .unwrap();
        if let Some(intent) = intent {
            state.apply(intent);
        }
    };
    let key = |kind, code: u32| pxui::Event {
        kind,
        code,
        ..Default::default()
    };
    let top_of = |ui: &Ui, row: usize| {
        let name = format!("T{row}");
        ui.a11y_nodes()
            .iter()
            .find(|n| n.is_role(Role::ListItem) && ui.a11y_name_of(n) == name)
            .map(|n| n.rect.y)
    };
    run(&mut ui, &mut state, &[]);
    run(&mut ui, &mut state, &[]);
    state.apply(Intent::Select(crate::Selection::Toggle(0)));
    let down = input::Key::ArrowDown.code();
    let mut tops = Vec::new();
    for row in 1..40 {
        run(&mut ui, &mut state, &[key(input::wire::KEY_PRESSED, down)]);
        run(&mut ui, &mut state, &[key(input::wire::KEY_RELEASED, down)]);
        run(&mut ui, &mut state, &[]);
        run(&mut ui, &mut state, &[]);
        assert_eq!(mem_sys::local_alloc_count(), 0, "warm frame at row {row}");
        assert_eq!(state.selected, Some(row));
        tops.push(top_of(&ui, row).unwrap_or_else(|| panic!("row {row} is not on screen")));
    }
    // The cursor walks down one row height per press, then stays at the bottom edge while the list scrolls.
    let last = *tops.last().unwrap();
    assert!(
        last + 38.0 <= 872.0 && tops[..10].windows(2).all(|w| w[1] == w[0] + 38.0),
        "{tops:?}"
    );
    assert!(tops[20..].iter().all(|&y| y == last), "{tops:?}");

    // Arrowing back up keeps the cursor row visible too, without moving the list while it is inside.
    for _ in 0..39 {
        run(
            &mut ui,
            &mut state,
            &[key(input::wire::KEY_PRESSED, input::Key::ArrowUp.code())],
        );
        run(
            &mut ui,
            &mut state,
            &[key(input::wire::KEY_RELEASED, input::Key::ArrowUp.code())],
        );
        run(&mut ui, &mut state, &[]);
        run(&mut ui, &mut state, &[]);
    }
    assert_eq!(state.selected, Some(0));
    assert!(
        top_of(&ui, 0).is_some_and(|y| y >= 0.0),
        "row 0 visible after ArrowUp"
    );
}

/// The host repaints only the frame's damage, so it must cover every row a scroll moved: a row left out keeps its old text on
/// screen while its separately damaged On-device mark follows the scroll.
#[test]
fn scrolled_song_rows_keep_their_cells_and_are_all_repainted() {
    let mut catalog = crate::tests::prepared(
        (0..120)
            .map(|id| lw_core::Song {
                id: Some(id),
                title: format!("Track {id:03}"),
                source_availability: Some(if id % 9 == 3 {
                    lw_core::FileAvailability::InCloud
                } else {
                    lw_core::FileAvailability::OnDevice
                }),
                ..Default::default()
            })
            .collect(),
    );
    // a sidebar list, as in the report: the songs list keeps its rows between frames
    catalog.add_collection(
        "On this device now",
        (0..120).collect(),
        lw_core::context::PlaybackContext::Automatic("Offline".into()),
    );
    catalog.prepare_tables(&crate::test_table_styles()).unwrap();
    let mut state = ShellState::default();
    state.apply(Intent::Navigate(Route::Collection(
        catalog.collections.len() - 1,
    )));
    let player = PlayerView {
        initialized: true,
        playing: true,
        current_id: Some(12),
        duration: 200.0,
        ..PlayerView::default()
    };
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    // as in the app: unchanged views are kept, not rebuilt to check them
    ui.verify_views(false);
    let mut time = 0.0;
    let mut frame = |ui: &mut Ui, scroll: f64| {
        time += 1.0 / 60.0;
        let events = [
            pxui::Event::pointer(input::wire::POINTER_MOVED, 0, 650.0, 400.0),
            pxui::Event::pointer(input::wire::SCROLLED, 0, 0.0, scroll),
        ];
        let input = FrameIn::new(1440.0, 872.0)
            .scale(2.0)
            .time(time)
            .reduced_motion(true)
            .events(&events[..]);
        crate::testing::frame(ui, &input, &mut |ui| {
            shell(ui, &player, 0.0, &catalog, &state, &mut None)
        })
        .unwrap();
        let damage = ui.damage_list();
        for layer in 0..ui.layer_count() {
            ui.drawn(layer);
        }
        damage
    };
    for _ in 0..3 {
        frame(&mut ui, 0.0);
    }
    let mut last = [f32::NAN; 120];
    let mut checked = 0;
    // fractional and multi-row deltas, both ways
    for (step, scroll) in [
        -0.3, -0.7, -2.5, -9.0, -23.0, -0.45, -4.0, 6.5, -17.0, 31.0, -0.1,
    ]
    .into_iter()
    .cycle()
    .take(66)
    .enumerate()
    {
        let damage = frame(&mut ui, scroll);
        let covered = |x: f32, y: f32| {
            damage.full != 0
                || damage.rects[..usize::from(damage.count)]
                    .iter()
                    .any(|&[l, t, w, h]| x >= l && x <= l + w && y >= t && y <= t + h)
        };
        let nodes = ui.a11y_nodes();
        for row in nodes.iter().filter(|node| node.is_role(Role::ListItem)) {
            let name = ui.a11y_name_of(row);
            let Some(id) = name
                .strip_prefix("Track ")
                .and_then(|n| n.parse::<usize>().ok())
            else {
                continue;
            };
            // rows wholly between the pinned heading and the transport bar
            if row.rect.y < 200.0 || row.rect.y + row.rect.h > 760.0 {
                continue;
            }
            let number = (id + 1).to_string();
            // the playing row shows the equalizer where its number was
            let cells = [(name, 9.2), (number.as_str(), 10.2)];
            for &(cell, y) in &cells[..if id == 12 { 1 } else { 2 }] {
                let label = nodes
                    .iter()
                    .find(|node| {
                        node.is_role(Role::Label)
                            && node.rect.x >= row.rect.x
                            && ui.a11y_name_of(node) == cell
                    })
                    .unwrap_or_else(|| panic!("step {step}: row {name} lost its cell {cell}"));
                assert!(
                    (label.rect.y - row.rect.y - y).abs() < 0.01,
                    "step {step}: {cell} strays from row {name}: {:?} in {:?}",
                    label.rect,
                    row.rect
                );
                if last[id] != row.rect.y {
                    assert!(
                        covered(label.rect.x + 1.0, label.rect.y + label.rect.h * 0.5),
                        "step {step} (scroll {scroll}): row {name} moved {} -> {} but its cell {cell} is not repainted: {:?} full={} {:?}",
                        last[id],
                        row.rect.y,
                        label.rect,
                        damage.full,
                        &damage.rects[..usize::from(damage.count)]
                    );
                    checked += 1;
                }
            }
            last[id] = row.rect.y;
        }
    }
    assert!(checked > 500, "the scroll moved rows: {checked}");
}

#[test]
fn onboarding_places_the_folder_key_below_the_steps_in_portrait_and_scrolls_clear_of_landscape_safe_areas()
 {
    let mut empty = titled(0);
    std::sync::Arc::make_mut(&mut empty.library).set_source_count(0);
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let state = ShellState::default();
    let player = PlayerView::default();
    let clock = std::cell::Cell::new(0.0);
    let frame = |ui: &mut Ui, (w, h): (f32, f32), safe: [f32; 4], events: &[pxui::Event]| {
        for cycle in 0..3 {
            clock.set(clock.get() + 0.016);
            crate::testing::frame(
                ui,
                &FrameIn::new(w, h)
                    .time(clock.get())
                    .environment(pxui::Environment::new(safe))
                    .reduced_motion(true)
                    .events(if cycle == 0 { events } else { &[] }),
                &mut |ui| shell(ui, &player, 0.0, &empty, &state, &mut None),
            )
            .unwrap();
        }
    };
    let rect = |ui: &Ui, name: &str| {
        ui.a11y_nodes()
            .iter()
            .find(|node| {
                ui.a11y_name_of(node) == name
                    && (name != "Choose a folder" || node.is_role(Role::Button))
            })
            .unwrap_or_else(|| panic!("{name}"))
            .rect
    };
    // iPhone 16 Pro portrait: the key follows the folder examples.
    frame(&mut ui, (402.0, 874.0), [59.0, 0.0, 34.0, 0.0], &[]);
    let choose = rect(&ui, "Choose a folder");
    assert_eq!(
        (choose.x, choose.y, choose.w, choose.h),
        (16.0, 567.0, 370.0, 52.0),
        "the folder key spans the padded column"
    );
    // Landscape with the sensor housing on the left: clear of it and of the home indicator, and scrollable.
    frame(&mut ui, (874.0, 402.0), [0.0, 62.0, 21.0, 62.0], &[]);
    let counter = rect(&ui, "0 songs so far");
    assert!(
        counter.x >= 62.0 + 16.0,
        "clear of the sensor housing: {counter:?}"
    );
    let choose = rect(&ui, "Choose a folder");
    assert!(
        choose.x >= 62.0 + 16.0 && choose.x + choose.w <= 874.0 - 62.0 - 16.0 + 0.5,
        "{choose:?}"
    );
    assert!(
        choose.y > 402.0,
        "below the landscape window until scrolled: {choose:?}"
    );
    // A finger drags the page up (a phone has no wheel).
    for (phase, y) in [
        (0u32, 240.0f64),
        (1, 220.0),
        (1, 180.0),
        (1, 120.0),
        (1, 40.0),
        (2, 40.0),
    ] {
        let touch = pxui::Touch::new(u64::MAX, 3, [437.0, y], clock.get() + 0.016, 1.0, phase);
        let event = pxui::Event {
            kind: pxui::Event::TOUCH,
            text: pxui::Str {
                ptr: (&touch as *const pxui::Touch).cast(),
                len: core::mem::size_of::<pxui::Touch>(),
            },
            ..Default::default()
        };
        frame(&mut ui, (874.0, 402.0), [0.0, 62.0, 21.0, 62.0], &[event]);
    }
    for _ in 0..30 {
        frame(&mut ui, (874.0, 402.0), [0.0, 62.0, 21.0, 62.0], &[]);
    }
    let dragged = rect(&ui, "Choose a folder");
    assert!(
        dragged.y < choose.y - 100.0,
        "a finger scrolls the page: {choose:?} -> {dragged:?}"
    );
    for _ in 0..60 {
        let wheel = [
            pxui::Event::pointer(pxui::Event::POINTER_MOVED, 0, 437.0, 200.0),
            pxui::Event::pointer(pxui::Event::SCROLLED, 0, 0.0, -10.0),
        ];
        frame(&mut ui, (874.0, 402.0), [0.0, 62.0, 21.0, 62.0], &wheel);
    }
    let last = rect(&ui, "Google Drive not in the list?");
    assert!(
        last.y >= 0.0 && last.y + last.h <= 402.0 - 21.0,
        "scrolling reaches the end of the page above the home indicator: {last:?}"
    );
    // the landscape page rebuilds each frame (see `onboarding::view`): warm frames still allocate nothing
    mem_sys::set_peer(pxui::library_counter);
    frame(&mut ui, (874.0, 402.0), [0.0, 62.0, 21.0, 62.0], &[]);
    mem_sys::local_reset();
    frame(&mut ui, (874.0, 402.0), [0.0, 62.0, 21.0, 62.0], &[]);
    assert_eq!(mem_sys::local_alloc_count(), 0, "warm landscape onboarding");
}

#[test]
fn panel_moves_retained_song_ink_without_rebuilding_at_settle() {
    let catalog = catalog(32);
    let player = PlayerView::default();
    for verify in [false, true] {
        let mut state = ShellState::default();
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.verify_views(verify);
        let draw = |ui: &mut Ui, state: &ShellState, time: f64| {
            crate::testing::frame(ui, &FrameIn::new(1440.0, 872.0).time(time), &mut |ui| {
                shell(ui, &player, 0.0, &catalog, state, &mut None)
            })
            .unwrap();
            let key = TIME_HEADING.with(|h| h.get()).unwrap().box_key;
            ui.box_of_key(Key::Resolved(key))
                .map(|view| ui.rect(&view).x)
                .unwrap()
        };
        draw(&mut ui, &state, 0.0);
        let mut before = draw(&mut ui, &state, 1.0);
        for (start, direction) in [(2.0, 1.0), (3.0, -1.0)] {
            state.apply(Intent::TogglePanel);
            let start_x = draw(&mut ui, &state, start);
            assert!((start_x - before).abs() < 1.0, "{before} vs {start_x}");
            let middle = draw(&mut ui, &state, start + 0.12);
            assert!((middle - start_x) * direction > 40.0);
            if !verify {
                assert_eq!(ui.rebuilt_named("song-visual"), 0);
                assert_eq!(ui.rebuilt_named("column-ink"), 0);
            }
            let settled = draw(&mut ui, &state, start + 0.8);
            assert!((settled - middle) * direction > 20.0);
            if !verify {
                assert_eq!(ui.rebuilt_named("song-visual"), 0, "same widths at settle");
                assert_eq!(ui.rebuilt_named("column-ink"), 0);
            }
            before = settled;
        }
    }
}

#[test]
fn a_title_sort_moves_an_existing_song_to_its_new_row() {
    let mut catalog = catalog(2);
    let mut state = ShellState::default();
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    ui.verify_views(true);
    let build = |ui: &mut Ui, catalog: &Catalog, state: &ShellState, time: f64| {
        let frame = FrameIn::new(1440.0, 872.0).time(time);
        crate::testing::frame(ui, &frame, &mut |ui| {
            shell(ui, &PlayerView::default(), 0.0, catalog, state, &mut None)
        })
        .unwrap();
        ui.a11y_nodes()
            .iter()
            .find(|node| node.is_role(Role::Label) && ui.a11y_name_of(node) == "Quiet lights")
            .unwrap()
            .rect
            .y
    };
    build(&mut ui, &catalog, &state, 0.0);
    let before = build(&mut ui, &catalog, &state, 1.0);
    let heading = ui
        .a11y_nodes()
        .iter()
        .find(|node| node.is_role(Role::ColumnHeader) && ui.a11y_name_of(node) == "Sort by Title")
        .expect("title sort heading")
        .rect;
    let (x, y) = (
        f64::from(heading.x + heading.w * 0.5),
        f64::from(heading.y + 12.0),
    );
    let events = [
        pxui::Event::pointer(input::wire::POINTER_MOVED, 0, x, y),
        pxui::Event::pointer(input::wire::POINTER_PRESSED, 0, x, y),
        pxui::Event::pointer(input::wire::POINTER_RELEASED, 0, x, y),
    ];
    let mut intent = None;
    crate::testing::frame(
        &mut ui,
        &FrameIn::new(1440.0, 872.0).time(1.9).events(&events),
        &mut |ui| {
            shell(
                ui,
                &PlayerView::default(),
                0.0,
                &catalog,
                &state,
                &mut intent,
            )
        },
    )
    .unwrap();
    assert_eq!(intent, Some(Intent::SortBy(Some((Sort::Title, true)))));
    state.apply(intent.unwrap());
    catalog.project(state.request(&catalog).unwrap(), vec![1, 0]);
    let start = build(&mut ui, &catalog, &state, 2.0);
    let middle = build(&mut ui, &catalog, &state, 2.12);
    let end = build(&mut ui, &catalog, &state, 2.8);
    assert!((start - before).abs() < 1.0, "{before}, {start}");
    assert!(start < middle && middle < end, "{start}, {middle}, {end}");
    assert!((end - before - 38.0).abs() < 1.0, "{before}, {end}");
}

#[test]
fn song_duration_tracks_heading_across_panel_toggle() {
    let catalog = catalog(4);
    let mut state = ShellState::default();
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let frame = |ui: &mut Ui, state: &ShellState, t| {
        crate::testing::frame(ui, &FrameIn::new(1440.0, 900.0).time(t), &mut |ui| {
            shell(ui, &PlayerView::default(), 0.0, &catalog, state, &mut None)
        })
        .unwrap();
        let d = pxui::testing::find(ui, Role::Label, "4:00").unwrap();
        let key = TIME_HEADING.with(|h| h.get()).unwrap().box_key;
        let heading = ui.rect(&ui.box_of_key(Key::Resolved(key)).unwrap());
        (d.x + d.w, heading.x + heading.w)
    };
    frame(&mut ui, &state, 0.0);
    let (a, b) = frame(&mut ui, &state, 1.0);
    for t in [2.0, 3.0] {
        state.apply(Intent::TogglePanel);
        for dt in [0.0, 0.04, 0.12, 0.25, 0.7] {
            let (x, y) = frame(&mut ui, &state, t + dt);
            assert!(
                (x - y - (a - b)).abs() <= 1.0,
                "{t}+{dt}: duration edge {x}, heading edge {y}, expected difference {}",
                a - b
            );
        }
    }
}
