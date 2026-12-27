//! Settings/About preserve route/sort/selection and exclude playback clock revisions from retention
//! keys. Use eight pre-parsed themes; never parse in frames. The choice menus are `ui.menu` rows drawn by the app body.
//! Command-comma uses scalar held-key state rather than allocating routed
//! vectors. Wrapped paragraph keys include content, including alternating busy/cache summaries.
//! Preserve overlapping menu presses and warm cache-usage alternation without extending warm-up.
//! Expose only connected actions.
//!
use super::*;
use crate::commands::label;
use crate::{SettingsMenu, motion};
use lw_core::preferences::{Appearance, Change, Signal};
use pxui::bodies::BodyConfig;

const SETTINGS_BACK: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::ROW)
    .size(Size::Fit, Size::Px(44.0))
    .align(Justify::Start)
    .pad(Edges::new(10.0, 0.0, 10.0, 0.0))
    .icon(icon_drawing(Icon::Back))
    .icon_size(18.0)
    .gap(4.0)
    .label(TEXT_15.color(SECONDARY).role(Role::Unknown))
    .name("Back");
const SETTINGS_LINK: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::LINK)
    .size(Size::Fit, Size::Px(44.0))
    .pad(Edges::ZERO)
    .label(TEXT_14.color(SECONDARY).role(Role::Unknown))
    .look(&SECONDARY_RULE);
/// A secondary press on a settings row or its chips (`secondary`) opens the row's context menu where the pointer is.
fn context(
    ui: &Ui,
    secondary: bool,
    node: &Handle,
    menu: SettingsMenu,
    intent: &mut Option<Intent>,
) {
    if secondary {
        *intent = Some(Intent::SettingsMenu(menu, ui.signal(node).pointer));
    }
}
/// A settings row's name, context menu and hairline.
fn setting_row(
    ui: &mut Ui,
    row: &pxui::Response,
    title: &str,
    menu: SettingsMenu,
    intent: &mut Option<Intent>,
) {
    ui.a11y_name(&row.handle, title);
    context(ui, row.secondary, &row.handle, menu, intent);
    hairline(ui, &row.handle);
}
/// Running text in a node measured at `width`. Kept for the dialogs: a wrapped label re-lays the frame, which places a
/// modal at its final position one frame earlier than this fixed-height node does (a visible change).
pub(super) fn paragraph(
    ui: &mut Ui,
    key: &'static str,
    value: &str,
    width: f32,
    style: Label,
) -> Handle {
    let metrics = ui
        .text_service()
        .measure(value, style, Some(width.max(1.0)))
        .unwrap();
    let line = style.fields().line_height.unwrap_or(0.0);
    let node = ui.node(
        key,
        Node::column()
            .w(Size::Grow)
            .h_px(metrics.height.max(line))
            .role(Role::Paragraph)
            .look(text_look(style)),
    );
    ui.text_line_box(&node, value, style, &[]).unwrap();
    node
}
/// A playback or settings message: 14 points in the theme's accent, 42 points high.
const NOTICE: Label = TEXT_14.grow().h_px(42.0).color(ColorToken::ACCENT);
const ROW: Node = Node::row()
    .w(Size::Grow)
    .h(Size::Fit)
    .gap(16.0)
    .padding(Edges::new(0.0, 10.0, 0.0, 11.0))
    .align(Align::Center)
    .min_h(60.0);
const COLUMN: Node = Node::column().w(Size::Grow).h(Size::Fit);
const STORAGE: &str = "LocalWave keeps folder bookmarks and caches songs as needed. Individually added files are copied; library data stays on this device.";
const COPY: Label = PARAGRAPH_14.line_height(21.0).color(SECONDARY);
const MONO_TEXT: Label = MONO_DIM.tracking(0.2 / 12.0);
fn labels(ui: &mut Ui, title: &str, detail: &str) {
    ui.column(COLUMN, |ui| {
        ui.label(title, LEAD_INK.grow());
        if !detail.is_empty() {
            ui.label(detail, PARAGRAPH_13.role(Role::Label).color(SECONDARY));
        }
    });
}
fn hairline(ui: &mut Ui, node: &Handle) {
    ui.canvas(node, |paint, rect| {
        paint.fill(
            Rect::new(rect.x, rect.y + rect.h - 1.0, rect.w, 1.0),
            Fill::new(Rgba::token(LINE)),
        )
    });
}
pub(crate) fn toggle_body(ui: &mut Ui, c: &pxui::bodies::ToggleConfig) {
    let (on, title) = (c.stored != 0, c.text_of(&c.label));
    ui.set_node_layout(&c.row, &ROW.min_h(c.row_h));
    ui.a11y_name(&c.row, title);
    ui.set_role(
        &c.row,
        Role::Toggle,
        pxui::A11yStates::CHECKABLE.with(if on {
            pxui::A11yStates::CHECKED
        } else {
            pxui::A11yStates::NONE
        }),
    );
    labels(ui, title, c.text_of(&c.detail));
    let still = ui.tokens().reduced_motion;
    let fade = (!still).then_some(Transition::Bezier {
        duration: motion::QUICK,
        points: [0.0, 0.0, 1.0, 1.0],
    });
    let checked = State::default().checked(on);
    let knob = if ui.tokens().is_dark() {
        SECONDARY_FILL
    } else {
        KEY_FILL
    };
    let track = ui.column(
        Node::column().w_px(48.0).h_px(28.0).transition(fade),
        |ui| {
            let key = ui.node(
                "knob",
                Node::column()
                    .w_px(22.0)
                    .h_px(22.0)
                    .at(if on { 23.0 } else { 3.0 }, 3.0)
                    .transition(fade),
            );
            ui.style(&key, &States::of(knob).checked(PAPER_FILL), checked);
            let was = ui.state(&key, -1);
            if was != i64::from(on) {
                ui.set_state(&key, i64::from(on));
                if was != -1 && !still {
                    let curve = motion::out(motion::BASE);
                    ui.animate_keys(
                        &key,
                        &[
                            Keyframe::offset(0.0, if on { -20.0 } else { 20.0 }, 0.0).curve(curve),
                            Keyframe::offset(motion::BASE, 0.0, 0.0).curve(curve),
                        ],
                        &pxui::Keyframes::DEFAULT,
                    );
                }
            }
        },
    );
    ui.style(
        &track,
        &States::of(SELECTED_FILL).checked(INK_FILL),
        checked,
    );
    hairline(ui, &c.row);
}
/// A settings switch row: the whole row flips it.
const SWITCH: pxui::Toggle<'static> = pxui::Toggle::DEFAULT.row_h(60.0).press_row(true);
const CHIPS: pxui::Segmented = pxui::Segmented::DEFAULT
    .padding(0.0)
    .variant(variant::CHIPS)
    .focus_on_click(true);
