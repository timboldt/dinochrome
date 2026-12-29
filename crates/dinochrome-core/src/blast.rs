//! Explosions, and what they reach.
//!
//! An explosion is a ring that spreads out from a point and fades. Whatever the ring
//! touches is hit, and a drone that is hit explodes in turn, which is all there is
//! to a chain reaction. Because a ring takes time to spread, a chain visibly ripples
//! outward instead of happening all at once.
//!
//! Walls stop it. Something is only reached if there is a clear line to it from the
//! middle of the explosion, so standing round a corner is standing in cover.

use glam::Vec2;

use crate::grid::Grid;
use crate::los::line_of_sight;

/// How fast every ring spreads, in pixels per second.
const SPEED: f32 = 240.0;

/// How long a ring hangs in the air, harmless, once it has stopped, in seconds.
const FADE: f32 = 0.2;

/// What kind of explosion it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlastParams {
    /// How far the ring spreads, in pixels. It burns away all the armor it covers.
    pub reach: f32,
    /// Damage it does to the tank.
    pub damage: i32,
    /// The smaller explosions it goes on setting off around itself, if it does: an
    /// [`Inferno`].
    pub secondary: Option<&'static Fire>,
    /// The explosion each of the pieces it throws out ends in, if it throws any.
    pub shrapnel: Option<&'static BlastParams>,
    /// Whether it can destroy a factory's core, once there is a way in.
    pub cracks_core: bool,
    /// Damage it does to a drone, which is more than all but the toughest can take.
    pub force: i32,
}

impl BlastParams {
    /// A drone going up.
    pub const DRONE: Self = Self {
        reach: 56.0,
        damage: 20,
        secondary: None,
        shrapnel: None,
        cracks_core: true,
        force: 60,
    };

    /// A swarmer going up.
    pub const SWARMER: Self = Self {
        reach: 44.0,
        damage: 8,
        secondary: None,
        shrapnel: None,
        cracks_core: true,
        force: 60,
    };

    /// A bulwark going up.
    pub const BULWARK: Self = Self {
        reach: 76.0,
        damage: 30,
        secondary: None,
        shrapnel: None,
        cracks_core: true,
        force: 60,
    };

    /// A powderkeg going up. It spreads even wider than a factory, but hurts a little
    /// less.
    pub const POWDERKEG: Self = Self {
        reach: 130.0,
        damage: 40,
        secondary: None,
        shrapnel: Some(&Self::SHRAPNEL),
        cracks_core: true,
        force: 200,
    };

    /// A mine going off.
    pub const MINE: Self = Self {
        reach: 64.0,
        damage: 30,
        secondary: None,
        shrapnel: None,
        cracks_core: true,
        force: 60,
    };

    /// A missile shot down: enough to finish off a drone, if there is one beside it.
    pub const MISSILE: Self = Self {
        reach: 32.0,
        damage: 5,
        secondary: None,
        shrapnel: None,
        cracks_core: false,
        force: 20,
    };

    /// One of the player's own missiles arriving.
    ///
    /// Takes out any drone but a keeper, and opens up a factory. It leaves the core
    /// alone, so finishing a factory is still a matter of aiming. It never hurts the tank
    /// that launched it.
    pub const ROCKET: Self = Self {
        reach: 72.0,
        damage: 0,
        secondary: None,
        shrapnel: None,
        cracks_core: false,
        force: 120,
    };

    /// The player's tank going up.
    pub const TANK: Self = Self {
        reach: 72.0,
        damage: 0,
        secondary: None,
        shrapnel: None,
        cracks_core: true,
        force: 60,
    };

    /// A factory's core going up.
    pub const CORE: Self = Self {
        reach: 120.0,
        damage: 50,
        secondary: Some(&Fire::FACTORY),
        shrapnel: None,
        cracks_core: true,
        force: 200,
    };

    /// The boss going up.
    ///
    /// It sweeps the whole clearing and takes everything in it along, except the tank,
    /// which has won.
    pub const BOSS: Self = Self {
        reach: 700.0,
        damage: 0,
        secondary: Some(&Fire::BOSS),
        shrapnel: None,
        cracks_core: true,
        force: 200,
    };

