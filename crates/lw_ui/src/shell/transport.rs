//! pxui owns scrub capture, mapping, ordered keys and adjustable accessibility. LocalWave sizes
//! and paints the controls: seek previews its held cursor and sends release/digital commits;
//! volume previews live through twelve cells with 1/12 steps. Keep waveform max-pooling, the
//! 200 quarter-width bars and five-second seeking; no input logic belongs in these paint bodies.
use super::*;
use crate::catalog::{Catalog, Route};
use crate::{Intent, PlayerView};

pub(super) const DESKTOP_PLOT_WIDTH: f32 = 128.0;

/// The playback scrubber: arrow keys move five seconds.
const SCRUBBER: pxui::Scrubber = pxui::Scrubber::DEFAULT.step(5.0).name("Playback position");

/// The transport bar: three sibling views, so a playing song's tick rebuilds only the clocks and the scrubber (a view inside a kept
/// one cannot rebuild alone).
pub(super) fn transport(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    position: f64,
    panel: bool,
    state: &ShellState,
    intent: &mut Option<Intent>,
) {
    let narrow = ui.view_size().width < 1100.0;
    let show_toggle = ui.view_size().width >= sidebar::BREAKPOINT;
    let width = ui.view_size().width;
    let [_, safe_right, _, safe_left] = ui.environment().safe_area;
    let key_width = if narrow { 44.0 } else { 68.0 };
    let gap = if narrow { 4.0 } else { 16.0 };
    let trailing = if narrow { 8.0 } else { 20.0 };
    let keys_width = if narrow { 138.0 } else { 210.0 };
    let modes_width = if show_toggle && !panel { 251.0 } else { 205.0 };
    const CLOCK_WIDTH: f32 = 44.0;
    const ROUTE_WIDTH: f32 = 44.0;
    let left = safe_left + keys_width + 2.0 * gap + CLOCK_WIDTH;
    let right = width - safe_right - trailing - ROUTE_WIDTH - modes_width - 3.0 * gap - CLOCK_WIDTH;
    let wave = (right > left).then_some((left, right - left));
    ui.row(
        Node::row()
            .w(Size::Grow)
            .h(Size::Grow)
            .gap(gap)
            .align(Align::Center)
            .padding(Edges::ZERO.r(trailing))
            .look(PANEL_FILL),
        |ui| {
            ui.row(Node::row().w_px(keys_width).h_px(71.0).gap(2.0), |ui| {
                ui.view_of(
                    "transport-keys",
                    &(player.playing, player.waiting, narrow),
                    |ui| {
                        ui.row(Node::row().w(Size::Grow).h(Size::Grow).gap(2.0), |ui| {
                            if ui
                                .icon_button(
                                    "previous",
                                    icon_drawing(Icon::Previous),
                                    "Previous",
                                    &icon_key(key_width, 71.0).look(&ICON_PLATE_LOOKS),
                                )
                                .clicked
                            {
                                *intent = Some(Intent::Previous);
                            }
                            let toggle = ui.icon_button(
                                "toggle",
                                icon_drawing(if player.playing {
                                    Icon::Pause
                                } else {
                                    Icon::Play
                                }),
                                if player.playing { "Pause" } else { "Play" },
                                &icon_key(key_width, 71.0).look(&ICON_INVERSE_LOOKS),
                            );
                            now::waiting_stroke(
                                ui,
                                &toggle.handle,
                                player.waiting,
                                (key_width, 71.0),
                            );
                            if toggle.clicked {
                                *intent = Some(if player.playing {
                                    Intent::Pause
                                } else {
                                    Intent::Play
                                });
                            }
                            if ui
                                .icon_button(
                                    "next",
                                    icon_drawing(Icon::Next),
                                    "Next",
                                    &icon_key(key_width, 71.0).look(&ICON_PLATE_LOOKS),
                                )
                                .clicked
                            {
                                *intent = Some(Intent::Next);
                            }
                        });
                        ui.retain_view_on_resize();
                    },
                );
            });
            ui.row(
                Node::row().w(Size::Grow).h(Size::Grow).align(Align::Center),
                |ui| {
                    ui.view_of(
                        "transport-seek",
                        &crate::hash((
                            player.revision,
                            ticks(player, position),
                            player.duration.to_bits(),
                            width.to_bits(),
                            safe_left.to_bits(),
                            safe_right.to_bits(),
                            modes_width.to_bits(),
                        )),
                        |ui| {
                            ui.row(
                                Node::row()
                                    .w(Size::Grow)
                                    .h(Size::Grow)
                                    .gap(gap)
                                    .align(Align::Center),
                                |ui| {
                                    let elapsed = position.max(0.0) as u64;
                                    let remaining = (player.duration - position).max(0.0) as u64;
                                    small_clock(
                                        ui,
                                        "elapsed",
                                        elapsed,
                                        false,
                                        CLOCK_WIDTH,
                                        SECONDARY,
                                    );
                                    playback_seek(ui, player, position, false, None, wave, intent);
                                    small_clock(
                                        ui,
                                        "remaining",
                                        remaining,
                                        true,
                                        CLOCK_WIDTH,
                                        SECONDARY,
                                    );
                                },
                            );
                        },
                    );
                },
            );
            // The mode plate follows the waveform and clocks.
            // Swift's WaveModeKeys: shuffle, repeat and the panel toggle. Volume is ⌘↑/⌘↓ and the
            // queue sheet opens from the panel; the route key opens the system's audio outputs.
            // on Swift's `panel2` plate (the selected fill), 2 points round and between the keys
            let lyrics = state.playback.full || panel && state.playback.panel == NowTab::Lyrics;
            let modes = (
                player.shuffled,
                player.repeat as u8,
                panel,
                player.route,
                lyrics,
            );
            ui.row(
                Node::row().w(Size::Fit).h(Size::Grow).align(Align::Center),
                |ui| {
                    ui.view_of("transport-modes", &(modes, narrow, show_toggle), |ui| {
                        ui.row(
                            Node::row()
                                .w(Size::Fit)
                                .h(Size::Grow)
                                .gap(gap)
                                .align(Align::Center),
                            |ui| {
                                ui.row(
                                    Node::row()
                                        .w_px(modes_width)
                                        .h_px(44.0)
                                        .gap(2.0)
                                        .pad(2.0)
                                        .look(SELECTED_FILL),
                                    |ui| {
                                        if ui
                                            .button(
                                                "shuffle",
                                                "",
                                                &SHUFFLE_KEY.selected(player.shuffled),
                                            )
                                            .clicked
                                        {
                                            *intent = Some(Intent::Shuffle);
                                        }
                                        let repeat =
                                            if player.repeat == lw_core::queue::RepeatMode::One {
                                                icon_drawing(Icon::RepeatOne)
                                            } else {
                                                icon_sized(Icon::Repeat, 18.0)
                                            };
                                        if ui
                                            .icon_button(
                                                "repeat",
                                                repeat,
                                                REPEAT_NAMES[player.repeat as usize],
                                                &MODE_ICON.selected(
                                                    player.repeat
                                                        != lw_core::queue::RepeatMode::None,
                                                ),
                                            )
                                            .clicked
                                        {
                                            *intent = Some(Intent::Repeat);
                                        }
                                        const LYRICS_KEY: States =
                                            States::of(Look::NONE).focus(ICON_LOOKS.focus);
                                        if ui
                                            .button_content(
                                                "lyrics",
                                                &pxui::Button::sized(63.0, 40.0)
                                                    .pad(Edges::ZERO)
                                                    .name("Lyrics")
                                                    .look(&LYRICS_KEY)
                                                    .selected(lyrics),
                                                |ui, state| {
                                                    let look = MODE_LOOKS.pick(state);
                                                    ui.row(
                                                        Node::row()
                                                            .w(Size::Grow)
                                                            .h(Size::Grow)
                                                            .center()
                                                            .look(*look),
                                                        |ui| {
                                                            ui.label(
                                                                "Lyrics",
                                                                TEXT_13
                                                                    .color(if lyrics {
                                                                        PAPER
                                                                    } else {
                                                                        INK
                                                                    })
                                                                    .role(Role::Unknown),
                                                            );
                                                        },
                                                    );
                                                },
                                            )
                                            .clicked
                                        {
                                            let view = ui.content_rect();
                                            *intent =
                                                Some(Intent::Lyrics(LyricsAction::ToggleLyrics {
                                                    phone: false,
                                                    fits: super::lyrics::panel_fits(
                                                        view.w,
                                                        view.h
                                                            - state
                                                                .top_inset
                                                                .max(ui.environment().safe_area[0])
                                                            - 72.0,
                                                    ),
                                                }));
                                        }
                                        if show_toggle
                                            && ui
                                                .icon_button(
                                                    "panel",
                                                    icon_sized(Icon::Panel, 18.0),
                                                    "Toggle now playing panel",
                                                    &MODE_ICON.selected(panel),
                                                )
                                                .clicked
                                        {
                                            *intent = Some(Intent::TogglePanel);
                                        }
                                        if !panel
                                            && ui
                                                .icon_button(
                                                    "queue",
                                                    icon_drawing(Icon::Queue),
                                                    "Show full queue",
                                                    &MODE_ICON,
                                                )
                                                .clicked
                                        {
                                            *intent = Some(Intent::ShowQueue);
                                        }
                                    },
                                );
                                // Swift's audio route key after the keys (its shipping Mac app is the iOS build, which shows it too)
                                route_key(ui, player, intent);
                            },
                        );
                        ui.retain_view_on_resize();
                    });
                },
            );
        },
    );
}

