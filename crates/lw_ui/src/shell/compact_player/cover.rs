use super::*;

#[derive(Clone, Copy, Default)]
pub(in crate::shell) struct CoverParts {
    faces: now::tabs::Faces,
    chrome: now::tabs::Chrome,
    byline: Option<Handle>,
    digits: Option<Handle>,
    modes: Option<Handle>,
}

impl CoverParts {
    fn place(self, ui: &mut Ui, opening: Option<Opening>, title: Rect, cover: Rect, elapsed: u64) {
        if let Some(art) = self.faces.cover {
            if let Some(scene) = opening {
                scene.cover(ui, &art, cover);
            } else {
                Pose::REST.apply(ui, &art, (0.0, 0.0));
            }
        }
        if let Some(name) = self.faces.names {
            if let Some(scene) = opening {
                scene.title(ui, &name, title, cover);
            } else {
                Pose::REST.apply(ui, &name, (0.0, 0.0));
            }
        }
        if let Some(byline) = self.byline {
            if let Some(scene) = opening {
                scene.ink(ui, &byline, 0.35, 0.8, 0);
            } else {
                ui.set_view(&byline, &pxui::ViewTransform::DEFAULT.opacity(1.0));
            }
        }
        for (view, spec) in [
            (self.faces.heart, (52.0, 0.62, 0.95, 2)),
            (self.chrome.low[0], (52.0, 0.62, 0.95, 2)),
            (self.chrome.low[1], (60.0, 0.70, 0.90, 3)),
            (self.chrome.low_bar[1], (60.0, 0.70, 0.90, 3)),
        ] {
            if let Some(view) = view {
                if let Some(scene) = opening {
                    scene.hang(ui, &view, title, cover, spec);
                } else {
                    Pose::REST.apply(ui, &view, (0.0, 0.0));
                }
            }
        }
        if let Some(digits) = self.digits {
            transport::clip_ink(
                ui,
                &digits,
                opening.map_or(1.0, |scene| scene.clock_ink(elapsed)),
            );
        }
        if let Some(wave) = self.chrome.low[1] {
            transport::clip_ink(
                ui,
                &wave,
                opening.map_or(1.0, |scene| window(scene.progress(3), 0.8, 1.0)),
            );
        }
        if let Some(chips) = self.chrome.low_bar[0] {
            let normal = opening.map_or(1.0, |scene| window(scene.p(), 0.60, 0.95));
            let queue = opening
                .filter(|scene| scene.finger.is_some())
                .map_or(normal, |scene| window(scene.p(), 0.50, 0.95));
            Pose {
                y: opening.map_or(0.0, |scene| -scene.paper_y),
                opacity: queue,
                ..Pose::REST
            }
            .apply(ui, &chips, (0.0, 0.0));
            if let Some(modes) = self.modes {
                ui.set_view(
                    &modes,
                    &pxui::ViewTransform::DEFAULT.opacity(if queue > 0.0 {
                        normal / queue
                    } else {
                        1.0
                    }),
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn pane(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    display: &PlayerView<'_>,
    catalog: &Catalog,
    playback: &lyrics::Playback,
    size: (f32, f32),
    position: f64,
    present: bool,
    opening: Option<Opening>,
    change: Option<now::turn::Turn>,
    favorite: Option<(i64, bool)>,
    title_rect: Rect,
    cover_rect: Rect,
    region: f32,
    intent: &mut Option<Intent>,
) {
    use lw_core::queue::RepeatMode;
    let art_size = cover_rect.w;
    let parts_cache = &playback.phone_cover[usize::from(present)];
    let library = std::sync::Arc::as_ptr(&catalog.library) as usize;
    let revision = (
        (
            display.revision,
            display.current_id,
            player.current_id,
            player.playing,
            player.waveform.is_some(),
            player.duration.to_bits(),
        ),
        (
            player.artwork.map_or(0, crate::artwork::Images::revision),
            library,
            favorite,
            player.shuffled,
            player.repeat as u8,
        ),
        (
            transport::ticks(player, position),
            catalog.queue.as_ref().map(|q| q.upcoming().len()),
            player.message.as_ptr() as usize,
            player.message.len(),
        ),
        (
            size.0.to_bits(),
            region.to_bits(),
            art_size.to_bits(),
            opening.is_some(),
            change.map(|_| ui.now().to_bits()),
        ),
    );
    let pane = ui.view_of("phone-cover-layout", &revision, |ui| {
        let mut parts = parts_cache.get();
        if display.current_id.is_none() {
            parts.byline = None;
        }
        let art = ui.view_of(
            "phone-cover-frame",
            &(
                display.revision,
                display.current_id,
                player.artwork.map_or(0, crate::artwork::Images::revision),
                library,
                art_size.to_bits(),
                region.to_bits(),
                change.map(|_| ui.now().to_bits()),
            ),
            |ui| {
                ui.row(
                    Node::row()
                        .w(Size::Grow)
                        .h_px(region)
                        .justify(Justify::Center)
                        .align(Align::Center)
                        .padding(Edges::ZERO.t(4.0)),
                    |ui| {
                        let art = now::turn::cover(ui, display, catalog, art_size, change, true);
                        parts.faces.cover = Some(art);
                    },
                );
            },
        );
        ui.set_node_layout(&art, &Node::row().w(Size::Grow).h_px(region));
        ui.column(
            Node::column()
                .w(Size::Grow)
                .h(Size::Grow)
                .padding(Edges::new(16.0, 16.0, 16.0, 10.0)),
            |ui| {
                let names = ui.view_of(
                    "phone-title-frame",
                    &(
                        display.revision,
                        display.current_id,
                        library,
                        size.0.to_bits(),
                        change.map(|_| ui.now().to_bits()),
                        favorite,
                    ),
                    |ui| {
                        let info = ui.node(
                            "title-row",
                            Node::row()
                                .w(Size::Grow)
                                .h_px(50.6)
                                .gap(12.0)
                                .align(Align::Start),
                        );
                        ui.within(&info, &mut |ui| {
                            let names = container(
                                ui,
                                "names",
                                Axis::Column,
                                Size::Grow,
                                Size::Fit,
                                &Look::NONE,
                            );
                            ui.within(&names, &mut |ui| {
                                let names = ui.view_of(
                                    "song-names",
                                    &(
                                        display.revision,
                                        display.current_id,
                                        library,
                                        size.0.to_bits(),
                                        change.map(|_| ui.now().to_bits()),
                                    ),
                                    |ui| {
                                        let title = ui.view_of(
                                            "phone-song-title",
                                            &(display.revision, display.current_id),
                                            |ui| {
                                                let title = ui.node(
                                                    "title",
                                                    Node::column()
                                                        .w(Size::Grow)
                                                        .h_px(27.6)
                                                        .role(Role::Label)
                                                        .look(INK_TEXT),
                                                );
                                                ui.text_line_box(
                                                    &title,
                                                    if display.title.is_empty() {
                                                        "Nothing playing"
                                                    } else {
                                                        display.title
                                                    },
                                                    Label::BODY
                                                        .size(24.0)
                                                        .weight(500)
                                                        .tracking(TIGHT_3)
                                                        .line_height(27.6)
                                                        .lines(1)
                                                        .ellipsis(),
                                                    &[],
                                                )
                                                .unwrap();
                                            },
                                        );
                                        ui.set_node_layout(
                                            &title,
                                            &Node::column().w(Size::Grow).h_px(27.6),
                                        );
                                        now::turn::text(ui, &title, change, 1);
                                        if display.current_id.is_some() {
                                            spacer(ui, "byline-top", 2.0);
                                            let by = ui.view_of(
                                                "phone-song-byline",
                                                &(
                                                    display.revision,
                                                    display.current_id,
                                                    size.0.to_bits(),
                                                    std::sync::Arc::as_ptr(&catalog.library)
                                                        as usize,
                                                ),
                                                |ui| {
                                                    byline::single(
                                                        ui,
                                                        display,
                                                        catalog,
                                                        (size.0 - 32.0 - 48.0).max(1.0),
                                                        TEXT_14.line_height(19.6),
                                                        true,
                                                        intent,
                                                    );
                                                },
                                            );
                                            ui.set_node_layout(
                                                &by,
                                                &Node::column().w(Size::Grow).h(Size::Fit),
                                            );
                                            now::turn::text(ui, &by, change, 2);
                                            parts.byline = Some(by);
                                        }
                                    },
                                );
                                parts.faces.names = Some(names);
                            });
                            let heart = ui.view_of("favorite-motion", &favorite, |ui| {
                                if now::favorite_button(ui, favorite)
                                    && let Some((song, on)) = favorite
                                {
                                    *intent = Some(Intent::SetFavorite { song, on: !on });
                                }
                            });
                            ui.set_node_layout(&heart, &Node::column().w_px(34.0).h_px(36.0));
                            parts.faces.heart = Some(heart);
                        });
                    },
                );
                ui.set_node_layout(&names, &Node::row().w(Size::Grow).h_px(50.6));
                spacer(ui, "clock-gap", 14.0);
                let elapsed = position.max(0.0) as u64;
                let remaining = (player.duration - position).max(0.0) as u64;
                let reveal = 1.0;
                let clock = ui.view_of(
                    "clock-motion",
                    &(
                        elapsed,
                        remaining,
                        super::clock::clock_digits(elapsed, reveal),
                        player.current_id,
                        std::sync::Arc::as_ptr(&catalog.library) as usize,
                    ),
                    |ui| {
                        ui.row(
                            Node::row().w(Size::Grow).h_px(72.0).align(Align::End),
                            |ui| {
                                let digits =
                                    ui.view_of("clock-ink", &(player.current_id, elapsed), |ui| {
                                        ui.id(player.current_id.unwrap_or(0), |ui| {
                                            super::clock::matrix_clock(
                                                ui, elapsed, 72.0, INK, reveal,
                                            );
                                        });
                                    });
                                ui.set_node_layout(
                                    &digits,
                                    &Node::column().w(Size::Fit).h_px(72.0),
                                );
                                parts.digits = Some(digits);
                                ui.node("flex", Node::DEFAULT.w(Size::Grow));
                                ui.column(
                                    Node::column()
                                        .w_px(80.0)
                                        .h(Size::Fit)
                                        .gap(2.0)
                                        .align(Align::End)
                                        .padding(Edges::ZERO.b(2.0)),
                                    |ui| {
                                        if let Some(row) =
                                            player.current_id.and_then(|id| catalog.row_index(id))
                                        {
                                            let song = catalog.row(row);
                                            if song.has_format {
                                                let label = MONO_12.color(SECONDARY);
                                                if let Some(kbps) =
                                                    catalog.library.bitrate_kbps(row)
                                                {
                                                    ui.label_fmt(
                                                        format_args!("{} {kbps}k", song.format),
                                                        label,
                                                    );
                                                } else {
                                                    ui.label(song.format, label);
                                                }
                                            }
                                        }
                                        small_clock(
                                            ui,
                                            "remaining",
                                            remaining,
                                            true,
                                            50.0,
                                            SECONDARY,
                                        );
                                    },
                                );
                            },
                        );
                        ui.retain_view_on_resize();
                    },
                );
                ui.set_node_layout(&clock, &Node::column().w(Size::Grow).h_px(72.0));
                spacer(ui, "seek-gap", 14.0);
                let wave = ui.view_of(
                    "wave-motion",
                    &(
                        player.revision,
                        transport::ticks(player, position).2,
                        player.duration.to_bits(),
                        opening.is_some(),
                    ),
                    |ui| {
                        seek(ui, player, position, opening.map(|_| 1.0), intent);
                        ui.retain_view_on_resize();
                    },
                );
                ui.set_node_layout(&wave, &Node::column().w(Size::Grow).h_px(56.0));
                let axis = ui.view_of("wave-axis", &(player.duration.max(0.0) as u64), |ui| {
                    ui.row(
                        Node::row().w(Size::Grow).h_px(21.4).align(Align::End),
                        |ui| {
                            ui.label("0:00", MONO_11.color(SECONDARY));
                            ui.node("spacer", Node::row().w(Size::Grow));
                            small_clock(
                                ui,
                                "duration",
                                player.duration.max(0.0) as u64,
                                false,
                                42.0,
                                SECONDARY,
                            );
                        },
                    );
                    ui.retain_view_on_resize();
                });
                ui.set_node_layout(&axis, &Node::column().w(Size::Grow).h_px(21.4));
                spacer(ui, "modes-gap", 14.0);
                let count = catalog
                    .queue
                    .as_ref()
                    .map_or(0, |queue| queue.upcoming().len());
                let chips = ui.view_of(
                    "chips-motion",
                    &(
                        player.shuffled,
                        player.repeat as u8,
                        count,
                        size.0.to_bits(),
                    ),
                    |ui| {
                        ui.row(
                            Node::row()
                                .w(Size::Grow)
                                .h_px(48.0)
                                .gap(2.0)
                                .pad(2.0)
                                .look(SELECTED_FILL),
                            |ui| {
                                let width = ((size.0 - 42.0) * 0.25).max(0.0);
                                let modes = ui.view_of(
                                    "ordinary-modes",
                                    &(player.shuffled, player.repeat as u8),
                                    |ui| {
                                        ui.row(Node::row().h_px(44.0).gap(2.0), |ui| {
                                            if ui
                                                .button(
                                                    "shuffle",
                                                    "Shuffle",
                                                    &MODE_KEY_FOUR
                                                        .variant(variant::SHUFFLE)
                                                        .icon(icon_sized(Icon::Shuffle, 16.0))
                                                        .selected(player.shuffled),
                                                )
                                                .clicked
                                            {
                                                *intent = Some(Intent::Shuffle);
                                            }
                                            let (label, icon) = if player.repeat == RepeatMode::One
                                            {
                                                ("One", Icon::RepeatOne)
                                            } else {
                                                ("Repeat", Icon::Repeat)
                                            };
                                            let repeat = MODE_KEY_FOUR
                                                .icon(icon_sized(icon, 16.0))
                                                .selected(player.repeat != RepeatMode::None)
                                                .name(
                                                    transport::REPEAT_NAMES[player.repeat as usize],
                                                );
                                            if ui.button("repeat", label, &repeat).clicked {
                                                *intent = Some(Intent::Repeat);
                                            }
                                            if ui
                                                .button(
                                                    "lyrics",
                                                    "Lyrics",
                                                    &MODE_KEY_FOUR.icon(LYRICS_ICON),
                                                )
                                                .clicked
                                            {
                                                *intent = Some(Intent::Lyrics(
                                                    LyricsAction::Phone(NowTab::Lyrics),
                                                ));
                                            }
                                        });
                                    },
                                );
                                ui.set_node_layout(
                                    &modes,
                                    &Node::row().w_px(width * 3.0 + 4.0).h_px(44.0),
                                );
                                parts.modes = Some(modes);
                                let mut label = [0; 24];
                                let label = stack_fmt(&mut label, format_args!("{count}"));
                                if ui
                                    .button(
                                        "queue",
                                        "next",
                                        &MODE_KEY_FOUR
                                            .icon(icon_sized(Icon::Queue, 16.0))
                                            .detail(label)
                                            .detail_label(MONO_11.color(INK))
                                            .name("Show full queue"),
                                    )
                                    .clicked
                                {
                                    *intent = Some(Intent::ShowQueue);
                                }
                            },
                        );
                        ui.retain_view_on_resize();
                    },
                );
                parts.chrome.low = [Some(clock), Some(wave)];
                parts.chrome.low_bar = [Some(chips), Some(axis)];
                if !player.message.is_empty() {
                    ui.label(player.message, SMALL_NOTE);
                }
            },
        );
        parts_cache.set(parts);
    });
    ui.set_node_layout(&pane, &Node::column().w(Size::Grow).h(Size::Grow));
    let parts = parts_cache.get();
    playback.phone_art[0].set(parts.faces);
    playback.phone_chrome.set(now::tabs::Chrome {
        low: parts.chrome.low,
        low_bar: parts.chrome.low_bar,
        ..playback.phone_chrome.get()
    });
    parts.place(
        ui,
        opening,
        title_rect,
        cover_rect,
        position.max(0.0) as u64,
    );
}
