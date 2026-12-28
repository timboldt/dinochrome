//! Drones: the things factories build, and what they do once they are out.
//!
//! A drone is the player's tank with something other than a keyboard writing its
//! controls. It has the same [`Velocity`], [`DriveCommand`], [`Hull`] and
//! [`GridCollider`] the tank does, so it goes through the same
//! [`player::move_hulls`] and the same collision resolution; it has the same
//! [`Turret`], [`AimCommand`] and [`Weapon`] if it is armed, so it fires through the
//! same [`weapon::fire_weapons`]. Steering and aiming only write commands. Nothing
//! in this module moves anything.
//!
//! That is the whole design, and it buys the thing that matters: there is exactly
//! one implementation of driving a hull through a maze, so a drone can never be
//! stopped by a wall the tank drives through or vice versa.
//!
//! # Steering by cells
//!
//! All four kinds pick a *cell* to head for and then drive at a point in it, and they
//! differ only in how they pick it — see [`dinochrome_core::drone`]. That way the
//! dumb kinds and the clever one are the same machinery with a different choice
//! function, so an assassin is not a second movement system that happens to be
//! better.
//!
//! The point is off to one side of the cell's middle by the drone's *lane*, which
//! changes now and then. If they all kept to the middle of the corridor, a tank
//! against the wall would be out of their reach.
//!
//! The kinds that hunt leave their lane for the last few steps and drive straight at
//! the tank.
//!
//! [`Hull`]: crate::player::Hull
//! [`GridCollider`]: crate::player::GridCollider

use std::f32::consts::FRAC_PI_4;

use bevy::math::IVec2;
use bevy::prelude::*;
use dinochrome_core::blast::BlastParams;
use dinochrome_core::drone::Pursuit;
use dinochrome_core::fuel::DRONE_REFILL;
use dinochrome_core::grid::ORTHOGONAL;
use dinochrome_core::{
    Aabb, DroneKind, FIXED_DT, Grid, collision, drone, health, hull, los, path,
    turret as core_turret, weapon,
};

use crate::blast;
use crate::factory::{self, Factory};
use crate::maze::{Maze, NavGrid, SimRandom};
use crate::palette;
use crate::player::{DriveCommand, Fuel, GridCollider, Hull, Tank, Velocity};
use crate::run::Run;
use crate::turret::{AimCommand, Traverse, Turret};
use crate::weapon::{Faction, FireCommand, Health, Muzzle, Weapon};

/// Marks a drone, and says which kind it is.
#[derive(Component, Debug)]
pub struct Drone {
    /// Which of the four this is. Everything else about it follows from this.
    pub kind: DroneKind,
}

/// The factory that built this drone.
///
/// Kept so a factory can count its own live output and stop building at the cap.
/// A drone outlives the factory that made it — blowing up the plant does not
/// recall what has already shipped — so this is deliberately not a parent-child
/// relationship, which would take the drones down with it.
#[derive(Component, Debug, Deref)]
pub struct BuiltBy(pub Entity);

/// The cell a drone is currently driving at, and the one it came from.
///
/// `previous` is what stops a wanderer rattling back and forth in one corridor: a
/// drone will take any opening except the one behind it, unless that is the only
/// one there is.
#[derive(Component, Debug)]
pub struct Waypoint {
    /// Where it is headed.
    pub cell: IVec2,
    /// Where it came from, if it has been anywhere.
    pub previous: Option<IVec2>,
    /// How far to one side of the middle of a cell it drives.
    pub lane: Vec2,
}

/// An assassin's route, and how long until it works out a new one.
///
/// Only the kinds that pathfind carry this; the rest decide where to go from what
/// is next to them and have nothing to remember.
#[derive(Component, Debug, Default)]
pub struct Plan {
    /// Cells still to walk, **nearest last**, so the next step is a `pop`.
    pub route: Vec<IVec2>,
    /// Seconds until the route is thrown away and recomputed.
    pub countdown: f32,
}

/// How long a drone has had the player in sight without a break, in seconds.
#[derive(Component, Debug, Default)]
pub struct Sighted(f32);

