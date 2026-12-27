//! Compact song lists (Library Songs, album/artist/list pages, Find): 56 pt rows with
//! the title above credits, availability and duration, a "…" menu, UIKit-style
//! two-sided swipe actions (Play next / Add to queue, or Remove inside a list) and the A-Z index rail. Every string is borrowed from the catalog or static.
use super::*;
use crate::browse::Sort;
use crate::catalog::Collection;
use pxui::SwipeActions;

mod song;
pub(in crate::shell) use song::phone_availability;

const ROW: f32 = 56.0;
/// Width of the revealed strip on either side; a full swipe of `SWIPE_FULL` commits it.
const SWIPE_ACTION: f32 = 76.0;
const SWIPE_FULL: f32 = 88.0;
/// A row while selecting: no gesture.
const SELECTING_ROW: GestureOpts = GestureOpts::DEFAULT;
/// A row outside selection: long press and swipe actions on both sides.
const SWIPE_ROW: GestureOpts = GestureOpts::DEFAULT.long_press().swipe_actions(
    SwipeActions::DEFAULT
        .leading(SWIPE_ACTION)
        .trailing(SWIPE_ACTION)
        .full(SWIPE_FULL),
);

#[derive(Clone, Copy)]
pub(in crate::shell) struct SwipeRelease {
    key: (u64, i64),
    began: f64,
    target: f32,
    plate: f32,
    glide: crate::motion::Glide,
}

/// PXUI owns the finger and decides which action opens. The shell sets the release's visual curve.
fn swipe_position(
    ui: &mut Ui,
    state: &ShellState,
    key: (u64, i64),
    g: pxui::GestureState,
) -> (f32, f32) {
    use crate::motion::{Glide, SHORT};
    if g.swiping {
        state.swipe_release.set(None);
        return (g.swipe, g.swipe.abs());
    }
    let target = if g.swipe_open_leading {
        SWIPE_ACTION
    } else if g.swipe_open_trailing {
        -SWIPE_ACTION
    } else {
        0.0
    };
    let previous = state
        .swipe_release
        .get()
        .filter(|release| release.key == key);
    if ui.tokens().reduced_motion {
        if previous.is_some() {
            state.swipe_release.set(None);
        }
        return (target, target.abs());
    }
    if previous.is_none() && g.swipe == target {
        return (target, target.abs());
    }
    let now = ui.now();
    let release = match previous {
        Some(old) if old.target == target => old,
        _ => SwipeRelease {
            key,
            began: now,
            target,
            plate: previous.map_or(g.swipe.abs(), |r| r.plate),
            glide: Glide::new(
                SHORT,
                previous.map_or(g.swipe, |r| r.glide.at((now - r.began) as f32).place),
                None,
                target,
            ),
        },
    };
    let age = (now - release.began) as f32;
    if age < release.glide.duration() {
        ui.request_frame();
    }
    state
        .swipe_release
        .set((age < release.glide.duration() || g.swipe != target).then_some(release));
    let plate = if age < release.glide.duration() {
        release.plate
    } else {
        target.abs()
    };
    (release.glide.at(age).place, plate)
}
/// A drag handle or index strip: the touch is held at once.
const HELD_TOUCH: GestureOpts = GestureOpts::DEFAULT.touch_drag();
/// Pull to refresh at the framework's distance.
const PULL: GestureOpts = GestureOpts::DEFAULT.pull_to_refresh();

struct Cx<'a> {
    catalog: &'a Catalog,
    collection: &'a Collection,
    state: &'a ShellState,
    player: &'a PlayerView<'a>,
    width: f32,
    /// The playlist the rows belong to; its swipe removes instead of queueing.
    list: Option<i64>,
    /// Phone Select mode: checkboxes, tap toggles, no swipe or menu.
    selecting: bool,
    /// Album pages number rows by track instead of showing artwork.
    numbered: bool,
}

