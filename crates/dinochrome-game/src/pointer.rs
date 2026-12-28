//! Aiming with the mouse.
//!
//! The keyboard and the mouse take turns. Whichever was used last has the turret:
//! an arrow key takes it from the mouse at once, and the mouse takes it back by
//! being moved or clicked. A mouse that is only lying there never interferes.
//!
//! [`track_pointer`] needs a window and a camera, so it belongs to the presentation
//! layer. It leaves behind a [`Pointer`], which is all the simulation's input
//! sampling reads.

use bevy::prelude::*;
use bevy::window::{CursorIcon, PrimaryWindow, SystemCursorIcon};

use crate::camera::CameraView;

/// How far the mouse has to move to take over from the keyboard, in pixels.
///
/// Enough that knocking the desk does not swing the turret round.
const TAKEOVER: f32 = 6.0;

/// What the mouse is asking of the turret.
#[derive(Resource, Debug, Default)]
pub struct Pointer {
    /// Where in the world it is pointing, while the mouse has the turret and is
    /// over the window.
    target: Option<Vec2>,
    /// Whether the mouse has the turret.
    in_use: bool,
    /// Where on the screen the mouse was when it last did not have the turret.
    rest: Option<Vec2>,
}

impl Pointer {
    /// Gives the turret to the mouse, pointing at `target` in the world.
    pub fn point_at(&mut self, target: Option<Vec2>) {
        self.in_use = true;
        self.target = target;
    }

    /// Takes the turret away from the mouse until it next moves.
    pub fn release(&mut self) {
        *self = Self::default();
    }

    /// Whether the mouse has the turret.
    pub fn in_use(&self) -> bool {
        self.in_use
    }

    /// Where in the world the turret should point, if anywhere.
    pub fn target(&self) -> Option<Vec2> {
        self.target
    }
}

/// Works out what the mouse is pointing at.
///
/// Every frame, not only when the mouse moves: the camera follows the tank, so a
/// still mouse is over a different piece of the maze from one frame to the next.
pub fn track_pointer(
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: CameraView,
    buttons: Res<ButtonInput<MouseButton>>,
    mut pointer: ResMut<Pointer>,
) {
    let cursor = windows.single().ok().and_then(Window::cursor_position);
    if !pointer.in_use {
        let Some(cursor) = cursor else {
            return;
        };
        let rest = *pointer.rest.get_or_insert(cursor);
        if cursor.distance(rest) < TAKEOVER && !buttons.just_pressed(MouseButton::Left) {
            return;
        }
    }

    let target = cursor.and_then(|cursor| {
        let (transform, camera) = cameras.single().ok()?;
        // The camera has no parent, so this is its global transform, and unlike the
        // component of that name it is never a frame old.
        let view = GlobalTransform::from(*transform);
        camera.viewport_to_world_2d(&view, cursor).ok()
    });
    pointer.point_at(target);
}

/// Shows a crosshair over the game.
pub fn show_crosshair(mut commands: Commands, windows: Query<Entity, With<PrimaryWindow>>) {
    for window in &windows {
        commands
            .entity(window)
            .insert(CursorIcon::System(SystemCursorIcon::Crosshair));
    }
}
