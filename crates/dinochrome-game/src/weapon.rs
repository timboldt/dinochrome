//! The gun, the shells it fires, and what they do when they arrive.
//!
//! Shells do not slide. A shell's tick is a straight sweep that ends the first
//! time it touches anything, which [`collision::sweep`] solves for exactly, so
//! there is no speed at which one passes through a wall and no clamp on the
//! design to keep that true.
//!
//! The one thing a shell has to decide for itself is which of several things it
//! reached first. Walls come back as a fraction of the tick's travel and so does
//! every target it could have hit, so "first" is a comparison rather than a
//! special case.
//!
//! Factories are the odd one out: they have [`FactoryArmor`] rather than a
//! [`Health`], and a shell may hit a chip of it, the core, or nothing at all because
//! it flew through a hole. That too comes back as a fraction of the tick's travel.
//!
//! Finding those candidates is a linear scan over everything with a [`Health`], run
//! once per shell. With M3's drone caps that is at most a couple of dozen targets
//! against a handful of shells in the air, which is still nothing; the fix when it
//! stops being nothing is a broad phase over the grid the maze is already stored
//! in, not a change to any of the geometry here.
//!
//! # Whose shell is whose
//!
//! Every gun and every target carries a [`Faction`], and a shell inherits its
//! shooter's. A shell passes straight through anything on its own side, which is
//! what lets a drone fire past the others and down a
//! corridor with two others in it. Walls make no such distinction — every shell
//! stops on those.

use bevy::prelude::*;
use dinochrome_core::armor::Contact;
use dinochrome_core::blast::BlastParams;
use dinochrome_core::{FIXED_DT, collision, drone, health, los, path, weapon};

use crate::drone::Shield;

use crate::factory::{Factory, FactoryArmor, Healing};
use crate::maze::{Maze, NavGrid};
use crate::player::{GridCollider, Velocity};
use crate::touch::{Tappable, Taps, Thumbs};
use crate::turret::Turret;
use crate::{blast, palette, player};

/// Which side of the war something is on.
///
/// Guns, targets and shells all carry one. It decides exactly one thing — whether
/// a shell may hurt what it touches — and deliberately nothing else, so that
/// "hostile" stays a fact about a shell rather than a second place for behaviour
/// to live.
#[derive(Component, Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Faction {
    /// The player's tank and everything it fires.
    #[default]
    Player,
    /// Factories, drones, and everything the drones fire.
    Hostile,
}

/// How far this entity's muzzle is from its centre, in pixels.
///
/// Per entity rather than a constant, because a drone is a third of the tank's
/// size and a shell appearing a tank's barrel-length away from a small one would
/// look like it came from nowhere. Far enough out that a round is visibly leaving
/// the barrel; [`fire_weapons`] sweeps to it, so it can never put a shell through
/// a wall the shooter is nose-up against.
#[derive(Component, Debug, Deref, DerefMut)]
pub struct Muzzle(pub f32);

/// A gun, and how long until it can fire again.
#[derive(Component, Debug, Default, Deref, DerefMut)]
pub struct Weapon(pub weapon::Weapon);

/// Whether the trigger is being held.
#[derive(Component, Debug, Default, Deref, DerefMut)]
pub struct FireCommand(pub bool);

/// How much punishment an entity can still take.
///
/// Anything carrying this is a target: [`move_shells`] damages whatever it hits
/// that has one and is not on its own side. That is the tank and every drone.
/// Factories have [`FactoryArmor`] instead.
#[derive(Component, Debug, Deref, DerefMut)]
pub struct Health(pub health::Health);

/// A shell in flight.
#[derive(Component, Debug)]
pub struct Shell {
    /// Damage it does on impact.
    pub damage: i32,
    /// How much further it can travel before it fizzles out, in pixels.
    pub range_left: f32,
}

/// Marks a shell that is a missile, and says how fast it turns, in radians per second.
#[derive(Component, Debug)]
pub struct Homing(pub f32);

/// Marks a missile that aims at where the tank is going to be.
#[derive(Component, Debug)]
pub struct Leads;

/// Marks a missile that finds its own way through the maze.
#[derive(Component, Debug, Default)]
pub struct Tracker {
    /// Whether it has the tank in view and is pointing at it.
    locked: bool,
}

