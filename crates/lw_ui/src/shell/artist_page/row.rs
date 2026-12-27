//! The rows of an artist's page: songs, releases and people. A row is built in its section's
//! kept view, so it may measure its words; every cell has its own place in the row and gives way inside it.
use super::*;
use crate::shell::compact::list::{MORE, phone_availability};

/// A row, card or word that is a button around its own contents.
pub(super) const CELL: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::ROW)
    .pad(Edges::ZERO)
    .look(&BARE);
const HOLD: GestureOpts = GestureOpts::DEFAULT.long_press();
/// A rule under a name that leads somewhere, at rest.
const QUIET: Rgba = Rgba::token(SECONDARY).alpha(97);

/// Runs of words on one line, some of them links; the line ends where its room does.
pub(super) struct Words<'a> {
    ui: &'a mut Ui,
    intent: &'a mut Option<Intent>,
    style: Label,
    room: f32,
    links: bool,
    runs: i64,
    dot: bool,
}
impl<'a> Words<'a> {
    pub(super) fn new(
        ui: &'a mut Ui,
        style: Label,
        room: f32,
        links: bool,
        intent: &'a mut Option<Intent>,
    ) -> Self {
        Self {
            ui,
            intent,
            style,
            room,
            links,
            runs: 0,
            dot: false,
        }
    }
    /// A dot before the next run, if one comes and something stands before it.
    pub(super) fn dot(&mut self) {
        self.dot = self.runs > 0;
    }
    pub(super) fn put(&mut self, text: &str, route: Option<Route>, ruled: bool) {
        if text.is_empty() {
            return;
        }
        if std::mem::take(&mut self.dot) {
            self.put(" · ", None, false);
        }
        if self.room < 4.0 {
            return;
        }
        let (style, room) = (self.style, self.room);
        let size = self.ui.text_service().measure(text, style, None);
        let size = size.unwrap_or_default();
        let width = size.width.ceil().min(room);
        let key = Key::Id(self.runs);
        (self.runs, self.room) = (self.runs + 1, room - width);
        let Some(route) = route.filter(|_| self.links) else {
            self.ui.id(key, |ui| {
                ui.label(text, style.w_px(width));
            });
            return;
        };
        let height = self.ui.resolve(&style).line_height();
        let link = CELL.size(Size::Px(width), Size::Px(height)).name(text);
        let link = self.ui.button_content(key, &link, |ui, state| {
            let label = style.w_px(width).role(Role::Unknown);
            ui.label(
                text,
                if state.hovered {
                    label.color(INK)
                } else {
                    label
                },
            );
        });
        self.ui
            .set_role(&link.handle, Role::Link, pxui::A11yStates::ENABLED);
        let below = (size.baseline + 3.0).floor();
        if ruled || link.hovered {
            let color = if link.hovered {
                Rgba::token(INK)
            } else {
                QUIET
            };
            self.ui.canvas_over(&link.handle, move |paint, rect| {
                paint.fill(
                    Rect::new(rect.x, rect.y + below, rect.w, 1.0),
                    Fill::new(color),
                )
            });
        }
        if link.clicked {
            *self.intent = Some(Intent::Navigate(route));
        }
    }
    fn names(&mut self, cx: &Cx<'_>, artists: impl Iterator<Item = usize>, ruled: bool) {
        for (index, artist) in artists.enumerate() {
            self.put(if index > 0 { ", " } else { "" }, None, false);
            self.put(name(cx.catalog, artist), Some(Route::Artist(artist)), ruled);
        }
    }
    /// Who else is on a song: "with X" where it is the page's artist's, "by X with Y" where the artist is the guest.
    fn company(&mut self, cx: &Cx<'_>, row: usize) {
        let Some(credits) = cx.catalog.discovery.credits.get(row) else {
            return;
        };
        let me = cx.artist;
        let rest = || others(cx, &credits.artists);
        let lead = rest()
            .next()
            .filter(|_| credits.artists.first() != Some(&me));
        if let Some(lead) = lead {
            self.put("by ", None, false);
            self.put(name(cx.catalog, lead), Some(Route::Artist(lead)), false);
        }
        let space = if lead.is_some() { " " } else { "" };
        if rest().any(|artist| Some(artist) != lead) {
            self.put(space, None, false);
            self.put("with ", None, false);
            self.names(cx, rest().filter(|&artist| Some(artist) != lead), true);
        } else {
            // a guest the credits do not know as an artist
            let guests = title::split(cx.catalog.row(row).title).guests;
            let known = |&artist: &usize| title::has(guests, name(cx.catalog, artist));
            if !guests.is_empty() && !credits.artists.iter().any(|artist| known(artist)) {
                self.put(space, None, false);
                self.put("with ", None, false);
                self.put(guests, None, false);
            }
        }
        // on the phone the title and the song's menu name the remixer
        if self.links && !credits.remixers.is_empty() && !credits.remixers.contains(&me) {
            self.put(if self.runs > 0 { " " } else { "" }, None, false);
            self.put("remix by ", None, false);
            self.names(cx, credits.remixers.iter().copied(), true);
        }
    }
    /// The artists a release shares with this one; false when there are none.
    fn with(&mut self, cx: &Cx<'_>, album: usize) -> bool {
        let Some(release) = cx.catalog.discovery.releases.get(album) else {
            return false;
        };
        let me = name(cx.catalog, cx.artist);
        // some tags name the pair as one more artist, "A & B": it is left out when B is there
        let solo = |artist: &usize| !title::has(name(cx.catalog, *artist), me);
        let rest = || others(cx, &release.artists);
        if rest().next().is_none() {
            return false;
        }
        let any = rest().any(|artist| solo(&artist));
        self.put("with ", None, false);
        self.names(cx, rest().filter(|artist| !any || solo(artist)), true);
        true
    }
    /// What the page does not say yet about a release's cover: its year, then who it is with, how long or what kind it is.
    pub(super) fn release_card(&mut self, cx: &Cx<'_>, album: usize) {
        let year = year(cx.catalog, album);
        if year > 0 {
            self.put(Text::of(format_args!("{year}")).as_str(), None, false);
        }
        self.dot();
        if cx.device()
            && let Some(release) = cx.catalog.discovery.releases.get(album)
            && !release.on_device_label.is_empty()
        {
            self.put(&release.on_device_label, None, false);
            self.dot();
        }
        if self.with(cx, album) {
            return;
        }
        match model::kind(cx.catalog, album) {
            lw_core::discovery::ReleaseKind::Album => self.songs(cx, Part::Albums, album),
            kind => self.put(kind.label(), None, false),
        }
    }
    fn songs(&mut self, cx: &Cx<'_>, part: Part, album: usize) {
        let mut text = Text::new();
        let rows = model::release_rows(cx.catalog, (cx.artist, part, cx.device()), album);
        count(&mut text, rows.count(), "song", "songs");
        self.put(text.as_str(), None, false);
    }
}
use model::{on_device, plays, release_rows, versions, year};