pub(super) fn songs(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    player: &PlayerView<'_>,
    width: f32,
    intent: &mut Option<Intent>,
) {
    if state.route == Route::Find {
        compact_find(ui, catalog, state, width, intent);
        if !state.selecting {
            let mut shown = false;
            let content = ui.view_of("find-body-motion", &crate::motion::always(), |ui| {
                if state.query.as_str().trim().is_empty() {
                    super::super::find::home(ui, catalog, state, player, None, intent);
                    shown = true;
                } else {
                    shown = super::super::find::discovery_results(
                        ui, catalog, state, player, None, intent,
                    );
                }
            });
            if shown {
                ui.set_node_layout(&content, &Node::column().w(Size::Grow).h(Size::Grow));
                super::super::find::tab_enter(ui, &content, state, 2);
                return;
            }
        }
    }
    if state.page_scroll.waiting_for_projection(ui, catalog, state) {
        return;
    }
    let Some(collection) = state.collection(catalog) else {
        return;
    };
    let detail_page = matches!(state.route, Route::Album(_) | Route::Collection(_));
    if collection.rows.is_empty() && !detail_page {
        // Find's header already says what to type, or that nothing was found
        if state.route != Route::Find {
            empty(ui, "No songs here yet.");
        }
        return;
    }
    let cx = Cx {
        catalog,
        collection,
        state,
        player,
        width,
        list: match &*collection.context {
            lw_core::context::PlaybackContext::Playlist { id, .. } => Some(*id),
            _ => None,
        },
        selecting: state.selecting,
        numbered: matches!(state.route, Route::Album(_)),
    };
    let lead = match state.route {
        Route::Album(_) => album_lead_height(),
        Route::Collection(_) => collection_lead_height(collection.rows.is_empty()),
        _ => 0.0,
    };
    // Swift's Find "Play results" / "Keep results offline" keys close the song list (the list's trailer, one 56 pt row here); past
    // eight songs it lists the first eight over its "Show all N songs" key until that is pressed
    let find_keys = state.route == Route::Find;
    let capped = find_keys && !state.find_all && collection.rows.len() > FIND_FIRST;
    let shown = if capped {
        FIND_FIRST
    } else {
        collection.rows.len()
    };
    // Reset the results with the query while keeping the header's editor and its focus alive.
    let rows = ui.node(
        Key::Id(if find_keys {
            state.query_revision as i64
        } else {
            0
        }),
        Node::stack()
            .w(Size::Grow)
            .h(Size::Grow)
            .flags(if find_keys { Flags::CLIP } else { Flags::NONE }),
    );
    ui.within(&rows, &mut |ui| {
        let reorder = cx.selecting && cx.list.is_some();
        let list = PHONE_SONGS
            .lead(lead)
            .trail(if find_keys { ROW } else { 0.0 } + if capped { SHOW_ALL } else { 0.0 })
            .reorder(reorder)
            // Select mode toggles a row a tap; outside it a tap plays (the list selects nothing)
            .mode(if cx.selecting {
                pxui::SelectMode::Toggle
            } else {
                pxui::SelectMode::None
            })
            .open_on_click(!cx.selecting);
        let entry = crate::motion::Page::new(ui, state.entry_revision).from(state.entry_side);
        let mut song_rows = state.song_rows.borrow_mut();
        // a kept row shows what these hold (U2b.4.13, as the desktop list); a swiped row follows its gesture, so it rebuilds every frame
        song_rows.revision = Some(crate::hash((
            (
                state.revision,
                std::sync::Arc::as_ptr(&catalog.library) as usize,
                collection.rows.as_ptr() as usize,
            ),
            (
                player.current_id,
                player.playing,
                player.artwork.map_or(0, crate::artwork::Images::revision),
                player.downloads,
            ),
            (cx.selecting, cx.list, cx.numbered, width.to_bits()),
        )));
        super::super::songs::mark_live(state, &mut song_rows);
        let r = ui.selection_list(
            "songs",
            shown,
            &|i| collection.row_keys[i],
            &mut song_rows,
            &list,
            &mut |ui, part, cell| match part {
                SectionPart::Leading => match state.route {
                    Route::Album(_) => album_lead(ui, &cx, intent),
                    Route::Collection(_) => collection_lead(ui, &cx, intent),
                    _ => {}
                },
                SectionPart::Trailing if find_keys => {
                    if capped {
                        show_all(ui, &collection.count, intent);
                    }
                    find_result_keys(ui, catalog, state, intent);
                }
                SectionPart::Header | SectionPart::Trailing => {}
                SectionPart::Row(index) => row(ui, &cx, index, (&cell, &entry), intent),
            },
        );
        drop(song_rows);
        if let Some(i) = r.selected
            && intent.is_none()
        {
            // a change that leaves no row marked (Escape) is the app's Clear
            let none = !state
                .song_rows
                .borrow()
                .rows
                .iter()
                .any(|f| f & pxui::ListState::SELECTED != 0);
            *intent = Some(if none {
                Intent::Select(Selection::Clear)
            } else {
                Intent::Selected(i)
            });
        }
        if let Some(i) = r.activated
            && intent.is_none()
        {
            match state.open_swipe.get() {
                // a tap on a row whose swipe actions show closes them
                Some((open, row)) if open == i => ui.close_swipe(&row),
                _ => {
                    *intent = Some(if state.marked_count() > 1 {
                        Intent::PlaySelection
                    } else {
                        Intent::PlayRow(i)
                    })
                }
            }
        }
        if let Some((from, to)) = r.moved {
            *intent = Some(Intent::MoveListRow { from, to });
        }
        let list = r.handle;
        state.page_scroll.mount(ui, list);
        // the window's default key target: Return plays the keyboard's row; Command-A and Escape mark in Select mode only
        if !find_keys || cx.selecting {
            ui.focus_default(&list);
        }
        refresh(ui, &list, state, intent);
        if rail_shown(state) && state.open_swipe.get().is_none() {
            ui.id("rail", |ui| {
                rail(
                    ui,
                    &list,
                    (&collection.letters, &collection.starts),
                    (ROW, collection.rows.len()),
                )
            });
        }
    });
    // Swift's compact Songs is always title-sorted; the worker projects it.
    if state.route == Route::Songs && state.sort == Sort::Original && intent.is_none() {
        *intent = Some(Intent::SortBy(Some((Sort::AlphabeticalTitle, true))));
    }
}

/// The phone songs list (`localwave-row` / `PHONE_ROW`): 56-point rows, the overlay scrollbar, no frame.
const OPEN_MORE: States = States::of(PANEL_FILL.text(Rgba::token(SECONDARY)));
const PHONE_SONGS: pxui::SelectionList = pxui::SelectionList::DEFAULT
    .row_h(ROW)
    .overlay_scrollbar()
    .variant(variant::PHONE_ROW)
    .bare();

