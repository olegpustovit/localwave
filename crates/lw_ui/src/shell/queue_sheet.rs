use super::*;
use crate::browse::Query;

/// The playlist name input of the queue sheet: Done ends editing.
const PLAYLIST_NAME: pxui::TextField = pxui::TextField::DEFAULT
    .action(pxui::ReturnKey::Done)
    .name("Playlist name");
use crate::catalog::Catalog;
use crate::{Intent, PlayerView};
/// A queue sheet text action (`localwave-button` / `ROW`): secondary 12-point text from its start, its line 2 points below the
/// key's centre (where Swift's text sits); its width is set where it is built.
const QUEUE: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::ROW)
    .align(Justify::Start)
    .pad(Edges::new(0.0, 4.0, 0.0, 0.0))
    .label(TEXT_12.color(SECONDARY));
/// A queue text action `w` points wide, 28 high, named `name`.
const fn queue_action(w: f32, name: &'static str) -> pxui::Button<'static> {
    QUEUE.size(Size::Px(w), Size::Px(28.0)).name(name)
}
/// The sheet's titles (`localwave-button` / `ROW`, a column): "Queue" in 20-point ink over the worker's "From …" line.
const TITLES: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::ROW)
    .size(Size::Grow, Size::Grow)
    .align(Justify::Start)
    .axis(Axis::Column)
    .label(TEXT_20.grow().color(INK))
    .detail_label(CAPTION.grow().h_px(18.2))
    .name("Save queue as playlist");
/// Clear up next (`localwave-button` / `ROW`): a 52-point row, its 16-point secondary text 16 in, under the covers.
const CLEAR_UP_NEXT: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::ROW)
    .size(Size::Grow, Size::Px(52.0))
    .align(Justify::Start)
    .pad(Edges::new(16.0, 0.0, 0.0, 0.0))
    .label(TEXT_16.grow().color(SECONDARY));
const PHONE_CLEAR_HEIGHT: f32 = 44.0;
const PHONE_QUEUE_BOTTOM: f32 = 28.0;
const PHONE_CLEAR_UP_NEXT: pxui::Button = CLEAR_UP_NEXT
    .size(Size::Grow, Size::Px(PHONE_CLEAR_HEIGHT))
    .align(Justify::Center)
    .pad(Edges::ZERO)
    .label(BODY_DIM.grow().align(pxui::TextAlign::Center));
/// The queue sheet: a bottom modal of the content area's width, dismissed by a downward drag with UIKit's thresholds.
const QUEUE_SHEET: Overlay = Overlay::DEFAULT
    .present(pxui::Presentation::Bottom)
    .dismiss(pxui::DismissOpts::DEFAULT)
    .name("Playback queue");

/// Row metrics: the Now panel's Up next (Swift `desktop`) and the bottom sheet's.
#[derive(Clone, Copy)]
struct Metrics {
    row: f32,
    grip: f32,
    art: f32,
    title: i64,
    title_line: f32,
    artist: i64,
    artist_line: f32,
    /// Item spacing, leading/trailing padding, remove-button width, availability padding.
    gap: f32,
    lead: f32,
    trail: f32,
    remove: f32,
    glyph: f32,
}

const PANEL: Metrics = Metrics {
    row: 44.0,
    grip: 28.0,
    art: 30.0,
    title: 13,
    title_line: 18.2,
    artist: 12,
    artist_line: 16.8,
    gap: 10.0,
    lead: 4.0,
    trail: 6.0,
    remove: 44.0,
    glyph: 0.0,
};
const SHEET: Metrics = Metrics {
    row: 56.0,
    grip: 40.0,
    art: 36.0,
    title: 15,
    title_line: 21.0,
    artist: 13,
    artist_line: 18.2,
    gap: 10.0,
    lead: 4.0,
    trail: 6.0,
    remove: 44.0,
    glyph: 0.0,
};

const PHONE_SHEET: Metrics = Metrics {
    grip: 44.0,
    lead: 1.0,
    ..SHEET
};

