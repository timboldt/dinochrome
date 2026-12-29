//! Explosions on the field: setting them off, spreading them, and drawing them.
//!
//! Everything destroyed leaves a [`Blast`] behind. What a blast touches, it hits,
//! whichever side it is on, and a drone that is hit is destroyed and leaves a blast
//! of its own. See [`dinochrome_core::blast`] for how far one spreads and what stops
//! it.
//!
//! Chains always end: each thing explodes once, and one blast hits any one thing at
//! most once.

use std::f32::consts::TAU;

use bevy::prelude::*;
use dinochrome_core::blast::{self, BlastParams};
use dinochrome_core::{FIXED_DT, collision, los};

use crate::factory::{Factory, FactoryArmor, Healing};
use crate::maze::{Maze, SimRandom};
use crate::palette;
use crate::player::{GridCollider, Tank};
use crate::weapon::Health;

/// An explosion, spreading or fading.
#[derive(Component, Debug)]
pub struct Blast {
    ring: blast::Blast,
    /// What it has already hit.
    hit: Vec<Entity>,
    /// Every factory, and whether its core lay open to this when it went off.
    opened: Vec<(Entity, bool)>,
}

impl Blast {
    /// What kind it is.
    pub fn params(&self) -> BlastParams {
        self.ring.params()
    }
}

/// A destroyed factory, still going up.
#[derive(Component, Debug)]
pub struct Inferno {
    burn: blast::Inferno,
    /// What it leaves alone, if anything.
    spared: Option<Entity>,
}

/// Something that has just flown to pieces, which are about to be thrown.
#[derive(Component, Debug)]
pub struct Bursting {
    /// The explosion each piece ends in.
    piece: BlastParams,
    /// What the pieces pass through and leave alone, if anything.
    spared: Option<Entity>,
}

/// A piece of shrapnel in flight. It explodes where it comes down, or against the first
/// thing it meets.
#[derive(Component, Debug)]
pub struct Shrapnel {
    /// In pixels per second.
    velocity: Vec2,
    /// How much further it can fly, in pixels.
    left: f32,
    piece: BlastParams,
    spared: Option<Entity>,
}

/// Radius of a piece of shrapnel, in pixels.
const PIECE_RADIUS: f32 = 4.0;

/// Marks a drone that was destroyed by running into the tank.
///
/// The tank has already paid for that, so the explosion does not hurt it again.
#[derive(Component)]
pub struct Rammed;

/// Draw order: over everything but the shells.
const Z_BLAST: f32 = 0.8;

/// Sets off an explosion. It leaves whatever is in `spared` alone.
pub fn set_off(commands: &mut Commands, params: BlastParams, at: Vec2, spared: Option<Entity>) {
    commands.spawn((
        Blast {
            ring: blast::Blast::new(params),
            hit: spared.into_iter().collect(),
            opened: Vec::new(),
        },
        Transform::from_xyz(at.x, at.y, Z_BLAST),
    ));
    if let Some(&fire) = params.secondary {
        let burn = blast::Inferno::new(fire);
        commands.spawn((
            Inferno { burn, spared },
            Transform::from_xyz(at.x, at.y, 0.0),
        ));
    }
    if let Some(&piece) = params.shrapnel {
        commands.spawn((
            Bursting { piece, spared },
            Transform::from_xyz(at.x, at.y, 0.0),
        ));
    }
}

/// Throws out the pieces of everything that has just burst.
///
/// Each goes its own way at its own speed, so there are clumps and gaps, and no telling
/// where it is safe to stand.
pub fn throw_shrapnel(
    mut commands: Commands,
    mut rng: ResMut<SimRandom>,
    bursting: Query<(Entity, &Transform, &Bursting)>,
) {
    let (nearest, furthest) = blast::PIECE_FLIGHT;
    let (slowest, fastest) = blast::PIECE_SPEED;
    for (entity, transform, burst) in &bursting {
        commands.entity(entity).despawn();
        let at = transform.translation;
        for _ in 0..blast::PIECES {
            let bearing = Vec2::from_angle(rng.range(0.0, TAU));
            commands.spawn((
                Shrapnel {
                    velocity: bearing * rng.range(slowest, fastest),
                    left: rng.range(nearest, furthest),
                    piece: burst.piece,
                    spared: burst.spared,
                },
                Transform::from_xyz(at.x, at.y, Z_BLAST),
            ));
        }
    }
}

/// Whatever a piece of shrapnel can run into, other than walls and factories.
type InTheWay<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static Transform, &'static GridCollider),
    (With<Health>, Without<Shrapnel>),