// The chips; a cache chip's id is its size in GB, an appearance chip's the `Appearance`.
const CACHE_SEGMENTS: [Segment; 3] = [
    Segment::new("4 GB").id(4).name("Use 4 GB"),
    Segment::new("8 GB").id(8).name("Use 8 GB"),
    Segment::new("16 GB").id(16).name("Use 16 GB"),
];
const APPEARANCES: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];
const APPEARANCE_SEGMENTS: [Segment; 3] = [
    Segment::new("System")
        .id(Appearance::System as i64)
        .name("Use system appearance"),
    Segment::new("Light")
        .id(Appearance::Light as i64)
        .name("Use light appearance"),
    Segment::new("Dark")
        .id(Appearance::Dark as i64)
        .name("Use dark appearance"),
];
/// The settings chips `items` (`selected` the stored choice): a primary press on a chip is its `change`, a secondary press opens `menu`.
#[allow(clippy::too_many_arguments)]
fn chips(
    ui: &mut Ui,
    key: &'static str,
    items: &[Segment],
    selected: Option<usize>,
    change: impl Fn(i64) -> Change,
    menu: SettingsMenu,
    intent: &mut Option<Intent>,
) {
    let height = if compact(ui) { 44.0 } else { 28.0 };
    let r = ui.segmented(key, items, selected, &CHIPS.h_px(height));
    if (r.response.changed || r.response.clicked)
        && let Some(id) = r.chosen_id
    {
        *intent = Some(Intent::Setting(change(id)));
    }
    context(ui, r.secondary.is_some(), &r.response.handle, menu, intent);
}
/// The rescan row (`localwave-button` / `SETTING`): a press focuses it, as Swift's rows take the focus.
const RESCAN: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::SETTING)
    .detail("Usually not needed — folders are watched")
    .focus_on_click(true);
/// LocalWave's settings row button (`localwave-button` / `SETTING`): the settings row with the title and detail, the dotted chevron at
/// its end (Swift's 18-point LW-chev) and the hairline under it.
pub(super) fn row_body(ui: &mut Ui, c: &pxui::bodies::ButtonConfig) {
    ui.set_node_layout(&c.line, &Node::row().w(Size::Grow).h(Size::Fit));
    ui.set_node_layout(&c.row, &ROW);
    labels(ui, c.text_of(&c.label), c.text_of(&c.detail));
    let glyph = ui.node("chevron", Node::column().w_px(18.0).h_px(18.0));
    let color = Rgba::token(SECONDARY);
    ui.canvas(&glyph, move |paint, rect| {
        crate::icons::chevron(paint, rect, color)
    });
    hairline(ui, &c.row);
}
/// A settings row: a press focuses it, as Swift's rows take the focus.
const SETTING: pxui::Pressable<'static> = PLAIN.focus_on_click(true);
fn entrance(ui: &mut Ui, view: &Handle, state: &ShellState, index: usize, phone: bool) {
    if ui.state(view, -1) == state.entry_revision as i64 {
        return;
    }
    ui.set_state(view, state.entry_revision as i64);
    let (from, timing, delay) = if let Some(pose) = motion::reduced(ui, 0.0, false) {
        (pose, motion::Timing::new(motion::REDUCED, 0.0), 0.0)
    } else if phone {
        (
            motion::Pose {
                y: 10.0,
                opacity: if index < 2 { 1.0 } else { 0.0 },
                ..motion::Pose::REST
            },
            motion::TOW,
            motion::beat(index),
        )
    } else if state.privacy_visible || state.entry_side < 0.0 {
        (
            motion::step(0.0, state.entry_side, None),
            motion::TOW,
            motion::beat(index),
        )
    } else {
        (motion::section(0.0, 0), motion::ENTER, motion::beat(index))
    };
    let curve = timing.curve();
    let end = timing.seconds + delay;
    ui.animate_keys(
        view,
        &[
            Keyframe::offset(0.0, from.x, from.y).curve(curve),
            Keyframe::opacity(0.0, from.opacity).curve(curve),
            Keyframe::offset(delay, from.x, from.y).curve(curve),
            Keyframe::opacity(delay, from.opacity).curve(curve),
            Keyframe::offset(end, 0.0, 0.0).curve(curve),
            Keyframe::opacity(end, 1.0).curve(curve),
        ],
        &pxui::Keyframes::DEFAULT,
    );
}

