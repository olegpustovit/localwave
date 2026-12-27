use super::*;
/// The page heading: 34 points, medium, tracked in, on a 34-point line.
/// The desktop Find field (`localwave-search` / `DESKTOP`): search traits (no autocorrect or capitalization), Done ends editing.
const FIND_DESKTOP: pxui::SearchField = pxui::SearchField::DEFAULT
    .name("Find songs")
    .action(pxui::ReturnKey::Done)
    .variant(variant::DESKTOP);
/// Swift's phone Find field (`localwave-search` / `COMPACT`), with its prompt.
const FIND_COMPACT: pxui::SearchField = FIND_DESKTOP
    .variant(variant::COMPACT)
    .placeholder(super::commands::SEARCH_PROMPT)
    .name("Search your library");
const HEADING: Label = Label::BODY
    .size(34.0)
    .line_height(34.0)
    .weight(500)
    .tracking(-0.025)
    .lines(1)
    .grow()
    .h_px(34.0)
    .whole_pixels()
    .color(INK);
use crate::browse::Query;
use crate::catalog::{Catalog, Route};
use crate::{Intent, PlayerView};

pub(super) fn header(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    width: f32,
    intent: &mut Option<Intent>,
) {
    let collection = state.collection(catalog);
    // Swift's desktop results page: "Search", “query”, "N songs · M albums · F folders", no field.
    let results = state.route == Route::Find && state.find_results;
    let find_summary = state.find_view(catalog).and_then(|view| view.find.as_ref());
    let kind = list_kind(catalog, state);
    let root = Node::column()
        .w(Size::Grow)
        .h(Size::Fit)
        .padding(Edges::new(32.0, 28.0, 32.0, 0.0));
    ui.column(root, |ui| {
        if results {
            spacer(ui, "results-caption-gap", 6.0);
            ui.label("Search", BODY_DIM.grow());
        }
        if let Some(kind) = kind {
            spacer(ui, "kind-gap", 6.0);
            ui.label(kind, CAPTION.grow());
        }
        let title = match state.route {
            Route::Find if results => {
                find_summary.map_or("“…”", |summary| summary.title.as_str())
            }
            Route::Albums => "Albums",
            Route::Artists => "Artists",
            Route::Find => "Find",
            _ => collection.map_or("Songs", |group| group.title.as_str()),
        };
        let heading = container(
            ui,
            "heading-row",
            Axis::Row,
            Size::Grow,
            Size::Px(34.0),
            &PAPER_FILL,
        );
        // Swift's desktop heading has no refresh key: catalogs refresh on library changes (the phone pulls to refresh)
        ui.within(&heading, &mut |ui| {
            ui.label(title, HEADING);
        });
        if state.route == Route::Find && !results {
            ui.id("find-query", |ui| {
                ui.column(Node::column().h_px(44.0), |ui| {
                    ui.view_of(
                        "find-query",
                        &(state.query_revision, state.find_focus),
                        |ui| {
                            if let Some(value) = ui
                                .search_field("find-songs", state.query.as_str(), &FIND_DESKTOP)
                                .changed
                            {
                                *intent = Some(
                                    Query::new(value).map_or(Intent::SearchTooLong, Intent::Search),
                                );
                            }
                        },
                    );
                });
            });
            find_tokens(ui, state, (width - 64.0).max(1.0), intent);
        }
        spacer(ui, "heading-subtitle-gap", 6.0);
        ui.label(
            if state.query_too_long && state.route == Route::Find {
                "Search text is too long. Shorten it."
            } else if state.route == Route::Find && state.query.as_str().trim().is_empty() {
                "Search titles, artists, albums or add a filter"
            } else if state.route == Route::Find && collection.is_none() {
                "Searching…"
            } else if state.route == Route::Find {
                find_summary.map_or("Searching…", |summary| summary.summary.as_str())
            } else if state.route == Route::Songs {
                "Click a header to sort. Double-click or Return plays."
            } else if state.route == Route::Artists {
                "Sorted ignoring “The”"
            } else if state.route == Route::Albums {
                &catalog.library_subtitle
            } else {
                collection.map_or("Browse your library", |group| group.subtitle.as_str())
            },
            BODY_DIM.grow(),
        );
        spacer(ui, "heading-bottom-gap", 18.0);
        if state.route == Route::Albums {
            albums::toolbar(ui, catalog, state, intent);
        }
        if state.route == Route::Albums {
            ui.node(
                "heading-divider",
                Node::column()
                    .w_px(width)
                    .h_px(1.0)
                    .margin(Edges::ZERO.l(-32.0).r(-32.0))
                    .look(LINE_FILL),
            );
            spacer(ui, "album-header-bottom", 1.0);
        } else if state.route == Route::Find {
            find::toolbar(ui, catalog, state, intent);
        } else if kind.is_some() {
            list_tools(
                ui,
                state,
                collection.is_some_and(|group| !group.ids.is_empty()),
                intent,
            );
        }
    });
}