/// How much room a missile wants on either side of the way to its next point, in pixels.
const CLEARANCE: f32 = 9.0;

/// How many cells ahead a missile looks for a corner to cut.
const CELLS_AHEAD: usize = 4;

/// The next point on a missile's way through the maze to the tank.
fn way_to(nav: &NavGrid, maze: &Maze, at: Vec2, tank: Vec2) -> Option<Vec2> {
    let from = nav.open_cell_at(at);
    let route = path::find_path(nav, from, nav.open_cell_at(tank))?;
    let ahead = route.cells.iter().skip(1).take(CELLS_AHEAD).rev();
    ahead
        .map(|cell| nav.cell_center(*cell))
        .find(|to| collision::is_clear_run(&maze.grid, &[], at, CLEARANCE, *to))
        .or_else(|| Some(nav.cell_center(from)))
}

/// Marks a shell that is one of the player's missiles. It explodes wherever it ends up.
#[derive(Component, Debug)]
pub struct Rocket;

/// How many rockets a tank has left.
#[derive(Component, Debug, Deref, DerefMut)]
pub struct Rockets(pub u32);

/// Whether the player has asked for a rocket since the last tick.
#[derive(Component, Debug, Default, Deref, DerefMut)]
pub struct LaunchCommand(pub bool);

/// How far to one side a missile comes round, in radians. One without this comes straight.
#[derive(Component, Debug)]
pub struct Swing(pub f32);

/// How far ahead a missile that comes round the side looks for walls, in pixels.
const LOOK_AHEAD: f32 = 60.0;

/// How much room it wants on either side of the way from there to the tank, in pixels.
const ELBOW_ROOM: f32 = 24.0;

/// Whether a missile at `at` can come round the side by heading `round`, and still have a
/// clear way to the tank. It has not if the tank is in a doorway.
pub fn can_swing(maze: &Maze, at: Vec2, round: Vec2, tank: Vec2) -> bool {
    let ahead = at + round.clamp_length_max(LOOK_AHEAD);
    collision::is_clear_run(&maze.grid, &[], ahead, ELBOW_ROOM, tank)
}

/// How near the middle of one of those a shell must pass to shoot it down, in pixels.
///
/// As big as it looks, because hitting something on a curve is hard enough.
const SWING_TARGET: f32 = 12.0;

/// Creates one of the boss's missiles.
pub fn spawn_missile(
    commands: &mut Commands,
    gun: weapon::WeaponParams,
    at: Vec2,
    heading: Vec2,
    swing: f32,
    leads: bool,
) {
    let mut missile = commands.spawn((
        Shell {
            damage: gun.damage,
            range_left: gun.range,
        },
        Homing(gun.homing),
        Swing(swing),
        Faction::Hostile,
        Velocity(heading * gun.shell_speed),
        GridCollider(MISSILE_RADIUS),
        Transform::from_xyz(at.x, at.y, Z_SHELL),
    ));
    if leads {
        missile.insert(Leads);
    }
}

/// Radius of a missile's collider, in pixels. Barely bigger than a shell's, so that
/// shooting one down takes aim.
pub const MISSILE_RADIUS: f32 = 5.0;

/// Radius of a shell's collider, in pixels.
///
/// Small enough to follow an earlier shell through the hole it left in a factory,
/// and to make that a matter of aiming rather than of being roughly right.
pub const SHELL_RADIUS: f32 = 4.0;

/// Size of the shell sprite. Matched to the collider: what you see is what hits.
const SHELL_SIZE: Vec2 = Vec2::splat(SHELL_RADIUS * 2.0);

/// Draw order for shells: over everything, so a shot is never lost behind a tank.
const Z_SHELL: f32 = 1.0;

/// Samples the space bar, the left mouse button and the right thumb into the tank's trigger.
///
/// Held rather than tapped: the cooldown is the rate limit, so there is nothing to
/// gain from mashing it and no reason to make the player do it.
pub fn sample_fire_input(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    thumbs: Res<Thumbs>,
    mut shooters: Query<&mut FireCommand, With<player::Tank>>,
) {
    let firing =
        keys.pressed(KeyCode::Space) || buttons.pressed(MouseButton::Left) || thumbs.fires();
    for mut command in &mut shooters {
        command.0 = firing;
    }
}

