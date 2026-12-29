//! The level's maze: generating it, and turning it into wall sprites.
//!
//! Generation is a simulation concern — collision, and later line of sight and
//! pathfinding, all read the grid — so it lives in [`SimPlugin`] and runs
//! headlessly. Only [`render_walls`] needs a renderer.
//!
//! [`SimPlugin`]: crate::SimPlugin

use bevy::prelude::*;
use dinochrome_core::maze::{self, MazeParams};
use dinochrome_core::{Cell, Difficulty, Grid, SimRng, is_boss_level};

use crate::palette;
use crate::run::{Run, TANKS};

/// Draw order for wall sprites: behind everything that moves.
const Z_WALL: f32 = -1.0;

/// The maze the current run is being played in.
///
/// Created on leaving the menu, before the tank is spawned, so anything that
/// runs while [`AppState::Playing`] can count on it existing.
///
/// [`AppState::Playing`]: crate::AppState::Playing
#[derive(Resource, Debug, Deref)]
pub struct Maze(pub maze::Maze);

/// The maze as something driving around it sees it: factories count as wall.
///
/// A factory plugs the corridor it stands in, so a drone whose route went through
/// one would push at it for ever. Placement guarantees there is always another way
/// round. A factory's cell opens up again when it is destroyed.
///
/// Only for choosing where to *go*. Sight and shells use [`Maze`], because a factory
/// blocks those with its real shape or not at all.
#[derive(Resource, Debug, Deref, DerefMut)]
pub struct NavGrid(pub Grid);

/// The run's source of randomness for everything after the maze itself.
///
/// Seeded from the same number the maze is, and replaced whenever a new maze is
/// generated, so a seed reproduces the whole run and not merely its walls: the
/// same maze, the same drones out of the same factories in the same order, going
/// the same way. That is what makes a seed worth printing when someone reports a
/// bug about a level they could not clear.
#[derive(Resource, Debug, Deref, DerefMut)]
pub struct SimRandom(pub SimRng);

/// What a game is played with. The menu changes it.
#[derive(Resource, Debug, Clone)]
pub struct MazeConfig {
    /// Size and wall density of the maze on level one. Later levels are bigger.
    pub params: MazeParams,
    /// A fixed seed for level one, or `None` to take one from the clock at the start
    /// of every level. Later levels count up from a fixed one.
    pub seed: Option<u64>,
    /// The level to start at, counting from one. [`Run`] knows the current one.
    ///
    /// Level zero is for playtesting: factories build no drones.
    pub level: u32,
    /// How fast the game runs.
    pub difficulty: Difficulty,
    /// How many tanks a game starts with.
    pub tanks: u32,
}

impl Default for MazeConfig {
    /// The first level, on a maze picked fresh each run.
    ///
    /// Written out rather than derived because the level counts from one and a
    /// derived default would start it at zero — which is a level at which no kind
    /// of drone has been unlocked yet.
    fn default() -> Self {
        Self {
            params: MazeParams::default(),
            seed: None,
            level: 1,
            difficulty: Difficulty::default(),
            tanks: TANKS,
        }
    }
}

/// Marks a wall sprite, so the whole drawn maze can be cleared in one pass.
#[derive(Component)]
pub struct MazeWall;

/// Generates the maze for a level, and the random source that goes with it.
pub fn generate(
    mut commands: Commands,
    config: Res<MazeConfig>,
    run: Res<Run>,
    real: Res<Time<Real>>,
) {
    let levels = run.level.saturating_sub(1);
    // Native and wasm share no entropy source that does not drag in a
    // JS-backed `getrandom` — but they do share a clock, and how long the player
    // left the menu up before pressing start is an unpredictable nanosecond
    // count. Good enough to pick a maze; nothing here is security-sensitive.
    let seed = config
        .seed
        .map(|seed| seed.wrapping_add(levels.into()))
        .unwrap_or_else(|| real.elapsed().as_nanos() as u64);

    let maze = if is_boss_level(run.level) {
        maze::generate_boss(config.params, seed)
    } else {
        maze::generate(config.params.grown(levels), seed)
    };
    // Printed so that a maze someone got stuck in can be regenerated exactly
    // from a bug report.
    info!(
        "level {}, maze {}x{}, density {:.3}, seed {}",
        run.level,
        maze.grid.width(),
        maze.grid.height(),
        maze.wall_density(),
        seed,
    );
    let mut nav = maze.grid.clone();
    for &factory in &maze.factories {
        for cell in maze.footprint(factory) {
            nav.set(cell, Cell::Wall);
        }
    }
    commands.insert_resource(NavGrid(nav));
    commands.insert_resource(Maze(maze));
    // Offset so that the run's rolls are not the maze generator's own sequence
    // replayed from the start. Same seed in, same run out; different concerns,
    // different streams.
    commands.insert_resource(SimRandom(SimRng::from_seed(
        seed ^ 0x51_4E_47_5F_44_52_4F_4E,
    )));
}

/// Draws the maze's walls.
///
/// A wall cell is not a solid square — it is a thin bar through the cell centre,
/// or a crossed pair of them at a junction, and `wall_boxes` is what works that
/// out. Drawing exactly the boxes collision resolves against is the point: there
/// is no second description of the maze's shape to drift out of step with the
/// first.
///
/// That comes to roughly one and a fifth sprites per wall cell — a level-one
/// maze is a few hundred, the largest planned maze around two thousand, which
/// Bevy's 2D batcher handles without noticing. Merging collinear runs into
/// single stretched quads would cut it further, but there is no measured reason
/// to.
pub fn render_walls(mut commands: Commands, maze: Res<Maze>) {
    for cell in maze.grid.walls() {
        for wall in maze.grid.wall_boxes(cell).iter() {
            let at = wall.center();
            commands.spawn((
                MazeWall,
                Sprite::from_color(palette::WALL, wall.size()),
                Transform::from_xyz(at.x, at.y, Z_WALL),
            ));
        }
    }
}
