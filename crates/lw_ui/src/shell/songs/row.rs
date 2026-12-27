use super::*;
use crate::catalog::{Collection, Row, SongColumn as Column, SongTable};

#[derive(Clone, Copy)]
pub(super) struct Viewport {
    pub(super) leading: f32,
    pub(super) heading: f32,
    pub(super) offset: f32,
    pub(super) height: f32,
}

/// The equalizer bars' loop: forward and back, each bar started a phase later.
const EQUALIZER_LOOP: pxui::Keyframes = pxui::Keyframes::DEFAULT
    .repeat(pxui::Repeat::Forever)
    .autoreverse()
    .rate(crate::motion::PLAYBACK_RATE);
/// The playing glyph's blink loop, each half started a phase later.
const BLINK_LOOP: pxui::Keyframes = pxui::Keyframes::DEFAULT.repeat(pxui::Repeat::Forever);

pub(in crate::shell) fn equalizer(ui: &mut Ui, playing: bool, visible: bool, id: i64) {
    use pxui::{Keyframes, ui::Keyframe};
    let root = ui.node(
        "equalizer",
        Node::column().w_px(14.0).h_px(11.0).role(Role::Image),
    );
    ui.a11y_name(&root, if playing { "Playing" } else { "Paused" });
    let song = ui.node("equalizer-song", Node::column().w_px(0.0).h_px(0.0));
    let active = playing && visible && !ui.tokens().reduced_motion;
    let changed = ui.state(&root, -1) != i64::from(active) || ui.state(&song, i64::MIN) != id;
    ui.set_state(&root, i64::from(active));
    ui.set_state(&song, id);
    ui.within(&root, &mut |ui| {
        for (index, key) in ["bar-0", "bar-1", "bar-2"].into_iter().enumerate() {
            // keyed nodes, not `ui.id` scopes: each bar's position is looked up by its key
            let position = ui.node(
                key,
                Node::column()
                    .w_px(2.0)
                    .h_px(11.0)
                    .at(index as f32 * 4.0, 0.0),
            );
            ui.within(&position, &mut |ui| {
                let bar = ui.view_of("bar", &0, |ui| {
                    let fill = ui.node("fill", Node::column().w(Size::Grow).h(Size::Grow));
                    let accent = Rgba::token(ColorToken::ACCENT);
                    ui.canvas(&fill, move |paint, rect| {
                        paint.fill(rect, Fill::new(accent).fractional())
                    });
                });
                if changed {
                    let curve = Curve::Bezier {
                        duration: 0.45,
                        points: [0.42, 0.0, 0.58, 1.0],
                    };
                    if active {
                        ui.animate_keys(
                            &bar,
                            &[
                                Keyframe::scale(0.0, 1.0, 0.4).anchor(0.5, 1.0).curve(curve),
                                Keyframe::scale(0.45, 1.0, 1.0)
                                    .anchor(0.5, 1.0)
                                    .curve(curve),
                            ],
                            &EQUALIZER_LOOP.offset(index as f32 * 0.3),
                        );
                    } else {
                        ui.animate_keys(
                            &bar,
                            &[Keyframe::scale(0.0, 1.0, 0.4).anchor(0.5, 1.0).curve(curve)],
                            &Keyframes::DEFAULT,
                        );
                    }
                }
            });
        }
    });
}

/// `step` is the song's download progress (`Downloads::step`).
pub(in crate::shell) fn availability(ui: &mut Ui, row: Row<'_>, step: Option<u8>, visible: bool) {
    if row.blocked {
        // Swift's blocked glyph: a tertiary 1.5-point outline with a 2-point bar along its foot
        let root = ui.node(
            "availability",
            Node::stack().w_px(10.0).h_px(10.0).role(Role::Image),
        );
        ui.a11y_name(&root, "Source needs reconnecting");
        ui.canvas(&root, |paint, rect| {
            let ink = Fill::new(Rgba::token(TERTIARY)).fractional();
            let (x, y) = (rect.x, rect.y);
            paint.fill(Rect::new(x, y, 10.0, 1.5), ink);
            paint.fill(Rect::new(x, y + 1.5, 1.5, 7.0), ink);
            paint.fill(Rect::new(x + 8.5, y + 1.5, 1.5, 7.0), ink);
            paint.fill(Rect::new(x, y + 8.0, 10.0, 2.0), ink);
        });
        return ui.set_state(&root, -1);
    }
    glyph(ui, (row.state, row.availability, row.pinned), step, visible);
}

