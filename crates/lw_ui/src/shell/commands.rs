//! Preserve Command-K/slash opening, wrapping selection, selected-row visibility, UTF-8 input,
//! focus restoration and dismissal. Read scalar signals instead of owned key vectors. Raw key
//! queries do not consume events; focus/modal ownership must be arbitrated by the caller.
//!
use super::find::{GROUPS, Hit, fade_reply, hit_key, order};
use super::*;
use crate::browse::{FindGroup, SearchPlayMode};
use crate::catalog::SearchHit;
use crate::commands::{Action, Command, Icon, Item, Results};
use pxui::bodies::BodyConfig;

mod columns;

impl ShellState {
    /// Rows to show: the worker's for this query, or for an empty query the static command list,
    /// so the palette is usable before (and without) a worker round trip.
    pub fn command_items<'a>(&self, catalog: &'a Catalog) -> &'a [crate::commands::Item] {
        match self.command_results(catalog) {
            Some(results) => &results.items,
            None if self.command_query.as_str().trim().is_empty() => {
                crate::commands::static_items()
            }
            None => &[],
        }
    }

    pub fn command_results<'a>(&self, catalog: &'a Catalog) -> Option<&'a Results> {
        catalog
            .commands
            .as_deref()
            .filter(|results| self.commands_visible && results.query == self.command_query)
    }

    pub fn activate_command(
        &mut self,
        catalog: &Catalog,
        key: u64,
        playing: bool,
        dark: bool,
    ) -> Option<Intent> {
        let (items, query) = if self.commands_visible {
            (self.command_items(catalog), self.command_query)
        } else {
            if self.route != Route::Find {
                return None;
            }
            (
                self.find_view(catalog)?.find.as_ref()?.actions.as_ref(),
                self.query,
            )
        };
        let action = items.iter().find(|item| item.key == key)?.action;
        let intent = match action {
            Action::Play(index) => {
                self.command_results(catalog)?.songs.get(index)?;
                return Some(Intent::PlayCommand(key));
            }
            Action::Navigate(route) => Intent::Navigate(route),
            Action::Folder(location) => {
                self.apply(Intent::Navigate(Route::Files));
                Intent::Files(crate::files::Request::Browse(location))
            }
            Action::Find => {
                self.apply(Intent::Navigate(Route::Find));
                Intent::SearchResults(query)
            }
            Action::Command(command) => match command {
                Command::PlayPause => {
                    if playing {
                        Intent::Pause
                    } else {
                        Intent::Play
                    }
                }
                Command::Shuffle => Intent::Shuffle,
                Command::Repeat => Intent::Repeat,
                Command::AddMusic => Intent::ShowAddMusic,
                Command::Rescan(location) => Intent::Files(crate::files::Request::Rescan(location)),
                Command::Theme => {
                    Intent::Setting(lw_core::preferences::Change::Appearance(if dark {
                        lw_core::preferences::Appearance::Light
                    } else {
                        lw_core::preferences::Appearance::Dark
                    }))
                }
                Command::Panel => Intent::TogglePanel,
                Command::Shortcuts => Intent::ShowShortcuts,
                Command::Settings => Intent::ShowSettings,
                Command::Favorite => return None,
            },
        };
        self.remember_search(query);
        self.apply(Intent::CloseCommands);
        Some(intent)
    }
}

// pxui invokes these application bodies synchronously during picker(). The handles live
// only until this call returns and let the shell add the shortcuts specific to Find.
thread_local! {
    static PICKER_OPENING: std::cell::Cell<Option<super::find::SearchOpening>> = const { std::cell::Cell::new(None) };
    static PICKER_PARTS: std::cell::Cell<Option<(Handle, Handle)>> = const { std::cell::Cell::new(None) };
    static PICKER_FRESH: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static PICKER_SHELF_CURSOR: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static PICKER_TAIL: std::cell::Cell<Option<Handle>> = const { std::cell::Cell::new(None) };
    static PICKER_LENGTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static PICKER_CURRENT: std::cell::Cell<Option<Handle>> = const { std::cell::Cell::new(None) };
    static PICKER_TOW: std::cell::RefCell<[Option<(Handle, Handle)>; 64]> = const { std::cell::RefCell::new([None; 64]) };
    static PICKER_LEAD: std::cell::Cell<LeadKeys> = const { std::cell::Cell::new(LeadKeys::None) };
    static PICKER_PLAY: std::cell::Cell<Option<SearchPlayMode>> = const { std::cell::Cell::new(None) };
}

#[derive(Clone, Copy)]
enum LeadKeys {
    Continue,
    None,
    Song,
    Collection,
    Lyrics,
    Shuffle,
}

const LEAD_KEY: pxui::Button<'static> = pxui::Button::DEFAULT
    .variant(variant::KEY)
    .size(Size::Fit, Size::Px(36.0))
    .gap(6.0)
    .pad(Edges::ZERO.l(14.0).r(14.0))
    .label(TEXT_13.color(INK))
    .look(&TOOL_LOOKS);

fn lead_keys(ui: &mut Ui) {
    let keys = PICKER_LEAD.get();
    let (main, next) = match keys {
        LeadKeys::None => return,
        LeadKeys::Song => ("Play", "Play next"),
        LeadKeys::Collection => ("Play", "Shuffle"),
        LeadKeys::Lyrics => ("Play", "From start"),
        LeadKeys::Shuffle => ("Shuffle", ""),
        LeadKeys::Continue => ("Continue", "From start"),
    };
    let main_icon = if matches!(keys, LeadKeys::Shuffle) {
        super::Icon::Shuffle
    } else {
        super::Icon::Play
    };
    let primary = LEAD_KEY
        .label(TEXT_13.color(PAPER))
        .look(&ICON_INVERSE_LOOKS)
        .icon(icon_drawing(main_icon))
        .icon_size(16.0);
    if ui.button("play-answer", main, &primary).clicked {
        PICKER_PLAY.set(Some(if matches!(keys, LeadKeys::Shuffle) {
            SearchPlayMode::Shuffle
        } else {
            SearchPlayMode::Play
        }));
    }
    let secondary = if matches!(keys, LeadKeys::Collection) {
        LEAD_KEY
            .icon(icon_drawing(super::Icon::Shuffle))
            .icon_size(16.0)
    } else {
        LEAD_KEY
    };
    if !next.is_empty() && ui.button("secondary-answer", next, &secondary).clicked {
        PICKER_PLAY.set(Some(match keys {
            LeadKeys::Song => SearchPlayMode::Next,
            LeadKeys::Lyrics | LeadKeys::Continue => SearchPlayMode::FromStart,
            _ => SearchPlayMode::Shuffle,
        }));
    }
}

const SEARCH_TOP: f32 = 48.0;
const SEARCH_FIELD: f32 = 64.0;
const SEARCH_BAND: f32 = 44.0;
const SEARCH_FOOTER: f32 = 36.0;
const SEARCH_HEADER: f32 = SEARCH_FIELD + SEARCH_BAND;
pub(super) const SEARCH_PROMPT: &str = "Artists, albums, songs, lyrics";

fn search_margin(width: f32) -> f32 {
    if width > 900.0 { 160.0 } else { 0.0 }
}

