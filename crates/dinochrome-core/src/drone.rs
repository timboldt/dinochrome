//! The kinds of drone: what they are made of, and how each one thinks.
//!
//! This is the difficulty curve made explicit. A factory on level one builds
//! nothing but the dumbest kind; each level unlocks the next one up and shifts the
//! mix toward it, so the maze does not merely get bigger as the game goes on — it
//! gets meaner in a way the player can name after the first time one of them
//! comes round a corner already pointing the right way.
//!
//! # What is here and what is not
//!
//! The decision that tells the kinds apart is *which cell do I head for next*
//! ([`Pursuit`]), and it is answered here as a pure function of the grid. Turning a chosen cell into a heading, and a heading into a
//! position, is the same [`crate::hull`] and [`crate::collision`] code the player's
//! tank goes through — a drone is not a special case of movement, it just has
//! something other than a keyboard deciding where it wants to go.
//!
//! Any of them does damage by running into the tank, and is destroyed doing it. Most
//! of them have no gun and no other way to hurt anyone.
//!
//! All of them are slower than the player's tank. Being able to break contact and
//! come back on your own terms is most of what makes the maze a place to fight in
//! rather than a place to be cornered in, so nothing chases you down by simply
//! being quicker; an assassin gets you because it knows the way, not because it
//! outruns you.

use std::f32::consts::TAU;

use glam::{IVec2, Vec2};

use crate::blast::BlastParams;
use crate::grid::Grid;
use crate::hull::HullParams;
use crate::rng::SimRng;
use crate::turret::wrap_angle;
use crate::weapon::WeaponParams;
use crate::{BOSS_LEVEL, LAST_LEVEL, is_boss_level};

/// How many drone kinds there are. The spawn table is indexed by this.
pub const KIND_COUNT: usize = 9;

/// The kinds of drone, dumbest first.
///
/// Ordering is the difficulty ordering, and [`DroneKind::ALL`] is in it, so a
/// spawn table can be written as a plain array without a lookup.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum DroneKind {
    /// Wanders at random, unarmed, with no idea you are there. Dangerous only in
    /// the way a loose wire is: do not touch it.
    Drifter,
    /// Tiny, quick and unarmed, and never alone: they come in groups that stay
    /// together. One explosion does for the lot.
    Swarmer,
    /// Unarmed. Wanders until it has a clear run at you, and then takes it, weaving.
    Lancer,
    /// Drifts about like a drifter, only slower, and minds its own business. Shoot it
    /// and it takes everything around it along, factory walls included.
    Powderkeg,
    /// Drives straight at you, taking whichever opening leads that way. Loses you
    /// to any wall it cannot see round, which is the whole of its weakness.
    Hunter,
    /// Slow, armed and armored. It takes a lot of shells, and is a lot of corridor to
    /// get past.
    Bulwark,
    /// Unarmed, and in no hurry to meet you. It leaves mines behind it: see
    /// [`crate::mine`].
    Sapper,
    /// Pathfinds. There is no corner it does not know the way around; the only
    /// thing that beats it is killing it.
    Assassin,
    /// Guards the boss, which builds a new one only when it has lost one. A living shield: unarmed, very
    /// tough, and always trying to be between you and what it guards.
    Warden,
}

impl DroneKind {
    /// Every kind, in difficulty order.
    pub const ALL: [Self; KIND_COUNT] = [
        Self::Drifter,
        Self::Swarmer,
        Self::Lancer,
        Self::Powderkeg,
        Self::Hunter,
        Self::Bulwark,
        Self::Sapper,
        Self::Assassin,
        Self::Warden,
    ];

    /// The first level this kind is on.
    pub const fn unlock_level(self) -> u32 {
        match self {
            Self::Drifter => 1,
            Self::Swarmer => 2,
            Self::Lancer => 3,
            Self::Powderkeg => 4,
            Self::Hunter => 5,
            Self::Bulwark => 6,
            Self::Sapper => 7,
            Self::Assassin => 8,
            Self::Warden => BOSS_LEVEL,
        }
    }

    /// The first level on which this kind comes with a twist, if it has one: the same
    /// level of the second lap that it first appeared on in the first.
    ///
    /// Every wanderer with a twist is drawn toward the player: see [`drawn_step`]. For
    /// drifters that is all there is to it. When one of a group of
    /// swarmers is destroyed, the others come at the player from the sides: see
    /// [`Flank`]. Lancers see further and
    /// are faster: see [`DroneKind::lunge`] and [`DroneKind::hull`]. Powderkegs are
    /// faster too. Hunters fire missiles: see [`DroneKind::weapon`].
    /// Bulwarks carry a shield: see [`shielded`]. Sappers bury their mines, and lay fewer:
    /// see [`crate::mine::Layer::sparing`]. Assassins keep their
    /// distance and fire missiles: see [`stand_off`].
    pub const fn twist_level(self) -> Option<u32> {
        match self {
            Self::Drifter
            | Self::Swarmer
            | Self::Lancer
            | Self::Powderkeg
            | Self::Hunter
            | Self::Bulwark
            | Self::Sapper
            | Self::Assassin => Some(BOSS_LEVEL + self.unlock_level()),
            _ => None,
        }
    }

    /// Whether this kind has its twist on a level.
    pub fn is_twisted(self, level: u32) -> bool {
        self.twist_level().is_some_and(|from| level >= from)
    }

    /// How near the player one must be, with a clear run, to drive straight at them, in
    /// pixels, with its twist or without.
    pub fn lunge(self, twisted: bool) -> f32 {
        match self {
            Self::Lancer if twisted => FAR_SIGHT,
            Self::Assassin if twisted => 0.0,
            _ => self.params().lunge,
        }
    }

    /// What it fires, if anything, with its twist or without.
    pub fn weapon(self, twisted: bool) -> Option<WeaponParams> {
        match self {
            Self::Hunter | Self::Assassin if twisted => Some(WeaponParams::TRACKER),
            _ => self.params().weapon,
        }
    }

    /// How it moves, with its twist or without.
    pub fn hull(self, twisted: bool) -> HullParams {
        let hull = self.params().hull;
        match self {
            Self::Lancer if twisted => HullParams {
                max_speed: FAST_CHARGE,
                ..hull
            },
            Self::Powderkeg if twisted => HullParams {
                max_speed: ROLLING_KEG,
                ..hull
            },
            _ => hull,
        }
    }

    /// What destroying one is worth.
    pub const fn points(self) -> u32 {
        match self {
            Self::Swarmer => 15,
            Self::Drifter => 25,
            Self::Lancer => 50,
            Self::Powderkeg => 50,
            Self::Sapper => 75,
            Self::Hunter => 100,
            Self::Bulwark => 150,
            Self::Assassin => 200,
            // Not much for its health, because there is always another.
            Self::Warden => 100,
        }
    }

