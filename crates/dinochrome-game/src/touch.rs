//! Playing on a touch screen.
//!
//! A thumb on the left half of the screen drives, and one on the right half aims and
//! fires. Each is a [`Stick`] that appears where the thumb comes down. A quick swipe on the
//! right half launches a missile that way. The menus and the panel have buttons, which work
//! with a mouse as well.
//!
//! Like the mouse in [`crate::pointer`], all of this belongs to the presentation layer. It
//! leaves behind [`Thumbs`] and [`Taps`], which are all the simulation reads.

use bevy::prelude::*;
use bevy::ui::UiGlobalTransform;
use bevy::window::{PrimaryWindow, WindowOccluded};
use dinochrome_core::stick::{RADIUS, Stick};
use dinochrome_core::swipe::Press;

use crate::palette;
use crate::panel;
use crate::state::AppState;
use crate::view::ViewScale;

/// A thumb that is on the screen, and which touch it is.
type Thumb = Option<(u64, Stick)>;

/// What the two thumbs are doing during a game.
#[derive(Resource, Debug, Default)]
pub struct Thumbs {
    left: Thumb,
    right: Thumb,
    /// Every touch that began on either half and is still there, the newest last. On the
    /// left if `true`.
    down: Vec<(u64, bool)>,
    /// The right thumb again, for as long as it could still be swiping.
    press: Press,
    /// Where a missile was sent, while the gun is still turning there.
    sent: Option<Vec2>,
    /// How much longer to pull the trigger after a tap, in seconds.
    tapped: f32,
}

impl Thumbs {
    /// Which way to drive and how hard, if the left thumb is down.
    pub fn drive(&self) -> Option<Vec2> {
        self.left.map(|(_, stick)| stick.push())
    }

    /// Which way to point the gun, if the right thumb has a say. Zero is no particular way.
    pub fn aim(&self) -> Option<Vec2> {
        self.right.map(|(_, stick)| stick.push()).or(self.sent)
    }

    /// Whether the right thumb is firing the gun.
    pub fn fires(&self) -> bool {
        self.tapped > 0.0 || (self.right.is_some() && self.press.is_held())
    }

    /// Whether to launch a missile now, with the gun at a certain bearing. Only says so
    /// once.
    pub fn launches(&mut self, bearing: f32) -> bool {
        // A thumb that is back already will not wait for the gun.
        let there = self.sent.is_some_and(|way| {
            self.right.is_some() || Vec2::from_angle(bearing).angle_to(way).abs() < ON_TARGET
        });
        if there {
            self.sent = None;
        }
        there
    }

    /// Does what the right thumb wanted, now that it has let go.
    fn finish_press(&mut self) {
        if let Some(way) = self.press.swipe() {
            self.sent = Some(way);
        } else if !self.press.is_held() {
            self.tapped = TAP;
        }
    }
}

/// How long a tap pulls the trigger, in seconds. Long enough for a tick to see it, and too
/// short for a second shell.
const TAP: f32 = 0.05;

/// How near the gun has to be to where a missile was sent, in radians.
const ON_TARGET: f32 = 0.02;

/// Whether the player is using a touch screen, going by what they last pressed.
#[derive(Resource, Debug, Default)]
pub struct ByTouch(pub bool);

/// Notes whether a finger or the mouse was last.
pub fn note_touch(
    touches: Res<Touches>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut by_touch: ResMut<ByTouch>,
) {
    if touches.any_just_pressed() {
        by_touch.0 = true;
    } else if buttons.get_just_pressed().next().is_some() {
        by_touch.0 = false;
    }
}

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
    time: Res<Time<Real>>,
    scale: Res<ViewScale>,
    taps: Res<Taps>,
    mut thumbs: ResMut<Thumbs>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let thumbs = &mut *thumbs;
    let seconds = time.delta_secs();
    thumbs.tapped -= seconds;
    if let Some((id, _)) = thumbs.right {
        if let Some(touch) = touches.get_pressed(id) {
            thumbs.press.follow(touch.position(), seconds);
        } else if let Some(touch) = touches.get_released(id) {
            thumbs.press.follow(touch.position(), seconds);
            thumbs.finish_press();
        }
    }
    for thumb in [&mut thumbs.left, &mut thumbs.right] {
        *thumb = thumb.and_then(|(id, mut stick)| {
            stick.drag(touches.get_pressed(id)?.position());
            Some((id, stick))
        });
    }
    // Anything else on that side of the screen takes over, so that a palm or a second
    // finger does not leave the thumb without a stick.
    thumbs
        .down
        .retain(|(id, _)| touches.get_pressed(*id).is_some());
    for (id, on_the_left) in thumbs.down.iter().rev() {
        let Some(touch) = touches.get_pressed(*id) else {
            continue;
        };
        let thumb = if *on_the_left {
            &mut thumbs.left
        } else {
            &mut thumbs.right
        };
        if thumb.is_none() {
            *thumb = Some((*id, Stick::new(touch.position())));
            if !on_the_left {
                thumbs.press = Press::resting(touch.position());
            }
        }
    }
    // A thumb may rest on the panel, as it does at the edge of a tablet, but not on one of
    // the buttons there.
    let field = window.width() - panel::WIDTH * scale.text;
    for touch in touches.iter_just_pressed() {
        if taps.fingers.contains(&touch.id()) {
            continue;
        }
        let at = touch.start_position();
        let on_the_left = at.x < field * 0.5;
        let thumb = if on_the_left {
            &mut thumbs.left
        } else {
            &mut thumbs.right
        };
        // The newest touch gets the stick: the last one may not be quite gone yet.
        *thumb = Some((touch.id(), Stick::new(at)));
        thumbs.down.push((touch.id(), on_the_left));
        if !on_the_left {
            thumbs.press = Press::new(at);
            // Down and up again within one frame.
            if let Some(gone) = touches.get_released(touch.id()) {
                thumbs.press.follow(gone.position(), 0.0);
                thumbs.finish_press();
                thumbs.right = None;
            }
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
        let corner = (middle - radius) / scale.text;
        node.display = Display::Flex;
        node.left = px(corner.x);
        node.top = px(corner.y);
        node.width = px(radius * 2.0 / scale.text);
        node.height = px(radius * 2.0 / scale.text);
    }
}
