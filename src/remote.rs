use serde::Deserialize;
use std::{
    collections::HashSet,
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream, UdpSocket},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "lowercase")]
pub enum Action {
    Go,
    Back,
    Release,
    Blackout,
    Master { value: f32 },
    Scene { id: u32 },
    Tap,
    Select { ids: Vec<u32> },
    Aim { x: f32, z: f32 },
    Pad { d_pan: f32, d_tilt: f32 },
    AutoSound,
}

#[derive(Clone, Debug)]
pub struct RemoteClient {
    pub ip: String,
    pub last_seen: Instant,
}

pub struct Remote {
    pub address: String,
    pub link: String,
    pub actions: Receiver<Action>,
    state: Arc<Mutex<Vec<u8>>>,
    token: Arc<Mutex<String>>,
    clients: Arc<Mutex<Vec<RemoteClient>>>,
    revoked: Arc<Mutex<HashSet<String>>>,
    running: Arc<AtomicBool>,
}

fn generate_token() -> Result<String, String> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|e| e.to_string())?;
    Ok(random.iter().map(|b| format!("{b:02x}")).collect())
}

impl Remote {
    pub fn start() -> Result<Self, String> {
        let token_str = generate_token()?;
        let listener =
            TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|e| e.to_string())?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let ip = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
            .and_then(|socket| {
                socket.connect(("192.0.2.1", 9))?;
                Ok(socket.local_addr()?.ip())
            })
            .unwrap_or(Ipv4Addr::LOCALHOST.into());
        let addr = format!("http://{ip}:{port}");
        let link = format!("{addr}/#{token_str}");
        let running = Arc::new(AtomicBool::new(true));
        let state = Arc::new(Mutex::new(b"{}".to_vec()));
        let token = Arc::new(Mutex::new(token_str));
        let clients = Arc::new(Mutex::new(Vec::<RemoteClient>::new()));
        let revoked = Arc::new(Mutex::new(HashSet::<String>::new()));
        let (tx, rx) = mpsc::sync_channel(64);

        let alive = running.clone();
        let data = state.clone();
        let tok = token.clone();
        let cl = clients.clone();
        let rev = revoked.clone();
        thread::spawn(move || {
            while alive.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut conn, peer)) => {
                        let _ = conn.set_read_timeout(Some(Duration::from_millis(400)));
                        let _ = conn.set_write_timeout(Some(Duration::from_millis(400)));
                        let peer_ip = peer.ip().to_string();
                        let _ = serve(&mut conn, &peer_ip, &tok, &data, &cl, &rev, &tx);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(30));
                    }
                    Err(_) => break,
                }
            }
        });

        Ok(Self {
            address: addr,
            link,
            actions: rx,
            state,
            token,
            clients,
            revoked,
            running,
        })
    }

    pub fn publish(&self, data: Vec<u8>) {
        if let Ok(mut state) = self.state.lock() {
            *state = data;
        }
    }

    /// Returns `(ip, seconds_ago)` for connected clients seen within the last 60 seconds.
    pub fn clients(&self) -> Vec<(String, f32)> {
        let Ok(mut list) = self.clients.lock() else {
            return Vec::new();
        };
        let now = Instant::now();
        list.retain(|c| now.saturating_duration_since(c.last_seen) <= Duration::from_secs(60));
        let mut out: Vec<(String, f32)> = list
            .iter()
            .map(|c| (c.ip.clone(), now.saturating_duration_since(c.last_seen).as_secs_f32()))
            .collect();
        out.sort_by(|a, b| a.1.total_cmp(&b.1));
        out
    }

    /// Rotates the pairing bearer token, updates `self.link`, and clears active/revoked clients.
    pub fn rotate_token(&mut self) {
        if let Ok(new_tok) = generate_token() {
            if let Ok(mut tok) = self.token.lock() {
                *tok = new_tok.clone();
            }
            if let Ok(mut list) = self.clients.lock() {
                list.clear();
            }
            if let Ok(mut rev) = self.revoked.lock() {
                rev.clear();
            }
            self.link = format!("{}/#{new_tok}", self.address);
        }
    }

    /// Revokes access for a specific client IP until the token is rotated or server restarted.
    pub fn revoke_client(&self, ip: &str) {
        if let Ok(mut rev) = self.revoked.lock() {
            rev.insert(ip.to_owned());
        }
        if let Ok(mut list) = self.clients.lock() {
            list.retain(|c| c.ip != ip);
        }
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
    }
}