/// The artists of a credit besides the page's own.
fn others<'a>(cx: &Cx<'a>, artists: &'a [usize]) -> impl Iterator<Item = usize> + 'a {
    let Cx {
        catalog, artist, ..
    } = *cx;
    artists.iter().copied().filter(move |&other| {
        other != artist && !name(catalog, other).eq_ignore_ascii_case("Various Artists")
    })
}

/// Numbers in Geist Mono, the words between them in the text face.
pub(super) fn put_numbers(ui: &mut Ui, text: &str) {
    ui.row(
        Node::row()
            .w(Size::Fit)
            .h(Size::Fit)
            .gap(4.0)
            .align(Align::Center),
        |ui| {
            for word in text.split(' ') {
                let digits = word.starts_with(|c: char| c.is_ascii_digit());
                ui.label(word, if digits { MONO_DIM } else { CAPTION });
            }
        },
    );
}

pub(super) fn album_cover(ui: &mut Ui, cx: &Cx<'_>, album: usize, size: f32) -> Handle {
    let art = ui.node(
        "artwork",
        Node::stack().w_px(size).h_px(size).look(PANEL_FILL),
    );
    let group = &cx.catalog.albums[album];
    albums::cover(ui, &art, cx.catalog, group, size, cx.player.artwork);
    art
}
pub(super) fn artist_cover(ui: &mut Ui, cx: &Cx<'_>, artist: usize, size: f32) {
    let table = cx.catalog.artist_table.as_ref();
    match table.and_then(|table| table.rows.get(artist)) {
        Some(row) => {
            artists::cover(ui, row, cx.catalog, cx.player, size);
        }
        None => {
            ui.node(
                "artwork",
                Node::stack().w_px(size).h_px(size).look(PANEL_FILL),
            );
        }
    }
}

/// Where a menu of a row opens: at the press, or for a finger under the row's middle.
fn menu_point(ui: &mut Ui, row: &pxui::Response, phone: bool) -> Option<(f32, f32)> {
    if row.secondary {
        return Some(ui.signal(&row.handle).press_point);
    }
    if phone && ui.gesture(&row.handle, &HOLD).long_pressed {
        let at = ui.rect(&row.handle);
        return Some((at.x + at.w * 0.5 + 100.0, at.y + at.h));
    }
    None
}
/// A secondary press or a held finger opens the menu of a release or an artist.
pub(in crate::shell) fn menu_at(
    ui: &mut Ui,
    row: &pxui::Response,
    target: Target,
    intent: &mut Option<Intent>,
) {
    let phone = compact(ui);
    if let Some(at) = menu_point(ui, row, phone)
        && intent.is_none()
    {
        // the menu's right edge stands at its anchor
        let at = (at.0 + if phone { 0.0 } else { 200.0 }, at.1);
        *intent = Some(Intent::Artist(ArtistAction::Menu(target, at)));
    }
}

pub(super) const EXTRA_LINE: f32 = 18.0;

/// The places of a row's cells.
#[derive(Clone, Copy)]
struct Places {
    form: Form,
    extra: usize,
    release_wraps: bool,
    width: f32,
    /// The number's column.
    left: f32,
    cover: (f32, f32),
    text: f32,
    /// Where the title may go to.
    end: f32,
    /// The second column of a one-line row.
    second: (f32, f32),
    /// The right edge of the time.
    time: f32,
    more: f32,
}
impl Places {
    fn of(form: Form, (inset, width): (f32, f32), numbered: bool, sub: bool) -> Self {
        let shift = |by: f32| if sub { by } else { 0.0 };
        if form.phone {
            let end = width - 50.0 - 8.0;
            return Self {
                form,
                extra: 0,
                release_wraps: false,
                width,
                left: inset,
                cover: if sub { (68.0, 28.0) } else { (inset, 40.0) },
                text: if sub { 108.0 } else { 68.0 },
                end,
                second: (0.0, 0.0),
                time: end,
                more: width - 50.0,
            };
        }
        let more = if form.fold { 44.0 } else { 48.0 };
        let time = width - more - 8.0;
        let number = match (numbered, form.two, form.fold) {
            (false, ..) => 0.0,
            (_, true, true) => 36.0,
            (_, true, false) => 40.0,
            _ => 44.0,
        };
        let at = inset + number;
        if form.two {
            return Self {
                form,
                extra: 0,
                release_wraps: false,
                width,
                left: inset,
                cover: (at + shift(56.0), if sub { 28.0 } else { 36.0 }),
                text: at + 48.0 + 8.0 + shift(44.0),
                end: time,
                second: (0.0, 0.0),
                time,
                more: width - (more + 32.0) * 0.5,
            };
        }
        let plays = if form.wide && numbered { 80.0 } else { 0.0 };
        let (own, all) = if numbered { (7.0, 12.0) } else { (5.0, 13.0) };
        let column = at + 40.0;
        let room = (width - column - 92.0 - 48.0 - plays).max(0.0);
        let split = column + room * own / all;
        Self {
            form,
            extra: 0,
            release_wraps: false,
            width,
            left: inset,
            cover: (at + shift(48.0), if sub { 20.0 } else { 28.0 }),
            text: column + 8.0 + shift(36.0),
            end: split - 8.0,
            second: (split + 8.0, (column + room - split - 16.0).max(0.0)),
            time,
            more: width - 48.0,
        }
    }
    fn height(self) -> f32 {
        self.form.row() + self.extra.max(usize::from(self.release_wraps)) as f32 * EXTRA_LINE
    }
    /// The top and height of the title's line and of the line below it.
    fn lines(self) -> [(f32, f32); 2] {
        if self.form.phone {
            [(8.4, 21.0), (29.4 + self.extra as f32 * EXTRA_LINE, 18.2)]
        } else if self.form.two || self.extra > 0 {
            [(8.0, 20.0), (28.0, 18.2)]
        } else {
            let top = (self.height() - 20.0) * 0.5;
            [(top, 20.0), (top, 20.0)]
        }
    }
    fn cell(self, x: f32, width: f32, (top, height): (f32, f32)) -> Node {
        Node::row()
            .w_px(width.max(0.0))
            .h_px(height)
            .at(x, top)
            .align(Align::Center)
    }
}

