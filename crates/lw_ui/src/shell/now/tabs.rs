//! Moving Now Playing panes retain outgoing paint while the new pane takes input.
use super::*;
use crate::motion::{Glide, MOVE, TOW, Timing};
use std::cell::Cell;

#[derive(Clone, Copy)]
struct Travel {
    since: f64,
    x: Glide,
    ink: Glide,
}

impl Travel {
    fn new(timing: Timing, now: f64, place: (f32, f32), target: (f32, f32)) -> Self {
        Self {
            since: now,
            x: Glide::new(timing, place.0, None, target.0),
            ink: Glide::new(timing, place.1, None, target.1),
        }
    }

    fn toward(self, timing: Timing, now: f64, target: (f32, f32)) -> Self {
        let t = (now - self.since) as f32;
        Self {
            since: now,
            x: self.x.take_over(t, timing, target.0),
            ink: self.ink.take_over(t, timing, target.1),
        }
    }

    fn reading(self, now: f64) -> (f32, f32, bool) {
        let t = (now - self.since) as f32;
        let moving = t < self.x.duration().max(self.ink.duration());
        (
            self.x.at(t).place,
            self.ink.at(t).place.clamp(0.0, 1.0),
            moving,
        )
    }
}

#[derive(Clone, Copy, Default)]
struct Pane {
    painted: Option<Handle>,
    travel: Option<Travel>,
}

#[derive(Clone, Copy)]
pub(in crate::shell) enum PaneMotion {
    Shared,
    Phone { shared: bool },
    Fade,
    Drive { from: NowTab, p: f32, shared: bool },
}

fn pane_index(tab: NowTab) -> usize {
    match tab {
        NowTab::Queue | NowTab::Cover => 0,
        NowTab::Lyrics => 1,
        NowTab::Info => 2,
    }
}

#[derive(Clone, Copy, Default)]
pub(in crate::shell) struct Tabs {
    selected: Option<usize>,
    panes: [Pane; 3],
    details: Option<Travel>,
    marker: Option<(NowTab, Travel)>,
}

impl Tabs {
    pub(in crate::shell) fn end_drag(state: &Cell<Self>, tab: NowTab) {
        let mut scene = state.get();
        scene.selected = Some(pane_index(tab));
        state.set(scene);
    }

    pub(in crate::shell) fn panel_marker(
        state: &Cell<Self>,
        ui: &mut Ui,
        tab: NowTab,
    ) -> (f32, f32) {
        let stop = match tab {
            NowTab::Queue | NowTab::Cover => (0.0, 38.0 / 40.0),
            NowTab::Lyrics => (54.0, 35.0 / 40.0),
            NowTab::Info => (105.0, 21.0 / 40.0),
        };
        let mut scene = state.get();
        let now = ui.now();
        let travel = scene
            .marker
            .filter(|_| !ui.tokens().reduced_motion)
            .map_or_else(
                || Travel::new(MOVE, now, stop, stop),
                |(old, was)| {
                    if old == tab {
                        was
                    } else {
                        was.toward(MOVE, now, stop)
                    }
                },
            );
        let (x, w, moving) = travel.reading(now);
        scene.marker = Some((tab, travel));
        state.set(scene);
        if moving {
            ui.request_frame();
        }
        (x, w * 40.0)
    }

    pub(in crate::shell) fn at_queue(self, now: f64) -> bool {
        self.selected == Some(0)
            && self
                .panes
                .iter()
                .all(|pane| pane.travel.is_none_or(|t| !t.reading(now).2))
    }

    pub(in crate::shell) fn cover_progress(self, now: f64) -> Option<f32> {
        let (x, _, moving) = self.panes[0].travel?.reading(now);
        moving.then_some((1.0 + x).clamp(0.0, 1.0))
    }

    pub(in crate::shell) fn shared_pose(self, now: f64) -> Option<(f32, f32)> {
        let cover = self.cover_progress(now)?;
        let detail = self.details.map_or(1.0, |travel| travel.reading(now).0);
        Some((cover, detail.clamp(0.0, 1.0)))
    }

    pub(in crate::shell) fn picked_key(self, now: f64) -> Option<(f32, f32)> {
        let i = self.selected?;
        let travel = self.panes[i].travel?;
        let (x, _, moving) = travel.reading(now);
        moving.then(|| {
            (
                i as f32 - x,
                ((now - travel.since) as f32 / 0.16).clamp(0.0, 1.0),
            )
        })
    }

