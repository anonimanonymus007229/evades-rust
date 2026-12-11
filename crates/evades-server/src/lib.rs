//! Local-only WebSocket server for the shared simulation.
mod chat;
use chat::{Action, Hub};
use evades_proto::{self as proto, ClientPayload, ConnectionPayload};
use evades_sim::{
    region_simulation::RegionSimulation,
    regions::Catalog,
    replication::Replica,
    simulation::{Game, TICK_RATE},
};
use std::{
    io::ErrorKind,
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tungstenite::{Message, protocol::WebSocketConfig};

pub const LOCAL_PORT: u16 = 5000;
const MAX_CLIENTS: usize = 16;
const MAX_MESSAGE: usize = 1024 * 1024;
const IO_TIMEOUT: Duration = Duration::from_millis(2);
pub fn run() -> Result<(), String> {
    let catalog = Catalog::load()?;
    let mut args = std::env::args().skip(1);
    let name = match args.next().as_deref() {
        None => "Central Core".to_string(),
        Some("--region") => args.next().ok_or("expected region name")?,
        Some("--list-regions") => {
            let (mut regions, mut areas, mut total, mut starts) = (0, 0, 0, 0);
            for region in catalog.regions.values() {
                let mut loaded = 0;
                let mut first_error = None;
                let mut start_ok = false;
                for i in 0..region.areas.len() {
                    match evades_sim::simulation::Simulation::from_region(region, i, 42) {
                        Ok(_) => {
                            loaded += 1;
                            start_ok |= i == 0;
                        }
                        Err(e) => {
                            if first_error.is_none() {
                                first_error = Some(format!("area {}: {e}", i + 1));
                            }
                        }
                    }
                }
                let n = region.areas.len();
                regions += usize::from(loaded == n);
                areas += loaded;
                total += n;
                starts += usize::from(start_ok);
                println!(
                    "{}: {loaded}/{n} arenas; start {}; {}",
                    region.name,
                    if start_ok { "OK" } else { "unsupported" },
                    first_error.unwrap_or_default()
                );
            }
            println!(
                "Coverage: {regions}/{} fully loadable definitions, {starts} starts, {areas}/{total} authored/static arenas",
                catalog.regions.len()
            );
            return Ok(());
        }
        Some("--help") => {
            println!("evades-server [--region NAME | --list-regions]");
            return Ok(());
        }
        Some(_) => return Err("use --help".into()),
    };
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }
    let region = catalog.region(&name).ok_or("unknown region")?;
    let sim = RegionSimulation::new(region, 42)?;
    let listener = TcpListener::bind(("127.0.0.1", LOCAL_PORT)).map_err(|e| e.to_string())?;
    println!(
        "Evades local server on 127.0.0.1:{LOCAL_PORT} (experimental: {}, {} areas)",
        region.name,
        region.areas.len()
    );
    serve(listener, sim, Arc::new(AtomicBool::new(false)))
}

