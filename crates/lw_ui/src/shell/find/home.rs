//! The empty Find index borrows the worker's bounded discovery shelves.
use super::super::*;

pub(in crate::shell) fn home(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    player: &PlayerView<'_>,
    desktop: Option<f32>,
    intent: &mut Option<Intent>,
) {
    let Some(all) = &catalog.all else { return };
    if all.rows.is_empty() {
        return;
    }
    let data = &catalog.discovery.find_home;
    let page_pad = if desktop.is_some() { 32.0 } else { 16.0 };
    let list = ui.scroll_view(
        "find-home",
        Node::column().w(Size::Grow).h(Size::Grow),
        |ui| {
            let mut resume = state.listening.rows(catalog, player).peekable();
            if let Some((listening, index)) = resume.next() {
                if let Some(width) = desktop {
                    super::results::desktop_answer(
                        ui,
                        width,
                        "Keep listening",
                        "Stopped part way",
                        |ui| {
                            listening_desktop(ui, catalog, player, listening, index, width, intent);
                        },
                    );
                    if resume.peek().is_some() {
                        let wide = width > 900.0;
                        ui.column(
                            Node::column()
                                .w(Size::Grow)
                                .padding(
                                    Edges::ZERO
                                        .l(if wide { 180.0 } else { 0.0 })
                                        .t(if wide { 0.0 } else { 4.0 })
                                        .b(10.0),
                                )
                                .margin(Edges::ZERO.t(if wide { -6.0 } else { 0.0 })),
                            |ui| {
                                for (listening, index) in resume.by_ref().take(3) {
                                    listening_desktop_row(
                                        ui, catalog, player, listening, index, width, intent,
                                    );
                                }
                            },
                        );
                    }
                } else {
                    super::results::section_with_caption(
                        ui,
                        "top-result",
                        "Keep listening",
                        "Stopped part way",
                        |ui| {
                            listening_row(ui, catalog, player, listening, index, true, intent);
                            spacer(ui, "keep-listening-gap", 2.2);
                            for (listening, index) in resume
                                .by_ref()
                                .take(if ui.view_size().height < 700.0 { 1 } else { 3 })
                            {
                                listening_row(ui, catalog, player, listening, index, false, intent);
                            }
                        },
                    );
                    spacer(ui, "keep-listening-tail", 8.0);
                }
            } else {
                super::results::section(ui, "top-result", "Start", |ui| {
                    ui.row(
                        Node::row()
                            .w(Size::Grow)
                            .h_px(80.0)
                            .pad_x(16.0)
                            .align(Align::Center)
                            .gap(12.0),
                        |ui| {
                            let cover = data
                                .added
                                .first()
                                .and_then(|&album| catalog.albums[album].artwork_row)
                                .or(all.artwork_row);
                            super::super::compact_player::artwork(ui, catalog, player, cover, 56.0);
                            ui.column(Node::column().w(Size::Grow), |ui| {
                                ui.label(
                                    "Shuffle everything",
                                    Label::BODY
                                        .size(22.0)
                                        .line_height(27.0)
                                        .weight(500)
                                        .lines(2)
                                        .ellipsis()
                                        .grow()
                                        .color(INK),
                                );
                                ui.label(&all.count, FOOTNOTE.grow());
                            });
                            if ui.button("shuffle-everything", "Shuffle", &SHUFFLE).clicked {
                                *intent = Some(Intent::ShuffleAll);
                            }
                        },
                    );
                });
            }
            unplayed_shelf(ui, catalog, player, desktop, intent);
            for (key, title, caption, cells) in [
                ("decades", "Decades", "By release year", &data.decades),
                (
                    "genres",
                    "Genres",
                    data.genre_caption.as_str(),
                    &data.genres,
                ),
            ] {
                if cells.is_empty() {
                    continue;
                }
                super::results::section_with_caption(ui, key, title, caption, |ui| {
                    let available =
                        (desktop.unwrap_or(ui.view_size().width) - 2.0 * page_pad).max(1.0);
                    let columns = desktop.map_or(3, |_| {
                        ((available / if key == "genres" { 136.0 } else { 104.0 }) as usize).max(1)
                    });
                    let width = available / columns as f32;
                    ui.row(
                        Node::row()
                            .w(Size::Grow)
                            .h(Size::Fit)
                            .pad_x(page_pad)
                            .wrap(),
                        |ui| {
                            for (index, cell) in cells.iter().enumerate() {
                                let button = pxui::Button::DEFAULT
                                    .size(Size::Px(width), Size::Px(44.0))
                                    .look(&DIM_LOOKS)
                                    .name(&cell.name);
                                if ui
                                    .button_content(Key::Id(index as i64), &button, |ui, _| {
                                        ui.label(
                                            &cell.name,
                                            TEXT_15.color(INK).lines(1).ellipsis(),
                                        );
                                        ui.label(&cell.count, MONO_DIM);
                                    })
                                    .clicked
                                {
                                    *intent = Some(Intent::Search(cell.query));
                                }
                            }
                        },
                    );
                });
            }
            if !data.added.is_empty() {
                super::results::section(ui, "added", "Recently added", |ui| {
                    for &index in &data.added {
                        let album = &catalog.albums[index];
                        let row_style = pxui::Button::DEFAULT
                            .variant(variant::ROW)
                            .size(Size::Grow, Size::Px(56.0))
                            .look(&BARE)
                            .name(&album.title);
                        let row = ui.button_content(Key::Id(index as i64), &row_style, |ui, _| {
                            ui.row(
                                Node::row()
                                    .w(Size::Grow)
                                    .h_px(56.0)
                                    .pad_x(16.0)
                                    .gap(12.0)
                                    .align(Align::Center),
                                |ui| {
                                    super::super::compact_player::artwork(
                                        ui,
                                        catalog,
                                        player,
                                        album.artwork_row,
                                        40.0,
                                    );
                                    ui.column(Node::column().w(Size::Grow), |ui| {
                                        ui.label(
                                            &album.title,
                                            TEXT_15.grow().lines(1).ellipsis().color(INK),
                                        );
                                        ui.label(
                                            &album.subtitle,
                                            FOOTNOTE.grow().lines(1).ellipsis(),
                                        );
                                    });
                                },
                            );
                        });
                        ui.a11y_name(&row.handle, &album.title);
                        if row.clicked {
                            *intent = Some(Intent::Navigate(Route::Album(index)));
                        }
                    }
                });
            }
        },
    );
    let layout = ui.node_layout(&list).padding(Edges::ZERO);
    ui.set_node_layout(&list, &layout);
    ui.style(&list, &BARE, State::default());
    state.page_scroll.mount(ui, list);
}

