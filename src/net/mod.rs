//! Direct native HTTPS + TLS WebSocket transport; no bridge or local framing.
//!
//! A network worker owns cache/startup I/O and the WebSocket pump; one owned
//! HTTP job refreshes progress without stalling that pump. `connect`, `send`, `try_recv`,
//! `close` and Drop never wait for network I/O. Close sets cancellation; an
//! outstanding HTTPS operation can take up to 10s, TCP connect up to 5s per
//! address (at most four), TLS + upgrade handshake 10s total, and socket writes 2s.
//! OS hostname resolution may outlive these limits. Admission allows one worker
//! and its single HTTP job per normalized session-cache directory, including drain.
//! Up to 32 distinct cache directories are independent; same-directory reconnect can return
//! "network worker still active" until it exits. No reconnect thread pileup.
//! Each direction has 64 queue slots and a 16MiB aggregate payload budget;
//! individual WebSocket messages/frames are also limited to 16MiB.
mod admission;
pub(crate) mod auth;

use crate::auth::{Http, SessionCache, USER_AGENT_VALUE};
use crossbeam_channel::{Receiver, Sender, TrySendError, bounded};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::time::{Duration, Instant};
use tungstenite::client::IntoClientRequest;
use tungstenite::protocol::WebSocketConfig;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

