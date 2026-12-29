//! Full-screen text overlays: the main menu and the pause scrim.

use bevy::prelude::*;
use dinochrome_core::is_boss_level;
use dinochrome_core::score::Report;

use crate::maze::MazeConfig;
use crate::palette;
use crate::run::{Run, TANKS};
use crate::state::LAST_START;
use crate::touch::MenuButton;

/// Marks entities belonging to the main menu overlay.
#[derive(Component)]
pub struct MainMenuUi;

/// Marks entities belonging to the pause overlay.
#[derive(Component)]
pub struct PauseUi;

/// Marks entities belonging to the screen for winning the game.
#[derive(Component)]
pub struct VictoryUi;

/// Marks entities belonging to the level-cleared overlay.
#[derive(Component)]
pub struct LevelCompleteUi;

/// Marks entities belonging to the game-over overlay.
#[derive(Component)]
pub struct GameOverUi;

/// A full-screen, centred, vertically stacked overlay root.
fn overlay_root(background: Color) -> impl Bundle {
    (
        Node {
            width: percent(100),
            height: percent(100),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            row_gap: px(16),
            ..default()
        },
        BackgroundColor(background),
    )
}

fn heading(text: &str, color: Color) -> impl Bundle {
    (
        Text::new(text),
        TextFont {
            font_size: FontSize::Px(64.0),
            ..default()
        },
        TextColor(color),
    )
}

fn line(text: &str, color: Color) -> impl Bundle {
    (
        Text::new(text),
        TextFont {
            font_size: FontSize::Px(22.0),
            ..default()
        },
        TextColor(color),
    )
}

/// A button big enough for a thumb, even on a phone.
fn button(which: MenuButton, text: &str, width: f32) -> impl Bundle {
    (
        which,
        Button,
        Node {
            width: px(width),
            height: px(64),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(px(2)),
            ..default()
        },
        BorderColor::all(palette::PHOSPHOR_DIM),
        BackgroundColor(palette::BUTTON),
        children![line(text, palette::AMBER)],
    )
}

pub fn spawn_main_menu(mut commands: Commands) {
    commands.spawn((
        MainMenuUi,
        overlay_root(palette::VOID),
        children![
            heading("DINOCHROME", palette::AMBER),
            line("Dinochrome Brigade: armour command", palette::PHOSPHOR_DIM),
            (
                Node {
                    align_items: AlignItems::Center,
                    column_gap: px(24),
                    ..default()
                },
                children![
                    button(MenuButton::Easier, "<", 96.0),
                    (GameChoices, line("", palette::AMBER)),
                    button(MenuButton::Harder, ">", 96.0),
                ],
            ),
            button(MenuButton::Deploy, "DEPLOY", 280.0),
            line("Press G to know your enemy", palette::PHOSPHOR),
            line(
                "Destroy every drone factory in the sector",
                palette::PHOSPHOR
            ),
            line(
                "Fuel is always burning; destroying a factory earns some back",
                palette::PHOSPHOR,
            ),
            line(
                "WASD to drive / MOUSE to aim / CLICK to fire / ESC to pause",
                palette::PHOSPHOR_DIM,
            ),
            line(
                "RIGHT CLICK or E to launch a missile: five to a tank",
                palette::PHOSPHOR_DIM,
            ),
            line(
                "TOUCH: left thumb to drive / right thumb to aim and fire",
                palette::PHOSPHOR_DIM,
            ),
            line("Press M to turn the sound off or on", palette::PHOSPHOR_DIM),
        ],
    ));
}

/// Marks the line of the menu that says what game is about to start.
#[derive(Component)]
pub struct GameChoices;

/// Keeps that line up to date.
pub fn draw_choices(config: Res<MazeConfig>, mut lines: Query<&mut Text, With<GameChoices>>) {
    for mut text in &mut lines {
        let mut now = format!("Difficulty: {}", config.difficulty.name());
        // These two are for testing, so they only show once they are used.
        if config.tanks != TANKS {
            now = format!("{} tanks   {now}", config.tanks);
        }
        if config.level != 1 {
            now = format!("Start at level {} of {LAST_START}   {now}", config.level);
        }
        if text.0 != now {
            text.0 = now;
        }
    }
}

