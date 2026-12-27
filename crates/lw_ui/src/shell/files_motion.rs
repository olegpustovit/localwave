//! The retained tracks for a folder page and the phone tabs.
use super::*;
use crate::motion::{SHORT, TOW, Timing, beat};

pub(super) fn form_step(ui: &mut Ui, view: &Handle, x: f32, index: usize) {
    let keys = pxui::motion::staggered_entry_keys(
        SHORT.curve(),
        SHORT.seconds,
        beat(index),
        (x, 0.0),
        (0.1, 0.7),
        [0.006, 0.030, 0.060],
    );
    ui.animate_keys(view, &keys, &pxui::Keyframes::DEFAULT);
}

pub(super) fn group(ui: &mut Ui, key: impl Into<Key>, body: impl FnMut(&mut Ui)) -> Handle {
    let view = ui.view_of(key, &crate::motion::always(), body);
    ui.set_node_layout(&view, &Node::column().w(Size::Grow).h(Size::Fit));
    view
}

#[derive(Clone, Copy)]
pub(super) struct Entrance {
    generation: u64,
    age: f32,
}

impl Entrance {
    pub(super) fn folder(ui: &mut Ui, generation: u64) -> Self {
        let clock = ui.node("folder-entrance", Node::stack().w_px(0.0).h_px(0.0));
        let marker = ui.node("folder-generation", Node::stack().w_px(0.0).h_px(0.0));
        let now = ui.now();
        if ui.state(&marker, i64::MIN) != generation as i64 {
            ui.set_state(&marker, generation as i64);
            ui.set_state(&clock, now.to_bits() as i64);
        }
        let start = f64::from_bits(ui.state(&clock, now.to_bits() as i64) as u64);
        Self {
            generation,
            age: (now - start).max(0.0) as f32,
        }
    }

    pub(super) fn part(self, ui: &mut Ui, handle: &Handle, index: usize, offset: (f32, f32)) {
        self.print(
            ui,
            handle,
            (TOW, beat(index.min(14))),
            offset,
            (0.12, 0.7),
            [0.030, 0.090, 0.147],
        );
    }

    pub(super) fn tab_part(self, ui: &mut Ui, handle: &Handle, index: usize, side: f32) {
        self.print(
            ui,
            handle,
            (TOW, beat(index.min(15))),
            (44.0 * side, 0.0),
            (0.15, 0.7),
            [0.060, 0.120, 0.200],
        );
    }

    pub(super) fn folder_part(self, ui: &mut Ui, handle: &Handle, index: usize, body: bool) {
        self.print(
            ui,
            handle,
            (TOW, beat(index.min(14))),
            (0.0, 10.0),
            if body { (0.3, 0.8) } else { (0.0, 0.0) },
            [0.060, 0.120, 0.200],
        );
    }

    pub(super) fn card_part(self, ui: &mut Ui, handle: &Handle, index: usize) {
        self.print(
            ui,
            handle,
            (Timing::new(0.46, 3.0), beat(1 + index)),
            (0.0, 16.0),
            (0.15, 0.7),
            [0.060, 0.120, 0.200],
        );
    }

    fn print(
        self,
        ui: &mut Ui,
        handle: &Handle,
        (timing, delay): (Timing, f32),
        offset: (f32, f32),
        ink_window: (f32, f32),
        ink_samples: [f32; 3],
    ) {
        if ui.tokens().reduced_motion || ui.state(handle, i64::MIN) == self.generation as i64 {
            return;
        }
        ui.set_state(handle, self.generation as i64);
        if self.age >= delay + timing.seconds {
            return;
        }
        let keys = pxui::motion::staggered_entry_keys(
            timing.curve(),
            timing.seconds,
            delay,
            offset,
            ink_window,
            ink_samples,
        );
        ui.animate_keys(handle, &keys, &pxui::Keyframes::DEFAULT.offset(self.age));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_folder_ink_moves_and_fades_while_the_page_is_retained() {
        let mut ui = crate::test_ui(pxui::Platform::Apple, Some(15), &[crate::FONT]);
        ui.verify_views(false);
        let ink = std::cell::Cell::new(None);
        let paint = |ui: &mut Ui, time| {
            crate::testing::frame(
                ui,
                &pxui::FrameIn::new(390.0, 360.0).time(time),
                &mut |ui| {
                    ui.view_of("test-folder", &1u32, |ui| {
                        let entrance = Entrance::folder(ui, 1);
                        let row = group(ui, "part", |ui| {
                            ink.set(Some(
                                ui.node(
                                    "ink",
                                    Node::row()
                                        .w_px(20.0)
                                        .h_px(16.0)
                                        .look(Look::NONE.fill(Rgba::rgb(0x64, 0x10, 0x32))),
                                ),
                            ));
                        });
                        entrance.part(ui, &row, 4, (32.0, 0.0));
                    });
                },
            )
            .unwrap();
            ui.layers()
                .flat_map(|layer| layer.instances.iter())
                .find(|shape| shape.color[..3] == [0x64, 0x10, 0x32])
                .map(|shape| (ui.rect(&ink.get().unwrap()).x, shape.view))
        };
        paint(&mut ui, 1.0);
        let early = paint(&mut ui, 1.12).expect("first ink");
        let late = paint(&mut ui, 1.25).expect("settling ink");
        let rest = paint(&mut ui, 1.75).expect("resting row");
        assert!(
            early.0 > late.0 && late.0 > rest.0,
            "{early:?}, {late:?}, {rest:?}"
        );
        assert_ne!(early.1, 0, "the ink belongs to a retained view");
    }
}
