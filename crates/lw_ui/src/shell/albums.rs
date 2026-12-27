//! Cards use a 150-point adaptive minimum, 20-point column gap, square artwork and 28-point row
//! gap. The toolbar uses 30-point Artist/Year/Size controls, 8-point gaps, a fractional 1.5-point
//! selected border, 14-point bottom padding and one-point header clearance. Without a window inset
//! first artwork begins at y=172.6; preserve native control widths 52/47/44/100 and fractional row
//! stride. Explicit CoreText column widths remain fractional; intrinsic Text widths ceil to
//! physical pixels.
//!
use super::*;
use crate::browse::AlbumSort;

/// The album orders, by `Segment::id`.
const ALBUM_SORTS: [AlbumSort; 3] = [AlbumSort::Artist, AlbumSort::Year, AlbumSort::Size];
const SORTS: [pxui::Segment; 3] = [
    pxui::Segment::new("Artist").id(0),
    pxui::Segment::new("Year").id(1),
    pxui::Segment::new("Size").id(2),
];
/// Shuffle all: a fit key, its shuffle icon and caption secondary.
const SHUFFLE_ALL: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::KEY)
    .size(Size::Fit, Size::Px(30.0))
    .pad(Edges::new(10.0, 0.0, 10.0, 0.0))
    .gap(6.0)
    .icon(icon_drawing(Icon::Shuffle))
    .icon_size(16.0)
    .label(CAPTION)
    .look(&DIM_LOOKS);

pub(super) fn toolbar(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    intent: &mut Option<Intent>,
) {
    let row = ui.node("album-tools", Node::row().w(Size::Grow).h_px(30.0).gap(8.0));
    ui.within(&row, &mut |ui| {
        let sort = ui.segmented("album-sort", &SORTS, Some(state.album_sort as usize), &SORT);
        if (sort.response.changed || sort.response.clicked)
            && let Some(id) = sort.chosen_id
        {
            *intent = Some(Intent::SortAlbums(ALBUM_SORTS[id as usize]));
        }
        ui.node("flex", Node::DEFAULT.w(Size::Grow));
        let shuffle = ui.view_of("shuffle-all-key", &crate::motion::always(), |ui| {
            if ui
                .button(
                    "shuffle-all",
                    "Shuffle all",
                    &SHUFFLE_ALL.disabled(catalog.is_empty()),
                )
                .clicked
            {
                *intent = Some(Intent::ShuffleAll);
            }
        });
        ui.set_node_layout(&shuffle, &Node::row().w(Size::Fit).h_px(30.0));
        state.side_grid_views.borrow_mut().shuffle = Some(shuffle);
        if sidebar::cover_progress(ui, state).is_none() {
            ui.set_view(&shuffle, &pxui::ViewTransform::DEFAULT.offset(0.0, 0.0));
        }
    });
    spacer(ui, "album-tools-bottom", 13.0);
}

/// Paints an album's cover in `node`, `size` points square, or its title's initials when it has none.
pub(super) fn cover(
    ui: &mut Ui,
    node: &Handle,
    catalog: &Catalog,
    group: &crate::catalog::Collection,
    size: f32,
    images: Option<&crate::artwork::Images>,
) {
    cover_from(
        ui,
        node,
        (
            group.artwork_row.map(|index| catalog.row(index)),
            &group.title,
        ),
        size,
        images,
    );
}

pub(super) fn cover_from(
    ui: &mut Ui,
    node: &Handle,
    (row, title): (Option<crate::catalog::Row<'_>>, &str),
    size: f32,
    images: Option<&crate::artwork::Images>,
) {
    paint_artwork(ui, node, row, size, images);
    if row.and_then(|row| row.cover_art_path).is_some() {
        return;
    }
    let mut buffer = [0u8; 32];
    let text = initials(&mut buffer, title);
    let points = size * 0.3;
    ui.within(node, &mut |ui| {
        ui.column(
            Node::column()
                .w(Size::Grow)
                .h(Size::Grow)
                .justify(Justify::End)
                .padding(Edges::ZERO.l(size * 0.08).b(size * 0.08)),
            |ui| {
                ui.label(
                    text,
                    Label::BODY
                        .size(points)
                        .line_height(points)
                        // The initials occupy one line, independent of the previous card width.
                        .h_px(points)
                        .weight(500)
                        .tracking(TIGHT_3)
                        .lines(1)
                        .color(SECONDARY)
                        .role(Role::Unknown),
                );
            },
        );
    });
}

/// An album page's artwork and title, each its own view so the pressed card's can travel into it.
pub(super) fn landing(
    ui: &mut Ui,
    key: &'static str,
    layout: Node,
    mut content: impl FnMut(&mut Ui),
) -> Handle {
    let view = ui.view_of(key, &crate::motion::always(), |ui| content(ui));
    ui.set_node_layout(&view, &layout);
    view
}
pub(super) const TITLE_PLACE: Node = Node::column().w(Size::Grow).h(Size::Fit);

/// The first letters of a title's first two words, small words left out unless there is nothing else.
pub(super) fn initials<'a>(buffer: &'a mut [u8; 32], title: &str) -> &'a str {
    let words = || {
        title
            .split(|c: char| c.is_whitespace() || "-–—_/.,:;()[]\"“”'’!?&+".contains(c))
            .filter(|word| !word.is_empty())
    };
    let small = |word: &str| {
        ["the", "a", "an", "of", "and"]
            .iter()
            .any(|s| word.eq_ignore_ascii_case(s))
    };
    let all = words().all(small);
    let mut used = 0;
    for letter in words()
        .filter(|word| all || !small(word))
        .take(2)
        .filter_map(|word| word.chars().next())
        .flat_map(char::to_uppercase)
    {
        used += letter.encode_utf8(&mut buffer[used..]).len();
    }
    if used == 0 {
        used = "–".len();
        buffer[..used].copy_from_slice("–".as_bytes());
    }
    std::str::from_utf8(&buffer[..used]).unwrap_or("–")
}

/// An album's prepared credit on one line of `style`, `width` points wide, each artist a link; a tile (`ruled` and `year`) adds
/// the year. A ruled link has a quiet rule at rest. Measures its links, so it belongs in a retained view.
pub(super) fn byline(
    ui: &mut Ui,
    credit: &crate::catalog::credit_line::CreditLine,
    (year, ruled): (bool, bool),
    style: Label,
    width: f32,
    tow: &super::library_tow::Tow,
    intent: &mut Option<Intent>,
) {
    let text = if year { credit.text() } else { credit.credit() };
    let height = ui.resolve(&style).line_height();
    ui.stack(Node::stack().w(Size::Grow).h_px(height), |ui| {
        // a link that is the whole line says it already
        let whole = credit
            .links()
            .any(|(range, _)| range.start == 0 && range.end == text.len());
        let role = if whole { Role::Unknown } else { Role::Label };
        let copy = ui.node(
            "text",
            Node::column()
                .w(Size::Grow)
                .h_px(height)
                .role(role)
                .look(text_look(style)),
        );
        let mut lit = None;
        for (index, (range, artist)) in credit.links().enumerate() {
            let name = &text[range.clone()];
            let (x, size) = {
                let service = &mut ui.text_service();
                let mut measure = |text| service.measure(text, style, None).unwrap_or_default();
                let size = measure(name);
                let x = if range.start == 0 {
                    0.0
                } else {
                    measure(&text[..range.end]).width - size.width
                };
                (x, size)
            };
            if x >= width {
                break;
            }
            let shown = size.width.min(width - x);
            let key = pxui::Button::DEFAULT
                .size(Size::Px(shown), Size::Px(height))
                .pad(Edges::ZERO)
                .look(&BARE)
                .name(name);
            let link = ui.button_content(Key::Id(index as i64), &key, |_, _| {});
            ui.set_node_layout(
                &link.handle,
                &Node::row().w_px(shown).h_px(height).at(x, 0.0),
            );
            ui.set_role(&link.handle, Role::Link, pxui::A11yStates::ENABLED);
            let hovered = ui.hovered(&link.handle, false);
            if hovered {
                lit = Some(range.clone());
            }
            if ruled || hovered {
                let color = if hovered {
                    Rgba::token(INK)
                } else {
                    Rgba::token(SECONDARY).alpha(97)
                };
                let below = (size.baseline + 3.0).floor();
                ui.canvas(&link.handle, move |paint, rect| {
                    paint.fill(
                        Rect::new(rect.x, rect.y + below, rect.w, 1.0),
                        Fill::new(color),
                    )
                });
            }
            let route = Route::Artist(artist);
            tow.swipe_source_title(route, &link.handle);
            if link.clicked {
                tow.capture_title(ui, route, &link.handle, ui.resolve(&style).size());
                *intent = Some(Intent::Navigate(route));
            }
        }
        let span = lit.map(|range| {
            let mut span = pxui::TextSpan::new(range.start as u32, range.end as u32);
            span.flags = pxui::TextSpan::COLOR;
            span.color = Rgba::token(INK);
            span
        });
        let _ = ui.text_line_box(&copy, text, style, span.as_slice());
    });
}