/// Swift's queue sheet is a full-width bottom sheet on every platform (`LWRootSheetHost`; no
/// macOS variant): handle, header, Now row, Up next rows, Clear up next. Its height is computed
/// from the snapshot so the sheet needs no measuring pass; shell() draws the dim behind it.
pub(super) fn queue_sheet(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    catalog: &Catalog,
    state: &ShellState,
    intent: &mut Option<Intent>,
) {
    let content = ui.content_rect();
    let queue = catalog.queue.as_deref();
    let upcoming = queue.map_or(0, |queue| queue.upcoming().len());
    let now = queue
        .and_then(|queue| queue.current.and_then(|index| queue.entries.get(index)))
        .and_then(|entry| catalog.row_index(entry.song_id))
        .map(|index| catalog.row(index));
    let notice = !player.message.is_empty();
    let phone = compact(ui);
    let header = if phone { 62.2 } else { 66.2 };
    let next_heading = if phone { 40.2 } else { 46.2 };
    let clear_height = if phone { PHONE_CLEAR_HEIGHT } else { 52.0 };
    let bottom = if phone && upcoming > 0 {
        PHONE_QUEUE_BOTTOM
    } else {
        20.0
    };
    // The 13-point handle sits above the content and the bottom inset.
    let wanted = 13.0
        + header
        + if state.playlist_editing { 100.0 } else { 0.0 }
        + if notice { 28.0 } else { 0.0 }
        + if now.is_some() { 56.0 } else { 0.0 }
        + next_heading
        + if upcoming > 0 {
            upcoming as f32 * 56.0 + clear_height
        } else {
            96.0
        }
        + bottom;
    // The content cap leaves room for the handle and bottom padding outside the scroll region.
    let cap = (content.h * 0.86 - 33.0).max(0.0) + 33.0;
    let height = wanted.ceil().min(cap);
    let width = content.w;
    if phone {
        action_menu::sheet_plate(ui);
    }
    let open = ui.modal("queue-sheet", &QUEUE_SHEET.max_h_px(cap), |ui| {
        ui.column(Node::column().w(Size::Grow).h_px(height), |ui| {
            let handle = container(
                ui,
                "queue-handle",
                Axis::Stack,
                Size::Grow,
                Size::Px(13.0),
                &PAPER_FILL,
            );
            ui.canvas(&handle, move |paint, rect| {
                paint.fill(
                    Rect::new(rect.x + (rect.w - 36.0) * 0.5, rect.y + 8.0, 36.0, 5.0),
                    Fill::new(Rgba::token(LINE)),
                );
            });
            ui.row(
                Node::row().w(Size::Grow).h_px(header).padding(Edges::new(
                    16.0,
                    if phone { 10.0 } else { 12.0 },
                    6.0,
                    8.0,
                )),
                |ui| {
                    // Swift reaches Save as list from this header's context menu and an a11y action.
                    let empty = queue.is_none_or(|queue| queue.entries.is_empty());
                    let titles = ui.button(
                        "queue-titles",
                        "Queue",
                        &TITLES.detail(player.queue_from).disabled(empty),
                    );
                    if titles.clicked || titles.secondary {
                        *intent = Some(Intent::NamePlaylist);
                    }
                    if ui
                        .icon_button(
                            "close-queue",
                            icon_sized(Icon::Clear, 22.0),
                            "Close queue",
                            &ICON_44.look(&ICON_LOOKS),
                        )
                        .clicked
                    {
                        *intent = Some(Intent::CloseQueue);
                    }
                },
            );
            if state.playlist_editing {
                playlist_editor(ui, catalog, state, intent);
            }
            if notice {
                ui.label(player.message, TEXT_12.grow().h_px(28.0).color(SECONDARY));
            }
            if let Some(song) = now {
                now_row(ui, player, song, width);
            }
            ui.row(
                Node::row()
                    .w(Size::Grow)
                    .h_px(next_heading)
                    .gap(if phone { 8.0 } else { 4.0 })
                    .padding(Edges::ZERO.l(16.0).t(if phone { 17.0 } else { 20.0 })),
                |ui| {
                    ui.label("Up next", CAPTION);
                    ui.label(
                        queue.map_or("0", |queue| queue.count.as_str()),
                        MONO_12.h_px(18.2).color(SECONDARY),
                    );
                },
            );
            if upcoming == 0 {
                ui.id("queue-empty", |ui| {
                    ui.row(
                        Node::row()
                            .w(Size::Grow)
                            .h_px(96.0)
                            .gap(8.0)
                            .align(Align::Center)
                            .padding(Edges::ZERO.l(16.0)),
                        |ui| {
                            let undo = queue.is_some_and(|queue| queue.can_undo);
                            ui.label(
                                if undo {
                                    "Up next cleared."
                                } else {
                                    "Nothing queued."
                                },
                                TEXT_14.h_px(20.0).color(SECONDARY),
                            );
                            let mut undo_key = queue_action(44.0, "Undo clear up next");
                            if phone {
                                undo_key = undo_key.size(Size::Px(44.0), Size::Px(44.0));
                            }
                            if undo && ui.button("undo", "Undo", &undo_key).clicked {
                                *intent = Some(Intent::UndoQueue);
                            }
                        },
                    );
                });
            } else {
                ui.id("full-queue-body", |ui| {
                    ui.column(
                        Node::column().w(Size::Grow).h(Size::Grow).pad_x(if phone {
                            0.0
                        } else {
                            10.0
                        }),
                        |ui| {
                            ui.view_of(
                                "full-queue-rows",
                                &(
                                    queue.map(|queue| queue.revision),
                                    std::sync::Arc::as_ptr(&catalog.library) as usize,
                                    width.to_bits(),
                                    player.artwork.map_or(0, crate::artwork::Images::revision),
                                ),
                                |ui| {
                                    queue_rows(
                                        ui,
                                        catalog,
                                        true,
                                        &state.playback.queue_motion[1],
                                        player,
                                        intent,
                                    )
                                },
                            );
                        },
                    );
                });
                if !phone && ui.button("clear", "Clear up next", &CLEAR_UP_NEXT).clicked {
                    *intent = Some(Intent::ClearQueue);
                }
            }
            spacer(
                ui,
                "queue-bottom",
                if phone && upcoming > 0 { 1.0 } else { bottom },
            );
        });
    });
    if !open.open && state.queue_visible {
        *intent = Some(Intent::CloseQueue);
    }
}

