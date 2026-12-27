//! The pressed name and cover keep their position across a change of library route.
use super::*;
use crate::motion::{
    Glide, Pose, REDUCED, TOW, TowTrack, beat, mix, reduced, tow, tow_name, window,
};
use std::cell::{Cell, RefCell};

#[derive(Clone, Copy)]
struct Departure {
    route: Route,
    at: f64,
    from: [Rect; 2],
    handles: [Option<Handle>; 2],
    font: f32,
    reopening: bool,
    previous_artist: Option<(f32, f32)>,
}

#[derive(Clone, Copy)]
struct Landing {
    handles: [Handle; 2],
    font: f32,
    style: Label,
}

#[derive(Clone, Copy)]
struct Pair {
    start: Departure,
    finish: Landing,
    into: [Rect; 2],
    tracks: TowTrack,
    at: f64,
    closing: bool,
    interrupted: bool,
    swipe_x: Option<f32>,
}

#[derive(Clone, Copy)]
pub(super) enum Follower {
    Home,
    HomeDetail,
    Heading,
    Note(usize),
    Row(usize),
    AlbumKeys,
    ArtistKeys(i64),
    ArtistBody(usize),
}
impl Follower {
    fn artist_delay(self, phone: bool, cover: bool) -> usize {
        let title_only = usize::from(!cover);
        match self {
            Self::ArtistKeys(_) => 3 + title_only,
            Self::ArtistBody(index) => {
                2 + ((if phone { 1 } else { 2 }) + title_only + index).min(14)
            }
            _ => unreachable!("only artist controls and rows have an artist delay"),
        }
    }

    fn slot(self) -> usize {
        match self {
            Self::Home => 0,
            Self::HomeDetail => 1,
            Self::Heading => 2,
            Self::Note(index) => 3 + index.min(4),
            Self::AlbumKeys => 7,
            Self::ArtistKeys(_) => 8,
            Self::Row(index) | Self::ArtistBody(index) => 8 + index,
        }
    }
}

type DetailParts = [[Option<(i64, Follower)>; 8]; 5];

// A follower's delay doubles as its track number. Only reversals need stored curves.
type FollowerTracks = [Glide; 17];

fn redirect_followers(tracks: Option<FollowerTracks>, age: f32, opening: bool) -> FollowerTracks {
    let (timing, end) = if opening {
        (TOW, 1.0)
    } else {
        (TOW.quicker(0.86), 0.0)
    };
    std::array::from_fn(|i| {
        let (track, elapsed) = tracks.as_ref().map_or_else(
            || {
                (
                    Glide::new(TOW, 0.0, None, 1.0),
                    age - i as f32 * crate::motion::STAGGER,
                )
            },
            |tracks| (tracks[i], age),
        );
        track.take_over(elapsed, timing, end)
    })
}

#[derive(Clone, Copy)]
struct LeavingAlbumKeys {
    album: usize,
    bounds: Rect,
    viewport: Rect,
    pose: Pose,
}

#[derive(Default)]
pub(super) struct Tow {
    departure: Cell<Option<Departure>>,
    destination: Cell<Option<Landing>>,
    landing: Cell<Option<[Rect; 2]>>,
    button_bar: Cell<Option<(Handle, Option<f32>)>>,
    pair: Cell<Option<Pair>>,
    follower_tracks: Cell<Option<FollowerTracks>>,
    back: Cell<bool>,
    return_to: Cell<Option<[Option<Handle>; 2]>>,
    swipe_preview: Cell<bool>,
    follower_page: Cell<Option<Route>>,
    leaving_detail: RefCell<DetailParts>,
    leaving_album_keys: Cell<Option<LeavingAlbumKeys>>,
    followers: RefCell<DetailParts>,
}

impl Tow {
    pub(super) fn capture(&self, ui: &Ui, route: Route, cover: &Handle, title: &Handle, font: f32) {
        self.begin(ui, route, [Some(*cover), Some(*title)], font);
    }

    pub(super) fn capture_title(&self, ui: &Ui, route: Route, title: &Handle, font: f32) {
        self.begin(ui, route, [None, Some(*title)], font);
    }

    fn begin(&self, ui: &Ui, route: Route, handles: [Option<Handle>; 2], font: f32) {
        let from = handles.map(|handle| handle.map_or_default(|handle| ui.rect(&handle)));
        if has_extent(from, handles[0].is_some()) {
            let at = ui.now();
            let repeat = self.pair.get().filter(|pair| {
                pair.start.route == route
                    && pair.closing
                    && (at - pair.at) < f64::from(pair.tracks.duration())
            });
            let start = if let Some(pair) = repeat {
                self.destination.set(Some(pair.finish));
                self.landing.set(Some(pair.into));
                Departure {
                    at,
                    reopening: true,
                    ..pair.start
                }
            } else {
                self.pair.set(None);
                self.follower_tracks.set(None);
                self.destination.set(None);
                self.landing.set(None);
                self.return_to.set(None);
                Departure {
                    route,
                    at,
                    from,
                    handles,
                    font,
                    reopening: false,
                    previous_artist: None,
                }
            };
            self.departure.set(Some(start));
            self.back.set(false);
            self.button_bar.set(None);
            self.followers.borrow_mut().as_flattened_mut().fill(None);
        }
    }

    pub(super) fn protect_previous_artist(&self, height: f32, right: f32) {
        if let Some(mut start) = self.departure.get() {
            start.previous_artist = Some((height, right));
            self.departure.set(Some(start));
        }
    }

    pub(super) fn back(&self, route: Route) {
        if self
            .pair
            .get()
            .is_some_and(|pair| pair.start.route == route && !pair.closing)
        {
            self.return_to.set(None);
            self.back.set(true);
        }
    }

    pub(super) fn source(&self, route: Route, cover: &Handle, title: &Handle) {
        if self
            .pair
            .get()
            .is_some_and(|pair| pair.start.route == route && (self.back.get() || pair.closing))
        {
            self.return_to.set(Some([Some(*cover), Some(*title)]));
        }
    }

    pub(super) fn swipe_source_title(&self, route: Route, title: &Handle) {
        if self.swipe_preview.get()
            && self
                .pair
                .get()
                .is_some_and(|pair| pair.start.route == route && pair.start.handles[0].is_none())
            && self.return_to.get().is_none()
        {
            self.return_to.set(Some([None, Some(*title)]));
        }
    }

    fn source_views(&self, ui: &Ui, pair: Pair) -> [Option<Handle>; 2] {
        self.return_to
            .get()
            .unwrap_or(pair.start.handles)
            .map(|handle| handle.and_then(|h| ui.box_of_key(Key::Resolved(h.box_key))))
    }