/// A playback mode key (shuffle, repeat, the panel, the queue): the key plate, inverse while on (`IconButton::selected`, which keeps
/// the checked look while hovered or held).
const SHUFFLE_KEY: pxui::Button = pxui::Button::sized(44.0, 40.0)
    .variant(variant::SHUFFLE)
    .centered()
    .pad(Edges::ZERO)
    .name("Shuffle")
    .icon(icon_sized(Icon::Shuffle, 18.0))
    .look(&MODE_LOOKS);
const MODE_ICON: pxui::IconButton = ICON_44X40.look(&MODE_LOOKS);
const MODE_LOOKS: States = ICON_PLATE_LOOKS.checked(ICON_INVERSE_LOOKS.idle);
/// The repeat key's name by `RepeatMode`.
pub(super) const REPEAT_NAMES: [&str; 3] = ["Repeat off", "Repeat all", "Repeat one"];
/// The up-next panel while a song is held over it: a 2-point accent frame.
const UP_NEXT_DROP: States = States::of(Look::NONE.border(Rgba::token(ColorToken::ACCENT), 2.0));

/// Swift's `WaveAudioRoute`: its 22-point route glyph on a 44-point key where the platform has the picker (iOS, macOS), else
/// the same frame empty.
pub(super) fn route_key(ui: &mut Ui, player: &PlayerView<'_>, intent: &mut Option<Intent>) {
    if !player.route {
        ui.node("route-slot", Node::column().w_px(44.0).h_px(44.0));
        return;
    }
    let key = ui.icon_button(
        "route",
        icon_sized(Icon::Route, 22.0),
        "Audio output",
        &ICON_44.look(&ICON_LOOKS),
    );
    if key.clicked {
        let at = ui.rect(&key.handle);
        *intent = Some(Intent::AudioRoute((at.x, at.y)));
    }
}

/// The playhead's steps across a song: what a playing song's views redraw for. Four a second (Swift's 0.25 s time observer),
/// at most 2048 (under a point on any waveform).
fn playhead_steps(duration: f64) -> f64 {
    (duration * 4.0).floor().clamp(1.0, 2048.0)
}
/// What a playing position shows: the elapsed and remaining whole seconds (the clocks) and the playhead's step. Views of the playing
/// song key on these, not on the position, so they rebuild a few times a second instead of every frame.
pub(super) fn ticks(player: &PlayerView<'_>, position: f64) -> (u64, u64, u32) {
    progress_ticks(player.duration, position)
}

/// `ticks` of a song `duration` seconds long at `position`: a host compares them to know whether a new position shows.
pub fn progress_ticks(duration: f64, position: f64) -> (u64, u64, u32) {
    let position = if position.is_finite() {
        position.max(0.0)
    } else {
        0.0
    };
    let step = if duration > 0.0 {
        ((position / duration).clamp(0.0, 1.0) * playhead_steps(duration)) as u32
    } else {
        0
    };
    (position as u64, (duration - position).max(0.0) as u64, step)
}

/// Seconds of playback until `ticks` next changes (a clock's second or the playhead's step): when a playing song next needs a
/// frame. Nothing between ticks is visible, so the host waits this long instead of sampling the player every frame.
pub fn next_tick(duration: f64, position: f64) -> f64 {
    let position = if position.is_finite() {
        position.max(0.0)
    } else {
        0.0
    };
    let mut next = position.floor() + 1.0 - position;
    if duration.is_finite() && duration > position {
        let remaining = duration - position;
        let fraction = remaining - remaining.floor();
        if fraction > 0.0 {
            next = next.min(fraction);
        }
        let steps = playhead_steps(duration);
        let step = (position / duration * steps).floor();
        next = next.min((step + 1.0) * duration / steps - position);
    }
    next.max(0.0)
}

