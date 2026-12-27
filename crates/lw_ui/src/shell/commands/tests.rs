use super::*;
use crate::commands::{Icon, Item};
use lw_core::context::PlaybackContext;
use pxui::{Event, FrameIn, Platform, Str};
use std::sync::Arc;

fn results(query: Query, actions: &[Action]) -> Arc<Results> {
    Arc::new(Results {
        discovery: Default::default(),
        closest: Arc::from([]),
        result_count: String::new(),
        query,
        items: actions
            .iter()
            .enumerate()
            .map(|(i, action)| {
                Item::new(
                    if i < 12 { "Commands" } else { "Lists" },
                    &format!("Result {i:02}"),
                    "",
                    Icon::Chevron,
                    None,
                    *action,
                )
            })
            .collect(),
        songs: Arc::from([901, 702, 503, 304, 105, 106, 107, 108]),
        context: Arc::new(PlaybackContext::Selection(query.as_str().trim().into())),
    })
}

fn frame(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &mut ShellState,
    time: &mut f64,
    events: &[Event],
) -> Option<Intent> {
    *time += 1.0 / 60.0;
    let mut intent = None;
    crate::testing::frame(
        ui,
        &{
            let mut frame = FrameIn::new(1000.0, 700.0).time(*time).reduced_motion(true);
            frame = frame.events(events);
            frame
        },
        &mut |ui| shell(ui, &PlayerView::default(), 0.0, catalog, state, &mut intent),
    )
    .unwrap();
    if let Some(intent) = intent {
        state.apply(intent);
    }
    intent
}

/// `localwave-palette`: the field 59 high with the results 1 below it, padded 6 and as tall as their rows; a group heading 12 in,
/// its text line 10 under the padding; 44-point rows that are the list's items; the status over the empty results.
#[test]
fn localwave_palette_lays_out_its_field_results_headings_and_status() {
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let catalog = crate::tests::prepared(Vec::new());
    let mut state = ShellState::default();
    state.apply(Intent::ShowCommands);
    let mut time = 0.0;
    for _ in 0..4 {
        frame(&mut ui, &catalog, &mut state, &mut time, &[]);
    }
    let at = |ui: &Ui, role: Role, name: &str| {
        ui.a11y_nodes()
            .iter()
            .find(|n| n.role == role as u32 && ui.a11y_name_of(n) == name)
            .map(|n| n.rect)
            .unwrap_or_else(|| panic!("{name}"))
    };
    let field = at(&ui, Role::TextField, SEARCH_PROMPT);
    let list = ui
        .a11y_nodes()
        .iter()
        .find(|n| n.role == Role::List as u32 && n.rect.y > field.y)
        .map(|n| n.rect)
        .unwrap();
    let footer = at(&ui, Role::Label, "esc close");
    let sheet = at(&ui, Role::Dialog, "Search and commands");
    assert!(footer.y >= list.y + list.h && footer.y + footer.h <= sheet.y + sheet.h);
    let (heading, first, last) = (
        at(&ui, Role::Heading, "Commands"),
        at(&ui, Role::ListItem, "Play / pause"),
        at(&ui, Role::ListItem, "Show keyboard shortcuts"),
    );
    assert_eq!(
        (field.h, list.y),
        (64.0, field.y + 108.0),
        "the field and its hairline"
    );
    assert_eq!(
        (heading.x, heading.y + 2.0),
        (list.x + 24.0, list.y + 20.0),
        "the heading's line, 12 in past the padding"
    );
    assert_eq!(
        (first.y, first.h),
        (list.y + 20.0, 38.0),
        "rows under their heading"
    );
    assert!(
        list.y + list.h > last.y + last.h,
        "the fixed viewport contains all commands: {list:?} {last:?}"
    );
    state.apply(Intent::CommandQuery(Query::new("zz").unwrap()));
    for _ in 0..3 {
        frame(&mut ui, &catalog, &mut state, &mut time, &[]);
    }
    let list = ui
        .a11y_nodes()
        .iter()
        .find(|n| n.role == Role::List as u32 && n.rect.y > field.y)
        .map(|n| n.rect)
        .unwrap();
    let status = at(&ui, Role::Label, "Searching…");
    assert_eq!(list.h, 460.0, "the pending query keeps the same viewport");
    assert!(
        status.y >= list.y + 6.0 && status.y + status.h <= list.y + list.h,
        "the status sits over the empty results: {status:?} {list:?}"
    );
}

