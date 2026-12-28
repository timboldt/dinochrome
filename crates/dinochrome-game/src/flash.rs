//! Flashing whatever has just been hurt.
//!
//! Purely for show: it watches hit points go down and has no say in it.

use bevy::prelude::*;

use crate::palette;
use crate::weapon::Health;

/// How long a flash lasts, in seconds.
const LENGTH: f32 = 0.12;

/// The hit points something had when they were last looked at.
#[derive(Component)]
pub struct LastSeen(i32);

/// Something in the middle of a flash.
#[derive(Component)]
pub struct Flash {
    left: f32,
    /// The parts of its picture, and the colours to give back to them.
    parts: Vec<(Entity, Color)>,
}

/// Anything with hit points.
type Watched<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Health,
        Option<&'static mut LastSeen>,
        Option<&'static mut Flash>,
    ),
    Changed<Health>,
>;

/// Turns anything that has lost hit points white.
pub fn start_flashes(
    mut commands: Commands,
    mut watched: Watched,
    children: Query<&Children>,
    mut sprites: Query<&mut Sprite>,
) {
    for (entity, health, seen, flash) in &mut watched {
        let now = health.current();
        let Some(mut seen) = seen else {
            commands.entity(entity).insert(LastSeen(now));
            continue;
        };
        let hurt = now < seen.0;
        seen.0 = now;
        if !hurt {
            continue;
        }
        if let Some(mut flash) = flash {
            flash.left = LENGTH;
            continue;
        }
        let mut parts = Vec::new();
        for part in children.iter_descendants(entity) {
            if let Ok(mut sprite) = sprites.get_mut(part) {
                parts.push((part, sprite.color));
                sprite.color = palette::FLASH;
            }
        }
        commands.entity(entity).insert(Flash {
            left: LENGTH,
            parts,
        });
    }
}

/// Gives everything its own colours back once its flash is over.
pub fn end_flashes(
    mut commands: Commands,
    time: Res<Time>,
    mut flashes: Query<(Entity, &mut Flash)>,
    mut sprites: Query<&mut Sprite>,
) {
    for (entity, mut flash) in &mut flashes {
        flash.left -= time.delta_secs();
        if flash.left > 0.0 {
            continue;
        }
        for (part, color) in &flash.parts {
            if let Ok(mut sprite) = sprites.get_mut(*part) {
                sprite.color = *color;
            }
        }
        commands.entity(entity).remove::<Flash>();
    }
}
