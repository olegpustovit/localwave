//! Timings and poses from the approved proto-f motion.js. Frame clocks are in seconds.
use pxui::{Handle, Keyframes, Rect, Ui, ui::Keyframe};

use super::STAGGER;

#[cfg(debug_assertions)]
mod reference;
#[cfg(debug_assertions)]
#[doc(hidden)]
pub use reference::{begin_reference_poses, end_reference_poses};
#[cfg(debug_assertions)]
pub(crate) use reference::{name_reference_pose, name_reference_transform};

pub const REDUCED: f32 = 0.12;
pub const TOW: Timing = Timing::new(0.56, 0.0);
pub const ENTER: Timing = Timing::new(0.30, 8.0);
pub const SHORT: Timing = Timing::new(0.30, 6.0);
pub const MOVE: Timing = Timing::new(0.42, 5.0);
pub const LINE: Timing = Timing::new(0.64, 0.0);
pub const DRAW: Timing = Timing::new(0.40, 0.0);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    pub seconds: f32,
    pub launch: f32,
}

impl Timing {
    pub const fn new(seconds: f32, launch: f32) -> Self {
        Self { seconds, launch }
    }

    pub const fn quicker(self, factor: f32) -> Self {
        Self::new(self.seconds * factor, self.launch)
    }

    /// The prototype curve for a compositor-driven animation from rest.
    pub const fn curve(self) -> pxui::theme::Curve {
        pxui::theme::Curve::Glide {
            duration: self.seconds,
            c: 15.0 - self.launch,
        }
    }

    /// Sample a 0 to 1 entrance after the given delay, in seconds.
    pub fn progress(self, elapsed: f32, delay: f32) -> f32 {
        self.curve().at(elapsed - delay)
    }
}

pub use pxui::motion::GlideSample as Sample;

#[derive(Clone, Copy, Debug)]
pub struct Glide(pxui::motion::Glide);

impl Glide {
    pub fn new(timing: Timing, from: f32, speed: Option<f32>, to: f32) -> Self {
        Self(pxui::motion::Glide::new(
            timing.seconds,
            timing.launch,
            from,
            speed,
            to,
        ))
    }

    pub const fn duration(self) -> f32 {
        self.0.duration()
    }

    pub fn at(self, elapsed: f32) -> Sample {
        self.0.at(elapsed)
    }

    pub fn take_over(self, elapsed: f32, timing: Timing, to: f32) -> Self {
        Self(self.0.take_over(elapsed, timing.seconds, to))
    }
}

/// Independent cover and title tracks for a navigation shared element.
#[derive(Clone, Copy, Debug)]
pub struct TowTrack {
    glide: [Glide; 3],
    wait: [f32; 3],
}

impl TowTrack {
    /// A cover leads into detail. Both name axes wait a beat when the title lands beside the cover from below.
    pub fn open(name_below_to_beside: bool) -> Self {
        Self {
            glide: [Glide::new(TOW, 0.0, None, 1.0); 3],
            wait: [
                0.0,
                if name_below_to_beside { beat(1) } else { 0.0 },
                beat(1),
            ],
        }
    }

    pub(crate) fn open_title() -> Self {
        Self {
            wait: [0.0; 3],
            ..Self::open(false)
        }
    }

    /// A settled detail returns to the list on the same path with no stagger.
    pub fn close() -> Self {
        Self::close_with(TOW.quicker(0.86))
    }

    pub(crate) fn close_from_swipe(from: [Rect; 2], to: [Rect; 2], with_cover: bool) -> Self {
        let mut tracks = Self::close_with(TOW);
        if with_cover {
            let bottom = |rect: Rect| rect.y + rect.h;
            if from[1].y > bottom(from[0]) - 4.0 && to[1].y < bottom(to[0]) {
                tracks.wait = [0.0, beat(1), beat(1)];
            } else if !(to[1].y > bottom(to[0]) - 4.0 && from[1].y < bottom(from[0])) {
                tracks.wait = [0.0, 0.0, beat(1)];
            }
        }
        tracks
    }

    fn close_with(timing: Timing) -> Self {
        Self {
            glide: [Glide::new(timing, 1.0, None, 0.0); 3],
            wait: [0.0; 3],
        }
    }