#[test]
fn ranked_song_rows_show_prepared_album_year_and_time() {
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let mut catalog = crate::tests::prepared(vec![lw_core::Song {
        id: Some(5),
        title: "River".into(),
        artist: "Example artist".into(),
        album: "Watershed".into(),
        release_year: Some(2018),
        duration: Some(210.0),
        ..Default::default()
    }]);
    let query = Query::new("river").unwrap();
    let mut reply = results(query, &[]);
    Arc::get_mut(&mut reply).unwrap().discovery.songs.push(0);
    catalog.commands = Some(reply);
    let mut state = ShellState::default();
    state.apply(Intent::ShowCommands);
    state.apply(Intent::CommandQuery(query));
    let mut time = 0.0;
    for _ in 0..4 {
        frame(&mut ui, &catalog, &mut state, &mut time, &[]);
    }
    let x = |name| {
        ui.a11y_nodes()
            .iter()
            .find(|node| ui.a11y_name_of(node) == name)
            .unwrap_or_else(|| panic!("missing {name}"))
            .rect
            .x
    };
    assert!(x("River") < x("Example artist"));
    assert!(x("Example artist") < x("Watershed"));
    assert!(x("Watershed") < x("2018"));
    assert!(x("2018") < x("3:30"));
}

#[test]
fn palette_release_lead_names_the_song_count_and_links_the_credit() {
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let mut catalog = crate::tests::prepared(vec![lw_core::Song {
        id: Some(5),
        title: "River".into(),
        artist: "Example artist".into(),
        album: "Watershed".into(),
        release_year: Some(2018),
        ..Default::default()
    }]);
    let query = Query::new("watershed").unwrap();
    let mut reply = results(query, &[]);
    Arc::get_mut(&mut reply).unwrap().discovery.top = Some(SearchHit::Release(0));
    catalog.commands = Some(reply);
    let mut state = ShellState::default();
    state.apply(Intent::ShowCommands);
    state.apply(Intent::CommandQuery(query));
    let mut time = 0.0;
    for _ in 0..4 {
        frame(&mut ui, &catalog, &mut state, &mut time, &[]);
    }
    let link = ui
        .a11y_nodes()
        .iter()
        .find(|node| node.is_role(Role::Link) && ui.a11y_name_of(node) == "Example artist")
        .expect("release credit is a link");
    let id = link.id;
    let credit_right = link.rect.x + link.rect.w;
    let year = ui
        .a11y_nodes()
        .iter()
        .find(|node| ui.a11y_name_of(node) == "2018")
        .unwrap();
    assert!(
        credit_right <= year.rect.x,
        "the year must leave room for the visible credit"
    );
    for fact in ["On the server", "1", "song"] {
        assert!(
            ui.a11y_nodes()
                .iter()
                .any(|node| ui.a11y_name_of(node) == fact),
            "missing {fact}"
        );
    }
    assert_eq!(
        ui.a11y_nodes()
            .iter()
            .filter(|node| ui.a11y_name_of(node) == "2018")
            .count(),
        1
    );
    ui.inject_a11y(&[pxui::A11yAction {
        id,
        action_code: 1,
        ..Default::default()
    }]);
    assert_eq!(
        frame(&mut ui, &catalog, &mut state, &mut time, &[]),
        Some(Intent::SearchNavigate(Route::Artist(0)))
    );
}