    fn source_bounds(&self, ui: &Ui, pair: Pair) -> [Rect; 2] {
        self.source_views(ui, pair)
            .map(|view| view.map_or_default(|view| ui.local_rect(&view)))
    }

    pub(super) fn is_swipe_preview(&self) -> bool {
        self.swipe_preview.get()
    }

    pub(super) fn swipe_origin(&self, preview: &Self, build: impl FnOnce()) {
        preview.pair.set(self.pair.get());
        preview.back.set(true);
        preview.swipe_preview.set(true);
        build();
        if let Some(source) = preview.return_to.get() {
            self.return_to.set(Some(source));
        }
    }

    pub(super) fn release_swipe(&self, ui: &Ui, route: Route, clip: Rect, offset: f32) {
        if ui.tokens().reduced_motion {
            return;
        }
        let Some(mut pair) = self
            .pair
            .get()
            .filter(|p| p.start.route == route && !p.closing)
        else {
            return;
        };
        let cover = pair.start.handles[0].is_some();
        let from = self.source_bounds(ui, pair);
        let into = pair.finish.handles.map(|h| ui.local_rect(&h));
        if !has_extent(from, cover)
            || !has_extent(into, true)
            || !from.iter().any(|r| shown(*r, clip))
            || !into.iter().any(|r| shown(*r, clip))
        {
            return;
        }
        pair.start.from = from;
        pair.into = into;
        pair.tracks = TowTrack::close_from_swipe(from, into, cover);
        pair.at = ui.now();
        pair.closing = true;
        pair.interrupted = false;
        pair.swipe_x = Some(offset);
        self.departure.set(None);
        self.destination.set(None);
        self.landing.set(None);
        self.button_bar.set(None);
        self.followers.borrow_mut().as_flattened_mut().fill(None);
        self.pair.set(Some(pair));
    }

    pub(super) fn catch_swipe(&self, ui: &mut Ui) {
        if let Some(mut pair) = self.pair.get().filter(|p| p.swipe_x.is_some()) {
            for handle in pair.finish.handles {
                Pose::REST.apply(ui, &handle, (0.0, 0.0));
            }
            pair.closing = false;
            pair.swipe_x = None;
            pair.at = f64::NEG_INFINITY;
            self.pair.set(Some(pair));
        }
    }

    pub(super) fn swiping_back(&self) -> bool {
        self.pair.get().is_some_and(|p| p.swipe_x.is_some())
    }

    pub(super) fn hollow(&self, ui: &mut Ui, page: &Handle, pose: Pose, departing: Option<Route>) {
        if ui.tokens().reduced_motion {
            return;
        }
        let origin = ui.local_rect(page);
        if origin.w <= 0.0 || origin.h <= 0.0 {
            return;
        }
        let Some(marks) = (if departing.is_none() {
            self.pair.get().and_then(|pair| {
                let elapsed = (ui.now() - pair.at) as f32;
                if pair.closing && elapsed >= pair.tracks.duration() {
                    return None;
                }
                let marks = self.source_bounds(ui, pair);
                has_extent(marks, pair.start.handles[0].is_some()).then_some(marks)
            })
        } else {
            self.departure
                .get()
                .filter(|start| {
                    ui.now() - start.at < f64::from(TOW.seconds + crate::motion::STAGGER)
                })
                .map(|start| start.from)
        }) else {
            return;
        };
        for (i, mark) in marks.into_iter().enumerate() {
            if i == 1
                && departing == Some(Route::Find)
                && compact(ui)
                && self.departure.get().is_some_and(|start| start.reopening)
            {
                // On an interrupted return the old result title moves under the travelling title.
                continue;
            }
            let x = mark.x + pose.x;
            let y = mark.y + pose.y;
            let x0 = x.max(origin.x);
            let y0 = y.max(origin.y);
            let x1 = (x + mark.w).min(origin.x + origin.w);
            let y1 = (y + mark.h).min(origin.y + origin.h);
            if x1 > x0 && y1 > y0 {
                ui.node(
                    if i == 0 {
                        "vacant-cover"
                    } else {
                        "vacant-title"
                    },
                    Node::stack()
                        .w_px(x1 - x0)
                        .h_px(y1 - y0)
                        .at(x0 - origin.x, y0 - origin.y)
                        .look(PAPER_FILL),
                );
            }
        }
    }

    pub(super) fn land(
        &self,
        ui: &mut Ui,
        route: Route,
        cover: &Handle,
        title: &Handle,
        (font, style): (f32, Label),
    ) {
        if self
            .departure
            .get()
            .is_some_and(|start| start.route == route)
        {
            if self
                .departure
                .get()
                .is_some_and(|start| start.handles[0].is_none())
            {
                let note = if compact(ui) && matches!(route, Route::Artist(_)) {
                    1
                } else {
                    3
                };
                self.follow(route, Follower::Note(note), cover);
            }
            self.destination.set(Some(Landing {
                handles: [*cover, *title],
                font,
                style,
            }));
        }
    }

    /// Register a retained element once, so it can move without rebuilding its contents.
    pub(super) fn follow(&self, route: Route, part: Follower, view: &Handle) -> bool {
        let arriving = self.arriving(route);
        let keep = match route {
            Route::Artist(_) => matches!(part, Follower::ArtistKeys(_) | Follower::ArtistBody(_)),
            Route::Album(_) => matches!(
                part,
                Follower::AlbumKeys | Follower::Note(_) | Follower::Row(_)
            ),
            _ => false,
        };
        if (!arriving && !keep)
            || matches!(part, Follower::Row(index) if index > 15)
            || matches!(part, Follower::ArtistBody(index) if index >= 32)
        {
            return false;
        }
        let mut followers = self.followers.borrow_mut();
        let slots = followers.as_flattened_mut();
        if self.follower_page.replace(Some(route)) != Some(route) {
            slots.fill(None);
        }
        slots[part.slot()] = Some((view.box_key, part));
        arriving
    }

    pub(super) fn remember_phone_detail(&self, route: Route) {
        let mut leaving = self.leaving_detail.borrow_mut();
        if self.follower_page.get() == Some(route) {
            *leaving = *self.followers.borrow();
        } else {
            leaving.as_flattened_mut().fill(None);
        }
    }

