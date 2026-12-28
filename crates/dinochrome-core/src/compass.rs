//! Which way the factories are, as a ring of lamps.
//!
//! The maze hides the factories, so this is how a player hunts for them: every lamp
//! covers an eighth of the horizon, and lights up if there is a factory that way. It
//! gives a bearing and not a distance, except that the nearest one stands out.

use std::f32::consts::{FRAC_PI_4, TAU};

use glam::Vec2;

/// How many lamps there are.
pub const LAMPS: usize = 8;

/// What one lamp says about its eighth of the horizon.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lamp {
    /// Nothing that way.
    #[default]
    Dark,
    /// A factory that way.
    Lit,
    /// The nearest factory of all is that way.
    Nearest,
}

/// The lamps as seen from `from`. The first is dead ahead along +X, and they go
/// round counter-clockwise.
pub fn lamps(from: Vec2, factories: &[Vec2]) -> [Lamp; LAMPS] {
    let mut lamps = [Lamp::Dark; LAMPS];
    for factory in factories {
        lamps[lamp_toward(*factory - from)] = Lamp::Lit;
    }
    let away = |factory: &&Vec2| factory.distance_squared(from);
    if let Some(nearest) = factories.iter().min_by(|a, b| away(a).total_cmp(&away(b))) {
        lamps[lamp_toward(*nearest - from)] = Lamp::Nearest;
    }
    lamps
}

/// The lamp whose eighth of the horizon a direction falls in.
fn lamp_toward(direction: Vec2) -> usize {
    let turn = direction.to_angle().rem_euclid(TAU);
    (turn / FRAC_PI_4).round() as usize % LAMPS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_lamp_points_its_own_way() {
        for index in 0..LAMPS {
            let bearing = index as f32 * FRAC_PI_4;
            for off in [-0.35, 0.0, 0.35] {
                assert_eq!(lamp_toward(Vec2::from_angle(bearing + off) * 500.0), index);
            }
        }
    }

    #[test]
    fn the_nearest_factory_stands_out() {
        let here = Vec2::new(100.0, 100.0);
        let factories = [here + Vec2::X * 900.0, here - Vec2::X * 300.0];
        let lamps = lamps(here, &factories);
        assert_eq!(lamps[0], Lamp::Lit);
        assert_eq!(lamps[4], Lamp::Nearest);
        assert_eq!(lamps.iter().filter(|lamp| **lamp == Lamp::Dark).count(), 6);
    }

    #[test]
    fn two_factories_the_same_way_share_a_lamp() {
        let lamps = lamps(Vec2::ZERO, &[Vec2::Y * 900.0, Vec2::Y * 300.0]);
        assert_eq!(lamps[2], Lamp::Nearest);
        assert_eq!(lamps.iter().filter(|lamp| **lamp != Lamp::Dark).count(), 1);
    }

    #[test]
    fn with_no_factories_left_it_is_dark() {
        assert_eq!(lamps(Vec2::ZERO, &[]), [Lamp::Dark; LAMPS]);
    }
}