/// Where the cards stand: lines of `columns` cards under the page's head.
#[derive(Clone, Copy)]
pub(super) struct Grid {
    columns: usize,
    lead: f32,
    /// From one card, and one line, to the next.
    step: (f32, f32),
    card: f32,
    /// The scroll place and height of the page.
    view: (f32, f32),
}
impl Grid {
    fn at(&self, place: usize) -> (f32, f32) {
        (
            (place % self.columns) as f32 * self.step.0,
            self.lead + (place / self.columns) as f32 * self.step.1,
        )
    }
    fn seen(&self, place: usize) -> bool {
        let y = self.at(place).1 - self.view.0;
        y + self.card > 0.0 && y < self.view.1
    }
    /// The first place in sight.
    fn first(&self) -> usize {
        ((self.view.0 - self.lead) / self.step.1).max(0.0) as usize * self.columns
    }

    fn visible(&self, count: usize) -> std::ops::Range<usize> {
        let last = ((self.view.0 + self.view.1 - self.lead) / self.step.1)
            .ceil()
            .max(0.0) as usize;
        self.first().min(count)..(last * self.columns).min(count)
    }

    fn keep_top(&mut self, before: Grid) {
        if before.view.0 > before.lead {
            let first = before.first();
            self.view.0 = before.view.0 + self.at(first).1 - before.at(first).1;
        }
    }
}

/// Both layouts stay fixed while the sidebar travels. Reversing uses the same endpoints.
#[derive(Clone, Copy)]
pub(super) struct GridSlide {
    open: Grid,
    closed: Grid,
}

impl GridSlide {
    fn end(&self, open: bool) -> Grid {
        if open { self.open } else { self.closed }
    }

    fn stays_in_row(&self, place: usize) -> bool {
        place / self.open.columns == place / self.closed.columns
    }

    fn card(&self, place: usize, open: bool, p: f32) -> (crate::motion::Pose, Rect) {
        use crate::motion::{Pose, window};
        let to = self.end(open);
        let from = self.end(!open);
        let (x, y) = to.at(place);
        let (a, b) = from.at(place);
        let rest = if open { p } else { 1.0 - p };
        let moving = from.seen(place) && self.stays_in_row(place);
        let scale = if moving {
            1.0 + ((from.card - 43.7) / (to.card - 43.7) - 1.0) * (1.0 - rest)
        } else {
            1.0
        };
        let pose = Pose {
            x: if moving { (a - x) * (1.0 - rest) } else { 0.0 },
            y: if moving {
                (b - from.view.0 - y + to.view.0) * (1.0 - rest)
            } else {
                0.0
            },
            sx: scale,
            sy: scale,
            opacity: if moving {
                1.0
            } else if from.seen(place) {
                window(rest, 0.0, 0.72)
            } else {
                window(rest, 0.72, 0.98)
            },
        };
        (
            pose,
            Rect::new(
                x + pose.x,
                y - to.view.0 + pose.y,
                (to.card - 43.7) * scale,
                to.card * scale,
            ),
        )
    }

    /// Cards that stay in a row have first use of their moving rectangle and its caption.
    fn visible_cards(&self, open: bool, p: f32, count: usize) -> ShelfCards {
        let from = self.end(!open);
        let to = self.end(open);
        let after = to.visible(count);
        let mut cards = ShelfCards::default();
        for gliding in [true, false] {
            for place in after.clone() {
                if gliding != (from.seen(place) && self.stays_in_row(place)) {
                    continue;
                }
                let (mut pose, rect) = self.card(place, open, p);
                if pose.opacity <= 0.0 || rect.y >= to.view.1 || rect.y + rect.h <= 0.0 {
                    continue;
                }
                let mut visible = rect;
                for (_, other, _, _) in cards.iter() {
                    visible = keep_clear(visible, *other);
                }
                let cropped = visible != rect;
                pose.opacity *=
                    crate::motion::window(visible.w * visible.h / (rect.w * rect.h), 0.1, 0.35);
                if pose.opacity > 0.0 {
                    cards.push((place, visible, pose, cropped));
                }
            }
        }
        cards
    }

    fn outgoing(&self, place: usize, open: bool, p: f32) -> (Rect, f32) {
        let from = self.end(!open);
        let (x, y) = from.at(place);
        let offset = (f32::from(!open) - p) * (sidebar::WIDTH + 1.0);
        let size = from.card - 43.7;
        let opacity = 1.0 - crate::motion::window(if open { p } else { 1.0 - p }, 0.0, 0.72);
        (Rect::new(x + offset, y - from.view.0, size, size), opacity)
    }
}

/// Keep the largest single piece of the cover outside the card already crossing in front of it.
fn keep_clear(card: Rect, other: Rect) -> Rect {
    let left = card.x.max(other.x);
    let top = card.y.max(other.y);
    let right = (card.x + card.w).min(other.x + other.w);
    let bottom = (card.y + card.h).min(other.y + other.h);
    if right <= left || bottom <= top {
        return card;
    }
    [
        Rect::new(card.x, card.y, left - card.x, card.h),
        Rect::new(right, card.y, card.x + card.w - right, card.h),
        Rect::new(card.x, card.y, card.w, top - card.y),
        Rect::new(card.x, bottom, card.w, card.y + card.h - bottom),
    ]
    .into_iter()
    .max_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)))
    .unwrap()
}

struct ShelfCards {
    cards: [(usize, Rect, crate::motion::Pose, bool); 256],
    count: usize,
}

/// Handles created in the two layouts. Motion updates their paint without rebuilding the gallery.
pub(super) struct ShelfViews {
    current: [(usize, Handle); 256],
    previous: [(usize, Handle); 256],
    n: usize,
    old: usize,
    shuffle: Option<Handle>,
}

impl Default for ShelfViews {
    fn default() -> Self {
        Self {
            current: [(0, Handle::default()); 256],
            previous: [(0, Handle::default()); 256],
            n: 0,
            old: 0,
            shuffle: None,
        }
    }
}

impl ShelfViews {
    fn record(&mut self, place: usize, handle: Handle, outgoing: bool) {
        let (slots, used) = if outgoing {
            (&mut self.previous, &mut self.old)
        } else {
            (&mut self.current, &mut self.n)
        };
        if let Some(slot) = slots.get_mut(*used) {
            *slot = (place, handle);
            *used += 1;
        }
    }
}