/// Notes a right click, a press of E, a click on the button for it, or a thumb letting go
/// of a missile it was aiming, for the next tick.
///
/// One press is one rocket, however long it is held: there are too few to waste.
pub fn sample_launch_input(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    taps: Res<Taps>,
    mut thumbs: ResMut<Thumbs>,
    mut launchers: Query<(&mut LaunchCommand, &Turret)>,
) {
    // A finger on the button only loads it.
    let pressed = keys.just_pressed(KeyCode::KeyE)
        || buttons.just_pressed(MouseButton::Right)
        || (taps.hit(Tappable::Missile) && !taps.anywhere);
    for (mut command, turret) in &mut launchers {
        // Kept until a tick has seen it, because not every frame has one.
        if thumbs.launches(turret.0) || pressed {
            command.0 = true;
        }
    }
}

/// Releases every trigger, so a gun cannot keep firing on stale input.
pub fn clear_fire_input(
    mut shooters: Query<&mut FireCommand>,
    mut launchers: Query<&mut LaunchCommand>,
) {
    for mut command in &mut shooters {
        command.0 = false;
    }
    for mut command in &mut launchers {
        command.0 = false;
    }
}

/// Every factory, as something a muzzle may be pressed up against.
type Walls<'w, 's> = Query<'w, 's, (&'static Transform, &'static FactoryArmor, &'static Faction)>;

/// Where a shell starts out, if the gun is at `from` and its muzzle `reach` from there.
///
/// Normally the muzzle is out at the end of the barrel. With the shooter nose-in against
/// a wall it is inside that wall, and sweeping to it puts the shell wherever it actually
/// fits — flush against the wall, which it then hits on its first tick. Firing into a
/// wall you are touching is allowed to be a wasted shell; it is not allowed to spawn one
/// inside the masonry.
fn muzzle_at(maze: &Maze, armored: &Walls, side: Faction, from: Vec2, reach: Vec2) -> Vec2 {
    let mut travel = collision::sweep(&maze.grid, from, SHELL_RADIUS, reach).travel;
    // The same goes for armor. Parked against a factory the muzzle is inside it, and a
    // shell that started there would skip the chips in between.
    for (at, armor, armor_side) in armored {
        if *armor_side != side
            && let Some(contact) =
                armor.contact(from - at.translation.truncate(), reach, SHELL_RADIUS)
        {
            travel = travel.min(contact.travel);
        }
    }
    from + reach * travel
}

/// Everything that carries rockets.
type Launchers<'w, 's> = Query<
    'w,
    's,
    (
        &'static Transform,
        &'static Turret,
        &'static Muzzle,
        (&'static Faction, &'static player::Pace),
        &'static mut Rockets,
        &'static mut LaunchCommand,
    ),
>;

/// Launches a rocket for every tank that was asked for one and has any left.
pub fn launch_rockets(
    mut commands: Commands,
    maze: Res<Maze>,
    armored: Walls,
    mut launchers: Launchers,
) {
    for (transform, turret, muzzle, (side, pace), mut rockets, mut command) in &mut launchers {
        if !std::mem::take(&mut command.0) || rockets.0 == 0 {
            continue;
        }
        rockets.0 -= 1;
        let params = weapon::WeaponParams::ROCKET.at_pace(pace.0);
        let heading = Vec2::from_angle(turret.0);
        let from = transform.translation.truncate();
        let at = muzzle_at(&maze, &armored, *side, from, heading * muzzle.0);
        commands.spawn((
            Shell {
                damage: params.damage,
                range_left: params.range,
            },
            Rocket,
            *side,
            Velocity(heading * params.shell_speed),
            GridCollider(SHELL_RADIUS),
            Transform::from_xyz(at.x, at.y, Z_SHELL),
        ));
    }
}

/// Every gun on the field: the tank's and the drones'.
type Shooters<'w, 's> = Query<
    'w,
    's,
    (
        &'static Transform,
        &'static Turret,
        &'static mut Weapon,
        &'static FireCommand,
        &'static Muzzle,
        &'static Faction,
    ),
>;

/// Ticks every gun's cooldown and spawns a shell for each one that fired.
pub fn fire_weapons(
    mut commands: Commands,
    maze: Res<Maze>,
    armored: Walls,
    mut shooters: Shooters,
) {
    for (transform, turret, mut weapon, trigger, muzzle, faction) in &mut shooters {
        // The cooldown runs down whether or not the trigger is held, so letting go
        // of it is never a way to reload faster.
        weapon.tick(FIXED_DT);
        if !trigger.0 || !weapon.fire() {
            continue;
        }

        let params = weapon.params();
        let heading = Vec2::from_angle(turret.0);
        let from = transform.translation.truncate();
        let at = muzzle_at(&maze, &armored, *faction, from, heading * muzzle.0);

        let mut shell = commands.spawn((
            Shell {
                damage: params.damage,
                range_left: params.range,
            },
            *faction,
            Velocity(heading * params.shell_speed),
            GridCollider(SHELL_RADIUS),
            Transform::from_xyz(at.x, at.y, Z_SHELL),
        ));
        if params.homing > 0.0 {
            shell.insert((
                Homing(params.homing),
                Tracker::default(),
                GridCollider(MISSILE_RADIUS),
            ));
        }
    }
}

/// Missiles in flight.
type Missiles<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Transform,
        &'static mut Velocity,
        &'static GridCollider,
        &'static Homing,
        Option<&'static Swing>,
        Option<&'static mut Tracker>,
        Has<Leads>,
    ),
    Without<player::Tank>,
