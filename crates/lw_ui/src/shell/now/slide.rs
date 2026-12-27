use super::*;
use crate::motion::{Glide, TOW, beat, window};

#[derive(Clone, Copy)]
pub(in crate::shell) struct PanelSlide {
    open: bool,
    began: f64,
    track: Glide,
}

impl PanelSlide {
    pub(in crate::shell) fn sample(
        ui: &mut Ui,
        playback: &lyrics::Playback,
        open: bool,
        moves: bool,
    ) -> Self {
        let now = ui.now();
        let target = f32::from(open);
        let slide = match playback.panel_slide.get().filter(|_| moves) {
            Some(was) if was.open == open => was,
            Some(was) => Self {
                open,
                began: now,
                track: was.track.take_over(
                    (now - was.began) as f32,
                    if open { TOW } else { TOW.quicker(0.8) },
                    target,
                ),
            },
            None => Self {
                open,
                began: now,
                track: Glide::new(TOW, target, None, target),
            },
        };
        if !slide.settled(now) {
            ui.request_frame();
        }
        playback.panel_slide.set(Some(slide));
        slide
    }

    pub(in crate::shell) fn settled(self, now: f64) -> bool {
        let seconds = self.track.duration();
        seconds == 0.0 || now - self.began >= f64::from(seconds + beat(5))
    }

    pub(in crate::shell) fn x(self, now: f64) -> f32 {
        320.0 * (1.0 - self.progress(now, 0).clamp(0.0, 1.0))
    }

    pub(in crate::shell) fn columns(
        self,
        now: f64,
    ) -> Option<(f32, f32, f32, crate::motion::Timing)> {
        let age = (now - self.began) as f32;
        let seconds = self.track.duration();
        if age >= seconds {
            return None;
        }
        let start = self.track.at(0.0);
        let distance = f32::from(self.open) - start.place;
        Some((
            if self.open { 320.0 } else { -320.0 },
            distance.abs(),
            age,
            crate::motion::Timing::new(seconds, start.speed * seconds / distance),
        ))
    }

    pub(in crate::shell) fn count(self, now: f64) -> f32 {
        if !self.open || self.track.duration() == 0.0 {
            return 1.0;
        }
        let t = (now - self.began) as f32;
        window(crate::motion::DRAW.progress(t, beat(5)), 0.3, 0.95)
    }

    pub(in crate::shell) fn divider(self, now: f64) -> f32 {
        if !self.open || self.track.duration() == 0.0 {
            return 1.0;
        }
        crate::motion::DRAW.progress((now - self.began) as f32, beat(6))
    }

    fn progress(self, now: f64, part: usize) -> f32 {
        self.track.at((now - self.began) as f32 - beat(part)).place
    }

    pub(in crate::shell) fn part(self, ui: &mut Ui, node: &Handle, part: usize) {
        let q = self.progress(ui.now(), part);
        let x = -self.x(ui.now()) * 0.8 + 32.0 * part as f32 * (1.0 - q);
        ui.set_view(
            node,
            &pxui::ViewTransform::DEFAULT
                .offset(x, 0.0)
                .opacity(window(q, 0.1, 0.7)),
        );
    }
}
