//! A factory's armor: a square of chips around a hollow chamber with a core in it.
//!
//! A factory has no hit points. What stands between it and destruction is
//! geometry: a shell takes a bite out of the armor exactly where it lands, later
//! shells fly through the hole that leaves, and the first one to reach the core
//! finishes the building. Good shooting is therefore measurably quicker than
//! merely plentiful shooting, with no number anywhere saying so.
//!
//! Armor heals. Chips come back a layer at a time from the chamber outward (see
//! [`Regrowth`]), so a hole has to be finished rather than come back to.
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

/// How big a building is, and how well protected.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shape {
    /// Chips along each side of the building. No more than [`MOST_SPAN`].
    span: i32,
    /// How many chips thick the armor is.
    thickness: i32,
    /// Radius of the core, in pixels.
    core_radius: f32,
    /// How many hits the core takes.
    core_hits: u32,
    /// How long it takes to grow back by at least one layer, in seconds.
    layer_time: f32,
    /// How far from the point of impact a shell knocks chips out, in pixels.
    bite: f32,
}

/// An ordinary factory.
const ORDINARY: Shape = Shape {
    span: 24,
    thickness: 6,
    core_radius: CORE_RADIUS,
    core_hits: 1,
    layer_time: LAYER_TIME,
    bite: BITE_RADIUS,
};

/// How many hits the boss's core takes.
pub const BOSS_CORE_HITS: u32 = 8;

/// The boss: three cells across, with thicker armor.
///
/// The only way to survive near it is to keep moving round it, so shots land all over the
/// armor. The bite and the core are big enough for them to add up all the same.
const BOSS: Shape = Shape {
    span: 48,
    thickness: 8,
    core_radius: 18.0,
    core_hits: BOSS_CORE_HITS,
    // Slow, so that backing off to deal with the drones does not undo everything.
    layer_time: LAYER_TIME * 4.0,
    bite: BITE_RADIUS * 2.5,
};

/// How many hits the last boss's core takes. More than one gap between wardens is enough
/// for, even with every shot on target.
pub const LAST_BOSS_CORE_HITS: u32 = 12;

/// The boss on the last level.
const LAST_BOSS: Shape = Shape {
    core_hits: LAST_BOSS_CORE_HITS,
    ..BOSS
};

/// Chips along each side of the biggest building there is.
const MOST_SPAN: usize = 48;

/// Half the width of an ordinary factory, in pixels.
///
/// The building is 96 px across. Facing walls are 112 px apart, so one standing in
/// a corridor leaves 8 px either side: it plugs the way through for everything,
/// which [`crate::maze`] has to allow for when it places them.
pub const HALF_SIZE: f32 = ORDINARY.span as f32 * CHIP_SIZE * 0.5;

/// Radius of an ordinary factory's core, in pixels.
pub const CORE_RADIUS: f32 = 6.0;

/// How far from the point of impact a shell knocks chips out of an ordinary factory, in
/// pixels.
///
/// Sets both how deep a bite goes and how wide a hole it leaves. The hole has to be
/// comfortably wider than a shell or the next one could not follow the first in.
const BITE_RADIUS: f32 = 8.0;

/// How long an ordinary factory's armor takes to grow back by at least one layer, in
/// seconds.
const LAYER_TIME: f32 = 4.0;

/// How many turns the chips take at growing back.
///
/// A whole layer appearing at once would look mechanical. In turns, a hole fills in
/// raggedly.
const TURNS: i32 = 16;

/// How long a hit stops armor growing, in seconds.
///
/// One chip in a narrow hole is enough to stop a shell. Without this, armor growing
/// between two well-aimed shots could undo the first of them.
const HIT_PAUSE: f32 = 1.5;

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
    shape: Shape,
    /// One bit per chip still in place, a word per row from the bottom up.
    rows: [u64; MOST_SPAN],
    /// How many more hits the core can take.
    core_left: u32,
}

impl Default for Armor {
    fn default() -> Self {
        Self::new()
    }
}

impl Armor {
    /// An undamaged factory.
    pub fn new() -> Self {
        Self::shaped(ORDINARY)
    }

