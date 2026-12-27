use super::*;
mod cover;
mod pull;
mod tab_drag;
use crate::motion::{Glide, Pose, TOW, beat, mix, tow, tow_name, window};
pub(super) use cover::CoverParts;
pub(super) use pull::Pull;
use pull::player_pull;
pub(super) use tab_drag::Drag as TabDrag;

/// The expanded player: a sheet filling the content area that a drag down dismisses (UIKit's sheet thresholds).
const PLAYER_SHEET: pxui::Overlay = pxui::Overlay::DEFAULT
    .present(pxui::Presentation::Full)
    .dismiss(pxui::DismissOpts::DEFAULT)
    .name("Now playing");

/// Swift's `WaveModeKeys` (compact): a key filling its line, 44 points high, its icon and 14-point label centred, ink on the key
/// fill, paper on ink while on (`localwave-button` / `KEY`).
const MODE_KEY: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::KEY)
    .size(Size::Grow, Size::Px(44.0))
    .gap(6.0)
    .centered()
    .label(TEXT_14)
    .look(&MODE_KEY_LOOKS);

const MODE_KEY_FOUR: pxui::Button = MODE_KEY.gap(4.0).label(TEXT_13);
const MODE_KEY_TRANSIT: States = MODE_KEY_LOOKS.checked(INK_TEXT);

const LYRICS_ICON: pxui::Icon = pxui::Icon::draw(lyrics_icon, 0);

fn lyrics_icon(paint: &mut pxui::Paint<'_>, at: Rect, ink: Rgba, _: u32) {
    let unit = at.w / 24.0;
    for (n, width) in [16.0, 11.0, 14.0, 8.0].into_iter().enumerate() {
        paint.fill(
            Rect::new(
                at.x + 4.0 * unit,
                at.y + (5.0 + n as f32 * 4.5) * unit,
                width * unit,
                1.8 * unit,
            ),
            Fill::new(ink).fractional(),
        );
    }
}

pub(super) fn artwork(
    ui: &mut Ui,
    catalog: &Catalog,
    player: &PlayerView<'_>,
    row: Option<usize>,
    size: f32,
) -> Handle {
    let art = container(
        ui,
        "artwork",
        Axis::Stack,
        Size::Px(size),
        Size::Px(size),
        &PANEL_FILL,
    );
    paint_artwork(
        ui,
        &art,
        row.map(|index| catalog.row(index)),
        size,
        player.artwork,
    );
    art
}

