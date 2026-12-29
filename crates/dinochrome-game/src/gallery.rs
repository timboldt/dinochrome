//! A page of the main menu that shows everything there is to be afraid of.
//!
//! The pictures, points and levels all come from the game itself, so the page cannot
//! fall out of step with what the player meets.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use dinochrome_core::armor::CORE_RADIUS;
use dinochrome_core::score::FACTORY_POINTS;
use dinochrome_core::{DroneKind, mine as core_mine};

use crate::factory::FactoryArmor;
use crate::state::GalleryOpen;
use crate::{drone, mine, palette};

/// Marks the page.
#[derive(Component)]
pub struct GalleryUi;

/// Marks one entry on it.
#[derive(Component)]
pub struct Entry;

/// One rectangle of a picture, placed from the middle of it with +Y up, as in the game.
#[derive(Clone, Copy, Debug)]
pub struct Piece {
    /// Its colour.
    pub color: Color,
    /// Its size, in pixels.
    pub size: Vec2,
    /// Where its middle is.
    pub at: Vec2,
    /// How far it is turned anticlockwise, in radians.
    pub tilt: f32,
}

/// Width and height of the space for a picture, in pixels.
const FRAME: f32 = 72.0;

/// How much bigger than in the game a drone or a mine is drawn.
const CLOSE_UP: f32 = 1.4;

/// How much bigger than in the game a factory is drawn.
const FACTORY_SCALE: f32 = 0.6;

/// Width of an entry, in pixels. Two fit side by side in the window the game opens.
const ENTRY_WIDTH: f32 = 580.0;

/// The least room the page needs to be drawn at full size, in pixels.
const FULL_SIZE: Vec2 = Vec2::new(ENTRY_WIDTH * 2.0 + 40.0, 650.0);

/// How much smaller than full size the page has to be to fit a window.
fn fit(window: Vec2) -> f32 {
    (window / FULL_SIZE).min_element().clamp(0.1, 1.0)
}

/// What goes under a drone's name.
fn describe(kind: DroneKind) -> (&'static str, &'static str) {
    match kind {
        DroneKind::Drifter => ("DRIFTER", "Wanders about. Do not let it touch you."),
        DroneKind::Swarmer => ("SWARMER", "Small, quick and never alone."),
        DroneKind::Lancer => ("LANCER", "Charges once it has a clear run at you."),
        DroneKind::Powderkeg => ("POWDERKEG", "Harmless until shot. Then stand well back."),
        DroneKind::Hunter => ("HUNTER", "Comes straight for you, shooting."),
        DroneKind::Bulwark => ("BULWARK", "Slow, armed, and very hard to stop."),
        DroneKind::Sapper => ("SAPPER", "Leaves mines wherever it goes."),
        DroneKind::Assassin => ("ASSASSIN", "Armed, and always knows the way to you."),
        DroneKind::Warden => ("WARDENS", "They take turns: one shields, one hounds you."),
    }
}

