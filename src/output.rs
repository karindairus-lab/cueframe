use crate::model::*;
use std::{
    collections::BTreeMap,
    io,
    net::{Ipv4Addr, UdpSocket},
    sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU64, Ordering}},
    thread,
    time::{Duration, Instant},
};

pub type Frames = BTreeMap<u16, [u8; 512]>;

#[cfg(target_os = "macos")]
extern "C" {
    fn cf_open_serial(path: *const std::ffi::c_char) -> std::ffi::c_int;
    fn cf_write_serial(fd: std::ffi::c_int, data: *const u8, len: usize) -> std::ffi::c_int;
    fn cf_close_serial(fd: std::ffi::c_int);
}

pub fn frames(show: &Show, looks: &Looks, beats: f32) -> Frames {
    let mut frames = Frames::new();
    for f in &show.fixtures {
        let p = looks.get(&f.id).copied().unwrap_or(f.home);
        let profile = &show.profiles[f.profile];
        let buf = frames.entry(f.universe).or_insert([0; 512]);
        let dimmer = profile.channels.iter().any(|s| s == "dimmer");
        let scale = if dimmer { 1. } else { p.dim };
        let pan = normalized_axis(if f.invert_pan { -p.pan } else { p.pan }, profile.pan);
        let tilt = normalized_axis(if f.invert_tilt { -p.tilt } else { p.tilt }, profile.tilt);
        let cells = profile.channels.iter().filter(|c| *c == "red").count();
        let mut cell = 0usize;
        for (i, attr) in profile.channels.iter().enumerate() {
            if i + f.address as usize > 512 { break; }
            let mut rgb = p.rgb;
            if cells > 1 && (12..=15).contains(&p.fx) {
                let n = if attr == "red" { cell } else { cell.saturating_sub(1) };
                rgb = show.pixels.sample(p.fx - 12, (n as f32 + 0.5) / cells as f32, f.pos.z / show.stage.depth + 0.5, beats);
            }
            let value = match attr.as_str() {
                "dimmer" => (p.dim * 255.).round() as u8,
                "red" => { cell += 1; (rgb[0] as f32 * scale).round() as u8 }
                "green" => (rgb[1] as f32 * scale).round() as u8,
                "blue" => (rgb[2] as f32 * scale).round() as u8,
                "white" => (p.white as f32 * scale).round() as u8,
                "amber" => (p.amber as f32 * scale).round() as u8,
                "uv" => (p.uv as f32 * scale).round() as u8,
                "cyan" => 255 - (rgb[0] as f32 * scale).round() as u8,
                "magenta" => 255 - (rgb[1] as f32 * scale).round() as u8,
                "yellow" => 255 - (rgb[2] as f32 * scale).round() as u8,
                "colorWheel" if !profile.wheel.is_empty() => {
                    let home = profile.defaults.get(i).copied().unwrap_or(0);
                    if rgb == profile.wheel_color(home) {
                        home
                    } else {
                        profile.wheel.iter().min_by_key(|(_, swatch)| rgb.iter().zip(swatch).map(|(a, b)| (*a as i32 - *b as i32).pow(2)).sum::<i32>()).unwrap().0
                    }
                }
                "pan" => (pan >> 8) as u8,
                "panFine" => pan as u8,
                "tilt" => (tilt >> 8) as u8,
                "tiltFine" => tilt as u8,
                "zoom" => (p.zoom * 255.) as u8,
                "strobe" => (p.strobe * 255.) as u8,
                "gobo" => p.gobo,
                "prism" => p.prism,
                "goboRotation" => p.gobo_rot,
                "prismRotation" => p.prism_rot,
                "focus" => p.focus,
                "frost" => p.frost,
                "output" => (p.dim * 255.).round() as u8,
                "arm" => if p.dim > 0.004 { 255 } else { 0 },
                "laserMode" => if p.dim > 0.004 { 200 } else { 0 },
                _ => profile.defaults.get(i).copied().unwrap_or(0),
            };
            buf[f.address as usize - 1 + i] = f.channels.get(&i).copied().unwrap_or(value);
        }
    }
    frames
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol { ArtNet, Sacn, UsbDmxPro }
impl Protocol {
    pub fn name(self) -> &'static str {
        match self {
            Self::ArtNet => "Art-Net",
            Self::Sacn => "sACN",
            Self::UsbDmxPro => "USB DMX Pro",
        }
    }
}

