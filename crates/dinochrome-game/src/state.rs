//! Top-level app state machine.

use std::time::Duration;

use bevy::prelude::*;
use dinochrome_core::{FIXED_DT, LAST_LEVEL, is_boss_level};

use crate::blast::{Blast, Inferno, Shrapnel};
use crate::maze::MazeConfig;
use crate::player::Tank;
use crate::run::{EXTRA_TANKS, Run, TANKS};
use crate::touch::{Tappable, Taps};
use crate::weapon::Health;

/// The screens the app can be in.
#[derive(States, Debug, Clone, Copy, Default, Eq, PartialEq, Hash)]
pub enum AppState {
    #[default]
    MainMenu,
    Playing,
    Paused,
    /// Every factory in the level is destroyed.
    LevelComplete,
    /// The last tank is destroyed.
    GameOver,
    /// The boss is destroyed, which wins the game.
    Victory,
}

/// How things stand after something decisive has happened, while the last explosions
/// are still going off.
///
/// The end screens stop the simulation, so they have to wait, or the best explosion
/// of the level would freeze on its first frame.
#[derive(Resource, Debug, Default)]
pub struct Ending {
    /// The last factory is down.
    won: bool,
    /// The tank is destroyed.
    lost: bool,
    /// It is time for the next tank.
    respawn: bool,
    /// Seconds since the last of those.
    waited: f32,
}

/// The longest anything waits for explosions, in seconds.
const LONGEST_ENDING: f32 = 5.0;

/// The shortest wait for the next tank, in seconds, so that losing one sinks in.
const RESPAWN_DELAY: f32 = 1.5;

impl Ending {
    /// The last factory is down.
    pub fn win(&mut self) {
        self.won = true;
        self.waited = 0.0;
    }

    /// The tank is destroyed.
    pub fn lose(&mut self) {
        self.lost = true;
        self.waited = 0.0;
    }

    /// Whether it is time for the next tank. Only says so once.
    pub fn take_respawn(&mut self) -> bool {
        std::mem::take(&mut self.respawn)
    }
}

/// Forgets how the last level ended.
pub fn reset_ending(mut ending: ResMut<Ending>) {
    *ending = Ending::default();
}

/// Keeps the tank safe once the boss is down, so that nothing left on the field can spoil
/// the victory.
pub fn protect_the_winner(
    ending: Res<Ending>,
    run: Res<Run>,
    mut tanks: Query<&mut Health, With<Tank>>,
) {
    if ending.won && is_boss_level(run.level) {
        for mut health in &mut tanks {
            if health.current() < health.max() {
                health.repair();
            }
        }
    }
}

