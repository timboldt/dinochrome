//! One game, from leaving the menu to the last tank: which level it has got to and
//! how many tanks are left.

use bevy::prelude::*;

use crate::blast::{Blast, Inferno};
use crate::drone::Drone;
use crate::factory::Factory;
use crate::maze::MazeConfig;
use crate::player::Tank;
use crate::weapon::Shell;

/// How many tanks a game starts with.
pub const TANKS: u32 = 4;

/// How the current game is going.
#[derive(Resource, Debug)]
pub struct Run {
    /// The level being played.
    pub level: u32,
    /// Tanks left, counting the one being driven.
    pub tanks: u32,
}

impl Default for Run {
    fn default() -> Self {
        Self {
            level: 1,
            tanks: TANKS,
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
}

/// Everything a level puts on the field.
type OnTheField = Or<(
    With<Tank>,
    With<Factory>,
    With<Drone>,
    With<Shell>,
    With<Blast>,
    With<Inferno>,
)>;

/// Clears the field, so that nothing is left over from one level to the next.
pub fn clear_field(mut commands: Commands, field: Query<Entity, OnTheField>) {
    for entity in &field {
        commands.entity(entity).despawn();
    }
}