    /// Everything that makes this kind what it is.
    pub const fn params(self) -> DroneParams {
        match self {
            Self::Drifter => DroneParams {
                hull: HullParams {
                    max_speed: 70.0,
                    accel: 240.0,
                    brake: 320.0,
                },
                weapon: None,
                cruise: 1.0,
                radius: 14.0,
                group: 1,
                ram: 50,
                health: 20,
                sight: 0.0,
                lunge: 0.0,
                weave: 0.0,
                repath: 0.0,
                pursuit: Pursuit::Wander,
                blast: BlastParams::DRONE,
            },
            Self::Swarmer => DroneParams {
                hull: HullParams {
                    max_speed: 130.0,
                    accel: 500.0,
                    brake: 600.0,
                },
                weapon: None,
                cruise: 1.0,
                radius: 8.0,
                group: 3,
                ram: 20,
                health: 10,
                sight: 0.0,
                lunge: 0.0,
                weave: 0.0,
                repath: 0.0,
                pursuit: Pursuit::Wander,
                blast: BlastParams::SWARMER,
            },
            Self::Lancer => DroneParams {
                hull: HullParams {
                    max_speed: 150.0,
                    accel: 700.0,
                    brake: 700.0,
                },
                weapon: None,
                // Ambles about, and saves its speed for the charge.
                cruise: 0.5,
                radius: 14.0,
                group: 1,
                ram: 50,
                health: 20,
                sight: 0.0,
                lunge: 320.0,
                weave: 1.0,
                repath: 0.0,
                pursuit: Pursuit::Wander,
                blast: BlastParams::DRONE,
            },
            Self::Powderkeg => DroneParams {
                hull: HullParams {
                    max_speed: 55.0,
                    accel: 240.0,
                    brake: 320.0,
                },
                weapon: None,
                cruise: 1.0,
                radius: 14.0,
                group: 1,
                ram: 50,
                health: 20,
                sight: 0.0,
                lunge: 0.0,
                weave: 0.0,
                repath: 0.0,
                pursuit: Pursuit::Wander,
                blast: BlastParams::POWDERKEG,
            },
            Self::Hunter => DroneParams {
                hull: HullParams {
                    max_speed: 115.0,
                    accel: 440.0,
                    brake: 560.0,
                },
                weapon: Some(WeaponParams {
                    shell_speed: 260.0,
                    cooldown: 2.6,
                    range: 320.0,
                    damage: 10,
                    homing: 0.0,
                }),
                // Exactly its shell's range: it never takes a shot that gives out
                // in mid-air, and never declines one it could have landed.
                cruise: 1.0,
                radius: 14.0,
                group: 1,
                ram: 50,
                health: 20,
                sight: 320.0,
                lunge: 128.0,
                weave: 0.0,
                repath: 0.0,
                pursuit: Pursuit::Greedy,
                blast: BlastParams::DRONE,
            },
            Self::Bulwark => DroneParams {
                hull: HullParams {
                    max_speed: 45.0,
                    accel: 160.0,
                    brake: 240.0,
                },
                weapon: Some(WeaponParams {
                    shell_speed: 220.0,
                    cooldown: 2.6,
                    range: 320.0,
                    damage: 12,
                    homing: 0.0,
                }),
                // Wide enough to fill most of a corridor, and just narrow enough to
                // fit past a factory's wall.
                cruise: 1.0,
                radius: 20.0,
                group: 1,
                ram: 50,
                health: 100,
                sight: 320.0,
                lunge: 128.0,
                weave: 0.0,
                repath: 0.0,
                pursuit: Pursuit::Greedy,
                blast: BlastParams::BULWARK,
            },
            Self::Sapper => DroneParams {
                hull: HullParams {
                    max_speed: 110.0,
                    accel: 240.0,
                    brake: 320.0,
                },
                weapon: None,
                cruise: 1.0,
                radius: 14.0,
                group: 1,
                ram: 50,
                health: 20,
                sight: 0.0,
                lunge: 0.0,
                weave: 0.0,
                repath: 0.0,
                pursuit: Pursuit::Wander,
                blast: BlastParams::DRONE,
            },
            Self::Assassin => DroneParams {
                hull: HullParams {
                    max_speed: 155.0,
                    accel: 520.0,
                    brake: 640.0,
                },
                weapon: Some(WeaponParams {
                    shell_speed: 300.0,
                    cooldown: 2.0,
                    range: 320.0,
                    damage: 12,
                    homing: 0.0,
                }),
                // Routes twice a second. Fast enough that dodging round one cell does
                // not shake it; slow enough that a dozen of them are a rounding error
                // in the frame budget. Callers stagger the phase: see [`repath_phase`].
                cruise: 1.0,
                radius: 14.0,
                group: 1,
                ram: 50,
                health: 40,
                sight: 320.0,
                lunge: 128.0,
                weave: 0.0,
                repath: 0.5,
                pursuit: Pursuit::Path,
                blast: BlastParams::DRONE,
            },
            Self::Warden => DroneParams {
                hull: HullParams {
                    max_speed: 55.0,
                    accel: 200.0,
                    brake: 400.0,
                },
                weapon: None,
                cruise: 1.0,
                radius: 22.0,
                group: 1,
                ram: 50,
                health: 200,
                sight: 0.0,
                lunge: 0.0,
                weave: 0.0,
                repath: 0.0,
                pursuit: Pursuit::Guard,
                blast: BlastParams::BULWARK,
            },
        }
    }
}

/// How long a drone must have the player in sight before it opens fire, in seconds.
///
/// Without it, coming round a corner into a drone's view would be punished before
/// there was anything the player could do about it.
pub const REACTION_TIME: f32 = 0.6;

/// How a drone decides which cell to head for next.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Pursuit {
    /// Any open neighbour, preferring not to double back.
    Wander,
    /// Whichever open neighbour gets nearer the player, falling back to wandering
    /// where none of them does.
    Greedy,
    /// The first step of an A* route to the player.
    Path,
    /// Not a cell at all, but a place on a ring round what it guards: see
    /// [`guard_station`].
    Guard,
}

/// How far from the middle of what it guards a warden keeps, in pixels.
///
/// Just clear of the corners of the boss, so that it can go all the way round.
pub const GUARD_RING: f32 = 165.0;

/// How far round the ring a warden looks ahead, in radians.
const GUARD_STRIDE: f32 = 0.4;

/// Where a guard at `at` should head for, to get between `threat` and what it guards.
///
/// All of them are relative to the middle of what it guards. `ring` is how far out it
/// stands, and `beside` how far to one side of the line between the two, in radians. It
/// goes round whichever way is shorter.
pub fn guard_station(at: Vec2, threat: Vec2, ring: f32, beside: f32) -> Vec2 {
    let now = at.to_angle();
    let off = wrap_angle(threat.to_angle() + beside - now);
    let stride = off.clamp(-GUARD_STRIDE, GUARD_STRIDE);
    // As far out as makes the way there run along the ring and not inside it.
    Vec2::from_angle(now + stride) * ring / stride.cos()
}

/// How a warden that marks the player moves. The one that keeps to the ring moves as
/// [`DroneKind::params`] says.
///
/// Slower than the tank, like everything else.
pub const MARKER_HULL: HullParams = HullParams {
    max_speed: 125.0,
    accel: 420.0,
    brake: 560.0,
};

/// Hit points of a warden that marks the player: half the other's.
pub const MARKER_HEALTH: i32 = 100;

/// How far in front of the tank a marker keeps, in pixels.
///
/// Far enough to leave the tank room to turn, and near enough to be in the way.
pub const MARKING: f32 = 125.0;

/// The furthest from the middle of what it guards a marker goes, in pixels. Short of the
/// edge of the clearing.
pub const LEASH: f32 = 560.0;

/// How long a marker stays in front of the player before it lunges, in seconds.
const LUNGE_AFTER: f32 = 3.0;

/// How long a lunge lasts, in seconds.
const LUNGE_TIME: f32 = 1.0;

/// How near a lunge gets to the tank, in pixels. It is a feint, and stops short.
const LUNGE_SHORT: f32 = 75.0;

/// How near the tank must be for a marker to bother lunging, in pixels.
const LUNGE_FROM: f32 = 200.0;

