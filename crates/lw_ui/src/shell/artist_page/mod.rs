//! An artist's page and its "Show all" pages, on the desktop and the phone.
//!
//! The page is one scroller: a header, the strip of sections (over the page once the header is gone on the desktop, sticky on the
//! phone) and the sections. Every height is computed before anything is built, so a tab lands on its section at once. Each
//! section is a retained view and does not rebuild as the page scrolls. "Show all" is a virtual list of rows of one height.
use super::compact::list::{BACK_KEY, Offline, PLAY_KEY, PLAY_PRIMARY, WORD, offline_key};
use super::library_tow::Follower;
use super::*;
use std::fmt::Write;

mod model;
mod row;
mod title;
pub use model::{Act, ArtistAction, Opened, Part, SongPlace, Target};
use model::{PEOPLE, Page, SHOWN, Section, count, long, name};
pub(super) use model::{State, View};
use row::{Words, put_numbers};

/// The menu key of a song row here, which has no place in a collection.
pub(super) const SONG_MENU: u64 = u64::MAX - 1;
const BACK: f32 = 40.0;
const PHONE_BACK: f32 = 54.0;
const STRIP: f32 = 45.0;
const KEYS: f32 = 52.0;
/// The margin that holds the names of sections, and its gap to the rows.
const MARGIN: f32 = 176.0;
const GAP: f32 = 24.0;
const INSET: f32 = 32.0;
const CARD_TEXT: f32 = 8.0 + 17.5 + 18.2;
const PHONE_CARD: f32 = 136.0;
const MAX_SECTIONS: usize = 8;

const HEADING: Label = Label::BODY
    .size(14.0)
    .line_height(19.6)
    .weight(500)
    .wrap()
    .color(INK);
const FACTS: Label = Label::BODY
    .size(14.0)
    .line_height(19.6)
    .wrap()
    .color(SECONDARY);
const PHONE_FACTS: Label = FACTS.size(13.0).line_height(18.2);
const FIELD: pxui::SearchField = pxui::SearchField::DEFAULT
    .name("Filter")
    .placeholder("Filter")
    .variant(variant::DESKTOP);
const SORT_KEY: pxui::Button = TOOL.pad(Edges::ZERO.l(10.0).r(10.0));
const LINK: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::LINK)
    .size(Size::Fit, Size::Px(44.0))
    .centered()
    .pad(Edges::ZERO)
    .label(BODY_DIM)
    .look(&SECONDARY_RULE);

/// Text put together on the stack; what does not fit is left out.
pub(super) struct Text {
    bytes: [u8; 512],
    len: usize,
}
impl Text {
    const fn new() -> Self {
        Self {
            bytes: [0; 512],
            len: 0,
        }
    }
    pub(super) fn of(args: std::fmt::Arguments<'_>) -> Self {
        let mut text = Self::new();
        let _ = text.write_fmt(args);
        text
    }
    pub(super) fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).unwrap_or_default()
    }
}
impl Write for Text {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        let text = &text[..text.floor_char_boundary(self.bytes.len() - self.len)];
        self.bytes[self.len..][..text.len()].copy_from_slice(text.as_bytes());
        self.len += text.len();
        Ok(())
    }
}

/// How wide the page is decides its form.
#[derive(Clone, Copy, PartialEq)]
struct Form {
    phone: bool,
    /// The names of sections stand above their rows.
    fold: bool,
    /// Rows have two lines.
    two: bool,
    /// There is room for how often a song was played.
    wide: bool,
}
impl Form {
    fn of(phone: bool, width: f32, whole: bool) -> Self {
        Self {
            phone,
            fold: phone || width < 680.0,
            two: phone || width < if whole { 680.0 } else { 840.0 },
            wide: !phone && width >= if whole { 840.0 } else { 1040.0 },
        }
    }
    fn row(self) -> f32 {
        match (self.phone, self.two) {
            (true, _) => 56.0,
            (_, true) => 54.0,
            _ => 38.0,
        }
    }
}
#[derive(Clone, Copy)]
struct Cx<'a> {
    catalog: &'a Catalog,
    state: &'a ShellState,
    player: &'a PlayerView<'a>,
    page: &'a Page,
    artist: usize,
    width: f32,
    form: Form,
}
impl Cx<'_> {
    fn device(&self) -> bool {
        self.state.artist.view.device
    }
    /// What a kept part of the page shows, besides its own place.
    fn revision(&self) -> u64 {
        crate::hash((
            self.page.key,
            self.state.artist.picked,
            (self.player.current_id, self.player.playing),
            self.player.downloads,
            self.player
                .artwork
                .map_or(0, crate::artwork::Images::revision),
            self.width.to_bits(),
        ))
    }
    /// How many covers stand in a row, and how wide one is.
    fn plates(&self) -> (usize, f32) {
        if self.form.phone {
            return (SHOWN, PHONE_CARD);
        }
        let (room, least) = if self.form.fold {
            (self.width - 2.0 * INSET, 120.0)
        } else {
            (self.width - MARGIN - GAP - 2.0 * INSET, 140.0)
        };
        let count = (((room + 16.0) / (least + 16.0)) as usize).max(2);
        (count, (room - 16.0 * (count - 1) as f32) / count as f32)
    }
    fn limit(&self, section: &Section) -> usize {
        match section.part {
            _ if section.plates => self.plates().0,
            Part::WorksWith if !self.form.phone && self.width >= 840.0 => PEOPLE,
            _ => SHOWN,
        }
    }
    /// The name of a section; short is its tab's.
    fn heading(&self, section: &Section, short: bool) -> Text {
        let parts = || self.page.sections.iter().map(|section| section.part);
        let both =
            || parts().any(|p| p == Part::RemixesBy) && parts().any(|p| p == Part::RemixesOf);
        let artist = name(self.catalog, self.artist);
        let phone = short && self.form.phone;
        let fixed = match section.part {
            Part::Songs if self.page.played && !phone => "Top songs",
            Part::Songs => "Songs",
            Part::Albums => "Albums",
            Part::Eps if phone => "Singles",
            Part::Eps => "EPs and singles",
            Part::Parts => "Parts of albums",
            Part::RemixesBy | Part::RemixesOf if phone && !both() => "Remixes",
            Part::RemixesBy if short => "Remixes by",
            Part::RemixesOf if short => "Remixes of",
            Part::RemixesBy => return Text::of(format_args!("Remixes by {artist}")),
            Part::RemixesOf => return Text::of(format_args!("Remixes of {artist}")),
            Part::GuestOn => "Guest on",
            Part::WorksWith => "Works with",
        };
        Text::of(format_args!("{fixed}"))
    }
    fn why(&self, section: &Section) -> Text {
        match section.part {
            Part::Songs if self.page.played => Text::of(format_args!("by your plays")),
            Part::RemixesOf => {
                let songs = self.page.sections.iter().find(|s| s.part == Part::Songs);
                let songs = songs.map_or(0, |section| section.total);
                Text::of(format_args!("among the {songs} songs"))
            }
            _ => Text::new(),
        }
    }
}
fn lines(ui: &mut Ui, text: &str, style: Label, width: f32) -> usize {
    let measured = ui.text_service().measure(text, style, Some(width.max(1.0)));
    measured.map_or(1, |metrics| metrics.lines.max(1) as usize)
}