/// Swift's Now row: artwork, title, "Now · artist" and the playing bars.
fn now_row(ui: &mut Ui, player: &PlayerView<'_>, song: crate::catalog::Row<'_>, width: f32) {
    let phone = compact(ui);
    let row = ui.node(
        "queue-now",
        Node::row()
            .w(Size::Grow)
            .h_px(56.0)
            .gap(if phone { 12.0 } else { 10.0 })
            .align(Align::Center)
            .role(Role::ListItem)
            .padding(Edges::ZERO.l(16.0).r(if phone { 20.0 } else { 16.0 })),
    );
    ui.a11y_name(&row, song.title);
    ui.within(&row, &mut |ui| {
        let art = container(
            ui,
            "now-art",
            Axis::Stack,
            Size::Px(36.0),
            Size::Px(36.0),
            &PANEL_FILL,
        );
        paint_artwork(ui, &art, Some(song), 36.0, player.artwork);
        ui.column(
            Node::column()
                .w_px((width - if phone { 110.0 } else { 134.0 }).max(0.0))
                .h(Size::Fit),
            |ui| {
                let title = if phone {
                    LEAD_INK.weight(500)
                } else {
                    LEAD_INK
                };
                ui.label(song.title, title.grow());
                let line = container(
                    ui,
                    "line",
                    Axis::Row,
                    Size::Grow,
                    Size::Px(18.2),
                    &PAPER_FILL,
                );
                ui.within(&line, &mut |ui| {
                    ui.label("Now · ", CAPTION);
                    ui.label(song.artist, CAPTION.grow());
                });
            },
        );
        ui.column(Node::column().w_px(14.0).h_px(11.0), |ui| {
            ui.view_of("equalizer-view", &(player.playing, song.id), |ui| {
                super::songs::row::equalizer(ui, player.playing, true, song.id)
            });
        });
        if !phone {
            spacer(ui, "now-trail", 14.0);
        }
    });
}