/// A warden that comes out to mark the player, as in basketball.
///
/// It gets between them and what it guards, close in front of them, and lunges at them
/// every so often, though never all the way. It gives up at the end of its [`LEASH`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Marker {
    /// Seconds it has been close to the player, since it last lunged.
    close: f32,
}

impl Marker {
    /// Where to head for this tick, for a marker at `at` and a player at `threat`, both
    /// relative to the middle of what it guards.
    pub fn target(&mut self, at: Vec2, threat: Vec2, dt: f32) -> Vec2 {
        let near = at.distance(threat) <= LUNGE_FROM && threat.length() <= LEASH;
        self.close = if near && self.close < LUNGE_AFTER + LUNGE_TIME {
            self.close + dt
        } else {
            0.0
        };
        if self.close > LUNGE_AFTER {
            return threat + (at - threat).normalize_or(Vec2::X) * LUNGE_SHORT;
        }
        let ring = threat.length() - MARKING;
        if ring < GUARD_RING {
            // The player is right up against the boss, where there is no room in between.
            guard_station(at, threat, GUARD_RING, SHOULDER)
        } else {
            guard_station(at, threat, ring.min(LEASH), 0.0)
        }
    }
}

/// How far to one side of such a player it stands, in radians, so as not to run into them.
const SHOULDER: f32 = 0.29;

/// Everything that distinguishes one kind of drone from another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DroneParams {
    /// How it moves.
    pub hull: HullParams,
    /// What it fires, if it has a gun. It fires only with the player in range and
    /// in plain sight.
    pub weapon: Option<WeaponParams>,
    /// How much of its top speed it uses when it is not going straight for the player.
    pub cruise: f32,
    /// Radius of its collider, in pixels.
    pub radius: f32,
    /// How many a factory builds at once. A group counts as one drone toward how many
    /// it may have alive.
    pub group: usize,
    /// Damage it does to the tank by running into it.
    pub ram: i32,
    /// Hit points. The tank's shell does twenty, so this is a shell count.
    pub health: i32,
    /// How far it can see to shoot, in world units. Zero for an unarmed kind.
    pub sight: f32,
    /// How near the player it must be, with a clear run, to drop everything and drive
    /// straight at them. Zero for a kind that never does.
    pub lunge: f32,
    /// How far it swings to either side as it drives at the player, in radians.
    pub weave: f32,
    /// Seconds between route recomputes. Zero for a kind that does not path.
    pub repath: f32,
    /// How it chooses where to go.
    pub pursuit: Pursuit,
    /// What it does when it is destroyed.
    pub blast: BlastParams,
}

/// How common each kind is on each of the first levels, dumbest first.
///
/// A new kind starts rare. Only one thing gets worse from one level to the next: a
/// new kind that attacks arrives on levels 2, 3, 5, 6 and 8, and a factory may have one more drone
/// alive on levels 4 and 7 (see [`crate::production::live_cap`]). Later levels keep some
/// of the cheap ones, so that there is always something worth shooting at.
const MIX: [[u8; KIND_COUNT]; 9] = [
    [10, 0, 0, 0, 0, 0, 0, 0, 0],
    [7, 3, 0, 0, 0, 0, 0, 0, 0],
    [8, 2, 2, 0, 0, 0, 0, 0, 0],
    [4, 2, 2, 1, 0, 0, 0, 0, 0],
    [3, 2, 2, 1, 1, 0, 0, 0, 0],
    [2, 2, 2, 1, 1, 1, 0, 0, 0],
    [1, 2, 2, 1, 1, 1, 1, 0, 0],
    [1, 2, 2, 1, 1, 1, 1, 1, 0],
    [1, 1, 2, 1, 1, 1, 1, 1, 0],
];

/// The same for the boss.
///
/// No sappers and no powderkegs. Mines and powderkegs going off burn armor, so having
/// them round the boss would do the player's work.
const BOSS_MIX: [u8; KIND_COUNT] = [1, 2, 2, 0, 1, 1, 0, 1, 0];

/// The least share of a level's drones that a kind makes up when its twist is new, so
/// that there is no missing it.
const TWIST_SHARE: f32 = 0.2;

/// The level on which hitting one swarm stirs up the others nearby: the one before the
/// boss comes back, which has no new kind.
pub const NEST_LEVEL: u32 = 2 * BOSS_LEVEL - 1;

/// How a swarmer moves once it has been stirred up on `level`.
///
/// On [`NEST_LEVEL`] that is faster than the tank, so there is no driving away from a
/// whole nest.
pub fn angry_hull(level: u32) -> HullParams {
    let calm = DroneKind::Swarmer.hull(true);
    if level != NEST_LEVEL {
        return calm;
    }
    HullParams {
        max_speed: 210.0,
        accel: 900.0,
        brake: 900.0,
    }
}

/// How common each kind is on [`NEST_LEVEL`]: enough swarmers for there to be others
/// nearby, and lancers, which come and go. No bulwarks and few hunters and assassins,
/// because a wall of those keeps the player away from the factories altogether.
const NEST_MIX: [u8; KIND_COUNT] = [0, 6, 3, 1, 2, 0, 1, 1, 0];

/// How near a swarm must be to one that is hit to be stirred up as well, in pixels, or
/// `None` on levels where that does not happen. Six cells, so a careful player can still
/// wait for them to drift apart.
pub fn stirs_up(level: u32) -> Option<f32> {
    (level == NEST_LEVEL).then_some(384.0)
}

/// The same for the last boss. An assassin now and then keeps the player from stopping to
/// shoot. Hunters fire homing missiles by then as well, and both, with the boss's own,
/// would leave no time to shoot at anything else.
const LAST_BOSS_MIX: [u8; KIND_COUNT] = [2, 2, 2, 0, 0, 1, 0, 1, 0];

/// How likely a factory on `level` is to build each kind, relative to the others.
///
/// All zero for level zero, which builds nothing. Levels past the last of [`MIX`] are
/// like the last.
pub fn spawn_weights(level: u32) -> [f32; KIND_COUNT] {
    if level == LAST_LEVEL {
        return LAST_BOSS_MIX.map(f32::from);
    }
    if is_boss_level(level) {
        return BOSS_MIX.map(f32::from);
    }
    if level == NEST_LEVEL {
        return NEST_MIX.map(f32::from);
    }
    // The second lap goes through the same mixes again, but with more of the kind whose
    // twist is new.
    let row = if (BOSS_LEVEL + 1..=BOSS_LEVEL + 9).contains(&level) {
        level - BOSS_LEVEL
    } else {
        level
    };
    let Some(row) = (row as usize).checked_sub(1) else {
        return [0.0; KIND_COUNT];
    };
    let mut weights = MIX[row.min(MIX.len() - 1)].map(f32::from);
    for (index, kind) in DroneKind::ALL.into_iter().enumerate() {
        if kind.twist_level() == Some(level) {
            let others = weights.iter().sum::<f32>() - weights[index];
            weights[index] = weights[index].max(others * TWIST_SHARE / (1.0 - TWIST_SHARE));
        }
    }
    weights
}

