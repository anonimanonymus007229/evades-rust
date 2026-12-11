use evades_proto::{self as proto, ClientPayload, MouseDown, entity_type, hero_type};
use evades_server::serve;
use evades_sim::{region_simulation::RegionSimulation, regions::Catalog};
use std::{
    net::TcpListener,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use tungstenite::{Message, WebSocket, stream::MaybeTlsStream};

struct Guard(
    Arc<AtomicBool>,
    Option<thread::JoinHandle<Result<(), String>>>,
);
impl Drop for Guard {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
        if let Some(t) = self.1.take() {
            let _ = t.join();
        }
    }
}
type Socket = WebSocket<MaybeTlsStream<std::net::TcpStream>>;
fn join(url: &str, hero: i32) -> (Socket, proto::Frame) {
    let (mut ws, _) = tungstenite::connect(url).unwrap();
    if let MaybeTlsStream::Plain(s) = ws.get_mut() {
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    }
    let hello = proto::decode_connection_payload(&ws.read().unwrap().into_data()).unwrap();
    assert!(hello.error.is_empty());
    let mut p = ClientPayload::default();
    p.hero_selection = hero;
    p.set(ClientPayload::FIELD_HERO_SELECTION);
    ws.send(Message::Binary(
        proto::encode_client_payload(&p).unwrap().into(),
    ))
    .unwrap();
    let frame = read_frame(&mut ws);
    assert!(frame.complete && frame.has_self_id && frame.has_area);
    (ws, frame)
}
fn read_frame(ws: &mut Socket) -> proto::Frame {
    loop {
        if let Message::Binary(bytes) = ws.read().unwrap() {
            return proto::decode_frame(&bytes).unwrap();
        }
    }
}
#[test]
fn two_clients_share_one_simulation_and_receive_incremental_frames() {
    let c = Catalog::load().unwrap();
    let sim = RegionSimulation::new(c.region("Central Core").unwrap(), 42).unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let url = format!(
        "ws://{}/api/game/connect?backend=0&game=0",
        listener.local_addr().unwrap()
    );
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    let _guard = Guard(stop, Some(thread::spawn(move || serve(listener, sim, s))));
    let (mut a, first) = join(&url, hero_type::SHADE);
    let (mut b, second) = join(&url, hero_type::MORFE);
    assert!(first.has_map && first.map_complete && first.map_areas.len() == 41);
    assert_ne!(first.self_id, second.self_id);
    assert!(
        second
            .entities
            .iter()
            .any(|e| e.id == first.self_id as i32 && e.entity_type == entity_type::PLAYER)
    );
    let x = first
        .entities
        .iter()
        .find(|e| e.id == first.self_id as i32)
        .unwrap()
        .x;
    let mut command = ClientPayload::default();
    command.sequence = 1;
    command.set(ClientPayload::FIELD_SEQUENCE);
    let mut mouse = MouseDown::default();
    mouse.updated = true;
    mouse.x = 150;
    mouse.set(MouseDown::FIELD_UPDATED);
    mouse.set(MouseDown::FIELD_X);
    command.mouse_down = Some(Box::new(mouse));
    command.set(ClientPayload::FIELD_MOUSE_DOWN);
    a.send(Message::Binary(
        proto::encode_client_payload(&command).unwrap().into(),
    ))
    .unwrap();
    let mut moved = false;
    for _ in 0..120 {
        let frame = read_frame(&mut a);
        assert!(!frame.complete);
        if frame.sequence == 1
            && (frame
                .entities
                .iter()
                .any(|e| e.id == first.self_id as i32 && e.x > x)
                || frame
                    .packed
                    .iter()
                    .any(|e| e.id == first.self_id && e.has_x && e.x > x))
        {
            moved = true;
            break;
        }
    }
    assert!(moved);
    let mut ping = ClientPayload::default();
    ping.ping = 123;
    ping.set(ClientPayload::FIELD_PING);
    b.send(Message::Binary(
        proto::encode_client_payload(&ping).unwrap().into(),
    ))
    .unwrap();
    assert!((0..120).any(|_| {
        let f = read_frame(&mut b);
        f.has_pong && f.pong == 123
    }));
    a.close(None).unwrap();
    assert!((0..120).any(|_| {
        read_frame(&mut b)
            .entities
            .iter()
            .any(|e| e.id == first.self_id as i32 && e.removed)
    }));
}

