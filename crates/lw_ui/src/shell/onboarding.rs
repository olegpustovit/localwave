//! First start, empty-library page and Find hint. First start requires an empty library.
use super::*;

/// Swift's `didStart` gate (persisted as `lwDidStart`): shown until a source is added or it is
/// explored. An empty library alone never re-onboards a user who already started.
pub(super) fn wanted(catalog: &Catalog, state: &ShellState, did_start: bool) -> bool {
    !did_start && catalog.sources == Some(0) && catalog.is_empty() && !state.explored
}

/// A source exists but the flag is unset (import finished): persist it once, as Swift's `onImported`.
pub(super) fn needs_start_flag(catalog: &Catalog, did_start: bool) -> bool {
    !did_start && catalog.sources.is_some_and(|count| count > 0)
}

pub(super) const LIBRARY_EMPTY: &str =
    "Your music starts with a folder. Add music in Folders to build your library.";
pub(super) const FIND_HINT: &str = "Search spans every source, including folders that are not in an album. Add offline or unplayed to filter.";

pub(super) fn view(
    ui: &mut Ui,
    top_inset: f32,
    state: &ShellState,
    intent: &mut Option<Intent>,
) -> Handle {
    let preview = state.first_start_preview;
    let pxui::ViewSize { width, height } = ui.view_size();
    let [_, right, bottom, left] = ui.environment().safe_area;
    let phone = width < compact::BREAKPOINT;
    let inset = (width - left - right - 480.0).max(0.0) / 2.0 + if phone { 16.0 } else { 24.0 };
    let padding = Edges::new(
        left + inset,
        if phone {
            top_inset + 12.0
        } else {
            top_inset.max(56.0)
        },
        right + inset,
        bottom + if phone { 8.0 } else { 40.0 },
    );
    let root = container(
        ui,
        "onboarding",
        Axis::Column,
        Size::Grow,
        Size::Grow,
        &PAPER_FILL,
    );
    ui.set_role(&root, Role::Window, pxui::A11yStates::NONE);
    ui.a11y_name(&root, "LocalWave");
    let drive = ui.state(&root, 0) != 0;
    ui.within(&root, &mut |ui| {
        use crate::motion::{DRAW, SHORT, beat, draw, window};
        let clock = ui.node("start-time", Node::DEFAULT.w_px(0.0).h_px(0.0));
        let start = ui.state(&clock, i64::MIN);
        let reveal = if start == i64::MAX || ui.tokens().reduced_motion {
            1.0
        } else {
            let now = ui.now();
            let elapsed = if start == i64::MIN {
                ui.set_state(&clock, now.to_bits() as i64);
                0.0
            } else {
                (now - f64::from_bits(start as u64)) as f32
            };
            let digits = draw(window(DRAW.progress(elapsed, beat(5)), 0.1, 0.95), &[6, 6]);
            if digits < 1.0 {
                ui.request_frame();
            } else {
                ui.set_state(&clock, i64::MAX);
            }
            digits
        };
        let opacity = if ui.tokens().reduced_motion || start == i64::MAX {
            1.0
        } else {
            let age = if start == i64::MIN {
                0.0
            } else {
                (ui.now() - f64::from_bits(start as u64)) as f32
            };
            window(SHORT.progress(age, 0.0), 0.0, 0.5)
        };
        let mut content = |ui: &mut Ui| {
            ui.column(
                Node::column().w(Size::Grow).h(Size::Fit).padding(padding),
                |ui| {
                    if page(ui, phone, drive, reveal, preview, intent) {
                        ui.set_state(&root, i64::from(!drive));
                    }
                },
            );
        };
        // A retained subtree intercepts touch scrolling. Only retain when even the wrapped text fits.
        let surface = ui.view_of("start-surface", &crate::motion::always(), |ui| {
            if width < 375.0 || height < top_inset + bottom + 750.0 {
                ui.scroll_view(
                    "scroll",
                    Node::DEFAULT.w(Size::Grow).h(Size::Grow),
                    &mut content,
                );
            } else {
                let key = [width, height, top_inset, left, right, bottom].map(f32::to_bits);
                ui.view_of(
                    "onboarding-page",
                    &(key, drive, reveal.to_bits(), preview),
                    &mut content,
                );
            }
        });
        ui.set_view(&surface, &pxui::ViewTransform::DEFAULT.opacity(opacity));
        state.first_start_surface.set(Some((surface, None)));
    });
    root
}

