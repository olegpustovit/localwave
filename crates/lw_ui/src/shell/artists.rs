//! The artist index shares its prepared order, filter and row content across both layouts.
use super::library_rows;

use super::theme::TOOL;
use super::*;
use crate::catalog::{
    ArtistSort,
    artist_index::{ArtistIndex, ArtistIndexRow, LETTERS},
};

const BAND: f32 = 76.0;
const PHONE_BAND: f32 = 52.0;
const HEAD: f32 = 37.3;
const LETTER_STRIP: f32 = 37.0;
const DESKTOP_ROW: f32 = 38.0;
const PHONE_ROW: f32 = 64.0;
const GROUPS: [&str; 9] = ["#", "A–C", "D–F", "G–I", "J–L", "M–O", "P–R", "S–U", "V–Z"];
const GROUP_STARTS: [usize; 10] = [0, 1, 4, 7, 10, 13, 16, 19, 22, 27];
const SCOPES: [&str; 2] = ["Main artists", "Everyone"];
const COLUMNS: [&str; 6] = ["Name", "Releases", "Songs", "Remixes", "Plays", "Added"];
const ASCENDING: [&str; 6] = [
    "Name ↑",
    "Releases ↑",
    "Songs ↑",
    "Remixes ↑",
    "Plays ↑",
    "Added ↑",
];
const DESCENDING: [&str; 6] = [
    "Name ↓",
    "Releases ↓",
    "Songs ↓",
    "Remixes ↓",
    "Plays ↓",
    "Added ↓",
];
const FILTER: pxui::SearchField = pxui::SearchField::DEFAULT
    .name("Filter artists")
    .placeholder("Filter artists")
    .variant(variant::CATALOG_FILTER);
const SCOPE_BUTTON: pxui::Button = TOOL
    .variant(variant::KEY)
    .size(Size::Fit, Size::Px(30.0))
    .pad(Edges::ZERO.l(10.0).r(10.0))
    .gap(6.0)
    .label(TEXT_13.color(SECONDARY));
const NUMBER: Label = MONO_12.align(pxui::TextAlign::End).color(SECONDARY);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Controls {
    pub(super) all: bool,
    pub(super) sort: ArtistSort,
    pub(super) reverse: bool,
    pub(super) query: Query,
    pub(super) filter: bool,
}

pub(super) struct Projection {
    source: std::sync::Weak<ArtistIndex>,
    motion: library_rows::Motion,
    controls: Controls,
    positions: Vec<usize>,
    query_key: String,
    first: [Option<usize>; 27],
    counts: [usize; 2],
    revision: u64,
}

impl Default for Projection {
    fn default() -> Self {
        Self {
            source: std::sync::Weak::new(),
            motion: library_rows::Motion::default(),
            controls: Controls::default(),
            positions: Vec::new(),
            query_key: String::new(),
            first: [None; 27],
            counts: [0; 2],
            revision: 0,
        }
    }
}

impl Projection {
    fn update(
        &mut self,
        source: &std::sync::Arc<ArtistIndex>,
        controls: Controls,
        epoch: u64,
        now: f64,
    ) {
        let same_catalog = self.source.as_ptr() == std::sync::Arc::as_ptr(source);
        let changed = self.controls != controls;
        self.motion.scenes(now, epoch, same_catalog && changed);
        if same_catalog && !changed {
            return;
        }
        self.source = std::sync::Arc::downgrade(source);
        let previous = self.controls;
        self.controls = controls;
        self.revision = self.revision.wrapping_add(1);
        if !same_catalog {
            self.positions
                .reserve(source.rows.len().saturating_sub(self.positions.len()));
            // Unicode compatibility decomposition can expand one code point into many characters.
            if self.query_key.capacity() == 0 {
                self.query_key
                    .reserve_exact(crate::browse::MAX_QUERY_BYTES * 18);
            }
        }
        if previous.query != controls.query {
            lw_core::discovery::normalize_into(controls.query.as_str(), &mut self.query_key);
        }
        if self.query_key.is_empty()
            || same_catalog
                && (
                    previous.query,
                    previous.all,
                    previous.sort,
                    previous.reverse,
                ) == (
                    controls.query,
                    controls.all,
                    controls.sort,
                    controls.reverse,
                )
        {
            return;
        }
        self.positions.clear();
        self.positions.reserve(source.rows.len());
        self.first.fill(None);
        self.counts.fill(0);
        let query = &self.query_key;
        for &artist in source.order(controls.sort, !controls.reverse) {
            let row = &source.rows[artist];
            if !matches(&row.name_key, query) {
                continue;
            }
            self.counts[1] += 1;
            self.counts[0] += usize::from(source.main[artist]);
            if controls.all || source.main[artist] {
                self.first[row.letter].get_or_insert(self.positions.len());
                self.positions.push(artist);
            }
        }
    }
}