    pub(super) fn leave_phone_detail(
        &self,
        ui: &mut Ui,
        route: Route,
        viewport: &Handle,
        sheet_x: f32,
        progress: f32,
    ) {
        if !matches!(route, Route::Artist(_) | Route::Album(_)) || ui.tokens().reduced_motion {
            return;
        }
        let pair = self.pair.get().filter(|pair| pair.start.route == route);
        let way = pair.map_or(66.0, |pair| {
            (pair.start.from[1].y - pair.into[1].y).clamp(0.0, ui.view_size().height * 0.75) + 40.0
        });
        let carried = self.follower_tracks.get();
        for &(key, part) in self.leaving_detail.borrow().as_flattened().iter().flatten() {
            let artist = matches!(part, Follower::ArtistKeys(_) | Follower::ArtistBody(_));
            if !artist
                && !matches!(
                    (route, part),
                    (
                        Route::Album(_),
                        Follower::Note(_) | Follower::AlbumKeys | Follower::Row(_)
                    )
                )
            {
                continue;
            }
            let Some(view) = ui.box_of_key(Key::Resolved(key)) else {
                continue;
            };
            let p = pair.filter(|_| artist).map_or(progress, |pair| {
                let delay = part.artist_delay(true, pair.start.handles[0].is_some());
                let age = (ui.now() - pair.at) as f32;
                carried.as_ref().map_or_else(
                    || {
                        if pair.closing {
                            progress
                        } else {
                            TOW.progress(age, delay as f32 * crate::motion::STAGGER)
                        }
                    },
                    |tracks| tracks[delay].at(age).place,
                )
            });
            let pose = Pose {
                y: (way
                    - if matches!(part, Follower::Note(_)) {
                        40.0
                    } else {
                        0.0
                    })
                    * (1.0 - p),
                opacity: if matches!(part, Follower::Note(_)) {
                    1.0
                } else {
                    window(p, 0.3, 0.8)
                },
                ..Pose::REST
            };
            if let (Route::Album(album), Follower::AlbumKeys) = (route, part) {
                // The keys move out of the list's lead-in while it is kept for paint.
                let bounds = ui.local_rect(&view);
                let viewport = ui.local_rect(viewport);
                let visible = Rect::new(bounds.x + sheet_x, bounds.y + pose.y, bounds.w, bounds.h);
                if pose.opacity > 0.0 && shown(visible, viewport) {
                    self.leaving_album_keys.set(Some(LeavingAlbumKeys {
                        album,
                        bounds,
                        viewport,
                        pose: Pose { x: sheet_x, ..pose },
                    }));
                }
                Pose {
                    opacity: 0.0,
                    ..Pose::REST
                }
                .apply(ui, &view, (0.0, 0.0));
                continue;
            }
            Self::part_pose(ui, part, &view, pose);
            #[cfg(debug_assertions)]
            if matches!(part, Follower::ArtistKeys(_)) {
                crate::motion::name_reference_transform(
                    "leaving-artist-keys",
                    &view,
                    Pose { x: sheet_x, ..pose },
                );
            }
        }
    }

    fn part_pose(ui: &mut Ui, part: Follower, view: &Handle, pose: Pose) -> bool {
        let placement = if let Follower::ArtistKeys(paper) = part
            && let Some(paper) = ui.box_of_key(Key::Resolved(paper))
        {
            // Fade the buttons and their lettering together against the page paper.
            ui.set_view(
                &paper,
                &pxui::ViewTransform::DEFAULT.opacity(1.0 - pose.opacity),
            );
            Pose {
                opacity: 1.0,
                ..pose
            }
        } else {
            pose
        };
        placement.apply(ui, view, (0.0, 0.0))
    }

    pub(super) fn arriving(&self, route: Route) -> bool {
        self.departure
            .get()
            .is_some_and(|start| start.route == route)
    }

    pub(super) fn floating_album_keys(&self, ui: &Ui, route: Route) -> bool {
        !ui.tokens().reduced_motion
            && self.departure.get().is_some_and(|start| {
                start.route == route
                    && TOW.progress(
                        (ui.now() - start.at) as f32,
                        beat(if compact(ui) { 5 } else { 4 }),
                    ) < 1.0
            })
    }

    pub(super) fn album_keys(&self, handle: Handle, desktop_width: Option<f32>) {
        self.button_bar.set(Some((handle, desktop_width)));
    }

