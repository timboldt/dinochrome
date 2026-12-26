//! Drone factories: the things a level is about clearing.
//!
//! A factory is a building standing in an open cell. The maze grid does not know
//! it is there — walls and factories come and go on completely different
//! timescales — so its footprint is handed to the collision layer separately, which
//! is what makes a tank drive around one.
//!
//! It has no hit points. It has [`FactoryArmor`]: a square of chips around a hollow
//! chamber, with a core in the middle, and it stands until a shell reaches that
//! core. See [`dinochrome_core::armor`] for the rules of digging one out.
//!
//! It is wide enough to plug a corridor, so where it may stand is not a free
//! choice: `maze::pick_factories` places them only on cells the rest of the maze
//! does not route through, which is what keeps a level winnable. Drones steer by
//! [`NavGrid`], which counts a standing factory as wall.
//!
//! A factory does two things besides standing there and taking damage: it builds
//! drones on a timer, and it shoots back at anything that gets close enough to be
//! camping it.
//!
//! Both of those are limits rather than features. Unbounded production would let a
//! player who ignored a factory come back to a maze full of drones, so a factory
//! may only have so many of its own alive at once ([`LIVE_CAP`]); and a factory
//! that could not defend itself would make parking outside its door the whole
//! game, so it has a gun that reaches four cells and no further.

use bevy::prelude::*;
use dinochrome_core::armor::{self, Armor};
use dinochrome_core::{
    Aabb, Cell, FIXED_DT, drone as core_drone, los, turret as core_turret, weapon,
};

use crate::drone::{self, BuiltBy};
use crate::maze::{Maze, MazeConfig, NavGrid, SimRandom};
use crate::palette;
use crate::player::Tank;
use crate::state::AppState;
use crate::turret::{AimCommand, Traverse, Turret};
use crate::weapon::{Faction, FireCommand, Muzzle, Weapon};

/// Marks a drone factory, and holds its production line.
#[derive(Component, Debug)]
pub struct Factory {
    /// Seconds until the next drone rolls out.
    pub countdown: f32,
    /// How many this factory has built since the level started.
    ///
    /// Not a limit — it only ever goes up. It is the serial number that staggers
    /// its drones' route recomputes so a fleet does not all think on the same tick.
    pub built: u32,
}

/// How many of its own drones a factory may have alive at once.
///
/// The answer to camping from the other direction. A player who parks somewhere
/// safe and farms a factory should run out of things to shoot, not be buried; six
/// is enough to make a factory's neighbourhood genuinely dangerous and few enough
/// that clearing it out stays possible.
pub const LIVE_CAP: usize = 6;

/// Seconds between drones, when there is room for another.
const SPAWN_INTERVAL: f32 = 3.5;

/// Seconds before a factory at its cap tries again.
///
/// Short, and deliberately not the full interval: the point of the cap is to bound
/// how many drones exist, not to reward the player with a lull for having killed
/// one. But it is not zero either, because retrying every tick would mean counting
/// the live drones sixty times a second for nothing.
const CAP_RETRY: f32 = 0.5;

/// How far a factory can see to shoot, in pixels.
///
/// Its gun's full range, so it never declines a shot it could land — see
/// [`weapon::WeaponParams::FACTORY`] for why that range is as short as it is.
const DEFENCE_RANGE: f32 = weapon::WeaponParams::FACTORY.range;

/// How far off the bearing a factory's gun may be and still fire, in radians.
const AIM_TOLERANCE: f32 = 0.12;

/// How far a factory's muzzle sits from its centre, in pixels.
///
/// Just clear of the building's faces, and short of the wall that may be only eight
/// pixels beyond them.
const FACTORY_MUZZLE: f32 = armor::HALF_SIZE + 2.0;

/// How far from the centre its barrel starts being drawn, in pixels.
const FACTORY_BREECH: f32 = armor::HALF_SIZE - 12.0;

/// What is left of a factory's armor, and whether its core is still whole.
#[derive(Component, Debug, Default, Deref, DerefMut)]
pub struct FactoryArmor(pub Armor);