/// A row's button with what it holds, its hairline above and, for a row below another, the stem that ties them together.
#[derive(Clone, Copy)]
struct Shell<'a> {
    places: Places,
    key: i64,
    name: &'a str,
    selected: bool,
    first: bool,
    /// A row below another; true for the last of them.
    sub: Option<bool>,
}
impl Shell<'_> {
    fn show(self, ui: &mut Ui, mut content: impl FnMut(&mut Ui, bool)) -> pxui::Response {
        let Places {
            form, width, left, ..
        } = self.places;
        let height = self.places.height();
        // the pointer over a key in the row is over the row
        let line = ui.node(
            Key::Id(self.key),
            Node::stack().w_px(width).h_px(height).shrink(0.0),
        );
        let over = !form.phone && ui.hovered(&line, true);
        let mut pressed = None;
        ui.within(&line, &mut |ui| {
            let style = CELL
                .size(Size::Px(width), Size::Px(height))
                .look(&SONG_ROW_LOOKS)
                .selected(self.selected)
                .name(self.name);
            pressed = Some(ui.button_content("row", &style, |ui, state| {
                ui.stack(Node::stack().w_px(width).h_px(height), |ui| {
                    ui.press_scale(state.pressed && form.phone, PRESSED, |ui| content(ui, over));
                });
            }));
        });
        let (rule, stem) = match (self.sub, form.phone, form.two) {
            (None, ..) => (left, 0.0),
            (_, true, _) => (68.0, 36.0),
            (_, _, true) if form.fold => (left + 92.0, left + 54.0),
            (_, _, true) => (left + 92.0, left + 58.0),
            _ => (left + 92.0, left + 58.0),
        };
        let Self { first, sub, .. } = self;
        ui.canvas_over(&line, move |paint, rect| {
            let ink = Fill::new(Rgba::token(LINE)).fractional();
            if !first {
                paint.fill(Rect::new(rect.x + rule, rect.y, rect.w - rule, 1.0), ink);
            }
            if let Some(last) = sub {
                let height = rect.h - if last { 8.0 } else { 0.0 };
                paint.fill(Rect::new(rect.x + stem, rect.y, 1.0, height), ink);
            }
        });
        pressed.expect("a row builds its button")
    }
}

/// A title whose song name gives way before its version does; returns the width it took.
fn title(ui: &mut Ui, base: &str, version: &str, now: bool, style: Label, room: f32) -> f32 {
    let style = if now {
        style.color(ColorToken::ACCENT).weight(500)
    } else {
        style.color(INK)
    };
    let measure = |ui: &mut Ui, text: &str| {
        let width = ui.text_service().width(text, style, None);
        width.unwrap_or(0.0).ceil()
    };
    let (own, mark) = (measure(ui, base), measure(ui, version));
    let gap = if mark > 0.0 { 4.0 } else { 0.0 };
    let mark = mark.min((room - gap - 42.0).max(0.0));
    let own = own.min((room - gap - mark).max(0.0));
    ui.row(
        Node::row().w_px(own + gap + mark).h(Size::Fit).gap(gap),
        |ui| {
            let style = style.role(Role::Unknown);
            ui.label(base, style.w_px(own));
            if mark > 0.0 {
                ui.label(version, style.w_px(mark));
            }
        },
    );
    own + gap + mark
}

