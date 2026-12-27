use super::*;

/// How far the page has given way beneath a phone sheet. Reversal keeps its current velocity.
pub(super) fn backing(ui: &mut Ui, state: &ShellState) -> f32 {
    use crate::motion::{Glide, TOW};
    let active = state.song_menu.is_some()
        || state.page_menu.is_some()
        || state.folder_menu.is_some()
        || state.list_menu.is_some()
        || state.source_menu.is_some()
        || state.settings_menu.is_some()
        || state.artist.menu.is_some()
        || state.artist_sort_sheet
        || state.versions_menu.is_some()
        || state.queue_visible
        || state.add_music
        || state.list_dialog.is_some()
        || state.remove_source.is_some()
        || state.delete_list.is_some();
    if ui.tokens().reduced_motion {
        state.sheet_backing.set(None);
        return 1.0;
    }
    let now = ui.now();
    let target = if active { 1.0 } else { 0.0 };
    let (start, track) = match state.sheet_backing.get() {
        Some((was, start, track)) if was == active => (start, track),
        Some((_, start, track)) => {
            let timing = if active { TOW } else { TOW.quicker(0.8) };
            (now, track.take_over((now - start) as f32, timing, target))
        }
        None if active => (now, Glide::new(TOW, 0.0, None, target)),
        None => return 1.0,
    };
    let age = (now - start) as f32;
    if age < track.duration() {
        ui.request_frame();
    }
    state
        .sheet_backing
        .set((active || age < track.duration()).then_some((active, start, track)));
    1.0 - 0.045 * track.at(age).place.clamp(0.0, 1.05)
}

pub(super) fn give_way(ui: &mut Ui, view: &Handle, scale: f32) {
    let size = ui.view_size();
    ui.set_view(
        view,
        &pxui::ViewTransform::DEFAULT.about(
            scale,
            [1.0, 0.0, 0.0, 1.0],
            (size.width * 0.5, size.height * 0.5),
        ),
    );
}

/// A key's right edge aligns with the menu below it, with an eight-point window inset.
pub(super) fn key_anchor(ui: &Ui, key: Rect, menu: Menu<'_>) -> (f32, f32) {
    let content = ui.content_rect();
    let w = menu.w.unwrap_or(200.0);
    let left = content.x + 8.0;
    let right = (content.x + content.w - w - 8.0).max(left);
    ((key.x + key.w - w).clamp(left, right), key.y + key.h + 2.0)
}