const SHUFFLE: pxui::Button<'static> = pxui::Button::DEFAULT
    .variant(variant::KEY)
    .size(Size::Fit, Size::Px(44.0))
    .gap(6.0)
    .pad(Edges::all(8.0))
    .icon(icon_drawing(Icon::Shuffle))
    .icon_size(16.0)
    .label(TEXT_15.color(PAPER))
    .look(&ICON_INVERSE_LOOKS);

pub(super) fn unplayed_shelf(
    ui: &mut Ui,
    catalog: &Catalog,
    player: &PlayerView<'_>,
    desktop: Option<f32>,
    intent: &mut Option<Intent>,
) {
    let data = &catalog.discovery.find_home;
    if data.unplayed.is_empty() {
        return;
    }
    let phone = desktop.is_none();
    let wide = desktop.is_some_and(|width| width > 900.0);
    let page_pad = if phone {
        16.0
    } else if wide {
        12.0
    } else {
        32.0
    };
    let grid = desktop.is_some_and(|width| width > 640.0);
    let gap = if grid { 16.0 } else { 12.0 };
    let cover = if grid {
        let width = desktop.unwrap() - if wide { 160.0 } else { 0.0 };
        ((width - 64.0 - 4.0 * gap) / 5.0).max(28.0)
    } else {
        132.0
    };
    let tile_h = cover + 45.8;
    let mut contents = |ui: &mut Ui| {
        let shelf = ui.scroll_view(
            "albums",
            Node::row().w(Size::Grow).h_px(tile_h + 16.0),
            |ui| {
                ui.row(
                    Node::row()
                        .w(Size::Fit)
                        .h(Size::Fit)
                        .padding(Edges::new(
                            page_pad,
                            10.0,
                            if phone { 16.0 } else { 32.0 },
                            6.0,
                        ))
                        .gap(gap),
                    |ui| {
                        for &index in data.unplayed.iter().take(if phone { 10 } else { 5 }) {
                            let album = &catalog.albums[index];
                            let tile = pxui::Button::DEFAULT
                                .variant(variant::ROW)
                                .size(Size::Px(cover), Size::Px(tile_h))
                                .look(&BARE)
                                .name(&album.title);
                            let response =
                                ui.button_content(Key::Id(index as i64), &tile, |ui, _| {
                                    ui.column(Node::column().w_px(cover).h_px(tile_h), |ui| {
                                        super::super::compact_player::artwork(
                                            ui,
                                            catalog,
                                            player,
                                            album.artwork_row,
                                            cover,
                                        );
                                        spacer(ui, "cover-gap", 8.0);
                                        ui.label(
                                            &album.title,
                                            (if phone {
                                                TEXT_15.line_height(19.6).h_px(19.6)
                                            } else {
                                                TEXT_14
                                            })
                                            .weight(500)
                                            .grow()
                                            .lines(1)
                                            .ellipsis()
                                            .color(INK),
                                        );
                                        ui.label(
                                            catalog
                                                .album_credit_lines
                                                .get(index)
                                                .map_or(album.subtitle.as_str(), |line| {
                                                    line.credit()
                                                }),
                                            TEXT_13.grow().lines(1).ellipsis().color(SECONDARY),
                                        );
                                    });
                                });
                            if response.clicked {
                                *intent = Some(Intent::Navigate(Route::Album(index)));
                            }
                        }
                    },
                );
            },
        );
        ui.set_node_layout(&shelf, &ui.node_layout(&shelf).padding(Edges::ZERO));
        ui.style(&shelf, &BARE, State::default());
        let shuffle = pxui::Button::DEFAULT
            .variant(variant::KEY)
            .size(Size::Grow, Size::Px(if phone { 48.0 } else { 38.0 }))
            .pad(Edges::ZERO.l(page_pad))
            .gap(6.0)
            .icon_size(16.0)
            .icon(icon_drawing(Icon::Shuffle))
            .look(&DIM_LOOKS)
            .label(if phone { TEXT_15 } else { TEXT_14 });
        if ui.button("shuffle-new", "Shuffle these", &shuffle).clicked {
            *intent = Some(Intent::ShuffleDiscovery);
        }
    };
    if wide {
        super::results::ranked_section(
            ui,
            desktop,
            "unplayed-shelf",
            "Not played yet",
            "By artists you play",
            "",
            contents,
        );
    } else {
        ui.id("unplayed-shelf", |ui| {
            rule(ui, "divider", false);
            let pad_y = if phone { 8.0 } else { 10.0 };
            ui.column(Node::column().pad_y(pad_y), |ui| {
                ui.row(
                    Node::row().gap(8.0).padding(Edges::new(
                        page_pad,
                        if phone { 8.0 } else { 4.0 },
                        page_pad,
                        if phone { 4.0 } else { 6.0 },
                    )),
                    |ui| {
                        ui.label(
                            "Not played yet",
                            TEXT_13.color(INK).weight(500).role(Role::Heading),
                        );
                        ui.label("By artists you play", TEXT_13.color(SECONDARY));
                    },
                );
                contents(ui);
            });
        });
    }
}

