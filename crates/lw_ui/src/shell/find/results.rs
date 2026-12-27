//! Search paints only the projection for the current query. Scope lists keep the worker's order.
use super::super::*;
use crate::browse::{FindGroup, SearchPlayMode};
use crate::catalog::{DiscoverySearch, SearchHit};
use lw_core::{FileAvailability, discovery::Lyrics};
use pxui::ui::{SectionList, SectionPart};

pub(in crate::shell) const GROUPS: [FindGroup; 7] = FindGroup::ALL;

const PHONE_ANSWER_PLAY: f32 = 78.0;
const PHONE_ANSWER_INSETS: f32 = 2.0 * 16.0 + 56.0 + 2.0 * 12.0 + PHONE_ANSWER_PLAY;

impl FindGroup {
    pub(in crate::shell) fn hit(self, search: &DiscoverySearch, index: usize) -> SearchHit {
        match self {
            Self::Artists => SearchHit::Artist(search.artists[index]),
            Self::Releases => SearchHit::Release(search.releases[index]),
            Self::Songs => SearchHit::Song(search.songs[index]),
            Self::Remixes => SearchHit::Song(search.remixes[index]),
            Self::Lyrics => search.lyrics[index],
            Self::OtherSongs => SearchHit::Song(search.other_songs[index]),
            Self::Lists => SearchHit::List(search.lists[index]),
        }
    }
}

pub(in crate::shell) struct Hit<'a> {
    pub title: &'a str,
    pub subtitle: &'a str,
    pub artwork: Option<usize>,
    pub route: Option<Route>,
    pub song: Option<usize>,
    pub lyric: Option<&'a str>,
    pub kind: &'static str,
}

impl<'a> Hit<'a> {
    pub fn from(catalog: &'a Catalog, hit: SearchHit) -> Option<Self> {
        let collection = |group: &'a crate::catalog::Collection, route, kind| Self {
            title: &group.title,
            subtitle: &group.subtitle,
            artwork: group.artwork_row,
            route: Some(route),
            song: None,
            lyric: None,
            kind,
        };
        Some(match hit {
            SearchHit::Artist(index) => {
                let mut hit =
                    collection(catalog.artists.get(index)?, Route::Artist(index), "Artist");
                hit.subtitle = catalog
                    .discovery
                    .artists
                    .get(index)
                    .map_or("", |artist| artist.search_facts());
                if let Some(album) = catalog
                    .discovery
                    .artists
                    .get(index)
                    .and_then(|entry| entry.cover_album)
                {
                    hit.artwork = catalog
                        .albums
                        .get(album)
                        .and_then(|album| album.artwork_row);
                }
                hit
            }
            SearchHit::Release(index) => collection(
                catalog.albums.get(index)?,
                Route::Album(index),
                catalog
                    .discovery
                    .releases
                    .get(index)
                    .map_or("Release", |r| r.kind.label()),
            ),
            SearchHit::List(route) => collection(catalog.collection(route)?, route, "List"),
            SearchHit::Song(index) | SearchHit::Lyrics { row: index, .. } => {
                if index >= catalog.len() {
                    return None;
                }
                let song = catalog.row(index);
                let lyric = match hit {
                    SearchHit::Lyrics { line, source, .. } => {
                        let lyrics = catalog.discovery.lyrics.get(&song.id)?;
                        if std::sync::Arc::as_ptr(lyrics) as usize != source {
                            return None;
                        }
                        match lyrics.as_ref() {
                            Lyrics::Synced(lines) => Some(lines.get(line)?.text.as_str()),
                            Lyrics::Plain(text) => text.lines().nth(line),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                let artist = catalog
                    .song_credit_lines
                    .get(index)
                    .map_or(song.artist, |credit| credit.credit());
                Self {
                    title: song.title,
                    subtitle: artist,
                    artwork: Some(index),
                    route: None,
                    song: Some(index),
                    lyric,
                    kind: if lyric.is_some() { "Lyrics" } else { "Song" },
                }
            }
        })
    }
}

pub(in crate::shell) fn hit_key(hit: SearchHit) -> i64 {
    match hit {
        SearchHit::Song(row) => (row as i64) << 3,
        SearchHit::Artist(row) => ((row as i64) << 3) | 1,
        SearchHit::Release(row) => ((row as i64) << 3) | 2,
        SearchHit::Lyrics { row, line, source } => {
            ((crate::hash((row, line, source)) as i64) << 3) | 3
        }
        SearchHit::List(route) => ((crate::hash(route) as i64) << 3) | 4,
    }
}

#[derive(Clone, Copy)]
struct View<'a> {
    catalog: &'a Catalog,
    player: &'a PlayerView<'a>,
    songs: &'a crate::catalog::Collection,
    tow: &'a super::super::library_tow::Tow,
    phone: bool,
    width: f32,
    side_heading: bool,
    search: &'a DiscoverySearch,
}

impl View<'_> {
    fn row_height(self, lyric: bool) -> f32 {
        match (self.phone, lyric) {
            (true, true) => 84.0,
            (true, false) => 56.0,
            (false, true) if self.width <= 640.0 => 58.0,
            _ => 38.0,
        }
    }

    fn phone_release_facts(
        self,
        ui: &mut Ui,
        index: usize,
        kind: &'static str,
        availability: Option<FileAvailability>,
        intent: &mut Option<Intent>,
    ) {
        let credit = &self.catalog.album_credit_lines[index];
        let count = &self.catalog.albums[index].count;
        let songs = if count == "1" { "song" } else { "songs" };
        let style = TEXT_13.color(SECONDARY).lines(1).ellipsis();
        let measured = |ui: &mut Ui, text| {
            ui.text_service()
                .width(text, style, None)
                .unwrap_or_default()
                .ceil()
        };
        let room = (ui.view_size().width - PHONE_ANSWER_INSETS).max(0.0);
        let prefix = if availability.is_some() { 16.0 } else { 0.0 };
        let separator = measured(ui, "·") + 8.0;
        let (kind_width, credit_width, count_width) = (
            measured(ui, kind),
            measured(ui, credit.text()),
            measured(ui, count),
        );
        let after_kind = (room - prefix - kind_width - separator).max(0.0);
        let number_fits = credit_width + separator + count_width <= after_kind;
        let songs_fit = number_fits
            && credit_width + separator + count_width + 4.0 + measured(ui, songs) <= after_kind;
        ui.row(
            Node::row()
                .w(Size::Grow)
                .h_px(18.2)
                .gap(4.0)
                .align(Align::Center),
            |ui| {
                if availability.is_some() {
                    ui.row(
                        Node::row().w_px(12.0).h_px(18.2).align(Align::Center),
                        |ui| {
                            location_mark(ui, availability);
                        },
                    );
                }
                ui.label(kind, style.w_px(kind_width));
                ui.label("·", style);
                let width = credit_width.min(after_kind);
                ui.row(Node::row().w_px(width).h_px(18.2), |ui| {
                    albums::byline(ui, credit, (true, true), style, width, self.tow, intent);
                });
                if number_fits {
                    ui.label("·", style);
                    ui.label(count, style.w_px(count_width));
                }
                if songs_fit {
                    ui.label(songs, style);
                }
            },
        );
        if !songs_fit {
            ui.row(Node::row().w(Size::Grow).h_px(18.2).gap(4.0), |ui| {
                if !number_fits {
                    ui.label(count, style.w_px(count_width));
                }
                ui.label(songs, style);
            });
        }
    }