pub(super) fn desktop(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    position: f64,
    catalog: &Catalog,
    state: &ShellState,
    intent: &mut Option<Intent>,
) -> Handle {
    let pxui::ViewSize { width, height } = ui.view_size();
    let [safe_top, safe_right, safe_bottom, safe_left] = ui.environment().safe_area;
    let width = (width - safe_left - safe_right).max(1.0);
    let height = (height - safe_bottom).max(1.0);
    let top = state.top_inset.max(safe_top);
    let narrow = width < sidebar::BREAKPOINT;
    if !narrow {
        state.side_overlay.set(false);
    }
    let hidden = state
        .sidebar_pending
        .get()
        .map_or(player.settings.sidebar_hidden, |(_, hidden)| hidden);
    let pinned_sidebar = !narrow && !hidden && !state.playback.only_lyrics;
    let overlay_sidebar = narrow && state.side_overlay.get() && !state.playback.only_lyrics;
    let show_sidebar = pinned_sidebar || overlay_sidebar;
    let album_grid =
        state.route == Route::Albums && !state.settings_visible && !state.playback.full;
    if !album_grid {
        state.side_grid.set(None);
        state.side_grid_slide.set(None);
    }
    let sidebar_progress = sidebar::progress(ui, state, narrow, show_sidebar);
    let album_slide = album_grid
        .then(|| sidebar::cover_progress(ui, state))
        .flatten();
    let album_arrived =
        album_grid && album_slide.is_none() && state.side_grid_slide.get().is_some();
    let workspace_height = (height - top - 72.0).max(0.0);
    let panel_fits = lyrics::panel_fits(width, workspace_height);
    let panel = state.panel_visible && panel_fits;
    let side = now::PanelSlide::sample(
        ui,
        &state.playback,
        panel,
        panel_fits && !ui.tokens().reduced_motion && !state.playback.full,
    );
    let side_x = side.x(ui.now());
    let reduced = ui.tokens().reduced_motion;
    let sidebar_width = if !narrow && !reduced {
        (sidebar::WIDTH + 1.0) * sidebar_progress
    } else if pinned_sidebar {
        sidebar::WIDTH + 1.0
    } else {
        0.0
    };
    let layout_sidebar = if album_grid {
        if pinned_sidebar {
            sidebar::WIDTH + 1.0
        } else {
            0.0
        }
    } else {
        sidebar_width
    };
    let content_width = (width - layout_sidebar - if panel { 320.0 } else { 0.0 }).max(1.0);
    if !state.playback.full {
        let source = if panel {
            let x = safe_left + width - 319.0 + side_x;
            Some(if state.playback.panel == NowTab::Queue {
                (
                    Rect::new(x + 20.0, top + 48.0, 200.0, 200.0),
                    Rect::new(x + 20.0, top + 262.0, 1.0, 22.8),
                )
            } else {
                (
                    Rect::new(x + 20.0, top + 56.0, 48.0, 48.0),
                    Rect::new(x + 80.0, top + 60.4, 1.0, 18.2),
                )
            })
        } else {
            None
        };
        state.playback.large.set(lyrics::LargeScene::behind(source));
    }

    let root = ui.node(
        "shell",
        Node::column()
            .w(Size::Grow)
            .h(Size::Grow)
            .padding(Edges::ZERO.l(safe_left).r(safe_right).b(safe_bottom))
            .look(PAPER_FILL),
    );
    ui.set_role(&root, Role::Window, pxui::A11yStates::NONE);
    ui.a11y_name(
        &root,
        if player.file_dragging {
            "LocalWave — Drop to play. Folders are indexed. Audio files join Added Files."
        } else {
            "LocalWave"
        },
    );
    ui.within(&root, &mut |ui| {
        if state.top_inset > 0.0 {
            ui.row(
                Node::row().h_px(top).padding(Edges::ZERO.l(
                    if ui.platform() == pxui::Platform::Apple {
                        78.0
                    } else {
                        4.0
                    },
                )),
                |ui| sidebar::titlebar(ui, narrow, show_sidebar, state, intent),
            );
        } else {
            spacer(ui, "safe-top", top);
        }
        let work = container(
            ui,
            "workspace",
            Axis::Row,
            Size::Grow,
            Size::Px(workspace_height),
            &PAPER_FILL,
        );
        ui.within(&work, &mut |ui| {
            // Albums toggles reuse the sidebar's fixed-width layout when it returns.
            let keep_shelf = album_grid && !narrow && state.pinned_shelf.get().is_some();
            if pinned_sidebar || sidebar_width > 0.0 || keep_shelf {
                let slot = ui.node(
                    "pinned-shelf",
                    Node::column().w_px(layout_sidebar).h(Size::Grow),
                );
                ui.within(&slot, &mut |ui| {
                    let shelf = if pinned_sidebar {
                        Some(sidebar::shelf(
                            ui,
                            catalog,
                            state,
                            workspace_height,
                            player,
                            intent,
                        ))
                    } else {
                        state
                            .pinned_shelf
                            .get()
                            .and_then(|view| ui.paint_only_view(&view))
                    };
                    state.pinned_shelf.set(shelf);
                    if let Some(shelf) = shelf {
                        ui.set_node_layout(
                            &shelf,
                            &Node::column().w_px(sidebar::WIDTH + 1.0).h(Size::Grow),
                        );
                        slide_sidebar(ui, &shelf, sidebar_progress, reduced);
                    }
                });
            } else {
                state.pinned_shelf.set(None);
            }
            if state.playback.full {
                lyrics::full(
                    ui,
                    player,
                    catalog,
                    &state.playback,
                    Rect::new(
                        safe_left + layout_sidebar,
                        top,
                        content_width,
                        workspace_height,
                    ),
                    panel,
                    position,
                    intent,
                );
            } else {
                let library_revision = (
                    library_revision(player, catalog, state),
                    content_width.to_bits(),
                    (album_grid || state.route == Route::Artists)
                        .then_some(workspace_height.to_bits()),
                    panel && side.columns(ui.now()).is_some(),
                    album_slide.is_some(),
                );
                let visual_right = safe_left + width - 320.0 + side_x;
                let clip = Rect::new(
                    safe_left + sidebar_width,
                    top,
                    (visual_right - safe_left - sidebar_width).max(0.0),
                    workspace_height,
                );
                let stack = ui.node("library-stack", Node::stack().w(Size::Grow).h(Size::Grow));
                let searched = state.search_plate.arrival(ui, state.route, clip);
                ui.within(&stack, &mut |ui| {
                    let page = state
                        .pages
                        .show(ui, state, (None, Some(clip)), None, |ui, key| {
                            ui.view_of(key, &library_revision, |ui| {
                                if album_grid {
                                    ui.retain_view_on_resize();
                                }
                                let route_key = if let Some(group) = catalog
                                    .collection(state.route)
                                    .filter(|_| state.route != Route::Find)
                                {
                                    crate::hash((true, group.key))
                                } else {
                                    crate::hash((false, state.route))
                                };
                                let route = ui.node(
                                    Key::Id(route_key as i64),
                                    Node::column()
                                        .w(if album_grid {
                                            Size::Px(content_width)
                                        } else {
                                            Size::Grow
                                        })
                                        .h(Size::Grow),
                                );
                                ui.within(&route, &mut |ui| {
                                    if state.settings_visible {
                                        settings::view(ui, player, state, content_width, intent);
                                    } else if state.route == Route::Files {
                                        files::view(ui, player, state, content_width, intent);
                                    } else {
                                        content(
                                            ui,
                                            catalog,
                                            state,
                                            player,
                                            Rect::new(
                                                clip.x,
                                                clip.y,
                                                content_width,
                                                workspace_height,
                                            ),
                                            intent,
                                        );
                                    }
                                });
                            })
                        });
                    if album_slide.is_some() {
                        let pose = state.pages.live_pose();
                        ui.set_view(
                            &page,
                            &pxui::ViewTransform::DEFAULT
                                .offset(pose.x + (sidebar_width - layout_sidebar), pose.y),
                        );
                    }
                    if album_slide.is_some() || album_arrived {
                        albums::shelf_paint(ui, state, album_slide, clip, catalog.albums.len());
                    }
                    state.search_plate.backing_scale(ui, &page);
                    if let Some(p) = searched {
                        ui.set_view(
                            &page,
                            &pxui::ViewTransform::DEFAULT
                                .opacity(crate::motion::window(p, 0.4, 0.92)),
                        );
                    }
                });
            }
            if panel || side_x < 320.0 {
                let playback = &state.playback;
                let tab = playback.panel;
                let display = playback.track_turn.get().display(player, catalog);
                let turn = if tab == NowTab::Queue {
                    now::turn::TrackTurn::sample(&playback.track_turn, ui, &display, catalog)
                } else {
                    None
                };
                let library = std::sync::Arc::as_ptr(&catalog.library) as usize;
                let track = crate::hash((
                    display.revision,
                    display.current_id,
                    player.initialized,
                    library,
                ));
                let height = playback
                    .queue_extent
                    .get()
                    .and_then(|extent| extent.height(ui, track, workspace_height));
                // The spacer follows the wrapped header. Keep the shelf while only the sibling clock changes.
                let live_clock = height.filter(|_| {
                    panel
                        && tab == NowTab::Queue
                        && playback.panel_tabs.get().at_queue(ui.now())
                        && side.settled(ui.now())
                        && turn.is_none()
                        && ui.carrying().is_none()
                        && state.search_plate.backing(ui) == 0.0
                });
                let revision = live_clock.map_or_else(crate::motion::always, |height| {
                    crate::hash((
                        track,
                        width.to_bits(),
                        workspace_height.to_bits(),
                        height.to_bits(),
                        catalog.queue.as_ref().map(|queue| queue.revision),
                        player.artwork.map_or(0, crate::artwork::Images::revision),
                        player.downloads,
                        player.message.as_ptr() as usize,
                        player.message.len(),
                    ))
                });
                let geometry = Node::column().w_px(320.0).h(Size::Grow);
                let mut leaving = None;
                let intent = if panel { &mut *intent } else { &mut leaving };
                let shelf = ui.view_of("now-shelf", &revision, |ui| {
                    ui.row(
                        Node::row().w(Size::Grow).h(Size::Grow).look(PAPER_FILL),
                        |ui| {
                            rule(ui, "panel-divider", true);
                            let target =
                                ui.node("up-next-drop", Node::column().w_px(319.0).h(Size::Grow));
                            #[cfg(debug_assertions)]
                            crate::motion::name_reference_pose("playback", &target, 1.0);
                            let drop = if panel && tab == NowTab::Queue {
                                songs::song_drop(ui, &target)
                            } else {
                                None
                            };
                            ui.within(&target, &mut |ui| {
                                let tabs = ui.view_of("now-tabs", &tab, |ui| {
                                    now::panel_tabs(ui, tab, intent);
                                    ui.retain_view_on_resize();
                                });
                                ui.set_node_layout(&tabs, &Node::column().w(Size::Grow).h_px(44.0));
                                let (x, width) = now::tabs::Tabs::panel_marker(
                                    &state.playback.panel_tabs,
                                    ui,
                                    tab,
                                );
                                let marker = ui.view_of("now-tab-marker", &0, |ui| {
                                    ui.node(
                                        "ink",
                                        Node::stack().h(Size::Grow).w(Size::Grow).look(INK_FILL),
                                    );
                                });
                                ui.set_node_layout(
                                    &marker,
                                    &Node::stack().at(20.0 + x, 42.0).w_px(width).h_px(2.0),
                                );
                                side.part(ui, &tabs, 0);
                                side.part(ui, &marker, 0);
                                let body = now::tabs::Tabs::show(
                                    &state.playback.panel_tabs,
                                    ui,
                                    if tab == NowTab::Queue {
                                        NowTab::Queue
                                    } else {
                                        NowTab::Lyrics
                                    },
                                    319.0 * 0.34,
                                    now::tabs::PaneMotion::Shared,
                                    |ui| match tab {
                                        NowTab::Lyrics | NowTab::Info => {
                                            now::lyrics_header(
                                                ui,
                                                player,
                                                catalog,
                                                lyrics::Place::Panel,
                                                319.0,
                                                Some(&state.playback.panel_art[1]),
                                                intent,
                                            );
                                            let contents = now::tabs::Tabs::show(
                                                &state.playback.panel_details,
                                                ui,
                                                tab,
                                                319.0 * 0.34,
                                                now::tabs::PaneMotion::Fade,
                                                |ui| {
                                                    if tab == NowTab::Info {
                                                        now::facts(
                                                            ui,
                                                            player,
                                                            catalog,
                                                            lyrics::Place::Panel,
                                                            319.0,
                                                            intent,
                                                        );
                                                    } else {
                                                        lyrics::body(
                                                            ui,
                                                            player,
                                                            catalog,
                                                            &state.playback,
                                                            lyrics::Place::Panel,
                                                            319.0,
                                                            position,
                                                            intent,
                                                        );
                                                    }
                                                },
                                            );
                                            let footer = (tab == NowTab::Lyrics).then(|| {
                                                let footer = ui.view_of(
                                                    "panel-lyrics-tools",
                                                    &crate::motion::always(),
                                                    |ui| {
                                                        lyrics::toolbar(
                                                            ui,
                                                            player,
                                                            catalog,
                                                            &state.playback,
                                                            lyrics::Place::Panel,
                                                            intent,
                                                        );
                                                    },
                                                );
                                                ui.set_node_layout(
                                                    &footer,
                                                    &Node::column().w(Size::Grow).h(Size::Fit),
                                                );
                                                footer
                                            });
                                            state.playback.panel_chrome.set(now::tabs::Chrome {
                                                high: Some(contents),
                                                high_bar: footer,
                                                ..state.playback.panel_chrome.get()
                                            });
                                        }
                                        NowTab::Queue | NowTab::Cover => queue_panel(
                                            ui,
                                            player,
                                            catalog,
                                            position,
                                            side,
                                            workspace_height,
                                            playback,
                                            &display,
                                            turn,
                                            track,
                                            height,
                                            live_clock.is_some(),
                                            intent,
                                        ),
                                    },
                                );
                                if tab != NowTab::Queue {
                                    side.part(ui, &body, 1);
                                }
                                let progress =
                                    state.playback.panel_tabs.get().shared_pose(ui.now());
                                for face in &state.playback.panel_art {
                                    face.get().visible(ui, progress.is_none());
                                }
                                let small = Rect::new(20.0, 56.0, 48.0, 48.0);
                                let big = Rect::new(20.0, 48.0, 200.0, 200.0);
                                let small_name = Rect::new(80.0, 60.4, 1.0, 21.0);
                                let big_name = Rect::new(20.0, 262.0, 1.0, 22.8);
                                let behind_title = |p| {
                                    big_name.y
                                        + crate::motion::tow_name(
                                            small_name,
                                            big_name,
                                            Some((small, big)),
                                            p,
                                            p,
                                            true,
                                        )
                                        .y
                                        - small_name.y
                                };
                                let title_y = progress.map_or(0.0, |(p, _)| behind_title(p));
                                for (i, face) in state.playback.panel_art.iter().enumerate() {
                                    if let Some(heart) = face.get().heart {
                                        ui.set_view(
                                            &heart,
                                            &pxui::ViewTransform::DEFAULT
                                                .offset(0.0, if i == 1 { title_y } else { 0.0 })
                                                .opacity(if progress.is_some() && i == 0 {
                                                    0.0
                                                } else {
                                                    1.0
                                                }),
                                        );
                                    }
                                }
                                // The opening shelf still owns its separate staged arrival.
                                if progress.is_some() || side_x.abs() < f32::EPSILON {
                                    state.playback.panel_chrome.get().paint(
                                        ui,
                                        progress,
                                        319.0 * 0.34,
                                        progress
                                            .map_or(0.0, |(_, detail)| behind_title(1.0 - detail)),
                                        false,
                                    );
                                }
                                if let Some((p, _)) = progress {
                                    now::tabs::fly(
                                        ui,
                                        player,
                                        catalog,
                                        (0.0, 0.0),
                                        (small, big),
                                        (small_name, big_name),
                                        p,
                                        false,
                                    );
                                }
                            });
                            match drop {
                                Some((true, song)) => {
                                    drag_song::land_at(state, None);
                                    *intent = Some(Intent::AppendSong(song));
                                }
                                // the accent frame over the panel while a song is held over it
                                Some((false, _)) => {
                                    ui.style(&target, &UP_NEXT_DROP, State::default())
                                }
                                None => {}
                            }
                        },
                    );
                });
                ui.set_node_layout(
                    &shelf,
                    &if panel {
                        geometry
                    } else {
                        geometry.at(width - 320.0, 0.0)
                    },
                );
                ui.set_view(
                    &shelf,
                    &pxui::ViewTransform::DEFAULT
                        .offset(side_x, 0.0)
                        .clip(Some(Rect::new(
                            safe_left + width - 320.0 + side_x,
                            top,
                            320.0 - side_x,
                            workspace_height,
                        ))),
                );
                state.search_plate.backing_scale(ui, &shelf);
                if !panel {
                    ui.paint_only_view(&shelf);
                }
                let clock = if let Some(height) = live_clock {
                    let y = workspace_height - height - 43.0;
                    Some((now_clock(ui, player, position, 1.0), y))
                } else if panel
                    && tab != NowTab::Queue
                    && let Some(pose) = playback.panel_tabs.get().shared_pose(ui.now())
                    && let Some((clock, y)) = playback.panel_clock.get()
                {
                    let clock = ui.paint_only_view(&clock);
                    now::tabs::Chrome {
                        low: [clock, None],
                        ..Default::default()
                    }
                    .paint(ui, Some(pose), 319.0 * 0.34, 0.0, false);
                    clock.map(|clock| (clock, y))
                } else {
                    None
                };
                playback.panel_clock.set(clock);
                if let Some((clock, y)) = clock {
                    ui.set_node_layout(
                        &clock,
                        &Node::column().at(width - 299.0, y).w_px(279.0).h_px(43.0),
                    );
                    if live_clock.is_some() {
                        ui.set_view(
                            &clock,
                            &pxui::ViewTransform::DEFAULT.offset(0.0, 0.0).opacity(1.0),
                        );
                    }
                    ui.set_view(
                        &clock,
                        &pxui::ViewTransform::DEFAULT.clip(Some(Rect::new(
                            safe_left + width - 320.0 + side_x,
                            top,
                            320.0 - side_x,
                            workspace_height,
                        ))),
                    );
                    state.search_plate.backing_scale(ui, &clock);
                }
            } else {
                state.playback.panel_clock.set(None);
            }
        });
        if narrow && (overlay_sidebar || sidebar_progress > 0.0) {
            sidebar::overlay_shade(
                ui,
                Rect::new(safe_left, top, width, workspace_height),
                sidebar_progress,
                overlay_sidebar,
                intent,
            );
        }
        if narrow && (overlay_sidebar || sidebar_progress > 0.0) {
            let shelf = ui.node(
                "shelf",
                Node::row()
                    .w_px(sidebar::WIDTH + 1.0)
                    .h_px(workspace_height)
                    .at(safe_left, top)
                    .z(2),
            );
            ui.within(&shelf, &mut |ui| {
                let mut action = None;
                let view =
                    sidebar::shelf(ui, catalog, state, workspace_height, player, &mut action);
                slide_sidebar(ui, &view, sidebar_progress, reduced);
                if overlay_sidebar && let Some(action) = action {
                    state.side_overlay.set(false);
                    *intent = Some(action);
                }
            });
        }
        rule(ui, "transport-divider", false);
        ui.column(Node::column().h_px(71.0), |ui| {
            transport(ui, player, position, panel, state, intent)
        });
    });
    // A carry a row starts mid-build shows from the next frame; one that ended shows its last view once.
    state.carried.set(ui.carrying().is_some());
    drag_song::view(ui, &root, catalog, player, state);
    root
}

