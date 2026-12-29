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
//! A factory builds drones on a timer, and they are its only defence: it has no gun.
//! Only the boss does, a [`Launcher`].
//! It may only have so many alive at once ([`production::live_cap`]), because unbounded
//! production would let a player who ignored a factory come back to a maze full of
//! drones.

use bevy::prelude::*;
use dinochrome_core::armor::{Armor, Regrowth};
use dinochrome_core::blast::BlastParams;
use dinochrome_core::fuel::FACTORY_REFILL;
use dinochrome_core::production::{self, Production};
use dinochrome_core::weapon::{SWING, Weapon as Gun, WeaponParams, desperation, swing_in};
use dinochrome_core::{Aabb, Cell, DroneKind, FIXED_DT, LAST_LEVEL, drone as core_drone, los};

use crate::blast;
use crate::drone::{self, BuiltBy, Doorway, Drone, Guard};
use crate::maze::{Maze, NavGrid, SimRandom};
use crate::palette;
use crate::player::{Fuel, GridCollider, Tank};
use crate::run::{self, Run};
use crate::state::Ending;
use crate::weapon::{self, Faction, Shell};

/// Marks a drone factory, and holds its production line.
#[derive(Component, Debug)]
pub struct Factory {
    /// When the next one rolls out.
    pub line: Production,
    /// How many this factory has built since the level started.
    ///
    /// Not a limit — it only ever goes up. It is the serial number that staggers
    /// its drones' route recomputes so a fleet does not all think on the same tick.
    pub built: u32,
    /// Whether what it is building is a new warden.
    pub replacing: bool,
    /// Seconds until the last boss replaces a warden, once it has lost one.
    recovery: f32,
    /// Whether the last warden it built is the kind that marks the player.
    pub marking: bool,
}

/// The boss's missile launcher.
#[derive(Component, Debug)]
pub struct Launcher {
    /// What it fires, and when it next can.
    pub gun: Gun,
    /// Which side the next missile comes round: 1 or -1.
    side: f32,
    /// Seconds it has had the tank in sight.
    sighted: f32,
}

impl Default for Launcher {
    fn default() -> Self {
        Self {
            gun: Gun::new(WeaponParams::BOSS),
            side: 1.0,
            sighted: 0.0,
        }
    }
}

/// How far the boss can see, in pixels. Right across the clearing and out of its doors.
const BOSS_SIGHT: f32 = 1100.0;

/// How long the tank must be in sight before the boss fires at it, in seconds.
const BOSS_REACTION: f32 = 0.5;

/// Seconds before a factory at its cap tries again.
///
/// Short, and deliberately not the full interval: the point of the cap is to bound
/// how many drones exist, not to reward the player with a lull for having killed
/// one. But it is not zero either, because retrying every tick would mean counting
/// the live drones sixty times a second for nothing.
const CAP_RETRY: f32 = 0.5;

/// How near the tank a factory will put a new drone if it has the choice, in pixels.
const DOOR_CLEARANCE: f32 = 64.0;

/// What is left of a factory's armor, and whether its core is still whole.
#[derive(Component, Debug, Default, Deref, DerefMut)]
pub struct FactoryArmor(pub Armor);

/// How far along a factory's armor is in growing back.
#[derive(Component, Debug, Default, Deref, DerefMut)]
pub struct Healing(pub Regrowth);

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
/// Their first drones are spread out over the time it takes to build one, so that the
/// maze is neither empty for a while nor filled all at once. None comes the instant the
/// level begins.
pub fn spawn_factories(
    mut commands: Commands,
    maze: Res<Maze>,
    run: Res<Run>,
    mut rng: ResMut<SimRandom>,
) {
    for (index, &cell) in maze.factories.iter().enumerate() {
        let share = (index as f32 + rng.unit()) / maze.factories.len() as f32;
        let at = maze.grid.cell_center(cell);
        let factory = commands.spawn((
            Factory {
                line: Production::part_way(run.level, share),
                built: 0,
                replacing: false,
                recovery: WARDEN_RECOVERY,
                marking: false,
            },
            Faction::Hostile,
            FactoryArmor(if maze.boss && run.level == LAST_LEVEL {
                Armor::last_boss()
            } else if maze.boss {
                Armor::boss()
            } else {
                Armor::new()
            }),
            Healing::default(),
            Transform::from_xyz(at.x, at.y, Z_FACTORY),
        ));
        if maze.boss {
            let factory = factory.id();
            let player = maze.grid.cell_center(maze.spawn);
            commands.entity(factory).insert(Launcher::default());
            // On the side the player will come from.
            let out = (player - at).normalize_or(Vec2::X);
            let mut post = |out: Vec2, marks: bool| {
                let post = at + out * core_drone::GUARD_RING;
                let place = (post, maze.grid.cell_at(post));
                drone::spawn_warden(&mut commands, place, factory, at, marks);
            };
            post(out, false);
            if run.level == LAST_LEVEL {
                // From round the side, so that they do not start out in a clump.
                post(out.perp(), true);
            }
        }
    }
}