/// The word that opens the rows below; on the phone its reach is a finger's.
fn opener(ui: &mut Ui, cx: &Cx<'_>, (what, text): (Opened, &str), intent: &mut Option<Intent>) {
    let open = cx.state.artist.is_open(what);
    let width = opener_width(ui, text);
    let (side, above, below) = if cx.form.phone {
        (6.0, 19.0, 8.0)
    } else {
        (0.0, 0.0, 0.0)
    };
    ui.stack(Node::stack().w_px(width).h_px(18.2).shrink(0.0), |ui| {
        ui.row(
            Node::row()
                .w_px(width + 2.0 * side)
                .h_px(18.2 + above + below)
                .at(-side, -above),
            |ui| {
                let style = CELL
                    .size(Size::Px(width + 2.0 * side), Size::Px(18.2 + above + below))
                    .name(text);
                let key = ui.button_content("opens", &style, |ui, state| {
                    let lit = open || state.hovered;
                    let label = CAPTION.w_px(width).role(Role::Unknown);
                    ui.row(Node::row().w_px(width).h_px(18.2).at(side, above), |ui| {
                        ui.label(text, if lit { label.color(INK) } else { label });
                    });
                });
                let color = if open || key.hovered {
                    Rgba::token(INK)
                } else {
                    QUIET
                };
                ui.canvas_over(&key.handle, move |paint, rect| {
                    paint.fill(
                        Rect::new(rect.x + side, rect.y + above + 17.0, width, 1.0),
                        Fill::new(color),
                    )
                });
                let states = pxui::A11yStates::ENABLED.with(pxui::A11yStates::EXPANDABLE);
                let states = if open {
                    states.with(pxui::A11yStates::EXPANDED)
                } else {
                    states
                };
                ui.set_role(&key.handle, Role::Button, states);
                if key.clicked {
                    *intent = Some(Intent::Artist(ArtistAction::Toggle(what)));
                }
            },
        );
    });
}
fn opener_width(ui: &mut Ui, text: &str) -> f32 {
    let width = ui.text_service().width(text, CAPTION, None);
    width.unwrap_or(0.0).ceil()
}