fn slide_sidebar(ui: &mut Ui, view: &Handle, progress: f32, reduced: bool) {
    let moving = progress != 1.0;
    let alpha = if reduced {
        progress
    } else {
        f32::from(progress > 0.0)
    };
    let x = if reduced {
        0.0
    } else {
        (sidebar::WIDTH + 1.0) * (progress - 1.0)
    };
    #[cfg(debug_assertions)]
    crate::motion::name_reference_transform(
        "sidebar",
        view,
        crate::motion::Pose {
            x,
            opacity: alpha,
            ..crate::motion::Pose::REST
        },
    );
    if !moving && ui.state(view, 0) == 0 {
        return;
    }
    ui.set_state(view, i64::from(moving));
    ui.set_view(
        view,
        &pxui::ViewTransform::DEFAULT.offset(x, 0.0).opacity(alpha),
    );
}

#[derive(Clone, Copy)]
pub(super) struct QueueExtent {
    track: u64,
    workspace: f32,
    height: Option<f32>,
    slot: Handle,
}

impl QueueExtent {
    fn height(self, ui: &Ui, track: u64, workspace: f32) -> Option<f32> {
        if self.track != track {
            return None;
        }
        // At its fixed width the last wrapped header leaves the same room as the window changes height.
        let measured = ui.local_rect(&self.slot).h;
        let height = if measured > 0.0 {
            Some(measured)
        } else {
            self.height
        }?;
        Some((height + (workspace - self.workspace)).max(0.0))
    }
}