/// Swift's LWStateGlyph from its three inputs; Files rows share it. A song waiting for its offline copy is a still accent
/// outline; it blinks while the server is asked and fills from its foot as the song arrives.
pub(in crate::shell) fn glyph(
    ui: &mut Ui,
    (state, available, pinned): (lw_core::FileState, Option<lw_core::FileAvailability>, bool),
    step: Option<u8>,
    visible: bool,
) {
    glyph_sized(ui, (state, available, pinned), step, visible, 10.0);
}

pub(in crate::shell) fn glyph_sized(
    ui: &mut Ui,
    (state, available, pinned): (lw_core::FileState, Option<lw_core::FileAvailability>, bool),
    step: Option<u8>,
    visible: bool,
    size: f32,
) {
    use lw_core::{FileAvailability, FileState};
    let root = ui.node(
        "availability",
        Node::stack().w_px(10.0).h_px(10.0).role(Role::Image),
    );
    let label = match state {
        FileState::CopyPending if step.is_none() => "Waiting for its offline copy",
        FileState::CopyPending => "Preparing offline copy",
        FileState::Failed => "File unavailable — retry",
        _ => match available {
            Some(FileAvailability::OnDevice) if pinned => "Kept offline",
            Some(FileAvailability::OnDevice) => "On this device",
            Some(FileAvailability::InCloud) => "On the server, downloads when played",
            Some(FileAvailability::Unknown) => "Availability unknown",
            None => "Checking availability",
        },
    };
    ui.a11y_name(&root, label);
    if ui.view_size().width >= compact::BREAKPOINT {
        ui.tooltip(&root, label);
    }
    let accent = Rgba::token(ColorToken::ACCENT);
    ui.canvas(&root, move |paint, rect| {
        let scale = size / 10.0;
        let inset = 10.0 - size;
        let (x, y) = (rect.x + inset, rect.y + inset * 0.5);
        let box_at =
            |left, top, w, h| Rect::new(x + left * scale, y + top * scale, w * scale, h * scale);
        if available == Some(FileAvailability::OnDevice)
            && !matches!(state, FileState::CopyPending | FileState::Failed)
        {
            if pinned {
                paint.fill(
                    box_at(-3.5, -3.5, 17.0, 17.0),
                    Fill::new(Rgba::token(INK)).fractional(),
                );
                paint.fill(
                    box_at(-2.0, -2.0, 14.0, 14.0),
                    Fill::new(Rgba::token(PAPER)).fractional(),
                );
            }
            paint.fill(
                box_at(0.0, 0.0, 10.0, 10.0),
                Fill::new(Rgba::token(INK)).fractional(),
            );
        } else {
            let unknown = available.is_none_or(|state| state == FileAvailability::Unknown)
                && !matches!(state, FileState::CopyPending | FileState::Failed);
            let ink = if matches!(state, FileState::CopyPending | FileState::Failed) {
                accent
            } else {
                Rgba::token(SECONDARY)
            };
            if unknown {
                for start in [0.75, 4.75, 8.75] {
                    let length = 2.0f32.min(9.25 - start);
                    paint.fill(
                        box_at(start, 0.25, length, 1.0),
                        Fill::new(Rgba::token(TERTIARY)).fractional(),
                    );
                    paint.fill(
                        box_at(start, 8.75, length, 1.0),
                        Fill::new(Rgba::token(TERTIARY)).fractional(),
                    );
                    paint.fill(
                        box_at(0.25, start, 1.0, length),
                        Fill::new(Rgba::token(TERTIARY)).fractional(),
                    );
                    paint.fill(
                        box_at(8.75, start, 1.0, length),
                        Fill::new(Rgba::token(TERTIARY)).fractional(),
                    );
                }
            } else {
                paint.fill(box_at(0.0, 0.0, 10.0, 1.5), Fill::new(ink).fractional());
                paint.fill(box_at(0.0, 8.5, 10.0, 1.5), Fill::new(ink).fractional());
                paint.fill(box_at(0.0, 1.5, 1.5, 7.0), Fill::new(ink).fractional());
                paint.fill(box_at(8.5, 1.5, 1.5, 7.0), Fill::new(ink).fractional());
            }
            if state == FileState::CopyPending
                && let Some(step) = step
            {
                let filled = 10.0 * f32::from(step) / f32::from(crate::Downloads::STEPS);
                paint.fill(
                    box_at(0.0, 10.0 - filled, 10.0, filled),
                    Fill::new(accent).fractional(),
                );
            }
            if state == FileState::Failed {
                paint.line(
                    (x + scale, y + 9.0 * scale),
                    (x + 9.0 * scale, y + scale),
                    Stroke::new(accent),
                );
            }
        }
    });
    if state == FileState::CopyPending && step == Some(0) {
        use pxui::{Keyframes, ui::Keyframe};
        let active = visible && !ui.tokens().reduced_motion;
        let changed = ui.state(&root, -1) != i64::from(active);
        ui.set_state(&root, i64::from(active));
        ui.within(&root, &mut |ui| {
            let asked = ui.view_of("asked", &0, |ui| {
                let fill = ui.node("fill", Node::column().w(Size::Grow).h(Size::Grow));
                let accent = Rgba::token(ColorToken::ACCENT);
                ui.canvas(&fill, move |paint, rect| {
                    paint.fill(rect, Fill::new(accent).fractional())
                });
            });
            if changed {
                let clear = Keyframe::opacity(0.0, 0.0);
                if active {
                    ui.animate_keys(
                        &asked,
                        &[
                            clear,
                            Keyframe::opacity(0.5, 0.5),
                            Keyframe::opacity(1.0, 0.0),
                        ],
                        &BLINK_LOOP,
                    );
                } else {
                    ui.animate_keys(&asked, &[clear], &Keyframes::DEFAULT);
                }
            }
        });
    } else {
        ui.set_state(&root, -1);
    }
}