/// The key at the row's end; returns where its menu opens.
fn more(ui: &mut Ui, places: Places, label: &str) -> Option<Rect> {
    let phone = places.form.phone;
    let side = if phone { 44.0 } else { 32.0 };
    let top = (places.height() - side) * 0.5;
    let mut at = None;
    ui.row(places.cell(places.more, side, (top, side)), |ui| {
        let (icon, key) = if phone {
            (icon_sized(Icon::More, 18.0), MORE)
        } else {
            (
                icon_drawing(Icon::RowMore),
                pxui::IconButton::sized(32.0, 32.0),
            )
        };
        let key = ui.icon_button("actions", icon, label, &key);
        if key.clicked {
            at = Some(ui.rect(&key.handle));
        }
    });
    at
}
/// The mark of where the row's song is, before "content" at the right edge.
fn status(ui: &mut Ui, cx: &Cx<'_>, places: Places, row: Option<usize>, text: &str) {
    let line = if places.extra > 0 && !places.form.phone {
        ((places.height() - 20.0) * 0.5, 20.0)
    } else {
        places.lines()[1]
    };
    let width = 92.0;
    ui.id("status", |ui| {
        let cell = places.cell(places.time - width, width, line);
        ui.row(cell.gap(10.0).justify(Justify::End), |ui| {
            if let Some(row) = row {
                let row = cx.catalog.row(row);
                phone_availability(ui, row, cx.player.downloads.step(row.id));
            }
            ui.label(text, MONO_DIM);
        });
    });
}
/// How wide the status is, its gap included.
fn status_width(ui: &mut Ui, text: &str) -> f32 {
    let width = ui.text_service().width(text, MONO_DIM, None);
    (width.unwrap_or(0.0).ceil() + 18.0).max(52.0) + 10.0
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Extra {
    None,
    Credits,
    Version(usize),
}
impl Extra {
    fn lines(self) -> usize {
        match self {
            Self::None => 0,
            Self::Credits => 1,
            Self::Version(lines) => lines,
        }
    }
}

const VERSION_NOTE: Label = Label::BODY
    .size(14.0)
    .line_height(EXTRA_LINE)
    .wrap()
    .color(INK);

fn song_extra(
    ui: &mut Ui,
    cx: &Cx<'_>,
    places: Places,
    part: Part,
    row: usize,
    primary: bool,
    words: title::Title<'_>,
) -> Extra {
    let room = (places.end - places.text).max(1.0);
    if cx.form.two {
        let alone = cx
            .page
            .sections
            .iter()
            .any(|section| section.part == part && section.items.len() == 1);
        if alone && !words.version.is_empty() {
            let style = if cx.form.phone { ROW_TITLE } else { TEXT_14 };
            let width = |ui: &mut Ui, text| {
                ui.text_service()
                    .width(text, style, None)
                    .unwrap_or_default()
            };
            if width(ui, words.base) + 4.0 + width(ui, words.version) > room {
                return Extra::Version(super::lines(ui, words.version, VERSION_NOTE, room));
            }
        }
        return Extra::None;
    }
    let mut width = |text: &str, style: Label| {
        ui.text_service()
            .width(text, style, None)
            .unwrap_or_default()
            .ceil()
    };
    let title_width = width(words.base, TEXT_14)
        + if words.version.is_empty() {
            0.0
        } else {
            4.0 + width(words.version, TEXT_14)
        };
    let versions = if primary {
        versions(cx.catalog, row).len()
    } else {
        0
    };
    let mut aside = 0.0;
    if versions > 1 {
        let mut text = Text::new();
        count(&mut text, versions, "version", "versions");
        aside += 8.0 + width(text.as_str(), CAPTION);
    }
    if primary
        && part == Part::Songs
        && let Some(credits) = cx.catalog.discovery.credits.get(row)
    {
        let mut guests = others(cx, &credits.artists).peekable();
        let lead = if credits.artists.first() != Some(&cx.artist) {
            guests.next()
        } else {
            None
        };
        let mut note = |text| width(text, CAPTION);
        if let Some(lead) = lead {
            aside += note("by ") + note(name(cx.catalog, lead));
        }
        if guests.peek().is_some() {
            aside += note(if lead.is_some() { " with " } else { "with " });
            for (index, artist) in guests.enumerate() {
                aside += note(if index == 0 { "" } else { ", " });
                aside += note(name(cx.catalog, artist));
            }
        } else if !words.guests.is_empty()
            && !credits
                .artists
                .iter()
                .any(|&artist| title::has(words.guests, name(cx.catalog, artist)))
        {
            aside += note(if lead.is_some() { " with " } else { "with " }) + note(words.guests);
        }
        if !credits.remixers.is_empty() && !credits.remixers.contains(&cx.artist) {
            aside += note(" remix by ");
            for (index, &artist) in credits.remixers.iter().enumerate() {
                aside += note(if index == 0 { "" } else { ", " });
                aside += note(name(cx.catalog, artist));
            }
        }
    }
    if aside > 0.0 && title_width + 8.0 + aside > room {
        Extra::Credits
    } else if aside == 0.0 && words.version.chars().count() > 24 && title_width > room {
        Extra::Version(super::lines(ui, words.version, VERSION_NOTE, room))
    } else {
        Extra::None
    }
}

const RELEASE: Label = BODY_DIM.line_height(20.0).wrap().lines(2).ellipsis();

fn wraps_release(ui: &mut Ui, places: Places, part: Part, primary: bool, album: &str) -> bool {
    primary
        && !places.form.two
        && !matches!(part, Part::RemixesBy | Part::RemixesOf)
        && ui
            .text_service()
            .measure(album, BODY_DIM, None)
            .is_ok_and(|text| text.width > places.second.1)
}

pub(super) fn height(
    ui: &mut Ui,
    cx: &Cx<'_>,
    section: &Section,
    index: usize,
    span: (f32, f32),
) -> f32 {
    let (row, primary) = match section.lines[index] {
        model::Line::Item(place) if section.part.songs() => (section.items[place], true),
        model::Line::Under { row, .. } => (row, false),
        _ => return cx.form.row(),
    };
    let mut places = Places::of(cx.form, span, true, !primary);
    let song = cx.catalog.row(row);
    let words = title::split(song.title);
    places.extra = song_extra(ui, cx, places, section.part, row, primary, words).lines();
    places.release_wraps = wraps_release(ui, places, section.part, primary, song.album);
    places.height()
}

/// A song in a section, or below another row: a version of it, or a song shared with someone.
fn song(
    ui: &mut Ui,
    cx: &Cx<'_>,
    from: SongPlace,
    (row, place): (usize, Option<usize>),
    (key, first, last): (i64, bool, bool),
    span: (f32, f32),
    intent: &mut Option<Intent>,
) {
    let Cx {
        catalog,
        player,
        form,
        ..
    } = *cx;
    let song = catalog.row(row);
    let part = from.part();
    let mut places = Places::of(form, span, true, place.is_none());
    let words = title::split(song.title);
    let extra = song_extra(ui, cx, places, part, row, place.is_some(), words);
    places.extra = extra.lines();
    places.release_wraps = wraps_release(ui, places, part, place.is_some(), song.album);
    let versions = if place.is_some() {
        versions(catalog, row)
    } else {
        &[]
    };
    let what = Opened::Versions(song.id);
    // a closed row stands for all its versions
    let plays_now = |row: usize| player.current_id == Some(catalog.row(row).id);
    let now = plays_now(row)
        || !cx.state.artist.is_open(what) && versions.iter().any(|&row| plays_now(row));
    let mut opens = Text::new();
    if versions.len() > 1 {
        count(&mut opens, versions.len(), "version", "versions");
    }
    let split = matches!(part, Part::RemixesBy | Part::RemixesOf) && place.is_some();
    let who = |words: &mut Words<'_>| match part {
        _ if place.is_none() => {}
        Part::RemixesBy => match catalog.discovery.credits.get(row) {
            Some(credits) => words.names(cx, credits.artists.iter().copied(), false),
            None => words.put(song.artist, None, false),
        },
        Part::RemixesOf => {
            if let Some(credits) = catalog.discovery.credits.get(row) {
                words.names(cx, others(cx, &credits.remixers), false);
            }
        }
        _ => words.company(cx, row),
    };
    let release = |words: &mut Words<'_>| {
        let route = catalog.byline_routes(song.id).map(|routes| routes[1]);
        words.put(song.album, route, false);
        if place.is_none()
            && let Some(year) = song.release_year.filter(|&year| year > 0)
        {
            words.dot();
            words.put(Text::of(format_args!("{year}")).as_str(), None, false);
        }
    };
    let mut menu = None;
    let mut play = false;
    let shell = Shell {
        places,
        key,
        name: song.title,
        selected: !form.phone && cx.state.artist.picked == Some((part, song.id)),
        first,
        sub: place.is_none().then_some(last),
    };
    let row_key = shell.show(ui, |ui, over| {
        let [top, below] = places.lines();
        if !form.phone {
            let number = places.cell(places.left - 7.0, 36.0, (0.0, places.height()));
            ui.row(number, |ui| {
                if over {
                    let name = Text::of(format_args!("Play {}", song.title));
                    let key = pxui::IconButton::sized(28.0, 28.0).look(&ICON_LOOKS);
                    let icon = icon_sized(Icon::Play, 14.0);
                    play |= ui.icon_button("go", icon, name.as_str(), &key).clicked;
                    return;
                }
                ui.node("number-inset", Node::row().w_px(7.0));
                if now {
                    songs::row::equalizer(ui, player.playing, true, song.id);
                } else if let Some(place) = place {
                    let number = Text::of(format_args!("{}", place + 1));
                    ui.label(number.as_str(), MONO_DIM);
                }
            });
        }
        let (x, size) = places.cover;
        ui.row(
            places.cell(x, size, ((places.height() - size) * 0.5, size)),
            |ui| {
                let art = ui.node(
                    "artwork",
                    Node::stack().w_px(size).h_px(size).look(PANEL_FILL),
                );
                let cover = catalog
                    .discovery
                    .track_to_release
                    .get(row)
                    .and_then(|&album| catalog.albums.get(album))
                    .and_then(|album| album.artwork_row)
                    .map(|row| catalog.row(row))
                    .unwrap_or(song);
                paint_artwork(ui, &art, Some(cover), size, player.artwork);
            },
        );
        let room = places.end - places.text;
        let opens_width = if opens.len > 0 {
            opener_width(ui, opens.as_str())
        } else {
            0.0
        };
        ui.id("title", |ui| {
            ui.row(places.cell(places.text, room, top), |ui| {
                let mut left = room;
                if form.phone && now {
                    songs::row::equalizer(ui, player.playing, true, song.id);
                    ui.node("equalizer-gap", Node::row().w_px(8.0));
                    left -= 22.0;
                }
                let beside = !form.two && extra == Extra::None && opens.len > 0;
                let own = left - if beside { opens_width + 8.0 } else { 0.0 };
                let style = if form.phone { ROW_TITLE } else { TEXT_14 };
                let version = if matches!(extra, Extra::Version(_)) {
                    ""
                } else {
                    words.version
                };
                left -= title(ui, words.base, version, now, style, own);
                if form.two || places.extra > 0 {
                    return;
                }
                let note = left - 8.0 - if beside { opens_width + 8.0 } else { 0.0 };
                if !split && note > 24.0 {
                    ui.node("note-gap", Node::row().w_px(8.0));
                    ui.id("note", |ui| {
                        who(&mut Words::new(ui, CAPTION, note, true, intent));
                    });
                }
                if beside {
                    ui.node("opens-gap", Node::row().w_px(8.0));
                    opener(ui, cx, (what, opens.as_str()), intent);
                }
            });
        });
        if extra != Extra::None {
            ui.id("title-continuation", |ui| {
                let top = if form.phone { 29.4 } else { below.0 };
                let height = extra.lines() as f32 * EXTRA_LINE;
                ui.row(
                    places.cell(places.text, room, (top, height)).gap(8.0),
                    |ui| {
                        if matches!(extra, Extra::Version(_)) {
                            ui.label(
                                words.version,
                                VERSION_NOTE.w_px(room).h_px(height).role(Role::Unknown),
                            );
                        } else {
                            let width = room
                                - if opens_width > 0.0 {
                                    opens_width + 8.0
                                } else {
                                    0.0
                                };
                            if !split {
                                ui.row(Node::row().w_px(width.max(0.0)), |ui| {
                                    who(&mut Words::new(ui, CAPTION, width, true, intent));
                                });
                            }
                            if opens_width > 0.0 {
                                opener(ui, cx, (what, opens.as_str()), intent);
                            }
                        }
                    },
                );
            });
        }
        ui.id("second", |ui| {
            if !form.two {
                let (x, width) = places.second;
                if places.release_wraps {
                    ui.row(
                        places.cell(x, width, ((places.height() - 40.0) * 0.5, 40.0)),
                        |ui| {
                            if let Some([_, route]) = catalog.byline_routes(song.id) {
                                let link =
                                    CELL.size(Size::Px(width), Size::Px(40.0)).name(song.album);
                                let link = ui.button_content("release-link", &link, |ui, over| {
                                    let style = RELEASE.w_px(width).role(Role::Unknown);
                                    ui.label(
                                        song.album,
                                        if over.hovered {
                                            style.color(INK)
                                        } else {
                                            style
                                        },
                                    );
                                });
                                ui.set_role(&link.handle, Role::Link, pxui::A11yStates::ENABLED);
                                if link.clicked {
                                    *intent = Some(Intent::Navigate(route));
                                }
                            } else {
                                ui.label(song.album, RELEASE.w_px(width));
                            }
                        },
                    );
                    return;
                }
                let center = ((places.height() - 20.0) * 0.5, 20.0);
                ui.row(places.cell(x, width, center), |ui| {
                    let mut words = Words::new(ui, BODY_DIM, width, true, intent);
                    if split {
                        who(&mut words);
                    } else {
                        release(&mut words);
                    }
                });
                return;
            }
            let width = room - status_width(ui, song.duration);
            let top = if !form.phone {
                below.0 + places.extra as f32 * EXTRA_LINE
            } else {
                below.0
            };
            ui.row(
                places.cell(places.text, width, (top, below.1)).gap(10.0),
                |ui| {
                    let gap = if opens_width > 0.0 {
                        opens_width + 10.0
                    } else {
                        0.0
                    };
                    let words = width - gap;
                    ui.row(Node::row().w_px(words.max(0.0)).h_px(18.2), |ui| {
                        let mut words = Words::new(ui, CAPTION, words, !form.phone, intent);
                        who(&mut words);
                        words.dot();
                        release(&mut words);
                    });
                    if opens_width > 0.0 {
                        opener(ui, cx, (what, opens.as_str()), intent);
                    }
                },
            );
        });
        let plays = plays(catalog, row);
        if form.wide && plays > 0 && place.is_some() {
            let cell = places.cell(places.time - 92.0 - 80.0, 80.0, top);
            ui.row(cell.justify(Justify::End), |ui| {
                let mut text = Text::new();
                count(&mut text, plays as usize, "play", "plays");
                put_numbers(ui, text.as_str());
            });
        }
        status(ui, cx, places, Some(row), song.duration);
        menu = more(ui, places, song.actions_label);
    });
    if !form.phone && ui.signal(&row_key.handle).held {
        songs::row::carry_song(ui, cx.state, &row_key.handle, song.id, song.title);
    }
    if intent.is_some() {
        return;
    }
    if let Some(at) = menu
        .map(|key| action_menu::key_anchor(ui, key, songs::MENU))
        .or_else(|| menu_point(ui, &row_key, form.phone))
    {
        *intent = Some(Intent::ArtistSongMenu(row, song.id, from, at));
        return;
    }
    let twice = ui.signal(&row_key.handle).double_clicked;
    if play || twice || row_key.activated || form.phone && row_key.clicked {
        *intent = Some(Intent::Artist(ArtistAction::Play(from, song.id)));
    } else if row_key.clicked {
        *intent = Some(Intent::Artist(ArtistAction::Pick(part, song.id)));
    }
}