>;

/// Moves every piece of shrapnel by one tick, and sets it off if it has come to
/// something: a wall, a factory, a drone, a mine, the tank or the end of its flight.
pub fn fly_shrapnel(
    mut commands: Commands,
    maze: Res<Maze>,
    mut pieces: Query<(Entity, &mut Transform, &mut Shrapnel)>,
    bystanders: InTheWay,
    buildings: Query<(&Transform, &FactoryArmor), Without<Shrapnel>>,
) {
    for (entity, mut transform, mut piece) in &mut pieces {
        let from = transform.translation.truncate();
        let step = (piece.velocity.length() * FIXED_DT).min(piece.left);
        let last = step >= piece.left;
        let delta = piece.velocity.normalize() * step;

        let wall = collision::sweep(&maze.grid, from, PIECE_RADIUS, delta);
        let met = bystanders
            .iter()
            .filter(|(other, ..)| Some(*other) != piece.spared)
            .filter_map(|(_, at, radius)| {
                let at = at.translation.truncate();
                collision::hit_circle(from, delta, PIECE_RADIUS, at, radius.0)
            });
        let built = buildings.iter().filter_map(|(at, armor)| {
            let local = from - at.translation.truncate();
            let contact = armor.contact(local, delta, PIECE_RADIUS)?;
            Some(contact.travel)
        });
        let nearest = met.chain(built).fold(1.0, f32::min);
        let stopped = nearest < 1.0 || wall.hit.is_some();

        let at = from + delta * nearest.min(wall.travel);
        transform.translation = at.extend(transform.translation.z);
        piece.left -= step;
        if last || stopped {
            set_off(&mut commands, piece.piece, at, piece.spared);
            commands.entity(entity).despawn();
        }
    }
}

/// The tank and the drones, as things to be caught in an explosion.
type Bystanders<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Transform,
        &'static GridCollider,
        &'static mut Health,
        Has<Tank>,
    ),
>;

/// Factories, as things to be caught in an explosion.
type Buildings<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Transform,
        &'static mut FactoryArmor,
        &'static mut Factory,
        &'static mut Healing,
    ),
>;

/// Spreads every explosion by one tick, and hits what it reaches.
pub fn spread(
    mut commands: Commands,
    maze: Res<Maze>,
    mut blasts: Query<(Entity, &Transform, &mut Blast)>,
    mut bystanders: Bystanders,
    mut buildings: Buildings,
) {
    for (entity, transform, mut blast) in &mut blasts {
        let at = transform.translation.truncate();
        let harmful = blast.ring.tick(FIXED_DT);
        if blast.ring.is_over() {
            commands.entity(entity).despawn();
        }
        if !harmful {
            continue;
        }
        let params = blast.ring.params();

        for (target, target_at, radius, mut health, is_tank) in &mut bystanders {
            let target_at = target_at.translation.truncate();
            if health.is_dead()
                || blast.hit.contains(&target)
                || !blast.ring.reaches(&maze.grid, at, target_at, radius.0)
            {
                continue;
            }
            blast.hit.push(target);
            health.damage(if is_tank { params.damage } else { params.force });
        }

        for (factory, factory_at, mut armor, mut works, mut healing) in &mut buildings {
            let local = at - factory_at.translation.truncate();
            // Noted as the explosion begins, before it has burned anything. Armor that
            // was standing then takes the force of the ring, so one explosion opens a
            // factory up and it takes another to finish it, even if smaller ones have
            // cut a way in by the time the ring gets there.
            let known = blast
                .opened
                .iter()
                .position(|(entity, _)| *entity == factory);
            let open = match known {
                Some(index) => blast.opened[index].1,
                None => {
                    let open = armor.is_open_from(local);
                    blast.opened.push((factory, open));
                    open
                }
            };
            let ring = blast.ring.radius().min(params.burns(maze.boss));
            let nearest = armor.nearest(local) - local + at;
            if nearest.distance(at) > ring || !los::line_of_sight(&maze.grid, at, nearest) {
                continue;
            }
            // Armor is redrawn when it changes, so it must not look changed when it
            // has not.
            let walls = armor.bypass_change_detection();
            let burned = walls.burn(local, ring);
            let cracked = open && params.cracks_core && walls.burn_core(local, ring);
            if cracked {
                // One explosion, one hit, however long it takes to pass.
                for (entity, open) in &mut blast.opened {
                    *open &= *entity != factory;
                }
            }
            if burned || cracked {
                armor.set_changed();
                healing.interrupt();
                if !blast.hit.contains(&factory) {
                    blast.hit.push(factory);
                    works.line.hit();
                }
            }
        }
    }
}