fn matches(name: &str, query: &str) -> bool {
    let mut words = query.split_whitespace();
    let Some(first) = words.next() else {
        return true;
    };
    if words.clone().next().is_none() {
        return name.contains(first);
    }
    std::iter::once(first)
        .chain(words)
        .all(|word| name.split_whitespace().any(|part| part.starts_with(word)))
}

fn columns(width: f32) -> [(usize, f32); 6] {
    if width < 680.0 {
        [
            (0, (width - 224.0).max(0.0)),
            (1, 80.0),
            (2, 60.0),
            (5, 84.0),
            (3, 0.0),
            (4, 0.0),
        ]
    } else {
        let flexible = (width - 296.0) * 0.5;
        [
            (0, flexible),
            (1, flexible),
            (2, 64.0),
            (3, 80.0),
            (4, 64.0),
            (5, 88.0),
        ]
    }
}

pub(super) fn cover(
    ui: &mut Ui,
    row: &ArtistIndexRow,
    catalog: &Catalog,
    player: &PlayerView<'_>,
    points: f32,
) -> Handle {
    let art = ui.node(
        "artist-artwork",
        Node::stack().w_px(points).h_px(points).look(PANEL_FILL),
    );
    paint_artwork(
        ui,
        &art,
        row.cover_row.map(|index| catalog.row(index)),
        points,
        player.artwork,
    );
    ui.a11y_name(&art, "Artist artwork");
    if row.cover_row.is_none() {
        ui.within(&art, &mut |ui| {
            ui.label(
                &row.initials,
                Label::BODY
                    .size(points * 0.38)
                    .line_height(points)
                    .h_px(points)
                    .grow()
                    .align(pxui::TextAlign::Center)
                    .weight(500)
                    .color(SECONDARY),
            );
        });
    }
    art
}

fn boundaries(ui: &mut Ui, handle: &Handle, (left, right): (f32, f32), top: bool, bottom: bool) {
    ui.canvas_over(handle, move |paint, rect| {
        let ink = Fill::new(Rgba::token(LINE)).fractional();
        if top {
            paint.fill(
                Rect::new(
                    rect.x + left,
                    rect.y.floor(),
                    (rect.w - left - right).max(0.0),
                    1.0,
                ),
                ink,
            );
        }
        if bottom {
            paint.fill(
                Rect::new(
                    rect.x + left,
                    (rect.y + rect.h - 1.0).floor(),
                    (rect.w - left - right).max(0.0),
                    1.0,
                ),
                ink,
            );
        }
    });
}

fn controls(
    ui: &mut Ui,
    state: &ShellState,
    counts: [usize; 2],
    width: f32,
    phone: bool,
    intent: &mut Option<Intent>,
) {
    let controls = state.artist_controls;
    let narrow = width < 680.0;
    ui.row(
        Node::row()
            .w(Size::Grow)
            .h_px(if phone { PHONE_BAND } else { BAND })
            .padding(if phone {
                Edges::ZERO.l(16.0).r(10.0)
            } else {
                Edges::new(32.0, 24.0, 32.0, 16.0)
            })
            .gap(if phone {
                8.0
            } else if narrow {
                12.0
            } else {
                24.0
            })
            .align(Align::Center),
        |ui| {
            if !phone {
                ui.label(
                    "Artists",
                    Label::BODY
                        .size(34.0)
                        .line_height(36.0)
                        .h_px(36.0)
                        .tracking(-0.025)
                        .weight(500)
                        .color(INK),
                );
            }
            if !phone || !controls.filter {
                ui.row(Node::row().w(Size::Fit).gap(4.0), |ui| {
                    for (i, label) in SCOPES.into_iter().enumerate() {
                        let chosen = controls.all == (i == 1);
                        ui.id(Key::Id(i as i64), |ui| {
                            let response = if phone {
                                ui.checkbox(
                                    "scope",
                                    label,
                                    chosen,
                                    &CHIP.variant(variant::ARTIST_SCOPE),
                                )
                            } else {
                                ui.button_content(
                                    "scope",
                                    &SCOPE_BUTTON.selected(chosen).name(label),
                                    |ui, _| {
                                        ui.label(
                                            label,
                                            TEXT_13.color(if chosen { INK } else { SECONDARY }),
                                        );
                                        if !narrow {
                                            let mut buffer = [0; 24];
                                            ui.label(
                                                stack_fmt(
                                                    &mut buffer,
                                                    format_args!("{}", counts[i]),
                                                ),
                                                FOOTNOTE,
                                            );
                                        }
                                    },
                                )
                            };
                            if response.clicked {
                                *intent = Some(Intent::ArtistEveryone(i == 1));
                            }
                        });
                    }
                });
            }
            if phone && !controls.filter {
                ui.node("gap", Node::DEFAULT.w(Size::Grow));
                phone_sort(ui, controls.sort, intent);
            }
            if !phone || controls.filter {
                if !narrow {
                    ui.node("gap", Node::DEFAULT.w(Size::Grow));
                }
                ui.column(
                    Node::column().w(if narrow { Size::Grow } else { Size::Px(200.0) }),
                    |ui| {
                        let filter = if phone {
                            FILTER.variant(variant::CATALOG_FILTER_PHONE).placeholder(
                                if controls.all {
                                    "Filter everyone"
                                } else {
                                    "Filter main artists"
                                },
                            )
                        } else {
                            FILTER
                        };
                        let field = ui.search_field("filter", controls.query.as_str(), &filter);
                        let query = field.changed.and_then(Query::new);
                        let editor = field.response.handle;
                        if let Some(query) = query {
                            *intent = Some(Intent::ArtistQuery(query));
                        }
                        if phone && state.artist_filter_focus.replace(false) {
                            ui.focus_box(&editor);
                        }
                    },
                );
            }
            if phone
                && ui
                    .button(
                        "filter-toggle",
                        if controls.filter { "Done" } else { "Filter" },
                        &compact::list::WORD
                            .size(Size::Px(44.0), Size::Px(44.0))
                            .label(TEXT_14.color(SECONDARY)),
                    )
                    .clicked
            {
                *intent = Some(Intent::ArtistFilter(!controls.filter));
            }
        },
    );
}