pub(super) fn view(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    state: &ShellState,
    width: f32,
    intent: &mut Option<Intent>,
) {
    let compact = compact(ui);
    ui.view_of("settings-content", &motion::always(), |ui| {
        let page = ui.node(
            if state.privacy_visible {
                "privacy-page"
            } else {
                "settings-page"
            },
            Node::column()
                .w(Size::Grow)
                .h(Size::Grow)
                .flags(Flags::SCROLL | Flags::CLIP),
        );
        let phone_settings = compact && !state.privacy_visible;
        if phone_settings && ui.state(&page, 0) == 0 {
            ui.set_state(&page, 1);
            ui.set_scroll_offset(&page, state.settings_offset.get());
        }
        ui.set_role(&page, Role::Group, pxui::A11yStates::NONE);
        ui.a11y_name(
            &page,
            if state.privacy_visible {
                "About and Privacy"
            } else {
                "Settings"
            },
        );
        ui.within(&page, &mut |ui| {
            let step =
                state.privacy_visible && state.pages.travelling() && !ui.tokens().reduced_motion;
            if compact || state.privacy_visible {
                let back = if compact {
                    SETTINGS_BACK.size(Size::Px(77.0), Size::Px(44.0))
                } else {
                    SETTINGS_BACK
                        .size(Size::Px(89.0), Size::Px(40.0))
                        .icon_size(16.0)
                        .pad(Edges::new(26.0, 20.0, 0.0, 0.0))
                        .label(BODY_DIM.role(Role::Unknown))
                };
                if compact {
                    spacer(ui, "back-top", 10.0);
                }
                let back = ui.view_of("settings-back", &motion::always(), |ui| {
                    if ui.button("back", "Back", &back).clicked {
                        *intent = Some(if state.privacy_visible {
                            Intent::ClosePrivacy
                        } else {
                            Intent::CloseSettings
                        });
                    }
                });
                ui.set_node_layout(&back, &Node::row().w(Size::Grow).h(Size::Fit));
                if step {
                    entrance(ui, &back, state, 0, compact);
                }
            }
            let inset = if compact { 16.0 } else { 32.0 };
            let mut draw = |ui: &mut Ui| {
                ui.column(COLUMN.w_px(width.min(720.0)).pad_x(inset), |ui| {
                    body(ui, state, player, intent, inset);
                });
            };
            if state.privacy_visible {
                let content = ui.view_of("privacy-body", &motion::always(), &mut draw);
                ui.set_node_layout(&content, &COLUMN);
                if step {
                    entrance(ui, &content, state, 1, compact);
                }
            } else {
                draw(ui);
            }
        });
        if phone_settings && matches!(intent, Some(Intent::ShowPrivacy)) {
            state.settings_offset.set(ui.scroll(&page).settled);
        }
    });
}

fn body(
    ui: &mut Ui,
    state: &ShellState,
    player: &PlayerView<'_>,
    intent: &mut Option<Intent>,
    inset: f32,
) {
    let compact = compact(ui);
    let mut index = 0;
    let moving = state.pages.travelling();
    let animate = if state.privacy_visible {
        false
    } else if moving {
        state.entry_side > 0.0 && !ui.tokens().reduced_motion
    } else {
        !compact
    };
    let mut part = |ui: &mut Ui, key: &'static str, build: &mut dyn FnMut(&mut Ui)| {
        let row = ui.view_of(key, &motion::always(), build);
        if animate {
            entrance(ui, &row, state, index, compact);
        } else {
            ui.set_state(&row, state.entry_revision as i64);
        }
        index += 1;
    };
    part(ui, "settings-title", &mut |ui| {
        if !compact {
            spacer(ui, "head-top", 28.0);
        }
        let title = if state.privacy_visible {
            "LocalWave"
        } else {
            "Settings"
        };
        ui.label(
            title,
            (if compact { PAGE_TITLE } else { DESKTOP_TITLE }).role(Role::Heading),
        );
        if state.privacy_visible {
            spacer(ui, "subtitle-gap", 6.0);
            ui.label("A music player for your files.", BODY_DIM.grow());
        }
        spacer(ui, "head-bottom", if compact { 14.0 } else { 18.0 });
    });
    let read = COLUMN
        .max_w(640.0 - 2.0 * inset)
        .padding(Edges::new(0.0, 20.0, 0.0, 32.0));
    if state.privacy_visible {
        part(ui, "privacy", &mut |ui| privacy(ui, read, player, intent));
    } else {
        let settings = player.settings;
        part(ui, "ahead", &mut |ui| {
            rule(ui, "top-line", false);
            let ahead = SWITCH.detail("Fetch the next two cloud songs in the queue");
            if ui
                .toggle(
                    "download-ahead",
                    "Download ahead",
                    settings.download_ahead,
                    &ahead,
                )
                .changed
            {
                *intent = Some(Intent::Setting(Change::ToggleDownloadAhead));
            }
        });

        if compact {
            let files = SWITCH.detail("Covers, logs and text in folders");
            if ui
                .toggle(
                    "show-non-audio",
                    "Show non-audio files",
                    settings.show_non_audio,
                    &files,
                )
                .changed
            {
                *intent = Some(Intent::Setting(Change::ToggleShowNonAudio));
            }
        }
        let cache_detail = match settings.cache_gb {
            2 => "2 GB limit · Oldest unpinned downloads go first",
            32 => "32 GB limit · Oldest unpinned downloads go first",
            _ => "Oldest unpinned downloads go first",
        };
        let choice = if compact {
            ROW.axis(Axis::Column)
                .gap(4.0)
                .align(Align::Start)
                .padding(Edges::new(0.0, 10.0, 0.0, 5.0))
        } else {
            ROW
        }
        .role(Role::Group);
        part(ui, "space", &mut |ui| {
            let cache = ui.pressable("cache", choice, &SETTING, |ui, _| {
                labels(ui, "Offline space", cache_detail);
                let current = CACHE_SEGMENTS
                    .iter()
                    .position(|s| s.id == Some(settings.cache_gb));
                chips(
                    ui,
                    "cache-size",
                    &CACHE_SEGMENTS,
                    current,
                    Change::CacheGB,
                    SettingsMenu::Cache,
                    intent,
                );
            });
            setting_row(ui, &cache, "Offline space", SettingsMenu::Cache, intent);
        });
        part(ui, "look", &mut |ui| {
            let appearance = ui.pressable("appearance", choice, &SETTING, |ui, _| {
                labels(ui, "Appearance", "");
                let current = APPEARANCES.iter().position(|a| *a == settings.appearance);
                chips(
                    ui,
                    "appearance-chips",
                    &APPEARANCE_SEGMENTS,
                    current,
                    |id| Change::Appearance(APPEARANCES[id as usize]),
                    SettingsMenu::Appearance,
                    intent,
                );
            });
            setting_row(
                ui,
                &appearance,
                "Appearance",
                SettingsMenu::Appearance,
                intent,
            );
        });
        part(ui, "motion", &mut |ui| {
            let system = ui.tokens().reduced_motion && !settings.reduce_motion;
            let still = SWITCH.detail(if system {
                "Your system asks for it already"
            } else {
                "Screens change without moving"
            });
            if ui
                .toggle(
                    "reduce-motion",
                    "Reduce motion",
                    system || settings.reduce_motion,
                    &still,
                )
                .changed
            {
                *intent = Some(Intent::Setting(Change::ToggleReduceMotion));
            }
        });
        part(ui, "scan", &mut |ui| {
            let rescan = if player.files.is_some_and(|files| files.busy) {
                RESCAN.detail("Scanning…")
            } else {
                RESCAN
            };
            if ui.button("rescan", "Rescan all sources", &rescan).clicked {
                *intent = Some(Intent::Files(crate::files::Request::RescanAll));
            }
        });
        if !state.app_version.is_empty() {
            part(ui, "version", &mut |ui| {
                let row = ui.row(ROW, |ui| {
                    ui.label("Version", LEAD_INK.grow());
                    ui.label(&state.app_version, MONO_TEXT);
                });
                hairline(ui, &row);
            });
        }
        part(ui, "getting-started", &mut |ui| {
            spacer(ui, "prototype-gap", 28.0);
            ui.label(
                if cfg!(debug_assertions) {
                    "Prototype only"
                } else {
                    "Getting started"
                },
                TEXT_13
                    .grow()
                    .weight(500)
                    .color(SECONDARY)
                    .role(Role::Heading),
            );
            spacer(ui, "controls-gap", 6.0);
            rule(ui, "prototype-top-line", false);
            if cfg!(debug_assertions)
                && ui
                    .toggle(
                        "simulate-no-network",
                        "Simulate no network",
                        settings.simulate_no_network,
                        &SWITCH.detail("Shows skipped songs and waiting downloads"),
                    )
                    .changed
            {
                *intent = Some(Intent::Setting(Change::ToggleNoNetwork));
            }
            if ui
                .button(
                    "show-first-start",
                    "Show the first start",
                    &RESCAN.detail("What a new user sees"),
                )
                .clicked
            {
                *intent = Some(Intent::ShowFirstStart);
            }
        });
        part(ui, "description", &mut |ui| {
            ui.column(read.gap(10.0), |ui| {
                ui.label(STORAGE, COPY);
                if !player.cache_usage.is_empty() {
                    ui.label(player.cache_usage, MONO_TEXT.grow());
                }
                if ui
                    .button(
                        "about-privacy",
                        "About & Privacy",
                        &SETTINGS_LINK.size(Size::Fit, Size::Px(if compact { 44.0 } else { 21.0 })),
                    )
                    .clicked
                {
                    *intent = Some(Intent::ShowPrivacy);
                }
                if !player.settings_message.is_empty() {
                    ui.label(player.settings_message, NOTICE);
                }
                if !player.message.is_empty() {
                    ui.label(player.message, NOTICE);
                }
            });
        });
    }
    if !compact {
        spacer(ui, "settings-bottom", 40.0);
    }
}