    fn hit(
        self,
        ui: &mut Ui,
        hit: SearchHit,
        group: Option<FindGroup>,
        top: bool,
        divider: bool,
        measure: Option<(&super::ReplyMotion, usize)>,
        intent: &mut Option<Intent>,
    ) -> Option<Handle> {
        let Some(entry) = Hit::from(self.catalog, hit) else {
            return None;
        };
        let song = entry.song.map(|row| self.catalog.row(row));
        let availability = song.and_then(|song| song.availability).or_else(|| {
            let SearchHit::Release(index) = hit else {
                return None;
            };
            let release = self.catalog.discovery.releases.get(index)?;
            if release.on_device == release.total && release.total > 0 {
                Some(FileAvailability::OnDevice)
            } else if release.on_device == 0 {
                Some(FileAvailability::InCloud)
            } else {
                None
            }
        });
        let phone_release = match hit {
            SearchHit::Release(index) if self.phone && top => Some(index),
            _ => None,
        };
        let two = top && self.phone && song.is_some();
        let size = match (self.phone, top) {
            (true, true) => 56.0,
            (false, true) => 64.0,
            (true, false) => 40.0,
            (false, false) => 28.0,
        };
        let height = match (top, self.phone, entry.lyric.is_some()) {
            (true, true, true) => 169.0,
            (true, true, _) if two => 136.0,
            (true, true, _) => 80.0,
            (true, false, _) => 88.0,
            (false, _, lyric) => self.row_height(lyric),
        };
        let row = Node::row()
            .w(Size::Grow)
            .h_px(if two { height - 56.0 } else { height })
            .align(Align::Center)
            .gap(if top && !self.phone { 16.0 } else { 12.0 })
            .padding(
                Edges::ZERO
                    .l(if self.phone {
                        16.0
                    } else if self.side_heading && !top {
                        12.0
                    } else {
                        32.0
                    })
                    .r(if self.phone {
                        if top || song.is_none() { 16.0 } else { 1.0 }
                    } else {
                        32.0
                    }),
            );
        let position = || {
            entry
                .song
                .and_then(|song| self.songs.rows.iter().position(|row| *row == song))
        };
        let button = pxui::Button::DEFAULT
            .variant(variant::ROW)
            .size(Size::Grow, Size::Px(height))
            .look(&BARE)
            .name(entry.title);
        let menu = |ui: &mut Ui, song: crate::catalog::Row<'_>, intent: &mut Option<Intent>| {
            let side = if self.phone { 44.0 } else { 32.0 };
            let style = pxui::Button::DEFAULT
                .size(Size::Px(side), Size::Px(side))
                .look(&DIM_LOOKS)
                .icon(icon_drawing(Icon::RowMore))
                .name(song.actions_label);
            let style = if self.phone {
                style.variant(variant::KEY).centered()
            } else {
                style
            };
            let more = ui.button("more", "", &style);
            if more.clicked {
                let rect = ui.rect(&more.handle);
                let (i, key) = position().map_or((0, songs::NOW_MENU), |i| (i, self.songs.key));
                *intent = Some(Intent::SongMenu(
                    i,
                    song.id,
                    key,
                    action_menu::key_anchor(ui, rect, songs::MENU),
                ));
            }
        };
        let mut source = None;
        let pressed = ui.button_content(Key::Id(hit_key(hit)), &button, |ui, _| {
            ui.column(Node::column().w(Size::Grow).h_px(height), |ui| {
                ui.row(row, |ui| {
                    let art = |ui: &mut Ui| {
                        super::super::compact_player::artwork(
                            ui,
                            self.catalog,
                            self.player,
                            entry.artwork,
                            size,
                        )
                    };
                    let cover = if top {
                        let parent = ui.node("answer-art", Node::column().w_px(size).h_px(size));
                        let mut view = parent;
                        ui.within(&parent, &mut |ui| {
                            view = ui.view_of("answer-cover", &crate::motion::always(), |ui| {
                                art(ui);
                            });
                        });
                        view
                    } else {
                        art(ui)
                    };
                    if !self.phone && !top {
                        let full = self.width > 640.0;
                        let margin = if self.side_heading { 192.0 } else { 32.0 };
                        let fixed = if full { 244.0 } else { 180.0 };
                        let cell = ((self.width - margin - 32.0 - fixed)
                            / if full { 13.0 } else { 9.0 })
                        .max(2.0);
                        let ink =
                            if song.is_some_and(|song| self.player.current_id == Some(song.id)) {
                                ColorToken::ACCENT
                            } else {
                                INK
                            };
                        let spans = self
                            .search
                            .name_marks
                            .get(&hit)
                            .map_or(&[][..], |spans| spans.as_ref());
                        let title = ui.row(
                            Node::row()
                                .w_px(5.0 * cell)
                                .h_px(height)
                                .align(Align::Center),
                            |ui| {
                                super::search_title(
                                    ui,
                                    entry.title,
                                    BODY_INK.grow().color(ink).lines(1).ellipsis(),
                                    19.6,
                                    spans,
                                );
                            },
                        );
                        source = Some((cover, title));
                        let release = match hit {
                            SearchHit::Release(index) => self.catalog.discovery.releases.get(index),
                            _ => None,
                        };
                        let style = BODY_DIM.lines(1).ellipsis();
                        let credit_width = if full && entry.lyric.is_some() {
                            8.0 * cell + 12.0
                        } else {
                            4.0 * cell
                        };
                        ui.row(
                            Node::row()
                                .w_px(credit_width)
                                .h_px(height)
                                .align(Align::Center),
                            |ui| {
                                if let Some(lyric) = entry.lyric {
                                    ui.label(
                                        lyric,
                                        if full {
                                            style.grow()
                                        } else {
                                            PARAGRAPH_14.color(SECONDARY).lines(2).ellipsis()
                                        },
                                    );
                                } else if let SearchHit::Release(index) = hit {
                                    albums::byline(
                                        ui,
                                        &self.catalog.album_credit_lines[index],
                                        (false, false),
                                        style,
                                        credit_width,
                                        self.tow,
                                        intent,
                                    );
                                } else if !entry.song.is_some_and(|track| {
                                    super::super::byline::song_credits(
                                        ui,
                                        self.catalog,
                                        track,
                                        credit_width,
                                        style,
                                        None,
                                        self.tow,
                                        intent,
                                    )
                                }) {
                                    ui.label(entry.subtitle, style.grow());
                                }
                            },
                        );
                        if full {
                            if entry.lyric.is_none() {
                                ui.label(
                                    release.map_or_else(
                                        || song.map_or("", |song| song.album),
                                        |release| &release.search_kind,
                                    ),
                                    style.w_px(4.0 * cell),
                                );
                            }
                            ui.label(
                                release.map_or_else(
                                    || song.map_or("", |song| song.year_label),
                                    |release| &release.search_year,
                                ),
                                MONO_DIM.w_px(40.0),
                            );
                        }
                        if let Some(song) = song {
                            menu(ui, song, intent);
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
                                    location_mark(ui, availability);
                                } else {
                                    ui.node("location-space", Node::DEFAULT.w_px(7.0));
                                }
                                ui.label(
                                    release.map_or_else(
                                        || song.map_or("", |song| song.duration),
                                        |release| &release.search_time,
                                    ),
                                    MONO_DIM,
                                );
                            },
                        );
                        return;
                    }
                    let title = if top && !self.phone {
                        Label::BODY
                            .size(26.0)
                            .line_height(32.0)
                            .tracking(-0.025)
                            .weight(500)
                    } else if top {
                        Label::BODY
                            .size(22.0)
                            .line_height(27.0)
                            .tracking(-0.025)
                            .weight(500)
                    } else {
                        TEXT_15
                    };
                    let color = if song.is_some_and(|song| self.player.current_id == Some(song.id))
                    {
                        ColorToken::ACCENT
                    } else {
                        INK
                    };
                    let copy_width = if self.phone && !top && song.is_some() {
                        Size::Px((ui.view_size().width - 198.0).max(0.0))
                    } else {
                        Size::Grow
                    };
                    ui.column(Node::column().w(copy_width).h(Size::Fit), |ui| {
                        let style = title
                            .color(color)
                            .lines(if top && self.phone { 2 } else { 1 })
                            .ellipsis()
                            .grow();
                        let spans = self
                            .search
                            .name_marks
                            .get(&hit)
                            .map_or(&[][..], |spans| spans.as_ref());
                        let name = if top {
                            ui.view_of("answer-title", &crate::motion::always(), |ui| {
                                ui.label(entry.title, style);
                            })
                        } else {
                            super::search_title(ui, entry.title, style, 21.0, spans)
                        };
                        source = Some((cover, name));
                        if let Some(index) = phone_release {
                            self.phone_release_facts(ui, index, entry.kind, availability, intent);
                            return;
                        }
                        if top && let SearchHit::Artist(index) = hit {
                            let facts = &self.catalog.discovery.artists[index].search_lead_facts;
                            let label = if self.phone {
                                PARAGRAPH_13
                                    .role(Role::Label)
                                    .color(SECONDARY)
                                    .lines(2)
                                    .ellipsis()
                                    .w_px((self.width - PHONE_ANSWER_INSETS).max(0.0))
                            } else {
                                BODY_DIM.grow().lines(1).ellipsis()
                            };
                            ui.label(facts, label);
                            return;
                        }
                        let phone_album = self.phone && matches!(hit, SearchHit::Release(_));
                        ui.row(
                            Node::row()
                                .w(Size::Grow)
                                .h(Size::Fit)
                                .gap(if phone_album { 0.0 } else { 8.0 })
                                .align(Align::Center),
                            |ui| {
                                if top && availability.is_some() {
                                    location_mark(ui, availability);
                                }
                                if top || entry.route.is_some() {
                                    ui.label(entry.kind, TEXT_13.color(SECONDARY));
                                    if !entry.subtitle.is_empty() {
                                        ui.label(
                                            if phone_album { " · " } else { "·" },
                                            TEXT_13.color(SECONDARY).wrap_spaces(),
                                        );
                                    }
                                }
                                if two
                                    && let Some(index) = entry.song
                                    && entry.lyric.is_none()
                                {
                                    let width = (ui.view_size().width - 100.0 - 42.0).max(0.0);
                                    if super::super::byline::song_credits(
                                        ui,
                                        self.catalog,
                                        index,
                                        width,
                                        TEXT_13.color(SECONDARY).lines(1).ellipsis(),
                                        song.map(|row| row.album),
                                        self.tow,
                                        intent,
                                    ) {
                                        return;
                                    }
                                }
                                ui.label(
                                    entry.lyric.unwrap_or_else(|| {
                                        if self.phone
                                            && !top
                                            && let SearchHit::Release(index) = hit
                                            && let Some(credit) =
                                                self.catalog.album_credit_lines.get(index)
                                        {
                                            return credit.credit();
                                        }
                                        if let Some(row) = entry.song.filter(|_| !top) {
                                            self.search.song_detail.get(&row).map_or_else(
                                                || {
                                                    song.map_or(entry.subtitle, |song| {
                                                        song.subtitle
                                                    })
                                                },
                                                String::as_str,
                                            )
                                        } else {
                                            entry.subtitle
                                        }
                                    }),
                                    TEXT_13
                                        .color(SECONDARY)
                                        .lines(if entry.lyric.is_some() { 3 } else { 1 })
                                        .ellipsis(),
                                );
                                if top && let SearchHit::Release(index) = hit {
                                    ui.label("·", TEXT_13.color(SECONDARY));
                                    ui.label(
                                        &self.catalog.albums[index].count,
                                        TEXT_13.color(SECONDARY),
                                    );
                                }
                            },
                        );
                    });
                    if let Some(song) = song.filter(|_| !two) {
                        let time = |ui: &mut Ui| {
                            ui.row(
                                Node::row().w_px(46.0).h(Size::Fit).justify(Justify::End),
                                |ui| {
                                    ui.label(song.duration, MONO_DIM);
                                },
                            );
                        };
                        if self.phone && !top {
                            if availability.is_some() {
                                location_mark(ui, availability);
                            } else {
                                ui.node("location-space", Node::DEFAULT.w_px(7.0));
                            }
                            ui.row(
                                Node::row()
                                    .w_px(98.0)
                                    .h_px(44.0)
                                    .gap(8.0)
                                    .align(Align::Center),
                                |ui| {
                                    time(ui);
                                    menu(ui, song, intent);
                                },
                            );
                        } else {
                            time(ui);
                            menu(ui, song, intent);
                        }
                    } else if !top {
                        if self.phone && availability.is_some() {
                            location_mark(ui, availability);
                        }
                        let arrow = ui.node("chevron", Node::DEFAULT.w_px(18.0).h_px(18.0));
                        ui.canvas(&arrow, |paint, rect| {
                            crate::icons::chevron(paint, rect, Rgba::token(SECONDARY))
                        });
                    }
                    if top && !two {
                        let play = pxui::Button::DEFAULT
                            .variant(variant::KEY)
                            .size(
                                if self.phone {
                                    Size::Px(PHONE_ANSWER_PLAY)
                                } else {
                                    Size::Fit
                                },
                                Size::Px(if self.phone { 44.0 } else { 36.0 }),
                            )
                            .pad(Edges::ZERO.l(14.0).r(if self.phone { 8.0 } else { 14.0 }))
                            .label(if self.phone {
                                TEXT_15.color(PAPER)
                            } else {
                                TEXT_13.color(PAPER)
                            })
                            .look(&ICON_INVERSE_LOOKS)
                            .gap(6.0)
                            .icon(icon_drawing(Icon::Play))
                            .icon_size(16.0);
                        let mut keys = |ui: &mut Ui| {
                            if ui.button("play-answer", "Play", &play).clicked {
                                *intent = Some(Intent::PlayFound {
                                    hit: Some(hit),
                                    group,
                                    mode: SearchPlayMode::Play,
                                });
                            }
                            if !self.phone
                                && entry.route.is_some()
                                && ui
                                    .button(
                                        "shuffle-answer",
                                        "Shuffle",
                                        &play
                                            .icon(icon_drawing(Icon::Shuffle))
                                            .label(TEXT_13.color(INK))
                                            .look(&PLAY_KEY_LOOKS),
                                    )
                                    .clicked
                            {
                                *intent = Some(Intent::PlayFound {
                                    hit: Some(hit),
                                    group,
                                    mode: SearchPlayMode::Shuffle,
                                });
                            }
                        };
                        if self.phone {
                            keys(ui);
                        } else {
                            ui.row(Node::row().w(Size::Fit).h_px(36.0).gap(8.0), keys);
                        }
                    }
                });
                if let Some(song) = song.filter(|_| two) {
                    ui.row(
                        Node::row()
                            .w(Size::Grow)
                            .h_px(56.0)
                            .pad_x(16.0)
                            .gap(8.0)
                            .align(Align::Center),
                        |ui| {
                            let key = pxui::Button::DEFAULT
                                .variant(variant::KEY)
                                .size(Size::Grow, Size::Px(44.0))
                                .label(TEXT_15);
                            if ui
                                .button(
                                    "play-answer",
                                    "Play",
                                    &key.label(TEXT_15.color(PAPER))
                                        .look(&ICON_INVERSE_LOOKS)
                                        .icon(icon_drawing(Icon::Play))
                                        .icon_size(16.0),
                                )
                                .clicked
                            {
                                *intent = Some(Intent::PlayFound {
                                    hit: Some(hit),
                                    group,
                                    mode: SearchPlayMode::Play,
                                });
                            }
                            let (label, mode) = if entry.lyric.is_some() {
                                ("From start", SearchPlayMode::FromStart)
                            } else {
                                ("Play next", SearchPlayMode::Next)
                            };
                            if ui
                                .button("alt-answer", label, &key.look(&TOOL_LOOKS))
                                .clicked
                            {
                                *intent = Some(Intent::PlayFound {
                                    hit: Some(hit),
                                    group,
                                    mode,
                                });
                            }
                            menu(ui, song, intent);
                        },
                    );
                }
            });
        });
        ui.a11y_name(&pressed.handle, entry.title);
        if let Some(route @ (Route::Artist(_) | Route::Album(_))) = entry.route
            && let Some((cover, title)) = source
        {
            self.tow.source(route, &cover, &title);
        }
        if let (Some((motion, index)), Some(parts)) = (measure, source) {
            let font = if top {
                if self.phone { 22.0 } else { 26.0 }
            } else {
                15.0
            };
            motion.record(ui, index, hit_key(hit), parts, font);
        }
        if pressed.clicked && intent.is_none() {
            if let Some(route @ (Route::Artist(_) | Route::Album(_))) = entry.route
                && let Some((cover, title)) = source
            {
                let font = if top {
                    if self.phone { 22.0 } else { 26.0 }
                } else {
                    15.0
                };
                self.tow.capture(ui, route, &cover, &title, font);
            }
            *intent = Some(entry.route.map_or(
                Intent::PlayFound {
                    hit: Some(hit),
                    group,
                    mode: SearchPlayMode::Play,
                },
                Intent::Navigate,
            ));
        }
        if self.phone && divider {
            ui.canvas_over(&pressed.handle, |paint, rect| {
                paint.fill(
                    Rect::new(rect.x + 16.0, rect.y, (rect.w - 32.0).max(0.0), 1.0),
                    Fill::new(Rgba::token(LINE)),
                );
            });
        }
        Some(pressed.handle)
    }
}

