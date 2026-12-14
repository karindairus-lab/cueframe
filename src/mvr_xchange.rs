//! MVR-xchange over IPv4. Only an explicit Push publishes a snapshot and only a Pull edits the desk.
use crate::gdtf_export::new_uuid_v4;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream, ToSocketAddrs, UdpSocket},
    sync::{atomic::{AtomicBool, Ordering::Relaxed}, Arc, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const MAX_FILE: u64 = 64 * 1024 * 1024;
const MAX_JSON: u64 = 256 * 1024;
const TIMEOUT: Duration = Duration::from_millis(800);
const MAGIC: u32 = 0x77868200;
const JSON: u32 = 0;
const FILE: u32 = 1;

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

// Lumora's explicit header size and the MVR 1.6 table 66 single-packet layout use distinct magic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wire { Lumora, Mvr }

fn header(wire: Wire, kind: u32, len: u64) -> [u8; 28] {
    let fields = match wire {
        Wire::Lumora => [MAGIC, 1, 28, kind, 0],
        Wire::Mvr => [778682, 1, 0, 1, kind],
    };
    let mut buf = [0; 28];
    for (dst, n) in buf.chunks_exact_mut(4).zip(fields) {
        dst.copy_from_slice(&n.to_be_bytes());
    }
    buf[20..].copy_from_slice(&len.to_be_bytes());
    buf
}

fn parse_header(buf: &[u8; 28]) -> io::Result<(Wire, u32, usize)> {
    let word = |i| u32::from_be_bytes(buf[i..i+4].try_into().unwrap());
    let (wire, kind) = match (word(0), word(4), word(8), word(12), word(16)) {
        (MAGIC, 1, 28, kind, _) => (Wire::Lumora, kind),
        (778682, 1, 0, 1, kind) => (Wire::Mvr, kind),
        _ => return Err(invalid("MVR header")),
    };
    let len = u64::from_be_bytes(buf[20..].try_into().unwrap());
    let limit = match kind {
        JSON => MAX_JSON,
        FILE => MAX_FILE,
        _ => return Err(invalid("MVR packet type")),
    };
    if len == 0 || len > limit { return Err(invalid("MVR payload length")); }
    Ok((wire, kind, len as usize))
}

fn send_frame(mut tcp: &TcpStream, wire: Wire, kind: u32, bytes: &[u8], stop: &AtomicBool) -> io::Result<()> {
    let h = header(wire, kind, bytes.len() as u64);
    parse_header(&h)?;
    tcp.write_all(&h)?;
    let mut remaining = bytes;
    while !remaining.is_empty() {
        if stop.load(Relaxed) { return Err(io::ErrorKind::Interrupted.into()); }
        let n = tcp.write(remaining)?;
        if n == 0 { return Err(io::ErrorKind::WriteZero.into()); }
        remaining = &remaining[n..];
    }
    Ok(())
}

fn receive(mut tcp: &TcpStream, file_allowed: bool, stop: &AtomicBool) -> io::Result<(Wire, u32, Vec<u8>)> {
    let start = Instant::now();
    let mut read = |mut dst: &mut [u8], seconds| -> io::Result<()> {
        while !dst.is_empty() {
            if stop.load(Relaxed) { return Err(io::ErrorKind::Interrupted.into()); }
            if start.elapsed().as_secs() >= seconds { return Err(io::ErrorKind::TimedOut.into()); }
            let n = tcp.read(dst)?;
            if n == 0 { return Err(io::ErrorKind::UnexpectedEof.into()); }
            dst = &mut dst[n..];
        }
        Ok(())
    };
    let mut buf = [0; 28];
    read(&mut buf, 2)?;
    let (wire, kind, len) = parse_header(&buf)?;
    if kind == FILE && !file_allowed { return Err(invalid("Unexpected MVR file")); }
    let mut data = vec![0; len];
    read(&mut data, if kind == FILE { 60 } else { 3 })?;
    Ok((wire, kind, data))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Commit {
    #[serde(rename = "FileUUID")]
    pub file_uuid: String,
    #[serde(default)]
    pub file_name: String,
    pub file_size: u64,
    #[serde(default)]
    pub comment: String,
}

impl Commit {
    fn parse(value: &Value) -> io::Result<Self> {
        let c: Self = serde_json::from_value(value.clone())?;
        if c.file_uuid.is_empty() || c.file_uuid.len() > 64 || c.file_size == 0 || c.file_size > MAX_FILE
            || c.file_name.len() > 1024 || c.comment.len() > 4096 {
            return Err(invalid("MVR commit"));
        }
        Ok(c)
    }
}

#[derive(Clone, Debug)]
pub struct Peer {
    pub station_uuid: String,
    pub station_name: String,
    pub mvr_group: String,
    pub listen_addr: SocketAddrV4,
    pub latest: Option<Commit>,
    pub joined: bool,
    wire: Wire,
    expires: Option<Instant>,
}

struct Shared {
    me: Peer,
    peers: Mutex<Vec<Peer>>,
    published: Mutex<Option<(Commit, Arc<Vec<u8>>)>>,
    changed: AtomicBool,
    discover: AtomicBool,
    stop: AtomicBool,
}

impl Shared {
    fn remember(&self, peer: Peer) -> io::Result<()> {
        if peer.station_uuid == self.me.station_uuid || peer.mvr_group != self.me.mvr_group
            || peer.station_uuid.is_empty() || peer.station_uuid.len() > 64
            || peer.station_name.trim().is_empty() || peer.station_name.len() > 240
            || peer.listen_addr.port() == 0 {
            return Err(invalid("MVR station or group"));
        }
        let mut peers = self.peers.lock().unwrap();
        if let Some(old) = peers.iter_mut().find(|p| p.station_uuid == peer.station_uuid) {
            if peer.joined || !old.joined {
                let expires = old.expires;
                *old = peer;
                if old.expires.is_none() { old.expires = expires; }
            } else if old.listen_addr == peer.listen_addr {
                old.expires = peer.expires;
            }
        } else if peers.len() < 64 {
            peers.push(peer);
        } else {
            return Err(invalid("MVR peer limit"));
        }
        self.changed.store(true, Relaxed);
        Ok(())
    }

    fn forget(&self, uuid: &str, ip: Ipv4Addr) {
        self.peers.lock().unwrap().retain(|p| p.station_uuid != uuid || *p.listen_addr.ip() != ip);
        self.changed.store(true, Relaxed);
    }

    fn message(&self, kind: &str) -> Value {
        json!({"Type":kind, "Provider":"Lumora", "verMajor":1, "verMinor":6,
               "StationUUID":self.me.station_uuid, "StationName":self.me.station_name,
               "MVRGroup":self.me.mvr_group, "ListenPort":self.me.listen_addr.port()})
    }

    fn commit_message(&self, c: &Commit) -> Value {
        let mut msg = self.message("MVR_COMMIT");
        msg["ForStationsUUID"] = json!([]);
        msg.as_object_mut().unwrap().extend(json!(c).as_object().unwrap().clone());
        msg
    }

    fn join_message(&self, kind: &str) -> Value {
        let mut msg = self.message(kind);
        if kind == "MVR_JOIN_RET" { msg["OK"] = json!(true); }
        let files = self.published.lock().unwrap();
        msg["Commits"] = json!(files.iter().map(|(c, _)| self.commit_message(c)).collect::<Vec<_>>());
        msg
    }

    fn parse_peer(&self, msg: &Value, addr: SocketAddrV4, wire: Wire) -> io::Result<Peer> {
        let latest = msg.get("Commits").or_else(||msg.get("Files"))
            .and_then(Value::as_array).and_then(|a|a.last()).map(Commit::parse).transpose()?;
        Ok(Peer {
            station_uuid: msg["StationUUID"].as_str().unwrap_or_default().to_ascii_lowercase(),
            station_name: msg["StationName"].as_str().unwrap_or_default().to_string(),
            mvr_group: msg["MVRGroup"].as_str().unwrap_or(&self.me.mvr_group).to_string(),
            listen_addr: addr, latest, joined: true, wire, expires: None,
        })
    }
}

fn timeouts(tcp: &TcpStream) -> io::Result<()> {
    // Accepted sockets can inherit the listener's nonblocking mode on macOS.
    tcp.set_nonblocking(false)?;
    tcp.set_read_timeout(Some(TIMEOUT))?;
    tcp.set_write_timeout(Some(TIMEOUT))
}

impl Shared {
    fn serve(&self, tcp: TcpStream, ip: Ipv4Addr) -> io::Result<()> {
        timeouts(&tcp)?;
        let (wire, _, bytes) = receive(&tcp, false, &self.stop)?;
        let msg: Value = serde_json::from_slice(&bytes)?;
        let kind = msg["Type"].as_str().ok_or_else(|| invalid("MVR Type"))?;
        let reply = |v: Value| send_frame(&tcp, wire, JSON, &serde_json::to_vec(&v)?, &self.stop);
        let ack = |ok| reply(json!({"Type":format!("{kind}_RET"), "OK":ok}));
        if msg.get("MVRGroup").is_some_and(|g| g != &self.me.mvr_group) {
            return ack(false);
        }
        let uuid = msg["StationUUID"].as_str().or_else(|| msg["FromStationUUID"].as_str())
            .unwrap_or_default().to_ascii_lowercase();
        let known = self.peers.lock().unwrap().iter().find(|p| {
            *p.listen_addr.ip() == ip && p.station_uuid == uuid
        }).cloned();
        match kind {
            "MVR_JOIN" => {
                // Trust the TCP source IP, never an address from the JSON body.
                let port = msg["ListenPort"].as_u64().and_then(|v| u16::try_from(v).ok())
                    .or_else(||known.as_ref().map(|p| p.listen_addr.port())).unwrap_or(0);
                let addr = SocketAddrV4::new(ip, port);
                let peer = self.parse_peer(&msg, addr, wire)?;
                if self.remember(peer).is_err() { return ack(false); }
                reply(self.join_message("MVR_JOIN_RET"))
            }
            "MVR_COMMIT" => {
                let Some(mut peer) = known else { return ack(false) };
                peer.latest = Some(Commit::parse(&msg)?);
                peer.joined = true;
                peer.wire = wire;
                self.remember(peer)?;
                ack(true)
            }
            "MVR_REQUEST" => {
                let joined = self.peers.lock().unwrap().iter().any(|p| {
                    p.joined && *p.listen_addr.ip() == ip && msg.get("StationUUID").is_none_or(|_| p.station_uuid == uuid)
                });
                let file = self.published.lock().unwrap().clone();
                if let Some((meta, bytes)) = file {
                    let requested = msg["FileUUID"].as_str().unwrap_or_default();
                    if joined && (requested.is_empty() || requested.eq_ignore_ascii_case(&meta.file_uuid)) {
                        return send_frame(&tcp, wire, FILE, &bytes, &self.stop);
                    }
                }
                ack(false)
            }
            "MVR_LEAVE" => {
                self.forget(&uuid, ip);
                ack(true)
            }
            _ => Err(invalid("MVR Type")),
        }
    }

    fn listen(&self, listener: TcpListener) {
        while !self.stop.load(Relaxed) {
            match listener.accept() {
                Ok((tcp, SocketAddr::V4(addr))) => { let _ = self.serve(tcp, *addr.ip()); }
                Ok(_) => (),
                Err(_) => thread::sleep(Duration::from_millis(10)),
            }
        }
    }

    fn exchange(&self, addr: SocketAddrV4, wire: Wire, msg: &Value, file: bool) -> io::Result<Vec<u8>> {
        if self.stop.load(Relaxed) { return Err(io::ErrorKind::Interrupted.into()); }
        let tcp = TcpStream::connect_timeout(&addr.into(), TIMEOUT)?;
        timeouts(&tcp)?;
        send_frame(&tcp, wire, JSON, &serde_json::to_vec(msg)?, &self.stop)?;
        let (format, kind, data) = receive(&tcp, file, &self.stop)?;
        if format != wire || (file && kind != FILE) {
            return Err(invalid("MVR response"));
        }
        Ok(data)
    }

    fn join(&self, addr: SocketAddrV4, preferred: Wire, expected: Option<&str>) -> io::Result<Peer> {
        let msg = self.join_message("MVR_JOIN");
        let mut wire = preferred;
        let bytes = self.exchange(addr, wire, &msg, false).or_else(|e| {
            use io::ErrorKind::*;
            if !matches!(e.kind(), UnexpectedEof | ConnectionReset | BrokenPipe | WouldBlock | TimedOut) {
                return Err(e);
            }
            wire = if wire == Wire::Lumora { Wire::Mvr } else { Wire::Lumora };
            self.exchange(addr, wire, &msg, false)
        })?;
        let reply = checked_reply(&bytes, "MVR_JOIN_RET")?;
        let peer = self.parse_peer(&reply, addr, wire)?;
        if expected.is_some_and(|id| id != peer.station_uuid) { return Err(invalid("MVR StationUUID")); }
        self.remember(peer.clone())?;
        Ok(peer)
    }

    fn pull(&self, peer: Peer) -> io::Result<Event> {
        let latest = peer.latest.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        let mut request = self.message("MVR_REQUEST");
        request["FromStationUUID"] = json!(peer.station_uuid);
        request["FileUUID"] = json!(latest.file_uuid);
        let bytes = self.exchange(peer.listen_addr, peer.wire, &request, true)?;
        if bytes.len() as u64 != latest.file_size { return Err(invalid("MVR FileSize")); }
        Ok(Event::Pulled(peer.station_uuid, bytes))
    }

    fn leave(&self) {
        let mut msg = self.message("MVR_LEAVE");
        msg["FromStationUUID"] = json!(self.me.station_uuid);
        let data = msg.to_string();
        let deadline = Instant::now() + Duration::from_millis(500);
        for peer in self.peers.lock().unwrap().iter().filter(|p| p.joined) {
            if Instant::now() >= deadline { break; }
            let timeout = Duration::from_millis(100);
            if let Ok(tcp) = TcpStream::connect_timeout(&peer.listen_addr.into(), timeout) {
                let _ = tcp.set_write_timeout(Some(timeout));
                let _ = send_frame(&tcp, peer.wire, JSON, data.as_bytes(), &AtomicBool::new(false));
            }
        }
    }
}

fn checked_reply(data: &[u8], kind: &str) -> io::Result<Value> {
    let msg: Value = serde_json::from_slice(data)?;
    if msg["Type"] != kind || !(msg["OK"] == true || msg["OK"] == "true") {
        return Err(invalid("MVR response"));
    }
    Ok(msg)
}

pub enum Event {
    Joined(String),
    Pulled(String, Vec<u8>),
    Published(usize),
}

struct Runtime {
    state: Arc<Shared>,
    listener: Option<JoinHandle<()>>,
    mdns: Option<JoinHandle<()>>,
    job: Option<JoinHandle<io::Result<Event>>>,
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.state.stop.store(true, Relaxed);
        if let Some(job) = self.job.take() { let _ = job.join(); }
        if let Some(listener) = self.listener.take() { let _ = listener.join(); }
        if let Some(mdns) = self.mdns.take() { let _ = mdns.join(); }
        self.state.leave();
    }
}

pub struct Station {
    station_uuid: String,
    pub station_name: String,
    pub mvr_group: String,
    pub manual: String,
    pub selected: Option<String>,
    pub comment: String,
    pub peers: Vec<Peer>,
    pub last_diff: Option<crate::files::MvrDiffReport>,
    runtime: Option<Runtime>,
}

impl Default for Station {
    fn default() -> Self {
        let station_uuid = new_uuid_v4();
        Self {
            station_name: format!("Lumora-{}", &station_uuid[..6]),
            station_uuid, mvr_group: "Default".into(), manual: String::new(), selected: None,
            comment: String::new(), peers: vec![], last_diff: None, runtime: None,
        }
    }
}

impl Station {
    pub fn start(&mut self, bind: SocketAddrV4) -> io::Result<()> {
        let name = self.station_name.trim();
        let group = self.mvr_group.trim();
        if self.runtime.is_some() || name.is_empty() || name.len() > 240 || group.is_empty()
            || group.len() > 63 || group.contains('.') || name.chars().chain(group.chars()).any(char::is_control) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let tcp = TcpListener::bind(bind)?;
        tcp.set_nonblocking(true)?;
        let ip = if bind.ip().is_unspecified() { local_ip() } else { *bind.ip() };
        let me = Peer {
            station_uuid: self.station_uuid.clone(), station_name: name.into(), mvr_group: group.into(),
            listen_addr: SocketAddrV4::new(ip, tcp.local_addr()?.port()),
            latest: None, joined: true, wire: Wire::Lumora, expires: None,
        };
        let state = Arc::new(Shared {
            me, peers: Mutex::new(vec![]), published: Mutex::new(None),
            changed: AtomicBool::new(false), discover: AtomicBool::new(true), stop: AtomicBool::new(false),
        });
        let server = state.clone();
        let listener = thread::Builder::new().name("mvr-tcp".into()).spawn(move ||server.listen(tcp))?;
        let mdns = if ip.is_loopback() { None } else {
            let browser = state.clone();
            thread::Builder::new().name("mvr-mdns".into()).spawn(move || { let _ = browser.browse(); }).ok()
        };
        self.runtime = Some(Runtime { state, listener: Some(listener), mdns, job: None });
        Ok(())
    }

    pub fn stop(&mut self) {
        self.runtime = None;
        self.peers.clear();
        self.selected = None;
    }

    pub fn listen_addr(&self) -> Option<SocketAddrV4> {
        Some(self.runtime.as_ref()?.state.me.listen_addr)
    }

    pub fn mdns_active(&self) -> bool {
        self.runtime.as_ref().and_then(|r|r.mdns.as_ref()).is_some_and(|t| !t.is_finished())
    }

    pub fn discover(&self) {
        if let Some(r) = &self.runtime { r.state.discover.store(true, Relaxed); }
    }

    pub fn busy(&self) -> bool { self.runtime.as_ref().is_some_and(|r| r.job.is_some()) }

    fn ready(&mut self) -> io::Result<&mut Runtime> {
        if self.busy() { return Err(io::ErrorKind::WouldBlock.into()); }
        self.runtime.as_mut().ok_or(io::ErrorKind::NotConnected.into())
    }

    pub fn connect(&mut self, pull: bool) -> io::Result<()> {
        let selected = self.selected.clone();
        let known = self.peers.iter().find(|p| Some(&p.station_uuid) == selected.as_ref())
            .map(|p| (p.listen_addr, p.wire));
        let manual = self.manual.trim().to_owned();
        let r = self.ready()?;
        let state = r.state.clone();
        r.job = Some(thread::Builder::new().name("mvr-client".into()).spawn(move || {
            let (addr, wire) = match known {
                Some(pair) => pair,
                None => {
                    let addr = manual.to_socket_addrs()?.find_map(|a| match a {
                        SocketAddr::V4(v4) if v4.port() > 0 && !v4.ip().is_unspecified() && !v4.ip().is_multicast()
                            && !v4.ip().is_broadcast() => Some(v4),
                        _ => None,
                    }).ok_or(io::ErrorKind::InvalidInput)?;
                    (addr, Wire::Lumora)
                }
            };
            let peer = state.join(addr, wire, selected.as_deref())?;
            if pull { state.pull(peer) } else { Ok(Event::Joined(peer.station_uuid)) }
        })?);
        Ok(())
    }

    pub fn publish(&mut self, bytes: Vec<u8>) -> io::Result<()> {
        if bytes.is_empty() || bytes.len() as u64 > MAX_FILE { return Err(invalid("MVR file size")); }
        let c = Commit { file_uuid: new_uuid_v4(), file_name: "Lumora.mvr".into(),
            comment: self.comment.trim().to_owned(), file_size: bytes.len() as u64 };
        let r = self.ready()?;
        let state = r.state.clone();
        let msg = state.commit_message(&c);
        let mut published = r.state.published.lock().unwrap();
        let peers = state.peers.lock().unwrap().clone();
        r.job = Some(thread::Builder::new().name("mvr-push".into()).spawn(move || {
            let mut failed = 0;
            for mut p in peers {
                if state.stop.load(Relaxed) { break; }
                if !p.joined {
                    match state.join(p.listen_addr, p.wire, Some(&p.station_uuid)) {
                        Ok(joined) => p = joined,
                        Err(_) => { failed += 1; continue; }
                    }
                }
                if state.exchange(p.listen_addr, p.wire, &msg, false)
                    .and_then(|v| checked_reply(&v, "MVR_COMMIT_RET")).is_err() { failed += 1; }
            }
            Ok(Event::Published(failed))
        })?);
        *published = Some((c, Arc::new(bytes)));
        Ok(())
    }

    pub fn poll(&mut self) -> Option<io::Result<Event>> {
        let r = self.runtime.as_mut()?;
        let result = if r.job.as_ref().is_some_and(JoinHandle::is_finished) {
            Some(r.job.take()?.join().unwrap_or_else(|_|Err(io::ErrorKind::Other.into())))
        } else { None };
        if let Some(Ok(Event::Joined(uuid) | Event::Pulled(uuid, _))) = &result {
            self.selected = Some(uuid.clone());
        }
        if r.state.changed.swap(false, Relaxed) {
            self.peers.clone_from(&r.state.peers.lock().unwrap());
            if self.selected.as_ref().is_some_and(|id| !self.peers.iter().any(|p| &p.station_uuid == id)) {
                self.selected = None;
            }
        }
        result
    }
}

const MDNS: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const SERVICE: &str = "_mvrxchange._tcp.local.";

fn local_ip() -> Ipv4Addr {
    let route = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).and_then(|s| {
        s.connect((MDNS, 5353))?;
        s.local_addr()
    });
    match route {
        Ok(SocketAddr::V4(addr)) => *addr.ip(),
        _ => Ipv4Addr::LOCALHOST,
    }
}

