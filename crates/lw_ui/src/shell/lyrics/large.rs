//! The desktop lyrics page keeps its header and scroll position when the sidebar changes width.
use super::*;
use crate::motion::{Pose, TOW, mix, tow, tow_name, window};

#[derive(Clone, Copy, Default)]
pub(in crate::shell) struct Scene {
    panel: Option<(Rect, Rect)>,
    entry: Option<(f64, Rect, Rect)>,
    layout: Option<Layout>,
    resize: Option<(f64, Layout)>,
    pub(super) beside: bool,
    pub(super) crop_scale: f32,
}

impl Scene {
    pub(in crate::shell) fn behind(panel: Option<(Rect, Rect)>) -> Self {
        Self {
            panel,
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy)]
struct Layout {
    frame: Rect,
    wide: bool,
    rail: f32,
    text: f32,
    font: f32,
}

impl Layout {
    fn new(frame: Rect, viewport: f32, wide: bool, beside: bool) -> Self {
        let rail = if beside {
            0.0
        } else if wide {
            (viewport * 0.24).clamp(240.0, 400.0)
        } else if viewport < 1200.0 {
            200.0
        } else if viewport < 1600.0 {
            240.0
        } else {
            320.0
        }
        .min((frame.w * 0.45).max(1.0));
        let text = (frame.w - if beside { 0.0 } else { 32.0 + rail }).max(1.0);
        let font = if wide {
            (text * 0.05).clamp(34.0, 64.0)
        } else {
            (text * 0.041).clamp(28.0, 52.0)
        };
        Self {
            frame,
            wide,
            rail,
            text,
            font,
        }
    }
}

pub(in crate::shell) fn full(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    catalog: &Catalog,
    playback: &Playback,
    frame: Rect,
    beside: bool,
    position: f64,
    intent: &mut Option<Intent>,
) {
    let now = ui.now();
    let mut scene = playback.large.get();
    let safe_left = ui.environment().safe_area[3];
    let target = if playback.only_lyrics {
        Rect::new(safe_left, frame.y, frame.w + frame.x - safe_left, frame.h)
    } else {
        frame
    };
    let layout = Layout::new(target, ui.view_size().width, playback.only_lyrics, beside);
    scene.beside = beside;
    if let Some((cover, title)) = scene.panel.take() {
        scene.entry = Some((now, cover, title));
    }
    if let Some(old) = scene.layout.filter(|old| old.wide != layout.wide) {
        scene.resize = Some((now, old));
    }
    scene.layout = Some(layout);
    let entry = scene.entry.and_then(|(start, cover, name)| {
        let age = (now - start) as f32;
        (age < TOW.seconds && !ui.tokens().reduced_motion)
            .then(|| (TOW.progress(age, 0.0), cover, name, age))
    });
    let resize = scene.resize.and_then(|(start, old)| {
        let timing = if layout.wide { TOW.quicker(0.8) } else { TOW };
        let age = (now - start) as f32;
        (age < timing.seconds && !ui.tokens().reduced_motion)
            .then(|| (1.0 - timing.progress(age, 0.0), old))
    });
    if entry.is_none() {
        scene.entry = None;
    }
    if resize.is_none() {
        scene.resize = None;
    }
    let body_scale = resize.map_or(1.0, |(p, old)| mix(1.0, old.font / layout.font, p));
    scene.crop_scale = body_scale;
    playback.large.set(scene);
    if entry.is_some() || resize.is_some() {
        ui.request_frame();
    }
    let left = frame.x + 32.0;
    let rail = layout.rail;
    if beside {
        ui.column(Node::column().w(Size::Grow).h(Size::Grow), |ui| {
            if ui
                .button(
                    "close-large-lyrics",
                    "Back",
                    &super::super::detail::BACK_KEY,
                )
                .clicked
            {
                *intent = Some(Intent::Lyrics(LyricsAction::Close));
            }
            let text = ui.view_of("large-lyrics-body", &crate::motion::always(), |ui| {
                body(
                    ui,
                    player,
                    catalog,
                    playback,
                    Place::Full,
                    layout.text,
                    position,
                    intent,
                );
            });
            ui.set_node_layout(&text, &Node::column().w(Size::Grow).h(Size::Grow));
            Pose {
                sx: body_scale,
                sy: body_scale,
                ..Pose::REST
            }
            .apply(ui, &text, (0.0, 0.2));
            ui.column(
                Node::column()
                    .w(Size::Grow)
                    .padding(Edges::new(32.0, 0.0, 24.0, 0.0)),
                |ui| {
                    toolbar(ui, player, catalog, playback, Place::Full, intent);
                },
            );
        });
        return;
    }
    let art_box = Rect::new(left, frame.y + 48.0, rail, rail);
    let title_box = Rect::new(left, art_box.y + rail + 16.0, rail - 30.0, 22.8);
    let paint = |ui: &mut Ui, view: &Handle, name: &'static str, pose: Pose| {
        #[cfg(debug_assertions)]
        crate::motion::name_reference_pose(name, view, pose.opacity);
        let _ = name;
        pose.apply(ui, view, (0.0, 0.0));
    };
    let arriving = |start, end| {
        entry.map_or(Pose::REST, |(p, cover, _, _)| Pose {
            x: (cover.x - left) * (1.0 - p),
            opacity: window(p, start, end),
            ..Pose::REST
        })
    };
    let shifted = |after_cover: bool| {
        resize.map_or(Pose::REST, |(p, old)| Pose {
            x: (old.frame.x - frame.x) * p,
            y: if after_cover {
                (old.rail - rail) * p
            } else {
                0.0
            },
            ..Pose::REST
        })
    };
    ui.row(
        Node::row()
            .w(Size::Grow)
            .h(Size::Grow)
            .padding(Edges::ZERO.l(32.0)),
        |ui| {
            ui.column(
                Node::column()
                    .w_px(rail)
                    .h(Size::Grow)
                    .padding(Edges::ZERO.b(12.0)),
                |ui| {
                    let back = ui.view_of("large-back", &crate::motion::always(), |ui| {
                        if ui
                            .button(
                                "close-large-lyrics",
                                "Back",
                                &super::super::detail::BACK_KEY.pad(Edges::ZERO.t(20.4)),
                            )
                            .clicked
                        {
                            *intent = Some(Intent::Lyrics(LyricsAction::Close));
                        }
                    });
                    ui.set_node_layout(&back, &Node::column().h_px(40.0));
                    paint(
                        ui,
                        &back,
                        "large-back",
                        entry.map_or(shifted(false), |(p, ..)| Pose {
                            x: -6.0,
                            y: 14.0 * (1.0 - p),
                            opacity: window(p, 0.5, 1.0),
                            ..Pose::REST
                        }),
                    );
                    spacer(ui, "cover-top", 8.0);
                    if let Some(id) = player.current_id {
                        let row = catalog.row_index(id);
                        let library = Arc::as_ptr(&catalog.library) as usize;
                        let artwork = player.artwork.map_or(0, crate::artwork::Images::revision);
                        let art = ui.view_of(
                            "large-cover",
                            &(row, library, artwork, rail.to_bits()),
                            |ui| {
                                compact_player::artwork(ui, catalog, player, row, rail);
                            },
                        );
                        ui.set_node_layout(&art, &Node::stack().w_px(rail).h_px(rail));
                        let art_pose = entry.map_or_else(
                            || {
                                resize.map_or(Pose::REST, |(p, old)| {
                                    tow(
                                        Rect::new(
                                            old.frame.x + 32.0,
                                            art_box.y,
                                            old.rail,
                                            old.rail,
                                        ),
                                        art_box,
                                        1.0 - p,
                                        1.0 - p,
                                    )
                                })
                            },
                            |(p, cover, _, _)| tow(cover, art_box, p, p),
                        );
                        paint(ui, &art, "large-cover", art_pose);
                        spacer(ui, "cover-bottom", 16.0);
                        ui.row(Node::row().w(Size::Grow).align(Align::Start), |ui| {
                            let title = ui.view_of(
                                "large-title",
                                &(player.revision, rail.to_bits()),
                                |ui| {
                                    ui.label(
                                        player.title,
                                        Label::BODY
                                            .size(19.0)
                                            .line_height(22.8)
                                            .tracking(-0.015)
                                            .weight(500)
                                            .lines(3)
                                            .wrap()
                                            .grow()
                                            .color(INK),
                                    );
                                },
                            );
                            let label = Label::BODY.size(19.0).tracking(-0.015).weight(500);
                            let measured = ui
                                .text_service()
                                .width(player.title, label, None)
                                .unwrap_or(title_box.w);
                            ui.set_node_layout(
                                &title,
                                &Node::column().w_px((measured + 0.5).clamp(1.0, title_box.w)),
                            );
                            ui.node("title-room", Node::column().w(Size::Grow));
                            let title_pose =
                                entry.map_or(shifted(true), |(p, cover, name, age)| {
                                    let pose_at = |p| {
                                        tow_name(
                                            name,
                                            title_box,
                                            Some((cover, art_box)),
                                            p,
                                            p,
                                            true,
                                        )
                                    };
                                    let mut pose = pose_at(p);
                                    let step = TOW.seconds / (TOW.seconds * 80.0).round();
                                    let sample = age / step;
                                    let from = sample.floor();
                                    pose.y = mix(
                                        pose_at(TOW.progress(from * step, 0.0)).y,
                                        pose_at(TOW.progress((from + 1.0) * step, 0.0)).y,
                                        sample - from,
                                    );
                                    pose
                                });
                            paint(ui, &title, "large-title", title_pose);
                            if let Some(row) = row {
                                let song = catalog.row(row);
                                let heart = ui.view_of("large-heart", &song.favorite, |ui| {
                                    if now::favorite_button_at(
                                        ui,
                                        Some((song.id, song.favorite)),
                                        -10.0,
                                    ) {
                                        *intent = Some(Intent::SetFavorite {
                                            song: song.id,
                                            on: !song.favorite,
                                        });
                                    }
                                });
                                ui.set_node_layout(&heart, &Node::stack().w_px(30.0).h_px(22.8));
                                paint(
                                    ui,
                                    &heart,
                                    "large-heart",
                                    entry.map_or(shifted(true), |_| arriving(0.45, 0.92)),
                                );
                            }
                        });
                        spacer(ui, "lyrics-credit-gap", 4.0);
                        let credits = ui.view_of(
                            "large-credits",
                            &(player.revision, library, rail.to_bits()),
                            |ui| {
                                byline::single(
                                    ui,
                                    player,
                                    catalog,
                                    rail,
                                    TEXT_14.line_height(19.6),
                                    false,
                                    intent,
                                );
                                if let Some(row) = row {
                                    let song = catalog.row(row);
                                    ui.row(
                                        Node::row().w(Size::Grow).gap(4.0).align(Align::Center),
                                        |ui| {
                                            let label = TEXT_14.line_height(19.6).color(SECONDARY);
                                            if ui
                                                .button(
                                                    "large-album",
                                                    song.album,
                                                    &WORD
                                                        .size(Size::Fit, Size::Px(19.6))
                                                        .pad(Edges::ZERO)
                                                        .label(label),
                                                )
                                                .clicked
                                                && let Some(routes) = catalog.byline_routes(id)
                                            {
                                                *intent = Some(Intent::Navigate(routes[1]));
                                            }
                                            if let Some(year) = song.release_year {
                                                ui.label_fmt(format_args!("· {year}"), label);
                                            }
                                        },
                                    );
                                }
                            },
                        );
                        ui.set_node_layout(&credits, &Node::column().w(Size::Grow));
                        paint(
                            ui,
                            &credits,
                            "large-credits",
                            entry.map_or(shifted(true), |_| arriving(0.45, 0.92)),
                        );
                        if let Some(content) = lines(document(catalog, player)) {
                            spacer(ui, "lyrics-status-gap", 12.0);
                            let status = ui.view_of("large-status", &content.synced(), |ui| {
                                ui.label(
                                    if content.synced() {
                                        "Synced"
                                    } else {
                                        "Not synced"
                                    },
                                    CAPTION,
                                );
                            });
                            paint(
                                ui,
                                &status,
                                "large-status",
                                entry.map_or(shifted(true), |_| arriving(0.45, 0.92)),
                            );
                        }
                    }
                    ui.node("lyrics-fill", Node::DEFAULT.h(Size::Grow));
                    let controls = ui.view_of("large-controls", &crate::motion::always(), |ui| {
                        toolbar(ui, player, catalog, playback, Place::Full, intent);
                    });
                    ui.set_node_layout(&controls, &Node::column().w(Size::Grow));
                    paint(
                        ui,
                        &controls,
                        "large-controls",
                        entry.map_or(shifted(false), |_| arriving(0.4, 0.92)),
                    );
                },
            );
            let text = ui.view_of("large-lyrics-body", &crate::motion::always(), |ui| {
                body(
                    ui,
                    player,
                    catalog,
                    playback,
                    Place::Full,
                    layout.text,
                    position,
                    intent,
                );
            });
            ui.set_node_layout(&text, &Node::column().w(Size::Grow).h(Size::Grow));
            let body_pose = resize.map_or_else(
                || arriving(0.4, 0.92),
                |(p, old)| {
                    let s = mix(1.0, old.font / layout.font, p);
                    let gutter = if ui.view_size().width < 1200.0 {
                        64.0
                    } else {
                        72.0
                    };
                    Pose {
                        x: (old.frame.x + old.rail - frame.x - rail) * p + gutter * (1.0 - s),
                        sx: s,
                        sy: s,
                        ..Pose::REST
                    }
                },
            );
            #[cfg(debug_assertions)]
            crate::motion::name_reference_pose("large-lyrics-body", &text, body_pose.opacity);
            body_pose.apply(ui, &text, (0.0, 0.4));
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_lyrics_keeps_the_rail_and_grows_the_text() {
        let normal = Layout::new(Rect::new(232.0, 32.0, 1208.0, 796.0), 1440.0, false, false);
        let wide = Layout::new(Rect::new(0.0, 32.0, 1440.0, 796.0), 1440.0, true, false);
        assert_eq!((normal.rail, normal.text), (240.0, 936.0));
        assert!((wide.rail - 345.6).abs() < 0.01);
        assert!(wide.font > normal.font);
        let beside = Layout::new(Rect::new(0.0, 32.0, 1120.0, 796.0), 1440.0, true, true);
        assert_eq!((beside.rail, beside.text, beside.font), (0.0, 1120.0, 56.0));
    }
}