/// The picker owns editing and selection. Its field body reserves the header band above the list.
pub(crate) fn field_body(ui: &mut Ui, c: &pxui::bodies::PickerFieldConfig) {
    PICKER_PARTS.set(Some((c.search, c.list)));
    let content = ui.content_rect();
    let width = (content.w - 64.0).clamp(0.0, 1080.0);
    let field_x = if search_margin(width) > 0.0 {
        182.0
    } else {
        42.0
    };
    ui.set_node_layout(
        &c.search,
        &Node::row()
            .w(Size::Grow)
            .h_px(SEARCH_FIELD)
            .padding(Edges::ZERO.l(field_x).r(56.0))
            .margin(Edges::ZERO.b(SEARCH_BAND)),
    );
    ui.style(&c.search, &BARE, State::default());
    let opening = PICKER_OPENING.get();
    ui.part(
        pxui::Part::EDITOR,
        Node::column()
            .w(Size::Grow)
            .h_px(SEARCH_FIELD)
            .look(if opening.is_some() {
                PALETTE_QUERY.text(Rgba::CLEAR)
            } else {
                PALETTE_QUERY
            }),
    );
    if opening.is_none() {
        search_glass(ui);
        if c.empty != 0 {
            let prompt = ui.node(
                "prompt",
                Node::row()
                    .w_px((width - field_x - 56.0).max(1.0))
                    .h_px(SEARCH_FIELD)
                    .align(Align::Center)
                    .at(field_x + 2.0, 0.0),
            );
            ui.within(&prompt, &mut |ui| {
                ui.label(SEARCH_PROMPT, SEARCH_PLACEHOLDER);
            });
        }
    }
    let results =
        (ui.view_size().height - 2.0 * SEARCH_TOP - SEARCH_HEADER - SEARCH_FOOTER).max(0.0);
    ui.set_node_layout(&c.list, &Node::column().w(Size::Grow).h_px(results));
}

const SEARCH_PLACEHOLDER: Label = Label::BODY
    .size(24.0)
    .tracking(-0.02)
    .lines(1)
    .ellipsis()
    .grow()
    .color(SECONDARY);

fn search_glass(ui: &mut Ui) -> Handle {
    let glass = ui.view_of("magnifier", &0, |ui| {
        let icon = ui.node("ink", Node::DEFAULT.w_px(20.0).h_px(20.0));
        ui.canvas(&icon, |paint, rect| {
            crate::icons::search(paint, rect, Rgba::token(SECONDARY))
        });
    });
    ui.set_node_layout(&glass, &Node::DEFAULT.w_px(20.0).h_px(20.0).at(24.0, 22.0));
    glass
}

/// A palette row (registered as `localwave-palette`, picker kind): 44 points, 12 in and 12 apart, the selected fill on the keyboard's
/// row; its artwork (28 points on the panel fill, the image when it has one) or its icon (`PickArt::Draw` of the `Icon`), the label, the
/// hint. A row that starts a group has its heading above it: secondary 12 points, 12 in, its line 10 below the row above and 4 above
/// its row.
pub(crate) fn row_body(ui: &mut Ui, c: &pxui::bodies::PickerConfig) {
    if c.index as usize + 1 == PICKER_LENGTH.get() {
        PICKER_TAIL.set(Some(c.row));
    }
    if c.current != 0 {
        PICKER_CURRENT.set(Some(c.row));
    }
    let width = (ui.content_rect().w - 64.0).clamp(0.0, 1080.0);
    let wide = search_margin(width);
    let heading = c.head();
    if let Some(head) = heading {
        ui.style(&head, &PALETTE_HEADING, State::default());
        let block = if wide > 0.0 {
            Node::column().w_px(wide - 24.0).h_px(18.2).at(24.0, 18.0)
        } else {
            Node::column()
                .w(Size::Grow)
                .h_px(18.2)
                .margin(Edges::new(24.0, 12.0, 24.0, 6.0))
        };
        ui.set_node_layout(&head, &block);
        columns::with_caption(c.index as usize, |caption| {
            if wide > 0.0 && (c.index == 0 || !caption.is_empty()) {
                ui.within(&head, &mut |ui| {
                    ui.column(Node::column().w(Size::Grow).at(0.0, 18.2), |ui| {
                        if caption.is_empty() {
                            columns::lead_caption(ui);
                        } else {
                            ui.label(caption, FOOTNOTE.grow().lines(2).ellipsis());
                        }
                    });
                });
            }
        });
        columns::count(ui, c.index as usize, head);
    }
    let art = c.art();
    match art {
        Some(PickArt::Draw(SHELF_DRAW)) => {
            columns::shelf(ui, c, width, wide);
            return;
        }
        Some(PickArt::Draw(DECADES_DRAW | GENRES_DRAW)) => {
            columns::cells(ui, c, width, wide, art == Some(PickArt::Draw(GENRES_DRAW)));
            return;
        }
        _ => {}
    }
    let top = matches!(art, Some(PickArt::Image(id)) if id & TOP_IMAGE != 0)
        || matches!(art, Some(PickArt::Draw(id)) if id & TOP_DRAW != 0);
    ui.set_node_layout(
        &c.row,
        &Node::row()
            .w(Size::Grow)
            .h_px(if top { 88.0 } else { 38.0 })
            .gap(if top { 16.0 } else { 12.0 })
            .padding(Edges::ZERO.l(if wide > 0.0 { 12.0 } else { 24.0 }).r(24.0))
            .margin(Edges::ZERO.l(if wide > 0.0 { wide + 12.0 } else { 0.0 }).t(
                if heading.is_some() && wide > 0.0 {
                    if top { 10.0 } else { 20.0 }
                } else {
                    0.0
                },
            ))
            .align(Align::Center),
    );
    ui.style(&c.row, &PALETTE_ROW, State::from(c.state));
    if heading.is_some() && !top {
        ui.canvas_over(&c.row, move |paint, rect| {
            let y = rect.y - if wide > 0.0 { 10.0 } else { 36.2 };
            let inset = if wide > 0.0 { wide + 12.0 } else { 0.0 };
            line_at(paint, Rect::new(rect.x - inset, y, rect.w + inset, 1.0), y);
        });
    }
    if columns::ranked(c.index as usize) {
        let ink = ui.view_of("result-ink", &crate::motion::always(), |ui| {
            row_ink(ui, c, width, wide, art, top);
        });
        ui.set_node_layout(
            &ink,
            &Node::row()
                .w(Size::Grow)
                .h(Size::Grow)
                .gap(if top { 16.0 } else { 12.0 })
                .align(Align::Center),
        );
        if PICKER_FRESH.get() & (1u64 << c.index.min(63)) != 0 {
            fade_reply(ui, &ink);
        }
    } else {
        row_ink(ui, c, width, wide, art, top);
    }
}