pub const QUEUE_CAPACITY: usize = 64;
pub const MAX_PACKET_BYTES: usize = 16 * 1024 * 1024;
const IO_TICK: Duration = Duration::from_millis(10);
const PROGRESS_INTERVAL: Duration = Duration::from_secs(45);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    EU,
    NA,
    AS,
}
impl Region {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::EU => "EU",
            Self::NA => "NA",
            Self::AS => "AS",
        }
    }
    pub fn host(self) -> &'static str {
        match self {
            Self::EU => "eu.evades.io",
            Self::NA | Self::AS => "evades.io",
        }
    }
}
impl std::str::FromStr for Region {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "EU" => Ok(Self::EU),
            "NA" => Ok(Self::NA),
            "AS" => Ok(Self::AS),
            _ => Err("region must be EU, NA or AS".into()),
        }
    }
}
// Intentionally not Debug: these variants can contain secrets.
pub enum Auth {
    Credentials { username: String, password: String },
    Guest,
    /// Isolated loopback guest, never passed to official HTTPS authentication.
    Local,
    Cached,
    ExplicitCookies { session: String, csrf_token: String },
}
pub struct ConnectOptions {
    pub region: Region,
    /// Zero-based backend ID. Display label is ID + 1. Game index is always 0.
    pub server_index: u32,
    pub force: bool,
    pub auth: Auth,
    /// Owns the native session-cache scope for the worker's full lifetime.
    /// Overlapping workers must use distinct directories; lexical aliases and
    /// existing junctions/symlinks resolve to the same admission scope.
    pub data_dir: PathBuf,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerInfo {
    pub region: Region,
    pub backend_index: u32,
    pub game_index: u32,
    pub label: String,
    pub connected: u32,
    pub capacity: u32,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountInfo {
    pub username: String,
    pub guest: bool,
    pub progress: std::collections::BTreeMap<String, u32>,
    pub servers: Vec<ServerInfo>,
    pub selected_server_label: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusCode {
    DiscoveringServers,
    Authenticating,
    FetchingProgress,
    Connecting,
    CacheUnavailable,
    ProgressUnavailable,
}
#[derive(Debug)]
pub enum NetEvent {
    Connected,
    Packet(Vec<u8>),
    /// Also emitted on changed periodic progress, and after peer close refresh.
    Authenticated(AccountInfo),
    /// Fixed local diagnostic only; never a server body/close reason or secret.
    Disconnected(String),
    Status(StatusCode),
}
fn event_bytes(event: &NetEvent) -> usize {
    match event {
        NetEvent::Packet(bytes) => bytes.len(),
        NetEvent::Authenticated(a) => {
            a.username.len()
                + a.selected_server_label.len()
                + a.progress.keys().map(|s| s.len() + 256).sum::<usize>()
                + a.servers.iter().map(|s| s.label.len() + 128).sum::<usize>()
        }
        _ => 0,
    }
}
fn reserve(bytes: &AtomicUsize, amount: usize) -> bool {
    let mut used = bytes.load(Ordering::Acquire);
    loop {
        let Some(next) = used
            .checked_add(amount)
            .filter(|next| *next <= MAX_PACKET_BYTES)
        else {
            return false;
        };
        match bytes.compare_exchange_weak(used, next, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return true,
            Err(actual) => used = actual,
        }
    }
}
struct Events {
    sender: Sender<NetEvent>,
    bytes: Arc<AtomicUsize>,
}
impl Events {
    fn emit(&self, event: NetEvent) -> Result<(), String> {
        let amount = event_bytes(&event);
        if !reserve(&self.bytes, amount) {
            return Err("incoming network queue full".into());
        }
        if self.sender.try_send(event).is_err() {
            self.bytes.fetch_sub(amount, Ordering::AcqRel);
            return Err("incoming network queue full".into());
        }
        Ok(())
    }
    fn status(&self, status: StatusCode) -> Result<(), String> {
        self.emit(NetEvent::Status(status))
    }
}
/// Owns cancellation and queue endpoints, never a socket. Dropping does not join
/// the worker on the UI thread. A disconnected event is delivered once, after
/// already queued packets, even when the packet/event queue was full.
pub struct NativeClient {
    outbound: Sender<Vec<u8>>,
    incoming: Receiver<NetEvent>,
    terminal: Receiver<NetEvent>,
    outbound_bytes: Arc<AtomicUsize>,
    incoming_bytes: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
    cache: Arc<SessionCache>,
}
impl NativeClient {
    /// Remove an idle scope's persisted cache without spawning a network worker.
    /// Active scopes must be invalidated through their owning client's `logout`.
    pub fn invalidate_cache(directory: &std::path::Path) -> Result<(), String> {
        let _admission = admission::Admission::acquire(directory)?;
        SessionCache::new(directory.to_path_buf()).invalidate()
    }
    pub fn connect(options: ConnectOptions) -> Result<Self, String> {
        if matches!(options.auth, Auth::Local) {
            return Self::spawn(options, |_options,outbound,outgoing_bytes,events,cancel,_cache|{
                run_local(outbound,outgoing_bytes,events,cancel)
            });
        }
        Self::spawn(
            options,
            |options, outbound, outgoing_bytes, events, cancel, cache| {
                let mut http = Http::new(cancel.clone(), cache)?;
                run(
                    options,
                    &mut http,
                    outbound,
                    outgoing_bytes,
                    events,
                    cancel,
                    connect_ws,
                )
            },
        )
    }
    fn spawn<F>(options: ConnectOptions, run: F) -> Result<Self, String>
    where
        F: FnOnce(
                ConnectOptions,
                Receiver<Vec<u8>>,
                Arc<AtomicUsize>,
                Events,
                Arc<AtomicBool>,
                Arc<SessionCache>,
            ) -> Result<(), String>
            + Send
            + 'static,
    {
        options
            .server_index
            .checked_add(1)
            .ok_or("invalid server index")?;
        let admission = admission::Admission::acquire(&options.data_dir)?;
        let cache = Arc::new(SessionCache::new(options.data_dir.clone()));
        let thread_cache = cache.clone();
        let (outbound, rx) = bounded(QUEUE_CAPACITY);
        let (tx, incoming) = bounded(QUEUE_CAPACITY);
        let (terminal_tx, terminal) = bounded(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let finished = Arc::new(AtomicBool::new(false));
        let outbound_bytes = Arc::new(AtomicUsize::new(0));
        let incoming_bytes = Arc::new(AtomicUsize::new(0));
        let events = Events {
            sender: tx,
            bytes: incoming_bytes.clone(),
        };
        let thread_cancel = cancel.clone();
        let thread_finished = finished.clone();
        let thread_bytes = outbound_bytes.clone();
        let spawned = std::thread::Builder::new()
            .name("native-game-network".into())
            .spawn(move || {
                // Declared before all worker locals, released after their unwind,
                // including the final cache write and terminal event publication.
                let _admission = admission;
                let result = run(
                    options,
                    rx,
                    thread_bytes,
                    events,
                    thread_cancel,
                    thread_cache,
                );
                thread_finished.store(true, Ordering::Release);
                let reason = result.err().unwrap_or_else(|| "connection closed".into());
                let _ = terminal_tx.try_send(NetEvent::Disconnected(reason));
            });
        if spawned.is_err() {
            return Err("cannot start network worker".into());
        }
        Ok(Self {
            outbound,
            incoming,
            terminal,
            outbound_bytes,
            incoming_bytes,
            cancel,
            finished,
            cache,
        })
    }
    pub fn send(&self, bytes: Vec<u8>) -> Result<(), String> {
        if self.cancel.load(Ordering::Acquire) || self.finished.load(Ordering::Acquire) {
            return Err("connection closed".into());
        }
        if bytes.len() > MAX_PACKET_BYTES {
            return Err("packet too large".into());
        }
        let amount = bytes.len();
        if !reserve(&self.outbound_bytes, amount) {
            return Err("outgoing network queue full".into());
        }
        if let Err(error) = self.outbound.try_send(bytes) {
            self.outbound_bytes.fetch_sub(amount, Ordering::AcqRel);
            return Err(match error {
                TrySendError::Full(_) => "outgoing network queue full",
                TrySendError::Disconnected(_) => "connection closed",
            }
            .into());
        }
        Ok(())
    }
    pub fn try_recv(&self) -> Option<NetEvent> {
        match self.incoming.try_recv() {
            Ok(event) => {
                self.incoming_bytes
                    .fetch_sub(event_bytes(&event), Ordering::AcqRel);
                Some(event)
            }
            // Empty is not terminal: the worker could enqueue another packet
            // between this receive and the terminal-channel receive. Wait until
            // every event sender has dropped and the event queue is drained.
            Err(crossbeam_channel::TryRecvError::Empty) => None,
            Err(crossbeam_channel::TryRecvError::Disconnected) => self.terminal.try_recv().ok(),
        }
    }
    pub fn close(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
    /// Explicit logout removes the DPAPI session and forbids this worker from
    /// saving it again, even after this client is dropped. Unlike `close`, this
    /// waits only for the tiny cache/DPAPI commit gate and filesystem removal;
    /// it never joins or waits for any network operation. Errors are fixed local
    /// diagnostics and cancellation is signaled even if cache removal fails.
    pub fn logout(&mut self) -> Result<(), String> {
        let result = self.cache.invalidate();
        self.close();
        result
    }
}
impl Drop for NativeClient {
    fn drop(&mut self) {
        self.close();
    }
}

fn ws_request(
    server: &ServerInfo,
    force: bool,
    cookies: &crate::auth::Cookies,
) -> Result<tungstenite::handshake::client::Request, String> {
    let force = if force { "&force=1" } else { "" };
    let url = format!(
        "wss://{}/api/game/connect?backend={}&game={}{}",
        server.region.host(),
        server.backend_index,
        server.game_index,
        force
    );
    let mut request = url
        .into_client_request()
        .map_err(|_| "cannot build game request")?;
    let headers = request.headers_mut();
    headers.insert(
        "Origin",
        format!("https://{}", server.region.host())
            .parse()
            .map_err(|_| "invalid game origin")?,
    );
    headers.insert("Cookie", cookies.header()?);
    headers.insert(
        "User-Agent",
        USER_AGENT_VALUE.parse().map_err(|_| "invalid user agent")?,
    );
    Ok(request)
}
fn cancelled(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err("connection cancelled".into())
    } else {
        Ok(())
    }
}
fn socket_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .write_buffer_size(0)
        .max_write_buffer_size(MAX_PACKET_BYTES + 2048)
        .max_message_size(Some(MAX_PACKET_BYTES))
        .max_frame_size(Some(MAX_PACKET_BYTES))
}
fn connect_ws(
    request: tungstenite::handshake::client::Request,
    cancel: &AtomicBool,
) -> Result<WebSocket<MaybeTlsStream<TcpStream>>, String> {
    cancelled(cancel)?;
    let host = request.uri().host().ok_or("invalid game host")?;
    // OS resolver is the sole unbounded operation; worker admission remains held.
    let addresses = (host, 443)
        .to_socket_addrs()
        .map_err(|_| "game host lookup failed")?;
    let mut connected = None;
    for address in addresses.take(4) {
        cancelled(cancel)?;
        if let Ok(socket) = TcpStream::connect_timeout(&address, Duration::from_secs(5)) {
            connected = Some(socket);
            break;
        }
    }
    let socket = connected.ok_or("game connection failed")?;
    cancelled(cancel)?;
    socket
        .set_nodelay(true)
        .map_err(|_| "cannot configure game socket")?;
    socket
        .set_nonblocking(true)
        .map_err(|_| "cannot configure game socket")?;
    let deadline = Instant::now() + Duration::from_secs(10);
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|_| "cannot initialize TLS")?
    .with_root_certificates(roots)
    .with_no_client_auth();
    let name =
        rustls::pki_types::ServerName::try_from(host.to_owned()).map_err(|_| "invalid TLS host")?;
    let connection = rustls::ClientConnection::new(Arc::new(config), name)
        .map_err(|_| "cannot initialize TLS")?;
    let mut tls = rustls::StreamOwned::new(connection, socket);
    while tls.conn.is_handshaking() {
        handshake_tick(cancel, deadline)?;
        match tls.conn.complete_io(&mut tls.sock) {
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(10))
            }
            Err(_) => return Err("TLS game handshake failed".into()),
        }
    }
    let mut upgrade = tungstenite::client::client_with_config(
        request,
        MaybeTlsStream::Rustls(tls),
        Some(socket_config()),
    );
    let mut ws = loop {
        handshake_tick(cancel, deadline)?;
        match upgrade {
            Ok((ws, _)) => break ws,
            Err(tungstenite::HandshakeError::Interrupted(mid)) => {
                std::thread::sleep(Duration::from_millis(10));
                upgrade = mid.handshake();
            }
            Err(_) => return Err("game upgrade rejected".into()),
        }
    };
    let socket = match ws.get_mut() {
        MaybeTlsStream::Rustls(tls) => &mut tls.sock,
        _ => unreachable!(),
    };
    socket
        .set_nonblocking(true)
        .map_err(|_| "cannot configure game socket")?;
    configure_read(&mut ws)?;
    Ok(ws)
}
fn handshake_tick(cancel: &AtomicBool, deadline: Instant) -> Result<(), String> {
    cancelled(cancel)?;
    if Instant::now() >= deadline {
        Err("game handshake timed out".into())
    } else {
        Ok(())
    }
}
fn configure_read(ws: &mut WebSocket<MaybeTlsStream<TcpStream>>) -> Result<(), String> {
    let socket = match ws.get_mut() {
        MaybeTlsStream::Plain(s) => s,
        MaybeTlsStream::Rustls(s) => &mut s.sock,
        _ => return Err("unsupported game TLS stream".into()),
    };
    socket
        .set_nonblocking(true)
        .map_err(|_| "cannot configure game socket".into())
}
fn flush_ws(
    ws: &mut WebSocket<MaybeTlsStream<TcpStream>>,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        cancelled(cancel)?;
        match ws.flush() {
            Ok(()) => return Ok(()),
            Err(tungstenite::Error::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return Err("game send timed out".into());
                }
                std::thread::sleep(IO_TICK);
            }
            Err(_) => return Err("game send failed".into()),
        }
    }
}
fn run(
    options: ConnectOptions,
    http: &mut Http,
    outbound: Receiver<Vec<u8>>,
    outgoing_bytes: Arc<AtomicUsize>,
    events: Events,
    cancel: Arc<AtomicBool>,
    connect: impl FnOnce(
        tungstenite::handshake::client::Request,
        &AtomicBool,
    ) -> Result<WebSocket<MaybeTlsStream<TcpStream>>, String>,
) -> Result<(), String> {
    cancelled(&cancel)?;
    events.status(StatusCode::DiscoveringServers)?;
    let servers = http.servers()?;
    // An explicit backend is authoritative, just like the reference's manual
    // selection. Discovery can lag; never substitute a different listed target.
    let label_number = options
        .server_index
        .checked_add(1)
        .ok_or("invalid server index")?;
    let server = servers
        .iter()
        .find(|s| s.region == options.region && s.backend_index == options.server_index)
        .cloned()
        .unwrap_or_else(|| ServerInfo {
            region: options.region,
            backend_index: options.server_index,
            game_index: 0,
            label: format!("{} {}", options.region.as_str(), label_number),
            connected: 0,
            capacity: 0,
        });
    events.status(StatusCode::Authenticating)?;
    let (username, guest) = http.authenticate(options.auth, &options.data_dir)?;
    if http.save(&options.data_dir).is_err() {
        events.status(StatusCode::CacheUnavailable)?;
    }
    let mut account = AccountInfo {
        username,
        guest,
        progress: Default::default(),
        servers,
        selected_server_label: server.label.clone(),
    };
    events.status(StatusCode::FetchingProgress)?;
    if http.progress(&mut account).is_err() {
        events.status(StatusCode::ProgressUnavailable)?;
    }
    cancelled(&cancel)?;
    events.emit(NetEvent::Authenticated(account.clone()))?;
    events.status(StatusCode::Connecting)?;
    let request = ws_request(&server, options.force, &http.cookies)?;
    let ws = connect(request, &cancel)?;
    events.emit(NetEvent::Connected)?;
    pump(
        GameConnection {
            socket: ws,
            account,
            events,
        },
        http,
        outbound,
        outgoing_bytes,
        cancel,
        PROGRESS_INTERVAL,
    )
}