fn playlist_editor(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    intent: &mut Option<Intent>,
) {
    ui.label(
        "Save all tracks in queue order; duplicates are included once.",
        TEXT_12.grow().h_px(32.0).color(SECONDARY),
    );
    let row = container(
        ui,
        "playlist-editor",
        Axis::Row,
        Size::Grow,
        Size::Px(44.0),
        &PAPER_FILL,
    );
    ui.within(&row, &mut |ui| {
        let field = ui.node(
            "playlist-name-field",
            Node::DEFAULT.w(Size::Grow).h(Size::Grow),
        );
        ui.within(&field, &mut |ui| {
            if let Some(value) = ui
                .text_field(
                    "playlist-name",
                    state.playlist_name.as_str(),
                    &PLAYLIST_NAME,
                )
                .changed
            {
                *intent = Some(
                    Query::new(value).map_or(Intent::PlaylistNameTooLong, Intent::EditPlaylistName),
                );
            }
        });
        let valid = !state.playlist_name_too_long
            && !state.playlist_name.as_str().trim().is_empty()
            && catalog
                .queue
                .as_ref()
                .is_some_and(|queue| !queue.entries.is_empty());
        if ui
            .button(
                "create-playlist",
                "Create",
                &queue_action(60.0, "Create playlist from queue").disabled(!valid),
            )
            .clicked
        {
            *intent = Some(Intent::SaveQueue(state.playlist_name));
        }
        if ui
            .button(
                "cancel-playlist",
                "Cancel",
                &queue_action(60.0, "Cancel playlist creation"),
            )
            .clicked
        {
            *intent = Some(Intent::CancelPlaylistName);
        }
    });
    ui.label(
        if state.playlist_name_too_long {
            "Name exceeds 1,024 UTF-8 bytes. Shorten it to save."
        } else {
            ""
        },
        TEXT_12.grow().h_px(24.0).color(SECONDARY),
    );
}

pub(super) fn save_dialog(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    intent: &mut Option<Intent>,
) {
    let modal = ui.modal(
        "save-queue",
        &Overlay::DEFAULT.w_px(460.0).name("New list"),
        |ui| {
            ui.column(Node::column().w(Size::Grow).pad(20.0), |ui| {
                ui.label("New list", TEXT_20.color(INK));
                playlist_editor(ui, catalog, state, intent);
            });
        },
    );
    if !modal.open {
        *intent = Some(Intent::CancelPlaylistName);
    }
}

pub(super) fn panel_menu(
    ui: &mut Ui,
    catalog: &Catalog,
    at: (i32, i32),
    intent: &mut Option<Intent>,
) {
    let empty = catalog
        .queue
        .as_ref()
        .is_none_or(|queue| queue.entries.is_empty());
    let no_upcoming = catalog
        .queue
        .as_ref()
        .is_none_or(|queue| queue.upcoming().is_empty());
    let items = [
        MenuItem::new("Save queue as list…").id(1).disabled(empty),
        MenuItem::new("Clear up next").id(2).disabled(no_upcoming),
    ];
    let menu = ui.menu(
        "queue-actions",
        pxui::Point::new(at.0 as f32, at.1 as f32),
        &items,
        &Menu::DEFAULT,
    );
    if let Some(action) = menu.chosen_id {
        *intent = Some(if action == 1 {
            Intent::NamePlaylist
        } else {
            Intent::ClearQueue
        });
    } else if menu.dismissed {
        *intent = Some(Intent::QueueMenu(None));
    }
}

#[derive(Clone, Copy)]
struct Removal {
    entry: lw_core::queue::Entry,
    index: usize,
    bounds: Rect,
    revision: u64,
    cursor: i64,
}

#[derive(Default)]
pub(super) struct QueueMotion {
    pending: std::cell::Cell<Option<Removal>>,
    leaving: std::cell::Cell<Option<Removal>>,
}