/// Seconds the last boss takes to replace a warden.
const WARDEN_RECOVERY: f32 = 8.0;

/// What every factory has built, and which of that is a warden.
type Output<'w, 's> = (
    Query<'w, 's, (&'static BuiltBy, &'static Drone)>,
    Query<'w, 's, (&'static BuiltBy, &'static Guard)>,
);

/// Builds drones, on a timer and up to a cap.
///
/// A drone is put down on an open cell *next to* the factory rather than inside
/// it, where it would start out walled in by the armor.
pub fn build_drones(
    mut commands: Commands,
    (maze, nav): (Res<Maze>, Res<NavGrid>),
    run: Res<Run>,
    mut rng: ResMut<SimRandom>,
    mut factories: Query<(Entity, &Transform, &FactoryArmor, &mut Factory)>,
    (built, guards): Output,
    tanks: Query<&Transform, With<Tank>>,
) {
    let tank = tanks.iter().next().map(|at| at.translation.truncate());
    for (entity, transform, armor, mut factory) in &mut factories {
        let has = |marks: bool| {
            guards
                .iter()
                .any(|(by, guard)| by.0 == entity && guard.marker.is_some() == marks)
        };
        let (keeper, marker) = (has(false), has(true));
        // The last boss has one warden of each kind. It takes a good while to replace one,
        // beside everything else it does, so blowing one up is worth the trouble.
        let last = maze.boss && run.level == LAST_LEVEL;
        let recovered = last && !(keeper && marker) && {
            factory.recovery -= FIXED_DT;
            factory.recovery <= 0.0
        };
        if recovered || (keeper && marker) {
            factory.recovery = WARDEN_RECOVERY;
        }
        // The first boss has one warden at a time. When it loses that, it drops what it is
        // doing and builds one of the other kind, from the beginning, so that there is
        // always a while without.
        let lost = maze.boss && !last && !keeper && !marker;
        if lost && !factory.replacing {
            factory.line.restart();
        }
        factory.replacing = lost;
        let at = transform.translation.truncate();
        if recovered {
            let mut doors = maze.doorways(maze.grid.cell_at(at));
            if let Some((door, _)) = doors.find(|(door, _)| nav.is_open(*door)) {
                let place = (maze.grid.cell_center(door), door);
                drone::spawn_warden(&mut commands, place, entity, at, keeper);
            }
        }

        if !factory.line.tick(FIXED_DT) {
            continue;
        }

        // Counted rather than tracked on the factory, because a drone can die to
        // anything at any time and a counter maintained from three places is a
        // counter that eventually disagrees with the world. At a cap of a dozen or less
        // against a handful of factories this is a few dozen comparisons, twice a
        // second, per factory at its limit.
        //
        // Wardens are extra, so they do not count.
        let mine = built
            .iter()
            .filter(|(by, drone)| by.0 == entity && drone.kind != DroneKind::Warden);
        let live = core_drone::places_taken(mine.map(|(_, drone)| drone.kind));
        let room = production::live_cap(run.level) + factory.line.extra_room();
        if !lost && live >= room {
            factory.line.hold(CAP_RETRY);
            continue;
        }

        let cell = maze.grid.cell_at(at);
        let mut doors: Vec<_> = maze
            .doorways(cell)
            .filter(|(door, _)| nav.is_open(*door))
            .collect();
        // Touching a drone hurts, so one should not appear on top of the tank if it
        // can come out somewhere else. If that is the only way out, it does: a
        // factory cannot be corked by parking against it.
        if let Some(tank) = tank {
            let clear = |(door, _): &(IVec2, IVec2)| {
                maze.grid.cell_center(*door).distance(tank) > DOOR_CLEARANCE
            };
            if doors.iter().any(clear) {
                doors.retain(clear);
            }
        }
        let Some((door, out)) = rng.below(doors.len()).map(|index| doors[index]) else {
            // A factory with no open cell beside it cannot ship, and never will —
            // but maze generation refuses to place one anywhere that could be
            // walled in, so this is a belt-and-braces case rather than a real one.
            factory.line.restart();
            continue;
        };

        let center = maze.grid.cell_center(door);
        if lost {
            factory.marking = !factory.marking;
            drone::spawn_warden(&mut commands, (center, door), entity, at, factory.marking);
            factory.line.restart();
            continue;
        }

        let Some(kind) = core_drone::kind_at(run.level, rng.unit()) else {
            // Level zero builds nothing.
            factory.line.restart();
            continue;
        };
        drone::spawn_group(
            &mut commands,
            kind,
            Doorway {
                at: center,
                cell: door,
                out: out.as_vec2(),
                inside: armor.half_size() - at.distance(center),
            },
            entity,
            (factory.built, run.level),
            u64::from(rng.unit().to_bits()),
        );
        factory.built += 1;
        factory.line.restart();
    }
}