pub(in crate::shell) fn location_mark(ui: &mut Ui, availability: Option<FileAvailability>) {
    let mark = ui.node("location", Node::DEFAULT.w_px(7.0).h_px(7.0));
    ui.set_role(&mark, Role::Image, pxui::A11yStates::NONE);
    ui.a11y_name(
        &mark,
        if availability == Some(FileAvailability::OnDevice) {
            "On this device"
        } else {
            "On the server"
        },
    );
    ui.canvas(&mark, move |paint, rect| {
        let ink = Rgba::token(SECONDARY);
        if availability == Some(FileAvailability::OnDevice) {
            paint.fill(rect, Fill::new(ink));
        } else {
            paint.stroke(rect, Stroke::new(ink));
        }
    });
}

pub(in crate::shell) fn result_tabs(
    ui: &mut Ui,
    search: &DiscoverySearch,
    group: Option<FindGroup>,
    desktop_space: Option<f32>,
    intent: &mut Option<Intent>,
) -> bool {
    let phone = desktop_space.is_none();
    let mut scopes = [None; 8];
    let mut tabs = [pxui::Segment::new("All"); 8];
    let mut len = 1;
    let mut selected = 0;
    for kind in [
        FindGroup::Songs,
        FindGroup::Releases,
        FindGroup::Artists,
        FindGroup::Remixes,
        FindGroup::Lyrics,
        FindGroup::OtherSongs,
        FindGroup::Lists,
    ] {
        if kind.len(search) == 0 || (!phone && kind == FindGroup::Lists && group != Some(kind)) {
            continue;
        }
        scopes[len] = Some(kind);
        tabs[len] = pxui::Segment::new(kind.label()).detail(if phone {
            ""
        } else {
            search.group_counts[kind as usize].as_str()
        });
        if Some(kind) == group {
            selected = len;
        }
        len += 1;
    }
    if len == 1 {
        return false;
    }
    let strip = ui.scroll_view(
        "find-kinds",
        Node::row()
            .w(if phone { Size::Grow } else { Size::Fit })
            .h_px(44.0)
            .max_w(desktop_space.unwrap_or(f32::INFINITY))
            .shrink(1.0),
        |ui| {
            let choice = ui.tabs(
                "result-kinds",
                &tabs[..len],
                Some(selected),
                &pxui::Tabs::DEFAULT.variant(if phone {
                    variant::MODE
                } else {
                    variant::FIND_TABS
                }),
            );
            if choice.response.clicked
                && let Some(index) = choice.chosen
            {
                *intent = Some(Intent::FindGroup(scopes[index]));
            }
        },
    );
    ui.set_node_layout(&strip, &ui.node_layout(&strip).padding(Edges::ZERO));
    ui.style(&strip, &BARE, State::default());
    true
}