fn dns_name(name: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    for label in name.trim_end_matches('.').split('.') {
        bytes.push(label.len() as u8);
        bytes.extend_from_slice(label.as_bytes());
    }
    bytes.push(0);
    bytes
}

fn query() -> Vec<u8> {
    let mut packet = vec![0; 12];
    packet[5] = 1;
    packet.extend(dns_name(SERVICE));
    packet.extend([0, 12, 0, 1]);
    packet
}

fn announcement(me: &Peer, ttl: u32) -> Vec<u8> {
    let mut packet = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 3];
    let mut record = |name: &str, kind: u16, data: &[u8]| {
        packet.extend(dns_name(name));
        packet.extend(kind.to_be_bytes());
        packet.extend(if kind == 12 { [0, 1] } else { [0x80, 1] });
        packet.extend(ttl.to_be_bytes());
        packet.extend((data.len() as u16).to_be_bytes());
        packet.extend(data);
    };
    let host = format!("lumora-{}", &me.station_uuid[..12]);
    let instance = format!("{host}.{}.{SERVICE}", me.mvr_group);
    let target = format!("{host}.local.");
    record(SERVICE, 12, &dns_name(&instance));
    let mut srv = vec![0; 4];
    srv.extend(me.listen_addr.port().to_be_bytes());
    srv.extend(dns_name(&target));
    record(&instance, 33, &srv);
    let mut txt = Vec::new();
    for item in [format!("StationName={}", me.station_name), format!("StationUUID={}", me.station_uuid),
                 format!("MVRGroup={}", me.mvr_group), "LumoraHeader=28".into()] {
        txt.push(item.len() as u8);
        txt.extend(item.as_bytes());
    }
    record(&instance, 16, &txt);
    record(&target, 1, &me.listen_addr.ip().octets());
    packet
}

