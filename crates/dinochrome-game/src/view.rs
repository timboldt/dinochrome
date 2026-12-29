//! Fitting the game to the size of the window.
//!
//! Everything is laid out for a window of at least a certain size. In a smaller one, such
//! as a phone's, all of it is drawn smaller: the field as well as the text, so that a
//! player on a phone sees as much of the maze as one at a desk.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

/// The smallest window everything fits in at full size. The width is for the longest lines
/// on the menus, and the height for the panel.
const ROOM: Vec2 = Vec2::new(960.0, 660.0);

/// How big things are drawn: 1 at full size, less in a small window.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Deref)]
pub struct ViewScale(pub f32);

impl Default for ViewScale {
    fn default() -> Self {
        Self(1.0)
    }
}

/// How big to draw things in a window of a certain size.
fn fit(window: Vec2) -> f32 {
    (window / ROOM).min_element().clamp(0.1, 1.0)
}

/// Follows the size of the window.
pub fn fit_window(
    windows: Query<&Window, With<PrimaryWindow>>,
    mut scale: ResMut<ViewScale>,
    ui: Option<ResMut<UiScale>>,
    mut cameras: Query<&mut Projection, With<Camera2d>>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    if window.width() < 1.0 || window.height() < 1.0 {
        return;
    }
    if !scale.set_if_neq(ViewScale(fit(window.size()))) {
        return;
    }
    if let Some(mut ui) = ui {
        ui.0 = scale.0;
    }
    for mut projection in &mut cameras {
        if let Projection::Orthographic(view) = &mut *projection {
            view.scale = 1.0 / scale.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_small_window_makes_things_smaller() {
        assert_eq!(fit(Vec2::new(1280.0, 720.0)), 1.0);
        assert_eq!(fit(Vec2::new(3840.0, 2160.0)), 1.0);
        // A phone held sideways, with the browser's bars on it.
        let phone = Vec2::new(734.0, 343.0);
        assert!(fit(phone) < 0.55);
        let room = phone / fit(phone);
        assert!(room.x >= ROOM.x && room.y >= ROOM.y, "{room}");
    }
}