/// Opens or closes the page when the player asks for it.
pub fn show_gallery(
    mut commands: Commands,
    open: Res<GalleryOpen>,
    pages: Query<Entity, With<GalleryUi>>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    for page in &pages {
        commands.entity(page).despawn();
    }
    if !open.0 {
        return;
    }
    let fit = windows.iter().next().map_or(1.0, |it| fit(it.size()));
    commands
        .spawn((
            GalleryUi,
            // Over the menu, which stays where it is.
            GlobalZIndex(1),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: px(16.0 * fit),
                ..default()
            },
            BackgroundColor(palette::VOID),
        ))
        .with_children(|page| {
            page.spawn(text("KNOW YOUR ENEMY", 36.0 * fit, palette::AMBER));
            page.spawn(Node {
                flex_wrap: FlexWrap::Wrap,
                justify_content: JustifyContent::Center,
                max_width: px(ENTRY_WIDTH * 2.0 * fit),
                row_gap: px(14.0 * fit),
                ..default()
            })
            .with_children(|list| {
                for kind in DroneKind::ALL {
                    let (name, about) = describe(kind);
                    let worth = (kind.points(), kind.unlock_level());
                    let picture = match kind {
                        DroneKind::Warden => drone::warden_pieces(),
                        _ => drone::pieces(kind),
                    };
                    entry(list, name, worth, about, (&picture, CLOSE_UP), fit);
                }
                entry(
                    list,
                    "MINE",
                    (core_mine::POINTS, DroneKind::Sapper.unlock_level()),
                    "Goes off if you drive over it. Shoot it first.",
                    (&mine::pieces(), CLOSE_UP),
                    fit,
                );
                entry(
                    list,
                    "FACTORY",
                    (FACTORY_POINTS, 1),
                    "Builds drones. Cut through to the core.",
                    (&factory_pieces(), FACTORY_SCALE),
                    fit,
                );
            });
            page.spawn(text(
                "G or ESC to go back",
                18.0 * fit,
                palette::PHOSPHOR_DIM,
            ));
        });
}

/// Adds one entry: a picture with a few words beside it.
fn entry(
    list: &mut ChildSpawnerCommands,
    name: &str,
    (points, level): (u32, u32),
    about: &str,
    (picture, scale): (&[Piece], f32),
    fit: f32,
) {
    let frame_size = FRAME * fit;
    list.spawn((
        Entry,
        Node {
            width: px(ENTRY_WIDTH * fit),
            align_items: AlignItems::Center,
            column_gap: px(16.0 * fit),
            ..default()
        },
    ))
    .with_children(|entry| {
        entry
            .spawn(Node {
                width: px(frame_size),
                height: px(frame_size),
                flex_shrink: 0.0,
                ..default()
            })
            .with_children(|frame| {
                for piece in picture {
                    let size = piece.size * scale * fit;
                    // The interface has +Y down.
                    let middle =
                        Vec2::new(piece.at.x, -piece.at.y) * scale * fit + frame_size / 2.0;
                    let corner = middle - size / 2.0;
                    frame.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: px(corner.x),
                            top: px(corner.y),
                            width: px(size.x),
                            height: px(size.y),
                            ..default()
                        },
                        UiTransform::from_rotation(Rot2::radians(-piece.tilt)),
                        BackgroundColor(piece.color),
                    ));
                }
            });
        entry
            .spawn(Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(2),
                ..default()
            })
            .with_children(|words| {
                words.spawn(text(name, 20.0 * fit, palette::AMBER));
                words.spawn(text(about, 17.0 * fit, palette::PHOSPHOR));
                let worth = format!("{points} points, from level {level}");
                words.spawn(text(&worth, 15.0 * fit, palette::PHOSPHOR_DIM));
            });
    });
}

fn text(words: &str, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(words),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
    )
}

/// A factory with all its armor.
fn factory_pieces() -> Vec<Piece> {
    let core = Piece {
        color: palette::FACTORY_CORE,
        size: Vec2::splat(CORE_RADIUS * 2.0),
        at: Vec2::ZERO,
        tilt: 0.0,
    };
    FactoryArmor::default()
        .strips()
        .into_iter()
        .map(|strip| Piece {
            color: palette::FACTORY,
            size: strip.size(),
            at: strip.center(),
            tilt: 0.0,
        })
        .chain([core])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_shrinks_to_fit_a_small_window_and_never_grows() {
        assert_eq!(fit(Vec2::new(1280.0, 720.0)), 1.0);
        assert_eq!(fit(Vec2::new(3840.0, 2160.0)), 1.0);
        for window in [Vec2::new(900.0, 600.0), Vec2::new(1280.0, 400.0)] {
            let page = FULL_SIZE * fit(window);
            assert!(page.x <= window.x + 0.1 && page.y <= window.y + 0.1);
        }
    }
}