/// Row `index`'s content in its list row (`cell`, the body's stack on paper, the selected fill while marked): the swipe gestures on
/// the row, its content offset by the swipe over the revealed action, the mark, artwork or track number, labels, state glyph,
/// duration and "…" (the grip in a list's Select mode).
fn row(
    ui: &mut Ui,
    cx: &Cx<'_>,
    index: usize,
    (cell, entry): (&pxui::CellState, &crate::motion::Page),
    intent: &mut Option<Intent>,
) {
    let Cx {
        catalog,
        collection,
        state,
        player,
        width,
        selecting,
        numbered,
        ..
    } = *cx;
    let row = catalog.row(collection.rows[index]);
    let node = cell.handle;
    let menu_open = state
        .song_menu
        .is_some_and(|(at, song, key, _)| at == index && song == row.id && key == collection.key);
    ui.a11y_name(&node, row.title);
    // Touch only: a mouse never starts a gesture, so desktop rows read rest.
    let g = ui.gesture(&node, &if selecting { SELECTING_ROW } else { SWIPE_ROW });
    let (swipe, plate) = if selecting {
        (0.0, 0.0)
    } else {
        swipe_position(ui, state, (collection.key, collection.row_keys[index]), g)
    };
    let right = if selecting {
        if cx.list.is_some() { 0.0 } else { 16.0 }
    } else if rail_shown(state) {
        RAIL_GUTTER
    } else {
        6.0
    };
    let mut content = Node::row()
        .w(Size::Grow)
        .h(Size::Grow)
        .gap(12.0)
        .align(Align::Center)
        .padding(Edges::ZERO.l(16.0).r(right));
    if swipe != 0.0 {
        // `swipe` is the row's own x offset; LocalWave never mirrors, so positive reveals the leading side.
        content = content
            .w(Size::Px(width))
            .h(Size::Px(ROW))
            .at(swipe, 0.0)
            .look(PAPER_FILL);
    }
    let mut more = false;
    let mut credit = None;
    let mut build = |ui: &mut Ui| {
        ui.id("song", |ui| {
            ui.row(content, |ui| {
                if selecting {
                    let mark = ui.view_of("selection-mark", &crate::motion::always(), |ui| {
                        ui.checkbox("mark", row.title, cell.selected, &MARK);
                    });
                    ui.set_node_layout(&mark, &Node::row().w_px(20.0).h_px(20.0));
                    select_motion(ui, state, &mark, true);
                }
                if numbered {
                    // the track number, else the row's place: both prepared on the worker (`track_label`, the song table's numbers)
                    let place = collection
                        .song_table
                        .as_ref()
                        .map_or("", |table| table.number_label(index));
                    let number = crate::song_text::body_value(
                        &row,
                        crate::catalog::SongColumn::Number,
                        true,
                        place,
                    );
                    let track = ui.view_of("track", &crate::motion::always(), |ui| {
                        ui.row(
                            Node::row().w_px(22.0).h_px(18.2).justify(Justify::End),
                            |ui| {
                                ui.label(number, MONO_13.color(SECONDARY));
                            },
                        );
                    });
                    ui.set_node_layout(&track, &Node::row().w_px(22.0).h_px(18.2));
                    select_motion(ui, state, &track, false);
                } else {
                    let art = ui.view_of("song-art", &crate::motion::always(), |ui| {
                        artwork(ui, catalog, player, Some(collection.rows[index]), 40.0);
                    });
                    ui.set_node_layout(&art, &Node::row().w_px(40.0).h_px(40.0));
                    select_motion(ui, state, &art, false);
                }
                let labels = ui.view_of("labels", &crate::motion::always(), |ui| {
                    song::labels(ui, cx, index, right, &mut credit);
                });
                ui.set_node_layout(&labels, &Node::column().w(Size::Grow).h(Size::Fit));
                select_motion(ui, state, &labels, false);
                if selecting {
                    song::phone_availability(ui, row, player.downloads.step(row.id));
                    if cx.list.is_some() {
                        reorder_grip(ui);
                    } else {
                        ui.label(row.duration, MONO_DIM);
                    }
                    return;
                }
                // a blank where a blocked row's actions key was
                if row.blocked {
                    ui.node("actions", Node::row().w_px(44.0).h_px(44.0));
                } else {
                    more = ui
                        .icon_button(
                            "actions",
                            icon_sized(Icon::More, 18.0),
                            row.actions_label,
                            &MORE.look(if menu_open {
                                &OPEN_MORE
                            } else {
                                &ICON_DIM_LOOKS
                            }),
                        )
                        .clicked;
                }
            });
        });
    };
    if row.blocked {
        // Swift fades the whole blocked row to 0.45; a view's opacity fades its subtree. Its key holds what the row shows.
        let key = (
            row.id,
            player.current_id,
            player.playing,
            player.artwork.map_or(0, crate::artwork::Images::revision),
            width.to_bits(),
            selecting,
            numbered,
            swipe.to_bits(),
        );
        let faded = ui.view_of("blocked", &key, &mut build);
        ui.set_view(&faded, &pxui::ViewTransform::DEFAULT.opacity(0.45));
    } else {
        // a page's rows feather in; each gives under a press until a swipe takes it
        let held = cell.held && swipe == 0.0 && !selecting;
        let revision = crate::motion::always();
        let view = ui.view_of("row", &revision, |ui| {
            ui.press_scale(held, PRESSED, &mut build)
        });
        let carried = numbered
            && state.library_tow.follow(
                state.route,
                crate::shell::library_tow::Follower::Row(index),
                &view,
            );
        if !carried && !state.restoring_library_page() {
            entry.row(ui, &view, index.min(15));
        }
    }
    // Stop the ruler before the overlay's A–Z rail.
    if index > 0 {
        let end = if !selecting && rail_shown(state) {
            40.0
        } else {
            0.0
        };
        ui.canvas_over(&node, move |paint, rect| {
            paint.fill(
                Rect::new(rect.x + 16.0, rect.y, (rect.w - 16.0 - end).max(0.0), 1.0),
                Fill::new(Rgba::token(LINE)).fractional(),
            )
        });
    }
    let active = g.swiping || g.swipe_open || swipe != 0.0;
    // a row off rest (swiping, open or settling) rebuilds every frame until it is back: its last settling frame resets `open_swipe`
    if active
        || swipe != 0.0
        || g.swipe != 0.0
        || state
            .open_swipe
            .get()
            .is_some_and(|(open, _)| open == index)
    {
        state.song_live.borrow_mut().1.push(index);
    }
    #[cfg(test)]
    super::tests::ROW_BUILDS.set(super::tests::ROW_BUILDS.get() + 1);
    match state.open_swipe.get() {
        Some((open, other)) if active && open != index => {
            ui.close_swipe(&other);
            state.open_swipe.set(Some((index, node)));
        }
        Some((open, _)) if open == index && active => {
            state.open_swipe.set(Some((index, node)));
        }
        Some((open, _)) if open == index && g.swipe == 0.0 => state.open_swipe.set(None),
        None if active => state.open_swipe.set(Some((index, node))),
        _ => {}
    }
    if g.highlighted || menu_open {
        ui.style(
            &node,
            &pxui::theme::States::of(SELECTED_FILL),
            State::default(),
        );
    }
    if g.swipe != 0.0 && (more || credit.is_some()) {
        ui.close_swipe(&node);
    } else if credit.is_some() {
        *intent = credit;
    } else if more {
        let rect = ui.rect(&node);
        *intent = Some(Intent::SongMenu(
            index,
            row.id,
            collection.key,
            (rect.x + rect.w - 44.0, rect.y),
        ));
    }
    let leading = swipe > 0.0;
    let (key, label, icon, trailing) = match cx.list {
        Some(list) => (
            "remove",
            "Remove",
            Icon::Clear,
            Intent::RemoveFromList { song: row.id, list },
        ),
        None => (
            "add-to-queue",
            "Add to queue",
            Icon::Queue,
            Intent::AppendSong(row.id),
        ),
    };
    let (key, label, icon, action) = if leading {
        (
            "play-next",
            "Play next",
            Icon::Next,
            Intent::PlayNext(row.id),
        )
    } else {
        (key, label, icon, trailing)
    };
    if swipe != 0.0 {
        ui.id("swipe-actions", |ui| {
            ui.row(
                Node::row()
                    .w(Size::Grow)
                    .h(Size::Grow)
                    .justify(if leading {
                        Justify::Start
                    } else {
                        Justify::End
                    })
                    .z(-1),
                |ui| {
                    // The row slides back over the plate that was showing at lift.
                    let style = match (plate >= SWIPE_FULL, !leading && cx.list.is_some()) {
                        (false, false) => SWIPE,
                        (false, true) => SWIPE.danger(),
                        (true, false) => SWIPE
                            .look(&PLAY_PRIMARY_LOOKS)
                            .label(SWIPE_LABEL.color(PAPER)),
                        (true, true) => SWIPE.look(&REMOVE_ARMED).label(SWIPE_LABEL.color(PAPER)),
                    }
                    .icon(icon_drawing(icon));
                    if ui
                        .button(
                            key,
                            label,
                            &style.size(Size::Px(plate.max(SWIPE_ACTION)), Size::Grow),
                        )
                        .clicked
                    {
                        *intent = Some(action);
                        ui.close_swipe(&node);
                    }
                },
            );
        });
    }
    // A full swipe lasts one frame; the row settles closed on its own.
    if intent.is_none() && (g.swipe_commit_leading || g.swipe_commit_trailing) {
        *intent = Some(if g.swipe_commit_leading {
            Intent::PlayNext(row.id)
        } else {
            trailing
        });
    }
    if g.long_pressed && intent.is_none() {
        let rect = ui.rect(&node);
        *intent = Some(Intent::SongMenu(
            index,
            row.id,
            collection.key,
            (rect.x + rect.w * 0.5 - 100.0, rect.y + rect.h),
        ));
    }
}