/// Where one section stands in the scrolled content.
#[derive(Clone, Copy, Default)]
struct Place {
    top: f32,
    height: f32,
    /// The part of it above its rows.
    head: f32,
    shown: usize,
    piece: usize,
}
fn place(ui: &mut Ui, cx: &Cx<'_>, index: usize, strip: bool) -> Place {
    let section = &cx.page.sections[index];
    let shown = cx.limit(section).min(section.items.len());
    let more = shown < section.items.len();
    let Form {
        phone, fold, two, ..
    } = cx.form;
    let rows = if section.plates {
        let around = if phone { 8.0 } else { 14.0 };
        cx.plates().1 + CARD_TEXT + around
    } else if section.part == Part::WorksWith {
        56.0 * if two { shown } else { shown.div_ceil(2) } as f32
    } else {
        let span = if fold {
            (INSET, cx.width)
        } else {
            (8.0, cx.width - (INSET + MARGIN + GAP - 8.0))
        };
        (0..section.lines.len())
            .map(|index| row::height(ui, cx, section, index, span))
            .sum()
    };
    let all = match (more, phone) {
        (false, _) => 0.0,
        (_, true) => 48.0,
        _ => 38.0,
    };
    let (head, height) = if phone {
        // the strip above names the first section
        let head = match (index, strip) {
            (0, true) => 4.0,
            (0, _) => 20.0 + 21.0 + 8.0,
            _ => 1.0 + 20.0 + 21.0 + 8.0,
        };
        (head, head + rows + all)
    } else if fold {
        let head = 1.0 + 12.0 + 19.6 + 4.0;
        (head, head + rows + all + 8.0)
    } else {
        let heading = cx.heading(section, false);
        let mut words = 9.0 + 19.6 * lines(ui, heading.as_str(), HEADING, MARGIN) as f32;
        words += if section.items.len() > 1 { 19.6 } else { 0.0 };
        words += if cx.why(section).len > 0 { 18.2 } else { 0.0 };
        let foot = if more { 8.0 } else { 18.0 };
        (0.0, 1.0 + 18.0 + words.max(rows + all) + foot)
    };
    Place {
        top: 0.0,
        height,
        head,
        shown,
        piece: 0,
    }
}

/// The sizes of the artist's header.
struct Head {
    size: f32,
    lines: usize,
    facts: usize,
    room: f32,
    cover: f32,
    height: f32,
}
fn head(ui: &mut Ui, cx: &Cx<'_>) -> Head {
    let title = name(cx.catalog, cx.artist);
    let Form { phone, fold, .. } = cx.form;
    let (cover, room, [most, least, wrapped]) = if phone {
        (96.0, cx.width - 144.0, [40.0, 26.0, 26.0])
    } else if fold {
        (112.0, cx.width - 196.0, [48.0, 30.0, 28.0])
    } else {
        (
            MARGIN,
            cx.width - MARGIN - GAP - 2.0 * INSET,
            [72.0, 42.0, 38.0],
        )
    };
    let at_100 = title_style(100.0);
    let natural = ui.text_service().width(title, at_100, None).unwrap_or(1.0);
    let one = (room / natural.max(1.0) * 100.0).floor();
    let size = if one >= least {
        one.min(most)
    } else if title.chars().count() > 40 {
        (wrapped * 0.8_f32).round()
    } else {
        wrapped
    };
    let line = if phone { size * 1.05 } else { size };
    let lines_of = lines(ui, title, title_style(size).line_height(line), room);
    let style = if phone { PHONE_FACTS } else { FACTS };
    let facts = lines(ui, &cx.page.facts, style, room);
    let words = lines_of as f32 * line
        + if phone {
            4.0 + facts as f32 * 18.2
        } else {
            6.0 + facts as f32 * 19.6
        };
    let device = if cx.device() { 42.0 } else { 0.0 };
    let height = if phone {
        cover.max(words) + 16.0 + KEYS + 16.0 + device
    } else if fold {
        BACK + 12.0 + cover.max(words) + 20.0 + KEYS + 20.0 + device
    } else {
        BACK + 12.0 + cover.max(words + 20.0 + KEYS) + 24.0 + device
    };
    Head {
        size,
        lines: lines_of,
        facts,
        room,
        cover,
        height,
    }
}
const fn title_style(size: f32) -> Label {
    Label::BODY
        .size(size)
        .line_height(size)
        .weight(500)
        .tracking(TIGHT_3)
        .wrap()
        .color(INK)
}

pub(super) fn view(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    player: &PlayerView<'_>,
    width: f32,
    intent: &mut Option<Intent>,
) {
    let Route::Artist(artist) = state.route else {
        return;
    };
    if artist >= catalog.artists.len() {
        return;
    }
    let phone = compact(ui);
    let page = state.artist.page(catalog, artist);
    let part = state.artist.view.part;
    let cx = Cx {
        catalog,
        state,
        player,
        page: &page,
        artist,
        width,
        form: Form::of(phone, width, part.is_some()),
    };
    ui.column(Node::column().w(Size::Grow).h(Size::Grow), |ui| {
        let head = part.is_none().then(|| head(ui, &cx));
        let offset = ui
            .box_of_key(Key::Resolved(state.artist.scroller.get()))
            .map_or(0.0, |list| ui.scroll(&list).painted);
        if phone {
            // the name stays in sight once the header, which has it, is gone
            let gone = match &head {
                Some(head) => offset > head.height - KEYS - 32.0,
                None => offset > 0.0,
            };
            phone_bar(ui, &cx, gone, intent);
        }
        match head {
            Some(head) => sections(ui, &cx, &head, offset, intent),
            None => all(ui, &cx, intent),
        }
    });
}

