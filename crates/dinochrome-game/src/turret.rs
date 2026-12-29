//! The tank's turret: aiming it, and drawing where it points.
//!
//! The angle lives on the tank entity, because everything that reads it — the
//! gun, the drawing of it — is asking about the tank rather
//! than about a sprite. The barrel is a child entity whose only job is to be
//! rotated to match, so the simulation can run with no barrel at all.
//!
//! The split follows the same rule as the hull: [`sample_aim_input`] runs once per
//! rendered frame and writes a command, and [`slew_turrets`] runs on the fixed
//! timestep and reads only that.

use bevy::prelude::*;
use bevy::sprite::Anchor;
use dinochrome_core::{FIXED_DT, turret};

use crate::palette;
use crate::player::Tank;
use crate::pointer::Pointer;
use crate::touch::Thumbs;

/// Which way a turret points, in radians counter-clockwise from +X.
#[derive(Component, Debug, Default, Deref, DerefMut)]
pub struct Turret(pub f32);

/// Turret traverse tuning for this entity.
#[derive(Component, Debug, Default, Deref, DerefMut)]
pub struct Traverse(pub turret::TurretParams);

/// The direction the player wants the turret to point, magnitude 0..=1.
///
/// Zero means "no instruction", not "point at zero degrees" — a turret with
/// nothing asked of it holds its bearing.
#[derive(Component, Debug, Default, Deref, DerefMut)]
pub struct AimCommand(pub Vec2);

/// The player turning the turret by hand.
///
/// Only the tank has one. Everything else knows the direction it wants, and says so
/// with an [`AimCommand`].
#[derive(Component, Debug, Default)]
pub struct TurnCommand {
    /// How hard: 1 is full left, -1 full right.
    pub turn: f32,
    /// How far this turn has wound up.
    hand: turret::HandTurn,
}

/// Marks the barrel sprite hanging off a turret.
#[derive(Component)]
pub struct Barrel;

/// How far the muzzle is from the tank's centre, in pixels.
///
/// A little past the hull, so a shell is visibly leaving the barrel rather than
/// appearing out of the middle of the tank.
pub const MUZZLE_OFFSET: f32 = 28.0;

/// How wide a barrel is drawn, in pixels. The length comes from the muzzle it
/// reaches to.
pub const BARREL_WIDTH: f32 = 6.0;

/// How near the tank's centre the mouse stops meaning a direction, in pixels.
const POINTER_DEAD_ZONE: f32 = 16.0;

/// Draw order for the barrel, relative to the hull it is a child of.
const Z_BARREL: f32 = 0.1;

/// The tank's barrel sprite, as a child of the tank it belongs to.
pub fn barrel() -> impl Bundle {
    barrel_for(MUZZLE_OFFSET)
}

/// A barrel sprite reaching out to a muzzle `length` from the centre.
///
/// Anchored at its left edge rather than its centre, so the child's own transform
/// needs nothing but the turret's rotation: the rectangle then grows out of the
/// parent's centre along +X, which is the bearing zero means. Drawn to exactly the
/// muzzle its owner fires from, so a drone's stubby gun and the tank's long one
/// both tell the truth about where their shells appear.
pub fn barrel_for(length: f32) -> impl Bundle {
    (
        Barrel,
        Sprite::from_color(palette::TURRET, Vec2::new(length, BARREL_WIDTH)),
        Anchor::CENTER_LEFT,
        Transform::from_xyz(0.0, 0.0, Z_BARREL),
    )
}

/// Samples the arrow keys and the mouse into the tank's turret commands.
///
/// Left and right turn the turret by hand, and take it from the mouse if the mouse
/// had it. Otherwise it follows the [`Pointer`]. A thumb on a touch screen comes before
/// either.
pub fn sample_aim_input(
    keys: Res<ButtonInput<KeyCode>>,
    thumbs: Res<Thumbs>,
    mut pointer: ResMut<Pointer>,
    mut turrets: Query<(&Transform, &mut AimCommand, &mut TurnCommand), With<Tank>>,
) {
    let left = keys.pressed(KeyCode::ArrowLeft);
    let right = keys.pressed(KeyCode::ArrowRight);
    if pointer.in_use() && (left || right || thumbs.aim().is_some()) {
        pointer.release();
    }
    for (transform, mut aim, mut command) in &mut turrets {
        command.turn = f32::from(left) - f32::from(right);
        aim.0 = thumbs.aim().unwrap_or_default();
        if aim.0 != Vec2::ZERO {
            continue;
        }
        aim.0 = pointer
            .target()
            .map(|target| target - transform.translation.truncate())
            // On top of the tank there is no telling which way is meant, and a
            // pixel either way would spin the turret round.
            .filter(|bearing| bearing.length() > POINTER_DEAD_ZONE)
            .unwrap_or(Vec2::ZERO);
    }
}

/// Clears every aim command, so a turret cannot keep slewing on stale input.
pub fn clear_aim_input(
    mut pointer: ResMut<Pointer>,
    mut aims: Query<&mut AimCommand>,
    mut turns: Query<&mut TurnCommand>,
) {
    pointer.release();
    for mut command in &mut aims {
        command.0 = Vec2::ZERO;
    }
    for mut command in &mut turns {
        *command = TurnCommand::default();
    }
}

/// Swings every turret one tick toward what it has been asked to do.
pub fn slew_turrets(
    mut turrets: Query<(
        &mut Turret,
        &Traverse,
        &AimCommand,
        Option<&mut TurnCommand>,
    )>,
) {
    for (mut angle, params, aim, by_hand) in &mut turrets {
        if let Some(mut by_hand) = by_hand {
            let turn = by_hand.turn;
            angle.0 = by_hand.hand.step(angle.0, turn, params.0, FIXED_DT);
        }
        if let Some(desired) = turret::aim_angle(aim.0) {
            angle.0 = turret::step_angle(angle.0, desired, params.0, FIXED_DT);
        }
    }
}

/// Points each barrel sprite along its turret's bearing.
///
/// Presentation only: the barrel is a picture of the angle, never the other way
/// round.
pub fn sync_barrels(
    turrets: Query<&Turret>,
    mut barrels: Query<(&ChildOf, &mut Transform), With<Barrel>>,
) {
    for (parent, mut transform) in &mut barrels {
        if let Ok(turret) = turrets.get(parent.parent()) {
            transform.rotation = Quat::from_rotation_z(turret.0);
        }
    }
}
