//! Search keeps its last plate pose when interrupted.
use super::super::*;
use crate::motion::{Glide, Plate, Pose, REDUCED, TOW, beat, mix, plate, window};
use std::cell::Cell;

#[derive(Clone, Copy)]
struct Scene {
    start: f64,
    track: Glide,
    backing: Glide,
    from: Rect,
    to: Rect,
    closing: bool,
    settled: bool,
}

#[derive(Default)]
pub(in crate::shell) struct SearchPlate {
    opener: Cell<Option<Handle>>,
    scene: Cell<Option<Scene>>,
    pending: Cell<Option<(Route, Rect, f64)>>,
    arrival: Cell<Option<(Route, Rect, f64)>>,
    paper: Cell<Option<(Rect, Rect, f32)>>,
    print: Cell<Option<(i64, Handle)>>,
}

impl SearchPlate {
    pub fn anchor(&self, handle: Handle) {
        self.opener.set(Some(handle));
    }

    pub fn remember(&self, popup: Handle, ink: Handle) {
        self.print.set(Some((popup.box_key, ink)));
    }

    pub fn handoff(&self, ui: &Ui, route: Route) {
        if let Some(scene) = self.scene.get().filter(|_| !ui.tokens().reduced_motion) {
            let age = (ui.now() - scene.start) as f32;
            let from = SearchOpening { scene, age }.bounds();
            self.pending.set(Some((route, from, ui.now())));
        }
    }

    pub fn navigate(&self, route: Route) {
        if let Some(arrival) = self.pending.take().filter(|pending| pending.0 == route) {
            self.scene.set(None);
            self.print.set(None);
            self.arrival.set(Some(arrival));
        }
    }

    pub fn reopen(&self) {
        self.pending.set(None);
        self.arrival.set(None);
    }

    pub fn arrival(&self, ui: &mut Ui, route: Route, clip: Rect) -> Option<f32> {
        let (target, from, start) = self.arrival.get()?;
        let age = (ui.now() - start) as f32;
        if route != target || age >= TOW.seconds || clip.w <= 0.0 || clip.h <= 0.0 {
            self.arrival.set(None);
            return None;
        }
        let p = TOW.progress(age, 0.0);
        let paper = Rect::new(
            mix(from.x, clip.x, p),
            mix(from.y, clip.y, p),
            mix(from.w, clip.w, p),
            mix(from.h, clip.h, p),
        );
        self.paper.set(Some((paper, clip, p)));
        ui.request_frame();
        Some(p)
    }

    pub fn arrival_paper(&self, ui: &mut Ui, root: &Handle) {
        let Some((paper, page, p)) = self.paper.take() else {
            return;
        };
        let dim = if ui.tokens().is_dark() {
            SCRIM_DARK
        } else {
            SCRIM_LIGHT
        };
        let origin = ui.rect(root);
        let surface = ui.view_size();
        ui.within(root, &mut |ui| {
            let plate = ui.node(
                "search-arrival",
                Node::stack()
                    .w_px(surface.width)
                    .h_px(surface.height)
                    .at(-origin.x, -origin.y),
            );
            ui.canvas(&plate, move |paint, window| {
                for area in outside(window, paper) {
                    paint.fill(area, Fill::new(dim.alpha((dim.a as f32 * (1.0 - p)) as u8)));
                }
                // The live page is already paper. Only paint the area that still crosses its edges.
                for area in outside(paper, page) {
                    paint.fill(area, Fill::new(Rgba::token(PAPER)));
                }
                paint.stroke(
                    paper,
                    Stroke::new(Rgba::token(LINE).alpha((255.0 * (1.0 - p)) as u8)),
                );
            });
        });
    }