/// Where Back leads.
fn back_label<'a>(cx: &Cx<'a>) -> &'a str {
    let Cx { catalog, state, .. } = *cx;
    match state.back_route() {
        Some(Route::Artist(artist)) => name(catalog, artist),
        Some(Route::Albums) => "Albums",
        Some(Route::Songs) => "Songs",
        Some(Route::Lists) => "Lists",
        Some(Route::Find) => state.find_back_label(),
        Some(Route::Files) => "Folders",
        Some(route @ (Route::Album(_) | Route::Collection(_))) => catalog
            .collection(route)
            .map_or("Back", |group| group.title.as_str()),
        _ => "Artists",
    }
}
fn phone_bar(ui: &mut Ui, cx: &Cx<'_>, gone: bool, intent: &mut Option<Intent>) {
    let artist = name(cx.catalog, cx.artist);
    let label = if gone { artist } else { back_label(cx) };
    let page = cx.state.artist.view.part.is_none();
    ui.row(
        Node::row()
            .w(Size::Grow)
            .h_px(PHONE_BACK)
            .align(Align::Center)
            .padding(Edges::ZERO.t(10.0).r(6.0))
            .look(PAPER_FILL),
        |ui| {
            let words = ui.text_service().width(label, LEAD_DIM, None);
            let room = cx.width - if page { 62.0 } else { 12.0 };
            let width = (words.unwrap_or(0.0).ceil() + 44.0).min(room);
            let key = BACK_KEY.size(Size::Px(width), Size::Px(44.0));
            if ui.button("back", label, &key).clicked {
                *intent = Some(Intent::Back);
            }
            ui.node("space", Node::DEFAULT.w(Size::Grow));
            if page {
                let more = Text::of(format_args!("More for {artist}"));
                let key = ui.icon_button(
                    "page-actions",
                    icon_sized(Icon::More, 22.0),
                    more.as_str(),
                    &ICON_44.look(&ICON_LOOKS),
                );
                if key.clicked {
                    *intent = Some(page_menu(ui, &key.handle));
                }
            }
        },
    );
}
fn page_menu(ui: &Ui, key: &Handle) -> Intent {
    let at = ui.rect(key);
    Intent::Artist(ArtistAction::Menu(
        Target::Page,
        (at.x + at.w, at.y + at.h + 2.0),
    ))
}
fn desktop_back(ui: &mut Ui, cx: &Cx<'_>, intent: &mut Option<Intent>) {
    ui.row(Node::row().w(Size::Grow).h_px(BACK), |ui| {
        let key = super::detail::BACK_KEY
            .size(Size::Fit, Size::Px(BACK))
            .pad(Edges::ZERO.l(26.0).t(BACK - 19.6).r(12.0))
            .name("Back");
        if ui.button("back", back_label(cx), &key).clicked {
            *intent = Some(Intent::Back);
        }
    });
}

fn act(target: Target, act: Act) -> Option<Intent> {
    Some(Intent::Artist(ArtistAction::Do(target, act)))
}
/// Play, Shuffle when there is something to shuffle, Keep offline and, on the desktop, more.
fn keys(ui: &mut Ui, cx: &Cx<'_>, width: f32, intent: &mut Option<Intent>) {
    let songs = cx.page.rows.len();
    let gap = 8.0;
    let show_shuffle = songs > 1;
    let show_offline = cx.state.artist.view.part.is_none();
    let button = |style: pxui::Button<'static>, extra: f32| {
        if !cx.form.phone || !show_offline {
            return style;
        }
        // CSS gives each button its intrinsic text width, then divides the remaining room evenly.
        let base = if show_shuffle {
            (width - 16.0 - 20.0 - 52.0) / 3.0
        } else {
            (width - 8.0 - 52.0) / 2.0
        };
        style.size(Size::Px((base + extra).max(1.0)), Size::Px(KEYS))
    };
    ui.id("keys", |ui| {
        ui.row(Node::row().w_px(width).h_px(KEYS).gap(8.0), |ui| {
            let key = button(PLAY_PRIMARY, 0.0)
                .icon(icon_drawing(Icon::Play))
                .icon_size(18.0)
                .gap(gap)
                .disabled(songs == 0);
            if ui.button("play", "Play", &key).clicked {
                *intent = act(Target::Page, Act::Play);
            }
            let key = button(PLAY_KEY, 20.0)
                .icon(icon_drawing(Icon::Shuffle))
                .icon_size(18.0)
                .gap(gap);
            if songs > 1 && ui.button("shuffle", "Shuffle", &key).clicked {
                *intent = act(Target::Page, Act::Shuffle);
            }
            if cx.state.artist.view.part.is_some() {
                return;
            }
            let offline = Offline::of_rows(cx.catalog, &cx.page.rows, &cx.player.downloads);
            if offline_key(ui, offline, songs > 0, button(PLAY_KEY, 52.0).gap(gap)) {
                *intent = act(Target::Page, Act::KeepOffline);
            }
            if !cx.form.phone {
                let more = Text::of(format_args!("More for {}", name(cx.catalog, cx.artist)));
                let key = ui.icon_button(
                    "page-actions",
                    icon_sized(Icon::More, 20.0),
                    more.as_str(),
                    &pxui::IconButton::sized(KEYS, KEYS).look(&PLAY_KEY_LOOKS),
                );
                if key.clicked {
                    *intent = Some(page_menu(ui, &key.handle));
                }
            }
        });
    });
}
/// Says that the page shows this device alone, and leads back to everything.
fn device_chip(ui: &mut Ui, intent: &mut Option<Intent>) {
    if ui
        .checkbox("on-device", "On this device", true, &CHIP)
        .changed
    {
        *intent = Some(Intent::Artist(ArtistAction::OnDevice(false)));
    }
}