fn read_name(data: &[u8], pos: &mut usize) -> Option<String> {
    let mut name = String::new();
    let mut at = *pos;
    let mut next = None;
    // mDNS commonly compresses a suffix by pointing back to an earlier label.
    for _ in 0..128 {
        let n = *data.get(at)? as usize;
        if n == 0 {
            *pos = next.unwrap_or(at + 1);
            return Some(name);
        }
        if n & 0xc0 == 0xc0 {
            let target = ((n & 63) << 8) | *data.get(at + 1)? as usize;
            if target >= at { return None; }
            next.get_or_insert(at + 2);
            at = target;
        } else {
            if n > 63 || name.len() + n + 1 > 254 { return None; }
            at += 1;
            name.push_str(std::str::from_utf8(data.get(at..at+n)?).ok()?);
            name.push('.');
            at += n;
        }
    }
    None
}

fn decode_dns(data: &[u8]) -> Option<(Vec<String>, Vec<(Peer, u32)>)> {
    use std::collections::BTreeMap;
    let u16_at = |i| Some(u16::from_be_bytes(data.get(i..i+2)?.try_into().ok()?));
    let questions = u16_at(4)? as usize;
    let records = u16_at(6)? as usize + u16_at(8)? as usize + u16_at(10)? as usize;
    if questions + records > 256 || data[2] & 0x78 != 0 { return None; }
    let mut pos = 12;
    let mut queries = Vec::new();
    for _ in 0..questions {
        let name = read_name(data, &mut pos)?;
        if data[2] & 0x80 == 0 && u16_at(pos+2)? & 0x7fff == 1 && matches!(u16_at(pos)?, 1|12|16|33|255) {
            queries.push(name);
        }
        pos += 4;
    }
    if data[2] & 0x80 == 0 { return Some((queries, vec![])); }
    let mut instances = Vec::new();
    let mut services = BTreeMap::new();
    let mut texts = BTreeMap::new();
    let mut addresses = BTreeMap::new();
    for _ in 0..records {
        let owner = read_name(data, &mut pos)?.to_ascii_lowercase();
        let kind = u16_at(pos)?;
        let class = u16_at(pos+2)? & 0x7fff;
        let ttl = u32::from_be_bytes(data.get(pos+4..pos+8)?.try_into().ok()?);
        let len = u16_at(pos+8)? as usize;
        pos += 10;
        let end = pos + len;
        let raw = data.get(pos..end)?;
        if class == 1 {
            match kind {
                12 if owner == SERVICE || owner.ends_with(&format!(".{SERVICE}")) => {
                    let name = read_name(data, &mut pos)?;
                    if pos != end { return None; }
                    instances.push((name, ttl));
                }
                33 if len >= 7 => {
                    let port = u16_at(pos+4)?;
                    pos += 6;
                    let target = read_name(data, &mut pos)?.to_ascii_lowercase();
                    if pos != end { return None; }
                    services.insert(owner, (port, target));
                }
                16 if owner.ends_with(SERVICE) => {
                    let mut values = BTreeMap::new();
                    while pos < end {
                        let n = data[pos] as usize;
                        pos += 1;
                        if pos+n > end { return None; }
                        if let Ok(s) = std::str::from_utf8(&data[pos..pos+n]) {
                            if let Some((key, value)) = s.split_once('=') {
                                values.insert(key.to_ascii_lowercase(), value);
                            }
                        }
                        pos += n;
                    }
                    texts.insert(owner, values);
                }
                1 if len == 4 => { addresses.insert(owner, Ipv4Addr::new(raw[0], raw[1], raw[2], raw[3])); }
                _ => (),
            }
        }
        pos = end;
    }
    let peers = instances.into_iter().filter_map(|(instance, ttl)| {
        let key = instance.to_ascii_lowercase();
        if !key.ends_with(SERVICE) { return None; }
        let (port, target) = services.get(&key)?;
        let ip = addresses.get(target)?;
        let txt = texts.get(&key)?;
        let group = instance[..instance.len()-SERVICE.len()].trim_end_matches('.').rsplit('.').next()?;
        Some((Peer {
            station_uuid: txt.get("stationuuid")?.to_ascii_lowercase(),
            station_name: txt.get("stationname")?.to_string(),
            mvr_group: txt.get("mvrgroup").copied().unwrap_or(group).into(),
            listen_addr: SocketAddrV4::new(*ip, *port),
            latest: None, joined: false,
            wire: if txt.get("lumoraheader") == Some(&"28") { Wire::Lumora } else { Wire::Mvr },
            expires: Some(Instant::now() + Duration::from_secs(ttl.min(300) as u64)),
        }, ttl))
    }).collect();
    Some((queries, peers))
}

