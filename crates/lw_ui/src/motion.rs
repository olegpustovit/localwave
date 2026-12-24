//! Use retained table transforms, never reshape/rebuild just for entrance ticks. Same-time
//! opacity/offset channels compose as one pose. Navigation starts page and bounded first-row
//! entrances; query/catalog/player updates do not restart them. Respect reduced motion, stop
//! repainting after settlement and retain viewport clips. Matrix glyphs use padded minutes, one-
//! column colon, 43-point height and 0.78-unit dots; only changed digits fade in two steps over 140
//! ms with 16 ms row stagger. Share seven fading rows across digits so carries do not grow
//! capacity.
//!
//! Reference motion tokens. Curves and samples stay inline on animation paths.
use pxui::theme::Curve;

/// Playback visuals share the same idle tick.
pub(crate) const PLAYBACK_RATE: pxui::Rate = pxui::Rate::Ambient(20);

pub const INSTANT: f32 = 0.08;
pub const QUICK: f32 = 0.14;
pub const BASE: f32 = 0.24;
pub const SLOW: f32 = 0.42;
pub const AMBIENT: f32 = 1.6;
pub const STAGGER: f32 = 0.018;

/// The ease-out control points of `out`.
pub const OUT: [f32; 4] = [0.16, 1.0, 0.3, 1.0];
pub const fn out(duration: f32) -> Curve {
    Curve::Bezier {
        duration,
        points: OUT,
    }
}
pub const fn ease_in(duration: f32) -> Curve {
    Curve::Bezier {
        duration,
        points: [0.7, 0.0, 0.84, 0.0],
    }
}
pub const fn in_out(duration: f32) -> Curve {
    Curve::Bezier {
        duration,
        points: [0.65, 0.0, 0.35, 1.0],
    }
}
pub const fn spring(duration: f32) -> Curve {
    Curve::Table {
        duration,
        count: 12,
        positions: [
            0.0, 0.0105, 0.021, 0.044, 0.129, 0.167, 0.205, 0.245, 0.284, 0.377, 0.472, 1.0, 0.0,
            0.0, 0.0, 0.0,
        ],
        values: [
            0.0, 0.009, 0.035, 0.141, 0.723, 0.938, 1.017, 1.043, 1.035, 1.01, 0.997, 1.0, 0.0,
            0.0, 0.0, 0.0,
        ],
    }
}
pub const fn steps(count: u32, duration: f32) -> Curve {
    Curve::Steps { count, duration }
}

/// Animate retained contents once per navigation, without rebuilding them on motion ticks.
pub(crate) fn enter(
    ui: &mut pxui::Ui,
    view: &pxui::Handle,
    generation: u64,
    offset: (f32, f32),
    duration: f32,
    delay: f32,
) {
    if ui.state(view, i64::MIN) == generation as i64 {
        return;
    }
    ui.set_state(view, generation as i64);
    arrive(ui, view, offset, (duration, delay), 0.0);
}

/// Plays a view's way in from `elapsed` seconds into it.
fn arrive(
    ui: &mut pxui::Ui,
    view: &pxui::Handle,
    offset: (f32, f32),
    (duration, delay): (f32, f32),
    elapsed: f32,
) {
    use pxui::{Keyframes, ui::Keyframe};
    if ui.tokens().reduced_motion {
        return;
    }
    let curve = out(duration);
    ui.animate_keys(
        view,
        &[
            Keyframe::opacity(0.0, 0.0).curve(curve),
            Keyframe::offset(0.0, offset.0, offset.1).curve(curve),
            Keyframe::opacity(delay, 0.0).curve(curve),
            Keyframe::opacity(delay + duration, 1.0).curve(curve),
            Keyframe::offset(delay + duration, 0.0, 0.0).curve(curve),
        ],
        &Keyframes::DEFAULT.offset(elapsed),
    );
}

/// A view of the playing song showing `id` (the song, or its cover): one further down the queue comes in from the right, one
/// further up from the left.
pub(crate) fn song(
    ui: &mut pxui::Ui,
    view: &pxui::Handle,
    id: i64,
    catalog: &crate::catalog::Catalog,
) {
    const ID: i64 = (1 << 40) - 1;
    let place = catalog.queue.as_ref().and_then(|queue| queue.current);
    let now = (place.unwrap_or(0) as i64) << 40 | id & ID;
    let was = ui.state(view, -1);
    if was == now {
        return;
    }
    ui.set_state(view, now);
    // the first is simply there; one the queue moved has not changed
    if was != -1 && was & ID != now & ID {
        let side = if now >> 40 < was >> 40 { -56.0 } else { 56.0 };
        arrive(ui, view, (side, 0.0), (SLOW, 0.0), 0.0);
    }
}

