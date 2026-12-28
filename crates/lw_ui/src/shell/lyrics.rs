//! Lyrics follow the sampled playback clock. Only the text view depends on the active line.
use super::*;
use lw_core::discovery::{LyricLine, Lyrics};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::Arc;

mod find;
mod large;
use find::Matches;
pub(super) use large::{Scene as LargeScene, full};

const SIGNAL_FILL: Look = Look::NONE.fill(Rgba::token(ColorToken::ACCENT));
const PAST_LIGHT: Look = Look::NONE.text(rgb(0x6E6E6E));
const PAST_DARK: Look = Look::NONE.text(rgb(0x7C7C7C));
const UPCOMING_LIGHT: Look = Look::NONE.text(rgb(0x505050));
const UPCOMING_DARK: Look = Look::NONE.text(rgb(0xA6A6A6));
const UPCOMING_PANEL_LIGHT: Look = Look::NONE.text(rgb(0x575757));
const UPCOMING_PANEL_DARK: Look = Look::NONE.text(rgb(0x9E9E9E));
const SIZES: [f32; 6] = [0.8, 0.9, 1.0, 1.15, 1.3, 1.5];
const LINE_HOVER: States =
    States::of(Look::NONE).hover(Look::NONE.fill(Rgba::token(PANEL).alpha(153)));
const WORD: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::KEY)
    .centered()
    .size(Size::Fit, Size::Px(44.0))
    .pad(Edges::ZERO.l(8.0).r(8.0))
    .label(TEXT_13.color(INK))
    .look(&ICON_LOOKS);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum NowTab {
    #[default]
    Queue,
    Cover,
    Lyrics,
    Info,
}

// Boxing a query would allocate on a keystroke.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LyricsAction {
    Panel(NowTab),
    Phone(NowTab),
    ToggleLyrics { phone: bool, fits: bool },
    Full,
    Only,
    Close,
    Find,
    Query(Query),
    Match(i32),
    Menu((i32, i32)),
    Size,
    Resize(i32),
    Timing,
    Shift(i64, i32),
    Done,
    Follow,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Bar {
    #[default]
    Default,
    Find,
    Size,
    Timing,
    Menu(i32, i32),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    Panel,
    Full,
    Phone,
    Track,
}

pub(super) struct Playback {
    pub panel: NowTab,
    pub phone: NowTab,
    pub full: bool,
    pub only_lyrics: bool,
    pub panel_slide: Cell<Option<now::PanelSlide>>,
    pub mini_bounds: Cell<Option<(Rect, Rect)>>,
    pub player_began: Cell<Option<f64>>,
    pub player_closing: Cell<Option<(f64, crate::motion::Glide)>>,
    pub player_pull: Cell<Option<compact_player::Pull>>,
    pub player_lifted: Cell<bool>,
    pub track_turn: Cell<now::turn::TrackTurn>,
    pub panel_tabs: Cell<now::tabs::Tabs>,
    pub phone_tabs: Cell<now::tabs::Tabs>,
    pub phone_tab_drag: RefCell<compact_player::TabDrag>,
    pub panel_details: Cell<now::tabs::Tabs>,
    pub phone_details: Cell<now::tabs::Tabs>,
    pub phone_art: [Cell<now::tabs::Faces>; 2],
    pub panel_art: [Cell<now::tabs::Faces>; 2],
    pub phone_chrome: Cell<now::tabs::Chrome>,
    pub phone_fly: Cell<[Option<Handle>; 4]>,
    pub phone_cover: [Cell<compact_player::CoverParts>; 2],
    pub phone_play: Cell<Option<Handle>>,
    pub panel_chrome: Cell<now::tabs::Chrome>,
    pub panel_rule: Cell<Option<Handle>>,
    pub panel_clock: Cell<Option<(Handle, f32)>>,
    pub queue_motion: [queue_sheet::QueueMotion; 2],
    pub queue_extent: Cell<Option<transport::QueueExtent>>,
    previous_panel: (bool, NowTab),
    pub large: Cell<large::Scene>,
    bar: Bar,
    query: Query,
    size: usize,
    offsets: BTreeMap<i64, i32>,
    matches: RefCell<Matches>,
    following: Cell<bool>,
    follow_revision: Cell<u64>,
    document: RefCell<Option<Arc<Lyrics>>>,
    song: Cell<Option<i64>>,
    motion: Cell<LineMotion>,
    full_list: Cell<Option<Handle>>,
    metrics: Cell<(usize, bool)>,
    plain_offsets: RefCell<Vec<usize>>,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            panel: NowTab::Queue,
            phone: NowTab::Cover,
            full: false,
            only_lyrics: false,
            panel_slide: Cell::new(None),
            mini_bounds: Cell::new(None),
            player_began: Cell::new(None),
            player_closing: Cell::new(None),
            player_pull: Cell::new(None),
            player_lifted: Cell::new(false),
            track_turn: Cell::default(),
            panel_tabs: Cell::default(),
            phone_tabs: Cell::default(),
            phone_tab_drag: RefCell::default(),
            panel_details: Cell::default(),
            phone_details: Cell::default(),
            phone_art: Default::default(),
            panel_art: Default::default(),
            phone_chrome: Cell::default(),
            phone_fly: Cell::default(),
            phone_cover: Default::default(),
            phone_play: Cell::default(),
            panel_chrome: Cell::default(),
            panel_rule: Cell::new(None),
            panel_clock: Cell::new(None),
            queue_motion: Default::default(),
            queue_extent: Cell::new(None),
            previous_panel: (true, NowTab::Queue),
            large: Cell::default(),
            bar: Bar::Default,
            query: Query::default(),
            size: 2,
            offsets: BTreeMap::new(),
            matches: RefCell::new(Matches::default()),
            following: Cell::new(true),
            follow_revision: Cell::new(0),
            document: RefCell::new(None),
            song: Cell::new(None),
            motion: Cell::new(LineMotion::default()),
            full_list: Cell::default(),
            metrics: Cell::new((0, false)),
            plain_offsets: RefCell::new(Vec::new()),
        }
    }
}

impl Playback {
    pub(super) fn followed_line(&self) -> Option<usize> {
        self.motion.get().line
    }

