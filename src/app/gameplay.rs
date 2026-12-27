use super::*;

impl App {
    pub(in crate::app) fn transmit(
        &mut self,
        payload: ClientPayload,
        sequenced: bool,
        now: f64,
    ) -> bool {
        let capture_input = if sequenced && self.capture.enabled {
            Some((
                self.session.prediction.sent_input().clone(),
                payload.clone(),
            ))
        } else {
            None
        };
        match self.session.transmit(payload, sequenced, now) {
            Ok(()) => {
                if sequenced {
                    if let Some((prev, sent)) = capture_input {
                        self.capture.record_input(
                            &self.session.world,
                            &sent,
                            &prev,
                            self.session.sequence(),
                            now,
                        );
                    }
                    self.input.commands.sent();
                }
                true
            }
            Err(e) => {
                self.status = e;
                false
            }
        }
    }
    pub(in crate::app) fn send_inputs(&mut self, now: f64) {
        if !self.session.handshake || self.session.closing {
            return;
        }
        if self.phase == Phase::Playing && !self.session.joined {
            if let Err(e) = self.session.join(self.config.hero, now) {
                self.status = e;
            }
            return;
        }
        // Keep idle connections alive independently of stats and prediction.
        if now - self.session.last_ping >= 1.
            && let Err(e) = self.session.ping(now)
        {
            self.status = e;
        }
        // Ordinary sequence space starts after the pure sequence-zero join
        // and spawn; menu settings must not leave acknowledgements/history
        // from an earlier sequence epoch ahead of the first gameplay input.
        if self.phase != Phase::Playing || self.session.world.own().is_none() {
            return;
        }
        let due = self.input.commands.mouse_active
            && now - self.session.last_send >= 1. / f64::from(self.session.world.tick_rate.max(1.));
        if !(self.settings_dirty || self.input.commands.changed || due || self.send_chat.is_some())
        {
            return;
        }
        let mut out = ClientPayload::default();
        self.input.append(&mut out);
        if let Some(text) = &self.send_chat {
            out.message = text.clone();
            out.set(ClientPayload::FIELD_MESSAGE);
        }
        if self.settings_dirty {
            match Settings::from_bytes(&self.config.complete_settings_wire(&self.catalog.settings))
            {
                Ok(s) => {
                    out.settings = Some(Box::new(s));
                    out.set(ClientPayload::FIELD_SETTINGS);
                }
                Err(_) => {
                    self.log("Cannot encode complete game settings");
                    return;
                }
            }
        }
        if self.transmit(out, true, now) {
            self.send_chat = None;
            self.settings_dirty = false;
        }
    }
    pub(in crate::app) fn update_summary(&mut self, now: f64) {
        if self.phase != Phase::Playing {
            return;
        }
        if self.local_network && self.session.world.spectating {return;}
        if let Some(own) = self.session.world.own() {
            self.ever_spawned = true;
            self.absent_since = None;
            let e = &own.state;
            if self.local_network && self.local_run_id != Some(e.id) {
                self.local_run_id=Some(e.id);
                self.run_start=now;
                self.config.hero=e.hero_type;
                self.summary.end=Summary::default().end;
            }
            self.summary = Summary {
                level: e.level.max(1),
                rescues: e.rescued_count,
                area: self.session.world.area.number,
                region: self.session.world.area.region_name.clone(),
                survival: e.survival_time,
                active: e.active_time,
                end: self.summary.end,
            };
        } else if self.ever_spawned {
            let since = self.absent_since.get_or_insert(now);
            if (self.local_network&&self.summary.end==RunEnd::Surrender)||now - *since > 1. {
                self.close_transport();
                if self.summary.end != RunEnd::Surrender {
                    self.summary.end = RunEnd::Death;
                }
                self.phase = Phase::Results;
                self.status = "Run complete".into();
            }
        } else if self.session.joined && now - self.session.join_at > 10. {
            // A join is sent only once per fresh WebSocket. Repeating sequence
            // zero on a live session risks a second spawn/reset.
            self.status = "Waiting for spawn. Reconnect if the server is unavailable.".into();
        }
    }
    pub(in crate::app) fn begin_play(&mut self) {
        if !self.session.handshake || !self.hero_unlocked(self.config.hero as usize) {
            return;
        }
        self.phase = Phase::Playing;
        self.session.joined = false;
        self.ever_spawned = false;
        self.local_run_id=None;
        self.reconnect_attempts = 0;
        self.session.prediction.reset();
        self.summary = Summary::default();
        self.stats.tracker.reset();
        self.run_start = self.now();
        self.input.release_all();
    }
    pub(in crate::app) fn hero_unlocked(&self, index: usize) -> bool {
        if self.local_network {
            return i32::try_from(index).is_ok_and(evades_sim::simulation::supported_hero);
        }
        // Missing progress opens the entire roster, including Never entries,
        // just like HeroSelect::loadProgress's initial all-true state.
        self.progress.is_none()
            || self.catalog.unlocks.get(index).is_some_and(|rule| {
                rule.kind == "Always"
                    || (!self.guest && self.catalog.unlocked(index, self.progress.as_ref()))
            })
    }
    pub(in crate::app) fn ensure_unlocked_hero(&mut self) {
        if !self.hero_unlocked(self.config.hero as usize)
            && let Some(i) = (0..self.catalog.heroes.len())
                .filter(|i| self.hero_unlocked(*i))
                .min_by_key(|i| self.catalog.heroes[*i].order)
        {
            self.config.hero = i as i32;
        }
    }
}

#[cfg(test)]
pub(in crate::app) use crate::game::session::{join_payload, ping_payload};
