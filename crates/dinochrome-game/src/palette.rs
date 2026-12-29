//! A phosphor palette — green and amber on near-black — as a nod to the Apple II
//! the original ran on.

use bevy::prelude::Color;

/// Window/background clear colour.
pub const VOID: Color = Color::srgb(0.03, 0.04, 0.03);
/// Primary phosphor green, used for the tank and body text.
pub const PHOSPHOR: Color = Color::srgb(0.35, 0.95, 0.45);
/// Amber, used for headings and anything that wants attention.
pub const AMBER: Color = Color::srgb(1.0, 0.72, 0.20);
/// Dimmed green for secondary text.
pub const PHOSPHOR_DIM: Color = Color::srgb(0.20, 0.55, 0.28);
/// Wash drawn over the play field while paused.
pub const SCRIM: Color = Color::srgba(0.03, 0.04, 0.03, 0.78);

/// Behind the instruments.
pub const PANEL: Color = Color::srgb(0.05, 0.08, 0.06);

/// The empty part of a gauge, and a lamp that is off.
pub const GAUGE_BACK: Color = Color::srgb(0.08, 0.17, 0.10);

/// A lamp for a quarter with a factory in it, when that is far away and when it is near.
pub const LAMP_FAR: Color = Color::srgb(0.42, 0.13, 0.09);
pub const LAMP_NEAR: Color = Color::srgb(1.0, 0.80, 0.25);

/// Something that has just been hit.
pub const FLASH: Color = Color::WHITE;

/// Maze walls. Darker than [`PHOSPHOR_DIM`] on purpose: walls cover something
/// like half the screen, and at text brightness that is all you would see.
pub const WALL: Color = Color::srgb(0.09, 0.24, 0.13);

/// Anything belonging to the enemy. The one thing on screen that is not the
/// green/amber phosphor, because "not yours" should need no second look.
pub const HOSTILE: Color = Color::srgb(0.93, 0.31, 0.24);

/// The player's tank.
pub const TANK: Color = PHOSPHOR;

/// The tracks either side of the tank's hull.
pub const TANK_TRACK: Color = PHOSPHOR_DIM;

/// The strip across the tank's front, so it is plain which end that is.
pub const TANK_NOSE: Color = AMBER;

/// The tank's gun barrel. Brighter than the hull, because where you are pointing
/// is the thing you need to read at a glance.
pub const TURRET: Color = Color::srgb(0.72, 1.0, 0.78);

/// A shell in flight.
pub const SHELL: Color = AMBER;

/// A drone factory's armor.
pub const FACTORY: Color = HOSTILE;

/// Half the sparks in an explosion.
pub const SPARK: Color = Color::srgb(1.0, 0.55, 0.15);

/// The other half, hotter.
pub const SPARK_HOT: Color = Color::srgb(1.0, 0.93, 0.62);

/// A shell fired by anything hostile.
///
/// Not [`SHELL`]: which rounds in the air are yours and which are coming at you is
/// the single most time-critical thing on the screen, and it has to be readable
/// without tracing either one back to where it came from.
pub const HOSTILE_SHELL: Color = Color::srgb(1.0, 0.45, 0.35);

/// A piece of a powderkeg in flight. Pale and hot, with the powderkeg's blue in it.
pub const SHRAPNEL: Color = Color::srgb(0.82, 0.92, 1.0);

/// The shield on the front of a bulwark with a twist. Bright, to show which side to avoid.
pub const SHIELD: Color = Color::srgb(0.95, 0.85, 1.0);

/// A swarmer that has been stirred up. Nothing else is this colour.
pub const ANGRY: Color = Color::srgb(1.0, 0.10, 0.85);

/// The light in the middle of a drone with a twist.
pub const TWIST: Color = Color::srgb(0.85, 1.0, 1.0);

/// The sticks under a player's thumbs. Faint, because the game goes on beneath them.
pub const STICK: Color = Color::srgba(0.35, 0.95, 0.45, 0.25);

/// The right one while it aims a missile.
pub const STICK_LOADED: Color = Color::srgba(1.0, 0.72, 0.20, 0.4);

/// A button on the menu.
pub const BUTTON: Color = Color::srgb(0.07, 0.16, 0.09);

/// The missile button while one is loaded.
pub const BUTTON_LOADED: Color = Color::srgb(0.45, 0.28, 0.05);

/// A missile, and the flame behind it.
pub const MISSILE: Color = Color::srgb(1.0, 0.93, 0.70);
/// One that aims ahead of the tank.
pub const LEADING_MISSILE: Color = Color::srgb(1.0, 0.36, 0.85);
pub const MISSILE_FLAME: Color = Color::srgb(1.0, 0.42, 0.12);

/// A drifter. Dimmest of them all, because it is the least of
/// your problems.
pub const DRONE_DRIFTER: Color = Color::srgb(0.72, 0.30, 0.26);

/// A swarmer.
pub const DRONE_SWARMER: Color = Color::srgb(0.95, 0.52, 0.60);

/// The warden that keeps to its ring. Steel.
pub const DRONE_WARDEN: Color = Color::srgb(0.50, 0.60, 0.66);

/// The warden that comes out to mark the player. White hot.
pub const DRONE_MARKER: Color = Color::srgb(0.98, 0.98, 1.0);

/// A bulwark. Heavy, and coloured like it.
pub const DRONE_BULWARK: Color = Color::srgb(0.62, 0.36, 0.60);

/// A powderkeg. Nothing like the others, because it is as much use to the player as it
/// is a danger.
pub const DRONE_POWDERKEG: Color = Color::srgb(0.42, 0.66, 1.0);

/// A sapper.
pub const DRONE_SAPPER: Color = Color::srgb(0.74, 0.54, 0.30);

/// A mine: the colour of what laid it, but so dark that it is easily missed.
pub const MINE: Color = Color::srgb(0.20, 0.15, 0.09);

/// The light on a mine.
pub const MINE_LIGHT: Color = Color::srgb(0.75, 0.20, 0.16);

/// A lancer.
pub const DRONE_LANCER: Color = Color::srgb(0.90, 0.36, 0.24);

/// A hunter.
pub const DRONE_HUNTER: Color = Color::srgb(1.0, 0.44, 0.18);

/// An assassin. The brightest thing on the field that is not yours — if one is on
/// the screen it should be the thing you are looking at.
pub const DRONE_ASSASSIN: Color = Color::srgb(1.0, 0.86, 0.30);

/// A drone factory's core — what you are actually shooting at.
pub const FACTORY_CORE: Color = AMBER;