    fn begin(&self, ui: &Ui, to: Rect) -> Option<Scene> {
        if to.w <= 0.0 || to.h <= 0.0 {
            return None;
        }
        let now = ui.now();
        let timing = if ui.tokens().reduced_motion {
            crate::motion::Timing::new(REDUCED, 0.0)
        } else {
            Plate::Card.timing()
        };
        let scene = match self.scene.get() {
            Some(scene) if !scene.closing => Scene { to, ..scene },
            Some(scene) => Scene {
                start: now,
                track: scene
                    .track
                    .take_over((now - scene.start) as f32, timing, 1.0),
                backing: scene
                    .backing
                    .take_over((now - scene.start) as f32, TOW, 1.0),
                to,
                closing: false,
                settled: false,
                ..scene
            },
            None => {
                let from = self
                    .opener
                    .get()
                    .map(|anchor| ui.rect(&anchor))
                    .filter(|rect| rect.w > 0.0 && rect.h > 0.0)
                    .unwrap_or_else(|| {
                        Rect::new(to.x + to.w * 0.02, to.y + 24.0, to.w * 0.96, to.h * 0.96)
                    });
                Scene {
                    start: now,
                    track: Glide::new(timing, 0.0, None, 1.0),
                    backing: Glide::new(TOW, 0.0, None, 1.0),
                    from,
                    to,
                    closing: false,
                    settled: false,
                }
            }
        };
        self.scene.set(Some(scene));
        Some(scene)
    }

    pub fn opening(&self, ui: &mut Ui, to: Rect) -> Option<SearchOpening> {
        let scene = self.begin(ui, to)?;
        let age = (ui.now() - scene.start) as f32;
        if ui.tokens().reduced_motion || scene.settled {
            return None;
        }
        if age >= scene.track.duration() + beat(3) {
            self.scene.set(Some(Scene {
                settled: true,
                ..scene
            }));
        } else {
            ui.request_frame();
        }
        Some(SearchOpening { scene, age })
    }

    pub fn backing(&self, ui: &Ui) -> f32 {
        let Some(scene) = self.scene.get() else {
            return 0.0;
        };
        if ui.tokens().reduced_motion {
            return f32::from(!scene.closing);
        }
        let age = (ui.now() - scene.start) as f32;
        scene.backing.at(age).place
    }

    pub fn backing_scale(&self, ui: &mut Ui, view: &Handle) {
        let area = ui.view_size();
        let s = 1.0 - 0.015 * self.backing(ui).clamp(0.0, 1.05);
        ui.set_view(
            view,
            &pxui::ViewTransform::DEFAULT.about(
                s,
                [1.0, 0.0, 0.0, 1.0],
                (area.width * 0.5, area.height * 0.5),
            ),
        );
    }

    pub fn shade(&self, ui: &mut Ui, root: &Handle, ink: Rgba) {
        let p = window(self.backing(ui), 0.0, 0.6);
        if p > 0.0 {
            ui.canvas_over(root, move |paint, rect| {
                paint.fill(rect, Fill::new(ink.alpha((ink.a as f32 * p) as u8)));
            });
        }
    }