pub fn packet(protocol: Protocol, universe: u16, seq: u8, cid: &[u8; 16], priority: u8, end: bool, data: &[u8; 512]) -> io::Result<Vec<u8>> {
    if protocol == Protocol::UsbDmxPro {
        return Ok(usb_pro_packet(data));
    }
    if universe == 0 || universe > if protocol == Protocol::ArtNet { 32768 } else { 63999 } {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Universe outside the protocol range"));
    }
    match protocol {
        Protocol::ArtNet => {
            let mut p = vec![0; 530];
            p[..8].copy_from_slice(b"Art-Net\0");
            p[8..10].copy_from_slice(&0x5000u16.to_le_bytes());
            p[10..12].copy_from_slice(&14u16.to_be_bytes());
            p[12] = seq.max(1);
            p[14..16].copy_from_slice(&(universe - 1).to_le_bytes());
            p[16..18].copy_from_slice(&512u16.to_be_bytes());
            p[18..].copy_from_slice(data);
            Ok(p)
        }
        Protocol::Sacn => {
            let mut p = vec![0; 638];
            p[1] = 16;
            p[4..16].copy_from_slice(b"ASC-E1.17\0\0\0");
            for offset in [16, 38, 115] {
                p[offset..offset + 2].copy_from_slice(&(0x7000 | (638 - offset as u16)).to_be_bytes());
            }
            p[21] = 4;
            p[22..38].copy_from_slice(cid);
            p[43] = 2;
            p[44..50].copy_from_slice(b"Lumora");
            p[108] = priority.min(200);
            p[111] = seq;
            p[112] = if end { 0x40 } else { 0 };
            p[113..115].copy_from_slice(&universe.to_be_bytes());
            p[117] = 2;
            p[118] = 0xa1;
            p[122] = 1;
            p[123..125].copy_from_slice(&513u16.to_be_bytes());
            p[126..].copy_from_slice(data);
            Ok(p)
        }
        Protocol::UsbDmxPro => Ok(usb_pro_packet(data)),
    }
}

/// Enttec DMX USB Pro frame (518 bytes): 0x7E, label 6 (Send DMX), length 513, start code 0, 512 slots, 0xE7.
pub fn usb_pro_packet(data: &[u8; 512]) -> Vec<u8> {
    let mut out = Vec::with_capacity(518);
    out.push(0x7E);
    out.push(6);
    out.push(0x01); // 513 & 0xFF
    out.push(0x02); // 513 >> 8
    out.push(0x00); // DMX start code
    out.extend_from_slice(data);
    out.push(0xE7);
    out
}

pub fn usb_serial_ports() -> Vec<String> {
    let mut ports = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/dev") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let ok = if cfg!(target_os = "macos") {
                name.starts_with("cu.usbserial") || name.starts_with("cu.usbmodem")
            } else {
                name.starts_with("ttyUSB") || name.starts_with("ttyACM")
            };
            if ok {
                ports.push(format!("/dev/{name}"));
            }
        }
    }
    ports.sort();
    ports
}