pub(super) fn shelf_paint(
    ui: &mut Ui,
    state: &ShellState,
    progress: Option<(bool, f32)>,
    viewport: Rect,
    count: usize,
) {
    let views = state.side_grid_views.borrow();
    if let Some(shuffle) = views.shuffle {
        let offset = progress.map_or(0.0, |(open, p)| {
            (f32::from(open) - p) * (sidebar::WIDTH + 1.0)
        });
        ui.set_view(&shuffle, &pxui::ViewTransform::DEFAULT.offset(offset, 0.0));
    }
    let (Some((open, progress)), Some(slide)) = (progress, state.side_grid_slide.get()) else {
        return;
    };
    let cards = slide.visible_cards(open, progress, count);
    let surface = |rect: Rect| {
        Rect::new(
            viewport.x + 32.0 + rect.x,
            viewport.y + rect.y,
            rect.w,
            rect.h,
        )
    };
    let empty = Rect::new(0.0, 0.0, 0.0, 0.0);
    for &(place, handle) in &views.current[..views.n] {
        let (pose, crop) = cards.pose(place);
        pose.apply(ui, &handle, (0.0, 0.0));
        ui.set_view(
            &handle,
            &pxui::ViewTransform::DEFAULT.clip(if pose.opacity <= 0.0 {
                Some(empty)
            } else {
                crop.map(surface)
            }),
        );
    }
    let old_offset = (f32::from(!open) - progress) * (sidebar::WIDTH + 1.0);
    for &(place, ghost) in &views.previous[..views.old] {
        let (rect, mut opacity) = slide.outgoing(place, open, progress);
        let mut visible = rect;
        if opacity > 0.0 {
            for (_, other, _, _) in cards.iter() {
                visible = keep_clear(visible, *other);
            }
            if visible.w * visible.h <= rect.w * rect.h * 0.04 {
                opacity = 0.0;
            }
        }
        ui.set_view(
            &ghost,
            &pxui::ViewTransform::DEFAULT
                .offset(old_offset, 0.0)
                .opacity(opacity)
                .clip(Some(surface(visible))),
        );
    }
}

fn outgoing_covers(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    player: &PlayerView<'_>,
    order: &[usize],
    slide: GridSlide,
    open: bool,
) {
    let from = slide.end(!open);
    let artwork = player.artwork.map_or(0, crate::artwork::Images::revision);
    let library = std::sync::Arc::as_ptr(&catalog.library) as usize;
    for place in from.visible(order.len()) {
        if slide.stays_in_row(place) && slide.end(open).seen(place) {
            continue;
        }
        let (rect, _) = slide.outgoing(place, open, f32::from(!open));
        let index = order[place];
        let revision = (artwork, library, rect.w.to_bits());
        let ghost = ui.view_of(Key::Id(index as i64), &revision, |ui| {
            let art = ui.node(
                "cover",
                Node::stack().w_px(rect.w).h_px(rect.h).look(PANEL_FILL),
            );
            cover(
                ui,
                &art,
                catalog,
                &catalog.albums[index],
                rect.w,
                player.artwork,
            );
        });
        ui.set_node_layout(
            &ghost,
            &Node::stack().w_px(rect.w).h_px(rect.h).at(rect.x, rect.y),
        );
        ui.paint_only_view(&ghost);
        state
            .side_grid_views
            .borrow_mut()
            .record(place, ghost, true);
    }
}
impl Default for ShelfCards {
    fn default() -> Self {
        Self {
            cards: [(
                0,
                Rect::new(0.0, 0.0, 0.0, 0.0),
                crate::motion::Pose::REST,
                false,
            ); 256],
            count: 0,
        }
    }
}
impl ShelfCards {
    fn iter(&self) -> impl Iterator<Item = &(usize, Rect, crate::motion::Pose, bool)> {
        self.cards[..self.count].iter()
    }

    fn push(&mut self, card: (usize, Rect, crate::motion::Pose, bool)) {
        if let Some(slot) = self.cards.get_mut(self.count) {
            *slot = card;
            self.count += 1;
        }
    }

    fn pose(&self, place: usize) -> (crate::motion::Pose, Option<Rect>) {
        self.iter().find(|(i, _, _, _)| *i == place).map_or(
            (
                crate::motion::Pose {
                    opacity: 0.0,
                    ..crate::motion::Pose::REST
                },
                None,
            ),
            |(_, clip, pose, cropped)| (*pose, cropped.then_some(*clip)),
        )
    }
}

/// The cards on their way: in with their page, or to their places in another order (`from` the one before).
#[derive(Clone, Copy)]
struct Scene {
    age: f32,
    from: Option<usize>,
    /// The side the cards come in from on a phone; 0 rises.
    side: f32,
}
impl Scene {
    /// The last card in sight has arrived.
    const END: f32 = crate::motion::ENTER.seconds + 15.0 * crate::motion::STAGGER;

    fn new(ui: &mut Ui, state: &ShellState, side: f32) -> Option<Self> {
        const DONE: i64 = i64::MIN;
        let [entry, order, from, clock] =
            ["scene-entry", "scene-order", "scene-from", "scene-clock"]
                .map(|key| ui.node(key, Node::column().w_px(0.0).h_px(0.0)));
        let sort = state.album_sort as i64;
        let was = ui.state(&order, sort);
        ui.set_state(&order, sort);
        let entered = ui.state(&entry, i64::MIN) != state.entry_revision as i64;
        if entered || was != sort {
            ui.set_state(&entry, state.entry_revision as i64);
            ui.set_state(&from, if entered { -1 } else { was });
            let start = if entered && state.restoring_library_page() {
                DONE
            } else {
                ui.now().to_bits() as i64
            };
            ui.set_state(&clock, start);
        }
        let start = ui.state(&clock, DONE);
        if start == DONE {
            return None;
        }
        let age = (ui.now() - f64::from_bits(start as u64)) as f32;
        // the frame that ends the scene still sets every card at rest
        if age >= Self::END || ui.tokens().reduced_motion {
            ui.set_state(&clock, DONE);
        } else {
            ui.request_frame();
        }
        Some(Self {
            age: if ui.tokens().reduced_motion {
                Self::END
            } else {
                age
            },
            from: usize::try_from(ui.state(&from, -1)).ok(),
            side,
        })
    }

    /// The pose of the card at `place`, which stood at `was` in the order before; `fresh` counts the ones that were not in sight.
    fn pose(
        &self,
        grid: &Grid,
        place: usize,
        was: Option<usize>,
        fresh: &mut usize,
    ) -> crate::motion::Pose {
        use crate::motion::{Pose, deal, inner, section};
        if !grid.seen(place) {
            return Pose::REST;
        }
        if self.from.is_none() {
            let index = place - grid.first().min(place);
            return if self.side == 0.0 {
                // after the heading and the tools
                section(self.age, index + 2)
            } else {
                inner(self.age, index, self.side)
            };
        }
        match was.filter(|&was| grid.seen(was)) {
            Some(was) => {
                let ((x, y), (to_x, to_y)) = (grid.at(was), grid.at(place));
                deal(self.age, 0, Some((x - to_x, y - to_y)))
            }
            None => {
                *fresh += 1;
                deal(self.age, *fresh - 1, None)
            }
        }
    }
}

