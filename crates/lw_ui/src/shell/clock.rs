use super::*;

/// Formats into `buffer` (no heap): a number or clock string for a label, a drag kind or a seek readout.
pub(crate) fn stack_fmt<'a>(buffer: &'a mut [u8], args: std::fmt::Arguments) -> &'a str {
    use std::io::Write;
    let capacity = buffer.len();
    let mut rest = &mut buffer[..];
    let _ = rest.write_fmt(args);
    let used = capacity - rest.len();
    std::str::from_utf8(&buffer[..used]).unwrap_or("")
}
pub(super) fn small_clock(
    ui: &mut Ui,
    key: &'static str,
    seconds: u64,
    remaining: bool,
    width: f32,
    color: pxui::theme::ColorToken,
) -> Handle {
    let node = container(
        ui,
        key,
        Axis::Row,
        Size::Px(width),
        Size::Px(20.0),
        &Look::NONE,
    );
    ui.a11y_name(
        &node,
        if remaining {
            "Remaining time"
        } else {
            "Elapsed time"
        },
    );
    ui.set_role(&node, Role::Label, pxui::A11yStates::NONE);
    ui.a11y_number(&node, seconds as f64, 0.0, f64::MAX, 1.0)
        .expect("valid clock value");
    let mut buffer = [0u8; 24];
    let text = stack_fmt(
        &mut buffer,
        format_args!(
            "{}{}:{:02}",
            if remaining { "-" } else { "" },
            seconds / 60,
            seconds % 60
        ),
    );
    let len = text.len();
    const CLOCK: pxui::Label = pxui::Label::BODY.font(1).size(12.0);
    // Swift's clock baseline, 16.06 pt under the node's top (its em box 4 pt down, CoreText's mono ascent 1.005 em)
    const BASELINE: f32 = 16.06;
    ui.canvas(&node, move |paint, rect| {
        let text = std::str::from_utf8(&buffer[..len]).unwrap_or("");
        // `text_chars` places the layout top: the first baseline lies `baseline` under it (the digits share one layout's
        // metrics, so "0" measures it from a cached layout)
        let zero = paint.text_service().measure("0", CLOCK, None);
        let baseline = zero.as_ref().map_or(BASELINE - 4.0, |m| m.baseline);
        // a remaining clock ends at the box's end (Swift's trailing stack); Geist Mono gives "-", ":" and digits one advance
        let x = if remaining {
            rect.x + rect.w - zero.map_or(0.0, |m| m.width) * text.len() as f32
        } else {
            rect.x
        };
        paint.text_chars(
            pxui::Point::new(x, rect.y + BASELINE - baseline),
            CLOCK.color(color),
            text,
        );
    });
    node
}
const DIGITS: [[u8; 7]; 10] = [
    [14, 17, 17, 17, 17, 17, 14],
    [4, 12, 4, 4, 4, 4, 14],
    [14, 17, 1, 2, 4, 8, 31],
    [31, 2, 4, 2, 1, 17, 14],
    [2, 6, 10, 18, 31, 2, 2],
    [31, 16, 30, 1, 1, 17, 14],
    [6, 8, 16, 30, 17, 17, 14],
    [31, 1, 2, 4, 8, 8, 8],
    [14, 17, 17, 14, 17, 17, 14],
    [14, 17, 17, 15, 1, 2, 12],
];
/// Static matrix numerals (Swift's `MatrixText` without the change animation), `height` tall.
pub(super) fn matrix_digits(
    ui: &mut Ui,
    key: &'static str,
    digits: &[u8],
    height: f32,
    color: ColorToken,
    reveal: f32,
) {
    // Counts only: ASCII digits, at most 12 shown.
    let mut buffer = [b'0'; 12];
    let shown = digits.len().clamp(1, 12);
    let copied = digits.len().min(12);
    buffer[..copied].copy_from_slice(&digits[..copied]);
    let unit = height / 7.0;
    let columns = shown * 6 - 1;
    let drawn = (reveal.clamp(0.0, 1.0) * shown as f32).round() as usize;
    let node = ui.node(
        key,
        Node::column()
            .w_px((columns as f32 - 0.22) * unit)
            .h_px(height),
    );
    ui.canvas(&node, move |paint, rect| {
        let color = Rgba::token(color);
        for (index, digit) in buffer[..drawn].iter().enumerate() {
            let x = rect.x + index as f32 * 6.0 * unit;
            for (row, bits) in DIGITS[(digit - b'0') as usize].iter().enumerate() {
                for column in 0..5 {
                    if bits & (1 << (4 - column)) != 0 {
                        let y = rect.y + row as f32 * unit;
                        paint.fill(
                            Rect::new(x + column as f32 * unit, y, unit * 0.78, unit * 0.78),
                            Fill::new(color).fractional(),
                        );
                    }
                }
            }
        }
    });
}
pub(super) fn clock_digits(seconds: u64, reveal: f32) -> usize {
    let minutes = seconds / 60;
    let digits = minutes.checked_ilog10().map_or(2, |n| (n + 1).max(2)) + 3;
    (reveal.clamp(0.0, 1.0) * digits as f32).ceil() as usize
}