/// Loopback-only transport. No HTTP authentication, cookies, or progress/cache I/O.
fn run_local(
    outbound: Receiver<Vec<u8>>,
    outgoing_bytes: Arc<AtomicUsize>,
    events: Events,
    cancel: Arc<AtomicBool>,
) -> Result<(), String> {
    cancelled(&cancel)?;
    events.status(StatusCode::Connecting)?;
    let addr = std::net::SocketAddr::from(([127,0,0,1],5000));
    let socket=TcpStream::connect_timeout(&addr,Duration::from_secs(2))
        .map_err(|_|"Local Network unavailable: start evades-server.exe on port 5000")?;
    socket.set_nodelay(true).map_err(|_|"cannot configure local socket")?;
    socket.set_read_timeout(Some(Duration::from_secs(2))).map_err(|_|"cannot configure local socket")?;
    socket.set_write_timeout(Some(Duration::from_secs(2))).map_err(|_|"cannot configure local socket")?;
    let (mut ws,_)=tungstenite::client::client_with_config(
        "ws://127.0.0.1:5000/api/game/connect?backend=0&game=0",
        MaybeTlsStream::Plain(socket),Some(socket_config()),
    ).map_err(|_|"Local Network handshake failed")?;
    if let MaybeTlsStream::Plain(socket)=ws.get_mut(){
        socket.set_nonblocking(true).map_err(|_|"cannot configure local socket")?;
    }
    events.emit(NetEvent::Authenticated(AccountInfo{
        username:"Local player".into(),guest:true,progress:Default::default(),
        servers:Vec::new(),selected_server_label:"Local Network".into(),
    }))?;
    events.emit(NetEvent::Connected)?;
    while !cancel.load(Ordering::Acquire){
        for _ in 0..8{
            let Ok(bytes)=outbound.try_recv() else {break};
            outgoing_bytes.fetch_sub(bytes.len(),Ordering::AcqRel);
            match ws.send(Message::Binary(bytes.into())){
                Ok(())=>{},
                Err(tungstenite::Error::Io(e)) if e.kind()==std::io::ErrorKind::WouldBlock=>flush_ws(&mut ws,&cancel)?,
                Err(_)=>return Err("local game send failed".into()),
            }
        }
        match ws.read(){
            Ok(Message::Binary(bytes))=>events.emit(NetEvent::Packet(bytes.to_vec()))?,
            Ok(Message::Ping(_))|Ok(Message::Pong(_))=>flush_ws(&mut ws,&cancel)?,
            Ok(Message::Close(_))|Err(tungstenite::Error::ConnectionClosed)=>return Ok(()),
            Ok(_)=>{},
            Err(tungstenite::Error::Io(e)) if e.kind()==std::io::ErrorKind::WouldBlock=>std::thread::sleep(IO_TICK),
            Err(_)=>return Err("local game connection failed".into()),
        }
    }
    let _=ws.close(None);
    Ok(())
}