>;

/// Turns every missile toward the tank, if it can see it or find its way there.
pub fn guide_missiles(
    mut commands: Commands,
    maze: Res<Maze>,
    nav: Res<NavGrid>,
    tanks: Query<(&Transform, &Velocity), With<player::Tank>>,
    mut missiles: Missiles,
) {
    let Some((tank, moving)) = tanks.iter().next() else {
        return;
    };
    let tank = tank.translation.truncate();
    for (missile, transform, mut velocity, _, homing, swing, tracker, leads) in &mut missiles {
        let at = transform.translation.truncate();
        if let Some(mut tracker) = tracker {
            let straight = tank - at;
            if !collision::is_clear_run(&maze.grid, &[], at, MISSILE_RADIUS, tank) {
                tracker.locked = false;
                if let Some(next) = way_to(&nav, &maze, at, tank) {
                    velocity.0 = weapon::corner(velocity.0, next - at, FIXED_DT);
                }
                continue;
            }
            if !tracker.locked {
                velocity.0 = weapon::corner(velocity.0, straight, FIXED_DT);
                tracker.locked = weapon::off_nose(velocity.0, straight) < weapon::ON_TARGET;
                continue;
            }
            if weapon::is_past(velocity.0, straight) {
                // Sidestepped. It does not get a second go.
                commands.entity(missile).remove::<Tracker>();
                continue;
            }
        }
        if los::line_of_sight(&maze.grid, at, tank) {
            let straight = tank - at;
            if swing.is_some() && straight.length() < weapon::COMMIT {
                continue;
            }
            let aim = if leads {
                weapon::lead(straight, moving.0, velocity.length())
            } else {
                straight
            };
            let round = weapon::swing_in(aim, swing.map_or(0.0, |swing| swing.0));
            let toward = if can_swing(&maze, at, round, tank) {
                round
            } else {
                aim
            };
            velocity.0 = weapon::home_in(velocity.0, toward, homing.0, FIXED_DT);
        }
    }
}

/// The player's shells, as things to shoot down a missile with.
type Interceptors<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Transform,
        &'static Velocity,
        &'static GridCollider,
        &'static Faction,
        Has<Rocket>,
    ),
    (With<Shell>, Without<Homing>),
>;