    /// The boss, undamaged.
    pub fn boss() -> Self {
        Self::shaped(BOSS)
    }

    /// The last boss's armor, all of it in place.
    pub fn last_boss() -> Self {
        Self::shaped(LAST_BOSS)
    }

    fn shaped(shape: Shape) -> Self {
        let mut rows = [0; MOST_SPAN];
        for y in 0..shape.span {
            for x in 0..shape.span {
                if !shape.is_chamber(IVec2::new(x, y)) {
                    rows[y as usize] |= 1 << x;
                }
            }
        }
        Self {
            shape,
            rows,
            core_left: shape.core_hits,
        }
    }

    /// Half the width of the whole building, in pixels.
    pub fn half_size(&self) -> f32 {
        self.shape.half_size()
    }

    /// Radius of the core, in pixels.
    pub fn core_radius(&self) -> f32 {
        self.shape.core_radius
    }

    /// How much of the core is left, from 1 down to 0.
    pub fn core_health(&self) -> f32 {
        self.core_left as f32 / self.shape.core_hits as f32
    }

    /// How many chips are left.
    pub fn chips(&self) -> u32 {
        self.rows.iter().map(|row| row.count_ones()).sum()
    }

    /// True once the core has taken all the hits it can.
    pub fn is_destroyed(&self) -> bool {
        self.core_left == 0
    }

    /// True if there is still a chip at this column and row.
    pub fn has_chip(&self, chip: IVec2) -> bool {
        (0..self.shape.span).contains(&chip.x)
            && (0..self.shape.span).contains(&chip.y)
            && self.rows[chip.y as usize] & (1 << chip.x) != 0
    }