impl Shared {
    fn browse(&self) -> io::Result<()> {
        let udp = crate::output::bind_udp_reuse(5353)?;
        udp.join_multicast_v4(&MDNS, &Ipv4Addr::UNSPECIFIED)?;
        udp.set_multicast_ttl_v4(255)?;
        udp.set_read_timeout(Some(Duration::from_millis(100)))?;
        let addr = (MDNS, 5353);
        let announce = announcement(&self.me, 120);
        let host = format!("lumora-{}", &self.me.station_uuid[..12]);
        let group = format!("{}.{SERVICE}", self.me.mvr_group);
        let names = [SERVICE.into(), group.clone(), format!("{host}.{group}"), format!("{host}.local.")];
        let mut buf = [0; 9000];
        let mut last = Instant::now();
        let mut check = last;
        while !self.stop.load(Relaxed) {
            if self.discover.swap(false, Relaxed) || last.elapsed().as_secs() >= 45 {
                udp.send_to(&query(), addr)?;
                udp.send_to(&announce, addr)?;
                last = Instant::now();
            }
            if check.elapsed().as_secs() >= 1 {
                let mut peers = self.peers.lock().unwrap();
                let count = peers.len();
                check = Instant::now();
                peers.retain(|p| p.expires.is_none_or(|t| t > check));
                if peers.len() != count { self.changed.store(true, Relaxed); }
            }
            let (n, from) = match udp.recv_from(&mut buf) {
                Ok((n, SocketAddr::V4(from))) => (n, from),
                Ok(_) => continue,
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted) => continue,
                Err(e) => return Err(e),
            };
            let Some((queries, peers)) = decode_dns(&buf[..n]) else { continue };
            if queries.iter().any(|q| names.iter().any(|name| q.eq_ignore_ascii_case(name))) {
                udp.send_to(&announce, addr)?;
            }
            for (p, ttl) in peers {
                if p.listen_addr.ip() != from.ip() || p.mvr_group != self.me.mvr_group { continue; }
                if ttl == 0 { self.forget(&p.station_uuid, *from.ip()); }
                else { let _ = self.remember(p); }
            }
        }
        udp.send_to(&announcement(&self.me, 0), addr)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mvr_xchange_framing_validates_28_byte_header_before_allocating() {
        let data = header(Wire::Lumora, FILE, 0x01020304);
        assert_eq!(data, [0x77,0x86,0x82,0, 0,0,0,1, 0,0,0,28, 0,0,0,1, 0,0,0,0, 0,0,0,0,1,2,3,4]);
        assert_eq!(parse_header(&data).unwrap(), (Wire::Lumora, FILE, 0x01020304));
        for (offset, value) in [(0, 0), (7, 2), (11, 24), (15, 2), (20, 1)] {
            let mut bad = data;
            bad[offset] = value;
            assert!(parse_header(&bad).is_err(), "invalid byte {offset}");
        }
        for wire in [Wire::Lumora, Wire::Mvr] {
            for (kind, limit) in [(JSON, MAX_JSON), (FILE, MAX_FILE)] {
                assert_eq!(parse_header(&header(wire, kind, limit)).unwrap(), (wire, kind, limit as usize));
                for bad in [0, limit + 1, u64::MAX] {
                    assert!(parse_header(&header(wire, kind, bad)).is_err());
                }
            }
        }
        let mut seq = header(Wire::Lumora, JSON, 9);
        seq[19] = 7;
        assert_eq!(parse_header(&seq).unwrap(), (Wire::Lumora, JSON, 9));
    }

