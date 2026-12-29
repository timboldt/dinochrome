//! The player's tank: spawning, input sampling, and movement.
//!
//! The split here is the one the whole project follows: input sampling runs in
//! `Update` (once per rendered frame, because that is when the OS gives us key
//! state), and writes a *command* onto the tank. Movement runs in `FixedUpdate`
//! and reads only that command, so the simulation advances identically no matter
//! what the frame rate is. No simulation system reads `Time::delta`.

use bevy::prelude::*;
use dinochrome_core::blast::BlastParams;
use dinochrome_core::{FIXED_DT, collision, fuel, health, hull, turret, weapon};

use crate::blast;
use crate::drone::Drone;
use crate::factory::{self, Factory, FactoryArmor};
use crate::maze::{Maze, MazeConfig, NavGrid};
use crate::mine::Mine;
use crate::palette;
use crate::run::Run;
use crate::state::Ending;
use crate::touch::Thumbs;
use crate::turret::{AimCommand, MUZZLE_OFFSET, Traverse, TurnCommand, Turret};
use crate::weapon::{Faction, FireCommand, Health, LaunchCommand, Muzzle, Rockets, Weapon};

/// Marks the player-controlled tank.
#[derive(Component, Debug, Default)]
pub struct Tank;

/// Current world-space velocity, in pixels per second.
#[derive(Component, Debug, Default, Deref, DerefMut)]
pub struct Velocity(pub Vec2);

/// The drive direction the player is asking for, magnitude 0..=1.
#[derive(Component, Debug, Default, Deref, DerefMut)]
pub struct DriveCommand(pub Vec2);

/// Which way the tank's front faces.
///
/// It follows the driving and never holds it up: the hull goes where it is told at
/// once, and turns to match on the way.
///
/// In radians counter-clockwise from +X, like a turret's.
#[derive(Component, Debug, Default, Deref, DerefMut)]
pub struct Heading(pub f32);

/// What the tank has left to drive on. Drones never run out.
#[derive(Component, Debug, Default, Deref, DerefMut)]
pub struct Fuel(pub fuel::Fuel);

/// Hull tuning for this entity.
#[derive(Component, Debug, Default, Deref, DerefMut)]
pub struct Hull(pub hull::HullParams);

/// Radius of this entity's circular collider against the maze grid, in pixels.
#[derive(Component, Debug, Default, Deref, DerefMut)]
pub struct GridCollider(pub f32);

/// Radius of the tank's collider, in pixels.
///
/// Corridors are one 64 px cell wide, so this leaves 12 px of clearance on each
/// side of a corridor. Tight enough that driving is a thing you have to do, loose
/// enough that the corner rounding in `collision::slide` can save you.
const TANK_RADIUS: f32 = 20.0;

/// Size of each of the tracks drawn along the tank's sides, in pixels.
const TRACK_SIZE: Vec2 = Vec2::new(32.0, 6.0);

/// The tank's hit points.
///
/// Drone shells do between eight and twelve, so this is somewhere around ten hits
/// — enough that one wandering drone getting a lucky shot in is a setback rather
/// than a run ended, and few enough that driving into a room with four of them in
/// it is a decision.
const TANK_HEALTH: i32 = 100;

/// How many times faster than the rest of the game this tank is. More than 1 on the easier
/// settings.
#[derive(Component, Debug, Clone, Copy, Deref)]
pub struct Pace(pub f32);

/// Creates the tank on the maze's spawn cell.
pub fn spawn_tank(mut commands: Commands, maze: Res<Maze>, config: Res<MazeConfig>) {
    let at = maze.grid.cell_center(maze.spawn);
    put_tank(&mut commands, at, config.difficulty.tank_pace());
}

/// How far from every drone and factory the next tank tries to start, in pixels.
/// Further than a drone can see.
const SAFE_DISTANCE: f32 = 480.0;

/// What the next tank should keep away from.
type Threat = Or<(With<Drone>, With<Mine>, With<Factory>)>;