    /// The first thing a circle of `radius` moving from `from` by `delta` touches.
    ///
    /// `None` if it gets past, whether by missing the building or by flying through
    /// a hole in it.
    pub fn contact(&self, from: Vec2, delta: Vec2, radius: f32) -> Option<Contact> {
        // Most shells are nowhere near most factories, so ask about the building as
        // a whole before asking about its chips.
        let half = Vec2::splat(self.half_size());
        hit_box(from, delta, radius, -half, half)?;

        let to = from + delta;
        let low = self.shape.chip_at(from.min(to) - radius).max(IVec2::ZERO);
        let high = self
            .shape
            .chip_at(from.max(to) + radius)
            .min(IVec2::splat(self.shape.span - 1));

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
                let bounds = self.shape.chip_box(chip);
                if let Some(travel) = hit_box(from, delta, radius, bounds.min, bounds.max) {
                    offer(travel, Struck::Chip(chip));
                }
            }
        }
        // Offered last, so a chip wins a dead heat and armor is never beaten by a tie.
        if !self.is_destroyed()
            && let Some(travel) =
                hit_circle(from, delta, radius, Vec2::ZERO, self.shape.core_radius)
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
                self.core_left = self.core_left.saturating_sub(1);
                return;
            }
            Struck::Chip(chip) => chip,
        };

        let bite = self.shape.bite;
        let impact = self.shape.chip_box(chip).nearest(at);
        let low = self.shape.chip_at(impact - bite).max(IVec2::ZERO);
        let high = self
            .shape
            .chip_at(impact + bite)
            .min(IVec2::splat(self.shape.span - 1));
        for y in low.y..=high.y {
            for x in low.x..=high.x {
                let near = self
                    .shape
                    .chip_box(IVec2::new(x, y))
                    .center()
                    .distance(impact);
                if near <= bite {
                    self.rows[y as usize] &= !(1 << x);
                }
            }
        }
    }

    /// The nearest point of the whole building to a local position.
    pub fn nearest(&self, local: Vec2) -> Vec2 {
        local.clamp(
            Vec2::splat(-self.half_size()),
            Vec2::splat(self.half_size()),
        )
    }

    /// Whether nothing stands between a local position and the core.
    pub fn is_open_from(&self, at: Vec2) -> bool {
        !self.is_destroyed()
            && !matches!(
                self.contact(at, -at, 0.0),
                Some(Contact {
                    struck: Struck::Chip(_),
                    ..
                })
            )
    }

    /// Burns away every chip within `radius` of a local position, and returns
    /// whether there were any.
    pub fn burn(&mut self, at: Vec2, radius: f32) -> bool {
        let before = self.rows;
        let low = self.shape.chip_at(at - radius).max(IVec2::ZERO);
        let high = self
            .shape
            .chip_at(at + radius)
            .min(IVec2::splat(self.shape.span - 1));
        for y in low.y..=high.y {
            for x in low.x..=high.x {
                if self.shape.chip_box(IVec2::new(x, y)).center().distance(at) <= radius {
                    self.rows[y as usize] &= !(1 << x);
                }
            }
        }
        self.rows != before
    }

    /// Hits the core if it is within `radius` of a local position, and returns whether
    /// it did.
    pub fn burn_core(&mut self, at: Vec2, radius: f32) -> bool {
        let reached = !self.is_destroyed() && at.length() <= radius + self.shape.core_radius;
        if reached {
            self.core_left -= 1;
        }
        reached
    }

    /// Grows back the missing chips whose `turn` it is. Returns whether any did.
    ///
    /// A chip needs the one behind it, on the chamber's side, to grow from; the
    /// innermost layer needs nothing. It waits for another turn if `blocked` says
    /// something is in its space, given in local coordinates.
    fn regrow(&mut self, turn: i32, blocked: impl Fn(Aabb) -> bool) -> bool {
        if self.is_destroyed() {
            return false;
        }
        let before = self.rows;
        for y in 0..self.shape.span {
            for x in 0..self.shape.span {
                let chip = IVec2::new(x, y);
                // Any fixed scramble will do.
                if (3 * x * x + 5 * x * y + 7 * y) % TURNS != turn || self.has_chip(chip) {
                    continue;
                }
                let inward = self.shape.chamber_side(chip);
                let rooted = self.shape.is_chamber(inward) || self.has_chip(inward);
                if !self.shape.is_chamber(chip) && rooted && !blocked(self.shape.chip_box(chip)) {
                    self.rows[y as usize] |= 1 << x;
                }
            }
        }
        self.rows != before
    }

    /// The armor that is left, as horizontal strips, for drawing.
    ///
    /// Undamaged armor is a few dozen of these against several hundred chips.
    pub fn strips(&self) -> Vec<Aabb> {
        let mut strips = Vec::new();
        for y in 0..self.shape.span {
            let mut x = 0;
            while x < self.shape.span {
                if !self.has_chip(IVec2::new(x, y)) {
                    x += 1;
                    continue;
                }
                let start = x;
                while self.has_chip(IVec2::new(x, y)) {
                    x += 1;
                }
                strips.push(Aabb {
                    min: self.shape.chip_box(IVec2::new(start, y)).min,
                    max: self.shape.chip_box(IVec2::new(x - 1, y)).max,
                });
            }
        }
        strips
    }
}

/// What makes one factory's armor grow back over time.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Regrowth {
    /// Seconds since the last turn. Negative while a hit is holding it up.
    waited: f32,
    /// Whose turn is next.
    turn: i32,
}

impl Regrowth {
    /// Stops the armor growing for a moment, because it has been hit.
    pub fn interrupt(&mut self) {
        self.waited = -HIT_PAUSE;
    }

    /// Advances by one tick. Returns whether any armor came back.
    ///
    /// `blocked` says whether something is in the way of a chip, given the space it
    /// would fill in local coordinates.
    pub fn tick(&mut self, armor: &mut Armor, dt: f32, blocked: impl Fn(Aabb) -> bool) -> bool {
        self.waited += dt;
        if self.waited < armor.shape.layer_time / TURNS as f32 {
            return false;
        }
        self.waited = 0.0;
        let turn = self.turn;
        self.turn = (turn + 1) % TURNS;
        armor.regrow(turn, blocked)
    }
}

impl Shape {
    /// Half the width of the whole building, in pixels.
    fn half_size(self) -> f32 {
        self.span as f32 * CHIP_SIZE * 0.5
    }

