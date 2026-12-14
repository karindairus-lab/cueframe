//! Pure-Rust OSC 1.0 UDP codec, bidirectional server, and canonical route helpers.

use serde::{Deserialize, Serialize};
use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum OscArg {
    Int(i32),
    Float(f32),
    Str(String),
    Bool(bool),
}

impl OscArg {
    pub fn as_f32(&self) -> Option<f32> {
        match *self {
            OscArg::Float(v) => Some(v),
            OscArg::Int(v) => Some(v as f32),
            OscArg::Bool(b) => Some(if b { 1.0 } else { 0.0 }),
            OscArg::Str(ref s) => s.trim().parse::<f32>().ok(),
        }
    }

    #[allow(dead_code)]
    pub fn as_i32(&self) -> Option<i32> {
        match *self {
            OscArg::Int(v) => Some(v),
            OscArg::Float(v) => Some(v.round() as i32),
            OscArg::Bool(b) => Some(if b { 1 } else { 0 }),
            OscArg::Str(ref s) => s.trim().parse::<i32>().ok(),
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match *self {
            OscArg::Bool(b) => Some(b),
            OscArg::Int(v) => Some(v != 0),
            OscArg::Float(v) => Some(v > 0.5),
            OscArg::Str(ref s) => match s.trim().to_ascii_lowercase().as_str() {
                "1" | "true" | "on" | "yes" => Some(true),
                "0" | "false" | "off" | "no" => Some(false),
                _ => None,
            },
        }
    }

    #[allow(dead_code)]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            OscArg::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OscMsg {
    pub addr: String,
    pub args: Vec<OscArg>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct OscMapping {
    pub path: String,
    pub target: String,
    #[serde(default)]
    pub id: u32,
}

fn push_osc_string(out: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    out.extend_from_slice(bytes);
    let pad = 4 - (bytes.len() % 4);
    out.resize(out.len() + pad, 0);
}

fn read_osc_string(buf: &[u8], offset: usize) -> Option<(String, usize)> {
    let slice = buf.get(offset..)?;
    let nul = slice.iter().position(|&b| b == 0)?;
    let s = String::from_utf8_lossy(&slice[..nul]).into_owned();
    let padded = (nul + 4) & !3;
    let next = offset.checked_add(padded)?;
    if next > buf.len() {
        return None;
    }
    Some((s, next))
}

/// Encodes a single OSC 1.0 message with 4-byte null-padded strings, type tag `,`, and big-endian payloads.
pub fn encode_message(addr: &str, args: &[OscArg]) -> Vec<u8> {
    let mut out = Vec::with_capacity(addr.len() + 16 + args.len() * 8);
    push_osc_string(&mut out, addr);

    let mut tags = String::with_capacity(1 + args.len());
    tags.push(',');
    for arg in args {
        match arg {
            OscArg::Int(_) => tags.push('i'),
            OscArg::Float(_) => tags.push('f'),
            OscArg::Str(_) => tags.push('s'),
            OscArg::Bool(true) => tags.push('T'),
            OscArg::Bool(false) => tags.push('F'),
        }
    }
    push_osc_string(&mut out, &tags);

    for arg in args {
        match arg {
            OscArg::Int(v) => out.extend_from_slice(&v.to_be_bytes()),
            OscArg::Float(v) => out.extend_from_slice(&v.to_be_bytes()),
            OscArg::Str(s) => push_osc_string(&mut out, s),
            OscArg::Bool(_) => {}
        }
    }
    out
}

/// Decodes an OSC 1.0 packet (single message or `#bundle` recursively).
pub fn decode_packet(buf: &[u8]) -> Vec<OscMsg> {
    let mut out = Vec::new();
    decode_packet_inner(buf, 0, &mut out);
    out
}

fn decode_packet_inner(buf: &[u8], depth: usize, out: &mut Vec<OscMsg>) {
    if depth > 16 || buf.len() < 4 {
        return;
    }
    if buf.starts_with(b"#bundle\0") {
        // 8 bytes "#bundle\0" + 8 bytes NTP timetag
        let mut offset = 16;
        while offset + 4 <= buf.len() {
            let len = i32::from_be_bytes([
                buf[offset],
                buf[offset + 1],
                buf[offset + 2],
                buf[offset + 3],
            ]);
            offset += 4;
            if len <= 0 {
                break;
            }
            let len = len as usize;
            if offset.saturating_add(len) > buf.len() {
                break;
            }
            decode_packet_inner(&buf[offset..offset + len], depth + 1, out);
            offset += len;
        }
        return;
    }

    if !buf.starts_with(b"/") {
        return;
    }
    let Some((addr, mut offset)) = read_osc_string(buf, 0) else {
        return;
    };

    let mut args = Vec::new();
    if offset < buf.len() && buf[offset] == b',' {
        let Some((tags, next)) = read_osc_string(buf, offset) else {
            return;
        };
        offset = next;
        for ch in tags.chars().skip(1) {
            match ch {
                'i' => {
                    if offset + 4 > buf.len() {
                        break;
                    }
                    let v = i32::from_be_bytes([
                        buf[offset],
                        buf[offset + 1],
                        buf[offset + 2],
                        buf[offset + 3],
                    ]);
                    offset += 4;
                    args.push(OscArg::Int(v));
                }
                'f' => {
                    if offset + 4 > buf.len() {
                        break;
                    }
                    let v = f32::from_be_bytes([
                        buf[offset],
                        buf[offset + 1],
                        buf[offset + 2],
                        buf[offset + 3],
                    ]);
                    offset += 4;
                    args.push(OscArg::Float(v));
                }
                's' | 'S' => {
                    let Some((s, next)) = read_osc_string(buf, offset) else {
                        break;
                    };
                    offset = next;
                    args.push(OscArg::Str(s));
                }
                'T' => args.push(OscArg::Bool(true)),
                'F' => args.push(OscArg::Bool(false)),
                'N' | 'I' => {}
                'd' => {
                    if offset + 8 > buf.len() {
                        break;
                    }
                    let v = f64::from_be_bytes([
                        buf[offset],
                        buf[offset + 1],
                        buf[offset + 2],
                        buf[offset + 3],
                        buf[offset + 4],
                        buf[offset + 5],
                        buf[offset + 6],
                        buf[offset + 7],
                    ]);
                    offset += 8;
                    args.push(OscArg::Float(v as f32));
                }
                'h' | 't' => {
                    if offset + 8 > buf.len() {
                        break;
                    }
                    let v = i64::from_be_bytes([
                        buf[offset],
                        buf[offset + 1],
                        buf[offset + 2],
                        buf[offset + 3],
                        buf[offset + 4],
                        buf[offset + 5],
                        buf[offset + 6],
                        buf[offset + 7],
                    ]);
                    offset += 8;
                    args.push(OscArg::Int(v as i32));
                }
                'b' => {
                    if offset + 4 > buf.len() {
                        break;
                    }
                    let len = i32::from_be_bytes([
                        buf[offset],
                        buf[offset + 1],
                        buf[offset + 2],
                        buf[offset + 3],
                    ]);
                    offset += 4;
                    if len < 0 {
                        break;
                    }
                    let padded = ((len as usize) + 3) & !3;
                    if offset.saturating_add(padded) > buf.len() {
                        break;
                    }
                    offset += padded;
                }
                'c' | 'r' | 'm' => {
                    if offset + 4 > buf.len() {
                        break;
                    }
                    offset += 4;
                }
                _ => break,
            }
        }
    }

    out.push(OscMsg { addr, args });
}

pub struct OscServer {
    pub listen_port: u16,
    pub feedback_addr: String,
    pub feedback_on: bool,
    pub auto_reply: bool,
    pub learn: bool,
    pub learn_target: usize,
    pub learn_id: u32,
    pub last_sender: Option<SocketAddr>,
    pub last_rx: String,
    pub info: String,
    running: Option<Arc<AtomicBool>>,
    rx: Option<Receiver<(OscMsg, SocketAddr)>>,
    tx_sock: Option<UdpSocket>,
    bound_port: Option<u16>,
}

impl Default for OscServer {
    fn default() -> Self {
        Self {
            listen_port: 8000,
            feedback_addr: "127.0.0.1:9000".into(),
            feedback_on: true,
            auto_reply: true,
            learn: false,
            learn_target: 0,
            learn_id: 0,
            last_sender: None,
            last_rx: String::new(),
            info: "Stopped".into(),
            running: None,
            rx: None,
            tx_sock: None,
            bound_port: None,
        }
    }
}

impl OscServer {
    pub fn start(&mut self) -> Result<(), String> {
        self.stop();
        let sock = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, self.listen_port)).map_err(|e| {
            let msg = format!("OSC bind :{} failed: {e}", self.listen_port);
            self.info = msg.clone();
            msg
        })?;
        let local_port = sock.local_addr().map(|a| a.port()).unwrap_or(self.listen_port);
        sock.set_nonblocking(true).map_err(|e| {
            let msg = format!("OSC nonblocking failed: {e}");
            self.info = msg.clone();
            msg
        })?;
        let tx_sock = sock.try_clone().ok();
        let alive = Arc::new(AtomicBool::new(true));
        let alive_thread = alive.clone();
        let (tx, rx) = mpsc::sync_channel::<(OscMsg, SocketAddr)>(256);

        thread::spawn(move || {
            let mut buf = [0u8; 8192];
            while alive_thread.load(Ordering::Relaxed) {
                match sock.recv_from(&mut buf) {
                    Ok((n, peer)) => {
                        for msg in decode_packet(&buf[..n]) {
                            let _ = tx.try_send((msg, peer));
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => {
                        thread::sleep(Duration::from_millis(25));
                    }
                }
            }
        });

        self.running = Some(alive);
        self.rx = Some(rx);
        self.tx_sock = tx_sock;
        self.bound_port = Some(local_port);
        self.info = format!("Listening on UDP :{local_port}");
        Ok(())
    }

    pub fn stop(&mut self) {
        if let Some(alive) = self.running.take() {
            alive.store(false, Ordering::Relaxed);
        }
        self.rx = None;
        self.tx_sock = None;
        self.bound_port = None;
        self.info = "Stopped".into();
    }

    pub fn enabled(&self) -> bool {
        self.running
            .as_ref()
            .is_some_and(|alive| alive.load(Ordering::Relaxed))
    }

    #[allow(dead_code)]
    pub fn bound_port(&self) -> Option<u16> {
        self.bound_port
    }

    pub fn poll(&mut self) -> Vec<(OscMsg, SocketAddr)> {
        let Some(rx) = &self.rx else {
            return Vec::new();
        };
        let mut msgs = Vec::new();
        while let Ok((msg, peer)) = rx.try_recv() {
            self.last_sender = Some(peer);
            self.last_rx = format_rx_summary(&msg);
            msgs.push((msg, peer));
        }
        msgs
    }

    pub fn send_feedback(&mut self, addr: &str, args: &[OscArg]) {
        if !self.feedback_on {
            return;
        }
        if self.tx_sock.is_none() {
            if let Ok(sock) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) {
                let _ = sock.set_nonblocking(true);
                self.tx_sock = Some(sock);
            }
        }
        let Some(sock) = &self.tx_sock else {
            return;
        };
        let packet = encode_message(addr, args);
        let mut configured_target: Option<SocketAddr> = None;
        let trimmed = self.feedback_addr.trim();
        if !trimmed.is_empty() {
            if let Ok(mut addrs) = trimmed.to_socket_addrs() {
                if let Some(target) = addrs.next() {
                    let _ = sock.send_to(&packet, target);
                    configured_target = Some(target);
                }
            }
        }
        if self.auto_reply {
            if let Some(sender) = self.last_sender {
                if configured_target != Some(sender) {
                    let _ = sock.send_to(&packet, sender);
                }
            }
        }
    }
}

impl Drop for OscServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn format_rx_summary(msg: &OscMsg) -> String {
    if msg.args.is_empty() {
        return msg.addr.clone();
    }
    let parts: Vec<String> = msg
        .args
        .iter()
        .map(|a| match a {
            OscArg::Int(v) => v.to_string(),
            OscArg::Float(v) => format!("{v:.2}"),
            OscArg::Str(s) => format!("\"{s}\""),
            OscArg::Bool(b) => b.to_string(),
        })
        .collect();
    format!("{} {}", msg.addr, parts.join(" "))
}

/// Returns a copyable list of canonical Lumora OSC addresses and descriptions.
pub fn canonical_routes(
    scenes: &[(u32, String)],
    groups: &[(u32, String)],
    cues: usize,
) -> Vec<(String, String)> {
    let mut routes = vec![
        ("/lumora/go".into(), "Next cue (GO)".into()),
        ("/lumora/back".into(), "Previous cue (Back)".into()),
        ("/lumora/release".into(), "Release active looks".into()),
        ("/lumora/blackout".into(), "Toggle blackout (0/1)".into()),
        ("/lumora/tap".into(), "Tap tempo".into()),
        ("/lumora/sync".into(), "Request full OSC state feedback".into()),
        ("/lumora/master".into(), "Grand master (0.0..1.0)".into()),
        ("/lumora/speed".into(), "Effect speed (0.0..1.0)".into()),
    ];
    for idx in 1..=cues {
        routes.push((format!("/lumora/cue/{idx}"), format!("Fire cue {idx}")));
    }
    for (id, name) in scenes {
        routes.push((format!("/lumora/scene/{id}"), format!("Toggle scene: {name}")));
        routes.push((
            format!("/lumora/scene/{id}/flash"),
            format!("Flash scene: {name}"),
        ));
        routes.push((
            format!("/lumora/scene/{id}/level"),
            format!("Scene level (0.0..1.0): {name}"),
        ));
    }
    for (id, name) in groups {
        routes.push((format!("/lumora/group/{id}"), format!("Select group: {name}")));
    }
    routes.push(("/lumora/preset/<id>".into(), "Recall preset by ID".into()));
    routes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_decode_roundtrip_all_types() {
        let args = vec![
            OscArg::Int(42),
            OscArg::Float(0.75),
            OscArg::Str("hello".into()),
            OscArg::Bool(true),
            OscArg::Bool(false),
        ];
        let bytes = encode_message("/lumora/scene/1/level", &args);
        assert_eq!(bytes.len() % 4, 0);
        let decoded = decode_packet(&bytes);
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].addr, "/lumora/scene/1/level");
        assert_eq!(decoded[0].args, args);
    }

    #[test]
    fn decode_nested_bundle() {
        let m1 = encode_message("/lumora/go", &[]);
        let m2 = encode_message("/lumora/master", &[OscArg::Float(0.5)]);
        let mut bundle = Vec::new();
        bundle.extend_from_slice(b"#bundle\0");
        bundle.extend_from_slice(&[0u8; 8]); // timetag
        bundle.extend_from_slice(&(m1.len() as i32).to_be_bytes());
        bundle.extend_from_slice(&m1);
        bundle.extend_from_slice(&(m2.len() as i32).to_be_bytes());
        bundle.extend_from_slice(&m2);

        let msgs = decode_packet(&bundle);
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].addr, "/lumora/go");
        assert_eq!(msgs[1].addr, "/lumora/master");
        assert_eq!(msgs[1].args, vec![OscArg::Float(0.5)]);
    }

    #[test]
    fn udp_server_receives_and_replies() {
        let mut srv = OscServer::default();
        srv.listen_port = 0;
        srv.feedback_on = true;
        srv.auto_reply = true;
        srv.feedback_addr.clear();
        srv.start().expect("osc server start");
        assert!(srv.enabled());
        let port = srv.bound_port().expect("bound port");

        let client = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        client
            .set_read_timeout(Some(Duration::from_millis(500)))
            .unwrap();
        let pkt = encode_message("/lumora/tap", &[OscArg::Int(1)]);
        client.send_to(&pkt, (Ipv4Addr::LOCALHOST, port)).unwrap();

        let mut got = Vec::new();
        for _ in 0..30 {
            got = srv.poll();
            if !got.is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0.addr, "/lumora/tap");

        srv.send_feedback("/lumora/bpm", &[OscArg::Float(128.0)]);
        let mut reply = [0u8; 256];
        let (n, _) = client.recv_from(&mut reply).expect("feedback reply");
        let parsed = decode_packet(&reply[..n]);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].addr, "/lumora/bpm");
        assert_eq!(parsed[0].args, vec![OscArg::Float(128.0)]);

        srv.stop();
        assert!(!srv.enabled());
    }

    #[test]
    fn canonical_routes_contains_core_and_dynamic() {
        let routes = canonical_routes(
            &[(10, "Warm".into())],
            &[(2, "Spots".into())],
            3,
        );
        let paths: Vec<&str> = routes.iter().map(|(p, _)| p.as_str()).collect();
        for req in [
            "/lumora/go",
            "/lumora/back",
            "/lumora/release",
            "/lumora/blackout",
            "/lumora/tap",
            "/lumora/sync",
            "/lumora/master",
            "/lumora/speed",
            "/lumora/cue/1",
            "/lumora/cue/3",
            "/lumora/scene/10",
            "/lumora/scene/10/flash",
            "/lumora/scene/10/level",
            "/lumora/group/2",
            "/lumora/preset/<id>",
        ] {
            assert!(paths.contains(&req), "missing route {req}");
        }
    }
}