    /// The closing paper sits over the page and has no input or accessibility nodes.
    pub fn leave(&self, ui: &mut Ui, root: &Handle, search: Option<Query>) {
        let Some(mut scene) = self.scene.get() else {
            return;
        };
        let now = ui.now();
        let quiet = ui.tokens().reduced_motion;
        if !scene.closing {
            let pressed = scene.track.at((now - scene.start) as f32);
            let timing = if quiet {
                crate::motion::Timing::new(REDUCED, 0.0)
            } else {
                Plate::Card.timing().quicker(0.72)
            };
            scene.track = Glide::new(
                timing,
                pressed.place,
                (pressed.speed != 0.0).then_some(pressed.speed),
                0.0,
            );
            scene.backing =
                scene
                    .backing
                    .take_over((now - scene.start) as f32, TOW.quicker(0.72), 0.0);
            scene.start = now;
            scene.closing = true;
            self.scene.set(Some(scene));
        }
        let age = (now - scene.start) as f32;
        if age >= scene.track.duration().max(scene.backing.duration()) {
            self.scene.set(None);
            self.print.set(None);
            ui.request_frame();
            return;
        }
        ui.request_frame();
        if age >= scene.track.duration() {
            return;
        }
        let progress = scene.track.at(age).place;
        let pose = if quiet {
            Pose {
                opacity: progress,
                ..Pose::REST
            }
        } else {
            plate(Plate::Card, scene.from, scene.to, progress, progress)
        };
        let bounds = Rect::new(
            scene.to.x + pose.x,
            scene.to.y + pose.y,
            scene.to.w * pose.sx,
            scene.to.h * pose.sy,
        );
        let glass = glass_rect(scene.from, scene.to, progress);
        let draw = move |paint: &mut pxui::Paint<'_>, _: Rect| {
            let ink = |token| Rgba::token(token).alpha((255.0 * pose.opacity) as u8);
            paint.fill(bounds, Fill::new(ink(PAPER)));
            paint.stroke(bounds, Stroke::new(ink(LINE)));
            if !quiet && search.is_some() {
                crate::icons::search(paint, glass, Rgba::token(SECONDARY));
            }
        };
        let Some(query) = search.filter(|_| !quiet) else {
            ui.canvas_over(root, draw);
            return;
        };
        let prior = self.print.get();
        // Recreate the popup's parent key without its modal layer. The paper and the old ink
        // must share that parent so the paper paints behind the cached text.
        let parent = ui.node(
            prior.map_or_else(
                || Key::from("closing-search"),
                |(key, _)| Key::Resolved(key),
            ),
            Node::column()
                .w_px(scene.to.w)
                .h_px(scene.to.h)
                .at(scene.to.x, scene.to.y),
        );
        ui.canvas(&parent, draw);
        // Keep the popup's draw layer alive after its input is dismissed.
        ui.to_front(1, &parent);
        ui.within(&parent, &mut |ui| {
            let scale = pose.sx.min(pose.sy).clamp(0.05, 1.0);
            if let Some((_, ink)) = prior
                && let Some(view) = ui.paint_only_view(&ink)
            {
                let alpha = window(progress, 0.3, 0.8);
                let top = (64.0 * scale).min(bounds.h);
                let clip = Rect::new(bounds.x, bounds.y + top, bounds.w, bounds.h - top);
                ui.set_view(
                    &view,
                    &pxui::ViewTransform::DEFAULT
                        .offset(pose.x / scale, (pose.y + 24.0 * (1.0 - progress)) / scale)
                        .about(scale, [1.0, 0.0, 0.0, 1.0], (scene.to.x, scene.to.y))
                        .clip(Some(clip))
                        .opacity(alpha),
                );
                #[cfg(debug_assertions)]
                crate::motion::name_reference_pose("closing-print", &view, alpha);
            }
            let alpha = window(progress, 0.09, 0.15);
            let field_x = if scene.to.w > 900.0 { 182.0 } else { 42.0 };
            let x = mix(scene.from.x + 34.0, scene.to.x + field_x, progress);
            let width = bounds.x + bounds.w - x - 8.0;
            let h = mix(scene.from.h, 64.0, progress);
            let y = mix(scene.from.y, scene.to.y, progress);
            if alpha > 0.0 && width > 0.0 {
                let widget = ui.view_of("closing-query", &crate::motion::always(), |ui| {
                    let text = query.as_str();
                    let (text, ink) = if text.is_empty() {
                        (super::super::commands::SEARCH_PROMPT, SECONDARY)
                    } else {
                        (text, INK)
                    };
                    ui.label(
                        text,
                        Label::BODY
                            .size(mix(13.0, 24.0, progress))
                            .tracking(-0.02)
                            .lines(1)
                            .ellipsis()
                            .color(ink),
                    );
                });
                ui.set_node_layout(
                    &widget,
                    &Node::row()
                        .w_px(width)
                        .h_px(h)
                        .align(Align::Center)
                        .at(x - scene.to.x, y - scene.to.y),
                );
                ui.paint_only_view(&widget);
                ui.set_view(
                    &widget,
                    &pxui::ViewTransform::DEFAULT
                        .opacity(alpha)
                        .clip(Some(bounds)),
                );
            }
        });
    }
}

fn glass_rect(from: Rect, to: Rect, p: f32) -> Rect {
    let inset = if from.w <= 44.0 {
        (from.w - 16.0) * 0.5
    } else {
        10.0
    };
    let size = mix(16.0, 20.0, p);
    Rect::new(
        mix(from.x + inset, to.x + 24.0, p),
        mix(from.y + (from.h - 16.0) * 0.5, to.y + 22.0, p),
        size,
        size,
    )
}

