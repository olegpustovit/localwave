//! Both lines of the phone song row, including the playing and availability marks.
use super::*;

const HOLLOW: Look = Look::NONE.border(Rgba::token(SECONDARY), 1.0);
const SOLID: Look = Look::NONE.fill(Rgba::token(SECONDARY));

pub(super) fn labels(
    ui: &mut Ui,
    cx: &Cx<'_>,
    index: usize,
    right: f32,
    credit: &mut Option<Intent>,
) {
    let Cx {
        player,
        catalog,
        collection,
        selecting,
        numbered,
        width,
        ..
    } = *cx;
    let row = catalog.row(collection.rows[index]);
    let current = player.current_id == Some(row.id);
    ui.row(
        Node::row()
            .w(Size::Grow)
            .h_px(21.0)
            .gap(8.0)
            .align(Align::Center),
        |ui| {
            if current {
                crate::shell::songs::row::equalizer(ui, player.playing, true, row.id);
            }
            let title = if current { ROW_TITLE_NOW } else { ROW_TITLE };
            ui.label(row.title, title.ellipsis());
        },
    );
    let same_album_credit = numbered
        && collection
            .song_table
            .as_ref()
            .is_some_and(|table| table.one_credit());
    let note = if row.blocked {
        row.subtitle
    } else if same_album_credit {
        row.file_detail
    } else if selecting || numbered {
        row.artist
    } else {
        row.subtitle
    };
    if selecting {
        ui.label(note, ROW_NOTE.grow().h_px(18.2).ellipsis());
        return;
    }
    ui.row(
        Node::row()
            .w(Size::Grow)
            .h_px(18.2)
            .gap(10.0)
            .align(Align::Center),
        |ui| {
            let start = 16.0 + if numbered { 22.0 } else { 40.0 } + 12.0;
            let time = ui
                .text_service()
                .width(row.duration, MONO_DIM, None)
                .unwrap_or_default()
                .ceil();
            let status = (time + 10.0 + 10.0).max(52.0);
            let available = width - start - right - 44.0 - 12.0 - 10.0 - status;
            if row.blocked
                || same_album_credit
                || !crate::shell::byline::song_credits(
                    ui,
                    catalog,
                    collection.rows[index],
                    available,
                    ROW_NOTE,
                    (!numbered && !row.album.is_empty()).then_some(row.album),
                    &cx.state.library_tow,
                    credit,
                )
            {
                ui.label(note, ROW_NOTE.w_px(available.max(0.0)));
            }
            ui.row(
                Node::row()
                    .w_px(status)
                    .h_px(18.2)
                    .gap(10.0)
                    .align(Align::Center)
                    .justify(Justify::End),
                |ui| {
                    phone_availability(ui, row, player.downloads.step(row.id));
                    ui.label(row.duration, MONO_DIM);
                },
            );
        },
    );
}

pub(in crate::shell) fn phone_availability(
    ui: &mut Ui,
    row: crate::catalog::Row<'_>,
    step: Option<u8>,
) {
    use lw_core::FileAvailability::{InCloud, OnDevice};
    if row.marked() || !matches!(row.availability, Some(OnDevice | InCloud)) {
        return crate::shell::songs::row::availability(ui, row, step, true);
    }
    let (name, look) = if row.availability == Some(InCloud) {
        ("On the server, downloads when played", HOLLOW)
    } else {
        (
            if row.pinned {
                "Kept offline"
            } else {
                "On this device"
            },
            SOLID,
        )
    };
    let mark = ui.node(
        "availability",
        Node::stack()
            .w_px(8.0)
            .h_px(8.0)
            .role(Role::Image)
            .look(look),
    );
    ui.a11y_name(&mark, name);
    if row.pinned && row.availability == Some(OnDevice) {
        ui.within(&mark, &mut |ui| {
            ui.node(
                "pin",
                Node::stack()
                    .w_px(13.0)
                    .h_px(13.0)
                    .at(-2.5, -2.5)
                    .look(HOLLOW),
            );
        });
    }
}
