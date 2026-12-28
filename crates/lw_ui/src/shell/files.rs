use super::*;
use crate::FilesFilter;
use crate::files::{Folder, Location, Request, ServerForm, Target};
use pxui::bodies::BodyConfig;

/// A sheet's paper card: 20-point padding, 12 between its parts.
pub(super) const SHEET: Node = Node::column()
    .w(Size::Grow)
    .h(Size::Fit)
    .gap(12.0)
    .pad(20.0)
    .look(PAPER_FILL);
/// A folder page's Back row.
const BACK_BAR: Node = Node::row().w(Size::Grow).h(Size::Fit).align(Align::Center);
/// A folder page's tool keys, with room for a second line in a narrow workspace.
const FOLDER_TOOLS: Node = Node::row()
    .w(Size::Grow)
    .h(Size::Fit)
    .gap(8.0)
    .align(Align::Center)
    .padding(Edges::ZERO.b(14.0))
    .wrap();
const FILTERS: [FilesFilter; 3] = [FilesFilter::All, FilesFilter::Offline, FilesFilter::Cloud];

pub(super) fn popup(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    state: &ShellState,
    target: Target,
    at: (f32, f32),
    intent: &mut Option<Intent>,
) {
    let busy = player.files.is_none_or(|files| files.busy);
    let source = player
        .files
        .filter(|files| files.account == Some(target.user))
        .and_then(|files| {
            files
                .sources
                .iter()
                .find(|folder| folder.id == target.source && folder.root == target.root)
        });
    let present = source.is_some();
    let server = source.is_some_and(|source| source.is_server);
    // over a shown folder of this source the menu leads with Swift's administration action, Import folder
    let shown = player
        .files
        .and_then(|files| files.directory.as_ref())
        .map(|directory| directory.location)
        .filter(|location| location.source == target.source && location.user == target.user);
    let rescan = MenuItem::new("Rescan now")
        .id(RESCAN)
        .disabled(!(present && !busy));
    let remove = MenuItem::new("Remove source")
        .id(REMOVE)
        .disabled(!(present && !busy))
        .danger();
    let folder_rows = [
        MenuItem::new("Import folder")
            .id(IMPORT)
            .disabled(busy || shown.is_none()),
        MenuItem::new("Open folder").id(OPEN).disabled(!present),
        rescan,
        MenuItem::new("Reconnect folder…")
            .id(RECONNECT)
            .disabled(!(present && !busy)),
        remove,
    ];
    let mut server_rows = [
        MenuItem::new("Open folder").id(OPEN).disabled(!present),
        rescan,
        MenuItem::new("Back up to server").id(BACKUP).disabled(busy),
        MenuItem::new(""),
        remove,
        MenuItem::new(""),
        MenuItem::new("Edit server").id(EDIT).disabled(busy),
    ];
    if compact(ui) {
        // Keep the destructive row at the bottom of the sheet, where its confirmation starts.
        server_rows.swap(4, 6);
    }
    let rows = if server {
        &server_rows[..]
    } else {
        &folder_rows[..]
    };
    let style = source.map_or(OPTIONS, |source| OPTIONS.name(&source.name));
    let (menu, pressed) =
        action_menu::show_from_press(ui, "source-menu", at, rows, &style, state.popup_origin);
    if menu.chosen_id.is_some() {
        state.popup_pressed.set(pressed);
    }
    let location = Location {
        user: target.user,
        source: target.source,
        parent: None,
    };
    match menu.chosen_id {
        Some(OPEN) => *intent = Some(Intent::Files(Request::Browse(location))),
        Some(RESCAN) => *intent = Some(Intent::Files(Request::Rescan(location))),
        Some(RECONNECT) => *intent = Some(Intent::ReconnectSource(target)),
        Some(EDIT) => {
            *intent = source.map(|folder| Intent::EditServer(ServerForm::editing(target, folder)))
        }
        Some(BACKUP) => *intent = Some(Intent::BackupSource(target)),
        Some(IMPORT) => *intent = shown.map(|location| Intent::Files(Request::Import(location))),
        Some(_) => *intent = Some(Intent::ConfirmRemoveSource(target)),
        None => {}
    }
    if menu.dismissed && intent.is_none() {
        *intent = Some(Intent::CloseSourceMenu);
    }
}

/// The folder options menu: rows on the paper fill (`MENU_PANEL`), focused by a press.
const OPTIONS: Menu<'static> = super::songs::MENU
    .name("Folder options")
    .variant(MENU_PANEL)
    .focus_on_click(true);
// The folder options' and folder actions' row ids.
const OPEN: i64 = 0;
const RESCAN: i64 = 1;
const RECONNECT: i64 = 2;
const REMOVE: i64 = 3;
const PLAY: i64 = 4;
const SHUFFLE: i64 = 5;
const IMPORT: i64 = 6;
const BACKUP: i64 = 7;
const EDIT: i64 = 8;
const QUEUE: i64 = 9;
const LISTS: i64 = 10;
const KEEP: i64 = 11;

pub(super) fn confirm_remove(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    target: Target,
    intent: &mut Option<Intent>,
) {
    let width = sheet_width(ui);
    let folder = player.files.and_then(|files| {
        files.sources.iter().find(|folder| {
            files.account == Some(target.user)
                && folder.id == target.source
                && folder.root == target.root
        })
    });
    let enabled = folder.is_some() && player.files.is_some_and(|files| !files.busy);
    let buttons = [
        DialogButton::new("Cancel").cancel(),
        DialogButton::new("Remove")
            .danger()
            .primary()
            .disabled(!enabled),
    ];
    let sheet = ui.dialog(
        "remove-source",
        if folder.is_some_and(|folder| folder.is_server) {
            "Remove server?"
        } else {
            "Remove folder?"
        },
        &buttons,
        &Dialog::DEFAULT.variant(variant::LIST_DIALOG).w_px(width),
        &mut |ui| {
            let name = folder.map_or(
                "This folder changed. Reload folders and try again.",
                |folder| folder.name.as_str(),
            );
            action_menu::confirmation_copy(
                ui,
                name,
                "Its songs leave the library. Files are not deleted.",
                width,
            );
        },
    );
    // Swift's default action: Return confirms.
    match sheet.chosen {
        Some(1) => *intent = Some(Intent::Files(Request::Remove(target))),
        Some(_) => *intent = Some(Intent::CloseRemoveSource),
        None => {}
    }
}

/// Back (button and ⌘[): the parent folder, or the source list from a source root.
pub(super) fn up(directory: &crate::files::Directory) -> Intent {
    let location = directory.location;
    Intent::Files(directory.up.map_or(Request::Roots, |parent| {
        Request::Browse(Location {
            parent: Some(parent),
            ..location
        })
    }))
}

/// A plate key (`localwave-button` / `KEY`, its 13-point label centred): ink on the panel fill, secondary while disabled; the
/// caller sizes it (`plate_h`: 44 points on a phone, 36 on the desktop).
/// A source card's keys' text (Reconnect folder, Options): 14 points medium.
const CARD_KEY: Label = TEXT_14.weight(500);
const PLATE: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::KEY)
    .centered()
    .label(TEXT_13)
    .look(&PLATE_LOOKS);
const PLATE_LOOKS: States = PLAY_KEY_LOOKS.disabled(PANEL_FILL.text(Rgba::token(SECONDARY)));
/// `PLATE` in paper on ink (Reconnect).
const PLATE_INK: pxui::Button = PLATE.look(&PLATE_INK_LOOKS);
const PLATE_INK_LOOKS: States = PLAY_PRIMARY_LOOKS.disabled(INK_FILL.text(Rgba::token(SECONDARY)));
fn plate_h(ui: &Ui) -> f32 {
    if ui.view_size().width < compact::BREAKPOINT {
        44.0
    } else {
        36.0
    }
}
/// LocalWave's confirmation sheet (registered as `localwave-sheet`): on paper, 20 in, the 24-point title, the caller's content, then
/// the kit's buttons (`DialogConfig.built_in`, U2b.4.38), which the button body draws as the sheet's keys (`sheet_key`); `variant::FORM`
/// puts the rows 4 apart instead of 12. `variant::CHOICES` (Swift's Add music sheet): 16 in and 8 apart, the 20-point title, the
/// content, then the buttons as choices.
pub(crate) fn sheet_body(ui: &mut Ui, c: &pxui::bodies::DialogConfig) {
    if c.variant == variant::LIST_DIALOG {
        lists::dialog_body(ui, c);
        return;
    }
    let choices = c.variant == variant::CHOICES;
    ui.column(
        if choices {
            CHOICES_SHEET
        } else if c.variant == variant::FORM {
            SHEET.gap(4.0)
        } else {
            SHEET
        },
        |ui| {
            ui.label(
                c.text_of(&c.title),
                if choices {
                    SHEET_TITLE
                } else {
                    TEXT_24.grow().h_px(36.0).color(INK)
                },
            );
            ui.slot(c.content);
            if choices {
                spacer(ui, "gap", 4.0);
            }
            ui.slot(c.built_in);
        },
    );
}
/// A sheet's button (`localwave-button` with its sheet's variant: `SHEET`, `FORM`, `CHOICES`; the kit builds it, its presses, focus and
/// state): the buttons' row 40 high (a `CHOICES` sheet's a column 8 apart); a key 100 points wide (`plate_h` high), its 13-point label
/// centred in ink, the danger red or secondary while disabled; a `CHOICES` button with a detail a full-width choice, its 17-point title
/// over its detail paragraph. Both on the panel fill.
pub(super) fn sheet_key(ui: &mut Ui, c: &pxui::bodies::ButtonConfig) {
    use pxui::bodies::BodyConfig;
    let state = State::from(c.state);
    let (label, detail) = (c.text_of(&c.label), c.text_of(&c.detail));
    let choice = c.variant == variant::CHOICES && !detail.is_empty();
    // the kit's row of the buttons is each button's line
    ui.set_node_layout(
        &c.line,
        &if c.variant == variant::CHOICES {
            Node::column().w(Size::Grow).h(Size::Fit).gap(8.0)
        } else {
            Node::row().w(Size::Grow).h_px(40.0).gap(8.0)
        },
    );
    ui.set_node_layout(
        &c.row,
        &if choice {
            CHOICE
        } else {
            Node::row().w_px(100.0).h_px(plate_h(ui)).center()
        },
    );
    ui.style(&c.row, &PANEL_LOOKS, state);
    if choice {
        ui.label(label, OPTION_TITLE.role(Role::Unknown));
        settings::paragraph(ui, "detail", detail, sheet_width(ui) - 56.0, OPTION_DETAIL);
    } else {
        let ink = if state.disabled {
            SECONDARY
        } else if c.danger() {
            DANGER
        } else {
            INK
        };
        ui.label(label, TEXT_13.color(ink).role(Role::Unknown));
    }
}
/// A confirmation sheet (`localwave-sheet` / `SHEET`; its keys `sheet_key`).
pub(super) const SHEET_DIALOG: Dialog = Dialog::DEFAULT.variant(variant::SHEET);
/// The Add music sheet's card: paper, 16 in, 8 apart.
const CHOICES_SHEET: Node = Node::column()
    .w(Size::Grow)
    .h(Size::Fit)
    .gap(8.0)
    .pad(16.0)
    .look(PAPER_FILL);
/// A sheet choice: the sheet's width, 12 by 10 in, its title 2 over its detail.
const CHOICE: Node = Node::column()
    .w(Size::Grow)
    .h(Size::Fit)
    .gap(2.0)
    .pad_x(12.0)
    .pad_y(10.0);
/// A sheet's width: the view less 16 points a side, 240 to 420.
fn sheet_width(ui: &Ui) -> f32 {
    (ui.view_size().width - 32.0).clamp(240.0, 420.0)
}

/// The desktop folder page's Back (`localwave-button` / `ROW`): Swift's 16-point LW-back chevron 4 points before a secondary "Back",
/// 40 high, its icon frame 6 points left of the page's inset (where Swift's 26-point leading padding puts it).
const FILES_BACK: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::ROW)
    .size(Size::Fit, Size::Px(40.0))
    .align(Justify::Start)
    .pad(Edges::ZERO.t(40.0 - 19.6))
    .icon(icon_drawing(Icon::Back))
    .icon_size(16.0)
    .gap(4.0)
    .label(TEXT_14.color(SECONDARY).role(Role::Unknown))
    .name("Back");
/// A page title's key (Folders' "+", the server form's close): its icon in ink.
const TITLE_KEY: pxui::IconButton = ICON_44.look(&ICON_LOOKS);
/// A phone folder's 52-point keys (Shuffle, Keep offline): ink on the panel fill, paper on ink while checked (kept).
const KEY_52: pxui::IconButton = icon_key(52.0, 52.0).look(&KEY_52_LOOKS);
const KEY_52_LOOKS: States = PLAY_KEY_LOOKS.checked(INK_FILL.text(Rgba::token(PAPER)));
/// A folder page's meters (`localwave-progress` / `BAR`).
const BAR: pxui::Progress = pxui::Progress::DEFAULT.variant(variant::BAR);
/// A phone folder's All / Offline / In cloud filters (`localwave-tabs` / `MODE`, as the library modes).
const FILTER: pxui::Tabs = pxui::Tabs::DEFAULT
    .name("Availability filter")
    .variant(variant::MODE);
/// "show" after the hidden files' count (`localwave-button` / `ROW`, Swift's word key): its secondary word, 44 high.
const SHOW: pxui::Button = super::compact::list::WORD
    .pad(Edges::ZERO)
    .label(BODY_DIM)
    .name("Show non-audio files");

/// Swift's folder/file marks in the # column, drawn as outlines.
fn mark(ui: &mut Ui, directory: bool, size: f32, color: Rgba) {
    let node = ui.node("mark", Node::column().w_px(size).h_px(size));
    ui.canvas(&node, move |paint, rect| {
        if directory {
            crate::icons::folder(paint, rect, color);
            return;
        }
        let (x, y, w, h) = (
            rect.x + size * 0.1875,
            rect.y + size * 0.0625,
            size * 0.625,
            size * 0.875,
        );
        paint.fill(Rect::new(x, y, w, 1.5), Fill::new(color).fractional());
        paint.fill(
            Rect::new(x, y + h - 1.5, w, 1.5),
            Fill::new(color).fractional(),
        );
        paint.fill(Rect::new(x, y, 1.5, h), Fill::new(color).fractional());
        paint.fill(
            Rect::new(x + w - 1.5, y, 1.5, h),
            Fill::new(color).fractional(),
        );
    });
}

const ADD_STEPS: [&str; 3] = [
    "Choose a folder in Files",
    "LocalWave indexes its audio files",
    "Play your music from the library",
];

/// Fixed tracks from the folder grid, with the remaining space given to Name.
const FOLDER_TITLES: [&str; 7] = ["#", "Name", "Kind", "Size", "On device", "Time", ""];
const FOLDER_WIDE: [f32; 7] = [72.0, 0.0, 160.0, 92.0, 104.0, 84.0, 52.0];
const FOLDER_NARROW: [f32; 7] = [64.0, 0.0, 136.0, 80.0, 40.0, 64.0, 44.0];
const FOLDER_TIGHT: [f32; 7] = [50.0, 0.0, 120.0, 76.0, 32.0, 62.0, 36.0];
const AVAILABILITY: usize = 4;
const TIME: usize = 5;
const CELL_END: Node = Node::row()
    .w(Size::Grow)
    .h(Size::Grow)
    .align(Align::Center)
    .justify(Justify::End);
/// The desktop folder table: no frame, nothing selected, a press or Return opens a row (the arrows only move the keyboard's row);
/// 38-point rows (`localwave-row` / `FOLDER_ROW`) under the heading's 16.8-point line, 20 points of padding and separator.
const FOLDER_TABLE: pxui::Table = pxui::Table::DEFAULT
    .mode(pxui::SelectMode::None)
    .open_on_click(true)
    .bare()
    .row_h(38.0)
    .head(
        pxui::TableHead::DEFAULT
            .h_px(37.8)
            .variant(variant::FOLDER_HEADING),
    )
    .variant(variant::FOLDER_ROW);
thread_local! {
    static TABLE_ENTRANCE: std::cell::Cell<Option<(files_motion::Entrance, f32)>> = const { std::cell::Cell::new(None) };
}
/// A folder table heading (`localwave-heading` / `FOLDER_HEADING`): Swift's 12-point medium secondary title.
pub(super) fn heading_body(ui: &mut Ui, c: &pxui::bodies::TableHeadConfig) {
    let mut layout = ui.node_layout(&c.node);
    layout.padding.b = 1.0;
    if c.index == 0 {
        // Swift's table spans the page: its "#" sits at the page's 32-point inset
        layout.padding.l = 32.0;
    }
    if c.index == TIME || c.index == 3 {
        layout.justify = Justify::End;
    } else if c.index == AVAILABILITY {
        layout.padding.l = 22.0;
    }
    ui.set_node_layout(&c.node, &layout);
    let text = ui.label(c.text_of(&c.title), TABLE_HEADING.role(Role::Unknown));
    if let Some((enter, _)) = TABLE_ENTRANCE.get() {
        enter.part(ui, &text, 4, (32.0, 0.0));
    }
}