pub(super) fn queue_rows(
    ui: &mut Ui,
    catalog: &Catalog,
    sheet: bool,
    motion: &QueueMotion,
    player: &PlayerView<'_>,
    intent: &mut Option<Intent>,
) {
    let Some(queue) = &catalog.queue else { return };
    let entries = queue.upcoming();
    let position = ui.node(
        "queue-cursor",
        Node::stack().at(0.0, 0.0).w_px(0.0).h_px(0.0),
    );
    let sequence = ui.node(
        "queue-order",
        Node::stack().at(0.0, 0.0).w_px(0.0).h_px(0.0),
    );
    let order = queue.entries.as_ptr() as usize as i64;
    let cursor = queue.current.map_or(-1, |index| index as i64);
    let old = ui.state(&position, cursor);
    let shift = if old >= 0
        && cursor >= 0
        && ui.state(&sequence, 0) == order
        && !ui.tokens().reduced_motion
    {
        cursor - old
    } else {
        0
    };
    ui.set_state(&position, cursor);
    ui.set_state(&sequence, order);
    // Swift's sheet rows (desktop: false) are larger than the panel's.
    let phone = sheet && compact(ui);
    let m = if phone {
        PHONE_SHEET
    } else if sheet {
        SHEET
    } else {
        PANEL
    };
    if !sheet {
        let heading = ui.view_of("queue-panel-heading", &queue.revision, |ui| {
            ui.row(
                Node::row()
                    .w(Size::Grow)
                    .h(Size::Grow)
                    .gap(8.0)
                    .align(Align::Center)
                    .padding(Edges::new(20.0, 10.0, 10.0, 4.0)),
                |ui| {
                    ui.label(&queue.heading, TEXT_13.grow().color(SECONDARY));
                    ui.label(&queue.count, MONO_12.color(SECONDARY));
                    let actions = ui.icon_button(
                        "queue-actions",
                        icon_sized(Icon::More, 16.0),
                        "Queue actions",
                        &icon_key(32.0, 32.0).look(&ICON_DIM_LOOKS),
                    );
                    let slot = ui
                        .node_layout(&actions.handle)
                        .margin(Edges::ZERO.t(-7.0).b(-7.0));
                    ui.set_node_layout(&actions.handle, &slot);
                    if actions.clicked {
                        let at = ui.rect(&actions.handle);
                        *intent = Some(Intent::QueueMenu(Some((
                            (at.x + at.w - 200.0) as i32,
                            (at.y + at.h) as i32,
                        ))));
                    }
                },
            );
            ui.retain_view_on_resize();
        });
        ui.set_node_layout(&heading, &Node::row().w(Size::Grow).h_px(32.2));
    }
    let reduced = ui.tokens().reduced_motion;
    let mut removed = None;
    if reduced || entries.is_empty() {
        motion.pending.set(None);
        motion.leaving.set(None);
    } else if let Some(old) = motion
        .pending
        .get()
        .filter(|old| old.revision != queue.revision)
    {
        motion.pending.set(None);
        if old.cursor == cursor && !entries.iter().any(|entry| entry.id == old.entry.id) {
            removed = Some(old.index);
            motion.leaving.set(Some(Removal {
                revision: queue.revision,
                ..old
            }));
        }
    }
    if entries.is_empty() {
        if sheet {
            return;
        }
        ui.row(
            Node::row()
                .w(Size::Grow)
                .h_px(19.6 + 32.0)
                .padding(Edges::new(20.0, 16.0, 20.0, 16.0)),
            |ui| {
                ui.label(
                    if queue.can_undo {
                        "Up next cleared."
                    } else {
                        "Queue is empty."
                    },
                    TEXT_14.color(SECONDARY),
                );
                if queue.can_undo
                    && ui
                        .button(
                            "undo-queue",
                            "Undo",
                            &queue_action(44.0, "Undo clear up next"),
                        )
                        .clicked
                {
                    *intent = Some(Intent::UndoQueue);
                }
            },
        );
        return;
    }
    // a row is keyed by its occurrence, so it keeps its identity when the queue reorders
    let rows = SectionList::new(entries.len())
        .row_h(m.row)
        .trail(if phone {
            PHONE_CLEAR_HEIGHT + PHONE_QUEUE_BOTTOM - 1.0
        } else {
            0.0
        })
        .reorder(true)
        .overlay_scrollbar();
    // the panel's rows sit 10 points in from its edges with 10 below (the sheet's rows place themselves)
    let inset = if sheet {
        Edges::ZERO
    } else {
        Edges::new(10.0, 0.0, 10.0, 10.0)
    };
    let artwork = player.artwork.map_or(0, crate::artwork::Images::revision);
    let library = std::sync::Arc::as_ptr(&catalog.library) as usize;
    let mut list = None;
    let viewport = ui.node(
        "queue-viewport",
        Node::stack()
            .w(Size::Grow)
            .h(Size::Grow)
            .padding(inset)
            .flags(Flags::CLIP),
    );
    ui.within(&viewport, &mut |ui| {
        list = Some(ui.section_list(
            "queue-entries",
            &rows,
            &|index| entries[index].id as i64,
            &mut |ui, part, cell| {
                if part == SectionPart::Trailing && phone {
                    let footer = ui.view_of("queue-clear-footer", &(), |ui| {
                        if ui
                            .button("clear", "Clear up next", &PHONE_CLEAR_UP_NEXT)
                            .clicked
                        {
                            *intent = Some(Intent::ClearQueue);
                        }
                    });
                    ui.set_node_layout(
                        &footer,
                        &Node::row().w(Size::Grow).h_px(PHONE_CLEAR_HEIGHT),
                    );
                    if removed.is_some() {
                        use pxui::ui::Keyframe;
                        let timing = crate::motion::MOVE;
                        ui.animate_keys(
                            &footer,
                            &[
                                Keyframe::offset(0.0, 0.0, m.row),
                                Keyframe::offset(timing.seconds, 0.0, 0.0).curve(timing.curve()),
                            ],
                            &pxui::Keyframes::DEFAULT,
                        );
                    }
                    return;
                }
                let SectionPart::Row(index) = part else {
                    return;
                };
                let entry = entries[index];
                let row = catalog
                    .row_index(entry.song_id)
                    .map(|index| catalog.row(index));
                ui.a11y_name(&cell.handle, queue_title(row));
                let download = player.downloads.step(entry.song_id);
                let mut pressed = None;
                let visual = ui.view_of(
                    "queue-row-content",
                    &(entry.song_id, library, artwork, download, sheet, phone),
                    |ui| {
                        pressed = queue_row(ui, catalog, player, entry, m, false);
                        ui.retain_view_on_resize();
                    },
                );
                ui.set_node_layout(&visual, &Node::row().w(Size::Grow).h_px(m.row));
                if let Some(action) = pressed {
                    if matches!(action, Intent::RemoveQueue(_)) && !reduced {
                        let rect = ui.rect(&cell.handle);
                        let base = ui.rect(&viewport);
                        let bounds = Rect::new(rect.x - base.x, rect.y - base.y, rect.w, rect.h);
                        motion.pending.set(Some(Removal {
                            entry,
                            index,
                            bounds,
                            revision: queue.revision,
                            cursor,
                        }));
                    }
                    *intent = Some(action);
                }
                let slide = if removed.is_some_and(|gone| index >= gone) {
                    1
                } else {
                    shift
                };
                if slide != 0 {
                    use pxui::ui::Keyframe;
                    let fresh = (index as i64 + slide) < 0;
                    let timing = if fresh {
                        crate::motion::ENTER
                    } else {
                        crate::motion::MOVE
                    };
                    let offset = if fresh {
                        6.0
                    } else {
                        slide.clamp(-9, 9) as f32 * m.row
                    };
                    let delay = if fresh {
                        crate::motion::beat(index.min(9))
                    } else {
                        0.0
                    };
                    ui.animate_keys(
                        &visual,
                        &[
                            Keyframe::offset(0.0, 0.0, offset),
                            Keyframe::opacity(0.0, if fresh { 0.0 } else { 1.0 }),
                            Keyframe::offset(delay, 0.0, offset).curve(timing.curve()),
                            Keyframe::opacity(delay, if fresh { 0.0 } else { 1.0 })
                                .curve(timing.curve()),
                            Keyframe::offset(delay + timing.seconds, 0.0, 0.0)
                                .curve(timing.curve()),
                            Keyframe::opacity(delay + timing.seconds, 1.0).curve(timing.curve()),
                        ],
                        &pxui::Keyframes::DEFAULT,
                    );
                }
            },
        ));
        if let Some(old) = motion
            .leaving
            .get()
            .filter(|old| old.revision == queue.revision)
        {
            leaving_row(ui, catalog, player, m, old, removed.is_some());
        }
    });
    let list = list.expect("the queue list is built");
    // `to` is the moved row's final index in `entries`' pre-move order: the occurrence after it is old `to + 1` moving down, `to` moving up
    if let Some((from, to)) = list.moved {
        *intent = Some(Intent::MoveQueue {
            occurrence: entries[from].id,
            before: entries
                .get(to + usize::from(to > from))
                .map(|entry| entry.id),
        });
    }
    ui.a11y_name(
        &list.handle,
        if sheet {
            "Full playback queue"
        } else {
            "Up next queue"
        },
    );
}

