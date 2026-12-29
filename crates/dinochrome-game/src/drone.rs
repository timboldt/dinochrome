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
//! All kinds pick a *cell* to head for and then drive at a point in it, and they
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

use std::f32::consts::{FRAC_PI_3, FRAC_PI_4, TAU};

use bevy::math::IVec2;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use dinochrome_core::drone::Pursuit;
use dinochrome_core::fuel::BOSS_DRONE_REFILL;
use dinochrome_core::grid::ORTHOGONAL;
use dinochrome_core::{
    Aabb, CELL_SIZE, DroneKind, FIXED_DT, Grid, collision, drone, health, hull, los, path,
    turret as core_turret, weapon,
};

use crate::blast;
use crate::factory::{self, Factory, FactoryArmor};
use crate::gallery::Piece;
use crate::maze::{Maze, NavGrid, SimRandom};
use crate::mine;
use crate::palette;
use crate::player::{DriveCommand, Fuel, GridCollider, Hull, Tank, Velocity};
use crate::run::Run;
use crate::turret::{AimCommand, Traverse, Turret};
use crate::weapon::{Faction, FireCommand, Health, Muzzle, Weapon};

/// Marks a drone, and says which kind it is.
#[derive(Component, Debug)]
pub struct Drone {
    /// Which of them this is. Everything else about it follows from this.
    pub kind: DroneKind,
}

/// Marks a drone with a twist, as they are on the second lap. What the twist is depends on
/// the kind: see [`DroneKind::twist_level`].
#[derive(Component, Debug)]
pub struct Twisted;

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

/// What a drone that was built in a group goes by, so that the group stays together.
/// See [`drone::group_roll`].
#[derive(Component, Debug)]
pub struct Swarm {
    /// The same for the whole group.
    group: u64,
    /// How many times it has chosen where to go.
    step: u32,
    /// How much of its speed it is using, until it next chooses.
    pace: f32,
}

impl Swarm {
    /// Which swarm it belongs to.
    pub fn group(&self) -> u64 {
        self.group
    }
}

/// What is left of a swarm with a twist, coming round the side of the player.
#[derive(Component, Debug)]
pub struct Flanker {
    /// Its way round.
    way: drone::Flank,
    /// Seconds left to get round. It attacks once they are up, or it is there.
    left: f32,
}

/// Seconds between a flanker's route recomputes.
const FLANKER_REPATH: f32 = 0.4;

/// A shield on the front of a drone, and which way that is, in radians.
///
/// It turns slowly, toward the player or else the way the drone is going.
#[derive(Component, Debug, Default, Deref, DerefMut)]
pub struct Shield(pub f32);

/// Turns every shield toward the player, if its drone can see them.
pub fn turn_shields(
    maze: Res<Maze>,
    tanks: Query<&Transform, With<Tank>>,
    mut shields: Query<(&Drone, &Transform, &DriveCommand, &mut Shield), Without<Tank>>,
) {
    let quarry = tanks.iter().next().map(|at| at.translation.truncate());
    for (drone, transform, drive, mut shield) in &mut shields {
        let at = transform.translation.truncate();
        let sight = drone.kind.params().sight;
        let toward = quarry
            .filter(|quarry| los::visible(&maze.grid, at, *quarry, sight))
            .map_or(drive.0, |quarry| quarry - at);
        if toward != Vec2::ZERO {
            shield.0 = drone::turn_shield(shield.0, toward.to_angle(), FIXED_DT);
        }
    }
}

/// Which way an assassin with a twist is sidestepping.
#[derive(Component, Debug)]
pub struct Sidestep {
    /// 1 for its left and -1 for its right.
    side: f32,
    /// Seconds until it goes the other way.
    left: f32,
}

impl Default for Sidestep {
    fn default() -> Self {
        Self {
            side: 1.0,
            left: drone::SIDESTEP,
        }
    }
}