/// A view key no build repeats: the view rebuilds with its parent and only keeps its pose.
pub(crate) fn always() -> u64 {
    static BUILDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    BUILDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// The selection mark filling `place`, drawn out from its middle while `on`: along the row, or both ways with `square`.
pub(crate) fn mark(
    ui: &mut pxui::Ui,
    place: &pxui::Handle,
    ink: pxui::geom::Rgba,
    on: bool,
    square: bool,
) {
    use pxui::{Fill, Keyframes, ui::Keyframe};
    let mut view = None;
    ui.within(place, &mut |ui| {
        view = Some(ui.view_of("mark", &0, |ui| {
            let fill = pxui::Node::column().w(pxui::Size::Grow).h(pxui::Size::Grow);
            let fill = ui.node("ink", fill);
            ui.canvas(&fill, move |paint, rect| paint.fill(rect, Fill::new(ink)));
        }));
    });
    let view = view.unwrap();
    let was = ui.state(&view, -1);
    if was == i64::from(on) {
        return;
    }
    ui.set_state(&view, i64::from(on));
    let to = if on { 1.0 } else { 0.0 };
    // a mark that starts off has nothing to retract
    let still = ui.tokens().reduced_motion || (was == -1 && !on);
    let from = if still { to } else { 1.0 - to };
    let height = |x: f32| if square { x } else { 1.0 };
    let curve = out(BASE);
    let keys = [
        Keyframe::scale(0.0, from, height(from)).curve(curve),
        Keyframe::scale(BASE, to, height(to)).curve(curve),
    ];
    ui.animate_keys(&view, &keys, &Keyframes::DEFAULT);
}

pub(crate) struct Page {
    generation: u64,
    offset: (f32, f32),
    elapsed: f32,
}
impl Page {
    pub fn new(ui: &mut pxui::Ui, generation: u64) -> Self {
        use pxui::ui::Node;
        let marker = ui.node("entry-generation", Node::column().w_px(0.0).h_px(0.0));
        let clock = ui.node("entry-start", Node::column().w_px(0.0).h_px(0.0));
        let now = ui.now();
        if ui.state(&marker, i64::MIN) != generation as i64 {
            ui.set_state(&marker, generation as i64);
            ui.set_state(&clock, now.to_bits() as i64);
        }
        let start = f64::from_bits(ui.state(&clock, now.to_bits() as i64) as u64);
        Self {
            generation,
            offset: (0.0, 10.0),
            elapsed: (now - start) as f32,
        }
    }
    /// Rows feather in from the side the page came from.
    pub fn from(mut self, side: f32) -> Self {
        self.offset = (side * 40.0, 0.0);
        self
    }
    /// A row's turn is its place and the page's clock, so rows sorted anew on the way in still come in order.
    pub fn row(&self, ui: &mut pxui::Ui, view: &pxui::Handle, index: usize) {
        let delay = index as f32 * STAGGER;
        if index >= 16 || self.elapsed >= SLOW + 15.0 * STAGGER {
            return;
        }
        let turn = (self.generation as i64) << 4 | index as i64;
        if ui.state(view, i64::MIN) != turn {
            ui.set_state(view, turn);
            arrive(ui, view, self.offset, (SLOW, delay), self.elapsed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_matches_swift_and_browser_vectors_without_allocating() {
        let spring = spring(1.0);
        assert!(spring.valid());
        let samples = [
            (0.0, 0.0),
            (0.0105, 0.009),
            (0.021, 0.035),
            (0.044, 0.141),
            (0.129, 0.723),
            (0.167, 0.938),
            (0.205, 1.017),
            (0.245, 1.043),
            (0.284, 1.035),
            (0.377, 1.01),
            (0.472, 0.997),
            (1.0, 1.0),
        ];
        mem_sys::local_reset();
        for (time, value) in samples.into_iter().chain([(0.75, 0.99858)]) {
            assert!((spring.at(time as f32) as f64 - value).abs() < 1.0e-6);
        }
        for tick in 0..=10_000 {
            let time = tick as f64 / 10_000.0;
            let pair = samples.windows(2).find(|w| time <= w[1].0).unwrap();
            let [(a, av), (b, bv)] = [pair[0], pair[1]];
            let reference = av + (bv - av) * (time - a) / (b - a);
            assert!((spring.at(time as f32) as f64 - reference).abs() < 1.0e-6);
        }
        for (time, value) in [
            (0.0, 0.0),
            (0.1, 0.494391),
            (0.25, 0.825622),
            (0.5, 0.971779),
            (0.75, 0.997677),
            (1.0, 1.0),
        ] {
            assert!((out(1.0).at(time) - value).abs() < 1.0e-5);
        }
        let start = 815_000_000.123_456_f64;
        for row in 0..7 {
            let delay = row as f64 * 0.016;
            for (offset, expected) in [(0.07, 0.5), (0.14, 1.0)] {
                let age = (start + delay + offset) - start - delay;
                assert_eq!(steps(2, QUICK).at(age as f32), expected);
            }
        }
        for step in 0..=12 {
            let age = (start + step as f64 * 1.6 / 12.0) - start;
            assert_eq!(steps(12, AMBIENT).at(age as f32), step as f32 / 12.0);
        }
        assert_eq!(mem_sys::local_alloc_count(), 0);
        assert_eq!(spring.at(-1.0), 0.0);
        assert_eq!(spring.at(2.0), 1.0);
        assert_eq!(steps(2, QUICK).at(-1.0), 0.0);
        assert_eq!(steps(2, QUICK).at(2.0), 1.0);
        assert!(spring.at(0.245) > 1.0 && !spring.finished(0.245));
        assert!(!spring.finished(0.999) && spring.finished(1.0));
    }
}
