//! Top-level app state machine.

use std::time::Duration;

use bevy::prelude::*;
use dinochrome_core::{BOSS_LEVEL, FIXED_DT, MazeParams};

use crate::blast::{Blast, Inferno, Shrapnel};
use crate::maze::MazeConfig;
use crate::player::Tank;
use crate::run::Run;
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
    if ending.won && run.level == BOSS_LEVEL {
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
    } else if ending.won && run.level == BOSS_LEVEL {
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

/// The last level a game can start at.
pub const LAST_START: u32 = BOSS_LEVEL;

/// Changes the level a game starts at, with up and down, and how much wall its mazes
/// have, with left and right.
pub fn choose_game(keys: Res<ButtonInput<KeyCode>>, mut config: ResMut<MazeConfig>) {
    let pressed = |key| u32::from(keys.just_pressed(key));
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
    let now = config.params.walls();
    let walls = step(
        now,
        KeyCode::ArrowRight,
        KeyCode::ArrowLeft,
        MazeParams::MOST_WALLS,
    );
    if walls != now {
        config.params = config.params.with_walls(walls);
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
        AppState::MainMenu | AppState::LevelComplete | AppState::GameOver | AppState::Victory => {}
    }
}

/// Abandons the current run and returns to the menu.
pub fn quit_to_menu(keys: Res<ButtonInput<KeyCode>>, mut next: ResMut<NextState<AppState>>) {
    if keys.just_pressed(KeyCode::KeyQ) {
        next.set(AppState::MainMenu);
    }
}

/// Leaves the level-cleared screen for the next level.
pub fn leave_level_complete(
    keys: Res<ButtonInput<KeyCode>>,
    mut next: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::Space) {
        next.set(AppState::Playing);
    }
}

/// Leaves the screen that ends a game, won or lost.
pub fn leave_the_game(keys: Res<ButtonInput<KeyCode>>, mut next: ResMut<NextState<AppState>>) {
    if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::Space) {
        next.set(AppState::MainMenu);
    }
}