pub(super) fn row_body(ui: &mut Ui, c: &pxui::bodies::TableRowConfig) {
    ui.slot(c.content);
    if let Some((enter, width)) = TABLE_ENTRANCE.get() {
        ui.within(&c.row, &mut |ui| {
            let line = ui.view_of("folder-row-line", &width.to_bits(), |ui| {
                ui.node("line", Node::row().w_px(width).h_px(1.0).look(LINE_FILL));
            });
            ui.set_node_layout(&line, &Node::column().w_px(width).h_px(1.0).at(0.0, 37.0));
            enter.part(ui, &line, 5 + c.index, (32.0, 0.0));
        });
    }
}

pub(super) fn view(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    state: &ShellState,
    width: f32,
    intent: &mut Option<Intent>,
) {
    let compact = ui.view_size().width < compact::BREAKPOINT;
    let directory = player.files.and_then(|files| {
        if state.back_folder_origin {
            files.parent_directory()
        } else {
            files.directory.as_ref()
        }
    });
    let inset = if compact { 16.0 } else { 32.0 };
    // the source list scrolls: its top and bottom room is content (Swift's ScrollView padding), so cards run to the edges as it scrolls
    let list = directory.is_none();
    let page = ui.column(
        Node::column()
            .w(Size::Grow)
            .h(Size::Grow)
            .flags(if list {
                Flags::SCROLL | Flags::CLIP
            } else {
                Flags::NONE
            })
            .padding(Edges::new(
                inset,
                0.0,
                inset,
                if list || compact { 0.0 } else { 12.0 },
            )),
        |ui| {
            if list {
                spacer(ui, "top-room", if compact { 10.0 } else { 28.0 });
            }
            let Some(files) = player.files else {
                return;
            };
            match directory {
                // the two pages share this column: each keeps its own identity
                Some(directory) if files.account.is_some() => ui.id("folder-page", |ui| {
                    folder_page(
                        ui,
                        files,
                        directory,
                        (state, player.settings.show_non_audio),
                        width,
                        compact,
                        intent,
                    )
                }),
                _ => ui.id("source-page", |ui| {
                    source_page(
                        ui,
                        files,
                        state,
                        compact,
                        player.settings.download_ahead,
                        intent,
                    )
                }),
            }
            if list {
                spacer(ui, "bottom-room", 12.0);
            }
        },
    );
    #[cfg(target_os = "ios")]
    if list {
        state.page_scroll.mount(ui, page);
    }
    #[cfg(not(target_os = "ios"))]
    let _ = page;
}

/// Worker progress and the last message, shared by both pages.
fn status(ui: &mut Ui, files: &crate::files::Snapshot, compact: bool, intent: &mut Option<Intent>) {
    if files.busy {
        progress_status(ui, &files.progress, compact, intent);
    }
    if !files.message.is_empty() {
        ui.label(&files.message, PARAGRAPH_13.color(SECONDARY));
    }
}

fn progress_status(ui: &mut Ui, message: &str, compact: bool, intent: &mut Option<Intent>) {
    let progress = container(
        ui,
        "files-progress",
        Axis::Row,
        Size::Grow,
        Size::Px(if compact { 44.0 } else { 40.0 }),
        &PANEL_FILL,
    );
    ui.within(&progress, &mut |ui| {
        ui.label(
            message,
            MONO_13.grow().h_px(32.0).color(INK).role(Role::Progress),
        );
        if ui
            .button(
                "cancel",
                "Cancel",
                &PLATE.size(Size::Px(80.0), Size::Px(if compact { 44.0 } else { 36.0 })),
            )
            .clicked
        {
            *intent = Some(Intent::Files(Request::Cancel));
        }
    });
}

fn source_page(
    ui: &mut Ui,
    files: &crate::files::Snapshot,
    state: &ShellState,
    compact: bool,
    download_ahead: bool,
    intent: &mut Option<Intent>,
) {
    let enabled = files.account.is_some() && !files.busy;
    let returned = state.pages.folder_overview_return();
    let tab = (compact
        && (returned.is_some()
            || !state.skip_compact_entry && state.pages.print_folder_tab(state.entry_revision)))
    .then(|| {
        let revision = crate::hash((state.entry_revision, returned));
        files_motion::Entrance::folder(ui, revision)
    });
    let side = returned.map_or(state.entry_side, |_| 1.0);
    let heading = files_motion::group(ui, "source-heading", |ui| {
        ui.row(
            Node::row().w(Size::Grow).h(Size::Fit).margin(
                Edges::ZERO
                    .b(if compact { 14.0 } else { 18.0 })
                    .r(if compact { -10.0 } else { 0.0 }),
            ),
            |ui| {
                ui.column(
                    Node::column()
                        .w(Size::Grow)
                        .h(Size::Fit)
                        .gap(if compact { 0.0 } else { 6.0 }),
                    |ui| {
                        ui.label("Folders", if compact { PAGE_TITLE } else { DESKTOP_TITLE });
                        let count = if compact {
                            CAPTION
                        } else {
                            TEXT_14.grow().color(SECONDARY)
                        };
                        if files.sources.len() == 1 {
                            ui.label("1 source", count);
                        } else if !files.source_count.is_empty() {
                            ui.label(&files.source_count, count);
                        }
                    },
                );
                // Swift's "+" opens an Add music sheet.
                let add = ui.icon_button(
                    "add-music",
                    icon_sized(Icon::Plus, 22.0),
                    "Add music",
                    &TITLE_KEY.disabled(!enabled),
                );
                if add.clicked {
                    state.popup_pressed.set(Some(ui.rect(&add.handle)));
                    *intent = Some(Intent::ShowAddMusic);
                }
            },
        );
    });
    if let Some(tab) = tab {
        tab.tab_part(ui, &heading, 0, side);
    }
    if !files
        .sources
        .iter()
        .any(|folder| Some(folder.id) == files.syncing_server)
    {
        status(ui, files, compact, intent);
    }
    let Some(user) = files.account else {
        return;
    };
    if files.sources.is_empty() {
        let empty = files_motion::group(ui, "source-empty", |ui| {
            ui.column(
                Node::column().w(Size::Grow).max_w(416.0).h(Size::Fit),
                |ui| {
                    spacer(ui, "empty-gap", if compact { 16.0 } else { 8.0 });
                    ui.label(
                        "Point it at a folder.",
                        TEXT_24
                            .grow()
                            .h_px(28.0)
                            .line_height(28.0)
                            .tracking(-0.02)
                            .weight(500)
                            .color(INK),
                    );
                    spacer(ui, "empty-detail-gap", 8.0);
                    ui.label(
                        "Your files stay where they are. Nothing is uploaded.",
                        PARAGRAPH_14.color(SECONDARY),
                    );
                    spacer(ui, "empty-steps-gap", 20.0);
                    rule(ui, "empty-steps-rule", false);
                    for (index, mut step) in ADD_STEPS.into_iter().enumerate() {
                        if index == 0 && !compact {
                            step = "Choose a folder";
                        }
                        let row = ui.node(
                            Key::Id(index as i64),
                            Node::row()
                                .w(Size::Grow)
                                .h_px(44.0)
                                .gap(16.0)
                                .align(Align::Center),
                        );
                        ui.within(&row, &mut |ui| {
                            ui.label(["1", "2", "3"][index], MONO_13.w_px(12.0).color(SECONDARY));
                            ui.label(step, TEXT_15.grow().h_px(21.0).color(INK));
                        });
                        ui.canvas_over(&row, move |paint, rect| {
                            paint.fill(
                                Rect::new(rect.x, rect.y + rect.h - 1.0, rect.w, 1.0),
                                Fill::new(Rgba::token(LINE)).fractional(),
                            )
                        });
                    }
                    spacer(ui, "empty-add-gap", 20.0);
                    if ui
                        .button(
                            "empty-add",
                            "Add music",
                            &PLATE_INK
                                .size(Size::Grow, Size::Px(52.0))
                                .icon(icon_sized(Icon::Plus, 18.0))
                                .icon_size(18.0)
                                .gap(8.0)
                                .label(TEXT_15)
                                .disabled(!enabled),
                        )
                        .clicked
                    {
                        *intent = Some(Intent::ShowAddMusic);
                    }
                },
            );
        });
        if let Some(tab) = tab {
            tab.tab_part(ui, &empty, 1, side);
        }
        return;
    }
    ui.column(Node::column().w(Size::Grow).max_w(720.0).h(Size::Fit), |ui| {
    for (index, folder) in files.sources.iter().enumerate() {
        let progress =
            (files.syncing_server == Some(folder.id)).then_some((files.progress.as_str(), compact));
        let card = files_motion::group(ui, Key::Id(folder.id), |ui| {
            source_card(ui, user, folder, progress, state, intent);
        });
        if let Some(tab) = tab {
                tab.tab_part(ui, &card, index + 1, side);
        }
    }
    let offline = files_motion::group(ui, "source-cache", |ui| {
ui.column(
        Node::column()
            .w(Size::Grow)
            .h(Size::Fit)
            .margin(Edges::ZERO.t(20.0)),
        |ui| {
            rule(ui, "offline-rule", false);
            spacer(ui, "offline-gap", 20.0);
            let label = container(
                ui,
                "offline-label",
                Axis::Row,
                Size::Grow,
                Size::Px(19.6),
                &PAPER_FILL,
            );
            ui.within(&label, &mut |ui| {
                ui.label("Offline space", TEXT_13.grow().weight(500).color(INK));
                ui.label(&files.offline_usage, MONO_DIM);
            });
            spacer(ui, "offline-bar-gap", 10.0);
            ui.progress(
                "offline",
                "Offline space",
                Some(files.offline_fraction),
                &BAR,
            );
            spacer(ui, "offline-note-gap", 8.0);
            ui.label(
                if download_ahead { "Cloud songs download when played and the next two download ahead. Pinned folders stay." } else { "Cloud songs download when played. Pinned folders stay." },
                PARAGRAPH_13.color(SECONDARY),
            );
        },
    );
    });
    if let Some(tab) = tab {
            tab.tab_part(ui, &offline, files.sources.len() + 1, side);
    }
    });
}

/// A source folder's card: a one-point border, 17 points inside it and eight below.
const SOURCE_CARD: Node = Node::column()
    .w(Size::Grow)
    .h(Size::Fit)
    .pad(18.0)
    .margin(Edges::ZERO.b(8.0));
const FOLDER_CARD_LOOKS: States = States::of(FOLDER_CARD);
const FOLDER_CARD_ERROR_LOOKS: States = States::of(FOLDER_CARD_ERROR);

fn source_card(
    ui: &mut Ui,
    user: i64,
    folder: &Folder,
    progress: Option<(&str, bool)>,
    state: &ShellState,
    intent: &mut Option<Intent>,
) {
    let target = Target {
        user,
        source: folder.id,
        root: folder.root,
    };
    let error = folder.error.is_some();
    let looks = if error {
        &FOLDER_CARD_ERROR_LOOKS
    } else {
        &FOLDER_CARD_LOOKS
    };
    let card = ui.pressable(
        Key::Id(folder.id),
        SOURCE_CARD.role(if error && !folder.is_server {
            Role::Group
        } else {
            Role::Button
        }),
        &PLAIN.look(looks),
        |ui, _| {
            let top = container(
                ui,
                "source-top",
                Axis::Row,
                Size::Grow,
                Size::Px(42.0),
                &PAPER_FILL,
            );
            ui.within(&top, &mut |ui| {
                ui.column(Node::column().w(Size::Grow).h(Size::Grow), |ui| {
                    ui.label(&folder.name, TEXT_17.grow().weight(500).color(INK));
                    ui.label(
                        if folder.is_server {
                            "OpenSubsonic server"
                        } else {
                            &folder.path
                        },
                        CAPTION.grow(),
                    );
                });
            });
            if let Some((message, compact)) = progress {
                progress_status(ui, message, compact, intent);
            } else if let Some(message) = &folder.error {
                spacer(ui, "error-gap", 12.0);
                // Swift wraps the message, its glyph on the first line's baseline
                let row = ui.node(
                    "source-error",
                    Node::row().w(Size::Grow).h(Size::Fit).gap(8.0),
                );
                ui.within(&row, &mut |ui| {
                    ui.column(
                        Node::column()
                            .w(Size::Fit)
                            .h_px(18.85)
                            .justify(Justify::Center),
                        |ui| {
                            super::songs::row::glyph(
                                ui,
                                (
                                    lw_core::FileState::Failed,
                                    Some(lw_core::FileAvailability::Unknown),
                                    false,
                                ),
                                None,
                                true,
                            );
                        },
                    );
                    ui.label(message, PARAGRAPH_13.color(DANGER));
                });
                spacer(ui, "buttons-gap", 12.0);
                ui.id("source-buttons", |ui| {
                    ui.row(Node::row().w(Size::Grow).h_px(44.0).gap(2.0), |ui| {
                        if !folder.is_server
                            && ui
                                .button(
                                    "reconnect",
                                    "Reconnect folder",
                                    &PLATE_INK
                                        .size(Size::Grow, Size::Px(44.0))
                                        .label(CARD_KEY.color(PAPER)),
                                )
                                .clicked
                        {
                            *intent = Some(Intent::ReconnectSource(target));
                        }
                        let options = ui.button(
                            "source-options",
                            "Options",
                            &PLATE
                                .size(Size::Grow, Size::Px(44.0))
                                .label(CARD_KEY.color(INK)),
                        );
                        if options.clicked {
                            let at = ui.rect(&options.handle);
                            state.popup_pressed.set(Some(at));
                            *intent = Some(Intent::SourceMenu(
                                target,
                                action_menu::key_anchor(ui, at, OPTIONS),
                            ));
                        }
                    });
                });
            } else {
                spacer(ui, "source-gap", 16.0);
                ui.progress(
                    "device",
                    "Songs on this device",
                    Some(folder.on_device),
                    &BAR,
                );
                spacer(ui, "device-gap", 10.0);
                let footer = container(
                    ui,
                    "source-footer",
                    Axis::Row,
                    Size::Grow,
                    Size::Px(18.2),
                    &PAPER_FILL,
                );
                ui.within(&footer, &mut |ui| {
                    ui.label(&folder.count, CAPTION.grow());
                    ui.label(&folder.stats, CAPTION);
                });
                if folder.is_server {
                    spacer(ui, "buttons-gap", 12.0);
                    ui.row(
                        Node::row()
                            .w(Size::Grow)
                            .h_px(44.0)
                            .align(Align::Center)
                            .gap(8.0),
                        |ui| {
                            ui.label(&folder.scan_status, CAPTION.grow().role(Role::StatusBar));
                            let options = ui.button(
                                "source-options",
                                "Options",
                                &PLATE
                                    .size(Size::Px(100.0), Size::Px(44.0))
                                    .label(CARD_KEY.color(INK)),
                            );
                            if options.clicked {
                                let at = ui.rect(&options.handle);
                                state.popup_pressed.set(Some(at));
                                *intent = Some(Intent::SourceMenu(
                                    target,
                                    action_menu::key_anchor(ui, at, OPTIONS),
                                ));
                            }
                        },
                    );
                }
            }
        },
    );
    ui.a11y_name(&card.handle, &folder.name);
    if card.secondary {
        *intent = Some(Intent::SourceMenu(target, ui.signal(&card.handle).pointer));
    } else if (!error || folder.is_server) && intent.is_none() && card.clicked {
        *intent = Some(Intent::Files(Request::Browse(Location {
            user,
            source: folder.id,
            parent: None,
        })));
    }
}