/// Swift's list pages lead with their kind: "Automatic list" (Favorites and the smart lists) or "List" (a playlist).
pub(super) fn list_kind(catalog: &Catalog, state: &ShellState) -> Option<&'static str> {
    match (
        state.route,
        state.collection(catalog).map(|group| &*group.context),
    ) {
        (Route::Collection(_), Some(lw_core::context::PlaybackContext::Automatic(_))) => {
            Some("Automatic list")
        }
        (Route::Collection(_), Some(lw_core::context::PlaybackContext::Playlist { .. })) => {
            Some("List")
        }
        _ => None,
    }
}

/// The desktop heading's height over a song table: 28 above the 34-point title, 6 and the 19.6-point line under it, 18 below; a
/// list page adds its kind's line (6 and 18.2) and its tools (30, 14 and the hairline).
pub(super) fn height(catalog: &Catalog, state: &ShellState) -> f32 {
    105.6
        + if list_kind(catalog, state).is_some() {
            6.0 + 18.2 + 30.0 + 15.0
        } else {
            0.0
        }
}

/// Swift's `desktopPlayTools`: Play and Shuffle keys, 14 points over a hairline across the page.
fn list_tools(ui: &mut Ui, state: &ShellState, enabled: bool, intent: &mut Option<Intent>) {
    let tools = ui.node("list-tools", Node::column().w(Size::Grow).h_px(30.0 + 15.0));
    ui.within(&tools, &mut |ui| {
        ui.row(Node::row().w(Size::Grow).h_px(30.0).gap(8.0), |ui| {
            if ui
                .button(
                    "play",
                    "Play",
                    &TOOL
                        .icon(icon_drawing(Icon::Play))
                        .icon_size(16.0)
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
                    &TOOL
                        .icon(icon_drawing(Icon::Shuffle))
                        .icon_size(16.0)
                        .disabled(!enabled),
                )
                .clicked
            {
                *intent = Some(Intent::ShuffleCollection);
            }
            ui.node("list-tools-space", Node::stack().w(Size::Grow).h_px(0.0));
            let more = ui.view_of("list-more-ink", &state.entry_revision, |ui| {
                let more = ui.button(
                    "more",
                    "More",
                    &TOOL.icon(icon_drawing(Icon::More)).icon_size(16.0),
                );
                if more.clicked {
                    let key = ui.rect(&more.handle);
                    *intent = Some(Intent::PageMenu((key.x + key.w, key.y + key.h)));
                }
            });
            ui.set_node_layout(&more, &Node::row().w(Size::Fit).h_px(30.0));
            crate::motion::enter(
                ui,
                &more,
                state.entry_revision,
                (0.0, 0.0),
                crate::motion::BASE,
                0.0,
            );
        });
    });
    ui.canvas_over(&tools, move |paint, rect| {
        paint.fill(
            Rect::new(rect.x - 32.0, rect.y + rect.h - 1.0, rect.w + 64.0, 1.0),
            Fill::new(Rgba::token(LINE)).fractional(),
        )
    });
}