/// Picks a kind for `level` from a roll in `0.0..1.0`.
///
/// Out-of-range rolls are clamped rather than rejected: this is called with the
/// output of [`crate::rng::SimRng::unit`], and a roll that lands exactly on the
/// end of the range should build the last kind rather than panic.
///
/// `None` on a level with nothing unlocked yet. That is level zero, which is there
/// for playtesting factories without anything coming out of them.
pub fn kind_at(level: u32, roll: f32) -> Option<DroneKind> {
    let weights = spawn_weights(level);
    let total: f32 = weights.iter().sum();
    if total <= 0.0 {
        return None;
    }

    let mut ticket = roll.clamp(0.0, 1.0) * total;
    for (index, weight) in weights.iter().enumerate() {
        // Tested before the subtraction, and against the weight rather than
        // against zero, so a kind with no weight can never win. Subtracting first
        // and asking afterwards lets a roll of exactly 1.0 fall past every kind
        // with a share of the table and land on one with none of it.
        if ticket < *weight {
            return Some(DroneKind::ALL[index]);
        }
        ticket -= weight;
    }
    // Only reachable when the roll lands exactly on the total, which the clamp
    // above allows: that is the far end of the last kind that has a share.
    let last = weights
        .iter()
        .rposition(|weight| *weight > 0.0)
        .expect("a positive total has a positive weight in it");
    Some(DroneKind::ALL[last])
}

/// Spreads a fleet's route recomputes across the interval instead of bunching them.
///
/// Twenty assassins that all repath on the same tick cost twenty searches in one
/// frame and nothing in the next twenty-nine. Offsetting each one by a slice of
/// the interval turns the same total work into an even trickle, which is the
/// difference between a hitch the player can feel and one nobody ever measures.
///
/// `serial` is any per-drone number that differs between drones; the spawn order
/// is what callers have.
pub fn repath_phase(interval: f32, serial: u32) -> f32 {
    /// Number of slices the interval is cut into. Coprime with nothing in
    /// particular — it only has to be more than the drones alive at once, which a
    /// factory cap keeps well under this.
    const SLICES: u32 = 64;

    interval * (serial % SLICES) as f32 / SLICES as f32
}

/// How many drones' worth of a factory's limit these live ones take up.
///
/// A group counts as one until the last of it is gone.
pub fn places_taken(live: impl IntoIterator<Item = DroneKind>) -> usize {
    let mut counts = [0usize; KIND_COUNT];
    for kind in live {
        counts[kind as usize] += 1;
    }
    DroneKind::ALL
        .iter()
        .map(|kind| counts[*kind as usize].div_ceil(kind.params().group))
        .sum()
}

/// A roll that comes out the same for every member of a group at the same `step`.
///
/// It is what keeps a swarm together: wandering is a pure function of where a drone is
/// and what it rolls, so drones that start together and roll alike go the same way.
pub fn group_roll(group: u64, step: u32) -> f32 {
    SimRng::from_seed(group ^ u64::from(step).wrapping_mul(0x9E37_79B9_7F4A_7C15)).unit()
}

/// How far away a lancer with a twist starts its charge, in pixels: twice as far as an
/// ordinary one, but still within reach of the player's gun.
const FAR_SIGHT: f32 = 640.0;

/// The top speed of a lancer with a twist, in pixels per second. The tank does 180, so
/// there is no driving away from one.
const FAST_CHARGE: f32 = 210.0;

/// The top speed of a powderkeg with a twist, in pixels per second. Fast enough to be a
/// worry, and slow enough to back away from and shoot.
const ROLLING_KEG: f32 = 80.0;

/// How far to either side of its front a bulwark's shield reaches, in radians.
const SHIELD_REACH: f32 = 1.1;

/// How fast a shield turns, in radians per second. Slower than the tank can drive round
/// one in the open.
const SHIELD_TURN: f32 = 0.9;

/// What a shell does to a drone behind a shield that faces along `facing`, when it hits
/// on the side that `from` points to.
///
/// Half, and not nothing: a bulwark fills a corridor, so there has to be a way past one
/// for a player in a dead end.
pub fn shielded(damage: i32, facing: f32, from: Vec2) -> i32 {
    if wrap_angle(from.to_angle() - facing).abs() <= SHIELD_REACH {
        damage / 2
    } else {
        damage
    }
}

/// Turns a shield toward a bearing.
pub fn turn_shield(facing: f32, toward: f32, dt: f32) -> f32 {
    let most = SHIELD_TURN * dt;
    wrap_angle(facing + wrap_angle(toward - facing).clamp(-most, most))
}

/// How far from the player an assassin with a twist likes to be, in pixels. Well within
/// its sight, and far enough for a missile to have room to turn.
pub const STAND_OFF: f32 = 250.0;

/// Seconds such an assassin moves to one side before it goes to the other.
pub const SIDESTEP: f32 = 1.1;

/// How far out of place it is when it stops caring about sidestepping, in pixels.
const OUT_OF_PLACE: f32 = 100.0;

/// How an assassin with a twist drives when it can see the player, who is `toward` away.
///
/// It backs off or comes closer to keep its distance, and moves to one side at the same
/// time: `side` is 1 for its left, -1 for its right and 0 for neither.
pub fn stand_off(toward: Vec2, side: f32) -> Vec2 {
    let ahead = toward.normalize_or(Vec2::X);
    let closer = ((toward.length() - STAND_OFF) / OUT_OF_PLACE).clamp(-1.0, 1.0);
    let aside = side * (1.0 - closer.abs() * 0.5);
    (ahead * closer + ahead.perp() * aside).clamp_length_max(1.0)
}

/// Seconds a weaving drone takes to swing one way, then the other, and back.
pub const WEAVE_PERIOD: f32 = 1.2;

/// Turns the direction `toward` to weave from side to side.
///
/// `swing` is the most it turns, in radians, and `time` how long the drone has been
/// at it, in seconds. It straightens up over the last stretch, `distance` pixels from
/// the end, so that it does not swerve past what it is aiming at.
pub fn weave(toward: Vec2, swing: f32, time: f32, distance: f32) -> Vec2 {
    /// Where it starts to straighten up, in pixels.
    const STRAIGHTEN: f32 = 80.0;

    let eased = swing * (distance / STRAIGHTEN).min(1.0);
    Vec2::from_angle(eased * (time * TAU / WEAVE_PERIOD).cos()).rotate(toward)
}

/// Picks the next cell for a wandering drone.
///
/// Doubling back is a last resort rather than a one-in-four chance, which is what
/// keeps a wanderer exploring the maze instead of jittering in a corridor. In a
/// dead end there is nothing else to do, so it is allowed there.
///
/// `None` only if the drone is somewhere with no open neighbour at all — walled
/// in, or standing outside the maze.
pub fn wander_step(grid: &Grid, at: IVec2, came_from: Option<IVec2>, roll: f32) -> Option<IVec2> {
    let onward = |exclude: Option<IVec2>| {
        let options: Vec<IVec2> = grid
            .open_neighbours(at)
            .filter(|next| Some(*next) != exclude)
            .collect();
        pick(&options, roll)
    };
    onward(came_from).or_else(|| onward(None))
}

/// Picks the neighbour that gets a hunter nearest `toward`.
///
/// Greed is the whole design: it takes the opening that points at you and has no
/// memory of anything it has tried. That makes it beatable by any wall it has to
/// go the wrong way round, which is what a hunter is *for* — the thing that does
/// not fall for it is the assassin, and the difference between the two should be
/// something the player can see happening.
///
/// Where no neighbour is an improvement — in the pocket of a dead end, say — it
/// wanders instead. Standing still would be worse than useless: a stuck hunter is
/// free score.
pub fn greedy_step(
    grid: &Grid,
    at: IVec2,
    toward: IVec2,
    came_from: Option<IVec2>,
    roll: f32,
) -> Option<IVec2> {
    let here = (at - toward).length_squared();
    grid.open_neighbours(at)
        .filter(|next| (*next - toward).length_squared() < here)
        // `min_by_key` keeps the first of equal keys, and `open_neighbours` is in
        // a fixed order, so a tie resolves the same way every run.
        .min_by_key(|next| (*next - toward).length_squared())
        .or_else(|| wander_step(grid, at, came_from, roll))
}