fn release(
    ui: &mut Ui,
    cx: &Cx<'_>,
    part: Part,
    (album, place): (usize, usize),
    (key, first): (i64, bool),
    span: (f32, f32),
    intent: &mut Option<Intent>,
) {
    let Cx { catalog, form, .. } = *cx;
    let group = &catalog.albums[album];
    let places = Places::of(form, span, true, false);
    let shell = Shell {
        places,
        key,
        name: &group.title,
        selected: false,
        first,
        sub: None,
    };
    let year = year(catalog, album);
    let year = if year > 0 {
        Text::of(format_args!("{year}"))
    } else {
        Text::new()
    };
    let scope = (cx.artist, part, cx.device());
    let rows = || release_rows(catalog, scope, album);
    // the mark of the song that is least at hand speaks for the release
    let mark = rows()
        .find(|&row| !on_device(catalog, row))
        .or_else(|| rows().find(|&row| !catalog.row(row).pinned))
        .or_else(|| rows().next());
    let facts = |words: &mut Words<'_>| {
        let kind = model::kind(catalog, album);
        if part == Part::GuestOn {
            match catalog.discovery.releases.get(album) {
                Some(release) => words.names(cx, release.artists.iter().copied(), false),
                None => words.put(&group.subtitle, None, false),
            }
        } else if !words.with(cx, album)
            && (part == Part::Eps || kind == lw_core::discovery::ReleaseKind::Compilation)
        {
            words.put(kind.label(), None, false);
        }
        words.dot();
        let partial = catalog.discovery.releases.get(album);
        let partial = partial.map_or("", |release| &release.on_device_label);
        if cx.device() && !partial.is_empty() {
            words.put(partial, None, false);
        } else if part != Part::Eps || rows().nth(1).is_some() {
            words.songs(cx, part, album);
        }
        if part != Part::GuestOn && !form.phone {
            let mut text = Text::new();
            long(
                &mut text,
                rows().filter_map(|row| catalog.row(row).seconds).sum(),
            );
            words.dot();
            words.put(text.as_str(), None, false);
        }
    };
    let mut menu = None;
    let pressed = shell.show(ui, |ui, _| {
        let [top, below] = places.lines();
        if !form.phone {
            ui.row(places.cell(places.left, 36.0, (0.0, form.row())), |ui| {
                let number = Text::of(format_args!("{}", place + 1));
                ui.label(number.as_str(), MONO_DIM);
            });
        }
        let (x, size) = places.cover;
        ui.row(
            places.cell(x, size, ((form.row() - size) * 0.5, size)),
            |ui| {
                album_cover(ui, cx, album, size);
            },
        );
        let room = places.end - places.text;
        let style = if form.phone { ROW_TITLE } else { BODY_INK };
        ui.row(places.cell(places.text, room, top), |ui| {
            ui.label(&group.title, style.role(Role::Unknown).w_px(room.max(0.0)));
        });
        let (x, width, style) = if form.two {
            (places.text, room - status_width(ui, year.as_str()), CAPTION)
        } else {
            (places.second.0, places.second.1, BODY_DIM)
        };
        ui.id("second", |ui| {
            ui.row(places.cell(x, width, below), |ui| {
                facts(&mut Words::new(ui, style, width, !form.phone, intent));
            });
        });
        status(ui, cx, places, mark, year.as_str());
        let label = Text::of(format_args!("More for {}", group.title));
        menu = more(ui, places, label.as_str());
    });
    go(
        ui,
        &pressed,
        menu,
        (Target::Album(album), Route::Album(album)),
        intent,
    );
}
/// A release's or an artist's row: its key or a secondary press opens the menu, a press its page.
fn go(
    ui: &mut Ui,
    pressed: &pxui::Response,
    menu: Option<Rect>,
    (target, route): (Target, Route),
    intent: &mut Option<Intent>,
) {
    menu_at(ui, pressed, target, intent);
    if intent.is_some() {
        return;
    }
    if let Some(key) = menu {
        let at = (key.x + key.w, key.y + key.h + 2.0);
        *intent = Some(Intent::Artist(ArtistAction::Menu(target, at)));
    } else if pressed.clicked {
        *intent = Some(Intent::Navigate(route));
    }
}