    pub(super) fn tick(
        &self,
        ui: &mut Ui,
        state: &ShellState,
        root: &Handle,
        catalog: &Catalog,
        player: &PlayerView<'_>,
        intent: &mut Option<Intent>,
    ) {
        if let Some(keys) = self.leaving_album_keys.take() {
            keys.draw(ui, root, catalog, player);
        }
        let route = state.route;
        if self.back.get()
            && let Some(mut pair) = self.pair.get()
            && route != pair.start.route
        {
            self.back.set(false);
            self.departure.set(None);
            self.destination.set(None);
            self.landing.set(None);
            self.followers.borrow_mut().as_flattened_mut().fill(None);
            if ui.tokens().reduced_motion {
                self.pair.set(None);
                return;
            }
            let age = (ui.now() - pair.at) as f32;
            pair.interrupted = age < pair.tracks.duration();
            if !pair.interrupted {
                pair.into = pair.finish.handles.map(|h| ui.local_rect(&h));
                pair.tracks = TowTrack::close();
            } else {
                pair.tracks = pair.tracks.redirect(age, false);
            }
            if matches!(pair.start.route, Route::Artist(_)) {
                self.follower_tracks.set(Some(redirect_followers(
                    self.follower_tracks.get(),
                    age,
                    false,
                )));
            }
            pair.at = ui.now();
            pair.closing = true;
            self.pair.set(Some(pair));
        }
        if let Some(mut pair) = self.pair.get().filter(|pair| pair.closing)
            && let Some(start) = self.departure.get().filter(|start| start.route == route)
        {
            let age = (start.at - pair.at) as f32;
            pair.tracks = pair.tracks.redirect(age, true);
            if let Some(tracks) = self.follower_tracks.get() {
                self.follower_tracks
                    .set(Some(redirect_followers(Some(tracks), age, true)));
            }
            pair.at = start.at;
            pair.closing = false;
            pair.swipe_x = None;
            self.pair.set(Some(pair));
        }
        if let Some(mut pair) = self.pair.get().filter(|pair| pair.closing) {
            let age = (ui.now() - pair.at) as f32;
            if age >= pair.tracks.duration() {
                #[cfg(debug_assertions)]
                for (name, view) in ["landed-cover", "landed-title"]
                    .into_iter()
                    .zip(self.source_views(ui, pair))
                {
                    if let Some(view) = view {
                        crate::motion::name_reference_pose(name, &view, 1.0);
                    }
                }
                self.pair.set(None);
            } else {
                let measured = self.source_bounds(ui, pair);
                let cover = pair.start.handles[0].is_some();
                let from = if has_extent(measured, cover) {
                    measured
                } else if pair.swipe_x.is_some() || pair.interrupted && age < 0.05 {
                    pair.start.from
                } else {
                    measured
                };
                let viewport = ui.rect(root);
                if has_extent(from, cover)
                    && has_extent(pair.into, true)
                    && (shown(from[0], viewport) || shown(from[1], viewport))
                    && (pair.swipe_x.is_some()
                        || shown(pair.into[0], viewport)
                        || shown(pair.into[1], viewport))
                {
                    pair.start.from = from;
                    self.pair.set(Some(pair));
                    self.draw_pair(ui, pair, root, catalog, player);
                } else if age < 0.05 {
                    // A virtual row may not have geometry until its first restored layout.
                    ui.request_frame();
                } else {
                    self.pair.set(None);
                }
            }
            return;
        }
        let Some(departure) = self.departure.get() else {
            return;
        };
        let clear = |keep_artist: bool| {
            self.departure.set(None);
            self.destination.set(None);
            self.landing.set(None);
            self.button_bar.set(None);
            if !keep_artist {
                self.followers.borrow_mut().as_flattened_mut().fill(None);
            }
        };
        let Some(destination) = self.destination.get() else {
            return;
        };
        if departure.route != route {
            clear(false);
            return;
        }
        let age = (ui.now() - departure.at) as f32;
        let end = if ui.tokens().reduced_motion {
            REDUCED
        } else {
            TOW.seconds + 16.0 * crate::motion::STAGGER
        };
        let to = self
            .landing
            .get()
            .unwrap_or_else(|| destination.handles.map(|handle| ui.local_rect(&handle)));
        let live = |ui: &Ui, key| ui.box_of_key(Key::Resolved(key));
        if age >= end {
            for handle in destination.handles {
                if let Some(view) = live(ui, handle.box_key) {
                    Pose::REST.apply(ui, &view, (0.0, 0.0));
                }
            }
            for &(key, part) in self.followers.borrow().as_flattened().iter().flatten() {
                if let Follower::ArtistKeys(paper) = part
                    && let Some(paper) = live(ui, paper)
                {
                    ui.set_view(&paper, &pxui::ViewTransform::DEFAULT.opacity(0.0));
                }
                if let Some(view) = live(ui, key) {
                    Pose::REST.apply(ui, &view, (0.0, 0.0));
                }
            }
            clear(matches!(route, Route::Artist(_) | Route::Album(_)));
            return;
        }
        if has_extent(to, true) {
            self.landing.set(Some(to));
            let from = departure.from;
            let previous = self.pair.get();
            let pair = Pair {
                start: departure,
                finish: destination,
                into: to,
                tracks: previous.map_or_else(
                    || {
                        if departure.handles[0].is_some() {
                            TowTrack::open(
                                from[1].y >= from[0].y + from[0].h - 4.0
                                    && to[1].y < to[0].y + to[0].h,
                            )
                        } else {
                            TowTrack::open_title()
                        }
                    },
                    |p| p.tracks,
                ),
                at: departure.at,
                closing: false,
                interrupted: false,
                swipe_x: None,
            };
            self.pair.set(Some(pair));
            if let Some(pose) = reduced(ui, age, false) {
                for handle in destination.handles {
                    pose.apply(ui, &handle, (0.0, 0.0));
                }
            } else if age < pair.tracks.duration() {
                self.draw_pair(ui, pair, root, catalog, player);
            } else {
                for handle in destination.handles {
                    Pose::REST.apply(ui, &handle, (0.0, 0.0));
                }
            }
        }
        let way = if self.landing.get().is_some() {
            (departure.from[1].y - to[1].y).clamp(0.0, ui.view_size().height * 0.75)
        } else {
            26.0
        };
        let phone = compact(ui);
        if self.floating_album_keys(ui, route)
            && let Some((bar, desktop_width)) = self.button_bar.get()
            && let Some(bar) = live(ui, bar.box_key)
            && let Route::Album(index) = route
            && let Some(album) = catalog.albums.get(index)
        {
            let page = state.pages.live_pose();
            let p = TOW.progress(age, beat(if phone { 5 } else { 4 }));
            let alpha = if phone {
                window(p, 0.3, 0.8)
            } else {
                window(p, 0.45, 0.92)
            };
            let bounds = ui.local_rect(&bar);
            let origin = ui.local_rect(root);
            if bounds.w > 0.0 && bounds.h > 0.0 {
                // The controls travel over the list while their normal position is reserved.
                let revision = crate::hash((
                    route,
                    std::sync::Arc::as_ptr(&catalog.library) as usize,
                    desktop_width.map(f32::to_bits),
                    player.downloads,
                ));
                ui.within(root, &mut |ui| {
                    let bar = ui.view_of("travelling-album-keys", &revision, |ui| {
                        let offline = compact::list::Offline::of(catalog, album, &player.downloads);
                        if let Some(width) = desktop_width {
                            detail::keys(ui, album, offline, width, intent);
                        } else {
                            compact::list::play_keys(
                                ui,
                                Some(offline),
                                !album.rows.is_empty(),
                                intent,
                            );
                        }
                    });
                    ui.set_node_layout(
                        &bar,
                        &Node::column()
                            .w_px(bounds.w)
                            .h_px(bounds.h)
                            .at(bounds.x - origin.x, bounds.y - origin.y),
                    );
                    let pose = Pose {
                        x: page.x,
                        y: page.y + (way + if phone { 40.0 } else { 0.0 }) * (1.0 - p),
                        opacity: alpha * page.opacity,
                        ..Pose::REST
                    };
                    if pose.apply(ui, &bar, (0.0, 0.0)) {
                        #[cfg(debug_assertions)]
                        crate::motion::name_reference_transform("album-keys", &bar, pose);
                    }
                });
            }
        }
        let carried = self.follower_tracks.get();
        for &(key, part) in self.followers.borrow().as_flattened().iter().flatten() {
            let Some(view) = live(ui, key) else { continue };
            let (distance, delay, ink) = match part {
                Follower::Home | Follower::HomeDetail => (14.0, 0, (0.5, 1.0)),
                Follower::Heading => (way + 72.0, 5, (0.4, 0.92)),
                Follower::Note(index) => (
                    way,
                    2 + index,
                    if phone { (0.0, 0.01) } else { (0.45, 0.92) },
                ),
                Follower::Row(index) => (
                    way + if phone { 40.0 } else { 72.0 },
                    if matches!(route, Route::Album(_)) {
                        6 + index
                    } else {
                        4 + index
                    },
                    if phone { (0.3, 0.8) } else { (0.4, 0.92) },
                ),
                Follower::AlbumKeys => (way + 40.0, 5, (0.3, 0.8)),
                Follower::ArtistKeys(_) => (
                    way + 40.0,
                    part.artist_delay(phone, departure.handles[0].is_some()),
                    (0.3, 0.8),
                ),
                Follower::ArtistBody(_) => (
                    way + if phone { 40.0 } else { 72.0 },
                    part.artist_delay(phone, departure.handles[0].is_some()),
                    if phone { (0.3, 0.8) } else { (0.4, 0.92) },
                ),
            };
            let delay = delay.min(16);
            let p = carried.as_ref().map_or_else(
                || TOW.progress(age, delay as f32 * crate::motion::STAGGER),
                |tracks| tracks[delay].at(age).place,
            );
            let pose = Pose {
                y: distance * (1.0 - p),
                opacity: window(p, ink.0, ink.1),
                ..Pose::REST
            };
            let pose = reduced(ui, age, false).unwrap_or(pose);
            if Self::part_pose(ui, part, &view, pose) {
                #[cfg(debug_assertions)]
                if let Some(name) = match part {
                    Follower::Heading => Some("album-heading"),
                    Follower::ArtistKeys(_) => Some("artist-keys"),
                    Follower::ArtistBody(index @ 1..=8) => Some(
                        [
                            "artist-body-1",
                            "artist-body-2",
                            "artist-body-3",
                            "artist-body-4",
                            "artist-body-5",
                            "artist-body-6",
                            "artist-body-7",
                            "artist-body-8",
                        ][index - 1],
                    ),
                    Follower::Row(index @ 0..=2) if matches!(route, Route::Album(_)) => {
                        Some(["album-row-1", "album-row-2", "album-row-3"][index])
                    }
                    _ => None,
                } {
                    let page = state.pages.live_pose();
                    let visible = Pose {
                        x: pose.x + page.x,
                        y: pose.y + page.y,
                        opacity: pose.opacity * page.opacity,
                        ..pose
                    };
                    crate::motion::name_reference_transform(name, &view, visible);
                }
            }
        }
        ui.request_frame();
    }

