//! A factory's armor: a square of chips around a hollow chamber with a core in it.
//!
//! A factory has no hit points. What stands between it and destruction is
//! geometry: a shell takes a bite out of the armor exactly where it lands, later
//! shells fly through the hole that leaves, and the first one to reach the core
//! finishes the building. Good shooting is therefore measurably quicker than
//! merely plentiful shooting, with no number anywhere saying so.
//!
//! Chips are solved for exactly, with the same ray-against-box test the maze's
//! walls use, so there is no shell speed at which one skips through armor.
//!
//! Everything here is in *local* coordinates, relative to the factory's centre. The
//! armor does not know where in the maze it stands.

use glam::{IVec2, Vec2};

use crate::collision::{hit_box, hit_circle};
use crate::grid::Aabb;

/// Edge length of one chip, in pixels.
///
/// The size of a shell's radius: small enough that a bite looks ragged rather than
/// blocky, big enough to see one go.
pub const CHIP_SIZE: f32 = 4.0;

/// Chips along each side of the building.
const SPAN: i32 = 24;

/// How many chips thick the armor is.
const THICKNESS: i32 = 6;

/// Half the width of the whole building, in pixels.
///
/// The building is 96 px across. Facing walls are 112 px apart, so one standing in
/// a corridor leaves 8 px either side: it plugs the way through for everything,
/// which [`crate::maze`] has to allow for when it places them.
pub const HALF_SIZE: f32 = SPAN as f32 * CHIP_SIZE * 0.5;

/// Radius of the core, in pixels.
pub const CORE_RADIUS: f32 = 6.0;

/// How far from the point of impact a shell knocks chips out, in pixels.
///
/// Sets both how deep a bite goes and how wide a hole it leaves. The hole has to be
/// comfortably wider than a shell or the next one could not follow the first in.
const BITE_RADIUS: f32 = 10.0;

/// What a shell ran into.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Struck {
    /// A chip of armor, by its column and row.
    Chip(IVec2),
    /// The core.
    Core,
}

/// Where along its move a shell met the building, and what it met.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    /// Fraction of the move travelled before contact, in `0.0..=1.0`.
    pub travel: f32,
    /// What was there.
    pub struck: Struck,
}

/// The state of one factory's armor and core.
#[derive(Clone, Debug, PartialEq)]
pub struct Armor {
    /// One bit per chip still in place, a word per row from the bottom up.
    rows: [u32; SPAN as usize],
    core_intact: bool,
}

impl Default for Armor {
    fn default() -> Self {
        Self::new()
    }
}

impl Armor {
    /// An undamaged factory.
    pub fn new() -> Self {
        let mut rows = [0; SPAN as usize];
        let solid = THICKNESS..SPAN - THICKNESS;
        for y in 0..SPAN {
            for x in 0..SPAN {
                if !(solid.contains(&x) && solid.contains(&y)) {
                    rows[y as usize] |= 1 << x;
                }
            }
        }
        Self {
            rows,
            core_intact: true,
        }
    }

    /// How many chips are left.
    pub fn chips(&self) -> u32 {
        self.rows.iter().map(|row| row.count_ones()).sum()
    }

    /// True once a shell has reached the core.
    pub fn is_destroyed(&self) -> bool {
        !self.core_intact
    }

    /// True if there is still a chip at this column and row.
    pub fn has_chip(&self, chip: IVec2) -> bool {
        (0..SPAN).contains(&chip.x)
            && (0..SPAN).contains(&chip.y)
            && self.rows[chip.y as usize] & (1 << chip.x) != 0
    }

    /// The first thing a circle of `radius` moving from `from` by `delta` touches.
    ///
    /// `None` if it gets past, whether by missing the building or by flying through
    /// a hole in it.
    pub fn contact(&self, from: Vec2, delta: Vec2, radius: f32) -> Option<Contact> {
        // Most shells are nowhere near most factories, so ask about the building as
        // a whole before asking about its chips.
        let half = Vec2::splat(HALF_SIZE);
        hit_box(from, delta, radius, -half, half)?;

        let to = from + delta;
        let low = chip_at(from.min(to) - radius).max(IVec2::ZERO);
        let high = chip_at(from.max(to) + radius).min(IVec2::splat(SPAN - 1));

        let mut first: Option<Contact> = None;
        let mut offer = |travel: f32, struck: Struck| {
            if first.is_none_or(|best| travel < best.travel) {
                first = Some(Contact { travel, struck });
            }
        };
        for y in low.y..=high.y {
            for x in low.x..=high.x {
                let chip = IVec2::new(x, y);
                if !self.has_chip(chip) {
                    continue;
                }
                let bounds = chip_box(chip);
                if let Some(travel) = hit_box(from, delta, radius, bounds.min, bounds.max) {
                    offer(travel, Struck::Chip(chip));
                }
            }
        }
        // Offered last, so a chip wins a dead heat and armor is never beaten by a tie.
        if self.core_intact
            && let Some(travel) = hit_circle(from, delta, radius, Vec2::ZERO, CORE_RADIUS)
        {
            offer(travel, Struck::Core);
        }
        first
    }