fn privacy(ui: &mut Ui, read: Node, player: &PlayerView<'_>, intent: &mut Option<Intent>) {
    let paragraphs = [
        (
            "Your library stays on this device",
            "LocalWave stores song metadata, artwork, playlists, Favorites, playback settings, folder bookmarks and cached audio locally. It does not send your music or listening history to the developer and includes no advertising or analytics service.",
        ),
        (
            label("Files and iCloud Drive", "Files and cloud folders"),
            label(
                "Files you select from iCloud Drive or another provider may need downloading through that provider. LocalWave does not receive your Apple Account password.",
                "Files you select from synced or mounted cloud folders may need downloading by the provider before you can play them. LocalWave does not receive your password for those files.",
            ),
        ),
        (
            "Removing your data",
            "Removing a library entry removes its database record; cached audio or artwork may remain. Removing LocalWave’s local app data erases its library and logs. Your original files stay where they are.",
        ),
    ];
    ui.column(read, |ui| {
        for (index, (title, body)) in paragraphs.into_iter().enumerate() {
            ui.id(index as u64, |ui| {
                if index > 0 {
                    spacer(ui, "section-gap", 22.0);
                }
                ui.label(title, LEAD_INK.weight(500).grow().role(Role::Heading));
                spacer(ui, "body-gap", 4.0);
                ui.label(body, COPY);
            });
        }
        spacer(ui, "links-gap", 10.0);
        ui.row(Node::row().w(Size::Grow).h_px(44.0).gap(24.0), |ui| {
            if ui
                .button(
                    "full-privacy-policy",
                    "Full privacy policy",
                    &SETTINGS_LINK.size(Size::Px(112.0), Size::Px(44.0)),
                )
                .clicked
            {
                *intent = Some(Intent::PrivacyPolicy);
            }
            if ui
                .button(
                    "support",
                    "Support",
                    &SETTINGS_LINK.size(Size::Px(51.0), Size::Px(44.0)),
                )
                .clicked
            {
                *intent = Some(Intent::Support);
            }
        });
        if !player.message.is_empty() {
            ui.label(player.message, NOTICE);
        }
    });
}
pub(super) fn popup(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    menu: SettingsMenu,
    at: (f32, f32),
    intent: &mut Option<Intent>,
) {
    let s = player.settings;
    let choice = |item: MenuItem<'static>, current: bool| item.selected(current);
    let cache = [
        choice(CACHE_2, s.cache_gb == 2),
        choice(CACHE_32, s.cache_gb == 32),
    ];
    let look = [
        choice(BLUE, s.signal == Signal::Blue),
        choice(RED, s.signal == Signal::Red),
        choice(GREEN, s.signal == Signal::Green),
        choice(MONO, s.signal == Signal::Mono),
        choice(MOTION, s.reduce_motion),
    ];
    let rows: &[MenuItem] = if menu == SettingsMenu::Cache {
        &cache
    } else {
        &look
    };
    let menu = action_menu::show(ui, "settings-menu", at, rows, &CHOICES);
    if let Some(id) = menu.chosen_id {
        *intent = Some(Intent::Setting(match id {
            2 | 32 => Change::CacheGB(id),
            BLUE_ID => Change::Signal(Signal::Blue),
            RED_ID => Change::Signal(Signal::Red),
            GREEN_ID => Change::Signal(Signal::Green),
            MONO_ID => Change::Signal(Signal::Mono),
            _ => Change::ToggleReduceMotion,
        }));
    }
    if menu.dismissed && intent.is_none() {
        *intent = Some(Intent::CloseSettingsMenu);
    }
}
/// The settings choice menus: the current choice on the selected fill (`MENU_CHOICE`), rows focused by a press.
const CHOICES: Menu<'static> = super::songs::MENU
    .w_px(220.0)
    .name("Settings options")
    .variant(MENU_CHOICE)
    .focus_on_click(true);