fn say(ws: &mut Socket, sequence: i32, message: &str) {
    let mut p = ClientPayload::default();
    p.sequence = sequence;
    p.message = message.into();
    p.set(ClientPayload::FIELD_SEQUENCE);
    p.set(ClientPayload::FIELD_MESSAGE);
    ws.send(Message::Binary(
        proto::encode_client_payload(&p).unwrap().into(),
    ))
    .unwrap();
}
#[track_caller]
fn until(ws: &mut Socket, mut predicate: impl FnMut(&proto::Frame) -> bool) -> proto::Frame {
    for _ in 0..180 {
        let frame = read_frame(ws);
        if predicate(&frame) {
            return frame;
        }
    }
    panic!("expected frame did not arrive");
}
fn has_text(f: &proto::Frame, text: &str) -> bool {
    f.has_chat && f.chat.messages.iter().any(|m| m.text.contains(text))
}
#[test]
fn chat_commands_route_private_messages_and_control_local_runs() {
    use proto::chat_message_style::MESSAGE_STYLE_PRIVATE_MESSAGE;
    let catalog = Catalog::load().unwrap();
    let sim = RegionSimulation::new(catalog.region("Central Core").unwrap(), 42).unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let url = format!("ws://{}/api/game/connect", listener.local_addr().unwrap());
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    let _guard = Guard(stop, Some(thread::spawn(move || serve(listener, sim, s))));
    let (mut a, first) = join(&url, hero_type::SHADE);
    let (mut b, second) = join(&url, hero_type::MORFE);
    let (mut c, _) = join(&url, hero_type::RIME);
    say(&mut a, 1, "public-one");
    until(&mut a, |f| has_text(f, "public-one"));
    until(&mut b, |f| has_text(f, "public-one"));
    until(&mut c, |f| has_text(f, "public-one"));
    say(&mut a, 2, "/w LocalPlayer2 private-one");
    let f = until(&mut b, |f| has_text(f, "private-one"));
    assert!(f.chat.messages.iter().any(|m|m.style.contains(&MESSAGE_STYLE_PRIVATE_MESSAGE)&&m.sender=="LocalPlayer1"));
    until(&mut a, |f| has_text(f, "private-one"));
    say(&mut b, 1, "/r private-reply");
    until(&mut a, |f| has_text(f, "private-reply"));
    say(&mut a, 3, "public-two");
    until(&mut c, |f| {
        assert!(!has_text(f, "private-one") && !has_text(f, "private-reply"));
        has_text(f, "public-two")
    });
    say(&mut b, 2, "/block localplayer1");
    let f = until(&mut b, |f| has_text(f, "Blocked LocalPlayer1"));
    assert_eq!(f.chat.blocked_usernames, vec!["LocalPlayer1"]);
    say(&mut b, 3, "/blocked");
    until(&mut b, |f| has_text(f, "localplayer1"));
    say(&mut a, 4, "blocked-public");
    say(&mut a, 5, "/msg LocalPlayer2 blocked-private");
    until(&mut a, |f| has_text(f, "could not be delivered"));
    say(&mut c, 1, "public-three");
    until(&mut b, |f| {
        assert!(!has_text(f, "blocked-public") && !has_text(f, "blocked-private"));
        has_text(f, "public-three")
    });
    say(&mut b, 4, "/unblock LocalPlayer1");
    until(&mut b, |f| has_text(f, "Unblocked LocalPlayer1"));
    say(&mut a, 6, "public-four");
    until(&mut b, |f| has_text(f, "public-four"));
    say(&mut a, 7, "/warp ww");
    let warped = until(&mut a, |f| {
        f.has_area && f.area.region_name == "Wacky Wonderland"
    });
    assert!(warped.complete && warped.has_map);
    assert_eq!(warped.self_id, first.self_id);
    say(&mut a, 8, "/warp cc");
    until(&mut a, |f| {
        f.has_area && f.area.region_name == "Central Core"
    });
    say(&mut a, 9, "/warp \"Wacky Wonderland\"");
    until(&mut a, |f| {
        f.has_area && f.area.region_name == "Wacky Wonderland"
    });
    say(&mut a, 10, "/warp Sparkling Shrine");
    until(&mut a, |f| {
        f.has_area && f.area.region_name == "Sparkling Shrine"
    });
    say(&mut a, 11, "/spec LocalPlayer2");
    let viewed = until(&mut a, |f| f.spectating);
    assert_eq!(viewed.self_id, second.self_id);
    assert_eq!(viewed.sequence, 11);
    say(&mut a, 12, "/spectate stop");
    let own = until(&mut a, |f| !f.spectating && f.has_area);
    assert_eq!(own.self_id, first.self_id);
    assert_eq!(own.area.region_name, "Sparkling Shrine");
    say(&mut a, 13, "/restart Magmax");
    let reset = until(&mut a, |f| {
        f.complete && f.has_self_id && f.self_id != first.self_id
    });
    assert!(
        reset.entities.iter().any(|e| e.id == reset.self_id as i32
            && e.hero_type == hero_type::MAGMAX
            && e.level == 1)
    );
    say(&mut a, 14, "/rules");
    let rules = until(&mut a, |f| has_text(f, "General game rules:"));
    assert_eq!(
        rules
            .chat
            .messages
            .iter()
            .map(|m| m.text.as_str())
            .collect::<Vec<_>>(),
        vec![
            "General game rules:",
            "Do not harass, excessively bother or provoke players in the chat.",
            "Do not use slurs or obscene language in chat or in game names.",
            "Do not excessively spam or advertise in chat.",
            "Respect all players!",
            "Use common sense: these rules aren't exclusive.",
        ]
    );
    assert!(rules.chat.messages.iter().all(|m| {
        m.style
            .contains(&proto::chat_message_style::MESSAGE_STYLE_SERVER_INFO)
    }));
    say(&mut a, 15, "/ff");
    let ended = until(&mut a, |f| f.complete && !f.has_self_id);
    assert!(has_text(&ended, "Run ended."));
    assert!(ended.entities.is_empty());
}