    pub(in crate::shell) fn show(
        state: &Cell<Self>,
        ui: &mut Ui,
        tab: NowTab,
        width: f32,
        motion: PaneMotion,
        mut body: impl FnMut(&mut Ui),
    ) -> Handle {
        let next = pane_index(tab);
        let drive = match motion {
            PaneMotion::Drive { from, p, .. } => Some((pane_index(from), p)),
            _ => None,
        };
        let shared = matches!(
            motion,
            PaneMotion::Shared
                | PaneMotion::Phone { shared: true }
                | PaneMotion::Drive { shared: true, .. }
        );
        let phone = matches!(motion, PaneMotion::Phone { .. } | PaneMotion::Drive { .. });
        let fade = matches!(motion, PaneMotion::Fade);
        let now = ui.now();
        let mut scene = state.get();
        let reduced = ui.tokens().reduced_motion;
        if reduced && !phone {
            scene = Self::default();
        }
        if drive.is_some() || reduced {
            scene.details = None;
            for pane in &mut scene.panes {
                pane.travel = None;
            }
        } else if let Some(old) = scene.selected.filter(|&old| old != next) {
            if shared {
                let to_cover = next == 0;
                let to = f32::from(!to_cover);
                let from = 1.0 - to;
                scene.details = Some(scene.details.filter(|t| t.reading(now).2).map_or_else(
                    || {
                        Travel::new(
                            TOW,
                            now + f64::from(if to_cover {
                                0.0
                            } else {
                                crate::motion::beat(2)
                            }),
                            (from, 1.0),
                            (to, 1.0),
                        )
                    },
                    |travel| travel.toward(TOW, now, (to, 1.0)),
                ));
            }
            let side = if old < next { 1.0 } else { -1.0 };
            for i in [old, next] {
                let selected = i == next;
                let (from, to) = if selected {
                    ((side, 0.0), (0.0, 1.0))
                } else {
                    ((0.0, 1.0), (-side, 0.0))
                };
                let pane = &mut scene.panes[i];
                pane.travel = Some(pane.travel.map_or_else(
                    || Travel::new(TOW, now, from, to),
                    |was| was.toward(TOW, now, to),
                ));
            }
        }
        scene.selected = Some(next);
        let pose = |i, travel: Option<Travel>| {
            if let Some((old, p)) = drive {
                let sign = if next > old { 1.0 } else { -1.0 };
                if i == old {
                    return (-sign * p, 1.0, true);
                }
                if i == next {
                    return (sign * (1.0 - p), 1.0, true);
                }
            }
            travel.map_or((0.0, 1.0, false), |t| t.reading(now))
        };
        let host = ui.view_of("now-view-stack", &crate::motion::always(), |ui| {
            let key = if phone {
                Key::from(["now-pane-cover", "now-pane-lyrics", "now-pane-info"][next])
            } else {
                Key::Id(next as i64 + 2)
            };
            let visible = ui.view_of(key, &crate::motion::always(), &mut body);
            let panel = &mut scene.panes[next];
            panel.painted = Some(visible);
            let (x, alpha, moving) = pose(next, panel.travel);
            ui.set_node_layout(&visible, &Node::column().w(Size::Grow).h(Size::Grow));
            if phone || !shared {
                transform(
                    ui,
                    &visible,
                    if shared { 0.0 } else { x * width },
                    if fade { alpha } else { 1.0 },
                );
            }
            if moving && drive.is_none() {
                ui.request_frame();
            } else {
                panel.travel = None;
            }
            for (index, panel) in scene.panes.iter_mut().enumerate() {
                if index == next {
                    continue;
                }
                let (x, alpha, moving) = pose(index, panel.travel);
                if (moving || phone)
                    && let Some(view) = panel.painted.and_then(|view| ui.paint_only_view(&view))
                {
                    if phone || !shared {
                        transform(
                            ui,
                            &view,
                            if shared { 0.0 } else { x * width },
                            if !moving {
                                0.0
                            } else if fade {
                                alpha
                            } else {
                                1.0
                            },
                        );
                    }
                    panel.painted = Some(view);
                    if moving && drive.is_none() {
                        ui.request_frame();
                    } else if !moving {
                        // A swipe can return to this pane without rebuilding its paint or losing scroll.
                        panel.travel = None;
                    }
                } else {
                    *panel = Pane::default();
                }
            }
        });
        state.set(scene);
        let layout = Node::stack().w(Size::Grow).h(Size::Grow);
        let layout = if drive.is_some() || scene.panes.iter().any(|pane| pane.travel.is_some()) {
            layout.flags(Flags::CLIP)
        } else {
            layout
        };
        ui.set_node_layout(&host, &layout);
        host
    }
}

