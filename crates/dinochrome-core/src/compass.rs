//! Which way the factories are, as four lamps.
//!
//! The maze hides the factories, so this is how a player hunts for them. Every lamp stands
//! for a quarter of the map around the tank. It is lit while there is a factory that way,
//! and the nearer the nearest of those is, the brighter.

use glam::Vec2;

/// How many lamps there are.
pub const LAMPS: usize = 4;

/// At this distance or nearer a lamp is at its brightest, in pixels. About as far as a
/// player can see.
const NEAR: f32 = 400.0;

/// At this distance or further it is at its dimmest.
const FAR: f32 = 2400.0;

/// The lamps as seen from `from`: how bright each is, from 0 to 1, or `None` if there is
/// no factory that way.
///
/// They go round counter-clockwise from the upper right.
pub fn lamps(from: Vec2, factories: &[Vec2]) -> [Option<f32>; LAMPS] {
    let mut lamps = [None; LAMPS];
    for factory in factories {
        let away = *factory - from;
        let bright = 1.0 - ((away.length() - NEAR) / (FAR - NEAR)).clamp(0.0, 1.0);
        let lamp = &mut lamps[quarter(away)];
        *lamp = Some(lamp.map_or(bright, |other: f32| other.max(bright)));
    }
    lamps
}

/// The quarter that a direction falls in.
fn quarter(direction: Vec2) -> usize {
    match (direction.x >= 0.0, direction.y >= 0.0) {
        (true, true) => 0,
        (false, true) => 1,
        (false, false) => 2,
        (true, false) => 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_lamp_stands_for_its_own_quarter() {
        let here = Vec2::new(100.0, 100.0);
        for (index, way) in [(1, 1), (-1, 1), (-1, -1), (1, -1)].into_iter().enumerate() {
            let way = Vec2::new(way.0 as f32, way.1 as f32);
            let lit = lamps(here, &[here + way * 500.0]);
            for (lamp, bright) in lit.iter().enumerate() {
                assert_eq!(bright.is_some(), lamp == index);
            }
        }
    }

    #[test]
    fn a_nearer_factory_makes_a_brighter_lamp() {
        let bright = |far: f32| lamps(Vec2::ZERO, &[Vec2::splat(far)])[0].expect("lit");
        assert_eq!(bright(100.0), 1.0);
        assert!(bright(400.0) > bright(800.0) && bright(800.0) > bright(1500.0));
        // Never dark while there is one.
        assert_eq!(bright(9000.0), 0.0);
    }

    #[test]
    fn the_nearest_of_several_the_same_way_counts() {
        let (near, far) = (Vec2::splat(500.0), Vec2::splat(1200.0));
        let alone = lamps(Vec2::ZERO, &[near]);
        assert_eq!(lamps(Vec2::ZERO, &[near, far]), alone);
        assert_eq!(lamps(Vec2::ZERO, &[far, near]), alone);
    }

    #[test]
    fn with_no_factories_left_it_is_dark() {
        assert_eq!(lamps(Vec2::ZERO, &[]), [None; LAMPS]);
    }
}
