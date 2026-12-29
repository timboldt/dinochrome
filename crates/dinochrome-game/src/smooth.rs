//! Drawing things where they are between one tick and the next.
//!
//! The simulation moves in steps, and the screen does not keep time with them: at
//! most difficulties, and on fast screens, some frames see more steps than others or none.
//! Drawn as they are, things would jerk along. So each is drawn part of the way from
//! where it was a tick ago to where it is now, by how far along the clock is.
//!
//! The simulation must never see that. Everything is put back where it really is
//! before the next tick, and before the controls are read.

use bevy::prelude::*;

use crate::blast::Shrapnel;
use crate::drone::Drone;
use crate::player::Tank;
use crate::weapon::Shell;

/// Where something is as far as the simulation is concerned, and where it is drawn.
#[derive(Component, Debug)]
pub struct Drawn {
    before: Vec2,
    now: Vec2,
    shown: Vec2,
}

/// Everything that moves.
type Moves = Or<(With<Tank>, With<Drone>, With<Shell>, With<Shrapnel>)>;

/// Puts everything back where it really is, unless something else has moved it since.
pub fn restore(mut things: Query<(&mut Transform, &Drawn)>) {
    for (mut transform, drawn) in &mut things {
        if transform.translation.truncate() == drawn.shown {
            place(&mut transform, drawn.now);
        }
    }
}

/// Before a tick: notes where everything is.
pub fn note_before(mut things: Query<(&Transform, &mut Drawn)>) {
    for (transform, mut drawn) in &mut things {
        drawn.before = transform.translation.truncate();
    }
}

/// After a tick: notes where everything has got to, and starts on whatever is new.
pub fn note_after(
    mut commands: Commands,
    mut things: Query<(Entity, &Transform, Option<&mut Drawn>), Moves>,
) {
    for (entity, transform, drawn) in &mut things {
        let now = transform.translation.truncate();
        if let Some(mut drawn) = drawn {
            drawn.now = now;
            drawn.shown = now;
        } else {
            commands.entity(entity).insert(Drawn {
                before: now,
                now,
                shown: now,
            });
        }
    }
}

/// Moves everything to where it should be drawn.
pub fn draw_between(clock: Res<Time<Fixed>>, mut things: Query<(&mut Transform, &mut Drawn)>) {
    let along = clock.overstep_fraction();
    for (mut transform, mut drawn) in &mut things {
        // Something else may have moved it since the last tick.
        if transform.translation.truncate() != drawn.now {
            continue;
        }
        drawn.shown = drawn.before.lerp(drawn.now, along);
        place(&mut transform, drawn.shown);
    }
}

fn place(transform: &mut Mut<Transform>, at: Vec2) {
    if transform.translation.truncate() != at {
        transform.translation.x = at.x;
        transform.translation.y = at.y;
    }
}
