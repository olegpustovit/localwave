//! The picker retains its keyboard behavior. Its application body borrows the active catalog for the columns.
use super::*;
use crate::{catalog::Library, shell::find::Listening};
use std::{
    cell::{Cell, RefCell},
    sync::Arc,
};

struct Rows {
    library: Arc<Library>,
    hits: [Option<SearchHit>; 64],
    captions: [&'static str; 64],
    section_groups: [Option<FindGroup>; 64],
    named_heading: Option<usize>,
    match_caption: Query,
    result: Option<Arc<Results>>,
    version_rows: u64,
    opened: Option<i64>,
    listening: [Option<Listening>; 4],
    shelf: [Option<pxui::Image>; 5],
    playing: Option<i64>,
}

thread_local! {
    static OPTIONS: Cell<Option<Intent>> = const { Cell::new(None) };
    static ROWS: RefCell<Option<Rows>> = const { RefCell::new(None) };
}

pub(super) fn set(
    catalog: &Catalog,
    player: &PlayerView<'_>,
    entries: &[Option<(PaletteEntry<'_>, &str)>],
    width: f32,
    opened: Option<i64>,
    match_caption: &str,
    result: Option<&Arc<Results>>,
) {
    OPTIONS.set(None);
    let mut hits = [None; 64];
    let mut version_rows = 0;
    for (i, (hit, entry)) in hits.iter_mut().zip(entries).enumerate() {
        match entry {
            Some((PaletteEntry::Hit(value, _), _)) => *hit = Some(*value),
            Some((PaletteEntry::Continue(_, row), _)) => *hit = Some(SearchHit::Song(*row)),
            Some((PaletteEntry::Version(row, _), _)) => {
                *hit = Some(SearchHit::Song(*row));
                version_rows |= 1 << i;
            }
            _ => {}
        }
    }
    let captions =
        std::array::from_fn(
            |i| match entries.get(i).copied().flatten().map(|(_, head)| head) {
                Some("Keep listening") => "Stopped part way",
                Some("Not played yet") => "By artists you play",
                Some("Decades") => "By release year",
                Some("Recently added") => "Albums and EPs",
                _ => "",
            },
        );
    let section_groups = std::array::from_fn(|i| match entries.get(i).copied().flatten() {
        Some((PaletteEntry::Hit(_, Some(group)), heading)) if !heading.is_empty() => Some(group),
        _ => None,
    });
    let listening = std::array::from_fn(|i| match entries.get(i).copied().flatten() {
        Some((PaletteEntry::Continue(value, _), _)) => Some(value),
        _ => None,
    });
    let shelf = if entries
        .iter()
        .any(|entry| matches!(entry, Some((PaletteEntry::Shelf, _))))
    {
        let side = shelf_side(width, search_margin(width));
        std::array::from_fn(|i| {
            let album = catalog
                .albums
                .get(*catalog.discovery.find_home.unplayed.get(i)?)?;
            let song = catalog.row(album.artwork_row?);
            player
                .artwork?
                .get(song.cover_art_id, song.cover_art_path?, side, None)
        })
    } else {
        [None; 5]
    };
    ROWS.with_borrow_mut(|rows| {
        *rows = Some(Rows {
            library: catalog.library.clone(),
            hits,
            captions,
            section_groups,
            named_heading: entries
                .iter()
                .position(|entry| entry.is_some_and(|(_, heading)| heading == "Other releases")),
            match_caption: Query::new(match_caption).unwrap_or_default(),
            result: result.cloned(),
            version_rows,
            opened,
            listening,
            shelf,
            playing: player.current_id,
        })
    });
}

pub(super) fn ranked(index: usize) -> bool {
    ROWS.with_borrow(|rows| {
        rows.as_ref().is_some_and(|rows| {
            rows.result.is_some() && rows.hits.get(index).is_some_and(Option::is_some)
        })
    })
}

pub(super) fn finish() -> Option<Intent> {
    ROWS.with_borrow_mut(|rows| *rows = None);
    OPTIONS.take()
}

pub(super) fn row(
    ui: &mut Ui,
    index: usize,
    more: bool,
    title: &str,
    hint: &str,
    width: f32,
    margin: f32,
) -> Option<Handle> {
    ROWS.with_borrow(|rows| {
        let Rows {
            library,
            hits,
            playing,
            result,
            version_rows,
            opened,
            ..
        } = rows.as_ref()?;
        let hit = hits.get(index).copied().flatten()?;
        let mut ink = INK;
        let mut album = "";
        let mut year = "";
        let mut time = "";
        let mut artist = hint;
        let mut availability = None;
        let mut versions = None;
        let mut artist_link = None;
        let mut album_link = None;
        let variant = version_rows & (1 << index) != 0;
        match hit {
            SearchHit::Song(row) | SearchHit::Lyrics { row, .. } => {
                let entry = library.row(row);
                if *playing == Some(entry.id) {
                    ink = ColorToken::ACCENT;
                }
                album = entry.album;
                year = if entry.year_label.is_empty() {
                    library
                        .discovery
                        .track_to_release
                        .get(row)
                        .map_or("", |&release| {
                            &library.discovery.releases[release].search_year
                        })
                } else {
                    entry.year_label
                };
                time = entry.duration;
                availability = entry.availability;
                album_link = library
                    .discovery
                    .track_to_release
                    .get(row)
                    .copied()
                    .map(Route::Album);
                if !variant {
                    artist_link = library
                        .discovery
                        .credits
                        .get(row)
                        .and_then(|credit| credit.artists.first())
                        .copied()
                        .map(Route::Artist);
                }
                if variant {
                    artist = "Also on";
                } else if let SearchHit::Song(_) = hit
                    && let Some(group) = library
                        .discovery
                        .versions
                        .get(row)
                        .filter(|group| group.len() > 1)
                {
                    versions = Some((entry.id, group.len()));
                }
            }
            SearchHit::Release(index) => {
                let release = &library.discovery.releases[index];
                artist = library
                    .album_credit_lines
                    .get(index)
                    .map_or(hint, |credit| credit.credit());
                artist_link = release.artists.first().copied().map(Route::Artist);
                album = &release.search_kind;
                year = &release.search_year;
                time = &release.search_time;
                availability = if release.on_device == 0 {
                    Some(lw_core::FileAvailability::InCloud)
                } else if release.on_device == release.total {
                    Some(lw_core::FileAvailability::OnDevice)
                } else {
                    None
                };
            }
            SearchHit::Artist(index) => {
                artist = library.discovery.artists[index].search_facts();
            }
            SearchHit::List(_) => {}
        }
        let full = width > 640.0;
        let fixed = if full { 244.0 } else { 180.0 };
        let cell = ((width - margin - 48.0 - fixed) / if full { 13.0 } else { 9.0 }).max(2.0);
        let mut name = None;
        ui.row(
            Node::row()
                .w_px(5.0 * cell)
                .h_px(38.0)
                .gap(8.0)
                .align(Align::Center),
            |ui| {
                let style = BODY_INK.grow().lines(1).ellipsis().color(ink);
                let spans = result
                    .as_ref()
                    .and_then(|result| result.discovery.name_marks.get(&hit))
                    .map_or(&[][..], |spans| spans.as_ref());
                name = Some(super::find::search_title(ui, title, style, 19.6, spans));
                if let Some((id, count)) = versions {
                    let mut text = [0; 24];
                    let label = stack_fmt(&mut text, format_args!("{count} versions"));
                    let key = pxui::Button::DEFAULT
                        .size(Size::Fit, Size::Px(28.0))
                        .look(&DIM_LOOKS)
                        .label(TEXT_13.color(SECONDARY))
                        .selected(*opened == Some(id));
                    if ui.button("versions", label, &key).clicked {
                        OPTIONS.set(Some(Intent::ExpandSearchVersions(id)));
                    }
                }
            },
        );
        let lyric = matches!(hit, SearchHit::Lyrics { .. });
        let credit_width = if lyric && full {
            8.0 * cell + 12.0
        } else {
            4.0 * cell
        };
        credit(ui, "artist-credit", artist, credit_width, artist_link);
        if full {
            if !lyric {
                credit(ui, "release-credit", album, 4.0 * cell, album_link);
            }
            ui.label(year, MONO_DIM.w_px(40.0));
        }
        if more && let SearchHit::Song(row) | SearchHit::Lyrics { row, .. } = hit {
            let song = library.row(row);
            let button = ui.button(
                "more",
                "",
                &pxui::Button::DEFAULT
                    .size(Size::Px(32.0), Size::Px(32.0))
                    .look(&DIM_LOOKS)
                    .icon(icon_drawing(super::super::Icon::RowMore))
                    .name(song.actions_label),
            );
            if button.clicked {
                let rect = ui.rect(&button.handle);
                OPTIONS.set(Some(Intent::SongMenu(
                    0,
                    song.id,
                    songs::NOW_MENU,
                    (rect.x, rect.y + rect.h),
                )));
            }
        } else {
            ui.node("more-slot", Node::DEFAULT.w_px(32.0));
        }
        ui.row(
            Node::row()
                .w_px(72.0)
                .h(Size::Fit)
                .align(Align::Center)
                .justify(Justify::SpaceBetween),
            |ui| {
                if availability.is_some() {
                    super::find::location_mark(ui, availability);
                } else {
                    ui.node("location-space", Node::DEFAULT.w_px(7.0));
                }
                ui.label(time, MONO_DIM);
            },
        );
        name
    })
}

fn shelf_side(width: f32, margin: f32) -> f32 {
    ((width - margin - 48.0 - 4.0 * 16.0) / 5.0).max(28.0)
}

pub(super) fn shelf(ui: &mut Ui, c: &pxui::bodies::PickerConfig, width: f32, margin: f32) {
    ROWS.with_borrow(|rows| {
        let Some(rows) = rows.as_ref() else { return };
        let side = shelf_side(width, margin);
        ui.set_node_layout(
            &c.row,
            &Node::row()
                .w(Size::Grow)
                .h_px(side + 54.0)
                .padding(Edges::new(24.0, 10.0, 24.0, 6.0))
                .margin(
                    Edges::ZERO
                        .l(margin)
                        .t(if margin > 0.0 { 14.0 } else { 0.0 }),
                )
                .gap(16.0),
        );
        ui.canvas_over(&c.row, move |paint, rect| {
            let y = rect.y - if margin > 0.0 { 4.0 } else { 36.2 };
            line_at(
                paint,
                Rect::new(rect.x - margin, y, rect.w + margin, 1.0),
                y,
            );
        });
        for (i, &id) in rows
            .library
            .discovery
            .find_home
            .unplayed
            .iter()
            .take(5)
            .enumerate()
        {
            let album = &rows.library.albums[id];
            let tile = pxui::Button::DEFAULT
                .size(Size::Px(side), Size::Px(side + 46.0))
                .look(&BARE)
                .name(&album.title);
            let reply = ui.button_content(Key::Id(id as i64), &tile, |ui, _| {
                ui.column(Node::column().w_px(side).h(Size::Fit), |ui| {
                    let cover = ui.node(
                        "cover",
                        Node::column().w_px(side).h_px(side).look(PANEL_FILL),
                    );
                    if let Some(image) = rows.shelf[i] {
                        ui.canvas(&cover, move |paint, rect| {
                            let _ = paint.image(rect, &image, &COVER_ART);
                        });
                    }
                    if c.current != 0 && PICKER_SHELF_CURSOR.get() == i {
                        ui.canvas_over(&cover, |paint, rect| {
                            paint.stroke(rect, Stroke::new(Rgba::token(INK)).width(2.0))
                        });
                    }
                    spacer(ui, "title-gap", 8.0);
                    ui.label(
                        &album.title,
                        BODY_INK.weight(500).grow().lines(1).ellipsis(),
                    );
                    ui.label(
                        rows.library
                            .album_credit_lines
                            .get(id)
                            .map_or(album.subtitle.as_str(), |line| line.credit()),
                        TEXT_13.color(SECONDARY).grow().lines(1).ellipsis(),
                    );
                });
            });
            if reply.clicked {
                OPTIONS.set(Some(Intent::SearchNavigate(Route::Album(id))));
            }
        }
    });
}

pub(super) fn listening(index: usize) -> Option<Listening> {
    ROWS.with_borrow(|rows| rows.as_ref()?.listening.get(index).copied().flatten())
}

pub(super) fn progress(ui: &mut Ui, position: Listening) {
    let bar = ui.node(
        "listening-bar",
        Node::row().w(Size::Grow).h_px(2.0).look(PANEL_FILL),
    );
    let fraction = (position.position / position.duration) as f32;
    ui.canvas(&bar, move |paint, rect| {
        paint.fill(
            Rect::new(rect.x, rect.y, rect.w * fraction, rect.h),
            Fill::new(Rgba::token(INK)),
        );
    });
}

pub(super) fn with_caption(index: usize, draw: impl FnOnce(&str)) {
    ROWS.with_borrow(|rows| {
        let Some(rows) = rows.as_ref() else { return };
        let caption = rows.result.as_ref().map_or(rows.captions[index], |result| {
            match rows.section_groups[index] {
                Some(FindGroup::Songs) => result.discovery.songs_caption.as_str(),
                Some(FindGroup::OtherSongs) => result.discovery.named_caption.as_str(),
                _ if rows.named_heading == Some(index) => result.discovery.named_caption.as_str(),
                _ => rows.captions[index],
            }
        });
        draw(caption);
    });
}

pub(super) fn count(ui: &mut Ui, index: usize, head: Handle) {
    ROWS.with_borrow(|rows| {
        let Some((group, result)) = rows
            .as_ref()
            .and_then(|rows| rows.section_groups[index].zip(rows.result.as_ref()))
        else {
            return;
        };
        let count = &result.discovery.group_counts[group as usize];
        if count.is_empty() || group.len(&result.discovery) <= 5 {
            return;
        }
        let x = ui
            .text_service()
            .width(group.label(), TEXT_13.weight(500), None)
            .unwrap_or(0.0)
            + 8.0;
        ui.within(&head, &mut |ui| {
            ui.column(Node::column().w(Size::Fit).at(x, 0.0), |ui| {
                ui.label(count, MONO_DIM);
            });
        });
    });
}

pub(super) fn listening_availability(index: usize) -> Option<lw_core::FileAvailability> {
    ROWS.with_borrow(|rows| {
        let rows = rows.as_ref()?;
        let SearchHit::Song(row) = rows.hits.get(index).copied().flatten()? else {
            return None;
        };
        rows.library.row(row).availability
    })
}

pub(super) fn cells(
    ui: &mut Ui,
    c: &pxui::bodies::PickerConfig,
    width: f32,
    margin: f32,
    genres: bool,
) {
    ROWS.with_borrow(|rows| {
        let Some(rows) = rows.as_ref() else { return };
        let home = &rows.library.discovery.find_home;
        let cells = if genres { &home.genres } else { &home.decades };
        let available = (width - margin - if margin > 0.0 { 36.0 } else { 48.0 }).max(1.0);
        let columns = ((available / if genres { 136.0 } else { 104.0 }) as usize).max(1);
        let side = (available / columns as f32).floor();
        let height = cells.len().div_ceil(columns).max(1) as f32 * 38.0 + 10.0;
        ui.set_node_layout(
            &c.row,
            &Node::row()
                .w(Size::Grow)
                .h_px(height)
                .wrap()
                .padding(Edges::new(
                    if margin > 0.0 { 12.0 } else { 24.0 },
                    0.0,
                    24.0,
                    10.0,
                ))
                .margin(
                    Edges::ZERO
                        .l(margin)
                        .t(if margin > 0.0 { 20.0 } else { 0.0 }),
                ),
        );
        ui.canvas_over(&c.row, move |paint, rect| {
            let y = rect.y - if margin > 0.0 { 10.0 } else { 36.2 };
            line_at(
                paint,
                Rect::new(rect.x - margin, y, rect.w + margin, 1.0),
                y,
            );
        });
        for (i, cell) in cells.iter().enumerate() {
            let selected = c.current != 0 && PICKER_SHELF_CURSOR.get() == i;
            let key = pxui::Button::DEFAULT
                .size(Size::Px(side), Size::Px(38.0))
                .look(&PALETTE_ROW)
                .selected(selected)
                .name(&cell.name);
            if ui
                .button_content(Key::Id(i as i64), &key, |ui, _| {
                    ui.row(
                        Node::row()
                            .w(Size::Grow)
                            .h(Size::Grow)
                            .pad_x(12.0)
                            .gap(8.0)
                            .align(Align::Center),
                        |ui| {
                            ui.label(&cell.name, BODY_INK.lines(1).ellipsis());
                            ui.label(&cell.count, MONO_DIM);
                        },
                    );
                })
                .clicked
            {
                OPTIONS.set(Some(Intent::CommandQuery(cell.query)));
            }
        }
    });
}

pub(super) fn lead_caption(ui: &mut Ui) {
    ROWS.with_borrow(|rows| {
        if let Some(rows) = rows.as_ref()
            && !rows.match_caption.as_str().is_empty()
        {
            ui.label(
                rows.match_caption.as_str(),
                FOOTNOTE.grow().lines(2).ellipsis(),
            );
        }
    });
}

fn credit(ui: &mut Ui, key: &'static str, text: &str, width: f32, route: Option<Route>) {
    if let Some(route) = route.filter(|_| !text.is_empty()) {
        let style = pxui::Button::DEFAULT
            .size(Size::Px(width), Size::Px(32.0))
            .align(Justify::Start)
            .look(&DIM_LOOKS)
            .label(BODY_DIM.lines(1).ellipsis());
        if ui.button(key, text, &style).clicked {
            OPTIONS.set(Some(Intent::SearchNavigate(route)));
        }
    } else {
        ui.label(text, BODY_DIM.w_px(width).lines(1).ellipsis());
    }
}

pub(super) fn lead_details(ui: &mut Ui, index: usize, hint: &str) -> bool {
    ROWS.with_borrow(|rows| {
        let Some(rows) = rows.as_ref() else {
            return false;
        };
        let Some(hit) = rows.hits.get(index).copied().flatten() else {
            return false;
        };
        let library = &rows.library;
        let (kind, artist, tail, year, availability) = match hit {
            SearchHit::Artist(index) => (
                "Artist",
                library.discovery.artists[index].search_facts(),
                "",
                "",
                None,
            ),
            SearchHit::Release(index) => {
                let album = &library.albums[index];
                let facts = &library.discovery.releases[index];
                let byline = library
                    .album_credit_lines
                    .get(index)
                    .map_or(album.subtitle.as_str(), |line| line.credit());
                (
                    facts.kind.label(),
                    byline,
                    album.count.as_str(),
                    facts.search_year.as_str(),
                    if facts.on_device == 0 {
                        Some(lw_core::FileAvailability::InCloud)
                    } else if facts.on_device == facts.total {
                        Some(lw_core::FileAvailability::OnDevice)
                    } else {
                        None
                    },
                )
            }
            SearchHit::Song(row) | SearchHit::Lyrics { row, .. } => {
                let song = library.row(row);
                let byline = library
                    .song_credit_lines
                    .get(row)
                    .map_or(song.artist, |line| line.credit());
                let lyrics = matches!(hit, SearchHit::Lyrics { .. });
                if lyrics {
                    ui.label(hint, BODY_DIM.grow().lines(1).ellipsis());
                }
                (
                    if lyrics { "Lyrics" } else { "Song" },
                    byline,
                    if lyrics { "" } else { song.album },
                    "",
                    song.availability,
                )
            }
            SearchHit::List(route) => (
                "List",
                library
                    .collection(route)
                    .map_or("", |list| list.count.as_str()),
                "",
                "",
                None,
            ),
        };
        ui.row(
            Node::row()
                .w(Size::Grow)
                .h_px(19.6)
                .gap(4.0)
                .align(Align::Center),
            |ui| {
                if availability.is_some() {
                    super::find::location_mark(ui, availability);
                }
                ui.label(kind, BODY_DIM);
                if !artist.is_empty() {
                    ui.label("·", BODY_DIM);
                    if let SearchHit::Release(index) = hit
                        && let Some(line) = library.album_credit_lines.get(index)
                    {
                        let style = BODY_DIM.lines(1).ellipsis();
                        let width = ui
                            .text_service()
                            .width(line.credit(), style, None)
                            .unwrap_or_default()
                            .ceil();
                        ui.row(
                            Node::row().w_px(width).h_px(19.6).align(Align::Center),
                            |ui| {
                                let mut remaining = line.credit().len();
                                for (i, (text, route)) in line.runs().enumerate() {
                                    if text.len() > remaining {
                                        break;
                                    }
                                    remaining -= text.len();
                                    if let Some(artist) = route {
                                        let width = ui
                                            .text_service()
                                            .width(text, style, None)
                                            .unwrap_or_default()
                                            .ceil();
                                        let link = ui.button_content(
                                            Key::Id(i as i64),
                                            &pxui::Button::DEFAULT
                                                .size(Size::Px(width), Size::Px(19.6))
                                                .pad(Edges::ZERO)
                                                .look(&BARE)
                                                .name(text),
                                            |ui, _| {
                                                let label = ui.node(
                                                    "name",
                                                    Node::row()
                                                        .w_px(width)
                                                        .h_px(19.6)
                                                        .look(text_look(style)),
                                                );
                                                let ink = Rgba::token(SECONDARY).alpha(97);
                                                let underlined =
                                                    pxui::TextSpan::new(0, text.len() as u32)
                                                        .underline(ink);
                                                let _ = ui.text_line_box(
                                                    &label,
                                                    text,
                                                    style,
                                                    &[underlined],
                                                );
                                            },
                                        );
                                        ui.set_role(
                                            &link.handle,
                                            Role::Link,
                                            pxui::A11yStates::ENABLED,
                                        );
                                        if link.clicked {
                                            OPTIONS.set(Some(Intent::SearchNavigate(
                                                Route::Artist(artist),
                                            )));
                                        }
                                    } else {
                                        ui.label(text, BODY_DIM.wrap_spaces());
                                    }
                                }
                            },
                        );
                    } else {
                        ui.label(artist, BODY_DIM.lines(1).ellipsis());
                    }
                }
                for fact in [year, tail].into_iter().filter(|fact| !fact.is_empty()) {
                    ui.label("·", BODY_DIM);
                    ui.label(fact, BODY_DIM.lines(1).ellipsis());
                }
                if matches!(hit, SearchHit::Release(_)) {
                    ui.label(if tail == "1" { "song" } else { "songs" }, BODY_DIM);
                }
            },
        );
        true
    })
}