fn listening_row(
    ui: &mut Ui,
    catalog: &Catalog,
    player: &PlayerView<'_>,
    listening: super::Listening,
    index: usize,
    lead: bool,
    intent: &mut Option<Intent>,
) {
    let song = catalog.row(index);
    let play = Intent::ContinueListening {
        song: song.id,
        seconds: listening.position,
    };
    let h = if lead { 124.0 } else { 56.0 };
    let width = ui.view_size().width;
    let key_width = ((width - 84.0) * 0.5).max(7.0);
    let style = pxui::Button::DEFAULT
        .variant(variant::ROW)
        .size(Size::Grow, Size::Px(h))
        .look(&BARE)
        .name(song.title);
    let pressed = ui.button_content(Key::Id(song.id), &style, |ui, _| {
        ui.column(Node::column().w(Size::Grow).h_px(h), |ui| {
            let more = |ui: &mut Ui, intent: &mut Option<Intent>| {
                let style = pxui::Button::DEFAULT
                    .size(Size::Px(44.0), Size::Px(44.0))
                    .icon(icon_drawing(Icon::RowMore))
                    .look(&DIM_LOOKS)
                    .name(song.actions_label);
                let style = style.variant(variant::KEY).centered();
                let more = ui.button("more", "", &style);
                if more.clicked {
                    let rect = ui.rect(&more.handle);
                    *intent = Some(Intent::SongMenu(
                        0,
                        song.id,
                        songs::NOW_MENU,
                        action_menu::key_anchor(ui, rect, songs::MENU),
                    ));
                }
            };
            ui.row(
                Node::row()
                    .w(Size::Grow)
                    .h_px(if lead { 68.0 } else { h })
                    .padding(Edges::ZERO.l(16.0).r(if lead { 16.0 } else { 1.0 }))
                    .gap(12.0)
                    .align(Align::Center),
                |ui| {
                    super::super::compact_player::artwork(
                        ui,
                        catalog,
                        player,
                        Some(index),
                        if lead { 56.0 } else { 40.0 },
                    );
                    ui.column(
                        Node::column().w_px((width - if lead { 100.0 } else { 196.0 }).max(0.0)),
                        |ui| {
                            let title = if lead {
                                TEXT_15
                                    .size(22.0)
                                    .line_height(27.0)
                                    .weight(500)
                                    .tracking(-0.025)
                            } else {
                                TEXT_15
                            };
                            ui.label(song.title, title.grow().lines(1).ellipsis().color(INK));
                            let credit = catalog
                                .song_credit_lines
                                .get(index)
                                .map_or(song.artist, |credit| credit.credit());
                            if lead {
                                ui.row(
                                    Node::row().w(Size::Grow).gap(5.0).align(Align::Center),
                                    |ui| {
                                        if song.availability.is_some() {
                                            super::results::location_mark(ui, song.availability);
                                        }
                                        let credit_width = ui
                                            .text_service()
                                            .width(credit, FOOTNOTE, None)
                                            .unwrap_or(0.0)
                                            .ceil()
                                            .min((width - 205.0).max(0.0));
                                        if !super::super::byline::credit_pieces(
                                            ui,
                                            catalog,
                                            index,
                                            credit_width,
                                            FOOTNOTE,
                                            None,
                                            None,
                                            true,
                                            intent,
                                        ) {
                                            ui.label(credit, FOOTNOTE.lines(1).ellipsis());
                                        }
                                        ui.label("·", FOOTNOTE);
                                        ui.label(
                                            listening.remaining().trim_start_matches('-'),
                                            FOOTNOTE,
                                        );
                                        ui.label("left", FOOTNOTE);
                                    },
                                );
                            } else {
                                ui.label(
                                    credit,
                                    FOOTNOTE.w_px((width - 212.0).max(0.0)).lines(1).ellipsis(),
                                );
                            }
                            let progress = ui.node(
                                "listening-progress",
                                Node::row()
                                    .w(Size::Grow)
                                    .h_px(2.0)
                                    .margin(Edges::ZERO.t(if lead { 8.0 } else { 3.0 }))
                                    .look(PANEL_FILL),
                            );
                            let fraction = (listening.position / listening.duration) as f32;
                            ui.canvas(&progress, move |paint, rect| {
                                paint.fill(
                                    Rect::new(rect.x, rect.y, rect.w * fraction, rect.h),
                                    Fill::new(Rgba::token(INK)),
                                );
                            });
                        },
                    );
                    if !lead {
                        super::results::location_mark(ui, song.availability);
                        let time = |ui: &mut Ui, width| {
                            ui.row(
                                Node::row().w_px(width).h(Size::Fit).justify(Justify::End),
                                |ui| {
                                    ui.label(listening.remaining(), MONO_DIM);
                                },
                            );
                        };
                        ui.row(
                            Node::row().w_px(96.0).h_px(44.0).align(Align::Center),
                            |ui| {
                                time(ui, 52.0);
                                more(ui, intent);
                            },
                        );
                    }
                },
            );
            if lead {
                ui.row(
                    Node::row()
                        .w(Size::Grow)
                        .h_px(56.0)
                        .padding(Edges::ZERO.l(16.0).r(6.0))
                        .gap(12.0)
                        .align(Align::Center),
                    |ui| {
                        let key = pxui::Button::DEFAULT
                            .variant(variant::KEY)
                            .size(Size::Px(key_width + 6.5), Size::Px(44.0))
                            .centered()
                            .gap(6.0)
                            .label(TEXT_15);
                        if ui
                            .button(
                                "continue",
                                "Continue",
                                &key.label(TEXT_15.color(PAPER))
                                    .look(&ICON_INVERSE_LOOKS)
                                    .icon(icon_drawing(Icon::Play))
                                    .icon_size(16.0),
                            )
                            .clicked
                        {
                            *intent = Some(play);
                        }
                        ui.row(
                            Node::row()
                                .w(Size::Fit)
                                .h_px(44.0)
                                .gap(6.0)
                                .align(Align::Center),
                            |ui| {
                                if ui
                                    .button(
                                        "restart",
                                        "From start",
                                        &key.size(Size::Px(key_width - 6.5), Size::Px(44.0)).look(
                                            &pxui::theme::States::of(SELECTED_FILL)
                                                .hover(PANEL_FILL),
                                        ),
                                    )
                                    .clicked
                                {
                                    *intent = Some(Intent::ContinueListening {
                                        song: song.id,
                                        seconds: 0.0,
                                    });
                                }
                                more(ui, intent);
                            },
                        );
                    },
                );
            }
        });
    });
    if !lead {
        ui.canvas_over(&pressed.handle, |paint, rect| {
            paint.fill(
                Rect::new(rect.x + 16.0, rect.y, (rect.w - 16.0).max(0.0), 1.0),
                Fill::new(Rgba::token(LINE)),
            );
        });
    }
    if pressed.clicked && intent.is_none() {
        *intent = Some(play);
    }
}