fn row_ink(
    ui: &mut Ui,
    c: &pxui::bodies::PickerConfig,
    width: f32,
    wide: f32,
    art: Option<PickArt>,
    top: bool,
) {
    let listening = columns::listening(c.index as usize);
    let side = if top { 64.0 } else { 28.0 };
    let mut cover = None;
    if let Some(pxui::PickArt::Image(_)) = art {
        let art = container(
            ui,
            "artwork",
            Axis::Column,
            Size::Px(side),
            Size::Px(side),
            &PANEL_FILL,
        );
        ui.set_role(&art, Role::Image, pxui::A11yStates::NONE);
        let content = |ui: &mut Ui, artwork| {
            if let Some(image) = c.image() {
                ui.canvas(&artwork, move |paint, rect| {
                    let _ = paint.image(rect, &image, &COVER_ART);
                });
            }
        };
        if top {
            ui.within(&art, &mut |ui| {
                cover = Some(ui.view_of("answer-cover", &crate::motion::always(), |ui| {
                    let artwork = ui.node("cover", Node::column().w(Size::Grow).h(Size::Grow));
                    content(ui, artwork);
                }));
            });
        } else {
            content(ui, art);
            cover = Some(art);
        }
    } else if matches!(art, Some(PickArt::Draw(VERSION_DRAW | GROUP_DRAW))) {
        ui.node("row-inset", Node::DEFAULT.w_px(28.0));
    } else if matches!(art, Some(PickArt::Draw(SHUFFLE_DRAW))) {
        let icon = ui.node("shuffle-icon", Node::DEFAULT.w_px(16.0).h_px(16.0));
        ui.canvas(&icon, |paint, rect| {
            crate::icons::shuffle(paint, rect, Rgba::token(SECONDARY))
        });
    } else if let Some(pxui::PickArt::Draw(word)) = art
        && let Some(&kind) = ICONS.get((word & !TOP_DRAW) as usize)
    {
        let icon = container(
            ui,
            "icon",
            Axis::Column,
            Size::Px(16.0),
            Size::Px(28.0),
            &Look::NONE,
        );
        ui.canvas(&icon, move |paint, rect| {
            let rect = Rect {
                y: rect.y + (rect.h - 16.0) * 0.5,
                h: 16.0,
                ..rect
            };
            type Line = ((f32, f32), (f32, f32));
            let lines: &[Line] = match kind {
                Icon::Chevron => {
                    crate::icons::chevron(paint, rect, Rgba::token(INK));
                    return;
                }
                Icon::Queue | Icon::Rows => &[
                    ((2.0, 4.0), (14.0, 4.0)),
                    ((2.0, 8.0), (14.0, 8.0)),
                    ((2.0, 12.0), (11.0, 12.0)),
                ],
                Icon::Folder => &[
                    ((1.0, 4.0), (6.0, 4.0)),
                    ((6.0, 4.0), (8.0, 6.0)),
                    ((8.0, 6.0), (15.0, 6.0)),
                    ((15.0, 6.0), (15.0, 13.0)),
                    ((15.0, 13.0), (1.0, 13.0)),
                    ((1.0, 13.0), (1.0, 4.0)),
                ],
                Icon::Person => &[
                    ((3.0, 14.0), (4.0, 10.0)),
                    ((4.0, 10.0), (12.0, 10.0)),
                    ((12.0, 10.0), (13.0, 14.0)),
                ],
            };
            for &(a, b) in lines {
                let a = (rect.x + a.0, rect.y + a.1);
                let b = (rect.x + b.0, rect.y + b.1);
                paint.curve(
                    a,
                    ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5),
                    b,
                    Stroke::new(Rgba::token(INK)).width(1.1),
                );
            }
            if kind == Icon::Person {
                paint.circle(
                    (rect.x + 8.0, rect.y + 4.0),
                    3.0,
                    Some(Fill::new(Rgba::token(INK))),
                    None,
                );
            }
        });
    }
    let label = c.text_of(&c.label);
    let hint = c.text_of(&c.detail);
    let mut title = None;
    if top {
        ui.column(Node::column().w(Size::Grow).h(Size::Fit), |ui| {
            let name = ui.node("answer-name", Node::row().w(Size::Grow).h_px(32.0));
            ui.within(&name, &mut |ui| {
                title = Some(ui.view_of("answer-title", &crate::motion::always(), |ui| {
                    ui.label(
                        label,
                        Label::BODY
                            .size(26.0)
                            .line_height(32.0)
                            .tracking(-0.025)
                            .weight(500)
                            .lines(1)
                            .ellipsis()
                            .grow()
                            .color(INK),
                    );
                }));
            });
            if let Some(position) = listening {
                ui.row(
                    Node::row().w(Size::Grow).gap(4.0).align(Align::Center),
                    |ui| {
                        if let Some(availability) =
                            columns::listening_availability(c.index as usize)
                        {
                            super::find::location_mark(ui, Some(availability));
                        }
                        ui.label(hint, BODY_DIM.lines(1).ellipsis());
                        ui.label("· stopped at", BODY_DIM);
                        ui.label(position.stopped(), BODY_DIM.lines(1).ellipsis());
                    },
                );
            } else if !columns::lead_details(ui, c.index as usize, hint) && !hint.is_empty() {
                ui.label(hint, BODY_DIM.grow());
            }
            if let Some(position) = listening {
                spacer(ui, "listening-gap", 8.0);
                columns::progress(ui, position);
            }
        });
        lead_keys(ui);
    } else if let Some(position) = listening {
        ui.label(label, BODY_INK.w_px(width * 0.27).lines(1).ellipsis());
        ui.label(hint, BODY_DIM.w_px(width * 0.2).lines(1).ellipsis());
        ui.column(Node::column().w(Size::Grow).h(Size::Fit), |ui| {
            columns::progress(ui, position)
        });
        ui.row(
            Node::row()
                .w_px(72.0)
                .h(Size::Fit)
                .align(Align::Center)
                .justify(Justify::SpaceBetween),
            |ui| {
                if let Some(availability) = columns::listening_availability(c.index as usize) {
                    super::find::location_mark(ui, Some(availability));
                } else {
                    ui.node("location-space", Node::DEFAULT.w_px(7.0));
                }
                ui.label(position.remaining(), MONO_DIM);
            },
        );
    } else {
        title = columns::row(
            ui,
            c.index as usize,
            c.current != 0 || State::from(c.state).hovered,
            label,
            hint,
            width,
            wide,
        );
        if title.is_none() {
            let style = if art == Some(PickArt::Draw(GROUP_DRAW)) {
                BODY_DIM
            } else {
                BODY_INK
            };
            title = Some(ui.label(label, style.grow()));
            if !hint.is_empty() {
                ui.label(hint, BODY_DIM.grow());
            }
        }
    }
    if let Some(parts) = cover.zip(title) {
        PICKER_TOW.with_borrow_mut(|rows| {
            if let Some(row) = rows.get_mut(c.index as usize) {
                *row = Some(parts);
            }
        });
    }
}

/// A palette row: the selected fill on the keyboard's row.
const PALETTE_ROW: pxui::theme::States = pxui::theme::States::of(Look::NONE)
    .hover(PANEL_FILL)
    .checked(PANEL_FILL);
/// A palette group heading: secondary 12 points (`FOOTNOTE`).
const PALETTE_HEADING: pxui::theme::States =
    pxui::theme::States::of(INK_TEXT.font(Font::BODY.size(13.0).weight(500)));
/// The palette's query: ink, 20 points.
const PALETTE_QUERY: Look = INK_TEXT.font(Font::BODY.size(24.0).weight(500).tracking(-0.02));

const TOP_IMAGE: usize = 1 << (usize::BITS - 1);
const TOP_DRAW: u32 = 1 << 31;
const SHELF_DRAW: u32 = 1 << 30;
const SHUFFLE_DRAW: u32 = 1 << 24;
const GROUP_DRAW: u32 = 1 << 23;
const DECADES_DRAW: u32 = 1 << 29;
const GENRES_DRAW: u32 = 1 << 28;
const VERSION_DRAW: u32 = 1 << 27;

/// The palette's icons by their word (`PickArt::Draw(icon as u32)`), indexed by discriminant.
const ICONS: [Icon; 5] = [
    Icon::Chevron,
    Icon::Queue,
    Icon::Person,
    Icon::Folder,
    Icon::Rows,
];
// the table is indexed by discriminant: keep it in declaration order
const _: () = {
    let mut i = 0;
    while i < ICONS.len() {
        assert!(ICONS[i] as usize == i);
        i += 1;
    }
};

