//! Rex control wire protocol (`rex.control.v1`) over a Unix WebSocket.

use serde_json::{Value, json};
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::time::Duration;

use crate::ws::{WsClient, WsMessage};

const WS_PATH: &str = "/api/control";
const PROTOCOL: &str = "rex.control.v1";
const API_REVISION: i64 = 7;
const CLIENT_NAME: &str = "neopane-rex-floats";

#[derive(Debug)]
pub struct RexError {
    pub code: String,
    pub message: String,
}

impl std::fmt::Display for RexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.code.is_empty() {
            write!(f, "{}", self.message)
        } else {
            write!(f, "{}: {}", self.code, self.message)
        }
    }
}

pub enum CallError {
    Transport(String),
    Rpc(RexError),
}

impl std::fmt::Display for CallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CallError::Transport(s) => write!(f, "{s}"),
            CallError::Rpc(e) => write!(f, "{e}"),
        }
    }
}

pub struct RexEvent {
    pub session_id: Option<String>,
    pub name: String,
    pub payload: Value,
}

pub struct RexClient {
    ws: WsClient,
    next_id: u64,
    queued_events: VecDeque<RexEvent>,
}

impl RexClient {
    pub fn connect(server_url: &str, timeout: Option<Duration>) -> Result<Self, String> {
        let decoded = decode_unix_url(server_url)?;
        let path = Path::new(OsStr::from_bytes(&decoded));
        let mut ws = WsClient::connect(path, WS_PATH, PROTOCOL, timeout)?;

        let hello = json!({
            "type": "hello",
            "api_revision": API_REVISION,
            "client": { "kind": "other", "name": CLIENT_NAME },
        });
        let hello_bytes = serde_json::to_vec(&hello).map_err(|e| format!("encode hello: {e}"))?;
        ws.send_text(&hello_bytes)?;

        let WsMessage::Text(text) = ws.recv()? else {
            return Err("rex closed before welcome".into());
        };
        let welcome: Value =
            serde_json::from_str(&text).map_err(|e| format!("parse welcome: {e}"))?;
        if welcome.get("type").and_then(Value::as_str) != Some("welcome") {
            return Err(format!("expected welcome, got {text}"));
        }

        Ok(Self {
            ws,
            next_id: 1,
            queued_events: VecDeque::new(),
        })
    }

    /// Connects to Rex and attaches to `session_id`, returning the client and
    /// the session's current view from `session.attach` (fetching `session.view`
    /// only if an older server omits `view` from the attach response).
    pub fn connect_session(
        server_url: &str,
        session_id: &str,
        timeout: Option<Duration>,
    ) -> Result<(Self, Value), CallError> {
        let mut client = Self::connect(server_url, timeout).map_err(CallError::Transport)?;
        let resp = client.call("session.attach", json!({ "session_id": session_id }))?;
        let view = if let Some(v) = resp.get("view").filter(|v| v.is_object()) {
            v.clone()
        } else if resp.get("windows").is_some() {
            resp
        } else {
            client.call("session.view", json!({ "session_id": session_id }))?
        };
        Ok((client, view))
    }

    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> Result<(), String> {
        self.ws.set_read_timeout(timeout)
    }

    /// Sends one RPC request and waits for its matching response, buffering any
    /// interleaved events for later consumption by `next_event`.
    pub fn call(&mut self, method: &str, payload: Value) -> Result<Value, CallError> {
        let id = self.next_id;
        self.next_id += 1;
        let id_str = id.to_string();

        let req = json!({
            "type": "request",
            "id": id_str,
            "method": method,
            "payload": payload,
        });
        let bytes = serde_json::to_vec(&req)
            .map_err(|e| CallError::Transport(format!("encode {method}: {e}")))?;
        self.ws
            .send_text(&bytes)
            .map_err(CallError::Transport)?;

        loop {
            let text = match self.ws.recv().map_err(CallError::Transport)? {
                WsMessage::Text(t) => t,
                WsMessage::Closed => {
                    return Err(CallError::Transport("rex closed connection".into()));
                }
            };
            let root: Value = serde_json::from_str(&text)
                .map_err(|e| CallError::Transport(format!("parse message: {e}")))?;
            match root.get("type").and_then(Value::as_str) {
                Some("response") => {
                    if root.get("id").and_then(Value::as_str) != Some(id_str.as_str()) {
                        continue;
                    }
                    if let Some(err) = root.get("error").filter(|v| v.is_object()) {
                        return Err(CallError::Rpc(RexError {
                            code: err
                                .get("code")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            message: err
                                .get("message")
                                .and_then(Value::as_str)
                                .unwrap_or("request failed")
                                .to_string(),
                        }));
                    }
                    return Ok(root.get("payload").cloned().unwrap_or(Value::Null));
                }
                Some("event") => {
                    if let Some(ev) = parse_event(&root) {
                        self.queued_events.push_back(ev);
                    }
                }
                _ => {}
            }
        }
    }

    /// Returns the next event (from queued events first, then the socket).
    /// Returns `Ok(None)` when the server closes the connection.
    pub fn next_event(&mut self) -> Result<Option<RexEvent>, String> {
        if let Some(ev) = self.queued_events.pop_front() {
            return Ok(Some(ev));
        }
        loop {
            let text = match self.ws.recv()? {
                WsMessage::Text(t) => t,
                WsMessage::Closed => return Ok(None),
            };
            let root: Value =
                serde_json::from_str(&text).map_err(|e| format!("parse event: {e}"))?;
            if root.get("type").and_then(Value::as_str) == Some("event")
                && let Some(ev) = parse_event(&root)
            {
                return Ok(Some(ev));
            }
        }
    }

    pub fn has_queued_events(&self) -> bool {
        !self.queued_events.is_empty()
    }
}

fn parse_event(root: &Value) -> Option<RexEvent> {
    let mut ev = root.get("payload")?;
    let mut name = ev.get("type")?.as_str()?;
    let mut session_id = None;
    if name == "session_event" {
        let inner = ev.get("payload")?;
        session_id = inner
            .get("session_id")
            .and_then(Value::as_str)
            .map(str::to_string);
        ev = inner.get("event")?;
        name = ev.get("type")?.as_str()?;
    }
    Some(RexEvent {
        session_id,
        name: name.to_string(),
        payload: ev.get("payload").cloned().unwrap_or(Value::Null),
    })
}

/// Decodes a `unix:///path%20with%20spaces` URL into raw OS path bytes.
fn decode_unix_url(url: &str) -> Result<Vec<u8>, String> {
    let encoded = url
        .strip_prefix("unix://")
        .ok_or_else(|| format!("REX_SERVER is not a unix:// URL: {url}"))?;
    let bytes = encoded.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Ok(out)
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Formats `f64` cleanly for Rex JSON (`1` rather than `1.0` when integral).
pub fn json_f64(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < (1u64 << 53) as f64 && !(v == 0.0 && v.is_sign_negative()) {
        Value::from(v as i64)
    } else {
        serde_json::Number::from_f64(v)
            .map(Value::Number)
            .unwrap_or(Value::Null)
    }
}
