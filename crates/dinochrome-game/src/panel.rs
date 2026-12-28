//! The instrument panel down the right-hand side of the screen.
//!
//! It only reads the simulation. The camera keeps the tank in the middle of what the
//! panel leaves uncovered; see [`crate::camera`].

use std::f32::consts::FRAC_PI_4;

use bevy::prelude::*;
use dinochrome_core::compass::{self, LAMPS, Lamp};

use crate::factory::Factory;
use crate::maze::{Maze, MazeConfig};
use crate::palette;
use crate::player::{Fuel, Heading, Tank};
use crate::turret::Turret;
use crate::weapon::Health;

/// Width of the panel, in pixels.
pub const WIDTH: f32 = 200.0;

/// Width of what is in it.
const INNER: f32 = 168.0;

/// Height of the bars.
const BAR_HEIGHT: f32 = 14.0;

/// Size of the dial, across the lamps.
const DIAL: f32 = 140.0;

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

/// The count of factories still standing.
#[derive(Component)]
pub struct FactoryCount;

/// One lamp of the ring, by its place in [`compass::lamps`].
#[derive(Component)]
pub struct CompassLamp(pub usize);

/// A hand of the dial.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hand {
    /// Which way the hull faces.
    Hull,
    /// Which way the gun points.
    Turret,
}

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

/// A hand, pointing along +X until it is turned.
///
/// The node spans the whole dial and only half of it is drawn, because a node turns
/// about its middle and a hand has to turn about its end.
fn hand(which: Hand, length: f32, thickness: f32, color: Color) -> impl Bundle {
    (
        which,
        Node {
            position_type: PositionType::Absolute,
            left: px(DIAL * 0.5 - length),
            top: px((DIAL - thickness) * 0.5),
            width: px(length * 2.0),
            height: px(thickness),
            ..default()
        },
        UiTransform::IDENTITY,
        children![(
            Node {
                position_type: PositionType::Absolute,
                left: px(length),
                width: px(length),
                height: percent(100),
                ..default()
            },
            BackgroundColor(color),
        )],
    )
}

/// Puts the panel up as a level starts.
pub fn spawn_panel(mut commands: Commands, maze: Res<Maze>, config: Res<MazeConfig>) {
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
            panel.spawn(label(format!("LEVEL {}", config.level), palette::AMBER));
            panel.spawn(label("ARMOR", palette::PHOSPHOR_DIM));
            panel.spawn(gauge(Gauge::Armor));
            panel.spawn(label("FUEL", palette::PHOSPHOR_DIM));
            panel.spawn(gauge(Gauge::Fuel));
            panel.spawn((FactoryCount, label("FACTORIES", palette::PHOSPHOR_DIM)));
            panel
                .spawn(Node {
                    width: px(DIAL),
                    height: px(DIAL),
                    ..default()
                })
                .with_children(|dial| {
                    for index in 0..LAMPS {
                        let out = Vec2::from_angle(index as f32 * FRAC_PI_4);
                        let middle = Vec2::splat(DIAL * 0.5) + flip(out) * (DIAL - LAMP) * 0.5;
                        dial.spawn((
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
                    dial.spawn(hand(Hand::Hull, 26.0, 12.0, palette::PHOSPHOR_DIM));
                    dial.spawn(hand(Hand::Turret, 46.0, 4.0, palette::TURRET));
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
        let now = format!("FACTORIES {}", standing.len());
        if text.0 != now {
            text.0 = now;
        }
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

/// Turns the dial's hands, and moves the dot on the map.
pub fn draw_position(
    maze: Option<Res<Maze>>,
    tanks: Query<(&Transform, &Heading, &Turret), With<Tank>>,
    mut hands: Query<(&Hand, &mut UiTransform)>,
    mut dots: Query<&mut Node, With<MapDot>>,
) {
    let (Some(maze), Some((at, heading, turret))) = (maze, tanks.iter().next()) else {
        return;
    };
    for (hand, mut transform) in &mut hands {
        let bearing = match hand {
            Hand::Hull => heading.0,
            Hand::Turret => turret.0,
        };
        // The interface turns clockwise, and the world the other way.
        transform.rotation = Rot2::radians(-bearing);
    }
    let across = at.translation.truncate() / maze.grid.world_size();
    for mut dot in &mut dots {
        dot.left = percent(across.x * 100.0);
        dot.top = percent((1.0 - across.y) * 100.0);
    }
}
