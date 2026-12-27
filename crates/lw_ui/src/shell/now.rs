mod slide;
pub(super) mod tabs;
pub(super) mod turn;
pub(super) use slide::PanelSlide;
mod info;
pub(super) use info::{facts, header as lyrics_header, info};

use super::*;
use crate::catalog::Catalog;
use crate::{Intent, PlayerView};
/// The now panel's track line: ink, at least one 22.8-point line tall.
const CURRENT_TRACK_WIDTH: f32 = 319.0 - 40.0 - 34.0;
const CURRENT_TRACK: Node = Node::column()
    .w_px(CURRENT_TRACK_WIDTH)
    .h(Size::Fit)
    .role(Role::Label)
    .min_h(22.8)
    .look(INK_TEXT);
/// A favourite burst ray's 4-point slot at the heart's centre.
const RAY_SLOT: Node = Node::column().w_px(4.0).h_px(4.0).at(20.0, 20.0);

/// The Queue panel's artwork has its own entrance track.
pub(super) fn now_art(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    catalog: &Catalog,
    change: Option<turn::Turn>,
) -> Handle {
    spacer(ui, "artwork-top-gap", 4.0);
    let art = turn::cover(ui, player, catalog, 200.0, change, true);
    spacer(ui, "artwork-bottom-gap", 14.0);
    art
}

/// The song and its linked credits follow the cover into the Queue panel.
pub(super) fn now_track(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    display: &PlayerView<'_>,
    catalog: &Catalog,
    change: Option<turn::Turn>,
    intent: &mut Option<Intent>,
) -> tabs::Faces {
    let mut faces = tabs::Faces::default();
    let favorite = player.current_id.map(|id| {
        (
            id,
            catalog
                .row_index(id)
                .is_some_and(|i| catalog.row(i).favorite),
        )
    });
    // Swift's heart sits at the end of the title row, level with the title.
    ui.row(Node::row().w(Size::Grow).h(Size::Fit), |ui| {
        let visible = ui.view_of("queue-track-credits", &crate::motion::always(), |ui| {
            let title = ui.view_of(
                "current-track-name",
                &(display.revision, display.current_id),
                |ui| {
                    let title = ui.node("current-track", CURRENT_TRACK);
                    let value = if !player.initialized {
                        "Loading library"
                    } else if display.title.is_empty() {
                        "Nothing playing"
                    } else {
                        display.title
                    };
                    ui.text_line_box(
                        &title,
                        value,
                        Label::BODY
                            .size(19.0)
                            .weight(500)
                            .tracking(-0.015)
                            .line_height(22.8)
                            .wrap(),
                        &[],
                    )
                    .unwrap();
                },
            );
            ui.set_node_layout(
                &title,
                &Node::column().w_px(CURRENT_TRACK_WIDTH).h(Size::Fit),
            );
            turn::text(ui, &title, change, 1);
            if display.current_id.is_some() {
                spacer(ui, "byline-top", 2.0);
                let credit = ui.view_of(
                    "current-track-byline",
                    &(
                        display.revision,
                        display.current_id,
                        std::sync::Arc::as_ptr(&catalog.library) as usize,
                    ),
                    |ui| {
                        byline::single(
                            ui,
                            display,
                            catalog,
                            243.0,
                            TEXT_14.line_height(19.6),
                            true,
                            intent,
                        );
                    },
                );
                ui.set_node_layout(&credit, &Node::column().w(Size::Grow).h(Size::Fit));
                turn::text(ui, &credit, change, 2);
            }
            if player.initialized && display.title.is_empty() {
                ui.label(
                    "Double-click a song, or drop audio files anywhere in this window.",
                    PARAGRAPH_14.color(SECONDARY),
                );
            }
        });
        ui.set_node_layout(&visible, &Node::column().w(Size::Grow).h(Size::Fit));
        faces.names = Some(visible);
        let heart = ui.view_of("queue-heart", &favorite, |ui| {
            if favorite_button(ui, favorite)
                && let Some((song, on)) = favorite
            {
                *intent = Some(Intent::SetFavorite { song, on: !on });
            }
        });
        ui.set_node_layout(&heart, &Node::column().w_px(34.0).h_px(44.0));
        faces.heart = Some(heart);
    });
    spacer(ui, "title-clock-gap", 14.0);
    faces
}