pub(in crate::shell) fn discovery_results(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    player: &PlayerView<'_>,
    desktop_width: Option<f32>,
    intent: &mut Option<Intent>,
) -> bool {
    let phone = desktop_width.is_none();
    let Some(songs) = state.collection(catalog) else {
        return false;
    };
    let Some(summary) = state.find_view(catalog).and_then(|view| view.find.as_ref()) else {
        return false;
    };
    let search = &summary.discovery;
    if search.top.is_none()
        && summary.actions.is_empty()
        && summary.closest.is_empty()
        && search.named_releases.is_empty()
        && search.empty_facts.is_empty()
        && GROUPS.iter().all(|group| group.len(search) == 0)
    {
        return false;
    }
    let view = View {
        catalog,
        player,
        songs,
        tow: &state.library_tow,
        phone,
        width: desktop_width.unwrap_or_else(|| ui.view_size().width),
        side_heading: desktop_width.is_some_and(|width| width > 900.0)
            && state.find_group.is_none(),
        search,
    };
    if let Some(group) = state.find_group {
        if phone {
            ui.row(
                Node::row()
                    .w(Size::Grow)
                    .h_px(44.0)
                    .pad_x(16.0)
                    .align(Align::Center),
                |ui| {
                    result_tabs(ui, search, Some(group), None, intent);
                },
            );
        }
        if matches!(
            group,
            FindGroup::Songs | FindGroup::Remixes | FindGroup::OtherSongs
        ) && group.len(search) > 0
        {
            ui.row(
                Node::row()
                    .w(Size::Grow)
                    .h_px(44.0)
                    .pad_x(16.0)
                    .align(Align::Center)
                    .gap(8.0),
                |ui| {
                    for (key, label, icon, mode) in [
                        ("play-scope", "Play", Icon::Play, SearchPlayMode::Play),
                        (
                            "shuffle-scope",
                            "Shuffle",
                            Icon::Shuffle,
                            SearchPlayMode::Shuffle,
                        ),
                    ] {
                        if ui
                            .button(key, label, &TOOL.icon(icon_drawing(icon)))
                            .clicked
                        {
                            *intent = Some(Intent::PlayFound {
                                hit: None,
                                group: Some(group),
                                mode,
                            });
                        }
                    }
                },
            );
        }
        let count = group.len(search);
        let row_h = view.row_height(group == FindGroup::Lyrics);
        let list = ui.section_list(
            "full-results",
            &SectionList::new(count).row_h(row_h).overlay_scrollbar(),
            &|i| hit_key(group.hit(search, i)),
            &mut |ui, part, _| {
                if let SectionPart::Row(i) = part {
                    view.hit(
                        ui,
                        group.hit(search, i),
                        Some(group),
                        false,
                        i > 0,
                        None,
                        intent,
                    );
                }
            },
        );
        state.page_scroll.mount(ui, list.handle);
        return true;
    }
    let mut visible_hits = search
        .top
        .into_iter()
        .chain(order(search).into_iter().flat_map(|group| {
            search
                .named_releases
                .iter()
                .copied()
                .take(if group == FindGroup::OtherSongs { 5 } else { 0 })
                .map(SearchHit::Release)
                .chain(
                    (0..group.len(search).min(6))
                        .map(move |i| group.hit(search, i))
                        .filter(|&hit| Some(hit) != search.top)
                        .take(if group == FindGroup::Lists { 3 } else { 5 }),
                )
        }));
    let fresh = if state.library_tow.is_swipe_preview() {
        0
    } else {
        state.find_replies.fresh(
            search as *const DiscoverySearch as usize,
            ui.now(),
            search.top.map(hit_key),
            visible_hits.by_ref().map(hit_key),
        )
    };
    let mut ordinal = 0;
    let mut draw = |ui: &mut Ui, hit, group, top, divider, intent: &mut Option<Intent>| {
        let row = ui.view_of(Key::Id(hit_key(hit)), &crate::motion::always(), |ui| {
            view.hit(
                ui,
                hit,
                group,
                top,
                divider,
                Some((&state.find_replies, ordinal)),
                intent,
            );
        });
        ui.set_node_layout(&row, &Node::column().w(Size::Grow).h(Size::Fit));
        if fresh & (1 << ordinal) != 0 {
            super::fade_reply(ui, &row);
        }
        ordinal += 1;
    };
    let list = ui.scroll_view(
        "search-index",
        Node::column().w(Size::Grow).h(Size::Grow),
        |ui| {
            if let Some(top) = search.top {
                let caption = if search.top_caption.is_empty() {
                    "Top result"
                } else {
                    &search.top_caption
                };
                if let Some(width) = desktop_width {
                    desktop_answer(ui, width, caption, "", |ui| {
                        draw(ui, top, None, true, false, intent)
                    });
                } else {
                    section(ui, "top-result", caption, |ui| {
                        draw(ui, top, None, true, false, intent)
                    });
                }
            }
            if !search.empty_facts.is_empty() {
                let message = |ui: &mut Ui| {
                    ui.column(
                        Node::column()
                            .w(Size::Grow)
                            .h(Size::Fit)
                            .pad_x(if phone { 16.0 } else { 32.0 })
                            .pad_y(match desktop_width {
                                None => 8.0,
                                Some(width) if width <= 640.0 => 24.4,
                                Some(_) => 8.4,
                            }),
                        |ui| {
                            ui.label(
                                "Nothing found",
                                if phone { TEXT_15 } else { TEXT_14 }
                                    .weight(500)
                                    .color(INK)
                                    .grow(),
                            );
                            ui.label(
                                &search.empty_facts,
                                if phone {
                                    PARAGRAPH_13.color(SECONDARY)
                                } else {
                                    BODY_DIM
                                }
                                .grow()
                                .wrap(),
                            );
                        },
                    );
                };
                if let Some(width) = desktop_width {
                    desktop_answer(ui, width, "Result", "", message);
                } else {
                    section(ui, "top-result", "Result", message);
                }
                if summary.closest.is_empty() {
                    super::home::unplayed_shelf(ui, catalog, player, desktop_width, intent);
                }
            }
            for group in order(search) {
                if group == FindGroup::OtherSongs && !search.named_releases.is_empty() {
                    ranked_section(
                        ui,
                        desktop_width,
                        "other-releases",
                        "Other releases",
                        &search.named_caption,
                        "",
                        |ui| {
                            for (i, &id) in search.named_releases.iter().take(5).enumerate() {
                                draw(ui, SearchHit::Release(id), None, false, i > 0, intent);
                            }
                        },
                    );
                }
                let count = group.len(search);
                if count == 0 {
                    continue;
                }
                let key = group.label();
                let skip_top = usize::from(Some(group.hit(search, 0)) == search.top);
                if skip_top == count {
                    continue;
                }
                let end = (skip_top + if group == FindGroup::Lists { 3 } else { 5 }).min(count);
                let size = if end < count {
                    search.group_counts[group as usize].as_str()
                } else {
                    ""
                };
                let caption = match group {
                    FindGroup::Songs => &search.songs_caption,
                    FindGroup::OtherSongs => &search.named_caption,
                    _ => "",
                };
                ranked_section(
                    ui,
                    desktop_width,
                    key,
                    group_title(catalog, search, group),
                    caption,
                    size,
                    |ui| {
                        for i in skip_top..end {
                            draw(
                                ui,
                                group.hit(search, i),
                                Some(group),
                                false,
                                i > skip_top,
                                intent,
                            );
                        }
                        if end < count {
                            let label = &search.group_more[group as usize];
                            let show = pxui::Button::DEFAULT
                                .variant(variant::KEY)
                                .size(Size::Grow, Size::Px(if phone { 48.0 } else { 38.0 }))
                                .align(Justify::Start)
                                .pad(Edges::ZERO.l(if view.side_heading {
                                    52.0
                                } else if phone {
                                    68.0
                                } else {
                                    72.0
                                }))
                                .label(TEXT_15)
                                .look(&DIM_LOOKS);
                            if ui.button("show-all", label, &show).clicked {
                                *intent = Some(Intent::FindGroup(Some(group)));
                            }
                        }
                    },
                );
            }
            if !summary.closest.is_empty() {
                section(ui, "closest", "Closest", |ui| {
                    let style = pxui::Button::DEFAULT
                        .variant(variant::ROW)
                        .size(Size::Grow, Size::Px(if phone { 56.0 } else { 52.0 }))
                        .pad(Edges::ZERO.l(16.0).r(16.0))
                        .align(Justify::Start)
                        .label(TEXT_15)
                        .look(&DIM_LOOKS);
                    for (i, suggestion) in summary.closest.iter().enumerate() {
                        if ui
                            .button_content(
                                Key::Id(i as i64),
                                &style.name(&suggestion.title),
                                |ui, _| {
                                    ui.label(&suggestion.title, TEXT_15.color(INK).grow());
                                    ui.label(&suggestion.count, FOOTNOTE);
                                },
                            )
                            .clicked
                        {
                            *intent = Some(Intent::Search(suggestion.query));
                        }
                    }
                });
            }
            if !summary.actions.is_empty() {
                section(ui, "actions", "Actions", |ui| {
                    let style = pxui::Button::DEFAULT
                        .variant(variant::ROW)
                        .size(Size::Grow, Size::Px(if phone { 56.0 } else { 38.0 }))
                        .pad(Edges::ZERO.l(16.0).r(16.0))
                        .align(Justify::Start)
                        .label(TEXT_15)
                        .look(&DIM_LOOKS);
                    for action in summary.actions.iter().take(16) {
                        if ui
                            .button(Key::Id(action.key as i64), &action.label, &style)
                            .clicked
                        {
                            *intent = Some(Intent::ActivateCommand(action.key));
                        }
                    }
                });
            }
        },
    );
    let layout = ui.node_layout(&list).padding(Edges::ZERO);
    ui.set_node_layout(&list, &layout);
    ui.style(&list, &BARE, State::default());
    state.page_scroll.mount(ui, list);
    true
}