fn phone_sort(ui: &mut Ui, sort: ArtistSort, intent: &mut Option<Intent>) {
    let caption = [
        "Name ↓",
        "Releases ↓",
        "Songs ↓",
        "Remixes ↓",
        "Played ↓",
        "Added ↓",
    ][sort as usize];
    if ui
        .button(
            "sort",
            caption,
            &compact::list::WORD
                .label(TEXT_14.color(SECONDARY))
                .name("Sort artists"),
        )
        .clicked
    {
        *intent = Some(Intent::ArtistSortSheet(true));
    }
}

pub(super) fn sort_sheet(ui: &mut Ui, sort: ArtistSort, intent: &mut Option<Intent>) {
    const ACTION: pxui::Button = pxui::Button::DEFAULT
        .variant(variant::ROW)
        .size(Size::Grow, Size::Px(48.0))
        .align(Justify::Start)
        .pad(Edges::ZERO.l(16.0).r(16.0))
        .label(ROW_TITLE);
    action_menu::sheet_plate(ui);
    let modal = ui.modal(
        "artist-sort-menu",
        &pxui::Overlay::DEFAULT
            .present(pxui::Presentation::Bottom)
            .dismiss(pxui::DismissOpts::DEFAULT.fraction(64.0 / 251.0))
            .name("Sort by"),
        |ui| {
            rule(ui, "top", false);
            ui.row(
                Node::row()
                    .w(Size::Grow)
                    .h_px(16.0)
                    .justify(Justify::Center)
                    .padding(Edges::ZERO.t(6.0)),
                |ui| {
                    ui.node("handle", Node::row().w_px(36.0).h_px(3.0).look(LINE_FILL));
                },
            );
            ui.column(Node::column().w(Size::Grow).h_px(33.0).pad_x(16.0), |ui| {
                ui.label("Sort by", ROW_TITLE.weight(500));
            });
            rule(ui, "header-rule", false);
            ui.column(
                Node::column()
                    .w(Size::Grow)
                    .h_px(200.0)
                    .padding(Edges::ZERO.t(4.0).b(4.0)),
                |ui| {
                    for (choice, label) in [
                        (ArtistSort::Name, "Name"),
                        (ArtistSort::Songs, "Songs"),
                        (ArtistSort::Added, "Recently added"),
                        (ArtistSort::Plays, "Most played"),
                    ] {
                        ui.id(Key::Id(choice as i64), |ui| {
                            let item = ui.button("choice", label, &ACTION.selected(sort == choice));
                            if sort == choice {
                                ui.canvas_over(&item.handle, |paint, rect| {
                                    paint_icon(
                                        paint,
                                        Icon::Check,
                                        rect.x + rect.w - 34.0,
                                        rect.y + 15.0,
                                        Rgba::token(INK),
                                    );
                                });
                            }
                            if item.clicked {
                                *intent = Some(Intent::ArtistSort(choice, false));
                            }
                        });
                    }
                },
            );
        },
    );
    if !modal.open {
        *intent = Some(Intent::ArtistSortSheet(false));
    }
}