fn header(ui: &mut Ui, cx: &Cx<'_>, head: &Head, intent: &mut Option<Intent>) {
    let Form { phone, fold, .. } = cx.form;
    let title = name(cx.catalog, cx.artist);
    let artwork = cx
        .player
        .artwork
        .map_or(0, crate::artwork::Images::revision);
    ui.id("artist-header", |ui| {
        ui.column(Node::column().w(Size::Grow).h_px(head.height), |ui| {
            if !phone {
                let back = ui.view_of("back-key", &crate::motion::always(), |ui| {
                    desktop_back(ui, cx, intent)
                });
                cx.state
                    .library_tow
                    .follow(cx.state.route, Follower::Home, &back);
            }
            let line = if phone { head.size * 1.05 } else { head.size };
            let words = head.lines as f32 * line
                + if phone {
                    4.0 + head.facts as f32 * 18.2
                } else {
                    6.0 + head.facts as f32 * 19.6
                };
            let beside = !phone && !fold;
            let top = if phone { 0.0 } else { BACK + 12.0 };
            let inset = if phone { 16.0 } else { INSET };
            let column = words + if beside { 20.0 + KEYS } else { 0.0 };
            let tall = head.cover.max(column);
            // the cover is a release's, so it opens that release
            let at = (
                inset,
                top + if fold && !phone {
                    0.0
                } else {
                    tall - head.cover
                },
            );
            let mut art = None;
            let mut cover = |ui: &mut Ui| {
                let key = (cx.page.key, artwork, head.cover.to_bits());
                let view = ui.view_of("artist-cover", &key, |ui| match cx.page.cover {
                    Some(album) => {
                        row::album_cover(ui, cx, album, head.cover);
                    }
                    None => row::artist_cover(ui, cx, cx.artist, head.cover),
                });
                let place = Node::stack().w_px(head.cover).h_px(head.cover);
                ui.set_node_layout(&view, &place);
                art = Some(view);
            };
            let place = Node::stack()
                .w_px(head.cover)
                .h_px(head.cover)
                .at(at.0, at.1);
            ui.stack(place, |ui| {
                let Some(album) = cx.page.cover else {
                    return cover(ui);
                };
                let title = &cx.catalog.albums[album].title;
                let said = Text::of(format_args!("Cover of {title}, open this release"));
                let key = row::CELL
                    .size(Size::Px(head.cover), Size::Px(head.cover))
                    .name(said.as_str());
                if ui.button_content("cover", &key, |ui, _| cover(ui)).clicked {
                    *intent = Some(Intent::Navigate(Route::Album(album)));
                }
            });
            let left = inset
                + head.cover
                + if phone {
                    16.0
                } else if fold {
                    20.0
                } else {
                    GAP
                };
            let words_top = top + if fold && !phone { 0.0 } else { tall - column };
            ui.column(
                Node::column()
                    .w_px(head.room)
                    .h_px(column)
                    .at(left, words_top),
                |ui| {
                    ui.column(
                        Node::column()
                            .w_px(head.room)
                            .h_px(head.lines as f32 * line),
                        |ui| {
                            let name = ui.view_of(
                                "artist-title",
                                &(cx.page.key, head.size.to_bits(), head.room.to_bits()),
                                |ui| {
                                    let style = title_style(head.size)
                                        .line_height(line)
                                        .w_px(head.room)
                                        .role(Role::Heading);
                                    ui.label(title, style);
                                },
                            );
                            ui.set_node_layout(&name, &albums::TITLE_PLACE);
                            if let Some(art) = &art {
                                let tow = &cx.state.library_tow;
                                tow.land(
                                    ui,
                                    cx.state.route,
                                    art,
                                    &name,
                                    (head.size, title_style(head.size).line_height(line)),
                                );
                            }
                        },
                    );
                    spacer(ui, "facts-gap", if phone { 4.0 } else { 6.0 });
                    let facts_line = if phone { 18.2 } else { 19.6 };
                    let style = if phone { PHONE_FACTS } else { FACTS }
                        .h_px(head.facts as f32 * facts_line);
                    let facts = ui.view_of("facts", &cx.page.key, |ui| {
                        ui.label(&cx.page.facts, style.w_px(head.room));
                    });
                    cx.state
                        .library_tow
                        .follow(cx.state.route, Follower::Note(0), &facts);
                },
            );
            let bottom = top + tall;
            let (left, foot, room) = if beside {
                (left, bottom - KEYS, head.room.min(480.0))
            } else {
                (
                    inset,
                    bottom + if phone { 16.0 } else { 20.0 },
                    cx.width - 2.0 * inset,
                )
            };
            ui.row(Node::row().w_px(room).h_px(KEYS).at(left, foot), |ui| {
                let mut paper = None;
                let keys = ui.view_of("artist-keys", &crate::motion::always(), |ui| {
                    keys(ui, cx, room, intent);
                    if phone {
                        let mask = ui.view_of("keys-paper", &0, |ui| {
                            ui.node(
                                "paper",
                                Node::stack().w(Size::Grow).h(Size::Grow).look(PAPER_FILL),
                            );
                        });
                        ui.set_node_layout(
                            &mask,
                            &Node::stack()
                                .w_px(room + 2.0)
                                .h_px(KEYS + 2.0)
                                .at(-1.0, -1.0),
                        );
                        ui.set_view(&mask, &pxui::ViewTransform::DEFAULT.opacity(0.0));
                        paper = Some(mask.box_key);
                    }
                });
                let part = paper.map_or(Follower::Note(1), Follower::ArtistKeys);
                cx.state.library_tow.follow(cx.state.route, part, &keys);
            });
            let foot = foot + KEYS;
            if cx.device() {
                ui.row(Node::row().h_px(32.0).at(inset, foot + 12.0), |ui| {
                    device_chip(ui, intent)
                });
            }
        });
    });
}

