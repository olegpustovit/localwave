//! The outgoing cover reveals the new one along the direction of the queue.
use super::*;
use crate::motion::{Pose, TOW, beat, mix, window};
use lw_core::queue::{Entry, RepeatMode};
use std::cell::Cell;

#[derive(Clone, Copy, Default)]
pub(in crate::shell) struct TrackTurn {
    current: Option<i64>,
    queue: (usize, usize),
    turn: Option<(i64, f64, f32)>,
    expected: Option<Expected>,
}

#[derive(Clone, Copy)]
struct Expected {
    entry: Entry,
    queue: (usize, usize),
    command: u64,
}

#[derive(Clone, Copy)]
pub(in crate::shell) struct Turn {
    out: i64,
    age: f32,
    side: f32,
}

fn direction(previous: (usize, usize), next: (usize, usize)) -> f32 {
    if previous.0 == next.0 && next.1 < previous.1 {
        -1.0
    } else {
        1.0
    }
}

impl TrackTurn {
    pub(in crate::shell) fn skip(
        &mut self,
        catalog: &Catalog,
        current: Option<Entry>,
        repeat: RepeatMode,
        previous: bool,
        accepted: (u64, f64),
    ) {
        let Some(queue) = catalog.queue.as_ref() else {
            return;
        };
        let order = queue.entries.as_ptr() as usize;
        let start = self
            .expected
            .filter(|pending| pending.queue.0 == order)
            .map(|pending| pending.queue.1)
            .or_else(|| {
                queue
                    .current
                    .filter(|&index| queue.entries.get(index).copied() == current)
            });
        let Some(start) = start else { return };
        let len = queue.entries.len();
        if start >= len {
            return;
        }
        let index = if previous {
            if start == 0 { len - 1 } else { start - 1 }
        } else {
            match repeat {
                RepeatMode::One => start,
                RepeatMode::All => (start + 1) % len,
                RepeatMode::None if start + 1 < len => start + 1,
                RepeatMode::None => return,
            }
        };
        let (command, now) = accepted;
        let from = queue.entries[start];
        let next = queue.entries[index];
        if from.song_id != next.song_id && catalog.row_index(next.song_id).is_some() {
            self.turn = Some((from.song_id, now, if previous { -1.0 } else { 1.0 }));
            self.current = Some(next.song_id);
        }
        self.expected = Some(Expected {
            entry: next,
            queue: (order, index),
            command,
        });
    }

    pub(in crate::shell) fn confirm(&mut self, command: u64, current: Option<Entry>) {
        if let Some(expected) = self.expected.filter(|pending| command >= pending.command) {
            self.expected = None;
            if current != Some(expected.entry) {
                self.turn = None;
                self.current = current.map(|entry| entry.song_id);
            }
        }
    }

    /// Only artwork and credits look ahead. Clock, scrubber and playback actions use the worker status.
    pub(in crate::shell) fn display<'a>(
        self,
        player: &PlayerView<'a>,
        catalog: &'a Catalog,
    ) -> PlayerView<'a> {
        if let Some(row) = self
            .expected
            .and_then(|expected| catalog.row_index(expected.entry.song_id))
        {
            let row = catalog.row(row);
            PlayerView {
                current_id: Some(row.id),
                title: row.title,
                artist: row.artist,
                album: row.album,
                ..*player
            }
        } else {
            PlayerView { ..*player }
        }
    }

    pub(in crate::shell) fn sample(
        state: &Cell<Self>,
        ui: &mut Ui,
        player: &PlayerView<'_>,
        catalog: &Catalog,
    ) -> Option<Turn> {
        let mut was = state.get();
        let queue = catalog.queue.as_ref().map_or((0, 0), |q| {
            (q.entries.as_ptr() as usize, q.current.unwrap_or(0))
        });
        if was.current != player.current_id {
            was.turn = was
                .current
                .zip(player.current_id)
                .map(|(old, _)| (old, ui.now(), direction(was.queue, queue)));
            was.current = player.current_id;
        }
        was.queue = queue;
        let running = was.turn.and_then(|(out, began, side)| {
            let age = (ui.now() - began) as f32;
            (!ui.tokens().reduced_motion && age < TOW.seconds + beat(2)).then_some(Turn {
                out,
                age,
                side,
            })
        });
        if running.is_none() {
            was.turn = None;
        }
        state.set(was);
        if running.is_some() {
            ui.request_frame();
        }
        running
    }
}

pub(in crate::shell) fn text(ui: &mut Ui, node: &Handle, turn: Option<Turn>, part: usize) {
    turn.map_or(Pose::REST, |turn| {
        let p = TOW.progress(turn.age, beat(part));
        Pose {
            x: turn.side * 22.0 * (1.0 - p),
            opacity: mix(0.15, 1.0, window(p, 0.0, 0.8)),
            ..Pose::REST
        }
    })
    .apply(ui, node, (0.0, 0.0));
}