    /// Applies the damage of a shell whose centre was `at` when it made `contact`.
    ///
    /// A shell stopped by armor takes a bite around the point it touched. It never
    /// harms the core, however thin the armor left in front of it was: reaching the
    /// core takes a shell that actually gets there.
    pub fn strike(&mut self, at: Vec2, contact: Contact) {
        let chip = match contact.struck {
            Struck::Core => {
                self.core_intact = false;
                return;
            }
            Struck::Chip(chip) => chip,
        };

        let impact = chip_box(chip).nearest(at);
        let low = chip_at(impact - BITE_RADIUS).max(IVec2::ZERO);
        let high = chip_at(impact + BITE_RADIUS).min(IVec2::splat(SPAN - 1));
        for y in low.y..=high.y {
            for x in low.x..=high.x {
                let near = chip_box(IVec2::new(x, y)).center().distance(impact);
                if near <= BITE_RADIUS {
                    self.rows[y as usize] &= !(1 << x);
                }
            }
        }
    }

    /// The armor that is left, as horizontal strips, for drawing.
    ///
    /// Undamaged armor is a few dozen of these against several hundred chips.
    pub fn strips(&self) -> Vec<Aabb> {
        let mut strips = Vec::new();
        for y in 0..SPAN {
            let mut x = 0;
            while x < SPAN {
                if !self.has_chip(IVec2::new(x, y)) {
                    x += 1;
                    continue;
                }
                let start = x;
                while self.has_chip(IVec2::new(x, y)) {
                    x += 1;
                }
                strips.push(Aabb {
                    min: chip_box(IVec2::new(start, y)).min,
                    max: chip_box(IVec2::new(x - 1, y)).max,
                });
            }
        }
        strips
    }
}

/// The column and row of the chip covering a local position. May be off the building.
fn chip_at(local: Vec2) -> IVec2 {
    ((local + HALF_SIZE) / CHIP_SIZE).floor().as_ivec2()
}

