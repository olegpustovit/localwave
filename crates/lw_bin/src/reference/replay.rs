//! Exact-time input and geometry capture for the debug reference host.
use input::{Event, EventText, Key, MouseButton, Touch, TouchPhase};
use lw_bin::json::{Json, parse};
use pxui::Ui;
use std::{fmt::Write as _, path::Path};

pub const SAMPLES: [i64; 9] = [0, 30, 60, 90, 120, 180, 250, 400, 560];

pub fn startup() -> bool {
    cfg!(debug_assertions) && std::env::var_os("LOCALWAVE_PARITY_STARTUP").is_some()
}

pub fn load() -> Result<Option<Vec<Json>>, String> {
    if !cfg!(debug_assertions) {
        return Ok(None);
    }
    let Some(path) = std::env::var_os("LOCALWAVE_PARITY_EVENTS") else {
        return Ok(None);
    };
    let data = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    let Json::Arr(events) = parse(&data)? else {
        return Err("Reference events must be an array".into());
    };
    if (events.is_empty() && !startup()) || events.len() > 256 || events.iter().any(|e| {
        !matches!(e.get("ms"), Some(Json::Num(ms)) if ms.fract() == 0.0 && (-5000.0..=560.0).contains(ms))
    }) || events.windows(2).any(|p| p[0].num("ms") > p[1].num("ms")) {
        return Err("Reference events need ordered integer times in [-5000, 560] ms".into());
    }
    Ok(Some(events))
}

fn key(name: &str) -> Result<Key, String> {
    Ok(match name {
        "Escape" => Key::Escape,
        "Enter" => Key::Enter,
        "Space" => Key::Space,
        "Tab" => Key::Tab,
        "Backspace" => Key::Backspace,
        "Delete" => Key::Delete,
        "ArrowUp" => Key::ArrowUp,
        "ArrowDown" => Key::ArrowDown,
        "ArrowLeft" => Key::ArrowLeft,
        "ArrowRight" => Key::ArrowRight,
        "Ctrl" => Key::Ctrl,
        "Meta" => Key::Meta,
        "Shift" => Key::Shift,
        "Alt" => Key::Alt,
        _ => {
            let mut chars = name.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Key::KeyChar(c),
                _ => return Err(format!("Unknown reference key {name:?}")),
            }
        }
    })
}

pub fn event(step: &Json, ui: &Ui, now: f64, inset: f64) -> Result<Event, String> {
    let point = || {
        if let Some(Json::Str(name)) = step.get("label") {
            let size = ui.view_size();
            let node = ui
                .a11y_nodes()
                .iter()
                .filter(|n| {
                    ui.a11y_name_of(n).eq_ignore_ascii_case(name)
                        && n.rect.w > 0.0
                        && n.rect.h > 0.0
                        && n.rect.x + n.rect.w > 0.0
                        && n.rect.y + n.rect.h > inset as f32
                        && n.rect.x < size.width
                        && n.rect.y < size.height
                })
                .nth(step.num("index") as usize)
                .ok_or_else(|| format!("Reference target unavailable: {name:?}"))?;
            return Ok((
                f64::from(node.rect.x + node.rect.w / 2.0),
                f64::from(node.rect.y + node.rect.h / 2.0),
            ));
        }
        match (step.get("x"), step.get("y")) {
            (Some(Json::Num(x)), Some(Json::Num(y))) if x.is_finite() && y.is_finite() => {
                Ok((*x, *y + inset))
            }
            _ => Err("Reference input needs a label or x and y coordinates".to_owned()),
        }
    };
    let button = if step.flag("right") {
        MouseButton::RightButton
    } else {
        MouseButton::LeftButton
    };
    Ok(match step.str("kind") {
        "move" => Event::PointerMoved(point()?),
        "down" => Event::PointerPressed(button, point()?),
        "up" => Event::PointerReleased(button, point()?),
        "key-down" => Event::KeyPressed(key(step.str("key"))?),
        "key-up" => Event::KeyReleased(key(step.str("key"))?),
        "text" => Event::TextInput(EventText::from(step.str("text"))),
        kind @ ("touch-start" | "touch-move" | "touch-end" | "touch-cancel") => {
            Event::Touch(Touch {
                device: 1,
                finger: step.num("finger").max(1.0) as u64,
                point: point()?,
                time: now,
                pressure: 1.0,
                phase: match kind {
                    "touch-start" => TouchPhase::Began,
                    "touch-move" => TouchPhase::Moved,
                    "touch-end" => TouchPhase::Ended,
                    _ => TouchPhase::Cancelled,
                },
            })
        }
        kind => return Err(format!("Unknown reference input {kind:?}")),
    })
}

pub fn geometry(ui: &Ui, inset: f64, path: &Path) -> Result<(), String> {
    let mut tsv = String::new();
    geometry_rows(ui, inset, &mut tsv, None, &[]);
    std::fs::write(path, tsv)
        .map_err(|error| format!("Could not write {}: {error}", path.display()))
}

pub fn geometry_rows(
    ui: &Ui,
    inset: f64,
    tsv: &mut String,
    sample: Option<i64>,
    poses: &[(i64, pxui::Rect, f32)],
) {
    let size = ui.view_size();
    let nodes = ui.a11y_nodes();
    for node in nodes {
        let label = ui.a11y_name_of(node);
        let live = sample.and_then(|_| ui.box_of_a11y(node.id));
        let rect = live.map_or(node.rect, |box_| ui.rect(&box_));
        let y = f64::from(rect.y) - inset;
        if label.is_empty()
            || rect.w <= 0.0
            || rect.h <= 0.0
            || rect.x >= size.width
            || rect.y >= size.height
            || rect.x + rect.w <= 0.0
            || y + f64::from(rect.h) <= 0.0
        {
            continue;
        }
        if let Some(sample) = sample {
            let _ = write!(tsv, "{sample}\t{}\t", node.id);
            let alpha = live.and_then(|box_| {
                poses
                    .iter()
                    .rev()
                    .find(|(key, _, _)| *key == box_.box_key)
            });
            if let Some((_, _, alpha)) = alpha {
                let _ = write!(tsv, "{alpha}\t");
            } else {
                tsv.push_str("-\t");
            }
        }
        let _ = write!(
            tsv,
            "{}\t{}\t{y}\t{}\t{}\t{}",
            node.role,
            rect.x,
            rect.w,
            rect.h,
            label.replace(['\t', '\r', '\n'], " ")
        );
        if sample.is_some() {
            let mut parent = node.parent;
            while let Some(node) = nodes.get(parent as usize) {
                let name = ui.a11y_name_of(node);
                if !name.is_empty() {
                    let _ = write!(tsv, "\t{}", name.replace(['\t', '\r', '\n'], " "));
                }
                parent = node.parent;
            }
        }
        tsv.push('\n');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replays_touch_phase_and_timestamp_in_logical_points() {
        let mut ui = Ui::new(&pxui::UiDesc::new(pxui::Platform::Other)).unwrap();
        ui.set_a11y(true);
        let step = parse(r#"{"kind":"touch-move","x":27,"y":48}"#).unwrap();
        let Event::Touch(touch) = event(&step, &ui, 5.03, 2.0).unwrap() else {
            panic!()
        };
        assert_eq!(touch.phase, TouchPhase::Moved);
        assert_eq!(touch.point, (27.0, 50.0));
        assert_eq!(touch.time, 5.03);
    }
}
