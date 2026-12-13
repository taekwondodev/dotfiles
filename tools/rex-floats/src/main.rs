mod bounds;
mod rex;
mod tty;
mod ws;

use serde_json::{Value, json};
use std::collections::HashSet;
use std::env;
use std::io::{self, Write};
use std::process::ExitCode;
use std::time::Duration;

use crate::bounds::{
    FLOAT_LABEL, all_blocks, float_bounds, focused_block, is_valid_block_id, parse_area_bounds,
    to_live_layout, window_of_block,
};
use crate::rex::{CallError, RexClient, json_f64};

const EX_UNAVAILABLE: u8 = 69;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(ErrExit::Unsupported(msg)) => {
            eprintln!("rex-floats: {msg}");
            ExitCode::from(EX_UNAVAILABLE)
        }
        Err(ErrExit::Fail(msg)) => {
            eprintln!("rex-floats: {msg}");
            ExitCode::FAILURE
        }
    }
}

enum ErrExit {
    Fail(String),
    Unsupported(String),
}

impl From<String> for ErrExit {
    fn from(s: String) -> Self {
        ErrExit::Fail(s)
    }
}

impl From<CallError> for ErrExit {
    fn from(err: CallError) -> Self {
        match err {
            CallError::Rpc(e) if e.code == "method_not_found" => {
                ErrExit::Unsupported(e.to_string())
            }
            other => ErrExit::Fail(other.to_string()),
        }
    }
}

fn run() -> Result<(), ErrExit> {
    let mut args = env::args().skip(1);
    let mut session: Option<String> = None;
    let mut cmd: Option<String> = None;

    while let Some(arg) = args.next() {
        if arg == "--session" {
            let val = args
                .next()
                .ok_or_else(|| ErrExit::Fail("--session requires a value".into()))?;
            session = Some(val);
        } else if let Some(val) = arg.strip_prefix("--session=") {
            session = Some(val.to_string());
        } else {
            cmd = Some(arg);
            break;
        }
    }

    let cmd = cmd.ok_or_else(|| ErrExit::Fail("missing subcommand".into()))?;
    match cmd.as_str() {
        "resolve" => cmd_resolve(),
        "find" => cmd_find(&require_session(session)?),
        "open-float" => cmd_open_float(&require_session(session)?),
        "close" => cmd_close(&require_session(session)?),
        "focus" => cmd_focus(&require_session(session)?),
        "focus-direction" => cmd_focus_direction(&require_session(session)?),
        "report-layout" => cmd_report_layout(&require_session(session)?),
        "events" => cmd_events(&require_session(session)?),
        other => Err(ErrExit::Unsupported(format!("unknown capability: {other}"))),
    }
}

fn require_session(session: Option<String>) -> Result<String, ErrExit> {
    match session {
        Some(s) if !s.is_empty() => Ok(s),
        _ => Err(ErrExit::Fail("--session is required".into())),
    }
}

fn rex_server() -> Result<String, ErrExit> {
    let url = env::var("REX_SERVER").map_err(|_| ErrExit::Fail("REX_SERVER is not set".into()))?;
    if url.is_empty() {
        return Err(ErrExit::Fail("REX_SERVER is empty".into()));
    }
    Ok(url)
}

fn cmd_resolve() -> Result<(), ErrExit> {
    let server = rex_server()?;
    let block = env::var("REX_BLOCK").ok().filter(|s| !s.is_empty());
    let fallback_session = env::var("REX_SESSION").ok().filter(|s| !s.is_empty());

    let mut client = RexClient::connect(&server, Some(Duration::from_millis(1500)))?;

    if let Some(block_id) = block {
        if !is_valid_block_id(&block_id) {
            return Err(ErrExit::Fail(format!(
                "REX_BLOCK is not a valid block id: {block_id}"
            )));
        }
        match client.call(
            "target.resolve",
            json!({
                "kinds": ["session"],
                "queries": [block_id],
            }),
        ) {
            Ok(resp) => {
                let first = resp
                    .get("results")
                    .and_then(Value::as_array)
                    .and_then(|arr| arr.first());
                let status = first
                    .and_then(|r| r.get("status"))
                    .and_then(Value::as_str);
                let sid = first
                    .and_then(|r| r.get("target"))
                    .and_then(|t| t.get("session_id"))
                    .and_then(Value::as_str);
                if status == Some("resolved")
                    && let Some(sid) = sid
                {
                    println!("{sid}");
                    return Ok(());
                }
                return Err(ErrExit::Fail(format!(
                    "REX_BLOCK did not resolve to an open Rex session (status={})",
                    status.unwrap_or("unknown")
                )));
            }
            Err(CallError::Rpc(e)) if e.code == "method_not_found" => {
                if let Some(sid) = fallback_session {
                    println!("{sid}");
                    return Ok(());
                }
                return Err(ErrExit::Fail(
                    "Rex server lacks target.resolve and REX_SESSION is unset".into(),
                ));
            }
            Err(other) => return Err(other.into()),
        }
    }

    if let Some(sid) = fallback_session {
        println!("{sid}");
        return Ok(());
    }

    Err(ErrExit::Fail(
        "neither REX_BLOCK nor REX_SESSION is set".into(),
    ))
}

