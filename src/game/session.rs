//! Headless game protocol state. No window, account storage UI, or input device dependencies.
//!
//! Callers supply monotonic seconds and decide reconnect/account persistence policy.
//! Distinct cache directories admit independent native transports; a directory is
//! exclusively owned until its worker finishes, including cancellation cleanup.
use crate::{
    net::{Auth, ConnectOptions, NativeClient, NetEvent},
    proto::{self, ClientPayload},
    self_prediction::SelfPrediction,
    world::World,
};

#[derive(Default)]
pub struct GameSession {
    pub(crate) world: World,
    pub(crate) prediction: SelfPrediction,
    pub(crate) transport: Option<NativeClient>,
    pub(crate) pending_auth: Option<Auth>,
    pub(crate) next_connect: f64,
    pub(crate) connect_deadline: f64,
    pub(crate) closing: bool,
    pub(crate) handshake: bool,
    pub(crate) joined: bool,
    pub(crate) sequence: i32,
    pub(crate) join_at: f64,
    pub(crate) last_send: f64,
    pub(crate) last_ping: f64,
    pub(crate) ping_nonce: i32,
    pub(crate) ping_at: f64,
    pub(crate) ping_ms: f32,
}

/// Protocol outcomes; the frontend decides how to present settings and failures.
pub enum PacketOutcome {
    Ready {
        username: String,
        settings: Option<Box<proto::Settings>>,
    },
    RateLimited,
    Rejected,
    Frame,
}