/// Sets off the small explosions around every factory that is going up.
pub fn feed_infernos(
    mut commands: Commands,
    maze: Res<Maze>,
    mut rng: ResMut<SimRandom>,
    mut infernos: Query<(Entity, &Transform, &mut Inferno)>,
) {
    for (entity, transform, mut inferno) in &mut infernos {
        if inferno.burn.tick(FIXED_DT) {
            let fire = inferno.burn.fire();
            let bearing = Vec2::from_angle(rng.range(0.0, TAU));
            let offset = bearing * rng.range(0.0, fire.scatter);
            let from = transform.translation.truncate();
            // Swept, so that it cannot come up on the far side of a wall.
            let at = collision::sweep(&maze.grid, from, SPARK_SIZE, offset).position;
            set_off(&mut commands, fire.debris, at, inferno.spared);
        }
        if inferno.burn.is_over() {
            commands.entity(entity).despawn();
        }
    }
}

/// Size a piece of shrapnel is drawn, in pixels.
const PIECE_SIZE: f32 = 9.0;

/// How fast one tumbles, in radians per second.
const TUMBLE: f32 = 14.0;

/// Draws every piece of shrapnel, tumbling as it goes.
pub fn draw_shrapnel(
    mut commands: Commands,
    time: Res<Time>,
    new: Query<Entity, (With<Shrapnel>, Without<Sprite>)>,
    mut flying: Query<&mut Transform, (With<Shrapnel>, With<Sprite>)>,
) {
    for entity in &new {
        let sprite = Sprite::from_color(palette::SHRAPNEL, Vec2::splat(PIECE_SIZE));
        commands.entity(entity).insert(sprite);
    }
    for mut transform in &mut flying {
        transform.rotate_z(TUMBLE * time.delta_secs());
    }
}

/// One of the sparks an explosion is drawn with.
#[derive(Component)]
pub struct Spark {
    /// Which way it flies.
    bearing: Vec2,
    /// How far it gets before it meets a wall, in pixels.
    limit: f32,
}

/// Size of a spark, in pixels.
const SPARK_SIZE: f32 = 4.0;

/// Pixels of a full ring's edge to each spark.
const SPARK_SPACING: f32 = 14.0;

/// Gives every explosion its ring of sparks.
///
/// The ring is drawn exactly as wide as it is dangerous, and a spark goes out where
/// it meets a wall, so what you see is what can hurt you.
pub fn attach_sparks(
    mut commands: Commands,
    maze: Option<Res<Maze>>,
    blasts: Query<(Entity, &Transform, &Blast), Without<Visibility>>,
) {
    let Some(maze) = maze else {
        return;
    };
    for (entity, transform, blast) in &blasts {
        let at = transform.translation.truncate();
        let reach = blast.ring.params().reach;
        let count = (TAU * reach / SPARK_SPACING) as u32;
        commands
            .entity(entity)
            .insert(Visibility::default())
            .with_children(|ring| {
                for index in 0..count {
                    let bearing = Vec2::from_angle(TAU * index as f32 / count as f32);
                    let flight = collision::sweep(&maze.grid, at, 1.0, bearing * reach);
                    ring.spawn((
                        Spark {
                            bearing,
                            limit: reach * flight.travel,
                        },
                        Sprite::from_color(spark_color(index), Vec2::splat(SPARK_SIZE)),
                        Transform::default(),
                    ));
                }
            });
    }
}

/// Sparks alternate, so that a ring glitters.
fn spark_color(index: u32) -> Color {
    if index.is_multiple_of(2) {
        palette::SPARK_HOT
    } else {
        palette::SPARK
    }
}

/// Moves every spark out with its ring, and fades it.
pub fn draw_sparks(
    blasts: Query<&Blast>,
    mut sparks: Query<(&ChildOf, &Spark, &mut Transform, &mut Sprite)>,
) {
    for (parent, spark, mut transform, mut sprite) in &mut sparks {
        let Ok(blast) = blasts.get(parent.parent()) else {
            continue;
        };
        let radius = blast.ring.radius();
        transform.translation = (spark.bearing * radius).extend(0.0);
        let bright = if radius <= spark.limit {
            blast.ring.brightness()
        } else {
            0.0
        };
        sprite.color.set_alpha(bright);
    }
}