    #[test]
    fn mvr_xchange_discovered_peer_uses_negotiated_framing_for_commit() {
        let mut station = Station::default();
        station.start("127.0.0.1:0".parse().unwrap()).unwrap();
        let receiver = TcpListener::bind("127.0.0.1:0").unwrap();
        receiver.set_nonblocking(true).unwrap();
        let SocketAddr::V4(addr) = receiver.local_addr().unwrap() else { unreachable!() };
        let uuid = new_uuid_v4();
        let state = &station.runtime.as_ref().unwrap().state;
        state.remember(Peer {
            station_uuid: uuid.clone(), station_name: "Receiver".into(), mvr_group: station.mvr_group.clone(),
            listen_addr: addr, latest: None, joined: false, wire: Wire::Lumora, expires: None,
        }).unwrap();
        station.publish(vec![1,2,3]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(4);
        let stop = AtomicBool::new(false);
        for (wire, kind) in [(Wire::Lumora, "MVR_JOIN"), (Wire::Mvr, "MVR_JOIN"), (Wire::Mvr, "MVR_COMMIT")] {
            let tcp = loop {
                if let Ok((tcp, _)) = receiver.accept() { break tcp; }
                assert!(Instant::now() < deadline, "missing {kind}");
                thread::sleep(Duration::from_millis(5));
            };
            timeouts(&tcp).unwrap();
            let (format, _, body) = receive(&tcp, false, &stop).unwrap();
            assert_eq!(format, wire);
            let msg: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(msg["Type"], kind);
            if wire == Wire::Lumora { continue; } // Standard-only receiver closes the first connection.
            let reply = json!({"Type":format!("{kind}_RET"), "OK":true, "StationName":"Receiver", "StationUUID":uuid});
            send_frame(&tcp, wire, JSON, reply.to_string().as_bytes(), &stop).unwrap();
        }
        loop {
            if let Some(event) = station.poll() {
                assert!(matches!(event, Ok(Event::Published(0))));
                break;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn mvr_xchange_standard_tcp_rejects_wrong_group_and_stops_with_partial_header() {
        let mut station = Station::default();
        station.start("127.0.0.1:0".parse().unwrap()).unwrap();
        let addr = station.listen_addr().unwrap();
        let active = AtomicBool::new(false);
        let sender = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut join = json!({"Type":"MVR_JOIN", "StationUUID":new_uuid_v4(), "StationName":"Other",
                             "ListenPort":sender.local_addr().unwrap().port(), "MVRGroup":"Wrong"});
        let request = |msg: &Value| {
            let mut tcp = TcpStream::connect(addr).unwrap();
            timeouts(&tcp).unwrap();
            let payload = msg.to_string();
            tcp.write_all(&header(Wire::Mvr, JSON, payload.len() as u64)).unwrap();
            // A routed peer may deliver the payload in a later TCP segment.
            thread::sleep(Duration::from_millis(25));
            tcp.write_all(payload.as_bytes()).unwrap();
            let (format, kind, body) = receive(&tcp, false, &active).unwrap();
            assert_eq!((format, kind), (Wire::Mvr, JSON));
            serde_json::from_slice::<Value>(&body).unwrap()
        };
        assert_eq!(request(&join)["OK"], false);
        let _ = station.poll();
        assert!(station.peers.is_empty());
        join["MVRGroup"] = json!(station.mvr_group);
        let reply = request(&join);
        assert_eq!(reply["Type"], "MVR_JOIN_RET");
        assert_eq!(reply["OK"], true);
        assert_eq!(reply["Commits"], json!([]));
        assert_eq!(request(&json!({"Type":"MVR_REQUEST", "FileUUID":new_uuid_v4()}))["OK"], false);
        let _ = station.poll();
        assert_eq!(station.peers.len(), 1);
        assert_eq!(request(&json!({"Type":"MVR_LEAVE","FromStationUUID":join["StationUUID"]}))["OK"], true);
        let _ = station.poll();
        assert!(station.peers.is_empty());

        let mut stalled = TcpStream::connect(addr).unwrap();
        stalled.write_all(&[0x77, 0x86]).unwrap();
        thread::sleep(Duration::from_millis(30));
        let start = Instant::now();
        drop(station);
        assert!(start.elapsed() < Duration::from_secs(2));
        assert!(TcpStream::connect(addr).is_err());
    }

    #[test]
    fn mvr_xchange_mdns_ptr_srv_txt_a_and_compressed_names() {
        let me = Peer {
            station_uuid: new_uuid_v4(), station_name: "Bàn đèn A".into(),
            mvr_group: "Sân khấu".into(), listen_addr: "192.0.2.55:6543".parse().unwrap(),
            latest: None, joined: false, wire: Wire::Lumora, expires: None,
        };
        let (q, peers) = decode_dns(&query()).unwrap();
        assert_eq!(q, [SERVICE]);
        assert!(peers.is_empty());
        let mut packet = announcement(&me, 120);
        for len in 0..packet.len() {
            assert!(decode_dns(&packet[..len]).is_none(), "truncation at {len}");
        }
        // Replace the SRV owner with a two-byte pointer to the PTR RDATA.
        let ptr = 12 + dns_name(SERVICE).len() + 10;
        let size = u16::from_be_bytes(packet[ptr-2..ptr].try_into().unwrap()) as usize;
        packet.splice(ptr+size..ptr+size*2, [0xc0, ptr as u8]);
        let (q, peers) = decode_dns(&packet).unwrap();
        assert!(q.is_empty());
        assert_eq!(peers.len(), 1);
        let (p, ttl) = &peers[0];
        assert_eq!(*ttl, 120);
        assert_eq!(p.station_name, me.station_name);
        assert_eq!(p.station_uuid, me.station_uuid);
        assert_eq!(p.mvr_group, me.mvr_group);
        assert_eq!(p.listen_addr, me.listen_addr);
        assert_eq!(p.wire, Wire::Lumora);
        assert_eq!(decode_dns(&announcement(&me, 0)).unwrap().1[0].1, 0);
        packet[12..14].copy_from_slice(&[0xc0, 12]);
        assert!(decode_dns(&packet).is_none());
    }
}