fn transform(ui: &mut Ui, node: &Handle, x: f32, alpha: f32) {
    ui.set_view(
        node,
        &pxui::ViewTransform::DEFAULT.offset(x, 0.0).opacity(alpha),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_phone_selected_plate_stays_in_place_on_reversal() {
        let forward = Travel::new(TOW, 0.0, (1.0, 0.0), (0.0, 1.0));
        let leaving = Travel::new(TOW, 0.0, (0.0, 1.0), (-1.0, 0.0));
        let mut scene = Tabs {
            selected: Some(2),
            ..Tabs::default()
        };
        scene.panes[2].travel = Some(forward);
        let position = scene.picked_key(0.12).unwrap().0;
        scene.selected = Some(1);
        scene.panes[1].travel = Some(leaving.toward(TOW, 0.12, (0.0, 1.0)));
        assert!((scene.picked_key(0.12).unwrap().0 - position).abs() < 0.001);
    }

    #[test]
    fn changing_lyrics_tabs_carries_the_outgoing_pose_and_speed() {
        let on = Travel::new(TOW, 1.0, (1.0, 0.0), (0.0, 1.0));
        let reverse = on.toward(TOW, 1.12, (-1.0, 0.0));
        assert_eq!(reverse.reading(1.12), on.reading(1.12));
        assert!((reverse.x.at(0.0).speed - on.x.at(0.12).speed).abs() < 0.001);
        assert_eq!(reverse.reading(2.0), (-1.0, 0.0, false));
    }
}

#[derive(Clone, Copy, Default)]
pub(in crate::shell) struct Faces {
    pub cover: Option<Handle>,
    pub names: Option<Handle>,
    pub heart: Option<Handle>,
}

impl Faces {
    pub(in crate::shell) fn visible(self, ui: &mut Ui, visible: bool) {
        for face in [self.cover, self.names].into_iter().flatten() {
            ui.set_view(
                &face,
                &pxui::ViewTransform::DEFAULT.opacity(f32::from(visible)),
            );
        }
    }
}

/// The panes share a stationary header and controls while their contents move independently.
#[derive(Clone, Copy, Default)]
pub(in crate::shell) struct Chrome {
    pub low: [Option<Handle>; 2],
    pub high: Option<Handle>,
    pub low_bar: [Option<Handle>; 2],
    pub high_bar: Option<Handle>,
}

impl Chrome {
    pub(in crate::shell) fn paint(
        self,
        ui: &mut Ui,
        poses: Option<(f32, f32)>,
        width: f32,
        title_y: f32,
        phone: bool,
    ) {
        let (p, detail) = poses.map_or((0.0, 1.0), |(cover, detail)| (1.0 - cover, detail));
        for (part, (handles, x, y, alpha)) in [
            (
                self.low,
                -width * p,
                0.0,
                if phone {
                    1.0
                } else {
                    1.0 - crate::motion::window(p, 0.0, 0.5)
                },
            ),
            (
                [self.high, None],
                width * (1.0 - detail),
                (title_y - if phone { 44.0 } else { 40.0 }).max(0.0),
                crate::motion::window(detail, 0.6, 0.95),
            ),
            (
                self.low_bar,
                0.0,
                0.0,
                1.0 - crate::motion::window(p, 0.1, 0.6),
            ),
            (
                [self.high_bar, None],
                0.0,
                0.0,
                crate::motion::window(p, 0.3, 0.8),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            for handle in handles.into_iter().flatten() {
                let clip = if phone && poses.is_some() && part == 1 {
                    let frame = ui.rect(&handle);
                    (frame.w > 0.0 && frame.h > 0.0)
                        .then(|| Rect::new(frame.x, frame.y, frame.w, frame.h + 44.0))
                } else {
                    None
                };
                ui.set_view(
                    &handle,
                    &pxui::ViewTransform::DEFAULT
                        .offset(
                            if poses.is_some() { x } else { 0.0 },
                            if poses.is_some() { y } else { 0.0 },
                        )
                        .opacity(if poses.is_some() { alpha } else { 1.0 })
                        .clip(clip),
                );
            }
        }
    }
}

/// The two panes leave their laid-out roles in place while one copy travels above them.
pub(in crate::shell) fn fly(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    catalog: &Catalog,
    origin: (f32, f32),
    covers: (Rect, Rect),
    names: (Rect, Rect),
    progress: f32,
    phone: bool,
) -> [Option<Handle>; 4] {
    use crate::motion::{tow, tow_name};
    let (a, b) = covers;
    let (small, big) = names;
    let width = if phone {
        (ui.view_size().width - 72.0).max(1.0)
    } else {
        243.0
    };
    let artwork = player.artwork.map_or(0, crate::artwork::Images::revision);
    let library = std::sync::Arc::as_ptr(&catalog.library) as usize;
    let scale = (b.w.to_bits(), width.to_bits());
    let row = player.current_id.and_then(|id| catalog.row_index(id));
    let art = ui.view_of(
        "view-travelling-cover",
        &(row, artwork, library, scale),
        |ui| {
            super::super::compact_player::artwork(ui, catalog, player, row, b.w);
        },
    );
    ui.set_node_layout(
        &art,
        &Node::stack()
            .at(b.x - origin.0, b.y - origin.1)
            .w_px(b.w)
            .h_px(b.h),
    );
    tow(a, b, progress, progress).apply(ui, &art, (0.0, 0.0));
    ui.paint_only_view(&art);
    let large_text = Label::BODY
        .size(if phone { 24.0 } else { 19.0 })
        .weight(500)
        .tracking(if phone { TIGHT_3 } else { -0.015 })
        .line_height(big.h);
    let title = ui.view_of(
        "view-travelling-name",
        &(player.revision, row, library, scale),
        |ui| {
            let title = ui.node(
                "title",
                Node::stack().w(Size::Grow).h_px(big.h).look(INK_TEXT),
            );
            ui.text_line_box(&title, player.title, large_text.ellipsis(), &[])
                .expect("track name");
        },
    );
    ui.set_node_layout(
        &title,
        &Node::column()
            .at(big.x - origin.0, big.y - origin.1)
            .w_px(width)
            .h(Size::Fit),
    );
    let small_width = ui
        .view_size()
        .width
        .min(if phone { f32::MAX } else { 319.0 })
        - 2.0 * if phone { 16.0 } else { 20.0 }
        - a.w
        - 58.0;
    let mut font = ui.text_service();
    let small_ink = font
        .width(player.title, TEXT_15.weight(500).tracking(-0.005), None)
        .unwrap_or(0.0);
    let big_ink = font.width(player.title, large_text, None).unwrap_or(0.0);
    let clipped = small_ink <= 0.0 || small_ink > small_width || big_ink <= 0.0 || big_ink > width;
    let small = Rect::new(small.x, small.y, small_ink, small.h);
    let big = Rect::new(big.x, big.y, big_ink, big.h);
    let pose = tow_name(small, big, Some(covers), progress, progress, clipped);
    pose.apply(ui, &title, (0.0, 0.0));
    let mut parts = [Some(art), Some(title), None, None];
    for (small_credit, name, opacity) in [
        (false, big, crate::motion::window(progress, 0.5, 0.95)),
        (true, small, 1.0 - crate::motion::window(progress, 0.0, 0.3)),
    ] {
        let lyrics_width = if small_credit {
            (ui.view_size()
                .width
                .min(if phone { f32::MAX } else { 319.0 })
                - 142.0)
                .max(1.0)
        } else {
            width
        };
        let credit = ui.view_of(
            if small_credit {
                "moving-small-credits"
            } else {
                "moving-cover-credits"
            },
            &(player.revision, row, library, lyrics_width.to_bits()),
            |ui| {
                byline::single(
                    ui,
                    player,
                    catalog,
                    lyrics_width,
                    if small_credit {
                        TEXT_13.line_height(18.2)
                    } else {
                        TEXT_14.line_height(19.6)
                    },
                    !small_credit,
                    &mut None,
                );
            },
        );
        ui.set_node_layout(
            &credit,
            &Node::column()
                .at(
                    name.x - origin.0,
                    name.y + name.h - origin.1 + if small_credit { 0.0 } else { 2.0 },
                )
                .w_px(lyrics_width),
        );
        ui.set_view(
            &credit,
            &pxui::ViewTransform::DEFAULT
                .offset(big.x + pose.x - name.x, big.y + pose.y - name.y)
                .opacity(opacity),
        );
        ui.paint_only_view(&credit);
        parts[2 + usize::from(small_credit)] = Some(credit);
    }
    ui.paint_only_view(&title);
    #[cfg(debug_assertions)]
    {
        crate::motion::name_reference_pose("player-tab-cover", &art, 1.0);
        crate::motion::name_reference_pose("player-tab-title", &title, 1.0);
    }
    parts
}