/// The same simulation can be advanced directly by tests without this server.
pub fn serve<G: Game + Send + 'static>(
    listener: TcpListener,
    sim: G,
    stop: Arc<AtomicBool>,
) -> Result<(), String> {
    if !listener
        .local_addr()
        .map_err(|e| e.to_string())?
        .ip()
        .is_loopback()
    {
        return Err("local server requires a loopback listener".into());
    }
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let sim = Arc::new(Mutex::new(sim));
    let chat = Arc::new(Mutex::new(Hub::default()));
    let period = Duration::from_secs_f64(1. / TICK_RATE as f64);
    let mut next = Instant::now() + period;
    let mut clients: Vec<thread::JoinHandle<()>> = Vec::new();
    let mut serial = 0u64;
    let result = 'server: loop {
        if stop.load(Ordering::Acquire) {
            break Ok(());
        }
        clients.retain(|c| !c.is_finished());
        for _ in 0..MAX_CLIENTS {
            match listener.accept() {
                Ok((stream, _)) => {
                    if clients.len() >= MAX_CLIENTS {
                        drop(stream);
                        continue;
                    }
                    serial = serial.saturating_add(1);
                    let name = format!("LocalPlayer{serial}");
                    let sim = sim.clone();
                    let stop = stop.clone();
                    let chat = chat.clone();
                    if let Ok(handle) = thread::Builder::new()
                        .name("local-game-session".into())
                        .spawn(move || {
                            let _ = session(stream, sim, chat, stop, &name);
                        })
                    {
                        clients.push(handle);
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => {
                    break 'server Err(e.to_string());
                }
            }
        }
        let now = Instant::now();
        // Bound catch-up after a host stall; never skip game ticks.
        for _ in 0..4 {
            if now < next {
                break;
            }
            if let Err(e) = sim
                .lock()
                .map_err(|_| "simulation lock failed".to_string())
                .and_then(|mut s| s.advance())
            {
                break 'server Err(e);
            }
            next += period;
        }
        if now >= next {
            next = now + period;
        }
        thread::sleep(Duration::from_millis(1));
    };
    stop.store(true, Ordering::Release);
    for client in clients {
        let _ = client.join();
    }
    result
}

fn session<G: Game>(
    stream: TcpStream,
    sim: Arc<Mutex<G>>,
    chat: Arc<Mutex<Hub>>,
    stop: Arc<AtomicBool>,
    name: &str,
) -> Result<(), String> {
    stream.set_nodelay(true).map_err(|e| e.to_string())?;
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .map_err(|e| e.to_string())?;
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_MESSAGE))
        .max_frame_size(Some(MAX_MESSAGE));
    let mut ws = tungstenite::accept_with_config(stream, Some(config))
        .map_err(|_| "invalid local handshake")?;
    ws.get_mut()
        .set_read_timeout(Some(IO_TIMEOUT))
        .map_err(|e| e.to_string())?;
    ws.get_mut()
        .set_write_timeout(Some(Duration::from_millis(250)))
        .map_err(|e| e.to_string())?;
    let mut hello = ConnectionPayload::default();
    hello.username = name.into();
    hello.set(ConnectionPayload::FIELD_USERNAME);
    ws.send(Message::Binary(
        proto::encode_connection_payload(&hello)
            .map_err(|e| e.to_string())?
            .into(),
    ))
    .map_err(|e| e.to_string())?;
    chat.lock().map_err(|_| "chat lock failed")?.register(name);
    let mut player = None;
    let mut end_frame = false;
    let mut last_view = None;
    let mut last_chat_sequence = None;
    let mut replica = Replica::default();
    let mut last_tick = None;
    let mut pong = None;
    let mut last_message = Instant::now();
    let result = (|| -> Result<(), String> {
        while !stop.load(Ordering::Acquire) {
            match ws.read() {
                Ok(Message::Binary(bytes)) => {
                    last_message = Instant::now();
                    let p: ClientPayload =
                        proto::decode_client_payload(&bytes).map_err(|e| e.to_string())?;
                    if p.has(ClientPayload::FIELD_PING) {
                        pong = Some(p.ping as u32);
                    } else if p.has(ClientPayload::FIELD_HERO_SELECTION) {
                        let mut s = sim.lock().map_err(|_| "simulation lock failed")?;
                        if let Some(id) = player.take() {
                            s.remove_player(id);
                        }
                        let spawn = s.default_spawn();
                        player = Some(s.spawn_player(p.hero_selection, name, spawn)?);
                        chat.lock()
                            .map_err(|_| "chat lock failed")?
                            .set_player(name, player);
                        replica = Replica::default();
                        last_tick = None;
                        last_view = None;
                        end_frame = false;
                        last_chat_sequence = None;
                    } else if let Some(id) = player {
                        let mut s = sim.lock().map_err(|_| "simulation lock failed")?;
                        let mut hub = chat.lock().map_err(|_| "chat lock failed")?;
                        if hub.is_spectating(name) {
                            // Acknowledge input sequences without moving the real player.
                            let mut ack = ClientPayload::default();
                            ack.sequence = p.sequence;
                            if p.has(ClientPayload::FIELD_SEQUENCE) {
                                ack.set(ClientPayload::FIELD_SEQUENCE);
                            }
                            s.apply_input(id, &ack)?;
                        } else {
                            s.apply_input(id, &p)?;
                        }
                        if p.has(ClientPayload::FIELD_MESSAGE) {
                            let seq = p.sequence as u32;
                            let fresh = seq == 0
                                || last_chat_sequence.is_none_or(|old: u32| {
                                    seq != old && seq.wrapping_sub(old) < 1u32 << 31
                                });
                            if fresh {
                                if seq != 0 {
                                    last_chat_sequence = Some(seq);
                                }
                                match hub.handle(&mut *s, name, id, &p.message) {
                                    Action::None => {}
                                    Action::Reset(new) => {
                                        player = Some(new);
                                        replica = Replica::default();
                                        last_tick = None;
                                        last_view = None;
                                    }
                                    Action::ViewChanged => {
                                        replica = Replica::default();
                                        last_tick = None;
                                        last_view = None;
                                    }
                                    Action::Surrender => {
                                        player = None;
                                        end_frame = true;
                                    }
                                }
                            }
                        }
                    }
                }
                Ok(Message::Close(_)) | Err(tungstenite::Error::ConnectionClosed) => break,
                Ok(Message::Ping(_)) | Ok(Message::Pong(_)) => {
                    ws.flush().map_err(|e| e.to_string())?;
                }
                Ok(_) => {}
                Err(tungstenite::Error::Io(e))
                    if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(e) => return Err(e.to_string()),
            }
            if player.is_some() && last_message.elapsed() > Duration::from_secs(15) {
                break;
            }
            let frame = {
                // Always acquire the game lock before chat, including commands.
                let s = sim.lock().map_err(|_| "simulation lock failed")?;
                let mut hub = chat.lock().map_err(|_| "chat lock failed")?;
                let pending = hub.take(name);
                if let Some(id) = player {
                    let target = hub.target(name);
                    let viewer = target.unwrap_or(id);
                    if last_view != Some(viewer) {
                        replica = Replica::default();
                        last_tick = None;
                        last_view = Some(viewer);
                    }
                    if last_tick != Some(s.tick()) || pong.is_some() || pending.is_some() {
                        last_tick = Some(s.tick());
                        let mut frame = replica.frame(&*s, viewer);
                        frame.spectating = target.is_some();
                        if target.is_some() {
                            frame.sequence = s.snapshot(id).sequence;
                        }
                        if let Some(n) = pong.take() {
                            frame.has_pong = true;
                            frame.pong = n;
                        }
                        if let Some(c) = pending {
                            frame.has_chat = true;
                            frame.chat = c;
                        }
                        Some(frame)
                    } else {
                        None
                    }
                } else if end_frame {
                    end_frame = false;
                    let mut frame = proto::Frame {
                        complete: true,
                        ..Default::default()
                    };
                    if let Some(c) = pending {
                        frame.has_chat = true;
                        frame.chat = c;
                    }
                    Some(frame)
                } else {
                    None
                }
            };
            if let Some(frame) = frame {
                ws.send(Message::Binary(
                    proto::encode_frame(&frame)
                        .map_err(|e| e.to_string())?
                        .into(),
                ))
                .map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    })();
    if let Some(id) = player {
        if let Ok(mut s) = sim.lock() {
            s.remove_player(id);
        }
    }
    if let Ok(mut hub) = chat.lock() {
        hub.unregister(name);
    }
    let _ = ws.close(None);
    result
}
