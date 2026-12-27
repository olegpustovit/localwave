//! Phone player tab travel. PXUI owns the contact and arbitrates it against the other gestures.
use super::*;
use input::{Event, Touch, TouchPhase};

/// The prototype moves the phone strip by 390 points at every viewport width.
pub(super) const STRIP_WIDTH: f32 = 390.0;
const BACK_EDGE: f64 = 26.0;
const ORDER: [NowTab; 3] = [NowTab::Cover, NowTab::Lyrics, NowTab::Info];

fn index(tab: NowTab) -> usize {
    match tab {
        NowTab::Cover | NowTab::Queue => 0,
        NowTab::Lyrics => 1,
        NowTab::Info => 2,
    }
}

struct Contact {
    start: Touch,
    direction: Option<i8>,
    anchor: f64,
    samples: [(f64, f64); 16],
    next: usize,
    len: usize,
    lift: Option<(f64, bool)>,
}

impl Contact {
    fn new(start: Touch) -> Self {
        let mut contact = Self {
            start,
            direction: None,
            anchor: start.point.0,
            samples: [(0.0, 0.0); 16],
            next: 0,
            len: 0,
            lift: None,
        };
        contact.push(start);
        contact
    }

    fn push(&mut self, touch: Touch) {
        self.samples[self.next] = (touch.time, touch.point.0);
        self.next = (self.next + 1) % self.samples.len();
        self.len = (self.len + 1).min(self.samples.len());
    }

    fn at(&self, back: usize) -> (f64, f64) {
        self.samples[(self.samples.len() + self.next - 1 - back) % self.samples.len()]
    }

    fn moved(&mut self, touch: Touch) {
        if self.direction.is_none() {
            let (dx, dy) = (
                touch.point.0 - self.start.point.0,
                touch.point.1 - self.start.point.1,
            );
            if dx * dx + dy * dy < 49.0 {
                return;
            }
            self.direction = Some(
                if dx.abs() > dy.abs() && !(dx > 0.0 && self.start.point.0 < BACK_EDGE) {
                    -(dx.signum() as i8)
                } else {
                    0
                },
            );
            self.anchor = touch.point.0;
        }
        self.push(touch);
    }

    fn distance(&self) -> f32 {
        (self.anchor - self.at(0).1) as f32 * f32::from(self.direction.unwrap_or_default())
    }

    fn speed(&self) -> f32 {
        let Some((lift, _)) = self.lift else {
            return 0.0;
        };
        let (last_t, last_x) = self.at(0);
        if self.len < 2 || lift - last_t > 0.07 {
            return 0.0;
        }
        let (mut t, mut x) = self.at(1);
        for back in 2..self.len {
            let older = self.at(back);
            if last_t - older.0 > 0.09 {
                break;
            }
            (t, x) = older;
        }
        ((x - last_x) / (last_t - t).max(0.008)) as f32
            * f32::from(self.direction.unwrap_or_default())
            / STRIP_WIDTH
    }
}

#[derive(Clone, Copy)]
pub(super) struct Pose {
    pub from: NowTab,
    pub to: NowTab,
    pub p: f32,
}

impl Pose {
    pub(super) fn artwork(self) -> Option<(f32, f32)> {
        match (self.from, self.to) {
            (NowTab::Cover, _) => Some((1.0 - self.p, self.p)),
            (_, NowTab::Cover) => Some((self.p, 1.0 - self.p)),
            _ => None,
        }
    }

    pub(super) fn key(self) -> f32 {
        self.marker().unwrap_or(index(self.to) as f32)
    }

    pub(super) fn marker(self) -> Option<f32> {
        self.artwork()
            .is_none()
            .then(|| mix(index(self.from) as f32, index(self.to) as f32, self.p))
    }
}

struct Settle {
    pose: Pose,
    since: f64,
    glide: Glide,
    commit: bool,
}

#[derive(Default)]
pub(in crate::shell) struct Drag {
    contact: Option<Contact>,
    hand: Option<Pose>,
    settling: Option<Settle>,
}

impl Drag {
    pub(in crate::shell) fn previews_details(&self) -> bool {
        self.hand.is_some_and(|hand| hand.to != NowTab::Cover)
    }

