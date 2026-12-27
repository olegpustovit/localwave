//! List management dialogs: name (new/rename), the sidebar list menu and the delete confirmation.
use super::*;
use crate::browse::Query;
use crate::catalog::Catalog;
use crate::{Intent, ListDialog, PageAction};

/// The playlist name input of the list dialog: Done ends editing.
const LIST_NAME: pxui::TextField = super::files::FIELD.name("List name");
const LIST_DIALOG: Dialog = Dialog::DEFAULT.variant(variant::LIST_DIALOG);
const DELETE_FILL: Look = Look::NONE.fill(Rgba::token(DANGER));

pub(super) fn dialog_body(ui: &mut Ui, c: &pxui::bodies::DialogConfig) {
    use pxui::bodies::BodyConfig;
    let panel = super::files::SHEET.pad(19.0).look(Look::NONE);
    ui.column(panel, |ui| {
        let heading = ui.part(pxui::Part::TITLE, Node::row().h_px(25.2).w(Size::Grow));
        ui.within(&heading, &mut |ui| {
            ui.label(
                c.text_of(&c.title),
                TEXT_18.weight(500).color(INK).role(Role::Unknown),
            );
        });
        ui.slot(c.content);
        ui.row(
            Node::row()
                .w(Size::Grow)
                .h_px(34.0)
                .padding(Edges::ZERO.t(4.0))
                .gap(8.0)
                .justify(Justify::End),
            |ui| {
                for i in 0..c.buttons.len {
                    let disabled = c.disabled & (1 << i) != 0;
                    let primary = i as i64 == c.default_at;
                    let danger = c.danger & (1 << i) != 0;
                    let (ink, fill) = if danger && !disabled {
                        (PAPER, DELETE_FILL)
                    } else if primary {
                        (PAPER, INK_FILL)
                    } else if disabled {
                        (TERTIARY, PANEL_FILL)
                    } else {
                        (INK, SELECTED_FILL)
                    };
                    let flags = Flags::BLOCKING | Flags::TAB_ONLY;
                    let flags = if disabled {
                        flags
                    } else {
                        flags | Flags::CLICKABLE | Flags::FOCUSABLE
                    };
                    let button = ui.part(
                        pxui::Part::button(i as u8),
                        Node::row()
                            .w(Size::Fit)
                            .h_px(30.0)
                            .pad_x(14.0)
                            .center()
                            .look(fill)
                            .flags(flags),
                    );
                    if disabled {
                        ui.set_role(&button, Role::Button, pxui::A11yStates::NONE);
                    }
                    let title = c.text_at(&c.buttons, i);
                    ui.a11y_name(&button, title);
                    ui.within(&button, &mut |ui| {
                        ui.label(title, TEXT_13.color(ink).role(Role::Unknown));
                    });
                }
            },
        );
    });
}

pub(super) fn menu(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    list: i64,
    at: (f32, f32),
    intent: &mut Option<Intent>,
) {
    let collection = catalog.playlist(list);
    let title = collection.map(|collection| collection.title.as_str());
    let present = title.is_some();
    let filled = collection.is_some_and(|collection| !collection.ids.is_empty());
    let kept = filled
        && collection
            .is_some_and(|collection| collection.rows.iter().all(|&row| catalog.row(row).pinned));
    let rows = [
        MenuItem::new("Play").id(PLAY).disabled(!filled),
        MenuItem::new("Shuffle").id(SHUFFLE).disabled(!filled),
        MenuItem::new("Add to queue").id(QUEUE).disabled(!filled),
        MenuItem::new(if kept {
            "Stop keeping offline"
        } else {
            "Keep offline"
        })
        .id(OFFLINE)
        .disabled(!filled),
        MenuItem::new(""),
        MenuItem::new("Rename…").id(RENAME).disabled(!present),
        MenuItem::new("Duplicate").id(DUPLICATE).disabled(!present),
        MenuItem::new("Delete list")
            .id(DELETE)
            .disabled(!present)
            .danger(),
    ];
    let style = songs::MENU.name(title.unwrap_or("List actions"));
    let bounds = ui.content_rect();
    let menu_h = 7.0 * 36.0 + 9.0 + 2.0 * style.padding + 2.0;
    let origin = state
        .popup_origin
        .or(Some(Rect::new(at.0 - 6.0, at.1 - 6.0, 12.0, 12.0)));
    let at = (
        at.0.max(bounds.x + 8.0),
        at.1.min(bounds.y + bounds.h - menu_h - 8.0)
            .max(bounds.y + 8.0),
    );
    let (menu, pressed) = action_menu::show_from_press(ui, "list-menu", at, &rows, &style, origin);
    if pressed.is_some() {
        state.popup_pressed.set(pressed);
    }
    match menu.chosen_id {
        Some(RENAME) => {
            *intent = Some(Intent::RenameListDialog(
                list,
                title.and_then(Query::new).unwrap_or_default(),
            ))
        }
        Some(DELETE) => *intent = Some(Intent::ConfirmDeleteList(list)),
        Some(id) => {
            let action = match id {
                PLAY => PageAction::Play,
                SHUFFLE => PageAction::Shuffle,
                QUEUE => PageAction::AddToQueue,
                OFFLINE => PageAction::KeepOffline,
                DUPLICATE => PageAction::Duplicate,
                _ => return,
            };
            *intent = Some(Intent::ListAction(list, action));
        }
        None => {}
    }
    if menu.dismissed && intent.is_none() {
        *intent = Some(Intent::CloseListMenu);
    }
}
// The list menu's row ids.
const RENAME: i64 = 0;
const DELETE: i64 = 1;
const PLAY: i64 = 2;
const SHUFFLE: i64 = 3;
const QUEUE: i64 = 4;
const OFFLINE: i64 = 5;
const DUPLICATE: i64 = 6;