fn queue_panel(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    catalog: &Catalog,
    position: f64,
    slide: now::PanelSlide,
    workspace_height: f32,
    playback: &lyrics::Playback,
    display: &PlayerView<'_>,
    change: Option<now::turn::Turn>,
    track_key: u64,
    height: Option<f32>,
    live_clock: bool,
    intent: &mut Option<Intent>,
) {
    let artwork = player.artwork.map_or(0, crate::artwork::Images::revision);
    let library = std::sync::Arc::as_ptr(&catalog.library) as usize;
    ui.column(
        Node::column()
            .h(Size::Grow)
            .padding(Edges::new(20.0, 0.0, 20.0, 0.0)),
        |ui| {
            let cover = ui.view_of(
                "now-cover",
                &(
                    display.revision,
                    display.current_id,
                    artwork,
                    library,
                    change.map(|_| ui.now().to_bits()),
                ),
                |ui| {
                    let cover = now_art(ui, display, catalog, change);
                    playback.panel_art[0].set(now::tabs::Faces {
                        cover: Some(cover),
                        ..playback.panel_art[0].get()
                    });
                    ui.retain_view_on_resize();
                },
            );
            let track = ui.view_of(
                "now-top",
                &(
                    display.revision,
                    display.current_id,
                    library,
                    change.map(|_| ui.now().to_bits()),
                ),
                |ui| {
                    let faces = now_track(ui, player, display, catalog, change, intent);
                    playback.panel_art[0].set(now::tabs::Faces {
                        cover: playback.panel_art[0].get().cover,
                        ..faces
                    });
                    ui.retain_view_on_resize();
                },
            );
            for (index, group) in [cover, track].into_iter().enumerate() {
                ui.set_node_layout(&group, &Node::column().w(Size::Grow).h(Size::Fit));
                slide.part(ui, &group, index + 1);
            }
            let clock = if live_clock {
                spacer(ui, "clock-slot", 43.0);
                None
            } else {
                let clock = now_clock(ui, player, position, slide.count(ui.now()));
                ui.set_node_layout(&clock, &Node::column().w(Size::Grow).h_px(43.0));
                slide.part(ui, &clock, 3);
                Some(clock)
            };
            let divider = slide.divider(ui.now());
            let slot = ui.node(
                "now-bottom-slot",
                Node::column()
                    .w(Size::Grow)
                    .h(height.map_or(Size::Grow, Size::Px)),
            );
            playback.queue_extent.set(Some(QueueExtent {
                track: track_key,
                workspace: workspace_height,
                height,
                slot,
            }));
            let scrolls = catalog
                .queue
                .as_ref()
                .is_some_and(|queue| !queue.upcoming().is_empty());
            // Only a scroll viewport depends on the height of the slot.
            let viewport_height = if scrolls { height } else { None };
            let rows_height = if scrolls { Size::Grow } else { Size::Fit };
            let mut rows = None;
            ui.within(&slot, &mut |ui| {
                let view = ui.view_of(
                    "now-bottom",
                    &(
                        (player.message.as_ptr() as usize, player.message.len()),
                        artwork,
                        player.downloads,
                        catalog.queue.as_ref().map(|queue| queue.revision),
                        library,
                        viewport_height.map(f32::to_bits),
                    ),
                    |ui| {
                        ui.column(Node::column().h(rows_height), |ui| {
                            playback.panel_rule.set(Some(now_bottom(
                                ui,
                                player,
                                catalog,
                                rows_height,
                                &playback.queue_motion[0],
                                intent,
                            )));
                        });
                        ui.retain_view_on_resize();
                    },
                );
                ui.set_node_layout(&view, &Node::column().w(Size::Grow).h(rows_height));
                rows = Some(view);
            });
            let rows = rows.expect("queue has an Up next view");
            slide.part(ui, &rows, 4);
            playback.panel_chrome.set(now::tabs::Chrome {
                low: [clock, Some(rows)],
                ..playback.panel_chrome.get()
            });
            if let Some(line) = playback.panel_rule.get()
                && ui.state(&line, i64::from(1.0_f32.to_bits())) != i64::from(divider.to_bits())
            {
                ui.set_state(&line, i64::from(divider.to_bits()));
                ui.animate_keys(
                    &line,
                    &[pxui::ui::Keyframe::scale(0.0, divider, 1.0).anchor(0.0, 0.0)],
                    &pxui::Keyframes::DEFAULT,
                );
            }
        },
    );
}