pub(super) fn leave(ui: &mut Ui, state: &ShellState) {
    use crate::motion::{ENTER, SHORT, window};
    let Some((surface, start)) = state.first_start_surface.get() else {
        return;
    };
    let now = ui.now();
    let start = start.unwrap_or(now);
    let age = (now - start) as f32;
    let paper = SHORT.quicker(0.72);
    if ui.tokens().reduced_motion || age >= paper.seconds {
        state.first_start_surface.set(None);
        return;
    }
    let size = ui.view_size();
    let opacity = window(1.0 - paper.progress(age, 0.0), 0.0, 0.5);
    let look = PAPER_FILL.fill(Rgba::token(PAPER).alpha((255.0 * opacity) as u8));
    let root = ui.node(
        "onboarding",
        Node::column()
            .w_px(size.width)
            .h_px(size.height)
            .at(0.0, 0.0)
            .look(look)
            .z(30),
    );
    ui.within(&root, &mut |ui| {
        if let Some(copy) = ui.paint_only_view(&surface) {
            let gone = ENTER.quicker(0.72).progress(age, 0.0);
            ui.set_view(
                &copy,
                &pxui::ViewTransform::DEFAULT
                    .offset(0.0, 10.0 * gone)
                    .opacity(window(1.0 - gone, 0.0, 0.8)),
            );
            state.first_start_surface.set(Some((copy, Some(start))));
            ui.request_frame();
        } else {
            state.first_start_surface.set(None);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn welcome_fades_without_keeping_accessible_controls() {
        let mut catalog = crate::tests::prepared(Vec::new());
        std::sync::Arc::get_mut(&mut catalog.library)
            .unwrap()
            .set_source_count(0);
        let mut ui = crate::test_ui(pxui::Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let mut state = ShellState::default();
        let draw = |ui: &mut Ui, state: &ShellState, t, reduced| {
            let frame = pxui::FrameIn::new(1440.0, 900.0)
                .time(t)
                .reduced_motion(reduced);
            crate::testing::frame(ui, &frame, &mut |ui| {
                shell(ui, &PlayerView::default(), 0.0, &catalog, state, &mut None);
            })
            .unwrap();
            pxui::testing::find(ui, Role::Button, "Explore the library").is_some()
        };
        draw(&mut ui, &state, 1.0, false);
        assert!(draw(&mut ui, &state, 1.6, false));
        state.apply(Intent::Navigate(Route::Albums));
        assert!(!draw(&mut ui, &state, 2.0, false));
        assert!(!draw(&mut ui, &state, 2.06, false));
        assert!(state.first_start_surface.get().is_some());
        assert!(!draw(&mut ui, &state, 2.25, false));
        assert!(state.first_start_surface.get().is_none());
    }
}

const LINK: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::LINK)
    .size(Size::Fit, Size::Px(44.0))
    .pad(Edges::ZERO)
    .look(&SECONDARY_RULE)
    .label(BODY_DIM);
const CHOOSE: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::PRIMARY)
    .size(Size::Grow, Size::Px(52.0))
    .icon(icon_sized(Icon::Folder, 20.0))
    .icon_size(20.0)
    .gap(8.0)
    .label(TEXT_15.color(PAPER))
    .look(&INK_LOOKS);
const DRIVE: pxui::Disclosure = pxui::Disclosure::DEFAULT.variant(1);
pub(super) const DRIVE_HELP: &str = crate::commands::label(
    "Install the Google Drive app, then in Files tap Browse → ⋯ → Edit and turn on Google Drive.",
    "Sync Google Drive to a folder on this computer, for example with rclone, then choose that folder.",
);

fn page(
    ui: &mut Ui,
    phone: bool,
    drive: bool,
    reveal: f32,
    preview: bool,
    intent: &mut Option<Intent>,
) -> bool {
    use crate::motion::{ENTER, STAGGER};
    let mut toggled = false;
    let column = Node::column().w(Size::Grow).h(Size::Fit);
    let row = Node::row().w(Size::Grow).h_px(44.0).align(Align::Center);
    let mut part = |index: i64, layout: Node, body: &mut dyn FnMut(&mut Ui)| {
        let node = ui.view_of(Key::Id(index), &crate::motion::always(), body);
        ui.set_node_layout(&node, &layout);
        if !ui.tokens().reduced_motion && ui.state(&node, 0) == 0 {
            ui.set_state(&node, 1);
            let delay = (2 + 2 * index) as f32 * STAGGER;
            ui.animate_keys(
                &node,
                &[
                    Keyframe::offset(0.0, 0.0, 10.0),
                    Keyframe::opacity(0.0, 0.0),
                    Keyframe::offset(delay, 0.0, 10.0),
                    Keyframe::opacity(delay, 0.0),
                    Keyframe::offset(delay + ENTER.seconds, 0.0, 0.0).curve(ENTER.curve()),
                    Keyframe::opacity(delay + ENTER.seconds, 1.0).curve(ENTER.curve()),
                ],
                &pxui::Keyframes::DEFAULT,
            );
        }
    };
    part(0, row, &mut |ui| {
        ui.label("LocalWave", BODY_INK.weight(500).grow());
        if ui.button("explore", "Explore the library", &LINK).clicked {
            *intent = Some(if preview {
                Intent::ShowSettings
            } else {
                Intent::Navigate(Route::Albums)
            });
        }
    });
    part(
        1,
        row.h_px(79.0)
            .align(Align::End)
            .gap(12.0)
            .margin(Edges::ZERO.t(28.0).b(32.0)),
        &mut |ui| {
            let count = ui.node(
                "count-row",
                Node::row().w(Size::Fit).h_px(79.0).role(Role::Label),
            );
            ui.a11y_name(&count, "0 songs so far");
            ui.within(&count, &mut |ui| {
                clock::matrix_digits(ui, "count", b"00", 79.0, INK, reveal)
            });
            ui.label("songs so far", BODY_DIM);
        },
    );
    part(2, column, &mut |ui| {
        let headline = if phone {
            TEXT_28.line_height(32.0).h_px(32.0)
        } else {
            TEXT_24.line_height(28.0).h_px(28.0)
        }
        .weight(500)
        .tracking(-0.02)
        .grow()
        .color(INK);
        ui.label("Point it at a folder.", headline);
        ui.label("It stays in sync.", headline);
    });
    part(3, column.margin(Edges::ZERO.t(8.0)), &mut |ui| {
        ui.label(
            "Your files stay where they are. Nothing is uploaded.",
            PARAGRAPH_14.color(SECONDARY),
        );
    });
    part(4, column.margin(Edges::ZERO.t(20.0)), &mut |ui| {
        rule(ui, "steps-rule", false);
        for (number, line) in [
            (
                "1",
                if phone {
                    "Choose a folder in Files"
                } else {
                    "Choose a folder"
                },
            ),
            ("2", "LocalWave indexes it in the background"),
            ("3", "Play at once; cloud songs fetch on play"),
        ] {
            ui.id(number, |ui| {
                ui.row(row.h(Size::Fit).min_h(43.0).pad_y(8.0).gap(16.0), |ui| {
                    ui.label(number, MONO_DIM.tracking(0.2 / 12.0));
                    ui.label(line, PARAGRAPH_15.color(INK));
                });
                rule(ui, "step-rule", false);
            });
        }
    });
    part(5, column.margin(Edges::ZERO.t(8.0)), &mut |ui| {
        ui.label(
            if phone {
                "iCloud Drive, Google Drive, On My iPhone, USB, SMB — anything in Files."
            } else {
                "Your music folder, USB drives, mounted shares — any folder you can open."
            },
            PARAGRAPH_13.color(SECONDARY),
        );
    });
    part(6, column.margin(Edges::ZERO.t(24.0).b(4.0)), &mut |ui| {
        if ui
            .button("choose-folder", "Choose a folder", &CHOOSE)
            .clicked
        {
            *intent = Some(Intent::ChooseFolder);
        }
    });
    part(7, row.gap(24.0).margin(Edges::ZERO.t(8.0)), &mut |ui| {
        if ui.button("pick-files", "Pick some files", &LINK).clicked {
            *intent = Some(Intent::ChooseAudio);
        }
        if ui.button("connect-server", "Add a server", &LINK).clicked {
            *intent = Some(Intent::ShowAddServer);
        }
    });
    part(8, column.margin(Edges::ZERO.t(4.0)), &mut |ui| {
        toggled = ui
            .disclosure(
                "drive-toggle",
                "Google Drive not in the list?",
                drive,
                &DRIVE,
                &mut |ui| {
                    ui.label(DRIVE_HELP, PARAGRAPH_13.color(SECONDARY));
                },
            )
            .changed;
    });
    toggled
}

pub(crate) fn disclosure_body(ui: &mut Ui, c: &pxui::bodies::InspectorSectionConfig) {
    use pxui::bodies::BodyConfig;
    let expanded = c.open != 0;
    let (height, style) = if c.variant == 1 {
        (44.0, BODY_DIM)
    } else {
        (19.5, TEXT_13.color(INK))
    };
    ui.set_node_layout(&c.title, &Node::row().w(Size::Grow).h_px(height));
    ui.within(&c.title, &mut |ui| {
        let marker = ui.node("marker", Node::column().w_px(40.0 / 3.0).h_px(height));
        let ink = Rgba::token(if c.variant == 1 { SECONDARY } else { INK });
        ui.canvas(&marker, move |paint, rect| {
            let (w, h) = if expanded {
                (25.0 / 3.0, 7.0)
            } else {
                (7.0, 25.0 / 3.0)
            };
            let top = rect.y + height * 0.5 - h * 0.5;
            for i in 0..h as i32 {
                let t = (i as f32 + 0.5) / h;
                let span = if expanded {
                    w * (1.0 - t)
                } else {
                    w * (1.0 - (2.0 * t - 1.0).abs())
                };
                let x = if expanded {
                    rect.x + (w - span) / 2.0
                } else {
                    rect.x
                };
                paint.fill(
                    Rect::new(x, top + i as f32, span, 1.0),
                    Fill::new(ink).fractional(),
                );
            }
        });
        ui.label(
            c.text_of(&c.label),
            style.grow().h_px(height).role(Role::Unknown),
        );
    });
    if expanded {
        ui.slot(c.content);
    }
}

/// Swift's "Your music starts with a folder" message under the Albums/Artists header.
pub(super) fn empty_library(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    width: f32,
    intent: &mut Option<Intent>,
) {
    let compact = ui.view_size().width < compact::BREAKPOINT;
    if !compact {
        header_view(ui, catalog, state, width, intent);
    }
    let inset = if compact { 16.0 } else { 32.0 };
    ui.column(
        Node::column()
            .w(Size::Grow)
            .h(Size::Fit)
            .padding(Edges::ZERO.l(inset).r(inset).t(24.0)),
        |ui| {
            ui.label(LIBRARY_EMPTY, PARAGRAPH_14.color(SECONDARY));
        },
    );
}

#[test]
fn first_start_reveals_the_count_and_settles_without_warm_allocations() {
    mem_sys::set_peer(pxui::library_counter);
    let mut ui = crate::test_ui(pxui::Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
    ui.set_a11y(true);
    let state = ShellState::default();
    let mut button_at_sixty = 0.0;
    for t in [0.0, 0.06, 0.12, 0.25, 0.7, 0.8, 0.9] {
        mem_sys::local_reset();
        crate::testing::frame(
            &mut ui,
            &pxui::FrameIn::new(1440.0, 900.0).time(t),
            &mut |ui| {
                view(ui, 0.0, &state, &mut None);
            },
        )
        .unwrap();
        if t == 0.06 {
            button_at_sixty = pxui::testing::find(&ui, Role::Button, "Choose a folder")
                .unwrap()
                .y;
        }
        if t >= 0.8 {
            assert_eq!(mem_sys::local_alloc_count(), 0);
            assert_eq!(ui.repaint_at(), None);
        }
    }
    let key = ui
        .a11y_nodes()
        .iter()
        .find(|node| node.is_role(Role::Button) && ui.a11y_name_of(node) == "Choose a folder")
        .unwrap();
    assert_eq!((key.rect.x, key.rect.w), (504.0, 432.0));
    assert!((button_at_sixty - key.rect.y - 10.0).abs() < 0.1);
}