/// The palette's picker: the results are the field body's to size, no `/` before the query. pxui builds only the rows inside
/// `limit` rows of the kit's height, so the limit must cover the body's 420 points.
const PALETTE: pxui::Picker = pxui::Picker::DEFAULT.slash(false).limit(24);
/// The palette's status where its results would be (searching, no matches, a query too long): 48 points over the empty results.
const PALETTE_STATUS: Label = TEXT_14.grow().h_px(48.0).color(SECONDARY);

const OVERLAY_TOP: Overlay = Overlay::DEFAULT.present(pxui::Presentation::Top);

const SEARCH_CLEAR: pxui::Button<'static> = pxui::Button::DEFAULT
    .size(Size::Px(44.0), Size::Px(44.0))
    .icon(icon_drawing(super::Icon::Clear))
    .icon_size(18.0)
    .look(&DIM_LOOKS)
    .name("Clear search");

fn line_at(paint: &mut pxui::Paint<'_>, rect: Rect, y: f32) {
    paint.fill(
        Rect::new(rect.x, y, rect.w, 1.0),
        Fill::new(Rgba::token(LINE)).fractional(),
    );
}

#[derive(Clone, Copy)]
enum PaletteEntry<'a> {
    Command(&'a Item),
    Hit(SearchHit, Option<FindGroup>),
    Version(usize, i64),
    Group(FindGroup),
    ShuffleAll,
    ShuffleDiscovery,
    Shelf,
    Continue(super::find::Listening, usize),
    Cells(bool),
    Suggestion(&'a crate::catalog::SearchSuggestion),
}

impl PaletteEntry<'_> {
    fn key(self) -> i64 {
        match self {
            Self::Hit(hit, _) => hit_key(hit),
            Self::Version(_, song) => song ^ (1 << 60),
            Self::Command(item) => item.key as i64,
            Self::Continue(listening, _) => listening.song ^ i64::MIN,
            Self::Group(group) => crate::hash(group) as i64,
            Self::Cells(genres) => {
                if genres {
                    -4
                } else {
                    -5
                }
            }
            Self::Suggestion(suggestion) => crate::hash(&suggestion.title) as i64,
            Self::ShuffleAll => -1,
            Self::ShuffleDiscovery => -2,
            Self::Shelf => -3,
        }
    }

    fn pick(self, query: Query, next: bool) -> Intent {
        match self {
            Self::Command(item) => Intent::ActivateCommand(item.key),
            Self::Version(_, song) => Intent::ContinueListening { song, seconds: 0.0 },
            Self::ShuffleAll => Intent::ShuffleAll,
            Self::ShuffleDiscovery => Intent::ShuffleDiscovery,
            Self::Shelf => Intent::CloseCommands,
            Self::Continue(listening, _) if next => Intent::PlayNext(listening.song),
            Self::Continue(listening, _) => Intent::ContinueListening {
                song: listening.song,
                seconds: listening.position,
            },
            Self::Cells(_) => Intent::CloseCommands,
            Self::Suggestion(suggestion) => Intent::CommandQuery(suggestion.query),
            Self::Group(group) => Intent::OpenFindGroup(query, group),
            Self::Hit(hit, group) => match (next, hit) {
                (false, SearchHit::Artist(index)) => Intent::SearchNavigate(Route::Artist(index)),
                (false, SearchHit::Release(index)) => Intent::SearchNavigate(Route::Album(index)),
                (false, SearchHit::List(route)) => Intent::SearchNavigate(route),
                _ => Intent::PlayFound {
                    hit: Some(hit),
                    group,
                    mode: if next {
                        SearchPlayMode::Next
                    } else {
                        SearchPlayMode::Play
                    },
                },
            },
        }
    }
}

fn palette_entries<'a>(
    state: &ShellState,
    catalog: &'a Catalog,
    player: &PlayerView<'_>,
    mut add: impl FnMut(PaletteEntry<'a>, &'a str),
) {
    let home = &catalog.discovery.find_home;
    if state.command_query.as_str().trim().is_empty() {
        let mut listening = state.listening.rows(catalog, player).peekable();
        if listening.peek().is_some() {
            for (i, (position, row)) in listening.enumerate() {
                add(
                    PaletteEntry::Continue(position, row),
                    if i == 0 { "Keep listening" } else { "" },
                );
            }
        } else if catalog
            .all
            .as_ref()
            .is_some_and(|group| !group.rows.is_empty())
        {
            add(PaletteEntry::ShuffleAll, "Start");
        }
        if !home.unplayed.is_empty() {
            add(PaletteEntry::Shelf, "Not played yet");
            add(PaletteEntry::ShuffleDiscovery, "");
        }
        if !home.decades.is_empty() {
            add(PaletteEntry::Cells(false), "Decades");
        }
        if !home.genres.is_empty() {
            add(PaletteEntry::Cells(true), "Genres");
        }
        for (i, &index) in home.added.iter().enumerate() {
            add(
                PaletteEntry::Hit(SearchHit::Release(index), None),
                if i == 0 { "Recently added" } else { "" },
            );
        }
    }
    if let Some(results) = state.command_results(catalog) {
        for (i, suggestion) in results.closest.iter().enumerate() {
            add(
                PaletteEntry::Suggestion(suggestion),
                if i == 0 { "Closest" } else { "" },
            );
        }
    }
    let mut group = "";
    if let Some(search) = state
        .command_results(catalog)
        .map(|results| &results.discovery)
        && (search.top.is_some() || GROUPS.iter().any(|group| group.len(search) != 0))
    {
        if let Some(hit) = search.top {
            add(PaletteEntry::Hit(hit, None), "Top result");
        }
        for kind in order(search) {
            let count = kind.len(search);
            let mut first = true;
            let mut visible = 0;
            for i in 0..count {
                let hit = kind.hit(search, i);
                if Some(hit) == search.top {
                    continue;
                }
                if visible == if kind == FindGroup::Lists { 3 } else { 5 } {
                    if kind != FindGroup::Lists {
                        add(PaletteEntry::Group(kind), "");
                    }
                    break;
                }
                let heading = if first {
                    if kind == FindGroup::Remixes {
                        search
                            .artist_intent
                            .and_then(|index| catalog.discovery.artists.get(index))
                            .map(|artist| artist.search_remixes_title.as_str())
                            .filter(|title| !title.is_empty())
                            .unwrap_or(kind.label())
                    } else {
                        kind.label()
                    }
                } else {
                    ""
                };
                add(PaletteEntry::Hit(hit, Some(kind)), heading);
                if let SearchHit::Song(row) = hit
                    && state.search_versions == Some(catalog.row(row).id)
                {
                    if let Some(versions) = catalog.discovery.versions.get(row) {
                        // shortcut: the palette shows the first eight versions, use the Versions menu for longer works.
                        for &version in versions.iter().filter(|&&other| other != row).take(8) {
                            add(PaletteEntry::Version(version, catalog.row(version).id), "");
                        }
                    }
                }
                first = false;
                visible += 1;
            }
        }
        for (i, &id) in search.named_releases.iter().take(5).enumerate() {
            add(
                PaletteEntry::Hit(SearchHit::Release(id), None),
                if i == 0 { "Other releases" } else { "" },
            );
        }
        for item in state
            .command_items(catalog)
            .iter()
            .filter(|item| matches!(item.action, Action::Command(_)))
        {
            add(
                PaletteEntry::Command(item),
                if item.group == group { "" } else { item.group },
            );
            group = item.group;
        }
    } else {
        for item in state.command_items(catalog) {
            add(
                PaletteEntry::Command(item),
                if item.group == group { "" } else { item.group },
            );
            group = item.group;
        }
    }
}