    fn draw_pair(
        &self,
        ui: &mut Ui,
        pair: Pair,
        root: &Handle,
        catalog: &Catalog,
        player: &PlayerView<'_>,
    ) {
        let from = pair.start.from;
        let mut to = pair.into;
        let route = pair.start.route;
        let Some(group) = catalog.collection(route) else {
            return;
        };
        let paper_name = pair.swipe_x.is_some()
            || pair.closing && compact(ui) && matches!(route, Route::Album(_));
        if paper_name
            && to[1].h <= ui.resolve(&pair.finish.style).line_height() + 1.0
            && let Ok(width) = ui
                .text_service()
                .width(&group.title, pair.finish.style, None)
        {
            to[1].w = to[1].w.min((width + 0.25).ceil());
        }
        let [cover, title, lag] = pair.tracks.at((ui.now() - pair.at) as f32).map(|s| s.place);
        let with_cover = pair.start.handles[0].is_some();
        let slid = pair.swipe_x.unwrap_or(0.0);
        let picture = with_cover.then(|| {
            let pose = tow(from[0], to[0], cover, cover);
            Pose {
                x: pose.x + slid * cover.clamp(0.0, 1.0),
                ..pose
            }
        });
        let name = tow_name(
            from[1],
            to[1],
            with_cover.then_some((from[0], to[0])),
            title,
            lag,
            true,
        );
        let mut scale = pair.start.font / pair.finish.font;
        if pair.swipe_x.is_some()
            && !with_cover
            && from[1].w <= to[1].w
            && to[1].h <= ui.resolve(&pair.finish.style).line_height() + 1.0
        {
            scale = from[1].w / to[1].w;
        } else if paper_name && with_cover && matches!(route, Route::Album(_)) {
            let style = TEXT_14.size(pair.start.font).weight(500);
            if let Ok(width) = ui.text_service().width(&group.title, style, None)
                && width < from[1].w
                && to[1].h <= ui.resolve(&pair.finish.style).line_height() + 1.0
            {
                scale = width / to[1].w;
            }
        }
        let size = mix(scale, 1.0, title);
        let mut name = Pose {
            x: name.x + slid * lag.clamp(0.0, 1.0),
            sx: size,
            sy: size,
            ..name
        };
        if pair.swipe_x.is_some()
            && let Some((height, right)) = pair.start.previous_artist
        {
            let bottom = from[0].y + (from[0].h - height) * 0.5;
            let top = bottom - height;
            let y = to[1].y + name.y;
            let x = to[1].x + name.x;
            let edge = window(y + to[1].h * size, top - 18.0, top)
                * (1.0 - window(y, bottom, bottom + 12.0));
            name.x += (right + 4.0 - x).max(0.0) * edge;
        }
        for view in pair
            .finish
            .handles
            .into_iter()
            .skip(usize::from(!with_cover))
        {
            Pose {
                opacity: 0.0,
                ..Pose::REST
            }
            .apply(ui, &view, (0.0, 0.0));
        }
        let origin = ui.rect(root);
        ui.within(root, &mut |ui| {
            let revision = (
                route,
                std::sync::Arc::as_ptr(&catalog.library) as usize,
                to[0].w.to_bits(),
                to[1].w.to_bits(),
                pair.finish.font.to_bits(),
                paper_name,
                player.artwork.map_or(0, crate::artwork::Images::revision),
            );
            let label = ui.view_of("travelling-title", &revision, |ui| {
                if paper_name {
                    ui.node(
                        "name-paper",
                        Node::stack()
                            .at(-4.0, -4.0)
                            .w_px(to[1].w + 8.0)
                            .h_px(to[1].h + 8.0)
                            .look(PAPER_FILL),
                    );
                }
                ui.label(
                    &group.title,
                    pair.finish.style.w_px(to[1].w).role(Role::Unknown),
                );
            });
            let art = picture.map(|pose| {
                (
                    ui.view_of("travelling-cover", &revision, |ui| {
                        if let Route::Artist(i) = route
                            && let Some(row) = catalog
                                .artist_table
                                .as_ref()
                                .and_then(|table| table.rows.get(i))
                        {
                            artists::cover(ui, row, catalog, player, to[0].w);
                        } else {
                            let surface = ui.node(
                                "cover",
                                Node::stack().w_px(to[0].w).h_px(to[0].h).look(PANEL_FILL),
                            );
                            albums::cover(ui, &surface, catalog, group, to[0].w, player.artwork);
                        }
                    }),
                    pose,
                )
            });
            for (_part, view, bounds, pose) in std::iter::once(("title", label, to[1], name))
                .chain(art.map(|(art, pose)| ("cover", art, to[0], pose)))
            {
                ui.set_node_layout(
                    &view,
                    &Node::column()
                        .w_px(bounds.w)
                        .h_px(bounds.h)
                        .at(bounds.x - origin.x, bounds.y - origin.y),
                );
                ui.paint_only_view(&view);
                if pose.apply(ui, &view, (0.0, 0.0)) {
                    #[cfg(debug_assertions)]
                    crate::motion::name_reference_transform(_part, &view, pose);
                }
            }
        });
        ui.request_frame();
    }
}