fn listening_desktop(
    ui: &mut Ui,
    catalog: &Catalog,
    player: &PlayerView<'_>,
    listening: super::Listening,
    index: usize,
    width: f32,
    intent: &mut Option<Intent>,
) {
    let song = catalog.row(index);
    let horizontal = width > 640.0;
    let height = if horizontal { 88.0 } else { 128.0 };
    ui.row(
        Node::row()
            .w(Size::Grow)
            .h_px(height)
            .wrap()
            .row_gap(12.0)
            .gap(16.0)
            .padding(Edges::new(
                32.0,
                if horizontal { 12.0 } else { 8.0 },
                32.0,
                if horizontal { 4.0 } else { 8.0 },
            ))
            .align(Align::Center),
        |ui| {
            super::super::compact_player::artwork(ui, catalog, player, Some(index), 64.0);
            let copy = if horizontal {
                Size::Grow
            } else {
                Size::Px((width - 144.0).max(1.0))
            };
            ui.column(Node::column().w(copy), |ui| {
                ui.label(
                    song.title,
                    Label::BODY
                        .size(26.0)
                        .line_height(32.0)
                        .tracking(-0.025)
                        .weight(500)
                        .grow()
                        .lines(1)
                        .ellipsis()
                        .color(INK),
                );
                ui.row(
                    Node::row().w(Size::Grow).gap(4.0).align(Align::Center),
                    |ui| {
                        if song.availability.is_some() {
                            super::results::location_mark(ui, song.availability);
                        }
                        ui.label(song.artist, BODY_DIM.lines(1).ellipsis());
                        ui.label("· stopped at", BODY_DIM);
                        ui.label(listening.stopped(), BODY_DIM);
                    },
                );
                spacer(ui, "progress-gap", 8.0);
                let bar = ui.node(
                    "listening-bar",
                    Node::row().w(Size::Grow).h_px(2.0).look(PANEL_FILL),
                );
                let fraction = (listening.position / listening.duration) as f32;
                ui.canvas(&bar, move |paint, rect| {
                    paint.fill(
                        Rect::new(rect.x, rect.y, rect.w * fraction, rect.h),
                        Fill::new(Rgba::token(INK)),
                    );
                });
            });
            ui.row(Node::row().w(Size::Fit).h_px(36.0).gap(8.0), |ui| {
                for (key, label, seconds, primary) in [
                    ("continue", "Continue", listening.position, true),
                    ("restart", "From start", 0.0, false),
                ] {
                    let style = pxui::Button::DEFAULT
                        .size(Size::Fit, Size::Px(36.0))
                        .variant(variant::KEY)
                        .gap(6.0)
                        .pad(Edges::ZERO.l(14.0).r(14.0))
                        .look(if primary {
                            &ICON_INVERSE_LOOKS
                        } else {
                            &PLAY_KEY_LOOKS
                        })
                        .label(TEXT_13.color(if primary { PAPER } else { INK }));
                    let style = if primary {
                        style.icon(icon_drawing(Icon::Play)).icon_size(16.0)
                    } else {
                        style
                    };
                    if ui.button(key, label, &style).clicked {
                        *intent = Some(Intent::ContinueListening {
                            song: song.id,
                            seconds,
                        });
                    }
                }
            });
        },
    );
}