pub(super) fn gallery(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    player: &PlayerView<'_>,
    viewport: Rect,
    intent: &mut Option<Intent>,
) {
    #[cfg(test)]
    tests::GALLERY_BUILDS.set(tests::GALLERY_BUILDS.get() + 1);
    let width = viewport.w;
    if catalog.all.is_some() && catalog.is_empty() {
        onboarding::empty_library(ui, catalog, state, width, intent);
        return;
    }
    let compact = ui.view_size().width < compact::BREAKPOINT;
    let row_revision = (
        player.artwork.map_or(0, crate::artwork::Images::revision),
        std::sync::Arc::as_ptr(&catalog.library) as usize,
        compact,
        width.to_bits(),
    );
    let scene = Scene::new(
        ui,
        state,
        if compact && state.library_inner {
            state.entry_side
        } else {
            0.0
        },
    );
    let groups = &catalog.albums;
    let order = &catalog.album_orders[state.album_sort as usize];
    let inset = if compact { 16.0 } else { 32.0 };
    // Swift's adaptive grid: 145-point columns 12 apart and rows 20 apart on a phone, 150 and 20 / 28 on the desktop
    let (gap, row_gap) = if compact { (12.0, 20.0) } else { (20.0, 28.0) };
    let available = (width - inset * 2.0).max(1.0);
    let columns = ((available + gap) / if compact { 157.0 } else { 170.0 })
        .floor()
        .max(1.0) as usize;
    let cell = (available - (columns - 1) as f32 * gap) / columns as f32;
    let card_height = cell + 43.7;
    let card_layout = Node::column().w_px(cell).h_px(card_height);
    let lead = if compact { 16.0 } else { 172.6 };
    let scrolled = ui.node("gallery-scroll", Node::column().w_px(0.0).h_px(0.0));
    let mut grid = Grid {
        columns,
        lead,
        step: (cell + gap, card_height + row_gap),
        card: card_height,
        view: (f32::from_bits(ui.state(&scrolled, 0) as u32), viewport.h),
    };
    let mut restore_scroll = None;
    let resize = if compact {
        None
    } else {
        let before = state.side_grid.get();
        sidebar::cover_progress(ui, state).and_then(|(open, _)| {
            let changed_layout = before.filter(|old| old.step != grid.step);
            let slide = state
                .side_grid_slide
                .get()
                .filter(|slide| {
                    let expected = slide.end(open);
                    expected.columns == grid.columns && expected.step == grid.step
                })
                .or_else(|| {
                    let before = changed_layout?;
                    grid.keep_top(before);
                    Some(if open {
                        GridSlide {
                            open: grid,
                            closed: before,
                        }
                    } else {
                        GridSlide {
                            open: before,
                            closed: grid,
                        }
                    })
                })?;
            if changed_layout.is_some() {
                grid.view.0 = slide.end(open).view.0;
                restore_scroll = Some(grid.view.0);
            }
            Some((slide, open))
        })
    };
    if !compact {
        let mut views = state.side_grid_views.borrow_mut();
        views.n = 0;
        views.old = 0;
        state.side_grid.set(Some(grid));
        state
            .side_grid_slide
            .set(resize.as_ref().map(|(slide, ..)| *slide));
    }
    let mut fresh = 0;
    const ARTWORK: Node = Node::stack().w(Size::Grow).margin(Edges::ZERO.b(8.0));
    let lines = groups.len().div_ceil(columns);
    let end_gap: f32 = if compact { 28.0 } else { 12.0 };
    // Move part of the gap above each row so the last card clears the viewport by end_gap.
    let before = if lines == 0 {
        0.0
    } else {
        (row_gap - end_gap).max(0.0)
    };
    let trail = if lines == 0 {
        end_gap
    } else {
        (end_gap - row_gap).max(0.0)
    };
    let stage = ui.node("gallery-stage", Node::stack().w(Size::Grow).h(Size::Grow));
    ui.within(&stage, &mut |ui| {
        if let Some((slide, open)) = &resize {
            let ghosts = ui.node(
                "outgoing-covers",
                Node::stack().w(Size::Grow).h(Size::Grow).at(inset, 0.0),
            );
            ui.within(&ghosts, &mut |ui| {
                outgoing_covers(ui, catalog, state, player, order, *slide, *open);
            });
        }
        let previous_list = (!compact).then(|| ui.box_of_key("groups")).flatten();
        let mut card_rows = 0..lines;
        let list = ui.section_list(
            "groups",
            &SectionList::new(lines)
                .row_h(card_height + row_gap)
                .lead(lead - before)
                .trail(trail)
                .overlay_scrollbar(),
            // a row is a line of cards
            &|line| line as i64,
            &mut |ui, part, _| match part {
                SectionPart::Leading => {
                    if !compact {
                        let entering = scene.is_some_and(|scene| scene.from.is_none());
                        let mut visible = grid;
                        if let Some(previous) = previous_list {
                            visible.view.0 =
                                restore_scroll.unwrap_or_else(|| ui.scroll(&previous).painted);
                        }
                        if entering || previous_list.is_some() {
                            // During entry and sidebar travel the extra rows need only their geometry.
                            let cards = visible.visible(order.len());
                            let extra = usize::from(!entering && resize.is_none());
                            card_rows = (cards.start / columns).saturating_sub(extra)
                                ..(cards.end.div_ceil(columns) + extra).min(lines);
                        }
                        let head = ui.view_of("gallery-head", &crate::motion::always(), |ui| {
                            header_view(ui, catalog, state, width, intent)
                        });
                        if let Some(scene) = scene.filter(|scene| scene.from.is_none()) {
                            crate::motion::section(scene.age, 0).apply(ui, &head, (0.0, 0.0));
                        }
                        spacer(ui, "gallery-top-gap", 22.0);
                    }
                }
                SectionPart::Header | SectionPart::Trailing => {}
                SectionPart::Row(line) => {
                    if !card_rows.contains(&line) {
                        return;
                    }
                    ui.id("gallery-inset", |ui| {
                        ui.row(
                            Node::row()
                                .w(Size::Grow)
                                .h_px(card_height + row_gap)
                                .padding(Edges::new(inset, before, inset, 0.0))
                                .gap(gap),
                            |ui| {
                                for (column, index) in order
                                    .iter()
                                    .copied()
                                    .skip(line * columns)
                                    .take(columns)
                                    .enumerate()
                                {
                                    state.prioritize_album_cover(catalog, index);
                                    let group = &groups[index];
                                    let visual =
                                        ui.view_of(Key::Id(index as i64), &row_revision, |ui| {
                                            #[cfg(test)]
                                            tests::CARD_BUILDS.set(tests::CARD_BUILDS.get() + 1);
                                            ui.retain_view_on_resize();
                                            let node = Node::column()
                                                .w(Size::Grow)
                                                .h(Size::Grow)
                                                .role(Role::Button)
                                                .padding(Edges::ZERO);
                                            let mut marks = None;
                                            let card = ui.pressable(
                                                "group",
                                                node,
                                                &PLAIN.look(&PAPER_LOOKS),
                                                |ui, press| {
                                                    ui.press_scale(press.pressed, PRESSED, |ui| {
                                                        // Keep the cover's texture run separate from the shared press view.
                                                        let art = ui.view_of(
                                                            "album-card-cover",
                                                            &row_revision,
                                                            |ui| {
                                                                let image = ui.node(
                                                                    "artwork",
                                                                    Node::stack()
                                                                        .w(Size::Grow)
                                                                        .h(Size::Grow)
                                                                        .look(PANEL_FILL),
                                                                );
                                                                cover(
                                                                    ui,
                                                                    &image,
                                                                    catalog,
                                                                    group,
                                                                    cell,
                                                                    player.artwork,
                                                                );
                                                                ui.a11y_name(
                                                                    &image,
                                                                    "Album artwork",
                                                                );
                                                            },
                                                        );
                                                        ui.set_node_layout(
                                                            &art,
                                                            &ARTWORK.h_px(cell),
                                                        );
                                                        let title = ui.label(
                                                            &group.title,
                                                            TEXT_14
                                                                .line_height(17.5)
                                                                .weight(500)
                                                                .grow()
                                                                .h_px(17.5)
                                                                .color(INK),
                                                        );
                                                        marks = Some((art, title));
                                                        // the phone names the artist alone; the desktop links it and adds the year
                                                        if compact {
                                                            ui.label(
                                                                catalog.album_credit_lines[index]
                                                                    .credit(),
                                                                CAPTION.grow(),
                                                            );
                                                        } else {
                                                            byline(
                                                                ui,
                                                                &catalog.album_credit_lines[index],
                                                                (true, true),
                                                                SUMMARY,
                                                                cell,
                                                                &state.library_tow,
                                                                intent,
                                                            );
                                                        }
                                                    })
                                                },
                                            );
                                            ui.a11y_name(&card.handle, &group.title);
                                            artist_page::context_menu(
                                                ui,
                                                &card,
                                                crate::Target::Album(index),
                                                intent,
                                            );
                                            if let Some((art, title)) = marks {
                                                state.library_tow.source(
                                                    Route::Album(index),
                                                    &art,
                                                    &title,
                                                );
                                            }
                                            // a press on an artist's name is the artist's
                                            if card.clicked && intent.is_none() {
                                                let route = Route::Album(index);
                                                if let Some((art, title)) = marks {
                                                    state
                                                        .library_tow
                                                        .capture(ui, route, &art, &title, 14.0);
                                                }
                                                *intent = Some(Intent::Navigate(route));
                                            }
                                        });
                                    ui.set_node_layout(&visual, &card_layout);
                                    if resize.is_some() {
                                        ui.set_state(&visual, 1);
                                        state.side_grid_views.borrow_mut().record(
                                            line * columns + column,
                                            visual,
                                            false,
                                        );
                                    } else if let Some(scene) = scene {
                                        let was = scene
                                            .from
                                            .map(|sort| catalog.album_places[sort][index]);
                                        scene
                                            .pose(&grid, line * columns + column, was, &mut fresh)
                                            .apply(ui, &visual, (0.0, 0.0));
                                    } else if ui.state(&visual, 0) != 0 {
                                        ui.set_state(&visual, 0);
                                        crate::motion::Pose::REST.apply(ui, &visual, (0.0, 0.0));
                                        ui.set_view(
                                            &visual,
                                            &pxui::ViewTransform::DEFAULT.clip(None),
                                        );
                                    }
                                }
                            },
                        );
                    });
                }
            },
        );
        let mut offset = ui.scroll(&list.handle).painted;
        if let Some(target) = restore_scroll.filter(|target| (*target - offset).abs() > 0.1) {
            ui.set_scroll_offset(&list.handle, target);
            ui.request_frame();
            offset = target;
        }
        ui.set_state(&scrolled, i64::from(offset.to_bits()));
        state.page_scroll.mount(ui, list.handle);
    });
}