pub fn spawn_pause_overlay(mut commands: Commands) {
    commands.spawn((
        PauseUi,
        overlay_root(palette::SCRIM),
        children![
            heading("HOLDING", palette::AMBER),
            line("ESC to resume / Q to abandon the sortie", palette::PHOSPHOR),
            line("M to turn the sound off or on", palette::PHOSPHOR_DIM),
        ],
    ));
}

/// What the Brigade has to say about a sector, going by how it went.
fn commendation(report: &Report) -> &'static str {
    match report {
        Report {
            tanks_lost: 3.., ..
        } => "Brigade to unit: sector secured. Try to bring some of the tanks back.",
        Report {
            longest_chain: 8.., ..
        } => "Brigade to unit: we saw that from here. Do it again.",
        Report { tanks_lost: 0, .. } => "Brigade to unit: not a tank lost. Exemplary.",
        _ => "Brigade to unit: last factory confirmed destroyed. Well done.",
    }
}

/// The dispatch that comes in when the last factory goes down, with the sector's
/// numbers on it.
pub fn spawn_level_complete_overlay(mut commands: Commands, run: Res<Run>) {
    let report = run.tally.sector();
    let (title, message) = if is_boss_level(run.level) {
        (
            "THE BOSS IS DOWN".to_string(),
            "Brigade to unit: well done, and here is another tank. But beware: the drones \
             beyond carry a light, and it is drawn to you.",
        )
    } else {
        (format!("SECTOR {} CLEAR", run.level), commendation(&report))
    };
    commands.spawn((
        LevelCompleteUi,
        overlay_root(palette::SCRIM),
        children![
            heading(&title, palette::AMBER),
            line(message, palette::PHOSPHOR),
            line(
                &format!(
                    "Drones destroyed {} / Longest chain {} / Tanks lost {}",
                    report.drones, report.longest_chain, report.tanks_lost
                ),
                palette::PHOSPHOR,
            ),
            line(
                &format!(
                    "Sector score {} / Total {}",
                    report.points,
                    run.tally.total()
                ),
                palette::AMBER,
            ),
            line(
                "TAP, ENTER or SPACE to move on to the next sector",
                palette::PHOSPHOR_DIM
            ),
        ],
    ));
}

/// The dispatch that comes in when the last tank does not.
///
/// Amber rather than the hostile red, because this is the Brigade talking, not the
/// thing that killed you.
pub fn spawn_game_over_overlay(mut commands: Commands, run: Res<Run>) {
    commands.spawn((
        GameOverUi,
        overlay_root(palette::SCRIM),
        children![
            heading("UNIT LOST", palette::AMBER),
            line(
                "Brigade to sector: contact lost. No tanks remain.",
                palette::PHOSPHOR,
            ),
            line(
                &format!(
                    "Reached sector {} / Final score {}",
                    run.level,
                    run.tally.total()
                ),
                palette::AMBER,
            ),
            line(
                "TAP, ENTER or SPACE to return to command",
                palette::PHOSPHOR_DIM
            ),
        ],
    ));
}

/// The dispatch that comes in when the boss goes down.
pub fn spawn_victory_overlay(mut commands: Commands, run: Res<Run>) {
    let report = run.tally.sector();
    commands.spawn((
        VictoryUi,
        overlay_root(palette::SCRIM),
        children![
            heading("YOU WIN!", palette::AMBER),
            line(
                "Brigade to unit: the last and biggest of them is gone. Come home.",
                palette::PHOSPHOR,
            ),
            line(
                &format!(
                    "Drones destroyed {} / Longest chain {} / Tanks lost {}",
                    report.drones, report.longest_chain, report.tanks_lost
                ),
                palette::PHOSPHOR,
            ),
            line(
                &format!("Final score {}", run.tally.total()),
                palette::AMBER
            ),
            line(
                "TAP, ENTER or SPACE to return to command",
                palette::PHOSPHOR_DIM
            ),
        ],
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_brigade_notices_how_it_went() {
        let ordinary = Report {
            tanks_lost: 1,
            longest_chain: 3,
            ..default()
        };
        let lines = [
            ordinary,
            Report {
                tanks_lost: 0,
                ..ordinary
            },
            Report {
                longest_chain: 9,
                ..ordinary
            },
            Report {
                tanks_lost: 3,
                ..ordinary
            },
        ]
        .map(|report| commendation(&report));
        for (index, line) in lines.iter().enumerate() {
            assert!(!lines[index + 1..].contains(line), "said twice: {line}");
        }
    }
}
