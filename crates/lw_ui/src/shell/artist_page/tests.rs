use super::*;

#[test]
fn artist_facts_keep_the_complete_release_range_on_one_line() {
    let catalog = crate::tests::prepared(
        [(2004, "First release"), (2017, "Second release")]
            .into_iter()
            .map(|(year, album)| lw_core::Song {
                id: Some(year),
                artist: "Example artist".into(),
                album: album.into(),
                release_year: Some(year),
                ..Default::default()
            })
            .collect(),
    );
    let state = ShellState::default();
    assert!(
        state
            .artist
            .page(&catalog, 0)
            .facts
            .ends_with("2004\u{2060}–\u{2060}2017")
    );
}

#[test]
fn show_all_filters_playback_and_back_restores_the_artist() {
    let songs = [
        (10, "Low Light", 2012),
        (20, "Clear Sky", 2024),
        (30, "Cloud Light", 2018),
    ]
    .into_iter()
    .map(|(id, title, year)| lw_core::Song {
        id: Some(id),
        title: title.into(),
        artist: "Example artist".into(),
        album: "An album".into(),
        release_year: Some(year),
        ..Default::default()
    })
    .collect();
    let catalog = Catalog::with_library(crate::catalog::Library::with_discovery(
        songs,
        &[],
        Default::default(),
        Default::default(),
        Some(&[20, 10].into_iter().collect()),
        |_| (0, None),
    ));
    let mut state = ShellState::default();
    state.apply(Intent::Navigate(Route::Artist(0)));
    state.apply(Intent::Artist(ArtistAction::Show(Part::Songs)));
    state.apply(Intent::Artist(ArtistAction::Sort(1)));
    assert_eq!(
        &*state.artist_songs(&catalog, Target::Page).unwrap().0,
        &[20, 30, 10]
    );
    state.apply(Intent::Artist(ArtistAction::Filter(
        crate::browse::Query::new("light").unwrap(),
    )));
    assert_eq!(
        &*state.artist_songs(&catalog, Target::Page).unwrap().0,
        &[30, 10]
    );
    state.apply(Intent::Artist(ArtistAction::OnDevice(true)));
    assert_eq!(
        &*state.artist_songs(&catalog, Target::Page).unwrap().0,
        &[10]
    );
    assert_eq!(
        &*state.artist_songs(&catalog, Target::Album(0)).unwrap().0,
        &[20, 10]
    );
    assert!(
        state
            .artist_play(&catalog, SongPlace::Section(Part::Songs), 30)
            .is_none()
    );
    state.apply(Intent::Back);
    assert_eq!(state.route, Route::Artist(0));
    assert_eq!(state.artist.view, View::default());
}