pub(super) fn matrix_clock(ui: &mut Ui, seconds: u64, height: f32, color: ColorToken, reveal: f32) {
    use pxui::{Keyframes, ui::Keyframe};
    const FADE: Keyframes = Keyframes::DEFAULT.rate(crate::motion::PLAYBACK_RATE);
    const ROW_KEYS: [&str; 7] = [
        "changed-0",
        "changed-1",
        "changed-2",
        "changed-3",
        "changed-4",
        "changed-5",
        "changed-6",
    ];
    fn label(seconds: u64) -> ([u8; 24], usize) {
        let mut buffer = [0u8; 24];
        let len = stack_fmt(
            &mut buffer,
            format_args!("{:02}:{:02}", seconds / 60, seconds % 60),
        )
        .len();
        (buffer, len)
    }
    let (shown_buffer, shown_len) = label(seconds);
    let shown = &shown_buffer[..shown_len];
    let drawn = clock_digits(seconds, reveal);
    let unit = height / 7.0;
    let columns: usize = shown
        .iter()
        .map(|b| if *b == b':' { 2 } else { 6 })
        .sum::<usize>()
        - 1;
    let clock = ui.node(
        "matrix-clock",
        Node::column()
            .w_px((columns as f32 - 0.22) * unit)
            .h_px(height)
            .role(Role::Label),
    );
    ui.a11y_name(&clock, "Elapsed time");
    ui.a11y_number(&clock, seconds as f64, 0.0, f64::MAX, 1.0)
        .expect("valid clock value");
    let old = ui.state(&clock, seconds as i64) as u64;
    ui.set_state(&clock, seconds as i64);
    ui.within(&clock, &mut |ui| {
        let previous = ui.node("previous", Node::column().w_px(0.0).h_px(0.0));
        if old != seconds {
            ui.set_state(&previous, old as i64);
        }
        let (before_buffer, before_len) = label(ui.state(&previous, seconds as i64) as u64);
        let before = &before_buffer[..before_len];
        let colon = shown_len - 3;
        let masks = std::array::from_fn::<_, 7, _>(|row| {
            // the dots of the digits that stay, of the ones that change the dots both share, and the new ones
            let mut masks = [0u128; 3];
            for (index, byte) in shown.iter().copied().take(drawn).enumerate() {
                let bits = if index == colon {
                    [0, 0, 1, 0, 1, 0, 0][row]
                } else {
                    DIGITS[(byte - b'0') as usize][row]
                };
                let at = index * 5;
                match before.get(index) {
                    Some(old) if *old == byte => masks[0] |= u128::from(bits) << at,
                    Some(old) if before_len == shown_len && old.is_ascii_digit() => {
                        let kept = bits & DIGITS[(old - b'0') as usize][row];
                        masks[1] |= u128::from(kept) << at;
                        masks[2] |= u128::from(bits & !kept) << at;
                    }
                    _ => masks[2] |= u128::from(bits) << at,
                }
            }
            masks
        });
        let row_paint = move |paint: &mut pxui::Paint<'_>, rect: Rect, mask: u128| {
            let fill = Fill::new(Rgba::token(color)).fractional();
            let mut x = rect.x;
            for index in 0..shown_len {
                let count = if index == colon { 1 } else { 5 };
                let mut bits = ((mask >> (index * 5)) & 31) as u8;
                while bits != 0 {
                    let column = count - 1 - bits.ilog2() as usize;
                    paint.fill(
                        Rect::new(x + column as f32 * unit, rect.y, unit * 0.78, unit * 0.78),
                        fill,
                    );
                    bits &= !(1 << (count - 1 - column));
                }
                x += (count + 1) as f32 * unit;
            }
        };
        // Only the changing dots need separate table entries for their row-by-row fades.
        let common = (shown_len, colon, unit.to_bits(), color.0);
        for (part, key) in ["stable", "kept"].into_iter().enumerate() {
            let lit = masks.map(|row| row[part]);
            let view = ui.view_of(key, &(lit, common), |ui| {
                ui.retain_palette_paint();
                let cells = ui.node("cells", Node::column().w(Size::Grow).h(Size::Grow));
                ui.canvas(&cells, move |paint, rect| {
                    let mut y = 0.0;
                    for mask in lit {
                        row_paint(
                            paint,
                            Rect {
                                y: rect.y + y,
                                ..rect
                            },
                            mask,
                        );
                        y += unit;
                    }
                });
                ui.retain_view_on_resize();
            });
            ui.set_node_layout(
                &view,
                &Node::column().w(Size::Grow).h_px(height).at(0.0, 0.0),
            );
        }
        let animate = old != seconds && !ui.tokens().reduced_motion;
        let mut y = 0.0;
        for (row, key) in ROW_KEYS.into_iter().enumerate() {
            let mask = masks[row][2];
            let visual = ui.view_of(key, &(mask, common), |ui| {
                ui.retain_palette_paint();
                let cells = ui.node("cells", Node::column().w(Size::Grow).h(Size::Grow));
                ui.canvas(&cells, move |paint, rect| row_paint(paint, rect, mask));
                ui.retain_view_on_resize();
            });
            ui.set_node_layout(&visual, &Node::column().w(Size::Grow).h_px(unit).at(0.0, y));
            if animate && mask != 0 {
                let delay = row as f32 * 0.016;
                let curve = crate::motion::steps(2, crate::motion::QUICK);
                ui.animate_keys(
                    &visual,
                    &[
                        Keyframe::opacity(0.0, 0.0).curve(curve),
                        Keyframe::opacity(delay, 0.0).curve(curve),
                        Keyframe::opacity(delay + crate::motion::QUICK, 1.0).curve(curve),
                    ],
                    &FADE,
                );
            }
            y += unit;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::clock_digits;

    #[test]
    fn clock_reveals_only_when_its_visible_digit_count_changes() {
        assert_eq!(clock_digits(0, 0.0), 0);
        assert_eq!(clock_digits(5999, 0.34), 2);
        assert_eq!(clock_digits(5999, 0.40), 2);
        assert_eq!(clock_digits(6000, 0.34), 3);
        assert_eq!(clock_digits(u64::MAX, 1.0), 21);
    }
}