fn sections(ui: &mut Ui, cx: &Cx<'_>, head: &Head, offset: f32, intent: &mut Option<Intent>) {
    let state = &cx.state.artist;
    let count = cx.page.sections.len().min(MAX_SECTIONS);
    let phone = cx.form.phone;
    let strip = count > 2;
    let mut places = [Place::default(); MAX_SECTIONS];
    let mut top = head.height + if strip && phone { STRIP } else { 0.0 };
    let mut piece = if phone { 1 + usize::from(strip) } else { 0 };
    for (index, slot) in places[..count].iter_mut().enumerate() {
        *slot = place(ui, cx, index, strip);
        slot.top = top;
        slot.piece = piece;
        top += slot.height;
        let section = &cx.page.sections[index];
        piece +=
            1 + if section.plates {
                slot.shown
            } else if section.part == Part::WorksWith {
                1
            } else {
                section.lines.len()
            } + usize::from(slot.shown < section.items.len());
    }
    let total = top + if phone { 24.0 } else { 40.0 };
    let places = &places[..count];
    // the first section in view; its last "Show all" alone does not count
    let line = offset + STRIP + 1.0;
    let seen = places
        .iter()
        .position(|place| place.top + place.height > line + 60.0)
        .unwrap_or(count.saturating_sub(1));
    // a tab stays the current one where its section is too short to reach the top
    let current = match state.held.get() {
        Some((index, at)) if index < count && (at - offset).abs() < 1.0 => index,
        _ => {
            state.held.set(None);
            seen
        }
    };
    let on = strip && (phone || head.height <= line);
    let entry = crate::motion::Page::new(ui, cx.state.entry_revision).from(cx.state.entry_side);
    let mut jump = None;
    ui.stack(Node::stack().w(Size::Grow).h(Size::Grow), |ui| {
        let scroller = ui.node(
            "artist-scroll",
            Node::column()
                .w(Size::Grow)
                .h(Size::Grow)
                .flags(Flags::SCROLL | Flags::CLIP)
                .role(Role::ScrollArea),
        );
        state.scroller.set(scroller.box_key);
        ui.within(&scroller, &mut |ui| {
            header(ui, cx, head, intent);
            if strip && phone {
                ui.column(
                    Node::column()
                        .w(Size::Grow)
                        .h_px(STRIP)
                        .flags(Flags::STICKY),
                    |ui| {
                        let tabs_view = ui.view_of("moving-tabs", &crate::motion::always(), |ui| {
                            ui.column(
                                Node::column()
                                    .w(Size::Grow)
                                    .h_px(STRIP)
                                    .flags(Flags::BLOCKING)
                                    .look(PAPER_FILL),
                                |ui| tabs(ui, cx, current, &mut jump),
                            );
                        });
                        cx.state.library_tow.follow(
                            cx.state.route,
                            Follower::ArtistBody(1),
                            &tabs_view,
                        );
                    },
                );
            }
            for (index, place) in places.iter().enumerate() {
                let section = &cx.page.sections[index];
                let passed = place.top + if cx.form.fold { place.head } else { 0.0 } <= line;
                let named = on && !phone && index == current && passed;
                ui.column(Node::column().w(Size::Grow).h_px(place.height), |ui| {
                    let key = (cx.revision(), index, named, place.height.to_bits());
                    let view = ui.view_of(Key::Id(section.part as i64), &key, |ui| {
                        body(ui, cx, (index, section), place, (strip, named), intent)
                    });
                    if !cx.state.library_tow.arriving(cx.state.route)
                        && !cx.state.restoring_library_page()
                    {
                        entry.row(ui, &view, index);
                    }
                });
            }
            if count == 0 {
                nothing(ui, cx, intent);
            }
            spacer(ui, "foot", if phone { 24.0 } else { 40.0 });
        });
        cx.state.page_scroll.mount(ui, scroller);
        if on && !phone {
            ui.column(
                Node::column()
                    .w(Size::Grow)
                    .h_px(STRIP)
                    .at(0.0, 0.0)
                    .flags(Flags::BLOCKING)
                    .look(PAPER_FILL),
                |ui| tabs(ui, cx, current, &mut jump),
            );
        }
        if let Some(to) = jump {
            let most = (total - ui.rect(&scroller).h).max(0.0);
            let to = match to {
                Some(index) => {
                    let place = &places[index];
                    let head = if cx.form.fold { place.head } else { 0.0 };
                    let to = (place.top + head - STRIP).clamp(0.0, most);
                    state.held.set(Some((index, to)));
                    to
                }
                None => 0.0,
            };
            ui.set_scroll_offset(&scroller, to);
            ui.request_frame();
        }
    });
}

/// The strip of sections; "jump" is the section a press asked for, or the top of the page.
fn tabs(ui: &mut Ui, cx: &Cx<'_>, current: usize, jump: &mut Option<Option<usize>>) {
    let Form { phone, fold, .. } = cx.form;
    let sections = &cx.page.sections[..cx.page.sections.len().min(MAX_SECTIONS)];
    let words: [Text; MAX_SECTIONS] = std::array::from_fn(|index| {
        sections
            .get(index)
            .map_or(Text::new(), |section| cx.heading(section, true))
    });
    let style = if phone { TEXT_15 } else { TEXT_14 };
    let up = if fold { 0.0 } else { INSET + MARGIN + GAP };
    // what stands before the tab in use once it has scrolled there
    let pad = if phone { 16.0 } else { INSET };
    let before = if fold { pad } else { 0.0 };
    let room = cx.width - up;
    let mut spans = [(0.0f32, 0.0f32); MAX_SECTIONS];
    let mut end = before;
    for (index, _) in sections.iter().enumerate() {
        let width = ui.text_service().width(words[index].as_str(), style, None);
        spans[index] = (end, end + width.unwrap_or(0.0).ceil());
        end = spans[index].1 + 20.0;
    }
    let spans = &spans[..sections.len()];
    let total = end - 20.0 + pad;
    let strip = ui.row(Node::row().w(Size::Grow).h_px(STRIP), |ui| {
        if up > 0.0 {
            let title = name(cx.catalog, cx.artist);
            let key = pxui::Button::DEFAULT
                .variant(variant::ROW)
                .size(Size::Px(up), Size::Px(STRIP))
                .align(Justify::Start)
                .pad(Edges::ZERO.l(INSET).r(GAP))
                .label(TEXT_14.weight(500).color(INK).grow());
            if ui.button("to-top", title, &key).clicked {
                *jump = Some(None);
            }
        }
        let strip = ui.node(
            "strip",
            Node::row()
                .w_px(room)
                .h_px(STRIP)
                .flags(Flags::SCROLL_X | Flags::CLIP)
                .padding(Edges::ZERO.l(before).r(pad)),
        );
        ui.within(&strip, &mut |ui| {
            let items: [pxui::Segment; MAX_SECTIONS] =
                std::array::from_fn(|index| pxui::Segment::new(words[index].as_str()));
            let style = pxui::Tabs::DEFAULT.name("Sections").variant(if phone {
                variant::MODE
            } else {
                variant::STRIP
            });
            let picked = ui.tabs("sections", &items[..sections.len()], Some(current), &style);
            if picked.response.clicked && picked.chosen.is_some() {
                *jump = Some(picked.chosen);
            }
        });
        let most = (total - room).max(0.0);
        if ui.state(&strip, -1) != current as i64 {
            ui.set_state(&strip, current as i64);
            ui.set_scroll_offset_x(&strip, (spans[current].0 - pad).clamp(0.0, most));
        }
        let x = ui.scroll_x(&strip).settled;
        let more = x < most - 4.0;
        let edge = x + room - if more { STRIP } else { 0.0 };
        // a name that does not fit whole waits behind the edge
        let cut = spans.iter().position(|span| more && span.1 > edge);
        let left = spans.iter().find(|span| span.0 < x - 4.0 && span.1 > x);
        let (left, right) = (
            left.map_or(0.0, |span| span.1 - x),
            cut.map_or(room, |index| (spans[index].0 - x).clamp(0.0, room)),
        );
        ui.canvas_over(&strip, move |paint, rect| {
            let paper = Fill::new(Rgba::token(PAPER));
            if left > 0.0 {
                paint.fill(Rect::new(rect.x, rect.y, left, rect.h), paper);
            }
            if right < rect.w {
                paint.fill(
                    Rect::new(rect.x + right, rect.y, rect.w - right, rect.h),
                    paper,
                );
            }
        });
        if let Some(cut) = cut {
            let mut clicked = false;
            let place = Node::row()
                .w_px(STRIP)
                .h_px(STRIP)
                .at(cx.width - STRIP, 0.0);
            ui.row(place.look(PAPER_FILL), |ui| {
                let key = row::CELL
                    .size(Size::Px(STRIP), Size::Px(STRIP))
                    .name("More sections");
                let next = ui.button_content("next", &key, |_, _| {});
                ui.canvas_over(&next.handle, |paint, rect| {
                    paint.fill(
                        Rect::new(rect.x, rect.y, 1.0, rect.h),
                        Fill::new(Rgba::token(LINE)),
                    );
                    let icon = Rect::new(rect.x + 13.5, rect.y + 13.5, 18.0, 18.0);
                    crate::icons::chevron(paint, icon, Rgba::token(SECONDARY));
                });
                clicked = next.clicked;
            });
            if clicked {
                ui.set_scroll_offset_x(&strip, (spans[cut].0 - pad).clamp(0.0, most));
                ui.request_frame();
            }
        }
    });
    ui.canvas_over(&strip, |paint, rect| {
        let ink = Fill::new(Rgba::token(LINE)).fractional();
        paint.fill(Rect::new(rect.x, rect.y, rect.w, 1.0), ink);
        paint.fill(Rect::new(rect.x, rect.y + rect.h - 1.0, rect.w, 1.0), ink);
    });
}