    pub(in crate::shell) fn observe(&mut self, events: &[Event]) {
        if self.contact.as_ref().is_some_and(|c| c.lift.is_some()) {
            self.contact = None;
        }
        for event in events {
            match event {
                Event::Touch(t) if t.valid() => match t.phase {
                    TouchPhase::Began => {
                        self.contact = if self.contact.as_ref().is_some_and(|c| c.lift.is_none()) {
                            None
                        } else {
                            Some(Contact::new(*t))
                        };
                    }
                    _ => {
                        let Some(c) = self.contact.as_mut().filter(|c| {
                            c.lift.is_none()
                                && (c.start.device, c.start.finger) == (t.device, t.finger)
                        }) else {
                            continue;
                        };
                        if t.phase == TouchPhase::Moved {
                            c.moved(*t);
                        } else {
                            c.lift = Some((t.time, t.phase == TouchPhase::Ended));
                        }
                    }
                },
                Event::FocusLost | Event::PointerCancelled(_) => self.contact = None,
                _ => {}
            }
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        region: &Handle,
        playback: &lyrics::Playback,
        intent: &mut Option<Intent>,
    ) -> Option<Pose> {
        let tab = playback.phone;
        let col = index(tab);
        // PXUI supplies the lock and release pulse. The tab pose uses only the touch samples.
        let swipe = pxui::SwipeActions::DEFAULT
            .leading(if col > 0 { 1.0 } else { 0.0 })
            .trailing(if col < 2 { 1.0 } else { 0.0 })
            .full(0.01);
        let gesture = ui.gesture(region, &GestureOpts::DEFAULT.swipe_actions(swipe));
        let released = gesture.swipe_commit_leading || gesture.swipe_commit_trailing;
        let reduced = ui.tokens().reduced_motion;
        let now = ui.now();
        if (gesture.swiping || released)
            && let Some(c) = &self.contact
            && let Some(side) = c.direction.filter(|&side| side != 0)
            && let Some(&to) = col
                .checked_add_signed(isize::from(side))
                .and_then(|i| ORDER.get(i))
        {
            if self.hand.is_none() {
                // Let the host request the preview's lyrics even if the finger pauses here.
                ui.request_frame();
            }
            self.settling = None;
            let p = (c.distance() / STRIP_WIDTH).clamp(0.0, 1.0);
            self.hand = Some(Pose { from: tab, to, p });
        }
        if !gesture.swiping
            && let Some(pose) = self.hand.take()
        {
            let c = self.contact.as_ref();
            let speed = c.map_or(0.0, Contact::speed);
            let speed = if speed.is_finite() { speed } else { 0.0 };
            let commit = released
                && c.is_some_and(|c| c.lift.is_some_and(|(_, up)| up))
                && if reduced {
                    c.is_some_and(|c| c.distance() > 60.0)
                } else {
                    pose.p + speed * 0.16 > 0.45
                };
            if commit {
                *intent = Some(Intent::Lyrics(LyricsAction::Phone(pose.to)));
            }
            if !reduced {
                let speed = if pose.p <= 0.0 {
                    speed.max(0.0)
                } else if pose.p >= 1.0 {
                    speed.min(0.0)
                } else {
                    speed
                };
                self.settling = Some(Settle {
                    pose,
                    since: now,
                    glide: Glide::new(TOW, pose.p, Some(speed), f32::from(commit)),
                    commit,
                });
            }
        }
        if reduced {
            self.settling = None;
            return None;
        }
        if let Some(pose) = self.hand {
            return Some(pose);
        }
        let settle = self.settling.as_mut()?;
        let mut time = (now - settle.since) as f32;
        if time > 0.0 {
            let to = if tab == settle.pose.to {
                true
            } else if tab == settle.pose.from {
                false
            } else {
                self.settling = None;
                return None;
            };
            if to != settle.commit {
                settle.glide = settle.glide.take_over(time, TOW, f32::from(to));
                settle.commit = to;
                settle.since = now;
                time = 0.0;
            }
        }
        if time >= settle.glide.duration()
            && !(settle.commit && tab == settle.pose.from && time == 0.0)
        {
            if !settle.commit {
                let shared = if tab == NowTab::Cover {
                    NowTab::Cover
                } else {
                    NowTab::Lyrics
                };
                now::tabs::Tabs::end_drag(&playback.phone_tabs, shared);
                if tab != NowTab::Cover {
                    now::tabs::Tabs::end_drag(&playback.phone_details, tab);
                }
            }
            self.settling = None;
            return None;
        }
        ui.request_frame();
        Some(Pose {
            p: settle.glide.at(time).place.clamp(0.0, 1.0),
            ..settle.pose
        })
    }
}

#[cfg(test)]
mod tests;