// The choices; a cache row's id is its size in GB.
const CACHE_2: MenuItem = MenuItem::new("Use 2 GB").id(2);
const CACHE_32: MenuItem = MenuItem::new("Use 32 GB").id(32);
const BLUE_ID: i64 = 100;
const RED_ID: i64 = 101;
const GREEN_ID: i64 = 102;
const MONO_ID: i64 = 103;
const BLUE: MenuItem = MenuItem::new("Use blue signal").id(BLUE_ID);
const RED: MenuItem = MenuItem::new("Use red signal").id(RED_ID);
const GREEN: MenuItem = MenuItem::new("Use green signal").id(GREEN_ID);
const MONO: MenuItem = MenuItem::new("Use monochrome signal").id(MONO_ID);
const MOTION: MenuItem = MenuItem::new("Reduce motion").id(104);

#[cfg(test)]
mod tests {
    use super::*;
    use pxui::{Event, FrameIn, Platform};

    fn build(
        ui: &mut Ui,
        state: &ShellState,
        player: &PlayerView<'_>,
        position: f64,
        frame: &FrameIn,
    ) -> Option<Intent> {
        static CATALOG: std::sync::LazyLock<crate::catalog::Catalog> =
            std::sync::LazyLock::new(|| {
                crate::tests::prepared(vec![lw_core::Song {
                    id: Some(7),
                    title: "Selected song".into(),
                    ..Default::default()
                }])
            });
        let mut intent = None;
        crate::testing::frame(ui, frame, &mut |ui| {
            crate::shell(ui, player, position, &CATALOG, state, &mut intent)
        })
        .unwrap();
        intent
    }
    fn point(ui: &Ui, name: &str) -> (f64, f64) {
        let rect = ui
            .a11y_nodes()
            .iter()
            .find(|node| {
                ui.a11y_name_of(node) == name
                    && (node.is_role(Role::Button)
                        || node.is_role(Role::Toggle)
                        || node.is_role(Role::Radio))
            })
            .unwrap_or_else(|| panic!("missing {name}"))
            .rect;
        (
            f64::from(rect.x + rect.w * 0.5),
            f64::from(rect.y + rect.h * 0.5),
        )
    }
    fn send(
        ui: &mut Ui,
        state: &ShellState,
        player: &PlayerView<'_>,
        frame: &mut FrameIn,
        event: Event,
    ) -> Option<Intent> {
        frame.wire.time += 0.02;
        // a copy that borrows the event for this call only
        let mut input = *frame;
        input = input.events(std::slice::from_ref(&event));
        build(ui, state, player, 0.0, &input)
    }
    fn click(
        ui: &mut Ui,
        state: &ShellState,
        player: &PlayerView<'_>,
        frame: &mut FrameIn,
        at: (f64, f64),
        button: u32,
    ) -> Option<Intent> {
        let mut result = None;
        for kind in [
            input::wire::POINTER_MOVED,
            input::wire::POINTER_PRESSED,
            input::wire::POINTER_RELEASED,
        ] {
            let next = send(
                ui,
                state,
                player,
                frame,
                Event::pointer(kind, button, at.0, at.1),
            );
            if next.is_some() {
                result = next;
            }
        }
        result
    }
    #[test]
    fn settings_choices_accept_a_press_while_printing() {
        let player = PlayerView::default();
        for (menu, name, change) in [
            (
                SettingsMenu::Appearance,
                "Use monochrome signal",
                Change::Signal(Signal::Mono),
            ),
            (SettingsMenu::Cache, "Use 32 GB", Change::CacheGB(32)),
        ] {
            let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
            ui.set_a11y(true);
            let mut state = ShellState::default();
            state.apply(Intent::ShowSettings);
            let mut frame = FrameIn::new(1440.0, 872.0).time(1.0);
            build(&mut ui, &state, &player, 0.0, &frame);
            state.apply(Intent::SettingsMenu(menu, (500.0, 300.0)));
            frame.wire.time = 2.0;
            for _ in 0..3 {
                build(&mut ui, &state, &player, 0.0, &frame);
            }
            frame.wire.time += 0.08;
            build(&mut ui, &state, &player, 0.0, &frame);
            let row = pxui::testing::find(&ui, Role::Toggle, name).unwrap();
            assert!(
                row.w > 100.0 && row.w < 210.0,
                "choice still moving: {row:?}"
            );
            let (x, y) = point(&ui, name);
            let event = |kind| Event::pointer(kind, 0, x, y);
            frame.wire.time += 0.0083;
            let press = [
                event(input::wire::POINTER_MOVED),
                event(input::wire::POINTER_PRESSED),
            ];
            assert_eq!(
                build(&mut ui, &state, &player, 0.0, &frame.events(&press)),
                None
            );
            assert_eq!(
                send(
                    &mut ui,
                    &state,
                    &player,
                    &mut frame,
                    event(input::wire::POINTER_RELEASED)
                ),
                Some(Intent::Setting(change)),
            );
        }
    }

