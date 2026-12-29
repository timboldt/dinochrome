//! The instrument panel down the right-hand side of the screen.
//!
//! It only reads the simulation. The camera keeps the tank in the middle of what the
//! panel leaves uncovered; see [`crate::camera`].

use bevy::prelude::*;
use dinochrome_core::compass;

use crate::factory::Factory;
use crate::palette;
use crate::player::{Fuel, Tank};
use crate::run::Run;
use crate::touch::{Tappable, Thumbs};
use crate::weapon::{Health, Rockets};

/// Width of the panel, in pixels.
pub const WIDTH: f32 = 160.0;

/// Width of what is in it.
const INNER: f32 = 132.0;

/// Height of the bars.
const BAR_HEIGHT: f32 = 12.0;

/// Size of a lamp.
const LAMP: Vec2 = Vec2::new(40.0, 28.0);

/// Seconds a warning spends on, and then off.
const BLINK: f32 = 0.25;

/// Marks the panel.
#[derive(Component)]
pub struct PanelUi;

/// One of the bars.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gauge {
    /// The tank's hit points.
    Armor,
    /// What is left to drive on.
    Fuel,
}

/// A line of text about how the game is going.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Readout {
    /// Points so far.
    Score,
    /// Tanks left, including the one being driven.
    Tanks,
    /// Rockets left in the one being driven.
    Missiles,
    /// What the chain now going off has destroyed, if there is one.
    Chain,
}

/// The count of factories still standing.
#[derive(Component)]
pub struct FactoryCount;

/// One of the four lamps, by its place in [`compass::lamps`].
#[derive(Component)]
pub struct CompassLamp(pub usize);

fn label(text: impl Into<String>, color: Color) -> impl Bundle {
    sized(text, color, 16.0)
}

fn sized(text: impl Into<String>, color: Color, size: f32) -> impl Bundle {
    (
        Text::new(text),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
    )
}

/// A button as wide as everything else.
fn button(which: Tappable, height: f32) -> impl Bundle {
    (
        which,
        Button,
        Node {
            width: px(INNER),
            height: px(height),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(px(2)),
            ..default()
        },
        BorderColor::all(palette::PHOSPHOR_DIM),
        BackgroundColor(palette::BUTTON),
    )
}

/// A bar in a frame.
fn gauge(which: Gauge) -> impl Bundle {
    (
        Node {
            width: px(INNER),
            height: px(BAR_HEIGHT),
            ..default()
        },
        BackgroundColor(palette::GAUGE_BACK),
        children![(
            which,
            Node {
                width: percent(100),
                height: percent(100),
                ..default()
            },
            BackgroundColor(palette::PHOSPHOR),
        )],
    )
}

/// Puts the panel up as a level starts.
pub fn spawn_panel(mut commands: Commands, run: Res<Run>) {
    commands
        .spawn((
            PanelUi,
            // Under the menus and end screens, over the field.
            GlobalZIndex(-1),
            Node {
                position_type: PositionType::Absolute,
                right: px(0),
                width: px(WIDTH),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                padding: UiRect::vertical(px(12)),
                row_gap: px(6),
                ..default()
            },
            BackgroundColor(palette::PANEL),
        ))
        .with_children(|panel| {
            panel
                .spawn(button(Tappable::Pause, 56.0))
                .with_child(label("PAUSE", palette::AMBER));
            panel.spawn(label(format!("LEVEL {}", run.level), palette::AMBER));
            panel.spawn((Readout::Score, label("SCORE", palette::AMBER)));
            panel.spawn((Readout::Tanks, label("TANKS", palette::PHOSPHOR)));
            panel.spawn(label("ARMOR", palette::PHOSPHOR_DIM));
            panel.spawn(gauge(Gauge::Armor));
            panel.spawn(label("FUEL", palette::PHOSPHOR_DIM));
            panel.spawn(gauge(Gauge::Fuel));
            panel.spawn((FactoryCount, label("FACTORIES", palette::PHOSPHOR_DIM)));
            // The four quarters of the map, laid out as they lie.
            for row in [[1, 0], [2, 3]] {
                panel
                    .spawn(Node {
                        column_gap: px(6),
                        ..default()
                    })
                    .with_children(|lamps| {
                        for index in row {
                            lamps.spawn((
                                CompassLamp(index),
                                Node {
                                    width: px(LAMP.x),
                                    height: px(LAMP.y),
                                    ..default()
                                },
                                BackgroundColor(palette::GAUGE_BACK),
                            ));
                        }
                    });
            }
            // It comes and goes, so it has nothing below it that could move.
            panel.spawn((Readout::Chain, label("", palette::AMBER)));
            // At the very bottom, next to the right thumb.
            panel
                .spawn(Node {
                    margin: UiRect::top(auto()),
                    ..default()
                })
                .with_children(|bottom| {
                    bottom
                        .spawn(button(Tappable::Missile, 84.0))
                        .with_children(|button| {
                            button.spawn(label("MISSILES", palette::PHOSPHOR));
                            button.spawn((Readout::Missiles, sized("", palette::AMBER, 32.0)));
                        });
                });
        });
}