pub(super) fn confirm_delete(
    ui: &mut Ui,
    catalog: &Catalog,
    list: i64,
    intent: &mut Option<Intent>,
) {
    let pxui::ViewSize { width, .. } = ui.view_size();
    let width = (width - 32.0).clamp(240.0, 420.0);
    let title = catalog
        .playlist(list)
        .map(|collection| collection.title.as_str());
    let buttons = [
        DialogButton::new("Cancel").cancel(),
        DialogButton::new("Delete list")
            .danger()
            .primary()
            .disabled(!title.is_some()),
    ];
    let sheet = ui.dialog(
        "delete-list",
        "Delete list?",
        &buttons,
        &LIST_DIALOG.w_px(width),
        &mut |ui| {
            action_menu::confirmation_copy(
                ui,
                title.unwrap_or("This list changed. Try again."),
                "The songs stay in your library and folders.",
                width,
            );
        },
    );
    match sheet.chosen {
        Some(1) => *intent = Some(Intent::DeleteList(list)),
        Some(_) => *intent = Some(Intent::CloseDeleteList),
        None => {}
    }
}

/// New list / rename. The name text is shared with the queue sheet's save dialog.
pub(super) fn name_dialog(
    ui: &mut Ui,
    state: &ShellState,
    dialog: ListDialog,
    intent: &mut Option<Intent>,
) {
    let pxui::ViewSize { width, .. } = ui.view_size();
    let width = (width - 32.0).clamp(240.0, 420.0);
    let (heading, confirm) = match dialog {
        ListDialog::New(_)
        | ListDialog::NewPage
        | ListDialog::NewAlbum(_)
        | ListDialog::NewFolder(_) => ("New list", "Create"),
        ListDialog::Rename(_) => ("Rename list", "Save"),
    };
    let valid = !state.playlist_name_too_long && !state.playlist_name.as_str().trim().is_empty();
    let buttons = [
        DialogButton::new("Cancel").cancel(),
        DialogButton::new(confirm).primary().disabled(!valid),
    ];
    let sheet = ui.dialog(
        "list-name",
        heading,
        &buttons,
        &LIST_DIALOG.w_px(width),
        &mut |ui| {
            let name = state.playlist_name.as_str();
            super::files::field(ui, name, &LIST_NAME, "", true, &mut |value| {
                *intent = Some(
                    Query::new(value).map_or(Intent::PlaylistNameTooLong, Intent::EditPlaylistName),
                );
            });
            if state.playlist_name_too_long {
                ui.label(
                    "Name exceeds 1,024 UTF-8 bytes. Shorten it to save.",
                    TEXT_12.grow().h_px(20.0).color(SECONDARY),
                );
            }
        },
    );
    match sheet.chosen {
        Some(1) => {
            let name = state.playlist_name;
            *intent = Some(match dialog {
                ListDialog::New(song) => Intent::CreateList { name, song },
                ListDialog::NewPage => Intent::CreatePageList(name),
                ListDialog::NewAlbum(song) => Intent::CreateAlbumList(song, name),
                ListDialog::NewFolder(entry) => Intent::CreateFolderList(entry, name),
                ListDialog::Rename(list) => Intent::RenameList { list, name },
            });
        }
        Some(_) => *intent = Some(Intent::CancelPlaylistName),
        None => {}
    }
}
