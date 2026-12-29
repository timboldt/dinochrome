//! Fitting the game to the size of the window.
//!
//! Everything is laid out for a window of at least a certain size. In a smaller one, such
//! as a phone's, all of it is drawn smaller: the field as well as the text, so that a
//! player on a phone sees as much of the maze as one at a desk.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

/// The smallest window that shows enough of the maze at full size.
const FIELD_ROOM: Vec2 = Vec2::new(960.0, 660.0);

/// The smallest window that the menus and the panel fit in at full size. Smaller than the
/// field's, so that in a small window text shrinks less than the maze does.
const TEXT_ROOM: Vec2 = Vec2::new(900.0, 490.0);

/// How big things are drawn: 1 at full size, less in a small window.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct ViewScale {
    /// The maze and everything in it.
    pub field: f32,
    /// Text, buttons and the panel.
    pub text: f32,
}

impl Default for ViewScale {
    fn default() -> Self {
        Self {
            field: 1.0,
            text: 1.0,
        }
    }
}

/// How big to draw something that needs `room`, in a window of a certain size.
fn fit(window: Vec2, room: Vec2) -> f32 {
    (window / room).min_element().clamp(0.1, 1.0)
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
    let now = ViewScale {
        field: fit(window.size(), FIELD_ROOM),
        text: fit(window.size(), TEXT_ROOM),
    };
    if !scale.set_if_neq(now) {
        return;
    }
    if let Some(mut ui) = ui {
        ui.0 = scale.text;
    }
    for mut projection in &mut cameras {
        if let Projection::Orthographic(view) = &mut *projection {
            view.scale = 1.0 / scale.field;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_small_window_makes_things_smaller() {
        for room in [FIELD_ROOM, TEXT_ROOM] {
            assert_eq!(fit(Vec2::new(1280.0, 720.0), room), 1.0);
            assert_eq!(fit(Vec2::new(3840.0, 2160.0), room), 1.0);
            // A phone held sideways, with the browser's bars on it.
            let phone = Vec2::new(734.0, 343.0);
            let shown = phone / fit(phone, room);
            assert!(shown.x >= room.x && shown.y >= room.y - 0.01, "{shown}");
        }
    }
}