fn folder_page(
    ui: &mut Ui,
    files: &crate::files::Snapshot,
    directory: &crate::files::Directory,
    (state, show_non_audio): (&ShellState, bool),
    width: f32,
    compact: bool,
    intent: &mut Option<Intent>,
) {
    if compact {
        return ui.id("compact-folder", |ui| {
            compact_folder(ui, files, directory, (state, show_non_audio), intent)
        });
    }
    let location = directory.location;
    let target = Target {
        user: location.user,
        source: location.source,
        root: directory.source_root,
    };
    let enter = files_motion::Entrance::folder(ui, crate::hash((state.entry_revision, location)));
    let back = files_motion::group(ui, "back-ink", |ui| {
        ui.row(BACK_BAR.margin(Edges::ZERO.l(-6.0)), |ui| {
            if ui.button("back", "Back", &FILES_BACK).clicked {
                *intent = Some(up(directory));
            }
        });
    });
    enter.part(ui, &back, 0, (0.0, 14.0));
    let path = files_motion::group(ui, "path-ink", |ui| {
        ui.row(
            Node::row()
                .w(Size::Grow)
                .h_px(32.2)
                .padding(Edges::ZERO.t(14.0))
                .gap(6.0)
                .flags(Flags::CLIP),
            |ui| {
                let link = pxui::Button::DEFAULT
                    .variant(variant::KEY)
                    .size(Size::Fit, Size::Px(18.2))
                    .pad(Edges::ZERO)
                    .label(CAPTION);
                if ui.button("folder-roots", "Folders", &link).clicked {
                    *intent = Some(Intent::Files(Request::Roots));
                }
                let path = if directory.breadcrumb.is_empty() {
                    &directory.title
                } else {
                    &directory.breadcrumb
                };
                let segments = path.split(" / ");
                let count = segments.clone().count();
                for (i, name) in segments.enumerate() {
                    ui.id(Key::Id(i as i64), |ui| {
                        ui.label("/", TEXT_13.color(TERTIARY));
                        if i + 2 == count && directory.up.is_some() {
                            if ui.button("parent", name, &link).clicked {
                                *intent = Some(up(directory));
                            }
                        } else {
                            ui.label(
                                name,
                                TEXT_13.color(if i + 1 == count { INK } else { SECONDARY }),
                            );
                        }
                    });
                }
            },
        );
    });
    enter.part(ui, &path, 1, (32.0, 0.0));
    if let Some(message) = &directory.error {
        let row = ui.node(
            "folder-error",
            Node::row()
                .w(Size::Grow)
                .h_px(56.0)
                .gap(12.0)
                .pad_x(16.0)
                .align(Align::Center)
                .margin(Edges::ZERO.t(20.0))
                .look(INK_OUTLINE),
        );
        ui.within(&row, &mut |ui| {
            super::songs::row::glyph(
                ui,
                (
                    lw_core::FileState::Failed,
                    Some(lw_core::FileAvailability::Unknown),
                    false,
                ),
                None,
                true,
            );
            ui.label(message, TEXT_14.grow().h_px(20.0).color(INK));
            if ui
                .button(
                    "reconnect",
                    "Reconnect folder",
                    &PLATE_INK
                        .size(Size::Px(140.0), Size::Px(36.0))
                        .disabled(files.busy),
                )
                .clicked
            {
                *intent = Some(Intent::ReconnectSource(target));
            }
        });
    }
    let heading = files_motion::group(ui, "title-ink", |ui| {
        ui.column(
            Node::column()
                .w(Size::Grow)
                .h(Size::Fit)
                .padding(Edges::ZERO.t(12.0).b(18.0)),
            |ui| {
                ui.label(&directory.title, DESKTOP_TITLE);
                spacer(ui, "summary-gap", 6.0);
                ui.label(&directory.summary, BODY_DIM.grow());
            },
        );
    });
    enter.part(ui, &heading, 2, (32.0, 0.0));
    let active = state.files_filter;
    let tight = width < 600.0;
    let tools = files_motion::group(ui, "tools-ink", |ui| {
        let tools = ui.node(
            "folder-tools",
            if tight {
                FOLDER_TOOLS.gap(2.0)
            } else {
                FOLDER_TOOLS
            },
        );
        let pad = if tight {
            Edges::ZERO.l(4.0).r(4.0)
        } else {
            Edges::ZERO.l(10.0).r(10.0)
        };
        let tool = TOOL.pad(pad);
        ui.within(&tools, &mut |ui| {
            let ready = !directory.songs.is_empty() && !files.busy;
            if ui
                .button(
                    "play-folder",
                    "Play folder",
                    &tool
                        .icon(icon_drawing(Icon::Play))
                        .icon_size(16.0)
                        .disabled(!ready),
                )
                .clicked
            {
                *intent = Some(Intent::PlayFolder);
            }
            if ui
                .button(
                    "shuffle",
                    "Shuffle",
                    &tool
                        .icon(icon_drawing(Icon::Shuffle))
                        .icon_size(16.0)
                        .disabled(!ready),
                )
                .clicked
            {
                *intent = Some(Intent::ShuffleFolder);
            }
            if ui
                .button(
                    "keep-offline",
                    if directory.kept {
                        "Kept offline"
                    } else {
                        "Keep offline"
                    },
                    &super::find::keep_offline(directory.kept)
                        .pad(pad)
                        .disabled(!ready),
                )
                .clicked
            {
                *intent = Some(Intent::KeepFolder);
            }
            ui.node("tools-space", Node::DEFAULT.w(Size::Grow).h(Size::Px(1.0)));
            for (i, (name, filter)) in ["All", "Offline", "In cloud"]
                .into_iter()
                .zip(FILTERS)
                .enumerate()
            {
                ui.id(Key::Id(i as i64), |ui| {
                    if ui
                        .button(
                            "availability",
                            name,
                            &tool
                                .selected(filter == active)
                                .detail(if width <= 760.0 {
                                    ""
                                } else {
                                    &directory.filter_counts[i]
                                })
                                .detail_label(MONO_11),
                        )
                        .clicked
                    {
                        *intent = Some(Intent::FilesFilter(filter));
                    }
                });
            }
        });
        ui.canvas_over(&tools, move |paint, rect| {
            paint.fill(
                Rect::new(rect.x - 32.0, rect.y + rect.h - 1.0, rect.w + 64.0, 1.0),
                Fill::new(Rgba::token(LINE)).fractional(),
            )
        });
    });
    enter.part(ui, &tools, 3, (32.0, 0.0));
    status(ui, files, compact, intent);
    let shown = directory.shown(active, true);
    if shown == 0 {
        let empty = match active {
            FilesFilter::All => "Nothing here.",
            FilesFilter::Offline => "Nothing here is on this device.",
            FilesFilter::Cloud => "Nothing here is only in the cloud.",
        };
        ui.label(empty, TEXT_14.grow().h_px(48.0).color(SECONDARY));
        return;
    }
    // The parent participates in the identity, giving each destination its own scroll state.
    let key = int_key(
        int_key(pxui::ui::key_of(0, "files-directory"), location.source),
        location.parent.unwrap_or(0),
    );
    // Swift's desktop folder table spans the page, past its 32-point insets
    let list = ui.node(
        Key::Id(key),
        Node::column()
            .w(Size::Grow)
            .h(Size::Grow)
            .margin(Edges::ZERO.l(-32.0).r(-32.0)),
    );
    let entry = |index| directory.entry(active, index);
    let revision = pxui::hash_of(&(files.revision, active as u8));
    let mut table = state.folder_table.borrow_mut();
    // the rows keep their builds while the snapshot holds; its flags (plain files disabled) are written once a snapshot
    if table.selection.revision != Some(revision) {
        table.selection.rows.resize(shown, 0);
        for (index, flags) in table.selection.rows.iter_mut().enumerate() {
            let plain = entry(index).is_none_or(|entry| !entry.directory && !entry.audio);
            *flags = *flags & pxui::ListState::SELECTED
                | if plain { pxui::ListState::DISABLED } else { 0 };
        }
        table.selection.revision = Some(revision);
    }
    // Desktop lists every file, the plain ones greyed (Swift).
    let mut r = None;
    ui.within(&list, &mut |ui| {
        let widths = if tight {
            FOLDER_TIGHT
        } else if width <= 760.0 {
            FOLDER_NARROW
        } else {
            FOLDER_WIDE
        };
        let columns: [pxui::Column; 7] = std::array::from_fn(|i| {
            let title = if i == AVAILABILITY && width <= 760.0 {
                ""
            } else {
                FOLDER_TITLES[i]
            };
            let column = pxui::Column::new(title);
            if i == 1 {
                column.share(1.0)
            } else {
                column.w_px(widths[i]).grip(false)
            }
        });
        let previous = TABLE_ENTRANCE.replace(Some((enter, width)));
        r = Some(ui.table(
            "directory-entries",
            &columns,
            shown,
            &|i| entry(i).map_or(0, |entry| entry.id),
            &mut table,
            &FOLDER_TABLE,
            &mut |ui, index, column, cell| {
                let Some(entry) = entry(index) else { return };
                if column == 1 {
                    ui.a11y_name(&cell.handle, &entry.name);
                }
                let ink = ui.view_of("folder-cell-ink", &(revision, width.to_bits()), |ui| {
                    let other = !entry.directory && !entry.audio;
                    let tone = if other { TERTIARY } else { SECONDARY };
                    match column {
                        0 => {
                            ui.row(NUMBER_CELL, |ui| {
                                mark(ui, entry.directory, 16.0, Rgba::token(tone));
                            });
                        }
                        1 => {
                            ui.label(
                                &entry.name,
                                TEXT_14.grow().color(if other { TERTIARY } else { INK }),
                            );
                        }
                        2 => {
                            ui.label(&entry.kind, TEXT_14.grow().color(tone));
                        }
                        3 => {
                            ui.row(CELL_END, |ui| {
                                ui.label(&entry.size, MONO_12.lines(1).color(tone));
                            });
                        }
                        AVAILABILITY => match entry.glyph {
                            Some(glyph) => {
                                ui.row(
                                    Node::row()
                                        .h(Size::Grow)
                                        .align(Align::Center)
                                        .pad_x(if width <= 760.0 { 4.0 } else { 14.0 }),
                                    |ui| {
                                        super::songs::row::glyph(
                                            ui,
                                            (glyph.state, glyph.availability, glyph.pinned),
                                            None,
                                            true,
                                        );
                                    },
                                );
                            }
                            None if entry.audio => {
                                // Not imported yet: Swift imports on play; here the row offers Import.
                                let import = if width <= 760.0 {
                                    ui.icon_button(
                                        "import-file",
                                        icon_sized(Icon::Add, 16.0),
                                        "Import",
                                        &icon_key(24.0, 36.0)
                                            .look(&ICON_DIM_LOOKS)
                                            .disabled(files.busy),
                                    )
                                } else {
                                    ui.button(
                                        "import-file",
                                        "Import",
                                        &PLATE
                                            .size(Size::Px(72.0), Size::Px(36.0))
                                            .disabled(files.busy),
                                    )
                                };
                                if import.clicked {
                                    *intent = Some(Intent::Files(Request::ImportPath {
                                        user: location.user,
                                        source: location.source,
                                        path: entry.id,
                                    }));
                                }
                            }
                            None => {}
                        },
                        TIME => {
                            ui.row(CELL_END, |ui| {
                                ui.label(&entry.time, MONO_12.lines(1).color(tone));
                            });
                        }
                        _ if !other => {
                            let key = ui.icon_button(
                                "actions",
                                icon_sized(Icon::RowMore, 16.0),
                                if entry.directory {
                                    "Folder actions"
                                } else {
                                    "File actions"
                                },
                                &icon_key(32.0, 32.0).look(&ICON_DIM_LOOKS),
                            );
                            if key.clicked {
                                let rect = ui.rect(&key.handle);
                                state.popup_pressed.set(Some(rect));
                                let at = action_menu::key_anchor(ui, rect, OPTIONS);
                                *intent = Some(if entry.directory {
                                    Intent::FolderMenu(Some(entry.id), at)
                                } else if let Some(song) = entry.song {
                                    Intent::SongMenu(index, song, 0, at)
                                } else {
                                    Intent::SourceMenu(target, at)
                                });
                            }
                        }
                        _ => {}
                    }
                });
                enter.part(ui, &ink, 5 + index, (32.0, 0.0));
            },
        ));
        TABLE_ENTRANCE.set(previous);
    });
    if let Some(table) = &r {
        enter.part(ui, &table.head.response.handle, 4, (32.0, 0.0));
    }
    drop(table);
    #[cfg(target_os = "ios")]
    if let Some(r) = &r {
        state.page_scroll.mount(ui, r.rows.handle);
    }
    if let Some(r) = &r
        && let Some(index) = r.rows.secondary
        && intent.is_none()
    {
        let at = ui.signal(&r.rows.handle).pointer;
        *intent = Some(match entry(index) {
            Some(entry) if entry.directory => Intent::FolderMenu(Some(entry.id), at),
            Some(crate::files::Entry {
                song: Some(song), ..
            }) => Intent::SongMenu(index, *song, 0, at),
            _ => Intent::SourceMenu(target, at),
        });
    }
    // a folder opens on a press or Return (`activated`), never on an arrow key
    let open = r
        .and_then(|r| r.rows.activated)
        .and_then(entry)
        .filter(|entry| entry.directory);
    if let Some(folder) = open
        && intent.is_none()
    {
        *intent = Some(Intent::Files(Request::Browse(Location {
            parent: Some(folder.id),
            ..location
        })));
    }
}
/// A folder table's "#" cell: its number or mark at the page's 32-point inset (the cell is 8 in).
const NUMBER_CELL: Node = Node::row()
    .w(Size::Grow)
    .h(Size::Grow)
    .align(Align::Center)
    .padding(Edges::ZERO.l(24.0));
/// The phone folder list (`localwave-row` / `PHONE_ROW`): 56-point rows, the overlay scrollbar, no frame.
const PHONE_FOLDER: pxui::SelectionList = pxui::SelectionList::DEFAULT
    .row_h(56.0)
    .overlay_scrollbar()
    .variant(variant::PHONE_ROW)
    .bare();
/// A phone folder row: 56 points, 12 between its parts, 6 in from the end.
const ROW_56: Node = Node::row()
    .w(Size::Grow)
    .h_px(56.0)
    .gap(12.0)
    .align(Align::Center)
    .padding(Edges::ZERO.l(16.0).r(6.0));