/// Radius of a drone's collider, in pixels.
///
/// Small enough that two abreast fit down a corridor, so a corridor with a drone
/// in it is a fight rather than a wall. Half the tank's, which also makes the size
/// difference on screen the thing that tells you which one is you.
pub const DRONE_RADIUS: f32 = 14.0;

/// How far a drone's muzzle sits from its centre, in pixels.
const DRONE_MUZZLE: f32 = DRONE_RADIUS + 6.0;

/// How near a drone must get to a cell's centre to count as having arrived, in
/// pixels.
///
/// Loose enough that a drone knocked a little off line still registers the arrival
/// and picks its next cell, rather than circling the centre it cannot quite touch; tight enough that it is genuinely in the cell when it decides
/// where to go next.
const ARRIVED: f32 = 6.0;

/// How far a lane can be from the middle of a cell, along each axis, in pixels.
///
/// A drone this far over still fits past the wall, and is still in the same cell.
const LANE_WIDTH: f32 = 30.0;

/// The chance of a drone changing lane at each cell, when it is not turning.
const LANE_CHANGE: f32 = 0.25;

/// How near the tank a drone that hunts must be to drive straight at it, in pixels.
const LUNGE: f32 = 128.0;

/// How far off the bearing a turret may be and still be allowed to fire, in
/// radians.
///
/// Without this a drone would loose a round the instant its target came into
/// sight, while the turret was still slewing, and the shell would go somewhere
/// off to the side. About seven degrees: close enough that the shot is honest, wide
/// enough that a drone is not disarmed by a target that keeps moving.
const AIM_TOLERANCE: f32 = 0.12;

/// Draw order for drones: level with the tank, above the maze and the factories.
const Z_DRONE: f32 = 0.0;

/// Creates a drone of `kind` at a world position, owned by `factory`.
///
/// `serial` is the factory's production count, used only to stagger route
/// recomputes across a fleet — see [`drone::repath_phase`].
///
/// Returns the drone, so a caller that needs to find it again later does not have
/// to go looking for whichever one is new.
pub fn spawn(
    commands: &mut Commands,
    kind: DroneKind,
    at: Vec2,
    cell: IVec2,
    factory: Entity,
    serial: u32,
) -> Entity {
    let params = kind.params();
    let mut drone = commands.spawn((
        (
            Drone { kind },
            BuiltBy(factory),
            Faction::Hostile,
            Health(health::Health::new(params.health)),
        ),
        (
            Velocity::default(),
            DriveCommand::default(),
            Hull(params.hull),
            GridCollider(DRONE_RADIUS),
            Waypoint {
                cell,
                previous: None,
                lane: Vec2::ZERO,
            },
        ),
        Transform::from_xyz(at.x, at.y, Z_DRONE),
    ));

    if let Some(gun) = params.weapon {
        drone.insert((
            Turret::default(),
            Traverse(core_turret::TurretParams::DRONE),
            AimCommand::default(),
            Weapon(weapon::Weapon::new(gun)),
            Muzzle(DRONE_MUZZLE),
            FireCommand::default(),
            Sighted::default(),
        ));
    }
    if params.pursuit == Pursuit::Path {
        drone.insert(Plan {
            route: Vec::new(),
            countdown: drone::repath_phase(params.repath, serial),
        });
    }
    drone.id()
}

/// Everything a drone needs to decide where to go this tick.
type Steerable<'w, 's> = Query<
    'w,
    's,
    (
        &'static Drone,
        &'static Transform,
        &'static mut Waypoint,
        Option<&'static mut Plan>,
        &'static mut DriveCommand,
    ),
    Without<Tank>,
>;