impl Sidestep {
    /// Where to drive, given the way to the player and what there is room for.
    fn drive(&mut self, toward: Vec2, has_room: impl Fn(Vec2) -> bool) -> Vec2 {
        self.left -= FIXED_DT;
        if self.left <= 0.0 {
            self.side = -self.side;
            self.left = drone::SIDESTEP;
        }
        // With a wall on that side it goes the other way, and with walls on both only
        // backward and forward.
        for side in [self.side, -self.side, 0.0] {
            let way = drone::stand_off(toward, side);
            if has_room(way) {
                if side != 0.0 && side != self.side {
                    self.side = side;
                    self.left = drone::SIDESTEP;
                }
                return way;
            }
        }
        Vec2::ZERO
    }
}

/// What a warden is guarding, and how.
#[derive(Component, Debug)]
pub struct Guard {
    /// The middle of what it guards.
    post: Vec2,
    /// If it comes out to mark the player, rather than keeping to its ring.
    pub marker: Option<drone::Marker>,
}

/// How near a warden must be to where it is going before it slows down, in pixels.
const SETTLE: f32 = 12.0;

/// Creates a warden of the boss at `post`, in the place and cell given. It comes out to
/// mark the player if `marks`, and keeps to its ring if not.
pub fn spawn_warden(
    commands: &mut Commands,
    (at, cell): (Vec2, IVec2),
    boss: Entity,
    post: Vec2,
    marks: bool,
) {
    let warden = spawn(commands, DroneKind::Warden, at, cell, boss, 0);
    if marks {
        commands.entity(warden).insert((
            Hull(drone::MARKER_HULL),
            Health(health::Health::new(drone::MARKER_HEALTH)),
        ));
    }
    let marker = marks.then(drone::Marker::default);
    commands.entity(warden).insert(Guard { post, marker });
}

/// How far ahead a drone that weaves looks out for walls, in pixels.
const WEAVE_ROOM: f32 = 20.0;

/// How much narrower a drone that is already charging counts itself, in pixels, so that
/// brushing against a wall does not make it think its way is blocked.
const CHARGE_SLACK: f32 = 2.0;

/// How long a drone that weaves has been driving at the tank, in seconds.
#[derive(Component, Debug, Default)]
pub struct Charge(f32);

/// How far a drone's muzzle sticks out past its collider, in pixels.
const MUZZLE_LENGTH: f32 = 6.0;

/// The least of its speed a member of a swarm dawdles along at.
const SLOWEST_PACE: f32 = 0.55;

/// How far from the middle of its swarm a member can be before it minds, in pixels.
const LOOSE: f32 = 40.0;

/// How far a member can be from the leader of its swarm before it has lost it, in
/// pixels.
const STRAYED: f32 = 112.0;

/// How far from the middle of a doorway a group starts, in pixels.
const GROUP_SPREAD: f32 = 7.0;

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

/// The same for a member of a swarm, in pixels.
///
/// Narrow enough that it is never over the edge of the cell when it arrives, which
/// would make it lose its place and part from the others.
const SWARM_LANE_WIDTH: f32 = CELL_SIZE / 2.0 - ARRIVED - 1.0;

/// The chance of a drone changing lane at each cell, when it is not turning.
const LANE_CHANGE: f32 = 0.25;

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
            GridCollider(params.radius),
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
            Muzzle(params.radius + MUZZLE_LENGTH),
            FireCommand::default(),
            Sighted::default(),
        ));
    }
    if params.weave > 0.0 {
        drone.insert(Charge::default());
    }
    if kind == DroneKind::Sapper {
        drone.insert(mine::Layer::default());
    }
    if params.pursuit == Pursuit::Path {
        drone.insert(Plan {
            route: Vec::new(),
            countdown: drone::repath_phase(params.repath, serial),
        });
    }
    drone.id()
}

/// Where a factory puts a new drone.
#[derive(Clone, Copy, Debug)]
pub struct Doorway {
    /// The middle of the cell.
    pub at: Vec2,
    /// The cell.
    pub cell: IVec2,
    /// The way out from the factory.
    pub out: Vec2,
    /// How far past the middle of the cell the building comes. Negative if it stops
    /// short of it, as it always does.
    pub inside: f32,
}