#[test]
fn a_release_menu_can_go_to_its_artist_and_add_every_song_to_a_list() {
    let mut catalog = crate::tests::prepared(
        (1..=2)
            .map(|id| lw_core::Song {
                id: Some(id),
                source_id: Some(4),
                artist: "Example artist".into(),
                album: "An album".into(),
                ..Default::default()
            })
            .collect(),
    );
    catalog.add_collection(
        "A list",
        vec![],
        lw_core::context::PlaybackContext::Playlist {
            id: 21,
            name: "A list".into(),
        },
    );
    let files = crate::files::Snapshot {
        account: Some(7),
        ..Default::default()
    };
    let player = PlayerView {
        initialized: true,
        files: Some(&files),
        ..Default::default()
    };
    let mut state = ShellState::default();
    state.apply(Intent::Navigate(Route::Albums));
    let opened = Intent::Artist(ArtistAction::Menu(Target::Album(0), (270.0, 60.0)));
    state.apply(opened);
    let mut ui = crate::test_ui(pxui::Platform::Apple, Some(18), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let mut time = 0.0;
    let mut run = |ui: &mut Ui, state: &ShellState, click: Option<&str>| {
        if let Some(name) = click {
            let id = ui
                .a11y_nodes()
                .iter()
                .find(|node| ui.a11y_name_of(node) == name)
                .unwrap_or_else(|| panic!("expected menu item {name}"))
                .id;
            ui.inject_a11y(&[pxui::A11yAction {
                id,
                action_code: 1,
                ..Default::default()
            }]);
        }
        time += 1.0;
        let mut intent = None;
        crate::testing::frame(
            ui,
            &pxui::FrameIn::new(390.0, 844.0)
                .time(time)
                .reduced_motion(true),
            &mut |ui| super::super::shell(ui, &player, 0.0, &catalog, state, &mut intent),
        )
        .unwrap();
        intent
    };
    run(&mut ui, &state, None);
    run(&mut ui, &state, None);
    for label in [
        "Shuffle",
        "Show in folder",
        "Go to Example artist",
        "Keep offline",
    ] {
        assert!(
            ui.a11y_nodes()
                .iter()
                .any(|node| ui.a11y_name_of(node) == label),
            "{label}"
        );
    }
    let lists = run(&mut ui, &state, Some("Add to list")).unwrap();
    assert_eq!(lists, Intent::Artist(ArtistAction::MenuLists));
    state.apply(lists);
    run(&mut ui, &state, None);
    run(&mut ui, &state, None);
    let action = run(&mut ui, &state, Some("A list"));
    assert_eq!(
        action,
        Some(Intent::Artist(ArtistAction::Do(
            Target::Album(0),
            Act::AddToList(21)
        )))
    );
    assert_eq!(
        &*state.artist_songs(&catalog, Target::Album(0)).unwrap().0,
        &[1, 2]
    );
}

#[test]
fn phone_artist_filters_keep_the_query_without_taking_focus_on_back() {
    let catalog = crate::tests::prepared(
        (1..=15)
            .map(|id| lw_core::Song {
                id: Some(id),
                title: format!("Song {id}"),
                artist: "Alice".into(),
                album: "Album".into(),
                ..Default::default()
            })
            .collect(),
    );
    let query = Query::new("Al").unwrap();
    for index in [true, false] {
        let mut state = ShellState::default();
        let mut ui = crate::test_ui(pxui::Platform::Apple, Some(18), &[crate::FONT, crate::MONO]);
        let draw = |ui: &mut Ui, state: &ShellState, t: f64| {
            crate::testing::frame(ui, &pxui::FrameIn::new(390.0, 844.0).time(t), &mut |ui| {
                super::super::shell(ui, &PlayerView::default(), 0.0, &catalog, state, &mut None)
            })
            .unwrap();
        };
        let toggle = |show| {
            if index {
                Intent::ArtistFilter(show)
            } else {
                Intent::Artist(ArtistAction::Filtering(show))
            }
        };
        state.apply(Intent::Navigate(if index {
            Route::Artists
        } else {
            Route::Artist(0)
        }));
        if !index {
            state.apply(Intent::Artist(ArtistAction::Show(Part::Songs)));
        }
        draw(&mut ui, &state, 0.0);
        state.apply(toggle(true));
        draw(&mut ui, &state, 1.0);
        assert!(
            ui.text_input_focused(),
            "open filter explicitly, index={index}"
        );
        state.apply(if index {
            Intent::ArtistQuery(query)
        } else {
            Intent::Artist(ArtistAction::Filter(query))
        });
        state.apply(Intent::Navigate(Route::Album(0)));
        draw(&mut ui, &state, 2.0);
        state.apply(Intent::Back);
        draw(&mut ui, &state, 3.0);
        draw(&mut ui, &state, 4.0);
        assert!(
            !ui.text_input_focused(),
            "history restores the filter without focus, index={index}"
        );
        assert_eq!(
            if index {
                state.artist_controls.query
            } else {
                state.artist.view.query
            },
            query
        );
        state.apply(toggle(false));
        draw(&mut ui, &state, 5.0);
        state.apply(toggle(true));
        draw(&mut ui, &state, 6.0);
        assert!(
            ui.text_input_focused(),
            "the filter may be opened again, index={index}"
        );
    }
}

#[cfg(debug_assertions)]
#[test]
fn phone_artist_arrives_with_keys_then_tabs_then_individual_songs() {
    let catalog = crate::tests::prepared(
        (1..=12)
            .map(|id| lw_core::Song {
                id: Some(id),
                title: format!("Song {id}"),
                artist: "Alice".into(),
                album: if id <= 11 { "The Album" } else { "A Single" }.into(),
                ..Default::default()
            })
            .collect(),
    );
    let player = PlayerView {
        initialized: true,
        ..Default::default()
    };
    let mut state = ShellState::default();
    state.apply(Intent::Navigate(Route::Artists));
    let mut ui = crate::test_ui(pxui::Platform::Apple, Some(18), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let frame = |ui: &mut Ui, state: &ShellState, t: f64| {
        let mut intent = None;
        crate::motion::begin_reference_poses();
        crate::testing::frame(ui, &pxui::FrameIn::new(390.0, 844.0).time(t), &mut |ui| {
            super::super::shell(ui, &player, 0.0, &catalog, state, &mut intent)
        })
        .unwrap();
        let (_, poses) = crate::motion::end_reference_poses(ui);
        let parts = [
            "artist-keys",
            "artist-body-1",
            "artist-body-3",
            "artist-body-4",
            "leaving-artist-keys",
        ]
        .map(|name| poses.iter().find(|pose| pose.0 == name).map(|p| (p.1, p.2)));
        (intent, parts)
    };
    frame(&mut ui, &state, 0.0);
    frame(&mut ui, &state, 1.0);
    let row = ui
        .a11y_nodes()
        .iter()
        .find(|n| n.is_role(Role::Button) && ui.a11y_name_of(n) == "Alice")
        .unwrap();
    ui.inject_a11y(&[pxui::A11yAction {
        id: row.id,
        action_code: 1,
        ..Default::default()
    }]);
    let open = frame(&mut ui, &state, 1.1).0.unwrap();
    assert_eq!(open, Intent::Navigate(Route::Artist(0)));
    state.apply(open);
    frame(&mut ui, &state, 1.11);
    let poses = |ui: &mut Ui, millis: f64| {
        let [keys, tabs, row1, row2, _] = frame(ui, &state, 1.1 + millis).1;
        [keys, tabs, row1, row2].map(Option::unwrap)
    };
    let early = poses(&mut ui, 0.06);
    assert!(early.iter().all(|(_, alpha)| *alpha == 0.0));
    let [keys, tabs, ..] = poses(&mut ui, 0.12);
    assert!(keys.1 > 0.0 && keys.1 < 0.15 && tabs.1 == 0.0);
    assert!(
        ui.layers().flat_map(|layer| layer.instances).any(|ink| {
            let [left, top, right, bottom] = ink.rect;
            (right - left - 360.0).abs() < 0.01 && (bottom - top - 54.0).abs() < 0.01
        }),
        "the whole key row needs a paper mask during its fade"
    );
    let [keys, tabs, row1, row2] = poses(&mut ui, 0.25);
    assert!(keys.0.y + keys.0.h <= tabs.0.y);
    assert!(keys.1 > tabs.1 && tabs.1 > row1.1 && row1.1 > row2.1);
    assert!(row2.0.y - row1.0.y > 56.0);
    frame(&mut ui, &state, 2.0);
    frame(&mut ui, &state, 2.5);
    frame(&mut ui, &state, 2.516);
    let key = |name| {
        ui.a11y_nodes()
            .iter()
            .find(|n| ui.a11y_name_of(n) == name)
            .unwrap()
            .rect
    };
    let play = key("Keep offline");
    assert!(play.y + play.h <= key("Singles").y);
    state.apply(Intent::Back);
    frame(&mut ui, &state, 2.2);
    let early = frame(&mut ui, &state, 2.26).1[4].unwrap();
    let late = frame(&mut ui, &state, 2.32).1[4].unwrap();
    assert!(
        early.1 > 0.3 && early.1 < 0.8,
        "keys fade early on button Back: {early:?}"
    );
    assert!(
        late.1 < early.1 && late.1 < 0.25,
        "keys fade before the page leaves: {late:?}"
    );
}

#[cfg(debug_assertions)]
#[test]
fn desktop_artist_prints_individual_rows_and_keeps_guest_links() {
    use lw_core::discovery::{ArtistCredit, Credits};
    let long_album = "Subtitles 50 Anniversary Edition Extended Artist Collection and Bonus Tracks";
    let songs = (1..=7)
        .map(|id| lw_core::Song {
            id: Some(id),
            title: format!("Song {id}"),
            artist: "Alice".into(),
            album_artist: "Alice".into(),
            album: long_album.into(),
            ..Default::default()
        })
        .collect();
    let name = |name: &str| ArtistCredit {
        id: None,
        name: name.into(),
    };
    let guest = Credits {
        artists: vec![name("Alice"), name("Bruno")],
        ..Default::default()
    };
    let remix = Credits {
        artists: vec![name("Alice")],
        remixers: vec![name("Carol")],
        ..Default::default()
    };
    let mut catalog = Catalog::with_library(crate::catalog::Library::with_discovery(
        songs,
        &[],
        [(1, guest), (2, remix)].into(),
        Default::default(),
        None,
        |_| (0, None),
    ));
    catalog.prepare_tables(&crate::test_table_styles()).unwrap();
    let mut state = ShellState::default();
    state.apply(Intent::Navigate(Route::Artists));
    let mut ui = crate::test_ui(pxui::Platform::Apple, Some(18), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let draw = |ui: &mut Ui, state: &ShellState, t: f64| {
        let mut intent = None;
        crate::motion::begin_reference_poses();
        crate::testing::frame(ui, &pxui::FrameIn::new(1440.0, 900.0).time(t), &mut |ui| {
            super::super::shell(
                ui,
                &PlayerView::default(),
                0.0,
                &catalog,
                state,
                &mut intent,
            )
        })
        .unwrap();
        let (_, poses) = crate::motion::end_reference_poses(ui);
        let opacity = ["artist-body-1", "artist-body-5", "artist-body-8"]
            .map(|name| poses.iter().find(|p| p.0 == name).map(|p| p.2));
        (intent, opacity)
    };
    draw(&mut ui, &state, 0.0);
    draw(&mut ui, &state, 1.0);
    let row = ui
        .a11y_nodes()
        .iter()
        .find(|n| n.is_role(Role::Button) && ui.a11y_name_of(n) == "Alice")
        .unwrap();
    ui.inject_a11y(&[pxui::A11yAction {
        id: row.id,
        action_code: 1,
        ..Default::default()
    }]);
    state.apply(draw(&mut ui, &state, 1.1).0.unwrap());
    draw(&mut ui, &state, 1.11);
    let [first, fifth, album] = draw(&mut ui, &state, 1.35).1.map(Option::unwrap);
    assert!(
        first > 0.5 && fifth < first && album < 0.02,
        "{first} / {fifth} / {album}"
    );
    draw(&mut ui, &state, 2.0);
    let album_links: Vec<_> = ui
        .a11y_nodes()
        .iter()
        .filter(|n| n.is_role(Role::Link) && ui.a11y_name_of(n) == long_album)
        .map(|n| n.rect)
        .collect();
    assert!(
        album_links.iter().any(|rect| (rect.h - 40.0).abs() < 0.1),
        "{album_links:?}"
    );
    for guest in ["Bruno", "Carol"] {
        assert!(
            ui.a11y_nodes()
                .iter()
                .any(|n| n.is_role(Role::Link) && ui.a11y_name_of(n) == guest),
            "missing link for {guest}"
        );
    }
}

#[test]
fn artist_with_many_distinct_guests_reuses_prepared_groups() {
    use lw_core::discovery::{ArtistCredit, Credits};
    use std::{collections::HashMap, sync::Arc};
    let mut credits = HashMap::new();
    let songs = (1..=2400)
        .map(|id| {
            credits.insert(
                id,
                Credits {
                    artists: vec![
                        ArtistCredit {
                            id: None,
                            name: "Example artist".into(),
                        },
                        ArtistCredit {
                            id: None,
                            name: format!("Guest {id}"),
                        },
                    ],
                    ..Default::default()
                },
            );
            lw_core::Song {
                id: Some(id),
                title: format!("Track {id}"),
                artist: "Example artist".into(),
                album: "Example release".into(),
                ..Default::default()
            }
        })
        .collect();
    let catalog = Catalog::with_library(crate::catalog::Library::with_discovery(
        songs,
        &[],
        credits,
        HashMap::new(),
        None,
        |_| (0, None),
    ));
    let artist = catalog
        .artists
        .iter()
        .position(|a| a.title == "Example artist")
        .unwrap();
    let prepared = catalog.discovery.artists[artist]
        .collaborations
        .as_ref()
        .unwrap();
    assert_eq!(prepared.order.len(), 2400);
    assert_eq!(prepared.songs.values().map(Vec::len).sum::<usize>(), 2400);
    let mut model = model::State::default();
    model.apply(ArtistAction::Show(Part::WorksWith));
    for (query, expected) in [("", 2400), ("2399", 1)] {
        model.apply(ArtistAction::Filter(
            crate::browse::Query::new(query).unwrap_or_default(),
        ));
        let page = model.page(&catalog, artist);
        assert!(Arc::ptr_eq(page.collaborations.as_ref().unwrap(), prepared));
        let section = page
            .sections
            .iter()
            .find(|section| section.part == Part::WorksWith)
            .unwrap();
        assert_eq!(section.total, 2400);
        assert_eq!(section.items.len(), expected);
        assert_eq!(page.rows.len(), expected);
    }
}

#[test]
fn review_shared_song_under_second_collaborator_uses_that_collaborators_queue() {
    use lw_core::discovery::{ArtistCredit, Credits};
    use std::collections::HashMap;
    let rows = [
        (1, "Shared", vec!["Band", "Ada", "Bea"]),
        (2, "Ada only", vec!["Band", "Ada"]),
        (3, "Bea only", vec!["Band", "Bea"]),
    ];
    let mut credits = HashMap::new();
    let songs = rows
        .into_iter()
        .map(|(id, title, names)| {
            credits.insert(
                id,
                Credits {
                    artists: names
                        .into_iter()
                        .map(|name| ArtistCredit {
                            id: None,
                            name: name.into(),
                        })
                        .collect(),
                    ..Default::default()
                },
            );
            lw_core::Song {
                id: Some(id),
                title: title.into(),
                artist: "Band".into(),
                album: "Example release".into(),
                ..Default::default()
            }
        })
        .collect();
    let catalog = Catalog::with_library(crate::catalog::Library::with_discovery(
        songs,
        &[],
        credits,
        HashMap::new(),
        None,
        |_| (0, None),
    ));
    let index = |name| {
        catalog
            .artists
            .iter()
            .position(|a| a.title == name)
            .unwrap()
    };
    let mut state = ShellState::default();
    state.apply(Intent::Navigate(Route::Artist(index("Band"))));
    state.apply(Intent::Artist(ArtistAction::Show(Part::WorksWith)));
    for who in ["Ada", "Bea"] {
        state.apply(Intent::Artist(ArtistAction::Toggle(Opened::Shared(index(
            who,
        )))));
    }
    let mut ui = crate::test_ui(pxui::Platform::Apple, Some(18), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let draw = |ui: &mut Ui, state: &ShellState, time: f64| {
        let mut intent = None;
        crate::testing::frame(
            ui,
            &pxui::FrameIn::new(390.0, 844.0)
                .time(time)
                .reduced_motion(true),
            &mut |ui| {
                super::super::shell(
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
    draw(&mut ui, &state, 0.0);
    draw(&mut ui, &state, 1.0);
    let mut shared: Vec<_> = ui
        .a11y_nodes()
        .iter()
        .filter(|node| node.is_role(Role::Button) && ui.a11y_name_of(node) == "Shared")
        .map(|node| (node.rect.y, node.id))
        .collect();
    shared.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(shared.len(), 2);
    for (i, ((_, id), (other, wanted))) in shared
        .into_iter()
        .zip([("Ada", [1, 2]), ("Bea", [1, 3])])
        .enumerate()
    {
        ui.inject_a11y(&[pxui::A11yAction {
            id,
            action_code: 1,
            ..Default::default()
        }]);
        let from = SongPlace::Under(Part::WorksWith, Opened::Shared(index(other)));
        assert_eq!(
            draw(&mut ui, &state, 2.0 + i as f64),
            Some(Intent::Artist(ArtistAction::Play(from, 1)))
        );
        let (queue, start, _) = state.artist_play(&catalog, from, 1).unwrap();
        assert_eq!(queue.as_ref(), wanted);
        assert_eq!(start, 0);
    }
    let from = SongPlace::Under(Part::WorksWith, Opened::Shared(index("Bea")));
    state.apply(Intent::ArtistSongMenu(
        catalog.row_index(1).unwrap(),
        1,
        from,
        (330.0, 350.0),
    ));
    draw(&mut ui, &state, 4.0);
    draw(&mut ui, &state, 5.0);
    let play = ui
        .a11y_nodes()
        .iter()
        .find(|node| node.is_role(Role::MenuItem) && ui.a11y_name_of(node) == "Play")
        .unwrap()
        .id;
    ui.inject_a11y(&[pxui::A11yAction {
        id: play,
        action_code: 1,
        ..Default::default()
    }]);
    assert_eq!(
        draw(&mut ui, &state, 6.0),
        Some(Intent::Artist(ArtistAction::Play(from, 1)))
    );
    state.apply(Intent::Artist(ArtistAction::Filter(
        Query::new("Ada").unwrap(),
    )));
    assert!(state.artist_play(&catalog, from, 1).is_none());
}

#[test]
fn review_filtered_artist_rejects_an_action_from_a_removed_row() {
    let catalog = crate::catalog::Catalog::new(
        ["Blue Day", "Red Sky"]
            .into_iter()
            .enumerate()
            .map(|(i, title)| lw_core::Song {
                id: Some(i as i64 + 1),
                title: title.into(),
                artist: "Example artist".into(),
                album: "A release".into(),
                ..Default::default()
            })
            .collect(),
    );
    let mut state = ShellState::default();
    state.apply(Intent::Navigate(Route::Artist(0)));
    state.apply(Intent::Artist(ArtistAction::Show(Part::Songs)));
    state.apply(Intent::Artist(ArtistAction::Filter(
        crate::browse::Query::new("Blue").unwrap(),
    )));
    let from = SongPlace::Section(Part::Songs);
    assert_eq!(&*state.artist_play(&catalog, from, 1).unwrap().0, &[1]);
    assert!(
        state
            .artist_play(&catalog, SongPlace::Section(Part::Songs), 2)
            .is_none()
    );
}

#[test]
fn every_section_of_a_long_artist_page_keeps_its_name_in_the_margin() {
    use lw_core::discovery::{ArtistCredit, Credits};
    let name = |name: &str| ArtistCredit {
        id: None,
        name: name.into(),
    };
    let mut credits = std::collections::HashMap::new();
    let mut songs = Vec::new();
    let mut add = |artist: String, album_artist: &str, album: String, credit: Option<Credits>| {
        let id = songs.len() as i64 + 1;
        credits.extend(credit.map(|credit| (id, credit)));
        songs.push(lw_core::Song {
            id: Some(id),
            title: format!("Song {id}"),
            artist,
            album_artist: album_artist.into(),
            album,
            ..Default::default()
        });
    };
    for n in 0..8 {
        for _ in 0..8 {
            add("Alice".into(), "Alice", format!("Album {n}"), None);
        }
        add("Alice".into(), "Alice", format!("Single {n}"), None);
        let host = format!("Host {n}");
        for (artists, remixers) in [
            (vec![name(&host)], vec![name("Alice")]),
            (vec![name("Alice")], vec![name(&host)]),
            (vec![name(&host), name("Alice")], vec![]),
        ] {
            let album = format!("Compilation {n} {} {}", artists.len(), artists[0].name);
            let credit = Credits {
                artists,
                remixers,
                ..Default::default()
            };
            add(host.clone(), "Various Artists", album, Some(credit));
        }
    }
    let mut catalog = Catalog::with_library(crate::catalog::Library::with_discovery(
        songs,
        &[],
        credits,
        Default::default(),
        None,
        |_| (0, None),
    ));
    catalog.prepare_tables(&crate::test_table_styles()).unwrap();
    let alice = catalog.artists.iter().position(|a| a.title == "Alice");
    let mut state = ShellState::default();
    state.apply(Intent::Navigate(Route::Artist(alice.unwrap())));
    // beside the rows, above them, and on the phone
    for (width, height, place) in [
        (1440.0, 900.0, (32.0, 28.0)),
        (900.0, 900.0, (32.0, 13.0)),
        (402.0, 874.0, (16.0, 21.0)),
    ] {
        let mut ui = crate::test_ui(pxui::Platform::Apple, Some(18), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        for time in [0.0, 1.0, 5.0] {
            let input = pxui::FrameIn::new(width, height).time(time);
            crate::testing::frame(&mut ui, &input, &mut |ui| {
                let player = PlayerView::default();
                super::super::shell(ui, &player, 0.0, &catalog, &state, &mut None)
            })
            .unwrap();
        }
        let nodes = ui.a11y_nodes();
        let mut named = 0;
        for heading in nodes.iter().filter(|n| n.is_role(Role::Heading)) {
            let said = ui.a11y_name_of(heading);
            let same = |n: &&pxui::A11yNode| n.is_role(Role::Group) && ui.a11y_name_of(n) == said;
            let Some(section) = nodes.iter().find(same) else {
                continue;
            };
            named += 1;
            let (x, y) = (
                heading.rect.x - section.rect.x,
                heading.rect.y - section.rect.y,
            );
            assert!(
                (x - place.0).abs() < 0.1 && (y - place.1).abs() < 0.1,
                "{said} at {width}: {x}, {y} instead of {place:?}"
            );
        }
        assert!(named >= 6, "only {named} sections at {width}");
    }
}