/// Points every drone where it wants to go.
///
/// One system for all four kinds, because the differences between them are
/// [`Pursuit`] and nothing else. Splitting it per kind would mean
/// four copies of the waypoint bookkeeping, which is the part with the edge cases
/// in it.
pub fn steer_drones(
    maze: Res<Maze>,
    nav: Res<NavGrid>,
    mut rng: ResMut<SimRandom>,
    tanks: Query<&Transform, With<Tank>>,
    factories: Query<&Transform, With<Factory>>,
    mut drones: Steerable,
) {
    let buildings = factory::footprints(&factories);
    // `None` once the tank is destroyed. Drones carry on wandering rather than
    // freezing, because the game-over screen is drawn over a field that is still
    // moving.
    let quarry = tanks.iter().next().map(|at| at.translation.truncate());
    let quarry_cell = quarry.map(|at| nav.open_cell_at(at));

    for (drone, transform, mut waypoint, plan, mut drive) in &mut drones {
        let params = drone.kind.params();
        let at = transform.translation.truncate();
        let cell = nav.open_cell_at(at);
        let mut plan = plan;

        // A drone that has come off its route — spawned onto a cell it was not
        // expecting, say — re-anchors on where it actually is. Left
        // alone it would drive at a cell it can no longer reach in one step and
        // grind against whatever is between.
        if nav.is_wall(waypoint.cell) || (cell - waypoint.cell).abs().max_element() > 1 {
            waypoint.cell = cell;
            waypoint.previous = None;
        }

        if let Some(plan) = plan.as_deref_mut() {
            plan.countdown -= FIXED_DT;
            if plan.countdown <= 0.0 {
                plan.countdown = params.repath;
                plan.route.clear();
                if let Some(goal) = quarry_cell
                    && let Some(route) = path::find_path(&nav, cell, goal)
                {
                    // Reversed so that walking the route is a `pop`, and without
                    // the first cell, which is the one the drone is standing on.
                    plan.route = route.cells.into_iter().skip(1).rev().collect();
                }
            }
        }

        // Arrived, so choose the next cell. Everything above is upkeep; this is
        // the decision that makes a drone the kind of drone it is.
        if at.distance(lane_point(&nav, &buildings, &waypoint)) <= ARRIVED {
            let from = waypoint.cell;
            let came_from = waypoint.previous;
            let roll = rng.unit();

            let planned = plan
                .as_deref_mut()
                .and_then(|plan| next_planned(&mut plan.route, from));
            let chosen = match params.pursuit {
                Pursuit::Wander => drone::wander_step(&nav, from, came_from, roll),
                Pursuit::Greedy => greedy_or_wander(&nav, from, quarry_cell, came_from, roll),
                // A route that has run out, or one computed before the drone got
                // shoved somewhere else, falls back on greed rather than on
                // standing still. An assassin with a stale plan is still an
                // assassin.
                Pursuit::Path => {
                    planned.or_else(|| greedy_or_wander(&nav, from, quarry_cell, came_from, roll))
                }
            };

            if let Some(next) = chosen {
                let turning = came_from.is_none_or(|before| next - from != from - before);
                if turning || rng.chance(LANE_CHANGE) {
                    waypoint.lane = Vec2::new(
                        rng.range(-LANE_WIDTH, LANE_WIDTH),
                        rng.range(-LANE_WIDTH, LANE_WIDTH),
                    );
                }
                waypoint.previous = Some(from);
                waypoint.cell = next;
            }
        }

        // Close enough to go for the tank, with room to get there?
        let lunge = quarry.filter(|quarry| {
            params.pursuit != Pursuit::Wander
                && at.distance(*quarry) <= LUNGE
                && collision::sweep(&maze.grid, at, DRONE_RADIUS, *quarry - at)
                    .hit
                    .is_none()
        });

        // Otherwise drive along the lane to the next cell. `normalize_or_zero`
        // rather than an unchecked normalize because a drone sitting exactly on
        // the centre of its own waypoint has no direction to go in, and asking for
        // one would produce a NaN that would spread into its position.
        let goal = lunge.unwrap_or_else(|| lane_point(&nav, &buildings, &waypoint));
        let toward = goal - at;
        drive.0 = hull::clamp_drive(toward.normalize_or_zero());
    }
}

/// The point a drone is driving at: its lane in the cell it is headed for, or the
/// middle of that cell if there is a factory in the way of the lane.
fn lane_point(nav: &NavGrid, buildings: &[Aabb], waypoint: &Waypoint) -> Vec2 {
    let middle = nav.cell_center(waypoint.cell);
    let point = middle + waypoint.lane;
    let fits = |building: &Aabb| building.nearest(point).distance(point) > DRONE_RADIUS;
    if buildings.iter().all(fits) {
        point
    } else {
        middle
    }
}