/// Gives a drone its kind's twist.
pub fn twist(commands: &mut Commands, drone: Entity, kind: DroneKind) {
    let mut drone = commands.entity(drone);
    drone.insert((Twisted, Hull(kind.hull(true))));
    match kind {
        DroneKind::Bulwark => {
            drone.insert(Shield::default());
        }
        DroneKind::Sapper => {
            drone.insert(mine::Layer::sparing());
        }
        DroneKind::Assassin => {
            drone.insert(Sidestep::default());
        }
        _ => {}
    }
    if let Some(gun) = kind.weapon(true) {
        drone.insert(Weapon(weapon::Weapon::new(gun)));
    }
}

/// Creates as many drones of `kind` as a factory builds at once, in one of its doorways.
///
/// `group` is any number that differs from one group to the next. On a `level` where this
/// kind has a twist, they all have it.
pub fn spawn_group(
    commands: &mut Commands,
    kind: DroneKind,
    door: Doorway,
    factory: Entity,
    (serial, level): (u32, u32),
    group: u64,
) {
    let params = kind.params();
    // A wide drone starts a little further out, so as not to be inside the building.
    let at = door.at + door.out * (door.inside + params.radius).max(0.0);
    let cell = door.cell;
    if params.group == 1 {
        let drone = spawn(commands, kind, at, cell, factory, serial);
        if kind.is_twisted(level) {
            twist(commands, drone, kind);
        }
        return;
    }
    for index in 0..params.group {
        let bearing = Vec2::from_angle(TAU * index as f32 / params.group as f32);
        let at = at + bearing * GROUP_SPREAD;
        let member = spawn(commands, kind, at, cell, factory, serial);
        commands.entity(member).insert(Swarm {
            group,
            step: 0,
            pace: 1.0,
        });
        if kind.is_twisted(level) {
            twist(commands, member, kind);
        }
    }
}

/// Where a swarm is, and where it is going.
#[derive(Default)]
struct Whereabouts {
    /// The sum of its members' positions, and how many there are.
    sum: Vec2,
    count: f32,
    /// The member that has got furthest along: its choices so far, where it is, and
    /// the cells it is heading for and came from.
    step: u32,
    leader: Vec2,
    cell: IVec2,
    previous: Option<IVec2>,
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
        Option<&'static mut Swarm>,
        Option<&'static mut Charge>,
        Option<&'static mut Guard>,
        Has<Twisted>,
        Option<&'static mut Flanker>,
        Option<&'static mut Sidestep>,
        &'static mut DriveCommand,
    ),
    Without<Tank>,
>;

