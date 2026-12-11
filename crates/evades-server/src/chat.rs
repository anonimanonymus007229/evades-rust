//! Session-scoped chat routing. Private messages never enter a public frame.
use evades_proto::{Chat, ChatMessage, chat_message_style as style};
use evades_sim::{
    definitions,
    simulation::{EntityId, Game},
};
use std::collections::{BTreeMap, BTreeSet};

const MAX_PENDING: usize = 128;
const MAX_BLOCKED: usize = 256;
const HELP: &[&str] = &[
    "/block <username>: block a user in chat.",
    "/blocked: list blocked users.",
    "/message, /msg, /whisper, /w <username> <message>: direct message.",
    "/reply, /r <message>: reply to your latest direct message.",
    "/reset, /restart <hero name/random>: restart your run.",
    "/rules: display local game and chat guidelines.",
    "/spectate, /spec <player/stop>: watch another player or return.",
    "/surrender, /forfeit, /ff, /disconnect, /dc: end your run.",
    "/unblock <username>: unblock a user.",
    "/warp <region/random>: go to a region's starting area (e.g. /warp ww).",
];

#[derive(Default)]
struct Peer {
    player: Option<EntityId>,
    blocked: BTreeSet<String>,
    reply: Option<String>,
    pending: Chat,
    spectate: Option<String>,
}
#[derive(Default)]
pub(crate) struct Hub {
    peers: BTreeMap<String, Peer>,
    next_id: i32,
    random_serial: usize,
}
pub(crate) enum Action {
    None,
    Reset(EntityId),
    Surrender,
    ViewChanged,
}
fn username(s: &str) -> String {
    s.trim().trim_matches('"').to_ascii_lowercase()
}
fn split_arg(s: &str) -> Option<(&str, &str)> {
    let s = s.trim_start();
    if let Some(rest) = s.strip_prefix('"') {
        let (first, rest) = rest.split_once('"')?;
        if first.is_empty() {
            return None;
        }
        Some((first, rest.trim_start()))
    } else {
        let n = s.find(char::is_whitespace).unwrap_or(s.len());
        (n > 0).then(|| (&s[..n], s[n..].trim_start()))
    }
}
impl Hub {
    pub fn register(&mut self, name: &str) {
        self.peers.insert(name.into(), Peer::default());
    }
    pub fn unregister(&mut self, name: &str) {
        self.peers.remove(name);
    }
    pub fn set_player(&mut self, name: &str, id: Option<EntityId>) {
        if let Some(p) = self.peers.get_mut(name) {
            p.player = id;
            p.spectate = None;
        }
    }
    fn find(&self, name: &str) -> Option<String> {
        self.peers
            .keys()
            .find(|n| username(n) == username(name))
            .cloned()
    }
    pub fn target(&mut self, name: &str) -> Option<EntityId> {
        let target = self.peers.get(name)?.spectate.clone()?;
        if let Some(id) = self.peers.get(&target).and_then(|p| p.player) {
            Some(id)
        } else {
            self.peers.get_mut(name)?.spectate = None;
            self.info(name, "Spectated player left; returned to your player.");
            None
        }
    }
    pub fn is_spectating(&self, name: &str) -> bool {
        self.peers.get(name).is_some_and(|p| p.spectate.is_some())
    }
    pub fn take(&mut self, name: &str) -> Option<Chat> {
        let p = self.peers.get_mut(name)?;
        let c = std::mem::take(&mut p.pending);
        (!c.messages.is_empty()
            || !c.blocked_usernames.is_empty()
            || !c.unblocked_usernames.is_empty()
            || !c.removed_senders.is_empty())
        .then_some(c)
    }
    fn message(&mut self, sender: &str, text: &str, kind: i32) -> ChatMessage {
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let mut m = ChatMessage::default();
        m.id = self.next_id;
        m.sender = sender.into();
        m.text = text.into();
        m.style.push(kind);
        for f in [
            ChatMessage::FIELD_ID,
            ChatMessage::FIELD_SENDER,
            ChatMessage::FIELD_TEXT,
            ChatMessage::FIELD_STYLE,
        ] {
            m.set(f);
        }
        m
    }
    fn deliver(&mut self, to: &str, m: ChatMessage) {
        if let Some(p) = self.peers.get_mut(to) {
            if p.pending.messages.len() >= MAX_PENDING {
                p.pending.messages.remove(0);
            }
            p.pending.messages.push(m);
            p.pending.set(Chat::FIELD_MESSAGES);
        }
    }
    fn info(&mut self, to: &str, text: &str) {
        let m = self.message("", text, style::MESSAGE_STYLE_SERVER_INFO);
        self.deliver(to, m);
    }
    fn warning(&mut self, to: &str, text: &str) {
        let m = self.message("", text, style::MESSAGE_STYLE_SERVER_WARNING);
        self.deliver(to, m);
    }
    fn direct(&mut self, from: &str, to: &str, text: &str) {
        let Some(to) = self.find(to) else {
            self.warning(from, "Player not found.");
            return;
        };
        if self.peers[&to].player.is_none() {
            self.warning(from, "Player is not in a run.");
            return;
        }
        if to == from {
            self.warning(from, "Cannot message yourself.");
            return;
        }
        if text.is_empty() {
            self.warning(from, "Message is empty.");
            return;
        }
        if self.peers[&to].blocked.contains(&username(from))
            || self.peers[from].blocked.contains(&username(&to))
        {
            self.warning(from, "Direct message could not be delivered.");
            return;
        }
        let m = self.message(from, text, style::MESSAGE_STYLE_PRIVATE_MESSAGE);
        self.deliver(&to, m);
        let m = self.message(
            from,
            &format!("To {to}: {text}"),
            style::MESSAGE_STYLE_PRIVATE_MESSAGE,
        );
        self.deliver(from, m);
        self.peers.get_mut(&to).unwrap().reply = Some(from.into());
        self.peers.get_mut(from).unwrap().reply = Some(to);
    }
    pub fn handle<G: Game>(
        &mut self,
        game: &mut G,
        name: &str,
        id: EntityId,
        text: &str,
    ) -> Action {
        let text = text.trim();
        if text.is_empty() {
            return Action::None;
        }
        if text.len() > 200 || text.chars().any(char::is_control) {
            self.warning(
                name,
                "Messages must be at most 200 bytes and contain no control characters.",
            );
            return Action::None;
        }
        if !text.starts_with('/') {
            let m = self.message(name, text, style::MESSAGE_STYLE_NORMAL);
            for p in self.peers.values_mut() {
                if p.player.is_some() && !p.blocked.contains(&username(name)) {
                    if p.pending.messages.len() >= MAX_PENDING {
                        p.pending.messages.remove(0);
                    }
                    p.pending.messages.push(m.clone());
                    p.pending.set(Chat::FIELD_MESSAGES);
                }
            }
            return Action::None;
        }
        let (command, args) = split_arg(text).unwrap();
        match command.to_ascii_lowercase().as_str() {
            "/help" => {
                for line in HELP {
                    self.info(name, line);
                }
            }
            "/rules" => {
                for line in [
                    "General game rules:",
                    "Do not harass, excessively bother or provoke players in the chat.",
                    "Do not use slurs or obscene language in chat or in game names.",
                    "Do not excessively spam or advertise in chat.",
                    "Respect all players!",
                    "Use common sense: these rules aren't exclusive.",
                ] {
                    self.info(name, line);
                }
            }
            "/block" | "/unblock" => {
                let Some((target, rest)) = split_arg(args) else {
                    self.warning(name, "Usage: /block or /unblock <username>");
                    return Action::None;
                };
                if !rest.is_empty() || username(target) == username(name) {
                    self.warning(name, "Invalid username.");
                    return Action::None;
                }
                let target = self.find(target).unwrap_or_else(|| target.into());
                let key = username(&target);
                let p = self.peers.get_mut(name).unwrap();
                if command.eq_ignore_ascii_case("/block") {
                    if p.blocked.len() >= MAX_BLOCKED && !p.blocked.contains(&key) {
                        self.warning(name, "Block list is full.");
                        return Action::None;
                    }
                    p.blocked.insert(key.clone());
                    p.pending.messages.retain(|m| username(&m.sender) != key);
                    p.pending.blocked_usernames.push(target.clone());
                    p.pending.set(Chat::FIELD_BLOCKED_USERNAMES);
                    p.pending.removed_senders.push(target.clone());
                    p.pending.set(Chat::FIELD_REMOVED_SENDERS);
                    self.info(name, &format!("Blocked {target}."));
                } else {
                    p.blocked.remove(&key);
                    p.pending.unblocked_usernames.push(target.clone());
                    p.pending.set(Chat::FIELD_UNBLOCKED_USERNAMES);
                    self.info(name, &format!("Unblocked {target}."));
                }
            }
            "/blocked" => {
                let list = self.peers[name].blocked.iter().cloned().collect::<Vec<_>>();
                if list.is_empty() {
                    self.info(name, "No blocked users.");
                } else {
                    for chunk in list.chunks(12) {
                        self.info(name, &format!("Blocked: {}", chunk.join(", ")));
                    }
                }
            }
            "/message" | "/msg" | "/whisper" | "/w" => {
                if let Some((to, text)) = split_arg(args) {
                    self.direct(name, to, text);
                } else {
                    self.warning(name, "Usage: /message <username> <message>");
                }
            }
            "/reply" | "/r" => {
                if let Some(to) = self.peers[name].reply.clone() {
                    self.direct(name, &to, args);
                } else {
                    self.warning(name, "No recent direct message.");
                }
            }
            "/warp" => match game.warp(id, args) {
                Ok(region) => {
                    self.peers.get_mut(name).unwrap().spectate = None;
                    self.info(name, &format!("Warped to {region}."));
                    return Action::ViewChanged;
                }
                Err(e) => self.warning(name, &e),
            },
            "/reset" | "/restart" => {
                let query = args.trim().trim_matches('"');
                let roster = definitions::SUPPORTED_HEROES;
                let hero = if query.eq_ignore_ascii_case("random") {
                    self.random_serial = self.random_serial.wrapping_add(1);
                    let mut x =
                        (self.random_serial as u64).wrapping_mul(0x9e3779b97f4a7c15) ^ game.tick();
                    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
                    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
                    roster
                        .get(((x ^ (x >> 31)) % roster.len() as u64) as usize)
                        .map(|(i, _)| *i)
                } else if query.is_empty() {
                    game.snapshot(id)
                        .entities
                        .iter()
                        .find(|e| e.id == id)
                        .map(|e| e.hero_type)
                } else {
                    roster
                        .iter()
                        .find(|(_, name)| name.eq_ignore_ascii_case(query))
                        .map(|(i, _)| *i)
                };
                if let Some(hero) = hero {
                    let spawn = game.default_spawn();
                    match game.spawn_player(hero, name, spawn) {
                        Ok(new) => {
                            game.remove_player(id);
                            self.set_player(name, Some(new));
                            self.info(name, "Session reset.");
                            return Action::Reset(new);
                        }
                        Err(e) => self.warning(name, &e),
                    }
                } else {
                    self.warning(
                        name,
                        "Unknown or unsupported hero. Use /reset <hero name/random>.",
                    );
                }
            }
            "/spectate" | "/spec" => {
                if args.eq_ignore_ascii_case("stop") {
                    self.peers.get_mut(name).unwrap().spectate = None;
                    game.stop_input(id);
                    self.info(name, "Stopped spectating.");
                    return Action::ViewChanged;
                }
                if let Some(to) = self
                    .find(args)
                    .filter(|to| to != name && self.peers[to].player.is_some())
                {
                    game.stop_input(id);
                    self.peers.get_mut(name).unwrap().spectate = Some(to.clone());
                    self.info(name, &format!("Spectating {to}. Use /spec stop to return."));
                    return Action::ViewChanged;
                }
                self.warning(name, "Player not found. Usage: /spectate <player/stop>.");
            }
            "/surrender" | "/forfeit" | "/ff" | "/disconnect" | "/dc" => {
                game.remove_player(id);
                self.set_player(name, None);
                self.info(name, "Run ended.");
                return Action::Surrender;
            }
            _ => self.warning(name, "Unknown command. Use /help."),
        }
        Action::None
    }
}