#[cfg(test)]
#[path = "albums/reversal_tests.rs"]
mod reversal_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use pxui::{FrameIn, Platform};

    thread_local! {
        pub(super) static GALLERY_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        pub(super) static CARD_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    #[test]
    fn shelf_glides_in_row_and_crossfades_between_rows() {
        let before = Grid {
            columns: 4,
            lead: 172.6,
            step: (205.0, 256.7),
            card: 228.7,
            view: (0.0, 550.0),
        };
        let after = Grid {
            columns: 5,
            step: (170.0, 221.7),
            card: 193.7,
            ..before
        };
        let slide = GridSlide {
            open: before,
            closed: after,
        };
        let (card, bounds) = slide.card(4, false, 0.5);
        assert_eq!(bounds.x, 680.0);
        assert!((bounds.w - 150.0).abs() < 0.01);
        assert_eq!((card.x, card.y, card.sx), (0.0, 0.0, 1.0));
        assert!(card.opacity > 0.0 && card.opacity < 1.0);
        let (leaving, alpha) = slide.outgoing(4, false, 0.5);
        assert_eq!(
            (leaving.x, leaving.y, leaving.w),
            (116.0, before.at(4).1, 185.0)
        );
        assert!((alpha + card.opacity - 1.0).abs() < 0.01);
        let (gliding, bounds) = slide.card(1, false, 0.5);
        assert_eq!(bounds.x, 187.5);
        assert!((bounds.w - 167.5).abs() < 0.01);
        assert_eq!(gliding.opacity, 1.0);
        assert_eq!(slide.card(8, false, 0.3).0.opacity, 0.0);
        assert!(slide.card(8, false, 0.15).0.opacity > 0.0);
        let scrolled = Grid {
            view: (800.0, 550.0),
            ..before
        };
        let mut reflowed = after;
        reflowed.keep_top(scrolled);
        let top = scrolled.first();
        assert!(
            ((reflowed.at(top).1 - reflowed.view.0) - (scrolled.at(top).1 - scrolled.view.0)).abs()
                < 0.01
        );
        for shown in [true, false] {
            for step in 0..=20 {
                let cards = slide.visible_cards(shown, step as f32 / 20.0, 20);
                for (i, (_, a, _, _)) in cards.iter().enumerate() {
                    for (_, b, _, _) in cards.iter().skip(i + 1) {
                        assert!(
                            a.x + a.w <= b.x
                                || b.x + b.w <= a.x
                                || a.y + a.h <= b.y
                                || b.y + b.h <= a.y
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn shelf_changes_the_column_count_once_each_way() {
        mem_sys::set_peer(pxui::library_counter);
        let catalog = crate::tests::prepared(
            (0..40)
                .map(|id| lw_core::Song {
                    id: Some(id),
                    album: format!("Album {id:03}"),
                    ..Default::default()
                })
                .collect(),
        );
        let mut state = ShellState::default();
        state.apply(Intent::Navigate(Route::Albums));
        let mut player = PlayerView::default();
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.verify_views(false);
        ui.set_a11y(true);
        let draw = |ui: &mut Ui, player: &PlayerView<'_>, state: &ShellState, time| {
            crate::testing::frame(ui, &FrameIn::new(1440.0, 900.0).time(time), &mut |ui| {
                shell(ui, player, 0.0, &catalog, state, &mut None)
            })
            .unwrap();
            state.side_grid.get().unwrap().columns
        };
        draw(&mut ui, &player, &state, 0.0);
        assert_eq!(draw(&mut ui, &player, &state, 0.8), 4);
        let sidebar = state.pinned_shelf.get().unwrap();
        let shuffle_x = |ui: &Ui| {
            pxui::testing::find(ui, Role::Button, "Shuffle all")
                .unwrap()
                .x
        };
        let right = shuffle_x(&ui);
        state.preview_sidebar(11, 1.0, false);
        for time in [1.0, 1.06, 1.12] {
            assert_eq!(draw(&mut ui, &player, &state, time), 6);
            assert!((shuffle_x(&ui) - right).abs() < 0.5);
        }
        state.preview_sidebar(12, 1.13, false);
        for time in [1.13, 1.19, 1.25] {
            assert_eq!(draw(&mut ui, &player, &state, time), 4);
        }
        state.confirm_sidebar(12);
        player.settings.sidebar_hidden = false;
        assert_eq!(draw(&mut ui, &player, &state, 1.9), 4);
        for cycle in 0..4 {
            for (step, columns) in [(0.0, 6), (0.8, 4)] {
                let at = 2.0 + cycle as f64 * 2.0 + step;
                state.preview_sidebar(20 + 2 * cycle + u64::from(columns == 4), at, false);
                for elapsed in [0.0, 0.03, 0.06, 0.12, 0.18, 0.25, 0.56, 0.65] {
                    mem_sys::local_reset();
                    let builds = GALLERY_BUILDS.get();
                    let cards = CARD_BUILDS.get();
                    assert_eq!(draw(&mut ui, &player, &state, at + elapsed), columns);
                    if elapsed <= 0.25 {
                        assert_eq!(
                            GALLERY_BUILDS.get() - builds,
                            usize::from(elapsed == 0.0),
                            "gallery builds for {columns} columns at {elapsed} s"
                        );
                        assert!(
                            CARD_BUILDS.get() - cards <= columns * 3,
                            "the toggle builds only its three visible rows"
                        );
                    }
                    if cycle >= 2 {
                        assert_eq!(
                            mem_sys::local_alloc_count(),
                            0,
                            "{columns} columns at {elapsed} s"
                        );
                    }
                    let anchored = shuffle_x(&ui);
                    assert!(
                        (anchored - right).abs() < 0.5,
                        "{columns} columns at {elapsed} s: {anchored} vs {right}"
                    );
                    if elapsed == 0.65 {
                        assert_eq!(state.pinned_shelf.get().unwrap().box_key, sidebar.box_key);
                        let add = pxui::testing::find(&ui, Role::Button, "Add music or server");
                        assert_eq!(
                            add.is_some(),
                            columns == 4,
                            "only the open shelf has actions"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_new_order_sends_cards_in_sight_to_their_places_and_the_rest_rise() {
        let grid = Grid {
            columns: 4,
            lead: 172.6,
            step: (211.0, 262.7),
            card: 234.7,
            view: (300.0, 800.0),
        };
        assert_eq!(grid.first(), 0);
        let mut scene = Scene {
            age: 0.0,
            from: Some(0),
            side: 0.0,
        };
        let mut fresh = 0;
        let moved = scene.pose(&grid, 5, Some(2), &mut fresh);
        assert_eq!((moved.x, moved.opacity), (211.0, 1.0));
        assert!((moved.y + 262.7).abs() < 0.001, "{moved:?}");
        // out of sight before: it rises, one beat after the last one
        let rises = scene.pose(&grid, 6, Some(400), &mut fresh);
        assert_eq!(
            (rises.x, rises.y, rises.opacity, fresh),
            (0.0, 10.0, 0.0, 1)
        );
        assert_eq!(
            scene.pose(&grid, 400, Some(6), &mut fresh),
            crate::motion::Pose::REST
        );
        scene.age = Scene::END;
        for was in [Some(2), Some(400)] {
            assert_eq!(
                scene.pose(&grid, 5, was, &mut fresh),
                crate::motion::Pose::REST
            );
        }
    }

    #[test]
    fn a_sort_moves_its_cards_without_allocating_and_then_rests() {
        mem_sys::set_peer(pxui::library_counter);
        let catalog = crate::tests::prepared(
            (0..200)
                .map(|id| lw_core::Song {
                    id: Some(id),
                    artist: format!("Artist {id:03}"),
                    album: format!("Album {id:03}"),
                    release_year: Some(1800 + id * 37 % 200),
                    file_size: Some(id * 91 % 200),
                    ..Default::default()
                })
                .collect(),
        );
        let mut state = ShellState::default();
        state.apply(Intent::Navigate(Route::Albums));
        let player = PlayerView::default();
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        let mut frame = FrameIn::new(1440.0, 872.0);
        for cycle in 0..8 {
            for sort in ALBUM_SORTS {
                state.apply(Intent::SortAlbums(sort));
                for tick in 0..60 {
                    frame.wire.time += 1.0 / 60.0;
                    mem_sys::local_reset();
                    crate::testing::frame(&mut ui, &frame, &mut |ui| {
                        shell(ui, &player, 0.0, &catalog, &state, &mut None)
                    })
                    .unwrap();
                    // the first frame lays out the new order
                    if cycle >= 3 && tick > 0 {
                        assert_eq!(mem_sys::local_alloc_count(), 0, "{sort:?} frame {tick}");
                    }
                }
                let drawn = ui.draw_revision();
                frame.wire.time += 1.0;
                crate::testing::frame(&mut ui, &frame, &mut |ui| {
                    shell(ui, &player, 0.0, &catalog, &state, &mut None)
                })
                .unwrap();
                assert_eq!(
                    ui.draw_revision(),
                    drawn,
                    "the cards rest once they are there"
                );
            }
        }
    }

    #[test]
    fn desktop_gallery_builds_only_visible_cards_on_entry() {
        let catalog = crate::tests::prepared(
            (0..100)
                .map(|id| lw_core::Song {
                    id: Some(id),
                    artist: "North Quartet".into(),
                    album: format!("Record {id:02}"),
                    ..Default::default()
                })
                .collect(),
        );
        let mut state = ShellState::default();
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        ui.verify_views(false);
        state.apply(Intent::Navigate(Route::Albums));
        let draw = |ui: &mut Ui, time| {
            crate::testing::frame(
                ui,
                &FrameIn::new(1440.0, 872.0).time(time),
                &mut |ui| shell(ui, &PlayerView::default(), 0.0, &catalog, &state, &mut None),
            )
            .unwrap();
        };
        let before = CARD_BUILDS.get();
        draw(&mut ui, 0.0);
        let visible = state.side_grid.get().unwrap().visible(catalog.albums.len());
        assert_eq!(CARD_BUILDS.get() - before, visible.len());
        assert!(pxui::testing::find(&ui, Role::Button, "Record 00").is_some());
        draw(&mut ui, 0.25);
        assert_eq!(CARD_BUILDS.get() - before, visible.len());
    }

    #[test]
    fn returning_to_the_gallery_keeps_cards_visible_and_still_allows_sort_motion() {
        let mut state = ShellState::default();
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        state.apply(Intent::Navigate(Route::Albums));
        state.apply(Intent::Navigate(Route::Album(0)));
        state.apply(Intent::Back);
        assert_eq!(state.route, Route::Albums);
        let mut frame = |state: &ShellState, t: f64| {
            let mut scene = None;
            crate::testing::frame(&mut ui, &FrameIn::new(390.0, 844.0).time(t), &mut |ui| {
                scene = Scene::new(ui, state, 0.0);
            })
            .unwrap();
            scene
        };
        assert!(frame(&state, 1.0).is_none());
        let before = state.album_sort as usize;
        state.apply(Intent::SortAlbums(crate::browse::AlbumSort::Year));
        assert_eq!(frame(&state, 1.1).unwrap().from, Some(before));
    }

    #[test]
    fn an_opened_card_travels_into_its_page_and_other_ways_in_do_not() {
        let catalog = crate::tests::prepared(vec![lw_core::Song {
            id: Some(1),
            artist: "Alice".into(),
            album: "Night".into(),
            ..Default::default()
        }]);
        let player = PlayerView::default();
        for (width, height) in [(1440.0, 872.0), (390.0, 844.0)] {
            for pressed in [true, false] {
                let mut state = ShellState::default();
                state.apply(Intent::Navigate(Route::Albums));
                let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
                ui.set_a11y(true);
                let mut frame = FrameIn::new(width, height);
                let mut step = |ui: &mut Ui, state: &ShellState, seconds: f64| {
                    frame.wire.time += seconds;
                    let mut intent = None;
                    crate::testing::frame(ui, &frame, &mut |ui| {
                        shell(ui, &player, 0.0, &catalog, state, &mut intent)
                    })
                    .unwrap();
                    intent
                };
                for _ in 0..90 {
                    step(&mut ui, &state, 1.0 / 60.0);
                }
                let mut open = Some(Intent::Navigate(Route::Album(0)));
                if pressed {
                    let id = ui
                        .a11y_nodes()
                        .iter()
                        .find(|node| node.is_role(Role::Button) && ui.a11y_name_of(node) == "Night")
                        .unwrap()
                        .id;
                    ui.inject_a11y(&[pxui::A11yAction {
                        id,
                        action_code: 1,
                        ..Default::default()
                    }]);
                    assert_eq!(step(&mut ui, &state, 1.0 / 60.0), open);
                }
                state.apply(open.take().unwrap());
                // The live controls rise as a whole even below the leading header's clip.
                for _ in 0..15 {
                    step(&mut ui, &state, 1.0 / 60.0);
                }
                let mut play = ui.a11y_nodes().iter().filter(|node| {
                    node.is_role(Role::Button)
                        && ui.a11y_name_of(node) == "Play"
                        && node.rect.y < 0.75 * height
                });
                let button = play.next().expect("album play key");
                assert!(play.next().is_none(), "one album play key");
                assert_eq!(button.rect.h, 52.0, "{width} wide");
                let id = button.id;
                ui.inject_a11y(&[pxui::A11yAction {
                    id,
                    action_code: 1,
                    ..Default::default()
                }]);
                assert_eq!(step(&mut ui, &state, 1.0 / 60.0), Some(Intent::PlayRow(0)));
                // Past the page's own entrance, inside the longer travel.
                for _ in 16..35 {
                    step(&mut ui, &state, 1.0 / 60.0);
                }
                let drawn = ui.draw_revision();
                step(&mut ui, &state, 1.0 / 60.0);
                assert_eq!(ui.draw_revision() != drawn, pressed, "{width} wide");
                for _ in 0..30 {
                    step(&mut ui, &state, 1.0 / 60.0);
                }
                let drawn = ui.draw_revision();
                step(&mut ui, &state, 1.0 / 60.0);
                assert_eq!(ui.draw_revision(), drawn, "{width} wide, at rest");
            }
        }
    }

    #[test]
    fn missing_covers_show_the_titles_initials() {
        for (title, letters) in [
            ("Remote Tulips / Water", "RT"),
            ("The End of the Night", "EN"),
            ("The The", "TT"),
            ("élan", "É"),
            ("(…)", "…"),
            ("", "–"),
        ] {
            assert_eq!(initials(&mut [0; 32], title), letters, "{title}");
        }
    }

    #[test]
    fn album_heading_and_toolbar_scroll_with_virtual_cards_without_warm_allocations() {
        mem_sys::set_peer(pxui::library_counter);
        let catalog = crate::tests::prepared(
            (0..10_000)
                .map(|id| lw_core::Song {
                    id: Some(id),
                    title: format!("Track {id}"),
                    artist: "Artist".into(),
                    album: format!("Album {id:05}"),
                    ..Default::default()
                })
                .collect(),
        );
        let mut state = ShellState::default();
        state.apply(Intent::Navigate(Route::Albums));
        let player = PlayerView::default();
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let mut frame = FrameIn::new(1440.0, 872.0).reduced_motion(true);
        for _ in 0..3 {
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                shell(ui, &player, 0.0, &catalog, &state, &mut None)
            })
            .unwrap();
        }
        let list = ui
            .a11y_nodes()
            .iter()
            .find(|node| node.is_role(Role::List) && node.rect.x >= 232.0 && node.rect.w > 500.0)
            .unwrap();
        assert_eq!(
            (list.rect.x, list.rect.y, list.rect.w, list.rect.h),
            (232.0, 0.0, 888.0, 800.0)
        );
        let id = list.id;
        for cycle in 0..10 {
            mem_sys::local_reset();
            for delta in [200.0, -200.0] {
                ui.inject_a11y(&[pxui::A11yAction {
                    id,
                    action_code: 8,
                    payload: delta,
                    ..Default::default()
                }]);
                frame.wire.time += 0.1;
                crate::testing::frame(&mut ui, &frame, &mut |ui| {
                    shell(ui, &player, 0.0, &catalog, &state, &mut None)
                })
                .unwrap();
                let offset = if delta > 0.0 { 200.0 } else { 0.0 };
                let title = ui
                    .a11y_nodes()
                    .iter()
                    .find(|node| {
                        node.is_role(Role::Label)
                            && ui.a11y_name_of(node) == "Albums"
                            && node.rect.x >= 232.0
                    })
                    .unwrap();
                assert!(
                    (title.rect.y - 28.0 + offset).abs() < 0.001,
                    "scrolling page title: {:?}",
                    title.rect
                );
                let sort = ui
                    .a11y_nodes()
                    .iter()
                    .find(|node| node.is_role(Role::Radio) && ui.a11y_name_of(node) == "Year")
                    .unwrap();
                assert!(
                    (sort.rect.y - 105.6 + offset).abs() < 0.001,
                    "toolbar must scroll out: {:?}",
                    sort.rect
                );
                let art = ui
                    .a11y_nodes()
                    .iter()
                    .find(|node| ui.a11y_name_of(node) == "Album artwork")
                    .unwrap();
                assert!(
                    (art.rect.y - 172.6 + offset).abs() < 0.001,
                    "cards share the same scroll offset: {:?}",
                    art.rect
                );
                let drawn = ui
                    .a11y_nodes()
                    .iter()
                    .filter(|node| ui.a11y_name_of(node) == "Album artwork")
                    .count();
                assert!(
                    (8..40).contains(&drawn),
                    "only visible cards plus overscan: {drawn}"
                );
            }
            if cycle >= 3 {
                assert_eq!(
                    mem_sys::local_alloc_count(),
                    0,
                    "warm 10,000-album page/header/card scrolling"
                );
            }
        }
        for (delta, visible) in [(2400.0, "Album 00036"), (-2400.0, "Album 00000")] {
            ui.inject_a11y(&[pxui::A11yAction {
                id,
                action_code: 8,
                payload: delta,
                ..Default::default()
            }]);
            frame.wire.time += 0.1;
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                shell(ui, &player, 0.0, &catalog, &state, &mut None)
            })
            .unwrap();
            assert!(
                ui.a11y_nodes().iter().any(|node| {
                    node.is_role(Role::Button)
                        && node.states & pxui::A11yStates::VISIBLE.bits() != 0
                        && ui.a11y_name_of(node) == visible
                }),
                "the jump shows {visible} on its first frame"
            );
        }
    }

    #[test]
    fn the_virtual_album_gallery_ends_at_the_same_inset_as_the_last_card() {
        let catalog = crate::tests::prepared(
            (0..40)
                .map(|id| lw_core::Song {
                    id: Some(id),
                    artist: "Artist".into(),
                    album: format!("Album {id:02}"),
                    ..Default::default()
                })
                .collect(),
        );
        for (width, height, end_gap) in [(1440.0, 900.0, 12.0), (390.0, 844.0, 28.0)] {
            let mut state = ShellState::default();
            state.apply(Intent::Navigate(Route::Albums));
            let mut ui = crate::test_ui(Platform::Apple, Some(18), &[crate::FONT, crate::MONO]);
            ui.set_a11y(true);
            let draw = |ui: &mut Ui, time| {
                crate::testing::frame(
                    ui,
                    &FrameIn::new(width, height).time(time).reduced_motion(true),
                    &mut |ui| shell(ui, &PlayerView::default(), 0.0, &catalog, &state, &mut None),
                )
                .unwrap();
            };
            draw(&mut ui, 0.0);
            draw(&mut ui, 0.1);
            let listing = ui
                .a11y_nodes()
                .iter()
                .find(|node| {
                    node.is_role(Role::List)
                        && node.rect.w >= width - if width > 620.0 { 560.0 } else { 1.0 }
                })
                .unwrap();
            let bottom = listing.rect.y + listing.rect.h;
            ui.inject_a11y(&[pxui::A11yAction {
                id: listing.id,
                action_code: 8,
                payload: 100_000.0,
                ..Default::default()
            }]);
            draw(&mut ui, 0.2);
            draw(&mut ui, 0.4);
            let last = pxui::testing::find(&ui, Role::Button, "Album 39").unwrap();
            let gap = bottom - last.y - last.h;
            assert!(
                (gap - end_gap).abs() < 0.2,
                "{width} pt: {gap} pt bottom gap"
            );
        }
    }

    #[test]
    fn album_toolbar_positions_sorts_routes_and_reuses_warm_frames() {
        mem_sys::set_peer(pxui::library_counter);
        let catalog = crate::tests::prepared(vec![
            lw_core::Song {
                id: Some(1),
                artist: "Alice".into(),
                album: "B".into(),
                release_year: Some(2019),
                file_size: Some(300),
                ..Default::default()
            },
            lw_core::Song {
                id: Some(2),
                artist: "The Bee".into(),
                album: "A".into(),
                release_year: Some(2022),
                file_size: Some(100),
                ..Default::default()
            },
            lw_core::Song {
                id: Some(3),
                artist: "Cedar".into(),
                album: "C".into(),
                file_size: Some(200),
                ..Default::default()
            },
        ]);
        let mut state = ShellState::default();
        state.apply(Intent::Navigate(Route::Albums));
        let generation = state.entry_revision;
        let player = PlayerView::default();
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let mut frame = FrameIn::new(1440.0, 872.0).reduced_motion(true);
        let find = |ui: &Ui, name: &str| {
            *ui.a11y_nodes()
                .iter()
                .find(|node| {
                    (node.is_role(Role::Button)
                        || node.is_role(Role::Radio)
                        || node.is_role(Role::Link))
                        && ui.a11y_name_of(node) == name
                })
                .unwrap()
        };
        for _ in 0..3 {
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                shell(ui, &player, 0.0, &catalog, &state, &mut None)
            })
            .unwrap();
        }
        let mut right = 256.0;
        for (name, expected_width) in [("Artist", 52.0), ("Year", 47.0), ("Size", 44.0)] {
            let button = find(&ui, name);
            assert!(
                (button.rect.x - right - 8.0).abs() < 0.001,
                "8-point gap and 32-point content inset: {name} {:?}",
                button.rect
            );
            assert!(
                (button.rect.y - 105.6).abs() < 0.001 && button.rect.h == 30.0,
                "{name} {:?}",
                button.rect
            );
            assert!(
                (button.rect.w - expected_width).abs() < 0.001,
                "native SwiftUI control width {name}: {:?}",
                button.rect
            );
            right = button.rect.x + button.rect.w;
        }
        let shuffle = find(&ui, "Shuffle all");
        assert!(
            (shuffle.rect.w - 100.0).abs() < 0.001,
            "native SwiftUI shuffle width: {:?}",
            shuffle.rect
        );
        assert!((shuffle.rect.x + shuffle.rect.w - 1088.0).abs() < 0.001);
        let art = ui
            .a11y_nodes()
            .iter()
            .find(|node| ui.a11y_name_of(node) == "Album artwork")
            .unwrap()
            .rect;
        assert!(
            (art.y - 172.6).abs() < 0.001,
            "toolbar plus header bottom line/gap: {art:?}"
        );
        assert!(
            !ui.a11y_nodes()
                .iter()
                .any(|node| ui.a11y_name_of(node) == "Refresh library")
        );
        for cycle in 0..10 {
            mem_sys::local_reset();
            for scale in [1.0, 2.0] {
                frame.wire.scale = scale;
                crate::testing::frame(&mut ui, &frame, &mut |ui| {
                    shell(ui, &player, 0.0, &catalog, &state, &mut None)
                })
                .unwrap();
                let widths = if scale == 1.0 {
                    [52.0, 47.0, 44.0]
                } else {
                    [52.0, 46.5, 44.0]
                };
                let xs = if scale == 1.0 {
                    [264.0, 324.0, 379.0]
                } else {
                    [264.0, 324.0, 378.5]
                };
                for (index, name) in ["Artist", "Year", "Size"].into_iter().enumerate() {
                    let rect = find(&ui, name).rect;
                    assert!(
                        (rect.x - xs[index]).abs() < 0.001
                            && (rect.w - widths[index]).abs() < 0.001,
                        "native SwiftUI at {scale}x: {name} {rect:?}"
                    );
                }
                for (name, sort, order) in [
                    ("Artist", AlbumSort::Artist, ["B", "A", "C"]),
                    ("Year", AlbumSort::Year, ["A", "B", "C"]),
                    ("Size", AlbumSort::Size, ["B", "C", "A"]),
                ] {
                    ui.inject_a11y(&[pxui::A11yAction {
                        id: find(&ui, name).id,
                        action_code: 1,
                        ..Default::default()
                    }]);
                    frame.wire.time += 0.1;
                    let mut intent = None;
                    crate::testing::frame(&mut ui, &frame, &mut |ui| {
                        shell(ui, &player, 0.0, &catalog, &state, &mut intent)
                    })
                    .unwrap();
                    assert_eq!(intent, Some(Intent::SortAlbums(sort)));
                    assert!(state.apply(intent.unwrap()));
                    crate::testing::frame(&mut ui, &frame, &mut |ui| {
                        shell(ui, &player, 0.0, &catalog, &state, &mut None)
                    })
                    .unwrap();
                    assert_ne!(find(&ui, name).states & pxui::A11yStates::CHECKED.bits(), 0);
                    assert!(
                        find(&ui, order[0]).rect.x < find(&ui, order[1]).rect.x
                            && find(&ui, order[1]).rect.x < find(&ui, order[2]).rect.x
                    );
                    assert_eq!(
                        state.entry_revision, generation,
                        "sorting must not restart page entrances"
                    );
                }
                ui.inject_a11y(&[pxui::A11yAction {
                    id: find(&ui, "Shuffle all").id,
                    action_code: 1,
                    ..Default::default()
                }]);
                let mut intent = None;
                crate::testing::frame(&mut ui, &frame, &mut |ui| {
                    shell(ui, &player, 0.0, &catalog, &state, &mut intent)
                })
                .unwrap();
                assert_eq!(intent, Some(Intent::ShuffleAll));
                ui.inject_a11y(&[pxui::A11yAction {
                    id: find(&ui, "The Bee").id,
                    action_code: 1,
                    ..Default::default()
                }]);
                frame.wire.time += 0.1;
                let mut intent = None;
                crate::testing::frame(&mut ui, &frame, &mut |ui| {
                    shell(ui, &player, 0.0, &catalog, &state, &mut intent)
                })
                .unwrap();
                assert!(
                    matches!(intent, Some(Intent::Navigate(Route::Artist(index)))
                        if catalog.library.artists[index].title == "The Bee"),
                    "an artist's name on a card opens the artist: {intent:?}"
                );
            }
            if cycle >= 3 {
                assert_eq!(
                    mem_sys::local_alloc_count(),
                    0,
                    "warm album toolbar sorting/navigation"
                );
            }
        }
        state.apply(Intent::Navigate(Route::Songs));
        state.apply(Intent::Navigate(Route::Albums));
        assert_eq!(
            state.album_sort,
            AlbumSort::Size,
            "the root's album sort survives navigation"
        );
    }
}