pub(super) fn mini(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    position: f64,
    width: f32,
    catalog: &Catalog,
    playback: &lyrics::Playback,
    lift_from: Option<f32>,
    intent: &mut Option<Intent>,
) {
    // nothing to control yet: the page keeps the room
    if player.current_id.is_none() {
        playback.player_pull.set(None);
        return;
    }
    let fraction = if player.duration > 0.0 {
        (position / player.duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let played = (fraction * width).round();
    let display = playback.track_turn.get().display(player, catalog);
    let change = now::turn::TrackTurn::sample(&playback.track_turn, ui, &display, catalog);
    // The top pixel belongs to the deck so the player cannot clip it.
    ui.row(Node::row().w(Size::Grow).h_px(1.0).look(LINE_FILL), |ui| {
        ui.node("reached", Node::row().w_px(played).h_px(1.0).look(INK_FILL));
    });
    ui.row(
        Node::row()
            .w(Size::Grow)
            .h_px(63.0)
            .align(Align::Center)
            .look(PAPER_FILL),
        |ui| {
            ui.node(
                "progress",
                Node::row()
                    .w_px(played)
                    .h_px(1.0)
                    .at(0.0, 0.0)
                    .look(INK_FILL),
            );
            let node = Node::row()
                .w(Size::Grow)
                .h(Size::Grow)
                .gap(12.0)
                .padding(Edges::ZERO.l(16.0).r(12.0))
                .align(Align::Center)
                .role(Role::Button);
            let mut miniature = None;
            let open = ui.pressable("open-player", node, &PLAIN, |ui, _| {
                let artwork = player.artwork.map_or(0, crate::artwork::Images::revision);
                let content = ui.view_of(
                    "mini-song-content",
                    &(
                        display.revision,
                        display.current_id,
                        artwork,
                        std::sync::Arc::as_ptr(&catalog.library) as usize,
                        change.map(|_| ui.now().to_bits()),
                    ),
                    |ui| {
                        ui.row(
                            Node::row()
                                .w(Size::Grow)
                                .h(Size::Grow)
                                .gap(12.0)
                                .align(Align::Center),
                            |ui| {
                                now::turn::cover(ui, &display, catalog, 40.0, change, false);
                                let labels = container(
                                    ui,
                                    "labels",
                                    Axis::Column,
                                    Size::Grow,
                                    Size::Fit,
                                    &PAPER_FILL,
                                );
                                ui.within(&labels, &mut |ui| {
                                    let title = ui.view_of(
                                        "mini-song-title",
                                        &(display.revision, display.current_id),
                                        |ui| {
                                            ui.label(display.title, ROW_TITLE);
                                        },
                                    );
                                    ui.set_node_layout(
                                        &title,
                                        &Node::column().w(Size::Grow).h(Size::Fit),
                                    );
                                    now::turn::text(ui, &title, change, 1);
                                    let by = ui.view_of(
                                        "mini-song-byline",
                                        &(display.revision, display.current_id),
                                        |ui| {
                                            ui.label(display.artist, ROW_NOTE);
                                        },
                                    );
                                    ui.set_node_layout(
                                        &by,
                                        &Node::column().w(Size::Grow).h(Size::Fit),
                                    );
                                    now::turn::text(ui, &by, change, 2);
                                });
                            },
                        );
                    },
                );
                ui.set_node_layout(&content, &Node::row().w(Size::Grow).h(Size::Grow));
                miniature = Some(content);
            });
            ui.a11y_name(&open.handle, "Open Now Playing");
            if open.clicked {
                *intent = Some(Intent::TogglePlayer);
            }
            let key = ui.view_of(
                "mini-play-motion",
                &(player.playing, player.waiting),
                |ui| {
                    play(ui, player, (64.0, 63.0), 22.0, intent);
                },
            );
            ui.set_node_layout(&key, &Node::column().w_px(64.0).h_px(63.0));
            let bounds = ui.rect(&open.handle);
            let key_bounds = ui.rect(&key);
            if bounds.h > 0.0 && key_bounds.h > 0.0 {
                playback.mini_bounds.set(Some((bounds, key_bounds)));
            }
            let pull =
                lift_from.and_then(|top| player_pull(ui, &open.handle, bounds.y - top, true));
            playback.player_pull.set(pull);
            if pull.is_some_and(|p| p.committed) {
                playback.player_lifted.set(true);
                *intent = Some(Intent::TogglePlayer);
            }
            let progress = pull.map(|pull| pull.progress).or_else(|| {
                playback
                    .player_began
                    .get()
                    .map(|began| TOW.progress((ui.now() - began) as f32, 0.0))
            });
            let opacity = progress.map_or(1.0, |p| 1.0 - window(p, 0.0, 0.05));
            for view in miniature.iter().chain(std::iter::once(&key)) {
                ui.set_view(view, &pxui::ViewTransform::DEFAULT.opacity(opacity));
            }
        },
    );
}

fn play(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    size: (f32, f32),
    points: f32,
    intent: &mut Option<Intent>,
) -> Handle {
    let key = ui.icon_button(
        "play",
        if player.playing {
            icon_drawing(Icon::Pause)
        } else {
            icon_sized(Icon::Play, points)
        },
        if player.playing { "Pause" } else { "Play" },
        &icon_key(size.0, size.1).look(&ICON_INVERSE_LOOKS),
    );
    now::waiting_stroke(ui, &key.handle, player.waiting, size);
    if key.clicked {
        *intent = Some(if player.playing {
            Intent::Pause
        } else {
            Intent::Play
        });
    }
    key.handle
}

#[derive(Clone, Copy)]
struct Opening {
    mini: Rect,
    key: Rect,
    age: f32,
    paper_y: f32,
    finger: Option<f32>,
    native_y: f32,
}

impl Opening {
    fn start(ui: &mut Ui, playback: &lyrics::Playback) -> Option<Self> {
        let (mini, key) = playback.mini_bounds.get()?;
        let now = ui.now();
        let began = playback.player_began.get().unwrap_or(now);
        playback.player_began.set(Some(began));
        let age = (now - began) as f32;
        let closing = playback
            .player_closing
            .get()
            .map(|(released, glide)| glide.at((now - released) as f32).place);
        if ui.tokens().reduced_motion || closing.is_none() && age >= TOW.seconds + beat(4) {
            return None;
        }
        ui.request_frame();
        let motion = ui.tokens().motion;
        let native = pxui::theme::Curve::Bezier {
            duration: motion.slow,
            points: motion.ease,
        };
        let lifted = playback.player_lifted.get();
        Some(Self {
            mini,
            key,
            age,
            paper_y: mini.y
                * (1.0
                    - closing.unwrap_or_else(|| if lifted { 1.0 } else { TOW.progress(age, 0.0) })),
            finger: closing.or(lifted.then_some(1.0)),
            native_y: ui.view_size().height * (1.0 - native.at(age)),
        })
    }

    fn under_finger(playback: &lyrics::Playback, pull: Pull, native_y: f32) -> Option<Self> {
        let (mini, key) = playback.mini_bounds.get()?;
        Some(Self {
            mini,
            key,
            age: 0.0,
            paper_y: pull.paper_y,
            finger: Some(pull.progress),
            native_y,
        })
    }

    fn p(self) -> f32 {
        self.progress(0)
    }

    fn progress(self, delay: usize) -> f32 {
        self.finger
            .unwrap_or_else(|| TOW.progress(self.age, beat(delay)))
    }

    fn keyframe_interval(self, delay: usize) -> Option<(f32, f32, f32)> {
        if self.finger.is_some() {
            return None;
        }
        let t = (self.age - beat(delay)).clamp(0.0, TOW.seconds);
        let step = TOW.seconds / (TOW.seconds * 80.0).round();
        let frame = t / step;
        let lower = frame.floor();
        Some((
            TOW.progress(lower * step, 0.0),
            TOW.progress((lower + 1.0) * step, 0.0),
            frame - lower,
        ))
    }

    fn clock_ink(self, seconds: u64) -> f32 {
        let size = super::clock::clock_digits(seconds, 1.0);
        let columns = |progress| {
            let digits = super::clock::clock_digits(seconds, window(progress, 0.7, 0.97));
            (digits * 6 - if digits >= size - 2 { 4 } else { 0 }) as f32 / (size * 6 - 4) as f32
        };
        self.keyframe_interval(2).map_or_else(
            || columns(self.progress(2)),
            |(from, to, p)| mix(columns(from), columns(to), p),
        )
    }

    fn backdrop(self, ui: &mut Ui, root: &Handle) {
        Pose {
            y: self.paper_y - self.native_y,
            ..Pose::REST
        }
        .apply(ui, root, (0.0, 0.0));
    }

    fn cover(self, ui: &mut Ui, node: &Handle, to: Rect) {
        let from = Rect::new(
            self.mini.x + 16.0,
            self.mini.y + (self.mini.h - 40.0) * 0.5,
            40.0,
            40.0,
        );
        let mut pose = tow(from, to, self.p(), self.p());
        pose.y -= self.paper_y;
        pose.apply(ui, node, (0.0, 0.0));
    }

    fn name_pose(self, to: Rect, cover: Rect, delay: usize) -> Pose {
        let small_cover = Rect::new(
            self.mini.x + 16.0,
            self.mini.y + (self.mini.h - 40.0) * 0.5,
            40.0,
            40.0,
        );
        let small = Rect::new(
            self.mini.x + 68.0,
            self.mini.y + (self.mini.h - 39.2) * 0.5 + 2.0,
            1.0,
            21.5,
        );
        // The travelling type uses the visible font bounds rather than the line boxes.
        let pose_at = |p| {
            tow_name(
                small,
                Rect { h: 32.4, ..to },
                Some((small_cover, cover)),
                p,
                p,
                true,
            )
        };
        let progress = self.progress(delay);
        let mut pose = pose_at(progress);
        if progress > 0.0
            && progress < 0.22
            && let Some((from, to, p)) = self.keyframe_interval(delay)
        {
            // The browser interpolates its 80 Hz keyframes through the sharp bend at the cover's edge.
            pose.y = mix(pose_at(from).y, pose_at(to).y, p);
        }
        pose.y -= self.paper_y;
        pose
    }

    fn title(self, ui: &mut Ui, node: &Handle, to: Rect, cover: Rect) {
        self.name_pose(to, cover, 0).apply(ui, node, (0.0, 0.0));
    }

    fn hang(
        self,
        ui: &mut Ui,
        node: &Handle,
        title: Rect,
        cover: Rect,
        spec: (f32, f32, f32, usize),
    ) {
        let (gap, from, to, delay) = spec;
        let p = self.progress(delay);
        let lag = self
            .finger
            .map_or_else(|| self.paper_y - self.mini.y * (1.0 - p), |_| 0.0);
        Pose {
            y: self.name_pose(title, cover, delay).y + gap * (1.0 - p) + lag,
            opacity: window(p, from, to),
            ..Pose::REST
        }
        .apply(ui, node, (0.0, 0.0));
    }

    fn play(self, ui: &mut Ui, node: &Handle, to: Rect) {
        let p = self.p();
        Pose {
            x: (self.key.x - to.x) * (1.0 - p),
            y: (self.key.y - to.y) * (1.0 - p) - self.paper_y,
            sx: mix(self.key.w / to.w, 1.0, p),
            sy: mix(self.key.h / to.h, 1.0, p),
            ..Pose::REST
        }
        .apply(ui, node, (0.0, 0.0));
    }

    fn ink(self, ui: &mut Ui, node: &Handle, from: f32, to: f32, delay: usize) {
        let p = self.progress(delay);
        ui.set_view(
            node,
            &pxui::ViewTransform::DEFAULT.opacity(window(p, from, to)),
        );
    }
}

#[allow(clippy::too_many_arguments)] // Keep ticking position separate from stable player data.
pub(super) fn expanded(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    position: f64,
    catalog: &Catalog,
    size: (f32, f32),
    selected_tab: usize,
    playback: &lyrics::Playback,
    backing: f32,
    present: bool,
    drag_allowed: bool,
    intent: &mut Option<Intent>,
) -> f32 {
    let favorite = player.current_id.map(|id| {
        (
            id,
            catalog
                .row_index(id)
                .is_some_and(|i| catalog.row(i).favorite),
        )
    });
    // Swift `artworkRegionHeight`: what the fixed rows leave, never below 124.
    let region = (size.1
        - (48.0 + 86.0 + 10.0 + 16.0 + 50.6 + 14.0 + 72.0 + 14.0 + 56.0 + 21.4 + 14.0 + 48.0))
        .max(124.0);
    let art_size = (size.0 - 32.0).min(region - 4.0).clamp(1.0, 358.0);
    // the sheet fills the content area; a window inset above it (the desktop title bar) stays clear, as the shell's padding keeps it
    let inset = (ui.content_rect().h - size.1).max(0.0);
    let top = ui.content_rect().y + inset;
    let left = ui.content_rect().x;
    let cover_rect = Rect::new(
        left + (size.0 - art_size) * 0.5,
        top + 48.0 + 4.0 + (region - 4.0 - art_size) * 0.5,
        art_size,
        art_size,
    );
    let title_rect = Rect::new(left + 16.0, top + 48.0 + region + 16.0, 1.0, 27.6);
    let entrance = present.then(|| Opening::start(ui, playback)).flatten();
    let closing = playback.player_closing.get();
    let landed =
        closing.is_some_and(|(start, glide)| (ui.now() - start) as f32 >= glide.duration());
    let display = playback.track_turn.get().display(player, catalog);
    let change = now::turn::TrackTurn::sample(&playback.track_turn, ui, &display, catalog);
    let mut above = if present { 1.0 } else { 0.0 };
    let mut body = |ui: &mut Ui| {
        let root = ui.node(
            "player",
            Node::column()
                .w(Size::Grow)
                .h_px(size.1)
                .margin(Edges::ZERO.t(inset)),
        );
        let hand = if present && drag_allowed && closing.is_none() && entrance.is_none() {
            playback
                .phone_tab_drag
                .borrow_mut()
                .show(ui, &root, playback, intent)
        } else {
            None
        };
        let visible = hand.map_or(playback.phone, |hand| hand.to);
        let pull = if present && drag_allowed && closing.is_none() {
            playback
                .mini_bounds
                .get()
                .and_then(|(mini, _)| player_pull(ui, &root, mini.y - top, false))
        } else if !present {
            playback.player_pull.get()
        } else {
            None
        };
        let close = present && (landed || pull.is_some_and(|pull| pull.committed));
        if close {
            *intent = Some(Intent::TogglePlayer);
        }
        let opening = pull
            .and_then(|p| {
                Opening::under_finger(playback, p, entrance.map_or(0.0, |open| open.native_y))
            })
            .or(entrance);
        above = if close {
            0.0
        } else {
            opening.map_or(above, Opening::p)
        };
        let change = change.filter(|_| opening.is_none());
        ui.within(&root, &mut |ui| {
            let sheet = ui.view_of("player-motion", &crate::motion::always(), |ui| {
                let screen = ui.view_size();
                let paper = ui.node(
                    "player-paper",
                    Node::stack()
                        .at(-left, -top)
                        .w_px(screen.width)
                        .h_px(screen.height)
                        .look(PAPER_FILL),
                );
                if opening.is_some_and(|opening| opening.paper_y > 0.0) {
                    ui.node(
                        "player-edge",
                        Node::stack()
                            .at(-left, -top)
                            .w_px(screen.width)
                            .h_px(1.0)
                            .look(LINE_FILL),
                    );
                }
                #[cfg(debug_assertions)]
                crate::motion::name_reference_pose(
                    "player-sheet",
                    &paper,
                    if close { 0.0 } else { 1.0 },
                );
                #[cfg(not(debug_assertions))]
                let _ = paper;
                if let Some(scene) = opening {
                    let p = scene.p();
                    if p < 0.35 && !display.artist.is_empty() {
                        let name = scene.name_pose(title_rect, cover_rect, 0);
                        let artist = ui.view_of(
                            "mini-byline-motion",
                            &(display.revision, display.current_id),
                            |ui| {
                                ui.label(display.artist, ROW_NOTE);
                            },
                        );
                        ui.set_node_layout(
                            &artist,
                            &Node::column()
                                .at(16.0, 0.0)
                                .w_px((size.0 - 132.0).max(1.0))
                                .h_px(18.2)
                                .z(2),
                        );
                        Pose {
                            x: name.x,
                            y: title_rect.y - top + name.y + 21.0,
                            opacity: 1.0 - window(p, 0.05, 0.35),
                            ..Pose::REST
                        }
                        .apply(ui, &artist, (0.0, 0.0));
                        ui.paint_only_view(&artist);
                    }
                }
                if let Some(scene) = opening {
                    let p = scene.p();
                    let part = if player.duration > 0.0 {
                        (position / player.duration).clamp(0.0, 1.0) as f32
                    } else {
                        0.0
                    };
                    if part > 0.003 && p < 1.0 {
                        let (x, y, width) = if playback.phone == NowTab::Cover {
                            (
                                16.0,
                                title_rect.y + 50.6 + 14.0 + 72.0 + 14.0 + 53.0,
                                size.0 - 32.0,
                            )
                        } else {
                            (
                                62.0,
                                top + size.1 - 86.0 - 58.0 - 22.0 - 1.5,
                                size.0 - 130.0,
                            )
                        };
                        let ink = ui.view_of("player-time-ink", &0, |ui| {
                            ui.node(
                                "ink",
                                Node::stack().w(Size::Grow).h(Size::Grow).look(INK_FILL),
                            );
                        });
                        ui.set_node_layout(
                            &ink,
                            &Node::stack().at(0.0, 0.0).w_px(size.0).h_px(3.0).z(3),
                        );
                        Pose {
                            x: mix(scene.mini.x - left, x, p),
                            y: mix(scene.mini.y - 1.0, y, p) - top - scene.paper_y,
                            sx: part * mix(1.0, width.max(0.0) / size.0, p),
                            sy: mix(2.0 / 3.0, 1.0, p),
                            opacity: 1.0 - window(p, 0.97, 1.0),
                        }
                        .apply(ui, &ink, (0.0, 0.0));
                        ui.paint_only_view(&ink);
                    }
                }
                let header = ui.view_of(
                    "player-header-motion",
                    &(
                        player.revision,
                        player.current_id,
                        player.route,
                        player.context.as_ptr() as usize,
                        player.context.len(),
                    ),
                    |ui| {
                        ui.row(
                            Node::row()
                                .w(Size::Grow)
                                .h_px(48.0)
                                .pad_x(6.0)
                                .align(Align::Center),
                            |ui| {
                                let left = container(
                                    ui,
                                    "close-holder",
                                    Axis::Row,
                                    Size::Px(88.0),
                                    Size::Px(44.0),
                                    &PAPER_FILL,
                                );
                                ui.within(&left, &mut |ui| {
                                    if ui
                                        .icon_button(
                                            "close-player",
                                            icon_drawing(Icon::Down),
                                            "Close now playing",
                                            &ICON_44.look(&ICON_LOOKS),
                                        )
                                        .clicked
                                    {
                                        if ui.tokens().reduced_motion {
                                            *intent = Some(Intent::TogglePlayer);
                                        } else if closing.is_none() {
                                            let progress = opening.map_or(1.0, Opening::p);
                                            let way =
                                                Glide::new(TOW.quicker(0.82), progress, None, 0.0);
                                            playback.player_closing.set(Some((ui.now(), way)));
                                            ui.request_frame();
                                        }
                                    }
                                });
                                ui.row(
                                    Node::row()
                                        .w(Size::Grow)
                                        .h_px(44.0)
                                        .gap(4.0)
                                        .center()
                                        .role(Role::Label),
                                    |ui| {
                                        ui.label("Playing from", CAPTION);
                                        ui.label(player.context, TEXT_13.weight(500).color(INK));
                                    },
                                );
                                // The native Apple audio route picker and track actions each have a 44-point key.
                                super::transport::route_key(ui, player, intent);
                                if let Some(id) = player.current_id {
                                    let more = ui.icon_button(
                                        "track-actions",
                                        icon_sized(Icon::More, 22.0),
                                        "Track actions",
                                        &ICON_44.look(&ICON_LOOKS),
                                    );
                                    if more.clicked {
                                        let at = ui.rect(&more.handle);
                                        *intent = Some(Intent::SongMenu(
                                            0,
                                            id,
                                            super::songs::NOW_MENU,
                                            (at.x + at.w - 44.0, at.y + at.h),
                                        ));
                                    }
                                } else {
                                    ui.node("actions-slot", Node::column().w_px(44.0).h_px(44.0));
                                }
                            },
                        );
                    },
                );
                ui.set_node_layout(&header, &Node::column().w(Size::Grow).h_px(48.0));
                if let Some(opening) = opening {
                    opening.ink(ui, &header, 0.5, 0.95, 0);
                } else {
                    ui.set_view(&header, &pxui::ViewTransform::DEFAULT.opacity(1.0));
                }
                now::tabs::Tabs::show(
                    &playback.phone_tabs,
                    ui,
                    if visible == NowTab::Cover {
                        NowTab::Cover
                    } else {
                        NowTab::Lyrics
                    },
                    size.0,
                    hand.filter(|hand| hand.artwork().is_some()).map_or(
                        now::tabs::PaneMotion::Phone { shared: true },
                        |hand| now::tabs::PaneMotion::Drive {
                            from: hand.from,
                            p: hand.p,
                            shared: true,
                        },
                    ),
                    |ui| {
                        if matches!(visible, NowTab::Lyrics | NowTab::Info) {
                            details(
                                ui,
                                player,
                                catalog,
                                playback,
                                (visible, hand),
                                size.0,
                                position,
                                intent,
                            );
                        } else {
                            cover::pane(
                                ui, player, &display, catalog, playback, size, position, present,
                                opening, change, favorite, title_rect, cover_rect, region, intent,
                            );
                        }
                    },
                );
                let progress = playback
                    .phone_tabs
                    .get()
                    .shared_pose(ui.now())
                    .or_else(|| hand.and_then(tab_drag::Pose::artwork))
                    .filter(|_| opening.is_none());
                for face in &playback.phone_art {
                    face.get().visible(ui, progress.is_none());
                }
                if let Some((p, detail)) = progress {
                    let size = if ui.view_size().height <= 700.0 {
                        44.0
                    } else {
                        48.0
                    };
                    let small = Rect::new(left + 16.0, top + 48.0, size, size);
                    let small_name = Rect::new(
                        small.x + size + 12.0,
                        small.y + (size - 39.2) * 0.5,
                        1.0,
                        21.0,
                    );
                    let pose = crate::motion::tow_name(
                        small_name,
                        title_rect,
                        Some((small, cover_rect)),
                        p,
                        p,
                        true,
                    );
                    let y = title_rect.y + pose.y - small_name.y;
                    for (i, face) in playback.phone_art.iter().enumerate() {
                        if let Some(heart) = face.get().heart {
                            ui.set_view(
                                &heart,
                                &pxui::ViewTransform::DEFAULT
                                    .offset(0.0, y)
                                    .opacity(i as f32),
                            );
                        }
                    }
                    let body_y = title_rect.y
                        + crate::motion::tow_name(
                            small_name,
                            title_rect,
                            Some((small, cover_rect)),
                            1.0 - detail,
                            1.0 - detail,
                            true,
                        )
                        .y
                        - small_name.y;
                    playback.phone_chrome.get().paint(
                        ui,
                        progress,
                        if hand.is_some() {
                            tab_drag::STRIP_WIDTH
                        } else {
                            ui.view_size().width
                        },
                        body_y,
                        true,
                    );
                    playback.phone_fly.set(now::tabs::fly(
                        ui,
                        &display,
                        catalog,
                        (left, top),
                        (small, cover_rect),
                        (small_name, title_rect),
                        p,
                        true,
                    ));
                } else if opening.is_none() {
                    playback
                        .phone_chrome
                        .get()
                        .paint(ui, None, size.0, 0.0, true);
                    for face in &playback.phone_art {
                        if let Some(heart) = face.get().heart {
                            ui.set_view(&heart, &pxui::ViewTransform::DEFAULT.opacity(1.0));
                        }
                    }
                }
                if progress.is_none() {
                    playback.phone_fly.set(playback.phone_fly.get().map(|view| {
                        let view = view.and_then(|node| ui.paint_only_view(&node));
                        if let Some(node) = view {
                            ui.set_view(&node, &pxui::ViewTransform::DEFAULT.opacity(0.0));
                        }
                        view
                    }));
                }
                // Swift `WavePlaybackKeys`: prev / play / next fill an 86 pt bar.
                let key = ((size.0 - 8.0) / 3.0).max(1.0);
                let keys = ui.view_of(
                    "phone-transport",
                    &(player.playing, player.waiting, key.to_bits()),
                    |ui| {
                        ui.row(
                            Node::row()
                                .w(Size::Grow)
                                .h_px(86.0)
                                .gap(2.0)
                                .padding(Edges::new(2.0, 2.0, 2.0, 0.0))
                                .look(SELECTED_FILL),
                            |ui| {
                                if ui
                                    .icon_button(
                                        "previous",
                                        icon_sized(Icon::Previous, 28.0),
                                        "Previous",
                                        &icon_key(key, 84.0).look(&PLAY_KEY_LOOKS),
                                    )
                                    .clicked
                                {
                                    *intent = Some(Intent::Previous);
                                }
                                let play = ui.view_of(
                                    "play-motion",
                                    &(player.playing, player.waiting, key.to_bits()),
                                    |ui| {
                                        play(ui, player, (key, 84.0), 28.0, intent);
                                    },
                                );
                                ui.set_node_layout(&play, &Node::column().w_px(key).h_px(84.0));
                                playback.phone_play.set(Some(play));
                                if ui
                                    .icon_button(
                                        "next",
                                        icon_sized(Icon::Next, 28.0),
                                        "Next",
                                        &icon_key(key, 84.0).look(&PLAY_KEY_LOOKS),
                                    )
                                    .clicked
                                {
                                    *intent = Some(Intent::Next);
                                }
                            },
                        );
                        ui.retain_view_on_resize();
                    },
                );
                ui.set_node_layout(&keys, &Node::column().w(Size::Grow).h_px(86.0));
                if let Some(play) = playback.phone_play.get() {
                    if let Some(opening) = opening {
                        opening.play(
                            ui,
                            &play,
                            Rect::new(left + key + 4.0, top + size.1 - 84.0, key, 84.0),
                        );
                    } else {
                        Pose::REST.apply(ui, &play, (0.0, 0.0));
                    }
                }
            });
            ui.set_node_layout(&sheet, &Node::column().w(Size::Grow).h(Size::Grow));
            if close {
                Pose {
                    opacity: 0.0,
                    ..Pose::REST
                }
                .apply(ui, &sheet, (0.0, 0.0));
            } else if let Some(opening) = opening {
                opening.backdrop(ui, &sheet);
            } else {
                Pose::REST.apply(ui, &sheet, (0.0, 0.0));
            }
            if !close && let Some(scene) = opening.filter(|scene| scene.p() < 0.8) {
                let size = ui.view_size();
                let tab = scene.mini.y + scene.mini.h;
                let bottom = (size.height - tab - 55.0).max(0.0);
                let deck = ui.view_of("nav-over-player", &(selected_tab, bottom.to_bits()), |ui| {
                    rule(ui, "nav-divider", false);
                    ui.row(Node::row().h_px(54.0).look(PAPER_FILL), |ui| {
                        ui.tabs(
                            "main-tabs",
                            &compact::MAIN_TABS,
                            Some(selected_tab),
                            &compact::TABBAR,
                        );
                    });
                    ui.node(
                        "deck-safe-area",
                        Node::row().h_px(bottom).look(SELECTED_FILL),
                    );
                });
                let displacement = (size.height - scene.mini.y + 8.0) * window(scene.p(), 0.0, 0.8);
                ui.set_node_layout(
                    &deck,
                    &Node::column()
                        .at(0.0, tab)
                        .w(Size::Grow)
                        .h(Size::Fit)
                        .look(PAPER_FILL),
                );
                Pose {
                    y: displacement - scene.native_y,
                    ..Pose::REST
                }
                .apply(ui, &deck, (0.0, 0.0));
                ui.paint_only_view(&deck);
                #[cfg(debug_assertions)]
                crate::motion::name_reference_pose("player-deck", &deck, 1.0);
            }
        });
    };
    if !present {
        let preview = ui.view_of("player-lift-preview", &crate::motion::always(), &mut body);
        ui.set_node_layout(
            &preview,
            &Node::column().at(left, 0.0).w_px(size.0).h(Size::Fit),
        );
        ui.paint_only_view(&preview);
        return above;
    }
    ui.modal_surfaces(Some(Rgba::default()), Some(Rgba::default()));
    let open = ui.modal("expanded-player", &PLAYER_SHEET, |ui| {
        let surface = ui.view_of("player-surface", &crate::motion::always(), &mut body);
        action_menu::give_way(ui, &surface, backing);
    });
    if !open.open && intent.is_none() {
        *intent = Some(Intent::TogglePlayer);
    }
    if open.open { above } else { 0.0 }
}

#[allow(clippy::too_many_arguments)] // The tab pose is independent of the playback snapshot.
fn details(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    catalog: &Catalog,
    playback: &lyrics::Playback,
    (visible, drag): (NowTab, Option<tab_drag::Pose>),
    width: f32,
    position: f64,
    intent: &mut Option<Intent>,
) {
    ui.column(Node::column().h(Size::Grow), |ui| {
        now::lyrics_header(
            ui,
            player,
            catalog,
            lyrics::Place::Phone,
            width,
            Some(&playback.phone_art[1]),
            intent,
        );
        let slide = drag.filter(|hand| hand.marker().is_some());
        let content = now::tabs::Tabs::show(
            &playback.phone_details,
            ui,
            visible,
            if slide.is_some() {
                tab_drag::STRIP_WIDTH
            } else {
                width
            },
            slide.map_or(now::tabs::PaneMotion::Phone { shared: false }, |hand| {
                now::tabs::PaneMotion::Drive {
                    from: hand.from,
                    p: hand.p,
                    shared: false,
                }
            }),
            |ui| {
                if visible == NowTab::Info {
                    now::facts(ui, player, catalog, lyrics::Place::Phone, width, intent);
                } else {
                    lyrics::body(
                        ui,
                        player,
                        catalog,
                        playback,
                        lyrics::Place::Phone,
                        width,
                        position,
                        intent,
                    );
                }
            },
        );
        let bar = ui.view_of("detail-bar", &crate::motion::always(), |ui| {
            rule(ui, "lyrics-scrub-divider", false);
            ui.row(
                Node::row()
                    .h_px(43.0)
                    .gap(12.0)
                    .pad_x(16.0)
                    .align(Align::Center),
                |ui| {
                    small_clock(
                        ui,
                        "lyrics-elapsed",
                        position.max(0.0) as u64,
                        false,
                        34.0,
                        SECONDARY,
                    );
                    transport::seek_track(ui, player, position, intent);
                    small_clock(
                        ui,
                        "lyrics-remaining",
                        (player.duration - position).max(0.0) as u64,
                        true,
                        40.0,
                        SECONDARY,
                    );
                },
            );
            if visible == NowTab::Lyrics && playback.tools_visible() {
                lyrics::toolbar(ui, player, catalog, playback, lyrics::Place::Phone, intent);
            } else {
                ui.row(
                    Node::row()
                        .h_px(48.0)
                        .margin(Edges::new(16.0, 0.0, 16.0, 10.0))
                        .gap(2.0)
                        .pad(2.0)
                        .look(SELECTED_FILL),
                    |ui| {
                        let marker = drag.map(tab_drag::Pose::key);
                        let moving = marker
                            .is_none()
                            .then(|| playback.phone_details.get().picked_key(ui.now()))
                            .flatten();
                        let key_w = ((width - 40.0) / 3.0).max(0.0);
                        if let Some((column, _)) = moving {
                            let plate = ui.view_of("moving-tab-plate", &0, |ui| {
                                ui.node(
                                    "ink",
                                    Node::stack().w(Size::Grow).h(Size::Grow).look(INK_FILL),
                                );
                            });
                            ui.set_node_layout(
                                &plate,
                                &Node::stack()
                                    .at(2.0 + column * (key_w + 2.0), 2.0)
                                    .w_px(key_w)
                                    .h_px(44.0)
                                    .z(1),
                            );
                            ui.paint_only_view(&plate);
                        }
                        for (i, (key, label, tab)) in [
                            ("cover", "Cover", NowTab::Cover),
                            ("lyrics", "Lyrics", NowTab::Lyrics),
                            ("info", "Info", NowTab::Info),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            let selected = tab == playback.phone;
                            let at = 2.0 + i as f32 * (key_w + 2.0);
                            let look = if moving.is_some() {
                                &MODE_KEY_TRANSIT
                            } else {
                                &MODE_KEY_LOOKS
                            };
                            let response =
                                ui.button(key, label, &MODE_KEY.look(look).selected(selected));
                            if selected && let Some((_, ink)) = moving {
                                let button = ui.node_layout(&response.handle).z(2);
                                ui.set_node_layout(&response.handle, &button);
                                let lettering = ui.view_of("moving-tab-label", &tab, |ui| {
                                    ui.row(
                                        Node::row().w(Size::Grow).h(Size::Grow).center(),
                                        |ui| {
                                            ui.label(label, TEXT_14.color(PAPER));
                                        },
                                    );
                                });
                                ui.set_node_layout(
                                    &lettering,
                                    &Node::stack().at(at, 2.0).w_px(key_w).h_px(44.0).z(3),
                                );
                                ui.set_view(&lettering, &pxui::ViewTransform::DEFAULT.opacity(ink));
                                ui.paint_only_view(&lettering);
                            }
                            if response.clicked {
                                *intent = Some(Intent::Lyrics(LyricsAction::Phone(tab)));
                            }
                        }
                        if let Some(column) = marker {
                            drag_key_ink(ui, width - 32.0, key_w, column);
                        }
                    },
                );
            }
        });
        ui.set_node_layout(&bar, &Node::column().w(Size::Grow));
        playback.phone_chrome.set(now::tabs::Chrome {
            high: Some(content),
            high_bar: Some(bar),
            ..playback.phone_chrome.get()
        });
    });
}

/// The foreground follows the finger while the real tab controls keep their normal hit boxes and semantics.
fn drag_key_ink(ui: &mut Ui, width: f32, key_w: f32, column: f32) {
    let bed = ui.node(
        "drag-key-ink",
        Node::stack().at(0.0, 0.0).w_px(width).h_px(48.0).z(4),
    );
    let step = key_w + 2.0;
    ui.canvas(&bed, move |paint, rect| {
        paint.fill(rect, Fill::new(Rgba::token(SELECTED)));
        for i in 0..3 {
            let x = rect.x + 2.0 + i as f32 * step;
            paint.fill(
                Rect::new(x, rect.y + 2.0, key_w, 44.0),
                Fill::new(Rgba::token(KEY)),
            );
        }
        let x = rect.x + 2.0 + column * step;
        paint.fill(
            Rect::new(x, rect.y + 2.0, key_w, 44.0),
            Fill::new(Rgba::token(INK)),
        );
    });
    ui.within(&bed, &mut |ui| {
        for (i, label) in ["Cover", "Lyrics", "Info"].into_iter().enumerate() {
            let x = 2.0 + i as f32 * step;
            let ink = if (column - i as f32).abs() < 0.5 {
                PAPER
            } else {
                INK
            };
            let word = ui.node(
                i as i64,
                Node::row().at(x, 2.0).w_px(key_w).h_px(44.0).center(),
            );
            ui.within(&word, &mut |ui| {
                ui.label(label, TEXT_14.color(ink).role(Role::Unknown));
            });
        }
        #[cfg(debug_assertions)]
        {
            let plate = ui.node(
                "marker-measurement",
                Node::stack()
                    .at(2.0 + column * step, 2.0)
                    .w_px(key_w)
                    .h_px(44.0),
            );
            crate::motion::name_reference_pose("phone-swipe-marker", &plate, 1.0);
        }
    });
}

#[cfg(test)]
mod choreography_tests {
    use super::*;

    #[test]
    fn opening_title_rounds_the_edge_on_the_reference_frames() {
        let scene = Opening {
            mini: Rect::new(0.0, 726.0, 326.0, 63.0),
            key: Rect::new(326.0, 726.0, 64.0, 63.0),
            age: 0.03,
            paper_y: 0.0,
            finger: None,
            native_y: 0.0,
        };
        let title = Rect::new(16.0, 458.0, 312.0, 27.6);
        let cover = Rect::new(16.0, 68.0, 358.0, 358.0);
        let visible_y = title.y + scene.name_pose(title, cover, 0).y;
        assert!((visible_y - 754.3).abs() < 1.0, "{visible_y}");
    }
}