/// Moves the bars. Once the tank is gone, so is its armor.
pub fn draw_gauges(
    time: Res<Time>,
    tanks: Query<(&Health, &Fuel), With<Tank>>,
    mut gauges: Query<(&Gauge, &mut Node, &mut BackgroundColor)>,
) {
    let tank = tanks.iter().next();
    let blink = time.elapsed_secs() % (BLINK * 2.0) < BLINK;
    for (gauge, mut node, mut color) in &mut gauges {
        let (left, low) = match (gauge, tank) {
            (Gauge::Armor, Some((health, _))) => (health.fraction(), health.fraction() <= 0.5),
            (Gauge::Armor, None) => (0.0, false),
            (Gauge::Fuel, Some((_, fuel))) => (fuel.fraction(), fuel.is_low()),
            // Left where it was, so that you can see whether that was what did it.
            (Gauge::Fuel, None) => continue,
        };
        node.width = percent(left * 100.0);
        color.0 = match (gauge, low) {
            (_, false) => palette::PHOSPHOR,
            (Gauge::Fuel, true) if blink => palette::HOSTILE,
            (_, true) => palette::AMBER,
        };
    }
}

/// Keeps the lines about the game up to date.
pub fn draw_readouts(
    run: Res<Run>,
    tanks: Query<&Rockets, With<Tank>>,
    mut readouts: Query<(&Readout, &mut Text)>,
) {
    let rockets = tanks.iter().next().map_or(0, |rockets| rockets.0);
    for (readout, mut text) in &mut readouts {
        let now = match readout {
            Readout::Score => format!("SCORE {}", run.tally.total()),
            Readout::Tanks => format!("TANKS {}", run.tanks),
            Readout::Missiles => rockets.to_string(),
            Readout::Chain if run.tally.chain() > 1 => format!("CHAIN OF {}", run.tally.chain()),
            Readout::Chain => String::new(),
        };
        set_text(&mut text, now);
    }
}

/// Lights the missile button up while one is loaded.
pub fn light_missile_button(
    thumbs: Res<Thumbs>,
    mut buttons: Query<(&Tappable, &mut BackgroundColor)>,
) {
    let color = if thumbs.loaded() {
        palette::BUTTON_LOADED
    } else {
        palette::BUTTON
    };
    for (button, mut fill) in &mut buttons {
        if *button == Tappable::Missile {
            fill.set_if_neq(BackgroundColor(color));
        }
    }
}

/// How long the count of tanks flashes after a bonus, in seconds.
const TANK_FLASH: f32 = 2.0;

/// Flashes the count of tanks when it goes up.
pub fn flash_tanks(
    time: Res<Time>,
    run: Res<Run>,
    mut before: Local<u32>,
    mut left: Local<f32>,
    mut readouts: Query<(&Readout, &mut TextColor)>,
) {
    *left -= time.delta_secs();
    // Not at the start of a game, when it goes up from whatever the last one ended on.
    if run.tanks > *before && run.tally.total() > 0 {
        *left = TANK_FLASH;
    }
    *before = run.tanks;
    let on = *left > 0.0 && *left % (BLINK * 2.0) > BLINK;
    for (readout, mut color) in &mut readouts {
        if *readout == Readout::Tanks {
            color.0 = if on {
                palette::FLASH
            } else {
                palette::PHOSPHOR
            };
        }
    }
}

/// Changes some text, if it is not what it says already: laying text out is work.
fn set_text(text: &mut Mut<Text>, now: String) {
    if text.0 != now {
        text.0 = now;
    }
}

/// Counts the factories and lights the lamps toward them.
pub fn draw_compass(
    tanks: Query<&Transform, With<Tank>>,
    factories: Query<&Transform, With<Factory>>,
    mut counts: Query<&mut Text, With<FactoryCount>>,
    mut lamps: Query<(&CompassLamp, &mut BackgroundColor)>,
) {
    let standing: Vec<Vec2> = factories
        .iter()
        .map(|at| at.translation.truncate())
        .collect();
    for mut text in &mut counts {
        set_text(&mut text, format!("FACTORIES {}", standing.len()));
    }
    let Some(tank) = tanks.iter().next() else {
        return;
    };
    let lit = compass::lamps(tank.translation.truncate(), &standing);
    for (lamp, mut color) in &mut lamps {
        color.0 = lit[lamp.0].map_or(palette::GAUGE_BACK, |bright| {
            palette::LAMP_FAR.mix(&palette::LAMP_NEAR, bright)
        });
    }
}
