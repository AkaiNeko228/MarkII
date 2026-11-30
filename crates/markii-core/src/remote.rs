//! Access for the Mark II Android app over the local network.
//!
//! Off by default, and it only runs while the Mark II window is open (it lives in
//! the app process). A phone or headset pairs once with the 6-digit PIN shown in
//! Mark II and gets a random token; every request but hello needs that token.
//!
//!   GET  /v1/hello      -> {"app":"markii","v":1,"host":...,"deck":bool}  (no token)
//!   POST /v1/pair       {"pin":"123456","device":"Quest 3"} -> {"token":...}
//!   GET  /v1/snapshot   Authorization: Bearer <token> -> Snapshot JSON
//!   GET  /v1/deck       -> stream deck buttons (labels and icons only) + "editable"
//!   POST /v1/press      {"id":"play"} -> runs that button of deck.json
//!   GET  /v1/deck/full  -> the whole deck.json, actions included   (edit switch)
//!   POST /v1/deck       {deck.json} -> validated and saved          (edit switch)
//!   GET  /v1/screen     -> virtual monitor as [u32 len][JPEG] frames (monitor switch)
//!   POST /v1/input      {"t":"click","x":0.5,"y":0.5} -> mouse on that monitor (monitor switch)
//!
//! The deck is a second switch, off by default ("Permitir botões"). To press, the
//! app only names a button; what it does is defined on the PC in deck.json (see
//! deck.rs). Reading or changing the actions from the app is a third switch,
//! "Permitir editar os botões pelo app", also off by default.
//! Wrong PINs are limited: after 5 the PIN changes and pairing pauses for 30 s.

use crate::snapshot::Snapshot;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Headers + body; a full deck.json (40 buttons) fits with room to spare.
const MAX_REQUEST: usize = 64 * 1024;
const MAX_TOKENS: usize = 8;

type OnTokens = Box<dyn Fn(Vec<String>) + Send + Sync>;

#[derive(Default)]
struct Inner {
    pin: String,
    tokens: Vec<String>,
    snapshot: Option<Snapshot>,
    fails: u32,
    locked_until: Option<Instant>,
    port: u16,
    address: String,
    error: Option<String>,
    last_client: Option<(String, Instant)>,
    /// What each paired device reported about itself: (token, data, when).
    devices: Vec<(String, Device, Instant)>,
    /// Stream deck switch (Settings); off = /v1/press always refuses.
    deck_enabled: bool,
    /// "Permitir editar os botões pelo app"; only counts while the deck is on.
    deck_edit: bool,
    last_press: Option<Instant>,
    /// "Permitir monitor extra": the app shows the virtual monitor and its touches move the mouse.
    monitor: bool,
    /// Bumped to end the running screen stream (new viewer, switch off, server stop).
    screen_gen: u64,
}

/// What the phone / headset app reports about itself (sent with each refresh).
/// Every field is optional: the app sends what its platform lets it read.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Device {
    pub name: String,
    /// Battery, 0-100.
    pub battery: Option<f64>,
    pub charging: bool,
    pub battery_temp: Option<f64>,
    pub ram_used: Option<u64>,
    pub ram_total: Option<u64>,
    pub storage_free: Option<u64>,
    pub storage_total: Option<u64>,
    /// Wi-Fi signal in dBm and link speed in Mbit/s.
    pub wifi_rssi: Option<i32>,
    pub wifi_mbps: Option<i32>,
    /// Android thermal status: 0 none, 1 light, 2 moderate, 3 severe, 4 critical, 5 emergency, 6 shutdown.
    pub thermal: Option<i32>,
    pub cpu_temp: Option<f64>,
    pub uptime: Option<u64>,
}

impl Device {
    /// Keeps a report from the network sane before showing it.
    fn clean(mut self, fallback: &str) -> Self {
        self.name = self.name.chars().filter(|c| !c.is_control()).take(40).collect();
        if self.name.trim().is_empty() {
            self.name = fallback.to_string();
        }
        let fin = |v: Option<f64>, lo: f64, hi: f64| v.filter(|x| x.is_finite() && *x >= lo && *x <= hi);
        self.battery = fin(self.battery, 0.0, 100.0);
        self.battery_temp = fin(self.battery_temp, -40.0, 150.0);
        self.cpu_temp = fin(self.cpu_temp, -40.0, 150.0);
        self.thermal = self.thermal.filter(|t| (0..=6).contains(t));
        self.wifi_rssi = self.wifi_rssi.filter(|r| (-127..=0).contains(r));
        self
    }
}

