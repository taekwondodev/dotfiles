//! Float bounds math and Rex view -> neopane LiveLayout conversion.
//!
//! Matches neopane's built-in Rex provider (`LAYER_FRAME = [3, 2]`,
//! `FRAME_INSET = [1, 1, 2, 1]`).

use serde_json::{Value, json};
use std::collections::HashSet;

/// Label stamped on floating blocks created by this provider so `report_layout`
/// can identify them statelessly in `session.view`.
pub const FLOAT_LABEL: &str = "neopane-float";

/// Cells consumed by a Rex floating layer's frame: [across, down].
const LAYER_FRAME: [i32; 2] = [3, 2];

/// Frame inset at each edge: [left, top, right, bottom].
const FRAME_INSET: [u16; 4] = [1, 1, 2, 1];

/// Computes `[x, y, w, h]` fractions of the Rex window for `session.new_layer`.
pub fn float_bounds(
    pos: [i32; 2],
    size: [u32; 2],
    origin_size: [u32; 2],
    area_bounds: Option<[f64; 4]>,
) -> Option<[f64; 4]> {
    let Some(a) = area_bounds else {
        return bounds_around(pos[0], pos[1], size[0], size[1], origin_size[0], origin_size[1]);
    };
    if !(a[2] > 0.0 && a[3] > 0.0) {
        return None;
    }
    let area_cols = (f64::from(size[0]) / a[2]).round();
    let area_rows = (f64::from(size[1]) / a[3]).round();
    if !(area_cols.is_finite()
        && area_rows.is_finite()
        && area_cols > 0.0
        && area_rows > 0.0
        && area_cols <= f64::from(u32::MAX)
        && area_rows <= f64::from(u32::MAX))
    {
        return None;
    }
    bounds_around(
        (a[0] * area_cols).round() as i32,
        (a[1] * area_rows).round() as i32,
        size[0],
        size[1],
        area_cols as u32,
        area_rows as u32,
    )
}

fn bounds_around(
    x: i32,
    y: i32,
    cols: u32,
    rows: u32,
    screen_cols: u32,
    screen_rows: u32,
) -> Option<[f64; 4]> {
    if screen_cols == 0 || screen_rows == 0 {
        return None;
    }
    let sw = f64::from(screen_cols);
    let sh = f64::from(screen_rows);
    let fw = LAYER_FRAME[0];
    let fh = LAYER_FRAME[1];
    let w = ((i64::from(cols) + i64::from(fw)) as f64 / sw).min(1.0);
    let h = ((i64::from(rows) + i64::from(fh)) as f64 / sh).min(1.0);
    let bx = ((f64::from(x) - f64::from(fw.div_euclid(2))) / sw).clamp(0.0, 1.0 - w);
    let by = ((f64::from(y) - f64::from(fh.div_euclid(2))) / sh).clamp(0.0, 1.0 - h);
    Some([bx, by, w, h])
}

/// Parses `NEOPANE_AREA_BOUNDS` (`"x,y,w,h"`).
pub fn parse_area_bounds(raw: &str) -> Option<[f64; 4]> {
    let mut parts = raw.split(',');
    let a = [
        parts.next()?.trim().parse::<f64>().ok()?,
        parts.next()?.trim().parse::<f64>().ok()?,
        parts.next()?.trim().parse::<f64>().ok()?,
        parts.next()?.trim().parse::<f64>().ok()?,
    ];
    if parts.next().is_some() || a.iter().any(|v| !v.is_finite()) {
        return None;
    }
    Some(a)
}

/// Returns the focused block id of the active Rex window in `view`.
pub fn focused_block(view: &Value) -> Option<String> {
    let active_id = view.get("active_window_id")?.as_str()?;
    let windows = view.get("windows")?.as_array()?;
    let win = windows
        .iter()
        .find(|w| w.get("window_id").and_then(Value::as_str) == Some(active_id))?;
    let block = win.get("focused_block_id")?.as_str()?;
    is_valid_block_id(block).then(|| block.to_string())
}

/// Finds the Rex `window_id` containing `block_id` in `view`.
pub fn window_of_block(view: &Value, block_id: &str) -> Option<String> {
    let windows = view.get("windows")?.as_array()?;
    for w in windows {
        let Some(layers) = w.get("layers").and_then(Value::as_array) else {
            continue;
        };
        for layer in layers {
            if let Some(blocks) = layer.get("blocks").and_then(Value::as_array)
                && blocks
                    .iter()
                    .any(|b| b.get("block_id").and_then(Value::as_str) == Some(block_id))
            {
                return w.get("window_id").and_then(Value::as_str).map(str::to_string);
            }
        }
    }
    None
}