fn section_piece(
    ui: &mut Ui,
    cx: &Cx<'_>,
    index: usize,
    layout: Option<&Node>,
    mut build: impl FnMut(&mut Ui),
) {
    if index >= 32 {
        build(ui);
        return;
    }
    let view = ui.view_of(Key::Id(index as i64), &crate::motion::always(), build);
    let snug = Node::column().w(Size::Grow).h(Size::Fit);
    ui.set_node_layout(&view, layout.unwrap_or(&snug));
    cx.state
        .library_tow
        .follow(cx.state.route, Follower::ArtistBody(index), &view);
}

/// One section: its name, its first rows and the way to the rest.
fn body(
    ui: &mut Ui,
    cx: &Cx<'_>,
    (index, section): (usize, &Section),
    place: &Place,
    (strip, named): (bool, bool),
    intent: &mut Option<Intent>,
) {
    let Form {
        phone, fold, two, ..
    } = cx.form;
    let plain = Node::column().w(Size::Grow).h(Size::Grow);
    let root = ui.node("section", plain.role(Role::Group));
    let heading = cx.heading(section, false);
    ui.a11y_name(&root, heading.as_str());
    let mut number = Text::new();
    if place.shown < section.items.len() {
        let _ = write!(number, "{} of {}", place.shown, section.items.len());
    } else if section.items.len() > 1 {
        let _ = write!(number, "{}", section.items.len());
    }
    let why = cx.why(section);
    ui.within(&root, &mut |ui| {
        let (left, top) = if fold {
            (0.0, place.head)
        } else {
            (INSET + MARGIN + GAP, 19.0)
        };
        let silent = phone && strip && index == 0;
        // The prototype's screen-reader heading takes a beat, even when the tabs name the section.
        let first = place.piece + 1;
        if !named && !silent {
            if fold {
                let (inset, y, line) = if phone {
                    (16.0, place.head - 29.0, 21.0)
                } else {
                    (INSET, 13.0, 19.6)
                };
                let node = Node::row()
                    .h_px(line)
                    .gap(8.0)
                    .align(Align::Center)
                    .w_px(cx.width - 2.0 * inset);
                let layout = Node::column()
                    .w_px(cx.width - 2.0 * inset)
                    .h_px(line)
                    .at(inset, y);
                section_piece(ui, cx, place.piece, Some(&layout), |ui| {
                    if !phone || index > 0 {
                        ui.node(
                            "section-rule",
                            Node::stack()
                                .w_px(cx.width)
                                .h_px(1.0)
                                .at(-inset, -y)
                                .look(LINE_FILL),
                        );
                    }
                    ui.row(node, |ui| {
                        let style = if phone { TEXT_15 } else { TEXT_14 };
                        let style = style.weight(500).color(INK).role(Role::Heading);
                        ui.label(heading.as_str(), style);
                        put_numbers(ui, number.as_str());
                        if why.len > 0 {
                            ui.label(why.as_str(), CAPTION);
                        }
                    });
                });
            } else {
                let y = top + 9.0;
                let margin = Node::column().w_px(MARGIN).h(Size::Fit).at(INSET, y);
                section_piece(ui, cx, place.piece, Some(&margin), |ui| {
                    ui.node(
                        "section-rule",
                        Node::stack()
                            .w_px(cx.width)
                            .h_px(1.0)
                            .at(-INSET, -y)
                            .look(LINE_FILL),
                    );
                    ui.label(heading.as_str(), HEADING.w_px(MARGIN).role(Role::Heading));
                    if number.len > 0 {
                        ui.column(Node::column().h_px(19.6).justify(Justify::Center), |ui| {
                            put_numbers(ui, number.as_str())
                        });
                    }
                    if why.len > 0 {
                        ui.label(why.as_str(), CAPTION);
                    }
                });
            }
        }
        // rows reach 8 points into the margin, so their contents start where covers do
        let bleed = if fold { 0.0 } else { 8.0 };
        let people = section.part == Part::WorksWith;
        let start = if section.plates || people {
            left
        } else {
            left - bleed
        };
        let inset = match (section.plates || people, phone, fold) {
            (false, true, _) => 16.0,
            (false, _, true) => INSET,
            (false, ..) => bleed,
            (true, true, _) => 16.0,
            (true, _, true) => INSET,
            (true, ..) => 0.0,
        };
        let width = cx.width - start;
        ui.column(
            Node::column()
                .w_px(width)
                .h_px(place.height - top)
                .at(start, top),
            |ui| {
                let next = if section.plates {
                    plates(
                        ui,
                        cx,
                        section,
                        (first, place.shown),
                        (inset, width),
                        intent,
                    );
                    first + place.shown
                } else if people {
                    section_piece(ui, cx, first, None, |ui| {
                        row::people(ui, cx, section, place.shown, (inset, width), intent);
                    });
                    first + 1
                } else {
                    for line in 0..section.lines.len() {
                        section_piece(ui, cx, first + line, None, |ui| {
                            row::line(ui, cx, section, line, (inset, width), intent);
                        });
                    }
                    first + section.lines.len()
                };
                if place.shown < section.items.len() {
                    section_piece(ui, cx, next, None, |ui| {
                        let all = Text::of(format_args!("Show all {}", section.items.len()));
                        let covers = section.plates || people;
                        let left = match (covers, phone, two) {
                            (true, ..) => inset,
                            (_, true, _) => 68.0,
                            (_, _, true) if fold => 124.0,
                            (_, _, true) => inset + 96.0,
                            _ => inset + 92.0,
                        };
                        let key = pxui::Button::DEFAULT
                            .variant(variant::ROW)
                            .size(Size::Grow, Size::Px(if phone { 48.0 } else { 38.0 }))
                            .align(Justify::Start)
                            .pad(Edges::ZERO.l(left))
                            .label(if phone { BODY_DIM } else { CAPTION })
                            .look(&SONG_ROW_LOOKS);
                        let key = ui.button("show-all", all.as_str(), &key);
                        if !covers {
                            ui.canvas_over(&key.handle, move |paint, rect| {
                                let ink = Fill::new(Rgba::token(LINE)).fractional();
                                paint.fill(
                                    Rect::new(rect.x + inset, rect.y, rect.w - inset, 1.0),
                                    ink,
                                );
                            });
                        }
                        if key.clicked {
                            *intent = Some(Intent::Artist(ArtistAction::Show(section.part)));
                        }
                    });
                }
            },
        );
    });
}

