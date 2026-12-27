//! Samples application-authored poses during the debug reference capture.

use super::Pose;
use pxui::{Handle, Rect, Ui};
use std::cell::RefCell;

thread_local! {
    static CAPTURE: RefCell<Option<Vec<(Handle, f32)>>> = const { RefCell::new(None) };
    static NAMED: RefCell<Vec<(&'static str, Handle, f32, Option<Pose>)>> = const { RefCell::new(Vec::new()) };
}

pub fn begin_reference_poses() {
    CAPTURE.with_borrow_mut(|capture| *capture = Some(Vec::new()));
    NAMED.with_borrow_mut(Vec::clear);
}

pub(crate) fn name_reference_pose(name: &'static str, view: &Handle, alpha: f32) {
    if CAPTURE.with_borrow(Option::is_some) {
        NAMED.with_borrow_mut(|poses| poses.push((name, *view, alpha, None)));
    }
}

/// Record a view moving about its top-left, before the next layout resolves its painted bounds.
pub(crate) fn name_reference_transform(name: &'static str, view: &Handle, pose: Pose) {
    if CAPTURE.with_borrow(Option::is_some) {
        NAMED.with_borrow_mut(|poses| poses.push((name, *view, pose.opacity, Some(pose))));
    }
}

pub(super) fn record(view: Handle, alpha: f32) {
    CAPTURE.with_borrow_mut(|capture| {
        if let Some(poses) = capture {
            poses.push((view, alpha));
        }
    });
}

pub fn end_reference_poses(ui: &Ui) -> (Vec<(i64, Rect, f32)>, Vec<(&'static str, Rect, f32)>) {
    let handles = CAPTURE
        .with_borrow_mut(Option::take)
        .unwrap_or_default()
        .into_iter()
        .map(|(view, alpha)| (view.box_key, ui.rect(&view), alpha))
        .collect();
    let named = NAMED
        .with_borrow_mut(std::mem::take)
        .into_iter()
        .map(|(name, view, alpha, pose)| {
            let Some(pose) = pose else {
                return (name, ui.rect(&view), alpha);
            };
            let rect = ui.local_rect(&view);
            let painted = Rect::new(
                rect.x + pose.x,
                rect.y + pose.y,
                rect.w * pose.sx,
                rect.h * pose.sy,
            );
            (name, painted, alpha)
        })
        .collect();
    (handles, named)
}