/// Collects every block id present in `view`.
pub fn all_blocks(view: &Value) -> HashSet<String> {
    let mut set = HashSet::new();
    let Some(windows) = view.get("windows").and_then(Value::as_array) else {
        return set;
    };
    for w in windows {
        let Some(layers) = w.get("layers").and_then(Value::as_array) else {
            continue;
        };
        for layer in layers {
            if let Some(blocks) = layer.get("blocks").and_then(Value::as_array) {
                for b in blocks {
                    if let Some(id) = b.get("block_id").and_then(Value::as_str)
                        && is_valid_block_id(id)
                    {
                        set.insert(id.to_string());
                    }
                }
            }
        }
    }
    set
}

/// Converts a Rex `session.view` payload into neopane's `report_layout` JSON.
pub fn to_live_layout(view: &Value) -> Value {
    let mut areas = Vec::new();
    if let Some(windows) = view.get("windows").and_then(Value::as_array) {
        for (idx, w) in windows.iter().enumerate() {
            let Some(layers) = w.get("layers").and_then(Value::as_array) else {
                continue;
            };
            let mut terminals = Vec::new();
            for layer in layers {
                let floating = layer.get("kind").and_then(Value::as_str).unwrap_or("") != "tiled";
                let mut found = Vec::new();
                if let Some(node) = layer.get("layout") {
                    read_rects(node, &mut found);
                }
                let framed = if floating {
                    framed_float_block(layer)
                } else {
                    None
                };
                if let Some((ref fblock, _)) = framed {
                    found.retain(|(b, _)| b != fblock);
                }
                for (block, rect) in found {
                    terminals.push(json!({
                        "terminal": block,
                        "rect": rect,
                        "floating": floating,
                    }));
                }
                if let Some((block, bounds)) = framed {
                    terminals.push(json!({
                        "terminal": block,
                        "rect": bounds,
                        "floating": true,
                        "inset": FRAME_INSET,
                    }));
                }
            }
            if terminals.is_empty() {
                continue;
            }
            let id = w
                .get("window_id")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("#{idx}"));
            areas.push(json!({
                "id": id,
                "terminals": terminals,
            }));
        }
    }

    let mut out = serde_json::Map::new();
    out.insert("areas".into(), Value::Array(areas));
    if let Some(focus) = focused_block(view) {
        out.insert("focus".into(), Value::String(focus));
    }
    Value::Object(out)
}

/// Checks if a floating layer's first block is one we created (`FLOAT_LABEL`),
/// returning `(block_id, layer_bounds)`.
fn framed_float_block(layer: &Value) -> Option<(String, [f64; 4])> {
    let bounds = rect4(layer.get("bounds"))?;
    let first = layer.get("blocks")?.as_array()?.first()?;
    if first.get("label").and_then(Value::as_str) != Some(FLOAT_LABEL) {
        return None;
    }
    let block = first.get("block_id")?.as_str()?;
    is_valid_block_id(block).then(|| (block.to_string(), bounds))
}

fn read_rects(node: &Value, out: &mut Vec<(String, [f64; 4])>) {
    match node {
        Value::Object(map) => {
            if let Some(b) = map.get("block_id").and_then(Value::as_str)
                && is_valid_block_id(b)
                && let Some(r) = rect4(map.get("rect"))
            {
                out.push((b.to_string(), r));
            }
            for v in map.values() {
                read_rects(v, out);
            }
        }
        Value::Array(arr) => {
            for v in arr {
                read_rects(v, out);
            }
        }
        _ => {}
    }
}

fn rect4(v: Option<&Value>) -> Option<[f64; 4]> {
    let arr = v?.as_array()?;
    if arr.len() != 4 {
        return None;
    }
    let r = [
        arr[0].as_f64()?,
        arr[1].as_f64()?,
        arr[2].as_f64()?,
        arr[3].as_f64()?,
    ];
    if r.iter().any(|x| !x.is_finite()) {
        return None;
    }
    Some(r)
}

pub fn is_valid_block_id(id: &str) -> bool {
    let Some(rest) = id.strip_prefix("block:") else {
        return false;
    };
    !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