/// Points every drone where it wants to go.
///
/// One system for every kind, because the differences between them are
/// [`Pursuit`] and a few numbers. Splitting it per kind would mean
/// many copies of the waypoint bookkeeping, which is the part with the edge cases
/// in it.
pub fn steer_drones(
    maze: Res<Maze>,
    nav: Res<NavGrid>,
    mut rng: ResMut<SimRandom>,
    tanks: Query<&Transform, With<Tank>>,
    factories: Query<(&Transform, &FactoryArmor), With<Factory>>,
    mut drones: Steerable,
) {
    let buildings = factory::footprints(&factories);
    // `None` once the tank is destroyed. Drones carry on wandering rather than
    // freezing, because the game-over screen is drawn over a field that is still
    // moving.
    let quarry = tanks.iter().next().map(|at| at.translation.truncate());
    let quarry_cell = quarry.map(|at| nav.open_cell_at(at));

    let mut swarms: HashMap<u64, Whereabouts> = HashMap::default();
    for (_, transform, waypoint, _, swarm, ..) in &drones {
        if let Some(swarm) = swarm {
            let at = transform.translation.truncate();
            let whole = swarms.entry(swarm.group).or_default();
            whole.sum += at;
            whole.count += 1.0;
            if whole.count == 1.0 || swarm.step > whole.step {
                whole.step = swarm.step;
                whole.leader = at;
                whole.cell = waypoint.cell;
                whole.previous = waypoint.previous;
            }
        }
    }

    for (
        drone,
        transform,
        mut waypoint,
        plan,
        mut swarm,
        charge,
        guard,
        twisted,
        flanker,
        sidestep,
        mut drive,
    ) in &mut drones
    {
        let params = drone.kind.params();
        let at = transform.translation.truncate();
        if params.pursuit == Pursuit::Guard {
            // With nobody to guard against, it stays where it is.
            drive.0 = match (guard, quarry) {
                (Some(mut guard), Some(quarry)) => {
                    let (from, threat) = (at - guard.post, quarry - guard.post);
                    let station = match &mut guard.marker {
                        Some(marker) => marker.target(from, threat, FIXED_DT),
                        None => drone::guard_station(from, threat, drone::GUARD_RING, 0.0),
                    };
                    hull::clamp_drive((station - from) / SETTLE)
                }
                _ => Vec2::ZERO,
            };
            continue;
        }
        // Once it sees the player, one that keeps its distance has no use for a route.
        if let (Some(mut sidestep), Some(quarry)) = (sidestep, quarry)
            && los::visible(&maze.grid, at, quarry, params.sight)
        {
            drive.0 = sidestep.drive(quarry - at, |way| {
                let to = at + way.normalize_or_zero() * WEAVE_ROOM;
                collision::is_clear_run(&maze.grid, &buildings, at, params.radius, to)
            });
            continue;
        }
        let cell = nav.open_cell_at(at);
        let mut plan = plan;
        let flanking = flanker.is_some();
        // The next point on its way round, until it is ready to attack.
        let mut detour = None;
        // Where it is going, if it is going anywhere in particular.
        let mut goal = quarry_cell;
        if let (Some(mut flanker), Some(quarry)) = (flanker, quarry)
            && flanker.left > 0.0
        {
            flanker.left -= FIXED_DT;
            if let Some(next) = flanker.way.next(at - quarry) {
                // Inside the outer wall, wherever the player is.
                let edge = Vec2::splat(CELL_SIZE * 1.5);
                let next = (quarry + next).clamp(edge, nav.world_size() - edge);
                goal = Some(nav.open_cell_at(next));
                detour = Some(next);
            } else {
                flanker.left = 0.0;
            }
        }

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
                plan.countdown = if flanking {
                    FLANKER_REPATH
                } else {
                    params.repath
                };
                plan.route.clear();
                if let Some(goal) = goal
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
        if at.distance(lane_point(&nav, &buildings, &waypoint, params.radius)) <= ARRIVED {
            let from = waypoint.cell;
            let mut came_from = waypoint.previous;
            let mut rejoin = None;
            // A swarm agrees on which way to go. How each of them gets there, down
            // which lane and how fast, is its own affair.
            let roll = match swarm.as_deref_mut() {
                Some(swarm) => {
                    // One that has lost the others goes after whichever is furthest
                    // along, and falls in with it again on reaching its cell.
                    let whole = &swarms[&swarm.group];
                    if from == whole.cell {
                        swarm.step = whole.step;
                        came_from = whole.previous;
                    } else if at.distance(whole.leader) > STRAYED {
                        rejoin = path::find_path(&nav, from, whole.cell)
                            .and_then(|route| route.cells.get(1).copied());
                    }
                    if rejoin.is_none() {
                        swarm.step += 1;
                    }
                    swarm.pace = rng.range(SLOWEST_PACE, 1.0);
                    drone::group_roll(swarm.group, swarm.step)
                }
                None => rng.unit(),
            };

            let planned = plan
                .as_deref_mut()
                .and_then(|plan| next_planned(&mut plan.route, from));
            let chosen = match params.pursuit {
                _ if flanking => {
                    planned.or_else(|| greedy_or_wander(&nav, from, goal, came_from, roll))
                }
                Pursuit::Wander if twisted && quarry_cell.is_some() => quarry_cell
                    .and_then(|goal| drone::drawn_step(&nav, from, goal, came_from, roll)),
                Pursuit::Wander | Pursuit::Guard => drone::wander_step(&nav, from, came_from, roll),
                Pursuit::Greedy => greedy_or_wander(&nav, from, quarry_cell, came_from, roll),
                // A route that has run out, or one computed before the drone got
                // shoved somewhere else, falls back on greed rather than on
                // standing still. An assassin with a stale plan is still an
                // assassin.
                Pursuit::Path => {
                    planned.or_else(|| greedy_or_wander(&nav, from, quarry_cell, came_from, roll))
                }
            };

            if let Some(next) = rejoin.or(chosen) {
                let turning = came_from.is_none_or(|before| next - from != from - before);
                if turning || rng.chance(LANE_CHANGE) {
                    let width = if swarm.is_some() {
                        SWARM_LANE_WIDTH
                    } else {
                        LANE_WIDTH
                    };
                    waypoint.lane = Vec2::new(rng.range(-width, width), rng.range(-width, width));
                }
                waypoint.previous = Some(from);
                waypoint.cell = next;
            }
        }

        // Close enough to go for the tank, with room to get there?
        let slack = match &charge {
            Some(charge) if charge.0 > 0.0 => CHARGE_SLACK,
            _ => 0.0,
        };
        let width = params.radius - slack;
        let reach = if flanking {
            drone::FLANK_LUNGE
        } else {
            drone.kind.lunge(twisted)
        };
        let is_clear = |to: Vec2| collision::is_clear_run(&maze.grid, &buildings, at, width, to);
        // One going round does not attack yet, however near the player it passes. With
        // room to, it steers straight for the next point on its way.
        let lunge = match detour {
            Some(next) => Some(next).filter(|next| is_clear(*next)),
            None => quarry.filter(|quarry| at.distance(*quarry) <= reach && is_clear(*quarry)),
        };

        // Otherwise drive along the lane to the next cell. `normalize_or_zero`
        // rather than an unchecked normalize because a drone sitting exactly on
        // the centre of its own waypoint has no direction to go in, and asking for
        // one would produce a NaN that would spread into its position.
        let lane = lane_point(&nav, &buildings, &waypoint, params.radius);
        let toward = lunge.unwrap_or(lane) - at;
        let mut throttle = if lunge.is_some() { 1.0 } else { params.cruise };
        if let Some(swarm) = swarm {
            let whole = &swarms[&swarm.group];
            let inward = whole.sum / whole.count - at;
            // They all take the same route, so one that has strayed is either behind
            // and hurries, or in front and waits.
            throttle *= if inward.length() <= LOOSE {
                swarm.pace
            } else if inward.dot(toward) > 0.0 {
                1.0
            } else {
                SLOWEST_PACE
            };
        }
        let mut heading = toward.normalize_or_zero();
        if let Some(mut charge) = charge {
            if lunge.is_some() {
                // Which side it swings to first depends on its lane, so there is no
                // telling.
                let swing = params.weave.copysign(waypoint.lane.x);
                let ahead = heading;
                let weave = |time: f32| drone::weave(ahead, swing, time, toward.length());
                let has_room = |way: Vec2| {
                    let to = at + way * WEAVE_ROOM;
                    collision::is_clear_run(&maze.grid, &buildings, at, width, to)
                };
                // About to swing into a wall, it swings the other way. With walls on
                // both sides, it goes straight.
                let other_way = charge.0 + drone::WEAVE_PERIOD / 2.0;
                if has_room(weave(charge.0)) {
                    heading = weave(charge.0);
                } else if has_room(weave(other_way)) {
                    charge.0 = other_way;
                    heading = weave(other_way);
                }
                charge.0 += FIXED_DT;
            } else {
                charge.0 = 0.0;
            }
        }
        drive.0 = hull::clamp_drive(heading * throttle);
    }
}