fn table_heading(ui: &mut Ui, width: f32, controls: Controls, intent: &mut Option<Intent>) {
    let head =
        ui.row(
            Node::row()
                .w(Size::Grow)
                .h_px(HEAD)
                .align(Align::Start)
                .padding(Edges::ZERO.t(10.0))
                .look(PAPER_FILL),
            |ui| {
                for (index, width) in columns(width) {
                    if width == 0.0 {
                        continue;
                    }
                    ui.id(Key::Id(index as i64), |ui| {
                        ui.column(
                            Node::column().w_px(width).padding(
                                Edges::ZERO
                                    .l(if index == 0 { 27.0 } else { 3.0 })
                                    .r(if index == 5 { 15.0 } else { 3.0 }),
                            ),
                            |ui| {
                                let sort = ArtistSort::ALL[index];
                                let active = controls.sort == sort;
                                let title = if !active {
                                    COLUMNS[index]
                                } else if controls.reverse {
                                    DESCENDING[index]
                                } else {
                                    ASCENDING[index]
                                };
                                let style = TEXT_12.weight(500).color(SECONDARY).grow().align(
                                    if index >= 2 {
                                        pxui::TextAlign::End
                                    } else {
                                        pxui::TextAlign::Start
                                    },
                                );
                                let key = ui.button_content(
                                    "sort",
                                    &pxui::Button::DEFAULT
                                        .size(Size::Grow, Size::Px(16.8))
                                        .pad(Edges::ZERO)
                                        .name(COLUMNS[index]),
                                    |ui, _| {
                                        ui.label(title, style);
                                    },
                                );
                                if key.clicked {
                                    *intent = Some(Intent::ArtistSort(sort, active));
                                }
                            },
                        );
                    });
                }
            },
        );
    boundaries(ui, &head, (0.0, 0.0), false, true);
}

fn letter_strip(
    ui: &mut Ui,
    letters: &[Option<usize>; 27],
    width: f32,
    current: usize,
    jump: &mut Option<usize>,
) {
    let narrow = width < 680.0;
    let labels: &[&str] = if narrow { &GROUPS } else { &LETTERS };
    let selected = if narrow {
        GROUP_STARTS
            .partition_point(|&start| start <= current)
            .saturating_sub(1)
    } else {
        current
    };
    let strip = ui.row(
        Node::row()
            .w(Size::Grow)
            .h_px(LETTER_STRIP)
            .padding(Edges::ZERO.l(24.0).r(20.0).t(1.0))
            .look(PAPER_FILL),
        |ui| {
            for (i, name) in labels.iter().enumerate() {
                let group = if narrow {
                    GROUP_STARTS[i]..GROUP_STARTS[i + 1]
                } else {
                    i..i + 1
                };
                let item = letters[group].iter().flatten().copied().min();
                ui.id(Key::Id(i as i64), |ui| {
                    let style = pxui::Button::DEFAULT
                        .centered()
                        .size(Size::Grow, Size::Px(36.0))
                        .disabled(item.is_none())
                        .label(TEXT_13.color(if item.is_none() {
                            TERTIARY
                        } else if i == selected {
                            INK
                        } else {
                            SECONDARY
                        }));
                    let letter = ui.button("letter", name, &style);
                    if letter.clicked {
                        *jump = item;
                    }
                });
            }
        },
    );
    ui.canvas_over(&strip, move |paint, rect| {
        let line = Fill::new(Rgba::token(LINE)).fractional();
        let bottom = (rect.y + rect.h).floor();
        paint.fill(Rect::new(rect.x, rect.y.floor(), rect.w, 1.0), line);
        paint.fill(Rect::new(rect.x, bottom - 1.0, rect.w, 1.0), line);
        if selected < labels.len() {
            let step = (rect.w - 24.0 - 20.0).max(0.0) / labels.len() as f32;
            paint.fill(
                Rect::new(
                    rect.x + 24.0 + step * selected as f32,
                    bottom - 2.0,
                    step,
                    2.0,
                ),
                Fill::new(Rgba::token(INK)).fractional(),
            );
        }
    });
}

fn desktop_row(
    ui: &mut Ui,
    catalog: &Catalog,
    player: &PlayerView<'_>,
    row: &ArtistIndexRow,
    name: &str,
    width: f32,
    first_letter: bool,
    tow: (&super::library_tow::Tow, Route),
) -> pxui::Response {
    let node = Node::row()
        .w(Size::Grow)
        .h_px(DESKTOP_ROW)
        .role(Role::Button)
        .transition(Some(FADE))
        .align(Align::Center);
    let mut anchors = None;
    let button = pxui::Button::DEFAULT
        .variant(variant::ROW)
        .pad(Edges::ZERO)
        .size(Size::Grow, Size::Px(DESKTOP_ROW))
        .name(name)
        .look(&SONG_ROW_LOOKS);
    let result = ui.button_content("artist", &button, |ui, _| {
        ui.row(
            Node::row().w(Size::Grow).h(Size::Grow).align(Align::Center),
            |ui| {
                for (index, cell_width) in columns(width) {
                    if cell_width == 0.0 {
                        continue;
                    }
                    let count = if index == 0 || index == 5 {
                        ""
                    } else {
                        &row.numbers[index - 1]
                    };
                    ui.id(Key::Id(index as i64), |ui| {
                        let node = Node::row()
                            .w_px(cell_width)
                            .h(Size::Grow)
                            .align(Align::Center);
                        ui.row(
                            node.padding(
                                Edges::ZERO
                                    .l(if index == 0 { 32.0 } else { 8.0 })
                                    .r(if index == 5 { 20.0 } else { 8.0 }),
                            ),
                            |ui| match index {
                                0 => {
                                    let art = cover(ui, row, catalog, player, 28.0);
                                    ui.node("cover-gap", Node::DEFAULT.w_px(12.0));
                                    let text = ui.label(name, BODY_INK.grow());
                                    anchors = Some((art, text));
                                }
                                1 if width >= 680.0 => {
                                    ui.label(count, NUMBER.w_px(20.0));
                                    ui.node("release-gap", Node::DEFAULT.w_px(12.0));
                                    ui.label(&row.titles, BODY_DIM.grow());
                                }
                                5 => {
                                    ui.label(&row.added, NUMBER.grow());
                                }
                                _ => {
                                    ui.label(count, NUMBER.grow());
                                }
                            },
                        );
                    });
                }
            },
        );
        if first_letter {
            ui.label_at(
                "group-letter".into(),
                Rect::new(0.0, 10.6, 32.0, 16.8),
                LETTERS[row.letter],
                TEXT_12
                    .weight(500)
                    .align(pxui::TextAlign::Center)
                    .color(INK),
            )
            .unwrap();
        }
    });
    ui.set_node_layout(&result.handle, &node);
    if let Some((art, title)) = anchors {
        tow.0.source(tow.1, &art, &title);
    }
    if result.clicked
        && let Some((art, title)) = anchors
    {
        tow.0.capture(ui, tow.1, &art, &title, 14.0);
    }
    result
}