/// Swift's mobileFolder: back and item count, title with options, breadcrumb, Play folder / Shuffle / Keep offline
/// keys, All / Offline / In cloud tabs and 56 pt file rows (tap plays, "…" opens the song menu). Gap: no Select mode.
fn compact_folder(
    ui: &mut Ui,
    files: &crate::files::Snapshot,
    directory: &crate::files::Directory,
    (state, show_non_audio): (&ShellState, bool),
    intent: &mut Option<Intent>,
) {
    use super::compact::list::PLAY_PRIMARY;
    let files_filter = state.files_filter;
    let selecting = state.selecting;
    // Marks index the shown rows; "all" covers the saved songs among them.
    let shown = directory.shown(files_filter, show_non_audio);
    // the rows keep their builds while the snapshot, the filter, the mode and the marks hold; their flags (a plain file, and in Select
    // mode any row without a saved song, disabled) and the header's counts are prepared then in one pass, never on a warm frame
    let revision = pxui::hash_of(&(
        files.revision,
        files_filter as u8,
        selecting,
        show_non_audio,
        state.selection_revision,
    ));
    let mut marks = state.song_rows.borrow_mut();
    if marks.revision != Some(revision) {
        marks.rows.resize(shown, 0);
        let (mut selectable, mut selected) = (0, 0);
        for (i, flags) in marks.rows.iter_mut().enumerate() {
            let entry = directory.entry(files_filter, i);
            let song = entry.is_some_and(|entry| entry.song.is_some());
            let off = entry.is_none_or(|entry| {
                if selecting {
                    !song
                } else {
                    !entry.directory && !entry.audio
                }
            });
            *flags = *flags & pxui::ListState::SELECTED
                | if off { pxui::ListState::DISABLED } else { 0 };
            selectable += usize::from(song);
            selected += usize::from(song && *flags & pxui::ListState::SELECTED != 0);
        }
        marks.revision = Some(revision);
        state.folder_counts.set((selectable, selected));
        #[cfg(test)]
        tests::FOLDER_PASSES.set(tests::FOLDER_PASSES.get() + 1);
    }
    drop(marks);
    let (selectable, selected) = state.folder_counts.get();
    use super::compact::list::{BACK_KEY, MORE, WORD};
    let location = directory.location;
    let enter = files_motion::Entrance::folder(ui, crate::hash((state.entry_revision, location)));
    let target = Target {
        user: location.user,
        source: location.source,
        root: directory.source_root,
    };
    let top = ui.node(
        "folder-top",
        Node::row()
            .w(Size::Grow)
            .h_px(if selecting { 44.0 } else { 54.0 })
            .align(Align::Center)
            .padding(if selecting {
                Edges::ZERO
            } else {
                Edges::ZERO.t(10.0)
            })
            .margin(if selecting {
                Edges::ZERO
            } else {
                Edges::ZERO.l(-16.0).r(-10.0)
            }),
    );
    if selecting {
        // Swift's selection header replaces the back row and the title.
        ui.within(&top, &mut |ui| {
            super::compact::list::selection_header(ui, selected, selectable, shown, intent);
        });
    } else {
        ui.within(&top, &mut |ui| {
            if ui
                .button("back", "Back", &BACK_KEY.pad(Edges::ZERO.l(10.0).r(12.0)))
                .clicked
            {
                *intent = Some(up(directory));
            }
            ui.node("top-space", Node::DEFAULT.w(Size::Grow).h(Size::Px(1.0)));
            let item = if shown == 1 { "item" } else { "items" };
            let count = artist_page::Text::of(format_args!("{shown} {item}"));
            ui.row(
                Node::row().w(Size::Fit).align(Align::Center).gap(6.0),
                |ui| {
                    ui.label(count.as_str(), MONO_DIM);
                    if selectable == 0 {
                        ui.node("count-inset", Node::row().w_px(4.0));
                    } else if ui
                        .button(
                            "select",
                            "Select",
                            &WORD
                                .pad(Edges::ZERO.l(10.0).r(16.0))
                                .label(TEXT_15.color(INK)),
                        )
                        .clicked
                    {
                        *intent = Some(Intent::SelectMode(true));
                    }
                },
            );
        });
    }
    // Swift's `mobileFolder`: under the back row, title, path, keys, filters and rows 16 points apart
    if !selecting {
        ui.id("folder-titles", |ui| {
            let title = files_motion::group(ui, "title-ink", |ui| {
                ui.row(
                    Node::row().w(Size::Grow).h_px(44.0).align(Align::Start),
                    |ui| {
                        ui.id("name", |ui| {
                            ui.column(
                                Node::column()
                                    .w(Size::Grow)
                                    .h(Size::Fit)
                                    .padding(Edges::ZERO.t(3.0)),
                                |ui| {
                                    ui.label(&directory.title, PAGE_TITLE);
                                },
                            );
                        });
                        // Swift's key sits 10 points into the page's margin
                        ui.row(
                            Node::row()
                                .w_px(44.0)
                                .h_px(44.0)
                                .margin(Edges::ZERO.r(-10.0)),
                            |ui| {
                                let more = ui.icon_button(
                                    "source-options",
                                    icon_sized(Icon::More, 22.0),
                                    "Folder options",
                                    &ICON_44.look(&ICON_LOOKS),
                                );
                                if more.clicked {
                                    let at = ui.rect(&more.handle);
                                    *intent = Some(Intent::FolderMenu(None, (at.x, at.y + at.h)));
                                }
                            },
                        );
                    },
                );
            });
            enter.folder_part(ui, &title, 1, false);
        });
    }
    if !directory.breadcrumb.is_empty() {
        spacer(ui, "path-gap", 16.0);
        // Swift's path: its names and slashes 6 points apart in a 13-point line (the worker joins them with " / ")
        ui.id("path", |ui| {
            let path = files_motion::group(ui, "path-ink", |ui| {
                ui.row(
                    Node::row()
                        .w(Size::Grow)
                        .h_px(17.0)
                        .gap(6.0)
                        .padding(Edges::ZERO.t(4.0))
                        .align(Align::Center)
                        .flags(Flags::CLIP),
                    |ui| {
                        for (index, name) in directory.breadcrumb.split(" / ").enumerate() {
                            ui.id(Key::Id(index as i64), |ui| {
                                if index > 0 {
                                    ui.label("/", TEXT_13.color(SECONDARY));
                                }
                                ui.label(name, TEXT_13.color(SECONDARY));
                            });
                        }
                    },
                );
            });
            enter.folder_part(ui, &path, 1, false);
        });
    }
    if let Some(message) = &directory.error {
        let row = ui.node(
            "folder-error",
            Node::row()
                .w(Size::Grow)
                .h_px(56.0)
                .gap(8.0)
                .pad_x(12.0)
                .align(Align::Center)
                .margin(Edges::ZERO.t(8.0))
                .look(INK_OUTLINE),
        );
        ui.within(&row, &mut |ui| {
            super::songs::row::glyph(
                ui,
                (
                    lw_core::FileState::Failed,
                    Some(lw_core::FileAvailability::Unknown),
                    false,
                ),
                None,
                true,
            );
            ui.label(message, TEXT_13.grow().h_px(18.9).color(INK));
            if ui
                .button(
                    "reconnect",
                    "Reconnect",
                    &PLATE_INK
                        .size(Size::Px(88.0), Size::Px(44.0))
                        .disabled(files.busy),
                )
                .clicked
            {
                *intent = Some(Intent::ReconnectSource(target));
            }
        });
    }
    let ready = !directory.songs.is_empty() && !files.busy;
    spacer(ui, "keys-gap", 16.0);
    let keys = files_motion::group(ui, "tools-ink", |ui| {
        ui.row(Node::row().w(Size::Grow).h_px(52.0).gap(8.0), |ui| {
            if ui
                .button(
                    "play-folder",
                    "Play folder",
                    &PLAY_PRIMARY
                        .icon(icon_drawing(Icon::Play))
                        .icon_size(18.0)
                        .disabled(!ready),
                )
                .clicked
            {
                *intent = Some(Intent::PlayFolder);
            }
            if ui
                .icon_button(
                    "shuffle",
                    icon_drawing(Icon::Shuffle),
                    "Shuffle folder",
                    &KEY_52.disabled(!ready),
                )
                .clicked
            {
                *intent = Some(Intent::ShuffleFolder);
            }
            let (icon, name) = if directory.kept {
                (Icon::Kept, "Kept offline")
            } else {
                (Icon::Offline, "Keep folder offline")
            };
            if ui
                .icon_button(
                    "keep-offline",
                    icon_drawing(icon),
                    name,
                    &KEY_52.selected(directory.kept).disabled(!ready),
                )
                .clicked
            {
                *intent = Some(Intent::KeepFolder);
            }
        });
    });
    enter.folder_part(ui, &keys, 2, true);
    status(ui, files, true, intent);
    if directory.entries.is_empty() {
        ui.label(
            "No files in this folder.",
            TEXT_14.grow().h_px(48.0).color(SECONDARY),
        );
        return;
    }
    // Swift's All / Offline / In cloud tabs; the worker listed what each shows.
    let filters = [
        pxui::Segment::new("All")
            .id(0)
            .detail(&directory.filter_counts[0]),
        pxui::Segment::new("Offline")
            .id(1)
            .detail(&directory.filter_counts[1]),
        pxui::Segment::new("In cloud")
            .id(2)
            .detail(&directory.filter_counts[2]),
    ];
    let chosen = FILTERS.iter().position(|f| *f == files_filter);
    spacer(ui, "filters-gap", 16.0);
    let tabs = files_motion::group(ui, "tab-ink", |ui| {
        let tabs = ui.tabs("filter-tabs", &filters, chosen, &FILTER);
        if tabs.response.clicked
            && let Some(i) = tabs.chosen
        {
            *intent = Some(Intent::FilesFilter(FILTERS[i]));
        }
    });
    enter.folder_part(ui, &tabs, 3, true);
    let key = int_key(
        int_key(pxui::ui::key_of(0, "files-directory"), location.source),
        location.parent.unwrap_or(0),
    );
    // The full-width row carries its own text inset.
    let list = ui.node(
        Key::Id(key),
        Node::column()
            .w(Size::Grow)
            .h(Size::Grow)
            .margin(Edges::ZERO.l(-16.0).r(-16.0)),
    );
    // Swift's "N non-audio files hidden · show" closes the list (its trailer) while the setting is off.
    let footer = !show_non_audio && directory.non_audio > 0;
    // Select mode marks a saved song a tap (the list toggles its row; the marks are the songs list's flags); outside it a tap opens,
    // plays or imports the row (the list selects nothing)
    let rows = PHONE_FOLDER
        .trail(if footer { 56.0 } else { 0.0 })
        .mode(if selecting {
            pxui::SelectMode::Toggle
        } else {
            pxui::SelectMode::None
        })
        .open_on_click(!selecting);
    let mut marks = state.song_rows.borrow_mut();
    let mut r = None;
    ui.within(&list, &mut |ui| {
        r = Some(ui.selection_list(
            "directory-entries",
            shown,
            &|i| {
                directory
                    .entry(files_filter, i)
                    .map_or(i as i64, |entry| entry.id)
            },
            &mut marks,
            &rows,
            &mut |ui, part, cell| {
                let index = match part {
                    SectionPart::Row(index) => index,
                    SectionPart::Trailing if footer => {
                        ui.row(
                            Node::row()
                                .w(Size::Grow)
                                .h_px(56.0)
                                .gap(4.0)
                                .align(Align::Center),
                            |ui| {
                                ui.label(&directory.hidden_label, BODY_DIM);
                                if ui.button("show", "show", &SHOW).clicked {
                                    *intent = Some(Intent::Setting(
                                        lw_core::preferences::Change::ToggleShowNonAudio,
                                    ));
                                }
                            },
                        );
                        return;
                    }
                    _ => return,
                };
                let Some(entry) = directory.entry(files_filter, index) else {
                    return;
                };
                let other = !entry.directory && !entry.audio;
                ui.a11y_name(&cell.handle, &entry.name);
                let ink = files_motion::group(ui, "folder-row-ink", |ui| {
                    let row = ui.node("content", ROW_56);
                    ui.within(&row, &mut |ui| {
                        ui.column(Node::column().w_px(40.0).h_px(40.0).center(), |ui| {
                            mark(ui, entry.directory, 22.0, Rgba::token(SECONDARY));
                        });
                        ui.column(Node::column().w(Size::Grow).h(Size::Fit), |ui| {
                            ui.label(
                                &entry.name,
                                TEXT_15.grow().color(if other { TERTIARY } else { INK }),
                            );
                            if entry.directory || other {
                                let detail = if entry.directory && !entry.kind.is_empty() {
                                    &entry.kind
                                } else {
                                    &entry.detail
                                };
                                ui.label(detail, CAPTION.grow());
                            } else {
                                ui.label(&entry.detail, MONO_DIM.grow());
                            }
                        });
                        if !selecting && let Some(glyph) = entry.glyph {
                            super::songs::row::glyph_sized(
                                ui,
                                (glyph.state, glyph.availability, glyph.pinned),
                                None,
                                true,
                                8.0,
                            );
                        }
                        if selecting {
                            // Swift's trailing 44 pt checkbox, on saved songs only.
                            if entry.song.is_some() {
                                ui.id("select-cell", |ui| {
                                    ui.row(Node::row().w_px(44.0).h_px(44.0).center(), |ui| {
                                        ui.checkbox(
                                            "mark",
                                            &entry.name,
                                            cell.selected,
                                            &super::compact::list::MARK,
                                        );
                                    });
                                });
                            }
                        } else if entry.directory {
                            // Folder rows: Open folder / Play folder / Shuffle folder.
                            let more = ui.icon_button(
                                "actions",
                                icon_sized(Icon::More, 18.0),
                                "Actions for folder",
                                &MORE,
                            );
                            if more.clicked {
                                let at = ui.rect(&more.handle);
                                *intent = Some(Intent::FolderMenu(
                                    Some(entry.id),
                                    (at.x + at.w - 44.0, at.y),
                                ));
                            }
                        // Swift's per-file "…"; only saved songs have actions here.
                        } else if let Some(song) = entry.song {
                            let more = ui.icon_button(
                                "actions",
                                icon_sized(Icon::More, 18.0),
                                "Actions for file",
                                &MORE,
                            );
                            if more.clicked {
                                let at = ui.rect(&more.handle);
                                *intent = Some(Intent::SongMenu(
                                    index,
                                    song,
                                    0,
                                    (at.x + at.w - 44.0, at.y),
                                ));
                            }
                        }
                    });
                    if index > 0 {
                        ui.canvas_over(&row, move |paint, rect| {
                            paint.fill(
                                Rect::new(rect.x + 16.0, rect.y, rect.w - 16.0, 1.0),
                                Fill::new(Rgba::token(LINE)).fractional(),
                            );
                        });
                    }
                });
                enter.folder_part(ui, &ink, index + 4, true);
            },
        ));
    });
    drop(marks);
    let Some(r) = r else { return };
    #[cfg(target_os = "ios")]
    state.page_scroll.mount(ui, r.handle);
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
            Intent::Select(crate::Selection::Clear)
        } else {
            Intent::Selected(i)
        });
    }
    if let Some(entry) = r.activated.and_then(|i| directory.entry(files_filter, i))
        && intent.is_none()
    {
        *intent = if entry.directory {
            Some(Intent::Files(Request::Browse(Location {
                parent: Some(entry.id),
                ..location
            })))
        } else if let Some(song) = entry.song {
            Some(Intent::PlayFile(song))
        } else if entry.audio && !files.busy {
            // Not imported yet: Swift imports on play; here a tap imports the file.
            Some(Intent::Files(Request::ImportPath {
                user: location.user,
                source: location.source,
                path: entry.id,
            }))
        } else {
            None
        };
    }
    // the window's default key target: Return opens the keyboard's row; Command-A and Escape mark in Select mode only
    ui.focus_default(&r.handle);
}

/// A folder's playback, playlist and offline actions.
pub(super) fn folder_menu(
    ui: &mut Ui,
    catalog: &Catalog,
    player: &PlayerView<'_>,
    entry: Option<i64>,
    at: (f32, f32),
    lists: bool,
    intent: &mut Option<Intent>,
) {
    use super::songs::{LIST_ROWS, LISTS_MENU, NEW_LIST, list_rows, lists_over};
    use crate::PageAction;
    let Some(directory) = player.files.and_then(|files| files.directory.as_ref()) else {
        *intent = Some(Intent::CloseFolderMenu);
        return;
    };
    let (name, songs, kept) = if let Some(entry) = entry {
        let Some(found) = directory
            .entries
            .iter()
            .find(|found| found.id == entry && found.directory)
        else {
            *intent = Some(Intent::CloseFolderMenu);
            return;
        };
        (&found.name, &found.songs, found.kept)
    } else {
        (&directory.title, &directory.songs, directory.kept)
    };
    let filled = !songs.is_empty();
    let x = at.0 - 200.0;
    if lists && filled {
        let mut rows = [MenuItem::new(""); LIST_ROWS];
        let count = list_rows(&mut rows, catalog, None);
        let y = if ui.view_size().width < compact::BREAKPOINT {
            lists_over(ui, catalog, at, None).1
        } else {
            at.1
        };
        let menu = action_menu::show(ui, "folder-menu", (x, y), &rows[..count], &LISTS_MENU);
        *intent = match menu.chosen_id {
            Some(NEW_LIST) => Some(Intent::NewFolderList(entry)),
            Some(list) => Some(Intent::FolderAction(entry, PageAction::AddToList(list))),
            None if menu.dismissed => Some(Intent::CloseFolderMenu),
            None => *intent,
        };
        return;
    }
    let rows = [
        MenuItem::new("Open folder").id(OPEN),
        MenuItem::new("Play folder").id(PLAY).disabled(!filled),
        MenuItem::new("Shuffle folder")
            .id(SHUFFLE)
            .disabled(!filled),
        MenuItem::new("Add to queue").id(QUEUE).disabled(!filled),
        MenuItem::new("Add to list").id(LISTS).disabled(!filled),
        MenuItem::new(if kept {
            "Stop keeping offline"
        } else {
            "Keep offline"
        })
        .id(KEEP)
        .disabled(!filled),
    ];
    let menu = action_menu::show(
        ui,
        "folder-menu",
        (x, at.1),
        &rows[usize::from(entry.is_none())..],
        &super::songs::MENU.name(name),
    );
    match menu.chosen_id {
        Some(OPEN) => {
            *intent = Some(Intent::Files(Request::Browse(Location {
                parent: entry,
                ..directory.location
            })))
        }
        Some(PLAY) => *intent = Some(entry.map_or(Intent::PlayFolder, Intent::PlayEntryFolder)),
        Some(SHUFFLE) => {
            *intent = Some(entry.map_or(Intent::ShuffleFolder, Intent::ShuffleEntryFolder))
        }
        Some(QUEUE) => *intent = Some(Intent::FolderAction(entry, PageAction::AddToQueue)),
        Some(LISTS) => *intent = Some(Intent::FolderLists),
        Some(KEEP) => *intent = Some(Intent::FolderAction(entry, PageAction::KeepOffline)),
        _ => {}
    }
    if menu.dismissed && intent.is_none() {
        *intent = Some(Intent::CloseFolderMenu);
    }
}