    /// One of the many explosions that follow the boss's.
    pub const BOSS_DEBRIS: Self = Self {
        reach: 80.0,
        damage: 0,
        secondary: None,
        shrapnel: None,
        cracks_core: true,
        force: 60,
    };

    /// One of the smaller explosions that follow a core's.
    ///
    /// Barely hurts the tank, so that being caught in the whole [`Inferno`] is
    /// ruinous and not quite fatal.
    pub const DEBRIS: Self = Self {
        reach: 48.0,
        damage: 3,
        secondary: None,
        shrapnel: None,
        cracks_core: true,
        force: 60,
    };

    /// A piece of a powderkeg going up, wherever it came down.
    ///
    /// They leave a factory's core alone, or one shot at a powderkeg drifting past
    /// could destroy a whole factory.
    pub const SHRAPNEL: Self = Self {
        reach: 48.0,
        damage: 14,
        secondary: None,
        shrapnel: None,
        cracks_core: false,
        force: 60,
    };
}

/// How deep a rocket burns into the boss's armor, in pixels.
///
/// No more than a shell does. It would blow the boss wide open otherwise, and five of
/// them would skip the fight. There they are for clearing the escort out of the way.
const ROCKET_ON_BOSS: f32 = 20.0;

impl BlastParams {
    /// How far from its middle it burns away armor, in pixels.
    pub fn burns(&self, boss: bool) -> f32 {
        if boss && *self == Self::ROCKET {
            ROCKET_ON_BOSS
        } else {
            self.reach
        }
    }
}

/// How many pieces a powderkeg flies into.
pub const PIECES: u32 = 8;

/// The slowest and the fastest they fly, in pixels per second. A ring spreads at a speed
/// between the two, so some come out ahead of it and some behind.
pub const PIECE_SPEED: (f32, f32) = (200.0, 400.0);

/// The nearest and the furthest they come down, in pixels, if nothing is in the way.
pub const PIECE_FLIGHT: (f32, f32) = (110.0, 260.0);

/// One explosion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blast {
    params: BlastParams,
    age: f32,
}

impl Blast {
    /// An explosion that has only just begun.
    pub fn new(params: BlastParams) -> Self {
        Self { params, age: 0.0 }
    }

    /// What kind it is.
    pub fn params(&self) -> BlastParams {
        self.params
    }

    /// Spreads for one tick, and returns whether it can still hurt anything.
    pub fn tick(&mut self, dt: f32) -> bool {
        let spreading = self.radius() < self.params.reach;
        self.age += dt;
        spreading
    }

    /// How far the ring has got, in pixels.
    pub fn radius(&self) -> f32 {
        (self.age * SPEED).min(self.params.reach)
    }

    /// How bright it still is, from 1 while it spreads down to 0 when it is over.
    pub fn brightness(&self) -> f32 {
        let hanging = self.age - self.params.reach / SPEED;
        (1.0 - hanging / FADE).clamp(0.0, 1.0)
    }

    /// Whether there is nothing left of it.
    pub fn is_over(&self) -> bool {
        self.brightness() == 0.0
    }

    /// Whether the ring, centred on `from`, has reached a circle of `radius` at `at`.
    pub fn reaches(&self, grid: &Grid, from: Vec2, at: Vec2, radius: f32) -> bool {
        from.distance(at) <= self.radius() + radius && line_of_sight(grid, from, at)
    }
}

/// A string of smaller explosions that follows a big one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fire {
    /// What each of them is like.
    pub debris: BlastParams,
    /// How far from the first they can be, in pixels.
    pub scatter: f32,
    /// How long they go on, in seconds.
    time: f32,
    /// Seconds between them.
    interval: f32,
}

impl Fire {
    /// What follows a factory going up.
    pub const FACTORY: Self = Self {
        debris: BlastParams::DEBRIS,
        scatter: 90.0,
        time: 1.5,
        interval: 0.125,
    };