/// Creates the next tank, when one is due, somewhere it has a chance.
///
/// That is as near to where the first one started as is clear of trouble, or the
/// quietest spot in the maze if nowhere is.
pub fn respawn_tank(
    mut commands: Commands,
    mut ending: ResMut<Ending>,
    maze: Res<Maze>,
    nav: Res<NavGrid>,
    config: Res<MazeConfig>,
    threats: Query<&Transform, Threat>,
) {
    if !ending.take_respawn() {
        return;
    }
    let start = maze.grid.cell_center(maze.spawn);
    let quiet = |at: Vec2| {
        threats
            .iter()
            .map(|threat| threat.translation.truncate().distance(at))
            .fold(SAFE_DISTANCE, f32::min)
    };
    // The quietest first, and of those the nearest to the start. Everywhere clear of
    // trouble counts as equally quiet.
    let at = nav
        .open()
        .map(|cell| nav.cell_center(cell))
        .max_by(|a, b| {
            let nearer = b.distance(start).total_cmp(&a.distance(start));
            quiet(*a).total_cmp(&quiet(*b)).then(nearer)
        })
        .unwrap_or(start);
    put_tank(&mut commands, at, config.difficulty.tank_pace());
}

/// Creates a tank, fully armored, fuelled and loaded.
fn put_tank(commands: &mut Commands, at: Vec2, pace: f32) {
    commands.spawn((
        Tank,
        Faction::Player,
        Health(health::Health::new(TANK_HEALTH)),
        Fuel::default(),
        Velocity::default(),
        DriveCommand::default(),
        (Hull(hull::HullParams::TANK.at_pace(pace)), Pace(pace)),
        GridCollider(TANK_RADIUS),
        // The turret starts pointing where the hull does, which is +X because
        // nothing has told it otherwise yet.
        Heading::default(),
        (
            Turret::default(),
            Traverse(turret::TurretParams::TANK.at_pace(pace)),
            AimCommand::default(),
            TurnCommand::default(),
        ),
        Weapon(weapon::Weapon::new(
            weapon::WeaponParams::TANK.at_pace(pace),
        )),
        Muzzle(MUZZLE_OFFSET),
        (
            FireCommand::default(),
            Rockets(weapon::ROCKETS),
            LaunchCommand::default(),
        ),
        Transform::from_xyz(at.x, at.y, 0.0),
    ));
}

/// Burns fuel, more of it the faster the tank is going, and destroys the tank when it
/// runs dry. A tank lasts as long by the player's clock on the easier settings as on normal.
pub fn burn_fuel(mut tanks: Query<(&Velocity, &Hull, &Pace, &mut Fuel, &mut Health), With<Tank>>) {
    for (velocity, hull, pace, mut fuel, mut health) in &mut tanks {
        let throttle = velocity.length() / hull.max_speed;
        fuel.burn(throttle, FIXED_DT * pace.0);
        if fuel.is_empty() && !health.is_dead() {
            info!("out of fuel");
            let left = health.current();
            health.damage(left);
        }
    }
}

/// Blows the tank up when it is destroyed, which costs one of the player's tanks.
///
/// The tank is despawned here rather than left as a wreck, so that nothing keeps
/// shooting at a corpse and no system has to learn the difference between a live
/// tank and a dead one. [`state::conclude`](crate::state::conclude) decides what
/// happens then.
pub fn lose_the_tank_when_it_dies(
    mut commands: Commands,
    tanks: Query<(Entity, &Transform, &Health), With<Tank>>,
    mut run: ResMut<Run>,
    mut ending: ResMut<Ending>,
) {
    for (entity, transform, health) in &tanks {
        if health.is_dead() {
            run.tanks = run.tanks.saturating_sub(1);
            run.tally.tank_lost();
            info!("unit lost, {} left", run.tanks);
            let at = transform.translation.truncate();
            blast::set_off(&mut commands, BlastParams::TANK, at, None);
            commands.entity(entity).despawn();
            ending.lose();
        }
    }
}

/// Samples the keyboard and the left thumb into each tank's drive command.
///
/// WASD drives the hull; the arrow keys aim the turret, in `crate::turret`.
pub fn sample_drive_input(
    keys: Res<ButtonInput<KeyCode>>,
    thumbs: Res<Thumbs>,
    mut tanks: Query<&mut DriveCommand, With<Tank>>,
) {
    let mut raw = Vec2::ZERO;
    if keys.pressed(KeyCode::KeyW) {
        raw.y += 1.0;
    }
    if keys.pressed(KeyCode::KeyS) {
        raw.y -= 1.0;
    }
    if keys.pressed(KeyCode::KeyA) {
        raw.x -= 1.0;
    }
    if keys.pressed(KeyCode::KeyD) {
        raw.x += 1.0;
    }

    let drive = hull::clamp_drive(raw + thumbs.drive().unwrap_or(Vec2::ZERO));
    for mut command in &mut tanks {
        command.0 = drive;
    }
}