/// Fires the boss's missiles at the tank whenever it is in sight.
///
/// They come round from one side and then the other, each by a different amount.
pub fn launch_missiles(
    mut commands: Commands,
    (maze, run): (Res<Maze>, Res<Run>),
    mut rng: ResMut<SimRandom>,
    mut bosses: Query<(&Transform, &FactoryArmor, &mut Launcher)>,
    tanks: Query<&Transform, With<Tank>>,
) {
    let tank = tanks.iter().next().map(|at| at.translation.truncate());
    for (transform, armor, mut launcher) in &mut bosses {
        let hurry = desperation(armor.core_health());
        launcher.gun.tick(FIXED_DT * hurry);
        let post = transform.translation.truncate();
        // It looks out from its corners as well as its middle, or the tank could shell a
        // corner of it from where the middle is out of sight.
        let half = armor.half_size();
        let eyes = [
            (0.0, 0.0),
            (1.0, 1.0),
            (1.0, -1.0),
            (-1.0, 1.0),
            (-1.0, -1.0),
        ]
        .map(|(x, y)| Vec2::new(x, y) * half);
        let seen = tank.and_then(|tank| {
            let sees = |eye: &Vec2| los::visible(&maze.grid, post + *eye, tank, BOSS_SIGHT);
            Some((tank, eyes.into_iter().find(sees)?))
        });
        let Some((tank, eye)) = seen else {
            launcher.sighted = 0.0;
            continue;
        };
        launcher.sighted += FIXED_DT;
        if launcher.sighted < BOSS_REACTION || !launcher.gun.fire() {
            continue;
        }
        // The last boss aims every other missile, on average, at where the tank will be. So
        // going round and round one way no longer leaves them all behind.
        let leads = run.level == LAST_LEVEL && rng.unit() < 0.5;
        let mut swing = launcher.side * rng.range(SWING.0, SWING.1);
        launcher.side = -launcher.side;
        // From the corner that saw the tank, or else from whichever edge faces it.
        let toward = (tank - post - eye).normalize_or(Vec2::X);
        let edge = if eye == Vec2::ZERO {
            toward / toward.abs().max_element() * half
        } else {
            eye
        };
        let round = swing_in(tank - post - edge, swing);
        if !weapon::can_swing(&maze, post + edge, round, tank) {
            swing = 0.0;
        }
        let heading = Vec2::from_angle(swing).rotate(toward);
        weapon::spawn_missile(
            &mut commands,
            launcher.gun.params(),
            post + edge,
            heading,
            swing,
            leads,
        );
    }
}