/// The space a chip fills.
fn chip_box(chip: IVec2) -> Aabb {
    let min = chip.as_vec2() * CHIP_SIZE - HALF_SIZE;
    Aabb {
        min,
        max: min + CHIP_SIZE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shell's radius, as the game sets it.
    const R: f32 = 4.0;

    /// Fires one shell from `from` through `through`, and reports what it met.
    fn fire(armor: &mut Armor, from: Vec2, through: Vec2) -> Option<Struck> {
        let delta = (through - from).normalize() * 400.0;
        let contact = armor.contact(from, delta, R)?;
        armor.strike(from + delta * contact.travel, contact);
        Some(contact.struck)
    }

    /// Bearings all the way round, including the awkward ones.
    fn bearings() -> impl Iterator<Item = Vec2> + Clone {
        (0..72).map(|step| Vec2::from_angle(step as f32 * std::f32::consts::TAU / 72.0))
    }

    #[test]
    fn a_new_factory_is_a_solid_ring_around_an_empty_chamber() {
        let armor = Armor::new();
        assert_eq!(armor.chips(), 24 * 24 - 12 * 12);
        assert!(!armor.is_destroyed());
        assert!(armor.has_chip(IVec2::ZERO));
        assert!(!armor.has_chip(IVec2::splat(12)), "the chamber is hollow");
        assert!(!armor.has_chip(IVec2::new(-1, 0)));
        assert!(!armor.has_chip(IVec2::new(0, SPAN)));
    }

    #[test]
    fn no_shell_gets_through_intact_armor_from_any_side_at_any_speed() {
        let armor = Armor::new();
        for bearing in bearings() {
            for reach in [200.0, 5_000.0, 1.0e6] {
                let from = bearing * 150.0;
                let contact = armor
                    .contact(from, -bearing * reach, R)
                    .expect("the building is in the way");
                assert!(
                    matches!(contact.struck, Struck::Chip(_)),
                    "a shell reached the core through solid armor from {bearing:?}"
                );
            }
        }
    }

    #[test]
    fn a_shell_stops_flush_against_the_face_it_hits() {
        let armor = Armor::new();
        let from = Vec2::new(100.0, 2.0);
        let contact = armor.contact(from, Vec2::new(-200.0, 0.0), R).expect("hit");
        let stopped = from.x - 200.0 * contact.travel;
        assert!((stopped - (HALF_SIZE + R)).abs() < 1e-3, "got {stopped}");
    }

    #[test]
    fn a_shell_that_misses_the_building_touches_nothing() {
        let armor = Armor::new();
        let past = Vec2::new(-100.0, HALF_SIZE + R + 0.1);
        assert_eq!(armor.contact(past, Vec2::new(200.0, 0.0), R), None);
        let short = Vec2::new(-100.0, 0.0);
        assert_eq!(armor.contact(short, Vec2::new(20.0, 0.0), R), None);
    }

    #[test]
    fn aimed_fire_digs_through_to_the_core_from_every_bearing() {
        for bearing in bearings() {
            let mut armor = Armor::new();
            let mut shots = 0;
            while !armor.is_destroyed() {
                shots += 1;
                assert!(shots <= 10, "still digging after 10 shots from {bearing:?}");
                fire(&mut armor, bearing * 150.0, Vec2::ZERO).expect("something to hit");
            }
            assert!(shots >= 3, "only {shots} shots from {bearing:?}");
        }
    }

    #[test]
    fn a_head_on_attack_takes_four_shells() {
        // The number that sets the pace of the game, so a change to it should be
        // deliberate. Three to get through and one for the core.
        for face in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
            let mut armor = Armor::new();
            for shot in 1..=3 {
                fire(&mut armor, face * 150.0, Vec2::ZERO);
                assert!(!armor.is_destroyed(), "gone after {shot} from {face:?}");
            }
            assert_eq!(
                fire(&mut armor, face * 150.0, Vec2::ZERO),
                Some(Struck::Core),
                "from {face:?}"
            );
            assert!(armor.is_destroyed());
        }
    }

    #[test]
    fn scattered_fire_is_slower_than_aimed_fire() {
        // Four shells, enough to finish it if they followed each other in, spread
        // along one face instead.
        let mut armor = Armor::new();
        for y in [-36.0, -12.0, 12.0, 36.0] {
            fire(&mut armor, Vec2::new(150.0, y), Vec2::new(0.0, y));
        }
        assert!(!armor.is_destroyed());
    }

    #[test]
    fn every_hit_on_armor_removes_some_and_none_ever_comes_back() {
        let mut armor = Armor::new();
        for (index, bearing) in bearings().cycle().take(300).enumerate() {
            let before = armor.clone();
            // Aimed off centre by a different amount each time, to work round the
            // whole building rather than down one hole.
            let through = Vec2::from_angle(index as f32) * 30.0;
            let struck = fire(&mut armor, bearing * 150.0, through);
            for (now, then) in armor.rows.iter().zip(before.rows) {
                assert_eq!(now & !then, 0, "shot {index} put a chip back");
            }
            if matches!(struck, Some(Struck::Chip(_))) {
                assert!(armor.chips() < before.chips(), "shot {index} did nothing");
            }
        }
    }

    #[test]
    fn a_shell_can_fly_through_a_hole_without_touching_the_sides() {
        let mut armor = Armor::new();
        for _ in 0..3 {
            fire(&mut armor, Vec2::new(150.0, 0.0), Vec2::ZERO);
        }
        // Far enough to be inside the chamber, and short of the core.
        let into = Vec2::new(-(150.0 - CORE_RADIUS - R - 1.0), 0.0);
        assert_eq!(armor.contact(Vec2::new(150.0, 0.0), into, R), None);
    }

    #[test]
    fn strips_cover_exactly_the_chips_that_are_left() {
        let mut armor = Armor::new();
        for bearing in bearings().step_by(5) {
            fire(&mut armor, bearing * 150.0, Vec2::ZERO);
        }
        let area: f32 = armor
            .strips()
            .iter()
            .map(|strip| strip.size().x * strip.size().y)
            .sum();
        assert_eq!(area, armor.chips() as f32 * CHIP_SIZE * CHIP_SIZE);
    }
}