fn is_group_start(entry: Option<(PaletteEntry<'_>, &str)>) -> bool {
    entry.is_some_and(|(_, heading)| !heading.is_empty())
}

pub(super) fn palette_view(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    catalog: &Catalog,
    state: &ShellState,
    intent: &mut Option<Intent>,
) {
    let content = ui.content_rect();
    let (width, height) = (content.w, ui.view_size().height);
    let mut entries = [None; 64];
    let mut length = 0;
    palette_entries(state, catalog, player, |entry, group| {
        if let Some(slot) = entries.get_mut(length) {
            *slot = Some((entry, group));
            length += 1;
        }
    });
    let entries = &entries[..length];
    let top = (SEARCH_TOP - content.y).max(0.0);
    let card_height = (height - 2.0 * SEARCH_TOP).max(0.0);
    let card_width = (width - 64.0).clamp(0.0, 1080.0);
    let rect = Rect::new(
        content.x + (width - card_width) * 0.5,
        content.y + top,
        card_width,
        card_height,
    );
    let opening = state.search_plate.opening(ui, rect);
    // Move the scroller's viewport with the paper so its unscaled clip cannot cut off the left labels.
    let left = opening.map_or(rect.x, |motion| motion.bounds().x);
    let palette = Overlay::DEFAULT
        .at(pxui::Point::new(left, rect.y))
        .w_px(rect.w)
        .h_px(rect.h)
        .max_h_px(rect.h);
    let cover = |entry| {
        match entry {
            PaletteEntry::Command(item) => item.artwork,
            PaletteEntry::Hit(hit, _) => Hit::from(catalog, hit)?.artwork,
            PaletteEntry::ShuffleAll => catalog.all.as_ref()?.artwork_row,
            PaletteEntry::Continue(_, row) => Some(row),
            _ => None,
        }
        .filter(|&row| row < catalog.len())
        .map(|row| catalog.row(row))
    };
    let image = |index: usize| {
        let (entry, heading) = entries.get(index).copied().flatten()?;
        let row = cover(entry)?;
        player.artwork?.get(
            row.cover_art_id,
            row.cover_art_path?,
            if heading == "Top result" { 64.0 } else { 28.0 },
            None,
        )
    };
    let mut print = None;
    let modal = ui.popup("commands", &palette.name("Search and commands"), |ui| {
        let ink = ui.view_of("search-print", &crate::motion::always(), |ui| {
            let tab = state.command_editor_active.get() && ui.key_pressed(KeyCode::Tab, Mods::NONE);
            let shift_tab =
                state.command_editor_active.get() && ui.key_pressed(KeyCode::Tab, Mods::SHIFT);
            let fresh = state
                .command_results(catalog)
                .filter(|results| !results.query.as_str().trim().is_empty())
                .map_or(0, |results| {
                    state.command_replies.fresh(
                        results as *const Results as usize,
                        ui.now(),
                        entries
                            .first()
                            .copied()
                            .flatten()
                            .filter(|(_, group)| *group == "Top result")
                            .map(|(entry, _)| entry.key()),
                        entries
                            .iter()
                            .copied()
                            .flatten()
                            .map(|(entry, _)| entry.key()),
                    )
                });
            PICKER_FRESH.set(fresh);
            PICKER_PARTS.set(None);
            PICKER_CURRENT.set(None);
            PICKER_TAIL.set(None);
            PICKER_LENGTH.set(entries.len());
            PICKER_TOW.with_borrow_mut(|rows| rows.fill(None));
            PICKER_PLAY.set(None);
            PICKER_LEAD.set(match entries.first().copied().flatten() {
                Some((PaletteEntry::Hit(SearchHit::Song(_), _), "Top result")) => LeadKeys::Song,
                Some((PaletteEntry::Hit(SearchHit::Lyrics { .. }, _), "Top result")) => {
                    LeadKeys::Lyrics
                }
                Some((PaletteEntry::Hit(_, _), "Top result")) => LeadKeys::Collection,
                Some((PaletteEntry::ShuffleAll, _)) => LeadKeys::Shuffle,
                Some((PaletteEntry::Continue(..), _)) => LeadKeys::Continue,
                _ => LeadKeys::None,
            });
            columns::set(
                catalog,
                player,
                entries,
                card_width,
                state.search_versions,
                state
                    .command_results(catalog)
                    .map_or("", |found| found.discovery.top_caption.as_str()),
                catalog
                    .commands
                    .as_ref()
                    .filter(|found| found.query == state.command_query),
            );
            PICKER_SHELF_CURSOR.set(state.command_shelf_cursor.get());
            PICKER_OPENING.set(opening);
            let mut edited = None;
            let mut picked = Pick::None;
            let picker = ui.view_of("search-scene", &crate::motion::always(), |ui| {
                let r = ui.picker(
                    "palette",
                    SEARCH_PROMPT,
                    state.command_draft.text.as_str(),
                    &PALETTE.image(&image),
                    &mut |query, rows| {
                        if query != state.command_draft.text.as_str() || state.command_too_long {
                            return;
                        }
                        for (entry, heading) in entries.iter().copied().flatten() {
                            let (title, detail, icon) = match entry {
                                PaletteEntry::Command(item) => {
                                    (item.label.as_str(), item.hint.as_str(), item.icon)
                                }
                                PaletteEntry::Hit(hit, _) => {
                                    let Some(hit) = Hit::from(catalog, hit) else {
                                        continue;
                                    };
                                    (
                                        hit.title,
                                        hit.lyric.unwrap_or(hit.subtitle),
                                        if hit.kind == "Artist" {
                                            Icon::Person
                                        } else {
                                            Icon::Chevron
                                        },
                                    )
                                }
                                PaletteEntry::Version(row, _) => {
                                    let song = catalog.row(row);
                                    (song.title, "Also on", Icon::Chevron)
                                }
                                PaletteEntry::ShuffleAll => (
                                    "Shuffle everything",
                                    catalog.all.as_ref().map_or("", |all| all.count.as_str()),
                                    Icon::Chevron,
                                ),
                                PaletteEntry::ShuffleDiscovery => {
                                    ("Shuffle these", "", Icon::Chevron)
                                }
                                PaletteEntry::Shelf => ("Not played yet", "", Icon::Chevron),
                                PaletteEntry::Continue(_, row) => {
                                    let song = catalog.row(row);
                                    (
                                        song.title,
                                        catalog
                                            .song_credit_lines
                                            .get(row)
                                            .map_or(song.artist, |credit| credit.credit()),
                                        Icon::Chevron,
                                    )
                                }
                                PaletteEntry::Suggestion(suggestion) => (
                                    suggestion.title.as_str(),
                                    suggestion.count.as_str(),
                                    Icon::Chevron,
                                ),
                                PaletteEntry::Cells(genres) => {
                                    (if genres { "Genres" } else { "Decades" }, "", Icon::Rows)
                                }
                                PaletteEntry::Group(group) => (
                                    state
                                        .command_results(catalog)
                                        .map_or("Show all", |results| {
                                            &results.discovery.group_more[group as usize]
                                        }),
                                    "",
                                    Icon::Rows,
                                ),
                            };
                            let is_top =
                                matches!(heading, "Top result" | "Start" | "Keep listening");
                            let art = match entry {
                                PaletteEntry::Shelf => PickArt::Draw(SHELF_DRAW),
                                PaletteEntry::ShuffleDiscovery => PickArt::Draw(SHUFFLE_DRAW),
                                PaletteEntry::Group(_) => PickArt::Draw(GROUP_DRAW),
                                PaletteEntry::Cells(false) => PickArt::Draw(DECADES_DRAW),
                                PaletteEntry::Cells(true) => PickArt::Draw(GENRES_DRAW),
                                PaletteEntry::Version(..) => PickArt::Draw(VERSION_DRAW),
                                _ => cover(entry).map_or(
                                    PickArt::Draw(icon as u32 | if is_top { TOP_DRAW } else { 0 }),
                                    |row| {
                                        PickArt::Image(
                                            (row.cover_art_id & !TOP_IMAGE)
                                                | if is_top { TOP_IMAGE } else { 0 },
                                        )
                                    },
                                ),
                            };
                            rows.push(
                                pxui::PickRow::new(title)
                                    .detail(detail)
                                    .heading(heading)
                                    .art(art),
                            );
                        }
                    },
                );
                edited =
                    (r.query != state.command_draft.text.as_str()).then(|| Query::new(r.query));
                picked = r.pick;
            });
            ui.set_view(
                &picker,
                &super::find::SearchOpening::ink(opening, rect, 0.18, 0.7, 24.0, 2),
            );
            PICKER_OPENING.set(None);
            let options = columns::finish();
            if opening.is_none() && state.command_results(catalog).is_some() {
                PICKER_TOW.with_borrow(|parts| {
                    for (i, (part, entry)) in parts.iter().zip(entries).enumerate() {
                        if let (Some(part), Some((entry, heading))) = (part, entry) {
                            state.command_replies.record(
                                ui,
                                i,
                                entry.key(),
                                *part,
                                if *heading == "Top result" { 26.0 } else { 14.0 },
                            );
                        }
                    }
                });
            }
            // Editing in this frame always takes precedence over activating the previous reply.
            let query = edited;
            let mut current = 0;
            let mut drop_filter = false;
            let mut expand = None;
            let picker_parts = PICKER_PARTS.take();
            if let Some((field, list)) = picker_parts {
                current = ui.state(&field, 0).max(0) as usize;
                drop_filter = state.command_draft.text.as_str().is_empty()
                    && !state.command_query.as_str().trim().is_empty()
                    && ui.key_pressed_in(&field, KeyCode::Backspace, Mods::NONE);
                let forward = tab || ui.key_pressed_in(&field, KeyCode::Tab, Mods::NONE);
                let backward = shift_tab || ui.key_pressed_in(&field, KeyCode::Tab, Mods::SHIFT);
                if edited.is_none() && (forward || backward) {
                    let next = if forward {
                        ((current + 1)..entries.len()).find(|&index| is_group_start(entries[index]))
                    } else {
                        (0..current)
                            .rev()
                            .find(|&index| is_group_start(entries[index]))
                    };
                    if let Some(next) = next {
                        current = next;
                        ui.set_state(&field, current as i64);
                        ui.focus_box(&field);
                        ui.reveal(&list, current);
                        ui.request_frame();
                    }
                }
                if let Some((PaletteEntry::Hit(SearchHit::Song(row), _), _)) =
                    entries.get(current).copied().flatten()
                    && catalog
                        .discovery
                        .versions
                        .get(row)
                        .is_some_and(|versions| versions.len() > 1)
                {
                    let song = catalog.row(row).id;
                    let open = state.search_versions == Some(song);
                    let arrow = if open {
                        KeyCode::ArrowLeft
                    } else {
                        KeyCode::ArrowRight
                    };
                    if ui.key_pressed_in(&field, arrow, Mods::NONE) {
                        expand = Some(Intent::ExpandSearchVersions(song));
                    }
                }
                if let Some((entry @ (PaletteEntry::Shelf | PaletteEntry::Cells(_)), _)) =
                    entries.get(current).copied().flatten()
                {
                    let left = ui.key_pressed_in(&field, KeyCode::ArrowLeft, Mods::NONE);
                    let right = ui.key_pressed_in(&field, KeyCode::ArrowRight, Mods::NONE);
                    if left || right {
                        let home = &catalog.discovery.find_home;
                        let len = match entry {
                            PaletteEntry::Cells(true) => home.genres.len(),
                            PaletteEntry::Cells(false) => home.decades.len(),
                            _ => home.unplayed.len().min(5),
                        }
                        .max(1);
                        let i = (state.command_shelf_cursor.get() as isize
                            + if right { 1 } else { -1 })
                        .clamp(0, len as isize - 1);
                        state.command_shelf_cursor.set(i as usize);
                        ui.request_frame();
                    }
                } else {
                    state.command_shelf_cursor.set(0);
                }
                state.command_editor_active.set(ui.focused(&field));
            }
            PICKER_FRESH.set(0);
            let current_row = PICKER_CURRENT.take();
            let play = PICKER_PLAY.take();
            if let Some(query) = query {
                *intent = Some(query.map_or(Intent::CommandTooLong, |text| {
                    state.command_draft.intent(text, true)
                }));
            } else if drop_filter {
                *intent = Some(Intent::DropFindFilter { palette: true });
            } else if options.is_some() {
                *intent = options;
            } else if expand.is_some() {
                *intent = expand;
            } else if let Some(mode) = play
                && let Some((entry, _)) = entries.first().copied().flatten()
            {
                *intent = Some(match entry {
                    PaletteEntry::Hit(hit, group) => Intent::PlayFound {
                        hit: Some(hit),
                        group,
                        mode,
                    },
                    PaletteEntry::Continue(listening, _) if mode == SearchPlayMode::FromStart => {
                        Intent::ContinueListening {
                            song: listening.song,
                            seconds: 0.0,
                        }
                    }
                    _ => entry.pick(state.command_query, false),
                });
            } else if let Pick::Pick(index) = picked
                && !state.command_too_long
                && let Some((entry, heading)) = usize::try_from(index)
                    .ok()
                    .and_then(|index| entries.get(index).copied().flatten())
            {
                let next = [Mods::META, Mods::CTRL]
                    .into_iter()
                    .any(|mods| ui.key_pressed(KeyCode::Enter, mods));
                let more = ui.key_pressed(KeyCode::Enter, Mods::ALT);
                *intent = Some(
                    if more
                        && let Some(song) = match entry {
                            PaletteEntry::Hit(hit, _) => {
                                Hit::from(catalog, hit).and_then(|hit| hit.song)
                            }
                            PaletteEntry::Continue(_, row) => Some(row),
                            _ => None,
                        }
                    {
                        let rect = current_row.map_or(content, |row| ui.rect(&row));
                        Intent::SongMenu(
                            0,
                            catalog.row(song).id,
                            songs::NOW_MENU,
                            (rect.x + rect.w - 24.0, rect.y + rect.h),
                        )
                    } else if matches!(entry, PaletteEntry::Shelf) {
                        catalog
                            .discovery
                            .find_home
                            .unplayed
                            .get(state.command_shelf_cursor.get())
                            .map_or(Intent::CloseCommands, |&id| {
                                Intent::SearchNavigate(Route::Album(id))
                            })
                    } else if let PaletteEntry::Cells(genres) = entry {
                        let home = &catalog.discovery.find_home;
                        let cells = if genres { &home.genres } else { &home.decades };
                        cells
                            .get(state.command_shelf_cursor.get())
                            .map_or(Intent::CloseCommands, |cell| {
                                Intent::CommandQuery(cell.query)
                            })
                    } else {
                        entry.pick(state.command_query, next)
                    },
                );
                if let Some(Intent::SearchNavigate(route @ (Route::Artist(_) | Route::Album(_)))) =
                    *intent
                    && let Some((cover, title)) =
                        PICKER_TOW.with_borrow(|rows| rows.get(index as usize).copied().flatten())
                {
                    let font = if heading == "Top result" { 26.0 } else { 14.0 };
                    state.library_tow.capture(ui, route, &cover, &title, font);
                }
            } else if picked == Pick::Cancel {
                *intent = Some(Intent::CloseCommands);
            }
            if let Some(Intent::SearchNavigate(route @ (Route::Artist(_) | Route::Album(_)))) =
                *intent
            {
                state.search_plate.handoff(ui, route);
            }
            if let Some(opening) = opening {
                let left = if search_margin(card_width) > 0.0 {
                    182.0
                } else {
                    42.0
                };
                let print = ui.node(
                    "opening-field",
                    Node::row()
                        .w_px((card_width - left - 56.0).max(1.0))
                        .h_px(SEARCH_FIELD)
                        .align(Align::Center)
                        .at(left, 0.0),
                );
                ui.within(&print, &mut |ui| {
                    let text = state.command_draft.text.as_str();
                    let revision = (!text.is_empty()).then(crate::motion::always);
                    let view = ui.view_of("field-copy", &revision, |ui| {
                        ui.row(
                            Node::row().w(Size::Grow).h(Size::Grow).align(Align::Center),
                            |ui| {
                                ui.label(
                                    if text.is_empty() { SEARCH_PROMPT } else { text },
                                    if text.is_empty() {
                                        SEARCH_PLACEHOLDER
                                    } else {
                                        SEARCH_PLACEHOLDER.color(INK).weight(500)
                                    },
                                );
                            },
                        );
                    });
                    opening.field(ui, &view, left);
                });
                opening.opener_copy(ui);
            }
            if !state.command_query.as_str().is_empty() {
                let clear = ui.view_of("clear-query", &crate::motion::always(), |ui| {
                    if ui.button("clear", "", &SEARCH_CLEAR).clicked {
                        *intent = Some(Intent::CommandQuery(Query::default()));
                    }
                });
                ui.set_node_layout(
                    &clear,
                    &Node::row()
                        .w_px(44.0)
                        .h_px(44.0)
                        .at((card_width - 56.0).max(0.0), 10.0),
                );
                ui.set_view(
                    &clear,
                    &super::find::SearchOpening::ink(opening, rect, 0.3, 0.8, 0.0, 1),
                );
            }
            let band = ui.view_of("search-band", &crate::motion::always(), |ui| {
                let query = state.command_query;
                let wide = search_margin(card_width);
                let empty = query.as_str().trim().is_empty();
                ui.column(
                    Node::column().w_px(if wide > 0.0 { wide - 8.0 } else { 46.0 }),
                    |ui| {
                        ui.label(
                            if empty { "Recent" } else { "Filter" },
                            TEXT_13.color(SECONDARY),
                        );
                    },
                );
                if empty {
                    ui.row(
                        Node::row()
                            .w(Size::Grow)
                            .h(Size::Grow)
                            .gap(20.0)
                            .align(Align::Center),
                        |ui| {
                            super::find::recent_searches(ui, state, true, intent);
                        },
                    );
                } else {
                    super::find::search_chips(ui, catalog, query, |result| {
                        *intent = Some(result.map_or(Intent::CommandTooLong, Intent::CommandQuery));
                    });
                }
            });
            ui.set_node_layout(
                &band,
                &Node::row()
                    .w(Size::Grow)
                    .h_px(SEARCH_BAND)
                    .pad_x(24.0)
                    .align(Align::Center)
                    .gap(8.0)
                    .at(0.0, SEARCH_FIELD),
            );
            ui.set_view(
                &band,
                &super::find::SearchOpening::ink(opening, rect, 0.12, 0.6, 12.0, 1),
            );
            let rule = ui.view_of("search-rule", &0, |ui| {
                ui.node("ink", Node::DEFAULT.w(Size::Grow).h_px(1.0).look(LINE_FILL));
            });
            ui.set_node_layout(
                &rule,
                &Node::column()
                    .w(Size::Grow)
                    .h_px(1.0)
                    .at(0.0, SEARCH_HEADER - 1.0),
            );
            ui.set_view(
                &rule,
                &super::find::SearchOpening::ink(opening, rect, 0.05, 0.3, 0.0, 0),
            );
            let empty_facts = state.command_results(catalog).map_or("", |found| {
                if found.result_count == "Nothing found" {
                    found.discovery.empty_facts.as_str()
                } else {
                    ""
                }
            });
            if entries.is_empty() || state.command_too_long {
                let status = ui.node(
                    "status",
                    Node::column()
                        .w(Size::Grow)
                        .h_px(56.0)
                        .at(0.0, SEARCH_HEADER + 10.0)
                        .pad_x(24.0),
                );
                ui.within(&status, &mut |ui| {
                    ui.label(
                        if state.command_too_long {
                            "Search text is too long. Shorten it."
                        } else if state.command_results(catalog).is_some() {
                            "Nothing found"
                        } else {
                            "Searching…"
                        },
                        PALETTE_STATUS,
                    );
                    if !empty_facts.is_empty() {
                        ui.label(empty_facts, BODY_DIM.grow().lines(2).ellipsis());
                    }
                });
            }
            let footer = ui.view_of("search-footer", &crate::motion::always(), |ui| {
                let status = if state.command_query.as_str().trim().is_empty() {
                    catalog
                        .all
                        .as_ref()
                        .map_or("0 songs", |all| all.count.as_str())
                } else {
                    state
                        .command_results(catalog)
                        .map_or("", |results| results.result_count.as_str())
                };
                ui.row(
                    Node::row().w(Size::Grow).gap(4.0).align(Align::Center),
                    |ui| {
                        if state.command_query.as_str().trim().is_empty() {
                            ui.label(&catalog.song_count, FOOTNOTE);
                            ui.label("songs", FOOTNOTE);
                        } else {
                            ui.label(status, FOOTNOTE);
                        }
                        if let Some((_, list)) = picker_parts {
                            let rect = ui.rect(&list);
                            let tail = PICKER_TAIL.get().map(|tail| ui.rect(&tail));
                            if !entries.is_empty()
                                && tail.is_none_or(|tail| tail.y + tail.h > rect.y + rect.h + 1.0)
                            {
                                ui.label("· more below", FOOTNOTE);
                            }
                        }
                    },
                );
                if let Some((entry, _)) = entries.get(current).copied().flatten() {
                    let verb = match entry {
                        PaletteEntry::Hit(SearchHit::Song(_) | SearchHit::Lyrics { .. }, _)
                        | PaletteEntry::Version(..) => "↵ play",
                        PaletteEntry::ShuffleAll | PaletteEntry::ShuffleDiscovery => "↵ shuffle",
                        PaletteEntry::Continue(..) => "↵ continue",
                        PaletteEntry::Command(item)
                            if matches!(item.action, Action::Command(_)) =>
                        {
                            "↵ do it"
                        }
                        _ => "↵ open",
                    };
                    ui.label(verb, FOOTNOTE);
                    if matches!(entry, PaletteEntry::Hit(_, _) | PaletteEntry::Continue(..)) {
                        ui.label(
                            crate::commands::label("⌘↵ play next", "Ctrl+↵ play next"),
                            FOOTNOTE,
                        );
                        ui.label(crate::commands::label("⌥↵ more", "Alt+↵ more"), FOOTNOTE);
                    }
                    ui.label("⇥ next group", FOOTNOTE);
                }
                ui.label("esc close", FOOTNOTE);
            });
            ui.set_node_layout(
                &footer,
                &Node::row()
                    .w(Size::Grow)
                    .h_px(SEARCH_FOOTER)
                    .pad_x(24.0)
                    .align(Align::Center)
                    .gap(20.0),
            );
            ui.set_view(
                &footer,
                &super::find::SearchOpening::ink(opening, rect, 0.6, 0.95, 0.0, 3),
            );
            ui.canvas_over(&footer, |paint, rect| line_at(paint, rect, rect.y));
        });
        ui.set_node_layout(&ink, &Node::column().w(Size::Grow).h_px(card_height));
        print = Some(ink);
    });
    if modal.open {
        if let Some(ink) = print {
            state.search_plate.remember(modal.handle, ink);
        }
        ui.set_role(&modal.handle, Role::Dialog, pxui::A11yStates::MODAL);
        ui.style(&modal.handle, &BARE, State::default());
        let pose = opening.map_or(crate::motion::Pose::REST, |opening| opening.paper());
        #[cfg(debug_assertions)]
        crate::motion::name_reference_transform(
            "plate",
            &modal.handle,
            crate::motion::Pose { x: 0.0, ..pose },
        );
        ui.canvas(&modal.handle, move |paint, rect| {
            let paper = Rect::new(rect.x, rect.y + pose.y, rect.w * pose.sx, rect.h * pose.sy);
            paint.fill(paper, Fill::new(Rgba::token(PAPER)));
            if let Some(opening) = opening {
                let tint = opening.tint();
                if tint > 0 {
                    paint.fill(paper, Fill::new(Rgba::token(PANEL).alpha(tint)));
                }
                crate::icons::search(paint, opening.glass(), Rgba::token(SECONDARY));
            }
            paint.stroke(paper, Stroke::new(Rgba::token(LINE)));
        });
    } else if intent.is_none() {
        let lost_focus = ui.routed_input(None).is_ok_and(|input| {
            input
                .events()
                .any(|event| event.kind == pxui::Event::FOCUS_LOST)
        });
        if !lost_focus || ui.key_pressed(KeyCode::Escape, Mods::ANY) {
            *intent = Some(Intent::CloseCommands);
        }
    }
}

pub(super) fn shortcuts(
    ui: &mut Ui,
    inset: f32,
    opener: Option<Handle>,
    intent: &mut Option<Intent>,
) {
    use crate::commands::label;
    const ROWS: [(&str, &str); 16] = [
        ("Play / pause", "Space"),
        ("Seek 5 s · 30 s", label("← → · ⌥← ⌥→", "← → · Alt+← Alt+→")),
        ("Previous / next song", label("⇧← ⇧→", "Shift+← Shift+→")),
        ("Search and commands", label("⌘K or /", "Ctrl+K or /")),
        ("Shuffle · repeat", "S · R"),
        ("Now playing panel", "I"),
        ("Favorite current song", "F"),
        ("Back", label("⌘[", "Ctrl+[")),
        ("Show or hide the sidebar", label("⌃⌘S", "Ctrl+Shift+S")),
        ("Lyrics · full view", label("L · ⇧L", "L · Shift+L")),
        ("Lyrics text size", "− +"),
        ("Settings", label("⌘,", "Ctrl+,")),
        ("Move selection", "↑ ↓"),
        ("Play selected song", label("Return", "Enter")),
        ("Close panels", "Esc"),
        ("Volume", label("⌘↑ ⌘↓", "Ctrl+↑ Ctrl+↓")),
    ];
    let content = ui.content_rect();
    let card = (content.w - 32.0).clamp(0.0, 520.0);
    const KEY_LABEL: Label = Label::BODY.line_height(19.6).wrap_spaces();
    let room = (card - 64.0).max(2.0);
    let keys = ROWS
        .iter()
        .map(|(_, key)| ui.text_service().width(key, MONO_DIM, None).unwrap_or(0.0))
        .fold(0.0_f32, f32::max)
        .ceil()
        .min(room - 1.0);
    let copy_width = (room - keys).max(1.0);
    let heights = ROWS.map(|(label, _)| {
        ui.text_service()
            .measure(label, KEY_LABEL, Some(copy_width))
            .map_or(19.6, |m| m.height.max(19.6))
    });
    // Keep the extra volume binding below the prototype's fifteen visible rows.
    let body_height: f32 = 44.0 + 25.2 + 12.0 + heights[..15].iter().sum::<f32>() + 14.0 * 8.0;
    let top = ((content.w * 0.12).min(96.0).max(inset) - content.y).max(0.0);
    let card_height = body_height.min((content.h - top - 16.0).max(0.0));
    let shortcuts = OVERLAY_TOP
        .at(pxui::Point::new(0.0, top))
        .w_px(card.min(content.w))
        .max_h_px((content.h - top - 16.0).max(0.0));
    let origin = opener
        .map(|key| ui.rect(&key))
        .filter(|r| r.w > 0.0 && r.h > 0.0);
    super::action_menu::modal_scrim(ui);
    ui.popup_plate(&origin.map_or_else(pxui::PopupPlate::card_from_rest, pxui::PopupPlate::card));
    let modal = ui.modal("shortcuts", &shortcuts.name("Keyboard shortcuts"), |ui| {
        ui.column(Node::column().w(Size::Grow).h_px(card_height), |ui| {
            let scroll = ui.scroll_view("shortcuts", Node::DEFAULT.h(Size::Grow), |ui| {
                let body = ui.node(
                    "body",
                    Node::column()
                        .w(Size::Grow)
                        .h(Size::Fit)
                        .gap(12.0)
                        .pad_x(24.0)
                        .pad_y(22.0),
                );
                ui.within(&body, &mut |ui| {
                    ui.label("Keyboard", TEXT_18.grow().weight(500).color(INK));
                    ui.column(Node::column().w(Size::Grow).h(Size::Fit).gap(8.0), |ui| {
                        for (index, (label, key)) in ROWS.iter().enumerate() {
                            if index == 15 {
                                spacer(ui, "volume-gap", 14.0);
                            }
                            let row = ui.node(
                                Key::Id(index as i64),
                                Node::row().w(Size::Grow).h_px(heights[index]).gap(16.0),
                            );
                            ui.within(&row, &mut |ui| {
                                let node = ui.node(
                                    "label",
                                    Node::column()
                                        .w_px(copy_width)
                                        .h_px(heights[index])
                                        .role(Role::Label)
                                        .look(INK_TEXT),
                                );
                                ui.text_line_box(&node, label, KEY_LABEL, &[]).unwrap();
                                ui.label(key, MONO_DIM.w_px(keys));
                            });
                        }
                    });
                });
            });
            // The inner scroller has no frame in Swift. Its default one-point inset shifts every line down.
            let layout = ui.node_layout(&scroll).padding(Edges::ZERO);
            ui.set_node_layout(&scroll, &layout);
            ui.style(&scroll, &BARE, State::default());
        });
    });
    if !modal.open && intent.is_none() {
        *intent = Some(Intent::CloseShortcuts);
    }
}

#[cfg(test)]
mod tests;