/// Swift's edit-mode drag handle: the list's handle (a press lifts the row at once, touch too; the list reports the move, and each
/// row offers Move up and Move down to assistive technology).
fn reorder_grip(ui: &mut Ui) {
    let grip = ui.part(pxui::Part::HANDLE, Node::column().w_px(44.0).h_px(56.0));
    ui.a11y_name(&grip, "Reorder track");
    ui.canvas(&grip, move |paint, rect| {
        for y in [-5.0, 0.0, 5.0] {
            paint.fill(
                Rect::new(rect.x + 13.0, rect.y + rect.h * 0.5 + y - 1.0, 18.0, 2.0),
                Fill::new(Rgba::token(SECONDARY)),
            );
        }
    });
}

const SWIPE_LABEL: Label = TEXT_11.line_height(14.0).h_px(14.0);
const SWIPE: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::KEY)
    .axis(Axis::Column)
    .icon_size(18.0)
    .gap(2.0)
    .centered()
    .label(SWIPE_LABEL.color(INK))
    .look(&PLAY_KEY_LOOKS);
const REMOVE_ARMED: pxui::theme::States = pxui::theme::States::of(
    Look::NONE
        .fill(Rgba::token(DANGER))
        .text(Rgba::token(PAPER)),
);

/// Swift's LWMenuButton: a secondary "…" in a 44 pt target.
pub(in crate::shell) const MORE: pxui::IconButton = ICON_44.look(&ICON_DIM_LOOKS);

/// `refreshing` holds from release until `end_refresh`, so its first frame starts the load; it can
/// read once more after the end, which `refresh_ending` keeps from starting another.
fn refresh(ui: &mut Ui, list: &Handle, state: &ShellState, intent: &mut Option<Intent>) {
    let pull = ui.gesture(list, &PULL);
    if !pull.refreshing {
        state.refresh_ending.set(false);
        state.refresh_wait.set(None);
    } else if let Some((epoch, since)) = state.refresh_wait.get() {
        // Ends on the next catalog delivery; the deadline keeps a refresh that changed nothing from holding.
        if epoch != state.refresh_epoch || ui.now() - since > 5.0 {
            ui.end_refresh(list);
            state.refresh_wait.set(None);
            state.refresh_ending.set(true);
        } else {
            ui.repaint_after((5.0 - (ui.now() - since)).max(0.0));
        }
    } else if !state.refresh_ending.get() {
        state
            .refresh_wait
            .set(Some((state.refresh_epoch, ui.now())));
        if intent.is_none() {
            *intent = Some(Intent::RefreshLibrary);
        }
    }
}

/// Scroll so `target` starts the viewport (reveal only scrolls the minimum, so aim at the row that
/// ends it when moving down).
fn jump(ui: &mut Ui, list: &Handle, target: usize, count: usize, row_height: f32) {
    let visible = ((ui.rect(list).h / row_height) as usize).max(1);
    let top = (ui.scroll(list).painted / row_height) as usize;
    ui.reveal(
        list,
        if target < top {
            target
        } else {
            (target + visible - 1).min(count - 1)
        },
    );
}

/// A press or drag over a letter jumps to the first row in that section.
/// Keep the rail inside the song viewport, below the library modes.
pub(super) fn rail(
    ui: &mut Ui,
    list: &Handle,
    (letters, starts): (&[&str], &[usize]),
    (row_height, count): (f32, usize),
) {
    ui.row(
        Node::row()
            .w(Size::Grow)
            .h(Size::Grow)
            .pad_y(4.0)
            .flags(Flags::CLIP)
            .align(Align::Center)
            .justify(Justify::End),
        |ui| {
            let index = ui.section_index("index", letters, &RAIL);
            // A finger on the rail is a held press-and-drag, not a scroll or a row swipe underneath.
            ui.gesture(&index.response.handle, &HELD_TOUCH);
            if let Some(letter) = index.chosen {
                jump(ui, list, starts[letter], count, row_height);
            }
        },
    );
}
const RAIL: pxui::SectionIndex = pxui::SectionIndex::DEFAULT.name("Section index");
/// The A-Z index (28 points) and its 8-point inset from the right edge: rows end before it.
pub(super) const RAIL_GUTTER: f32 = 36.0;
/// The songs list shows its A-Z index only in title order, A first.
fn rail_shown(state: &ShellState) -> bool {
    state.route == Route::Songs
        && matches!(state.sort, Sort::Title | Sort::AlphabeticalTitle)
        && state.ascending
}

const BACK_ROW: f32 = 54.0;
const TITLE_BLOCK: f32 = 33.6 + 4.0 + 18.2;
const PLAY_BAR: f32 = 52.0;

/// A 44-point Back key with an 18-point chevron and the parent's name.
pub(in crate::shell) const BACK_KEY: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::ROW)
    .size(Size::Fit, Size::Px(44.0))
    .align(Justify::Start)
    .pad(Edges::ZERO.l(10.0).r(12.0))
    .gap(4.0)
    .icon(icon_drawing(Icon::Back))
    .icon_size(18.0)
    .label(LEAD_DIM)
    .look(&DIM_LOOKS)
    .name("Back");
/// Swift's detail back row: chevron and the parent's name, 44 pt tall.
pub(super) fn back_row(
    ui: &mut Ui,
    label: &str,
    intent: &mut Option<Intent>,
    extras: &mut dyn FnMut(&mut Ui, &mut Option<Intent>),
) {
    ui.id("back-row", |ui| {
        ui.row(
            Node::row()
                .w(Size::Grow)
                .h_px(BACK_ROW)
                .align(Align::Center)
                .padding(Edges::ZERO.t(10.0).r(6.0)),
            |ui| {
                if ui.button("back", label, &BACK_KEY).clicked {
                    *intent = Some(Intent::Back);
                }
                extras(ui, intent);
            },
        );
    });
}