fn queue_title(row: Option<crate::catalog::Row<'_>>) -> &str {
    row.map_or("Unavailable track", |row| {
        if row.title.is_empty() {
            "Untitled track"
        } else {
            row.title
        }
    })
}

fn queue_row(
    ui: &mut Ui,
    catalog: &Catalog,
    player: &PlayerView<'_>,
    entry: lw_core::queue::Entry,
    m: Metrics,
    leaving: bool,
) -> Option<Intent> {
    let row_index = catalog.row_index(entry.song_id);
    let row = row_index.map(|index| catalog.row(index));
    let title = queue_title(row);
    let artist = row_index
        .and_then(|index| catalog.song_credit_lines.get(index))
        .map(|credit| credit.main_credit())
        .filter(|text| !text.is_empty())
        .or_else(|| row.map(|row| row.artist))
        .unwrap_or("");
    let download = player.downloads.step(entry.song_id);
    let mut pressed = None;
    ui.row(
        Node::row()
            .w(Size::Grow)
            .h_px(m.row)
            .gap(m.gap)
            .align(Align::Center)
            .padding(Edges::ZERO.l(m.lead).r(m.trail))
            .look(PAPER_FILL),
        |ui| {
            // the list's handle: a press lifts the row at once (touch too) and the list reports the move
            let grip_layout = Node::column().w_px(m.grip).h_px(m.row);
            let grip = if leaving {
                ui.node("leaving-grip", grip_layout)
            } else {
                ui.part(pxui::Part::HANDLE, grip_layout)
            };
            ui.a11y_name(&grip, "Reorder queued track");
            // Swift's 18-point LW-drag dots in tertiary ink, centred in the handle
            ui.canvas(&grip, move |paint, rect| {
                let at = Rect::new(
                    rect.x + (rect.w - 18.0) / 2.0,
                    rect.y + (rect.h - 18.0) / 2.0,
                    18.0,
                    18.0,
                );
                crate::icons::drag(paint, at, Rgba::token(TERTIARY));
            });
            let art = container(
                ui,
                "queue-art",
                Axis::Stack,
                Size::Px(m.art),
                Size::Px(m.art),
                &PANEL_FILL,
            );
            paint_artwork(ui, &art, row, m.art, player.artwork);
            ui.a11y_name(&art, "Track artwork");
            // the title over the artist, centred down the row (the metrics are the device's, so the style is built here)
            let play = pxui::Button::DEFAULT
                .variant(variant::ROW)
                .size(Size::Grow, Size::Grow)
                .axis(Axis::Column)
                .gap(0.0)
                .pad(
                    Edges::ZERO
                        .l(10.0 - m.gap)
                        .t((m.row - m.title_line - m.artist_line) / 2.0),
                )
                .look(&BARE)
                .label(
                    line_style(m.title as f32)
                        .grow()
                        .h_px(m.title_line)
                        .color(INK),
                )
                .detail(artist)
                .detail_label(
                    line_style(m.artist as f32)
                        .grow()
                        .h_px(m.artist_line)
                        .color(SECONDARY),
                );
            if ui.button("play-queued", title, &play).clicked {
                pressed = Some(Intent::PlayQueue(entry.id));
            }
            if let Some(row) = row.filter(crate::catalog::Row::marked) {
                ui.column(
                    Node::column()
                        .w_px(10.0 + 2.0 * m.glyph)
                        .h_px(10.0)
                        .padding(Edges::ZERO.l(m.glyph).r(m.glyph)),
                    |ui| super::songs::row::availability(ui, row, download, true),
                );
            }
            if ui
                .icon_button(
                    "remove-queued",
                    icon_sized(Icon::Clear, 16.0),
                    "Remove from queue",
                    &icon_key(m.remove, m.row).look(&DIM_LOOKS),
                )
                .clicked
            {
                pressed = Some(Intent::RemoveQueue(entry.id));
            }
        },
    );
    pressed
}

