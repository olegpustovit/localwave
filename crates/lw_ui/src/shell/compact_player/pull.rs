//! The mini-player and the open sheet share PXUI's vertical travel and release criteria.
use super::*;

#[derive(Clone, Copy)]
pub(in crate::shell) struct Pull {
    pub progress: f32,
    pub paper_y: f32,
    pub committed: bool,
}

/// The positive distance is from the resting sheet top to the mini-player's top.
pub(super) fn player_pull(
    ui: &mut Ui,
    region: &Handle,
    distance: f32,
    opening: bool,
) -> Option<Pull> {
    if !(1.0..=65536.0).contains(&distance) {
        return None;
    }
    let drag = ui.vertical_travel(
        region,
        if opening { -distance } else { distance },
        0.4,
        None,
    );
    if !drag.held && !drag.settling && !drag.committed {
        return None;
    }
    let paper_y = if opening {
        distance + drag.offset
    } else {
        drag.offset
    };
    Some(Pull {
        progress: (1.0 - paper_y / distance).clamp(0.0, 1.0),
        paper_y,
        committed: drag.committed,
    })
}