/// The nearest a flanking swarmer comes to the player while it goes round, in pixels.
const FLANK_DISTANCE: f32 = 230.0;

/// How far round it goes before it attacks, in radians.
const FLANK_TURN: f32 = 1.3;

/// How far ahead along its way round it aims, in radians.
const FLANK_AHEAD: f32 = 0.6;

/// How much closer it aims to be by then, as a share of how far away it is.
const FLANK_CLOSING: f32 = 0.8;

/// The longest a swarmer goes round before it comes in regardless, in seconds.
pub const FLANK_TIME: f32 = 6.0;

/// How near the player a flanking swarmer that has got round drops everything and drives
/// straight at them, in pixels.
pub const FLANK_LUNGE: f32 = 150.0;

/// The way round the player for one of the survivors of a broken swarm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flank {
    /// Where it set out from, as seen from the player.
    start: Vec2,
    /// Which way round it goes: 1 for anticlockwise, and -1 for clockwise.
    side: f32,
}

impl Flank {
    /// Sets out from `start`, when the middle of the survivors is at `swarm`, both as seen
    /// from the player. Each goes round the side it is already on, so two split up.
    pub fn new(start: Vec2, swarm: Vec2) -> Self {
        let side = if swarm.perp_dot(start) >= 0.0 {
            1.0
        } else {
            -1.0
        };
        Self { start, side }
    }

    /// Where to head from `now`, both as seen from the player, or `None` once it is far
    /// enough round to attack.
    ///
    /// Always a little further round, so it never cuts across in front of the player.
    pub fn next(&self, now: Vec2) -> Option<Vec2> {
        let gone = wrap_angle(now.to_angle() - self.start.to_angle()) * self.side;
        let ahead = Vec2::from_angle(FLANK_AHEAD * self.side).rotate(now.normalize_or(Vec2::X));
        (gone < FLANK_TURN).then(|| ahead * (now.length() * FLANK_CLOSING).max(FLANK_DISTANCE))
    }
}

/// How often a wanderer that is drawn toward the player gives in to it.
const PULL: f32 = 0.6;

/// Picks the next cell for a drone that wanders, but is drawn `toward` the player.
///
/// More often than not it takes the way that points at them, and otherwise it wanders. So it arrives in
/// the end, but never by a way that can be told in advance, and it does not get stuck
/// behind a wall as a hunter does.
pub fn drawn_step(
    grid: &Grid,
    at: IVec2,
    toward: IVec2,
    came_from: Option<IVec2>,
    roll: f32,
) -> Option<IVec2> {
    // Never straight back, or it would dither in front of every wall in its way.
    let nearest = grid
        .open_neighbours(at)
        .filter(|next| Some(*next) != came_from)
        .min_by_key(|next| (*next - toward).length_squared());
    // One roll does for both choices.
    if roll < PULL && nearest.is_some() {
        nearest
    } else {
        wander_step(grid, at, came_from, ((roll - PULL) / (1.0 - PULL)).max(0.0))
    }
}