pub(super) struct Rows<'a> {
    pub(super) catalog: &'a Catalog,
    pub(super) collection: &'a Collection,
    pub(super) table: &'a SongTable,
    pub(super) state: &'a ShellState,
    pub(super) player: &'a PlayerView<'a>,
    pub(super) widths: [f32; 8],
    pub(super) column_slide: Option<ColumnSlide>,
    pub(super) density: f32,
    pub(super) revision: u64,
    pub(super) ink_revision: u64,
    pub(super) numbered: bool,
    pub(super) entry: &'a crate::motion::Page,
    pub(super) deal: &'a crate::shell::library_rows::Motion,
    pub(super) viewport: Viewport,
}
/// A song row's actions key: 32 points, the secondary ink, no wash.
const ROW_MORE: pxui::IconButton = pxui::IconButton::sized(32.0, 32.0);
/// Carry kind of a row drag; the target resolves the selection from the song id.
pub(crate) const SONG_DRAG: &str = "localwave.song:";

pub(in crate::shell) fn carry_song(
    ui: &mut Ui,
    state: &ShellState,
    handle: &Handle,
    id: i64,
    title: &str,
) {
    let song = id;
    let mut digits = [0u8; 24];
    let id = stack_fmt(&mut digits, format_args!("{}", id)).as_bytes();
    let mut kind = [0u8; 48];
    kind[..SONG_DRAG.len()].copy_from_slice(SONG_DRAG.as_bytes());
    let len = SONG_DRAG.len() + id.len();
    kind[SONG_DRAG.len()..len].copy_from_slice(id);
    ui.carry(
        Some(handle),
        std::str::from_utf8(&kind[..len]).expect("song drag kind is ASCII"),
        title,
    );
    if ui.carrying().is_some() {
        drag_song::begin(ui, state, handle, song);
    }
}

