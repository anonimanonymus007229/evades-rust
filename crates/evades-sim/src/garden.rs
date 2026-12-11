//! Attached enemy projectiles: garden growth and orbit rules from the authored
//! reference. A petal is not a free-flying bullet and retains its entity ID.
use crate::proto::{Entity, entity_type};

pub(crate) struct Attachment {
    pub state: Entity,
    offset_angle: f32,
    original_radius: f32,
    max_radius: f32,
    wait_ms: f32,
}

impl Attachment {
    pub fn new(id: i32, source: i32, kind: i32, angle: f32, radius: f32) -> Self {
        let mut state = Entity::default();
        state.id = id;
        state.entity_type = kind;
        state.source_entity_id = source;
        state.radius = radius;
        for f in [
            Entity::FIELD_ID,
            Entity::FIELD_ENTITY_TYPE,
            Entity::FIELD_SOURCE_ENTITY_ID,
            Entity::FIELD_RADIUS,
            Entity::FIELD_X,
            Entity::FIELD_Y,
            Entity::FIELD_ALPHA,
            Entity::FIELD_IS_HARMLESS,
        ] {
            state.set(f);
        }
        Self {
            state,
            offset_angle: angle,
            original_radius: radius,
            max_radius: radius,
            wait_ms: 85.,
        }
    }

    pub fn advance(
        &mut self,
        position: [f32; 2],
        source_radius: f32,
        orbit_angle: f32,
        near_hero: bool,
        growth_multiplier: f32,
        suppressed: bool,
        harmless: bool,
    ) {
        let flower = self.state.entity_type == entity_type::FLOWER_PROJECTILE;
        let (angle, distance) = if flower {
            (self.offset_angle, source_radius)
        } else {
            (orbit_angle, source_radius * 1.5)
        };
        self.state.x = position[0] + angle.cos() * distance;
        self.state.y = position[1] + angle.sin() * distance;
        if flower {
            self.wait_ms = (self.wait_ms - 1000. / 60.).max(0.);
            if self.wait_ms <= 0. {
                let step = (self.max_radius * growth_multiplier / 20.)
                    .round_ties_even()
                    .max(1.);
                if near_hero && self.state.radius > 0. {
                    self.state.radius = (self.state.radius - step).max(0.);
                    self.wait_ms = 102.;
                } else if !near_hero && self.state.radius < self.max_radius {
                    self.state.radius = (self.state.radius + step).min(self.max_radius);
                    self.wait_ms = 51.;
                }
            }
            if suppressed {
                self.state.radius = 0.;
            }
            self.max_radius = source_radius;
            self.state.alpha = if self.state.radius <= 0. {
                0.
            } else if harmless {
                0.4
            } else {
                1.
            };
            self.state.is_harmless = harmless;
        } else {
            // The orbit radius follows its source; the satellite starts at the
            // authored size and is independently immune in the reference.
            self.state.radius = self.original_radius;
            self.state.alpha = 1.;
            self.state.is_harmless = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn petal_shrinks_in_steps_and_regrows_without_replacing_id() {
        let mut p = Attachment::new(7, 3, entity_type::FLOWER_PROJECTILE, 0., 20.);
        for _ in 0..5 {
            p.advance([100., 200.], 20., 0., true, 2., false, false);
        }
        assert_eq!(p.state.radius, 20.);
        p.advance([100., 200.], 20., 0., true, 2., false, false);
        assert_eq!(p.state.radius, 18.);
        assert_eq!(p.state.x, 120.);
        for _ in 0..7 {
            p.advance([101., 200.], 20., 0., false, 2., false, false);
        }
        assert_eq!(p.state.radius, 20.);
        assert_eq!(p.state.id, 7);
        p.advance([101., 200.], 20., 0., false, 2., true, true);
        assert_eq!(p.state.radius, 0.);
        assert!(p.state.is_harmless);
        assert_eq!(p.state.alpha, 0.);
    }
    #[test]
    fn seedling_satellite_uses_one_and_a_half_source_radii() {
        let mut p = Attachment::new(7, 3, entity_type::SEEDLING_PROJECTILE, 0., 20.);
        p.advance(
            [100., 100.],
            20.,
            std::f32::consts::FRAC_PI_2,
            false,
            1.,
            false,
            false,
        );
        assert!((p.state.x - 100.).abs() < 1e-4);
        assert_eq!(p.state.y, 130.);
        assert_eq!(p.state.radius, 20.);
    }
}
