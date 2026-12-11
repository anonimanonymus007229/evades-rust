use super::*;
use crate::auth::fixtures::{self, Reply};
use serde_json::json;
use std::net::TcpListener;
use std::sync::Mutex;

static WORKER_TEST_LOCK: Mutex<()> = Mutex::new(());
fn options() -> ConnectOptions {
    ConnectOptions {
        region: Region::EU,
        server_index: 1,
        force: true,
        auth: Auth::ExplicitCookies {
            session: "synthetic-session".into(),
            csrf_token: "synthetic-csrf".into(),
        },
        data_dir: std::env::temp_dir().join(format!("evades-net-fixture-{}", std::process::id())),
    }
}
fn server(region: Region) -> ServerInfo {
    ServerInfo {
        region,
        backend_index: 1,
        game_index: 0,
        label: format!("{} 2", region.as_str()),
        connected: 4,
        capacity: 30,
    }
}
fn terminal(client: &NativeClient) -> Vec<NetEvent> {
    terminal_scoped(client, &options().data_dir)
}
fn terminal_scoped(client: &NativeClient, scope: &std::path::Path) -> Vec<NetEvent> {
    let deadline = Instant::now() + Duration::from_secs(6);
    let mut events = Vec::new();
    loop {
        if let Some(event) = client.try_recv() {
            let done = matches!(event, NetEvent::Disconnected(_));
            events.push(event);
            if done {
                break;
            }
        } else {
            assert!(Instant::now() < deadline, "network fixture timeout");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    // Admission is released as the thread unwinds after publishing terminal.
    while admission::active(scope) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    events
}
fn initial_replies() -> Vec<Reply> {
    vec![
        Reply::json(
            "GET",
            "/api/game/list",
            json!({"servers":{"EU":{"1":{"connected":4,"capacity":30}},"AS":{"0":{}}}}),
        ),
        Reply::json(
            "POST",
            "/api/auth/check",
            json!({"username":"fixture-user"}),
        ),
        Reply::json(
            "GET",
            "/api/account",
            json!({"username":"fixture-user","isGuest":false}),
        ),
        Reply::json(
            "GET",
            "/api/account/fixture-user",
            json!({"stats":{"highest_area_achieved":{"A":1}}}),
        ),
    ]
}
fn fixture_client(base: String, address: std::net::SocketAddr) -> NativeClient {
    NativeClient::spawn(
        options(),
        move |options, outbound, outgoing_bytes, events, cancel, cache| {
            let mut http = Http::fixture(&base, cancel.clone());
            http.fixture_cache(cache);
            run(
                options,
                &mut http,
                outbound,
                outgoing_bytes,
                events,
                cancel,
                move |request, _| {
                    let socket = TcpStream::connect(address).unwrap();
                    socket
                        .set_read_timeout(Some(Duration::from_secs(3)))
                        .unwrap();
                    socket
                        .set_write_timeout(Some(Duration::from_secs(3)))
                        .unwrap();
                    let (mut ws, _) = tungstenite::client::client_with_config(
                        request,
                        MaybeTlsStream::Plain(socket),
                        Some(socket_config()),
                    )
                    .map_err(|_| "fixture handshake failed")?;
                    configure_read(&mut ws)?;
                    Ok(ws)
                },
            )
        },
    )
    .unwrap()
}
#[test]
fn net_wss_request_exact_region_query_headers_offline() {
    let cookies = crate::auth::Cookies {
        session: "synthetic-session".into(),
        csrf_token: "synthetic-csrf".into(),
    };
    for region in [Region::EU, Region::NA, Region::AS] {
        for force in [true, false] {
            let request = ws_request(&server(region), force, &cookies).unwrap();
            assert_eq!(
                request.uri().to_string(),
                format!(
                    "wss://{}/api/game/connect?backend=1&game=0{}",
                    region.host(),
                    if force { "&force=1" } else { "" }
                )
            );
            assert_eq!(
                request.headers()["origin"],
                format!("https://{}", region.host())
            );
            assert_eq!(
                request.headers()["cookie"],
                "session=synthetic-session; csrf_token=synthetic-csrf"
            );
            assert!(request.headers()["cookie"].is_sensitive());
            assert_eq!(request.headers()["user-agent"], USER_AGENT_VALUE);
            assert!(request.headers().contains_key("sec-websocket-key"));
        }
    }
    assert_eq!("EU".parse::<Region>().unwrap(), Region::EU);
    assert!("XX".parse::<Region>().is_err());
}
#[test]
fn net_native_worker_direct_packets_ping_pong_close_and_progress_refresh() {
    let _guard = WORKER_TEST_LOCK.lock().unwrap();
    let mut replies = initial_replies();
    replies.extend([
        Reply::json(
            "GET",
            "/api/account",
            json!({"username":"fixture-user","isGuest":false}),
        ),
        Reply::json(
            "GET",
            "/api/account/fixture-user",
            json!({"highest_area_achieved":{"A":2}}),
        ),
    ]);
    let (base, http_fixture) = fixtures::http(replies);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let ws_fixture = std::thread::spawn(move || {
        let socket = fixtures::accept(&listener);
        let mut ws = tungstenite::accept_hdr(
            socket,
            |request: &tungstenite::handshake::server::Request, response| {
                assert_eq!(
                    request.uri().to_string(),
                    "/api/game/connect?backend=1&game=0&force=1"
                );
                assert_eq!(request.headers()["origin"], "https://eu.evades.io");
                assert_eq!(
                    request.headers()["cookie"],
                    "session=synthetic-session; csrf_token=synthetic-csrf"
                );
                Ok(response)
            },
        )
        .unwrap();
        ws.send(Message::Binary(vec![0, 255, 4, 0].into())).unwrap();
        ws.send(Message::Ping(vec![9, 8].into())).unwrap();
        let (mut packet, mut pong) = (false, false);
        while !packet || !pong {
            match ws.read().unwrap() {
                Message::Binary(bytes) => {
                    assert_eq!(&bytes[..], &[12, 0, 255]);
                    packet = true;
                }
                Message::Pong(bytes) => {
                    assert_eq!(&bytes[..], &[9, 8]);
                    pong = true;
                }
                other => panic!("unexpected fixture message: {other:?}"),
            }
        }
        ws.close(Some(tungstenite::protocol::CloseFrame {
            code: tungstenite::protocol::frame::coding::CloseCode::Normal,
            reason: "synthetic-server-SECRET".into(),
        }))
        .unwrap();
        assert!(matches!(
            ws.read(),
            Ok(Message::Close(_)) | Err(tungstenite::Error::ConnectionClosed)
        ));
    });
    let client = fixture_client(base, address);
    // Queued during asynchronous authentication, without framing or mutation.
    client.send(vec![12, 0, 255]).unwrap();
    let events = terminal(&client);
    assert!(events.iter().any(|e| matches!(e, NetEvent::Connected)));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, NetEvent::Packet(bytes) if bytes == &[0,255,4,0]))
    );
    let accounts = events
        .iter()
        .filter_map(|e| {
            if let NetEvent::Authenticated(a) = e {
                Some(a)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(accounts.len(), 2);
    assert_eq!(accounts[0].selected_server_label, "EU 2");
    assert_eq!(accounts[0].servers.len(), 2);
    assert_eq!(accounts[0].progress["A"], 1);
    assert_eq!(accounts[1].progress["A"], 2);
    assert!(
        matches!(events.last(), Some(NetEvent::Disconnected(reason)) if reason == "connection closed")
    );
    assert!(!format!("{events:?}").contains("SECRET"));
    ws_fixture.join().unwrap();
    http_fixture.join().unwrap();
    let _ = std::fs::remove_dir_all(options().data_dir);
}
#[test]
fn net_async_close_drop_scoped_admission_and_queue_slot_backpressure() {
    let _guard = WORKER_TEST_LOCK.lock().unwrap();
    let (release, wait) = bounded::<()>(1);
    let start = Instant::now();
    let mut client = NativeClient::spawn(options(), move |_, _, _, _, cancel, _cache| {
        wait.recv_timeout(Duration::from_secs(3)).unwrap();
        cancelled(&cancel)
    })
    .unwrap();
    assert!(start.elapsed() < Duration::from_millis(500));
    for _ in 0..QUEUE_CAPACITY {
        client.send(Vec::new()).unwrap();
    }
    assert_eq!(
        client.send(Vec::new()).unwrap_err(),
        "outgoing network queue full"
    );
    assert!(NativeClient::connect(options()).is_err());
    let start = Instant::now();
    client.close();
    assert!(start.elapsed() < Duration::from_millis(100));
    assert_eq!(client.send(vec![1]).unwrap_err(), "connection closed");
    // Close is nonblocking but admission is retained while old I/O drains.
    assert_eq!(
        NativeClient::connect(options()).err().unwrap(),
        "network worker still active"
    );
    release.send(()).unwrap();
    assert!(
        matches!(terminal(&client).last(), Some(NetEvent::Disconnected(s)) if s == "connection cancelled")
    );
    let (done, finished) = bounded(1);
    let client = NativeClient::spawn(options(), move |_, _, _, _, cancel, _cache| {
        while !cancel.load(Ordering::Acquire) {
            std::thread::sleep(IO_TICK);
        }
        done.send(()).unwrap();
        Ok(())
    })
    .unwrap();
    let start = Instant::now();
    drop(client);
    assert!(start.elapsed() < Duration::from_millis(100));
    finished.recv_timeout(Duration::from_secs(1)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    while admission::active(&options().data_dir) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(IO_TICK);
    }
}
#[test]
fn net_aggregate_byte_budget_and_oversized_packet_rejected() {
    let _guard = WORKER_TEST_LOCK.lock().unwrap();
    let (release, wait) = bounded::<()>(1);
    let client = NativeClient::spawn(options(), move |_, _, _, _, _, _cache| {
        wait.recv_timeout(Duration::from_secs(3)).unwrap();
        Ok(())
    })
    .unwrap();
    assert_eq!(
        client.send(vec![0; MAX_PACKET_BYTES + 1]).unwrap_err(),
        "packet too large"
    );
    client.send(vec![0; MAX_PACKET_BYTES]).unwrap();
    assert_eq!(
        client.send(vec![1]).unwrap_err(),
        "outgoing network queue full"
    );
    assert_eq!(
        client.outbound_bytes.load(Ordering::Acquire),
        MAX_PACKET_BYTES
    );
    release.send(()).unwrap();
    terminal(&client);
}
#[test]
fn net_event_queue_full_retains_terminal_disconnect_and_byte_budget() {
    let _guard = WORKER_TEST_LOCK.lock().unwrap();
    let (full, notified) = bounded(1);
    let (release, wait) = bounded(1);
    let client = NativeClient::spawn(options(), move |_, _, _, events, _, _cache| {
        for _ in 0..QUEUE_CAPACITY {
            events.emit(NetEvent::Packet(vec![7]))?;
        }
        full.send(()).unwrap();
        wait.recv_timeout(Duration::from_secs(3)).unwrap();
        events.emit(NetEvent::Packet(vec![8]))
    })
    .unwrap();
    notified.recv_timeout(Duration::from_secs(1)).unwrap();
    release.send(()).unwrap();
    while !client.finished.load(Ordering::Acquire) {
        std::thread::sleep(IO_TICK);
    }
    let events = terminal(&client);
    assert_eq!(events.len(), QUEUE_CAPACITY + 1);
    assert_eq!(client.incoming_bytes.load(Ordering::Acquire), 0);
    assert!(
        matches!(events.last(), Some(NetEvent::Disconnected(s)) if s == "incoming network queue full")
    );
    let (sender, receiver) = bounded(QUEUE_CAPACITY);
    let bytes = Arc::new(AtomicUsize::new(0));
    let events = Events {
        sender,
        bytes: bytes.clone(),
    };
    events
        .emit(NetEvent::Packet(vec![0; MAX_PACKET_BYTES]))
        .unwrap();
    assert_eq!(
        events.emit(NetEvent::Packet(vec![1])).unwrap_err(),
        "incoming network queue full"
    );
    assert_eq!(bytes.load(Ordering::Acquire), MAX_PACKET_BYTES);
    assert_eq!(receiver.len(), 1);
}
#[test]
fn net_unlisted_explicit_backend_preserves_requested_region_query_and_label() {
    let _guard = WORKER_TEST_LOCK.lock().unwrap();
    let mut replies = initial_replies();
    replies[0] = Reply::json("GET", "/api/game/list", json!({"servers":{"NA":{"0":{}}}}));
    let (base, fixture) = fixtures::http(replies);
    let client = NativeClient::spawn(
        options(),
        move |options, outbound, bytes, events, cancel, _cache| {
            let mut http = Http::fixture(&base, cancel.clone());
            run(
                options,
                &mut http,
                outbound,
                bytes,
                events,
                cancel,
                |request, _| {
                    assert_eq!(
                        request.uri().to_string(),
                        "wss://eu.evades.io/api/game/connect?backend=1&game=0&force=1"
                    );
                    Err("fixture intentionally stopped before network".into())
                },
            )
        },
    )
    .unwrap();
    let events = terminal(&client);
    let account = events
        .iter()
        .find_map(|e| {
            if let NetEvent::Authenticated(a) = e {
                Some(a)
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(account.selected_server_label, "EU 2");
    assert_eq!(account.servers.len(), 1);
    assert_eq!(account.servers[0].label, "NA 1");
    assert!(
        matches!(events.last(), Some(NetEvent::Disconnected(s)) if s == "fixture intentionally stopped before network")
    );
    assert_eq!(fixture.join().unwrap().len(), 4);
    let _ = std::fs::remove_dir_all(options().data_dir);
}
#[test]
fn net_handshake_deadline_cancellation_and_limits_offline() {
    let cancel = AtomicBool::new(false);
    assert_eq!(
        handshake_tick(&cancel, Instant::now() - Duration::from_secs(1)).unwrap_err(),
        "game handshake timed out"
    );
    cancel.store(true, Ordering::Release);
    assert_eq!(
        handshake_tick(&cancel, Instant::now() + Duration::from_secs(1)).unwrap_err(),
        "connection cancelled"
    );
    let config = socket_config();
    assert_eq!(config.max_message_size, Some(MAX_PACKET_BYTES));
    assert_eq!(config.max_frame_size, Some(MAX_PACKET_BYTES));
    // TLS trust and SNI construction only, without any remote connection.
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    assert!(!roots.is_empty());
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_root_certificates(roots)
    .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from("eu.evades.io").unwrap();
    assert!(rustls::ClientConnection::new(Arc::new(config), name).is_ok());
}

#[test]
fn net_websocket_oversized_frame_is_disconnected_without_packet_delivery() {
    let _guard = WORKER_TEST_LOCK.lock().unwrap();
    let (base, http_fixture) = fixtures::http(initial_replies());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let fixture = std::thread::spawn(move || {
        let socket = fixtures::accept(&listener);
        let mut ws = tungstenite::accept(socket).unwrap();
        // Synthetic oversized message only; the client must reject the frame
        // length before allocating or forwarding an oversized protocol packet.
        let _ = ws.send(Message::Binary(vec![0; MAX_PACKET_BYTES + 1].into()));
    });
    let client = fixture_client(base, address);
    let events = terminal(&client);
    assert!(events.iter().any(|e| matches!(e, NetEvent::Connected)));
    assert!(!events.iter().any(|e| matches!(e, NetEvent::Packet(_))));
    assert!(
        matches!(events.last(), Some(NetEvent::Disconnected(s)) if s == "game connection failed")
    );
    fixture.join().unwrap();
    http_fixture.join().unwrap();
    let _ = std::fs::remove_dir_all(options().data_dir);
}

#[test]
fn net_try_recv_waits_for_event_sender_shutdown_before_terminal() {
    let (outbound, _) = bounded(QUEUE_CAPACITY);
    let (sender, incoming) = bounded(QUEUE_CAPACITY);
    let (terminal_sender, terminal) = bounded(1);
    let client = NativeClient {
        outbound,
        incoming,
        terminal,
        outbound_bytes: Arc::new(AtomicUsize::new(0)),
        incoming_bytes: Arc::new(AtomicUsize::new(0)),
        cancel: Arc::new(AtomicBool::new(false)),
        finished: Arc::new(AtomicBool::new(false)),
        cache: Arc::new(SessionCache::new(options().data_dir)),
    };
    terminal_sender
        .send(NetEvent::Disconnected("connection closed".into()))
        .unwrap();
    // Model a race: observing an empty event queue cannot permit consuming
    // terminal while an event sender may still publish a preceding packet.
    assert!(client.try_recv().is_none());
    sender.send(NetEvent::Connected).unwrap();
    assert!(matches!(client.try_recv(), Some(NetEvent::Connected)));
    assert!(client.try_recv().is_none());
    drop(sender);
    assert!(matches!(client.try_recv(), Some(NetEvent::Disconnected(_))));
    assert!(client.try_recv().is_none());
}

#[test]
fn net_backend_index_label_overflow_rejected_without_starting_network() {
    let mut options = options();
    options.server_index = u32::MAX;
    assert_eq!(
        NativeClient::connect(options).err().unwrap(),
        "invalid server index"
    );
}

fn progress_fixture_client(base: String, address: std::net::SocketAddr) -> NativeClient {
    NativeClient::spawn(
        options(),
        move |_, outbound, bytes, events, cancel, _cache| {
            let mut http = Http::fixture(&base, cancel.clone());
            http.cookies = crate::auth::Cookies {
                session: "synthetic-session".into(),
                csrf_token: "synthetic-csrf".into(),
            };
            let request = ws_request(&server(Region::EU), true, &http.cookies)?;
            let socket = TcpStream::connect(address).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let (mut socket, _) = tungstenite::client::client_with_config(
                request,
                MaybeTlsStream::Plain(socket),
                Some(socket_config()),
            )
            .map_err(|_| "fixture handshake failed")?;
            configure_read(&mut socket)?;
            events.emit(NetEvent::Connected)?;
            let account = AccountInfo {
                username: "fixture-user".into(),
                guest: false,
                progress: std::collections::BTreeMap::from([("A".into(), 1)]),
                servers: vec![server(Region::EU)],
                selected_server_label: "EU 2".into(),
            };
            pump(
                GameConnection {
                    socket,
                    account,
                    events,
                },
                &mut http,
                outbound,
                bytes,
                cancel,
                Duration::from_millis(20),
            )
        },
    )
    .unwrap()
}

#[test]
fn net_delayed_periodic_http_keeps_packets_and_pong_flowing() {
    let _guard = WORKER_TEST_LOCK.lock().unwrap();
    let (started, pending_http) = bounded(1);
    let (release, wait) = bounded(1);
    let mut reply = Reply::json(
        "GET",
        "/api/account",
        json!({"username":"fixture-user","isGuest":false}),
    );
    reply.gate = Some((started, wait));
    let (base, http_fixture) = fixtures::http(vec![
        reply,
        Reply::json(
            "GET",
            "/api/account/fixture-user",
            json!({"stats":{"highest_area_achieved":{"A":2}}}),
        ),
    ]);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (go, traffic) = bounded(1);
    let (flowed, flow) = bounded(1);
    let ws_fixture = std::thread::spawn(move || {
        let mut ws = tungstenite::accept(fixtures::accept(&listener)).unwrap();
        traffic.recv_timeout(Duration::from_secs(3)).unwrap();
        ws.send(Message::Binary(vec![33, 0, 255].into())).unwrap();
        ws.send(Message::Ping(vec![7, 8].into())).unwrap();
        let (mut packet, mut pong) = (false, false);
        while !packet || !pong {
            match ws.read().unwrap() {
                Message::Binary(bytes) => {
                    assert_eq!(&bytes[..], &[44, 0, 255]);
                    packet = true;
                }
                Message::Pong(bytes) => {
                    assert_eq!(&bytes[..], &[7, 8]);
                    pong = true;
                }
                other => panic!("unexpected fixture frame: {other:?}"),
            }
        }
        flowed.send(()).unwrap();
        assert!(matches!(ws.read(), Ok(Message::Close(_))));
    });
    let mut client = progress_fixture_client(base, address);
    pending_http.recv_timeout(Duration::from_secs(3)).unwrap();
    client.send(vec![44, 0, 255]).unwrap();
    go.send(()).unwrap();
    // HTTP is deliberately blocked until BOTH outbound packet and Pong arrive.
    flow.recv_timeout(Duration::from_secs(2)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if let Some(NetEvent::Packet(bytes)) = client.try_recv() {
            assert_eq!(bytes, [33, 0, 255]);
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(IO_TICK);
    }
    // Several short polling intervals pass while the same request is in flight.
    std::thread::sleep(Duration::from_millis(70));
    assert!(!client.finished.load(Ordering::Acquire));
    release.send(()).unwrap();
    loop {
        if let Some(NetEvent::Authenticated(account)) = client.try_recv() {
            assert_eq!(account.progress["A"], 2);
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    client.close();
    terminal(&client);
    assert_eq!(http_fixture.join().unwrap().len(), 2);
    ws_fixture.join().unwrap();
}

#[test]
fn net_close_and_logout_retain_admission_until_owned_delayed_http_drains_after_drop() {
    let _guard = WORKER_TEST_LOCK.lock().unwrap();
    let (started, pending_http) = bounded(1);
    let (release, wait) = bounded(1);
    let mut reply = Reply::json("GET", "/api/account", json!({"username":"fixture-user"}));
    reply.gate = Some((started, wait));
    // Cancellation after the response prevents the second profile request.
    let (base, http_fixture) = fixtures::http(vec![reply]);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (closed, socket_closed) = bounded(1);
    let ws_fixture = std::thread::spawn(move || {
        let mut ws = tungstenite::accept(fixtures::accept(&listener)).unwrap();
        assert!(matches!(ws.read(), Ok(Message::Close(_))));
        closed.send(()).unwrap();
    });
    let mut client = progress_fixture_client(base, address);
    pending_http.recv_timeout(Duration::from_secs(3)).unwrap();
    let start = Instant::now();
    client.close();
    client.logout().unwrap();
    drop(client);
    assert!(start.elapsed() < Duration::from_millis(100));
    socket_closed.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(admission::active(&options().data_dir));
    assert_eq!(
        NativeClient::connect(options()).err().unwrap(),
        "network worker still active"
    );
    release.send(()).unwrap();
    assert_eq!(http_fixture.join().unwrap().len(), 1);
    ws_fixture.join().unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while admission::active(&options().data_dir) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(IO_TICK);
    }
}

#[cfg(windows)]
#[test]
fn net_logout_removes_cache_before_return_and_stale_worker_cannot_resurrect_after_drop() {
    let _guard = WORKER_TEST_LOCK.lock().unwrap();
    let mut opts = options();
    opts.data_dir =
        std::env::temp_dir().join(format!("evades-logout-drop-fixture-{}", std::process::id()));
    let dir = opts.data_dir.clone();
    let (saved, ready) = bounded(1);
    let (release, wait) = bounded(1);
    let (attempted, result) = bounded(1);
    let mut client = NativeClient::spawn(opts, move |opts, _, _, _, _, cache| {
        // Independent false cancel models a stale save that has already passed
        // Http's cancel check. Cache invalidation itself must forbid its commit.
        let mut http = Http::fixture("http://127.0.0.1:1", Arc::new(AtomicBool::new(false)));
        http.fixture_cache(cache);
        http.cookies = crate::auth::Cookies {
            session: "synthetic-session".into(),
            csrf_token: "synthetic-csrf".into(),
        };
        http.save(&opts.data_dir)?;
        saved.send(()).unwrap();
        wait.recv_timeout(Duration::from_secs(3)).unwrap();
        attempted.send(http.save(&opts.data_dir)).unwrap();
        Ok(())
    })
    .unwrap();
    ready.recv_timeout(Duration::from_secs(3)).unwrap();
    client.close();
    assert!(
        dir.join("session.dpapi").exists(),
        "normal close must retain cache"
    );
    client.logout().unwrap();
    assert!(
        !dir.join("session.dpapi").exists(),
        "logout must remove before return"
    );
    drop(client);
    release.send(()).unwrap();
    assert_eq!(
        result
            .recv_timeout(Duration::from_secs(3))
            .unwrap()
            .unwrap_err(),
        "session cache invalidated"
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    while admission::active(&dir) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(IO_TICK);
    }
    assert!(!dir.join("session.dpapi").exists());
    assert!(!dir.join("session.dpapi.tmp").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn net_logout_reports_cache_removal_failure_but_still_cancels() {
    let _guard = WORKER_TEST_LOCK.lock().unwrap();
    let mut opts = options();
    opts.data_dir = std::env::temp_dir().join(format!(
        "evades-logout-error-fixture-{}",
        std::process::id()
    ));
    let dir = opts.data_dir.clone();
    std::fs::create_dir_all(dir.join("session.dpapi")).unwrap();
    let mut client = NativeClient::spawn(opts, |_, _, _, _, cancel, _| {
        while !cancel.load(Ordering::Acquire) {
            std::thread::sleep(IO_TICK);
        }
        cancelled(&cancel)
    })
    .unwrap();
    assert_eq!(client.logout().unwrap_err(), "cannot remove session cache");
    assert!(client.cancel.load(Ordering::Acquire));
    terminal_scoped(&client, &dir);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn net_distinct_cache_scopes_run_independently_and_close_retains_own_scope() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    let make_options = |scope: &std::path::Path| ConnectOptions {
        data_dir: scope.to_path_buf(),
        ..options()
    };
    let (release_a, wait_a) = bounded(1);
    let (release_b, wait_b) = bounded(1);
    let (started, ready) = bounded(2);
    let started_a = started.clone();
    let mut client_a = NativeClient::spawn(make_options(&a), move |_, _, _, _, _, _| {
        started_a.send(()).unwrap();
        wait_a.recv_timeout(Duration::from_secs(6)).unwrap();
        Ok(())
    })
    .unwrap();
    let client_b = NativeClient::spawn(make_options(&b), move |_, _, _, _, _, _| {
        started.send(()).unwrap();
        wait_b.recv_timeout(Duration::from_secs(6)).unwrap();
        Ok(())
    })
    .unwrap();
    for _ in 0..2 {
        ready.recv_timeout(Duration::from_secs(3)).unwrap();
    }
    assert!(admission::active(&a));
    assert!(admission::active(&b));
    assert_eq!(
        NativeClient::invalidate_cache(&a).unwrap_err(),
        "network worker still active"
    );
    let idle = dir.path().join("idle");
    std::fs::create_dir(&idle).unwrap();
    std::fs::write(idle.join("session.dpapi"), b"synthetic-cache").unwrap();
    NativeClient::invalidate_cache(&idle).unwrap();
    assert!(!idle.join("session.dpapi").exists());
    assert!(!admission::active(&idle));
    let alias_a = a.join("unused").join("..");
    assert_eq!(
        NativeClient::spawn(make_options(&alias_a), |_, _, _, _, _, _| Ok(()))
            .err()
            .unwrap(),
        "network worker still active"
    );
    client_a.close();
    drop(client_a);
    assert_eq!(
        NativeClient::spawn(make_options(&a), |_, _, _, _, _, _| Ok(()))
            .err()
            .unwrap(),
        "network worker still active"
    );
    assert_eq!(
        NativeClient::invalidate_cache(&a).unwrap_err(),
        "network worker still active"
    );
    // Draining A has no effect on B's cancellation or usable outbound queue.
    client_b.send(vec![4]).unwrap();
    release_a.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while admission::active(&a) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(IO_TICK);
    }
    assert!(admission::active(&b));
    let replacement = NativeClient::spawn(make_options(&a), |_, _, _, _, _, _| Ok(())).unwrap();
    terminal_scoped(&replacement, &a);
    client_b.send(vec![5]).unwrap();
    release_b.send(()).unwrap();
    terminal_scoped(&client_b, &b);
}