impl Rows<'_> {
    /// Rows of a list in saved order can be dragged to reorder (not while sorted).
    pub(super) fn reorderable(&self) -> bool {
        matches!(self.state.route, Route::Collection(_))
            && matches!(
                &*self.collection.context,
                lw_core::context::PlaybackContext::Playlist { .. }
            )
            && self.state.sort == Sort::Original
            && self.state.ascending
    }
    /// Row `index`'s cells inside the row the list's `SONG_ROW` body shapes (its look follows `cell`'s state): the columns' text, the
    /// playing and file-state marks, the actions key and, in a reorderable list, the grip (the list's handle). The row is named by its
    /// title; a held row carries its song.
    pub(super) fn row(
        &self,
        ui: &mut Ui,
        index: usize,
        cell: pxui::CellState,
        intent: &mut Option<Intent>,
    ) {
        let Self {
            catalog,
            collection,
            table,
            state,
            player,
            widths,
            column_slide,
            density,
            revision,
            ink_revision,
            numbered,
            entry,
            deal,
            viewport,
        } = *self;
        let catalog_index = collection.rows[index];
        let row = catalog.row(catalog_index);
        let reorder = self.reorderable() && widths[Column::Number as usize] >= 32.0;
        let current = player.current_id == Some(row.id);
        let revision = crate::hash((revision, current));
        let number = table.number_label(index);
        let measure = |ui: &mut Ui| {
            row_layout(
                ui,
                catalog,
                (catalog_index, &row),
                (index + 1, number),
                numbered,
                (widths, density),
                current,
            )
        };
        let active_mark = current || row.state == lw_core::FileState::CopyPending;
        let laid_out = (active_mark || reorder).then(|| measure(ui));
        let visible = active_mark && {
            let layout = laid_out.unwrap();
            let y = cell.y - viewport.offset + layout.y(11.0);
            y + 11.0 > (viewport.leading - viewport.offset).max(0.0) + viewport.heading
                && y < viewport.height
        };
        let visual_revision = if active_mark {
            // its marks pause out of view: the list rebuilds the row every frame (`ListState::LIVE`, set from this next frame)
            state.song_live.borrow_mut().1.push(index);
            let step = player.downloads.step(row.id);
            crate::hash((revision, current && player.playing, visible, step))
        } else {
            revision
        };
        ui.a11y_name(&cell.handle, row.title);
        if cell.held {
            carry_song(ui, state, &cell.handle, row.id, row.title);
        }
        let slide = |ui: &mut Ui, handle: &Handle, column| {
            if let Some(scene) = column_slide {
                scene.apply(ui, handle, column);
            }
        };
        let visual = ui.view_of("song-visual", &visual_revision, |ui| {
            ui.retain_view_on_resize();
            if visual_revision == revision {
                ui.retain_palette_paint();
            }
            let layout = laid_out.unwrap_or_else(|| measure(ui));
            let mut copy = |ui: &mut Ui| {
                let mut x = 0.0;
                for column in Column::ALL {
                    let w = widths[column as usize];
                    if w == 0.0 {
                        continue;
                    }
                    if !(column == Column::Number && current)
                        && !matches!(column, Column::State | Column::Actions)
                    {
                        let value = body_value(&row, column, numbered, number);
                        let (fit, h) = layout.sizes[column as usize];
                        let y = layout.y(baseline(column));
                        let left = if column == Column::Number { 32.0 } else { 8.0 };
                        let cell = Rect::new(x + left, y, fit.max(0.0), h);
                        if column == Column::Artist
                            && let Some(line) = catalog.song_credit_lines.get(catalog_index)
                            && line.runs().next().is_some()
                        {
                            let width = if line.credit() == row.artist
                                && line.runs().nth(1).is_none()
                            {
                                cell.w.min(
                                    catalog
                                        .song_body_width(catalog_index, column, index + 1, numbered)
                                        .ceil(),
                                )
                            } else {
                                cell.w
                            };
                            let credit = ui.view_of(
                                "artist-credit",
                                &(ink_revision, current, width.to_bits()),
                                |ui| {
                                    ui.retain_palette_paint();
                                    ui.retain_view_on_resize();
                                    super::super::byline::song_credits(
                                        ui,
                                        catalog,
                                        catalog_index,
                                        width,
                                        body_label(column, current).color(SECONDARY),
                                        None,
                                        &state.library_tow,
                                        intent,
                                    );
                                },
                            );
                            ui.set_node_layout(
                                &credit,
                                &Node::row().w_px(width).h_px(h).at(cell.x, cell.y),
                            );
                            slide(ui, &credit, column);
                            x += w;
                            continue;
                        }
                        if column == Column::Album
                            && let Some([_, route @ Route::Album(_)]) =
                                catalog.byline_routes_at(catalog_index)
                        {
                            let width = cell.w.min(
                                catalog
                                    .song_body_width(catalog_index, column, index + 1, numbered)
                                    .ceil(),
                            );
                            let label = body_label(column, current)
                                .color(SECONDARY)
                                .w_px(width)
                                .h_px(cell.h);
                            let credit = ui.view_of(
                                "album-cell",
                                &(ink_revision, current, width.to_bits(), cell.h.to_bits()),
                                |ui| {
                                    ui.retain_palette_paint();
                                    ui.retain_view_on_resize();
                                    let link = ui.button_content(
                                        "album-credit",
                                        &pxui::Button::DEFAULT
                                            .size(Size::Px(width), Size::Px(cell.h))
                                            .pad(Edges::ZERO)
                                            .variant(variant::ROW)
                                            .look(&BARE)
                                            .name(value),
                                        |ui, hovered| {
                                            ui.label_at(
                                                "ink".into(),
                                                Rect::new(0.0, 0.0, width, cell.h),
                                                value,
                                                if hovered.hovered {
                                                    label.color(INK)
                                                } else {
                                                    label
                                                },
                                            )
                                            .unwrap();
                                        },
                                    );
                                    ui.set_role(&link.handle, Role::Link, pxui::A11yStates::NONE);
                                    if link.clicked {
                                        *intent = Some(Intent::Navigate(route));
                                    }
                                },
                            );
                            ui.set_node_layout(
                                &credit,
                                &Node::stack().w_px(width).h_px(cell.h).at(cell.x, cell.y),
                            );
                            slide(ui, &credit, column);
                            x += w;
                            continue;
                        }
                        let style = body_label(column, current).color(
                            if column == Column::Title && current {
                                ColorToken::ACCENT
                            } else if column == Column::Title {
                                INK
                            } else {
                                SECONDARY
                            },
                        );
                        let key = [
                            "#", "title", "artist", "album", "format", "state", "time", "actions",
                        ][column as usize];
                        let left = x + if column == Column::Time {
                            w - 8.0 - fit
                        } else {
                            left
                        };
                        if matches!(column, Column::Number | Column::Title) {
                            ui.label_at(
                                key.into(),
                                Rect::new(left, y, cell.w, cell.h),
                                value,
                                style,
                            )
                            .unwrap();
                        } else {
                            let ink = (ink_revision, current, cell.w.to_bits(), cell.h.to_bits());
                            let view = ui.view_of(key, &ink, |ui| {
                                ui.retain_view_on_resize();
                                ui.label_at(
                                    "ink".into(),
                                    Rect::new(0.0, 0.0, cell.w, cell.h),
                                    value,
                                    style,
                                )
                                .unwrap();
                                ui.retain_palette_labels();
                            });
                            ui.set_node_layout(
                                &view,
                                &Node::column().w_px(cell.w).h_px(cell.h).at(left, y),
                            );
                            slide(ui, &view, column);
                        }
                    }
                    x += w;
                }
            };
            if visual_revision != revision {
                ui.view_of("song-copy", &revision, |ui| {
                    copy(ui);
                    ui.retain_palette_labels();
                });
            } else {
                copy(ui);
            }
            if current {
                let bars = ui.view_of("equalizer-view", &visual_revision, |ui| {
                    equalizer(ui, player.playing, visible, row.id);
                });
                ui.set_node_layout(
                    &bars,
                    &Node::column()
                        .w_px(14.0)
                        .h_px(11.0)
                        .at(32.0, layout.y(11.0)),
                );
            }
            if widths[Column::State as usize] > 0.0 {
                let x = widths[..Column::State as usize].iter().sum::<f32>() + 8.0;
                let pending = row.state == lw_core::FileState::CopyPending;
                let step = player.downloads.step(row.id).filter(|_| pending);
                let glyph = (
                    step,
                    row.blocked,
                    row.state as u8,
                    row.availability.map(|value| value as u8),
                    row.pinned,
                    pending && visible,
                );
                let mark = ui.view_of("availability-view", &glyph, |ui| {
                    // The glyph is always 10 points. The column layout below positions the retained mark.
                    ui.retain_view_on_resize();
                    if !pending {
                        ui.retain_palette_paint();
                    }
                    availability(ui, row, step, visible);
                });
                ui.set_node_layout(
                    &mark,
                    &Node::column().w_px(10.0).h_px(10.0).at(x, layout.y(10.0)),
                );
                slide(ui, &mark, Column::State);
                let previous = ui.state(&mark, -1);
                let next = row.state as i64;
                if previous != next {
                    ui.set_state(&mark, next);
                    if previous >= 0 && !ui.tokens().reduced_motion {
                        let curve = crate::motion::Timing::new(crate::motion::BASE, 6.0).curve();
                        ui.animate_keys(
                            &mark,
                            &[
                                Keyframe::scale(0.0, 0.3, 0.3),
                                Keyframe::scale(crate::motion::BASE, 1.0, 1.0).curve(curve),
                            ],
                            &Keyframes::DEFAULT,
                        );
                    }
                }
            }
            let x = widths[..Column::Actions as usize].iter().sum::<f32>();
            let actions = ui.view_of(
                "row-actions",
                &(ink_revision, collection.key, index),
                |ui| {
                    ui.retain_palette_paint();
                    ui.retain_view_on_resize();
                    let more = ui.icon_button(
                        "actions",
                        icon_drawing(Icon::RowMore),
                        row.actions_label,
                        &ROW_MORE,
                    );
                    if more.clicked {
                        let at = ui.rect(&more.handle);
                        state.popup_pressed.set(Some(at));
                        *intent = Some(Intent::SongMenu(
                            index,
                            row.id,
                            collection.key,
                            action_menu::key_anchor(ui, at, super::MENU),
                        ));
                    }
                },
            );
            ui.set_node_layout(
                &actions,
                &Node::stack()
                    .w_px(32.0)
                    .h_px(32.0)
                    .at(x + 8.0, (layout.height - 32.0) * 0.5),
            );
            slide(ui, &actions, Column::Actions);
            // The placed cells stay out of flow. The separator also gives the measured row its height.
            let separator = ui.node(
                "separator",
                Node::column()
                    .w_px(x + widths[Column::Actions as usize])
                    .h_px(layout.height),
            );
            let last = index + 1 == collection.rows.len();
            ui.canvas(&separator, move |paint, rect| {
                paint.fill(
                    Rect::new(rect.x, rect.y.floor(), rect.w, 1.0),
                    Fill::new(Rgba::token(LINE)).fractional(),
                );
                if last {
                    paint.fill(
                        Rect::new(rect.x, (rect.y + rect.h).floor(), rect.w, 1.0),
                        Fill::new(Rgba::token(LINE)).fractional(),
                    );
                }
            });
        });
        ui.set_node_layout(
            &visual,
            &Node::column().w_px(widths.iter().sum()).h(Size::Fit),
        );
        if reorder {
            // the list's handle over the number column: a press lifts the row at once (touch too) and the list reports the move;
            // Swift's desktop rows draw no grip
            ui.id("grip", |ui| {
                let grip = ui.part(
                    pxui::Part::HANDLE,
                    Node::column()
                        .w_px(24.0)
                        .h_px(laid_out.unwrap().height)
                        .at(2.0, 0.0),
                );
                ui.a11y_name(&grip, "Reorder track");
            });
        }
        if deal.dealing() {
            let first =
                ((viewport.offset - viewport.leading - viewport.heading) / 38.0).max(0.0) as usize;
            deal.play(
                ui,
                &visual,
                revision,
                deal.incoming_before(&collection.rows[first.min(index)..index]),
                (catalog_index, cell.y - viewport.offset),
                0.0,
            );
        } else if !(state.route == Route::Songs && state.restoring_library_page())
            && (!numbered
                || !state.library_tow.follow(
                    state.route,
                    crate::shell::library_tow::Follower::Row(index),
                    &visual,
                ))
        {
            entry.row(ui, &visual, index.min(15));
        }
    }
}