/// Decides what comes next, once everything has finished exploding.
///
/// A tank lost to the last factory's explosion is lost, but the sector is clear all
/// the same, unless there is nobody left to go on.
pub fn conclude(
    mut ending: ResMut<Ending>,
    run: Res<Run>,
    blasts: Query<(), With<Blast>>,
    infernos: Query<(), With<Inferno>>,
    shrapnel: Query<(), With<Shrapnel>>,
    mut next: ResMut<NextState<AppState>>,
) {
    if !ending.won && !ending.lost {
        return;
    }
    ending.waited += FIXED_DT;
    let quiet = blasts.is_empty() && infernos.is_empty() && shrapnel.is_empty();
    if !quiet && ending.waited < LONGEST_ENDING {
        return;
    }
    if ending.lost && run.tanks == 0 {
        next.set(AppState::GameOver);
    } else if ending.won && run.level == LAST_LEVEL {
        next.set(AppState::Victory);
    } else if ending.won {
        next.set(AppState::LevelComplete);
    } else if ending.waited >= RESPAWN_DELAY {
        *ending = Ending {
            respawn: true,
            ..default()
        };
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

/// Whether the menu is showing its gallery of enemies.
#[derive(Resource, Debug, Default)]
pub struct GalleryOpen(pub bool);

/// Opens and closes the gallery.
pub fn toggle_gallery(keys: Res<ButtonInput<KeyCode>>, mut open: ResMut<GalleryOpen>) {
    if keys.just_pressed(KeyCode::KeyG) || (open.0 && keys.just_pressed(KeyCode::Escape)) {
        open.0 = !open.0;
    }
}

/// Whether the menu itself is showing, so that its keys should work.
pub fn gallery_closed(open: Res<GalleryOpen>) -> bool {
    !open.0
}

/// Whether a key that means "go on" was just pressed.
fn says_go(keys: &ButtonInput<KeyCode>) -> bool {
    keys.any_just_pressed([KeyCode::Enter, KeyCode::Space])
}

/// Leaves the menu once the player asks to start.
pub fn start_game(
    keys: Res<ButtonInput<KeyCode>>,
    taps: Res<Taps>,
    mut next: ResMut<NextState<AppState>>,
) {
    if says_go(&keys) || taps.hit(Tappable::Deploy) {
        next.set(AppState::Playing);
    }
}

/// Runs the game's clock at the speed that was chosen.
pub fn set_pace(config: Res<MazeConfig>, mut clock: ResMut<Time<Virtual>>) {
    clock.set_relative_speed(config.difficulty.speed());
}

/// Lets menus and end screens run at the usual speed.
pub fn reset_pace(mut clock: ResMut<Time<Virtual>>) {
    clock.set_relative_speed(1.0);
}

/// The last level a game can start at.
pub const LAST_START: u32 = LAST_LEVEL;

/// Changes how hard the game is, with left and right.
///
/// With shift held, up and down change the level it starts at, and T switches between the
/// usual number of tanks and more. Those are for testing, and the menu does not mention
/// them.
pub fn choose_game(
    keys: Res<ButtonInput<KeyCode>>,
    taps: Res<Taps>,
    mut config: ResMut<MazeConfig>,
) {
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let pressed = |key| u32::from(shift && keys.just_pressed(key));
    let step = |now: u32, up, down, most: u32| {
        (now + pressed(up))
            .saturating_sub(pressed(down))
            .clamp(1, most)
    };
    let level = step(
        config.level,
        KeyCode::ArrowUp,
        KeyCode::ArrowDown,
        LAST_START,
    );
    if level != config.level && pressed(KeyCode::ArrowUp) + pressed(KeyCode::ArrowDown) > 0 {
        config.level = level;
    }
    // By touch it goes round, because there is no holding a button down.
    if taps.hit(Tappable::LevelUp) {
        config.level = config.level % LAST_START + 1;
    } else if taps.hit(Tappable::LevelDown) {
        config.level = (config.level + LAST_START - 2) % LAST_START + 1;
    }
    if pressed(KeyCode::KeyT) > 0 || taps.hit(Tappable::Tanks) {
        config.tanks = if config.tanks == TANKS {
            EXTRA_TANKS
        } else {
            TANKS
        };
    }
    let harder = keys.just_pressed(KeyCode::ArrowRight) || taps.hit(Tappable::Harder);
    let easier = keys.just_pressed(KeyCode::ArrowLeft) || taps.hit(Tappable::Easier);
    let difficulty = match (easier, harder) {
        (true, false) => config.difficulty.easier(),
        (false, true) => config.difficulty.harder(),
        _ => config.difficulty,
    };
    if difficulty != config.difficulty {
        config.difficulty = difficulty;
    }
}

/// Toggles between playing and paused on Escape, or by the button that is showing.
pub fn toggle_pause(
    keys: Res<ButtonInput<KeyCode>>,
    taps: Res<Taps>,
    state: Res<State<AppState>>,
    mut next: ResMut<NextState<AppState>>,
) {
    let escape = keys.just_pressed(KeyCode::Escape);
    match state.get() {
        AppState::Playing if escape || taps.hit(Tappable::Pause) => next.set(AppState::Paused),
        AppState::Paused if escape || taps.hit(Tappable::Resume) => next.set(AppState::Playing),
        _ => {}
    }
}

/// Abandons the current run and returns to the menu.
pub fn quit_to_menu(
    keys: Res<ButtonInput<KeyCode>>,
    taps: Res<Taps>,
    mut next: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::KeyQ) || taps.hit(Tappable::Quit) {
        next.set(AppState::MainMenu);
    }
}

/// Leaves the level-cleared screen for the next level.
pub fn leave_level_complete(
    keys: Res<ButtonInput<KeyCode>>,
    taps: Res<Taps>,
    mut next: ResMut<NextState<AppState>>,
) {
    if says_go(&keys) || taps.anywhere {
        next.set(AppState::Playing);
    }
}

/// Leaves the screen that ends a game, won or lost.
pub fn leave_the_game(
    keys: Res<ButtonInput<KeyCode>>,
    taps: Res<Taps>,
    mut next: ResMut<NextState<AppState>>,
) {
    if says_go(&keys) || taps.anywhere {
        next.set(AppState::MainMenu);
    }
}
