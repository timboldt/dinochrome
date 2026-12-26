//! TEMPORARY: switches for comparing turret controls while playtesting.
//!
//! Step 1c of `plan.md` settles how the turret behaves by playing rather than by
//! arguing. Once it is settled this module goes, along with the options that lost.

use bevy::prelude::*;

use crate::palette;

/// Which turret controls are in force. The defaults are the plan's.
///
/// A resource rather than part of the tank, so a choice survives losing one.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TurretTrial {
    /// Whether the turret is carried round when the hull turns.
    pub rides_hull: bool,
    /// Whether the arrow keys name a bearing instead of turning left and right.
    pub arrows_point: bool,
}

/// Flips the switches: `1` for the turret's mounting, `2` for the arrow keys.
pub fn switch_options(keys: Res<ButtonInput<KeyCode>>, mut trial: ResMut<TurretTrial>) {
    if keys.just_pressed(KeyCode::Digit1) {
        trial.rides_hull = !trial.rides_hull;
    }
    if keys.just_pressed(KeyCode::Digit2) {
        trial.arrows_point = !trial.arrows_point;
    }
}

/// Marks the line on screen that says which options are on.
#[derive(Component)]
pub struct TrialLabel;

pub fn spawn_label(mut commands: Commands) {
    commands.spawn((
        TrialLabel,
        Text::default(),
        TextFont {
            font_size: FontSize::Px(18.0),
            ..default()
        },
        TextColor(palette::AMBER),
        Node {
            position_type: PositionType::Absolute,
            left: px(12),
            bottom: px(12),
            ..default()
        },
    ));
}

pub fn update_label(trial: Res<TurretTrial>, mut labels: Query<&mut Text, With<TrialLabel>>) {
    let mount = if trial.rides_hull {
        "turns with the hull"
    } else {
        "keeps its bearing"
    };
    let arrows = if trial.arrows_point {
        "point the turret"
    } else {
        "turn it left / right"
    };
    let wanted = format!("[1] Turret {mount}\n[2] Arrows {arrows}");
    for mut text in &mut labels {
        if text.0 != wanted {
            text.0.clone_from(&wanted);
        }
    }
}