/// One row of covers; the phone's scrolls sideways.
fn plates(
    ui: &mut Ui,
    cx: &Cx<'_>,
    section: &Section,
    (first, shown): (usize, usize),
    (inset, width): (f32, f32),
    intent: &mut Option<Intent>,
) {
    let phone = cx.form.phone;
    let cell = cx.plates().1;
    let height = cell + CARD_TEXT + if phone { 8.0 } else { 14.0 };
    let node = Node::row()
        .w_px(width)
        .h_px(height)
        .gap(if phone { 12.0 } else { 16.0 })
        .padding(
            Edges::ZERO
                .l(inset)
                .r(inset)
                .t(if phone { 0.0 } else { 8.0 }),
        );
    let row = ui.node(
        "plates",
        if phone {
            node.flags(Flags::SCROLL_X | Flags::CLIP)
        } else {
            node
        },
    );
    ui.within(&row, &mut |ui| {
        for (index, &album) in section.items.iter().take(shown).enumerate() {
            let group = &cx.catalog.albums[album];
            let height = cell + CARD_TEXT;
            let place = Node::stack().w_px(cell).h_px(height).shrink(0.0);
            let key = row::CELL
                .size(Size::Px(cell), Size::Px(height))
                .name(&group.title);
            let mut marks = None;
            let mut card = None;
            ui.id(Key::Id(album as i64), |ui| {
                section_piece(ui, cx, first + index, Some(&place), |ui| {
                    ui.stack(place, |ui| {
                        card = Some(ui.button_content("release", &key, |ui, press| {
                            ui.stack(Node::stack().w_px(cell).h_px(height), |ui| {
                                ui.press_scale(press.pressed, PRESSED, |ui| {
                                    ui.column(Node::column().w_px(cell).h_px(height), |ui| {
                                        let art = row::album_cover(ui, cx, album, cell);
                                        spacer(ui, "art-gap", 8.0);
                                        let title = CARD_TITLE.role(Role::Unknown);
                                        marks = Some((art, ui.label(&group.title, title)));
                                        ui.row(Node::row().w_px(cell).h_px(18.2), |ui| {
                                            let mut words =
                                                Words::new(ui, CAPTION, cell, !phone, intent);
                                            words.release_card(cx, album);
                                        });
                                    });
                                });
                            });
                        }));
                    });
                });
            });
            if let Some((art, title)) = marks {
                cx.state
                    .library_tow
                    .source(Route::Album(album), &art, &title);
            }
            let Some(card) = card else { continue };
            if intent.is_none() {
                if card.clicked {
                    let route = Route::Album(album);
                    if let Some((art, title)) = marks {
                        cx.state.library_tow.capture(ui, route, &art, &title, 14.0);
                    }
                    *intent = Some(Intent::Navigate(route));
                } else {
                    row::menu_at(ui, &card, Target::Album(album), intent);
                }
            }
        }
    });
}

fn nothing(ui: &mut Ui, cx: &Cx<'_>, intent: &mut Option<Intent>) {
    let view = &cx.state.artist.view;
    let query = view.query.as_str().trim();
    let said = if !query.is_empty() {
        Text::of(format_args!("Nothing here matches “{query}”."))
    } else if view.device {
        Text::of(format_args!("Nothing here is on this device."))
    } else {
        Text::of(format_args!("Nothing here yet."))
    };
    ui.id("nothing", |ui| {
        ui.column(
            Node::column()
                .w(Size::Grow)
                .h(Size::Fit)
                .padding(if cx.form.phone {
                    Edges::new(16.0, 24.0, 16.0, 24.0)
                } else {
                    Edges::all(INSET)
                }),
            |ui| {
                ui.label(said.as_str(), PARAGRAPH_14.color(SECONDARY));
                if !query.is_empty() && ui.button("clear", "Clear filter", &LINK).clicked {
                    *intent = Some(Intent::Artist(ArtistAction::Filter(Query::default())));
                }
            },
        );
    });
}

/// "Show all": one section, whole, with its own order and filter.
fn all(ui: &mut Ui, cx: &Cx<'_>, intent: &mut Option<Intent>) {
    let section = cx.page.sections.first();
    let lines = section.map_or(&[][..], |section| &section.lines);
    let phone = cx.form.phone;
    let lead = if phone {
        33.6 + 18.2 + 16.0 + KEYS + 16.0 + 52.0
    } else {
        BACK + 28.0 + 34.0 + 6.0 + 19.6 + 18.0 + 44.0
    };
    let entry = crate::motion::Page::new(ui, cx.state.entry_revision).from(cx.state.entry_side);
    let list = ui.section_list(
        "artist-all",
        &SectionList::new(lines.len())
            .row_h(cx.form.row())
            .measured()
            .lead(lead)
            .trail(if lines.is_empty() {
                140.0
            } else if phone {
                24.0
            } else {
                40.0
            })
            .overlay_scrollbar(),
        &|line| match lines[line] {
            model::Line::Item(place) => section.map_or(0, |section| section.items[place]) as i64,
            model::Line::Under { place, row } => (place as i64 + 1) << 32 | row as i64,
        },
        &mut |ui, part, _| match part {
            SectionPart::Leading => lead_in(ui, cx, intent),
            SectionPart::Trailing if lines.is_empty() => nothing(ui, cx, intent),
            SectionPart::Header | SectionPart::Trailing => {}
            SectionPart::Row(index) => {
                let Some(section) = section else { return };
                let last = matches!(lines.get(index + 1), Some(model::Line::Under { .. }));
                let key = (cx.revision(), index, last);
                let view = ui.view_of("row", &key, |ui| {
                    let inset = if phone { 16.0 } else { INSET };
                    row::line(ui, cx, section, index, (inset, cx.width), intent);
                });
                entry.row(ui, &view, index);
            }
        },
    );
    cx.state.artist.scroller.set(list.handle.box_key);
    cx.state.page_scroll.mount(ui, list.handle);
}