/// Keep the same modal when the choices give way to the form, including its focus trap and dismissal.
fn add_overlay(
    ui: &mut Ui,
    state: &ShellState,
    (title, subtitle): (&'static str, &'static str),
    files: Option<&crate::files::Snapshot>,
    mut body: impl FnMut(&mut Ui, &pxui::Button, Option<files_motion::Entrance>),
) -> bool {
    let form = state.server_form.is_some();
    let step = state
        .add_music
        .then(|| state.add_music_form.replace(Some(form)))
        .flatten()
        .filter(|previous| *previous != form)
        .map(|_| if form { 32.0 } else { -32.0 });
    let phone = ui.view_size().width < compact::BREAKPOINT;
    let overlay = if phone {
        pxui::Overlay::DEFAULT.present(pxui::Presentation::Bottom)
    } else {
        pxui::Overlay::DEFAULT
            .present(pxui::Presentation::Top)
            .w_px(480.0)
            .at(pxui::Point::new(
                0.0,
                (ui.content_rect().w * 0.12).min(96.0),
            ))
    };
    let button = pxui::Button::DEFAULT
        .variant(variant::KEY)
        .centered()
        .size(
            if phone { Size::Grow } else { Size::Fit },
            Size::Px(if phone { 48.0 } else { 36.0 }),
        )
        .pad(Edges::ZERO.l(16.0).r(16.0))
        .label(if phone { TEXT_15 } else { TEXT_14 })
        .look(&PLAY_KEY_LOOKS);
    if phone {
        // Add Music is an overlay, which closes in 72% of its entry time.
        let mut plate = pxui::PopupPlate::bottom_sheet();
        plate.leave = plate.enter * 0.72;
        action_menu::sheet_plate_with(ui, &plate);
    } else if state.add_music {
        action_menu::modal_scrim(ui);
        ui.popup_plate(&pxui::PopupPlate {
            beat: 0.0,
            rise: 0.0,
            ink_start: 0.0,
            ink_end: 0.001,
            ..pxui::PopupPlate::card_from_rest()
        });
    }
    ui.modal("add-music", &overlay.name(title), |ui| {
        let print = !phone && !form;
        let inset = if phone { 16.0 } else { 24.0 };
        let bottom = if phone {
            ui.environment().safe_area[2] + 12.0
        } else {
            22.0
        };
        let card = ui.node(
            "card",
            Node::column()
                .w(Size::Grow)
                .h(Size::Fit)
                .padding(Edges::new(inset, 22.0, inset, bottom)),
        );
        ui.within(&card, &mut |ui| {
            let header = ui.view_of("add-title", &title.as_ptr().addr(), |ui| {
                ui.label(title, SHEET_TITLE.grow());
                ui.label(subtitle, BODY_DIM.grow());
                spacer(ui, "header-gap", 14.0);
            });
            let layout = Node::column().w(Size::Grow).h(Size::Fit);
            ui.set_node_layout(&header, &layout);
            let enter = print.then(|| files_motion::Entrance::folder(ui, 0));
            if let Some(enter) = enter {
                enter.card_part(ui, &header, 0);
            }
            let connecting = files.is_some_and(|files| files.busy)
                && state.server_form.is_some_and(|form| form.sent.is_some());
            let revision = (
                state.revision,
                files.map(|files| files.revision),
                ui.view_size().width.to_bits(),
                connecting.then(|| ui.frame_index()),
            );
            let content = ui.view_of("add-content", &revision, |ui| {
                body(ui, &button, enter);
            });
            ui.set_node_layout(&content, &layout);
            if let Some(x) = step.filter(|_| !ui.tokens().reduced_motion) {
                files_motion::form_step(ui, &header, x, 0);
                files_motion::form_step(ui, &content, x, 1);
            }
        });
    })
    .open
}

fn add_footer(ui: &mut Ui, body: impl FnMut(&mut Ui)) {
    spacer(ui, "footer-gap", 14.0);
    rule(ui, "footer-rule", false);
    spacer(ui, "keys-gap", 14.0);
    ui.row(
        Node::row()
            .w(Size::Grow)
            .h(Size::Fit)
            .gap(8.0)
            .justify(Justify::End),
        body,
    );
}

fn source_icon(ui: &mut Ui, index: i64, ink: Rgba) {
    let node = ui.node("source-icon", Node::column().w_px(22.0).h_px(22.0));
    ui.canvas(&node, move |paint, rect| {
        let scale = rect.w / 24.0;
        let at = |x: f32, y: f32| (rect.x + x * scale, rect.y + y * scale);
        let stroke = pxui::Stroke::new(ink).width(1.6 * scale);
        let mut path = |points: &[(f32, f32)]| {
            for pair in points.windows(2) {
                let [(x, y), (u, v)] = [pair[0], pair[1]];
                paint.curve(at(x, y), at((x + u) / 2.0, (y + v) / 2.0), at(u, v), stroke);
            }
        };
        match index {
            0 => crate::icons::folder(paint, rect, ink),
            1 => {
                path(&[
                    (6., 3.5),
                    (14., 3.5),
                    (18., 7.5),
                    (18., 20.5),
                    (6., 20.5),
                    (6., 3.5),
                ]);
                path(&[(14., 3.5), (14., 7.5), (18., 7.5)]);
            }
            _ => {
                for y in [5., 13.] {
                    path(&[(4., y), (20., y), (20., y + 6.), (4., y + 6.), (4., y)]);
                    path(&[(7.5, y + 3.), (7.51, y + 3.)]);
                }
            }
        }
    });
}

pub(super) fn add_music(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    state: &ShellState,
    intent: &mut Option<Intent>,
) {
    let enabled = player
        .files
        .is_some_and(|files| files.account.is_some() && !files.busy);
    let open = add_overlay(
        ui,
        state,
        ("Add music", "Files stay where they are"),
        player.files,
        |ui, button, enter| {
            let phone = ui.view_size().width < compact::BREAKPOINT;
            let folder = if phone {
                "Watched for changes. iCloud Drive, Google Drive, Dropbox, On My iPhone, USB drives, SMB servers."
            } else {
                "Watched for changes. Local folders, USB drives and mounted shares."
            };
            for (index, title, detail, action) in [
                (0, "A folder", folder, Intent::ChooseFolder),
                (
                    1,
                    "Some files",
                    "Play them now; they join the library too.",
                    Intent::ChooseAudio,
                ),
                (2, "A server…", SERVER_DESCRIPTION, Intent::ShowAddServer),
            ] {
                let mut choice = |ui: &mut Ui| {
                    rule(ui, "choice-rule", false);
                    let width = ui.view_size().width;
                    let body = if phone {
                        width - 32.0
                    } else {
                        width.min(480.0) - 48.0
                    };
                    let detail_height = ui
                        .text_service()
                        .measure(detail, OPTION_DETAIL, Some((body - 80.0).max(1.0)))
                        .map_or(18.2, |metrics| metrics.height);
                    let height = (41.0 + detail_height).max(63.0);
                    let row = Node::row()
                        .w(Size::Grow)
                        .h_px(height)
                        .pad_x(4.0)
                        .pad_y(10.0)
                        .gap(16.0)
                        .align(Align::Center)
                        .role(Role::Button);
                    let option = ui.button_content(
                        "choice",
                        &pxui::Button::DEFAULT
                            .variant(variant::ROW)
                            .size(Size::Grow, Size::Px(height))
                            .pad(Edges::ZERO)
                            .look(&SIDE_ROW_LOOKS)
                            .disabled(!enabled)
                            .name(title),
                        |ui, _| {
                            ui.row(row.role(Role::Unknown), |ui| {
                                let ink = Rgba::token(if enabled { SECONDARY } else { TERTIARY });
                                source_icon(ui, index, ink);
                                ui.column(Node::column().w(Size::Grow).h(Size::Fit), |ui| {
                                    ui.label(
                                        title,
                                        TEXT_15
                                            .weight(500)
                                            .color(if enabled { INK } else { TERTIARY })
                                            .grow()
                                            .role(Role::Unknown),
                                    );
                                    ui.label(detail, OPTION_DETAIL);
                                });
                                let arrow =
                                    ui.node("chevron", Node::column().w_px(18.0).h_px(18.0));
                                ui.canvas(&arrow, move |paint, rect| {
                                    crate::icons::chevron(paint, rect, ink)
                                });
                            });
                        },
                    );
                    ui.a11y_name(&option.handle, title);
                    if option.clicked {
                        *intent = Some(action);
                    }
                };
                ui.id(Key::Id(index), |ui| {
                    if let Some(enter) = enter {
                        let row = files_motion::group(ui, "choice-row", &mut choice);
                        enter.card_part(ui, &row, index as usize + 1);
                    } else {
                        choice(ui);
                    }
                });
            }
            let mut footer = |ui: &mut Ui| {
                add_footer(ui, |ui| {
                    if ui.button("close", "Close", button).clicked {
                        *intent = Some(Intent::CloseSourceMenu);
                    }
                });
            };
            if let Some(enter) = enter {
                let keys = files_motion::group(ui, "add-footer", footer);
                enter.card_part(ui, &keys, 4);
            } else {
                footer(ui);
            }
        },
    );
    if !open && intent.is_none() {
        *intent = Some(Intent::CloseSourceMenu);
    }
}

const SERVER_DESCRIPTION: &str = "Connect an OpenSubsonic music server.";
/// A form field: its editor is as tall as its plate, so a tap anywhere on it lands in the text.
const FIELD_TEXT: Label = TEXT_15.line_height(36.0).color(INK);
pub(super) const FIELD: pxui::TextField = pxui::TextField::SEARCH.action(pxui::ReturnKey::Done);
const CONNECT_LOOKS: States = PLAY_PRIMARY_LOOKS.disabled(PANEL_FILL.text(Rgba::token(TERTIARY)));

pub(super) fn server_form(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    state: &ShellState,
    form: ServerForm,
    intent: &mut Option<Intent>,
) {
    let files = player.files;
    if form
        .sent
        .is_some_and(|sent| files.is_some_and(|files| files.servers_saved != sent))
    {
        *intent = Some(Intent::CloseSourceMenu);
        return;
    }
    let title = if form.edit.is_some() {
        "Edit Server"
    } else {
        "Add Server"
    };
    let open = add_overlay(
        ui,
        state,
        (title, SERVER_DESCRIPTION),
        files,
        |ui, button, _| {
            server_fields(
                ui,
                files,
                form,
                state.server_password_revision,
                button,
                state.add_music,
                intent,
            );
        },
    );
    if !open && intent.is_none() {
        *intent = Some(Intent::CloseSourceMenu);
    }
}

/// A playlist name field, focused when it first appears.
pub(super) fn field(
    ui: &mut Ui,
    value: &str,
    style: &pxui::TextField,
    prompt: &str,
    take: bool,
    changed: &mut dyn FnMut(&str),
) {
    let plate = ui.node(
        "plate",
        Node::column()
            .w(Size::Grow)
            .h_px(36.0)
            .pad_x(10.0)
            .look(KEY_FILL.border(Rgba::token(LINE), 1.0)),
    );
    let mut focused = false;
    ui.within(&plate, &mut |ui| {
        let field = ui.text_field_styled("input", value, style, FIELD_TEXT, prompt, TERTIARY);
        let editor = field.response.handle;
        focused = field.response.focused;
        if let Some(text) = field.changed {
            changed(text);
        }
        if take && ui.state(&editor, 0) == 0 {
            ui.focus_box(&editor);
            ui.set_state(&editor, 1);
        }
    });
    if focused {
        ui.style(
            &plate,
            &States::of(KEY_FILL.border(Rgba::token(INK), 2.0)),
            State::default(),
        );
    }
}