pub(in crate::shell) fn cover(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    catalog: &Catalog,
    size: f32,
    turn: Option<Turn>,
    labeled: bool,
) -> Handle {
    let row = player
        .current_id
        .and_then(|id| catalog.row_index(id))
        .map(|i| catalog.row(i));
    let artwork = player.artwork.map_or(0, crate::artwork::Images::revision);
    let input = (
        player.current_id,
        artwork,
        std::sync::Arc::as_ptr(&catalog.library) as usize,
        size.to_bits(),
        labeled,
    );
    let clip = ui.view_of(
        "cover-frame",
        &(
            input,
            turn.map(|turn| (turn.out, turn.age.to_bits(), turn.side.to_bits())),
        ),
        |ui| {
            let outgoing = turn.and_then(|turn| {
                let row = row?;
                let old = catalog.row(catalog.row_index(turn.out)?);
                let path = old.cover_art_path?;
                if old.cover_art_id == row.cover_art_id {
                    return None;
                }
                Some((
                    turn,
                    player.artwork?.get(old.cover_art_id, path, size, None)?,
                ))
            });
            let art = ui.view_of("cover-current", &input, |ui| {
                let picture = ui.node(
                    "artwork",
                    Node::stack().w_px(size).h_px(size).look(PANEL_FILL),
                );
                paint_artwork(ui, &picture, row, size, player.artwork);
                if labeled {
                    ui.a11y_name(&picture, "Current track artwork");
                }
            });
            ui.set_node_layout(&art, &Node::stack().w_px(size).h_px(size));
            let scale =
                outgoing.map_or(1.0, |(turn, _)| mix(0.94, 1.0, TOW.progress(turn.age, 0.0)));
            ui.set_view(&art, &pxui::ViewTransform::DEFAULT.scale(scale));
            if let Some((turn, image)) = outgoing {
                let p = TOW.progress(turn.age, 0.0);
                if p < 1.0 {
                    let (x, width, source) =
                        outgoing_region(size, image.width, image.height, p, turn.side);
                    let ghost = ui.node(
                        "cover-outgoing",
                        Node::stack().at(x, 0.0).w_px(width).h_px(size),
                    );
                    ui.canvas(&ghost, move |paint, rect| {
                        let _ = paint.image_region(rect, &image, source, [0.0; 4], Rgba::WHITE);
                    });
                }
            }
        },
    );
    ui.set_node_layout(
        &clip,
        &Node::stack().w_px(size).h_px(size).flags(Flags::CLIP),
    );
    clip
}

fn outgoing_region(size: f32, width: u32, height: u32, p: f32, side: f32) -> (f32, f32, Rect) {
    let (width, height) = (width as f32, height as f32);
    let square = width.min(height);
    let visible = 1.0 - p;
    (
        if side > 0.0 { 0.0 } else { size * p },
        size * visible,
        Rect::new(
            (width - square) * 0.5 + if side > 0.0 { square * p } else { 0.0 },
            (height - square) * 0.5,
            square * visible,
            square,
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn departing_cover_samples_only_the_part_inside_its_frame() {
        assert_eq!(
            outgoing_region(200.0, 400, 200, 0.25, 1.0),
            (0.0, 150.0, Rect::new(150.0, 0.0, 150.0, 200.0))
        );
        assert_eq!(
            outgoing_region(200.0, 400, 200, 0.25, -1.0),
            (50.0, 150.0, Rect::new(100.0, 0.0, 150.0, 200.0))
        );
    }

    #[test]
    fn accepted_skips_preview_queue_labels_and_keep_the_press_clock() {
        let mut catalog = crate::tests::prepared(
            (1..=3)
                .map(|id| lw_core::Song {
                    id: Some(id),
                    title: format!("Track {id}"),
                    ..Default::default()
                })
                .collect(),
        );
        let entries = [
            Entry { id: 8, song_id: 1 },
            Entry { id: 9, song_id: 2 },
            Entry { id: 10, song_id: 3 },
        ];
        catalog.queue = Some(std::sync::Arc::new(crate::queue::Snapshot::new(
            1,
            std::sync::Arc::from(entries),
            Some(0),
            std::sync::Arc::new(lw_core::context::PlaybackContext::Library),
            false,
        )));
        let real = PlayerView {
            current_id: Some(1),
            duration: 42.0,
            ..Default::default()
        };
        let mut turn = TrackTurn::default();
        turn.skip(
            &catalog,
            Some(entries[0]),
            RepeatMode::None,
            false,
            (12, 4.0),
        );
        assert_eq!(turn.display(&real, &catalog).current_id, Some(2));
        assert_eq!(turn.display(&real, &catalog).duration, 42.0);
        assert_eq!(turn.turn, Some((1, 4.0, 1.0)));
        turn.skip(
            &catalog,
            Some(entries[0]),
            RepeatMode::None,
            false,
            (13, 4.1),
        );
        turn.confirm(12, Some(entries[1]));
        assert_eq!(turn.display(&real, &catalog).current_id, Some(3));
        turn.confirm(13, Some(entries[2]));
        assert!(turn.expected.is_none());
        assert_eq!(turn.turn, Some((2, 4.1, 1.0)));
    }

    #[test]
    fn previous_reverses_only_within_the_same_queue() {
        assert_eq!(direction((3, 5), (3, 4)), -1.0);
        assert_eq!(direction((3, 5), (3, 6)), 1.0);
        assert_eq!(direction((3, 5), (4, 0)), 1.0);
    }
}
