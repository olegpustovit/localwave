use super::*;

const UNDO: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::LINK)
    .size(Size::Px(36.0), Size::Px(40.0))
    .pad(Edges::ZERO)
    .label(TEXT_14.color(PAPER).role(Role::Unknown))
    .look(&States::of(PAPER_FILL));

#[derive(Clone, Copy)]
pub(super) struct Local {
    pub id: u64,
    pub text: Query,
    pub began: f64,
    pub previous: Option<u64>,
}

#[derive(Clone, Copy)]
pub(super) struct UndoExit {
    id: u64,
    text: Query,
    began: f64,
    track: crate::motion::Glide,
}

pub(super) fn view(
    ui: &mut Ui,
    state: &ShellState,
    notice: Option<(u64, &str, bool)>,
    compact: bool,
    intent: &mut Option<Intent>,
) {
    use crate::motion::{Glide, REDUCED, SHORT, Timing};
    let now = ui.now();
    let reduced = ui.tokens().reduced_motion;
    let timing = if reduced {
        Timing::new(REDUCED, 6.0)
    } else {
        SHORT
    };
    let exit = if reduced { timing } else { timing.quicker(0.6) };
    if let Some((id, text, true)) = notice {
        if state
            .toast_undo_seen
            .get()
            .is_none_or(|(seen, _)| seen != id)
        {
            state
                .toast_undo_seen
                .set(Query::new(text).map(|text| (id, text)));
        }
    } else if let Some((id, text)) = state.toast_undo_seen.take()
        && notice.is_none()
        && state.toast_undo_exit.get().is_none()
    {
        state.toast_undo_exit.set(Some(UndoExit {
            id,
            text,
            began: now,
            track: Glide::new(exit, 1.0, None, 0.0),
        }));
    }
    let active_exit = state
        .toast_undo_exit
        .get()
        .filter(|exit| notice.is_none_or(|(id, _, _)| id == exit.id));
    if active_exit.is_none() {
        state.toast_undo_exit.set(None);
    }
    let Some((id, text, undo)) = active_exit
        .as_ref()
        .map(|exit| (exit.id, exit.text.as_str(), true))
        .or(notice)
    else {
        return;
    };
    let began = match state.toast_started.get() {
        Some((seen, start)) if seen == id => start,
        _ => {
            state.toast_started.set(Some((id, now)));
            now
        }
    };
    let age = (now - began) as f32;
    let hold = 2.2;
    let leaving = active_exit.is_some() || !undo && age >= hold;
    let exit_age = active_exit.map_or(age - hold, |exit| (now - exit.began) as f32);
    if leaving && exit_age >= active_exit.map_or(exit.seconds, |exit| exit.track.duration()) {
        if notice.is_none() {
            state.toast_undo_exit.set(None);
        }
        return;
    }
    let phase = if let Some(manual) = active_exit {
        manual.track.at(exit_age).place.clamp(0.0, 1.0)
    } else if leaving {
        1.0 - exit.progress(exit_age, 0.0)
    } else {
        timing.progress(age, 0.0)
    };
    if age < timing.seconds || leaving {
        ui.request_frame();
    } else if !undo {
        ui.repaint_after(f64::from(hold - age));
    }
    let content = ui.content_rect();
    let clearance = if compact { 130.0 } else { 92.0 };
    let y = (content.y + content.h - clearance - 40.0).max(content.y);
    let mut draw = |ui: &mut Ui| {
        let row = Node::row()
            .w_px(content.w)
            .h(Size::Fit)
            .justify(Justify::Center)
            .z(30);
        let toast = ui.node("toast", if compact { row } else { row.at(content.x, y) });
        ui.within(&toast, &mut |ui| {
            let actionable = undo && !leaving;
            let view = ui.view_of(
                Key::Id(id as i64),
                &(content.w.to_bits(), text, undo, actionable),
                |ui| {
                    ui.row(
                        Node::row()
                            .w(Size::Fit)
                            .max_w((content.w - 32.0).max(0.0))
                            .h_px(40.0)
                            .align(Align::Center)
                            .role(Role::StatusBar)
                            .pad_x(16.0)
                            .gap(12.0)
                            .look(INK_FILL),
                        |ui| {
                            let label = TEXT_14.color(PAPER);
                            let limit = (content.w - 64.0 - if undo { 50.0 } else { 0.0 }).max(0.0);
                            let w = ui
                                .text_service()
                                .measure(text, label, None)
                                .map_or(limit, |m| m.width.min(limit));
                            ui.label(text, label.w_px(w.ceil()));
                            if undo {
                                let key = ui.button("undo", "Undo", &UNDO.disabled(!actionable));
                                if !actionable {
                                    ui.set_role(&key.handle, Role::Unknown, pxui::A11yStates::NONE);
                                }
                                if actionable && key.clicked {
                                    if let Some(text) = Query::new(text) {
                                        state.toast_undo_exit.set(Some(UndoExit {
                                            id,
                                            text,
                                            began: now,
                                            track: Glide::new(timing, 0.0, None, 1.0)
                                                .take_over(age, exit, 0.0),
                                        }));
                                    }
                                    *intent = Some(Intent::UndoListEdit(id));
                                }
                            }
                        },
                    );
                },
            );
            ui.set_node_layout(&view, &Node::row().w(Size::Fit).h(Size::Fit));
            let travel = if reduced {
                0.0
            } else if leaving {
                14.0
            } else {
                28.0
            };
            let opacity = if reduced || leaving {
                phase
            } else {
                (2.0 * phase).min(1.0)
            };
            ui.set_view(
                &view,
                &pxui::ViewTransform::DEFAULT
                    .offset(0.0, travel * (1.0 - phase))
                    .opacity(opacity),
            );
        });
    };
    if compact {
        ui.anchored(
            "phone-notice",
            Rect::new(content.x, y, content.w, 0.0),
            &Overlay::DEFAULT
                .w_px(content.w)
                .h_px(40.0)
                .place(Placement {
                    flip: false,
                    ..Placement::BELOW
                }),
            draw,
        );
    } else {
        draw(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_toast_rebuilds_when_its_text_changes_with_the_same_id() {
        let state = ShellState::default();
        let mut ui = crate::test_ui(pxui::Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        ui.verify_views(true);
        let draw = |ui: &mut Ui, time, text| {
            crate::testing::frame(
                ui,
                &pxui::FrameIn::new(900.0, 700.0).time(time),
                &mut |ui| {
                    view(
                        ui,
                        &state,
                        Some((u64::MAX - 3, text, false)),
                        false,
                        &mut None,
                    )
                },
            )
            .unwrap();
        };
        let displayed = |ui: &Ui, expected| {
            ui.a11y_nodes()
                .iter()
                .any(|node| ui.a11y_name_of(node) == expected)
        };
        draw(&mut ui, 1.0, "Keeping offline");
        draw(&mut ui, 1.4, "Keeping offline");
        assert!(displayed(&ui, "Keeping offline"));
        state.toast_started.set(None);
        draw(&mut ui, 1.5, "Stopped keeping offline");
        draw(&mut ui, 1.9, "Stopped keeping offline");
        assert!(displayed(&ui, "Stopped keeping offline"));
        assert!(!displayed(&ui, "Keeping offline"));
    }

    #[test]
    fn undo_offer_follows_the_worker_even_after_a_late_frame() {
        let state = ShellState::default();
        let mut ui = crate::test_ui(pxui::Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let draw = |ui: &mut Ui, time, notice| {
            let mut intent = None;
            crate::testing::frame(
                ui,
                &pxui::FrameIn::new(900.0, 700.0).time(time),
                &mut |ui| view(ui, &state, notice, false, &mut intent),
            )
            .unwrap();
            intent
        };
        let notice = Some((19, "Deleted the list", true));
        draw(&mut ui, 1.0, notice);
        draw(&mut ui, 8.0, notice);
        let undo = |ui: &Ui| {
            ui.a11y_nodes()
                .iter()
                .find(|node| node.is_role(Role::Button) && ui.a11y_name_of(node) == "Undo")
                .map(|node| node.id)
        };
        let id = undo(&ui).expect("worker is still offering Undo");
        ui.inject_a11y(&[pxui::A11yAction {
            id,
            action_code: 1,
            ..Default::default()
        }]);
        assert_eq!(draw(&mut ui, 8.1, None), None);
        assert!(undo(&ui).is_none());
        draw(&mut ui, 8.5, None);
        assert!(state.toast_undo_exit.get().is_none());
    }

    #[test]
    fn undo_toast_leaves_after_its_notice_is_cleared() {
        let state = ShellState::default();
        let mut ui = crate::test_ui(pxui::Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let draw = |ui: &mut Ui, time, notice, events: &[pxui::Event]| {
            let mut intent = None;
            crate::testing::frame(
                ui,
                &pxui::FrameIn::new(900.0, 700.0).time(time).events(events),
                &mut |ui| {
                    view(ui, &state, notice, false, &mut intent);
                },
            )
            .unwrap();
            intent
        };
        let notice = Some((19, "Removed 1 from “Evening”", true));
        draw(&mut ui, 1.0, notice, &[]);
        draw(&mut ui, 1.5, notice, &[]);
        let plate = ui
            .a11y_nodes()
            .iter()
            .find(|node| node.is_role(Role::StatusBar))
            .unwrap()
            .rect;
        assert!((plate.x + plate.w * 0.5 - 450.0).abs() < 0.1, "{plate:?}");
        let displayed = |ui: &Ui| {
            ui.a11y_nodes()
                .iter()
                .any(|node| ui.a11y_name_of(node) == "Removed 1 from “Evening”")
        };
        let button = |ui: &Ui| {
            ui.a11y_nodes()
                .iter()
                .find(|node| node.is_role(Role::Button) && ui.a11y_name_of(node) == "Undo")
                .map(|node| node.id)
        };
        let target = pxui::testing::find(&ui, Role::Button, "Undo").unwrap();
        assert_eq!(target.h, 40.0);
        let x = f64::from(target.x + target.w / 2.0);
        let y = f64::from(target.y + target.h / 2.0);
        let event = |kind| pxui::Event::pointer(kind, 0, x, y);
        draw(
            &mut ui,
            1.51,
            notice,
            &[event(input::wire::POINTER_PRESSED)],
        );
        assert_eq!(
            draw(
                &mut ui,
                1.52,
                notice,
                &[event(input::wire::POINTER_RELEASED)]
            ),
            Some(Intent::UndoListEdit(19)),
        );
        assert_eq!(draw(&mut ui, 1.58, notice, &[]), None);
        assert!(displayed(&ui));
        assert!(button(&ui).is_none());
        draw(&mut ui, 1.73, notice, &[]);
        assert!(!displayed(&ui));
        draw(&mut ui, 1.74, None, &[]);
        assert!(!displayed(&ui));
        assert!(state.toast_undo_exit.get().is_none());
    }
}