/// Swift's compact Find header: caption, 26 pt query field with an ink rule, filter chips, then
/// either the usage hint or the "Songs N" section label (with Play/Keep offline beneath).
pub(super) fn compact_find(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    width: f32,
    intent: &mut Option<Intent>,
) {
    let revision = crate::hash((
        state.revision,
        (state.selecting, state.selection_revision, state.find_focus),
        std::sync::Arc::as_ptr(&catalog.library) as usize,
        catalog
            .view
            .as_ref()
            .map_or(0, |view| std::sync::Arc::as_ptr(view) as usize),
    ));
    ui.id("find-heading", |ui| {
        ui.column(Node::column(), |ui| {
            ui.view_of("page-heading", &revision, |ui| {
                // Select mode swaps the whole heading for Swift's selection header.
                if state.selecting {
                    let rows = state.collection(catalog).map_or(0, |c| c.rows.len());
                    super::compact::list::selection_header(
                        ui,
                        state.marked_count(),
                        rows,
                        rows,
                        intent,
                    );
                    return;
                }
                ui.column(
                    Node::column()
                        .w(Size::Grow)
                        .h(Size::Fit)
                        .padding(Edges::new(16.0, 12.0, 16.0, 0.0)),
                    |ui| {
                        let field = ui.view_of("find-field-motion", &revision, |ui| {
                            ui.label("Find", TEXT_13.grow().h_px(18.2).color(SECONDARY));
                            ui.column(Node::column().h_px(52.0), |ui| {
                                ui.view_of("find-query", &state.query_revision, |ui| {
                                    let field = ui.search_field(
                                        "find-songs",
                                        state.find_draft.text.as_str(),
                                        &FIND_COMPACT,
                                    );
                                    let editor = field.response.handle;
                                    if let Some(value) = field.changed {
                                        *intent = Some(
                                            Query::new(value)
                                                .map_or(Intent::SearchTooLong, |text| {
                                                    state.find_draft.intent(text, false)
                                                }),
                                        );
                                    } else if state.find_draft.text.as_str().is_empty()
                                        && ui.key_pressed_in(
                                            &editor,
                                            KeyCode::Backspace,
                                            Mods::NONE,
                                        )
                                        && !state.query.as_str().trim().is_empty()
                                    {
                                        *intent = Some(Intent::DropFindFilter { palette: false });
                                    }
                                    if intent.is_none()
                                        && !state.query.as_str().trim().is_empty()
                                        && ui.key_pressed_in(&editor, KeyCode::Enter, Mods::NONE)
                                    {
                                        *intent = Some(Intent::RememberSearch(state.query));
                                    }
                                    ui.focus_default(&editor);
                                    if state.find_focus != 0
                                        && ui.state(&editor, 0) != state.find_focus as i64
                                    {
                                        ui.focus_box(&editor);
                                        ui.set_state(&editor, state.find_focus as i64);
                                    }
                                });
                            });
                        });
                        super::find::tab_enter(ui, &field, state, 0);
                        let band = ui.view_of("find-band-motion", &revision, |ui| {
                            if state.query.as_str().trim().is_empty() {
                                let recent = ui.scroll_view(
                                    "recent-searches",
                                    Node::row()
                                        .w_px((width - 32.0).max(0.0))
                                        .h_px(56.0)
                                        .align(Align::Center)
                                        .gap(if width <= 375.0 { 12.0 } else { 16.0 }),
                                    |ui| super::find::recent_searches(ui, state, false, intent),
                                );
                                ui.set_node_layout(
                                    &recent,
                                    &ui.node_layout(&recent).padding(Edges::ZERO),
                                );
                                ui.style(&recent, &BARE, State::default());
                            } else {
                                let mut change = |result: Option<Query>| {
                                    *intent =
                                        Some(result.map_or(Intent::SearchTooLong, Intent::Search))
                                };
                                ui.row(
                                    Node::row()
                                        .w_px((width - 16.0).max(0.0))
                                        .h_px(56.0)
                                        .align(Align::Center)
                                        .gap(8.0),
                                    |ui| {
                                        super::find::filter_strip(
                                            ui,
                                            catalog,
                                            state.query,
                                            &mut change,
                                        );
                                    },
                                );
                            }
                        });
                        super::find::tab_enter(ui, &band, state, 1);
                        if state.query_too_long {
                            ui.label(
                                "Search text is too long. Shorten it.",
                                FOOTNOTE.grow().h_px(36.0),
                            );
                        } else if let Some(summary) = state
                            .find_view(catalog)
                            .and_then(|view| view.find.as_ref())
                            .filter(|summary| {
                                !state.query.as_str().trim().is_empty()
                                    && summary.discovery.empty_facts.is_empty()
                                    && summary.discovery.top.is_none()
                                    && summary.discovery.all_song_ids.is_empty()
                                    && summary.discovery.lyrics.is_empty()
                                    && summary.discovery.lists.is_empty()
                                    && summary.actions.is_empty()
                            })
                        {
                            let label = if catalog
                                .view
                                .as_ref()
                                .is_some_and(|view| view.collection.rows.is_empty())
                            {
                                "Nothing found"
                            } else {
                                &summary.label
                            };
                            // The legacy song list still offers its selection action.
                            spacer(ui, "songs-gap", 8.0);
                            ui.row(
                                Node::row().align(Align::Center).w(Size::Grow).h_px(18.2),
                                |ui| {
                                    ui.column(Node::column().w(Size::Grow).h(Size::Fit), |ui| {
                                        ui.label(label, SECTION_CAPTION);
                                    });
                                    if super::compact::list::select_for_assistive(ui) {
                                        *intent = Some(Intent::SelectMode(true));
                                    }
                                },
                            );
                            spacer(ui, "rows-gap", 8.0);
                        }
                    },
                );
            });
        });
    });
}

