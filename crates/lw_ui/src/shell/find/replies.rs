//! Fade only newly arrived entries. Pending replies never replace the identity snapshot.
use super::super::*;
use crate::motion::{Pose, TOW, beat, mix, tow};
use std::cell::{Cell, RefCell};

#[derive(Clone, Copy)]
struct Previous {
    revision: usize,
    last: f64,
    lead: Option<i64>,
    keys: [i64; 64],
    count: usize,
}

#[derive(Clone, Copy)]
struct Row {
    key: i64,
    cover: Rect,
    title: Rect,
    font: f32,
}

pub(in crate::shell) struct ReplyMotion {
    previous: Cell<Option<Previous>>,
    rows: RefCell<[Option<Row>; 64]>,
    promotion: Cell<Option<(f64, Row)>>,
}

impl Default for ReplyMotion {
    fn default() -> Self {
        Self {
            previous: Cell::new(None),
            rows: RefCell::new([None; 64]),
            promotion: Cell::new(None),
        }
    }
}

impl ReplyMotion {
    pub fn fresh(
        &self,
        revision: usize,
        now: f64,
        lead: Option<i64>,
        keys: impl Iterator<Item = i64>,
    ) -> u64 {
        let old = self.previous.get();
        if old.is_some_and(|old| old.revision == revision) {
            return 0;
        }
        let slow = old.is_none_or(|old| now - old.last >= 0.110);
        let mut geometry = self.rows.borrow_mut();
        if slow
            && let Some(key) = lead
            && old.is_some_and(|old| old.lead != lead)
        {
            self.promotion.set(
                geometry
                    .iter()
                    .flatten()
                    .find(|row| row.key == key)
                    .copied()
                    .map(|row| (now, row)),
            );
        } else if old.is_none_or(|old| old.lead != lead) {
            self.promotion.set(None);
        }
        geometry.fill(None);
        let mut next = Previous {
            revision,
            last: now,
            lead,
            keys: [0; 64],
            count: 0,
        };
        let mut fresh = 0;
        for (i, key) in keys.take(next.keys.len()).enumerate() {
            next.keys[i] = key;
            next.count += 1;
            if slow && old.is_none_or(|old| !old.keys[..old.count].contains(&key)) {
                fresh |= 1 << i;
            }
        }
        self.previous.set(Some(next));
        fresh
    }

    pub fn record(&self, ui: &mut Ui, index: usize, key: i64, parts: (Handle, Handle), font: f32) {
        let (cover, title) = (ui.rect(&parts.0), ui.rect(&parts.1));
        if cover.w > 0.0
            && cover.h > 0.0
            && title.w > 0.0
            && title.h > 0.0
            && let Some(slot) = self.rows.borrow_mut().get_mut(index)
        {
            *slot = Some(Row {
                key,
                cover,
                title,
                font,
            });
        }
        let Some((started, from)) = self.promotion.get() else {
            return;
        };
        if key != from.key || index != 0 {
            return;
        }
        let age = (ui.now() - started) as f32;
        if ui.tokens().reduced_motion || age >= TOW.seconds + beat(1) {
            for handle in [parts.0, parts.1] {
                Pose::REST.apply(ui, &handle, (0.0, 0.0));
            }
            self.promotion.set(None);
            return;
        }
        if cover.w > 0.0 && title.w > 0.0 {
            let p = TOW.progress(age, 0.0);
            tow(from.cover, cover, p, p).apply(ui, &parts.0, (0.0, 0.0));
            let q = TOW.progress(age, beat(1));
            let scale = mix(from.font / font, 1.0, p);
            Pose {
                x: (from.title.x - title.x) * (1.0 - q),
                y: (from.title.y - title.y) * (1.0 - p),
                sx: scale,
                sy: scale,
                ..Pose::REST
            }
            .apply(ui, &parts.1, (0.0, 0.0));
        }
        ui.request_frame();
    }
}

pub(in crate::shell) fn fade_reply(ui: &mut Ui, row: &Handle) {
    if ui.tokens().reduced_motion {
        return;
    }
    let curve = crate::motion::Timing::new(0.30, 6.0).curve();
    ui.animate_keys(
        row,
        &[
            pxui::ui::Keyframe::opacity(0.0, 0.3).curve(curve),
            pxui::ui::Keyframe::opacity(0.30, 1.0).curve(curve),
        ],
        &pxui::Keyframes::DEFAULT,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn promotion_uses_the_previous_row_with_the_same_identity() {
        let scene = ReplyMotion::default();
        scene.fresh(1, 0.0, Some(1), [1, 2].into_iter());
        let cover = Rect::new(1.0, 100.0, 28.0, 28.0);
        let title = Rect::new(41.0, 110.0, 130.0, 19.6);
        scene.rows.borrow_mut()[1] = Some(Row {
            key: 2,
            cover,
            title,
            font: 14.0,
        });
        assert_eq!(scene.fresh(2, 0.2, Some(2), [2, 3].into_iter()), 2);
        let (start, from) = scene.promotion.get().unwrap();
        assert_eq!((start, from.cover, from.title), (0.2, cover, title));
        scene.fresh(3, 0.25, Some(3), [3, 4].into_iter());
        assert!(scene.promotion.get().is_none());
    }

    #[test]
    fn matching_rows_stay_and_quick_replies_skip_fades() {
        let scene = ReplyMotion::default();
        assert_eq!(scene.fresh(1, 0.0, Some(1), [1, 2].into_iter()), 3);
        assert_eq!(scene.fresh(1, 1.0, Some(1), [1, 2].into_iter()), 0);
        assert_eq!(scene.fresh(2, 1.0, Some(2), [2, 3].into_iter()), 2);
        assert_eq!(scene.fresh(3, 1.05, Some(4), [4, 3].into_iter()), 0);
    }
}