/// Name (32 pt) over a 13 pt summary.
fn titles(ui: &mut Ui, title: &str, summary: &str) {
    ui.column(
        Node::column().w(Size::Grow).h_px(TITLE_BLOCK).pad_x(16.0),
        |ui| {
            ui.label(title, PAGE_TITLE);
            spacer(ui, "gap", 4.0);
            ui.label(summary, SUMMARY);
        },
    );
}

/// The songs Find lists before its "Show all" key.
const FIND_FIRST: usize = 8;
/// Swift's "Show all N songs" key: 8 points down, 56 high on the panel, 16 in at each side.
const SHOW_ALL: f32 = 8.0 + 56.0;
const SHOW_ALL_KEY: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::KEY)
    .size(Size::Grow, Size::Px(56.0))
    .centered()
    .label(TEXT_15.color(INK))
    .look(&PANEL_LOOKS)
    .name("Show all songs");
fn show_all(ui: &mut Ui, count: &str, intent: &mut Option<Intent>) {
    ui.row(
        Node::row()
            .w(Size::Grow)
            .h_px(SHOW_ALL)
            .padding(Edges::ZERO.l(16.0).r(16.0).t(8.0)),
        |ui| {
            // the count is worker-prepared; the words around it are fixed: one label per part, no formatting a frame
            ui.id("show-all", |ui| {
                if ui
                    .button_content("show-all", &SHOW_ALL_KEY, |ui, _| {
                        ui.row(Node::row().w(Size::Fit).h(Size::Fit).gap(4.0), |ui| {
                            ui.label("Show all", TEXT_15.color(INK).role(Role::Unknown));
                            ui.label(count, TEXT_15.color(INK).role(Role::Unknown));
                            ui.label("songs", TEXT_15.color(INK).role(Role::Unknown));
                        });
                    })
                    .clicked
                {
                    *intent = Some(Intent::FindShowAll);
                }
            });
        },
    );
}

fn find_result_keys(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    intent: &mut Option<Intent>,
) {
    let kept = state
        .find_view(catalog)
        .and_then(|view| view.find.as_ref())
        .is_some_and(|find| find.pinned);
    ui.row(
        Node::row()
            .w(Size::Grow)
            .h_px(ROW)
            .gap(8.0)
            .padding(Edges::ZERO.l(16.0).r(16.0).t(2.0)),
        |ui| {
            if ui
                .button(
                    "play-results",
                    "Play results",
                    &PLAY_KEY.icon(icon_drawing(Icon::Play)),
                )
                .clicked
            {
                *intent = Some(Intent::PlayRow(0));
            }
            let (label, icon) = if kept {
                ("Kept offline", Icon::Check)
            } else {
                ("Keep results offline", Icon::Down)
            };
            if ui
                .button(
                    "keep-results-offline",
                    label,
                    &PLAY_KEY.icon(icon_drawing(icon)).selected(kept),
                )
                .clicked
            {
                *intent = Some(Intent::TogglePins);
            }
        },
    );
}

/// Play and Shuffle keys.
pub(in crate::shell) fn play_keys(
    ui: &mut Ui,
    offline: Option<Offline>,
    enabled: bool,
    intent: &mut Option<Intent>,
) {
    ui.row(
        Node::row()
            .w(Size::Grow)
            .h_px(PLAY_BAR)
            .gap(8.0)
            .pad_x(16.0),
        |ui| {
            if ui
                .button(
                    "play",
                    "Play",
                    &PLAY_PRIMARY
                        .icon(icon_drawing(Icon::Play))
                        .icon_size(18.0)
                        .gap(6.0)
                        .disabled(!enabled),
                )
                .clicked
            {
                *intent = Some(Intent::PlayRow(0));
            }
            if ui
                .button(
                    "shuffle",
                    "Shuffle",
                    &PLAY_KEY
                        .icon(icon_drawing(Icon::Shuffle))
                        .icon_size(18.0)
                        .gap(6.0)
                        .disabled(!enabled),
                )
                .clicked
            {
                *intent = Some(Intent::ShuffleCollection);
            }
            if let Some(offline) = offline
                && offline_key(ui, offline, enabled, PLAY_KEY.gap(6.0))
            {
                *intent = Some(Intent::Page(crate::PageAction::KeepOffline));
            }
        },
    );
}

/// Swift's third play key on albums only (its list page has Play and Shuffle).
fn offline_state(cx: &Cx<'_>) -> Option<Offline> {
    matches!(
        &*cx.collection.context,
        lw_core::context::PlaybackContext::Album { .. }
    )
    .then(|| detail::keep_status(cx.state, cx.catalog, cx.collection, &cx.player.downloads))
}
/// How far keeping a page's songs offline has come.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::shell) enum Offline {
    No,
    /// The share of the songs that is on this device, 0..=1.
    Downloading(f32),
    Kept,
}
impl Offline {
    pub(in crate::shell) fn of(
        catalog: &Catalog,
        collection: &crate::catalog::Collection,
        downloads: &crate::Downloads,
    ) -> Self {
        Self::of_rows(catalog, &collection.rows, downloads)
    }
    pub(in crate::shell) fn of_rows(
        catalog: &Catalog,
        rows: &[usize],
        downloads: &crate::Downloads,
    ) -> Self {
        let (mut waiting, mut steps) = (false, 0);
        for &row in rows {
            let row = catalog.row(row);
            if !row.pinned {
                return Self::No;
            }
            let pending = row.state == lw_core::FileState::CopyPending;
            waiting |= pending;
            steps += usize::from(if pending {
                downloads.step(row.id).unwrap_or(0)
            } else {
                crate::Downloads::STEPS
            });
        }
        match rows.len() * usize::from(crate::Downloads::STEPS) {
            0 => Self::No,
            all if waiting => Self::Downloading(steps as f32 / all as f32),
            _ => Self::Kept,
        }
    }
}
/// The Keep offline key: a bar along its foot fills while the songs download, and it is checked once they are all here.
/// `style` has the page's width for it, which holds the longest word, so the keys beside it keep still as the words change.
pub(in crate::shell) fn offline_key(
    ui: &mut Ui,
    offline: Offline,
    enabled: bool,
    style: pxui::Button<'_>,
) -> bool {
    let (label, icon) = match offline {
        Offline::No => ("Keep offline", Icon::Offline),
        Offline::Downloading(_) => ("Downloading", Icon::Offline),
        Offline::Kept => ("Kept offline", Icon::Check),
    };
    let key = ui.button(
        "keep-offline",
        label,
        &style
            .pad(Edges::ZERO)
            .icon_size(18.0)
            .icon(icon_drawing(icon))
            .selected(offline == Offline::Kept)
            .disabled(!enabled),
    );
    if let Offline::Downloading(share) = offline {
        ui.canvas_over(&key.handle, move |paint, rect| {
            paint.fill(
                Rect::new(rect.x, rect.y + rect.h - 3.0, rect.w * share, 3.0),
                Fill::new(Rgba::token(ColorToken::ACCENT)).fractional(),
            )
        });
    }
    key.clicked
}
/// Swift's playKeyButtons (`localwave-button` / `KEY`): its slot's width, `PLAY_BAR` high, the icon and 15-point label centred 8
/// apart, ink on the panel fill; `PLAY_PRIMARY` paper on ink (Play).
pub(in crate::shell) const PLAY_KEY: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::KEY)
    .size(Size::Grow, Size::Px(PLAY_BAR))
    .gap(8.0)
    .centered()
    .label(TEXT_15)
    .look(&PLAY_KEY_LOOKS);
