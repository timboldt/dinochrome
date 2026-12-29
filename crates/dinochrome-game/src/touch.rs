//! Playing on a touch screen.
//!
//! A thumb on the left half of the screen drives, and one on the right half aims and
//! fires. Each is a [`Stick`] that appears where the thumb comes down. A missile is loaded
//! with a button first; then the right thumb aims it, and launches it by letting go. The menus and the
//! panel have buttons, which work with a mouse as well.
//!
//! Like the mouse in [`crate::pointer`], all of this belongs to the presentation layer. It
//! leaves behind [`Thumbs`] and [`Taps`], which are all the simulation reads.

use bevy::prelude::*;
use bevy::ui::UiGlobalTransform;
use bevy::window::{PrimaryWindow, WindowOccluded};
use dinochrome_core::stick::{RADIUS, Stick};

use crate::palette;
use crate::panel;
use crate::player::Tank;
use crate::state::AppState;
use crate::view::ViewScale;
use crate::weapon::Rockets;

/// A thumb that is on the screen, and which touch it is.
type Thumb = Option<(u64, Stick)>;

/// A missile on its way from the button to the target.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Loading {
    /// None: the right thumb fires the gun.
    #[default]
    Empty,
    /// The right thumb aims it, and the gun holds its fire.
    Loaded,
    /// The thumb has let go, and the gun may still be turning to where it pointed.
    Away(Vec2),
}

/// What the two thumbs are doing during a game.
#[derive(Resource, Debug, Default)]
pub struct Thumbs {
    left: Thumb,
    right: Thumb,
    missile: Loading,
}

impl Thumbs {
    /// Which way to drive and how hard, if the left thumb is down.
    pub fn drive(&self) -> Option<Vec2> {
        self.left.map(|(_, stick)| stick.push())
    }

    /// Which way to point the gun, if the right thumb is down. Zero is no particular way.
    pub fn aim(&self) -> Option<Vec2> {
        match (self.right, self.missile) {
            (Some((_, stick)), _) => Some(stick.push()),
            (None, Loading::Away(aim)) => Some(aim),
            (None, _) => None,
        }
    }

    /// Whether the right thumb is firing the gun.
    pub fn fires(&self) -> bool {
        self.right.is_some() && self.missile == Loading::Empty
    }

    /// Whether a missile is waiting to be aimed.
    pub fn loaded(&self) -> bool {
        self.missile == Loading::Loaded
    }

    /// Whether to launch now, with the gun at a certain bearing. Only says so once.
    pub fn launches(&mut self, bearing: f32) -> bool {
        let Loading::Away(aim) = self.missile else {
            return false;
        };
        // A thumb that did not move means wherever the gun points, and one that is back
        // already will not wait.
        let there = aim == Vec2::ZERO
            || self.right.is_some()
            || Vec2::from_angle(bearing).angle_to(aim).abs() < ON_TARGET;
        if there {
            self.missile = Loading::Empty;
        }
        there
    }
}

/// How near the gun has to be to where a missile was aimed, in radians.
const ON_TARGET: f32 = 0.02;

/// What has just been tapped, or clicked.
#[derive(Resource, Debug, Default, PartialEq)]
pub struct Taps {
    buttons: Vec<Tappable>,
    /// The fingers that did it, which are not there to steer.
    fingers: Vec<u64>,
    /// Anywhere on the screen, by a finger.
    pub anywhere: bool,
}

impl Taps {
    /// Whether a certain button has just been tapped.
    pub fn hit(&self, button: Tappable) -> bool {
        self.buttons.contains(&button)
    }
}

/// Everything there is to tap.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tappable {
    // On the menu.
    Deploy,
    Easier,
    Harder,
    /// The name of the game. Tapping it often enough brings out the next three.
    Title,
    LevelDown,
    LevelUp,
    Tanks,
    // On the panel.
    Pause,
    Missile,
    // On the pause screen.
    Resume,
    Sound,
    Quit,
}