/// Clears every drive command, so a tank cannot coast on stale input.
///
/// Without this, pausing mid-throttle would leave the command set and the tank
/// would lurch forward the instant the game resumes.
pub fn clear_drive_input(mut tanks: Query<&mut DriveCommand>) {
    for mut command in &mut tanks {
        command.0 = Vec2::ZERO;
    }
}

/// Everything [`move_hulls`] drives. Only the tank has a [`Heading`].
type Hulls<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Transform,
        &'static mut Velocity,
        &'static DriveCommand,
        &'static Hull,
        &'static GridCollider,
        Option<&'static mut Heading>,
    ),
    Without<Factory>,
>;

/// Advances every driven hull by one simulation tick.
///
/// The tank and every drone go through this, and nothing here knows which is
/// which: a drone differs from the tank in what writes its [`DriveCommand`] and in
/// the numbers in its [`Hull`], not in how it moves. That is what keeps there from
/// being two collision implementations to keep in step.
///
/// Factories are buildings the maze grid knows nothing about, so they come in
/// separately — the `Without<Factory>` is what proves to Bevy that this
/// `&mut Transform` and the factories' `&Transform` can never be the same entity.
pub fn move_hulls(
    maze: Res<Maze>,
    factories: Query<(&Transform, &FactoryArmor), With<Factory>>,
    mut hulls: Hulls,
) {
    let buildings = factory::footprints(&factories);
    for (mut transform, mut velocity, command, params, collider, heading) in &mut hulls {
        velocity.0 = hull::step_velocity(velocity.0, command.0, params.0, FIXED_DT);

        let from = transform.translation.truncate();
        let moved = collision::slide_around(
            &maze.grid,
            from,
            collider.0,
            velocity.0 * FIXED_DT,
            &buildings,
        );
        transform.translation.x = moved.position.x;
        transform.translation.y = moved.position.y;

        // A blocked axis has to stop dead. Left alone, the hull would keep
        // accelerating into the wall it is already flush against and then launch
        // the moment the player steered away from it.
        if moved.blocked.x {
            velocity.x = 0.0;
        }
        if moved.blocked.y {
            velocity.y = 0.0;
        }

        if let Some(mut heading) = heading {
            // Sliding along a wall, the hull faces along the wall. Pushed straight
            // at one it has no travel to face, so it faces what it is pushing at.
            let sliding = Vec2::select(moved.blocked, Vec2::ZERO, command.0);
            let travel = if sliding == Vec2::ZERO {
                command.0
            } else {
                sliding
            };
            heading.0 = hull::step_heading(heading.0, travel, FIXED_DT);
        }
    }
}

/// Marks the parts of the tank's picture that turn with its hull.
#[derive(Component)]
pub struct HullArt;

/// Gives every tank its picture: a hull with a front, and a barrel.
///
/// This lives in the presentation layer rather than in [`spawn_tank`] so the
/// simulation can be stepped headlessly, with no renderer and no image assets.
///
/// The hull is a child so that it can turn without turning the tank entity, whose
/// barrel shows a bearing of its own. The parts all fit inside the tank's round
/// collider, give or take a pixel, so what you see is still what collides.
pub fn attach_tank_sprite(
    mut commands: Commands,
    tanks: Query<Entity, (With<Tank>, Without<Visibility>)>,
) {
    let part = |color, size: Vec2, at: Vec2| {
        (
            Sprite::from_color(color, size),
            Transform::from_xyz(at.x, at.y, 0.0),
        )
    };
    for entity in &tanks {
        commands.entity(entity).insert((
            Visibility::default(),
            children![
                (
                    HullArt,
                    Transform::default(),
                    Visibility::default(),
                    children![
                        part(palette::TANK, Vec2::new(28.0, 16.0), Vec2::ZERO),
                        part(palette::TANK_TRACK, TRACK_SIZE, Vec2::new(0.0, 11.0)),
                        part(palette::TANK_TRACK, TRACK_SIZE, Vec2::new(0.0, -11.0)),
                        part(
                            palette::TANK_NOSE,
                            Vec2::new(5.0, 16.0),
                            Vec2::new(16.0, 0.0)
                        ),
                    ],
                ),
                crate::turret::barrel(),
            ],
        ));
    }
}

/// Turns the tank's picture to face the way its hull does.
pub fn sync_hull_art(
    tanks: Query<&Heading>,
    mut art: Query<(&ChildOf, &mut Transform), With<HullArt>>,
) {
    for (parent, mut transform) in &mut art {
        if let Ok(heading) = tanks.get(parent.parent()) {
            transform.rotation = Quat::from_rotation_z(heading.0);
        }
    }
}
