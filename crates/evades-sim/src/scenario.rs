//! In-process controller harness. Uses exactly the same commands and replicated
//! observations as the server, but never sleeps or opens a socket.
use crate::{
    proto::ClientPayload,
    replication::Replica,
    simulation::{EntityId, Game, Simulation, TICK_RATE},
    world::World,
};
use std::collections::BTreeMap;

#[derive(Default)]
struct Observer {
    world: World,
    replica: Replica,
    sequence: u32,
}
pub struct Scenario<S: Game = Simulation> {
    simulation: S,
    observers: BTreeMap<EntityId, Observer>,
}
impl<S: Game> Scenario<S> {
    pub fn new(simulation: S) -> Self {
        Self {
            simulation,
            observers: BTreeMap::new(),
        }
    }
    pub fn simulation(&self) -> &S {
        &self.simulation
    }
    pub fn spawn(&mut self, hero: i32, name: &str, position: [f32; 2]) -> Result<EntityId, String> {
        let id = self.simulation.spawn_player(hero, name, position)?;
        self.observers.insert(id, Observer::default());
        self.observe();
        Ok(id)
    }
    pub fn world(&self, id: EntityId) -> Option<&World> {
        self.observers.get(&id).map(|o| &o.world)
    }
    pub fn tick(&self) -> u64 {
        self.simulation.tick()
    }
    pub fn seconds(&self) -> f64 {
        self.tick() as f64 / TICK_RATE as f64
    }
    fn observe(&mut self) {
        for (&id, o) in &mut self.observers {
            let mut frame = o.replica.frame(&self.simulation, id);
            o.world.apply(&mut frame);
        }
    }
    /// All policies read the previous tick's client views; then commands
    /// are applied in stable player-ID order. No hidden simulation state is
    /// passed to a controller. The caller owns any controller clock/state.
    pub fn step(
        &mut self,
        mut controller: impl FnMut(EntityId, &World, f64) -> Option<ClientPayload>,
    ) -> Result<(), String> {
        let now = self.seconds();
        for (&id, observer) in &mut self.observers {
            if let Some(mut command) = controller(id, &observer.world, now) {
                observer.sequence = observer.sequence.wrapping_add(1);
                if observer.sequence == 0 {
                    observer.sequence = 1;
                }
                command.sequence = observer.sequence as i32;
                command.set(ClientPayload::FIELD_SEQUENCE);
                self.simulation.apply_input(id, &command)?;
            }
        }
        self.simulation.advance()?;
        for observer in self.observers.values_mut() {
            observer.world.tick(1. / TICK_RATE as f32);
        }
        self.observe();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        enemy_motion::Bounds,
        proto::{Area, Entity, entity_type, hero_type},
        simulation::Simulation,
    };
    #[test]
    fn thousands_of_enemies_without_network_or_real_time() {
        let mut area = Area::default();
        area.width = 6000;
        area.height = 6000;
        for f in [Area::FIELD_WIDTH, Area::FIELD_HEIGHT] {
            area.set(f);
        }
        let mut sim = Simulation::new(area, 42).unwrap();
        let bounds = Bounds {
            left: 0.,
            top: 0.,
            right: 6000.,
            bottom: 6000.,
        };
        for i in 0..4096 {
            sim.spawn_enemy(
                entity_type::NORMAL_ENEMY,
                [100. + (i % 64) as f32 * 80., 100. + (i / 64) as f32 * 80.],
                [0.5, 0.25],
                10.,
                bounds,
            )
            .unwrap();
        }
        let mut s = Scenario::new(sim);
        let id = s.spawn(hero_type::SHADE, "test", [5700., 5700.]).unwrap();
        let epoch = s.world(id).unwrap().motion_epoch();
        for _ in 0..12 {
            s.step(|_, w, _| {
                assert_eq!(w.entities.len(), 4097);
                assert_eq!(w.own().unwrap().state.id, id);
                Some(ClientPayload::default())
            })
            .unwrap();
        }
        assert_eq!(s.tick(), 12);
        assert_eq!(s.seconds(), 0.2);
        assert_eq!(s.world(id).unwrap().motion_epoch(), epoch);
        assert_eq!(s.world(id).unwrap().last_sequence, 12);
        assert!(
            s.world(id)
                .unwrap()
                .own()
                .unwrap()
                .state
                .has(Entity::FIELD_ENERGY)
        );
        assert!(s.simulation().is_alive(id));
    }
}