    pub(super) fn apply(
        &mut self,
        action: LyricsAction,
        panel_visible: &mut bool,
        expanded: &mut bool,
    ) {
        let reset = match action {
            LyricsAction::Panel(tab) => {
                self.panel = tab;
                *panel_visible = true;
                if tab == NowTab::Lyrics {
                    self.full = false;
                    self.only_lyrics = false;
                }
                true
            }
            LyricsAction::Phone(tab) => {
                self.phone = tab;
                *expanded = true;
                true
            }
            LyricsAction::ToggleLyrics { phone: true, .. } => {
                self.phone = if *expanded && self.phone == NowTab::Lyrics {
                    NowTab::Cover
                } else {
                    NowTab::Lyrics
                };
                *expanded = true;
                true
            }
            LyricsAction::ToggleLyrics { .. } if self.full => {
                self.close(panel_visible);
                true
            }
            LyricsAction::ToggleLyrics { fits: true, .. } => {
                if *panel_visible && self.panel == NowTab::Lyrics {
                    (*panel_visible, self.panel) = self.previous_panel;
                } else {
                    self.previous_panel = (*panel_visible, self.panel);
                    self.panel = NowTab::Lyrics;
                    *panel_visible = true;
                }
                true
            }
            LyricsAction::Full | LyricsAction::ToggleLyrics { .. } => {
                self.previous_panel = (*panel_visible, self.panel);
                self.full = true;
                self.motion.get_mut().line = None;
                *panel_visible = false;
                true
            }
            LyricsAction::Only => {
                self.only_lyrics = !self.only_lyrics;
                self.motion.get_mut().line = None;
                false
            }
            LyricsAction::Close => {
                self.close(panel_visible);
                true
            }
            LyricsAction::Find => {
                self.bar = Bar::Find;
                false
            }
            LyricsAction::Query(query) => {
                self.query = query;
                false
            }
            LyricsAction::Match(by) => {
                let m = self.matches.get_mut();
                if !m.rows.is_empty() {
                    m.selected = (m.selected as i64 + i64::from(by)).rem_euclid(m.rows.len() as i64)
                        as usize;
                    m.pending = true;
                }
                false
            }
            LyricsAction::Menu((x, y)) => {
                self.bar = Bar::Menu(x, y);
                false
            }
            LyricsAction::Size => {
                self.bar = Bar::Size;
                false
            }
            LyricsAction::Resize(by) => {
                self.size = self
                    .size
                    .saturating_add_signed(by as isize)
                    .min(SIZES.len() - 1);
                self.recenter();
                false
            }
            LyricsAction::Timing => {
                self.bar = Bar::Timing;
                false
            }
            LyricsAction::Shift(song, by) => {
                let offset = self.offsets.entry(song).or_default();
                *offset = offset.saturating_add(by);
                false
            }
            LyricsAction::Done => {
                self.bar = Bar::Default;
                self.query = Query::default();
                false
            }
            LyricsAction::Follow => {
                self.following.set(true);
                self.recenter();
                false
            }
        };
        if reset {
            self.bar = Bar::Default;
            self.query = Query::default();
            self.following.set(true);
            self.recenter();
        }
    }

    pub(super) fn panel_reopened(&mut self) {
        if self.full && self.panel == NowTab::Lyrics {
            self.panel = NowTab::Queue;
            self.previous_panel.0 = false;
        }
    }

    pub(super) fn close(&mut self, panel_visible: &mut bool) {
        if self.full {
            (*panel_visible, self.panel) = self.previous_panel;
        }
        self.full = false;
        self.only_lyrics = false;
    }

    pub(super) fn cover(&mut self) {
        *self.phone_tab_drag.get_mut() = Default::default();
        self.phone_tabs.set(Default::default());
        self.phone_details.set(Default::default());
        self.phone_fly.set(Default::default());
        self.phone = NowTab::Cover;
        self.bar = Bar::Default;
        self.query = Query::default();
    }

    pub(super) fn tools_visible(&self) -> bool {
        self.bar != Bar::Default
    }

    fn recenter(&self) {
        self.follow_revision
            .set(self.follow_revision.get().wrapping_add(1));
    }
}

#[derive(Clone, Copy, Default)]
struct LineMotion {
    line: Option<usize>,
    revision: u64,
    start: f64,
    from: f32,
    snap: bool,
}

fn document<'a>(catalog: &'a Catalog, player: &PlayerView<'_>) -> Option<&'a Arc<Lyrics>> {
    catalog.discovery.lyrics.get(&player.current_id?)
}

pub(super) fn panel_fits(width: f32, workspace_height: f32) -> bool {
    width >= 900.0 && workspace_height >= 640.0
}

pub(super) fn shortcut(
    ui: &Ui,
    player: &PlayerView<'_>,
    catalog: &Catalog,
    state: &ShellState,
) -> Option<Intent> {
    let phone = super::compact(ui);
    let playback = &state.playback;
    let visible = if phone {
        state.player_expanded && playback.phone == NowTab::Lyrics
    } else {
        playback.full || (state.panel_visible && playback.panel == NowTab::Lyrics)
    };
    let available = matches!(
        document(catalog, player).map(Arc::as_ref),
        Some(Lyrics::Synced(_) | Lyrics::Plain(_))
    );
    let command = shortcut_mods(ui);
    let key = |c, mods| ui.key_pressed(KeyCode::Char(c), mods);
    let typing = ui.text_input_focused();
    let action = if visible && available && (key('f', command) || key('F', command)) {
        LyricsAction::Find
    } else if visible && ui.key_pressed(KeyCode::Escape, Mods::ANY) {
        if playback.bar != Bar::Default {
            LyricsAction::Done
        } else if playback.full {
            LyricsAction::Close
        } else if !playback.following.get() {
            LyricsAction::Follow
        } else {
            return None;
        }
    } else if typing
        || ui.key_down(KeyCode::Alt)
        || ui.key_down(KeyCode::Meta)
        || ui.key_down(KeyCode::Ctrl)
    {
        return None;
    } else if !phone && (key('L', Mods::SHIFT) || key('l', Mods::SHIFT)) {
        if playback.only_lyrics {
            LyricsAction::Close
        } else if playback.full {
            LyricsAction::Only
        } else {
            LyricsAction::Full
        }
    } else if key('l', Mods::NONE) || phone && (key('L', Mods::SHIFT) || key('l', Mods::SHIFT)) {
        let view = ui.content_rect();
        LyricsAction::ToggleLyrics {
            phone,
            fits: panel_fits(
                view.w,
                view.h - state.top_inset.max(ui.environment().safe_area[0]) - 72.0,
            ),
        }
    } else if visible && available && key('-', Mods::NONE) {
        LyricsAction::Resize(-1)
    } else if visible && available && (key('=', Mods::NONE) || key('+', Mods::ANY)) {
        LyricsAction::Resize(1)
    } else {
        return None;
    };
    Some(Intent::Lyrics(action))
}