/// A terminal event has already released session ownership of the finished worker.
/// `was_closing` lets callers distinguish intentional shutdown from connection loss.
pub enum SessionEvent {
    Network(NetEvent),
    Disconnected { reason: String, was_closing: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Handshake {
    Ready,
    RateLimited,
    Rejected,
}
pub(crate) fn handshake_result(error: &str) -> Handshake {
    if error.contains("Rate limited.") {
        Handshake::RateLimited
    } else if error.is_empty() {
        Handshake::Ready
    } else {
        Handshake::Rejected
    }
}

impl GameSession {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn world(&self) -> &World {
        &self.world
    }
    pub fn prediction(&self) -> &SelfPrediction {
        &self.prediction
    }
    pub fn is_ready(&self) -> bool {
        self.handshake && !self.closing
    }
    pub fn is_joined(&self) -> bool {
        self.joined
    }
    pub fn sequence(&self) -> i32 {
        self.sequence
    }
    pub fn ping_ms(&self) -> f32 {
        self.ping_ms
    }
    pub fn tick(&mut self, dt: f32) {
        self.world.tick(dt);
    }
    pub fn update_prediction(&mut self, now: f64, dt: f32, enabled: bool) {
        self.prediction
            .update(&mut self.world, now, dt, enabled, self.ping_ms);
    }

    /// Reset a run without dropping a worker that may still be writing its cache.
    pub(crate) fn reset(&mut self) {
        self.handshake = false;
        self.joined = false;
        self.sequence = 0;
        self.ping_at = 0.;
        self.world.reset();
        self.prediction.reset();
    }
    pub fn close(&mut self) {
        if let Some(t) = &mut self.transport {
            t.close();
            self.closing = true;
        }
        self.reset();
    }
    /// Invalidate this worker's account cache before cancellation; never join the worker.
    /// `None` means no worker exists and the caller must remove any persisted cache itself.
    pub fn logout_transport(&mut self) -> Option<Result<(), String>> {
        let result = self.transport.as_mut().map(NativeClient::logout);
        // Invalidation may fail, but cancellation and run teardown must still occur.
        // Retain the worker until its terminal event, exactly as for ordinary close.
        self.close();
        result
    }
    /// Start a native worker only after the previous terminal event has been drained.
    pub fn open(&mut self, options: ConnectOptions) -> Result<(), String> {
        if self.transport.is_some() {
            return Err("network worker still active".into());
        }
        self.transport = Some(NativeClient::connect(options)?);
        self.closing = false;
        Ok(())
    }
    /// Drain native events without requiring callers to manage worker ownership.
    /// Closing workers are retained until their terminal event; other late events
    /// are discarded. Terminal delivery detaches the finished worker automatically.
    pub fn poll_event(&mut self) -> Option<SessionEvent> {
        let event = self.poll_network_event()?;
        Some(match event {
            NetEvent::Disconnected(reason) => SessionEvent::Disconnected {
                reason,
                was_closing: self.disconnected(),
            },
            event => SessionEvent::Network(event),
        })
    }
    // App applies its own reconnect policy, including synthetic connection-loss
    // tests, through disconnected(). External callers use the safe wrapper above.
    pub(crate) fn poll_network_event(&self) -> Option<NetEvent> {
        for _ in 0..128 {
            let event = self.transport.as_ref()?.try_recv()?;
            if !self.closing || matches!(event, NetEvent::Disconnected(_)) {
                return Some(event);
            }
        }
        None
    }
    pub(crate) fn disconnected(&mut self) -> bool {
        let was_closing = self.closing;
        self.transport = None;
        self.closing = false;
        if !was_closing {
            self.handshake = false;
            self.joined = false;
        }
        was_closing
    }
    pub fn apply_packet(&mut self, bytes: &[u8], now: f64) -> Result<PacketOutcome, &'static str> {
        self.apply_packet_observed(bytes, now, |_, _| (), |(), _, _| {})
    }
    /// Same as `apply_packet`, but invokes hooks immediately before and after
    /// `World::apply` without double-decoding frames or leaking prediction state.
    pub fn apply_packet_observed<T>(
        &mut self,
        bytes: &[u8],
        now: f64,
        before_apply: impl FnOnce(&World, &proto::Frame) -> T,
        after_apply: impl FnOnce(T, &World, &proto::Frame),
    ) -> Result<PacketOutcome, &'static str> {
        if !self.handshake {
            let cp = proto::decode_connection_payload(bytes)
                .map_err(|_| "Invalid game handshake. Play again to reconnect, or log out.")?;
            match handshake_result(&cp.error) {
                Handshake::RateLimited => return Ok(PacketOutcome::RateLimited),
                Handshake::Rejected => return Ok(PacketOutcome::Rejected),
                Handshake::Ready => {}
            }
            self.handshake = true;
            return Ok(PacketOutcome::Ready {
                username: cp.username,
                settings: cp.settings,
            });
        }
        let mut f = proto::decode_frame(bytes).map_err(|_| "Game frame decode failed")?;
        if f.has_pong && f.pong == self.ping_nonce as u32 && self.ping_at > 0. {
            self.ping_ms = ((now - self.ping_at) * 1000.) as f32;
            self.ping_at = 0.;
        }
        for m in &mut f.chat.messages {
            truncate_utf8(&mut m.sender, 128);
            truncate_utf8(&mut m.text, 4096);
        }
        let state = before_apply(&self.world, &f);
        self.world.apply(&mut f);
        after_apply(state, &self.world, &f);
        self.prediction.observe(&f, &mut self.world, now);
        Ok(PacketOutcome::Frame)
    }
    /// Commit sequence and prediction only after the transport accepts the bytes.
    pub fn transmit(
        &mut self,
        payload: ClientPayload,
        sequenced: bool,
        now: f64,
    ) -> Result<(), String> {
        self.submit(payload, sequenced, now, |transport, bytes| {
            transport
                .as_ref()
                .ok_or_else(|| "Not connected".to_owned())?
                .send(bytes)
        })
    }
    fn submit(
        &mut self,
        mut payload: ClientPayload,
        sequenced: bool,
        now: f64,
        send: impl FnOnce(&Option<NativeClient>, Vec<u8>) -> Result<(), String>,
    ) -> Result<(), String> {
        if sequenced {
            payload.sequence = self.sequence.wrapping_add(1);
            payload.set(ClientPayload::FIELD_SEQUENCE);
        }
        let bytes = proto::encode_client_payload(&payload)
            .map_err(|_| "Cannot encode game input".to_owned())?;
        send(&self.transport, bytes)?;
        if sequenced {
            self.sequence = payload.sequence;
            self.prediction.record_sent(&payload, now);
            self.last_send = now;
        }
        Ok(())
    }
    /// A pure sequence-zero join is accepted once per fresh run, never retried after success.
    pub fn join(&mut self, hero: i32, now: f64) -> Result<(), String> {
        if !self.is_ready() {
            return Err("Game handshake not ready".into());
        }
        if self.joined {
            return Ok(());
        }
        self.transmit(join_payload(hero), false, now)?;
        self.joined = true;
        self.sequence = 0;
        self.join_at = now;
        Ok(())
    }
    pub fn ping(&mut self, now: f64) -> Result<(), String> {
        self.ping_nonce = self.ping_nonce.wrapping_add(1).max(1);
        self.transmit(ping_payload(self.ping_nonce), false, now)?;
        self.last_ping = now;
        self.ping_at = now;
        Ok(())
    }
}
fn truncate_utf8(text: &mut String, max: usize) {
    let mut end = max.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
}
pub(crate) fn join_payload(hero: i32) -> ClientPayload {
    let mut p = ClientPayload::default();
    p.sequence = 0;
    p.hero_selection = hero;
    p.set(ClientPayload::FIELD_SEQUENCE);
    p.set(ClientPayload::FIELD_HERO_SELECTION);
    p
}
pub(crate) fn ping_payload(nonce: i32) -> ClientPayload {
    let mut p = ClientPayload::default();
    p.sequence = 0;
    p.ping = nonce;
    p.set(ClientPayload::FIELD_SEQUENCE);
    p.set(ClientPayload::FIELD_PING);
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reset_clears_run_state() {
        let mut s = GameSession::new();
        s.handshake = true;
        s.joined = true;
        s.sequence = 42;
        s.ping_at = 1.;
        s.reset();
        assert!(!s.is_ready());
        assert!(!s.is_joined());
        assert_eq!(s.sequence(), 0);
        assert_eq!(s.ping_at, 0.);
        assert_eq!(s.prediction().pending_count(), 0);
        assert!(s.world().own().is_none());
    }
    #[test]
    fn submission_accounting_requires_acceptance() {
        let mut s = GameSession::new();
        s.sequence = 7;
        s.update_prediction(0., 0., true);
        assert!(s.transmit(ClientPayload::default(), true, 1.).is_err());
        assert_eq!(s.sequence(), 7);
        assert_eq!(s.prediction().pending_count(), 0);
        assert_eq!(s.last_send, 0.);
        s.submit(ClientPayload::default(), true, 2., |_, bytes| {
            assert!(!bytes.is_empty());
            Ok(())
        })
        .unwrap();
        assert_eq!(s.sequence(), 8);
        assert_eq!(s.prediction().pending_count(), 1);
        assert_eq!(s.last_send, 2.);
    }
    #[test]
    fn handshake_and_frame_apply_without_ui() {
        use crate::proto::Codec;
        let mut s = GameSession::new();
        let mut cp = proto::ConnectionPayload::default();
        cp.username = "headless".into();
        cp.set(proto::ConnectionPayload::FIELD_USERNAME);
        assert!(
            matches!(s.apply_packet(&cp.to_bytes().unwrap(), 1.).unwrap(), PacketOutcome::Ready { username, .. } if username == "headless")
        );
        let mut bytes = vec![4, 16 | 32, 0, 0];
        // Sequence precedes optional fields selected by the frame flags.
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&30f32.to_le_bytes());
        bytes.extend_from_slice(&9u32.to_le_bytes());
        // Empty entity, global entity, and debug object lists are mandatory.
        bytes.extend_from_slice(&[0; 12]);
        s.ping_nonce = 9;
        s.ping_at = 1.;
        assert!(matches!(
            s.apply_packet(&bytes, 1.05).unwrap(),
            PacketOutcome::Frame
        ));
        assert_eq!(s.world().tick_rate, 30.);
        assert!((s.ping_ms() - 50.).abs() < 0.01);
        assert_eq!(s.ping_at, 0.);
    }
    #[test]
    fn sessions_keep_protocol_world_and_reset_independent() {
        use crate::proto::Codec;
        let mut first = GameSession::new();
        let mut second = GameSession::new();
        let handshake = proto::ConnectionPayload::default().to_bytes().unwrap();
        first.apply_packet(&handshake, 1.).unwrap();
        second.apply_packet(&handshake, 1.).unwrap();
        let mut frame = vec![4, 16, 0, 0];
        frame.extend_from_slice(&0u32.to_le_bytes());
        frame.extend_from_slice(&60f32.to_le_bytes());
        frame.extend_from_slice(&[0; 12]);
        first.apply_packet(&frame, 2.).unwrap();
        assert_eq!(first.world().tick_rate, 60.);
        assert_eq!(second.world().tick_rate, 30.);
        first.sequence = 7;
        second.sequence = 11;
        first.close();
        assert!(!first.is_ready());
        assert_eq!(first.sequence(), 0);
        assert!(second.is_ready());
        assert_eq!(second.sequence(), 11);
    }
    #[test]
    fn malformed_packet_does_not_complete_handshake() {
        let mut s = GameSession::new();
        assert!(s.apply_packet(&[], 1.).is_err());
        assert!(!s.is_ready());
    }
}