/// The point a drone is driving at: its lane in the cell it is headed for, or the
/// middle of that cell if there is a factory in the way of the lane.
fn lane_point(nav: &NavGrid, buildings: &[Aabb], waypoint: &Waypoint, radius: f32) -> Vec2 {
    let middle = nav.cell_center(waypoint.cell);
    let point = middle + waypoint.lane;
    let fits = |building: &Aabb| building.nearest(point).distance(point) > radius;
    if buildings.iter().all(fits) {
        point
    } else {
        middle
    }
}

/// The members of every swarm with a twist.
type Swarms<'w, 's> =
    Query<'w, 's, (Entity, &'static Swarm, &'static Transform, &'static Health), With<Twisted>>;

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

/// Sends whatever is left of a swarm round the sides of the player, and every other swarm
/// near where it was hit as well, on levels where they stir each other up.
fn scatter(
    commands: &mut Commands,
    (group, hit_at): (u64, Vec2),
    level: u32,
    quarry: Vec2,
    swarms: &Swarms,
) {
    let place = |at: &Transform| at.translation.truncate();
    let reach = drone::stirs_up(level);
    let mut angry = vec![group];
    for (_, swarm, at, _) in swarms {
        let near = reach.is_some_and(|reach| place(at).distance(hit_at) <= reach);
        if near && !angry.contains(&swarm.group) {
            angry.push(swarm.group);
        }
    }
    for group in angry {
        let left: Vec<(Entity, Vec2)> = swarms
            .iter()
            .filter(|(_, swarm, _, health)| swarm.group == group && !health.is_dead())
            .map(|(entity, _, at, _)| (entity, place(at) - quarry))
            .collect();
        let middle = left.iter().map(|(_, from)| *from).sum::<Vec2>() / left.len().max(1) as f32;
        for (entity, from) in left {
            commands.entity(entity).remove::<Swarm>().insert((
                Flanker {
                    way: drone::Flank::new(from, middle),
                    left: drone::FLANK_TIME,
                },
                Hull(drone::angry_hull(level)),
                Plan::default(),
            ));
        }
    }
}

/// Blows up the drones that have been destroyed, which earns points, and some fuel
/// on the boss's level.
///
/// Not for one that the tank ran into: that is no way to win.
pub fn destroy_dead_drones(
    mut commands: Commands,
    maze: Res<Maze>,
    drones: Query<(Entity, &Drone, &Transform, &Health, Has<blast::Rammed>)>,
    swarms: Swarms,
    mut tanks: Query<(Entity, &mut Fuel, &Transform), With<Tank>>,
    mut run: ResMut<Run>,
) {
    for (entity, drone, transform, health, rammed) in &drones {
        if health.is_dead() {
            if !rammed {
                run.tally.drone(drone.kind.points());
            }
            let mut spared = None;
            for (tank, mut fuel, tank_at) in &mut tanks {
                if let Ok((_, swarm, at, _)) = swarms.get(entity) {
                    let quarry = tank_at.translation.truncate();
                    let hit = (swarm.group, at.translation.truncate());
                    scatter(&mut commands, hit, run.level, quarry, &swarms);
                }
                if rammed {
                    spared = Some(tank);
                } else if maze.boss {
                    fuel.refill(BOSS_DRONE_REFILL);
                }
            }
            let at = transform.translation.truncate();
            blast::set_off(&mut commands, drone.kind.params().blast, at, spared);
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
        DroneKind::Drifter => (
            palette::DRONE_DRIFTER,
            vec![bar(19.0, 19.0, 0.0, 0.0, FRAC_PI_4)],
        ),
        // A small cross.
        DroneKind::Swarmer => (
            palette::DRONE_SWARMER,
            vec![bar(16.0, 5.0, 0.0, 0.0, 0.0), bar(5.0, 16.0, 0.0, 0.0, 0.0)],
        ),
        // A wedge, stepped down to a point.
        DroneKind::Lancer => (
            palette::DRONE_LANCER,
            vec![
                bar(9.0, 26.0, -8.0, 0.0, 0.0),
                bar(9.0, 17.0, 0.0, 0.0, 0.0),
                bar(9.0, 8.0, 8.0, 0.0, 0.0),
            ],
        ),
        // A crate with something in it.
        DroneKind::Powderkeg => (
            palette::DRONE_POWDERKEG,
            vec![
                bar(26.0, 5.0, 0.0, 10.5, 0.0),
                bar(26.0, 5.0, 0.0, -10.5, 0.0),
                bar(5.0, 26.0, 10.5, 0.0, 0.0),
                bar(5.0, 26.0, -10.5, 0.0, 0.0),
                bar(9.0, 9.0, 0.0, 0.0, FRAC_PI_4),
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
        // A great blunt lump, the biggest of them all.
        DroneKind::Bulwark => (
            palette::DRONE_BULWARK,
            vec![
                bar(40.0, 20.0, 0.0, 0.0, 0.0),
                bar(32.0, 32.0, 0.0, 0.0, 0.0),
                bar(20.0, 40.0, 0.0, 0.0, 0.0),
            ],
        ),
        // Two rails and a crossbar.
        DroneKind::Sapper => (
            palette::DRONE_SAPPER,
            vec![
                bar(26.0, 7.0, 0.0, 9.5, 0.0),
                bar(26.0, 7.0, 0.0, -9.5, 0.0),
                bar(10.0, 16.0, 0.0, 0.0, 0.0),
            ],
        ),
        // A great cog.
        DroneKind::Warden => (
            palette::DRONE_WARDEN,
            vec![
                bar(44.0, 13.0, 0.0, 0.0, 0.0),
                bar(44.0, 13.0, 0.0, 0.0, FRAC_PI_3),
                bar(44.0, 13.0, 0.0, 0.0, -FRAC_PI_3),
                bar(28.0, 28.0, 0.0, 0.0, 0.0),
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

/// The whole picture of a kind of drone, facing +X: every member of its group, and its
/// barrel if it has a gun.
pub fn pieces(kind: DroneKind) -> Vec<Piece> {
    /// Room between the members of a group, as a share of their size.
    const ROOM: f32 = 1.4;

    let params = kind.params();
    let (color, bars) = shape(kind);
    let mut pieces = Vec::new();
    for index in 0..params.group {
        let middle = if params.group == 1 {
            Vec2::ZERO
        } else {
            let bearing = TAU * index as f32 / params.group as f32;
            Vec2::from_angle(bearing) * params.radius * ROOM
        };
        pieces.extend(bars.iter().map(|&(size, at, tilt)| Piece {
            color,
            size,
            at: middle + at,
            tilt,
        }));
    }
    if params.weapon.is_some() {
        let length = params.radius + MUZZLE_LENGTH;
        pieces.push(Piece {
            color: palette::TURRET,
            size: Vec2::new(length, crate::turret::BARREL_WIDTH),
            at: Vec2::X * length / 2.0,
            tilt: 0.0,
        });
    }
    pieces
}

/// Both wardens side by side, the one that keeps to its ring on the left.
pub fn warden_pieces() -> Vec<Piece> {
    /// How much smaller than usual each is, to make room for the other.
    const SCALE: f32 = 0.55;
    /// How far each is from the middle, in pixels.
    const APART: f32 = 13.0;

    let (steel, bars) = shape(DroneKind::Warden);
    let mut pieces = Vec::new();
    for (color, x) in [(steel, -APART), (palette::DRONE_MARKER, APART)] {
        pieces.extend(bars.iter().map(|&(size, at, tilt)| Piece {
            color,
            size: size * SCALE,
            at: at * SCALE + Vec2::X * x,
            tilt,
        }));
    }
    pieces
}

/// Every drone that has no picture yet.
type Undrawn<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Drone,
        Has<Weapon>,
        Has<Twisted>,
        Has<Shield>,
        Option<&'static Guard>,
    ),
    Without<Visibility>,
>;

/// Gives every drone its picture, and a barrel if it has a gun.
///
/// Presentation, like the tank's: the simulation has to be able to run a firefight
/// with no renderer attached.
pub fn attach_drone_sprites(mut commands: Commands, drones: Undrawn) {
    for (entity, drone, armed, twisted, shielded, guard) in &drones {
        let (mut color, bars) = shape(drone.kind);
        if guard.is_some_and(|guard| guard.marker.is_some()) {
            color = palette::DRONE_MARKER;
        }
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
                        if twisted {
                            art.spawn((
                                TwistLight,
                                Sprite::from_color(palette::TWIST, Vec2::splat(TWIST_LIGHT)),
                                Transform::from_xyz(0.0, 0.0, 0.1)
                                    .with_rotation(Quat::from_rotation_z(FRAC_PI_4)),
                            ));
                        }
                    });
                if shielded {
                    parts
                        .spawn((ShieldArt, Transform::default(), Visibility::default()))
                        .with_child((
                            Sprite::from_color(palette::SHIELD, SHIELD_SIZE),
                            Transform::from_xyz(drone.kind.params().radius + 3.0, 0.0, 0.2),
                        ));
                }
                if armed {
                    parts.spawn(crate::turret::barrel_for(
                        drone.kind.params().radius + MUZZLE_LENGTH,
                    ));
                }
            });
    }
}

/// Marks the light that a drone with a twist has in the middle.
#[derive(Component)]
pub struct TwistLight;

/// Size of that light, in pixels.
const TWIST_LIGHT: f32 = 8.0;

/// How often a powderkeg throbs, in radians per second, and by how much of its size.
const THROB: (f32, f32) = (7.0, 0.12);

/// The bodies of drones, not counting the light that marks a twist.
type Bodies<'w, 's> = Query<'w, 's, &'static mut Sprite, Without<TwistLight>>;

/// Colours swarmers that have been stirred up, so that the player can tell.
pub fn show_anger(
    angry: Query<Entity, Added<Flanker>>,
    parts: Query<&Children>,
    mut bodies: Bodies,
) {
    for drone in &angry {
        for part in parts.iter_descendants(drone) {
            if let Ok(mut body) = bodies.get_mut(part) {
                body.color = palette::ANGRY;
            }
        }
    }
}

/// The picture of a shield, which turns by itself.
#[derive(Component)]
pub struct ShieldArt;

/// How thick and how wide a shield looks, in pixels.
const SHIELD_SIZE: Vec2 = Vec2::new(6.0, 36.0);

/// Turns every shield's picture to face the way the shield does.
pub fn sync_shield_art(
    shields: Query<&Shield>,
    mut art: Query<(&ChildOf, &mut Transform), With<ShieldArt>>,
) {
    for (parent, mut transform) in &mut art {
        if let Ok(shield) = shields.get(parent.parent()) {
            transform.rotation = Quat::from_rotation_z(shield.0);
        }
    }
}

/// Turns every drone's picture to face the way it is going, and makes powderkegs throb.
pub fn sync_drone_art(
    time: Res<Time>,
    drones: Query<(&Drone, &Velocity)>,
    mut art: Query<(&ChildOf, &mut Transform), With<DroneArt>>,
) {
    for (parent, mut transform) in &mut art {
        let Ok((drone, velocity)) = drones.get(parent.parent()) else {
            continue;
        };
        if velocity.0 != Vec2::ZERO {
            transform.rotation = Quat::from_rotation_z(velocity.to_angle());
        }
        if drone.kind == DroneKind::Powderkeg {
            let (rate, size) = THROB;
            let swell = (time.elapsed_secs_wrapped() * rate).sin() * size;
            transform.scale = Vec3::splat(1.0 + swell);
        }
    }
}