pub(super) fn desktop_answer(
    ui: &mut Ui,
    width: f32,
    caption: &str,
    detail: &str,
    mut body: impl FnMut(&mut Ui),
) {
    let wide = width > 900.0;
    let layout = if wide { Node::row() } else { Node::column() };
    let answer = ui.node("top-result", layout.w(Size::Grow).h(Size::Fit).pad_y(10.0));
    ui.within(&answer, &mut |ui| {
        let label = ui.node(
            "caption",
            (if wide {
                Node::column()
            } else {
                Node::row().gap(8.0)
            })
            .w(if wide { Size::Px(160.0) } else { Size::Grow })
            .h(if wide { Size::Fit } else { Size::Px(28.2) })
            .padding(Edges::new(32.0, if wide { 10.0 } else { 4.0 }, 16.0, 0.0)),
        );
        ui.within(&label, &mut |ui| {
            ui.label(caption, TEXT_13.color(INK).weight(500).role(Role::Heading));
            if !detail.is_empty() {
                ui.label(
                    detail,
                    if wide { TEXT_12 } else { TEXT_13 }.color(SECONDARY),
                );
            }
        });
        ui.column(Node::column().w(Size::Grow).h(Size::Fit), &mut body);
    });
}

#[cfg(test)]
#[test]
fn desktop_answer_puts_the_caption_above_or_in_the_margin() {
    let mut ui = crate::test_ui(pxui::Platform::Apple, None, &[crate::FONT]);
    ui.set_a11y(true);
    for (width, x, y) in [(880.0, 0.0, 38.2), (1024.0, 160.0, 10.0)] {
        crate::testing::frame(&mut ui, &pxui::FrameIn::new(width, 600.0), &mut |ui| {
            desktop_answer(ui, width, "Top result", "", |ui| {
                ui.label("Artist name", Label::BODY.w_px(128.0).h_px(88.0));
            });
        })
        .unwrap();
        let at = |name| {
            ui.a11y_nodes()
                .iter()
                .find(|node| ui.a11y_name_of(node) == name)
                .unwrap()
                .rect
        };
        let body = at("Artist name");
        assert_eq!(body.x, x);
        assert!((body.y - y).abs() <= 0.5, "answer y = {}", body.y);
        assert_eq!(at("Top result").x, 32.0);
    }
}