/// The names of the songs two artists share, so it is clear why someone is here.
fn together(cx: &Cx<'_>, other: usize, words: &mut Words<'_>) {
    let base = |row: usize| title::split(cx.catalog.row(row).title).base;
    let shared = || cx.page.shared(other);
    for (index, row) in shared().enumerate() {
        if words.room < 4.0 {
            return;
        }
        if shared()
            .take(index)
            .all(|earlier| base(earlier) != base(row))
        {
            words.put(if index > 0 { ", " } else { "" }, None, false);
            words.put(base(row), None, false);
        }
    }
}

/// Someone the artist works with, as a row of the "Show all" page.
fn person(
    ui: &mut Ui,
    cx: &Cx<'_>,
    other: usize,
    (key, first): (i64, bool),
    span: (f32, f32),
    intent: &mut Option<Intent>,
) {
    let form = cx.form;
    let places = Places::of(form, span, false, false);
    let name = name(cx.catalog, other);
    let mut songs = Text::new();
    count(&mut songs, cx.page.shared(other).len(), "song", "songs");
    let shell = Shell {
        places,
        key,
        name,
        selected: false,
        first,
        sub: None,
    };
    let mut menu = None;
    let pressed = shell.show(ui, |ui, _| {
        let [top, below] = places.lines();
        let (x, size) = places.cover;
        ui.row(
            places.cell(x, size, ((form.row() - size) * 0.5, size)),
            |ui| {
                artist_cover(ui, cx, other, size);
            },
        );
        let opens = opener_width(ui, songs.as_str());
        let room = places.end - places.text - if form.two { opens + 12.0 } else { 0.0 };
        let style = if form.phone { ROW_TITLE } else { BODY_INK };
        ui.row(places.cell(places.text, room, top), |ui| {
            ui.label(name, style.role(Role::Unknown).w_px(room.max(0.0)));
        });
        let (x, width, style) = if form.two {
            (places.text, room, CAPTION)
        } else {
            (places.second.0, places.second.1, BODY_DIM)
        };
        ui.id("second", |ui| {
            ui.row(places.cell(x, width, below), |ui| {
                together(cx, other, &mut Words::new(ui, style, width, false, intent));
            });
        });
        ui.id("opens", |ui| {
            ui.row(
                places.cell(places.time - opens, opens, (0.0, form.row())),
                |ui| {
                    opener(ui, cx, (Opened::Shared(other), songs.as_str()), intent);
                },
            );
        });
        let label = Text::of(format_args!("More for {name}"));
        menu = more(ui, places, label.as_str());
    });
    let to = (Target::Artist(other), Route::Artist(other));
    go(ui, &pressed, menu, to, intent);
}