pub(in crate::shell) const PLAY_PRIMARY: pxui::Button = PLAY_KEY.look(&PLAY_PRIMARY_LOOKS);

/// Select-mode part of a lead's cache key: the marks only matter while selecting.
fn select_revision(state: &ShellState) -> (bool, u64) {
    (
        state.selecting,
        if state.selecting {
            state.selection_revision
        } else {
            0
        },
    )
}

// The shell's rule above the deck is included in the prototype's 64 points.
const BAR: f32 = 63.0;

fn select_motion(ui: &mut Ui, state: &ShellState, child: &Handle, mark: bool) {
    let (_, selecting, began) = state.select_motion.get();
    let elapsed = (ui.now() - began) as f32;
    let timing = crate::motion::SHORT;
    if elapsed >= timing.seconds || ui.tokens().reduced_motion {
        return;
    }
    let epoch = began.to_bits() as i64;
    if ui.state(child, i64::MIN) == epoch {
        return;
    }
    ui.set_state(child, epoch);
    let x = if mark {
        -20.0
    } else if selecting {
        -32.0
    } else {
        32.0
    };
    let keys = [
        Keyframe::offset(0.0, x, 0.0),
        Keyframe::opacity(0.0, 0.0),
        Keyframe::offset(timing.seconds, 0.0, 0.0).curve(timing.curve()),
        Keyframe::opacity(timing.seconds, 1.0).curve(timing.curve()),
    ];
    let only_offset = [keys[0], keys[2]];
    ui.animate_keys(
        child,
        if mark { &keys } else { &only_offset },
        &pxui::Keyframes::DEFAULT.offset(elapsed),
    );
}

/// Back row, or Swift's selection header (Select all, "N selected", Done) in Select mode.
/// Albums and lists add the page "…" menu.
fn nav_row(ui: &mut Ui, cx: &Cx<'_>, intent: &mut Option<Intent>) {
    let Cx {
        collection, state, ..
    } = *cx;
    let playlist = cx.list.is_some();
    if !state.selecting {
        let label = if state.back_route() == Some(Route::Find) {
            state.find_back_label()
        } else {
            "Back"
        };
        back_row(ui, label, intent, &mut |ui, intent| {
            container(
                ui,
                "nav-space",
                Axis::Row,
                Size::Grow,
                Size::Px(1.0),
                &PAPER_FILL,
            );
            // Playlists edit (select and remove); albums and automatic lists select.
            if !collection.rows.is_empty()
                && ui
                    .button("select", if playlist { "Edit" } else { "Select" }, &SELECT)
                    .clicked
            {
                *intent = Some(Intent::SelectMode(true));
            }
            if ui
                .icon_button(
                    "page-actions",
                    icon_sized(Icon::More, 22.0),
                    if matches!(state.route, Route::Album(_)) {
                        "Album actions"
                    } else {
                        "List actions"
                    },
                    &ICON_44.look(&ICON_LOOKS),
                )
                .clicked
            {
                let at = (cx.width - 16.0, BACK_ROW);
                *intent = Some(match state.route {
                    Route::Album(album) => {
                        Intent::Artist(crate::ArtistAction::Menu(crate::Target::Album(album), at))
                    }
                    _ => Intent::PageMenu(at),
                });
            }
        });
        return;
    }
    selection_header(
        ui,
        state.marked_count(),
        collection.rows.len(),
        collection.rows.len(),
        intent,
    );
}

/// Swift's phone Songs and Find reach select mode only through an accessibility action ("Select songs" on its sort button): a
/// 1-point unpainted button named "Select" that assistive technologies press and the page never shows.
pub(in crate::shell) fn select_for_assistive(ui: &mut Ui) -> bool {
    const SELECT: pxui::Button = pxui::Button::DEFAULT.variant(variant::ASSISTIVE);
    ui.button("select", "Select", &SELECT).clicked
}

/// Swift's WaveMobileSelectionHeader: Select all, "N selected", Done. `selectable` rows count toward "all";
/// "Select all" marks `rows` positions.
pub(in crate::shell) fn selection_header(
    ui: &mut Ui,
    selected: usize,
    selectable: usize,
    rows: usize,
    intent: &mut Option<Intent>,
) {
    ui.id("selection-header", |ui| {
        ui.row(
            Node::row()
                .w(Size::Grow)
                .h_px(BACK_ROW)
                .align(Align::Center)
                .padding(Edges::ZERO.t(10.0).l(12.0).r(12.0)),
            |ui| {
                let all = selected > 0 && selected == selectable;
                if ui
                    .button(
                        "select-all",
                        if all { "Deselect all" } else { "Select all" },
                        &if all {
                            WORD.label(TEXT_16.color(SECONDARY))
                        } else {
                            WORD
                        },
                    )
                    .clicked
                {
                    *intent = Some(Intent::Select(if all {
                        Selection::Clear
                    } else {
                        Selection::All(rows)
                    }));
                }
                container(
                    ui,
                    "left-space",
                    Axis::Row,
                    Size::Grow,
                    Size::Px(1.0),
                    &PAPER_FILL,
                );
                let mut buffer = [0u8; 40];
                ui.label(selected_label(&mut buffer, selected), LEAD_INK);
                container(
                    ui,
                    "right-space",
                    Axis::Row,
                    Size::Grow,
                    Size::Px(1.0),
                    &PAPER_FILL,
                );
                if ui.button("done", "Done", &WORD).clicked {
                    *intent = Some(Intent::SelectMode(false));
                }
            },
        );
    });
}