impl LeavingAlbumKeys {
    fn draw(self, ui: &mut Ui, root: &Handle, catalog: &Catalog, player: &PlayerView<'_>) {
        let Self {
            album,
            bounds,
            viewport,
            pose,
        } = self;
        let Some(release) = catalog.albums.get(album) else {
            return;
        };
        let origin = ui.local_rect(root);
        let revision = crate::hash((
            album,
            std::sync::Arc::as_ptr(&catalog.library) as usize,
            player.downloads,
        ));
        ui.within(root, &mut |ui| {
            let bar = ui.view_of("leaving-album-keys", &revision, |ui| {
                let offline = compact::list::Offline::of(catalog, release, &player.downloads);
                compact::list::play_keys(ui, Some(offline), !release.rows.is_empty(), &mut None);
            });
            ui.set_node_layout(
                &bar,
                &Node::column()
                    .w_px(bounds.w)
                    .h_px(bounds.h)
                    .at(bounds.x - origin.x, bounds.y - origin.y),
            );
            ui.paint_only_view(&bar);
            // Fade the controls and their contrasting labels together against the paper.
            let mask = ui.view_of("leaving-album-keys-paper", &revision, |ui| {
                ui.node("paper", Node::stack().h(Size::Grow).look(PAPER_FILL));
            });
            ui.set_node_layout(
                &mask,
                &Node::stack()
                    .w_px(bounds.w)
                    .h_px(bounds.h)
                    .at(bounds.x - origin.x, bounds.y - origin.y),
            );
            ui.set_view(
                &bar,
                &pxui::ViewTransform::DEFAULT
                    .offset(pose.x, pose.y)
                    .clip(Some(viewport)),
            );
            ui.set_view(
                &mask,
                &pxui::ViewTransform::DEFAULT
                    .offset(pose.x, pose.y)
                    .opacity(1.0 - pose.opacity)
                    .clip(Some(viewport)),
            );
            #[cfg(debug_assertions)]
            crate::motion::name_reference_transform("leaving-album-keys", &bar, pose);
        });
    }
}

fn has_extent(rects: [Rect; 2], cover: bool) -> bool {
    rects[usize::from(!cover)..]
        .iter()
        .all(|rect| rect.w > 0.0 && rect.h > 0.0)
}