    /// Starts a new clock at each axis's present place and speed.
    pub fn redirect(self, elapsed: f32, opening: bool) -> Self {
        let timing = if opening { TOW } else { TOW.quicker(0.86) };
        let to = if opening { 1.0 } else { 0.0 };
        Self {
            glide: self
                .at(elapsed)
                .map(|s| Glide::new(timing, s.place, Some(s.speed), to)),
            wait: [0.0; 3],
        }
    }

    /// Returns cover progress, leading title progress, and lagging title progress.
    pub fn at(self, elapsed: f32) -> [Sample; 3] {
        std::array::from_fn(|i| self.glide[i].at(elapsed - self.wait[i]))
    }

    /// Time until all three tracks arrive.
    pub fn duration(self) -> f32 {
        self.glide
            .into_iter()
            .zip(self.wait)
            .map(|(glide, wait)| glide.duration() + wait)
            .fold(0.0, f32::max)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub x: f32,
    pub y: f32,
    pub sx: f32,
    pub sy: f32,
    pub opacity: f32,
}

impl Pose {
    pub const REST: Self = Self {
        x: 0.0,
        y: 0.0,
        sx: 1.0,
        sy: 1.0,
        opacity: 1.0,
    };

    /// Sets one sampled pose on a retained view. The anchor is fractional within its box.
    pub fn apply(self, ui: &mut Ui, view: &Handle, anchor: (f32, f32)) -> bool {
        let alpha = self.opacity.clamp(0.0, 1.0);
        let applied = ui.animate_keys(
            view,
            &[
                Keyframe::offset(0.0, self.x, self.y),
                Keyframe::scale(0.0, self.sx, self.sy).anchor(anchor.0, anchor.1),
                Keyframe::opacity(0.0, alpha),
            ],
            &Keyframes::DEFAULT,
        );
        #[cfg(debug_assertions)]
        if applied {
            reference::record(*view, alpha);
        }
        applied
    }
}

pub fn window(p: f32, from: f32, to: f32) -> f32 {
    ((p - from) / (to - from)).clamp(0.0, 1.0)
}

pub fn mix(from: f32, to: f32, p: f32) -> f32 {
    from + (to - from) * p
}

pub fn beat(index: usize) -> f32 {
    index.min(15) as f32 * STAGGER
}

/// The cover and title travel from their smaller rectangle to the prepared large copy.
/// Pass separate progress for each axis when the title has to clear the cover first.
pub fn tow(from: Rect, to: Rect, x: f32, y: f32) -> Pose {
    let ((x, y), scale) = pxui::motion::rect_travel(from, to, (x, y));
    Pose {
        x,
        y,
        sx: scale,
        sy: scale,
        ..Pose::REST
    }
}

/// The first line of a travelling title. Give both cover bounds when the text must clear the art.
/// Use the title's height when its line wraps, is clipped, or changes wording. Otherwise use its width.
/// For titles that stay beside their cover, sample the vertical path one beat after the horizontal path.
pub fn tow_name(
    from: Rect,
    to: Rect,
    covers: Option<(Rect, Rect)>,
    p: f32,
    q: f32,
    fit_height: bool,
) -> Pose {
    let mut x = mix(from.x, to.x, p);
    let mut y = mix(from.y, to.y, q);
    if let Some((a, b)) = covers {
        let a_bottom = a.y + a.h;
        let b_bottom = b.y + b.h;
        let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
        if to.y > b_bottom - 4.0 && from.y < a_bottom {
            let gap = to.y - b_bottom;
            x = mix(from.x, to.x, q);
            y = mix(a_bottom, b_bottom, p)
                + gap
                + (from.y - a_bottom - gap) * (1.0 - smooth(window(p, 0.0, 0.14)));
        } else if from.y > a_bottom - 4.0 && to.y < b_bottom {
            x = mix(a.x, b.x, p) + mix(from.x - a.x, to.x - b.x, smooth(window(p, 0.0, 0.5)));
            y = mix(a_bottom, b_bottom, p)
                + mix(
                    from.y - a_bottom,
                    to.y - b_bottom,
                    smooth(window(p, 0.4, 1.0)),
                );
        }
    }
    let scale = mix(
        if fit_height {
            from.h / to.h
        } else {
            from.w / to.w
        },
        1.0,
        p,
    );
    Pose {
        x: x - to.x,
        y: y - to.y,
        sx: scale,
        sy: scale,
        ..Pose::REST
    }
}

/// Rows and titles print upwards, ten points, with opacity complete at 80% of the path.
pub fn section(elapsed: f32, index: usize) -> Pose {
    let p = ENTER.progress(elapsed, beat(index));
    Pose {
        y: 10.0 * (1.0 - p),
        opacity: window(p, 0.0, 0.8),
        ..Pose::REST
    }
}

/// Library tabs travel from the side of the selected tab, twenty-four points.
pub fn inner(elapsed: f32, index: usize, side: f32) -> Pose {
    let p = ENTER.progress(elapsed, beat(index));
    Pose {
        x: side * 24.0 * (1.0 - p),
        opacity: window(p, 0.0, 0.8),
        ..Pose::REST
    }
}

/// One level deeper in a folder, a list or About. The phone moves by a page width.
pub fn step(p: f32, side: f32, phone_width: Option<f32>) -> Pose {
    let width = phone_width.unwrap_or(32.0);
    let opacity = if phone_width.is_some() {
        1.0
    } else {
        window(p, 0.12, 0.7)
    };
    Pose {
        x: side * width * (1.0 - p),
        opacity,
        ..Pose::REST
    }
}

/// A visible row which existed before a sort or filter moves from its old place.
/// A new row uses the section entrance.
pub fn deal(elapsed: f32, index: usize, previous_offset: Option<(f32, f32)>) -> Pose {
    let Some((x, y)) = previous_offset else {
        return section(elapsed, index);
    };
    let left = 1.0 - MOVE.progress(elapsed, 0.0);
    Pose {
        x: x * left,
        y: y * left,
        ..Pose::REST
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plate {
    Menu,
    Card,
    Sheet,
}

impl Plate {
    pub const fn timing(self) -> Timing {
        match self {
            Self::Menu => Timing::new(0.32, 6.0),
            Self::Card => Timing::new(0.46, 3.0),
            Self::Sheet => TOW,
        }
    }
}

/// A menu or card unfolds from its key. A sheet below the page slides up from its foot.
pub fn plate(kind: Plate, from: Rect, to: Rect, x: f32, y: f32) -> Pose {
    if kind == Plate::Sheet {
        return Pose {
            y: (to.h + 8.0) * (1.0 - y),
            ..Pose::REST
        };
    }
    Pose {
        x: (from.x - to.x) * (1.0 - x),
        y: (from.y - to.y) * (1.0 - y),
        sx: mix(from.w / to.w, 1.0, x).max(0.001),
        sy: mix(from.h / to.h, 1.0, y).max(0.001),
        ..Pose::REST
    }
}

/// Fraction revealed from the left. Supply per-digit column counts for a stepped clock.
pub fn draw(p: f32, columns: &[u8]) -> f32 {
    if p <= 0.0 || columns.is_empty() {
        return p.clamp(0.0, 1.0);
    }
    let count = ((p * columns.len() as f32).ceil() as usize).min(columns.len());
    let sum = |columns: &[u8]| columns.iter().map(|&width| u32::from(width)).sum::<u32>();
    let total = sum(columns);
    if total == 0 {
        return p.clamp(0.0, 1.0);
    }
    sum(&columns[..count]) as f32 / total as f32
}

/// Release a dragged track with its finger velocity in track units per second.
pub fn take_over(timing: Timing, place: f32, speed: f32, target: f32) -> Glide {
    Glide::new(timing, place, Some(speed), target)
}

/// The system preference and the app switch are combined by the host in FrameIn.
/// During the fade the surface already occupies its final geometry.
pub fn reduced(ui: &Ui, elapsed: f32, closing: bool) -> Option<Pose> {
    let p = (elapsed / REDUCED).clamp(0.0, 1.0);
    ui.tokens().reduced_motion.then_some(Pose {
        opacity: if closing { 1.0 - p } else { p },
        ..Pose::REST
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reversing_a_tow_keeps_both_title_clocks_and_the_cover() {
        let opening = TowTrack::open(false);
        assert_eq!(opening.at(0.01)[2].place, 0.0);
        let before = opening.at(0.13);
        let closing = opening.redirect(0.13, false);
        for (old, new) in before.into_iter().zip(closing.at(0.0)) {
            assert_eq!(old.place, new.place);
            assert!((old.speed - new.speed).abs() < 0.00001);
        }
        let before = closing.at(0.14);
        let reopening = closing.redirect(0.14, true);
        for (old, new) in before.into_iter().zip(reopening.at(0.0)) {
            assert_eq!(old.place, new.place);
            assert!((old.speed - new.speed).abs() < 0.00001);
        }
        assert!(
            reopening
                .at(reopening.duration())
                .into_iter()
                .all(|s| s.place == 1.0 && s.speed == 0.0)
        );
        let full = TowTrack::close();
        assert!((full.duration() - 0.56 * 0.86).abs() < f32::EPSILON);
        assert!(full.at(full.duration()).into_iter().all(|s| s.place == 0.0));
    }

    #[test]
    fn interruption_preserves_place_and_speed_and_fast_release_shortens() {
        let outward = Glide::new(TOW, 0.0, None, 1.0);
        let current = outward.at(0.08);
        let back = outward.take_over(0.08, TOW.quicker(0.86), 0.0);
        assert_eq!(back.at(0.0).place, current.place);
        assert!((back.at(0.0).speed - current.speed).abs() < 1e-5);
        assert!(back.at(0.001).place > current.place);
        for i in 0..=560 {
            let t = i as f32 * 0.001;
            assert!(back.at(t).place >= 0.0);
            let s = t / TOW.seconds;
            let expected = 1.0 - (1.0 - s).powi(3) * (1.0 + 15.0 * s) / (1.0 + 6.0 * s).powi(2);
            assert!((outward.at(t).place - expected).abs() < 1e-6);
        }
        let fast = take_over(TOW, 0.7, 45.0, 1.0);
        assert!((fast.duration() - 0.1).abs() < 1e-6);
        assert!((fast.at(0.0).speed - 45.0).abs() < 1e-5);
        assert_eq!(
            fast.at(0.1),
            Sample {
                place: 1.0,
                speed: 0.0
            }
        );
    }

    #[test]
    fn a_title_going_below_a_cover_clears_its_edge_before_crossing() {
        let covers = Some((
            Rect::new(0.0, 0.0, 40.0, 40.0),
            Rect::new(0.0, 0.0, 160.0, 160.0),
        ));
        let from = Rect::new(50.0, 10.0, 80.0, 14.0);
        let to = Rect::new(0.0, 172.0, 180.0, 24.0);
        let from_pose = tow_name(from, to, covers, 0.0, 0.0, false);
        assert_eq!((from_pose.x, from_pose.y), (50.0, -162.0));
        let corner = tow_name(from, to, covers, 0.15, 0.0, false);
        assert_eq!(corner.x, from_pose.x);
        assert!((to.y + corner.y - 70.0).abs() < 1e-5);
        assert_eq!(tow_name(from, to, covers, 1.0, 1.0, false), Pose::REST);
    }

    #[test]
    fn poses_pin_prototype_geometry_and_beats() {
        assert_eq!(section(0.018, 2).y, 10.0);
        assert_eq!(inner(0.0, 0, -1.0).x, -24.0);
        assert_eq!(step(0.25, 1.0, Some(390.0)).x, 292.5);
        assert_eq!(deal(0.0, 0, Some((4.0, -12.0))).y, -12.0);
        assert_eq!(draw(0.5, &[6, 2, 6, 6]), 0.4);
        let from = Rect::new(10.0, 20.0, 20.0, 5.0);
        let to = Rect::new(20.0, 40.0, 40.0, 20.0);
        assert_eq!(
            plate(Plate::Card, from, to, 0.0, 1.0),
            Pose {
                x: -10.0,
                sx: 0.5,
                ..Pose::REST
            }
        );
    }
}