/// Destroys every missile that one of the player's shells met this tick.
///
/// Both have moved by now, so this looks back along the way they came. Seen from the
/// missile, the shell flew in a straight line.
pub fn shoot_down_missiles(
    mut commands: Commands,
    shells: Interceptors,
    missiles: Missiles,
    tanks: Query<Entity, With<player::Tank>>,
) {
    let mut spent = Vec::new();
    for (missile, at, velocity, radius, _, swing, ..) in &missiles {
        let size = if swing.is_some() {
            SWING_TARGET
        } else {
            radius.0
        };
        let at = at.translation.truncate();
        let met = shells
            .iter()
            .filter(|(shell, .., side, _)| **side == Faction::Player && !spent.contains(shell))
            .find(|(_, shell_at, shell_velocity, shell_radius, ..)| {
                let delta = (shell_velocity.0 - velocity.0) * FIXED_DT;
                let from = shell_at.translation.truncate() - delta;
                collision::hit_circle(from, delta, shell_radius.0, at, size).is_some()
            });
        if let Some((shell, .., rocket)) = met {
            spent.push(shell);
            commands.entity(shell).despawn();
            commands.entity(missile).despawn();
            if rocket {
                let own = tanks.iter().next();
                blast::set_off(&mut commands, BlastParams::ROCKET, at, own);
            } else {
                blast::set_off(&mut commands, BlastParams::MISSILE, at, None);
            }
        }
    }
}

/// Shells in flight.
type Shells<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut Transform,
        &'static Velocity,
        &'static GridCollider,
        &'static mut Shell,
        &'static Faction,
        Has<Rocket>,
    ),
>;

/// Everything a shell could hurt.
type Targets<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Transform,
        &'static GridCollider,
        &'static mut Health,
        &'static Faction,
        Option<&'static Shield>,
    ),
    Without<Shell>,
>;

/// Every factory, as something to shoot at.
type Armored<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Transform,
        &'static mut FactoryArmor,
        &'static Faction,
        &'static mut Factory,
        &'static mut Healing,
    ),
    Without<Shell>,
>;

/// What stopped a shell, other than a wall.
enum Hit {
    /// Something with a [`Health`].
    Target(Entity),
    /// A factory, and which part of it.
    Factory(Entity, Contact),
}

/// Advances every shell by one tick, and applies what it ran into.
pub fn move_shells(
    mut commands: Commands,
    maze: Res<Maze>,
    mut shells: Shells,
    mut targets: Targets,
    mut armored: Armored,
    tanks: Query<Entity, With<player::Tank>>,
) {
    for (entity, mut transform, velocity, collider, mut shell, side, rocket) in &mut shells {
        let from = transform.translation.truncate();
        let full_step = velocity.0 * FIXED_DT;
        let step_length = full_step.length();
        // Range is a distance, so the last tick of a shell's life is a short one
        // rather than a whole one that happens to be the last.
        let last = step_length >= shell.range_left;
        let delta = if last {
            full_step * (shell.range_left / step_length)
        } else {
            full_step
        };

        let wall = collision::sweep(&maze.grid, from, collider.0, delta);
        // Anything nearer than the wall — or nearer than the end of the move, if
        // there was no wall — is what the shell actually hit.
        let mut travel = wall.travel;
        let mut struck = None;
        for (target, at, target_collider, _, target_side, _) in targets.iter() {
            // Its own side is not there as far as this shell is concerned, so a
            // factory can shoot over its drones and a drone down a corridor with
            // two others in it.
            if target_side == side {
                continue;
            }
            let center = at.translation.truncate();
            if let Some(t) =
                collision::hit_circle(from, delta, collider.0, center, target_collider.0)
                && t <= travel
            {
                travel = t;
                struck = Some(Hit::Target(target));
            }
        }
        for (factory, at, armor, factory_side, ..) in armored.iter() {
            if factory_side == side {
                continue;
            }
            let local = from - at.translation.truncate();
            if let Some(contact) = armor.contact(local, delta, collider.0)
                && contact.travel <= travel
            {
                travel = contact.travel;
                struck = Some(Hit::Factory(factory, contact));
            }
        }

        let end = from + delta * travel;
        transform.translation.x = end.x;
        transform.translation.y = end.y;

        // A rocket leaves it all to its explosion, whatever it is that stopped it.
        if rocket && (struck.is_some() || wall.hit.is_some() || last) {
            commands.entity(entity).despawn();
            let own = tanks.iter().next();
            blast::set_off(&mut commands, BlastParams::ROCKET, end, own);
            continue;
        }

        if let Some(hit) = struck {
            match hit {
                Hit::Target(target) => {
                    if let Ok((_, at, _, mut health, _, shield)) = targets.get_mut(target) {
                        let from = end - at.translation.truncate();
                        let damage = shield.map_or(shell.damage, |shield| {
                            drone::shielded(shell.damage, shield.0, from)
                        });
                        health.damage(damage);
                    }
                }
                Hit::Factory(factory, contact) => {
                    if let Ok((_, at, mut armor, _, mut works, mut healing)) =
                        armored.get_mut(factory)
                    {
                        works.line.hit();
                        healing.interrupt();
                        armor.strike(end - at.translation.truncate(), contact);
                    }
                }
            }
            commands.entity(entity).despawn();
            continue;
        }
        if wall.hit.is_some() {
            commands.entity(entity).despawn();
            continue;
        }

        // Not "when there is no range left": rounding can leave a sliver too short to
        // ever travel, and the shell would hang there for good.
        shell.range_left -= step_length;
        if last {
            commands.entity(entity).despawn();
        }
    }
}

