//! Playing on a touch screen.
//!
//! A thumb on the left half of the screen drives, and one on the right half aims and
//! fires. Each is a [`Stick`] that appears where the thumb comes down. The menus have
//! buttons, which work with a mouse as well.
//!
//! Like the mouse in [`crate::pointer`], all of this belongs to the presentation layer. It
//! leaves behind [`Thumbs`] and [`Taps`], which are all the simulation reads.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use dinochrome_core::stick::{RADIUS, Stick};

use crate::palette;
use crate::view::ViewScale;

/// A thumb that is on the screen, and which touch it is.
type Thumb = Option<(u64, Stick)>;

/// What the two thumbs are doing during a game.
#[derive(Resource, Debug, Default)]
pub struct Thumbs {
    left: Thumb,
    right: Thumb,
}

impl Thumbs {
    /// Which way to drive and how hard, if the left thumb is down.
    pub fn drive(&self) -> Option<Vec2> {
        self.left.map(|(_, stick)| stick.push())
    }

    /// Which way to point the gun, if the right thumb is down. Zero is no particular way.
    pub fn aim(&self) -> Option<Vec2> {
        self.right.map(|(_, stick)| stick.push())
    }
}

/// What has just been tapped outside the game itself.
#[derive(Resource, Debug, Default, PartialEq)]
pub struct Taps {
    /// The button that starts a game.
    pub deploy: bool,
    /// The buttons that change how hard the game is.
    pub easier: bool,
    pub harder: bool,
    /// Anywhere on the screen, by a finger.
    pub anywhere: bool,
}

/// A button on the menu.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuButton {
    Deploy,
    Easier,
    Harder,
}

/// Follows the thumbs from where they came down.
///
/// Only a touch that begins during the game counts, so the tap that started the level
/// does not fire a shell.
pub fn track_thumbs(
    windows: Query<&Window, With<PrimaryWindow>>,
    touches: Res<Touches>,
    mut thumbs: ResMut<Thumbs>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let Thumbs { left, right } = &mut *thumbs;
    for thumb in [&mut *left, &mut *right] {
        *thumb = thumb.and_then(|(id, mut stick)| {
            stick.drag(touches.get_pressed(id)?.position());
            Some((id, stick))
        });
    }
    for touch in touches.iter_just_pressed() {
        let on_the_left = touch.start_position().x < window.width() * 0.5;
        let thumb = if on_the_left { &mut *left } else { &mut *right };
        if thumb.is_none() {
            *thumb = Some((touch.id(), Stick::new(touch.start_position())));
        }
    }
}

/// Lets go of both sticks.
pub fn drop_thumbs(mut thumbs: ResMut<Thumbs>) {
    *thumbs = Thumbs::default();
}

/// Notes what was tapped since the last frame.
pub fn read_taps(
    touches: Res<Touches>,
    buttons: Query<(&Interaction, &MenuButton), Changed<Interaction>>,
    mut taps: ResMut<Taps>,
) {
    let mut now = Taps {
        anywhere: touches.any_just_pressed(),
        ..default()
    };
    for (interaction, button) in &buttons {
        if *interaction == Interaction::Pressed {
            match button {
                MenuButton::Deploy => now.deploy = true,
                MenuButton::Easier => now.easier = true,
                MenuButton::Harder => now.harder = true,
            }
        }
    }
    taps.set_if_neq(now);
}

/// A picture of one of the sticks: the ring it moves in, or the knob under the thumb.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct StickArt {
    left: bool,
    knob: bool,
}

/// How big the knob is next to the ring.
const KNOB: f32 = 0.45;

/// Makes the pictures of the sticks, which do not show until they are used.
pub fn make_sticks(mut commands: Commands) {
    for left in [true, false] {
        for knob in [false, true] {
            commands.spawn((
                StickArt { left, knob },
                Node {
                    position_type: PositionType::Absolute,
                    display: Display::None,
                    border: UiRect::all(px(3)),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BorderColor::all(palette::STICK),
                BackgroundColor(if knob { palette::STICK } else { Color::NONE }),
            ));
        }
    }
}

/// Shows each stick under its thumb.
pub fn draw_sticks(
    thumbs: Res<Thumbs>,
    scale: Res<ViewScale>,
    mut art: Query<(&StickArt, &mut Node)>,
) {
    if !thumbs.is_changed() {
        return;
    }
    for (art, mut node) in &mut art {
        let thumb = if art.left { thumbs.left } else { thumbs.right };
        let Some((_, stick)) = thumb else {
            if node.display != Display::None {
                node.display = Display::None;
            }
            continue;
        };
        let (middle, radius) = if art.knob {
            (stick.thumb, RADIUS * KNOB)
        } else {
            (stick.middle, RADIUS)
        };
        // Thumbs are the same size however small everything else is drawn.
        let corner = (middle - radius) / scale.0;
        node.display = Display::Flex;
        node.left = px(corner.x);
        node.top = px(corner.y);
        node.width = px(radius * 2.0 / scale.0);
        node.height = px(radius * 2.0 / scale.0);
    }
}