/// The Now panel's clock row reads out one glyph at a time as the panel arrives.
pub(super) fn now_clock(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    position: f64,
    reveal: f32,
) -> Handle {
    let (elapsed, remaining, _) = super::transport::ticks(player, position);
    ui.view_of(
        "playback-clock",
        &(
            elapsed,
            remaining,
            super::clock::clock_digits(elapsed, reveal),
            player.current_id,
        ),
        |ui| {
            ui.row(
                Node::row().w(Size::Grow).h_px(43.0).align(Align::End),
                |ui| {
                    ui.id(player.current_id.unwrap_or(0), |ui| {
                        super::clock::matrix_clock(ui, elapsed, 43.0, INK, reveal);
                    });
                    ui.node("clock-flex", Node::DEFAULT.w(Size::Grow));
                    small_clock(
                        ui,
                        "panel-remaining",
                        (player.duration - position).max(0.0) as u64,
                        true,
                        50.0,
                        SECONDARY,
                    );
                },
            );
            ui.retain_view_on_resize();
        },
    )
}

/// The Now panel under its clock: a notice and Up next.
pub(super) fn now_bottom(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    catalog: &Catalog,
    rows_height: Size,
    motion: &queue_sheet::QueueMotion,
    intent: &mut Option<Intent>,
) -> Handle {
    let mut divider = None;
    // A playback notice takes room from the (growing) queue viewport only while it shows.
    if !player.message.is_empty() {
        ui.label(player.message, TEXT_13.grow().h_px(44.0).color(SECONDARY));
    }
    spacer(ui, "queue-gap", 14.0);
    // Swift's Up next spans the panel's full width under a full-width hairline
    ui.column(
        Node::column()
            .w(Size::Grow)
            .h(rows_height)
            .margin(Edges::ZERO.l(-20.0).r(-20.0)),
        |ui| {
            let line = ui.view_of("queue-divider", &0, |ui| rule(ui, "line", false));
            ui.set_node_layout(&line, &Node::row().w(Size::Grow).h_px(1.0));
            divider = Some(line);
            queue_rows(ui, catalog, false, motion, player, intent);
        },
    );
    divider.expect("queue has a divider")
}

/// The Pause key's 12-step waiting stroke. PXUI advances the wipe on the paint clock.
pub(super) fn waiting_stroke(ui: &mut Ui, key: &Handle, waiting: bool, size: (f32, f32)) {
    let moves = waiting && !ui.tokens().reduced_motion;
    let begin = moves && ui.state(key, 0) == 0;
    ui.set_state(key, i64::from(moves));
    if !waiting {
        return;
    }
    ui.within(key, &mut |ui| {
        let stroke = ui.view_of("waiting-stroke", &size.0.to_bits(), |ui| {
            ui.node(
                "stroke",
                Node::stack()
                    .w_px(size.0)
                    .h_px(3.0)
                    .look(PAPER_FILL),
            );
        });
        ui.set_node_layout(
            &stroke,
            &Node::stack().w_px(size.0).h_px(3.0).at(0.0, size.1 - 3.0),
        );
        if begin {
            ui.animate_keys(
                &stroke,
                &[
                    Keyframe::scale(0.0, 0.0, 1.0).anchor(0.0, 0.0),
                    Keyframe::scale(crate::motion::AMBIENT, 1.0, 1.0)
                        .anchor(0.0, 0.0)
                        .curve(crate::motion::steps(12, crate::motion::AMBIENT)),
                ],
                &pxui::Keyframes::DEFAULT.rate(pxui::Rate::Ambient(8)),
            );
        } else if !moves {
            ui.animate_keys(
                &stroke,
                &[Keyframe::scale(0.0, 1.0, 1.0)],
                &pxui::Keyframes::DEFAULT,
            );
        }
    });
}