    /// Whether a column and row is in the hollow middle, where no chip belongs.
    fn is_chamber(self, chip: IVec2) -> bool {
        let solid = self.thickness..self.span - self.thickness;
        solid.contains(&chip.x) && solid.contains(&chip.y)
    }

    /// The neighbour of a chip that is one layer nearer the chamber.
    fn chamber_side(self, chip: IVec2) -> IVec2 {
        let nearest = chip.clamp(
            IVec2::splat(self.thickness),
            IVec2::splat(self.span - self.thickness - 1),
        );
        chip + (nearest - chip).signum()
    }

    /// The column and row of the chip covering a local position. May be off the building.
    fn chip_at(self, local: Vec2) -> IVec2 {
        ((local + self.half_size()) / CHIP_SIZE).floor().as_ivec2()
    }

    /// The space a chip fills.
    fn chip_box(self, chip: IVec2) -> Aabb {
        let min = chip.as_vec2() * CHIP_SIZE - self.half_size();
        Aabb {
            min,
            max: min + CHIP_SIZE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FIXED_DT;
    use crate::rng::SimRng;
    use crate::weapon::WeaponParams;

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
        assert!(!armor.has_chip(IVec2::new(0, ORDINARY.span)));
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
    fn a_head_on_attack_takes_five_to_seven_shells() {
        // The number that sets the pace of the game, so a change to it should be
        // deliberate. The chips do not line up the same way on every side.
        for face in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
            let mut armor = Armor::new();
            let mut shots = 0;
            while !armor.is_destroyed() {
                shots += 1;
                assert!(shots <= 7, "still standing after 7 from {face:?}");
                fire(&mut armor, face * 150.0, Vec2::ZERO);
            }
            assert!(shots >= 5, "gone after {shots} from {face:?}");
        }
    }

    #[test]
    fn scattered_fire_is_slower_than_aimed_fire() {
        // Six shells, enough to finish it if they followed each other in, spread
        // along one face instead.
        let mut armor = Armor::new();
        for y in [-40.0, -24.0, -8.0, 8.0, 24.0, 40.0] {
            fire(&mut armor, Vec2::new(150.0, y), Vec2::new(0.0, y));
        }
        assert!(!armor.is_destroyed());
    }

    #[test]
    fn every_hit_on_armor_removes_some_and_puts_none_back() {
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
        for _ in 0..5 {
            fire(&mut armor, Vec2::new(150.0, 0.0), Vec2::ZERO);
        }
        // Far enough to be inside the chamber, and short of the core.
        let into = Vec2::new(-(150.0 - CORE_RADIUS - R - 1.0), 0.0);
        assert_eq!(armor.contact(Vec2::new(150.0, 0.0), into, R), None);
    }

    /// Lets armor grow for `seconds` with nothing in its way.
    fn heal(armor: &mut Armor, regrowth: &mut Regrowth, seconds: f32) {
        for _ in 0..(seconds / FIXED_DT).round() as u32 {
            regrowth.tick(armor, FIXED_DT, |_| false);
        }
    }

    #[test]
    fn stripped_armor_grows_back_to_exactly_its_original_shape() {
        let mut armor = Armor::new();
        armor.rows = [0; MOST_SPAN];
        let mut regrowth = Regrowth::default();
        heal(&mut armor, &mut regrowth, LAYER_TIME * 2.0);
        assert_ne!(
            armor,
            Armor::new(),
            "all of it in a few seconds is too fast"
        );
        // One layer per round of turns is the slowest it can go.
        heal(
            &mut armor,
            &mut regrowth,
            LAYER_TIME * (ORDINARY.thickness + 1) as f32,
        );
        assert_eq!(armor, Armor::new());
        heal(&mut armor, &mut regrowth, 60.0);
        assert_eq!(armor, Armor::new(), "and it stops there");
    }

    #[test]
    fn armor_grows_from_the_chamber_outward() {
        let mut armor = Armor::new();
        armor.rows = [0; MOST_SPAN];
        let mut regrowth = Regrowth::default();
        for _ in 0..3000 {
            let before = armor.clone();
            regrowth.tick(&mut armor, FIXED_DT, |_| false);
            for y in 0..ORDINARY.span {
                for x in 0..ORDINARY.span {
                    let chip = IVec2::new(x, y);
                    if armor.has_chip(chip) && !before.has_chip(chip) {
                        let inward = ORDINARY.chamber_side(chip);
                        assert!(
                            ORDINARY.is_chamber(inward) || armor.has_chip(inward),
                            "{chip}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn armor_does_not_grow_into_something_in_its_way() {
        let mut armor = Armor::new();
        fire(&mut armor, Vec2::new(150.0, 0.0), Vec2::ZERO);
        let hole = armor.clone();
        let mut regrowth = Regrowth::default();
        for _ in 0..3000 {
            regrowth.tick(&mut armor, FIXED_DT, |space| space.center().x > 0.0);
        }
        assert_eq!(armor, hole);
    }

    #[test]
    fn steady_aimed_fire_beats_regrowth_whenever_it_starts() {
        let cooldown = (WeaponParams::TANK.cooldown / FIXED_DT).ceil() as u32 + 1;
        for bearing in bearings() {
            for start in 0..TURNS {
                let mut armor = Armor::new();
                let mut regrowth = Regrowth {
                    waited: 0.0,
                    turn: start,
                };
                let mut shots = 0;
                while !armor.is_destroyed() {
                    shots += 1;
                    assert!(shots <= 10, "no way in from {bearing} at turn {start}");
                    fire(&mut armor, bearing * 150.0, Vec2::ZERO);
                    regrowth.interrupt();
                    for _ in 0..cooldown {
                        regrowth.tick(&mut armor, FIXED_DT, |_| false);
                    }
                }
            }
        }
    }

    #[test]
    fn a_destroyed_factory_does_not_heal() {
        let mut armor = Armor::new();
        while !armor.is_destroyed() {
            fire(&mut armor, Vec2::new(150.0, 0.0), Vec2::ZERO);
        }
        let wreck = armor.clone();
        heal(&mut armor, &mut Regrowth::default(), 30.0);
        assert_eq!(armor, wreck);
    }

    #[test]
    fn an_explosion_burns_the_chips_it_covers_and_no_others() {
        let mut armor = Armor::new();
        let at = Vec2::new(HALF_SIZE + 16.0, 0.0);
        assert!(armor.burn(at, 28.0));
        for y in 0..ORDINARY.span {
            for x in 0..ORDINARY.span {
                let chip = IVec2::new(x, y);
                let covered = ORDINARY.chip_box(chip).center().distance(at) <= 28.0;
                assert_eq!(armor.has_chip(chip), !ORDINARY.is_chamber(chip) && !covered);
            }
        }
        assert!(!armor.is_destroyed());
        assert!(!armor.burn(at, 28.0), "nothing left there to burn");
    }

    #[test]
    fn the_core_is_open_only_from_where_there_is_a_hole() {
        let mut armor = Armor::new();
        let outside = Vec2::new(HALF_SIZE + 16.0, 0.0);
        assert!(!armor.is_open_from(outside));
        armor.burn(outside, 56.0);
        assert!(armor.is_open_from(outside));
        assert!(!armor.is_open_from(-outside), "the far side still stands");
    }

    #[test]
    fn an_explosion_destroys_the_core_only_if_it_gets_that_far() {
        let mut armor = Armor::new();
        assert!(!armor.burn_core(Vec2::new(30.0, 0.0), 20.0));
        assert!(!armor.is_destroyed());
        assert!(armor.burn_core(Vec2::new(30.0, 0.0), 25.0));
        assert!(armor.is_destroyed());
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

    #[test]
    fn the_boss_is_twice_the_size_with_thicker_armor() {
        let boss = Armor::boss();
        assert_eq!(boss.half_size(), HALF_SIZE * 2.0);
        assert_eq!(boss.chips(), 48 * 48 - 32 * 32);
        assert!(boss.core_radius() > CORE_RADIUS);
    }

    #[test]
    fn the_boss_can_be_dug_out_and_its_core_takes_several_hits() {
        // Regrowing all the while, as it does in the game.
        let cooldown = (WeaponParams::TANK.cooldown / FIXED_DT).ceil() as u32 + 1;
        for bearing in bearings() {
            let mut boss = Armor::boss();
            let mut regrowth = Regrowth::default();
            let (mut shots, mut on_the_core) = (0, 0);
            while !boss.is_destroyed() {
                shots += 1;
                assert!(shots <= 40, "no way in from {bearing}");
                if fire(&mut boss, bearing * 250.0, Vec2::ZERO) == Some(Struck::Core) {
                    on_the_core += 1;
                    let left = 1.0 - on_the_core as f32 / BOSS_CORE_HITS as f32;
                    assert!((boss.core_health() - left).abs() < 1e-6);
                }
                regrowth.interrupt();
                for _ in 0..cooldown {
                    regrowth.tick(&mut boss, FIXED_DT, |_| false);
                }
            }
            assert_eq!(on_the_core, BOSS_CORE_HITS);
            assert!(shots >= 10, "only {shots} from {bearing}");
        }
    }

    #[test]
    fn only_the_core_of_the_last_boss_is_any_tougher() {
        let (first, mut last) = (Armor::boss(), Armor::last_boss());
        assert_eq!(
            (first.chips(), first.half_size()),
            (last.chips(), last.half_size())
        );
        for _ in 1..LAST_BOSS_CORE_HITS {
            last.burn_core(Vec2::ZERO, 1.0);
        }
        assert!(!last.is_destroyed());
        last.burn_core(Vec2::ZERO, 1.0);
        assert!(last.is_destroyed());
        const { assert!(LAST_BOSS_CORE_HITS > BOSS_CORE_HITS) };
    }

    #[test]
    fn the_boss_grows_back_to_exactly_its_original_shape() {
        let mut boss = Armor::boss();
        boss.rows = [0; MOST_SPAN];
        let mut regrowth = Regrowth::default();
        heal(
            &mut boss,
            &mut regrowth,
            BOSS.layer_time * (BOSS.thickness + 1) as f32,
        );
        assert_eq!(boss, Armor::boss());
    }

    /// Seconds it takes to destroy the boss, for a tank that drives round it at full speed
    /// and turns back every `swing` radians. Its aim is shaky and it gets a shot off now
    /// and then, some of which never arrive.
    fn seconds_to_dig(swing: f32, seed: u64) -> f32 {
        let mut rng = SimRng::from_seed(seed);
        let mut boss = Armor::boss();
        let mut regrowth = Regrowth::default();
        let (mut bearing, mut way) = (0.0f32, 1.0);
        for tick in 1.. {
            regrowth.tick(&mut boss, FIXED_DT, |_| false);
            bearing += way * 0.35 * FIXED_DT;
            if bearing.abs() > swing {
                way = -bearing.signum();
            }
            if tick % 72 != 0 || rng.chance(0.25) {
                continue;
            }
            let from = Vec2::from_angle(bearing) * 500.0;
            let aim = Vec2::from_angle(rng.range(-0.04, 0.04)).rotate(-from);
            if let Some(contact) = boss.contact(from, aim, 4.0) {
                regrowth.interrupt();
                boss.strike(from + aim * contact.travel, contact);
            }
            if boss.is_destroyed() {
                return tick as f32 * FIXED_DT;
            }
        }
        unreachable!("it keeps shooting until it is done")
    }

    #[test]
    fn the_boss_can_be_dug_out_by_a_tank_that_keeps_moving() {
        for (swing, most) in [(0.4, 45.0), (1.5, 95.0), (f32::MAX, 160.0)] {
            let mut times: Vec<f32> = (0..15).map(|seed| seconds_to_dig(swing, seed)).collect();
            times.sort_by(f32::total_cmp);
            assert!(times[7] < most, "{} s when swinging {swing}", times[7]);
        }
    }
}