/// Follows the thumbs from where they came down.
///
/// Only a touch that begins during the game counts, so the tap that started the level
/// does not fire a shell.
pub fn track_thumbs(
    windows: Query<&Window, With<PrimaryWindow>>,
    touches: Res<Touches>,
    scale: Res<ViewScale>,
    taps: Res<Taps>,
    tanks: Query<&Rockets, With<Tank>>,
    mut thumbs: ResMut<Thumbs>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    // A thumb may rest on the panel, as it does at the edge of a tablet, but not on one of
    // the buttons there.
    let field = window.width() - panel::WIDTH * scale.text;
    let Thumbs {
        left,
        right,
        missile,
    } = &mut *thumbs;
    if taps.anywhere && taps.hit(Tappable::Missile) {
        *missile = match missile {
            Loading::Empty => Loading::Loaded,
            // A second tap takes it out again.
            Loading::Loaded => Loading::Empty,
            Loading::Away(_) => *missile,
        };
    }
    if !tanks.iter().any(|rockets| rockets.0 > 0) {
        *missile = Loading::Empty;
    }
    if let Some((id, stick)) = right
        && *missile == Loading::Loaded
        && touches.just_released(*id)
    {
        *missile = Loading::Away(stick.push());
    }
    for thumb in [&mut *left, &mut *right] {
        *thumb = thumb.and_then(|(id, mut stick)| {
            stick.drag(touches.get_pressed(id)?.position());
            Some((id, stick))
        });
    }
    for touch in touches.iter_just_pressed() {
        if taps.fingers.contains(&touch.id()) {
            continue;
        }
        let on_the_left = touch.start_position().x < field * 0.5;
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
///
/// Bevy's own [`Interaction`] knows about one finger only, so with a thumb on a stick it
/// would never see another on a button. It is good enough for the mouse.
pub fn read_taps(
    windows: Query<&Window, With<PrimaryWindow>>,
    touches: Res<Touches>,
    buttons: Query<(&Tappable, &ComputedNode, &UiGlobalTransform)>,
    clicked: Query<(&Tappable, &Interaction), Changed<Interaction>>,
    mut taps: ResMut<Taps>,
) {
    let dense = windows.single().map_or(1.0, Window::scale_factor);
    let mut now = Taps {
        anywhere: touches.any_just_pressed(),
        ..default()
    };
    for touch in touches.iter_just_pressed() {
        let at = touch.start_position() * dense;
        let under = |(_, node, place): &(&Tappable, &ComputedNode, &UiGlobalTransform)| {
            !node.is_empty() && node.contains_point(**place, at)
        };
        let before = now.buttons.len();
        now.buttons
            .extend(buttons.iter().filter(under).map(|(button, ..)| *button));
        if now.buttons.len() > before {
            now.fingers.push(touch.id());
        }
    }
    if !now.anywhere {
        let pressed = |(_, how): &(&Tappable, &Interaction)| **how == Interaction::Pressed;
        now.buttons
            .extend(clicked.iter().filter(pressed).map(|(button, _)| *button));
    }
    taps.set_if_neq(now);
}

/// The narrowest a window can be while it is taller than wide and still be played in.
/// Anything less is a phone held upright, which the page covers with a hint to turn it.
const NARROWEST_UPRIGHT: f32 = 600.0;

/// Pauses the game when the player cannot see it: another app or tab is in front, or the
/// phone is being held upright.
pub fn pause_when_hidden(
    mut hidden: MessageReader<WindowOccluded>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut next: ResMut<NextState<AppState>>,
) {
    let covered = hidden.read().any(|change| change.occluded);
    let upright = windows
        .single()
        .is_ok_and(|window| window.width() < NARROWEST_UPRIGHT && window.width() < window.height());
    if covered || upright {
        next.set(AppState::Paused);
    }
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
    mut art: Query<(&StickArt, &mut Node, &mut BorderColor, &mut BackgroundColor)>,
) {
    if !thumbs.is_changed() {
        return;
    }
    for (art, mut node, mut edge, mut fill) in &mut art {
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
        let color = if thumbs.loaded() && !art.left {
            palette::STICK_LOADED
        } else {
            palette::STICK
        };
        edge.set_if_neq(BorderColor::all(color));
        if art.knob {
            fill.set_if_neq(BackgroundColor(color));
        }
        // Thumbs are the same size however small everything else is drawn.
        let corner = (middle - radius) / scale.text;
        node.display = Display::Flex;
        node.left = px(corner.x);
        node.top = px(corner.y);
        node.width = px(radius * 2.0 / scale.text);
        node.height = px(radius * 2.0 / scale.text);
    }
}