// Four disjoint strips avoid painting over the open paper or the live page.
fn outside(bounds: Rect, hole: Rect) -> impl Iterator<Item = Rect> {
    let (right, bottom) = (bounds.x + bounds.w, bounds.y + bounds.h);
    let x = hole.x.clamp(bounds.x, right);
    let r = (hole.x + hole.w).clamp(x, right);
    let y = hole.y.clamp(bounds.y, bottom);
    let b = (hole.y + hole.h).clamp(y, bottom);
    [
        Rect::new(bounds.x, bounds.y, bounds.w, y - bounds.y),
        Rect::new(bounds.x, b, bounds.w, bottom - b),
        Rect::new(bounds.x, y, x - bounds.x, b - y),
        Rect::new(r, y, right - r, b - y),
    ]
    .into_iter()
    .filter(|r| r.w > 0.0 && r.h > 0.0)
}

#[derive(Clone, Copy)]
pub(in crate::shell) struct SearchOpening {
    scene: Scene,
    age: f32,
}

impl SearchOpening {
    pub fn paper(self) -> Pose {
        let p = self.scene.track.at(self.age).place;
        plate(Plate::Card, self.scene.from, self.scene.to, p, p)
    }

    pub fn bounds(self) -> Rect {
        let pose = self.paper();
        let to = self.scene.to;
        Rect::new(to.x + pose.x, to.y + pose.y, to.w * pose.sx, to.h * pose.sy)
    }

    pub fn ink(
        opening: Option<Self>,
        to: Rect,
        from: f32,
        till: f32,
        rise: f32,
        delay: usize,
    ) -> pxui::ViewTransform {
        let transform = pxui::ViewTransform::DEFAULT;
        let Some(scene) = opening else {
            return transform
                .offset(0.0, 0.0)
                .opacity(1.0)
                .about(1.0, [1.0, 0.0, 0.0, 1.0], (to.x, to.y))
                .clip(None);
        };
        let q = scene.scene.track.at(scene.age - beat(delay)).place;
        let pose = scene.paper();
        transform
            .offset(0.0, pose.y + rise * (1.0 - q))
            .about(
                pose.sx.clamp(0.05, 1.0),
                [1.0, 0.0, 0.0, 1.0],
                (to.x + pose.x, to.y),
            )
            .opacity(window(q, from, till))
            .clip(Some(scene.bounds()))
    }

    pub fn glass(self) -> Rect {
        glass_rect(
            self.scene.from,
            self.scene.to,
            self.scene.track.at(self.age).place,
        )
    }

    pub fn tint(self) -> u8 {
        let progress = self.scene.backing.at(self.age).place;
        (255.0 * (1.0 - window(progress, 0.0, 0.6))) as u8
    }

    pub fn opener_copy(self, ui: &mut Ui) {
        let from = self.scene.from;
        let p = self.scene.track.at(self.age).place;
        let opacity = 1.0 - window(p, 0.03, 0.09);
        if from.w < 120.0 || opacity == 0.0 {
            return;
        }
        let copy = ui.view_of("search-opener-copy", &0, |ui| {
            ui.label(
                "Search",
                TEXT_14.grow().color(SECONDARY).role(Role::Unknown),
            );
            ui.label(
                crate::commands::label("⌘K", "Ctrl+K"),
                MONO_11.color(SECONDARY).role(Role::Unknown),
            );
        });
        ui.set_node_layout(
            &copy,
            &Node::row()
                .w_px(from.w)
                .h_px(from.h)
                .at(0.0, from.y - self.scene.to.y)
                .padding(Edges::new(34.0, 0.0, 10.0, 0.0))
                .align(Align::Center),
        );
        ui.set_view(&copy, &pxui::ViewTransform::DEFAULT.opacity(opacity));
    }

    pub fn field(self, ui: &mut Ui, field: &Handle, left: f32) {
        let from = self.scene.from;
        let to = self.scene.to;
        let p = self.scene.track.at(self.age).place;
        let scale = mix(13.0 / 24.0, 1.0, p);
        apply(
            ui,
            field,
            Pose {
                x: (from.x + 34.0 - to.x - left) * (1.0 - p) - self.paper().x,
                y: (from.y + from.h * 0.5 - to.y - 32.0) * (1.0 - p),
                sx: scale,
                sy: scale,
                opacity: window(p, 0.09, 0.15),
            },
            (0.0, 0.5),
        );
    }
}