struct GameConnection {
    socket: WebSocket<MaybeTlsStream<TcpStream>>,
    account: AccountInfo,
    events: Events,
}

fn apply_progress(
    result: Result<AccountInfo, String>,
    account: &mut AccountInfo,
    events: &Events,
) -> Result<(), String> {
    match result {
        Ok(updated) if updated != *account => {
            *account = updated;
            events.emit(NetEvent::Authenticated(account.clone()))
        }
        Ok(_) => Ok(()),
        Err(_) => events.status(StatusCode::ProgressUnavailable),
    }
}

fn await_progress(
    results: &Receiver<Result<AccountInfo, String>>,
    cancel: &AtomicBool,
) -> Result<Result<AccountInfo, String>, String> {
    loop {
        cancelled(cancel)?;
        match results.recv_timeout(IO_TICK) {
            Ok(result) => return Ok(result),
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => (),
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                return Err("progress worker failed".into());
            }
        }
    }
}

fn pump(
    connection: GameConnection,
    http: &mut Http,
    outbound: Receiver<Vec<u8>>,
    outgoing_bytes: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
    progress_interval: Duration,
) -> Result<(), String> {
    let GameConnection {
        socket: mut ws,
        mut account,
        events,
    } = connection;
    // Exactly one owned HTTP job services post-connect progress. Scoped joining
    // happens on the network worker, never the UI. It retains global admission
    // until outstanding HTTP drains, including every error/cancellation path.
    std::thread::scope(|scope| {
        let (requests, pending) = bounded::<AccountInfo>(1);
        let (completed, results) = bounded(1);
        let stop = Arc::new(AtomicBool::new(false));
        let job_stop = stop.clone();
        let job_cancel = cancel.clone();
        let job = std::thread::Builder::new()
            .name("native-progress-http".into())
            .spawn_scoped(scope, move || {
                while !job_stop.load(Ordering::Acquire) && !job_cancel.load(Ordering::Acquire) {
                    let mut snapshot = match pending.recv_timeout(IO_TICK) {
                        Ok(snapshot) => snapshot,
                        Err(crossbeam_channel::RecvTimeoutError::Timeout) => continue,
                        Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
                    };
                    if job_stop.load(Ordering::Acquire) || job_cancel.load(Ordering::Acquire) {
                        break;
                    }
                    let result = http.progress(&mut snapshot).map(|()| snapshot);
                    // One in-flight request and one result slot; never block
                    // teardown if the WebSocket pump has already exited.
                    if completed.try_send(result).is_err() {
                        break;
                    }
                }
            })
            .map_err(|_| "cannot start progress worker")?;
        let result = (|| {
            let mut next_progress = Instant::now() + progress_interval;
            let mut in_flight = false;
            loop {
                if cancel.load(Ordering::Acquire) {
                    let _ = ws.close(None);
                    return Err("connection cancelled".into());
                }
                if in_flight {
                    match results.try_recv() {
                        Ok(result) => {
                            in_flight = false;
                            apply_progress(result, &mut account, &events)?;
                            next_progress = Instant::now() + progress_interval;
                        }
                        Err(crossbeam_channel::TryRecvError::Empty) => (),
                        Err(crossbeam_channel::TryRecvError::Disconnected) => {
                            return Err("progress worker failed".into());
                        }
                    }
                }
                for _ in 0..8 {
                    let Ok(bytes) = outbound.try_recv() else {
                        break;
                    };
                    outgoing_bytes.fetch_sub(bytes.len(), Ordering::AcqRel);
                    cancelled(&cancel)?;
                    // WouldBlock means tungstenite owns the buffered frame.
                    // Flush it, never resend it under backpressure.
                    match ws.send(Message::Binary(bytes.into())) {
                        Ok(()) => (),
                        Err(tungstenite::Error::Io(e))
                            if e.kind() == std::io::ErrorKind::WouldBlock =>
                        {
                            flush_ws(&mut ws, &cancel)?
                        }
                        Err(_) => return Err("game send failed".into()),
                    }
                }
                match ws.read() {
                    Ok(Message::Binary(bytes)) => events.emit(NetEvent::Packet(bytes.to_vec()))?,
                    Ok(Message::Text(text)) => {
                        events.emit(NetEvent::Packet(text.as_bytes().to_vec()))?
                    }
                    Ok(Message::Ping(_)) | Ok(Message::Pong(_)) => flush_ws(&mut ws, &cancel)?,
                    Ok(Message::Close(_)) | Err(tungstenite::Error::ConnectionClosed) => {
                        let _ = flush_ws(&mut ws, &cancel);
                        if !cancel.load(Ordering::Acquire) {
                            if in_flight {
                                apply_progress(
                                    await_progress(&results, &cancel)?,
                                    &mut account,
                                    &events,
                                )?;
                            }
                            // Refresh after the run ends, not just the snapshot
                            // that may already have been in flight before close.
                            requests
                                .try_send(account.clone())
                                .map_err(|_| "progress worker failed")?;
                            apply_progress(
                                await_progress(&results, &cancel)?,
                                &mut account,
                                &events,
                            )?;
                        }
                        return Ok(());
                    }
                    Ok(_) => (),
                    Err(tungstenite::Error::Io(ref e))
                        if e.kind() == std::io::ErrorKind::WouldBlock =>
                    {
                        std::thread::sleep(IO_TICK)
                    }
                    Err(_) => return Err("game connection failed".into()),
                }
                if !in_flight && Instant::now() >= next_progress {
                    requests
                        .try_send(account.clone())
                        .map_err(|_| "progress worker failed")?;
                    in_flight = true;
                }
            }
        })();
        stop.store(true, Ordering::Release);
        drop(requests);
        if job.join().is_err() {
            return Err("progress worker failed".into());
        }
        result
    })
}

#[cfg(test)]
#[path = "tests/transport.rs"]
mod tests;
