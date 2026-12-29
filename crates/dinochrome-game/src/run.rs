//! One game, from leaving the menu to the last tank: which level it has got to and
//! how many tanks are left, and the score.

use bevy::prelude::*;
use dinochrome_core::LAST_LEVEL;
use dinochrome_core::score::Tally;

use crate::blast::{Blast, Bursting, Inferno, Shrapnel};
use crate::drone::Drone;
use crate::factory::Factory;
use crate::maze::MazeConfig;
use crate::mine::Mine;
use crate::player::Tank;
use crate::weapon::Shell;

/// How many tanks a game starts with.
pub const TANKS: u32 = 4;

/// The most tanks a player can have, counting the one being driven.
pub const MOST_TANKS: u32 = 6;

/// How the current game is going.
#[derive(Resource, Debug)]
pub struct Run {
    /// The level being played.
    pub level: u32,
    /// Tanks left, counting the one being driven.
    pub tanks: u32,
    /// The score.
    pub tally: Tally,
}

impl Default for Run {
    fn default() -> Self {
        Self {
            level: 1,
            tanks: TANKS,
            tally: Tally::default(),
        }
    }
}

/// Starts a new game at the configured level.
pub fn start(mut run: ResMut<Run>, config: Res<MazeConfig>) {
    *run = Run {
        level: config.level,
        ..default()
    };
}

/// Moves on to the next level.
pub fn advance(mut run: ResMut<Run>) {
    run.level += 1;
    run.tally.next_sector();
}

/// Hands out the tanks the score has earned. One earned with no room for it is lost.
///
/// The last tank can earn one by going down in a big enough chain, and the game goes
/// on.
pub fn award_tanks(mut run: ResMut<Run>) {
    let earned = run.bypass_change_detection().tally.take_bonuses();
    if earned > 0 {
        run.tanks = (run.tanks + earned).min(MOST_TANKS);
        info!("bonus tank earned, {} now", run.tanks);
    }
}

/// Hands out the tank that beating the boss earns, unless that was the end of the game.
pub fn reward_boss(run: &mut Run) {
    if run.level < LAST_LEVEL {
        run.tanks = (run.tanks + 1).min(MOST_TANKS);
    }
}

/// Ends the chain once everything has stopped exploding.
pub fn end_chain(
    mut run: ResMut<Run>,
    blasts: Query<(), With<Blast>>,
    infernos: Query<(), With<Inferno>>,
    shrapnel: Query<(), With<Shrapnel>>,
) {
    let quiet = blasts.is_empty() && infernos.is_empty() && shrapnel.is_empty();
    if run.tally.chain() > 0 && quiet {
        run.tally.end_chain();
    }
}

/// Everything a level puts on the field.
type OnTheField = Or<(
    With<Tank>,
    With<Factory>,
    With<Drone>,
    With<Mine>,
    With<Shell>,
    With<Blast>,
    With<Inferno>,
    With<Bursting>,
    With<Shrapnel>,
)>;

/// Clears the field, so that nothing is left over from one level to the next.
pub fn clear_field(mut commands: Commands, field: Query<Entity, OnTheField>) {
    for entity in &field {
        commands.entity(entity).despawn();
    }
}
