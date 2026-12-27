//! Capture visible library rows before a sort or filter replaces their order.
use super::*;
use crate::motion::{ENTER, MOVE, REDUCED, beat};
use pxui::{Keyframes, ui::Keyframe};

#[derive(Clone, Copy, Default)]
struct RowPlace {
    item: usize,
    y: f32,
}

#[derive(Clone, Copy)]
struct Visible {
    rows: [RowPlace; 48],
    len: usize,
}

impl Default for Visible {
    fn default() -> Self {
        Self {
            rows: [RowPlace::default(); 48],
            len: 0,
        }
    }
}

#[derive(Default)]
pub(super) struct Motion {
    visible: Visible,
    former: Visible,
    epoch: u64,
    started: f64,
    dealing: bool,
}

impl Motion {
    pub(super) fn dealing(&self) -> bool {
        self.dealing
    }

    pub(super) fn entering(&self, now: f64) -> bool {
        !self.dealing && now - self.started < f64::from(ENTER.seconds + beat(16))
    }

    pub(super) fn scenes(&mut self, now: f64, epoch: u64, change: bool) {
        if self.epoch != epoch {
            self.started = now;
            self.epoch = epoch;
            self.dealing = false;
        } else if change {
            self.former = self.visible;
            self.started = now;
            self.dealing = true;
        }
        if now - self.started > f64::from(MOVE.seconds + beat(15)) {
            self.dealing = false;
        }
    }

    pub(super) fn remember(&mut self, order: &[usize], top: f32, row: f32, viewport: f32) {
        let first = ((-top / row).floor().max(0.0) as usize).min(order.len());
        let end = (((viewport - top) / row).ceil().max(0.0) as usize).min(order.len());
        self.visible.len = 0;
        for (index, item) in order
            .iter()
            .copied()
            .enumerate()
            .take(end)
            .skip(first)
            .take(self.visible.rows.len())
        {
            self.visible.rows[self.visible.len] = RowPlace {
                item,
                y: top + row * index as f32,
            };
            self.visible.len += 1;
        }
    }

    pub(super) fn incoming_before(&self, order: &[usize]) -> usize {
        if !self.dealing {
            return order.len();
        }
        order
            .iter()
            .filter(|&&item| {
                !self.former.rows[..self.former.len]
                    .iter()
                    .any(|row| row.item == item)
            })
            .count()
    }

    pub(super) fn play(
        &self,
        ui: &mut Ui,
        view: &Handle,
        revision: u64,
        index: usize,
        placement: (usize, f32),
        side: f32,
    ) {
        let scene = revision.wrapping_mul(3).wrapping_add(self.epoch) as i64;
        if ui.state(view, i64::MIN) == scene {
            return;
        }
        ui.set_state(view, scene);
        let elapsed = (ui.now() - self.started) as f32;
        if (!self.dealing && index > 16) || elapsed >= MOVE.seconds + beat(15) {
            return;
        }
        let previous = self
            .dealing
            .then(|| {
                self.former.rows[..self.former.len]
                    .iter()
                    .find(|r| r.item == placement.0)
                    .map(|r| r.y - placement.1)
            })
            .flatten();
        let (x, y, delay, timing, opacity) = if ui.tokens().reduced_motion {
            (
                0.0,
                0.0,
                0.0,
                crate::motion::Timing::new(REDUCED, 8.0),
                if previous.is_some() { 1.0 } else { 0.0 },
            )
        } else if let Some(old) = previous {
            (0.0, old, 0.0, MOVE, 1.0)
        } else if side == 0.0 || self.dealing {
            (0.0, 10.0, beat(index), ENTER, 0.0)
        } else {
            (side * 24.0, 0.0, beat(index), ENTER, 0.0)
        };
        if elapsed < delay + timing.seconds {
            let curve = timing.curve();
            ui.animate_keys(
                view,
                &[
                    Keyframe::offset(0.0, x, y).curve(curve),
                    Keyframe::opacity(0.0, opacity).curve(curve),
                    Keyframe::offset(delay, x, y).curve(curve),
                    Keyframe::opacity(delay, opacity).curve(curve),
                    Keyframe::offset(delay + timing.seconds, 0.0, 0.0).curve(curve),
                    Keyframe::opacity(delay + timing.seconds, 1.0).curve(curve),
                ],
                &Keyframes::DEFAULT.offset(elapsed),
            );
        }
    }
}

#[test]
fn only_new_rows_take_stagger_slots_during_a_deal() {
    let mut motion = Motion::default();
    motion.scenes(0.0, 1, false);
    motion.remember(&[1, 2, 3], 0.0, 38.0, 114.0);
    assert_eq!(motion.incoming_before(&[1, 4, 2, 5]), 4);
    motion.scenes(0.5, 1, true);
    assert_eq!(motion.incoming_before(&[1, 4, 2, 5]), 2);
}