fn leaving_row(
    ui: &mut Ui,
    catalog: &Catalog,
    player: &PlayerView<'_>,
    m: Metrics,
    old: Removal,
    begin: bool,
) {
    use pxui::ui::Keyframe;
    let view = ui.view_of("removed-queue-row", &(old.entry.id, old.revision), |ui| {
        queue_row(ui, catalog, player, old.entry, m, true);
    });
    let Rect { x, y, w, h } = old.bounds;
    ui.set_node_layout(&view, &Node::row().w_px(w).h_px(h).at(x, y));
    let _ = ui.paint_only_view(&view);
    if begin {
        let timing = crate::motion::SHORT;
        let mut keys = [Keyframe::offset(0.0, 0.0, 0.0).curve(timing.curve()); 8];
        keys[7] = Keyframe::offset(timing.seconds, -24.0, 0.0).curve(timing.curve());
        for (frame, time) in keys[1..7]
            .iter_mut()
            .zip([0.0, 0.015, 0.03, 0.045, 0.06, 0.09])
        {
            let opacity = 1.0 - (timing.progress(time, 0.0) / 0.7).min(1.0);
            *frame = Keyframe::opacity(time, opacity);
        }
        ui.animate_keys(&view, &keys, &pxui::Keyframes::DEFAULT);
    }
}