fn shown(rect: Rect, viewport: Rect) -> bool {
    rect.y + rect.h > viewport.y
        && rect.y < viewport.y + viewport.h
        && rect.x + rect.w > viewport.x
        && rect.x < viewport.x + viewport.w
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;

    #[test]
    fn reopening_an_artist_keeps_each_followers_place_and_speed() {
        let closing = redirect_followers(None, 1.0, false);
        let reopened = redirect_followers(Some(closing), 0.130, true);
        for delay in [3, 5, 9] {
            assert_eq!(
                closing[delay].at(0.130).place,
                reopened[delay].at(0.0).place
            );
            assert!((closing[delay].at(0.130).speed - reopened[delay].at(0.0).speed).abs() < 0.001);
            assert!(reopened[delay].at(0.120).place > 0.55);
        }
        let early_close = redirect_followers(None, 0.130, false);
        assert!(early_close[3].at(0.0).place > early_close[9].at(0.0).place);
    }

    fn swipe_frame(
        ui: &mut Ui,
        state: &ShellState,
        catalog: &Catalog,
        player: &PlayerView<'_>,
        t: f64,
        sample: Option<(u32, f64)>,
    ) -> (Option<Intent>, [Option<Rect>; 2]) {
        let touch = sample.map(|(phase, x)| pxui::Touch::new(1, 1, [x, 180.0], t, 1.0, phase));
        let event = touch.as_ref().map(|touch| {
            let mut event = pxui::Event::new(pxui::Event::TOUCH);
            event.text.ptr = (touch as *const pxui::Touch).cast();
            event.text.len = std::mem::size_of::<pxui::Touch>();
            event
        });
        let mut intent = None;
        crate::motion::begin_reference_poses();
        crate::testing::frame(
            ui,
            &pxui::FrameIn::new(390.0, 844.0)
                .time(t)
                .events(event.as_slice()),
            &mut |ui| {
                shell(ui, player, 0.0, catalog, state, &mut intent);
            },
        )
        .unwrap();
        let (_, poses) = crate::motion::end_reference_poses(ui);
        let heroes = ["cover", "title"].map(|part| poses.iter().find(|p| p.0 == part).map(|p| p.1));
        (intent, heroes)
    }

    #[test]
    fn swipe_release_starts_the_hero_before_navigation_settles() {
        let catalog = crate::tests::prepared(vec![lw_core::Song {
            id: Some(1),
            artist: "Alice".into(),
            album: "Night".into(),
            ..Default::default()
        }]);
        let player = PlayerView {
            initialized: true,
            ..Default::default()
        };
        let mut state = ShellState::default();
        state.apply(Intent::Navigate(Route::Albums));
        let mut ui = crate::test_ui(pxui::Platform::Apple, Some(18), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let draw = |ui: &mut Ui, state: &ShellState, t, sample| {
            swipe_frame(ui, state, &catalog, &player, t, sample)
        };
        draw(&mut ui, &state, 0.0, None);
        draw(&mut ui, &state, 1.0, None);
        let tile = ui
            .a11y_nodes()
            .iter()
            .find(|node| node.is_role(Role::Button) && ui.a11y_name_of(node) == "Night")
            .unwrap();
        ui.inject_a11y(&[pxui::A11yAction {
            id: tile.id,
            action_code: 1,
            ..Default::default()
        }]);
        let open = draw(&mut ui, &state, 1.1, None).0.unwrap();
        assert_eq!(open, Intent::Navigate(Route::Album(0)));
        state.apply(open);
        draw(&mut ui, &state, 1.11, None);
        draw(&mut ui, &state, 1.23, None);
        draw(&mut ui, &state, 2.0, None);
        let rest = state.library_tow.pair.get().unwrap().into;
        draw(&mut ui, &state, 3.0, Some((0, 25.0)));
        assert_eq!(
            draw(&mut ui, &state, 3.02, Some((1, 29.0))),
            (None, [None; 2])
        );
        assert_eq!(
            draw(&mut ui, &state, 3.1, Some((1, 260.0))),
            (None, [None; 2])
        );
        let (intent, lift) = draw(&mut ui, &state, 3.3, Some((2, 260.0)));
        assert_eq!(intent, None);
        for (start, pose) in rest.into_iter().zip(lift) {
            let pose = pose.expect("hero starts on lift");
            assert!(
                (pose.x - start.x - 231.0).abs() < 1.0,
                "{pose:?} from {start:?}"
            );
            assert!((pose.y - start.y).abs() < 1.0);
        }
        assert_eq!(
            draw(&mut ui, &state, 3.35, Some((0, 25.0))),
            (None, [None; 2])
        );
        draw(&mut ui, &state, 3.37, Some((1, 55.0)));
        let (intent, lift_again) = draw(&mut ui, &state, 3.39, Some((2, 55.0)));
        assert_eq!(intent, None);
        assert!(lift_again.iter().all(Option::is_some));
        let (back, heroes) = draw(&mut ui, &state, 4.0, None);
        assert_eq!(back, Some(Intent::Back));
        assert_eq!(heroes, [None; 2]);
        state.apply(back.unwrap());
        assert_eq!(state.route, Route::Albums);
        assert_eq!(draw(&mut ui, &state, 4.1, None), (None, [None; 2]));
    }

    #[test]
    fn interrupting_phone_artist_entrance_retracts_the_partly_visible_play_key() {
        let catalog = crate::tests::prepared(vec![lw_core::Song {
            id: Some(1),
            artist: "Alice".into(),
            album: "Night".into(),
            ..Default::default()
        }]);
        let player = PlayerView::default();
        let mut state = ShellState::default();
        state.apply(Intent::Navigate(Route::Artists));
        state.apply(Intent::ArtistEveryone(true));
        let mut ui = crate::test_ui(pxui::Platform::Apple, Some(18), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let draw = |ui: &mut Ui, state: &ShellState, t, name| {
            let mut intent = None;
            crate::motion::begin_reference_poses();
            crate::testing::frame(ui, &pxui::FrameIn::new(390.0, 844.0).time(t), &mut |ui| {
                shell(ui, &player, 0.0, &catalog, state, &mut intent);
            })
            .unwrap();
            let (_, poses) = crate::motion::end_reference_poses(ui);
            (intent, poses.iter().find(|p| p.0 == name).map(|p| p.2))
        };
        draw(&mut ui, &state, 0.0, "");
        draw(&mut ui, &state, 1.0, "");
        let tile = ui
            .a11y_nodes()
            .iter()
            .find(|n| n.is_role(Role::Button) && ui.a11y_name_of(n) == "Alice")
            .unwrap();
        ui.inject_a11y(&[pxui::A11yAction {
            id: tile.id,
            action_code: 1,
            ..Default::default()
        }]);
        let open = draw(&mut ui, &state, 1.1, "").0.unwrap();
        state.apply(open);
        draw(&mut ui, &state, 1.1, "");
        let opening = draw(&mut ui, &state, 1.23, "artist-keys").1.unwrap();
        assert!(opening > 0.0 && opening < 1.0);
        state.apply(Intent::Back);
        draw(&mut ui, &state, 1.23, "");
        assert_eq!(
            draw(&mut ui, &state, 1.35, "leaving-artist-keys").1,
            Some(0.0)
        );
    }

    #[test]
    fn reselecting_library_returns_the_album_cover_and_fades_its_keys() {
        let catalog = crate::tests::prepared(vec![lw_core::Song {
            id: Some(1),
            artist: "Alice".into(),
            album: "Night".into(),
            ..Default::default()
        }]);
        let player = PlayerView::default();
        let mut state = ShellState::default();
        state.apply(Intent::Navigate(Route::Albums));
        let mut ui = crate::test_ui(pxui::Platform::Apple, Some(18), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let draw = |ui: &mut Ui, state: &ShellState, t| {
            let mut intent = None;
            crate::motion::begin_reference_poses();
            crate::testing::frame(ui, &pxui::FrameIn::new(390.0, 844.0).time(t), &mut |ui| {
                shell(ui, &player, 0.0, &catalog, state, &mut intent);
            })
            .unwrap();
            let (_, poses) = crate::motion::end_reference_poses(ui);
            (intent, poses)
        };
        let click = |ui: &mut Ui, label, role| {
            let item = ui
                .a11y_nodes()
                .iter()
                .find(|node| node.is_role(role) && ui.a11y_name_of(node) == label)
                .unwrap();
            ui.inject_a11y(&[pxui::A11yAction {
                id: item.id,
                action_code: 1,
                ..Default::default()
            }]);
        };
        draw(&mut ui, &state, 0.0);
        draw(&mut ui, &state, 1.0);
        click(&mut ui, "Night", Role::Button);
        state.apply(draw(&mut ui, &state, 1.1).0.unwrap());
        draw(&mut ui, &state, 1.11);
        draw(&mut ui, &state, 2.0);
        click(&mut ui, "Library", Role::Tab);
        assert_eq!(draw(&mut ui, &state, 2.1).0, Some(Intent::Back));
        state.apply(Intent::Back);
        draw(&mut ui, &state, 2.11);
        let (_, early) = draw(&mut ui, &state, 2.17);
        let (_, later) = draw(&mut ui, &state, 2.23);
        assert!(later.iter().any(|pose| pose.0 == "cover"));
        let keys = |poses: &[(&str, Rect, f32)]| {
            poses
                .iter()
                .find(|p| p.0 == "leaving-album-keys")
                .map(|p| (p.1, p.2))
                .unwrap()
        };
        let (early_keys, early_ink) = keys(&early);
        let (later_keys, later_ink) = keys(&later);
        assert_eq!((early_keys.h, later_keys.h), (52.0, 52.0));
        assert!(early_keys.y < later_keys.y && early_ink > later_ink && later_ink > 0.0);
        assert!(
            !ui.a11y_nodes()
                .iter()
                .any(|n| ui.a11y_name_of(n) == "Shuffle")
        );
        assert_eq!(state.route, Route::Albums);
        assert!(!state.apply(Intent::Back) || state.route == Route::Albums);
    }

    #[test]
    fn artist_swipe_uses_the_filtered_row_or_album_credit() {
        let catalog = crate::tests::prepared(vec![
            lw_core::Song {
                id: Some(1),
                artist: "Alice".into(),
                album: "Night".into(),
                ..Default::default()
            },
            lw_core::Song {
                id: Some(2),
                artist: "Bob".into(),
                album: "Dawn".into(),
                ..Default::default()
            },
        ]);
        let artist = catalog
            .artists
            .iter()
            .position(|a| a.title == "Alice")
            .unwrap();
        let album = catalog
            .albums
            .iter()
            .position(|a| a.title == "Night")
            .unwrap();
        let player = PlayerView {
            initialized: true,
            ..Default::default()
        };
        let query = Query::new("Alice").unwrap();
        for (origin, role) in [
            (Route::Artists, Role::Button),
            (Route::Album(album), Role::Link),
        ] {
            let mut state = ShellState::default();
            state.apply(Intent::Navigate(origin));
            if origin == Route::Artists {
                state.apply(Intent::ArtistEveryone(true));
                state.apply(Intent::ArtistFilter(true));
                state.apply(Intent::ArtistQuery(query));
            }
            let mut ui =
                crate::test_ui(pxui::Platform::Apple, Some(18), &[crate::FONT, crate::MONO]);
            ui.set_a11y(true);
            let draw = |ui: &mut Ui, state: &ShellState, t, sample| {
                swipe_frame(ui, state, &catalog, &player, t, sample)
            };
            draw(&mut ui, &state, 0.0, None);
            draw(&mut ui, &state, 1.0, None);
            let key = ui
                .a11y_nodes()
                .iter()
                .find(|node| node.is_role(role) && ui.a11y_name_of(node) == "Alice")
                .unwrap();
            ui.inject_a11y(&[pxui::A11yAction {
                id: key.id,
                action_code: 1,
                ..Default::default()
            }]);
            let open = draw(&mut ui, &state, 1.1, None).0.unwrap();
            assert_eq!(open, Intent::Navigate(Route::Artist(artist)));
            state.apply(open);
            draw(&mut ui, &state, 1.11, None);
            draw(&mut ui, &state, 1.23, None);
            draw(&mut ui, &state, 2.0, None);
            let start = state
                .library_tow
                .pair
                .get()
                .unwrap_or_else(|| panic!("no hero from {origin:?}"))
                .start
                .from;
            draw(&mut ui, &state, 3.0, Some((0, 25.0)));
            draw(&mut ui, &state, 3.02, Some((1, 29.0)));
            draw(&mut ui, &state, 3.1, Some((1, 260.0)));
            let (intent, [cover, title]) = draw(&mut ui, &state, 3.3, Some((2, 260.0)));
            assert_eq!(intent, None);
            assert!(title.is_some(), "no hero on release to {origin:?}");
            assert_eq!(cover.is_some(), origin == Route::Artists);
            if origin == Route::Artists {
                let from = state.library_tow.pair.get().unwrap().start.from[0];
                assert!((from.y - start[0].y).abs() < 1.0, "{from:?} vs {start:?}");
            } else {
                let t = 3.55;
                let pair = state.library_tow.pair.get().unwrap();
                let actual = draw(&mut ui, &state, t, None).1[1].unwrap();
                let progress = pair.tracks.at((t - pair.at) as f32)[1].place;
                let width = mix(pair.start.from[1].w, title.unwrap().w, progress);
                assert!(
                    (actual.w - width).abs() < 0.2,
                    "{actual:?}, expected {width}"
                );
            }
            let (back, _) = draw(&mut ui, &state, 4.0, None);
            assert_eq!(back, Some(Intent::Back));
            state.apply(back.unwrap());
            assert_eq!(state.route, origin);
        }
    }

    #[test]
    fn library_heroes_keep_their_place_when_back_reverses_at_130_ms() {
        let catalog = crate::tests::prepared(vec![lw_core::Song {
            id: Some(1),
            artist: "Alice".into(),
            album: "Night".into(),
            ..Default::default()
        }]);
        let player = PlayerView::default();
        for (width, link) in [
            (390.0, false),
            (1440.0, false),
            (390.0, true),
            (1440.0, true),
        ] {
            let mut state = ShellState::default();
            state.apply(Intent::Navigate(if link {
                Route::Album(0)
            } else {
                Route::Albums
            }));
            let mut ui =
                crate::test_ui(pxui::Platform::Apple, Some(18), &[crate::FONT, crate::MONO]);
            ui.set_a11y(true);
            let draw = |ui: &mut Ui, state: &ShellState, t: f64| {
                let mut intent = None;
                crate::motion::begin_reference_poses();
                crate::testing::frame(ui, &pxui::FrameIn::new(width, 844.0).time(t), &mut |ui| {
                    shell(ui, &player, 0.0, &catalog, state, &mut intent);
                })
                .unwrap();
                let (_, named) = crate::motion::end_reference_poses(ui);
                (
                    intent,
                    ["cover", "title"].map(|part| named.iter().find(|p| p.0 == part).map(|p| p.1)),
                )
            };
            draw(&mut ui, &state, 0.0);
            draw(&mut ui, &state, 1.0);
            let activate = |ui: &mut Ui| {
                let tile = ui
                    .a11y_nodes()
                    .iter()
                    .find(|node| {
                        if link {
                            node.is_role(Role::Link) && ui.a11y_name_of(node) == "Alice"
                        } else {
                            node.is_role(Role::Button) && ui.a11y_name_of(node) == "Night"
                        }
                    })
                    .unwrap();
                ui.inject_a11y(&[pxui::A11yAction {
                    id: tile.id,
                    action_code: 1,
                    ..Default::default()
                }]);
            };
            activate(&mut ui);
            let open = draw(&mut ui, &state, 1.1).0.unwrap();
            assert_eq!(
                open,
                Intent::Navigate(if link {
                    Route::Artist(0)
                } else {
                    Route::Album(0)
                })
            );
            state.apply(open);
            draw(&mut ui, &state, 1.11);
            let (_, before) = draw(&mut ui, &state, 1.23);
            state.apply(Intent::Back);
            let (_, after) = draw(&mut ui, &state, 1.23);
            if link {
                assert_eq!(
                    (before[0], after[0]),
                    (None, None),
                    "a link has no cover to tow"
                );
            }
            for (a, b) in before.into_iter().zip(after).skip(usize::from(link)) {
                let (Some(a), Some(b)) = (a, b) else {
                    panic!("{width}, link {link}: {a:?} → {b:?}")
                };
                assert!(
                    (a.x - b.x).abs() < 1.0 && (a.y - b.y).abs() < 1.0,
                    "{width}: {a:?} → {b:?}"
                );
            }
            draw(&mut ui, &state, 1.29);
            activate(&mut ui);
            let (reopen, before) = draw(&mut ui, &state, 1.3);
            state.apply(reopen.unwrap());
            let (_, after) = draw(&mut ui, &state, 1.3);
            if link {
                assert_eq!(
                    (before[0], after[0]),
                    (None, None),
                    "a link has no cover to tow"
                );
            }
            for (a, b) in before.into_iter().zip(after).skip(usize::from(link)) {
                let (Some(a), Some(b)) = (a, b) else {
                    panic!("{width}, link {link}: {a:?} → {b:?}")
                };
                assert!(
                    (a.x - b.x).abs() < 1.0 && (a.y - b.y).abs() < 1.0,
                    "{width}: {a:?} → {b:?}"
                );
            }
            let (_, settled) = draw(&mut ui, &state, 2.3);
            assert_eq!(settled, [None; 2]);
        }
    }
}