pub(in crate::shell) fn order(search: &DiscoverySearch) -> [FindGroup; 7] {
    let mut groups = GROUPS;
    if search.artist_intent.is_some() && search.remixes.len() >= search.songs.len() {
        groups[1..=3].rotate_right(1);
    }
    groups
}

fn group_title<'a>(catalog: &'a Catalog, search: &DiscoverySearch, group: FindGroup) -> &'a str {
    if group == FindGroup::Remixes
        && let Some(index) = search.artist_intent
        && let Some(artist) = catalog.discovery.artists.get(index)
        && !artist.search_remixes_title.is_empty()
    {
        return &artist.search_remixes_title;
    }
    group.label()
}

pub(super) fn section(ui: &mut Ui, key: &'static str, title: &str, content: impl FnMut(&mut Ui)) {
    section_with_caption(ui, key, title, "", content);
}

pub(super) fn section_with_caption(
    ui: &mut Ui,
    key: &'static str,
    title: &str,
    caption: &str,
    content: impl FnMut(&mut Ui),
) {
    section_label(ui, key, title, caption, "", content);
}

pub(super) fn ranked_section(
    ui: &mut Ui,
    desktop_width: Option<f32>,
    key: &'static str,
    title: &str,
    caption: &str,
    count: &str,
    mut content: impl FnMut(&mut Ui),
) {
    if desktop_width.is_none_or(|width| width <= 900.0) {
        section_label(ui, key, title, caption, count, content);
        return;
    }
    ui.id(key, |ui| {
        rule(ui, "divider", false);
        ui.row(
            Node::row()
                .w(Size::Grow)
                .h(Size::Fit)
                .padding(Edges::ZERO.l(32.0).t(10.0).b(10.0)),
            |ui| {
                ui.column(
                    Node::column()
                        .w_px(148.0)
                        .h(Size::Fit)
                        .padding(Edges::ZERO.t(10.0).r(16.0)),
                    |ui| {
                        ui.row(
                            Node::row()
                                .w(Size::Grow)
                                .h(Size::Fit)
                                .gap(8.0)
                                .align(Align::Center),
                            |ui| {
                                ui.label(
                                    title,
                                    TEXT_13.color(INK).weight(500).lines(2).role(Role::Heading),
                                );
                                if !count.is_empty() {
                                    ui.label(count, MONO_DIM);
                                }
                            },
                        );
                        if !caption.is_empty() {
                            ui.label(
                                caption,
                                Label::BODY
                                    .size(12.0)
                                    .line_height(16.8)
                                    .color(SECONDARY)
                                    .grow()
                                    .wrap()
                                    .lines(2)
                                    .ellipsis(),
                            );
                        }
                    },
                );
                ui.column(Node::column().w(Size::Grow).h(Size::Fit), &mut content);
            },
        );
    });
}

fn section_label(
    ui: &mut Ui,
    key: &'static str,
    title: &str,
    caption: &str,
    count: &str,
    mut content: impl FnMut(&mut Ui),
) {
    let phone = compact(ui);
    let top_height = if !caption.is_empty() {
        32.0
    } else if phone {
        30.2
    } else {
        28.0
    };
    ui.id(key, |ui| {
        ui.column(
            Node::column()
                .w(Size::Grow)
                .h(Size::Fit)
                .pad_y(if key == "top-result" { 0.0 } else { 8.0 }),
            |ui| {
                if key != "top-result" {
                    rule(ui, "divider", false);
                }
                ui.row(
                    Node::row()
                        .w(Size::Grow)
                        .h_px(if key == "top-result" {
                            top_height
                        } else {
                            28.0
                        })
                        .pad_x(if phone { 16.0 } else { 32.0 })
                        .align(Align::Center),
                    |ui| {
                        ui.label(title, TEXT_13.color(INK).weight(500).role(Role::Heading));
                        if !count.is_empty() {
                            ui.node(
                                "count-gap",
                                Node::DEFAULT.w_px(if phone { 16.0 } else { 8.0 }),
                            );
                            ui.label(count, MONO_DIM);
                        }
                        if !caption.is_empty() {
                            ui.node("caption-gap", Node::DEFAULT.w_px(8.0));
                            ui.label(caption, TEXT_13.color(SECONDARY));
                        }
                    },
                );
                content(ui);
            },
        );
    });
}