fn cmd_find(session: &str) -> Result<(), ErrExit> {
    let block = env::var("NEOPANE_ENV_REX_BLOCK")
        .ok()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ErrExit::Fail("REX_BLOCK is unset".into()))?;
    if !is_valid_block_id(&block) {
        return Err(ErrExit::Fail(format!(
            "REX_BLOCK is not a valid block id: {block}"
        )));
    }

    let server = rex_server()?;
    let (mut client, view) =
        RexClient::connect_session(&server, session, Some(Duration::from_millis(2500)))
            .map_err(|e| ErrExit::Fail(e.to_string()))?;

    if !all_blocks(&view).contains(&block) {
        return Err(ErrExit::Fail(
            "REX_BLOCK names no block of this Rex session".into(),
        ));
    }

    match client.call(
        "com.superlogical.terminal.process",
        json!({
            "session_id": session,
            "block_id": block,
        }),
    ) {
        Ok(ok) => {
            let theirs = ok
                .get("child")
                .and_then(|c| c.get("pid"))
                .and_then(Value::as_u64)
                .and_then(|p| u32::try_from(p).ok())
                .and_then(tty::of_pid);
            let ours = env::var("NEOPANE_TTY")
                .ok()
                .and_then(|p| tty::of_path(&p));
            if let (Some(o), Some(t)) = (ours, theirs)
                && o != t
            {
                return Err(ErrExit::Fail("REX_BLOCK names another terminal".into()));
            }
            println!("{block}");
            Ok(())
        }
        Err(CallError::Rpc(e)) if e.code == "not_found" => Err(ErrExit::Fail(
            "REX_BLOCK names no block of this Rex session".into(),
        )),
        Err(CallError::Rpc(_)) => {
            // Unprovable on this block flavor; trust REX_BLOCK like neopane's built-in Rex find.
            println!("{block}");
            Ok(())
        }
        Err(CallError::Transport(e)) => Err(ErrExit::Fail(e)),
    }
}