fn phone_row(
    ui: &mut Ui,
    catalog: &Catalog,
    player: &PlayerView<'_>,
    row: &ArtistIndexRow,
    (name, previous): (&str, Option<(&str, &str)>),
    rail: bool,
    sort: ArtistSort,
    tow: (&super::library_tow::Tow, Route),
) -> pxui::Response {
    let node = Node::row()
        .w(Size::Grow)
        .h_px(PHONE_ROW)
        .role(Role::Button)
        .align(Align::Center)
        .padding(Edges::ZERO.l(16.0).r(if rail { 36.0 } else { 16.0 }));
    let mut anchors = None;
    let button = pxui::Button::DEFAULT
        .variant(variant::ROW)
        .pad(Edges::ZERO)
        .size(Size::Grow, Size::Px(PHONE_ROW))
        .name(name)
        .look(&SONG_ROW_LOOKS);
    let result = ui.button_content("artist", &button, |ui, press| {
        ui.press_scale(press.pressed, PRESSED, |ui| {
            ui.row(
                Node::row()
                    .w(Size::Grow)
                    .h(Size::Grow)
                    .gap(14.0)
                    .align(Align::Center),
                |ui| {
                    let art = cover(ui, row, catalog, player, 44.0);
                    ui.column(Node::column().w(Size::Grow).h(Size::Fit), |ui| {
                        let text = ui.label(name, ROW_TITLE.weight(500));
                        anchors = Some((art, text));
                        let note = match sort {
                            ArtistSort::Added if !row.added_note.is_empty() => &row.added_note,
                            ArtistSort::Plays if !row.played_note.is_empty() => &row.played_note,
                            _ => &row.facts,
                        };
                        ui.label(note, ROW_NOTE);
                    });
                    let chevron = ui.node("chevron", Node::row().w_px(18.0).h_px(18.0));
                    ui.canvas(&chevron, |paint, rect| {
                        crate::icons::chevron(paint, rect, Rgba::token(INK))
                    });
                },
            );
        });
    });
    ui.set_node_layout(&result.handle, &node);
    if let Some((art, title)) = anchors {
        tow.0.source(tow.1, &art, &title);
    }
    if result.clicked
        && let Some((art, title)) = anchors
    {
        tow.0.capture(ui, tow.1, &art, &title, 15.0);
        if let Some((name, byline)) = previous {
            let bounds = ui.rect(&title);
            let mut measure = |text, style| {
                ui.text_service()
                    .width(text, style, None)
                    .unwrap_or_default()
            };
            let text = measure(name, ROW_TITLE.weight(500)).max(measure(byline, ROW_NOTE));
            tow.0
                .protect_previous_artist(PHONE_ROW, bounds.x + text.min(bounds.w));
        }
    }
    result
}