/// Marks a factory's core sprite: the bright middle you aim at.
#[derive(Component)]
pub struct FactoryCore;

/// Marks one drawn strip of a factory's armor.
#[derive(Component)]
pub struct ArmorStrip;

/// Draw order: above the maze, below the tank driving around it.
const Z_FACTORY: f32 = -0.5;

/// Draw order for the core, relative to the armor around it.
const Z_CORE: f32 = 0.1;

/// Creates a factory on each of the maze's factory cells.
///
/// Every factory starts with a full interval on the clock rather than shipping a
/// drone the instant the level begins, so the opening seconds are navigation
/// rather than an ambush.
pub fn spawn_factories(mut commands: Commands, maze: Res<Maze>) {
    for &cell in &maze.factories {
        let at = maze.grid.cell_center(cell);
        commands.spawn((
            Factory {
                countdown: SPAWN_INTERVAL,
                built: 0,
            },
            Faction::Hostile,
            FactoryArmor::default(),
            Turret::default(),
            Traverse(core_turret::TurretParams::FACTORY),
            AimCommand::default(),
            Weapon(weapon::Weapon::new(weapon::WeaponParams::FACTORY)),
            Muzzle(FACTORY_MUZZLE),
            FireCommand::default(),
            Transform::from_xyz(at.x, at.y, Z_FACTORY),
        ));
    }
}

/// Builds drones, on a timer and up to a cap.
///
/// A drone is put down on an open cell *next to* the factory rather than inside
/// it, where it would start out walled in by the armor.
pub fn build_drones(
    mut commands: Commands,
    maze: Res<Maze>,
    nav: Res<NavGrid>,
    config: Res<MazeConfig>,
    mut rng: ResMut<SimRandom>,
    mut factories: Query<(Entity, &Transform, &mut Factory)>,
    built: Query<&BuiltBy>,
) {
    for (entity, transform, mut factory) in &mut factories {
        factory.countdown -= FIXED_DT;
        if factory.countdown > 0.0 {
            continue;
        }

        // Counted rather than tracked on the factory, because a drone can die to
        // anything at any time and a counter maintained from three places is a
        // counter that eventually disagrees with the world. At a cap of six
        // against a handful of factories this is a few dozen comparisons, twice a
        // second, per factory at its limit.
        let live = built.iter().filter(|by| by.0 == entity).count();
        if live >= LIVE_CAP {
            factory.countdown = CAP_RETRY;
            continue;
        }

        let at = transform.translation.truncate();
        let cell = maze.grid.cell_at(at);
        let doors: Vec<_> = nav.open_neighbours(cell).collect();
        let Some(door) = rng.below(doors.len()).map(|index| doors[index]) else {
            // A factory with no open cell beside it cannot ship, and never will —
            // but maze generation refuses to place one anywhere that could be
            // walled in, so this is a belt-and-braces case rather than a real one.
            factory.countdown = SPAWN_INTERVAL;
            continue;
        };

        let Some(kind) = core_drone::kind_at(config.level, rng.unit()) else {
            // Level zero builds nothing.
            factory.countdown = SPAWN_INTERVAL;
            continue;
        };
        drone::spawn(
            &mut commands,
            kind,
            maze.grid.cell_center(door),
            door,
            entity,
            factory.built,
        );
        factory.built += 1;
        factory.countdown = SPAWN_INTERVAL;
    }
}

/// Every factory's gun, and where it is pointing.
type Defences<'w, 's> = Query<
    'w,
    's,
    (
        &'static Transform,
        &'static Turret,
        &'static mut AimCommand,
        &'static mut FireCommand,
    ),
    (With<Factory>, Without<Tank>),
>;