fn lead_in(ui: &mut Ui, cx: &Cx<'_>, intent: &mut Option<Intent>) {
    let state = &cx.state.artist;
    let Some(part) = state.view.part else { return };
    let phone = cx.form.phone;
    let artist = name(cx.catalog, cx.artist);
    let section = cx.page.sections.first();
    let (shown, total) = section.map_or((0, 0), |section| (section.items.len(), section.total));
    let heading = match (part, section) {
        (Part::Songs, _) | (_, None) => Text::of(format_args!("Songs")),
        (_, Some(section)) => cx.heading(section, false),
    };
    let mut number = Text::new();
    if state.view.query.as_str().trim().is_empty() {
        let (one, many) = match part {
            Part::WorksWith => ("artist", "artists"),
            part if part.songs() => ("song", "songs"),
            _ => ("release", "releases"),
        };
        count(&mut number, total, one, many);
    } else {
        let _ = write!(number, "{shown} of {total}");
    }
    // the heading of remixes says the name already
    let named = !matches!(part, Part::RemixesBy | Part::RemixesOf);
    let subtitle = |ui: &mut Ui, style: Label, intent: &mut Option<Intent>| {
        let height = style.fields().line_height.unwrap_or(19.6);
        let width = cx.width - if phone { 32.0 } else { 2.0 * INSET };
        ui.row(Node::row().w_px(width).h_px(height), |ui| {
            let mut words = Words::new(ui, style, width, !phone, intent);
            if named {
                words.put(artist, Some(Route::Artist(cx.artist)), true);
                words.dot();
            }
            words.put(number.as_str(), None, false);
            if cx.device() {
                words.dot();
                words.put("on this device", None, false);
            }
        });
    };
    let sorts = if total > 1 { part.sorts() } else { &[] };
    let field = |ui: &mut Ui, intent: &mut Option<Intent>| {
        let field = ui.search_field("filter", state.view.query.as_str(), &FIELD);
        let editor = field.response.handle;
        if let Some(query) = field.changed.and_then(Query::new) {
            *intent = Some(Intent::Artist(ArtistAction::Filter(query)));
        }
        if phone && cx.state.artist_filter_focus.replace(false) {
            ui.focus_box(&editor);
        }
    };
    let filters = total > 12;
    if phone {
        ui.column(Node::column().w(Size::Grow).pad_x(16.0), |ui| {
            ui.label(heading.as_str(), PAGE_TITLE.role(Role::Heading));
            subtitle(ui, CAPTION, intent);
            spacer(ui, "keys-gap", 16.0);
            keys(ui, cx, cx.width - 32.0, intent);
            spacer(ui, "bar-gap", 16.0);
            ui.row(
                Node::row()
                    .w(Size::Grow)
                    .h_px(52.0)
                    .gap(8.0)
                    .align(Align::Center),
                |ui| {
                    if state.filtering {
                        ui.column(Node::column().w(Size::Grow), |ui| field(ui, intent));
                    } else {
                        for (index, label) in sorts.iter().enumerate() {
                            let chosen = index == state.view.sort;
                            if ui
                                .checkbox(Key::Id(index as i64), label, chosen, &CHIP)
                                .clicked
                            {
                                *intent = Some(Intent::Artist(ArtistAction::Sort(index)));
                            }
                        }
                        ui.node("space", Node::DEFAULT.w(Size::Grow));
                    }
                    let word = if state.filtering { "Done" } else { "Filter" };
                    let style = WORD.label(BODY_DIM);
                    if filters && ui.button("filter-toggle", word, &style).clicked {
                        let filtering = ArtistAction::Filtering(!state.filtering);
                        *intent = Some(Intent::Artist(filtering));
                    }
                },
            );
        });
        return;
    }
    desktop_back(ui, cx, intent);
    let lead = ui.column(Node::column().w(Size::Grow).pad_x(INSET), |ui| {
        spacer(ui, "title-gap", 28.0);
        ui.label(heading.as_str(), DESKTOP_TITLE.role(Role::Heading));
        spacer(ui, "subtitle-gap", 6.0);
        subtitle(ui, BODY_DIM, intent);
        spacer(ui, "tools-gap", 18.0);
        ui.row(Node::row().w(Size::Grow).h_px(30.0).gap(8.0), |ui| {
            let enabled = !cx.page.rows.is_empty();
            for (key, label, icon, what) in [
                ("play", "Play", Icon::Play, Act::Play),
                ("shuffle", "Shuffle", Icon::Shuffle, Act::Shuffle),
            ] {
                let style = TOOL
                    .icon(icon_drawing(icon))
                    .icon_size(16.0)
                    .disabled(!enabled);
                if ui.button(key, label, &style).clicked {
                    *intent = act(Target::Page, what);
                }
            }
            ui.node("space", Node::DEFAULT.w(Size::Grow));
            if cx.device() {
                device_chip(ui, intent);
            }
            for (index, label) in sorts.iter().enumerate() {
                let style = SORT_KEY.selected(index == state.view.sort);
                if ui.button(Key::Id(index as i64), label, &style).clicked {
                    *intent = Some(Intent::Artist(ArtistAction::Sort(index)));
                }
            }
            if filters {
                let width = if cx.form.fold { 140.0 } else { 200.0 };
                ui.column(
                    Node::column()
                        .w_px(width)
                        .h_px(30.0)
                        .justify(Justify::Center),
                    |ui| field(ui, intent),
                );
            }
        });
        spacer(ui, "tools-foot", 14.0);
    });
    ui.canvas_over(&lead, |paint, rect| {
        paint.fill(
            Rect::new(rect.x, rect.y + rect.h - 1.0, rect.w, 1.0),
            Fill::new(Rgba::token(LINE)).fractional(),
        )
    });
}

mod menu;
pub(super) use menu::view as menu;
pub(super) use row::menu_at as context_menu;

#[cfg(test)]
mod tests;