/// The heart key: Swift's 44-point square, no plate, 8 points over the title's top and 10 past the content's end; the 22-point heart
/// in secondary ink, accent while the song is a favourite.
const FAVORITE: pxui::IconButton = pxui::IconButton::sized(44.0, 44.0).look(&FAVORITE_LOOKS);
const FAVORITE_LOOKS: States =
    States::of(SECONDARY_TEXT).checked(Look::NONE.text(Rgba::token(ColorToken::ACCENT)));
/// The heart and its burst: a 44-point stack.
const FAVORITE_STACK: Node = Node::stack()
    .w_px(44.0)
    .h_px(44.0)
    .margin(Edges::ZERO.t(-8.0).r(-10.0));
/// Heart for the playing song (the kit's icon button, selected while a favourite). The burst's six rays are retained over it and
/// animated once on off→on for the same song.
pub(super) fn favorite_button(ui: &mut Ui, current: Option<(i64, bool)>) -> bool {
    favorite_button_at(ui, current, -8.0)
}

pub(super) fn favorite_button_at(ui: &mut Ui, current: Option<(i64, bool)>, top: f32) -> bool {
    use pxui::{Keyframes, ui::Keyframe};
    const RAYS: [(&str, f32, f32); 6] = [
        ("ray0", 0.0, -1.0),
        ("ray1", 0.9, -0.5),
        ("ray2", 0.9, 0.5),
        ("ray3", 0.0, 1.0),
        ("ray4", -0.9, 0.5),
        ("ray5", -0.9, -0.5),
    ];
    let on = current.is_some_and(|(_, on)| on);
    let node = ui.node(
        "favorite",
        FAVORITE_STACK.margin(Edges::ZERO.t(top).r(-10.0)),
    );
    // Remember (song, state) so a track change never reads as a favourite toggle.
    let seen = current.map_or(0, |(id, on)| id.wrapping_mul(2) + i64::from(on) + 1);
    let was = ui.state(&node, 0);
    let burst = current.is_some_and(|(id, on)| on && was == id.wrapping_mul(2) + 1)
        && !ui.tokens().reduced_motion;
    if was != seen {
        ui.set_state(&node, seen);
    }
    let mut clicked = false;
    ui.within(&node, &mut |ui| {
        let heart = icon_sized(if on { Icon::HeartFilled } else { Icon::Heart }, 22.0);
        clicked = ui
            .icon_button(
                "heart",
                heart,
                "Favorite current song",
                &FAVORITE.selected(on).disabled(current.is_none()),
            )
            .clicked;
        for (key, dx, dy) in RAYS {
            let slot = ui.node(key, RAY_SLOT);
            let mut ray = None;
            ui.within(&slot, &mut |ui| {
                ray = Some(ui.view_of("ray", &0, |ui| {
                    let dot = ui.node("dot", Node::column().w(Size::Grow).h(Size::Grow));
                    let accent = Rgba::token(ColorToken::ACCENT);
                    ui.canvas(&dot, move |paint, rect| paint.fill(rect, Fill::new(accent)));
                }));
            });
            let ray = ray.unwrap();
            let curve = crate::motion::out(crate::motion::SLOW);
            if burst {
                let pose = |time, opacity, k: f32, scale| {
                    [
                        Keyframe::opacity(time, opacity).curve(curve),
                        Keyframe::offset(time, dx * 18.0 * k, dy * 18.0 * k).curve(curve),
                        Keyframe::scale(time, scale, scale).curve(curve),
                    ]
                };
                let [a, b, c] = pose(0.0, 1.0, 0.0, 1.0);
                let [d, e, f] = pose(crate::motion::SLOW, 0.0, 1.0, 0.25);
                ui.animate_keys(&ray, &[a, b, c, d, e, f], &Keyframes::DEFAULT);
                ui.set_state(&ray, 1);
            } else if ui.state(&ray, 0) == 0 {
                ui.set_state(&ray, 1);
                ui.animate_keys(
                    &ray,
                    &[Keyframe::opacity(0.0, 0.0).curve(curve)],
                    &Keyframes::DEFAULT,
                );
            }
        }
    });
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;
    use pxui::{FrameIn, Platform};

    #[test]
    fn waiting_stroke_advances_only_while_pause_is_waiting_with_motion_enabled() {
        for (waiting, reduced) in [(true, false), (true, true), (false, false)] {
            let mut ui =
                crate::test_ui(pxui::Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
            let frame = pxui::FrameIn::new(120.0, 80.0)
                .time(1.0)
                .reduced_motion(reduced);
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                let key = ui.node("pause", Node::stack().w_px(68.0).h_px(71.0));
                waiting_stroke(ui, &key, waiting, (68.0, 71.0));
            })
            .unwrap();
            let before = ui.draw_revision();
            ui.step(1.26);
            assert_eq!(ui.draw_revision() != before, waiting && !reduced);
            ui.step(2.61);
            assert!(ui.repaint_at().is_none());
        }
    }

    #[test]
    fn favorite_burst_runs_only_on_the_off_to_on_transition_and_respects_reduced_motion() {
        for (reduced, expect_burst) in [(0, true), (1, false)] {
            let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
            let mut time = 0.0;
            let mut run = |song: i64, on: bool, seconds: f64| {
                time += seconds;
                let mut frame = FrameIn::new(100.0, 100.0).time(time);
                frame.wire.reduced_motion = reduced;
                crate::testing::frame(&mut ui, &frame, &mut |ui| {
                    favorite_button(ui, Some((song, on)));
                })
                .unwrap();
                ui.output().repaint_at.is_finite()
            };
            for _ in 0..4 {
                run(1, false, 0.5);
            }
            assert!(!run(1, false, 0.5), "idle heart never animates");
            assert_eq!(
                run(1, true, 0.01),
                expect_burst,
                "off to on starts the burst"
            );
            for _ in 0..4 {
                run(1, true, 0.2);
            }
            assert!(!run(1, true, 0.2), "the burst settles");
            // Switching to a song that is already a favourite is not a toggle.
            run(2, false, 0.5);
            assert!(!run(1, true, 0.01), "track change never bursts");
        }
    }
}