/// Picks one of `options` using a roll in `0.0..1.0`.
fn pick(options: &[IVec2], roll: f32) -> Option<IVec2> {
    if options.is_empty() {
        return None;
    }
    let index = (roll.clamp(0.0, 1.0) * options.len() as f32) as usize;
    options.get(index.min(options.len() - 1)).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FIXED_DT;
    use crate::grid::ORTHOGONAL;
    use crate::hull::HullParams;
    use crate::maze::{self, MazeParams};

    /// Rolls spread across the unit interval, including both ends.
    const ROLLS: [f32; 5] = [0.0, 0.25, 0.5, 0.75, 0.999];

    /// A blind vertical pocket, open only at the bottom, with open floor above it.
    ///
    /// The trap that tells a hunter from an assassin. From `(2, 1)` the target at
    /// `(2, 4)` is three cells straight up and nine steps away in reality: the
    /// pocket points right at it and does not lead there.
    fn pocket() -> Grid {
        Grid::from_rows(&[
            ".....", // y = 5
            ".....", // y = 4  ← the target's row
            ".###.", // y = 3  ← the lid of the pocket
            ".#.#.", // y = 2
            ".#.#.", // y = 1  ← where the hunter starts
            ".....", // y = 0  ← the pocket's only mouth
        ])
    }

    #[test]
    fn nothing_outruns_the_players_tank() {
        // The one balance invariant the whole design leans on: you can always
        // break contact. A drone faster than the tank would make retreating
        // impossible and the maze a trap rather than a battlefield.
        for kind in DroneKind::ALL {
            let speed = kind.params().hull.max_speed;
            assert!(
                speed < HullParams::TANK.max_speed,
                "{kind:?} does {speed}, the tank does {}",
                HullParams::TANK.max_speed
            );
        }
    }

    /// Where a warden ends up after `seconds` of guarding against `threat`, which moves.
    fn guard(mut at: Vec2, seconds: f32, threat: impl Fn(f32) -> Vec2) -> Vec2 {
        let speed = DroneKind::Warden.params().hull.max_speed;
        for tick in 0..(seconds * 60.0) as u32 {
            let way = guard_station(at, threat(tick as f32 / 60.0), GUARD_RING, 0.0) - at;
            at += way.clamp_length_max(speed / 60.0);
            assert!((at.length() - GUARD_RING).abs() < 5.0, "it left its ring");
        }
        at
    }

    #[test]
    fn a_warden_gets_between_the_player_and_the_boss_from_anywhere() {
        for start in 0..12 {
            let start = Vec2::from_angle(start as f32) * GUARD_RING;
            let threat = Vec2::new(-300.0, 120.0);
            let at = guard(start, 15.0, |_| threat);
            assert!(at.angle_to(threat).abs() < 0.02);
        }
    }

    #[test]
    fn a_tank_can_outflank_a_warden_from_a_fair_way_off() {
        // Driving round the boss in a circle at top speed, wide of the ring.
        let radius = 320.0;
        let turning = HullParams::TANK.max_speed / radius;
        let round = |time: f32| Vec2::from_angle(turning * time) * radius;
        let at = guard(Vec2::X * GUARD_RING, 5.0, round);
        let gap = at.angle_to(round(5.0));
        assert!(gap > 0.6, "only {gap} ahead");
    }

    #[test]
    fn a_marker_stays_in_front_of_the_player_and_then_lunges() {
        const { assert!(MARKER_HULL.max_speed < HullParams::TANK.max_speed) };
        let threat = Vec2::new(400.0, 0.0);
        let mut marker = Marker::default();
        let mut at = Vec2::new(0.0, GUARD_RING);
        let (mut held, mut lunged) = (0, 0);
        for _ in 0..600 {
            let to = marker.target(at, threat, FIXED_DT);
            at += (to - at).clamp_length_max(MARKER_HULL.max_speed * FIXED_DT);
            assert!(at.length() > GUARD_RING - 5.0, "it cut through the boss");
            let gap = at.distance(threat);
            held += i32::from((gap - MARKING).abs() < 2.0);
            lunged += i32::from(gap < LUNGE_SHORT + 5.0);
            assert!(gap > LUNGE_SHORT - 1.0, "it came within {gap}");
        }
        assert!(held > 60, "it held its place for {held} ticks");
        assert!(lunged > 0, "it never lunged");
    }

    #[test]
    fn a_marker_does_not_leave_the_clearing() {
        let mut marker = Marker::default();
        let mut at = Vec2::X * GUARD_RING;
        for _ in 0..1200 {
            let to = marker.target(at, Vec2::X * (LEASH + 90.0), FIXED_DT);
            at += (to - at).clamp_length_max(MARKER_HULL.max_speed * FIXED_DT);
            assert!(at.length() <= LEASH + 0.1);
        }
    }

    #[test]
    fn the_boss_builds_nothing_that_would_blow_it_open() {
        let weights = spawn_weights(BOSS_LEVEL);
        assert_eq!(weights[DroneKind::Sapper as usize], 0.0);
        assert_eq!(weights[DroneKind::Powderkeg as usize], 0.0);
    }

    #[test]
    fn a_group_takes_one_place_until_the_last_of_it_is_gone() {
        use DroneKind::{Drifter, Swarmer};
        assert_eq!(places_taken([]), 0);
        assert_eq!(places_taken([Drifter, Drifter]), 2);
        assert_eq!(places_taken([Swarmer]), 1);
        assert_eq!(places_taken([Swarmer, Swarmer, Swarmer]), 1);
        assert_eq!(
            places_taken([Swarmer, Drifter, Swarmer, Swarmer, Swarmer]),
            3
        );
    }

    #[test]
    fn a_group_rolls_alike_and_differently_each_step() {
        assert_eq!(group_roll(7, 3), group_roll(7, 3));
        assert_ne!(group_roll(7, 3), group_roll(7, 4));
        assert_ne!(group_roll(7, 3), group_roll(8, 3));
    }

    #[test]
    fn only_the_toughest_survive_a_drone_going_up_beside_them() {
        for kind in DroneKind::ALL {
            let health = kind.params().health;
            let survives = health > BlastParams::DRONE.force;
            let tough = matches!(kind, DroneKind::Bulwark | DroneKind::Warden);
            assert_eq!(survives, tough, "{kind:?}");
            assert!(health <= BlastParams::CORE.force, "{kind:?}");
        }
    }

    #[test]
    fn a_drone_that_looks_before_firing_can_see_at_least_as_far_as_it_shoots() {
        // Otherwise it would decline shots it could have landed, or take shots
        // that give out in mid-air.
        for kind in DroneKind::ALL {
            let params = kind.params();
            if let Some(weapon) = params.weapon {
                assert!(
                    params.sight <= weapon.range,
                    "{kind:?} sees {} but only shoots {}",
                    params.sight,
                    weapon.range
                );
            }
        }
    }

    #[test]
    fn a_shell_from_the_far_end_of_its_range_can_be_dodged() {
        // Time enough for the tank to get well clear of where it was aimed.
        const CLEAR: f32 = 60.0;
        for kind in DroneKind::ALL {
            if let Some(weapon) = kind.params().weapon {
                let flight = weapon.range / weapon.shell_speed;
                let covered = flight * HullParams::TANK.max_speed;
                assert!(covered > 2.0 * CLEAR, "{kind:?} gives {covered} pixels");
            }
        }
    }

    #[test]
    fn nothing_shoots_from_off_the_screen() {
        // Half the height of the window the game opens.
        for kind in DroneKind::ALL {
            assert!(kind.params().sight < 360.0, "{kind:?}");
        }
    }

    #[test]
    fn most_kinds_are_unarmed_and_every_kind_hurts_to_touch() {
        for kind in DroneKind::ALL {
            let params = kind.params();
            assert!(params.ram > 0, "{kind:?}");
        }
        let unarmed = |kind: &&DroneKind| kind.params().weapon.is_none();
        assert_eq!(DroneKind::ALL.iter().filter(unarmed).count(), 6);
    }

    #[test]
    fn weaving_swings_both_ways_and_straightens_up_at_the_end() {
        let ahead = Vec2::X;
        assert!((weave(ahead, 0.8, 0.0, 300.0).to_angle() - 0.8).abs() < 1e-4);
        assert!((weave(ahead, 0.8, 0.6, 300.0).to_angle() + 0.8).abs() < 1e-4);
        assert!(weave(ahead, 0.8, 0.0, 8.0).to_angle() < 0.1);
        assert_eq!(weave(ahead, 0.0, 0.3, 300.0), ahead);
    }

    #[test]
    fn only_the_assassin_pays_for_a_route() {
        for kind in DroneKind::ALL {
            let params = kind.params();
            assert_eq!(
                params.pursuit == Pursuit::Path,
                params.repath > 0.0,
                "{kind:?} disagrees with itself about pathfinding"
            );
        }
    }

    #[test]
    fn level_one_builds_nothing_but_the_dumbest_kind() {
        assert_eq!(spawn_weights(1)[0], 10.0);
        assert_eq!(spawn_weights(1)[1..], [0.0; KIND_COUNT - 1]);
        for roll in ROLLS {
            assert_eq!(kind_at(1, roll), Some(DroneKind::Drifter), "roll {roll}");
        }
    }

    #[test]
    fn level_zero_builds_nothing_at_all() {
        for roll in ROLLS {
            assert_eq!(kind_at(0, roll), None, "roll {roll}");
        }
    }

    #[test]
    fn a_kind_is_never_built_before_its_level() {
        for level in 1..=12u32 {
            for step in 0..=200 {
                let kind = kind_at(level, step as f32 / 200.0).expect("a kind");
                assert!(
                    kind.unlock_level() <= level,
                    "level {level} built a {kind:?}, unlocked at {}",
                    kind.unlock_level()
                );
            }
        }
    }

    #[test]
    fn every_unlocked_kind_is_actually_reachable() {
        // A weight that is nonzero but never selected would be a difficulty curve
        // that silently flattened out.
        for level in 1..=8u32 {
            let expected: Vec<DroneKind> = DroneKind::ALL
                .into_iter()
                .filter(|kind| kind.unlock_level() <= level)
                .collect();
            let mut seen: Vec<DroneKind> = Vec::new();
            for step in 0..=1_000 {
                let kind = kind_at(level, step as f32 / 1_000.0).expect("a kind");
                if !seen.contains(&kind) {
                    seen.push(kind);
                }
            }
            seen.sort_by_key(|kind| kind.unlock_level());
            assert_eq!(seen, expected, "level {level}");
        }
    }

    #[test]
    fn the_mix_settles_with_every_kind_still_in_it() {
        // Not on all-assassins. A late level should be varied, and the cheap
        // drones are what keep something on the screen worth shooting at.
        let settled = spawn_weights(9);
        for kind in DroneKind::ALL {
            let built = settled[kind as usize] >= 1.0;
            assert_eq!(built, kind != DroneKind::Warden, "{settled:?}");
        }
        assert_eq!(spawn_weights(40), settled);
    }

    #[test]
    fn the_second_lap_brings_the_kinds_back_in_the_same_order() {
        use crate::LAST_LEVEL;
        // The last level before the boss has a mix of its own.
        for level in 1..NEST_LEVEL - BOSS_LEVEL {
            let (first, second) = (spawn_weights(level), spawn_weights(level + BOSS_LEVEL));
            let total: f32 = second.iter().sum();
            for (index, kind) in DroneKind::ALL.into_iter().enumerate() {
                if kind.twist_level() == Some(level + BOSS_LEVEL) {
                    assert!(second[index] >= first[index]);
                    assert!(second[index] / total > TWIST_SHARE - 0.001, "{kind:?}");
                } else {
                    assert_eq!(second[index], first[index], "{kind:?} on {level}");
                }
            }
        }
        // Of those that fire missiles, only assassins fight alongside the last boss.
        for kind in DroneKind::ALL {
            let missiles = kind.weapon(true).is_some_and(|gun| gun.homing > 0.0);
            let built = spawn_weights(LAST_LEVEL)[kind as usize] > 0.0;
            assert!(!missiles || built == (kind == DroneKind::Assassin));
        }
        for kind in DroneKind::ALL {
            assert!((0..=BOSS_LEVEL).all(|level| !kind.is_twisted(level)));
        }
        assert!(DroneKind::Drifter.is_twisted(BOSS_LEVEL + 1));
        assert!(DroneKind::Drifter.is_twisted(LAST_LEVEL));
        assert!(!DroneKind::Swarmer.is_twisted(BOSS_LEVEL + 1));
        assert!(DroneKind::Swarmer.is_twisted(BOSS_LEVEL + 2));
        assert!(!DroneKind::Lancer.is_twisted(BOSS_LEVEL + 2));
        assert!(DroneKind::Lancer.is_twisted(BOSS_LEVEL + 3));
        assert!(!DroneKind::Powderkeg.is_twisted(BOSS_LEVEL + 3));
        assert!(DroneKind::Powderkeg.is_twisted(BOSS_LEVEL + 4));
        assert!(!DroneKind::Hunter.is_twisted(BOSS_LEVEL + 4));
        assert!(DroneKind::Hunter.is_twisted(BOSS_LEVEL + 5));
        assert!(!DroneKind::Bulwark.is_twisted(BOSS_LEVEL + 5));
        assert!(DroneKind::Bulwark.is_twisted(BOSS_LEVEL + 6));
        assert!(!DroneKind::Sapper.is_twisted(BOSS_LEVEL + 6));
        assert!(DroneKind::Sapper.is_twisted(BOSS_LEVEL + 7));
        assert!(!DroneKind::Assassin.is_twisted(BOSS_LEVEL + 7));
        assert!(DroneKind::Assassin.is_twisted(BOSS_LEVEL + 8));
    }

    #[test]
    fn twisted_lancers_outrun_the_tank_and_twisted_powderkegs_do_not() {
        for kind in DroneKind::ALL {
            let (plain, twisted) = (kind.hull(false).max_speed, kind.hull(true).max_speed);
            assert_eq!(plain, kind.params().hull.max_speed);
            let faster = matches!(kind, DroneKind::Lancer | DroneKind::Powderkeg);
            assert_eq!(twisted > plain, faster, "{kind:?}");
        }
        assert!(DroneKind::Lancer.hull(true).max_speed > HullParams::TANK.max_speed);
        assert!(DroneKind::Powderkeg.hull(true).max_speed < HullParams::TANK.max_speed / 2.0);
    }

    #[test]
    fn only_a_twisted_lancer_sees_further_and_never_past_the_players_gun() {
        for kind in DroneKind::ALL {
            assert_eq!(kind.lunge(false), kind.params().lunge);
            if !matches!(kind, DroneKind::Lancer | DroneKind::Assassin) {
                assert_eq!(kind.lunge(true), kind.lunge(false));
            }
        }
        let far = DroneKind::Lancer.lunge(true);
        assert_eq!(far, 2.0 * DroneKind::Lancer.lunge(false));
        assert!(far < WeaponParams::TANK.range);
    }

    #[test]
    fn a_shield_halves_what_hits_the_front_and_can_be_driven_round() {
        assert_eq!(shielded(20, 0.0, Vec2::X), 10);
        assert_eq!(shielded(20, 0.0, Vec2::Y), 20);
        assert_eq!(shielded(20, 0.0, Vec2::NEG_X), 20);
        // Across the seam where angles wrap round.
        assert_eq!(shielded(20, 3.1, Vec2::from_angle(-3.1)), 10);
        assert!((turn_shield(3.1, -3.1, 1.0) + 3.1).abs() < 1e-5);
        // The tank going round at three cells away.
        let round = HullParams::TANK.max_speed / (3.0 * crate::CELL_SIZE);
        assert!(round > SHIELD_TURN);
    }

    #[test]
    fn an_assassin_keeps_its_distance_and_sidesteps() {
        let near = stand_off(Vec2::X * 100.0, 0.0);
        let far = stand_off(Vec2::X * 400.0, 0.0);
        assert!(near.x < -0.9 && far.x > 0.9, "{near} and {far}");
        let left = stand_off(Vec2::X * STAND_OFF, 1.0);
        let right = stand_off(Vec2::X * STAND_OFF, -1.0);
        assert!(left.y > 0.9 && right.y < -0.9 && left.x.abs() < 0.01);
        assert!(STAND_OFF < DroneKind::Assassin.params().sight);
        assert!(stand_off(Vec2::ZERO, 1.0).is_finite());
        assert_eq!(DroneKind::Assassin.lunge(true), 0.0);
    }

    #[test]
    fn swarms_stir_each_other_up_only_at_the_end() {
        assert!((1..NEST_LEVEL).all(|level| stirs_up(level).is_none()));
        assert_eq!(NEST_LEVEL, 19);
        assert!(stirs_up(NEST_LEVEL).is_some());
        assert!(stirs_up(NEST_LEVEL + 1).is_none());
        let calm = DroneKind::Swarmer.params().hull;
        assert_eq!(angry_hull(NEST_LEVEL - 1), calm);
        assert!(angry_hull(NEST_LEVEL).max_speed > HullParams::TANK.max_speed);
    }

    #[test]
    fn survivors_go_round_opposite_sides_and_keep_their_distance() {
        let swarm = Vec2::new(400.0, 0.0);
        let mut ends = Vec::new();
        for aside in [20.0, -20.0] {
            let mut now = swarm + Vec2::Y * aside;
            let way = Flank::new(now, swarm);
            let mut steps = 0;
            while let Some(next) = way.next(now) {
                now += (next - now).clamp_length_max(5.0);
                assert!(now.length() > 200.0, "too near at {now}");
                steps += 1;
                assert!(steps < 500, "going round for ever");
            }
            ends.push(now.y);
        }
        assert!(ends[0] > 150.0 && ends[1] < -150.0, "{ends:?}");
        assert!(
            Flank::new(Vec2::ZERO, Vec2::ZERO)
                .next(Vec2::ZERO)
                .is_some()
        );
    }

    #[test]
    fn a_drawn_wanderer_arrives_and_a_plain_one_mostly_does_not() {
        use crate::maze::{MazeParams, generate};
        let mut arrived = [0; 2];
        for seed in 0..40 {
            let maze = generate(MazeParams::LEVEL_ONE, seed);
            let grid = &maze.grid;
            let goal = maze.spawn;
            let start = grid
                .open()
                .max_by_key(|cell| (*cell - goal).length_squared())
                .expect("somewhere open");
            for (drawn, count) in [false, true].into_iter().zip(&mut arrived) {
                let mut rng = crate::SimRng::from_seed(seed);
                let (mut at, mut before) = (start, None);
                for _ in 0..150 {
                    let roll = rng.unit();
                    let next = if drawn {
                        drawn_step(grid, at, goal, before, roll)
                    } else {
                        wander_step(grid, at, before, roll)
                    }
                    .expect("a way on");
                    (before, at) = (Some(at), next);
                    if at == goal {
                        *count += 1;
                        break;
                    }
                }
            }
        }
        let [plain, drawn] = arrived;
        assert!(drawn > 2 * plain, "{drawn} drawn, {plain} plain, of 40");
        assert!(drawn >= 20, "only {drawn} of 40 arrived");
    }

    #[test]
    fn a_new_kind_starts_rare_and_never_comes_with_more_drones() {
        use crate::production::live_cap;
        for level in 2..=9 {
            let (before, now) = (spawn_weights(level - 1), spawn_weights(level));
            let total: f32 = now.iter().sum();
            for (kind, (was, is)) in DroneKind::ALL.iter().zip(before.iter().zip(now)) {
                if *was == 0.0 && is > 0.0 {
                    assert!(is / total <= 0.3, "level {level}");
                    // These have no guns and do not hunt, so they can come along with
                    // something worse.
                    if matches!(
                        kind,
                        DroneKind::Swarmer | DroneKind::Powderkeg | DroneKind::Sapper
                    ) {
                        continue;
                    }
                    assert_eq!(live_cap(level), live_cap(level - 1), "level {level}");
                }
            }
        }
    }

    #[test]
    fn the_hardest_kind_gets_commoner_as_the_levels_go_on() {
        // Not on every level: some of them bring more drones instead.
        let share = |level: u32| {
            let weights = spawn_weights(level);
            weights[DroneKind::Assassin as usize] / weights.iter().sum::<f32>()
        };
        // The boss has a mix of its own.
        let levels: Vec<u32> = (1..=9).collect();
        for pair in levels.windows(2) {
            let level = pair[1];
            assert!(share(level) >= share(pair[0]), "rarer at level {level}");
        }
        assert!(share(9) > share(7));
    }

    #[test]
    fn a_wanderer_only_ever_steps_onto_open_ground_next_door() {
        let maze = maze::generate(MazeParams::LEVEL_ONE, 41);
        for cell in maze.grid.open() {
            for roll in ROLLS {
                let next = wander_step(&maze.grid, cell, None, roll).expect("a way out");
                assert!(ORTHOGONAL.contains(&(next - cell)), "{cell:?} to {next:?}");
                assert!(maze.grid.is_open(next), "stepped into {next:?}");
            }
        }
    }

    #[test]
    fn a_wanderer_in_a_corridor_keeps_going_rather_than_doubling_back() {
        let grid = Grid::from_rows(&["#####", "#####", ".....", "#####", "#####"]);
        let at = IVec2::new(2, 2);
        let behind = IVec2::new(1, 2);
        for roll in ROLLS {
            assert_eq!(
                wander_step(&grid, at, Some(behind), roll),
                Some(IVec2::new(3, 2)),
                "roll {roll} turned round in a corridor"
            );
        }
    }

    #[test]
    fn a_wanderer_in_a_dead_end_turns_round_rather_than_stopping() {
        let grid = Grid::from_rows(&["#####", "#####", "..###", "#####", "#####"]);
        let at = IVec2::new(1, 2);
        let behind = IVec2::new(0, 2);
        assert_eq!(wander_step(&grid, at, Some(behind), 0.5), Some(behind));
    }

    #[test]
    fn a_wanderer_walled_in_has_nowhere_to_go() {
        let grid = Grid::from_rows(&["###", "#.#", "###"]);
        assert_eq!(wander_step(&grid, IVec2::new(1, 1), None, 0.5), None);
    }

    #[test]
    fn a_wanderer_uses_the_whole_of_its_roll() {
        // A junction with three ways on. If the roll did not spread across them,
        // one of the three would never be taken and a wanderer would trace the
        // same loop forever.
        let grid = Grid::from_rows(&["#.#", "...", "#.#"]);
        let at = IVec2::new(1, 1);
        let mut seen: Vec<IVec2> = Vec::new();
        let mut rng = SimRng::from_seed(2);
        for _ in 0..200 {
            let next =
                wander_step(&grid, at, Some(IVec2::new(0, 1)), rng.unit()).expect("a way on");
            if !seen.contains(&next) {
                seen.push(next);
            }
        }
        assert_eq!(seen.len(), 3, "only found {seen:?}");
    }

    #[test]
    fn a_hunter_closes_on_its_target_in_an_open_room() {
        let grid = Grid::from_rows(&[
            ".....", //
            ".....", ".....", ".....", ".....",
        ]);
        let target = IVec2::new(4, 4);
        let mut at = IVec2::new(0, 0);
        for _ in 0..8 {
            if at == target {
                break;
            }
            let next = greedy_step(&grid, at, target, None, 0.5).expect("a way on");
            assert!(
                (next - target).length_squared() < (at - target).length_squared(),
                "{at:?} to {next:?} did not close on {target:?}"
            );
            at = next;
        }
        assert_eq!(at, target, "never arrived");
    }

    #[test]
    fn a_hunter_takes_the_bait_of_a_dead_end_where_an_assassin_would_not() {
        // The whole difference between the two kinds, in one grid. The target is
        // straight up from the hunter; the only route to it is the long way round.
        // A hunter walks into the pocket because the pocket points the right way.
        let grid = pocket();
        let at = IVec2::new(2, 1);
        let target = IVec2::new(2, 4);
        assert_eq!(
            greedy_step(&grid, at, target, None, 0.5),
            Some(IVec2::new(2, 2)),
            "a hunter should have gone straight at it"
        );
        let route = crate::path::find_path(&grid, at, target).expect("the long way round");
        assert_eq!(
            route.next_step(),
            Some(IVec2::new(2, 0)),
            "an assassin should have gone the long way round"
        );
        assert_eq!(route.steps(), 9, "three cells apart, nine steps away");
    }

    #[test]
    fn a_hunter_with_nowhere_better_to_go_wanders_instead_of_freezing() {
        // Nose against the lid of the pocket, with the target on the far side of
        // it. Every neighbour but the one it came from is wall, and that one leads
        // away from the target, so nothing is an improvement and it has to fall
        // back on something. Standing still would make it free score.
        let grid = pocket();
        let at = IVec2::new(2, 2);
        let target = IVec2::new(2, 4);
        let next = greedy_step(&grid, at, target, None, 0.5).expect("a way out of the pocket");
        assert_eq!(next, IVec2::new(2, 1), "back down the way it came");
        assert!(grid.is_open(next));
        assert!(ORTHOGONAL.contains(&(next - at)));
    }

    #[test]
    fn a_hunter_standing_on_its_target_still_has_somewhere_to_be() {
        let grid = Grid::from_rows(&["...", "...", "..."]);
        let at = IVec2::new(1, 1);
        assert!(greedy_step(&grid, at, at, None, 0.5).is_some());
    }

    #[test]
    fn steering_is_a_pure_function_of_what_it_is_given() {
        let maze = maze::generate(MazeParams::LEVEL_ONE, 43);
        let target = maze.factories[0];
        for cell in maze.grid.open().step_by(11) {
            for roll in ROLLS {
                assert_eq!(
                    wander_step(&maze.grid, cell, None, roll),
                    wander_step(&maze.grid, cell, None, roll),
                );
                assert_eq!(
                    greedy_step(&maze.grid, cell, target, None, roll),
                    greedy_step(&maze.grid, cell, target, None, roll),
                );
            }
        }
    }

    #[test]
    fn repath_phases_spread_a_fleet_across_the_interval() {
        let interval = DroneKind::Assassin.params().repath;
        let phases: Vec<f32> = (0..12)
            .map(|serial| repath_phase(interval, serial))
            .collect();
        for phase in &phases {
            assert!(
                (0.0..interval).contains(phase),
                "phase {phase} out of range"
            );
        }
        for pair in phases.windows(2) {
            assert!(pair[0] != pair[1], "two drones would repath together");
        }
    }
}