#[test]
fn phone_shortcuts_use_the_available_label_width_and_share_a_key_column() {
    let mut ui = crate::test_ui(pxui::Platform::Apple, Some(18), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let catalog = Catalog::new(Vec::new());
    let state = ShellState {
        shortcuts_visible: true,
        ..ShellState::default()
    };
    for tick in 0..4 {
        let mut intent = None;
        crate::testing::frame(
            &mut ui,
            &FrameIn::new(390.0, 778.0)
                .time(f64::from(tick))
                .reduced_motion(true),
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
    }
    let bounds = |name: &str| {
        ui.a11y_nodes()
            .iter()
            .find(|node| ui.a11y_name_of(node) == name)
            .unwrap_or_else(|| panic!("missing {name}"))
            .rect
    };
    assert_eq!(bounds("Play / pause").h, 19.6);
    assert_eq!(bounds("Search and commands").h, 19.6);
    assert_eq!(bounds("Space").x, bounds("Esc").x);
    let top = bounds("Keyboard shortcuts").y;
    assert!((top - 46.8).abs() <= 0.5, "phone card starts at {top}");
    assert_eq!(bounds("Keyboard").y - bounds("Keyboard shortcuts").y, 22.0);
    let order = [
        "Back",
        "Show or hide the sidebar",
        "Lyrics · full view",
        "Lyrics text size",
        "Settings",
        "Move selection",
        "Play selected song",
        "Close panels",
    ];
    assert!(
        order
            .windows(2)
            .all(|pair| bounds(pair[0]).y < bounds(pair[1]).y)
    );
}

#[test]
fn desktop_keyboard_card_uses_the_window_margin_and_a_shared_key_column() {
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let state = ShellState {
        shortcuts_visible: true,
        ..ShellState::default()
    };
    let catalog = Catalog::new(Vec::new());
    for tick in 0..4 {
        crate::testing::frame(
            &mut ui,
            &FrameIn::new(1440.0, 900.0)
                .time(f64::from(tick))
                .reduced_motion(true),
            &mut |ui| shell(ui, &PlayerView::default(), 0.0, &catalog, &state, &mut None),
        )
        .unwrap();
    }
    let box_of = |name| {
        ui.a11y_nodes()
            .iter()
            .find(|node| ui.a11y_name_of(node) == name)
            .unwrap_or_else(|| panic!("missing {name}"))
            .rect
    };
    assert_eq!(box_of("Keyboard shortcuts").y, 96.0);
    assert!((box_of("Keyboard shortcuts").h - 487.2).abs() <= 0.5);
    assert_eq!(box_of("Keyboard").y, 118.0);
    assert_eq!(box_of("Space").x, box_of("Esc").x);
}

#[test]
fn command_palette_requests_preserve_find_and_validate_actions_against_current_results() {
    let mut catalog = crate::tests::prepared(Vec::new());
    let mut state = ShellState::default();
    state.apply(Intent::Navigate(Route::Find));
    let background = Query::new("live flac").unwrap();
    state.apply(Intent::Search(background));
    state.apply(Intent::SortBy(Some((Sort::Title, true))));
    state.apply(Intent::ShowCommands);
    let query = Query::new(" café ").unwrap();
    state.apply(Intent::CommandQuery(query));
    let request = state.request(&catalog).unwrap();
    assert_eq!(request.commands, Some(query));
    assert_eq!(request.query, background);
    assert_eq!(request.scope, Scope::Find);
    assert_eq!(request.sort, Sort::Title);
    catalog.commands = Some(results(Query::default(), &[Action::Play(0)]));
    let key = catalog.commands.as_ref().unwrap().items[0].key;
    assert!(
        state
            .activate_command(&catalog, key, false, false)
            .is_none(),
        "old query must never activate"
    );
    assert!(state.commands_visible);
    catalog.commands = Some(results(query, &[Action::Play(3), Action::Play(100)]));
    let data = catalog.commands.as_ref().unwrap();
    assert!(
        state
            .activate_command(&catalog, data.items[1].key, false, false)
            .is_none()
    );
    assert_eq!(
        state.activate_command(&catalog, data.items[0].key, false, false),
        Some(Intent::PlayCommand(data.items[0].key))
    );
    assert_eq!(
        &*data.songs,
        &[901, 702, 503, 304, 105, 106, 107, 108],
        "play keeps the full ranked queue"
    );
    let location = crate::files::Location {
        user: 1,
        source: 2,
        parent: Some(3),
    };
    for (action, expected) in [
        (
            Action::Navigate(Route::Artists),
            Intent::Navigate(Route::Artists),
        ),
        (
            Action::Folder(location),
            Intent::Files(crate::files::Request::Browse(location)),
        ),
        (Action::Find, Intent::SearchResults(query)),
        (Action::Command(Command::PlayPause), Intent::Pause),
        (Action::Command(Command::Shuffle), Intent::Shuffle),
        (Action::Command(Command::Repeat), Intent::Repeat),
        (Action::Command(Command::AddMusic), Intent::ShowAddMusic),
        (
            Action::Command(Command::Rescan(location)),
            Intent::Files(crate::files::Request::Rescan(location)),
        ),
        (
            Action::Command(Command::Theme),
            Intent::Setting(lw_core::preferences::Change::Appearance(
                lw_core::preferences::Appearance::Light,
            )),
        ),
        (Action::Command(Command::Panel), Intent::TogglePanel),
        (Action::Command(Command::Shortcuts), Intent::ShowShortcuts),
        (Action::Command(Command::Settings), Intent::ShowSettings),
    ] {
        state.apply(Intent::ShowCommands);
        state.apply(Intent::CommandQuery(query));
        catalog.commands = Some(results(query, &[action]));
        let key = catalog.commands.as_ref().unwrap().items[0].key;
        assert_eq!(
            state.activate_command(&catalog, key, true, true),
            Some(expected)
        );
        assert!(!state.commands_visible);
        assert!(
            state.activate_command(&catalog, key, true, true).is_none(),
            "dismissed results cannot reactivate"
        );
    }
    assert_eq!(
        state.query, background,
        "palette requests leave the page query alone"
    );
    state.apply(Intent::Navigate(Route::Albums));
    state.apply(Intent::ShowCommands);
    assert_eq!(state.request(&catalog).unwrap().scope, Scope::Overview);
    let previous = catalog.clone();
    catalog.commands = Some(results(Query::default(), &[Action::Find]));
    let revision = state.revision;
    state.refresh(&previous, &catalog);
    assert!(
        state.revision > revision,
        "command-only worker updates invalidate the shell even when its page Arc is unchanged"
    );
}

/// The palette row the keyboard is on (pxui marks it selected).
fn cursor_row(ui: &Ui) -> String {
    let node = ui.a11y_nodes().iter().find(|n| {
        n.role == Role::ListItem as u32
            && n.states & pxui::A11yStates::SELECTED.bits() != 0
            && ui.a11y_name_of(n).starts_with("Result ")
    });
    node.map_or_else(String::new, |n| ui.a11y_name_of(n).to_owned())
}

#[test]
fn tab_jumps_to_the_first_row_of_the_next_group() {
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let mut state = ShellState::default();
    state.apply(Intent::ShowCommands);
    let mut catalog = crate::tests::prepared(Vec::new());
    catalog.commands = Some(results(
        Query::default(),
        &[Action::Command(Command::PlayPause); 24],
    ));
    let mut time = 0.0;
    for _ in 0..3 {
        frame(&mut ui, &catalog, &mut state, &mut time, &[]);
    }
    assert_eq!(cursor_row(&ui), "Result 00");
    frame(
        &mut ui,
        &catalog,
        &mut state,
        &mut time,
        &[Event::key(Event::KEY_PRESSED, input::Key::Tab.code())],
    );
    frame(&mut ui, &catalog, &mut state, &mut time, &[]);
    assert_eq!(cursor_row(&ui), "Result 12");
    assert!(ui.text_input_focused());
}

#[test]
fn command_palette_keyboard_selection_focus_utf8_dismissal_and_warm_frames() {
    mem_sys::set_peer(pxui::library_counter);
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    crate::commands::register(&mut ui).unwrap();
    let mut root = pxui::ThemeHandle::parse(crate::LIGHT).unwrap();
    crate::apply_palette(&mut root, false);
    ui.set_theme(&root).unwrap();
    let mut catalog = crate::tests::prepared(
        (0..10_000)
            .map(|id| lw_core::Song {
                id: Some(id),
                title: format!("Track {id:05}"),
                artist: "Example artist".into(),
                album: "Example album".into(),
                duration: Some(240.0),
                ..Default::default()
            })
            .collect(),
    );
    let actions = [Action::Command(Command::Panel); 24];
    let initial = Query::new("Track").unwrap();
    catalog.commands = Some(results(initial, &actions));
    let mut state = ShellState::default();
    let mut time = 0.0;
    let key = |kind, k: input::Key| Event {
        kind,
        code: k.code(),
        ..Default::default()
    };
    let open = [
        key(Event::KEY_PRESSED, input::Key::Meta),
        Event::key(Event::KEY_PRESSED, 'k' as u32),
        key(Event::KEY_RELEASED, input::Key::Meta),
    ];
    frame(&mut ui, &catalog, &mut state, &mut time, &[]);
    assert_eq!(
        frame(&mut ui, &catalog, &mut state, &mut time, &open),
        Some(Intent::ShowCommands)
    );
    state.apply(Intent::CommandQuery(initial));
    frame(&mut ui, &catalog, &mut state, &mut time, &[]);
    assert!(
        ui.a11y_nodes().iter().any(|n| {
            n.role == Role::Dialog as u32 && ui.a11y_name_of(n) == "Search and commands"
        }),
        "the palette is drawn on the first frame after opening, without more input"
    );
    for _ in 0..3 {
        assert_eq!(frame(&mut ui, &catalog, &mut state, &mut time, &[]), None);
    }
    assert!(
        PALETTE_ROW.pick(State::default().hovered(true)).fill == PANEL_FILL.fill,
        "pointer hover selects the palette row fill"
    );
    assert!(ui.text_input_focused());
    assert_eq!(ui.text_traits(), pxui::TextTraits::SEARCH);
    let field = ui
        .a11y_nodes()
        .iter()
        .find(|n| n.role == Role::TextField as u32 && ui.a11y_name_of(n) == SEARCH_PROMPT)
        .unwrap();
    assert_eq!(field.rect.h, 64.0);
    let dialog = ui
        .a11y_nodes()
        .iter()
        .find(|n| n.role == Role::Dialog as u32 && ui.a11y_name_of(n) == "Search and commands")
        .unwrap();
    assert_eq!(dialog.rect.w, 936.0);
    assert!((dialog.rect.y - 48.0).abs() < 0.01);
    for _ in 0..3 {
        for _ in 0..24 {
            frame(
                &mut ui,
                &catalog,
                &mut state,
                &mut time,
                &[key(Event::KEY_PRESSED, input::Key::ArrowDown)],
            );
        }
    }
    // the wrap's reveal scrolls the list back to the top: the first row is built the frame after
    frame(&mut ui, &catalog, &mut state, &mut time, &[]);
    assert_eq!(cursor_row(&ui), "Result 00", "down wraps");
    frame(
        &mut ui,
        &catalog,
        &mut state,
        &mut time,
        &[key(Event::KEY_PRESSED, input::Key::ArrowUp)],
    );
    frame(&mut ui, &catalog, &mut state, &mut time, &[]);
    assert_eq!(cursor_row(&ui), "Result 23", "up wraps");
    let selected = ui
        .a11y_nodes()
        .iter()
        .find(|n| {
            n.states & pxui::A11yStates::SELECTED.bits() != 0 && ui.a11y_name_of(n) == "Result 23"
        })
        .unwrap();
    assert!(
        selected.rect.y >= 156.0 && selected.rect.y + selected.rect.h <= 616.0,
        "keyboard selection must scroll into view: {:?}",
        selected.rect
    );
    for _ in 0..48 {
        mem_sys::local_reset();
        frame(
            &mut ui,
            &catalog,
            &mut state,
            &mut time,
            &[key(Event::KEY_PRESSED, input::Key::ArrowDown)],
        );
        assert_eq!(
            mem_sys::local_alloc_count(),
            0,
            "warm palette navigation includes the app and dylib"
        );
    }
    let unicode = "café";
    assert_eq!(
        frame(
            &mut ui,
            &catalog,
            &mut state,
            &mut time,
            &[
                key(Event::KEY_PRESSED, input::Key::Meta),
                key(Event::KEY_PRESSED, input::Key::KeyChar('a')),
                key(Event::KEY_RELEASED, input::Key::Meta),
                Event {
                    kind: Event::TEXT_INPUT,
                    text: Str {
                        ptr: unicode.as_ptr(),
                        len: unicode.len()
                    },
                    ..Default::default()
                }
            ]
        ),
        Some(Intent::CommandQuery(Query::new(unicode).unwrap()))
    );
    let suffix = " live";
    let edit_and_submit = [
        Event {
            kind: Event::TEXT_INPUT,
            text: Str {
                ptr: suffix.as_ptr(),
                len: suffix.len(),
            },
            ..Default::default()
        },
        key(Event::KEY_PRESSED, input::Key::Enter),
    ];
    assert_eq!(
        frame(&mut ui, &catalog, &mut state, &mut time, &edit_and_submit),
        Some(Intent::CommandQuery(Query::new("café live").unwrap())),
        "editing and submitting in one batch cannot activate the previous query"
    );
    assert_eq!(
        frame(
            &mut ui,
            &catalog,
            &mut state,
            &mut time,
            &[key(Event::KEY_PRESSED, input::Key::Enter)]
        ),
        None,
        "query changes must hide stale actions"
    );
    assert!(
        !ui.a11y_nodes()
            .iter()
            .any(|n| n.role == Role::ListItem as u32 && ui.a11y_name_of(n) == "Result 00"),
        "the previous rows disappear while the next query is pending"
    );
    catalog.commands = Some(results(state.command_query, &actions));
    frame(&mut ui, &catalog, &mut state, &mut time, &[]);
    assert_eq!(
        cursor_row(&ui),
        "Result 00",
        "a new query's results start at the first row"
    );
    let expected = catalog.commands.as_ref().unwrap().items[0].key;
    assert_eq!(
        frame(
            &mut ui,
            &catalog,
            &mut state,
            &mut time,
            &[key(Event::KEY_PRESSED, input::Key::Enter)]
        ),
        Some(Intent::ActivateCommand(expected))
    );
    state.apply(Intent::CloseCommands);
    frame(&mut ui, &catalog, &mut state, &mut time, &[]);
    state.apply(Intent::ShowCommands);
    frame(&mut ui, &catalog, &mut state, &mut time, &[]);
    for _ in 0..3 {
        frame(&mut ui, &catalog, &mut state, &mut time, &[]);
    }
    assert!(ui.text_input_focused(), "reopening restores input focus");
    assert_eq!(
        frame(
            &mut ui,
            &catalog,
            &mut state,
            &mut time,
            &[key(Event::KEY_PRESSED, input::Key::Escape)]
        ),
        Some(Intent::CloseCommands)
    );
    frame(&mut ui, &catalog, &mut state, &mut time, &[]);
    state.apply(Intent::ShowCommands);
    frame(&mut ui, &catalog, &mut state, &mut time, &[]);
    for kind in [Event::POINTER_PRESSED, Event::POINTER_RELEASED] {
        frame(
            &mut ui,
            &catalog,
            &mut state,
            &mut time,
            &[Event::pointer(kind, 0, 10.0, 200.0)],
        );
    }
    assert!(
        !state.commands_visible,
        "outside click dismisses without activating the sidebar"
    );
    assert_eq!(state.route, Route::Songs);
    state.apply(Intent::ShowCommands);
    frame(&mut ui, &catalog, &mut state, &mut time, &[]);
    assert_eq!(
        frame(
            &mut ui,
            &catalog,
            &mut state,
            &mut time,
            &[Event::new(Event::FOCUS_LOST)]
        ),
        None,
        "the palette stays while another window has the focus"
    );
    assert_eq!(
        frame(
            &mut ui,
            &catalog,
            &mut state,
            &mut time,
            &[key(Event::KEY_PRESSED, input::Key::Escape)]
        ),
        Some(Intent::CloseCommands)
    );
    frame(&mut ui, &catalog, &mut state, &mut time, &[]);
    state.apply(Intent::ShowShortcuts);
    for _ in 0..6 {
        frame(&mut ui, &catalog, &mut state, &mut time, &[]);
    }
    mem_sys::local_reset();
    frame(&mut ui, &catalog, &mut state, &mut time, &[]);
    assert_eq!(mem_sys::local_alloc_count(), 0);
    assert!(
        ui.a11y_nodes()
            .iter()
            .any(|n| ui.a11y_name_of(n) == "Keyboard shortcuts")
    );
    assert_eq!(
        frame(
            &mut ui,
            &catalog,
            &mut state,
            &mut time,
            &[key(Event::KEY_PRESSED, input::Key::Escape)]
        ),
        Some(Intent::CloseShortcuts)
    );
}

#[test]
fn expanded_versions_are_inserted_after_the_matching_work_and_playable() {
    let mut catalog = crate::tests::prepared(
        [
            (11, "Original"),
            (22, "Compilation"),
            (33, "Another release"),
        ]
        .into_iter()
        .map(|(id, album)| lw_core::Song {
            id: Some(id),
            title: "One song".into(),
            artist: "The artist".into(),
            album: album.into(),
            ..Default::default()
        })
        .collect(),
    );
    let query = Query::new("One song").unwrap();
    let mut ranked = results(query, &[]);
    let discovery = &mut Arc::get_mut(&mut ranked).unwrap().discovery;
    discovery.songs = vec![0];
    catalog.commands = Some(ranked);
    let mut state = ShellState::default();
    state.apply(Intent::ShowCommands);
    state.apply(Intent::CommandQuery(query));
    let player = PlayerView::default();
    let variants = |state: &ShellState| {
        let mut out = Vec::new();
        palette_entries(state, &catalog, &player, |entry, _| {
            if let PaletteEntry::Version(_, _) = entry {
                out.push(entry.pick(query, false));
            }
        });
        out
    };
    let row = catalog.row(0);
    assert!(variants(&state).is_empty());
    state.apply(Intent::ExpandSearchVersions(row.id));
    assert_eq!(variants(&state).len(), 2);
    assert!(variants(&state).iter().all(|intent| matches!(intent, Intent::ContinueListening { song, seconds: 0.0 } if *song != row.id)));
    state.apply(Intent::CommandQuery(query));
    assert!(variants(&state).is_empty());
}

#[cfg(debug_assertions)]
#[test]
fn closing_search_keeps_the_print_without_a_modal_or_editor() {
    let catalog = crate::tests::prepared(vec![]);
    let mut state = ShellState::default();
    let mut ui = crate::test_ui(pxui::Platform::Apple, Some(18), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    state.apply(Intent::ShowCommands);
    let draw = |ui: &mut Ui, state: &ShellState, t: f64, events: &[Event]| {
        crate::motion::begin_reference_poses();
        let mut intent = None;
        crate::testing::frame(
            ui,
            &FrameIn::new(1440.0, 900.0).time(t).events(events),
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
        (intent, crate::motion::end_reference_poses(ui).1)
    };
    draw(&mut ui, &state, 1.0, &[]);
    draw(&mut ui, &state, 2.0, &[]);
    assert!(
        ui.a11y_nodes()
            .iter()
            .any(|node| node.is_role(Role::Dialog))
    );
    let (intent, poses) = draw(
        &mut ui,
        &state,
        2.1,
        &[Event {
            kind: Event::KEY_PRESSED,
            code: input::Key::Escape.code(),
            ..Default::default()
        }],
    );
    assert_eq!(intent, Some(Intent::CloseCommands));
    assert!(
        poses
            .iter()
            .any(|(name, _, alpha)| *name == "closing-print" && *alpha > 0.0)
    );
    state.apply(intent.unwrap());
    let (_, poses) = draw(&mut ui, &state, 2.16, &[]);
    assert!(
        poses
            .iter()
            .any(|(name, _, alpha)| *name == "closing-print" && *alpha > 0.0)
    );
    assert!(
        ui.a11y_nodes()
            .iter()
            .all(|node| !node.is_role(Role::Dialog))
    );
    assert!(!ui.text_input_focused());
}

#[test]
fn desktop_search_reopen_and_type_without_warm_allocations() {
    mem_sys::set_peer(pxui::library_counter);
    let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let catalog = crate::tests::prepared(Vec::new());
    let mut state = ShellState::default();
    // The production replay opens at phase 0, types from 17 and closes at 32.
    for index in 0_usize..182 {
        let phase = index.checked_sub(2).map(|i| i % 40);
        let mut events = [Event::default(); 1];
        let events: &[_] = match phase {
            Some(0) => {
                state.apply(Intent::ShowCommands);
                &[]
            }
            Some(32) => {
                state.apply(Intent::CloseCommands);
                &[]
            }
            Some(p @ 17..=21) => {
                let ch = &"Track"[p - 17..p - 16];
                events[0] = Event {
                    kind: Event::TEXT_INPUT,
                    text: Str {
                        ptr: ch.as_ptr(),
                        len: ch.len(),
                    },
                    ..Default::default()
                };
                &events
            }
            _ => &[],
        };
        let mut intent = None;
        mem_sys::local_reset();
        crate::testing::frame(
            &mut ui,
            &FrameIn::new(1440.0, 872.0)
                .time(1.0 + index as f64 * 0.01625)
                .events(events),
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
        if let Some(intent) = intent {
            state.apply(intent);
        }
        if index >= 82 {
            assert_eq!(mem_sys::local_alloc_count(), 0, "frame {}", index + 1);
        }
        if phase == Some(21) {
            assert_eq!(state.command_query.as_str(), "Track");
        }
    }
}