/// One line of a section, "index" in its lines.
pub(super) fn line(
    ui: &mut Ui,
    cx: &Cx<'_>,
    section: &Section,
    index: usize,
    span: (f32, f32),
    intent: &mut Option<Intent>,
) {
    let (part, first) = (section.part, index == 0);
    match section.lines[index] {
        model::Line::Under { place, row } => {
            let next = section.lines.get(index + 1);
            let last = !matches!(next, Some(model::Line::Under { .. }));
            let key = (place as i64 + 1) << 32 | row as i64;
            let item = section.items[place];
            let parent = if part == Part::WorksWith {
                Opened::Shared(item)
            } else {
                Opened::Versions(cx.catalog.row(item).id)
            };
            let from = SongPlace::Under(part, parent);
            song(ui, cx, from, (row, None), (key, false, last), span, intent);
        }
        model::Line::Item(place) => {
            let item = section.items[place];
            let key = item as i64;
            if part.songs() {
                let at = (item, Some(place));
                song(
                    ui,
                    cx,
                    SongPlace::Section(part),
                    at,
                    (key, first, false),
                    span,
                    intent,
                );
            } else if part == Part::WorksWith {
                person(ui, cx, item, (key, first), span, intent);
            } else {
                release(ui, cx, part, (item, place), (key, first), span, intent);
            }
        }
    }
}

/// The people on the artist's page: a card each, two in a row where there is room.
pub(super) fn people(
    ui: &mut Ui,
    cx: &Cx<'_>,
    section: &Section,
    shown: usize,
    (inset, width): (f32, f32),
    intent: &mut Option<Intent>,
) {
    const HEIGHT: f32 = 56.0;
    let Form { phone, two, .. } = cx.form;
    let columns = if two { 1 } else { 2 };
    let right = if phone { 16.0 } else { INSET };
    let gap = 24.0 * (columns - 1) as f32;
    let card = (width - inset - right - gap) / columns as f32;
    // a card's plate reaches past its contents
    let bleed = if phone { inset } else { 8.0 };
    let height = HEIGHT * shown.div_ceil(columns) as f32;
    ui.stack(Node::stack().w_px(width).h_px(height), |ui| {
        for (index, &other) in section.items.iter().take(shown).enumerate() {
            let x = inset + (index % columns) as f32 * (card + 24.0) - bleed;
            let y = (index / columns) as f32 * HEIGHT;
            let size = card + 2.0 * bleed;
            let mut songs = Text::new();
            let together_count = cx.page.shared(other).len();
            count(&mut songs, together_count, "song", "songs");
            let name = name(cx.catalog, other);
            ui.id(Key::Id(other as i64), |ui| {
                ui.row(Node::row().w_px(size).h_px(HEIGHT).at(x, y), |ui| {
                    let style = CELL
                        .size(Size::Px(size), Size::Px(HEIGHT))
                        .look(&SONG_ROW_LOOKS)
                        .name(name);
                    let key = ui.button_content("person", &style, |ui, state| {
                        ui.stack(Node::stack().w_px(size).h_px(HEIGHT), |ui| {
                            ui.press_scale(state.pressed && phone, PRESSED, |ui| {
                                let node = Node::row()
                                    .w(Size::Grow)
                                    .h(Size::Grow)
                                    .gap(12.0)
                                    .pad_x(bleed)
                                    .align(Align::Center);
                                ui.row(node, |ui| {
                                    artist_cover(ui, cx, other, 40.0);
                                    let count = opener_width(ui, songs.as_str()) + 4.0;
                                    let room = card - 40.0 - 24.0 - count;
                                    let words = Node::column().w_px(room.max(0.0)).h(Size::Fit);
                                    ui.column(words, |ui| {
                                        let style = if phone { ROW_TITLE } else { BODY_INK };
                                        ui.label(name, style.role(Role::Unknown));
                                        ui.row(Node::row().h_px(18.2), |ui| {
                                            let mut words =
                                                Words::new(ui, CAPTION, room, false, intent);
                                            together(cx, other, &mut words);
                                        });
                                    });
                                    let node = Node::row().w(Size::Grow).justify(Justify::End);
                                    ui.row(node, |ui| put_numbers(ui, songs.as_str()));
                                });
                            });
                        });
                    });
                    if index >= columns {
                        ui.canvas_over(&key.handle, move |paint, rect| {
                            paint.fill(
                                Rect::new(rect.x + bleed, rect.y, rect.w - 2.0 * bleed, 1.0),
                                Fill::new(Rgba::token(LINE)).fractional(),
                            )
                        });
                    }
                    let to = (Target::Artist(other), Route::Artist(other));
                    go(ui, &key, None, to, intent);
                });
            });
        }
    });
}