    #[test]
    fn phone_settings_choices_accept_taps_outside_the_visible_chip() {
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let mut state = ShellState::default();
        state.apply(Intent::ShowSettings);
        let player = PlayerView {
            initialized: true,
            ..Default::default()
        };
        let mut frame = FrameIn::new(375.0, 812.0).reduced_motion(true);
        build(&mut ui, &state, &player, 0.0, &frame);
        let chip = |name| {
            ui.a11y_nodes()
                .iter()
                .find(|node| node.is_role(Role::Radio) && ui.a11y_name_of(node) == name)
                .unwrap()
                .rect
        };
        for name in [
            "Use 4 GB",
            "Use 8 GB",
            "Use 16 GB",
            "Use system appearance",
            "Use light appearance",
            "Use dark appearance",
        ] {
            let rect = chip(name);
            assert!(rect.w >= 44.0 && rect.h >= 44.0, "{name}: {rect:?}");
        }
        let rect = chip("Use 4 GB");
        let at = (f64::from(rect.x + rect.w / 2.0), f64::from(rect.y + 2.0));
        assert_eq!(
            click(&mut ui, &state, &player, &mut frame, at, 0),
            Some(Intent::Setting(Change::CacheGB(4)))
        );
    }

    #[test]
    fn switch_slides_twenty_points_unless_motion_is_reduced() {
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        let mut draw = |time, on, reduced| {
            let mut frame = FrameIn::new(360.0, 100.0).reduced_motion(reduced);
            frame.wire.time = time;
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                ui.toggle("test", "Download ahead", on, &SWITCH);
            })
            .unwrap();
            let track = ui
                .layers()
                .flat_map(|l| l.instances.iter())
                .find(|i| i.rect[2] - i.rect[0] == 48.0 && i.rect[3] - i.rect[1] == 28.0)
                .unwrap()
                .color[0];
            let x = ui
                .layers()
                .flat_map(|l| l.instances.iter())
                .map(|i| i.rect)
                .find(|r| r[2] - r[0] == 22.0 && r[3] - r[1] == 22.0)
                .unwrap()[0];
            (x, track)
        };
        let off = draw(0.0, false, false);
        let start = draw(0.1, true, false);
        let mid = draw(0.16, true, false);
        let end = draw(0.35, true, false);
        assert_eq!(start, off);
        assert_eq!(end, (off.0 + 20.0, 0x11));
        assert!(
            mid.0 > off.0 && mid.0 < end.0 && mid.1 < off.1 && mid.1 > end.1,
            "{mid:?}"
        );
        assert_eq!(draw(0.4, false, true), off);
    }
    #[test]
    fn first_start_preview_returns_without_changing_the_library() {
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let mut state = ShellState {
            selected: Some(0),
            ..Default::default()
        };
        state.apply(Intent::ShowSettings);
        let mut player = PlayerView {
            initialized: true,
            ..Default::default()
        };
        player.settings.did_start = true;
        let mut frame = FrameIn::new(1440.0, 900.0).time(0.0);
        build(&mut ui, &state, &player, 0.0, &frame);
        frame.wire.time = 0.8;
        build(&mut ui, &state, &player, 0.0, &frame);
        let at = point(&ui, "Show the first start");
        assert_eq!(
            click(&mut ui, &state, &player, &mut frame, at, 0),
            Some(Intent::ShowFirstStart)
        );
        state.apply(Intent::ShowFirstStart);
        build(&mut ui, &state, &player, 0.0, &frame);
        frame.wire.time = 1.65;
        build(&mut ui, &state, &player, 0.0, &frame);
        point(&ui, "Choose a folder");
        let leave = point(&ui, "Explore the library");
        assert_eq!(
            click(&mut ui, &state, &player, &mut frame, leave, 0),
            Some(Intent::ShowSettings)
        );
        state.apply(Intent::ShowSettings);
        assert!(state.settings_visible && !state.first_start_preview);
        assert_eq!(state.selected, Some(0));
        assert_eq!(state.route, Route::Songs);
        assert!(!state.explored);
    }

    #[test]
    fn about_keeps_the_outgoing_page_inert_on_desktop_and_phone() {
        for width in [390.0, 1440.0] {
            let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
            ui.set_a11y(true);
            let mut state = ShellState::default();
            state.apply(Intent::ShowSettings);
            let player = PlayerView {
                initialized: true,
                ..Default::default()
            };
            let mut frame = FrameIn::new(width, 844.0);
            let paint = |ui: &mut Ui, state: &ShellState, frame: &mut FrameIn, time| {
                frame.wire.time = time;
                build(ui, state, &player, 0.0, frame);
            };
            paint(&mut ui, &state, &mut frame, 0.0);
            paint(&mut ui, &state, &mut frame, 0.6);
            state.apply(Intent::ShowPrivacy);
            paint(&mut ui, &state, &mut frame, 1.0);
            paint(&mut ui, &state, &mut frame, 1.16);
            assert!(state.pages.travelling(), "{width}");
            assert!(!ui.a11y_nodes().iter().any(|node| {
                node.is_role(Role::Toggle) && ui.a11y_name_of(node) == "Download ahead"
            }));
            let (moving, _) = point(&ui, "Support");
            paint(&mut ui, &state, &mut frame, 1.9);
            let (rest, _) = point(&ui, "Support");
            assert!(moving > rest, "{width}: {moving} vs {rest}");
            assert!(moving < rest + f64::from(width));
            assert!(!state.pages.travelling());
            state.apply(Intent::ClosePrivacy);
            paint(&mut ui, &state, &mut frame, 2.0);
            paint(&mut ui, &state, &mut frame, 2.16);
            assert!(state.pages.travelling());
            assert!(
                !ui.a11y_nodes()
                    .iter()
                    .any(|node| ui.a11y_name_of(node) == "Support")
            );
            paint(&mut ui, &state, &mut frame, 2.9);
            assert!(!state.pages.travelling());
            point(&ui, "Download ahead");
        }
    }

    #[test]
    fn settings_navigation_controls_context_choices_and_privacy_keep_library_selection() {
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let mut state = ShellState {
            selected: Some(0),
            ..Default::default()
        };
        state.apply(Intent::ShowSettings);
        let mut player = PlayerView {
            initialized: true,
            cache_usage: "0 bytes used",
            ..Default::default()
        };
        let mut frame = FrameIn::new(1440.0, 872.0);
        for _ in 0..3 {
            build(&mut ui, &state, &player, 0.0, &frame);
        }
        let at = point(&ui, "Download ahead");
        assert_eq!(
            click(&mut ui, &state, &player, &mut frame, at, 0),
            Some(Intent::Setting(Change::ToggleDownloadAhead))
        );
        player.settings = player
            .settings
            .applying(Change::ToggleDownloadAhead)
            .unwrap();
        let key = Event::key(input::wire::KEY_PRESSED, input::Key::Enter.code());
        assert_eq!(
            send(&mut ui, &state, &player, &mut frame, key),
            Some(Intent::Setting(Change::ToggleDownloadAhead)),
            "Enter must activate the focused setting, without playing the selected song"
        );
        send(
            &mut ui,
            &state,
            &player,
            &mut frame,
            Event::key(input::wire::KEY_RELEASED, input::Key::Enter.code()),
        );
        let at = point(&ui, "Use 16 GB");
        assert_eq!(
            click(&mut ui, &state, &player, &mut frame, at, 0),
            Some(Intent::Setting(Change::CacheGB(16)))
        );
        let at = point(&ui, "Use system appearance");
        let intent = click(&mut ui, &state, &player, &mut frame, at, 1).unwrap();
        assert!(matches!(
            intent,
            Intent::SettingsMenu(SettingsMenu::Appearance, _)
        ));
        state.apply(intent);
        for _ in 0..3 {
            build(&mut ui, &state, &player, 0.0, &frame);
        }
        frame.wire.time += f64::from(crate::motion::TOW.seconds);
        build(&mut ui, &state, &player, 0.0, &frame);
        let at = point(&ui, "Use red signal");
        let intent = click(&mut ui, &state, &player, &mut frame, at, 0).unwrap();
        assert_eq!(intent, Intent::Setting(Change::Signal(Signal::Red)));
        assert!(!state.apply(intent));
        assert!(state.settings_menu.is_none());
        let at = point(&ui, "Use 8 GB");
        let next_menu = send(
            &mut ui,
            &state,
            &player,
            &mut frame,
            Event::pointer(input::wire::POINTER_PRESSED, 1, at.0, at.1),
        );
        assert!(
            matches!(
                next_menu,
                Some(Intent::SettingsMenu(SettingsMenu::Cache, _))
            ),
            "the next press after accepting a menu must reach Settings"
        );
        state.apply(next_menu.unwrap());
        send(
            &mut ui,
            &state,
            &player,
            &mut frame,
            Event::pointer(input::wire::POINTER_RELEASED, 1, at.0, at.1),
        );
        for _ in 0..3 {
            build(&mut ui, &state, &player, 0.0, &frame);
        }
        let at = point(&ui, "Use 32 GB");
        assert_eq!(
            click(&mut ui, &state, &player, &mut frame, at, 0),
            Some(Intent::Setting(Change::CacheGB(32)))
        );
        state.apply(Intent::CloseSettingsMenu);
        state.apply(Intent::ShowPrivacy);
        frame.wire.width = 640.0;
        let start = frame.wire.time;
        for offset in [0.0, 0.5, 1.0] {
            frame.wire.time = start + offset;
            build(&mut ui, &state, &player, 0.0, &frame);
        }
        let paragraph = ui
            .a11y_nodes()
            .iter()
            .find(|node| {
                ui.a11y_name_of(node)
                    .starts_with("LocalWave stores song metadata")
            })
            .unwrap();
        assert!(
            paragraph.rect.h > 40.0,
            "privacy text must wrap: {:?}",
            paragraph.rect
        );
        assert!(paragraph.rect.x >= 0.0 && paragraph.rect.x + paragraph.rect.w <= 640.1);
        assert!(
            ui.a11y_nodes()
                .iter()
                .any(|node| ui.a11y_name_of(node) == "Full privacy policy")
        );
        assert!(
            ui.a11y_nodes()
                .iter()
                .any(|node| ui.a11y_name_of(node) == "Support")
        );
        for (name, action) in [
            ("Full privacy policy", Intent::PrivacyPolicy),
            ("Support", Intent::Support),
            ("Back", Intent::ClosePrivacy),
        ] {
            let at = point(&ui, name);
            assert_eq!(
                click(&mut ui, &state, &player, &mut frame, at, 0),
                Some(action),
                "{name}"
            );
        }
        state.apply(Intent::ClosePrivacy);
        state.apply(Intent::CloseSettings);
        assert_eq!(state.selected, Some(0));
        assert_eq!(state.route, Route::Songs);
        send(
            &mut ui,
            &state,
            &player,
            &mut frame,
            Event::key(input::wire::KEY_PRESSED, input::Key::Meta.code()),
        );
        assert_eq!(
            send(
                &mut ui,
                &state,
                &player,
                &mut frame,
                Event::key(input::wire::KEY_PRESSED, ',' as u32)
            ),
            Some(Intent::ShowSettings)
        );
        state.apply(Intent::SettingsMenu(SettingsMenu::Cache, (f32::NAN, 0.0)));
        assert!(state.settings_menu.is_none());
    }
    #[test]
    fn settings_and_context_menus_reuse_warm_views_and_allocate_nothing() {
        mem_sys::set_peer(pxui::library_counter);
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        let mut state = ShellState::default();
        state.apply(Intent::ShowSettings);
        let mut player = PlayerView {
            initialized: true,
            cache_usage: "0 bytes used",
            ..Default::default()
        };
        let mut frame = FrameIn::new(1440.0, 872.0);
        for round in 0..8 {
            mem_sys::local_reset();
            let mut trace = [(0u64, 0u64); 18];
            let mut index = 0usize;
            for cache_gb in [2, 32] {
                player.settings.cache_gb = cache_gb;
                for menu in [
                    None,
                    Some(SettingsMenu::Cache),
                    Some(SettingsMenu::Appearance),
                ] {
                    state.settings_menu = menu.map(|menu| (menu, (500.0, 200.0)));
                    state.revision += 1;
                    for _ in 0..3 {
                        player.cache_usage = ["0 bytes used", "6.6 MB used"][index % 2];
                        player.revision += 1;
                        let position = player.revision as f64;
                        frame.wire.time += 0.02;
                        let own = mem_sys::own(mem_sys::COUNT_LOCAL_ALLOCS);
                        let peer = pxui::library_counter(mem_sys::COUNT_LOCAL_ALLOCS);
                        build(&mut ui, &state, &player, position, &frame);
                        trace[index] = (
                            mem_sys::own(mem_sys::COUNT_LOCAL_ALLOCS) - own,
                            pxui::library_counter(mem_sys::COUNT_LOCAL_ALLOCS) - peer,
                        );
                        index += 1;
                    }
                }
            }
            if round >= 3 {
                assert_eq!(
                    mem_sys::local_alloc_count(),
                    0,
                    "settings/menu warm rebuild round {round}: own/peer={trace:?}"
                );
            }
        }
    }
    #[test]
    fn compact_settings_add_phone_rows_and_stack_choices_without_warm_allocations() {
        mem_sys::set_peer(pxui::library_counter);
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let mut state = ShellState::default();
        state.set_app_version("1.0.1 (22)".into());
        state.apply(Intent::ShowSettings);
        let player = PlayerView {
            initialized: true,
            cache_usage: "6.6 MB used",
            ..Default::default()
        };
        let mut frame = FrameIn::new(390.0, 844.0);
        for time in [0.0, 0.3, 0.6] {
            frame.wire.time = time;
            build(&mut ui, &state, &player, 0.0, &frame);
        }
        assert!(
            ui.a11y_nodes()
                .iter()
                .any(|node| ui.a11y_name_of(node) == "1.0.1 (22)")
        );
        let at = point(&ui, "Show non-audio files");
        assert_eq!(
            click(&mut ui, &state, &player, &mut frame, at, 0),
            Some(Intent::Setting(Change::ToggleShowNonAudio))
        );
        for (name, expected) in [
            ("Reduce motion", Intent::Setting(Change::ToggleReduceMotion)),
            (
                "Rescan all sources",
                Intent::Files(crate::files::Request::RescanAll),
            ),
            ("Use 8 GB", Intent::Setting(Change::CacheGB(8))),
        ] {
            let at = point(&ui, name);
            assert_eq!(
                click(&mut ui, &state, &player, &mut frame, at, 0),
                Some(expected)
            );
        }
        let label = ui
            .a11y_nodes()
            .iter()
            .find(|n| ui.a11y_name_of(n) == "Offline space")
            .unwrap()
            .rect;
        assert_eq!((label.x, label.w), (16.0, 358.0));
        let segment = ui
            .a11y_nodes()
            .iter()
            .find(|n| ui.a11y_name_of(n) == "Use 8 GB")
            .unwrap()
            .rect;
        assert!(
            segment.x < label.x + label.w * 0.4 && segment.y >= label.y + 39.0,
            "{label:?} {segment:?}"
        );
        if cfg!(debug_assertions) {
            let at = point(&ui, "Simulate no network");
            assert_eq!(
                click(&mut ui, &state, &player, &mut frame, at, 0),
                Some(Intent::Setting(Change::ToggleNoNetwork))
            );
        }
        send(
            &mut ui,
            &state,
            &player,
            &mut frame,
            Event::pointer(pxui::Event::POINTER_MOVED, 0, 190.0, 640.0),
        );
        send(
            &mut ui,
            &state,
            &player,
            &mut frame,
            Event::pointer(pxui::Event::SCROLLED, 0, 0.0, -12.0),
        );
        frame.wire.time += 0.5;
        build(&mut ui, &state, &player, 0.0, &frame);
        let at = point(&ui, "About & Privacy");
        assert_eq!(
            click(&mut ui, &state, &player, &mut frame, at, 0),
            Some(Intent::ShowPrivacy),
            "After scrolling to About & Privacy at {at:?}"
        );
        assert!(state.settings_offset.get() > 0.0);
        state.apply(Intent::ShowPrivacy);
        build(&mut ui, &state, &player, 0.0, &frame);
        frame.wire.time += 0.65;
        build(&mut ui, &state, &player, 0.0, &frame);
        state.apply(Intent::ClosePrivacy);
        build(&mut ui, &state, &player, 0.0, &frame);
        frame.wire.time += 0.65;
        build(&mut ui, &state, &player, 0.0, &frame);
        assert!((point(&ui, "About & Privacy").1 - at.1).abs() < 0.5);
        for round in 0..5 {
            mem_sys::local_reset();
            for _ in 0..10 {
                build(&mut ui, &state, &player, 0.0, &frame);
            }
            if round >= 3 {
                assert_eq!(
                    mem_sys::local_alloc_count(),
                    0,
                    "warm compact settings allocate"
                );
            }
        }
    }

    #[test]
    fn desktop_settings_keep_rescan_and_hide_the_phone_only_row() {
        mem_sys::set_peer(pxui::library_counter);
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let mut state = ShellState::default();
        state.set_app_version("1.0.1 (22)".into());
        state.apply(Intent::ShowSettings);
        let player = PlayerView {
            initialized: true,
            ..Default::default()
        };
        let mut frame = FrameIn::new(1440.0, 872.0);
        for _ in 0..3 {
            build(&mut ui, &state, &player, 0.0, &frame);
        }
        assert!(
            ui.a11y_nodes()
                .iter()
                .any(|node| ui.a11y_name_of(node) == "1.0.1 (22)")
        );
        assert!(
            !ui.a11y_nodes()
                .iter()
                .any(|n| ui.a11y_name_of(n) == "Show non-audio files")
        );
        let at = point(&ui, "Rescan all sources");
        assert_eq!(
            click(&mut ui, &state, &player, &mut frame, at, 0),
            Some(Intent::Files(crate::files::Request::RescanAll))
        );
    }
}