/// "N selected" without a heap allocation.
fn selected_label(buffer: &mut [u8; 40], count: usize) -> &str {
    use std::io::Write;
    let mut rest = &mut buffer[..];
    let _ = write!(rest, "{count} selected");
    let used = 40 - rest.len();
    std::str::from_utf8(&buffer[..used]).unwrap_or("")
}

/// A page's Select or Edit key beside its "…": 15 points, secondary, 10 points either side.
const SELECT: pxui::Button = WORD
    .pad(Edges::ZERO.l(10.0).r(10.0))
    .label(LEAD_DIM)
    .look(&DIM_LOOKS);
/// Swift's 44 pt text button (Select, Done, Select all at 16 pt, `localwave-button` / `ROW`): as wide as its word plus 4 points
/// either side, ink.
pub(in crate::shell) const WORD: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::ROW)
    .size(Size::Fit, Size::Px(44.0))
    .centered()
    .pad(Edges::ZERO.l(4.0).r(4.0))
    .label(TEXT_16.color(INK));

/// Swift's 20 pt selection mark (`localwave-chip` / `MARK`): a passive checkbox, the row carries the action.
pub(in crate::shell) const MARK: pxui::Checkbox = pxui::Checkbox::DEFAULT
    .size(20.0)
    .passive(true)
    .variant(variant::MARK);

/// A selection deck key (`localwave-button` / `KEY`, its icon over its 12-point label): ink on the key plate, tertiary while
/// disabled; `DECK_REMOVE` destructive (`Button::danger`: the danger colour).
const DECK: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::KEY)
    .size(Size::Grow, Size::Grow)
    .axis(Axis::Column)
    .icon_size(20.0)
    .gap(3.0)
    .centered()
    .label(TEXT_12.line_height(16.0).h_px(16.0))
    .look(&DECK_LOOKS);
const DECK_REMOVE: pxui::Button = DECK.danger();
/// The selection deck: Play next, Add to list, Offline, then Queue (Remove inside a list). Returns the pressed
/// key ("play-next", "add-to-list", "offline", "queue" or "remove") and the key's rectangle.
fn deck(ui: &mut Ui, enabled: bool, remove: bool) -> Option<(&'static str, pxui::geom::Rect)> {
    let mut pressed = None;
    ui.column(
        Node::column().w(Size::Grow).h_px(BAR).justify(Justify::End),
        |ui| {
            let deck = ui.node(
                "selection-bar",
                Node::row()
                    .w(Size::Grow)
                    .h_px(BAR)
                    .gap(2.0)
                    .padding(Edges::ZERO.l(2.0).r(2.0).t(2.0))
                    .look(SELECTED_FILL),
            );
            ui.set_role(&deck, Role::Group, pxui::A11yStates::NONE);
            ui.a11y_name(&deck, "Selection actions");
            ui.within(&deck, &mut |ui| {
                for (key, label, glyph) in [
                    ("play-next", "Play next", Icon::Next),
                    ("add-to-list", "Add to list", Icon::Add),
                    ("offline", "Offline", Icon::Offline),
                    (
                        if remove { "remove" } else { "queue" },
                        if remove { "Remove" } else { "Queue" },
                        if remove { Icon::Clear } else { Icon::Queue },
                    ),
                ] {
                    let style = if key == "remove" { DECK_REMOVE } else { DECK };
                    let r = ui.button(
                        key,
                        label,
                        &style.icon(icon_drawing(glyph)).disabled(!enabled),
                    );
                    if r.clicked {
                        pressed = Some((key, ui.rect(&r.handle)));
                    }
                }
            });
        },
    );
    pressed
}

pub(super) fn selection_bar(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    intent: &mut Option<Intent>,
) {
    if state.route == Route::Files {
        if let Some((key, rect)) = deck(ui, state.folder_counts.get().1 > 0, false) {
            *intent = Some(match key {
                "play-next" => Intent::Page(crate::PageAction::PlayNext),
                "add-to-list" => Intent::PageListChoices((rect.x, rect.y)),
                "offline" => Intent::Page(crate::PageAction::KeepOffline),
                _ => Intent::Page(crate::PageAction::AddToQueue),
            });
        }
        return;
    }
    let Some(collection) = state.collection(catalog) else {
        return;
    };
    let first = state
        .first_marked()
        .and_then(|index| collection.ids.get(index).map(|&id| (index, id)));
    let remove = match &*collection.context {
        lw_core::context::PlaybackContext::Playlist { id, .. } => Some(*id),
        _ => None,
    };
    if let Some((key, rect)) = deck(ui, first.is_some(), remove.is_some()) {
        let (index, id) = first.unwrap_or_default();
        *intent = Some(match key {
            "play-next" => Intent::PlayNext(id),
            "add-to-list" => {
                let at = songs::lists_over(ui, catalog, (rect.x, rect.y), remove);
                Intent::SelectionLists(index, id, collection.key, at)
            }
            "offline" => Intent::KeepOffline(id),
            "remove" => Intent::RemoveFromList {
                song: id,
                list: remove.unwrap_or_default(),
            },
            _ => Intent::AppendSong(id),
        });
    }
}