pub(super) fn title(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    catalog: &Catalog,
    place: Place,
    width: f32,
    intent: &mut Option<Intent>,
) -> now::tabs::Faces {
    let phone = matches!(place, Place::Phone | Place::Track);
    let padding = if phone { 16.0 } else { 20.0 };
    let size = if phone && ui.view_size().height <= 700.0 {
        44.0
    } else {
        48.0
    };
    let row = player.current_id.and_then(|id| catalog.row_index(id));
    let title = if player.title.is_empty() {
        "Nothing playing"
    } else {
        player.title
    };
    let mut faces = now::tabs::Faces::default();
    ui.row(
        Node::row()
            .gap(12.0)
            .pad_x(padding)
            .padding(Edges::new(
                padding,
                if phone { 0.0 } else { 12.0 },
                padding,
                if phone { 8.0 } else { 14.0 },
            ))
            .align(Align::Center),
        |ui| {
            if place == Place::Phone {
                if ui
                    .button_content(
                        "lyrics-cover",
                        &pxui::Button::sized(size, size)
                            .pad(Edges::ZERO)
                            .name("Back to the cover")
                            .look(&ICON_LOOKS),
                        |ui, _| {
                            let cover =
                                ui.view_of("lyrics-cover-face", &crate::motion::always(), |ui| {
                                    compact_player::artwork(ui, catalog, player, row, size);
                                });
                            ui.set_node_layout(&cover, &Node::stack().w_px(size).h_px(size));
                            faces.cover = Some(cover);
                        },
                    )
                    .clicked
                {
                    *intent = Some(Intent::Lyrics(LyricsAction::Phone(NowTab::Cover)));
                }
            } else {
                let cover = ui.view_of("lyrics-cover-face", &crate::motion::always(), |ui| {
                    compact_player::artwork(ui, catalog, player, row, size);
                });
                ui.set_node_layout(&cover, &Node::stack().w_px(size).h_px(size));
                faces.cover = Some(cover);
            }
            let name = ui.view_of("lyrics-name-face", &crate::motion::always(), |ui| {
                ui.label(
                    title,
                    TEXT_15
                        .grow()
                        .weight(500)
                        .line_height(21.0)
                        .ellipsis()
                        .color(INK),
                );
                if row.is_some() {
                    let width = (width - 2.0 * padding - size - 56.0).max(1.0);
                    byline::single(ui, player, catalog, width, TEXT_13, false, intent);
                }
            });
            ui.set_node_layout(&name, &Node::column().w(Size::Grow).h(Size::Fit));
            faces.names = Some(name);
            if let Some(row) = row {
                let song = catalog.row(row);
                let heart = ui.view_of("lyrics-heart", &song.favorite, |ui| {
                    if now::favorite_button_at(ui, Some((song.id, song.favorite)), 0.0) {
                        *intent = Some(Intent::SetFavorite {
                            song: song.id,
                            on: !song.favorite,
                        });
                    }
                });
                ui.set_node_layout(&heart, &Node::column().w_px(34.0).h_px(44.0));
                faces.heart = Some(heart);
            }
        },
    );
    rule(ui, "lyrics-title-divider", false);
    faces
}

#[derive(Clone, Copy)]
enum Lines<'a> {
    Synced(&'a [LyricLine]),
    Plain(&'a str),
}

impl<'a> Lines<'a> {
    fn each(self) -> impl Iterator<Item = &'a str> {
        let (synced, plain) = match self {
            Self::Synced(lines) => (lines, ""),
            Self::Plain(plain) => (&[][..], plain),
        };
        synced
            .iter()
            .map(|line| line.text.as_str())
            .chain(plain.lines())
    }
    fn synced(self) -> bool {
        matches!(self, Self::Synced(_))
    }
}

fn lines(doc: Option<&Arc<Lyrics>>) -> Option<Lines<'_>> {
    match doc.map(Arc::as_ref) {
        Some(Lyrics::Synced(lines)) if !lines.is_empty() => Some(Lines::Synced(lines)),
        Some(Lyrics::Plain(text)) if !text.trim().is_empty() => Some(Lines::Plain(text)),
        _ => None,
    }
}

fn break_time(start: u64, end: u64, position: f64, offset: i32) -> (f32, u64) {
    let now = position * 1000.0 + 150.0 - f64::from(offset);
    let span = end.saturating_sub(start) as f64;
    let progress = if span == 0.0 {
        0.0
    } else {
        ((now - start as f64) / span).clamp(0.0, 1.0)
    };
    (
        progress as f32,
        ((end as f64 - now).max(0.0) / 1000.0).ceil() as u64,
    )
}

fn active_line(lines: &[LyricLine], position: f64, offset: i32) -> Option<usize> {
    let clock = position * 1000.0 + 150.0 - f64::from(offset);
    lines
        .partition_point(|line| line.start_ms as f64 <= clock)
        .checked_sub(1)
}