/// The Queue, Lyrics and Info tabs occupy the same header on the desktop.
pub(super) fn panel_tabs(ui: &mut Ui, tab: NowTab, intent: &mut Option<Intent>) -> Handle {
    const TAB_LOOK: States = States::of(Look::NONE).focus(ICON_LOOKS.focus);
    ui.row(
        Node::row()
            .h_px(44.0)
            .padding(Edges::new(20.0, 8.0, 10.0, 0.0))
            .align(Align::Center),
        |ui| {
            ui.row(
                Node::row().w(Size::Grow).gap(16.0).role(Role::TabList),
                |ui| {
                    for (index, (choice, text, width)) in [
                        (NowTab::Queue, "Queue", 38.0),
                        (NowTab::Lyrics, "Lyrics", 35.0),
                        (NowTab::Info, "Info", 21.0),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let selected = choice == tab;
                        let button = pxui::Button::sized(width, 36.0)
                            .pad(Edges::ZERO)
                            .name(text)
                            .look(&TAB_LOOK);
                        let response = ui.button_content(index as i64 + 2, &button, |ui, _| {
                            let label = ui.node("tab-label", Node::stack().w_px(width).h_px(36.0));
                            let style = TEXT_13.color(if selected { INK } else { SECONDARY });
                            ui.canvas(&label, move |paint, rect| {
                                paint.text_chars(
                                    pxui::Point::new(rect.x, rect.y + 8.9),
                                    style,
                                    text,
                                );
                            });
                        });
                        ui.set_role(
                            &response.handle,
                            Role::Tab,
                            if selected {
                                pxui::A11yStates::SELECTED
                            } else {
                                pxui::A11yStates::NONE
                            },
                        );
                        if response.clicked {
                            *intent = Some(Intent::Lyrics(LyricsAction::Panel(choice)));
                        }
                    }
                },
            );
            if ui
                .icon_button(
                    "hide-panel",
                    icon_sized(Icon::Panel, 18.0),
                    "Hide now playing",
                    &ICON_36.look(&ICON_DIM_LOOKS),
                )
                .clicked
            {
                *intent = Some(Intent::TogglePanel);
            }
        },
    )
}
