//! The desktop song carry settles into its list or returns to the source row.
use super::*;
use crate::motion::{MOVE, Pose, SHORT, window};

#[derive(Clone, Copy)]
pub(super) struct Carry {
    song: i64,
    point: (f32, f32),
    released: Option<f64>,
    target: Option<Rect>,
    into_list: bool,
}

pub(super) fn begin(ui: &Ui, state: &ShellState, row: &Handle, song: i64) {
    if state
        .carry_song
        .get()
        .is_some_and(|carry| carry.song == song && carry.released.is_none())
    {
        return;
    }
    let source = ui.rect(row);
    state.carry_song.set(Some(Carry {
        song,
        point: ui.signal(row).pointer,
        released: None,
        target: Some(source),
        into_list: false,
    }));
}

pub(super) fn land_at(state: &ShellState, target: Option<Rect>) {
    if let Some(mut carry) = state.carry_song.get() {
        carry.target = target;
        carry.into_list = target.is_some();
        state.carry_song.set(Some(carry));
    }
}

fn departure(carry: Carry, age: f32) -> Option<Pose> {
    let timing = if carry.target.is_some() { MOVE } else { SHORT };
    if age >= timing.seconds {
        return None;
    }
    let p = timing.progress(age, 0.0);
    let Some(target) = carry.target else {
        return Some(Pose {
            opacity: 1.0 - window(p, 0.0, 0.6),
            ..Pose::REST
        });
    };
    let scale = if carry.into_list { 1.0 - 0.4 * p } else { 1.0 };
    Some(Pose {
        x: (target.x - carry.point.0 - 12.0) * p,
        y: (target.y + (target.h - 38.0) * 0.5 - carry.point.1 - 8.0) * p,
        sx: scale,
        sy: scale,
        opacity: 1.0 - window(p, 0.5, 1.0),
    })
}

pub(super) fn view(
    ui: &mut Ui,
    root: &Handle,
    catalog: &Catalog,
    player: &PlayerView<'_>,
    state: &ShellState,
) {
    let Some(mut carry) = state.carry_song.get() else {
        return;
    };
    let now = ui.now();
    let reduced = ui.tokens().reduced_motion;
    let holding = ui
        .carrying()
        .is_some_and(|payload| payload.kind.starts_with(songs::SONG_DRAG));
    if holding {
        carry.point = ui.signal(root).pointer;
        state.carry_song.set(Some(carry));
        return;
    } else if carry.released.is_none() {
        carry.point = ui.signal(root).pointer;
        carry.released = Some(now);
    }
    let pose = match carry.released {
        Some(start) if !reduced => departure(carry, (now - start) as f32),
        Some(_) => None,
        None => Some(Pose::REST),
    };
    let Some((pose, row)) = pose.zip(catalog.row_index(carry.song)) else {
        state.carry_song.set(None);
        return;
    };
    state.carry_song.set(Some(carry));
    ui.request_frame();
    let track = catalog.row(row);
    let revision = (
        carry.song,
        std::sync::Arc::as_ptr(&catalog.library) as usize,
        player.artwork.map_or(0, crate::artwork::Images::revision),
    );
    ui.within(root, &mut |ui| {
        let ghost = ui.view_of("song-drag", &revision, |ui| {
            let ink = TEXT_14.color(PAPER).ellipsis().role(Role::Unknown);
            let text_width = ui
                .text_service()
                .width(track.title, ink, None)
                .unwrap_or_default()
                .ceil()
                .min(225.0);
            ui.row(
                Node::row()
                    .w_px(55.0 + text_width)
                    .h_px(38.0)
                    .gap(10.0)
                    .padding(Edges::ZERO.l(5.0).r(12.0))
                    .align(Align::Center)
                    .look(INK_FILL),
                |ui| {
                    compact_player::artwork(ui, catalog, player, Some(row), 28.0);
                    ui.label(track.title, ink.w_px(text_width));
                },
            );
        });
        let at = (carry.point.0 + 12.0, carry.point.1 + 8.0);
        ui.set_node_layout(
            &ghost,
            &Node::row().w(Size::Fit).h_px(38.0).at(at.0, at.1).z(31),
        );
        ui.set_view(
            &ghost,
            &pxui::ViewTransform::DEFAULT
                .offset(pose.x, pose.y)
                .opacity(pose.opacity)
                .about(pose.sx, [1.0, 0.0, 0.0, 1.0], (at.0, at.1 + 19.0)),
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carried_song_travels_to_the_list_and_fades() {
        let carry = Carry {
            song: 3,
            point: (255.0, 370.0),
            released: Some(1.0),
            target: Some(Rect::new(10.0, 344.0, 210.0, 32.0)),
            into_list: true,
        };
        assert_eq!(departure(carry, 0.0), Some(Pose::REST));
        let pose = departure(carry, 0.2).unwrap();
        assert!(pose.x < -160.0 && pose.y < 0.0 && pose.sx < 1.0 && pose.opacity < 1.0);
        assert!(departure(carry, MOVE.seconds).is_none());
    }
}