/// Resolved only when a result is picked. The UI can keep borrowing the ranked data while typing.
pub struct SearchPlayback {
    pub songs: std::sync::Arc<[i64]>,
    pub start: usize,
    pub context: std::sync::Arc<lw_core::context::PlaybackContext>,
    pub seconds: Option<f64>,
}

impl ShellState {
    pub fn search_playback(
        &mut self,
        catalog: &Catalog,
        hit: Option<SearchHit>,
        group: Option<FindGroup>,
        mode: SearchPlayMode,
    ) -> Option<SearchPlayback> {
        let (search, query, context) = if self.commands_visible {
            let results = self.command_results(catalog)?;
            (&results.discovery, results.query, &results.context)
        } else if self.route == Route::Find {
            let results = self.collection(catalog)?;
            let summary = self.find_view(catalog)?.find.as_ref()?;
            (&summary.discovery, self.query, &results.context)
        } else {
            return None;
        };
        let scope = match group {
            Some(FindGroup::Songs) => &search.song_ids,
            Some(FindGroup::Remixes) => &search.remix_ids,
            Some(FindGroup::OtherSongs) => &search.other_song_ids,
            _ => &search.all_song_ids,
        };
        let mut seconds = None;
        let mut context = context.clone();
        let (songs, start) = match hit {
            Some(hit) => {
                if search.top != Some(hit)
                    && !matches!(hit, SearchHit::Release(id) if search.named_releases.contains(&id))
                    && !GROUPS
                        .into_iter()
                        .any(|group| (0..group.len(search)).any(|i| group.hit(search, i) == hit))
                {
                    return None;
                }
                let entry = Hit::from(catalog, hit)?;
                if let Some(route) = entry.route {
                    let collection = catalog.collection(route)?;
                    context = collection.context.clone();
                    let songs = if let Route::Artist(index) = route {
                        &catalog.discovery.artists.get(index)?.playable_ids
                    } else {
                        &collection.ids
                    };
                    (songs.clone(), 0)
                } else {
                    let row = catalog.row(entry.song?);
                    if let SearchHit::Lyrics { line, .. } = hit
                        && mode != SearchPlayMode::FromStart
                    {
                        seconds = match catalog.discovery.lyrics.get(&row.id)?.as_ref() {
                            Lyrics::Synced(lines) => {
                                Some(lines.get(line)?.start_ms as f64 / 1000.0)
                            }
                            _ => None,
                        };
                    }
                    if mode == SearchPlayMode::Next {
                        (std::sync::Arc::from([row.id]), 0)
                    } else if let Some(start) = scope.iter().position(|id| *id == row.id) {
                        (scope.clone(), start)
                    } else {
                        let album = *catalog.discovery.track_to_release.get(entry.song?)?;
                        let collection = catalog.albums.get(album)?;
                        context = collection.context.clone();
                        (
                            collection.ids.clone(),
                            collection.ids.iter().position(|id| *id == row.id)?,
                        )
                    }
                }
            }
            None => (scope.clone(), 0),
        };
        if songs.is_empty() {
            return None;
        }
        self.remember_search(query);
        Some(SearchPlayback {
            songs,
            start,
            context,
            seconds,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_lead_shuffles_the_selected_collection() {
        let catalog = crate::tests::prepared(vec![lw_core::Song {
            id: Some(1),
            title: "Morning".into(),
            album: "Signal".into(),
            artist: "Example artist".into(),
            ..Default::default()
        }]);
        let player = PlayerView::default();
        let state = ShellState::default();
        let search = DiscoverySearch::default();
        for (width, hit) in [
            (472.0, SearchHit::Artist(0)),
            (880.0, SearchHit::Release(0)),
        ] {
            let mut ui = crate::test_ui(pxui::Platform::Apple, None, &[crate::FONT]);
            ui.set_a11y(true);
            let view = View {
                catalog: &catalog,
                player: &player,
                songs: catalog.all.as_ref().unwrap(),
                tow: &state.library_tow,
                phone: false,
                width,
                side_heading: false,
                search: &search,
            };
            let draw = |ui: &mut Ui| {
                let mut intent = None;
                crate::testing::frame(ui, &pxui::FrameIn::new(1024.0, 400.0), &mut |ui| {
                    ui.column(Node::column().w_px(width), |ui| {
                        view.hit(ui, hit, None, true, false, None, &mut intent);
                    });
                })
                .unwrap();
                intent
            };
            draw(&mut ui);
            if let SearchHit::Artist(index) = hit {
                let facts = &catalog.discovery.artists[index].search_lead_facts;
                assert!(
                    ui.a11y_nodes()
                        .iter()
                        .any(|node| { ui.a11y_name_of(node) == facts && node.rect.w > 100.0 })
                );
            }
            let button = |name| {
                *ui.a11y_nodes()
                    .iter()
                    .find(|node| node.is_role(Role::Button) && ui.a11y_name_of(node) == name)
                    .unwrap()
            };
            let play = button("Play");
            let shuffle = button("Shuffle");
            assert_eq!(shuffle.rect.x + shuffle.rect.w, width - 32.0);
            assert_eq!(shuffle.rect.x - play.rect.x - play.rect.w, 8.0);
            ui.inject_a11y(&[pxui::A11yAction {
                id: shuffle.id,
                action_code: 1,
                ..Default::default()
            }]);
            assert_eq!(
                draw(&mut ui),
                Some(Intent::PlayFound {
                    hit: Some(hit),
                    group: None,
                    mode: SearchPlayMode::Shuffle
                })
            );
        }
    }

    #[test]
    fn phone_chips_and_song_actions_accept_taps_at_their_edges() {
        let catalog = crate::tests::prepared(vec![lw_core::Song {
            id: Some(1),
            title: "Morning".into(),
            album: "Signal".into(),
            release_year: Some(2008),
            ..Default::default()
        }]);
        let state = ShellState::default();
        let player = PlayerView::default();
        let search = DiscoverySearch::default();
        for width in [375.0, 390.0] {
            let mut ui = crate::test_ui(pxui::Platform::Apple, None, &[crate::FONT, crate::MONO]);
            ui.set_a11y(true);
            let query = Query::new("Morning").unwrap();
            let view = View {
                catalog: &catalog,
                player: &player,
                songs: catalog.all.as_ref().unwrap(),
                tow: &state.library_tow,
                phone: true,
                width,
                side_heading: false,
                search: &search,
            };
            let draw = |ui: &mut Ui, time, events: &[pxui::Event]| {
                let mut intent = None;
                let frame = pxui::FrameIn::new(width, 812.0)
                    .time(time)
                    .reduced_motion(true)
                    .events(events);
                crate::testing::frame(ui, &frame, &mut |ui| {
                    super::super::filter_strip(ui, &catalog, query, |changed| {
                        intent = changed.map(Intent::Search);
                    });
                    for top in [false, true] {
                        ui.id(Key::Id(i64::from(top)), |ui| {
                            view.hit(ui, SearchHit::Song(0), None, top, false, None, &mut intent);
                        });
                    }
                })
                .unwrap();
                intent
            };
            draw(&mut ui, 0.0, &[]);
            let rect = |name, role| {
                ui.a11y_nodes()
                    .iter()
                    .find(|node| ui.a11y_name_of(node) == name && node.is_role(role))
                    .unwrap()
                    .rect
            };
            let year = rect("Year", Role::Button);
            let offline = rect("On this device", Role::CheckBox);
            let unplayed = rect("Not played", Role::CheckBox);
            for chip in [year, offline, unplayed] {
                assert!(chip.w >= 44.0 && chip.h == 44.0, "{width}: {chip:?}");
            }
            assert!(year.x + year.w <= offline.x && offline.x + offline.w <= unplayed.x);
            let more = ui
                .a11y_nodes()
                .iter()
                .filter(|node| {
                    ui.a11y_name_of(node) == "Actions for Morning" && node.is_role(Role::Button)
                })
                .map(|node| node.rect)
                .collect::<Vec<_>>();
            assert_eq!(more.len(), 2);
            for key in &more {
                assert_eq!((key.w, key.h), (44.0, 44.0));
                assert!(key.x + key.w <= width);
            }
            let next = rect("Play next", Role::Button);
            assert!(next.x + next.w <= more[1].x);
            let tap = |ui: &mut Ui, x: f32, y: f32, t: f64| {
                let phase_frame = |ui: &mut Ui, phase, time| {
                    let touch = pxui::Touch::new(1, 3, [x.into(), y.into()], time, 1.0, phase);
                    draw(
                        ui,
                        time,
                        &[pxui::Event {
                            kind: pxui::Event::TOUCH,
                            text: pxui::Str {
                                ptr: (&touch as *const pxui::Touch).cast(),
                                len: std::mem::size_of::<pxui::Touch>(),
                            },
                            ..Default::default()
                        }],
                    )
                };
                assert_eq!(phase_frame(ui, 0, t), None);
                phase_frame(ui, 2, t + 0.05)
            };
            assert_eq!(
                tap(&mut ui, offline.x + 3.0, offline.y + 2.0, 0.1),
                query.toggle_token("offline").map(Intent::Search)
            );
            assert!(matches!(
                tap(&mut ui, more[0].x + 2.0, more[0].y + 22.0, 0.3),
                Some(Intent::SongMenu(_, 1, _, _))
            ));
        }
    }

    #[test]
    fn review_lyric_result_cannot_activate_replacement_text_at_the_old_line_number() {
        use lw_core::discovery::LyricLine;
        use std::{collections::HashMap, sync::Arc};
        let line = |text: &str, start_ms| {
            Arc::new(Lyrics::Synced(vec![LyricLine {
                start_ms,
                text: text.into(),
                stanza_start: false,
            }]))
        };
        let mut catalog = Catalog::with_library(crate::catalog::Library::with_discovery(
            vec![lw_core::Song {
                id: Some(1),
                title: "Night watch".into(),
                album: "Example".into(),
                ..Default::default()
            }],
            &[],
            HashMap::new(),
            HashMap::from([(1, line("lantern", 21_000))]),
            None,
            |_| (0, None),
        ));
        let query = Query::new("lantern").unwrap();
        let discovery = catalog.discovery_search(query.as_str());
        let hit = discovery.lyrics[0];
        catalog.project(
            Request {
                commands: None,
                scope: Scope::Find,
                query,
                sort: Sort::Original,
                ascending: true,
            },
            vec![],
        );
        Arc::make_mut(catalog.view.as_mut().unwrap())
            .find
            .as_mut()
            .unwrap()
            .discovery = discovery;
        let mut state = ShellState::default();
        state.apply(Intent::Navigate(Route::Find));
        state.apply(Intent::Search(query));
        let matched = state.search_playback(
            &catalog,
            Some(hit),
            Some(FindGroup::Lyrics),
            SearchPlayMode::Play,
        );
        assert_eq!(matched.unwrap().seconds, Some(21.0));
        Arc::make_mut(&mut Arc::make_mut(&mut catalog.library).discovery)
            .lyrics
            .insert(1, line("unrelated", 90_000));
        let stale = state.search_playback(
            &catalog,
            Some(hit),
            Some(FindGroup::Lyrics),
            SearchPlayMode::Play,
        );
        assert!(
            stale.is_none(),
            "stale lyric jumped to {:?}",
            stale.and_then(|play| play.seconds)
        );
    }

    #[test]
    fn phone_release_facts_keep_the_artist_link_and_song_count() {
        let mut catalog = crate::tests::prepared(
            (1..=2)
                .map(|id| lw_core::Song {
                    id: Some(id),
                    title: format!("Track {id}"),
                    artist: "Some Artist".into(),
                    album_artist: "Some Artist".into(),
                    album: "Remixes".into(),
                    release_year: Some(2008),
                    ..Default::default()
                })
                .collect(),
        );
        let facts = "Artist · 2 releases · 4 songs · 5 remixes";
        let library = std::sync::Arc::make_mut(&mut catalog.library);
        std::sync::Arc::make_mut(&mut library.discovery).artists[0].search_lead_facts =
            facts.into();
        let state = ShellState::default();
        let player = PlayerView::default();
        let search = DiscoverySearch::default();
        let view = View {
            catalog: &catalog,
            player: &player,
            songs: catalog.all.as_ref().unwrap(),
            tow: &state.library_tow,
            phone: true,
            width: 375.0,
            side_heading: false,
            search: &search,
        };
        let mut ui = crate::test_ui(pxui::Platform::Apple, None, &[crate::FONT]);
        ui.set_a11y(true);
        let frame = pxui::FrameIn::new(375.0, 667.0);
        let draw = |ui: &mut Ui| {
            let mut intent = None;
            crate::testing::frame(ui, &frame, &mut |ui| {
                view.hit(
                    ui,
                    SearchHit::Release(0),
                    None,
                    true,
                    false,
                    None,
                    &mut intent,
                );
            })
            .unwrap();
            intent
        };
        draw(&mut ui);
        let link = ui
            .a11y_nodes()
            .iter()
            .find(|node| node.is_role(Role::Link) && ui.a11y_name_of(node) == "Some Artist")
            .expect("lead credit is a link");
        assert!(link.rect.w >= 40.0);
        let id = link.id;
        for fact in ["2", "songs"] {
            assert!(
                ui.a11y_nodes()
                    .iter()
                    .any(|node| node.is_role(Role::Label) && ui.a11y_name_of(node) == fact),
                "missing {fact}"
            );
        }
        ui.inject_a11y(&[pxui::A11yAction {
            id,
            action_code: 1,
            ..Default::default()
        }]);
        assert_eq!(draw(&mut ui), Some(Intent::Navigate(Route::Artist(0))));
        crate::testing::frame(&mut ui, &frame, &mut |ui| {
            view.hit(ui, SearchHit::Artist(0), None, true, false, None, &mut None);
        })
        .unwrap();
        let artist_facts = ui
            .a11y_nodes()
            .iter()
            .find(|node| ui.a11y_name_of(node) == facts)
            .expect("artist facts are available as one label");
        assert!(
            artist_facts.rect.h >= 36.0,
            "facts should wrap to two lines: {:?}",
            artist_facts.rect
        );
    }
}
