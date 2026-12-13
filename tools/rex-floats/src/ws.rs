//! Minimal synchronous RFC 6455 WebSocket client over a Unix domain socket.

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

const MAX_MESSAGE_BYTES: usize = 4 << 20;
const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

pub enum WsMessage {
    Text(String),
    Closed,
}

pub struct WsClient {
    stream: UnixStream,
    buf: Vec<u8>,
    pos: usize,
    open: bool,
}

impl WsClient {
    /// Connects to a Unix socket and completes the RFC 6455 WebSocket upgrade
    /// on `ws_path` requesting subprotocol `protocol`.
    pub fn connect(
        path: &std::path::Path,
        ws_path: &str,
        protocol: &str,
        io_timeout: Option<Duration>,
    ) -> Result<Self, String> {
        let mut stream = UnixStream::connect(path)
            .map_err(|e| format!("connect {}: {e}", path.display()))?;
        stream
            .set_read_timeout(io_timeout)
            .map_err(|e| format!("set_read_timeout: {e}"))?;
        stream
            .set_write_timeout(io_timeout)
            .map_err(|e| format!("set_write_timeout: {e}"))?;

        let mut raw_key = [0u8; 16];
        fill_random(&mut raw_key)?;
        let key_b64 = base64_encode(&raw_key);

        let req = format!(
            "GET {ws_path} HTTP/1.1\r\n\
             Host: localhost\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {key_b64}\r\n\
             Sec-WebSocket-Version: 13\r\n\
             Sec-WebSocket-Protocol: {protocol}\r\n\r\n"
        );
        stream
            .write_all(req.as_bytes())
            .map_err(|e| format!("ws upgrade write: {e}"))?;

        let mut buf = Vec::with_capacity(1024);
        let mut tmp = [0u8; 1024];
        let header_end = loop {
            if let Some(pos) = find_crlfcrlf(&buf) {
                break pos;
            }
            if buf.len() > 16384 {
                return Err("ws upgrade response headers too large".into());
            }
            let n = read_retry(&mut stream, &mut tmp)
                .map_err(|e| format!("ws upgrade read: {e}"))?;
            if n == 0 {
                return Err("ws upgrade: server closed connection".into());
            }
            buf.extend_from_slice(&tmp[..n]);
        };

        verify_upgrade(&buf[..header_end], &key_b64, protocol)?;
        let rest = buf.split_off(header_end + 4);

        Ok(Self {
            stream,
            buf: rest,
            pos: 0,
            open: true,
        })
    }

    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> Result<(), String> {
        self.stream
            .set_read_timeout(timeout)
            .map_err(|e| format!("set_read_timeout: {e}"))
    }

    /// Sends a masked RFC 6455 text frame.
    pub fn send_text(&mut self, payload: &[u8]) -> Result<(), String> {
        self.send_frame(0x1, payload)
    }

    fn send_frame(&mut self, opcode: u8, payload: &[u8]) -> Result<(), String> {
        let mut mask = [0u8; 4];
        fill_random(&mut mask)?;

        let mut frame = Vec::with_capacity(14 + payload.len());
        frame.push(0x80 | (opcode & 0x0f)); // FIN = 1
        let len = payload.len();
        if len < 126 {
            frame.push(0x80 | (len as u8));
        } else if len <= u16::MAX as usize {
            frame.push(0x80 | 126);
            frame.extend_from_slice(&(len as u16).to_be_bytes());
        } else {
            frame.push(0x80 | 127);
            frame.extend_from_slice(&(len as u64).to_be_bytes());
        }
        frame.extend_from_slice(&mask);
        for (i, &b) in payload.iter().enumerate() {
            frame.push(b ^ mask[i & 3]);
        }

        self.stream
            .write_all(&frame)
            .map_err(|e| format!("ws write: {e}"))
    }

    /// Reads the next complete text message, automatically replying to Pings.
    pub fn recv(&mut self) -> Result<WsMessage, String> {
        let mut fragmented: Option<Vec<u8>> = None;
        loop {
            let (fin, opcode, payload) = match self.read_frame() {
                Ok(Some(frame)) => frame,
                Ok(None) => {
                    self.open = false;
                    return Ok(WsMessage::Closed);
                }
                Err(e) => {
                    self.open = false;
                    return Err(e);
                }
            };

            match opcode {
                0x8 => {
                    // Close
                    self.open = false;
                    let _ = self.send_frame(0x8, &1000u16.to_be_bytes());
                    return Ok(WsMessage::Closed);
                }
                0x9 => {
                    // Ping -> Pong with same payload
                    self.send_frame(0xA, &payload)?;
                }
                0xA => {
                    // Pong -> ignore
                }
                0x1 => {
                    // Text
                    if fragmented.is_some() {
                        return Err("ws: unexpected text frame during fragmentation".into());
                    }
                    if fin {
                        let text = String::from_utf8(payload)
                            .map_err(|_| "ws: invalid utf-8 text frame".to_string())?;
                        return Ok(WsMessage::Text(text));
                    }
                    fragmented = Some(payload);
                }
                0x0 => {
                    // Continuation
                    let Some(acc) = fragmented.as_mut() else {
                        return Err("ws: unexpected continuation frame".into());
                    };
                    if acc.len().saturating_add(payload.len()) > MAX_MESSAGE_BYTES {
                        return Err("ws: fragmented message too large".into());
                    }
                    acc.extend_from_slice(&payload);
                    if fin {
                        let bytes = fragmented.take().unwrap();
                        let text = String::from_utf8(bytes)
                            .map_err(|_| "ws: invalid utf-8 fragmented text".to_string())?;
                        return Ok(WsMessage::Text(text));
                    }
                }
                0x2 => return Err("ws: unexpected binary frame".into()),
                other => return Err(format!("ws: unknown opcode {other}")),
            }
        }
    }