pub(super) fn table(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    player: &PlayerView<'_>,
    (width, height): (f32, f32),
    intent: &mut Option<Intent>,
) {
    let phone = ui.view_size().width < compact::BREAKPOINT;
    if catalog.artist_table.is_some() && catalog.is_empty() {
        onboarding::empty_library(ui, catalog, state, width, intent);
        return;
    }
    let Some(source) = &catalog.artist_table else {
        if !phone {
            controls(ui, state, [0; 2], width, phone, intent);
        }
        ui.column(
            Node::column().pad_x(if phone { 16.0 } else { 32.0 }),
            |ui| {
                ui.label("Loading artists…", BODY_DIM.grow().h_px(40.0));
            },
        );
        return;
    };
    let controls_state = state.artist_controls;
    let mut projection = state.artist_projection.borrow_mut();
    projection.update(source, controls_state, state.entry_revision, ui.now());
    let Projection {
        revision,
        motion,
        first: filtered_letters,
        counts: filtered_counts,
        positions: filtered,
        query_key,
        ..
    } = &mut *projection;
    let (positions, first_letters, counts) = if query_key.is_empty() {
        let order = source.scope(
            controls_state.sort,
            !controls_state.reverse,
            controls_state.all,
        );
        (order.positions.as_slice(), &order.first, source.counts)
    } else {
        (filtered.as_slice(), &*filtered_letters, *filtered_counts)
    };
    let animate = !state.restoring_library_page() || motion.dealing();
    let entering = !phone && animate && motion.entering(ui.now());
    let revision = *revision;
    let row_revision = (
        std::sync::Arc::as_ptr(source) as usize,
        width.to_bits(),
        player.artwork.map_or(0, crate::artwork::Images::revision),
    );
    let side = if phone && state.library_inner {
        state.entry_side
    } else {
        0.0
    };
    let heading = !phone && controls_state.sort == ArtistSort::Name;
    let rail = phone && controls_state.sort == ArtistSort::Name && positions.len() > 40;
    let row_height = if phone { PHONE_ROW } else { DESKTOP_ROW };
    let band_height = if phone { PHONE_BAND } else { BAND };
    let header_height = if phone {
        0.0
    } else {
        HEAD + if heading { LETTER_STRIP } else { 0.0 }
    };
    let empty = positions.is_empty();
    let mut jump = None;
    ui.stack(Node::stack().w(Size::Grow).h(Size::Grow), |ui| {
        let previous = ui.box_of_key("artist-index");
        let current = previous.map_or(0.0, |list| ui.scroll(&list).settled);
        let top = band_height + header_height - current;
        let first = ((current - band_height).max(0.0) / row_height) as usize;
        let active = positions.get(first).map_or(0, |&i| source.rows[i].letter);
        let mut last = positions.len();
        let list = ui.section_list(
            "artist-index",
            &SectionList::new(positions.len())
                .row_h(row_height)
                .lead(band_height)
                .header(header_height)
                .trail(if empty {
                    112.0
                } else if phone {
                    24.0
                } else {
                    40.0
                })
                .overlay_scrollbar(),
            &|i| positions[i] as i64,
            &mut |ui, part, _| match part {
                SectionPart::Leading => {
                    if entering {
                        // The list applies scrolling before this callback. Rows below the pane
                        // can't enter it during the downward offset of the entrance.
                        let offset = previous.map_or(0.0, |list| ui.scroll(&list).painted);
                        last = ((height + offset - band_height - header_height) / row_height)
                            .ceil()
                            .max(0.0) as usize;
                    }
                    let view = ui.view_of("index-controls", &(revision, width.to_bits()), |ui| {
                        controls(ui, state, counts, width, phone, intent);
                    });
                    if phone {
                        state.pages.artist_filters(ui, view);
                    }
                    if animate {
                        motion.play(ui, &view, state.entry_revision, 0, (usize::MAX, 0.0), 0.0);
                    }
                }
                SectionPart::Header => {
                    if heading {
                        letter_strip(ui, first_letters, width, active, &mut jump);
                    }
                    if !phone {
                        table_heading(ui, width, controls_state, intent);
                    }
                }
                SectionPart::Trailing if empty => {
                    ui.column(
                        Node::column()
                            .w(Size::Grow)
                            .pad_x(if phone { 16.0 } else { 32.0 })
                            .gap(8.0)
                            .inset(Edges::ZERO.t(24.0)),
                        |ui| {
                            ui.label(
                                if controls_state.query.as_str().trim().is_empty() {
                                    "No artists here yet."
                                } else if controls_state.all {
                                    "No artist matches this filter."
                                } else {
                                    "No main artist matches this filter."
                                },
                                BODY_DIM.grow(),
                            );
                            if !controls_state.all && counts[1] > 0 {
                                if ui
                                    .button("show-everyone", "Show in Everyone", &SCOPE_BUTTON)
                                    .clicked
                                {
                                    *intent = Some(Intent::ArtistEveryone(true));
                                }
                            } else if !controls_state.query.as_str().is_empty()
                                && ui.button("clear", "Clear filter", &SCOPE_BUTTON).clicked
                            {
                                *intent = Some(Intent::ArtistQuery(Query::default()));
                            }
                        },
                    );
                }
                SectionPart::Trailing => {}
                SectionPart::Row(index) => {
                    if index >= last {
                        return;
                    }
                    let artist = positions[index];
                    let row = &source.rows[artist];
                    let name = &catalog.artists[artist].title;
                    let name = if name.is_empty() {
                        "Unknown artist"
                    } else {
                        name
                    };
                    let first_letter = heading
                        && (index == 0 || source.rows[positions[index - 1]].letter != row.letter);
                    let first_phone_row = phone && index == 0;
                    let last_desktop_row = !phone && index + 1 == positions.len();
                    let style = if phone {
                        Some(controls_state.sort as usize)
                    } else {
                        None
                    };
                    let row_revision = (
                        row_revision,
                        style,
                        first_letter,
                        first_phone_row,
                        last_desktop_row,
                        rail,
                    );
                    let visual = ui.view_of("artist-visual", &row_revision, |ui| {
                        let tow = (&state.library_tow, Route::Artist(artist));
                        let button = if phone {
                            phone_row(
                                ui,
                                catalog,
                                player,
                                row,
                                (
                                    name,
                                    index.checked_sub(1).map(|i| {
                                        let previous = positions[i];
                                        let row = &source.rows[previous];
                                        let facts = match controls_state.sort {
                                            ArtistSort::Added if !row.added_note.is_empty() => {
                                                &row.added_note
                                            }
                                            ArtistSort::Plays if !row.played_note.is_empty() => {
                                                &row.played_note
                                            }
                                            _ => &row.facts,
                                        };
                                        (catalog.artists[previous].title.as_str(), facts.as_str())
                                    }),
                                ),
                                rail,
                                controls_state.sort,
                                tow,
                            )
                        } else {
                            desktop_row(ui, catalog, player, row, name, width, first_letter, tow)
                        };
                        boundaries(
                            ui,
                            &button.handle,
                            (
                                if phone { 16.0 } else { 0.0 },
                                if rail { 40.0 } else { 0.0 },
                            ),
                            !first_phone_row,
                            last_desktop_row,
                        );
                        artist_page::context_menu(
                            ui,
                            &button,
                            crate::Target::Artist(artist),
                            intent,
                        );
                        if button.clicked && intent.is_none() {
                            *intent = Some(Intent::Navigate(Route::Artist(artist)));
                        }
                    });
                    if animate {
                        let order = &positions[first.min(index)..index];
                        let beat = if motion.dealing() {
                            motion.incoming_before(order)
                        } else {
                            order.len() + 1
                        };
                        motion.play(
                            ui,
                            &visual,
                            revision,
                            beat,
                            (artist, top + row_height * index as f32),
                            side,
                        );
                    }
                }
            },
        );
        state.page_scroll.mount(ui, list.handle);
        let viewport = ui.rect(&list.handle).h;
        let top = band_height + header_height - ui.scroll(&list.handle).settled;
        motion.remember(positions, top, row_height, viewport);
        if rail {
            let mut letters = [""; 27];
            let mut positions = [0; 27];
            let mut len = 0;
            let mut letters_in_order = std::array::from_fn::<_, 27, _>(|i| i);
            letters_in_order.sort_unstable_by_key(|&i| first_letters[i].unwrap_or(usize::MAX));
            for i in letters_in_order {
                if let Some(position) = first_letters[i] {
                    letters[len] = LETTERS[i];
                    positions[len] = position;
                    len += 1;
                }
            }
            ui.row(
                Node::row()
                    .w(Size::Grow)
                    .h(Size::Grow)
                    .padding(Edges::ZERO.t(PHONE_BAND + 5.0).b(4.0))
                    .flags(Flags::CLIP)
                    .align(Align::Center)
                    .justify(Justify::End),
                |ui| {
                    let index = ui.section_index(
                        "artist-letters",
                        &letters[..len],
                        &pxui::SectionIndex::DEFAULT
                            .name("Section index")
                            .variant(variant::ARTIST_RAIL),
                    );
                    ui.gesture(&index.response.handle, &GestureOpts::DEFAULT.touch_drag());
                    if let Some(chosen) = index.chosen {
                        jump = Some(positions[chosen]);
                    }
                },
            );
        }
        if let Some(target) = jump {
            ui.set_scroll_offset(&list.handle, band_height + row_height * target as f32);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_artist_index_virtualizes_and_routes_without_warm_allocations() {
        mem_sys::set_peer(pxui::library_counter);
        let catalog = crate::tests::prepared(
            (0..600)
                .map(|id| lw_core::Song {
                    id: Some(id),
                    title: format!("Song {id}"),
                    artist: format!("Performer {id:03}"),
                    album: format!("Release {id:03}"),
                    ..Default::default()
                })
                .collect(),
        );
        let mut ui = crate::test_ui(pxui::Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let mut state = ShellState::default();
        state.apply(Intent::Navigate(Route::Artists));
        let player = PlayerView::default();
        let mut intent = None;
        let mut frame = pxui::FrameIn::new(1440.0, 900.0).reduced_motion(true);
        let mut render = |ui: &mut Ui, frame: &pxui::FrameIn, state: &ShellState| {
            intent = None;
            crate::testing::frame(ui, frame, &mut |ui| {
                shell(ui, &player, 0.0, &catalog, state, &mut intent)
            })
            .unwrap();
            intent
        };
        render(&mut ui, &frame, &state);
        let index = ui
            .a11y_nodes()
            .iter()
            .find(|node| node.is_role(Role::List) && node.rect.w > 500.0)
            .unwrap();
        let visible = ((index.rect.h - BAND - HEAD - LETTER_STRIP) / DESKTOP_ROW).ceil() as usize;
        assert_eq!(ui.rebuilt_named("artist-visual"), visible);
        assert!(pxui::testing::find(&ui, Role::Button, "Performer 000").is_some());
        assert!(
            ui.a11y_nodes()
                .iter()
                .any(|node| ui.a11y_name_of(node) == "Artist artwork")
        );
        for _ in 0..2 {
            render(&mut ui, &frame, &state);
        }
        let first = ui
            .a11y_nodes()
            .iter()
            .find(|node| node.is_role(Role::Button) && ui.a11y_name_of(node) == "Performer 000")
            .unwrap();
        assert_eq!(first.rect.h, DESKTOP_ROW);
        let shown = ui
            .a11y_nodes()
            .iter()
            .filter(|node| {
                node.is_role(Role::Button) && ui.a11y_name_of(node).starts_with("Performer ")
            })
            .count();
        assert!(
            (10..48).contains(&shown),
            "visible rows and overscan: {shown}"
        );
        let list = ui
            .a11y_nodes()
            .iter()
            .find(|node| node.is_role(Role::List) && node.rect.w > 500.0)
            .unwrap()
            .id;
        for cycle in 0..14 {
            mem_sys::local_reset();
            ui.inject_a11y(&[pxui::A11yAction {
                id: list,
                action_code: 8,
                payload: if cycle % 2 == 0 { 380.0 } else { -380.0 },
                ..Default::default()
            }]);
            frame.wire.time += 0.02;
            assert_eq!(render(&mut ui, &frame, &state), None);
            if cycle >= 8 {
                assert_eq!(mem_sys::local_alloc_count(), 0, "warm artist scroll");
            }
        }
        let first_id = ui
            .a11y_nodes()
            .iter()
            .find(|node| node.is_role(Role::Button) && ui.a11y_name_of(node) == "Performer 000")
            .unwrap()
            .id;
        ui.inject_a11y(&[pxui::A11yAction {
            id: first_id,
            action_code: 1,
            ..Default::default()
        }]);
        assert_eq!(
            render(&mut ui, &frame.time(frame.wire.time + 0.02), &state),
            Some(Intent::Navigate(Route::Artist(0)))
        );
        state.apply(Intent::ArtistQuery(Query::new("performer 369").unwrap()));
        render(&mut ui, &frame, &state);
        let artists: Vec<_> = ui
            .a11y_nodes()
            .iter()
            .filter(|node| node.is_role(Role::Button))
            .map(|node| ui.a11y_name_of(node))
            .filter(|name| name.starts_with("Performer "))
            .collect();
        assert_eq!(artists, ["Performer 369"]);
    }

    #[test]
    fn artist_columns_keep_releases_and_drop_plays_when_narrow() {
        let visible = |width| columns(width).map(|(index, width)| (COLUMNS[index], width > 0.0));
        assert_eq!(
            visible(472.0),
            [
                ("Name", true),
                ("Releases", true),
                ("Songs", true),
                ("Added", true),
                ("Remixes", false),
                ("Plays", false)
            ]
        );
        assert!(visible(888.0).into_iter().all(|(_, present)| present));
    }

    #[test]
    fn phone_artist_scope_and_filter_have_full_touch_targets() {
        let catalog = crate::tests::prepared(vec![lw_core::Song {
            id: Some(1),
            artist: "The Ensemble".into(),
            ..Default::default()
        }]);
        let mut state = ShellState::default();
        state.apply(Intent::Navigate(Route::Artists));
        let mut ui = crate::test_ui(pxui::Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let frame = pxui::FrameIn::new(375.0, 812.0).reduced_motion(true);
        let draw = |ui: &mut Ui, state: &ShellState| {
            let mut intent = None;
            crate::testing::frame(ui, &frame, &mut |ui| {
                shell(
                    ui,
                    &PlayerView::default(),
                    0.0,
                    &catalog,
                    state,
                    &mut intent,
                )
            })
            .unwrap();
            intent
        };
        draw(&mut ui, &state);
        for (role, name) in [
            (Role::CheckBox, "Main artists"),
            (Role::CheckBox, "Everyone"),
            (Role::Button, "Filter"),
        ] {
            let rect = ui
                .a11y_nodes()
                .iter()
                .find(|node| node.is_role(role) && ui.a11y_name_of(node) == name)
                .unwrap()
                .rect;
            assert!(rect.w >= 44.0 && rect.h >= 44.0, "{name} {rect:?}");
        }
        state.apply(Intent::ArtistFilter(true));
        draw(&mut ui, &state);
        let done = ui
            .a11y_nodes()
            .iter()
            .find(|node| node.is_role(Role::Button) && ui.a11y_name_of(node) == "Done")
            .unwrap()
            .rect;
        assert!(done.w >= 44.0 && done.h >= 44.0, "Done {done:?}");
    }

    #[test]
    fn artist_filter_accepts_word_prefixes_in_either_order() {
        assert!(matches("joan goddwin", "godd jo"));
        assert!(matches("joan goddwin", "odd"));
        assert!(!matches("joan goddwin", "odd jo"));
    }
}
