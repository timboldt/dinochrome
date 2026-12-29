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
use crate::drone::Twisted;
use crate::gallery::Piece;
use crate::palette;
use crate::player::{GridCollider, Tank, Velocity};
use crate::run::Run;
use crate::weapon::{Faction, Health};

/// A mine.
#[derive(Component, Debug)]
pub struct Mine;

/// What a sapper lays its mines from.
#[derive(Component, Debug, Default)]
pub struct Layer(mine::Layer);

impl Layer {
    /// What a sapper with a twist lays its mines from.
    pub fn sparing() -> Self {
        Self(mine::Layer::sparing())
    }
}

/// Marks a mine that a sapper with a twist has laid. Only its light gives it away.
#[derive(Component, Debug)]
pub struct Buried;

/// Marks a mine that the tank drove over, which earns nothing.
#[derive(Component)]
pub struct Tripped;

/// Draw order: under everything that drives over it.
const Z_MINE: f32 = -0.2;

/// Creates a mine.
pub fn spawn(commands: &mut Commands, at: Vec2) -> Entity {
    commands
        .spawn((
            Mine,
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
    mut sappers: Query<(&Transform, &Velocity, &mut Layer, Has<Twisted>)>,
    tanks: Query<&Transform, With<Tank>>,
    mines: Query<&Transform, With<Mine>>,
) {
    let place = |at: &Transform| at.translation.truncate();
    let tanks: Vec<Vec2> = tanks.iter().map(place).collect();
    let mut laid: Vec<Vec2> = mines.iter().map(place).collect();
    for (transform, velocity, mut layer, twisted) in &mut sappers {
        if !layer.0.drive(velocity.length() * FIXED_DT) {
            continue;
        }
        let at = place(transform);
        let clear = |things: &[Vec2], by: f32| things.iter().all(|it| it.distance(at) >= by);
        if laid.len() < mine::MOST && clear(&laid, mine::APART) && clear(&tanks, mine::CLEARANCE) {
            let mine = spawn(&mut commands, at);
            if twisted {
                commands.entity(mine).insert(Buried);
            }
            laid.push(at);
        }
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
pub struct Light {
    /// How far ahead of the clock it blinks, in seconds.
    ahead: f32,
}

/// Seconds from one blink of a mine's light to the next.
const BLINK: f32 = 2.0;

/// How much further ahead each mine blinks than the last, as a share of [`BLINK`]. The
/// golden ratio keeps any number of them spread out.
const STAGGER: f32 = 0.618;

/// How long each blink lasts, in seconds.
const LIT: f32 = 0.2;

/// Size of the two crossed squares a mine is made of, in pixels.
const BODY: f32 = mine::RADIUS * 1.6;

/// Size of its light, in pixels.
const LIGHT: f32 = 4.0;

/// The picture of a mine with its light on.
pub fn pieces() -> [Piece; 3] {
    let piece = |color, size, tilt| Piece {
        color,
        size: Vec2::splat(size),
        at: Vec2::ZERO,
        tilt,
    };
    [
        piece(palette::MINE, BODY, 0.0),
        piece(palette::MINE, BODY, FRAC_PI_4),
        piece(palette::MINE_LIGHT, LIGHT, 0.0),
    ]
}

/// Mines that have no picture yet.
type Undrawn<'w, 's> = Query<'w, 's, (Entity, Has<Buried>), (With<Mine>, Without<Visibility>)>;

/// Gives every mine its picture. A buried one is only a light.
pub fn attach_mine_sprites(mut commands: Commands, mines: Undrawn, mut ahead: Local<f32>) {
    for (entity, buried) in &mines {
        *ahead = (*ahead + STAGGER * BLINK) % BLINK;
        let ahead = *ahead;
        commands
            .entity(entity)
            .insert(Visibility::default())
            .with_children(|mine| {
                if !buried {
                    for tilt in [0.0, FRAC_PI_4] {
                        mine.spawn((
                            Sprite::from_color(palette::MINE, Vec2::splat(BODY)),
                            Transform::from_rotation(Quat::from_rotation_z(tilt)),
                        ));
                    }
                }
                mine.spawn((
                    Light { ahead },
                    Sprite::from_color(palette::MINE_LIGHT, Vec2::splat(LIGHT)),
                    Transform::from_xyz(0.0, 0.0, 0.1),
                ));
            });
    }
}

/// Blinks the lights, each in its own time. In between, a mine is only a dark shape on the
/// floor.
pub fn blink_mines(time: Res<Time>, mut lights: Query<(&Light, &mut Visibility)>) {
    for (light, mut shown) in &mut lights {
        let on = (time.elapsed_secs_wrapped() + light.ahead) % BLINK < LIT;
        shown.set_if_neq(if on {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}
