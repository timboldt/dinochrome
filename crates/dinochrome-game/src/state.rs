//! Top-level app state machine.

use std::time::Duration;

use bevy::prelude::*;
use dinochrome_core::FIXED_DT;

use crate::blast::{Blast, Inferno};

/// The screens the app can be in.
#[derive(States, Debug, Clone, Copy, Default, Eq, PartialEq, Hash)]
pub enum AppState {
    #[default]
    MainMenu,
    Playing,
    Paused,
    /// Every factory in the level is destroyed.
    LevelComplete,
    /// The tank is destroyed.
    GameOver,
}

/// How a level is about to end, while the last explosions are still going off.
///
/// The end screens stop the simulation, so they have to wait, or the best explosion
/// of the level would freeze on its first frame.
#[derive(Resource, Debug, Default)]
pub struct Ending {
    screen: Option<AppState>,
    /// Seconds since that was decided.
    waited: f32,
}

/// The longest an end screen waits for explosions, in seconds.
const LONGEST_ENDING: f32 = 5.0;

impl Ending {
    /// The last factory is down.
    pub fn win(&mut self) {
        self.decide(AppState::LevelComplete);
    }

    /// The tank is destroyed. This stands even if the level had just been won: there
    /// is nobody left to win it.
    pub fn lose(&mut self) {
        self.screen = None;
        self.decide(AppState::GameOver);
    }

    fn decide(&mut self, screen: AppState) {
        if self.screen.is_none() {
            self.screen = Some(screen);
            self.waited = 0.0;
        }
    }
}

/// Forgets how the last run ended.
pub fn reset_ending(mut ending: ResMut<Ending>) {
    *ending = Ending::default();
}

/// Brings up the end screen once everything has finished exploding.
pub fn conclude(
    mut ending: ResMut<Ending>,
    blasts: Query<(), With<Blast>>,
    infernos: Query<(), With<Inferno>>,
    mut next: ResMut<NextState<AppState>>,
) {
    let Some(screen) = ending.screen else {
        return;
    };
    ending.waited += FIXED_DT;
    let quiet = blasts.is_empty() && infernos.is_empty();
    if quiet || ending.waited >= LONGEST_ENDING {
        next.set(screen);
    }
}

/// How long an end screen ignores the keyboard after it comes up.
///
/// Space is the fire key as well as the way off these screens, and a run usually
/// ends mid-firefight. Without this, a player tapping out shots dismisses the
/// screen before ever seeing it.
pub const END_SCREEN_HOLD: Duration = Duration::from_millis(500);

/// When the end screen that is up came up, on the game clock.
#[derive(Resource, Debug, Default)]
pub struct EndScreenOpened(Duration);

/// Notes the time as an end screen comes up.
pub fn open_end_screen(time: Res<Time>, mut opened: ResMut<EndScreenOpened>) {
    opened.0 = time.elapsed();
}

/// Run condition: true once the end screen has been up long enough to leave.
pub fn end_screen_ready(time: Res<Time>, opened: Res<EndScreenOpened>) -> bool {
    time.elapsed() >= opened.0 + END_SCREEN_HOLD
}

/// Leaves the menu once the player asks to start.
///
/// This is also the "user gesture" the browser requires before an `AudioContext`
/// may start, so from M5 onward audio initialization hangs off this transition
/// rather than off app startup.
pub fn start_game(keys: Res<ButtonInput<KeyCode>>, mut next: ResMut<NextState<AppState>>) {
    if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::Space) {
        next.set(AppState::Playing);
    }
}

/// Toggles between playing and paused on Escape.
pub fn toggle_pause(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    mut next: ResMut<NextState<AppState>>,
) {
    if !keys.just_pressed(KeyCode::Escape) {
        return;
    }
    match state.get() {
        AppState::Playing => next.set(AppState::Paused),
        AppState::Paused => next.set(AppState::Playing),
        AppState::MainMenu | AppState::LevelComplete | AppState::GameOver => {}
    }
}

/// Abandons the current run and returns to the menu.
pub fn quit_to_menu(keys: Res<ButtonInput<KeyCode>>, mut next: ResMut<NextState<AppState>>) {
    if keys.just_pressed(KeyCode::KeyQ) {
        next.set(AppState::MainMenu);
    }
}

/// Leaves the level-cleared screen.
///
/// Back to the menu for now. M4 turns this into progression — the next level, one
/// harder — which is why it is a transition of its own rather than a second use of
/// [`quit_to_menu`].
pub fn leave_level_complete(
    keys: Res<ButtonInput<KeyCode>>,
    mut next: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::Space) {
        next.set(AppState::MainMenu);
    }
}

/// Leaves the game-over screen.
///
/// Its own transition rather than a third use of [`quit_to_menu`], for the same
/// reason [`leave_level_complete`] is: what follows a loss and what follows a win
/// stop being the same thing the moment M4 adds progression to one of them.
pub fn leave_game_over(keys: Res<ButtonInput<KeyCode>>, mut next: ResMut<NextState<AppState>>) {
    if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::Space) {
        next.set(AppState::MainMenu);
    }
}