pub(super) fn seek(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    position: f64,
    arrival: Option<f32>,
    intent: &mut Option<Intent>,
) {
    playback_seek(ui, player, position, false, arrival, None, intent);
}

pub(super) fn seek_track(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    position: f64,
    intent: &mut Option<Intent>,
) {
    playback_seek(ui, player, position, true, None, None, intent);
}

pub(super) fn clip_ink(ui: &mut Ui, view: &Handle, visible: f32) {
    let cut = (1.0 - visible).clamp(0.0, 1.0);
    let state = i64::from(cut.to_bits());
    if ui.state(view, 0) != state {
        ui.set_state(view, state);
        ui.animate_keys(
            view,
            &[pxui::ui::Keyframe::reveal(0.0, [0.0, 0.0, cut, 0.0])],
            &pxui::Keyframes::DEFAULT,
        );
    }
}

fn playback_seek(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    position: f64,
    track: bool,
    arrival: Option<f32>,
    desktop_plot: Option<(f32, f32)>,
    intent: &mut Option<Intent>,
) {
    let duration = if player.duration.is_finite() {
        player.duration.max(0.0)
    } else {
        0.0
    };
    let position = if position.is_finite() {
        position.clamp(0.0, duration)
    } else {
        0.0
    };
    let upper = duration.min(f64::from(f32::MAX)) as f32;
    let scrub = ui.scrub(
        "playback-position",
        position.min(f64::from(upper)) as f32,
        0.0..=upper,
        &SCRUBBER,
    );
    let scrubber = scrub.response.handle;
    if ui.view_size().width < compact::BREAKPOINT {
        ui.gesture(&scrubber, &pxui::GestureOpts::DEFAULT.touch_drag());
    }
    ui.set_node_layout(
        &scrubber,
        &Node::stack().w(Size::Grow).h_px(if track {
            43.0
        } else if ui.view_size().width < compact::BREAKPOINT {
            56.0
        } else {
            40.0
        }),
    );
    // the playhead at its step (`ticks`): the view keyed on that step draws what it shows
    let fraction = if let Some(preview) = scrub.preview {
        if upper > 0.0 { preview / upper } else { 0.0 }
    } else {
        (f64::from(ticks(player, position).2) / playhead_steps(player.duration)) as f32
    };
    if let Some(seconds) = scrub.commit {
        let fraction = if seconds == upper {
            1.0
        } else {
            (f64::from(seconds) / duration).clamp(0.0, 1.0)
        };
        *intent = Some(Intent::SeekFraction(fraction));
    }
    let state =
        (!track).then(|| ui.node("wave-song", Node::stack().at(0.0, 0.0).w_px(0.0).h_px(0.0)));
    let song = player.current_id.unwrap_or(0);
    let last = state.map_or(0, |node| ui.state(&node, 0));
    let ready = !track && player.waveform.is_some();
    let restored = song != 0 && last == 0 && !player.playing && position > 0.0;
    let draw = restored || wave_arrived(song, last, ready, player.playing);
    let plotted = ready && (draw || song != 0 && song == last);
    if let Some(state) = state.filter(|_| draw) {
        ui.set_state(&state, song);
    }
    let accent = Rgba::token(ColorToken::ACCENT);
    // Swift's WaveformView draws 200 bars in the desktop transport and 96 in the phone player.
    let bars: usize = if ui.view_size().width < compact::BREAKPOINT {
        96
    } else {
        200
    };
    let baseline = move |rect: Rect| {
        if track {
            rect.h * 0.5 - 1.0
        } else {
            (rect.h - 4.0).max(0.0)
        }
    };
    ui.within(&scrubber, &mut |ui| {
        // The desktop bars keep a fixed paint extent. Only their x scale changes during resize.
        let track_ink = ui.view_of(
            "wave-track",
            &(
                player.revision,
                player.current_id,
                plotted,
                bars,
                track,
                desktop_plot.is_some(),
            ),
            |ui| {
                let plot = ui.node("bars", Node::stack().w(Size::Grow).h(Size::Grow));
                let peaks = if plotted {
                    player.waveform.copied()
                } else {
                    None
                };
                ui.canvas(&plot, move |paint, rect| {
                    let y = baseline(rect);
                    let step = rect.w / bars as f32;
                    if let Some(peaks) = &peaks {
                        for index in 0..bars {
                            let lower = index * peaks.len() / bars;
                            let upper = ((index + 1) * peaks.len() / bars).max(lower + 1);
                            let peak = peaks[lower..upper]
                                .iter()
                                .copied()
                                .fold(0.0, f32::max)
                                .clamp(0.0, 1.0);
                            let height = (peak * y).max(2.0);
                            paint.fill(
                                Rect::new(
                                    rect.x + index as f32 * step,
                                    rect.y + y - height,
                                    step / 4.0,
                                    height,
                                ),
                                Fill::new(BAR_INK).fractional(),
                            );
                        }
                    }
                    paint.fill(
                        Rect::new(rect.x, rect.y + y + 1.0, rect.w, 1.0),
                        Fill::new(Rgba::token(LINE)),
                    );
                });
                if desktop_plot.is_some() {
                    ui.retain_view_on_resize();
                }
            },
        );
        let mut layout = Node::stack().w(Size::Grow).h(Size::Grow);
        if let Some((left, width)) = desktop_plot {
            layout = layout.w_px(DESKTOP_PLOT_WIDTH);
            ui.set_view(
                &track_ink,
                &pxui::ViewTransform::DEFAULT.about(
                    1.0,
                    [width / DESKTOP_PLOT_WIDTH, 0.0, 0.0, 1.0],
                    (left, 0.0),
                ),
            );
        } else {
            ui.set_view(&track_ink, &pxui::ViewTransform::DEFAULT.scale(1.0));
        }
        ui.set_node_layout(&track_ink, &layout);
        let visible = arrival.unwrap_or(1.0);
        clip_ink(ui, &track_ink, visible);
        let cursor = ui.node("wave-cursor", Node::stack().w(Size::Grow).h(Size::Grow));
        ui.canvas(&cursor, move |paint, rect| {
            let y = baseline(rect);
            let step = rect.w / bars as f32;
            if visible > 0.0 {
                paint.fill(
                    Rect::new(rect.x, rect.y + y, rect.w * fraction.min(visible), 3.0),
                    Fill::new(Rgba::token(INK)).fractional(),
                );
                if fraction <= visible {
                    paint.fill(
                        Rect::new(
                            rect.x + rect.w * fraction - if track { 1.0 } else { step / 4.0 },
                            rect.y + if track { (rect.h - 20.0) * 0.5 } else { 0.0 },
                            if track { 2.0 } else { step / 2.0 },
                            if track { 20.0 } else { rect.h },
                        ),
                        Fill::new(accent).fractional(),
                    );
                }
            }
        });
    });
    if !track {
        ui.within(&scrubber, &mut |ui| {
            let compact = ui.view_size().width < compact::BREAKPOINT;
            let veil = ui.view_of("wave-reveal", &compact, |ui| {
                ui.node(
                    "paper",
                    Node::stack().w(Size::Grow).h(Size::Grow).look(if compact {
                        PAPER_FILL
                    } else {
                        PANEL_FILL
                    }),
                );
            });
            ui.set_node_layout(&veil, &Node::stack().w(Size::Grow).h(Size::Grow));
            if draw {
                if arrival.is_none() && !restored && !ui.tokens().reduced_motion {
                    ui.set_view(&veil, &pxui::ViewTransform::DEFAULT.opacity(1.0));
                    ui.animate_keys(
                        &veil,
                        &[
                            pxui::ui::Keyframe::opacity(0.0, 1.0),
                            pxui::ui::Keyframe::reveal(0.0, [0.0; 4]),
                            pxui::ui::Keyframe::reveal(
                                crate::motion::DRAW.seconds,
                                [1.0, 0.0, 0.0, 0.0],
                            )
                            .curve(crate::motion::DRAW.curve()),
                        ],
                        &pxui::Keyframes::DEFAULT,
                    );
                } else {
                    ui.animate_keys(
                        &veil,
                        &[pxui::ui::Keyframe::opacity(0.0, 0.0)],
                        &pxui::Keyframes::DEFAULT,
                    );
                }
            } else if song != last || song == 0 {
                ui.set_view(&veil, &pxui::ViewTransform::DEFAULT.opacity(0.0));
            }
        });
    }
}