/// Every drone with a gun.
type Armed<'w, 's> = Query<
    'w,
    's,
    (
        &'static Drone,
        &'static Transform,
        &'static Turret,
        &'static DriveCommand,
        &'static mut AimCommand,
        &'static mut FireCommand,
        &'static mut Sighted,
    ),
    Without<Tank>,
>;

/// Points every armed drone's gun, and fires it at a player it has had in sight for a
/// moment.
pub fn aim_drones(maze: Res<Maze>, tanks: Query<&Transform, With<Tank>>, mut drones: Armed) {
    let quarry = tanks.iter().next().map(|at| at.translation.truncate());
    for (drone, transform, turret, drive, mut aim, mut fire, mut sighted) in &mut drones {
        let at = transform.translation.truncate();
        let sight = drone.kind.params().sight;
        match quarry.filter(|quarry| los::visible(&maze.grid, at, *quarry, sight)) {
            Some(quarry) => {
                let bearing = quarry - at;
                aim.0 = bearing;
                // Held until the turret has caught up with the bearing, so a
                // drone never looses a round sideways while still slewing.
                let off = core_turret::wrap_angle(bearing.to_angle() - turret.0);
                sighted.0 += FIXED_DT;
                fire.0 = off.abs() <= AIM_TOLERANCE && sighted.0 >= drone::REACTION_TIME;
            }
            None => {
                aim.0 = drive.0;
                sighted.0 = 0.0;
                fire.0 = false;
            }
        }
    }
}

/// The tank, as something to run into.
type Rammed<'w, 's> = Query<
    'w,
    's,
    (
        &'static Transform,
        &'static GridCollider,
        &'static mut Health,
    ),
    (With<Tank>, Without<Drone>),
>;

/// The drones, as things to run into the tank.
type Rammers<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Drone,
        &'static Transform,
        &'static GridCollider,
        &'static mut Health,
    ),
    Without<Tank>,
>;

/// Hurts the tank for every drone touching it, and destroys those drones.
///
/// A touch is two round colliders overlapping. Neither is ever inside a wall, and a
/// wall is thicker than nothing, so there is no touching through one.
///
/// The drone is as good as gone the moment it touches, so one bump counts once.
pub fn ram_tank(mut commands: Commands, mut tanks: Rammed, mut drones: Rammers) {
    for (tank_at, tank_radius, mut tank) in &mut tanks {
        for (entity, drone, at, radius, mut health) in &mut drones {
            let apart = at
                .translation
                .truncate()
                .distance(tank_at.translation.truncate());
            if health.is_dead() || apart > tank_radius.0 + radius.0 {
                continue;
            }
            let left = health.current();
            health.damage(left);
            commands.entity(entity).insert(blast::Rammed);
            tank.damage(drone.kind.params().ram);
        }
    }
}

/// Blows up the drones that have been destroyed, which earns points and a little fuel.
///
/// Not for one that the tank ran into: that is no way to win.
pub fn destroy_dead_drones(
    mut commands: Commands,
    drones: Query<(Entity, &Drone, &Transform, &Health, Has<blast::Rammed>)>,
    mut tanks: Query<(Entity, &mut Fuel), With<Tank>>,
    mut run: ResMut<Run>,
) {
    for (entity, drone, transform, health, rammed) in &drones {
        if health.is_dead() {
            if !rammed {
                run.tally.drone(drone.kind.points());
            }
            let mut spared = None;
            for (tank, mut fuel) in &mut tanks {
                if rammed {
                    spared = Some(tank);
                } else {
                    fuel.refill(DRONE_REFILL);
                }
            }
            let at = transform.translation.truncate();
            blast::set_off(&mut commands, BlastParams::DRONE, at, spared);
            commands.entity(entity).despawn();
        }
    }
}