/// Points each factory's gun at the player, and fires it if the player is close
/// enough to be worth the ammunition.
pub fn aim_defences(
    maze: Res<Maze>,
    tanks: Query<&Transform, With<Tank>>,
    mut factories: Defences,
) {
    let quarry = tanks.iter().next().map(|at| at.translation.truncate());

    for (transform, turret, mut aim, mut fire) in &mut factories {
        let at = transform.translation.truncate();
        let Some(quarry) =
            quarry.filter(|quarry| los::visible(&maze.grid, at, *quarry, DEFENCE_RANGE))
        else {
            // A turret with nothing asked of it holds its bearing, so a factory
            // stays pointed where it last saw you. That is the warning that you
            // are coming back into its arc.
            aim.0 = Vec2::ZERO;
            fire.0 = false;
            continue;
        };

        let bearing = quarry - at;
        aim.0 = bearing;
        let off = core_turret::wrap_angle(bearing.to_angle() - turret.0);
        fire.0 = off.abs() <= AIM_TOLERANCE;
    }
}

/// The ground each standing factory takes up, for anything that has to drive around
/// it.
///
/// The whole square, holes and all: a tank does not fit through a hole shells made.
pub fn footprints(factories: &Query<&Transform, With<Factory>>) -> Vec<Aabb> {
    factories
        .iter()
        .map(|transform| {
            let center = transform.translation.truncate();
            Aabb {
                min: center - armor::HALF_SIZE,
                max: center + armor::HALF_SIZE,
            }
        })
        .collect()
}

/// Clears out the factories whose cores have been hit, and ends the level with the
/// last of them.
pub fn destroy_dead_factories(
    mut commands: Commands,
    mut nav: ResMut<NavGrid>,
    factories: Query<(Entity, &Transform, &FactoryArmor)>,
    mut next: ResMut<NextState<AppState>>,
) {
    let mut standing = 0;
    let mut destroyed = 0;
    for (entity, transform, armor) in &factories {
        if armor.is_destroyed() {
            destroyed += 1;
            let cell = nav.cell_at(transform.translation.truncate());
            nav.set(cell, Cell::Open);
            commands.entity(entity).despawn();
        } else {
            standing += 1;
        }
    }

    // Only the shot that takes out the *last* factory clears the level. Checking
    // for an empty world instead would clear a level that never had a factory in
    // it — and a maze with nowhere to put one is a legitimate thing to generate.
    if destroyed > 0 && standing == 0 {
        info!("sector cleared");
        next.set(AppState::LevelComplete);
    }
}

/// Gives every factory the parts of its look that never change: the core, and the
/// gun it defends itself with.
///
/// The factory itself has no sprite, only a [`Visibility`] for its parts to inherit,
/// and not having one yet is what marks it as undrawn.
pub fn attach_factory_sprites(
    mut commands: Commands,
    factories: Query<Entity, (With<Factory>, Without<Visibility>)>,
) {
    for entity in &factories {
        commands
            .entity(entity)
            .insert(Visibility::default())
            .with_children(|parts| {
                parts.spawn((
                    FactoryCore,
                    Sprite::from_color(
                        palette::FACTORY_CORE,
                        Vec2::splat(armor::CORE_RADIUS * 2.0),
                    ),
                    Transform::from_xyz(0.0, 0.0, Z_CORE),
                ));
                parts.spawn(crate::turret::rim_barrel(FACTORY_BREECH, FACTORY_MUZZLE));
            });
    }
}

/// Redraws a factory's armor whenever a shell has changed it.
///
/// Rebuilt from scratch rather than edited. That is a few dozen sprites on a tick a
/// shell lands, and it means there is no second record of the armor to drift out of
/// step with the one shells are tested against.
pub fn draw_armor(
    mut commands: Commands,
    damaged: Query<(Entity, &FactoryArmor), Changed<FactoryArmor>>,
    drawn: Query<(Entity, &ChildOf), With<ArmorStrip>>,
) {
    for (factory, armor) in &damaged {
        for (strip, parent) in &drawn {
            if parent.parent() == factory {
                commands.entity(strip).despawn();
            }
        }
        commands.entity(factory).with_children(|parts| {
            for strip in armor.strips() {
                let at = strip.center();
                parts.spawn((
                    ArmorStrip,
                    Sprite::from_color(palette::FACTORY, strip.size()),
                    Transform::from_xyz(at.x, at.y, 0.0),
                ));
            }
        });
    }
}