pub(super) fn header_view(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    width: f32,
    intent: &mut Option<Intent>,
) {
    let revision = crate::hash((
        state.revision,
        width.to_bits(),
        std::sync::Arc::as_ptr(&catalog.library) as usize,
        catalog
            .view
            .as_ref()
            .map_or(0, |view| std::sync::Arc::as_ptr(view) as usize),
    ));
    ui.id("page-heading", |ui| {
        ui.column(Node::column(), |ui| {
            ui.view_of("page-heading", &revision, |ui| {
                header(ui, catalog, state, width, intent)
            });
        });
    });
}

/// The desktop index keeps its editor above every result state.
fn desktop_find(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    player: &PlayerView<'_>,
    (width, height): (f32, f32),
    intent: &mut Option<Intent>,
) {
    let margin = if width > 900.0 && state.find_group.is_none() {
        160.0
    } else {
        0.0
    };
    ui.column(
        Node::column()
            .w(Size::Grow)
            .padding(Edges::new(32.0 + margin, 8.0, 32.0, 0.0)),
        |ui| {
            ui.column(Node::column().w(Size::Grow).h_px(48.0), |ui| {
                let field = ui.search_field(
                    "find-index-editor",
                    state.find_draft.text.as_str(),
                    &FIND_DESKTOP
                        .variant(variant::FIND_INDEX)
                        .placeholder(super::commands::SEARCH_PROMPT)
                        .name("Search your library"),
                );
                let editor = field.response.handle;
                if let Some(text) = field.changed {
                    *intent = Some(Query::new(text).map_or(Intent::SearchTooLong, |text| {
                        state.find_draft.intent(text, false)
                    }));
                } else if state.find_draft.text.as_str().is_empty()
                    && ui.key_pressed_in(&editor, KeyCode::Backspace, Mods::NONE)
                    && !state.query.as_str().trim().is_empty()
                {
                    *intent = Some(Intent::DropFindFilter { palette: false });
                }
                if state.find_focus != 0 && ui.state(&editor, 0) != state.find_focus as i64 {
                    ui.focus_box(&editor);
                    ui.set_state(&editor, state.find_focus as i64);
                }
            });
            let empty = state.query.as_str().trim().is_empty();
            ui.row(
                Node::row()
                    .w(Size::Grow)
                    .h_px(44.0)
                    .gap(if empty { 20.0 } else { 0.0 })
                    .align(Align::Center),
                |ui| {
                    if empty {
                        super::find::recent_searches(ui, state, true, intent);
                        return;
                    }
                    let tabs = state.find_view(catalog).and_then(|view| view.find.as_ref());
                    let band_width = width - margin - 64.0;
                    let has_tabs = tabs.is_some_and(|summary| {
                        super::find::result_tabs(
                            ui,
                            &summary.discovery,
                            state.find_group,
                            Some((band_width - 24.0 - 68.0).max(0.0)),
                            intent,
                        )
                    });
                    if has_tabs {
                        ui.node("filter-gap", Node::row().w(Size::Grow).min_w(24.0));
                    }
                    super::find::page_filters(
                        ui,
                        catalog,
                        state.query,
                        band_width - if has_tabs { 88.0 } else { 0.0 },
                        intent,
                    );
                },
            );
        },
    );
    ui.node(
        "find-header-rule",
        Node::row().w(Size::Grow).h_px(1.0).look(LINE_FILL),
    );
    if state.query_too_long {
        ui.label(
            "Search text is too long. Shorten it.",
            FOOTNOTE.grow().h_px(56.0),
        );
    } else if state.query.as_str().trim().is_empty() {
        super::find::home(ui, catalog, state, player, Some(width), intent);
    } else if !super::find::discovery_results(ui, catalog, state, player, Some(width), intent) {
        if state
            .collection(catalog)
            .is_some_and(|group| !group.rows.is_empty())
        {
            songs::table(
                ui,
                catalog,
                state,
                player,
                (width, (height - 101.0).max(0.0)),
                intent,
            );
            return;
        }
        let status = if state.collection(catalog).is_some() {
            "Nothing found"
        } else {
            "Searching…"
        };
        ui.label(status, FOOTNOTE.grow().h_px(56.0));
    }
}