pub(super) fn menu_row(
    ui: &Ui,
    key: &'static str,
    menu: Menu<'_>,
    preceding: &[MenuItem<'_>],
) -> Option<Rect> {
    let panel = ui.box_of_key(key)?;
    let rect = ui.rect(&panel);
    if rect.w <= 2.0 || rect.h <= 0.0 {
        return None;
    }
    let row = menu.row_h.unwrap_or(36.0);
    // PXUI uses nine points for a separator in a popup menu.
    let offset: f32 = preceding
        .iter()
        .map(|item| if item.text.is_empty() { 9.0 } else { row })
        .sum();
    Some(Rect::new(
        rect.x + 1.0,
        rect.y + menu.padding + 1.0 + offset - ui.scroll(&panel).painted,
        rect.w - 2.0,
        row,
    ))
}

/// A menu uses the window's popup on desktop and a dismissible action sheet on phone.
pub(in crate::shell) fn show(
    ui: &mut Ui,
    key: &'static str,
    at: (f32, f32),
    items: &[MenuItem<'_>],
    style: &Menu<'_>,
) -> pxui::Chosen {
    show_from(ui, key, at, items, style, None)
}

pub(in crate::shell) fn show_from(
    ui: &mut Ui,
    key: &'static str,
    at: (f32, f32),
    items: &[MenuItem<'_>],
    style: &Menu<'_>,
    origin: Option<Rect>,
) -> pxui::Chosen {
    show_from_press(ui, key, at, items, style, origin).0
}

pub(super) fn show_from_press(
    ui: &mut Ui,
    key: &'static str,
    at: (f32, f32),
    items: &[MenuItem<'_>],
    style: &Menu<'_>,
    origin: Option<Rect>,
) -> (pxui::Chosen, Option<Rect>) {
    if !compact(ui) {
        let max_h = style.max_h.unwrap_or(540.0).min(ui.content_rect().h * 0.9);
        let origin = origin.unwrap_or_else(|| Rect::new(at.0 - 6.0, at.1 - 6.0, 12.0, 12.0));
        ui.popup_plate(&pxui::PopupPlate::menu(origin));
        let menu = ui.menu(
            key,
            pxui::Point::new(at.0, at.1),
            items,
            &style.max_h(max_h),
        );
        return (
            menu,
            menu.chosen
                .and_then(|index| items.get(..index))
                .and_then(|before| menu_row(ui, key, *style, before)),
        );
    }
    let name = style.name.unwrap_or("Actions");
    let cap = (ui.content_rect().h * 0.88).floor();
    let mut result = pxui::Chosen::default();
    let height = (51.0 + rows_height(items)).min(cap);
    let overlay = pxui::Overlay::DEFAULT
        .present(pxui::Presentation::Bottom)
        .max_h_px(cap)
        .dismiss(pxui::DismissOpts::DEFAULT.fraction(64.0 / height.max(64.0)))
        .name(name);
    sheet_plate(ui);
    let mut pressed = None;
    let modal = ui.modal(key, &overlay, |ui| {
        let menu = ui.node(
            "menu",
            Node::column().w(Size::Grow).h_px(height).role(Role::Menu),
        );
        ui.a11y_name(&menu, name);
        ui.within(&menu, &mut |ui| {
            rule(ui, "top", false);
            grip(ui);
            ui.row(
                Node::row()
                    .w(Size::Grow)
                    .h_px(25.0)
                    .pad_x(16.0)
                    .align(Align::Center),
                |ui| {
                    ui.label(name, TEXT_15.grow().weight(500).color(INK));
                },
            );
            rule(ui, "line", false);
            pressed = rows(ui, items, name == "Add to list", &mut result);
        });
    });
    result.dismissed = !modal.open;
    (result, pressed)
}

pub(super) fn card_plate(ui: &mut Ui, origin: Option<Rect>, dialog: bool) {
    if compact(ui) && !dialog {
        return;
    }
    let plate = match origin {
        Some(rect) if dialog => pxui::PopupPlate::dialog(rect),
        Some(rect) => pxui::PopupPlate::card(rect),
        None => pxui::PopupPlate::card_from_rest(),
    };
    modal_scrim(ui);
    ui.popup_plate(&plate);
}

pub(super) fn form_dialog_plate(ui: &mut Ui, origin: Option<Rect>) {
    modal_scrim(ui);
    if let Some(trigger) = origin {
        // The prototype's opening paper inherits the form footer's top margin.
        ui.popup_plate_with_paper_inset(&pxui::PopupPlate::dialog(trigger).instant_scrim(), 16.0);
    } else {
        ui.popup_plate(&pxui::PopupPlate::card_from_rest().instant_scrim());
    }
}

pub(super) fn confirmation_copy(ui: &mut Ui, name: &str, detail: &str, width: f32) {
    ui.column(Node::column().w(Size::Grow).h(Size::Fit), |ui| {
        ui.label(name, TEXT_14.grow().h_px(19.6).weight(500).color(INK));
        settings::paragraph(ui, "consequences", detail, width - 40.0, DIALOG_NOTE);
    });
}

pub(super) fn modal_scrim(ui: &mut Ui) {
    let dim = if ui.tokens().is_dark() {
        SCRIM_DARK
    } else {
        SCRIM_LIGHT
    };
    ui.modal_surfaces(Some(dim), None);
}

pub(super) fn sheet_plate(ui: &mut Ui) {
    sheet_plate_with(ui, &pxui::PopupPlate::bottom_sheet());
}

pub(super) fn sheet_plate_with(ui: &mut Ui, plate: &pxui::PopupPlate) {
    // The system can move the keyboard inset between any two frames. Keep the sheet attached to it.
    let keyboard = ui.keyboard();
    if keyboard.flags & pxui::Keyboard::VALID != 0 && keyboard.frame[3] > 0.0 {
        return;
    }
    modal_scrim(ui);
    ui.popup_plate(plate);
}

pub(super) fn grip(ui: &mut Ui) {
    ui.row(
        Node::row()
            .w(Size::Grow)
            .h_px(16.0)
            .justify(Justify::Center)
            .padding(Edges::ZERO.t(6.0)),
        |ui| {
            ui.node("handle", Node::row().w_px(36.0).h_px(3.0).look(LINE_FILL));
        },
    );
}

pub(super) fn rows_height(items: &[MenuItem<'_>]) -> f32 {
    items
        .iter()
        .map(|item| if item.text.is_empty() { 9.0 } else { 48.0 })
        .sum()
}

pub(super) fn rows(
    ui: &mut Ui,
    items: &[MenuItem<'_>],
    lists: bool,
    result: &mut pxui::Chosen,
) -> Option<Rect> {
    const ACTION: pxui::Button = pxui::Button::DEFAULT
        .variant(variant::ROW)
        .size(Size::Grow, Size::Px(48.0))
        .align(Justify::Start)
        .pad(Edges::ZERO.l(16.0).r(16.0))
        .label(TEXT_15.color(INK))
        .look(&SIDE_ROW_LOOKS);
    let mut pressed = None;
    let step = i64::from(lists);
    let stage = ui.node(
        "action-rows",
        Node::column()
            .w(Size::Grow)
            .h(Size::Grow)
            .flags(Flags::CLIP),
    );
    let previous = ui.state(&stage, step);
    ui.set_state(&stage, step);
    ui.within(&stage, &mut |ui| {
        let view = ui.view_of("sheet-rows", &crate::motion::always(), |ui| {
            let list = pxui::ui::SectionList::new(items.len())
                .row_h(48.0)
                .lead(4.0)
                .trail(4.0)
                .measured()
                .overlay_scrollbar();
            let actions = ui.section_list(
                if lists { "playlists" } else { "actions" },
                &list,
                &|i| items[i].id.unwrap_or(i64::MIN + i as i64),
                &mut |ui, part, _| {
                    let SectionPart::Row(i) = part else { return };
                    let item = items[i];
                    if item.text.is_empty() {
                        ui.column(
                            Node::column()
                                .w(Size::Grow)
                                .h_px(9.0)
                                .justify(Justify::Center),
                            |ui| rule(ui, "separator", false),
                        );
                        return;
                    }
                    let ink = if !item.enabled {
                        SECONDARY
                    } else if item.danger {
                        DANGER
                    } else {
                        INK
                    };
                    let action = ui.button(
                        "action",
                        item.text,
                        &ACTION
                            .disabled(!item.enabled)
                            .selected(item.selected)
                            .label(TEXT_15.color(ink)),
                    );
                    let mut a11y = if item.enabled {
                        pxui::A11yStates::ENABLED
                    } else {
                        pxui::A11yStates::NONE
                    };
                    if item.selected {
                        a11y = a11y.with(pxui::A11yStates::CHECKED);
                    }
                    ui.set_role(&action.handle, Role::MenuItem, a11y);
                    if action.clicked {
                        pressed = Some(ui.rect(&action.handle));
                        result.chosen = Some(i);
                        result.chosen_id = item.id;
                    }
                },
            );
            ui.set_role(&actions.handle, Role::Group, pxui::A11yStates::NONE);
        });
        ui.set_node_layout(&view, &Node::column().w(Size::Grow).h(Size::Grow));
        if previous != step && !ui.tokens().reduced_motion {
            let timing = crate::motion::SHORT;
            ui.animate_keys(
                &view,
                &[
                    Keyframe::offset(0.0, 48.0 * (step - previous) as f32, 0.0),
                    Keyframe::opacity(0.0, 0.0),
                    Keyframe::offset(timing.seconds, 0.0, 0.0).curve(timing.curve()),
                    Keyframe::opacity(timing.seconds, 1.0).curve(timing.curve()),
                ],
                &pxui::Keyframes::DEFAULT,
            );
        }
    });
    pressed
}