fn wave_arrived(song: i64, plotted: i64, ready: bool, started: bool) -> bool {
    song != 0 && song != plotted && ready && (started || plotted != 0)
}

#[cfg(test)]
mod tests {
    use super::{next_tick, wave_arrived};

    #[test]
    fn desktop_wave_keeps_its_bars_when_the_scrubber_resizes() {
        let peaks = [0.5; 512];
        let player = super::PlayerView {
            current_id: Some(1),
            duration: 180.0,
            waveform: Some(&peaks),
            ..Default::default()
        };
        let state = super::ShellState::default();
        let mut ui = crate::test_ui(pxui::Platform::Apple, None, &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        ui.verify_views(false);
        for (frame, (width, panel, left, right)) in [
            (1440.0, true, 286.0, 1079.0),
            (1400.0, true, 286.0, 1039.0),
            (1098.0, true, 190.0, 785.0),
            (1024.0, false, 190.0, 665.0),
            (880.0, false, 190.0, 567.0),
        ]
        .into_iter()
        .enumerate()
        {
            let input = pxui::FrameIn::new(width, 860.0).time(frame as f64);
            let mut builds = 0;
            crate::testing::frame(&mut ui, &input, &mut |ui| {
                builds += 1;
                super::transport(ui, &player, 42.0, panel, &state, &mut None);
            })
            .unwrap();
            let _ = ui.output();
            let scrubber = ui
                .a11y_nodes()
                .iter()
                .find(|node| ui.a11y_name_of(node) == "Playback position")
                .unwrap();
            assert_eq!(scrubber.rect.x, left);
            assert_eq!(scrubber.rect.x + scrubber.rect.w, right);
            assert_eq!(ui.rebuilt_named("wave-track"), usize::from(frame == 0));
            assert_eq!(builds, 1);
            assert_eq!(
                ui.layers()
                    .flat_map(|layer| layer.instances.iter())
                    .filter(|quad| quad.kind == pxui::draw::kind::RECT && quad.color[3] == 107)
                    .count(),
                200,
            );
        }
    }

    #[test]
    fn waveform_reveal_runs_when_peaks_arrive_during_playback() {
        let peaks = [0.5; 512];
        let mut player = super::PlayerView {
            current_id: Some(1),
            duration: 180.0,
            playing: true,
            ..Default::default()
        };
        let mut ui = crate::test_ui(pxui::Platform::Apple, None, &[crate::FONT, crate::MONO]);
        let mut frame = pxui::FrameIn::new(1024.0, 900.0);
        assert!(!ui.tokens().reduced_motion);
        for (now, peaks) in [
            (0.0, None),
            (0.01, Some(&peaks)),
            (0.13, Some(&peaks)),
            (0.46, Some(&peaks)),
        ] {
            player.waveform = peaks;
            frame.wire.time = now;
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                super::seek(ui, &player, now, None, &mut None);
            })
            .unwrap();
        }
    }

    #[test]
    fn wave_waits_for_data_and_draws_each_track_once() {
        assert!(!wave_arrived(1, 0, true, false));
        assert!(!wave_arrived(1, 0, false, true));
        assert!(wave_arrived(1, 0, true, true));
        assert!(!wave_arrived(1, 1, true, true));
        assert!(!wave_arrived(2, 1, false, true));
        assert!(wave_arrived(2, 1, true, false));
        assert!(!wave_arrived(2, 2, true, true));
    }

    #[test]
    fn next_tick_waits_for_the_next_visible_change() {
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        // 180.5 s: 722 steps of 0.25 s; the step at 10.25 s comes before either clock changes
        assert!(close(next_tick(180.5, 10.1), 0.15));
        // the remaining clock (170.4 -> 170) changes at 10.5 s, before the step at 10.5 s and the elapsed second
        assert!(close(next_tick(180.5, 10.4), 0.1));
        // a 2-hour mix has 2048 steps of 3.515625 s: its clocks set the pace
        assert!(close(next_tick(7200.0, 100.25), 0.75));
        // no duration: the elapsed clock only; bad positions start from zero
        assert!(close(next_tick(0.0, 2.5), 0.5));
        assert!(close(next_tick(f64::NAN, f64::NAN), 1.0));
    }
}