/// Shells that have not been drawn yet.
type UndrawnShells<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static Faction),
    (
        With<Shell>,
        Without<Homing>,
        Without<Rocket>,
        Without<Sprite>,
    ),
>;

/// Marks the picture of a missile, which points the way it is going.
#[derive(Component)]
pub struct MissileArt;

/// Marks a missile's flame.
#[derive(Component)]
pub struct Flame;

/// Everything drawn as a missile: theirs and the player's.
type LooksLikeAMissile = Or<(With<Homing>, With<Rocket>)>;

/// Missiles without a picture: whether each is the player's, and whether it aims ahead.
type UndrawnMissiles<'w, 's> =
    Query<'w, 's, (Entity, Has<Rocket>, Has<Leads>), (LooksLikeAMissile, Without<Visibility>)>;

/// Gives every missile its picture: a slim body with a flame behind it.
pub fn attach_missile_sprites(mut commands: Commands, missiles: UndrawnMissiles) {
    for (entity, own, leads) in &missiles {
        let color = if own {
            palette::SHELL
        } else if leads {
            palette::LEADING_MISSILE
        } else {
            palette::MISSILE
        };
        commands
            .entity(entity)
            .insert(Visibility::default())
            .with_children(|missile| {
                missile
                    .spawn((MissileArt, Transform::default(), Visibility::default()))
                    .with_children(|art| {
                        art.spawn(Sprite::from_color(color, Vec2::new(16.0, 6.0)));
                        art.spawn((
                            Sprite::from_color(color, Vec2::new(4.0, 13.0)),
                            Transform::from_xyz(-5.0, 0.0, 0.0),
                        ));
                        art.spawn((
                            Flame,
                            Sprite::from_color(palette::MISSILE_FLAME, Vec2::new(12.0, 5.0)),
                            Transform::from_xyz(-14.0, 0.0, 0.0),
                        ));
                    });
            });
    }
}

/// Points every missile the way it is going, and makes its flame flicker.
pub fn sync_missile_art(
    time: Res<Time>,
    missiles: Query<&Velocity, LooksLikeAMissile>,
    mut art: Query<(&ChildOf, &mut Transform), With<MissileArt>>,
    mut flames: Query<&mut Visibility, With<Flame>>,
) {
    for (parent, mut transform) in &mut art {
        if let Ok(velocity) = missiles.get(parent.parent()) {
            transform.rotation = Quat::from_rotation_z(velocity.to_angle());
        }
    }
    /// Seconds from one flicker to the next.
    const FLICKER: f32 = 0.12;
    let lit = time.elapsed_secs_wrapped() % FLICKER < FLICKER * 0.6;
    for mut flame in &mut flames {
        flame.set_if_neq(if lit {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// Gives every shell its sprite, in the colour of whoever fired it.
///
/// Presentation, like the tank's: the simulation has to be able to run a firefight
/// with no renderer attached.
pub fn attach_shell_sprites(mut commands: Commands, shells: UndrawnShells) {
    for (entity, faction) in &shells {
        let color = match faction {
            Faction::Player => palette::SHELL,
            Faction::Hostile => palette::HOSTILE_SHELL,
        };
        commands
            .entity(entity)
            .insert(Sprite::from_color(color, SHELL_SIZE));
    }
}