    fn read_frame(&mut self) -> Result<Option<(bool, u8, Vec<u8>)>, String> {
        if !self.ensure_bytes(2)? {
            return Ok(None);
        }
        let b0 = self.buf[self.pos];
        let b1 = self.buf[self.pos + 1];
        if b0 & 0x70 != 0 {
            return Err("ws: reserved bits set".into());
        }
        if b1 & 0x80 != 0 {
            return Err("ws: masked server frame".into());
        }
        let fin = (b0 & 0x80) != 0;
        let opcode = b0 & 0x0f;
        let len7 = b1 & 0x7f;

        let (header_len, payload_len) = match len7 {
            0..=125 => (2usize, len7 as usize),
            126 => {
                if !self.ensure_bytes(4)? {
                    return Ok(None);
                }
                let n = u16::from_be_bytes([self.buf[self.pos + 2], self.buf[self.pos + 3]]);
                (4, n as usize)
            }
            127 => {
                if !self.ensure_bytes(10)? {
                    return Ok(None);
                }
                let n = u64::from_be_bytes(
                    self.buf[self.pos + 2..self.pos + 10].try_into().unwrap(),
                );
                if n > MAX_MESSAGE_BYTES as u64 {
                    return Err("ws: frame exceeds max message size".into());
                }
                (10, n as usize)
            }
            _ => unreachable!(),
        };

        if payload_len > MAX_MESSAGE_BYTES {
            return Err("ws: frame exceeds max message size".into());
        }
        if opcode >= 0x8 && (!fin || payload_len > 125) {
            return Err("ws: invalid control frame".into());
        }

        let total = header_len + payload_len;
        if !self.ensure_bytes(total)? {
            return Ok(None);
        }
        let payload = self.buf[self.pos + header_len..self.pos + total].to_vec();
        self.pos += total;
        self.compact();
        Ok(Some((fin, opcode, payload)))
    }

    fn ensure_bytes(&mut self, needed: usize) -> Result<bool, String> {
        let mut tmp = [0u8; 4096];
        while self.buf.len() - self.pos < needed {
            let n = read_retry(&mut self.stream, &mut tmp)
                .map_err(|e| format!("ws read: {e}"))?;
            if n == 0 {
                return Ok(false);
            }
            self.buf.extend_from_slice(&tmp[..n]);
        }
        Ok(true)
    }

    fn compact(&mut self) {
        if self.pos == self.buf.len() {
            self.buf.clear();
            self.pos = 0;
        } else if self.pos >= 4096 {
            self.buf.drain(..self.pos);
            self.pos = 0;
        }
    }
}

impl Drop for WsClient {
    fn drop(&mut self) {
        if self.open {
            let _ = self.send_frame(0x8, &1000u16.to_be_bytes());
        }
    }
}

fn read_retry(stream: &mut UnixStream, buf: &mut [u8]) -> io::Result<usize> {
    loop {
        match stream.read(buf) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            other => return other,
        }
    }
}

fn find_crlfcrlf(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn verify_upgrade(head: &[u8], key_b64: &str, protocol: &str) -> Result<(), String> {
    let text = std::str::from_utf8(head).map_err(|_| "ws upgrade: non-utf8 header".to_string())?;
    let mut lines = text.split("\r\n");
    let status = lines.next().unwrap_or("");
    if status != "HTTP/1.1 101" && !status.starts_with("HTTP/1.1 101 ") {
        return Err(format!("ws upgrade failed: {status}"));
    }

    let expected_accept = {
        let mut input = Vec::with_capacity(key_b64.len() + WS_GUID.len());
        input.extend_from_slice(key_b64.as_bytes());
        input.extend_from_slice(WS_GUID.as_bytes());
        base64_encode(&sha1(&input))
    };

    let mut got_upgrade = false;
    let mut got_accept = false;
    let mut got_protocol = false;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if name.eq_ignore_ascii_case("upgrade") && value.eq_ignore_ascii_case("websocket") {
            got_upgrade = true;
        } else if name.eq_ignore_ascii_case("sec-websocket-accept") && value == expected_accept {
            got_accept = true;
        } else if name.eq_ignore_ascii_case("sec-websocket-protocol") && value == protocol {
            got_protocol = true;
        } else if name.eq_ignore_ascii_case("sec-websocket-extensions") && !value.is_empty() {
            return Err(format!("ws upgrade: unexpected extension: {value}"));
        }
    }

    if !got_upgrade {
        return Err("ws upgrade: missing Upgrade: websocket header".into());
    }
    if !got_accept {
        return Err("ws upgrade: invalid Sec-WebSocket-Accept".into());
    }
    if !got_protocol {
        return Err(format!("ws upgrade: server did not agree on {protocol}"));
    }
    Ok(())
}

fn fill_random(dst: &mut [u8]) -> Result<(), String> {
    let rc = unsafe { libc::getentropy(dst.as_mut_ptr().cast(), dst.len()) };
    if rc != 0 {
        return Err(format!("getentropy: {}", io::Error::last_os_error()));
    }
    Ok(())
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Compact SHA-1 (FIPS 180-4) used exclusively for RFC 6455 Sec-WebSocket-Accept.
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [
        0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);

    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 80];
    for block in msg.as_chunks::<64>().0 {
        for (i, word) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }

    let mut digest = [0u8; 20];
    for (i, &word) in h.iter().enumerate() {
        digest[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    digest
}