fn listening_desktop_row(
    ui: &mut Ui,
    catalog: &Catalog,
    player: &PlayerView<'_>,
    listening: super::Listening,
    index: usize,
    width: f32,
    intent: &mut Option<Intent>,
) {
    let song = catalog.row(index);
    let wide = width > 900.0;
    let full = width > 640.0;
    let left = if wide { 12.0 } else { 32.0 };
    let fixed = if full { 244.0 } else { 180.0 };
    let cell = ((width - if wide { 192.0 } else { 32.0 } - 32.0 - fixed)
        / if full { 13.0 } else { 9.0 })
    .max(2.0);
    let row = pxui::Button::DEFAULT
        .variant(variant::ROW)
        .size(Size::Grow, Size::Px(38.0))
        .look(&BARE)
        .name(song.title);
    let key = ui.button_content(Key::Id(song.id), &row, |ui, _| {
        ui.row(
            Node::row()
                .h_px(38.0)
                .padding(Edges::ZERO.l(left).r(32.0))
                .gap(12.0)
                .align(Align::Center),
            |ui| {
                super::super::compact_player::artwork(ui, catalog, player, Some(index), 28.0);
                ui.label(
                    song.title,
                    TEXT_14.color(INK).w_px(5.0 * cell).lines(1).ellipsis(),
                );
                ui.label(
                    catalog
                        .song_credit_lines
                        .get(index)
                        .map_or(song.artist, |line| line.credit()),
                    BODY_DIM.w_px(4.0 * cell).lines(1).ellipsis(),
                );
                if full {
                    let progress = ui.node(
                        "listening-progress",
                        Node::row().w_px(4.0 * cell).h_px(2.0).look(PANEL_FILL),
                    );
                    let fraction = (listening.position / listening.duration) as f32;
                    ui.canvas(&progress, move |paint, rect| {
                        paint.fill(
                            Rect::new(rect.x, rect.y, rect.w * fraction, rect.h),
                            Fill::new(Rgba::token(INK)),
                        );
                    });
                    ui.node("year-slot", Node::row().w_px(40.0));
                }
                let more = ui.button(
                    "more",
                    "",
                    &pxui::Button::DEFAULT
                        .size(Size::Px(32.0), Size::Px(32.0))
                        .icon(icon_drawing(Icon::RowMore))
                        .look(&DIM_LOOKS)
                        .name(song.actions_label),
                );
                if more.clicked {
                    *intent = Some(Intent::SongMenu(
                        0,
                        song.id,
                        songs::NOW_MENU,
                        action_menu::key_anchor(ui, ui.rect(&more.handle), songs::MENU),
                    ));
                }
                ui.row(
                    Node::row()
                        .w_px(72.0)
                        .justify(Justify::SpaceBetween)
                        .align(Align::Center),
                    |ui| {
                        super::results::location_mark(ui, song.availability);
                        ui.label(listening.remaining(), MONO_DIM);
                    },
                );
            },
        );
    });
    if key.clicked && intent.is_none() {
        *intent = Some(Intent::ContinueListening {
            song: song.id,
            seconds: listening.position,
        });
    }
}