/// Grows every factory's armor back, a little at a time.
///
/// Never on top of a shell, which would swallow a shot already on its way down the
/// hole. The tank and the drones need no such care: they cannot get inside a
/// building's footprint.
pub fn regrow_armor(
    mut factories: Query<(&Transform, &mut FactoryArmor, &mut Healing)>,
    shells: Query<(&Transform, &GridCollider), With<Shell>>,
) {
    for (transform, mut armor, mut healing) in &mut factories {
        let at = transform.translation.truncate();
        let blocked = |space: Aabb| {
            shells.iter().any(|(shell, radius)| {
                let local = shell.translation.truncate() - at;
                space.nearest(local).distance(local) < radius.0
            })
        };
        // Armor is redrawn when it changes, so it must not look changed when it
        // has not.
        if healing.tick(&mut armor.bypass_change_detection().0, FIXED_DT, blocked) {
            armor.set_changed();
        }
    }
}

/// The ground each standing factory takes up, for anything that has to drive around
/// it.
///
/// The whole square, holes and all: a tank does not fit through a hole shells made.
pub fn footprints(factories: &Query<(&Transform, &FactoryArmor), With<Factory>>) -> Vec<Aabb> {
    factories
        .iter()
        .map(|(transform, armor)| {
            let center = transform.translation.truncate();
            Aabb {
                min: center - armor.half_size(),
                max: center + armor.half_size(),
            }
        })
        .collect()
}

/// Blows up the factories whose cores have been hit, which earns points and fuel, and wins
/// the level with the last of them.
pub fn destroy_dead_factories(
    mut commands: Commands,
    (maze, mut nav): (Res<Maze>, ResMut<NavGrid>),
    factories: Query<(Entity, &Transform, &FactoryArmor)>,
    mut tanks: Query<&mut Fuel, With<Tank>>,
    mut run: ResMut<Run>,
    mut ending: ResMut<Ending>,
) {
    let mut standing = 0;
    let mut destroyed = 0;
    for (entity, transform, armor) in &factories {
        if armor.is_destroyed() {
            destroyed += 1;
            if maze.boss {
                run.tally.boss();
                run::reward_boss(&mut run);
            } else {
                run.tally.factory();
            }
            for mut fuel in &mut tanks {
                fuel.refill(FACTORY_REFILL);
            }
            let at = transform.translation.truncate();
            let cell = nav.cell_at(at);
            for cell in maze.footprint(cell) {
                nav.set(cell, Cell::Open);
            }
            let explosion = if maze.boss {
                BlastParams::BOSS
            } else {
                BlastParams::CORE
            };
            blast::set_off(&mut commands, explosion, at, None);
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
        ending.win();
    }
}

/// Factories that have not been drawn yet.
type Undrawn<'w, 's> =
    Query<'w, 's, (Entity, &'static FactoryArmor), (With<Factory>, Without<Visibility>)>;

/// Gives every factory the part of its look that is always there: the core.
///
/// The factory itself has no sprite, only a [`Visibility`] for its parts to inherit,
/// and not having one yet is what marks it as undrawn.
pub fn attach_factory_sprites(mut commands: Commands, factories: Undrawn) {
    for (entity, armor) in &factories {
        commands
            .entity(entity)
            .insert(Visibility::default())
            .with_children(|parts| {
                parts.spawn((
                    FactoryCore,
                    Sprite::from_color(
                        palette::FACTORY_CORE,
                        Vec2::splat(armor.core_radius() * 2.0),
                    ),
                    Transform::from_xyz(0.0, 0.0, Z_CORE),
                ));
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
    mut cores: Query<(&ChildOf, &mut Sprite), With<FactoryCore>>,
) {
    for (factory, armor) in &damaged {
        for (strip, parent) in &drawn {
            if parent.parent() == factory {
                commands.entity(strip).despawn();
            }
        }
        // A core that takes several hits goes from amber to red as they land.
        for (parent, mut sprite) in &mut cores {
            if parent.parent() == factory {
                let hurt = 1.0 - armor.core_health();
                sprite.color = palette::FACTORY_CORE.mix(&palette::FACTORY, hurt);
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