fn respond(stream: &mut TcpStream, status: &str, mime: &str, body: &[u8]) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)
}

fn touch_client(clients: &Mutex<Vec<RemoteClient>>, ip: &str) {
    if let Ok(mut list) = clients.lock() {
        let now = Instant::now();
        list.retain(|c| now.saturating_duration_since(c.last_seen) <= Duration::from_secs(120));
        if let Some(existing) = list.iter_mut().find(|c| c.ip == ip) {
            existing.last_seen = now;
        } else if list.len() < 64 {
            list.push(RemoteClient {
                ip: ip.to_owned(),
                last_seen: now,
            });
        }
    }
}

fn serve(
    stream: &mut TcpStream,
    peer_ip: &str,
    token_lock: &Mutex<String>,
    state: &Mutex<Vec<u8>>,
    clients: &Mutex<Vec<RemoteClient>>,
    revoked: &Mutex<HashSet<String>>,
    tx: &SyncSender<Action>,
) -> std::io::Result<()> {
    let mut buf = Vec::with_capacity(2048);
    let mut part = [0u8; 1024];
    let end = loop {
        let n = stream.read(&mut part)?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&part[..n]);
        if buf.len() > 8192 {
            return respond(stream, "413 Content Too Large", "text/plain", b"Too large");
        }
        if let Some(i) = buf.windows(4).position(|s| s == b"\r\n\r\n") {
            break i + 4;
        }
    };
    let head = String::from_utf8_lossy(&buf[..end]);
    let mut lines = head.lines();
    let mut route = lines.next().unwrap_or("").split_whitespace();
    let method = route.next().unwrap_or("").to_owned();
    let path = route.next().unwrap_or("").to_owned();

    if method == "GET" && path == "/" {
        return respond(
            stream,
            "200 OK",
            "text/html; charset=utf-8",
            include_bytes!("remote.html"),
        );
    }

    let token = token_lock.lock().map(|t| t.clone()).unwrap_or_default();
    let mut authenticated = false;
    let mut size = 0usize;
    for line in lines {
        if let Some((key, value)) = line.split_once(':') {
            if key.eq_ignore_ascii_case("authorization") {
                if let Some(key) = value.trim().strip_prefix("Bearer ") {
                    authenticated = key.len() == token.len()
                        && key
                            .bytes()
                            .zip(token.bytes())
                            .fold(0u8, |a, (b, c)| a | (b ^ c))
                            == 0;
                }
            }
            if key.eq_ignore_ascii_case("content-length") {
                size = value.trim().parse::<usize>().unwrap_or(usize::MAX);
            }
        }
    }
    if !authenticated {
        return respond(
            stream,
            "401 Unauthorized",
            "text/plain",
            b"Open the link from the desk.",
        );
    }
    if revoked
        .lock()
        .map(|r| r.contains(peer_ip))
        .unwrap_or(false)
    {
        return respond(
            stream,
            "401 Unauthorized",
            "text/plain",
            b"Client revoked. Re-scan QR from desk.",
        );
    }

    touch_client(clients, peer_ip);

    if method == "GET" && path == "/state" {
        let data = state.lock().map(|s| s.clone()).unwrap_or_default();
        return respond(stream, "200 OK", "application/json", &data);
    }
    if method != "POST" || path != "/action" {
        return respond(stream, "404 Not Found", "text/plain", b"Unknown route");
    }
    if size > 1024 {
        return respond(stream, "413 Content Too Large", "text/plain", b"Too large");
    }
    while buf.len() < end + size {
        let n = stream.read(&mut part)?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&part[..n]);
    }
    let Ok(action) = serde_json::from_slice::<Action>(&buf[end..end + size]) else {
        return respond(stream, "400 Bad Request", "text/plain", b"Invalid command");
    };
    match &action {
        Action::Master { value } if !(0.0..=1.0).contains(value) => {
            return respond(stream, "400 Bad Request", "text/plain", b"Invalid master");
        }
        Action::Aim { x, z } if !x.is_finite() || !z.is_finite() => {
            return respond(stream, "400 Bad Request", "text/plain", b"Invalid aim");
        }
        Action::Pad { d_pan, d_tilt } if !d_pan.is_finite() || !d_tilt.is_finite() => {
            return respond(stream, "400 Bad Request", "text/plain", b"Invalid pad");
        }
        _ => {}
    }
    if tx.try_send(action).is_err() {
        return respond(stream, "503 Busy", "text/plain", b"Desk is busy");
    }
    respond(stream, "200 OK", "application/json", b"{}")
}