pub fn artpoll_packet() -> [u8; 14] {
    let mut p = [0u8; 14];
    p[..8].copy_from_slice(b"Art-Net\0");
    p[8..10].copy_from_slice(&0x2000u16.to_le_bytes()); // OpPoll
    p[10..12].copy_from_slice(&14u16.to_be_bytes()); // ProtVer 14
    p[12] = 0x02; // Send ArtPollReply whenever node conditions change
    p[13] = 0x00;
    p
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtNetNode {
    pub ip: String,
    pub short_name: String,
    pub long_name: String,
    pub universes: Vec<u16>,
}

pub fn parse_artpoll_reply(ip: Ipv4Addr, buf: &[u8]) -> Option<ArtNetNode> {
    if buf.len() < 194 || &buf[..8] != b"Art-Net\0" { return None; }
    if u16::from_le_bytes([buf[8], buf[9]]) != 0x2100 { return None; } // OpPollReply
    let text = |slice: &[u8]| -> String {
        let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
        String::from_utf8_lossy(&slice[..end]).trim().to_owned()
    };
    let short_name = text(&buf[26..44]);
    let long_name = text(&buf[44..108]);
    let net_switch = u16::from(buf[18] & 0x7F);
    let sub_switch = u16::from(buf[19] & 0x0F);
    let num_ports = u16::from_be_bytes([buf[172], buf[173]]).min(4) as usize;
    let mut universes = Vec::new();
    for i in 0..num_ports {
        let port_type = buf[174 + i];
        // Bit 7: can output from Art-Net (or bit 6 input); include active output ports
        if port_type & 0x80 != 0 || port_type == 0 {
            let swout = u16::from(buf[190 + i] & 0x0F);
            let u = (net_switch << 8) | (sub_switch << 4) | swout;
            universes.push(u + 1);
        }
    }
    Some(ArtNetNode {
        ip: ip.to_string(),
        short_name: if short_name.is_empty() { "Art-Net Node".into() } else { short_name },
        long_name,
        universes,
    })
}

pub fn discover_artnet() -> Vec<ArtNetNode> {
    let Ok(socket) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else { return vec![] };
    let _ = socket.set_broadcast(true);
    let _ = socket.set_read_timeout(Some(Duration::from_millis(80)));
    let poll = artpoll_packet();
    let _ = socket.send_to(&poll, (Ipv4Addr::BROADCAST, 6454));
    let _ = socket.send_to(&poll, (Ipv4Addr::LOCALHOST, 6454));
    let deadline = Instant::now() + Duration::from_millis(320);
    let mut nodes: Vec<ArtNetNode> = Vec::new();
    let mut buf = [0u8; 512];
    while Instant::now() < deadline {
        match socket.recv_from(&mut buf) {
            Ok((n, std::net::SocketAddr::V4(addr))) => {
                if let Some(node) = parse_artpoll_reply(*addr.ip(), &buf[..n]) {
                    if !nodes.iter().any(|existing| existing.ip == node.ip) {
                        nodes.push(node);
                    }
                }
            }
            Ok(_) => {}
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
            Err(_) => break,
        }
    }
    nodes
}

/// A frame older than this means the UI has stopped ticking (a blocking dialog, a hang): the sender
/// then zeroes the pyro/laser channels instead of repeating a burst that is no longer being timed.
pub const STALE: Duration = Duration::from_millis(200);
/// What the UI last handed the sender: the frame, the pyro/laser slots, and when.
struct Latest { frames: Frames, hazard: Vec<(u16, usize)>, at: Instant }
impl Latest {
    /// The frame to send now: as given, or with hazard slots zeroed once it is stale.
    fn current(&self) -> Frames {
        let mut data = self.frames.clone();
        if self.at.elapsed() > STALE {
            for &(u, c) in &self.hazard { if let Some(b) = data.get_mut(&u) { if c < 512 { b[c] = 0; } } }
        }
        data
    }
}
struct Sender {
    frames: Arc<Mutex<Latest>>,
    running: Arc<AtomicBool>,
    count: Arc<AtomicU64>,
    thread: thread::JoinHandle<io::Result<()>>,
}

pub struct Output {
    pub protocol: Protocol,
    pub dest: String,
    pub priority: u8,
    pub usb_port: String,
    pub usb_universe: u16,
    cid: [u8; 16],
    sender: Option<Sender>,
    pub sent: u64,
}

impl Default for Output {
    fn default() -> Self {
        let mut cid = [0; 16];
        if getrandom::fill(&mut cid).is_err() {
            cid = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos().to_be_bytes();
        }
        cid[6] = (cid[6] & 15) | 64;
        cid[8] = (cid[8] & 63) | 128;
        Self {
            protocol: Protocol::ArtNet,
            dest: "127.0.0.1".into(),
            priority: 100,
            usb_port: String::new(),
            usb_universe: 1,
            sender: None,
            cid,
            sent: 0,
        }
    }
}

impl Output {
    pub fn enabled(&self) -> bool { self.sender.is_some() }

    pub fn start(&mut self) -> io::Result<()> {
        if self.sender.is_some() { return Ok(()); }
        let protocol = self.protocol;
        let frames = Arc::new(Mutex::new(Latest { frames: Frames::new(), hazard: vec![], at: Instant::now() }));
        let running = Arc::new(AtomicBool::new(true));
        let count = Arc::new(AtomicU64::new(0));
        let (latest, run, packets) = (frames.clone(), running.clone(), count.clone());

        if protocol == Protocol::UsbDmxPro {
            let port_path = self.usb_port.trim().to_owned();
            if port_path.is_empty() {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "Select a USB-DMX serial port first"));
            }
            let usb_univ = self.usb_universe.max(1);
            #[cfg(target_os = "macos")]
            let fd = {
                let c_path = std::ffi::CString::new(port_path.clone()).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Invalid serial path"))?;
                let fd = unsafe { cf_open_serial(c_path.as_ptr()) };
                if fd < 0 {
                    return Err(io::Error::other(format!("Could not open {port_path}")));
                }
                fd
            };
            #[cfg(not(target_os = "macos"))]
            let _ = usb_univ;
            #[cfg(not(target_os = "macos"))]
            return Err(io::Error::new(io::ErrorKind::Unsupported, "USB DMX Pro serial output is currently supported on macOS"));

            #[cfg(target_os = "macos")]
            let thread = thread::Builder::new().name("usb dmx output".into()).spawn(move || {
                struct FdGuard(std::ffi::c_int);
                impl Drop for FdGuard { fn drop(&mut self) { unsafe { cf_close_serial(self.0); } } }
                let _guard = FdGuard(fd);
                let mut next = Instant::now();
                loop {
                    let live = run.load(Ordering::Acquire);
                    let empty = [0u8; 512];
                    let buf = if live {
                        let data = latest.lock().map_err(|_| io::Error::other("Lost the lighting frame"))?.current();
                        data.get(&usb_univ).copied().unwrap_or(empty)
                    } else {
                        empty
                    };
                    let pkt = usb_pro_packet(&buf);
                    let wrote = unsafe { cf_write_serial(fd, pkt.as_ptr(), pkt.len()) };
                    if wrote > 0 { packets.fetch_add(1, Ordering::Relaxed); }
                    if !live { return Ok(()); }
                    next += Duration::from_millis(25);
                    if let Some(delay) = next.checked_duration_since(Instant::now()) {
                        thread::park_timeout(delay);
                    } else {
                        next = Instant::now();
                    }
                }
            })?;
            #[cfg(target_os = "macos")]
            {
                self.sent = 0;
                self.sender = Some(Sender { frames, running, count, thread });
                return Ok(());
            }
        }

        let dest = if protocol == Protocol::Sacn && self.dest.trim().eq_ignore_ascii_case("multicast") {
            None
        } else {
            Some(self.dest.trim().parse::<Ipv4Addr>().map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Enter a valid IPv4 address"))?)
        };
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        socket.set_broadcast(true)?;
        socket.set_nonblocking(true)?;
        let cid = self.cid;
        let priority = self.priority;
        let thread = thread::Builder::new().name("lighting output".into()).spawn(move || {
            let mut sequence = BTreeMap::<u16, u8>::new();
            let mut send = |universe: u16, frame: &[u8; 512], end: bool| -> io::Result<()> {
                let seq = sequence.entry(universe).or_default();
                *seq = seq.wrapping_add(1);
                if protocol == Protocol::ArtNet && *seq == 0 { *seq = 1; }
                let data = packet(protocol, universe, *seq, &cid, priority, end, frame)?;
                let ip = dest.unwrap_or_else(|| Ipv4Addr::new(239, 255, (universe >> 8) as u8, universe as u8));
                socket.send_to(&data, (ip, if protocol == Protocol::Sacn { 5568 } else { 6454 }))?;
                packets.fetch_add(1, Ordering::Relaxed);
                Ok(())
            };
            let mut active = Vec::<u16>::new();
            let mut next = Instant::now();
            loop {
                let live = run.load(Ordering::Acquire);
                let data = if live {
                    latest.lock().map_err(|_| io::Error::other("Lost the lighting frame"))?.current()
                } else {
                    Frames::new()
                };
                for &universe in &active {
                    if !data.contains_key(&universe) {
                        // sACN receivers ignore the data of Stream_Terminated packets, so ordinary zero
                        // frames go first; only then is the stream terminated.
                        if protocol == Protocol::Sacn {
                            for _ in 0..3 { send(universe, &[0; 512], false)?; }
                            for _ in 0..3 { send(universe, &[0; 512], true)?; }
                        } else {
                            send(universe, &[0; 512], true)?;
                        }
                    }
                }
                if !live { return Ok(()); }
                for (&universe, frame) in &data { send(universe, frame, false)?; }
                active.clear();
                active.extend(data.keys().copied());
                next += Duration::from_millis(25);
                if let Some(delay) = next.checked_duration_since(Instant::now()) {
                    thread::park_timeout(delay);
                } else {
                    next = Instant::now();
                }
            }
        })?;
        self.sent = 0;
        self.sender = Some(Sender { frames, running, count, thread });
        Ok(())
    }

    /// Hands the sender the next frame and the pyro/laser slots it must cut if frames stop arriving.
    pub fn tick(&mut self, frames: &Frames, hazard: &[(u16, usize)]) -> io::Result<()> {
        let Some(s) = &self.sender else { return Ok(()) };
        if s.thread.is_finished() {
            let s = self.sender.take().unwrap();
            self.sent = s.count.load(Ordering::Relaxed);
            return s.thread.join().unwrap_or_else(|_| Err(io::Error::other("Lighting output stopped unexpectedly")));
        }
        self.sent = s.count.load(Ordering::Relaxed);
        let mut latest = s.frames.lock().map_err(|_| io::Error::other("Lost the lighting frame"))?;
        if latest.frames != *frames { latest.frames.clone_from(frames); }
        if latest.hazard != hazard { latest.hazard = hazard.to_vec(); }
        latest.at = Instant::now();
        Ok(())
    }

    pub fn stop(&mut self) {
        if let Some(s) = self.sender.take() {
            s.running.store(false, Ordering::Release);
            s.thread.thread().unpark();
            let _ = s.thread.join();
            self.sent = s.count.load(Ordering::Relaxed);
        }
    }
}
impl Drop for Output { fn drop(&mut self) { self.stop(); } }