pub(super) fn content(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    player: &PlayerView<'_>,
    viewport: Rect,
    intent: &mut Option<Intent>,
) {
    let size = (viewport.w, viewport.h);
    ui.column(
        Node::column().w(Size::Grow).h(Size::Grow),
        |ui| match state.route {
            Route::Albums => albums::gallery(ui, catalog, state, player, viewport, intent),
            Route::Artists => artists::table(ui, catalog, state, player, size, intent),
            Route::Lists => compact::collections(ui, catalog, player, state, true, intent),
            Route::Find if !state.selecting => {
                desktop_find(ui, catalog, state, player, size, intent)
            }
            Route::Artist(_) => artist_page::view(ui, catalog, state, player, size.0, intent),
            _ => songs::table(ui, catalog, state, player, size, intent),
        },
    );
}

pub(super) fn find_tokens(
    ui: &mut Ui,
    state: &ShellState,
    width: f32,
    intent: &mut Option<Intent>,
) {
    const TOKENS: [&str; 2] = ["offline", "unplayed"];
    let revision = crate::hash((state.query_revision, width.to_bits()));
    ui.id("find-tokens", |ui| {
        ui.column(Node::column().w_px(width), |ui| {
            ui.view_of("find-tokens", &revision, |ui| {
                let flow = Node::row()
                    .gap(6.0)
                    .w_px(width)
                    .wrap()
                    .row_gap(6.0)
                    .h(Size::Fit)
                    .padding(Edges::ZERO.b(12.0));
                ui.row(flow, |ui| {
                    for (index, token) in TOKENS.into_iter().enumerate() {
                        if ui
                            .checkbox(
                                Key::Id(index as i64),
                                token,
                                state.query.has_token(token),
                                &CHIP,
                            )
                            .changed
                        {
                            *intent = Some(
                                state
                                    .query
                                    .toggle_token(token)
                                    .map_or(Intent::SearchTooLong, Intent::Search),
                            );
                        }
                    }
                });
            });
        });
    });
}

#[cfg(test)]
#[test]
fn desktop_find_keeps_filter_reachable_beside_result_tabs() {
    use crate::browse::{FindGroup, Request, Scope, Sort};
    let mut catalog = crate::tests::prepared(vec![lw_core::Song {
        id: Some(1),
        title: "Signal song".into(),
        artist: "Signal artist".into(),
        album: "Signal release".into(),
        release_year: Some(2008),
        ..Default::default()
    }]);
    let query = Query::new("Signal").unwrap();
    let mut state = ShellState::default();
    state.apply(Intent::Navigate(Route::Find));
    state.apply(Intent::Search(query));
    let search = catalog.discovery_search(query.as_str());
    catalog.project(
        Request {
            commands: None,
            scope: Scope::Find,
            query,
            sort: Sort::Original,
            ascending: true,
        },
        vec![0],
    );
    std::sync::Arc::make_mut(catalog.view.as_mut().unwrap())
        .find
        .as_mut()
        .unwrap()
        .discovery = search;
    for (width, pane) in [(1024.0, 472.0), (880.0, 880.0)] {
        let mut ui = crate::test_ui(pxui::Platform::Apple, None, &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let draw = |ui: &mut Ui| {
            let mut intent = None;
            let frame = pxui::FrameIn::new(width, 768.0).reduced_motion(true);
            crate::testing::frame(ui, &frame, &mut |ui| {
                ui.column(Node::column().w_px(pane).h(Size::Grow), |ui| {
                    desktop_find(
                        ui,
                        &catalog,
                        &state,
                        &PlayerView::default(),
                        (pane, 768.0),
                        &mut intent,
                    );
                });
            })
            .unwrap();
            intent
        };
        let node = |ui: &Ui, role, name| {
            *ui.a11y_nodes()
                .iter()
                .find(|node| node.is_role(role) && ui.a11y_name_of(node) == name)
                .unwrap_or_else(|| panic!("missing {name} at {width}"))
        };
        let activate = |ui: &mut Ui, role, name| {
            ui.inject_a11y(&[pxui::A11yAction {
                id: node(ui, role, name).id,
                action_code: 1,
                ..Default::default()
            }]);
            draw(ui)
        };
        draw(&mut ui);
        let filter = node(&ui, Role::Button, "Filter");
        let all = node(&ui, Role::Tab, "All");
        assert_eq!(
            (filter.rect.x + filter.rect.w, filter.rect.h),
            (pane - 32.0, 28.0)
        );
        assert!(all.rect.x + all.rect.w <= filter.rect.x);
        assert_eq!(
            activate(&mut ui, Role::Tab, "Songs"),
            Some(Intent::FindGroup(Some(FindGroup::Songs)))
        );
        assert_eq!(activate(&mut ui, Role::Button, "Filter"), None);
        assert_eq!(
            activate(&mut ui, Role::MenuItem, "On this device"),
            query.toggle_token("offline").map(Intent::Search)
        );
    }
}