    /// What follows the boss going up.
    pub const BOSS: Self = Self {
        debris: BlastParams::BOSS_DEBRIS,
        scatter: 210.0,
        time: 3.2,
        interval: 0.04,
    };
}

/// A [`Fire`] that is burning.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inferno {
    fire: Fire,
    age: f32,
    since_last: f32,
}

impl Inferno {
    /// One that has only just begun.
    pub fn new(fire: Fire) -> Self {
        Self {
            fire,
            age: 0.0,
            since_last: 0.0,
        }
    }

    /// What kind it is.
    pub fn fire(&self) -> Fire {
        self.fire
    }

    /// Advances by one tick, and returns whether another explosion is due.
    pub fn tick(&mut self, dt: f32) -> bool {
        self.age += dt;
        self.since_last += dt;
        let due = !self.is_over() && self.since_last >= self.fire.interval;
        if due {
            self.since_last = 0.0;
        }
        due
    }

    /// Whether it has burned itself out.
    pub fn is_over(&self) -> bool {
        self.age >= self.fire.time
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FIXED_DT;
    use crate::grid::CELL_SIZE;
    use glam::IVec2;

    fn open() -> Grid {
        Grid::from_rows(&[".......", ".......", "......."])
    }

    #[test]
    fn a_ring_spreads_to_its_reach_and_then_fades_out() {
        let mut blast = Blast::new(BlastParams::DRONE);
        let mut before = blast.radius();
        assert_eq!(before, 0.0);
        while blast.tick(FIXED_DT) {
            assert!(blast.radius() > before);
            assert!(!blast.is_over(), "gone before it finished spreading");
            before = blast.radius();
        }
        assert_eq!(blast.radius(), BlastParams::DRONE.reach);
        for _ in 0..60 {
            assert!(!blast.tick(FIXED_DT), "a spent ring did harm");
        }
        assert!(blast.is_over());
    }

    #[test]
    fn the_last_tick_that_can_hurt_covers_the_full_reach() {
        let mut blast = Blast::new(BlastParams::DRONE);
        let mut widest = 0.0;
        while blast.tick(FIXED_DT) {
            widest = blast.radius();
        }
        assert_eq!(widest, BlastParams::DRONE.reach);
    }

    #[test]
    fn a_ring_reaches_near_things_before_far_ones() {
        let grid = open();
        let from = grid.cell_center(IVec2::new(1, 1));
        let mut blast = Blast::new(BlastParams::DRONE);
        let mut when = |distance: f32| {
            blast = Blast::new(BlastParams::DRONE);
            for tick in 0..60 {
                if !blast.tick(FIXED_DT) {
                    break;
                }
                if blast.reaches(&grid, from, from + Vec2::X * distance, 14.0) {
                    return Some(tick);
                }
            }
            None
        };
        let near = when(20.0).expect("close by");
        let far = when(BlastParams::DRONE.reach + 13.0).expect("just in reach");
        assert!(near < far);
        assert_eq!(when(BlastParams::DRONE.reach + 15.0), None);
    }

    #[test]
    fn a_wall_is_cover() {
        let grid = Grid::from_rows(&["...#...", "...#...", "...#..."]);
        let from = grid.cell_center(IVec2::new(2, 1));
        let mut blast = Blast::new(BlastParams::CORE);
        while blast.tick(FIXED_DT) {}
        let behind = from + Vec2::X * CELL_SIZE * 1.5;
        assert!(behind.distance(from) < BlastParams::CORE.reach);
        assert!(!blast.reaches(&grid, from, behind, 20.0));
        assert!(blast.reaches(&grid, from, from - Vec2::X * CELL_SIZE * 1.5, 20.0));
    }

    #[test]
    fn a_whole_inferno_is_ruinous_but_not_fatal() {
        let mut inferno = Inferno::new(Fire::FACTORY);
        let mut damage = BlastParams::CORE.damage;
        while !inferno.is_over() {
            if inferno.tick(FIXED_DT) {
                damage += BlastParams::DEBRIS.damage;
            }
        }
        assert!((60..100).contains(&damage), "{damage} of 100");
    }
}