fn cmd_open_float(session: &str) -> Result<(), ErrExit> {
    let attach_raw = env::var("NEOPANE_ATTACH_JSON")
        .map_err(|_| ErrExit::Fail("NEOPANE_ATTACH_JSON is not set".into()))?;
    let attach: Vec<String> = serde_json::from_str(&attach_raw)
        .map_err(|e| ErrExit::Fail(format!("invalid NEOPANE_ATTACH_JSON: {e}")))?;
    if attach.is_empty() {
        return Err(ErrExit::Fail("NEOPANE_ATTACH_JSON is empty".into()));
    }

    let x = parse_env_i32("NEOPANE_X")?;
    let y = parse_env_i32("NEOPANE_Y")?;
    let cols = parse_env_u32("NEOPANE_COLS")?;
    let rows = parse_env_u32("NEOPANE_ROWS")?;
    let origin_cols = parse_env_u32("NEOPANE_ORIGIN_COLS")?;
    let origin_rows = parse_env_u32("NEOPANE_ORIGIN_ROWS")?;
    let area_bounds = env::var("NEOPANE_AREA_BOUNDS")
        .ok()
        .filter(|s| !s.is_empty())
        .and_then(|s| parse_area_bounds(&s));

    let bounds = float_bounds([x, y], [cols, rows], [origin_cols, origin_rows], area_bounds)
        .ok_or_else(|| ErrExit::Fail("no room for a floating pane".into()))?;

    let origin = env::var("NEOPANE_ORIGIN").ok().filter(|s| !s.is_empty());

    let server = rex_server()?;
    let (mut client, view) =
        RexClient::connect_session(&server, session, Some(Duration::from_millis(4000)))?;

    let window_id = origin
        .as_deref()
        .and_then(|origin_id| window_of_block(&view, origin_id));

    let mut payload = serde_json::Map::new();
    payload.insert("session_id".into(), Value::String(session.to_string()));
    if let Some(wid) = window_id {
        payload.insert("window_id".into(), Value::String(wid));
    }
    payload.insert(
        "bounds".into(),
        Value::Array(bounds.iter().map(|&b| json_f64(b)).collect()),
    );
    payload.insert(
        "layout".into(),
        json!({
            "block": {
                "flavor": "com.superlogical.terminal.shell",
                "label": FLOAT_LABEL,
                "options": {
                    "shell": "none",
                    "command": attach,
                }
            }
        }),
    );

    let created = client.call("session.new_layer", Value::Object(payload))?;

    let block_id = created
        .get("block_ids")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(Value::as_str)
        .map(str::to_string);

    let Some(block_id) = block_id else {
        if let Some(layer_id) = created.get("layer_id").and_then(Value::as_str) {
            let _ = client.call(
                "session.close_layer",
                json!({ "session_id": session, "layer_id": layer_id }),
            );
        }
        return Err(ErrExit::Fail(
            "Rex new_layer returned no block_id".into(),
        ));
    };

    if let Err(e) = client.call(
        "session.disown_block",
        json!({ "session_id": session, "block_ids": [&block_id] }),
    ) {
        eprintln!("rex-floats: disown_block warning: {e}");
    }

    println!("{block_id}");
    Ok(())
}

fn cmd_close(session: &str) -> Result<(), ErrExit> {
    let terminal = env::var("NEOPANE_TERMINAL")
        .ok()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ErrExit::Fail("NEOPANE_TERMINAL is not set".into()))?;

    let server = rex_server()?;
    let (mut client, _) =
        RexClient::connect_session(&server, session, Some(Duration::from_millis(1800)))?;

    match client.call(
        "block.close",
        json!({ "session_id": session, "block_id": terminal }),
    ) {
        Ok(_) => Ok(()),
        Err(CallError::Rpc(e)) if e.code == "not_found" => Ok(()),
        Err(other) => Err(other.into()),
    }
}

fn cmd_focus(session: &str) -> Result<(), ErrExit> {
    let terminal = env::var("NEOPANE_TERMINAL")
        .ok()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ErrExit::Fail("NEOPANE_TERMINAL is not set".into()))?;
    if !is_valid_block_id(&terminal) {
        return Err(ErrExit::Fail(format!("{terminal} is not a Rex block")));
    }

    let server = rex_server()?;
    let (mut client, _) =
        RexClient::connect_session(&server, session, Some(Duration::from_millis(1800)))?;

    client.call(
        "session.focus_block",
        json!({ "session_id": session, "block_id": terminal }),
    )?;
    Ok(())
}

