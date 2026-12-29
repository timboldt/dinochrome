//! Engine-free simulation logic for dinochrome.
//!
//! Nothing in this crate may depend on Bevy. Every rule that decides what
//! happens in the game — maze generation, movement, collision, line of sight,
//! pathfinding — lives here so it can be unit-tested headlessly, and so the
//! Bevy layer is reduced to reading input, calling into this crate, and drawing
//! the result.
//!
//! `glam` is pinned to the same major version Bevy uses internally, so [`Vec2`]
//! crosses the boundary without conversion.
//!
//! [`Vec2`]: glam::Vec2

pub mod armor;
pub mod blast;
pub mod collision;
pub mod compass;
pub mod difficulty;
pub mod drone;
pub mod fuel;
pub mod grid;
pub mod health;
pub mod hull;
pub mod los;
pub mod maze;
pub mod mine;
pub mod path;
pub mod production;
pub mod rng;
pub mod score;
pub mod stick;
pub mod swipe;
pub mod synth;
pub mod turret;
pub mod weapon;

pub use armor::Armor;
pub use difficulty::Difficulty;
pub use drone::{DroneKind, DroneParams};
pub use grid::{Aabb, CELL_SIZE, Cell, Grid, WALL_THICKNESS, WallShape};
pub use maze::{Maze, MazeParams};
pub use rng::SimRng;

/// The first level with a boss on it, which ends the first lap.
pub const BOSS_LEVEL: u32 = 10;

/// The last level, which has the boss on it again. Beating it wins the game.
pub const LAST_LEVEL: u32 = 2 * BOSS_LEVEL;

/// Whether there is a boss on a level.
pub const fn is_boss_level(level: u32) -> bool {
    level == BOSS_LEVEL || level == LAST_LEVEL
}

/// Simulation tick rate, in hertz.
///
/// Gameplay must be identical at any render frame rate, so every simulation
/// system runs on a fixed timestep and none of them may read a variable frame
/// delta. See [`FIXED_DT`] for the matching per-tick duration.
pub const FIXED_HZ: f64 = 60.0;

/// Duration of one simulation tick, in seconds.
pub const FIXED_DT: f32 = 1.0 / FIXED_HZ as f32;