fn server_fields(
    ui: &mut Ui,
    files: Option<&crate::files::Snapshot>,
    mut form: ServerForm,
    revision: i64,
    button: &pxui::Button,
    from_choices: bool,
    intent: &mut Option<Intent>,
) {
    let busy = files.is_none_or(|files| files.account.is_none() || files.busy);
    let connecting = busy && form.sent.is_some();
    let ready = !busy && form.credentials().is_some();
    let kept = if form.edit.is_some() { "Unchanged" } else { "" };
    let insecure = form.insecure();
    let (height, font) = if ui.view_size().width < compact::BREAKPOINT {
        (44.0, TEXT_16)
    } else {
        (40.0, TEXT_15)
    };
    let mut edited = false;
    for (index, name, prompt, style, value) in [
        (
            0,
            "Server URL",
            "https://music.example.com",
            FIELD.email_keyboard(true),
            &mut form.url,
        ),
        (1, "Username", "", FIELD, &mut form.username),
        (2, "Password", kept, FIELD.secure(true), &mut form.password),
    ] {
        // The editor keeps undo by key: each opened form starts with fresh ones.
        ui.id(Key::Id(revision * 4 + index), |ui| {
            if index != 0 {
                spacer(ui, "field-gap", 12.0);
            }
            ui.label(name, CAPTION);
            spacer(ui, "name-gap", 4.0);
            let invalid = index == 0 && insecure;
            let border = if invalid { DANGER } else { kit::LINE };
            let plate = ui.node(
                "plate",
                Node::column()
                    .w(Size::Grow)
                    .h_px(height)
                    .pad_x(11.0)
                    .look(KEY_FILL.border(Rgba::token(border), 1.0)),
            );
            ui.within(&plate, &mut |ui| {
                let shown = *value;
                let field = ui.text_field_styled(
                    "input",
                    shown.as_ref().map_or("", Query::as_str),
                    &style.name(name),
                    font.line_height(height).color(INK),
                    prompt,
                    TERTIARY,
                );
                if let Some(text) = field.changed.and_then(Query::new) {
                    *value = Some(text);
                    edited = true;
                }
                if field.response.focused && !invalid {
                    ui.style(
                        &plate,
                        &States::of(KEY_FILL.border(Rgba::token(ColorToken::ACCENT), 1.0)),
                        State::default(),
                    );
                }
            });
            if invalid {
                ui.label(
                    "Use a server URL that starts with https://.",
                    PARAGRAPH_13.color(DANGER),
                );
            } else if index == 0 {
                spacer(ui, "validation", 18.0);
            }
        });
    }
    if edited {
        *intent = Some(Intent::EditServerForm(form));
    }
    spacer(ui, "note-gap", 14.0);
    if connecting {
        ui.progress("connecting", "Connecting", None, &BAR);
    } else if busy {
        ui.label("Finishing other work on your folders first.", OPTION_DETAIL);
    } else if let Some(error) =
        files.filter(|files| form.sent.is_some() && !files.server_error.is_empty())
    {
        ui.label(&error.server_error, PARAGRAPH_13.color(DANGER));
    } else {
        ui.label(
            "Works with Navidrome and other Subsonic servers.",
            OPTION_DETAIL,
        );
    }
    add_footer(ui, |ui| {
        if ui.button("cancel", "Cancel", button).clicked {
            *intent = Some(if from_choices {
                Intent::ShowAddMusic
            } else {
                Intent::CloseSourceMenu
            });
        }
        let label = if connecting {
            "Connecting…"
        } else if form.edit.is_some() {
            "Save"
        } else {
            "Add server"
        };
        let key = button.look(&CONNECT_LOOKS).disabled(!ready);
        if ui.button("connect", label, &key).clicked && intent.is_none() {
            form.sent = files.map(|files| files.servers_saved);
            *intent = Some(Intent::AddServer(form));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::{Directory, Entry, Folder, Snapshot};

    thread_local! {
        /// How many times the phone folder list prepared its row flags and counts (an O(rows) pass), for the warm-frame check.
        pub(super) static FOLDER_PASSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }
    use pxui::{Event, FrameIn, Platform};
    use std::sync::Arc;

    fn frame(
        ui: &mut Ui,
        files: &Snapshot,
        catalog: &Catalog,
        state: &ShellState,
        time: &mut f64,
        events: &[Event],
        intent: &mut Option<Intent>,
    ) {
        frame_at(
            (1440.0, 872.0),
            ui,
            files,
            catalog,
            state,
            time,
            events,
            intent,
        )
    }
    #[allow(clippy::too_many_arguments)]
    fn frame_at(
        size: (f32, f32),
        ui: &mut Ui,
        files: &Snapshot,
        catalog: &Catalog,
        state: &ShellState,
        time: &mut f64,
        events: &[Event],
        intent: &mut Option<Intent>,
    ) {
        *time += 1.0 / 60.0;
        crate::testing::frame(
            ui,
            &{
                let mut frame = FrameIn::new(size.0, size.1).time(*time);
                frame = frame.events(events);
                frame
            },
            &mut |ui| {
                shell(
                    ui,
                    &PlayerView {
                        files: Some(files),
                        ..Default::default()
                    },
                    0.0,
                    catalog,
                    state,
                    intent,
                )
            },
        )
        .unwrap();
    }
    fn click(
        ui: &mut Ui,
        files: &Snapshot,
        catalog: &Catalog,
        state: &ShellState,
        time: &mut f64,
        name: &str,
    ) -> Option<Intent> {
        click_at((1440.0, 872.0), ui, files, catalog, state, time, name)
    }
    fn click_at(
        size: (f32, f32),
        ui: &mut Ui,
        files: &Snapshot,
        catalog: &Catalog,
        state: &ShellState,
        time: &mut f64,
        name: &str,
    ) -> Option<Intent> {
        let frame = |ui: &mut Ui,
                     files: &Snapshot,
                     catalog: &Catalog,
                     state: &ShellState,
                     time: &mut f64,
                     events: &[Event],
                     intent: &mut Option<Intent>| {
            frame_at(size, ui, files, catalog, state, time, events, intent)
        };
        if state.source_menu.is_some()
            || state.remove_source.is_some()
            || state.folder_menu.is_some()
            || state.add_music
            || state.server_form.is_some()
        {
            frame(ui, files, catalog, state, time, &[], &mut None);
            *time += f64::from(crate::motion::TOW.seconds);
            frame(ui, files, catalog, state, time, &[], &mut None);
        }
        let node = ui
            .a11y_nodes()
            .iter()
            .filter(|node| ui.a11y_name_of(node) == name)
            .min_by_key(|node| {
                (
                    !node.is_role(Role::TextField),
                    !node.is_role(Role::MenuItem),
                    !node.is_role(Role::Button),
                )
            })
            .unwrap_or_else(|| panic!("missing {name}"));
        let rect = node.rect;
        let hit_x = if node.is_role(Role::TextField) {
            0.75
        } else {
            0.5
        };
        let (x, y) = (rect.x + rect.w * hit_x, rect.y + rect.h * 0.5);
        let mut intent = None;
        frame(
            ui,
            files,
            catalog,
            state,
            time,
            &[
                Event::pointer(input::wire::POINTER_MOVED, 0, x as f64, y as f64),
                Event::pointer(input::wire::POINTER_PRESSED, 0, x as f64, y as f64),
            ],
            &mut intent,
        );
        frame(
            ui,
            files,
            catalog,
            state,
            time,
            &[Event::pointer(
                input::wire::POINTER_RELEASED,
                0,
                x as f64,
                y as f64,
            )],
            &mut intent,
        );
        intent
    }

    fn names(ui: &Ui) -> Vec<String> {
        ui.a11y_nodes()
            .iter()
            .map(|node| ui.a11y_name_of(node).to_string())
            .collect()
    }

    #[test]
    fn server_form_validates_submits_keeps_its_text_on_error_and_closes_once_saved() {
        mem_sys::set_peer(pxui::library_counter);
        for size in [(1440.0, 872.0), (390.0, 844.0)] {
            let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
            ui.set_a11y(true);
            let mut files = Snapshot {
                account: Some(42),
                ..Default::default()
            };
            let catalog = Catalog::default();
            let mut state = ShellState::default();
            let mut time = 0.0;
            let draw = |ui: &mut Ui, files: &Snapshot, state: &ShellState, time: &mut f64| {
                for _ in 0..3 {
                    frame_at(size, ui, files, &catalog, state, time, &[], &mut None);
                }
                *time += f64::from(crate::motion::TOW.seconds);
                frame_at(size, ui, files, &catalog, state, time, &[], &mut None);
            };
            let click =
                |ui: &mut Ui, files: &Snapshot, state: &ShellState, time: &mut f64, name: &str| {
                    click_at(size, ui, files, &catalog, state, time, name)
                };
            let enabled = |ui: &Ui| {
                ui.a11y_nodes()
                    .iter()
                    .find(|node| {
                        node.is_role(Role::Button) && ui.a11y_name_of(node) == "Add server"
                    })
                    .unwrap()
                    .states
                    & pxui::A11yStates::ENABLED.bits()
                    != 0
            };
            state.apply(Intent::Navigate(Route::Files));
            state.apply(Intent::ShowAddMusic);
            draw(&mut ui, &files, &state, &mut time);
            let phone = size.0 < compact::BREAKPOINT;
            let button = |ui: &Ui, name: &str| {
                ui.a11y_nodes()
                    .iter()
                    .find(|node| node.is_role(Role::Button) && ui.a11y_name_of(node) == name)
                    .unwrap()
                    .rect
            };
            let row = button(&ui, "Some files");
            assert_eq!(row.w, if phone { size.0 - 32.0 } else { 432.0 });
            assert_eq!(row.h, 63.0);
            let close = button(&ui, "Close");
            assert_eq!(close.h, if phone { 48.0 } else { 36.0 });
            if phone {
                assert_eq!(close.w, row.w);
                assert!((close.y + close.h + 12.0).round() == size.1, "{close:?}");
            } else {
                assert_eq!(row.x, (size.0 - row.w) * 0.5);
                assert_eq!(close.x + close.w, row.x + row.w);
            }
            assert_eq!(
                click(&mut ui, &files, &state, &mut time, "A server…"),
                Some(Intent::ShowAddServer)
            );
            state.apply(Intent::ShowAddServer);
            let server_url =
                |ui: &Ui| pxui::testing::find(ui, Role::TextField, "Server URL").unwrap();
            frame_at(
                size,
                &mut ui,
                &files,
                &catalog,
                &state,
                &mut time,
                &[],
                &mut None,
            );
            let entering = server_url(&ui);
            draw(&mut ui, &files, &state, &mut time);
            assert!(entering.x > server_url(&ui).x + 20.0);
            assert!(!enabled(&ui));

            let cancel = button(&ui, "Cancel");
            let add = button(&ui, "Add server");
            assert_eq!(cancel.y, add.y);
            assert_eq!(add.x - cancel.x - cancel.w, 8.0);
            if phone {
                assert_eq!(cancel.w, add.w);
            }

            // Drive the real fields to verify the retained model gets each change.
            for (name, value) in [
                ("Server URL", "http://music.example.ts.net"),
                ("Username", "listener"),
                ("Password", "fixture-secret"),
            ] {
                assert_eq!(click(&mut ui, &files, &state, &mut time, name), None);
                let event = Event {
                    text: pxui::Str::from(value),
                    ..Event::new(Event::TEXT_INPUT)
                };
                let mut intent = None;
                frame_at(
                    size,
                    &mut ui,
                    &files,
                    &catalog,
                    &state,
                    &mut time,
                    &[event],
                    &mut intent,
                );
                let Some(Intent::EditServerForm(form)) = intent else {
                    panic!("field did not edit: {name}")
                };
                assert!(!format!("{form:?}").contains(value));
                state.apply(Intent::EditServerForm(form));
                draw(&mut ui, &files, &state, &mut time);
                assert!(!enabled(&ui));
            }
            assert_eq!(
                click(&mut ui, &files, &state, &mut time, "Add server"),
                None
            );
            let mut form = state.server_form.unwrap();
            form.url = Query::new(" music.example.ts.net ");
            state.apply(Intent::EditServerForm(form));
            draw(&mut ui, &files, &state, &mut time);
            assert!(enabled(&ui));
            mem_sys::local_reset();
            draw(&mut ui, &files, &state, &mut time);
            assert_eq!(
                mem_sys::local_alloc_count(),
                0,
                "warm server form allocated"
            );

            let submit = click(&mut ui, &files, &state, &mut time, "Add server").unwrap();
            let Intent::AddServer(submitted) = submit else {
                panic!("expected AddServer")
            };
            assert_eq!(
                submitted.credentials(),
                Some(("music.example.ts.net", "listener", "fixture-secret"))
            );
            state.apply(submit);
            files.busy = true;
            files.revision += 1;
            draw(&mut ui, &files, &state, &mut time);
            assert_eq!(
                click(&mut ui, &files, &state, &mut time, "Connecting…"),
                None
            );
            files.busy = false;
            files.server_error = "Wrong username or password.".into();
            files.revision += 1;
            draw(&mut ui, &files, &state, &mut time);
            assert!(enabled(&ui), "a refused form can be sent again as it is");
            let password = ui
                .a11y_nodes()
                .iter()
                .find(|node| node.is_role(Role::TextField) && ui.a11y_name_of(node) == "Password")
                .unwrap();
            assert!(ui.a11y_value_of(password).is_none_or(str::is_empty));
            assert!(names(&ui).contains(&files.server_error));

            let cancel = click(&mut ui, &files, &state, &mut time, "Cancel");
            assert_eq!(cancel, Some(Intent::ShowAddMusic));
            files.servers_saved += 1;
            files.revision += 1;
            let mut saved = None;
            frame_at(
                size,
                &mut ui,
                &files,
                &catalog,
                &state,
                &mut time,
                &[],
                &mut saved,
            );
            assert_eq!(saved, Some(Intent::CloseSourceMenu));
            state.apply(saved.unwrap());
            assert!(state.server_form.is_none());

            // Editing a saved source with an empty password leaves its stored password in place.
            let target = Target {
                user: 42,
                source: 7,
                root: 3,
            };
            let edit = ServerForm::editing(
                target,
                &Folder {
                    path: "https://music.example.com".into(),
                    server_user: "listener".into(),
                    ..Default::default()
                },
            );
            state.apply(Intent::EditServer(edit));
            draw(&mut ui, &files, &state, &mut time);
            let Some(Intent::AddServer(saved)) = click(&mut ui, &files, &state, &mut time, "Save")
            else {
                panic!("expected a server edit");
            };
            assert_eq!(saved.edited_source(), Some(target));
            assert_eq!(
                saved.credentials(),
                Some(("https://music.example.com", "listener", ""))
            );
        }
    }

    #[test]
    fn server_card_options_offer_backup_and_regular_rescan() {
        mem_sys::set_peer(pxui::library_counter);
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let target = Target {
            user: 42,
            source: 17,
            root: 19,
        };
        let files = Snapshot {
            account: Some(target.user),
            sources: Arc::from([Folder {
                id: target.source,
                root: target.root,
                name: "music.example.ts.net".into(),
                is_server: true,
                ..Default::default()
            }]),
            ..Default::default()
        };
        let catalog = Catalog::default();
        for size in [(1440.0, 872.0), (390.0, 778.0)] {
            let mut state = ShellState::default();
            state.apply(Intent::Navigate(Route::Files));
            let mut time = 0.0;
            for (label, expected) in [
                ("Back up to server", Intent::BackupSource(target)),
                (
                    "Rescan now",
                    Intent::Files(Request::Rescan(Location {
                        user: target.user,
                        source: target.source,
                        parent: None,
                    })),
                ),
            ] {
                for _ in 0..3 {
                    frame_at(
                        size,
                        &mut ui,
                        &files,
                        &catalog,
                        &state,
                        &mut time,
                        &[],
                        &mut None,
                    );
                }
                let menu = click_at(
                    size, &mut ui, &files, &catalog, &state, &mut time, "Options",
                )
                .unwrap();
                assert!(matches!(menu, Intent::SourceMenu(found, _) if found == target));
                state.apply(menu);
                for _ in 0..3 {
                    frame_at(
                        size,
                        &mut ui,
                        &files,
                        &catalog,
                        &state,
                        &mut time,
                        &[],
                        &mut None,
                    );
                }
                assert_eq!(
                    click_at(size, &mut ui, &files, &catalog, &state, &mut time, label),
                    Some(expected)
                );
                state.apply(Intent::CloseSourceMenu);
            }
            let progress = Snapshot {
                revision: files.revision + 1,
                syncing_server: Some(target.source),
                progress: "Syncing… 1,500 of 2,886".into(),
                busy: true,
                ..files.clone()
            };
            let draw_progress = |ui: &mut Ui, time: &mut f64| {
                frame_at(size, ui, &progress, &catalog, &state, time, &[], &mut None);
            };
            for _ in 0..30 {
                draw_progress(&mut ui, &mut time);
            }
            assert!(names(&ui).contains(&progress.progress));
            mem_sys::local_reset();
            draw_progress(&mut ui, &mut time);
            assert_eq!(
                mem_sys::local_alloc_count(),
                0,
                "warm server progress allocates"
            );
        }
    }

    #[test]
    fn folder_at_1024_keeps_toolbar_and_name_column_readable() {
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let mut state = ShellState {
            panel_visible: true,
            ..Default::default()
        };
        state.apply(Intent::Navigate(Route::Files));
        let files = Snapshot {
            account: Some(1),
            directory: Some(Arc::new(Directory {
                title: "Music server".into(),
                songs: Arc::from([1]),
                filter_counts: ["9234".into(), "87".into(), "9147".into()],
                entries: vec![Entry {
                    id: 1,
                    name: "North Quartet".into(),
                    kind: "Folder · 7 songs".into(),
                    time: "45 min".into(),
                    directory: true,
                    ..Default::default()
                }],
                ..Default::default()
            })),
            ..Default::default()
        };
        let catalog = Catalog::default();
        let player = PlayerView {
            files: Some(&files),
            ..Default::default()
        };
        for _ in 0..3 {
            crate::testing::frame(
                &mut ui,
                &pxui::FrameIn::new(1024.0, 768.0).reduced_motion(true),
                &mut |ui| shell(ui, &player, 0.0, &catalog, &state, &mut None),
            )
            .unwrap();
        }
        let rect = |ui: &Ui, name| {
            ui.a11y_nodes()
                .iter()
                .find(|node| ui.a11y_name_of(node) == name)
                .unwrap_or_else(|| panic!("missing {name}"))
                .rect
        };
        let play = rect(&ui, "Play folder");
        let in_cloud = rect(&ui, "In cloud");
        assert_eq!(play.y, in_cloud.y);
        assert!(in_cloud.x + in_cloud.w <= 672.0);
        let name = rect(&ui, "North Quartet");
        assert!(name.w >= 80.0, "{name:?}");
        for (text, style) in [("Folder · 7 songs", TEXT_14), ("45 min", MONO_12)] {
            let needed = ui.text_service().width(text, style, None).unwrap();
            let actual = rect(&ui, text).w;
            assert!(
                actual >= needed,
                "{text} needs {needed} points, got {actual}"
            );
        }
    }

    #[test]
    fn source_cards_and_folder_pages_show_swift_labels_route_actions_and_stay_allocation_free() {
        use crate::files::Glyph;
        use lw_core::{FileAvailability, FileState};
        mem_sys::set_peer(pxui::library_counter);
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let card = |id: i64, name: &str, error: Option<&str>| Folder {
            id,
            root: id + 10,
            name: name.into(),
            path: "/Music/Library".into(),
            server_user: String::new(),
            is_server: false,
            has_backup_folder: false,
            count: "34 songs".into(),
            stats: "2 kept offline · 6 in cloud".into(),
            on_device: 28.0 / 34.0,
            scan_status: String::new(),
            error: error.map(Into::into),
            current: id == 1,
        };
        let mut files = Snapshot {
            revision: 1,
            account: Some(42),
            source_count: "2 sources, watched for changes".into(),
            offline_usage: "0.0 of 8 GB".into(),
            sources: Arc::from([
                card(1, "iCloud Drive", None),
                card(2, "Dropbox", Some("Access expired.")),
            ]),
            ..Default::default()
        };
        let catalog = Catalog::default();
        let mut state = ShellState::default();
        state.apply(Intent::Navigate(Route::Files));
        let mut time = 0.0;
        for _ in 0..3 {
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        let seen = names(&ui);
        for expected in [
            "Folders",
            "2 sources, watched for changes",
            "iCloud Drive",
            "34 songs",
            "2 kept offline · 6 in cloud",
            "Access expired.",
            "Reconnect folder",
            "Options",
            "Offline space",
            "0.0 of 8 GB",
            "Cloud songs download when played and the next two download ahead. Pinned folders stay.",
        ] {
            assert!(
                seen.iter().any(|name| name == expected),
                "missing {expected}: {seen:?}"
            );
        }
        for round in 0..5 {
            mem_sys::local_reset();
            for _ in 0..10 {
                frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
            }
            if round >= 3 {
                assert_eq!(
                    mem_sys::local_alloc_count(),
                    0,
                    "warm source cards allocate"
                );
            }
        }
        let location = Location {
            user: 42,
            source: 1,
            parent: Some(5),
        };
        let glyph = |state, availability, pinned| {
            Some(Glyph {
                state,
                availability: Some(availability),
                pinned,
            })
        };
        let entry = |id: i64, name: &str, audio: bool, glyph| Entry {
            id,
            name: name.into(),
            number: if audio { id.to_string() } else { String::new() },
            kind: if audio {
                "flac audio".into()
            } else {
                "Not audio".into()
            },
            size: "20.3 MB".into(),
            time: "2:29".into(),
            glyph,
            audio,
            ..Default::default()
        };
        files.directory = Some(Arc::new(Directory {
            location,
            source_root: 5,
            up: Some(4),
            title: "Field Recordings 04".into(),
            breadcrumb: "iCloud Drive / Halden Marsh / Field Recordings 04".into(),
            summary: "8 songs · 310.9 MB · 7 offline".into(),
            detail: "3 items".into(),
            songs: Arc::from([1, 2]),
            filters: [vec![0], vec![1]],
            filter_counts: ["2".into(), "1".into(), "1".into()],
            entries: vec![
                entry(
                    1,
                    "01 Blue Hour.flac",
                    true,
                    glyph(FileState::Copied, FileAvailability::OnDevice, true),
                ),
                entry(2, "02 Sodium.flac", true, None),
                entry(3, "cover.jpg", false, None),
            ],
            ..Default::default()
        }));
        files.revision += 1;
        for _ in 0..3 {
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        let seen = names(&ui);
        for expected in [
            "Back",
            "iCloud Drive",
            "Halden Marsh",
            "Field Recordings 04",
            "8 songs · 310.9 MB · 7 offline",
            "Play folder",
            "Shuffle",
            "Keep offline",
            "All",
            "Offline",
            "In cloud",
            "#",
            "Name",
            "Kind",
            "Size",
            "On device",
            "Time",
            "01 Blue Hour.flac",
            "flac audio",
            "Not audio",
            "cover.jpg",
            "20.3 MB",
            "2:29",
        ] {
            assert!(
                seen.iter().any(|name| name == expected),
                "missing {expected}: {seen:?}"
            );
        }
        assert_eq!(
            click(&mut ui, &files, &catalog, &state, &mut time, "Offline"),
            Some(Intent::FilesFilter(FilesFilter::Offline))
        );
        state.apply(Intent::FilesFilter(FilesFilter::Offline));
        for _ in 0..3 {
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        assert!(names(&ui).iter().any(|name| name == "01 Blue Hour.flac"));
        assert!(
            !names(&ui)
                .iter()
                .any(|name| name == "02 Sodium.flac" || name == "cover.jpg")
        );
        state.apply(Intent::FilesFilter(FilesFilter::All));
        for _ in 0..3 {
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        // Swift's desktop folder page has no Import or options keys: they are its right-click menu
        assert!(
            !seen
                .iter()
                .any(|name| name == "Import folder" || name == "Folder options"),
            "no keys over the page: {seen:?}"
        );
        assert!(
            seen.iter().any(|name| name == "Kept offline"),
            "the pinned on-device row's glyph says so"
        );
        for (label, intent) in [
            ("Play folder", Intent::PlayFolder),
            ("Shuffle", Intent::ShuffleFolder),
            ("Keep offline", Intent::KeepFolder),
        ] {
            assert_eq!(
                click(&mut ui, &files, &catalog, &state, &mut time, label),
                Some(intent)
            );
        }
        assert_eq!(
            click(&mut ui, &files, &catalog, &state, &mut time, "Import"),
            Some(Intent::Files(Request::ImportPath {
                user: 42,
                source: 1,
                path: 2
            })),
            "only the unimported audio row offers Import"
        );
        for round in 0..5 {
            mem_sys::local_reset();
            for _ in 0..10 {
                frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
            }
            if round >= 3 {
                assert_eq!(
                    mem_sys::local_alloc_count(),
                    0,
                    "warm folder page allocates"
                );
            }
        }
        // U4b.4 #73 / U2b.4.37: the table's folder row opens on a press, again on the next press (nothing is selected), and on Return,
        // never on an arrow key; a plain file's row is disabled and takes none
        let mut with_folder = Directory {
            location,
            source_root: 5,
            ..Default::default()
        };
        with_folder.entries = vec![
            Entry {
                id: 9,
                name: "Takes".into(),
                directory: true,
                ..Default::default()
            },
            Entry {
                id: 10,
                name: "Mixes".into(),
                directory: true,
                ..Default::default()
            },
            entry(3, "cover.jpg", false, None),
        ];
        files.directory = Some(Arc::new(with_folder));
        files.revision += 1;
        for _ in 0..3 {
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        let browse = Intent::Files(Request::Browse(Location {
            parent: Some(9),
            ..location
        }));
        assert_eq!(
            click(&mut ui, &files, &catalog, &state, &mut time, "Takes"),
            Some(browse)
        );
        state.apply(browse);
        assert_eq!(
            click(&mut ui, &files, &catalog, &state, &mut time, "Takes"),
            Some(browse),
            "a second press opens again"
        );
        for (key, want) in [
            (input::Key::ArrowDown, None),
            (input::Key::ArrowUp, None),
            (input::Key::Enter, Some(browse)),
        ] {
            let mut intent = None;
            let (down, up) = (
                Event::key(Event::KEY_PRESSED, key.code()),
                Event::key(Event::KEY_RELEASED, key.code()),
            );
            frame(
                &mut ui,
                &files,
                &catalog,
                &state,
                &mut time,
                &[down, up],
                &mut intent,
            );
            assert_eq!(
                intent, want,
                "{key:?}: arrows never open, Return opens the keyboard's row"
            );
        }
        assert_eq!(
            click(&mut ui, &files, &catalog, &state, &mut time, "cover.jpg"),
            None
        );
        let row = |name: &str| {
            ui.a11y_nodes()
                .iter()
                .find(|node| node.role == Role::Row as u32 && ui.a11y_name_of(node) == name)
                .map(|node| node.states & pxui::A11yStates::ENABLED.bits() != 0)
        };
        assert_eq!(
            (row("Takes"), row("cover.jpg")),
            (Some(true), Some(false)),
            "the folder's row is enabled, the plain file's disabled"
        );
        // Nothing saved: Play folder, Shuffle and Keep offline are disabled; kept shows Kept offline.
        let mut empty = Directory {
            location,
            source_root: 5,
            ..Default::default()
        };
        empty.entries = vec![entry(3, "cover.jpg", false, None)];
        files.directory = Some(Arc::new(empty));
        files.revision += 1;
        for _ in 0..3 {
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        assert_eq!(
            click(&mut ui, &files, &catalog, &state, &mut time, "Play folder"),
            None
        );
        assert_eq!(
            click(&mut ui, &files, &catalog, &state, &mut time, "Keep offline"),
            None
        );
    }

    #[test]
    fn files_virtualize_borrowed_rows_route_actions_and_scroll_without_warm_allocations() {
        mem_sys::set_peer(pxui::library_counter);
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let mut files = Snapshot {
            revision: 1,
            account: Some(42),
            source_count: "1 source".into(),
            sources: Arc::from([Folder {
                id: 7,
                root: 11,
                name: "Original music".into(),
                path: "/Music/Original".into(),
                count: "10000 indexed items".into(),
                current: true,
                ..Default::default()
            }]),
            ..Default::default()
        };
        let catalog = Catalog::default();
        let mut state = ShellState::default();
        state.apply(Intent::Navigate(Route::Files));
        let mut time = 0.0;
        for _ in 0..3 {
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        assert_eq!(
            click(&mut ui, &files, &catalog, &state, &mut time, "Add music"),
            Some(Intent::ShowAddMusic)
        );
        let target = Target {
            user: 42,
            source: 7,
            root: 11,
        };
        // An expired source's card offers Reconnect folder and Options instead of opening.
        let sources = files.sources.clone();
        files.sources = Arc::from([Folder {
            id: 7,
            root: 11,
            name: "Original music".into(),
            path: "/Music/Original".into(),
            count: "10000 indexed items".into(),
            error: Some("Access expired.".into()),
            current: true,
            ..Default::default()
        }]);
        files.revision += 1;
        for _ in 0..2 {
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        assert_eq!(
            click(
                &mut ui,
                &files,
                &catalog,
                &state,
                &mut time,
                "Reconnect folder"
            ),
            Some(Intent::ReconnectSource(target))
        );
        let menu = click(&mut ui, &files, &catalog, &state, &mut time, "Options").unwrap();
        assert!(
            matches!(menu, Intent::SourceMenu(value, (x, y)) if value == target && x > 0.0 && y > 0.0)
        );
        files.sources = sources;
        files.revision += 1;
        for _ in 0..2 {
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        state.apply(Intent::SourceMenu(target, (500.0, 200.0)));
        for _ in 0..2 {
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        assert_eq!(
            click(
                &mut ui,
                &files,
                &catalog,
                &state,
                &mut time,
                "Reconnect folder…"
            ),
            Some(Intent::ReconnectSource(target))
        );
        state.apply(Intent::CloseSourceMenu);
        for _ in 0..2 {
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        state.apply(Intent::SourceMenu(target, (500.0, 200.0)));
        for _ in 0..2 {
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        time += f64::from(crate::motion::TOW.seconds);
        frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        let remove_row = pxui::testing::find(&ui, Role::MenuItem, "Remove source").unwrap();
        let remove = click(
            &mut ui,
            &files,
            &catalog,
            &state,
            &mut time,
            "Remove source",
        )
        .unwrap();
        assert_eq!(remove, Intent::ConfirmRemoveSource(target));
        state.apply(remove);
        let origin = state.popup_origin.unwrap();
        assert!(
            (origin.y - remove_row.y).abs() <= 1.0,
            "{origin:?} vs {remove_row:?}"
        );
        for _ in 0..2 {
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        assert!(ui.a11y_nodes().iter().any(|node| node.is_role(Role::Dialog) && ui.a11y_name_of(node) == "Remove folder?"));
        assert_eq!(
            click(&mut ui, &files, &catalog, &state, &mut time, "Cancel"),
            Some(Intent::CloseRemoveSource)
        );
        state.apply(Intent::CloseRemoveSource);
        for _ in 0..2 {
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        for round in 0..6 {
            mem_sys::local_reset();
            for phase in 0..3 {
                state.source_menu = (phase == 1).then_some((target, (500.0, 200.0)));
                state.remove_source = (phase == 2).then_some(target);
                state.revision += 1;
                for _ in 0..3 {
                    frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
                }
            }
            if round >= 3 {
                assert_eq!(
                    mem_sys::local_alloc_count(),
                    0,
                    "warm source options and confirmation must retain their layouts"
                );
            }
        }
        assert_eq!(
            click(&mut ui, &files, &catalog, &state, &mut time, "Remove"),
            Some(Intent::Files(Request::Remove(target)))
        );
        files.busy = true;
        files.revision += 1;
        for _ in 0..2 {
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        assert_eq!(
            click(&mut ui, &files, &catalog, &state, &mut time, "Remove"),
            None
        );
        files.busy = false;
        files.revision += 1;
        let sources = files.sources.clone();
        files.sources = Arc::from([Folder {
            id: 7,
            root: 12,
            name: "Reconnected elsewhere".into(),
            path: "/Different music".into(),
            current: true,
            ..Default::default()
        }]);
        for _ in 0..2 {
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        assert_eq!(
            click(&mut ui, &files, &catalog, &state, &mut time, "Remove"),
            None,
            "an old confirmation cannot remove a reconnected root"
        );
        files.sources = sources;
        files.revision += 1;
        state.apply(Intent::CloseRemoveSource);
        for _ in 0..2 {
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        let location = Location {
            user: 42,
            source: 7,
            parent: None,
        };
        assert_eq!(
            click(
                &mut ui,
                &files,
                &catalog,
                &state,
                &mut time,
                "Original music"
            ),
            Some(Intent::Files(Request::Browse(location)))
        );
        files.revision += 1;
        files.directory = Some(Arc::new(Directory {
            source_root: 11,
            location: Location {
                parent: Some(11),
                ..location
            },
            up: None,
            title: "Original music".into(),
            detail: "10000 items".into(),
            entries: (0..10_000)
                .map(|id| Entry {
                    id,
                    name: format!("Track {id:05}.flac"),
                    kind: "flac audio".into(),
                    size: "0.0 MB".into(),
                    directory: false,
                    audio: true,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }));
        for _ in 0..3 {
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        assert!(
            ui.a11y_nodes().len() < 1000,
            "all 10000 paths must not become UI nodes"
        );
        // the folder menu (a right-click on the rows) leads with Import folder for the shown folder
        state.apply(Intent::SourceMenu(
            Target {
                user: 42,
                source: location.source,
                root: 11,
            },
            (400.0, 300.0),
        ));
        for _ in 0..2 {
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        assert_eq!(
            click(
                &mut ui,
                &files,
                &catalog,
                &state,
                &mut time,
                "Import folder"
            ),
            Some(Intent::Files(Request::Import(Location {
                parent: Some(11),
                ..location
            })))
        );
        state.apply(Intent::CloseSourceMenu);
        for round in 0..6 {
            mem_sys::local_reset();
            for step in 0..20 {
                let events = [
                    Event::pointer(input::wire::POINTER_MOVED, 0, 650.0, 400.0),
                    Event::pointer(
                        input::wire::SCROLLED,
                        0,
                        0.0,
                        if step < 10 { -1.0 } else { 1.0 },
                    ),
                ];
                let mut intent = None;
                frame(
                    &mut ui,
                    &files,
                    &catalog,
                    &state,
                    &mut time,
                    &events,
                    &mut intent,
                );
                assert_eq!(intent, None);
            }
            if round >= 3 {
                assert_eq!(mem_sys::local_alloc_count(), 0);
            }
        }
        files.revision += 1;
        files.busy = true;
        files.progress = "Indexing: 300 items".into();
        for _ in 0..3 {
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        assert_eq!(
            click(&mut ui, &files, &catalog, &state, &mut time, "Cancel"),
            Some(Intent::Files(Request::Cancel))
        );
        state.apply(Intent::SourceMenu(
            Target {
                user: 42,
                source: location.source,
                root: 11,
            },
            (400.0, 300.0),
        ));
        for _ in 0..2 {
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        assert_eq!(
            click(
                &mut ui,
                &files,
                &catalog,
                &state,
                &mut time,
                "Import folder"
            ),
            None,
            "a running job disables Import"
        );
        state.apply(Intent::CloseSourceMenu);
        for _ in 0..2 {
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        assert_eq!(
            click(&mut ui, &files, &catalog, &state, &mut time, "Back"),
            Some(Intent::Files(Request::Roots))
        );
        state.apply(Intent::Navigate(Route::Songs));
        assert!(!state.files_visible());
        for step in 0..3 {
            // Reach idle after navigation using the injected clock, without real waits.
            if step == 1 {
                time += 1.0;
            }
            frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        }
        let unchanged = ui.draw_revision();
        files.revision += 1;
        frame(&mut ui, &files, &catalog, &state, &mut time, &[], &mut None);
        assert_eq!(
            ui.draw_revision(),
            unchanged,
            "hidden Files progress must not redraw the library"
        );
        files.busy = false;
        files.progress.clear();
        files.revision += 1;
        state.apply(Intent::Navigate(Route::Files));
        for step in 0..3 {
            time += if step == 1 { 1.0 } else { 1.0 / 60.0 };
            crate::testing::frame(&mut ui, &FrameIn::new(640.0, 480.0).time(time), &mut |ui| {
                shell(
                    ui,
                    &PlayerView {
                        files: Some(&files),
                        ..Default::default()
                    },
                    0.0,
                    &catalog,
                    &state,
                    &mut None,
                );
            })
            .unwrap();
        }
        let back = ui
            .a11y_nodes()
            .iter()
            .find(|node| ui.a11y_name_of(node) == "Back")
            .unwrap()
            .rect;
        assert!(
            back.x >= 0.0 && back.x + back.w <= 640.0 && back.y + back.h <= 480.0,
            "Back: {back:?}"
        );
    }

    #[test]
    fn compact_folder_page_has_swift_keys_rows_and_routes_actions_without_warm_allocations() {
        mem_sys::set_peer(pxui::library_counter);
        let size = (390.0, 778.0);
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let location = Location {
            user: 42,
            source: 1,
            parent: Some(5),
        };
        let entry = |id: i64, name: &str, detail: &str, audio: bool, directory: bool| Entry {
            id,
            name: name.into(),
            detail: detail.into(),
            audio,
            directory,
            number: if audio { id.to_string() } else { String::new() },
            ..Default::default()
        };
        let directory = Directory {
            location,
            source_root: 5,
            up: Some(4),
            title: "Field Recordings".into(),
            breadcrumb: "iCloud / Field Recordings".into(),
            detail: "3 items".into(),
            songs: Arc::from([9_i64]),
            entries: vec![
                entry(1, "Takes", "Folder", false, true),
                entry(2, "01 Blue Hour.flac", "FLAC · 20.3 MB · 2:29", true, false),
                entry(3, "cover.jpg", "not audio", false, false),
            ],
            non_audio: 1,
            ..Default::default()
        };
        let files = Snapshot {
            revision: 1,
            account: Some(42),
            directory: Some(Arc::new(directory)),
            ..Default::default()
        };
        let (catalog, mut state, mut time) = (Catalog::default(), ShellState::default(), 0.0);
        state.apply(Intent::Navigate(Route::Files));
        for _ in 0..3 {
            frame_at(
                size,
                &mut ui,
                &files,
                &catalog,
                &state,
                &mut time,
                &[],
                &mut None,
            );
        }
        let seen = names(&ui);
        for expected in [
            "Back",
            "Folder options",
            "Play folder",
            "Shuffle folder",
            "Keep folder offline",
            "Takes",
            "01 Blue Hour.flac",
        ] {
            assert!(
                seen.iter().any(|name| name == expected),
                "missing {expected}: {seen:?}"
            );
        }
        assert!(
            !seen.iter().any(|name| name == "cover.jpg"),
            "non-audio files stay hidden without the setting"
        );
        for (label, intent) in [
            ("Play folder", Intent::PlayFolder),
            ("Shuffle folder", Intent::ShuffleFolder),
            ("Keep folder offline", Intent::KeepFolder),
            (
                "Back",
                Intent::Files(Request::Browse(Location {
                    parent: Some(4),
                    ..location
                })),
            ),
            (
                "Takes",
                Intent::Files(Request::Browse(Location {
                    parent: Some(1),
                    ..location
                })),
            ),
        ] {
            assert_eq!(
                click_at(size, &mut ui, &files, &catalog, &state, &mut time, label),
                Some(intent),
                "{label}"
            );
        }
        for round in 0..5 {
            mem_sys::local_reset();
            for _ in 0..10 {
                frame_at(
                    size,
                    &mut ui,
                    &files,
                    &catalog,
                    &state,
                    &mut time,
                    &[],
                    &mut None,
                );
            }
            if round >= 3 {
                assert_eq!(
                    mem_sys::local_alloc_count(),
                    0,
                    "warm compact folder page allocates"
                );
            }
        }
        // the rows' flags and the header's counts (one pass over every shown row) are prepared per snapshot, filter, mode and marks:
        // a warm frame reads them and walks no row (U4b review ruling 3)
        let passes = FOLDER_PASSES.get();
        for _ in 0..10 {
            frame_at(
                size,
                &mut ui,
                &files,
                &catalog,
                &state,
                &mut time,
                &[],
                &mut None,
            );
        }
        assert_eq!(FOLDER_PASSES.get(), passes, "a warm frame prepares nothing");
        state.apply(Intent::SelectMode(true));
        frame_at(
            size,
            &mut ui,
            &files,
            &catalog,
            &state,
            &mut time,
            &[],
            &mut None,
        );
        assert_eq!(
            FOLDER_PASSES.get(),
            passes + 1,
            "a mode change prepares once"
        );
    }

    #[test]
    fn compact_folder_select_mode_folder_menus_and_hidden_footer_route_intents_without_warm_allocations()
     {
        use lw_core::FileAvailability::OnDevice;
        mem_sys::set_peer(pxui::library_counter);
        let size = (390.0, 778.0);
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let location = Location {
            user: 42,
            source: 1,
            parent: Some(5),
        };
        let glyph = Some(crate::files::Glyph {
            state: lw_core::FileState::Copied,
            availability: Some(OnDevice),
            pinned: false,
        });
        let audio = |id: i64, name: &str, song: i64| Entry {
            id,
            name: name.into(),
            detail: "FLAC".into(),
            audio: true,
            song: Some(song),
            glyph,
            ..Default::default()
        };
        let directory = Directory {
            location,
            source_root: 5,
            up: Some(4),
            title: "Field".into(),
            detail: "4 items".into(),
            songs: Arc::from([9_i64, 10, 11]),
            entries: vec![
                Entry {
                    id: 1,
                    name: "Takes".into(),
                    detail: "Folder".into(),
                    directory: true,
                    songs: Arc::from([11_i64]),
                    ..Default::default()
                },
                audio(2, "01 Here.flac", 9),
                audio(3, "02 There.flac", 10),
                Entry {
                    id: 4,
                    name: "cover.jpg".into(),
                    detail: "not audio".into(),
                    ..Default::default()
                },
            ],
            non_audio: 1,
            hidden_label: "1 non-audio file hidden ·".into(),
            filter_counts: ["2".into(), "2".into(), "0".into()],
            ..Default::default()
        };
        let files = Snapshot {
            revision: 1,
            account: Some(42),
            directory: Some(Arc::new(directory)),
            ..Default::default()
        };
        let (catalog, mut state, mut time) = (Catalog::default(), ShellState::default(), 0.0);
        state.apply(Intent::Navigate(Route::Files));
        let settle = |ui: &mut Ui, state: &ShellState, time: &mut f64| {
            frame_at(size, ui, &files, &catalog, state, time, &[], &mut None);
            *time += f64::from(crate::motion::TOW.seconds);
            frame_at(size, ui, &files, &catalog, state, time, &[], &mut None);
        };
        settle(&mut ui, &state, &mut time);
        let seen = names(&ui);
        for want in ["Select", "Actions for folder", "show"] {
            assert!(
                seen.iter().any(|name| name == want),
                "missing {want}: {seen:?}"
            );
        }
        assert_eq!(
            click_at(size, &mut ui, &files, &catalog, &state, &mut time, "show"),
            Some(Intent::Setting(
                lw_core::preferences::Change::ToggleShowNonAudio
            ))
        );
        // The folder row's menu opens, then Open / Play / Shuffle folder emit their intents.
        let menu = click_at(
            size,
            &mut ui,
            &files,
            &catalog,
            &state,
            &mut time,
            "Actions for folder",
        );
        assert!(
            matches!(menu, Some(Intent::FolderMenu(Some(1), _))),
            "{menu:?}"
        );
        for (label, want) in [
            (
                "Open folder",
                Intent::Files(Request::Browse(Location {
                    parent: Some(1),
                    ..location
                })),
            ),
            ("Play folder", Intent::PlayEntryFolder(1)),
            ("Shuffle folder", Intent::ShuffleEntryFolder(1)),
            (
                "Add to queue",
                Intent::FolderAction(Some(1), crate::PageAction::AddToQueue),
            ),
            (
                "Keep offline",
                Intent::FolderAction(Some(1), crate::PageAction::KeepOffline),
            ),
        ] {
            state.apply(menu.unwrap());
            settle(&mut ui, &state, &mut time);
            assert_eq!(
                click_at(size, &mut ui, &files, &catalog, &state, &mut time, label),
                Some(want),
                "{label}"
            );
            state.apply(Intent::CloseFolderMenu);
            settle(&mut ui, &state, &mut time);
        }
        state.apply(menu.unwrap());
        settle(&mut ui, &state, &mut time);
        assert_eq!(
            click_at(
                size,
                &mut ui,
                &files,
                &catalog,
                &state,
                &mut time,
                "Add to list"
            ),
            Some(Intent::FolderLists)
        );
        state.apply(Intent::FolderLists);
        settle(&mut ui, &state, &mut time);
        assert_eq!(
            click_at(
                size,
                &mut ui,
                &files,
                &catalog,
                &state,
                &mut time,
                "New list…"
            ),
            Some(Intent::NewFolderList(Some(1)))
        );
        state.apply(Intent::CloseFolderMenu);
        settle(&mut ui, &state, &mut time);
        // Select mode: header, checkboxes on saved songs, the deck acts on the marked songs.
        assert_eq!(
            click_at(size, &mut ui, &files, &catalog, &state, &mut time, "Select"),
            Some(Intent::SelectMode(true))
        );
        state.apply(Intent::SelectMode(true));
        settle(&mut ui, &state, &mut time);
        let seen = names(&ui);
        for want in [
            "Select all",
            "Done",
            "Play next",
            "Add to list",
            "Offline",
            "Queue",
            "0 selected",
        ] {
            assert!(
                seen.iter().any(|name| name == want),
                "missing {want}: {seen:?}"
            );
        }
        assert!(
            !seen.iter().any(|name| name == "Actions for folder"),
            "menus hide while selecting"
        );
        // ruling 3 (U4b): the list toggles a saved song's row a tap (`SelectMode::Toggle`); a folder's row takes none while selecting
        assert_eq!(
            click_at(size, &mut ui, &files, &catalog, &state, &mut time, "Takes"),
            None
        );
        let tap = click_at(
            size,
            &mut ui,
            &files,
            &catalog,
            &state,
            &mut time,
            "02 There.flac",
        );
        assert_eq!(tap, Some(Intent::Selected(2)));
        state.apply(tap.unwrap());
        settle(&mut ui, &state, &mut time);
        assert!(names(&ui).iter().any(|name| name == "1 selected"));
        assert_eq!(
            state.selected_folder_songs(files.directory.as_ref().unwrap()),
            vec![10]
        );
        assert_eq!(
            click_at(
                size,
                &mut ui,
                &files,
                &catalog,
                &state,
                &mut time,
                "Play next"
            ),
            Some(Intent::Page(crate::PageAction::PlayNext))
        );
        assert_eq!(
            click_at(size, &mut ui, &files, &catalog, &state, &mut time, "Queue"),
            Some(Intent::Page(crate::PageAction::AddToQueue))
        );
        let lists = click_at(
            size,
            &mut ui,
            &files,
            &catalog,
            &state,
            &mut time,
            "Add to list",
        );
        assert!(
            matches!(lists, Some(Intent::PageListChoices(_))),
            "{lists:?}"
        );
        // Another folder leaves Select mode.
        state.apply(Intent::Files(Request::Browse(Location {
            parent: Some(1),
            ..location
        })));
        assert!(!state.selecting() && (state.marked_count() == 0));
        state.apply(Intent::SelectMode(true));
        settle(&mut ui, &state, &mut time);
        for round in 0..5 {
            mem_sys::local_reset();
            for _ in 0..10 {
                frame_at(
                    size,
                    &mut ui,
                    &files,
                    &catalog,
                    &state,
                    &mut time,
                    &[],
                    &mut None,
                );
            }
            if round >= 3 {
                assert_eq!(
                    mem_sys::local_alloc_count(),
                    0,
                    "warm folder select frame allocates"
                );
            }
        }
        // the folder list's disabled rows stay on the Files page (the songs lists share only the marks): a plain file's row, shown
        // with Show non-audio files on outside Select mode, goes with the selection a navigation clears
        state.apply(Intent::SelectMode(false));
        state.song_rows.borrow_mut().rows = vec![0, pxui::ListState::DISABLED];
        state.apply(Intent::Navigate(Route::Songs));
        assert!(
            !state
                .song_rows
                .borrow()
                .rows
                .iter()
                .any(|f| f & pxui::ListState::DISABLED != 0),
            "the songs lists never inherit disabled rows"
        );
    }

    #[test]
    fn compact_folder_tabs_filter_rows_tap_plays_and_the_plus_opens_the_add_music_sheet() {
        use lw_core::FileAvailability::{InCloud, OnDevice};
        mem_sys::set_peer(pxui::library_counter);
        let size = (390.0, 778.0);
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let location = Location {
            user: 42,
            source: 1,
            parent: Some(5),
        };
        let glyph = |availability| {
            Some(crate::files::Glyph {
                state: lw_core::FileState::Copied,
                availability: Some(availability),
                pinned: false,
            })
        };
        let audio = |id: i64, name: &str, song: Option<i64>, availability| Entry {
            id,
            name: name.into(),
            detail: "FLAC · 1.0 MB · 2:29".into(),
            audio: true,
            song,
            glyph: song.and_then(|_| glyph(availability)),
            number: id.to_string(),
            ..Default::default()
        };
        let directory = Directory {
            location,
            source_root: 5,
            up: Some(4),
            title: "Field".into(),
            detail: "4 items".into(),
            songs: Arc::from([9_i64, 10]),
            entries: vec![
                Entry {
                    id: 1,
                    name: "Takes".into(),
                    detail: "Folder".into(),
                    directory: true,
                    ..Default::default()
                },
                audio(2, "01 Here.flac", Some(9), OnDevice),
                audio(3, "02 Cloud.flac", Some(10), InCloud),
                audio(4, "03 New.flac", None, OnDevice),
            ],
            filters: [vec![0, 1], vec![0, 2]],
            filter_counts: ["3".into(), "1".into(), "1".into()],
            ..Default::default()
        };
        let files = Snapshot {
            revision: 1,
            account: Some(42),
            directory: Some(Arc::new(directory)),
            ..Default::default()
        };
        let (catalog, mut state, mut time) = (Catalog::default(), ShellState::default(), 0.0);
        state.apply(Intent::Navigate(Route::Files));
        for _ in 0..3 {
            frame_at(
                size,
                &mut ui,
                &files,
                &catalog,
                &state,
                &mut time,
                &[],
                &mut None,
            );
        }
        let seen = names(&ui);
        for want in [
            "All",
            "Offline",
            "In cloud",
            "01 Here.flac",
            "02 Cloud.flac",
            "03 New.flac",
        ] {
            assert!(
                seen.iter().any(|name| name == want),
                "missing {want}: {seen:?}"
            );
        }
        assert_eq!(
            click_at(
                size,
                &mut ui,
                &files,
                &catalog,
                &state,
                &mut time,
                "01 Here.flac"
            ),
            Some(Intent::PlayFile(9))
        );
        assert_eq!(
            click_at(
                size,
                &mut ui,
                &files,
                &catalog,
                &state,
                &mut time,
                "03 New.flac"
            ),
            Some(Intent::Files(Request::ImportPath {
                user: 42,
                source: 1,
                path: 4
            })),
            "an unsaved file imports on tap"
        );
        let more = click_at(
            size,
            &mut ui,
            &files,
            &catalog,
            &state,
            &mut time,
            "Actions for file",
        );
        assert!(
            matches!(more, Some(Intent::SongMenu(_, 9, 0, _))),
            "{more:?}"
        );
        let tab = click_at(
            size, &mut ui, &files, &catalog, &state, &mut time, "In cloud",
        );
        assert_eq!(tab, Some(Intent::FilesFilter(crate::FilesFilter::Cloud)));
        state.apply(tab.unwrap());
        for _ in 0..3 {
            frame_at(
                size,
                &mut ui,
                &files,
                &catalog,
                &state,
                &mut time,
                &[],
                &mut None,
            );
        }
        let seen = names(&ui);
        assert!(
            seen.iter().any(|name| name == "02 Cloud.flac")
                && seen.iter().any(|name| name == "Takes"),
            "{seen:?}"
        );
        assert!(
            !seen
                .iter()
                .any(|name| name == "01 Here.flac" || name == "03 New.flac"),
            "{seen:?}"
        );
        // A folder row's song menu acts on the saved song; a tap on the row plays it.
        let library = crate::tests::prepared(vec![lw_core::Song {
            id: Some(9),
            title: "Here".into(),
            ..Default::default()
        }]);
        state.apply(Intent::SongMenu(0, 9, 0, (100.0, 100.0)));
        for _ in 0..3 {
            frame_at(
                size,
                &mut ui,
                &files,
                &library,
                &state,
                &mut time,
                &[],
                &mut None,
            );
        }
        let play = ui
            .a11y_nodes()
            .iter()
            .find(|node| node.is_role(Role::MenuItem) && ui.a11y_name_of(node) == "Play next")
            .unwrap()
            .id;
        ui.inject_a11y(&[pxui::A11yAction {
            id: play,
            action_code: 1,
            ..Default::default()
        }]);
        let mut menu = None;
        frame_at(
            size,
            &mut ui,
            &files,
            &library,
            &state,
            &mut time,
            &[],
            &mut menu,
        );
        assert_eq!(menu, Some(Intent::PlayNext(9)));
        state.apply(Intent::CloseSongMenu);
        state.apply(Intent::Files(Request::Roots));
        assert_eq!(
            state.files_filter,
            crate::FilesFilter::All,
            "changing folder resets the tab"
        );
        for round in 0..5 {
            mem_sys::local_reset();
            for _ in 0..10 {
                frame_at(
                    size,
                    &mut ui,
                    &files,
                    &catalog,
                    &state,
                    &mut time,
                    &[],
                    &mut None,
                );
            }
            if round >= 3 {
                assert_eq!(
                    mem_sys::local_alloc_count(),
                    0,
                    "warm filtered folder page allocates"
                );
            }
        }
        // The Folders "+" opens the sheet; its two choices start the pickers.
        let roots = Snapshot {
            revision: 2,
            account: Some(42),
            ..Default::default()
        };
        for n in 0..3 {
            if n == 1 {
                time += f64::from(crate::motion::TOW.seconds);
            }
            frame_at(
                size,
                &mut ui,
                &roots,
                &catalog,
                &state,
                &mut time,
                &[],
                &mut None,
            );
        }
        let plus = click_at(
            size,
            &mut ui,
            &roots,
            &catalog,
            &state,
            &mut time,
            "Add music",
        );
        assert_eq!(plus, Some(Intent::ShowAddMusic));
        state.apply(Intent::ShowAddMusic);
        for _ in 0..3 {
            frame_at(
                size,
                &mut ui,
                &roots,
                &catalog,
                &state,
                &mut time,
                &[],
                &mut None,
            );
        }
        assert_eq!(
            click_at(
                size, &mut ui, &roots, &catalog, &state, &mut time, "A folder"
            ),
            Some(Intent::ChooseFolder)
        );
        assert_eq!(
            click_at(
                size,
                &mut ui,
                &roots,
                &catalog,
                &state,
                &mut time,
                "Some files"
            ),
            Some(Intent::ChooseAudio)
        );
        state.apply(Intent::CloseSourceMenu);
        assert!(!state.add_music);
    }
}