fn update_document(playback: &Playback, song: Option<i64>, doc: Option<&Arc<Lyrics>>) {
    let mut old = playback.document.borrow_mut();
    let new_song = playback.song.replace(song) != song;
    let changed = match (old.as_ref(), doc) {
        (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
        (None, None) => false,
        _ => true,
    };
    if changed {
        playback.matches.borrow_mut().invalidate();
        let mut offsets = playback.plain_offsets.borrow_mut();
        offsets.clear();
        if let Some(lines) = lines(doc) {
            let (long, total) = lines.each().fold((0, 0), |(long, total), s| {
                (long + usize::from(s.chars().nth(56).is_some()), total + 1)
            });
            playback.metrics.set((total, long * 4 > total));
            if let Lines::Plain(text) = lines {
                offsets.extend(
                    text.lines()
                        .map(|line| line.as_ptr() as usize - text.as_ptr() as usize),
                );
                offsets.push(text.len());
            }
        }
        *old = doc.cloned();
    }
    if new_song || changed {
        playback.following.set(true);
        playback.recenter();
        playback.motion.set(LineMotion::default());
    }
}

pub(super) fn body(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    catalog: &Catalog,
    playback: &Playback,
    place: Place,
    width: f32,
    position: f64,
    intent: &mut Option<Intent>,
) {
    let doc = document(catalog, player);
    update_document(playback, player.current_id, doc);
    let above = ui.view_size().width >= 1600.0;
    let only = playback.only_lyrics;
    let beside = place == Place::Full && playback.large.get().beside;
    let padding = match place {
        Place::Full if beside => 80.0,
        Place::Full if above => 96.0,
        Place::Full if ui.view_size().width < 1200.0 => 64.0,
        Place::Full => 72.0,
        Place::Phone => 15.0,
        _ => 20.0,
    };
    let base_size = match place {
        Place::Full if only => (width * 0.05).clamp(34.0, 64.0),
        Place::Full => (width * 0.041).clamp(28.0, 52.0),
        Place::Phone | Place::Track => 23.0,
        Place::Panel => 17.0,
    };
    let Some(lines) = lines(doc) else {
        let revision = doc.map(Arc::as_ptr).map(|p| p as usize);
        ui.view_of("lyrics-message", &(revision, player.current_id, width.to_bits(), only), |ui| {
            ui.column(
                Node::column()
                    .h(Size::Grow)
                    .gap(8.0)
                    .pad_x(padding)
                    .padding(Edges::new(
                        padding,
                        if place == Place::Full { 44.0 } else { 20.0 },
                        padding,
                        20.0,
                    )),
                |ui| {
                    let (title, message) = match doc.map(Arc::as_ref) {
                        _ if player.current_id.is_none() => {
                            ("Nothing playing", "Choose a song to see its lyrics.")
                        }
                        None | Some(Lyrics::Loading) => ("Loading lyrics", "Checking for lyrics."),
                        Some(Lyrics::Error(message)) => ("Couldn’t load lyrics", message.as_str()),
                        _ => (
                            "No lyrics",
                            "None in the file, and none on the music server.",
                        ),
                    };
                    ui.label(
                        title,
                        Label::BODY
                            .size(if place == Place::Full {
                                base_size
                            } else {
                                24.0
                            })
                            .weight(500)
                            .color(INK),
                    );
                    ui.label(message, PARAGRAPH_14.color(SECONDARY));
                    if let Some(song) = player.current_id {
                        let state = doc.map(Arc::as_ref);
                        if matches!(state, Some(Lyrics::None | Lyrics::Error(_))) {
                            spacer(ui, "lyrics-empty-gap", 12.0);
                            ui.row(Node::row().gap(8.0), |ui| {
                                if matches!(state, Some(Lyrics::None)) && ui.button("lyrics-add", "Add a file", &WORD.look(&ICON_INVERSE_LOOKS)).clicked {
                                    *intent = Some(Intent::ChooseLyrics(song));
                                }
                                let retry = if matches!(state, Some(Lyrics::None)) { "Search again" } else { "Try again" };
                                if ui.button("lyrics-retry", retry, &WORD).clicked { *intent = Some(Intent::RetryLyrics(song)); }
                            });
                            if matches!(state, Some(Lyrics::None)) {
                                spacer(ui, "lyrics-hint-gap", 12.0);
                                ui.label("LRC files keep the timing. Plain text files scroll by hand.", PARAGRAPH_13.color(SECONDARY));
                            }
                        }
                    }

                },
            );
        });
        return;
    };
    let song = player.current_id.unwrap_or(0);
    let offset = playback.offsets.get(&song).copied().unwrap_or(0);
    let active = match lines {
        Lines::Synced(lines) => active_line(lines, position, offset),
        Lines::Plain(_) => None,
    };
    let mut found = playback.matches.borrow_mut();
    found.refresh(playback.query, lines.each(), active.unwrap_or(0));
    let result = found.rows.get(found.selected).copied();
    if found.pending {
        playback.following.set(false);
    }
    let (row_count, long) = playback.metrics.get();
    let font = base_size
        * SIZES[playback.size]
        * match (lines.synced(), long, place) {
            (false, _, Place::Full) => 0.8,
            (false, _, Place::Phone) => 0.92,
            (true, true, Place::Full) => 0.76,
            (true, true, Place::Phone) => 0.8,
            (true, true, _) => 0.88,
            _ => 1.0,
        };
    let offsets = playback.plain_offsets.borrow();
    let line_height = font
        * if place == Place::Full {
            1.16
        } else if place == Place::Phone {
            if lines.synced() && long {
                1.26
            } else if !lines.synced() {
                1.34
            } else {
                1.22
            }
        } else {
            1.32
        };
    let vertical = font
        * if !lines.synced() {
            0.08
        } else if place == Place::Full {
            0.16
        } else {
            0.3
        };
    let height = (line_height + 2.0 * vertical).max(if place == Place::Phone && lines.synced() {
        44.0
    } else {
        1.0
    });
    let leading = if beside {
        20.0
    } else if place == Place::Full {
        36.0
    } else {
        12.0
    };
    let source = catalog.discovery.lyrics_sources.get(&song).copied();
    let trailing = if source.is_some() { 90.2 } else { 48.0 };
    let crop = playback
        .full_list
        .get()
        .filter(|_| place == Place::Full)
        .and_then(|list| {
            let frame = ui.rect(&list);
            let top = ui.scroll(&list).settled;
            let scale = playback.large.get().crop_scale;
            let room = if scale > 0.0 {
                (frame.h / scale - frame.h).max(0.0)
            } else {
                0.0
            };
            (frame.h > 0.0).then_some((top - 4.0 - 0.2 * room, top + frame.h + 4.0 + 0.8 * room))
        });
    let mut current = None;
    let mut visible_scroll = None;
    let mut clicked = None;
    let doc_key = doc.map(Arc::as_ptr).map(|p| p as usize);
    ui.column(Node::column().w(Size::Grow).h(Size::Grow), |ui| {
        if !lines.synced() && place == Place::Phone {
            ui.column(
                Node::column()
                    .pad_x(padding)
                    .padding(Edges::new(padding, 16.0, padding, 0.0)),
                |ui| {
                    ui.label("Not synced", CAPTION);
                },
            );
        }
        ui.id(crate::hash((doc_key, playback.size, place as u8)), |ui| {
            let list = ui.section_list(
                "lyrics-lines",
                &SectionList::new(row_count)
                    .row_h(height)
                    .lead(leading)
                    .trail(trailing)
                    .measured()
                    .overlay_scrollbar(),
                &|i| i as i64 + 2,
                &mut |ui, part, cell| {
                    let SectionPart::Row(i) = part else {
                        if let SectionPart::Trailing = part
                            && let Some(source) = source
                        {
                            ui.column(
                                Node::column().padding(Edges::new(padding, 32.0, padding, 0.0)),
                                |ui| {
                                    ui.label_fmt(format_args!("From {source}"), CAPTION);
                                },
                            );
                        }
                        return;
                    };
                    let (text, start, stanza_gap) = match lines {
                        Lines::Synced(lines) => (
                            lines[i].text.as_str(),
                            Some(lines[i].start_ms),
                            if i == 0 {
                                0.0
                            } else if lines[i - 1].text.is_empty() {
                                if place == Place::Full { 0.2 } else { 0.3 }
                            } else if lines[i].stanza_start {
                                if place == Place::Full { 0.65 } else { 1.1 }
                            } else {
                                0.0
                            },
                        ),
                        Lines::Plain(plain) => (
                            plain[offsets[i]..offsets[i + 1]].trim_end_matches(['\r', '\n']),
                            None,
                            0.0,
                        ),
                    };
                    let now = Some(i) == active;
                    let right = if place == Place::Full {
                        48.0
                    } else if place == Place::Phone {
                        11.0
                    } else {
                        20.0
                    };
                    let color = if now || !lines.synced() {
                        INK
                    } else if active.is_some_and(|active| i < active) {
                        TERTIARY
                    } else {
                        SECONDARY
                    };
                    let ink = match (place, color, ui.tokens().is_dark()) {
                        (_, INK, _) => INK_TEXT,
                        (_, TERTIARY, true) => PAST_DARK,
                        (_, TERTIARY, false) => PAST_LIGHT,
                        // Match the browser's quieter upcoming ink without reshaping when a line becomes current.
                        (Place::Panel, _, true) => UPCOMING_PANEL_DARK,
                        (Place::Panel, _, false) => UPCOMING_PANEL_LIGHT,
                        (_, _, true) => UPCOMING_DARK,
                        (_, _, false) => UPCOMING_LIGHT,
                    };
                    let text = crate::clip(text);
                    let label = Label::BODY
                        .size(font)
                        .weight(if lines.synced() { 500 } else { 400 })
                        .tracking(match (place, lines.synced()) {
                            (Place::Full, _) => -0.022,
                            (Place::Phone, true) => -0.018,
                            (Place::Phone, false) => -0.01,
                            _ => -0.012,
                        })
                        .line_height(line_height)
                        .wrap()
                        .color(color);
                    let text_width = (width - padding - right).max(1.0);
                    let instrumental = text.is_empty() && start.is_some();
                    let text_height = if instrumental {
                        0.0
                    } else {
                        ui.text_service()
                            .measure(text, label, Some(text_width))
                            .map_or(line_height, |metrics| {
                                line_height * metrics.lines.max(1) as f32
                            })
                    };
                    let gap = font * stanza_gap;
                    if now {
                        current = Some((cell.handle, cell.y + gap * 0.5));
                    }
                    let line_box = if instrumental {
                        match (place, i) {
                            (Place::Phone, _) => 72.0,
                            (Place::Full, 0) => font * 1.5,
                            (Place::Full, _) => font * 1.9,
                            _ => font * 3.2,
                        }
                    } else {
                        (text_height + 2.0 * vertical).max(height)
                    };
                    let node = Node::column()
                        .w(Size::Grow)
                        .h_px(line_box)
                        .padding(Edges::new(padding, vertical, right, vertical));
                    let row = ui.node_layout(&cell.handle).h_px(gap + line_box);
                    ui.set_node_layout(&cell.handle, &row);
                    if start.is_some()
                        && crop.is_some_and(|(top, bottom)| {
                            cell.y + gap < top || cell.y + gap + line_box > bottom
                        })
                    {
                        return;
                    }
                    if gap > 0.0 {
                        spacer(ui, "stanza-gap", gap);
                    }
                    let render = |ui: &mut Ui| {
                        ui.column(node, |ui| {
                            if instrumental {
                                let (progress, remaining) = match (start, lines) {
                                    (Some(start), Lines::Synced(lines)) => break_time(
                                        start,
                                        lines
                                            .get(i + 1)
                                            .map_or((player.duration * 1000.0) as u64, |line| {
                                                line.start_ms
                                            }),
                                        position,
                                        offset,
                                    ),
                                    _ => (0.0, 0),
                                };
                                let middle = line_box * 0.5
                                    - if place == Place::Full && i == 0 {
                                        font * 0.55
                                    } else {
                                        0.0
                                    };
                                let rule = ui.node(
                                    "instrumental-rule",
                                    Node::stack().at(0.0, 0.0).w(Size::Grow).h_px(line_box),
                                );
                                ui.canvas(&rule, move |paint, rect| {
                                    let x = rect.x + padding;
                                    let y = rect.y + middle;
                                    paint.fill(
                                        Rect::new(
                                            x,
                                            y,
                                            text_width * if now { 1.0 } else { 0.12 },
                                            2.0,
                                        ),
                                        Fill::new(Rgba::token(LINE)),
                                    );
                                    if now {
                                        if progress > 0.0 {
                                            paint.fill(
                                                Rect::new(x, y, text_width * progress, 2.0),
                                                Fill::new(Rgba::token(ColorToken::ACCENT)),
                                            );
                                        }
                                        paint.text_chars(
                                            pxui::Point::new(x, y + 8.0),
                                            CAPTION,
                                            "Instrumental",
                                        );
                                        let mut bytes = [0; 24];
                                        let time = stack_fmt(
                                            &mut bytes,
                                            format_args!(
                                                "{}:{:02}",
                                                remaining / 60,
                                                remaining % 60
                                            ),
                                        );
                                        paint.text_chars(
                                            pxui::Point::new(x + 86.0, y + 8.0),
                                            MONO_12.color(SECONDARY),
                                            time,
                                        );
                                    }
                                });
                            } else {
                                let text_node = ui.node(
                                    "line-text",
                                    Node::column()
                                        .w(Size::Grow)
                                        .h_px(text_height)
                                        .role(Role::Label)
                                        .look(ink),
                                );
                                let mark =
                                    result.filter(|&(row, ..)| row == i).map(|(_, start, end)| {
                                        pxui::TextSpan::new(start, end)
                                            .background(Rgba::token(INK))
                                            .color(Rgba::token(PAPER))
                                    });
                                ui.text_line_box(&text_node, text, label, mark.as_slice())
                                    .expect("prepared lyric text");
                            }
                        });
                        if now && !text.is_empty() {
                            ui.node(
                                "current-line",
                                Node::DEFAULT
                                    .at(
                                        padding - if place == Place::Full { 24.0 } else { 11.0 },
                                        vertical,
                                    )
                                    .w_px(if place == Place::Full { 4.0 } else { 3.0 })
                                    .h_px(text_height)
                                    .look(SIGNAL_FILL),
                            );
                        }
                    };
                    if let Some(start_ms) = start {
                        let label = if text.is_empty() {
                            "Instrumental"
                        } else {
                            text
                        };
                        let response = ui.button_content(
                            "lyric-line",
                            &pxui::Button::DEFAULT
                                .size(Size::Grow, Size::Px(line_box))
                                .pad(Edges::ZERO)
                                .name(label)
                                .look(if now || place == Place::Full {
                                    &BARE
                                } else {
                                    &LINE_HOVER
                                }),
                            |ui, _| render(ui),
                        );
                        if response.clicked {
                            clicked = Some(start_ms);
                        }
                    } else {
                        render(ui);
                    }
                },
            );
            ui.a11y_name(&list.handle, "Lyrics");
            visible_scroll = Some(list.handle);
        });
        let list = visible_scroll.unwrap();
        if place == Place::Full {
            playback.full_list.set(Some(list));
        }
        let travel = ui.travel(&list);
        if travel.delta.1.abs() > f32::EPSILON {
            playback.following.set(false);
        }
        if let Some(start_ms) = clicked {
            playback.following.set(true);
            playback.recenter();
            let seconds = ((start_ms as f64 + f64::from(offset)) / 1000.0)
                .clamp(0.0, player.duration.max(0.0));
            *intent = Some(Intent::PlayLyric { song, seconds });
        }
        if found.pending {
            if let Some((row, _, _)) = result {
                ui.reveal(&list, row);
            }
            found.pending = false;
        }
        if playback.following.get()
            && let Some(i) = active
        {
            follow(ui, playback, &list, current, i, height);
        }
        if !playback.following.get()
            && let Lines::Synced(lines) = lines
        {
            ui.row(
                Node::row()
                    .h_px(56.0)
                    .pad_x(padding)
                    .gap(12.0)
                    .align(Align::Center)
                    .look(PAPER_FILL),
                |ui| {
                    let line = active.map_or("Instrumental", |i| lines[i].text.as_str());
                    ui.label(
                        if line.is_empty() {
                            "Instrumental"
                        } else {
                            crate::clip(line)
                        },
                        TEXT_15.weight(500).grow().ellipsis().color(INK),
                    );
                    if ui
                        .button("follow", "Follow", &WORD.look(&ICON_INVERSE_LOOKS))
                        .clicked
                    {
                        *intent = Some(Intent::Lyrics(LyricsAction::Follow));
                    }
                },
            );
        }
    });
}

fn follow(
    ui: &mut Ui,
    playback: &Playback,
    list: &Handle,
    current: Option<(Handle, f32)>,
    active: usize,
    row_height: f32,
) {
    let mut motion = playback.motion.get();
    let changed = motion.line != Some(active) || motion.revision != playback.follow_revision.get();
    let viewport = ui.rect(list);
    let now = ui.now();
    if changed {
        let scroll = ui.scroll(list).settled;
        motion = LineMotion {
            line: Some(active),
            revision: playback.follow_revision.get(),
            start: now,
            from: scroll,
            snap: motion.line.is_none(),
        };
        playback.motion.set(motion);
        if current.is_none() {
            ui.reveal(list, active);
        }
    }
    if let Some((row, y)) = current {
        let height = ui.rect(&row).h.max(row_height);
        let target = (y + height * 0.5 - viewport.h * 0.4).max(0.0);
        let age = (now - motion.start) as f32;
        let progress = if motion.snap
            || ui.tokens().reduced_motion
            || (target - motion.from).abs() >= viewport.h
        {
            1.0
        } else {
            crate::motion::LINE.progress(age, 0.0)
        };
        if changed
            || progress < 1.0
            || (age <= 0.7 && (ui.scroll(list).settled - target).abs() > 0.5)
        {
            ui.set_scroll_offset(list, motion.from + (target - motion.from) * progress);
            if progress < 1.0 {
                ui.request_frame();
            }
        }
    }
}

pub(super) fn toolbar(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    catalog: &Catalog,
    playback: &Playback,
    place: Place,
    intent: &mut Option<Intent>,
) {
    let Some(lines) = lines(document(catalog, player)) else {
        if place == Place::Full {
            action_button(
                ui,
                "only-lyrics",
                if playback.only_lyrics {
                    "Show library"
                } else {
                    "Only lyrics"
                },
                LyricsAction::Only,
                intent,
            );
        }
        return;
    };
    let bar = playback.bar;
    if place == Place::Phone && bar == Bar::Default {
        return;
    }
    let pad = match place {
        Place::Panel => 20.0,
        Place::Phone | Place::Track => 16.0,
        Place::Full => 0.0,
    };
    let finding = bar == Bar::Find;
    container(
        ui,
        "lyrics-toolbar-divider",
        Axis::Column,
        Size::Grow,
        Size::Px(1.0),
        if finding { &INK_FILL } else { &LINE_FILL },
    );
    let toolbar = ui.node(
        "lyrics-toolbar",
        Node::row()
            .w(Size::Grow)
            .gap(0.0)
            .h_px(if place == Place::Phone { 57.0 } else { 47.0 })
            .padding(
                Edges::ZERO
                    .l(pad)
                    .r(if place == Place::Full { 0.0 } else { 8.0 }),
            )
            .align(Align::Center),
    );
    let entering = finding && ui.state(&toolbar, 0) == 0 && !ui.tokens().reduced_motion;
    ui.set_state(&toolbar, i64::from(finding));
    ui.within(&toolbar, &mut |ui| {
        let song = player.current_id.unwrap_or(0);
        let offset = playback.offsets.get(&song).copied().unwrap_or(0);
        match bar {
            Bar::Find => {
                const FIELD: pxui::TextField = pxui::TextField::DEFAULT.name("Find in lyrics");
                let field = ui.view_of("lyrics-find-field", &playback.query.as_str(), |ui| {
                    let response = ui.text_field_styled(
                        "lyrics-query",
                        playback.query.as_str(),
                        &FIELD,
                        TEXT_14.color(INK),
                        "Find in lyrics",
                        SECONDARY,
                    );
                    let handle = response.response.handle;
                    let changed = response.changed.and_then(Query::new);
                    if ui.state(&handle, 0) == 0 {
                        ui.set_state(&handle, 1);
                        ui.focus_box(&handle);
                    }
                    if let Some(query) = changed {
                        *intent = Some(Intent::Lyrics(LyricsAction::Query(query)));
                    } else if ui.key_pressed(KeyCode::Enter, Mods::ANY)
                        || (ui.focused(&handle) && ui.key_pressed(KeyCode::ArrowDown, Mods::ANY))
                    {
                        *intent = Some(Intent::Lyrics(LyricsAction::Match(
                            if ui.key_down(KeyCode::Shift) { -1 } else { 1 },
                        )));
                    } else if ui.focused(&handle) && ui.key_pressed(KeyCode::ArrowUp, Mods::ANY) {
                        *intent = Some(Intent::Lyrics(LyricsAction::Match(-1)));
                    }
                });
                ui.set_node_layout(&field, &Node::row().w(Size::Grow).h(Size::Fit));
                if entering {
                    print_find_part(ui, &field, 0);
                }
                let found = playback.matches.borrow();
                let has_query = !playback.query.as_str().trim().is_empty();
                let mut part = 1;
                if has_query {
                    let count = ui.view_of(
                        "lyrics-find-count",
                        &(found.selected, found.rows.len()),
                        |ui| {
                            if found.rows.is_empty() {
                                ui.label("No match", CAPTION);
                            } else {
                                ui.label_fmt(
                                    format_args!("{} of {}", found.selected + 1, found.rows.len()),
                                    CAPTION,
                                );
                            }
                        },
                    );
                    ui.set_node_layout(&count, &Node::row().w(Size::Fit).h(Size::Fit));
                    if entering {
                        print_find_part(ui, &count, part);
                        part += 1;
                    }
                }
                for (id, icon, name, action) in [
                    (
                        "previous-match",
                        Icon::Up,
                        "Previous match",
                        LyricsAction::Match(-1),
                    ),
                    (
                        "next-match",
                        Icon::Down,
                        "Next match",
                        LyricsAction::Match(1),
                    ),
                    ("close-find", Icon::Clear, "Close find", LyricsAction::Done),
                ] {
                    let close = action == LyricsAction::Done;
                    let width: f32 = if place == Place::Phone && !close {
                        44.0
                    } else {
                        32.0
                    };
                    let key = ui.view_of(id, &width.to_bits(), |ui| {
                        if ui
                            .icon_button(
                                id,
                                icon_sized(icon, if close { 16.0 } else { 18.0 }),
                                name,
                                &icon_key(width, 44.0).look(&ICON_LOOKS),
                            )
                            .clicked
                        {
                            *intent = Some(Intent::Lyrics(action));
                        }
                    });
                    ui.set_node_layout(&key, &Node::row().w_px(width).h_px(44.0));
                    if entering {
                        print_find_part(ui, &key, part);
                        part += 1;
                    }
                }
            }
            Bar::Size | Bar::Timing => {
                let (less, more) = if bar == Bar::Size {
                    (
                        ("Smaller", LyricsAction::Resize(-1)),
                        ("Larger", LyricsAction::Resize(1)),
                    )
                } else {
                    (
                        ("Earlier", LyricsAction::Shift(song, -200)),
                        ("Later", LyricsAction::Shift(song, 200)),
                    )
                };
                action_button(ui, "lyrics-less", less.0, less.1, intent);
                if bar == Bar::Size {
                    ui.label_fmt(
                        format_args!("{} %", (SIZES[playback.size] * 100.0).round() as i32),
                        CAPTION,
                    );
                } else {
                    ui.label_fmt(
                        format_args!("{:+.1} s", f64::from(offset) / 1000.0),
                        CAPTION,
                    );
                }
                action_button(ui, "lyrics-more", more.0, more.1, intent);
                ui.node("lyrics-toolbar-fill", Node::DEFAULT.w(Size::Grow));
                action_button(ui, "lyrics-done", "Done", LyricsAction::Done, intent);
            }
            Bar::Default | Bar::Menu(..) => {
                if place == Place::Full {
                    action_button(
                        ui,
                        "only-lyrics",
                        if playback.only_lyrics {
                            "Show library"
                        } else {
                            "Only lyrics"
                        },
                        LyricsAction::Only,
                        intent,
                    );
                    ui.node("lyrics-toolbar-fill", Node::DEFAULT.w(Size::Grow));
                } else {
                    ui.label(
                        if lines.synced() {
                            "Synced"
                        } else {
                            "Not synced"
                        },
                        CAPTION.grow(),
                    );
                }
                action_button(ui, "lyrics-find", "Find", LyricsAction::Find, intent);
                if place == Place::Panel {
                    action_button(ui, "full-lyrics", "Full view", LyricsAction::Full, intent);
                }
                let more = ui.icon_button(
                    "lyrics-more",
                    icon_sized(Icon::More, 18.0),
                    "More for lyrics",
                    &ICON_36.look(&ICON_LOOKS),
                );
                if more.clicked {
                    let at = ui.rect(&more.handle);
                    *intent = Some(Intent::Lyrics(LyricsAction::Menu((
                        at.x as i32,
                        at.y as i32,
                    ))));
                }
            }
        }
    });
    if let Bar::Menu(x, y) = bar {
        let song = player.current_id.unwrap_or(0);
        let mut items = [
            MenuItem::new("Text size…").id(1),
            MenuItem::new("Timing…").id(2),
            MenuItem::new("Copy all lyrics").id(3),
            MenuItem::new("Search again").id(4),
            MenuItem::new("Use another file…").id(5),
        ];
        if !lines.synced() {
            items[1..].rotate_left(1);
        }
        let count = if lines.synced() { 5 } else { 4 };
        let result = ui.menu(
            "lyrics-tools",
            pxui::Point::new(x as f32, (y as f32 - 36.0 * count as f32 - 4.0).max(0.0)),
            &items[..count],
            &Menu::DEFAULT.row_h(36.0),
        );
        if let Some(id) = result.chosen_id {
            *intent = Some(match id {
                1 => Intent::Lyrics(LyricsAction::Size),
                2 => Intent::Lyrics(LyricsAction::Timing),
                4 => Intent::RetryLyrics(song),
                5 => Intent::ChooseLyrics(song),
                _ => {
                    let mut text = String::new();
                    for line in lines.each() {
                        if !text.is_empty() {
                            text.push('\n');
                        }
                        text.push_str(line);
                    }
                    let _ = ui.request_clipboard_write(&text);
                    Intent::Lyrics(LyricsAction::Done)
                }
            });
        } else if result.dismissed {
            *intent = Some(Intent::Lyrics(LyricsAction::Done));
        }
    }
}

fn print_find_part(ui: &mut Ui, handle: &Handle, part: usize) {
    let timing = crate::motion::ENTER;
    let delay = crate::motion::beat(part);
    ui.animate_keys(
        handle,
        &[
            Keyframe::offset(0.0, 0.0, 8.0),
            Keyframe::opacity(0.0, 0.0),
            Keyframe::offset(delay, 0.0, 8.0),
            Keyframe::opacity(delay, 0.0),
            Keyframe::offset(delay + timing.seconds, 0.0, 0.0).curve(timing.curve()),
            Keyframe::opacity(delay + timing.seconds, 1.0).curve(timing.curve()),
        ],
        &pxui::Keyframes::DEFAULT,
    );
}

fn action_button(
    ui: &mut Ui,
    key: &'static str,
    text: &str,
    action: LyricsAction,
    intent: &mut Option<Intent>,
) {
    let width = ui
        .text_service()
        .width(text, TEXT_13, None)
        .unwrap_or(0.0)
        .ceil()
        + 16.0;
    if ui
        .button(key, text, &WORD.size(Size::Px(width), Size::Px(44.0)))
        .clicked
    {
        *intent = Some(Intent::Lyrics(action));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lyrics_find_schedules_the_entrance_only_with_motion_enabled() {
        let mut catalog = crate::tests::prepared(Vec::new());
        Arc::make_mut(&mut Arc::make_mut(&mut catalog.library).discovery)
            .lyrics
            .insert(1, Arc::new(Lyrics::Plain("Test line".into())));
        let player = PlayerView {
            current_id: Some(1),
            ..Default::default()
        };
        for reduced in [false, true] {
            let mut playback = Playback::default();
            let mut ui =
                crate::test_ui(pxui::Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
            ui.set_a11y(true);
            let draw = |ui: &mut Ui, playback: &Playback, at| {
                let frame = pxui::FrameIn::new(319.0, 100.0)
                    .time(at)
                    .reduced_motion(reduced);
                crate::testing::frame(ui, &frame, &mut |ui| {
                    toolbar(ui, &player, &catalog, playback, Place::Panel, &mut None);
                })
                .unwrap();
            };
            let divider = |ui: &Ui| {
                ui.layers()
                    .flat_map(|layer| layer.instances.iter())
                    .find(|ink| ink.rect == [0.0, 0.0, 319.0, 1.0])
                    .expect("one-point toolbar divider")
                    .color
            };
            draw(&mut ui, &playback, 1.0);
            let resting = divider(&ui);
            playback.bar = Bar::Find;
            draw(&mut ui, &playback, 1.1);
            assert_ne!(divider(&ui), resting);
            assert!(
                ui.a11y_nodes()
                    .iter()
                    .any(|node| ui.a11y_name_of(node) == "Find in lyrics")
            );
            draw(&mut ui, &playback, 1.18);
            assert_eq!(ui.repaint_at().is_some_and(|next| next < 1.3), !reduced);
            draw(&mut ui, &playback, 1.5);
            assert!(!ui.repaint_at().is_some_and(|next| next < 1.55));
        }
    }

    #[test]
    fn lyrics_views_keep_the_library_retained_and_emit_a_seek_from_a_line() {
        let mut catalog = crate::tests::prepared(vec![lw_core::Song {
            id: Some(1),
            title: "Sample track".into(),
            artist: "Sample artist".into(),
            album: "Sample album".into(),
            ..Default::default()
        }]);
        let library = Arc::make_mut(&mut catalog.library);
        let discovery = Arc::make_mut(&mut library.discovery);
        discovery.lyrics.insert(1, Arc::new(Lyrics::Synced(vec![
            LyricLine { start_ms: 1000, stanza_start: false, text: "First test line".into() },
            LyricLine { start_ms: 3000, stanza_start: false, text: "Second test line".into() },
            LyricLine { start_ms: 5000, stanza_start: false, text: "A deliberately long test line for wrapping on phone and in the desktop side panel".into() },
        ])));
        let player = PlayerView {
            initialized: true,
            current_id: Some(1),
            title: "Sample track",
            artist: "Sample artist",
            album: "Sample album",
            duration: 30.0,
            ..Default::default()
        };
        let mut state = ShellState::default();
        let frame = pxui::FrameIn::new(1440.0, 900.0).reduced_motion(true);
        let mut ui = crate::test_ui(pxui::Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        ui.verify_views(false);
        state.apply(Intent::Lyrics(LyricsAction::Panel(NowTab::Lyrics)));
        let mut intent = None;
        let draw = |ui: &mut Ui, state: &ShellState, position: f64, intent: &mut Option<Intent>| {
            crate::testing::frame(ui, &frame, &mut |ui| {
                shell(ui, &player, position, &catalog, state, intent)
            })
            .unwrap();
        };
        draw(&mut ui, &state, 1.0, &mut intent);
        draw(&mut ui, &state, 3.0, &mut intent);
        assert_eq!(ui.rebuilt_named("lyrics-header"), 0);
        assert_eq!(ui.rebuilt_named("library"), 0);
        assert_eq!(state.playback.motion.get().line, Some(1));
        let line = ui
            .a11y_nodes()
            .iter()
            .find(|node| node.is_role(Role::Button) && ui.a11y_name_of(node) == "Second test line")
            .unwrap()
            .rect;
        assert!(
            line.h >= 28.0,
            "the hit box contains the full lyric line: {line:?}"
        );
        for kind in [pxui::Event::POINTER_PRESSED, pxui::Event::POINTER_RELEASED] {
            let events = [pxui::Event {
                kind,
                x: (line.x + line.w * 0.5).into(),
                y: (line.y + line.h * 0.5).into(),
                ..Default::default()
            }];
            let input = frame.events(&events);
            crate::testing::frame(&mut ui, &input, &mut |ui| {
                shell(ui, &player, 3.0, &catalog, &state, &mut intent)
            })
            .unwrap();
        }
        assert_eq!(
            intent.take(),
            Some(Intent::PlayLyric {
                song: 1,
                seconds: 3.0
            })
        );
        state.apply(Intent::Lyrics(LyricsAction::Find));
        state.apply(Intent::Lyrics(LyricsAction::Query(
            Query::new("test line").unwrap(),
        )));
        draw(&mut ui, &state, 3.0, &mut intent);
        assert_eq!(state.playback.matches.borrow().rows.len(), 3);
        state.apply(Intent::Lyrics(LyricsAction::Full));
        state.apply(Intent::Lyrics(LyricsAction::Only));
        draw(&mut ui, &state, 3.0, &mut intent);
        assert!(state.playback.only_lyrics);
        assert!(!state.panel_visible);
        state.apply(Intent::Lyrics(LyricsAction::Close));
        assert_eq!(state.playback.panel, NowTab::Lyrics);
        assert!(state.panel_visible);
    }

    #[test]
    fn instrumental_break_keeps_the_same_clock_offset_as_the_lyrics() {
        assert_eq!(break_time(1_000, 12_000, 0.85, 0), (0.0, 11));
        assert_eq!(break_time(1_000, 12_000, 6.55, 200), (0.5, 6));
        assert_eq!(break_time(1_000, 12_000, 12.0, 0), (1.0, 0));
    }

    #[test]
    fn lyrics_follow_the_clock() {
        let lines = [1000, 2000, 2000, 3000].map(|start_ms| LyricLine {
            start_ms,
            stanza_start: false,
            text: String::new(),
        });
        assert_eq!(active_line(&lines, 0.849, 0), None);
        assert_eq!(active_line(&lines, 0.85, 0), Some(0));
        assert_eq!(active_line(&lines, 1.85, 0), Some(2));
        assert_eq!(active_line(&lines, 1.85, 200), Some(0));
    }
}