fn cmd_focus_direction(session: &str) -> Result<(), ErrExit> {
    let direction = env::var("NEOPANE_DIRECTION")
        .ok()
        .filter(|s| matches!(s.as_str(), "left" | "right" | "up" | "down"))
        .ok_or_else(|| ErrExit::Fail("NEOPANE_DIRECTION must be left/right/up/down".into()))?;
    let count: u32 = env::var("NEOPANE_COUNT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1)
        .clamp(1, 20);

    let server = rex_server()?;
    let (mut client, _) =
        RexClient::connect_session(&server, session, Some(Duration::from_millis(1800)))?;

    for _ in 0..count {
        client.call(
            "session.focus_direction",
            json!({
                "session_id": session,
                "direction": direction,
                "wrap": false,
            }),
        )?;
    }
    Ok(())
}

fn cmd_report_layout(session: &str) -> Result<(), ErrExit> {
    let server = rex_server()?;
    let (_client, view) =
        RexClient::connect_session(&server, session, Some(Duration::from_millis(900)))?;
    let layout = to_live_layout(&view);
    println!("{layout}");
    Ok(())
}

fn cmd_events(session: &str) -> Result<(), ErrExit> {
    let server = rex_server()?;
    let (mut client, initial_view) =
        RexClient::connect_session(&server, session, Some(Duration::from_millis(4000)))?;

    let mut last_rev = initial_view
        .get("revision")
        .and_then(Value::as_i64)
        .unwrap_or(-1);
    let mut last_focus = focused_block(&initial_view);
    let mut known_blocks: HashSet<String> = all_blocks(&initial_view);

    let mut stdout = io::stdout().lock();
    if let Some(ref f) = last_focus {
        if !write_line(&mut stdout, &json!({ "focus": f }).to_string())? {
            return Ok(());
        }
    } else if !write_line(&mut stdout, "")? {
        return Ok(());
    }

    // Long-running stream: wait indefinitely for events from Rex.
    client.set_read_timeout(None)?;

    loop {
        let Some(ev) = client.next_event()? else {
            return Err(ErrExit::Fail("rex closed event stream".into()));
        };
        if ev.name != "session_view_changed" {
            continue;
        }
        if ev.session_id.as_deref().is_some_and(|s| s != session) {
            continue;
        }
        let mut target_rev = ev
            .payload
            .get("revision")
            .and_then(Value::as_i64)
            .unwrap_or_else(|| last_rev.saturating_add(1));

        // Drain any already-buffered view_changed events to coalesce bursts.
        while client.has_queued_events() {
            let Some(next) = client.next_event()? else {
                return Err(ErrExit::Fail("rex closed event stream".into()));
            };
            if next.name == "session_view_changed"
                && !next.session_id.as_deref().is_some_and(|s| s != session)
            {
                let r = next
                    .payload
                    .get("revision")
                    .and_then(Value::as_i64)
                    .unwrap_or_else(|| last_rev.saturating_add(1));
                target_rev = target_rev.max(r);
            }
        }

        if target_rev <= last_rev {
            continue;
        }

        client.set_read_timeout(Some(Duration::from_millis(3000)))?;
        let view = client.call("session.view", json!({ "session_id": session }))?;
        client.set_read_timeout(None)?;

        if let Some(rev) = view.get("revision").and_then(Value::as_i64) {
            last_rev = last_rev.max(rev);
        } else {
            last_rev = target_rev;
        }

        let new_blocks = all_blocks(&view);
        let new_focus = focused_block(&view);
        let mut emitted = false;

        for gone in known_blocks.difference(&new_blocks) {
            if !write_line(&mut stdout, &json!({ "closed": gone }).to_string())? {
                return Ok(());
            }
            emitted = true;
        }
        known_blocks = new_blocks;

        if new_focus != last_focus {
            last_focus = new_focus;
            if let Some(ref f) = last_focus {
                if !write_line(&mut stdout, &json!({ "focus": f }).to_string())? {
                    return Ok(());
                }
                emitted = true;
            }
        }

        if !emitted && !write_line(&mut stdout, "")? {
            return Ok(());
        }
    }
}

/// Writes a line and flushes stdout. Returns `Ok(false)` on broken pipe.
fn write_line(out: &mut impl Write, line: &str) -> Result<bool, ErrExit> {
    if let Err(e) = writeln!(out, "{line}").and_then(|()| out.flush()) {
        if e.kind() == io::ErrorKind::BrokenPipe {
            return Ok(false);
        }
        return Err(ErrExit::Fail(format!("stdout write: {e}")));
    }
    Ok(true)
}

fn parse_env_i32(name: &str) -> Result<i32, ErrExit> {
    let raw = env::var(name).map_err(|_| ErrExit::Fail(format!("{name} is not set")))?;
    raw.trim()
        .parse::<i32>()
        .map_err(|_| ErrExit::Fail(format!("invalid {name}: {raw}")))
}

fn parse_env_u32(name: &str) -> Result<u32, ErrExit> {
    let raw = env::var(name).map_err(|_| ErrExit::Fail(format!("{name} is not set")))?;
    raw.trim()
        .parse::<u32>()
        .map_err(|_| ErrExit::Fail(format!("invalid {name}: {raw}")))
}