/// How long a device report stays on screen after the app stops sending.
const DEVICE_TTL: Duration = Duration::from_secs(8);

pub struct Remote {
    inner: Arc<Mutex<Inner>>,
    stop: Mutex<Option<Arc<AtomicBool>>>,
    on_tokens: Mutex<Option<Arc<OnTokens>>>,
}

pub fn global() -> &'static Remote {
    static R: OnceLock<Remote> = OnceLock::new();
    R.get_or_init(|| Remote { inner: Arc::default(), stop: Mutex::new(None), on_tokens: Mutex::new(None) })
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::getrandom(&mut b).expect("system RNG");
    b
}

fn new_pin() -> String {
    let n = u32::from_le_bytes(random_bytes::<4>()) % 1_000_000;
    format!("{n:06}")
}

fn new_token() -> String {
    random_bytes::<24>().iter().map(|b| format!("{b:02x}")).collect()
}

/// Constant-time compare, so a token cannot be guessed byte by byte from timing.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// This PC's address on the local network (no packet is sent).
pub fn local_ip() -> Option<String> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:80").ok()?;
    Some(s.local_addr().ok()?.ip().to_string())
}

#[derive(Clone, Debug, Default)]
pub struct Info {
    pub running: bool,
    pub pin: String,
    pub address: String,
    pub paired: usize,
    pub error: Option<String>,
    /// Device that read data in the last few seconds.
    pub connected: Option<String>,
}

impl Remote {
    /// Starts listening (no-op when already running). `tokens` are the devices
    /// paired before; `on_tokens` is called to persist the list when it changes.
    pub fn start(&self, port: u16, tokens: Vec<String>, on_tokens: OnTokens) {
        if self.running() {
            return;
        }
        {
            let mut i = self.inner.lock().unwrap();
            i.pin = new_pin();
            i.tokens = tokens;
            i.port = port;
            i.address = format!("{}:{port}", local_ip().unwrap_or_else(|| "?".into()));
            i.fails = 0;
            i.error = None;
        }
        *self.on_tokens.lock().unwrap() = Some(Arc::new(on_tokens));
        // a listener that was just stopped may hold the port for a moment
        let mut bound = TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], port)));
        for _ in 0..10 {
            if bound.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
            bound = TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], port)));
        }
        let listener = match bound {
            Ok(l) => l,
            Err(e) => {
                crate::log::error(format!("rede local: não consegui abrir a porta {port}: {e}"));
                self.inner.lock().unwrap().error = Some(format!("porta {port}: {e}"));
                return;
            }
        };
        let _ = listener.set_nonblocking(true);
        crate::log::info(format!("rede local ligada em {}", self.inner.lock().unwrap().address));
        let stop = Arc::new(AtomicBool::new(false));
        *self.stop.lock().unwrap() = Some(stop.clone());
        let inner = self.inner.clone();
        let on = self.on_tokens.lock().unwrap().clone();
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((s, addr)) => {
                        let (inner, on) = (inner.clone(), on.clone());
                        std::thread::spawn(move || {
                            let _ = handle(s, addr, &inner, on.as_deref());
                        });
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(80)),
                }
            }
        });
    }

    pub fn stop(&self) {
        if let Some(s) = self.stop.lock().unwrap().take() {
            s.store(true, Ordering::SeqCst);
            crate::log::info("rede local desligada");
        }
        let mut i = self.inner.lock().unwrap();
        i.snapshot = None;
        i.pin.clear();
        i.devices.clear();
        i.screen_gen += 1;
    }

    /// Turns the extra monitor (screen stream + touch as mouse) on or off.
    pub fn set_monitor(&self, on: bool) {
        let mut i = self.inner.lock().unwrap();
        if i.monitor != on {
            crate::log::info(if on { "rede local: monitor extra ligado" } else { "rede local: monitor extra desligado" });
        }
        i.monitor = on;
        if !on {
            i.screen_gen += 1;
        }
    }

    pub fn running(&self) -> bool {
        self.stop.lock().unwrap().is_some()
    }

    pub fn publish(&self, s: Snapshot) {
        if self.running() {
            self.inner.lock().unwrap().snapshot = Some(s);
        }
    }

    /// Turns the stream deck buttons on or off (kept while the server restarts).
    pub fn set_deck(&self, on: bool) {
        let mut i = self.inner.lock().unwrap();
        if i.deck_enabled != on {
            crate::log::info(if on { "rede local: botões do stream deck ligados" } else { "rede local: botões do stream deck desligados" });
        }
        i.deck_enabled = on;
    }

    /// Lets paired apps read and change deck.json (actions included).
    pub fn set_deck_edit(&self, on: bool) {
        let mut i = self.inner.lock().unwrap();
        if i.deck_edit != on {
            crate::log::info(if on { "rede local: edição dos botões pelo app ligada" } else { "rede local: edição dos botões pelo app desligada" });
        }
        i.deck_edit = on;
    }

    /// Forgets every paired device.
    pub fn unpair_all(&self) {
        {
            let mut i = self.inner.lock().unwrap();
            i.tokens.clear();
            i.devices.clear();
        }
        crate::log::info("rede local: todos os aparelhos foram desconectados");
        if let Some(f) = self.on_tokens.lock().unwrap().as_ref() {
            f(Vec::new());
        }
    }

    /// Devices that reported in the last few seconds (phones, headsets).
    pub fn devices(&self) -> Vec<Device> {
        let i = self.inner.lock().unwrap();
        i.devices.iter().filter(|(_, _, t)| t.elapsed() < DEVICE_TTL).map(|(_, d, _)| d.clone()).collect()
    }

    pub fn info(&self) -> Info {
        let i = self.inner.lock().unwrap();
        Info {
            running: self.running(),
            pin: i.pin.clone(),
            address: i.address.clone(),
            paired: i.tokens.len(),
            error: i.error.clone(),
            connected: i.last_client.as_ref().filter(|(_, t)| t.elapsed() < Duration::from_secs(5)).map(|(n, _)| n.clone()),
        }
    }
}