/// The next cell of a route that is actually one step from `from`.
///
/// A route is thrown away and recomputed on a timer, so the one being held can
/// have been worked out from a cell the drone has since left. Cells that are no
/// longer a single step away are dropped rather than driven at.
fn next_planned(route: &mut Vec<IVec2>, from: IVec2) -> Option<IVec2> {
    while let Some(next) = route.pop() {
        if ORTHOGONAL.contains(&(next - from)) {
            return Some(next);
        }
    }
    None
}

/// Steps toward `quarry` if there is one, and wanders if there is not.
fn greedy_or_wander(
    grid: &Grid,
    from: IVec2,
    quarry: Option<IVec2>,
    came_from: Option<IVec2>,
    roll: f32,
) -> Option<IVec2> {
    match quarry {
        Some(quarry) => drone::greedy_step(grid, from, quarry, came_from, roll),
        None => drone::wander_step(grid, from, came_from, roll),
    }
}

/// Marks the picture of a drone, which turns to face the way it is going.
#[derive(Component)]
pub struct DroneArt;

/// One bar of a drone's shape: its size, where its middle is, and its tilt.
type Bar = (Vec2, Vec2, f32);

/// What a kind of drone looks like, facing +X.
///
/// Every kind has an outline of its own as well as a colour, so how worried to be is
/// something the player reads off the screen at a glance. All of them fit the round
/// collider, give or take a pixel.
fn shape(kind: DroneKind) -> (Color, Vec<Bar>) {
    let bar = |w, h, x, y, tilt| (Vec2::new(w, h), Vec2::new(x, y), tilt);
    match kind {
        // A diamond: no front, because it is not going anywhere in particular.
        DroneKind::Drone => (palette::DRONE, vec![bar(19.0, 19.0, 0.0, 0.0, FRAC_PI_4)]),
        // A dart, with fins at the back.
        DroneKind::Torpedo => (
            palette::DRONE_TORPEDO,
            vec![
                bar(28.0, 9.0, 0.0, 0.0, 0.0),
                bar(6.0, 22.0, -8.0, 0.0, 0.0),
            ],
        ),
        // A body with two claws reaching forward.
        DroneKind::Hunter => (
            palette::DRONE_HUNTER,
            vec![
                bar(12.0, 22.0, -5.0, 0.0, 0.0),
                bar(14.0, 6.0, 5.0, 8.0, 0.0),
                bar(14.0, 6.0, 5.0, -8.0, 0.0),
            ],
        ),
        // An eight-pointed star.
        DroneKind::Assassin => (
            palette::DRONE_ASSASSIN,
            vec![
                bar(20.0, 20.0, 0.0, 0.0, 0.0),
                bar(20.0, 20.0, 0.0, 0.0, FRAC_PI_4),
            ],
        ),
    }
}

/// Gives every drone its picture, and a barrel if it has a gun.
///
/// Presentation, like the tank's: the simulation has to be able to run a firefight
/// with no renderer attached.
pub fn attach_drone_sprites(
    mut commands: Commands,
    drones: Query<(Entity, &Drone, Has<Weapon>), Without<Visibility>>,
) {
    for (entity, drone, armed) in &drones {
        let (color, bars) = shape(drone.kind);
        commands
            .entity(entity)
            .insert(Visibility::default())
            .with_children(|parts| {
                parts
                    .spawn((DroneArt, Transform::default(), Visibility::default()))
                    .with_children(|art| {
                        for (size, at, tilt) in bars {
                            art.spawn((
                                Sprite::from_color(color, size),
                                Transform::from_xyz(at.x, at.y, 0.0)
                                    .with_rotation(Quat::from_rotation_z(tilt)),
                            ));
                        }
                    });
                if armed {
                    parts.spawn(crate::turret::barrel_for(DRONE_MUZZLE));
                }
            });
    }
}

/// Turns every drone's picture to face the way it is going.
pub fn sync_drone_art(
    drones: Query<&Velocity, With<Drone>>,
    mut art: Query<(&ChildOf, &mut Transform), With<DroneArt>>,
) {
    for (parent, mut transform) in &mut art {
        if let Ok(velocity) = drones.get(parent.parent())
            && velocity.0 != Vec2::ZERO
        {
            transform.rotation = Quat::from_rotation_z(velocity.to_angle());
        }
    }
}