/// Compact album page lead-in (Swift's compact albumDetail): back, 4 points down the 152 pt artwork beside title, artist,
/// summary and format, bottom-aligned, then Play/Shuffle 16 points around.
const ALBUM_ART: f32 = 152.0;
fn album_lead_height() -> f32 {
    BACK_ROW + 4.0 + ALBUM_ART + 16.0 + PLAY_BAR + 16.0
}
fn album_lead(ui: &mut Ui, cx: &Cx<'_>, intent: &mut Option<Intent>) {
    use library_tow::Follower::Note;

    let Cx {
        catalog,
        collection,
        state,
        player,
        width,
        ..
    } = *cx;
    let revision = crate::hash((
        state.revision,
        std::sync::Arc::as_ptr(&catalog.library) as usize,
        width.to_bits(),
        player.artwork.map_or(0, crate::artwork::Images::revision),
        player.downloads,
        select_revision(state),
        state.album_keep.get().map(|press| press.until.to_bits()),
        state.library_tow.floating_album_keys(ui, state.route),
    ));
    ui.id("album-lead", |ui| {
        ui.column(Node::column().h_px(album_lead_height()), |ui| {
            ui.view_of("album-lead", &revision, |ui| {
                let column = container(
                    ui,
                    "lead",
                    Axis::Column,
                    Size::Grow,
                    Size::Grow,
                    &PAPER_FILL,
                );
                ui.within(&column, &mut |ui| {
                    nav_row(ui, cx, intent);
                    spacer(ui, "art-gap", 4.0);
                    ui.row(
                        Node::row()
                            .w(Size::Grow)
                            .h_px(ALBUM_ART)
                            .gap(16.0)
                            .pad_x(16.0),
                        |ui| {
                            let place = Node::stack().w_px(ALBUM_ART).h_px(ALBUM_ART);
                            let art = albums::landing(ui, "artwork-place", place, |ui| {
                                let art = container(
                                    ui,
                                    "artwork",
                                    Axis::Stack,
                                    Size::Px(ALBUM_ART),
                                    Size::Px(ALBUM_ART),
                                    &PANEL_FILL,
                                );
                                albums::cover(
                                    ui,
                                    &art,
                                    catalog,
                                    collection,
                                    ALBUM_ART,
                                    player.artwork,
                                );
                                ui.a11y_name(&art, "Album artwork");
                            });
                            ui.column(
                                Node::column()
                                    .w(Size::Grow)
                                    .h(Size::Grow)
                                    .justify(Justify::End),
                                |ui| {
                                    let place = albums::TITLE_PLACE;
                                    let title = albums::landing(ui, "title-place", place, |ui| {
                                        ui.label(
                                            &collection.title,
                                            PHONE_ALBUM_TITLE.lines(3).ellipsis(),
                                        );
                                    });
                                    state.library_tow.land(
                                        ui,
                                        state.route,
                                        &art,
                                        &title,
                                        (24.0, PHONE_ALBUM_TITLE.lines(3).ellipsis()),
                                    );
                                    if let (
                                        Route::Album(index),
                                        lw_core::context::PlaybackContext::Album { artist, .. },
                                    ) = (state.route, collection.context.as_ref())
                                        && !artist.is_empty()
                                    {
                                        spacer(ui, "artist-gap", 2.0);
                                        let byline =
                                            albums::landing(ui, "artist-place", place, |ui| {
                                                albums::byline(
                                                    ui,
                                                    &catalog.album_credit_lines[index],
                                                    (false, false),
                                                    detail::artist_line(17.0, 23.8),
                                                    width - 32.0 - ALBUM_ART - 16.0,
                                                    &state.library_tow,
                                                    intent,
                                                );
                                            });
                                        state.library_tow.follow(state.route, Note(0), &byline);
                                    }
                                    spacer(ui, "summary-gap", 8.0);
                                    let summary = albums::landing(ui, "summary", place, |ui| {
                                        ui.label(&collection.summary, CAPTION);
                                    });
                                    state.library_tow.follow(state.route, Note(1), &summary);
                                    if let Some(format) = detail::format_of(catalog, collection) {
                                        let format = albums::landing(ui, "format", place, |ui| {
                                            ui.label(format, MONO_DIM);
                                        });
                                        state.library_tow.follow(state.route, Note(2), &format);
                                    }
                                },
                            );
                        },
                    );
                    spacer(ui, "keys-gap", 16.0);
                    if state.library_tow.floating_album_keys(ui, state.route) {
                        let bar = ui.node("play-keys", Node::column().w(Size::Grow).h_px(PLAY_BAR));
                        state.library_tow.album_keys(bar, None);
                    } else {
                        let keys = ui.view_of("album-play-keys", &revision, |ui| {
                            play_keys(ui, offline_state(cx), !collection.rows.is_empty(), intent);
                        });
                        ui.set_node_layout(&keys, &Node::column().w(Size::Grow).h_px(PLAY_BAR));
                        state.library_tow.follow(
                            state.route,
                            library_tow::Follower::AlbumKeys,
                            &keys,
                        );
                    }
                });
            });
        });
    });
}

/// Compact list page lead-in (playlists, Favorites and the other automatic lists).
fn collection_lead_height(empty: bool) -> f32 {
    BACK_ROW + TITLE_BLOCK + 16.0 + PLAY_BAR + if empty { 64.0 } else { 16.0 }
}
fn collection_lead(ui: &mut Ui, cx: &Cx<'_>, intent: &mut Option<Intent>) {
    let Cx {
        catalog,
        collection,
        state,
        ..
    } = *cx;
    let revision = crate::hash((
        state.revision,
        collection.key,
        std::sync::Arc::as_ptr(&catalog.library) as usize,
        select_revision(state),
    ));
    ui.id("collection-lead", |ui| {
        ui.column(
            Node::column().h_px(collection_lead_height(collection.rows.is_empty())),
            |ui| {
                ui.view_of("collection-lead", &revision, |ui| {
                    let column = container(
                        ui,
                        "lead",
                        Axis::Column,
                        Size::Grow,
                        Size::Grow,
                        &PAPER_FILL,
                    );
                    ui.within(&column, &mut |ui| {
                        let enter = files_motion::Entrance::folder(ui, state.entry_revision);
                        let nav = files_motion::group(ui, "list-nav", |ui| nav_row(ui, cx, intent));
                        enter.folder_part(ui, &nav, 1, true);
                        // The phone list page shows the song count without its duration.
                        let summary = match collection.context.as_ref() {
                            lw_core::context::PlaybackContext::Playlist { .. } => {
                                collection.summary.split(" · ").next().unwrap_or_default()
                            }
                            _ => collection.summary.as_str(),
                        };
                        titles(ui, &collection.title, summary);
                        spacer(ui, "keys-gap", 16.0);
                        let keys = files_motion::group(ui, "list-play", |ui| {
                            play_keys(ui, None, !collection.rows.is_empty(), intent);
                        });
                        enter.folder_part(ui, &keys, 1, true);
                        if collection.rows.is_empty() {
                            let note = files_motion::group(ui, "list-empty", |ui| {
                                ui.row(
                                    Node::row()
                                        .w(Size::Grow)
                                        .h_px(64.0)
                                        .padding(Edges::ZERO.l(16.0).r(16.0).t(40.0)),
                                    |ui| {
                                        ui.label("No songs here yet.", EMPTY_NOTE);
                                    },
                                );
                            });
                            enter.folder_part(ui, &note, 3, true);
                            return;
                        }
                        spacer(ui, "list-gap", 16.0);
                    });
                });
            },
        );
    });
}

#[cfg(test)]
mod collection_tests;