#[derive(Deserialize)]
struct PairReq {
    pin: String,
    #[serde(default)]
    device: String,
}

fn respond(s: &mut TcpStream, code: u16, body: &str) -> std::io::Result<()> {
    let reason = match code {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        _ => "Error",
    };
    let msg = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(msg.as_bytes())
}

fn handle(mut s: TcpStream, addr: SocketAddr, inner: &Mutex<Inner>, on_tokens: Option<&OnTokens>) -> std::io::Result<()> {
    // local network only
    let local = match addr.ip() {
        std::net::IpAddr::V4(ip) => ip.is_private() || ip.is_loopback() || ip.is_link_local(),
        std::net::IpAddr::V6(ip) => ip.is_loopback(),
    };
    if !local {
        crate::log::warn(format!("rede local: recusado {} (fora da rede local)", addr.ip()));
        return respond(&mut s, 403, r#"{"error":"somente rede local"}"#);
    }
    s.set_read_timeout(Some(Duration::from_secs(3)))?;
    s.set_write_timeout(Some(Duration::from_secs(3)))?;
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    // read headers (+ a small body)
    let (head_end, body_len) = loop {
        let n = s.read(&mut chunk)?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.len() > MAX_REQUEST {
            return respond(&mut s, 400, r#"{"error":"grande demais"}"#);
        }
        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..p]).to_string();
            let len = head
                .lines()
                .find_map(|l| l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case("content-length")).map(|(_, v)| v.trim().parse::<usize>().unwrap_or(0)))
                .unwrap_or(0);
            if len > MAX_REQUEST {
                return respond(&mut s, 400, r#"{"error":"grande demais"}"#);
            }
            // some clients wait for this before sending the body
            if len > 0 && head.to_ascii_lowercase().contains("expect: 100-continue") {
                s.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
            }
            break (p + 4, len);
        }
    };
    while buf.len() < head_end + body_len {
        let n = s.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let body = String::from_utf8_lossy(&buf[head_end..(head_end + body_len).min(buf.len())]).to_string();
    let mut first = head.lines().next().unwrap_or("").split_whitespace();
    let (method, path) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
    let bearer = head.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim().eq_ignore_ascii_case("authorization").then(|| v.trim().strip_prefix("Bearer ").unwrap_or("").trim().to_string())
    });

    match (method, path) {
        ("GET", "/v1/hello") => {
            let i = inner.lock().unwrap();
            let host = i.snapshot.as_ref().map(|x| x.host.clone()).unwrap_or_default();
            let (deck, edit, monitor) = (i.deck_enabled, i.deck_enabled && i.deck_edit, i.monitor);
            drop(i);
            respond(&mut s, 200, &serde_json::json!({"app": "markii", "v": 1, "host": host, "deck": deck, "deck_edit": edit, "monitor": monitor}).to_string())
        }
        ("GET", "/v1/screen") | ("POST", "/v1/input") => {
            let mut i = inner.lock().unwrap();
            let known = bearer.as_deref().is_some_and(|b| !b.is_empty() && i.tokens.iter().any(|t| same(t, b)));
            if !known {
                crate::log::warn(format!("rede local: monitor extra sem pareamento válido de {}", addr.ip()));
                return respond(&mut s, 401, r#"{"error":"não pareado"}"#);
            }
            if !i.monitor {
                return respond(&mut s, 403, r#"{"error":"monitor extra desligado no Mark II do PC"}"#);
            }
            if method == "POST" {
                drop(i);
                let Ok(e) = serde_json::from_str::<crate::screen::Input>(&body) else {
                    return respond(&mut s, 400, r#"{"error":"toque inválido"}"#);
                };
                let Some(m) = crate::screen::find() else {
                    return respond(&mut s, 404, r#"{"error":"tela virtual não encontrada"}"#);
                };
                return match crate::screen::input(&m, &e) {
                    Ok(()) => respond(&mut s, 200, r#"{"ok":true}"#),
                    Err(e) => respond(&mut s, 500, &serde_json::json!({"error": e}).to_string()),
                };
            }
            // one viewer at a time: a new stream ends the previous one
            i.screen_gen += 1;
            let gen = i.screen_gen;
            let device = i.last_client.as_ref().map(|(n, _)| n.clone()).unwrap_or_else(|| addr.ip().to_string());
            drop(i);
            // the virtual monitor exists only while someone watches it
            let mut m = match crate::screen::acquire() {
                Ok(m) => m,
                Err(msg) => return respond(&mut s, 404, &serde_json::json!({"error": msg}).to_string()),
            };
            let r = stream_screen(s, &mut m, gen, inner, &device);
            crate::screen::release();
            r
        }
        ("GET", "/v1/deck/full") | ("POST", "/v1/deck") => {
            let i = inner.lock().unwrap();
            let known = bearer.as_deref().is_some_and(|b| !b.is_empty() && i.tokens.iter().any(|t| same(t, b)));
            if !known {
                crate::log::warn(format!("rede local: edição do deck sem pareamento válido de {}", addr.ip()));
                return respond(&mut s, 401, r#"{"error":"não pareado"}"#);
            }
            if !(i.deck_enabled && i.deck_edit) {
                return respond(&mut s, 403, r#"{"error":"edição pelo app desligada no Mark II do PC"}"#);
            }
            let device = i.last_client.as_ref().map(|(n, _)| n.clone()).unwrap_or_else(|| addr.ip().to_string());
            drop(i);
            if method == "GET" {
                let d = crate::deck::load();
                return respond(&mut s, 200, &serde_json::to_string(&d).unwrap_or_else(|_| "{}".into()));
            }
            let d = match serde_json::from_str::<crate::deck::Deck>(&body) {
                Ok(d) => d,
                Err(e) => return respond(&mut s, 400, &serde_json::json!({"error": format!("deck inválido: {e}")}).to_string()),
            };
            match crate::deck::save(d) {
                Ok(d) => {
                    crate::log::info(format!("stream deck: {} botões salvos pelo app ({device})", d.buttons.len()));
                    respond(&mut s, 200, &serde_json::to_string(&d).unwrap_or_else(|_| "{}".into()))
                }
                Err(e) => respond(&mut s, 400, &serde_json::json!({"error": e}).to_string()),
            }
        }
        ("GET", "/v1/deck") | ("POST", "/v1/press") => {
            let mut i = inner.lock().unwrap();
            let known = bearer.as_deref().is_some_and(|b| !b.is_empty() && i.tokens.iter().any(|t| same(t, b)));
            if !known {
                crate::log::warn(format!("rede local: stream deck sem pareamento válido de {}", addr.ip()));
                return respond(&mut s, 401, r#"{"error":"não pareado"}"#);
            }
            let device = i.last_client.as_ref().map(|(n, _)| n.clone()).unwrap_or_else(|| addr.ip().to_string());
            if !i.deck_enabled {
                drop(i);
                return if method == "GET" {
                    respond(&mut s, 200, r#"{"enabled":false,"columns":5,"buttons":[]}"#)
                } else {
                    respond(&mut s, 403, r#"{"error":"botões desligados no Mark II do PC"}"#)
                };
            }
            if method == "GET" {
                let editable = i.deck_edit;
                drop(i);
                let mut v = crate::deck::public_json(&crate::deck::load());
                v["enabled"] = serde_json::Value::Bool(true);
                v["editable"] = serde_json::Value::Bool(editable);
                return respond(&mut s, 200, &v.to_string());
            }
            // a stuck finger or a flood cannot fire more than ~12 presses a second
            if i.last_press.is_some_and(|t| t.elapsed() < Duration::from_millis(80)) {
                return respond(&mut s, 429, r#"{"error":"devagar"}"#);
            }
            i.last_press = Some(Instant::now());
            drop(i);
            let id = serde_json::from_str::<serde_json::Value>(&body).ok().and_then(|v| v["id"].as_str().map(str::to_string)).unwrap_or_default();
            let Some(button) = crate::deck::load().buttons.into_iter().find(|b| b.id == id) else {
                return respond(&mut s, 404, r#"{"error":"botão não existe no PC"}"#);
            };
            crate::log::info(format!("stream deck: {} ({device})", button.label));
            crate::deck::run(button.action);
            respond(&mut s, 200, r#"{"ok":true}"#)
        }
        ("POST", "/v1/pair") => {
            let Ok(req) = serde_json::from_str::<PairReq>(&body) else {
                return respond(&mut s, 400, r#"{"error":"pedido inválido"}"#);
            };
            let mut i = inner.lock().unwrap();
            if i.locked_until.is_some_and(|t| Instant::now() < t) {
                return respond(&mut s, 429, r#"{"error":"muitas tentativas, aguarde 30 s"}"#);
            }
            if i.pin.is_empty() || !same(req.pin.trim(), &i.pin) {
                i.fails += 1;
                if i.fails >= 5 {
                    i.fails = 0;
                    i.pin = new_pin();
                    i.locked_until = Some(Instant::now() + Duration::from_secs(30));
                    crate::log::warn(format!("rede local: 5 PINs errados de {}; PIN trocado e pausa de 30 s", addr.ip()));
                } else {
                    crate::log::warn(format!("rede local: PIN errado de {}", addr.ip()));
                }
                return respond(&mut s, 401, r#"{"error":"PIN incorreto"}"#);
            }
            let token = new_token();
            i.tokens.push(token.clone());
            while i.tokens.len() > MAX_TOKENS {
                i.tokens.remove(0);
            }
            i.fails = 0;
            i.pin = new_pin(); // one PIN, one device
            let device: String = req.device.chars().filter(|c| !c.is_control()).take(40).collect();
            i.last_client = Some((if device.is_empty() { addr.ip().to_string() } else { device }, Instant::now()));
            let list = i.tokens.clone();
            crate::log::info(format!("rede local: pareado {} ({})", i.last_client.as_ref().map(|c| c.0.as_str()).unwrap_or("?"), addr.ip()));
            drop(i);
            if let Some(f) = on_tokens {
                f(list);
            }
            respond(&mut s, 200, &serde_json::json!({"token": token}).to_string())
        }
        // GET: read the PC. POST: same, and the body tells the PC about the device itself.
        ("GET", "/v1/snapshot") | ("POST", "/v1/snapshot") => {
            let mut i = inner.lock().unwrap();
            let token = bearer.as_deref().and_then(|b| (!b.is_empty()).then(|| i.tokens.iter().find(|t| same(t, b)).cloned()).flatten());
            let Some(token) = token else {
                crate::log::warn(format!("rede local: pedido sem pareamento válido de {}", addr.ip()));
                return respond(&mut s, 401, r#"{"error":"não pareado"}"#);
            };
            let mut name = i.last_client.as_ref().map(|(n, _)| n.clone()).unwrap_or_else(|| addr.ip().to_string());
            if method == "POST" {
                if let Ok(d) = serde_json::from_str::<Device>(&body) {
                    let d = d.clean(&addr.ip().to_string());
                    name = d.name.clone();
                    let known = i.devices.iter().any(|(t, _, at)| t == &token && at.elapsed() < DEVICE_TTL);
                    if !known {
                        crate::log::info(format!(
                            "rede local: {} conectado ({}) · bateria {}",
                            d.name,
                            addr.ip(),
                            d.battery.map_or("?".into(), |b| format!("{b:.0}%"))
                        ));
                    }
                    i.devices.retain(|(t, _, at)| t != &token && at.elapsed() < DEVICE_TTL);
                    i.devices.push((token, d, Instant::now()));
                }
            }
            i.last_client = Some((name, Instant::now()));
            let body = i.snapshot.as_ref().map(|x| serde_json::to_string(x).unwrap_or_default()).unwrap_or_else(|| "{}".into());
            drop(i);
            respond(&mut s, 200, &body)
        }
        _ => respond(&mut s, 404, r#"{"error":"não encontrado"}"#),
    }
}

/// Sends the virtual monitor as a stream of frames: [u32 big-endian length][JPEG],
/// about 14 per second while the screen changes, one every 2 s while it does not.
fn stream_screen(mut s: TcpStream, m: &mut crate::screen::Monitor, gen: u64, inner: &Mutex<Inner>, device: &str) -> std::io::Result<()> {
    const FRAME: Duration = Duration::from_millis(70);
    const IDLE: Duration = Duration::from_secs(2);
    s.set_nonblocking(false)?;
    s.set_write_timeout(Some(Duration::from_secs(5)))?;
    let _ = s.set_nodelay(true);
    s.write_all(
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nCache-Control: no-store\r\nConnection: close\r\nX-Width: {}\r\nX-Height: {}\r\n\r\n",
            m.w, m.h
        )
        .as_bytes(),
    )?;
    crate::log::info(format!("monitor extra: transmitindo {} ({}x{}) para {device}", m.device, m.w, m.h));
    let mut cap = crate::screen::Capture::new();
    let mut last_fp = 0u64;
    let mut sent_at: Option<Instant> = None;
    let mut found_at = Instant::now();
    let mut warned = false;
    let result = loop {
        {
            let i = inner.lock().unwrap();
            if i.screen_gen != gen || !i.monitor {
                break Ok(());
            }
        }
        let t0 = Instant::now();
        // the monitor can move or change resolution in Windows' display settings
        if found_at.elapsed() > IDLE {
            found_at = Instant::now();
            match crate::screen::find() {
                Some(n) => *m = n,
                None => break Ok(()),
            }
        }
        match cap.grab(m) {
            Ok(px) => {
                let fp = crate::screen::fingerprint(px);
                if fp != last_fp || sent_at.is_none_or(|t| t.elapsed() > IDLE) {
                    match crate::screen::jpeg(px, m.w, m.h, 62) {
                        Ok(j) => {
                            if let Err(e) = s.write_all(&(j.len() as u32).to_be_bytes()).and_then(|_| s.write_all(&j)) {
                                break Err(e);
                            }
                            last_fp = fp;
                            sent_at = Some(Instant::now());
                        }
                        Err(e) => crate::log::warn(format!("monitor extra: {e}")),
                    }
                }
            }
            Err(e) => {
                if !warned {
                    crate::log::warn(format!("monitor extra: {e}"));
                    warned = true;
                }
                std::thread::sleep(Duration::from_millis(400));
            }
        }
        if let Some(rest) = FRAME.checked_sub(t0.elapsed()) {
            std::thread::sleep(rest);
        }
    };
    crate::log::info(format!("monitor extra: transmissão para {device} encerrada"));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn http(port: u16, req: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(req.as_bytes()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn pair_and_read() {
        let r = Remote { inner: Arc::default(), stop: Mutex::new(None), on_tokens: Mutex::new(None) };
        let saved: Arc<Mutex<Vec<String>>> = Arc::default();
        let s2 = saved.clone();
        let port = 47899;
        r.start(port, vec![], Box::new(move |t| *s2.lock().unwrap() = t));
        r.publish(Snapshot { host: "PC".into(), cpu_load: 12.0, ..Default::default() });
        std::thread::sleep(Duration::from_millis(200));
        assert!(http(port, "GET /v1/hello HTTP/1.1\r\n\r\n").contains("\"markii\""));
        assert!(http(port, "GET /v1/snapshot HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 401"));
        assert!(http(port, "GET /v1/snapshot HTTP/1.1\r\nAuthorization: Bearer nope\r\n\r\n").starts_with("HTTP/1.1 401"));
        let bad = r#"{"pin":"xxxxxx"}"#;
        assert!(http(port, &format!("POST /v1/pair HTTP/1.1\r\nContent-Length: {}\r\n\r\n{bad}", bad.len())).starts_with("HTTP/1.1 401"));
        let pin = r.info().pin;
        let good = format!(r#"{{"pin":"{pin}","device":"Quest 3"}}"#);
        let resp = http(port, &format!("POST /v1/pair HTTP/1.1\r\nContent-Length: {}\r\n\r\n{good}", good.len()));
        assert!(resp.starts_with("HTTP/1.1 200"), "{resp}");
        let token = resp.split("\"token\":\"").nth(1).unwrap().split('"').next().unwrap().to_string();
        assert_eq!(saved.lock().unwrap().as_slice(), [token.clone()]);
        assert_ne!(r.info().pin, pin, "PIN changes after pairing");
        let snap = http(port, &format!("GET /v1/snapshot HTTP/1.1\r\nAuthorization: Bearer {token}\r\n\r\n"));
        assert!(snap.starts_with("HTTP/1.1 200") && snap.contains("\"cpu_load\":12.0"), "{snap}");
        let dev = r#"{"name":"Quest 2","battery":81.0,"charging":true,"thermal":1,"wifi_rssi":-52,"battery_temp":999}"#;
        let resp = http(port, &format!("POST /v1/snapshot HTTP/1.1\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{dev}", dev.len()));
        assert!(resp.starts_with("HTTP/1.1 200") && resp.contains("\"cpu_load\":12.0"), "{resp}");
        let d = r.devices();
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].name.as_str(), d[0].battery, d[0].charging, d[0].battery_temp), ("Quest 2", Some(81.0), true, None));
        // what the iPhone app sends (every field it can read)
        let ios = r#"{"charging":true,"battery":81.00000143,"name":"iPhone","thermal":0,"ram_total":2147483648,"ram_used":1288490188,"storage_total":64000000000,"storage_free":12345678901,"uptime":86400}"#;
        let resp = http(port, &format!("POST /v1/snapshot HTTP/1.1\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{ios}", ios.len()));
        assert!(resp.starts_with("HTTP/1.1 200"), "{resp}");
        let d = r.devices();
        assert_eq!((d.len(), d[0].name.as_str(), d[0].ram_total), (1, "iPhone", Some(2147483648)));
        assert!(http(port, "DELETE /v1/snapshot HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 404"));
        // stream deck: needs the token, and stays off until the PC turns it on
        let press = r#"{"id":"nao-existe"}"#;
        assert!(http(port, "GET /v1/deck HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 401"));
        let off = http(port, &format!("GET /v1/deck HTTP/1.1\r\nAuthorization: Bearer {token}\r\n\r\n"));
        assert!(off.starts_with("HTTP/1.1 200") && off.contains("\"enabled\":false"), "{off}");
        let p = format!("POST /v1/press HTTP/1.1\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{press}", press.len());
        assert!(http(port, &p).starts_with("HTTP/1.1 403"));
        r.set_deck(true);
        assert!(http(port, "GET /v1/hello HTTP/1.1\r\n\r\n").contains("\"deck\":true"));
        assert!(http(port, &p).starts_with("HTTP/1.1 404"), "unknown id never runs anything");
        // editing: a separate switch; with it off the app cannot even read the actions
        let full = format!("GET /v1/deck/full HTTP/1.1\r\nAuthorization: Bearer {token}\r\n\r\n");
        let junk = format!("POST /v1/deck HTTP/1.1\r\nAuthorization: Bearer {token}\r\nContent-Length: 1\r\n\r\nx");
        assert!(http(port, "GET /v1/deck/full HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 401"));
        assert!(http(port, &full).starts_with("HTTP/1.1 403"));
        assert!(http(port, &junk).starts_with("HTTP/1.1 403"));
        r.set_deck_edit(true);
        assert!(http(port, "GET /v1/hello HTTP/1.1\r\n\r\n").contains("\"deck_edit\":true"));
        assert!(http(port, &junk).starts_with("HTTP/1.1 400"), "broken JSON is never saved");
        r.set_deck(false);
        assert!(http(port, &full).starts_with("HTTP/1.1 403"), "edit needs the deck on too");
        // extra monitor: its own switch, off by default
        assert!(http(port, "GET /v1/screen HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 401"));
        assert!(http(port, &format!("GET /v1/screen HTTP/1.1\r\nAuthorization: Bearer {token}\r\n\r\n")).starts_with("HTTP/1.1 403"));
        let tap = r#"{"t":"click","x":0.5,"y":0.5}"#;
        assert!(http(port, &format!("POST /v1/input HTTP/1.1\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{tap}", tap.len())).starts_with("HTTP/1.1 403"));
        r.stop();
    }
}

/// Name of the inbound rule Mark II creates for the LAN server (Windows).
#[cfg(windows)]
const FW_RULE: &str = "Mark II (app na rede local)";

/// Whether the Windows firewall has Mark II's own allow rule (no admin needed to read).
#[cfg(windows)]
pub fn firewall_ok() -> bool {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("netsh")
        .args(["advfirewall", "firewall", "show", "rule"])
        .arg(format!("name={FW_RULE}"))
        .creation_flags(0x0800_0000)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(not(windows))]
pub fn firewall_ok() -> bool {
    true
}

/// Replaces every firewall rule for this exe (including stale "block" ones Windows creates
/// when its prompt is dismissed) with one TCP allow rule for `port`, reachable only from the
/// local subnet. Asks UAC once. Err("cancelado") when UAC is declined.
#[cfg(windows)]
pub fn allow_firewall(port: u16) -> Result<(), String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::GetExitCodeProcess;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.to_string_lossy();
    let sys = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let cmd = std::path::PathBuf::from(&sys).join(r"System32\cmd.exe");
    let args = format!(
        "/c netsh advfirewall firewall delete rule name=all dir=in program=\"{exe}\" & \
         netsh advfirewall firewall delete rule name=\"{FW_RULE}\" & \
         netsh advfirewall firewall add rule name=\"{FW_RULE}\" dir=in action=allow enable=yes \
         program=\"{exe}\" protocol=TCP localport={port} remoteip=localsubnet profile=any"
    );
    let h = match crate::lhm::elevate(&cmd, &args, true) {
        Ok(h) => h,
        Err(1223) => {
            crate::log::warn("firewall: UAC recusado");
            return Err("cancelado".into());
        }
        Err(e) => {
            crate::log::error(format!("firewall: não consegui pedir o UAC (erro {e})"));
            return Err(format!("erro {e}"));
        }
    };
    let mut code = 1u32;
    if !h.is_null() {
        unsafe {
            GetExitCodeProcess(h, &mut code);
            CloseHandle(h);
        }
    }
    if code == 0 && firewall_ok() {
        crate::log::info(format!("firewall: Mark II liberado na porta {port} (só rede local)"));
        Ok(())
    } else {
        crate::log::error(format!("firewall: o netsh falhou (código {code})"));
        Err(format!("o netsh falhou (código {code})"))
    }
}

#[cfg(not(windows))]
pub fn allow_firewall(_port: u16) -> Result<(), String> {
    Ok(())
}