// Picker parts can be plain boxes, which can move and fade without owning a painter view.
fn apply(ui: &mut Ui, part: &Handle, pose: Pose, anchor: (f32, f32)) {
    if !pose.apply(ui, part, anchor) {
        use pxui::{Keyframes, ui::Keyframe};
        ui.animate_keys(
            part,
            &[
                Keyframe::offset(0.0, pose.x, pose.y),
                Keyframe::opacity(0.0, pose.opacity),
            ],
            &Keyframes::DEFAULT,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paper_spills_only_outside_the_live_page() {
        let card = Rect::new(0.0, 0.0, 100.0, 40.0);
        let page = Rect::new(20.0, 10.0, 70.0, 20.0);
        assert_eq!(outside(card, page).map(|r| r.w * r.h).sum::<f32>(), 2600.0);
        assert!(outside(card, card).next().is_none());
        assert_eq!(
            outside(card, Rect::new(200.0, 0.0, 60.0, 20.0))
                .map(|r| r.w * r.h)
                .sum::<f32>(),
            4000.0
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    fn escape_keeps_the_search_print_on_its_layer() {
        let catalog = crate::tests::prepared(vec![lw_core::Song {
            id: Some(1),
            artist: "Alice".into(),
            album: "Night".into(),
            ..Default::default()
        }]);
        let player = PlayerView::default();
        let mut state = ShellState::default();
        state.apply(Intent::ShowCommands);
        let mut ui = crate::test_ui(pxui::Platform::Apple, Some(18), &[crate::FONT, crate::MONO]);
        for (frame, time) in [1.0, 1.65, 1.68, 1.71, 1.74, 2.1].into_iter().enumerate() {
            let escape = pxui::Event::key(pxui::Event::KEY_PRESSED, input::Key::Escape.code());
            let mut intent = None;
            crate::motion::begin_reference_poses();
            crate::testing::frame(
                &mut ui,
                &pxui::FrameIn::new(1440.0, 900.0)
                    .time(time)
                    .events(if frame == 2 {
                        std::slice::from_ref(&escape)
                    } else {
                        &[]
                    }),
                &mut |ui| shell(ui, &player, 0.0, &catalog, &state, &mut intent),
            )
            .unwrap();
            let (_, poses) = crate::motion::end_reference_poses(&ui);
            if frame == 2 {
                assert_eq!(intent, Some(Intent::CloseCommands));
                state.apply(intent.unwrap());
            }
            if (2..=4).contains(&frame) {
                assert!(
                    poses
                        .iter()
                        .any(|pose| pose.0 == "closing-print" && pose.2 > 0.0),
                    "at {time}: {poses:?}"
                );
            }
        }
        assert!(state.search_plate.print.get().is_none());
    }

    #[test]
    fn handoff_starts_at_the_current_paper_when_search_is_still_opening() {
        let plate = SearchPlate::default();
        let mut ui = crate::test_ui(pxui::Platform::Apple, Some(18), &[crate::FONT, crate::MONO]);
        let card = Rect::new(180.0, 48.0, 1080.0, 804.0);
        let page = Rect::new(240.0, 32.0, 880.0, 770.0);
        let route = Route::Artist(0);
        for (frame, time) in [1.0, 1.06, 1.18, 1.65].into_iter().enumerate() {
            crate::testing::frame(
                &mut ui,
                &pxui::FrameIn::new(1440.0, 900.0).time(time),
                &mut |ui| match frame {
                    0 => {
                        plate.opening(ui, card).unwrap();
                    }
                    1 => {
                        let from = plate.opening(ui, card).unwrap().bounds();
                        assert!(from.w < card.w);
                        plate.handoff(ui, route);
                        assert_eq!(plate.pending.get().unwrap().1, from);
                        assert_eq!(plate.arrival(ui, Route::Albums, page), None);
                        plate.opening(ui, card).unwrap();
                        plate.navigate(route);
                        assert_eq!(plate.arrival.get().unwrap().1, from);
                        assert_eq!(plate.arrival(ui, route, page), Some(0.0));
                        assert_eq!(plate.backing(ui), 0.0);
                    }
                    2 => assert!(plate.arrival(ui, route, page).unwrap() > 0.0),
                    _ => assert_eq!(plate.arrival(ui, route, page), None),
                },
            )
            .unwrap();
        }
    }
}