#[cfg(test)]
#[test]
fn unplayed_shelf_uses_the_same_insets_in_each_find_state() {
    use std::sync::Arc;
    let mut catalog = crate::tests::prepared(vec![lw_core::Song {
        id: Some(1),
        title: "Morning".into(),
        album: "Signal".into(),
        ..Default::default()
    }]);
    let library = Arc::make_mut(&mut catalog.library);
    Arc::make_mut(&mut library.discovery).find_home.unplayed = vec![0];
    let player = PlayerView::default();
    for (pane, desktop, x, cover) in [
        (390.0, None, 16.0, 132.0),
        (472.0, Some(472.0), 32.0, 132.0),
        (880.0, Some(880.0), 32.0, 150.4),
    ] {
        let mut ui = crate::test_ui(pxui::Platform::Apple, None, &[crate::FONT]);
        ui.set_a11y(true);
        let frame = pxui::FrameIn::new(if desktop.is_some() { 1024.0 } else { pane }, 844.0);
        crate::testing::frame(&mut ui, &frame, &mut |ui| {
            ui.column(Node::column().w_px(pane), |ui| {
                unplayed_shelf(ui, &catalog, &player, desktop, &mut None);
            });
        })
        .unwrap();
        let button = |name| {
            ui.a11y_nodes()
                .iter()
                .find(|node| node.is_role(Role::Button) && ui.a11y_name_of(node) == name)
                .unwrap()
                .rect
        };
        let tile = button("Signal");
        assert!(
            (tile.x - x).abs() < 0.1 && (tile.y - 49.2).abs() < 0.1,
            "{pane}: {tile:?}"
        );
        assert!((tile.w - cover).abs() < 0.1, "{pane}: {tile:?}");
        let shuffle = button("Shuffle these");
        assert!(
            (shuffle.y - tile.y - tile.h - 6.0).abs() < 0.1,
            "{pane}: {shuffle:?}"
        );
        assert_eq!(shuffle.h, if desktop.is_some() { 38.0 } else { 48.0 });
    }
}
