//! Mines on the field: laying them, setting them off, and drawing them.
//!
//! A mine has one hit point and is on the drones' side, so the player's shells and any
//! explosion set it off, and drones drive over it unharmed. See
//! [`dinochrome_core::mine`] for the rules.

use std::f32::consts::FRAC_PI_4;

use bevy::prelude::*;
use dinochrome_core::blast::BlastParams;
use dinochrome_core::{FIXED_DT, health, mine};

use crate::blast;
use crate::palette;
use crate::player::{GridCollider, Tank, Velocity};
use crate::run::Run;
use crate::weapon::{Faction, Health};

/// A mine.
#[derive(Component, Debug)]
pub struct Mine {
    /// How many were laid before it on this level.
    serial: u32,
}

/// What a sapper lays its mines from.
#[derive(Component, Debug, Default)]
pub struct Layer(mine::Layer);

/// Marks a mine that the tank drove over, which earns nothing.
#[derive(Component)]
pub struct Tripped;

/// Draw order: under everything that drives over it.
const Z_MINE: f32 = -0.2;

/// Creates a mine.
pub fn spawn(commands: &mut Commands, at: Vec2, serial: u32) -> Entity {
    commands
        .spawn((
            Mine { serial },
            Faction::Hostile,
            Health(health::Health::new(1)),
            GridCollider(mine::RADIUS),
            Transform::from_xyz(at.x, at.y, Z_MINE),
        ))
        .id()
}

/// Lays mines behind every sapper.
pub fn lay_mines(
    mut commands: Commands,
    mut sappers: Query<(&Transform, &Velocity, &mut Layer)>,
    tanks: Query<&Transform, With<Tank>>,
    mines: Query<(Entity, &Mine)>,
) {
    let mut out: Vec<(u32, Entity)> = mines.iter().map(|(id, mine)| (mine.serial, id)).collect();
    out.sort();
    let mut oldest = out.iter();
    let mut count = out.len();
    let mut serial = out.last().map_or(0, |(serial, _)| serial + 1);

    for (transform, velocity, mut layer) in &mut sappers {
        if !layer.0.drive(velocity.length() * FIXED_DT) {
            continue;
        }
        let at = transform.translation.truncate();
        let near = |tank: &Transform| tank.translation.truncate().distance(at) < mine::CLEARANCE;
        if tanks.iter().any(near) {
            continue;
        }
        if count >= mine::MOST
            && let Some((_, old)) = oldest.next()
        {
            commands.entity(*old).despawn();
            count -= 1;
        }
        spawn(&mut commands, at, serial);
        serial += 1;
        count += 1;
    }
}

/// The tank, as something that sets off mines.
type Feet<'w, 's> = Query<'w, 's, (&'static Transform, &'static GridCollider), With<Tank>>;

/// The mines, as things to drive over.
type Underfoot<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Transform,
        &'static GridCollider,
        &'static mut Health,
    ),
    (With<Mine>, Without<Tank>),
>;

/// Sets off every mine the tank is touching.
pub fn trip_mines(mut commands: Commands, tanks: Feet, mut mines: Underfoot) {
    for (tank_at, tank_radius) in &tanks {
        for (entity, at, radius, mut health) in &mut mines {
            let apart = at
                .translation
                .distance(tank_at.translation.with_z(at.translation.z));
            if !health.is_dead() && apart <= tank_radius.0 + radius.0 {
                health.damage(1);
                commands.entity(entity).insert(Tripped);
            }
        }
    }
}

/// Blows up the mines that have been set off.
pub fn blow_up_mines(
    mut commands: Commands,
    mines: Query<(Entity, &Transform, &Health, Has<Tripped>), With<Mine>>,
    mut run: ResMut<Run>,
) {
    for (entity, transform, health, tripped) in &mines {
        if health.is_dead() {
            if !tripped {
                run.tally.mine();
            }
            let at = transform.translation.truncate();
            blast::set_off(&mut commands, BlastParams::MINE, at, None);
            commands.entity(entity).despawn();
        }
    }
}

/// The light in the middle of a mine.
#[derive(Component)]
pub struct Light;

/// Seconds for a mine's light to go on and off again.
const BLINK: f32 = 0.8;

/// Gives every mine its picture.
pub fn attach_mine_sprites(
    mut commands: Commands,
    mines: Query<Entity, (With<Mine>, Without<Sprite>)>,
) {
    for entity in &mines {
        let side = mine::RADIUS * 2.0;
        commands
            .entity(entity)
            .insert(Sprite::from_color(palette::MINE, Vec2::splat(side * 0.8)))
            .with_children(|mine| {
                mine.spawn((
                    Sprite::from_color(palette::MINE, Vec2::splat(side * 0.8)),
                    Transform::from_rotation(Quat::from_rotation_z(FRAC_PI_4)),
                ));
                mine.spawn((
                    Light,
                    Sprite::from_color(palette::MINE_LIGHT, Vec2::splat(6.0)),
                    Transform::from_xyz(0.0, 0.0, 0.1),
                ));
            });
    }
}

/// Blinks the lights, all together so that a string of mines stands out.
pub fn blink_mines(time: Res<Time>, mut lights: Query<&mut Visibility, With<Light>>) {
    let on = time.elapsed_secs_wrapped() % BLINK < BLINK / 2.0;
    for mut light in &mut lights {
        light.set_if_neq(if on {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}
