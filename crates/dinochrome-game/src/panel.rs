//! The instrument panel down the right-hand side of the screen.
//!
//! It only reads the simulation. The camera keeps the tank in the middle of what the
//! panel leaves uncovered; see [`crate::camera`].

use std::f32::consts::FRAC_PI_4;

use bevy::prelude::*;
use dinochrome_core::compass::{self, LAMPS, Lamp};

use crate::factory::Factory;
use crate::maze::Maze;
use crate::palette;
use crate::player::{Fuel, Tank};
use crate::run::Run;
use crate::weapon::{Health, Rockets};

/// Width of the panel, in pixels.
pub const WIDTH: f32 = 200.0;

/// Width of what is in it.
const INNER: f32 = 168.0;

/// Height of the bars.
const BAR_HEIGHT: f32 = 14.0;

/// Size of the ring of lamps.
const RING: f32 = 140.0;

/// Size of a lamp.
const LAMP: f32 = 16.0;

/// Size of the dot on the map.
const DOT: f32 = 6.0;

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
    /// The score that earns another tank.
    NextTank,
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

/// One lamp of the ring, by its place in [`compass::lamps`].
#[derive(Component)]
pub struct CompassLamp(pub usize);

/// The dot that shows where in the maze the tank is.
#[derive(Component)]
pub struct MapDot;

fn label(text: impl Into<String>, color: Color) -> impl Bundle {
    (
        Text::new(text),
        TextFont {
            font_size: FontSize::Px(16.0),
            ..default()
        },
        TextColor(color),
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
pub fn spawn_panel(mut commands: Commands, maze: Res<Maze>, run: Res<Run>) {
    let world = maze.grid.world_size();
    let map = Vec2::new(INNER, INNER * world.y / world.x);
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
                padding: UiRect::vertical(px(16)),
                row_gap: px(8),
                ..default()
            },
            BackgroundColor(palette::PANEL),
        ))
        .with_children(|panel| {
            panel.spawn(label(format!("LEVEL {}", run.level), palette::AMBER));
            panel.spawn((Readout::Score, label("SCORE", palette::AMBER)));
            panel.spawn((Readout::NextTank, label("NEXT TANK", palette::PHOSPHOR_DIM)));
            panel.spawn((Readout::Tanks, label("TANKS", palette::PHOSPHOR)));
            panel.spawn((Readout::Missiles, label("MISSILES", palette::PHOSPHOR)));
            panel.spawn(label("ARMOR", palette::PHOSPHOR_DIM));
            panel.spawn(gauge(Gauge::Armor));
            panel.spawn(label("FUEL", palette::PHOSPHOR_DIM));
            panel.spawn(gauge(Gauge::Fuel));
            panel.spawn((FactoryCount, label("FACTORIES", palette::PHOSPHOR_DIM)));
            panel
                .spawn(Node {
                    width: px(RING),
                    height: px(RING),
                    ..default()
                })
                .with_children(|ring| {
                    for index in 0..LAMPS {
                        let out = Vec2::from_angle(index as f32 * FRAC_PI_4);
                        let middle = Vec2::splat(RING * 0.5) + flip(out) * (RING - LAMP) * 0.5;
                        ring.spawn((
                            CompassLamp(index),
                            Node {
                                position_type: PositionType::Absolute,
                                left: px(middle.x - LAMP * 0.5),
                                top: px(middle.y - LAMP * 0.5),
                                width: px(LAMP),
                                height: px(LAMP),
                                ..default()
                            },
                            BackgroundColor(palette::GAUGE_BACK),
                        ));
                    }
                });
            panel.spawn(label("POSITION", palette::PHOSPHOR_DIM));
            panel.spawn((
                Node {
                    width: px(map.x),
                    height: px(map.y),
                    ..default()
                },
                BackgroundColor(palette::GAUGE_BACK),
                children![(
                    MapDot,
                    Node {
                        position_type: PositionType::Absolute,
                        width: px(DOT),
                        height: px(DOT),
                        margin: UiRect {
                            left: px(-DOT * 0.5),
                            top: px(-DOT * 0.5),
                            ..default()
                        },
                        ..default()
                    },
                    BackgroundColor(palette::PHOSPHOR),
                )],
            ));
            // Last, because it comes and goes, and nothing should move when it does.
            panel.spawn((Readout::Chain, label("", palette::AMBER)));
        });
}

/// The screen counts down from the top, and the world counts up from the bottom.
fn flip(world: Vec2) -> Vec2 {
    Vec2::new(world.x, -world.y)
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
            Readout::NextTank => format!("NEXT TANK {}", run.tally.next_bonus()),
            Readout::Tanks => format!("TANKS {}", run.tanks),
            Readout::Missiles => format!("MISSILES {rockets}"),
            Readout::Chain if run.tally.chain() > 1 => format!("CHAIN OF {}", run.tally.chain()),
            Readout::Chain => String::new(),
        };
        set_text(&mut text, now);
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
        color.0 = match lit[lamp.0] {
            Lamp::Dark => palette::GAUGE_BACK,
            Lamp::Lit => palette::LAMP,
            Lamp::Nearest => palette::AMBER,
        };
    }
}

/// Moves the dot on the map.
pub fn draw_position(
    maze: Option<Res<Maze>>,
    tanks: Query<&Transform, With<Tank>>,
    mut dots: Query<&mut Node, With<MapDot>>,
) {
    let (Some(maze), Some(at)) = (maze, tanks.iter().next()) else {
        return;
    };
    let across = at.translation.truncate() / maze.grid.world_size();
    for mut dot in &mut dots {
        dot.left = percent(across.x * 100.0);
        dot.top = percent((1.0 - across.y) * 100.0);
    }
}
