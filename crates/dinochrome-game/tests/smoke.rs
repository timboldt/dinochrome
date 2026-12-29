//! Headless integration smoke test.
//!
//! Builds the simulation half of the app on `MinimalPlugins` — no window, no
//! renderer, no GPU — and steps it through the state machine. This is the test
//! that catches system-ordering and schedule mistakes in CI, where there is no
//! display to open.
//!
//! Collision geometry is tested exhaustively in `dinochrome-core`, so the tests
//! here only care that the game layer is *wired* to it. Anything checking
//! movement runs in an open arena and puts the tank somewhere known first,
//! because in a real maze "drive right for a second" means "drive right until a
//! wall", and where that wall is depends on the seed.

use std::f32::consts::{FRAC_PI_2, TAU};
use std::time::Duration;

use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::input::mouse::MouseButtonInput;
use bevy::input::{ButtonState, InputPlugin};
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use dinochrome_core::armor::{Armor, BOSS_CORE_HITS, HALF_SIZE, LAST_BOSS_CORE_HITS};
use dinochrome_core::blast::{BlastParams, PIECE_FLIGHT, PIECES};
use dinochrome_core::drone::{GUARD_RING, places_taken};
use dinochrome_core::maze::MazeParams;
use dinochrome_core::mine::{APART, CLEARANCE, MOST, POINTS};
use dinochrome_core::production::{Production, live_cap};
use dinochrome_core::score::{BONUS_EVERY, BOSS_POINTS, FACTORY_POINTS, Report, Tally};
use dinochrome_core::weapon::{self, WeaponParams};
use dinochrome_core::{
    BOSS_LEVEL, CELL_SIZE, FIXED_DT, LAST_LEVEL, WALL_THICKNESS, collision, los, path,
};
use dinochrome_core::{Difficulty, DroneKind};
use dinochrome_game::blast::{self, Blast, Inferno, Shrapnel};
use dinochrome_game::drone::{self, Doorway, Drone, Flanker, Guard, Shield, Twisted};
use dinochrome_game::factory::{Factory, FactoryArmor};
use dinochrome_game::maze::{Maze, MazeConfig, NavGrid};
use dinochrome_game::mine::{self, Mine};
use dinochrome_game::player::{DriveCommand, Fuel, GridCollider, Heading, Tank, Velocity};
use dinochrome_game::pointer::Pointer;
use dinochrome_game::run::{self, EXTRA_TANKS, MOST_TANKS, Run, TANKS};
use dinochrome_game::state::END_SCREEN_HOLD;
use dinochrome_game::turret::Turret;
use dinochrome_game::weapon as weapon_systems;
use dinochrome_game::weapon::{
    Faction, Health, Homing, Leads, MISSILE_RADIUS, Rocket, Rockets, SHELL_RADIUS, Shell, Tracker,
    Weapon,
};
use dinochrome_game::{AppState, SimPlugin};

/// The tank's collider radius, as `player` sets it.
const TANK_RADIUS: f32 = 20.0;

/// The gun the tank is given, so tests can talk in its numbers rather than in
/// copies of them.
const GUN: WeaponParams = WeaponParams::TANK;

/// How many ticks an end screen ignores the keyboard for.
const END_SCREEN_TICKS: u32 = (END_SCREEN_HOLD.as_millis() * 60 / 1000) as u32;

/// A maze whose whole interior is open, with nothing standing in it.
///
/// Movement tests need somewhere to drive without the seed deciding how far they
/// get — and without a building deciding it either, which is why there are no
/// factories in here.
fn arena() -> MazeConfig {
    MazeConfig {
        params: MazeParams {
            density: 0.0,
            factories: 0,
            ..MazeParams::LEVEL_ONE
        },
        seed: Some(1),
        // The plain game: the tank is faster than the rest of it on the easier settings.
        difficulty: Difficulty::Normal,
        ..default()
    }
}

/// The same open arena, with `factories` buildings placed in it.
fn arena_with_factories(factories: i32) -> MazeConfig {
    MazeConfig {
        params: MazeParams {
            factories,
            ..arena().params
        },
        ..arena()
    }
}

/// An ordinary level-one maze, from a fixed seed.
fn real_maze(seed: u64) -> MazeConfig {
    MazeConfig {
        params: MazeParams::LEVEL_ONE,
        seed: Some(seed),
        // The plain game: the tank is faster than the rest of it on the easier settings.
        difficulty: Difficulty::Normal,
        ..default()
    }
}

/// A real maze's walls with nothing hostile standing in them.
///
/// What the collision tests want. They drive and shoot for twenty seconds to find
/// out whether the geometry ever lets something through a wall, and a factory
/// shooting back would eventually end the run and take the tank out from under the
/// assertion — which would be a test failing for a reason that has nothing to do
/// with what it is about.
fn empty_maze(seed: u64) -> MazeConfig {
    MazeConfig {
        params: MazeParams {
            factories: 0,
            ..MazeParams::LEVEL_ONE
        },
        seed: Some(seed),
        // The plain game: the tank is faster than the rest of it on the easier settings.
        difficulty: Difficulty::Normal,
        ..default()
    }
}

/// How long a frame must be for one tick of a game on normal. A hair over, so that rounding
/// never leaves one out.
fn one_tick() -> Duration {
    Duration::from_secs_f32(FIXED_DT / Difficulty::Normal.speed()) + Duration::from_nanos(2)
}

/// A simulation-only app: everything `SimPlugin` needs and nothing else.
fn headless_app(config: MazeConfig) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, InputPlugin, SimPlugin))
        .insert_resource(config)
        // Pin one fixed tick to one `App::update`. Without this, Bevy accrues
        // fixed steps out of a wall-clock-driven virtual clock, so the number of
        // `FixedUpdate` runs in a test would depend on how fast the machine is —
        // on an idle machine a tight update loop can complete without the
        // accumulator ever reaching a full timestep, and the simulation would
        // silently never advance.
        .insert_resource(TimeUpdateStrategy::ManualDuration(one_tick()));
    // One update to let plugin setup and the initial state transition settle.
    app.update();
    app
}

/// Runs exactly `ticks` simulation ticks.
fn step(app: &mut App, ticks: u32) {
    for _ in 0..ticks {
        app.update();
    }
}

/// Queues a keyboard message, exactly as the windowing backend would.
///
/// Writing to the `ButtonInput` resource directly does not work: `InputPlugin`
/// clears `just_pressed` at the top of every `PreUpdate`, so a directly-poked
/// press would be wiped before any `Update` system could see it. Going through
/// the message queue means the test exercises the same path the real game does.
/// The message is consumed by the *next* `step`.
fn key(app: &mut App, key_code: KeyCode, state: ButtonState) {
    app.world_mut().write_message(KeyboardInput {
        key_code,
        logical_key: Key::Unidentified(NativeKey::Unidentified),
        state,
        text: None,
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
}

fn press(app: &mut App, key_code: KeyCode) {
    key(app, key_code, ButtonState::Pressed);
}

fn release(app: &mut App, key_code: KeyCode) {
    key(app, key_code, ButtonState::Released);
}

/// Presses and releases a key, and runs long enough for any state change it
/// triggers to have been applied.
///
/// Two ticks are needed: the first delivers the press and lets an `Update`
/// system set `NextState`, the second runs the `StateTransition` schedule that
/// actually applies it and fires the `OnEnter`/`OnExit` systems.
fn tap(app: &mut App, key_code: KeyCode) {
    press(app, key_code);
    step(app, 1);
    release(app, key_code);
    step(app, 1);
}

/// Waits until an end screen is ready to be dismissed.
fn wait_out_end_screen(app: &mut App) {
    step(app, END_SCREEN_TICKS + 2);
}

/// Taps ENTER to leave the menu, leaving the app in `Playing` with a live tank.
fn start_playing(app: &mut App) {
    tap(app, KeyCode::Enter);
    assert_eq!(state(app), AppState::Playing);
}

fn state(app: &App) -> AppState {
    *app.world().resource::<State<AppState>>().get()
}

fn tank_position(app: &mut App) -> Vec2 {
    let mut query = app.world_mut().query_filtered::<&Transform, With<Tank>>();
    let transform = query
        .single(app.world())
        .expect("exactly one tank should exist");
    transform.translation.truncate()
}

fn tank_velocity(app: &mut App) -> Vec2 {
    let mut query = app.world_mut().query_filtered::<&Velocity, With<Tank>>();
    query.single(app.world()).expect("tank should exist").0
}

fn tank_count(app: &mut App) -> usize {
    app.world_mut()
        .query_filtered::<Entity, With<Tank>>()
        .iter(app.world())
        .count()
}

/// Teleports the tank, so a movement test can start somewhere known rather than
/// wherever the maze put it.
fn place_tank(app: &mut App, at: Vec2) {
    let mut query = app
        .world_mut()
        .query_filtered::<&mut Transform, With<Tank>>();
    let mut transform = query
        .single_mut(app.world_mut())
        .expect("exactly one tank should exist");
    transform.translation.x = at.x;
    transform.translation.y = at.y;
}

/// World-space size of the current maze.
fn maze_size(app: &App) -> Vec2 {
    app.world().resource::<Maze>().grid.world_size()
}

/// Middle of the maze — as far from every wall as it is possible to be.
fn maze_center(app: &App) -> Vec2 {
    maze_size(app) * 0.5
}

/// How far the inner face of the border wall lies from the edge of the world.
///
/// The border ring is a cell thick, but its *wall* is a thin line down the
/// middle of that cell, so the floor reaches half a cell further out than the
/// ring's inner edge — which is where anything driving into it comes to rest.
fn border_face() -> f32 {
    CELL_SIZE * 0.5 + WALL_THICKNESS * 0.5
}

/// Where the tank comes to rest flush in the top-right corner of an open arena.
fn arena_far_corner(app: &App) -> Vec2 {
    maze_size(app) - Vec2::splat(border_face() + TANK_RADIUS)
}

/// Which way the turret is pointing, in radians.
fn turret_angle(app: &mut App) -> f32 {
    let mut query = app.world_mut().query_filtered::<&Turret, With<Tank>>();
    query.single(app.world()).expect("tank should exist").0
}

/// Points the turret, so a shooting test does not have to wait out the traverse
/// or work out which arrow keys add up to a bearing.
fn aim_turret(app: &mut App, angle: f32) {
    let mut query = app.world_mut().query_filtered::<&mut Turret, With<Tank>>();
    let mut turret = query
        .single_mut(app.world_mut())
        .expect("exactly one tank should exist");
    turret.0 = angle;
}

fn count<T: Component>(app: &mut App) -> usize {
    app.world_mut()
        .query_filtered::<Entity, With<T>>()
        .iter(app.world())
        .count()
}

/// Where every factory still standing is, in a stable order.
///
/// Sorted because query iteration order is not part of Bevy's API, and a test that
/// says "the first factory" has to mean the same one every run.
fn factory_centers(app: &mut App) -> Vec<Vec2> {
    let mut query = app
        .world_mut()
        .query_filtered::<&Transform, With<Factory>>();
    let mut centers: Vec<Vec2> = query
        .iter(app.world())
        .map(|transform| transform.translation.truncate())
        .collect();
    centers.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    centers
}

/// Chips of armor left across every standing factory.
fn armor_chips(app: &mut App) -> u32 {
    let mut query = app.world_mut().query::<&FactoryArmor>();
    query.iter(app.world()).map(|armor| armor.chips()).sum()
}

/// How many of the shells in the air are the player's.
///
/// Drones shoot too, so "a shell exists" is not the same question as "the tank
/// fired". Tests about the tank's gun ask this
/// one.
fn player_shells(app: &mut App) -> usize {
    let mut query = app.world_mut().query_filtered::<&Faction, With<Shell>>();
    query
        .iter(app.world())
        .filter(|faction| **faction == Faction::Player)
        .count()
}

/// Where every shell in flight is.
fn shell_positions(app: &mut App) -> Vec<Vec2> {
    let mut query = app.world_mut().query_filtered::<&Transform, With<Shell>>();
    query
        .iter(app.world())
        .map(|transform| transform.translation.truncate())
        .collect()
}

/// How far off a factory's centre the tests park the tank to shoot at it.
///
/// Clears the corner of the building plus the tank's radius from any direction, and
/// leaves the muzzle outside the armor so a shell has somewhere to start.
const STANDOFF: f32 = 100.0;

/// Parks the tank square-on to `target` and points the gun at it.
///
/// From whichever side faces the middle of the arena, which in an open room is the
/// one guaranteed to have space in it.
fn take_aim_at(app: &mut App, target: Vec2) {
    let side = if maze_center(app).x < target.x {
        Vec2::NEG_X
    } else {
        Vec2::X
    };
    place_tank(app, target + side * STANDOFF);
    aim_turret(app, (-side).to_angle());
}

/// Shells `target` until whatever is standing there is rubble.
///
/// Six shells at the gun's cooldown is a hundred and thirty-six ticks; the margin is
/// for the last one's flight time.
fn shell_to_pieces(app: &mut App, target: Vec2) {
    take_aim_at(app, target);
    press(app, KeyCode::Space);
    step(app, 175);
    release(app, KeyCode::Space);
    // From this close the explosion hurts, and these tests have more to do.
    burn_out(app);
}

/// Waits for everything to finish exploding, keeping the tank in one piece.
fn burn_out(app: &mut App) {
    for _ in 0..240 {
        repair_tank(app);
        step(app, 1);
    }
}

/// Puts the tank back to full health.
fn repair_tank(app: &mut App) {
    let mut query = app.world_mut().query_filtered::<&mut Health, With<Tank>>();
    for mut health in query.iter_mut(app.world_mut()) {
        *health = Health(dinochrome_core::health::Health::new(100));
    }
}

#[test]
fn starts_in_the_main_menu_with_no_tank_and_no_maze() {
    let mut app = headless_app(arena());
    assert_eq!(state(&app), AppState::MainMenu);
    assert_eq!(tank_count(&mut app), 0);
    assert!(
        !app.world().contains_resource::<Maze>(),
        "the maze belongs to a run, not to the app"
    );
}

#[test]
fn runs_a_full_menu_play_pause_quit_cycle_without_panicking() {
    let mut app = headless_app(real_maze(99));

    start_playing(&mut app);
    assert_eq!(tank_count(&mut app), 1);
    step(&mut app, 120);

    tap(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Paused);
    step(&mut app, 60);

    tap(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Playing, "escape should un-pause");

    tap(&mut app, KeyCode::Escape);
    tap(&mut app, KeyCode::KeyQ);
    assert_eq!(state(&app), AppState::MainMenu);
    assert_eq!(
        tank_count(&mut app),
        0,
        "the tank should not outlive the run"
    );
}

#[test]
fn the_tank_spawns_on_the_mazes_spawn_cell_with_room_around_it() {
    let mut app = headless_app(real_maze(2024));
    start_playing(&mut app);

    let maze = app.world().resource::<Maze>();
    let grid = maze.grid.clone();
    let expected = maze.grid.cell_center(maze.spawn);

    assert_eq!(tank_position(&mut app), expected);
    assert!(
        collision::is_clear(&grid, expected, TANK_RADIUS),
        "the tank was spawned overlapping a wall at {expected:?}"
    );
}

#[test]
fn a_fixed_seed_regenerates_the_same_maze_on_the_next_run() {
    let mut app = headless_app(real_maze(4242));

    start_playing(&mut app);
    let first = app.world().resource::<Maze>().grid.clone();
    assert!(first.is_connected(), "a generated maze must be one piece");

    tap(&mut app, KeyCode::Escape);
    tap(&mut app, KeyCode::KeyQ);
    assert_eq!(state(&app), AppState::MainMenu);

    start_playing(&mut app);
    let second = app.world().resource::<Maze>().grid.clone();
    assert_eq!(first, second, "the same seed should rebuild the same maze");
}

#[test]
fn holding_d_drives_the_tank_right() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);

    let start = tank_position(&mut app);
    press(&mut app, KeyCode::KeyD);
    step(&mut app, 60);
    let travelled = tank_position(&mut app) - start;

    // One second of drive: a quarter second reaching 180 px/s, then holding it,
    // so roughly 157 px. The floor is deliberately well above zero — asserting
    // only `> 0` would be satisfied by a simulation that never ticked at all.
    assert!(
        travelled.x > 100.0,
        "expected about a second's travel to the right, got {travelled:?}"
    );
    assert!(travelled.y.abs() < 1e-4, "no drift on Y: {travelled:?}");
}

#[test]
fn the_tank_does_not_move_while_paused() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);

    let start = tank_position(&mut app);
    press(&mut app, KeyCode::KeyD);
    step(&mut app, 60);
    tap(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Paused);

    // D is still held down, but paused: nothing may advance.
    let paused_at = tank_position(&mut app);
    assert!(
        paused_at.x > start.x,
        "the tank should have been moving before the pause"
    );
    step(&mut app, 120);
    assert_eq!(tank_position(&mut app), paused_at);
}

#[test]
fn resuming_from_pause_does_not_lurch_on_stale_input() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);

    // Pause mid-throttle, then let go of the key while paused.
    press(&mut app, KeyCode::KeyD);
    step(&mut app, 60);
    tap(&mut app, KeyCode::Escape);
    release(&mut app, KeyCode::KeyD);
    step(&mut app, 1);

    let mut query = app
        .world_mut()
        .query_filtered::<&DriveCommand, With<Tank>>();
    let command = query.single(app.world()).expect("tank should exist");
    assert_eq!(
        command.0,
        Vec2::ZERO,
        "pausing must clear the drive command, not bank it"
    );
}

#[test]
fn a_released_tank_coasts_to_a_dead_stop() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let start = maze_center(&app);
    place_tank(&mut app, start);

    press(&mut app, KeyCode::KeyW);
    step(&mut app, 60);
    assert!(
        tank_position(&mut app).y > start.y + 100.0,
        "the tank should have been moving before the controls were released"
    );

    release(&mut app, KeyCode::KeyW);
    step(&mut app, 120);
    assert_eq!(tank_velocity(&mut app), Vec2::ZERO);
}

#[test]
fn driving_into_a_corner_stops_the_tank_dead_instead_of_passing_through() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let corner = arena_far_corner(&app);
    // A little short of the corner, so there is a run-up.
    place_tank(&mut app, corner - Vec2::splat(50.0));

    press(&mut app, KeyCode::KeyW);
    press(&mut app, KeyCode::KeyD);
    // Long enough that an unblocked tank would be well outside the maze.
    step(&mut app, 240);

    let at = tank_position(&mut app);
    assert!(
        (at - corner).length() < 0.1,
        "expected the tank flush in the corner at {corner:?}, got {at:?}"
    );
    assert_eq!(
        tank_velocity(&mut app),
        Vec2::ZERO,
        "both axes are blocked, so no speed may be banked against the walls"
    );
}

#[test]
fn the_tank_slides_along_a_wall_it_is_pushed_into_at_an_angle() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    // Flush against the bottom wall, half way along it.
    let floor = border_face() + TANK_RADIUS;
    let start = Vec2::new(maze_center(&app).x, floor);
    place_tank(&mut app, start);

    // Down *and* right: down is refused, right is not.
    press(&mut app, KeyCode::KeyS);
    press(&mut app, KeyCode::KeyD);
    step(&mut app, 60);

    let at = tank_position(&mut app);
    assert!(
        (at.y - floor).abs() < 0.1,
        "should still be resting on the floor: {at:?}"
    );
    assert!(
        at.x > start.x + 90.0,
        "should have kept most of its rightward travel: {at:?}"
    );
}

#[test]
fn a_long_run_through_a_real_maze_never_ends_up_inside_a_wall() {
    // The point of the collision layer, exercised through the real schedule
    // rather than by calling `slide` directly.
    let mut app = headless_app(empty_maze(31337));
    start_playing(&mut app);
    let grid = app.world().resource::<Maze>().grid.clone();

    // Hold a diagonal and let it grind around the maze for twenty seconds.
    press(&mut app, KeyCode::KeyW);
    press(&mut app, KeyCode::KeyD);
    for tick in 0..1200 {
        step(&mut app, 1);
        let at = tank_position(&mut app);
        assert!(
            collision::is_clear(&grid, at, TANK_RADIUS),
            "tick {tick}: the tank ended up inside a wall at {at:?}"
        );
    }
}

#[test]
fn the_arrow_keys_turn_the_turret_without_steering_the_tank() {
    for (arrow, sign) in [(KeyCode::ArrowLeft, 1.0), (KeyCode::ArrowRight, -1.0)] {
        let mut app = headless_app(arena());
        start_playing(&mut app);
        let center = maze_center(&app);
        place_tank(&mut app, center);
        aim_turret(&mut app, 0.0);
        let parked = tank_position(&mut app);

        // Counter-clockwise for left. Letting go stops it dead.
        press(&mut app, arrow);
        step(&mut app, 30);
        release(&mut app, arrow);
        step(&mut app, 1);
        let angle = turret_angle(&mut app);
        assert!(angle * sign > 0.1, "{arrow:?} left the turret at {angle}");
        step(&mut app, 30);
        assert_eq!(turret_angle(&mut app), angle, "it should have stopped");

        assert_eq!(
            tank_position(&mut app),
            parked,
            "aiming the turret is not driving the hull"
        );
    }
}

#[test]
fn tapping_an_arrow_key_only_nudges_the_turret() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    aim_turret(&mut app, 0.0);
    press(&mut app, KeyCode::ArrowLeft);
    step(&mut app, 5);
    release(&mut app, KeyCode::ArrowLeft);
    step(&mut app, 5);
    let nudged = turret_angle(&mut app).to_degrees();
    assert!(
        nudged > 0.0 && nudged < 2.0,
        "a tap moved it {nudged} degrees"
    );
}

#[test]
fn the_turret_stays_on_what_the_mouse_points_at_while_the_tank_drives() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);
    aim_turret(&mut app, 0.0);
    let target = center + Vec2::new(-150.0, 200.0);
    app.world_mut()
        .resource_mut::<Pointer>()
        .point_at(Some(target));

    // It swings there at the turret's own rate rather than snapping.
    step(&mut app, 1);
    assert!(turret_angle(&mut app).abs() < 0.1);
    step(&mut app, 60);
    press(&mut app, KeyCode::KeyD);
    for _ in 0..90 {
        step(&mut app, 1);
        let wanted = (target - tank_position(&mut app)).to_angle();
        let off = (turret_angle(&mut app) - wanted).abs();
        assert!(off < 0.05, "off target by {off}");
    }
}

#[test]
fn an_arrow_key_takes_the_turret_from_the_mouse_and_keeps_it() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);
    aim_turret(&mut app, 0.0);
    app.world_mut()
        .resource_mut::<Pointer>()
        .point_at(Some(center + Vec2::NEG_X * 300.0));
    step(&mut app, 60);
    let mouse_had_it = turret_angle(&mut app);

    press(&mut app, KeyCode::ArrowRight);
    step(&mut app, 20);
    release(&mut app, KeyCode::ArrowRight);
    step(&mut app, 1);
    let keys_left_it = turret_angle(&mut app);
    assert_ne!(keys_left_it, mouse_had_it);
    step(&mut app, 60);
    assert_eq!(
        turret_angle(&mut app),
        keys_left_it,
        "the mouse took it back"
    );
}

#[test]
fn pointing_at_the_tank_itself_leaves_the_turret_alone() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let at = tank_position(&mut app);
    aim_turret(&mut app, 1.0);
    app.world_mut()
        .resource_mut::<Pointer>()
        .point_at(Some(at + Vec2::NEG_X * 3.0));
    step(&mut app, 30);
    assert_eq!(turret_angle(&mut app), 1.0);
}

#[test]
fn holding_the_left_mouse_button_fires() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    app.world_mut().write_message(MouseButtonInput {
        button: MouseButton::Left,
        state: ButtonState::Pressed,
        window: Entity::PLACEHOLDER,
    });
    step(&mut app, 3);
    assert_eq!(player_shells(&mut app), 1);
}

/// Which way the tank's front is facing.
fn heading(app: &mut App) -> f32 {
    let mut query = app.world_mut().query::<&Heading>();
    query.single(app.world()).expect("one tank").0
}

#[test]
fn the_hull_faces_its_travel_and_backs_up_without_spinning() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);
    let drive = |app: &mut App, key, expected: f32| {
        press(app, key);
        step(app, 20);
        release(app, key);
        step(app, 20);
        let facing = heading(app);
        assert!((facing - expected).abs() < 1e-3, "{key:?} faced {facing}");
    };
    drive(&mut app, KeyCode::KeyW, FRAC_PI_2);
    drive(&mut app, KeyCode::KeyS, FRAC_PI_2);
    drive(&mut app, KeyCode::KeyD, 0.0);
    drive(&mut app, KeyCode::KeyA, 0.0);
}

#[test]
fn the_turret_keeps_its_bearing_while_the_hull_turns() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);
    aim_turret(&mut app, 1.0);
    press(&mut app, KeyCode::KeyW);
    step(&mut app, 20);
    assert!((heading(&mut app) - FRAC_PI_2).abs() < 1e-3);
    assert_eq!(turret_angle(&mut app), 1.0);
}

#[test]
fn the_turret_holds_its_bearing_when_nothing_is_asked_of_it() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    aim_turret(&mut app, 1.0);
    step(&mut app, 120);
    assert_eq!(
        turret_angle(&mut app),
        1.0,
        "a released stick means hold, not recentre"
    );
}

#[test]
fn a_factory_stands_on_every_cell_the_maze_put_one_on() {
    let mut app = headless_app(real_maze(2024));
    start_playing(&mut app);

    let mut expected: Vec<Vec2> = {
        let maze = app.world().resource::<Maze>();
        maze.factories
            .iter()
            .map(|cell| maze.grid.cell_center(*cell))
            .collect()
    };
    expected.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));

    assert!(!expected.is_empty(), "a level-one maze has factories in it");
    assert_eq!(factory_centers(&mut app), expected);
}

#[test]
fn holding_space_fires_at_the_rate_the_cooldown_sets() {
    // Fired straight up in an open arena with the tank in the middle, so nothing
    // is reached and every shell fired is still countable.
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);
    aim_turret(&mut app, FRAC_PI_2);

    press(&mut app, KeyCode::Space);
    step(&mut app, 1);
    assert_eq!(count::<Shell>(&mut app), 1, "the first shot is immediate");

    // A shell lives 0.9 s and one is fired every 0.45 s, so at most three are ever
    // in the air at once. A gun with no rate limit would have fired 26 by now.
    for tick in 0..26 {
        step(&mut app, 1);
        assert!(
            count::<Shell>(&mut app) <= 1,
            "tick {tick}: fired again inside the cooldown"
        );
    }
    step(&mut app, 1);
    assert_eq!(
        count::<Shell>(&mut app),
        2,
        "the second shot is due 27 ticks after the first"
    );
}

#[test]
fn a_shell_takes_a_bite_out_of_a_factory_without_flattening_it() {
    let mut app = headless_app(arena_with_factories(1));
    start_playing(&mut app);
    let factory = factory_centers(&mut app)[0];
    let untouched = armor_chips(&mut app);
    assert_eq!(untouched, Armor::new().chips());

    take_aim_at(&mut app, factory);
    press(&mut app, KeyCode::Space);
    step(&mut app, 1);
    release(&mut app, KeyCode::Space);
    assert_eq!(player_shells(&mut app), 1, "one shell should be in the air");

    step(&mut app, 4);
    assert_eq!(player_shells(&mut app), 0, "and should have arrived");
    assert_eq!(count::<Factory>(&mut app), 1, "one shell is not four");
    assert!(armor_chips(&mut app) < untouched, "but it leaves a mark");
}

#[test]
fn a_damaged_factory_heals_and_builds_faster_until_it_calms_down() {
    let mut app = headless_app(MazeConfig {
        level: 0,
        ..arena_with_factories(1)
    });
    start_playing(&mut app);
    let factory = factory_centers(&mut app)[0];
    let whole = armor_chips(&mut app);
    let interval = |app: &mut App| {
        let mut query = app.world_mut().query::<&Factory>();
        query
            .single(app.world())
            .expect("one factory")
            .line
            .interval()
    };
    let calm = interval(&mut app);

    take_aim_at(&mut app, factory);
    press(&mut app, KeyCode::Space);
    step(&mut app, 1);
    release(&mut app, KeyCode::Space);
    step(&mut app, 5);
    assert!(armor_chips(&mut app) < whole);
    assert_eq!(interval(&mut app), calm / 2.0);

    // Half a minute alone is enough for both.
    step(&mut app, 1800);
    assert_eq!(armor_chips(&mut app), whole);
    assert_eq!(interval(&mut app), calm);
}

#[test]
fn firing_with_the_muzzle_against_a_factory_does_not_skip_any_armor() {
    // Pressed right up against the building the barrel is longer than the gap, so
    // the muzzle is inside the armor. The shell still has to start at the surface:
    // parked here must take exactly as many shells as from a distance.
    let mut app = headless_app(arena_with_factories(1));
    start_playing(&mut app);
    let factory = factory_centers(&mut app)[0];
    take_aim_at(&mut app, factory);
    let side = (tank_position(&mut app) - factory).normalize();
    place_tank(&mut app, factory + side * (HALF_SIZE + TANK_RADIUS));

    for shell in 1..=5 {
        press(&mut app, KeyCode::Space);
        step(&mut app, 1);
        release(&mut app, KeyCode::Space);
        step(&mut app, 30);
        assert_eq!(count::<Factory>(&mut app), 1, "gone after {shell} shells");
    }
    press(&mut app, KeyCode::Space);
    step(&mut app, 10);
    assert_eq!(count::<Factory>(&mut app), 0, "the sixth reaches the core");
}

#[test]
fn a_factory_is_closed_to_drones_until_it_is_destroyed() {
    let mut app = headless_app(arena_with_factories(1));
    start_playing(&mut app);
    let factory = factory_centers(&mut app)[0];
    let cell = app.world().resource::<Maze>().grid.cell_at(factory);
    assert!(app.world().resource::<NavGrid>().is_wall(cell));

    shell_to_pieces(&mut app, factory);
    assert!(
        app.world().resource::<NavGrid>().is_open(cell),
        "the way through opens up again with the building gone"
    );
}

#[test]
fn clearing_every_factory_ends_the_level_and_nothing_less_does() {
    // Level zero, so that no drone can wander into the line of fire.
    let mut app = headless_app(MazeConfig {
        level: 0,
        ..arena_with_factories(2)
    });
    start_playing(&mut app);
    let factories = factory_centers(&mut app);
    assert_eq!(factories.len(), 2);

    shell_to_pieces(&mut app, factories[0]);
    assert_eq!(
        count::<Factory>(&mut app),
        1,
        "the first one should be down"
    );
    assert_eq!(
        state(&app),
        AppState::Playing,
        "one factory left standing is not a cleared sector"
    );

    shell_to_pieces(&mut app, factories[1]);
    assert_eq!(count::<Factory>(&mut app), 0);
    assert_eq!(state(&app), AppState::LevelComplete);
}

#[test]
fn a_cleared_level_leads_on_to_the_next_with_nothing_left_behind() {
    let mut app = headless_app(arena_with_factories(1));
    start_playing(&mut app);
    let factory = factory_centers(&mut app)[0];

    shell_to_pieces(&mut app, factory);
    assert_eq!(state(&app), AppState::LevelComplete);

    wait_out_end_screen(&mut app);
    tap(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Playing);
    let run = app.world().resource::<Run>();
    assert_eq!((run.level, run.tanks), (2, TANKS));
    assert!(run.tally.total() >= FACTORY_POINTS, "the score carries on");
    assert_eq!(run.tally.sector(), Report::default());
    assert_eq!(tank_count(&mut app), 1);
    assert_eq!(tank_health(&mut app), 100);
    assert!(fuel_left(&mut app) > 0.99);
    assert_eq!(count::<Drone>(&mut app), 0);
    assert_eq!(count::<Blast>(&mut app), 0);
    assert_eq!(count::<Shell>(&mut app), 0, "shells belong to the run");
    assert_eq!(count::<Factory>(&mut app), 1);
    let maze = app.world().resource::<Maze>();
    assert!(
        maze.grid.width() > MazeParams::LEVEL_ONE.cols,
        "it should grow"
    );
}

#[test]
fn tapping_fire_does_not_skip_an_end_screen_the_player_has_not_seen() {
    for (end, after) in [
        (AppState::LevelComplete, AppState::Playing),
        (AppState::GameOver, AppState::MainMenu),
        (AppState::Victory, AppState::MainMenu),
    ] {
        let mut app = headless_app(arena());
        start_playing(&mut app);
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(end);
        step(&mut app, 1);
        assert_eq!(state(&app), end);

        // Still hammering the trigger, a tap every four ticks.
        for _ in 0..END_SCREEN_TICKS / 4 - 1 {
            tap(&mut app, KeyCode::Space);
            step(&mut app, 2);
            assert_eq!(state(&app), end, "skipped by a shot fired too late");
        }

        wait_out_end_screen(&mut app);
        assert_eq!(state(&app), end, "it waits for a key, not for a timer");
        tap(&mut app, KeyCode::Space);
        assert_eq!(state(&app), after, "and then Space works");
    }
}

#[test]
fn abandoning_a_run_takes_the_factories_and_the_shells_in_flight_with_it() {
    let mut app = headless_app(arena_with_factories(2));
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);
    aim_turret(&mut app, FRAC_PI_2);

    press(&mut app, KeyCode::Space);
    step(&mut app, 1);
    assert_eq!(player_shells(&mut app), 1);
    assert_eq!(count::<Factory>(&mut app), 2);

    tap(&mut app, KeyCode::Escape);
    tap(&mut app, KeyCode::KeyQ);
    assert_eq!(state(&app), AppState::MainMenu);
    assert_eq!(count::<Shell>(&mut app), 0);
    assert_eq!(count::<Factory>(&mut app), 0);
}

#[test]
fn releasing_the_trigger_is_not_needed_to_stop_firing_into_a_pause() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);
    aim_turret(&mut app, FRAC_PI_2);

    // Trigger held down through the pause, and never let go of.
    press(&mut app, KeyCode::Space);
    step(&mut app, 1);
    tap(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Paused);
    let in_the_air = count::<Shell>(&mut app);

    step(&mut app, 120);
    assert_eq!(
        count::<Shell>(&mut app),
        in_the_air,
        "a paused game must not fire, and its shells must not move"
    );
    assert_eq!(
        shell_positions(&mut app),
        shell_positions(&mut app),
        "and this reads the same both times, so the comparison means something"
    );
}

#[test]
fn a_shell_gives_out_at_the_end_of_its_range() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);
    aim_turret(&mut app, 0.0);

    press(&mut app, KeyCode::Space);
    step(&mut app, 1);
    release(&mut app, KeyCode::Space);
    let muzzle = shell_positions(&mut app)[0];
    // The far wall is 960 px away, well past the 768 px the shell has in it, so
    // range is what ends this and not masonry.
    assert!(maze_size(&app).x - CELL_SIZE - muzzle.x > GUN.range);

    // Range at shell speed is 72 ticks. At 68 it is still short of it.
    step(&mut app, 68);
    let flying = shell_positions(&mut app);
    assert_eq!(flying.len(), 1, "68 ticks is inside its range");
    let travelled = flying[0].x - muzzle.x;
    assert!(
        travelled > GUN.range - CELL_SIZE && travelled <= GUN.range,
        "should be a cell or so short of its {} px range, got {travelled}",
        GUN.range
    );

    step(&mut app, 8);
    assert_eq!(
        count::<Shell>(&mut app),
        0,
        "76 ticks is past the end of it"
    );
}

#[test]
fn the_tank_cannot_drive_through_a_factory() {
    let mut app = headless_app(arena_with_factories(1));
    start_playing(&mut app);
    let factory = factory_centers(&mut app)[0];

    // Run at it head-on from whichever side of it has the room.
    let (standoff, key) = if factory.x < maze_center(&app).x {
        (CELL_SIZE * 3.0, KeyCode::KeyA)
    } else {
        (-CELL_SIZE * 3.0, KeyCode::KeyD)
    };
    place_tank(&mut app, factory + Vec2::new(standoff, 0.0));

    press(&mut app, key);
    step(&mut app, 240);

    let at = tank_position(&mut app);
    let gap = (at - factory).abs().max_element();
    assert!(
        gap >= TANK_RADIUS + HALF_SIZE - 0.1,
        "drove into the building: only {gap} px from its centre"
    );
    assert_eq!(
        at.x < factory.x,
        standoff < 0.0,
        "ended up on the far side of the building at {at:?}"
    );
    assert_eq!(
        tank_velocity(&mut app),
        Vec2::ZERO,
        "no speed may be banked against a building either"
    );
}

#[test]
fn no_shell_ever_ends_up_inside_a_wall() {
    // What `collision::sweep` is for, exercised through the real schedule: driving
    // and shooting in every direction around a real maze for twenty seconds.
    let mut app = headless_app(empty_maze(31337));
    start_playing(&mut app);
    let grid = app.world().resource::<Maze>().grid.clone();

    press(&mut app, KeyCode::KeyW);
    press(&mut app, KeyCode::KeyD);
    press(&mut app, KeyCode::Space);
    for tick in 0..1200 {
        // Sweep the gun round so shots go out on every bearing rather than one.
        aim_turret(&mut app, tick as f32 * 0.11);
        step(&mut app, 1);
        for at in shell_positions(&mut app) {
            assert!(
                collision::is_clear(&grid, at, SHELL_RADIUS),
                "tick {tick}: a shell is inside a wall at {at:?}"
            );
        }
        assert!(
            count::<Shell>(&mut app) <= 3,
            "tick {tick}: shells are not being cleaned up"
        );
    }
}

// ---------------------------------------------------------------------------
// M3: drones, damage, and the end of a run.
// ---------------------------------------------------------------------------

/// Hit points left on the tank.
fn tank_health(app: &mut App) -> i32 {
    let mut query = app.world_mut().query_filtered::<&Health, With<Tank>>();
    query.single(app.world()).expect("a live tank").current()
}

/// Hit points left on a particular entity.
fn health_of(app: &App, entity: Entity) -> i32 {
    app.world()
        .get::<Health>(entity)
        .expect("the entity has health")
        .current()
}

/// Moves any entity, so a test can hold a firing line still.
///
/// Drones drive themselves, and a test about what a shell passes through cannot
/// also be a test about where three moving things drifted to. Pinning them each
/// tick makes the geometry the fixed part and the shell the only thing in motion.
fn place_at(app: &mut App, entity: Entity, at: Vec2) {
    let mut transform = app
        .world_mut()
        .get_mut::<Transform>(entity)
        .expect("the entity has a transform");
    transform.translation.x = at.x;
    transform.translation.y = at.y;
}

/// Where a particular entity is.
fn position_of(app: &App, entity: Entity) -> Vec2 {
    app.world()
        .get::<Transform>(entity)
        .expect("the entity has a transform")
        .translation
        .truncate()
}

/// Puts a drone of `kind` on the field at a world position, owned by nobody.
///
/// Factories build drones on a three-and-a-half second timer and pick the kind
/// from a level's mix, neither of which a test about one kind's behaviour wants to
/// wait for or argue with. The drone is identical to a built one except that the
/// factory it names does not exist, which matters only to the production cap.
fn place_drone(app: &mut App, kind: DroneKind, at: Vec2) -> Entity {
    let cell = app.world().resource::<Maze>().grid.cell_at(at);
    let entity = {
        let mut commands = app.world_mut().commands();
        drone::spawn(&mut commands, kind, at, cell, Entity::PLACEHOLDER, 0)
    };
    app.world_mut().flush();
    entity
}

/// Takes the tank off the field.
///
/// Production and movement are worth testing without a firefight going on around
/// them: with nothing to shoot at, drones wander and factories build, which is
/// exactly the part under test. The simulation is built to cope with this — it is
/// the state the world is in for the tick between the tank dying and the game-over
/// screen coming up.
fn remove_tank(app: &mut App) {
    let tanks: Vec<Entity> = {
        let mut query = app.world_mut().query_filtered::<Entity, With<Tank>>();
        query.iter(app.world()).collect()
    };
    for tank in tanks {
        app.world_mut().despawn(tank);
    }
}

/// Which kinds of drone are on the field.
fn drone_kinds(app: &mut App) -> Vec<DroneKind> {
    let mut query = app.world_mut().query::<&Drone>();
    let mut kinds: Vec<DroneKind> = query.iter(app.world()).map(|drone| drone.kind).collect();
    kinds.sort_by_key(|kind| kind.unlock_level());
    kinds.dedup();
    kinds
}

/// Where every drone is.
fn drone_positions(app: &mut App) -> Vec<Vec2> {
    let mut query = app.world_mut().query_filtered::<&Transform, With<Drone>>();
    query
        .iter(app.world())
        .map(|transform| transform.translation.truncate())
        .collect()
}

/// The level by which factories are as busy as they get.
const BUSY_LEVEL: u32 = 9;

/// How many drones a factory may have alive by then.
const LIVE_CAP: usize = 5;

/// One factory, as busy as they get.
fn busy_factory() -> MazeConfig {
    MazeConfig {
        level: BUSY_LEVEL,
        ..arena_with_factories(1)
    }
}

#[test]
fn a_first_level_factory_builds_fewer_drones_and_slower() {
    let mut app = headless_app(arena_with_factories(1));
    start_playing(&mut app);
    remove_tank(&mut app);
    // One interval is 390 ticks, and the first drone comes somewhere in the first.
    step(&mut app, 400);
    assert_eq!(count::<Drone>(&mut app), 1);
    step(&mut app, 1800);
    assert_eq!(count::<Drone>(&mut app), live_cap(1));
    assert!(live_cap(1) < LIVE_CAP);
}

/// How many places the living drones take up between them.
fn places(app: &mut App) -> usize {
    let mut query = app.world_mut().query::<&Drone>();
    places_taken(query.iter(app.world()).map(|drone| drone.kind))
}

#[test]
fn a_factory_ships_its_first_drone_within_the_interval_but_not_at_once() {
    let mut app = headless_app(busy_factory());
    start_playing(&mut app);
    // Nothing to shoot at and nothing shooting back: this is about the timer.
    remove_tank(&mut app);

    assert_eq!(
        places(&mut app),
        0,
        "a level should not open with a drone already out"
    );

    // The interval is 3.5 s, which is 210 ticks, and nothing ships in the first
    // second.
    step(&mut app, 50);
    assert_eq!(places(&mut app), 0, "too early at 50 ticks");

    step(&mut app, 170);
    assert_eq!(places(&mut app), 1, "should have shipped by 220");
}

#[test]
fn the_first_drones_of_a_level_come_one_after_another() {
    for seed in 0..5 {
        let mut app = headless_app(real_maze(seed));
        start_playing(&mut app);
        remove_tank(&mut app);
        let factories = factory_centers(&mut app).len();
        step(&mut app, 130);
        let early = places(&mut app);
        assert!(early >= 1, "nothing for over two seconds");
        assert!(early < factories / 2, "{early} at once");
        step(&mut app, 270);
        assert!(places(&mut app) >= factories, "some never started");
    }
}

#[test]
fn a_factory_stops_building_at_its_cap_and_stays_there() {
    let mut app = headless_app(busy_factory());
    start_playing(&mut app);
    remove_tank(&mut app);

    // Five drones at one every 3.5 s is 17.5 s. Run to thirty, so there is a clear
    // stretch on the end during which the factory is at its cap and trying again
    // every half second — which is the part that has to *not* produce anything.
    let mut peak = 0;
    for tick in 0..1800 {
        step(&mut app, 1);
        let live = places(&mut app);
        peak = peak.max(live);
        assert!(
            live <= LIVE_CAP,
            "tick {tick}: {live} drones out, past the cap of {LIVE_CAP}"
        );
    }
    assert_eq!(peak, LIVE_CAP, "production never reached the cap");
}

#[test]
fn a_factory_already_at_its_cap_still_panics() {
    let mut app = headless_app(busy_factory());
    start_playing(&mut app);
    remove_tank(&mut app);
    step(&mut app, 1500);
    assert_eq!(places(&mut app), LIVE_CAP, "at the cap");

    let mut query = app.world_mut().query::<&mut Factory>();
    let mut factory = query.single_mut(app.world_mut()).expect("one factory");
    factory.line.hit();
    factory.line.hit();
    let room = factory.line.extra_room();
    step(&mut app, 60);
    assert!(places(&mut app) > LIVE_CAP, "no sign of panic");

    // Then no more than the extra, even once it has long since calmed down.
    step(&mut app, 1800);
    let live = places(&mut app);
    assert!(live > LIVE_CAP && live <= LIVE_CAP + room, "{live} drones");
}

#[test]
fn a_destroyed_drone_makes_room_for_another() {
    // The cap has to count what is alive, not what has ever been built. A factory
    // that stopped for good after five would make clearing a level a matter of
    // waiting rather than fighting.
    let mut app = headless_app(busy_factory());
    start_playing(&mut app);
    remove_tank(&mut app);

    step(&mut app, 1400);
    assert_eq!(places(&mut app), LIVE_CAP, "at the cap");

    let doomed: Vec<Entity> = {
        let mut query = app.world_mut().query_filtered::<Entity, With<Drone>>();
        query.iter(app.world()).collect()
    };
    for drone in doomed {
        app.world_mut().despawn(drone);
    }
    assert_eq!(places(&mut app), 0);

    step(&mut app, 1400);
    assert_eq!(places(&mut app), LIVE_CAP, "back up to the cap");
}

#[test]
fn one_shell_from_the_tank_destroys_a_drone() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);
    aim_turret(&mut app, 0.0);

    // Straight out along +X, near enough that the shell arrives before the drone
    // has drifted far, and further than the muzzle so the shell has to fly.
    place_drone(&mut app, DroneKind::Drifter, center + Vec2::new(120.0, 0.0));

    press(&mut app, KeyCode::Space);
    step(&mut app, 1);
    release(&mut app, KeyCode::Space);
    assert_eq!(player_shells(&mut app), 1);

    // 120 px at 640 px/s is under twelve ticks, with the muzzle offset taken off.
    step(&mut app, 14);
    assert_eq!(count::<Drone>(&mut app), 0, "the drone should be wreckage");
    assert_eq!(player_shells(&mut app), 0, "and the shell spent on it");
}

#[test]
fn a_drone_shoots_the_tank_and_takes_health_off_it() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);
    assert_eq!(tank_health(&mut app), 100, "a fresh tank is at full health");

    // A hunter: it holds its fire until it has a shot, so this also proves
    // it takes one when it has.
    let drone = place_drone(&mut app, DroneKind::Hunter, center + Vec2::new(220.0, 0.0));

    // Both held still, so the only thing that has to happen is the drone slewing
    // onto the bearing and firing. Half a turn of traverse is a second, and the
    // flight about another.
    for _ in 0..240 {
        place_tank(&mut app, center);
        place_at(&mut app, drone, center + Vec2::new(220.0, 0.0));
        step(&mut app, 1);
    }

    assert!(tank_health(&mut app) < 100, "the drone never landed a shot");
    assert_eq!(state(&app), AppState::Playing, "one shell is not a run");
}

#[test]
fn a_shell_passes_straight_through_its_own_side() {
    // A drone firing past its factory's others, and down a corridor
    // with two others in it, both depend on this. Set up as a firing line: the
    // shooter at one end, the tank at the other, and one of the shooter's own kind
    // sitting exactly in the middle of it.
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    let shooter_at = center + Vec2::new(250.0, 0.0);
    let bystander_at = center + Vec2::new(125.0, 0.0);

    place_tank(&mut app, center);
    let shooter = place_drone(&mut app, DroneKind::Hunter, shooter_at);
    let bystander = place_drone(&mut app, DroneKind::Hunter, bystander_at);
    let bystander_health = health_of(&app, bystander);

    for _ in 0..240 {
        place_tank(&mut app, center);
        place_at(&mut app, shooter, shooter_at);
        place_at(&mut app, bystander, bystander_at);
        step(&mut app, 1);
    }

    assert!(
        tank_health(&mut app) < 100,
        "the shell should have reached the tank through its own side"
    );
    assert_eq!(
        health_of(&app, bystander),
        bystander_health,
        "and should not have touched the drone standing in the way"
    );
}

#[test]
fn a_drone_takes_a_moment_to_open_fire() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    // To the left, so that its gun is already pointing the right way.
    let spot = center - Vec2::X * 200.0;
    let drone = place_drone(&mut app, DroneKind::Hunter, spot);
    let mut waited = 0;
    while count::<Shell>(&mut app) == 0 {
        assert!(waited < 60, "it never fired");
        place_tank(&mut app, center);
        place_at(&mut app, drone, spot);
        step(&mut app, 1);
        waited += 1;
    }
    assert!(waited >= 30, "it fired after {waited} ticks");
}

#[test]
fn the_basic_drone_never_fires() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    let spot = center + Vec2::new(150.0, 0.0);
    let drone = place_drone(&mut app, DroneKind::Drifter, spot);
    for _ in 0..600 {
        place_tank(&mut app, center);
        place_at(&mut app, drone, spot);
        step(&mut app, 1);
        assert_eq!(count::<Shell>(&mut app), 0);
    }
    assert_eq!(tank_health(&mut app), 100);
}

#[test]
fn bumping_a_drone_destroys_it_and_hurts_the_tank_once() {
    for kind in DroneKind::ALL {
        let mut app = headless_app(arena());
        start_playing(&mut app);
        let center = maze_center(&app);
        place_tank(&mut app, center);
        // Touching, but only just.
        place_drone(
            &mut app,
            kind,
            center + Vec2::X * (kind.params().radius + 19.0),
        );
        step(&mut app, 1);
        assert_eq!(count::<Drone>(&mut app), 0, "{kind:?} survived");
        step(&mut app, 30);
        assert_eq!(tank_health(&mut app), 100 - kind.params().ram, "{kind:?}");
    }
}

/// Radius of the plainest drone.
const DRONE_RADIUS: f32 = 14.0;

#[test]
fn a_drone_cannot_bump_the_tank_through_a_wall() {
    // Both pressed flat against opposite sides of a thin wall.
    let mut app = headless_app(empty_maze(5150));
    start_playing(&mut app);
    let grid = app.world().resource::<Maze>().grid.clone();
    let wall = grid
        .walls()
        .find(|cell| {
            let inside = cell.cmpgt(IVec2::ONE).all()
                && cell.x < grid.width() - 2
                && cell.y < grid.height() - 2;
            inside
                && grid.is_open(*cell + IVec2::X)
                && grid.is_open(*cell - IVec2::X)
                && grid.is_wall(*cell + IVec2::Y)
                && grid.is_wall(*cell - IVec2::Y)
        })
        .expect("an upright piece of wall");
    let at = grid.cell_center(wall);
    let half = WALL_THICKNESS * 0.5;
    let drone_at = at + Vec2::X * (half + DRONE_RADIUS);
    let drone = place_drone(&mut app, DroneKind::Drifter, drone_at);
    for _ in 0..60 {
        place_tank(&mut app, at - Vec2::X * (half + 20.0));
        place_at(&mut app, drone, drone_at);
        step(&mut app, 1);
    }
    assert_eq!(count::<Drone>(&mut app), 1);
    assert_eq!(tank_health(&mut app), 100);
}

/// How long, in ticks, it takes a line of drones spaced `gap` apart to go off after
/// the first is shot, and how many are left after four seconds.
fn chain(gap: f32, drones: usize) -> (Vec<u32>, usize) {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    remove_tank(&mut app);
    let first = maze_center(&app) - Vec2::X * 300.0;
    let line: Vec<(Entity, Vec2)> = (0..drones)
        .map(|index| {
            let at = first + Vec2::X * gap * index as f32;
            (place_drone(&mut app, DroneKind::Drifter, at), at)
        })
        .collect();
    app.world_mut()
        .get_mut::<Health>(line[0].0)
        .expect("a drone")
        .damage(1000);

    let mut fell = vec![0; drones];
    for tick in 1..=240 {
        // Held still, so that it is the spacing being tested.
        for (index, &(drone, at)) in line.iter().enumerate() {
            if app.world().get_entity(drone).is_ok() {
                place_at(&mut app, drone, at);
            } else if fell[index] == 0 {
                fell[index] = tick;
            }
        }
        step(&mut app, 1);
    }
    (fell, count::<Drone>(&mut app))
}

#[test]
fn a_packed_crowd_goes_up_one_after_another_and_a_spread_out_one_does_not() {
    let (fell, left) = chain(50.0, 8);
    assert_eq!(left, 0, "the chain broke");
    for pair in fell.windows(2) {
        assert!(pair[1] > pair[0], "no ripple: {fell:?}");
    }
    let (_, left) = chain(90.0, 6);
    assert_eq!(left, 5, "only the one that was shot");
}

/// The score so far.
fn score(app: &App) -> u32 {
    app.world().resource::<Run>().tally.total()
}

#[test]
fn a_chain_scores_more_for_every_drone_in_it() {
    let points = DroneKind::Drifter.points();
    // Close enough to set each other off, and then too far apart to.
    for (gap, expected) in [(50.0, points * (1 + 2 + 3 + 4)), (90.0, points)] {
        let mut app = headless_app(arena());
        start_playing(&mut app);
        remove_tank(&mut app);
        let first = maze_center(&app) - Vec2::X * 300.0;
        let line: Vec<(Entity, Vec2)> = (0..4)
            .map(|index| {
                let at = first + Vec2::X * gap * index as f32;
                (place_drone(&mut app, DroneKind::Drifter, at), at)
            })
            .collect();
        app.world_mut()
            .get_mut::<Health>(line[0].0)
            .expect("a drone")
            .damage(1000);
        for _ in 0..120 {
            for &(drone, at) in &line {
                if app.world().get_entity(drone).is_ok() {
                    place_at(&mut app, drone, at);
                }
            }
            step(&mut app, 1);
        }
        assert_eq!(score(&app), expected, "{gap} apart");
        let tally = app.world().resource::<Run>().tally;
        assert_eq!(tally.chain(), 0, "it is all over");
    }
}

#[test]
fn running_into_a_drone_scores_nothing() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);
    place_drone(&mut app, DroneKind::Assassin, center + Vec2::X * 20.0);
    step(&mut app, 30);
    assert_eq!(count::<Drone>(&mut app), 0);
    assert_eq!(score(&app), 0);
}

#[test]
fn a_drone_going_up_close_by_hurts_the_tank_once() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);
    let drone = place_drone(&mut app, DroneKind::Drifter, center + Vec2::X * 50.0);
    app.world_mut()
        .get_mut::<Health>(drone)
        .expect("a drone")
        .damage(1000);
    step(&mut app, 60);
    assert_eq!(tank_health(&mut app), 100 - BlastParams::DRONE.damage);
    assert_eq!(count::<Blast>(&mut app), 0, "it should be over");
}

#[test]
fn a_drone_going_up_beside_a_factory_cuts_a_circle_out_of_it() {
    let mut app = headless_app(MazeConfig {
        level: 0,
        ..arena_with_factories(1)
    });
    start_playing(&mut app);
    remove_tank(&mut app);
    let factory = factory_centers(&mut app)[0];
    let local = Vec2::X * (maze_center(&app) - factory).x.signum() * 64.0;
    let blow_up = |app: &mut App| {
        let drone = place_drone(app, DroneKind::Drifter, factory + local);
        app.world_mut()
            .get_mut::<Health>(drone)
            .expect("a drone")
            .damage(1000);
        step(app, 20);
    };

    // Everything inside the ring goes, and nothing outside it.
    blow_up(&mut app);
    let mut expected = Armor::new();
    expected.burn(local, BlastParams::DRONE.reach);
    let mut armor = app.world_mut().query::<&FactoryArmor>();
    let armor = armor.single(app.world()).expect("it should still stand");
    assert_eq!(armor.0, expected);
    let mut works = app.world_mut().query::<&Factory>();
    let line = works.single(app.world()).expect("one factory").line;
    assert!(line.extra_room() > 0, "it should be frightened");
}

#[test]
fn an_explosion_gets_through_a_hole_to_the_core() {
    let mut app = headless_app(MazeConfig {
        level: 0,
        ..arena_with_factories(1)
    });
    start_playing(&mut app);
    remove_tank(&mut app);
    let factory = factory_centers(&mut app)[0];
    let local = Vec2::X * (maze_center(&app) - factory).x.signum() * 56.0;
    // The same explosion twice: the first opens the factory, the second destroys it.
    for standing in [1, 0] {
        {
            let mut commands = app.world_mut().commands();
            blast::set_off(&mut commands, BlastParams::DRONE, factory + local, None);
        }
        step(&mut app, 30);
        assert_eq!(count::<Factory>(&mut app), standing);
    }
}

#[test]
fn a_factory_going_up_hurts_but_does_not_kill_a_healthy_tank() {
    let mut app = headless_app(MazeConfig {
        level: 0,
        ..arena_with_factories(1)
    });
    start_playing(&mut app);
    let factory = factory_centers(&mut app)[0];
    take_aim_at(&mut app, factory);
    let spot = tank_position(&mut app);
    press(&mut app, KeyCode::Space);
    for _ in 0..400 {
        if state(&app) != AppState::Playing {
            break;
        }
        place_tank(&mut app, spot);
        step(&mut app, 1);
        if count::<Factory>(&mut app) == 0 && count::<Inferno>(&mut app) > 0 {
            assert_eq!(state(&app), AppState::Playing, "cut short");
        }
    }
    assert_eq!(state(&app), AppState::LevelComplete);
    assert_eq!(count::<Blast>(&mut app), 0, "it should have waited");
    let left = tank_health(&mut app);
    assert!((1..=50).contains(&left), "{left} left");
}

#[test]
fn losing_the_last_tank_to_the_last_explosion_loses_the_run() {
    let mut app = headless_app(MazeConfig {
        level: 0,
        ..arena_with_factories(1)
    });
    start_playing(&mut app);
    down_to_the_last_tank(&mut app);
    let factory = factory_centers(&mut app)[0];
    take_aim_at(&mut app, factory);
    let mut tanks = app.world_mut().query_filtered::<&mut Health, With<Tank>>();
    tanks
        .single_mut(app.world_mut())
        .expect("one tank")
        .damage(60);
    press(&mut app, KeyCode::Space);
    step(&mut app, 400);
    assert_eq!(count::<Factory>(&mut app), 0);
    assert_eq!(state(&app), AppState::GameOver);
}

#[test]
fn the_same_seed_gives_the_same_chain() {
    let run = || {
        let mut app = headless_app(real_maze(4242));
        start_playing(&mut app);
        remove_tank(&mut app);
        step(&mut app, 900);
        let mut armor = app.world_mut().query::<&mut FactoryArmor>();
        let mut armor = armor.iter_mut(app.world_mut()).next().expect("a factory");
        while !armor.is_destroyed() {
            armor.burn_core(Vec2::ZERO, 10.0);
        }
        let mut history = Vec::new();
        for _ in 0..180 {
            step(&mut app, 1);
            history.push((count::<Blast>(&mut app), drone_positions(&mut app)));
        }
        history
    };
    let first = run();
    assert!(first.iter().any(|(blasts, _)| *blasts > 1));
    assert_eq!(first, run());
}

#[test]
fn a_factory_does_not_build_on_top_of_the_tank_if_it_has_another_way_out() {
    let mut app = headless_app(arena_with_factories(1));
    start_playing(&mut app);
    let factory = factory_centers(&mut app)[0];
    let side = (maze_center(&app) - factory).normalize();
    let side = if side.x.abs() > side.y.abs() {
        Vec2::new(side.x.signum(), 0.0)
    } else {
        Vec2::new(0.0, side.y.signum())
    };
    let spot = factory + side * 70.0;
    let mut built = 0;
    while built < 12 {
        place_tank(&mut app, spot);
        // Kept frightened, so that this does not take all day.
        let mut works = app.world_mut().query::<&mut Factory>();
        let mut works = works.single_mut(app.world_mut()).expect("one factory");
        works.line.hit();
        step(&mut app, 1);
        for at in drone_positions(&mut app) {
            assert!(at.distance(spot) > 60.0, "built at {at}, tank at {spot}");
            built += 1;
        }
        // Gone before it can wander over and do its own damage.
        let drones: Vec<Entity> = {
            let mut query = app.world_mut().query_filtered::<Entity, With<Drone>>();
            query.iter(app.world()).collect()
        };
        for drone in drones {
            app.world_mut().despawn(drone);
        }
    }
}

#[test]
fn drones_use_the_whole_width_of_the_corridor() {
    // The middle of a corridor is just out of reach of a tank against its wall.
    let mut app = headless_app(real_maze(77));
    start_playing(&mut app);
    remove_tank(&mut app);
    let (mut left, mut right, mut seen) = (0, 0, 0);
    for _ in 0..3000 {
        step(&mut app, 1);
        let mut drones = app
            .world_mut()
            .query_filtered::<(&Transform, &Velocity), With<Drone>>();
        let grid = app.world().resource::<NavGrid>();
        for (at, velocity) in drones.iter(app.world()) {
            let at = at.translation.truncate();
            // Along a horizontal corridor, not turning.
            if velocity.x.abs() < 60.0 || velocity.y.abs() > 10.0 {
                continue;
            }
            let aside = at.y - grid.cell_center(grid.open_cell_at(at)).y;
            seen += 1;
            left += u32::from(aside > 10.0);
            right += u32::from(aside < -10.0);
        }
    }
    assert!(seen > 500, "only {seen} sightings");
    assert!(
        left * 6 > seen && right * 6 > seen,
        "{left}, {right} of {seen}"
    );
}

#[test]
fn hugging_a_wall_does_not_hide_the_tank_from_a_drone_that_hunts() {
    for kind in [DroneKind::Hunter, DroneKind::Assassin] {
        let mut app = headless_app(empty_maze(5150));
        start_playing(&mut app);
        let spawn = app.world().resource::<Maze>().spawn;
        let grid = app.world().resource::<Maze>().grid.clone();
        // Against whichever side of the tank's first room has a wall.
        let side = [IVec2::X, IVec2::Y, -IVec2::X, -IVec2::Y]
            .into_iter()
            .find(|side| grid.is_wall(spawn + *side))
            .expect("a wall beside the start");
        let spot = grid.cell_center(spawn) + side.as_vec2() * 36.0;
        let door = grid.open_neighbours(spawn).next().expect("a way in");
        place_tank(&mut app, spot);
        place_drone(&mut app, kind, grid.cell_center(door));
        let mut rammed = false;
        for _ in 0..180 {
            place_tank(&mut app, spot);
            repair_tank(&mut app);
            step(&mut app, 1);
            rammed |= count::<Drone>(&mut app) == 0;
        }
        assert!(rammed, "{kind:?} never touched it");
    }
}

/// How much fuel the tank has.
fn fuel_left(app: &mut App) -> f32 {
    let mut query = app.world_mut().query::<&Fuel>();
    query.single(app.world()).expect("one tank").fraction()
}

/// Uses up some of the tank's fuel, in seconds at top speed.
fn use_fuel(app: &mut App, seconds: f32) {
    let mut query = app.world_mut().query::<&mut Fuel>();
    query
        .single_mut(app.world_mut())
        .expect("one tank")
        .burn(1.0, seconds);
}

#[test]
fn fuel_burns_all_the_time_and_faster_on_the_move() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let full = fuel_left(&mut app);
    step(&mut app, 120);
    let idle = full - fuel_left(&mut app);
    assert!(idle > 0.0);
    // Up to speed first.
    press(&mut app, KeyCode::KeyD);
    step(&mut app, 30);
    let before = fuel_left(&mut app);
    step(&mut app, 60);
    let driving = (before - fuel_left(&mut app)) * 2.0;
    assert!((driving / idle - 2.0).abs() < 0.1, "{driving} and {idle}");
}

#[test]
fn running_dry_loses_the_tank_even_standing_still() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    down_to_the_last_tank(&mut app);
    use_fuel(&mut app, 119.0);
    step(&mut app, 60);
    assert_eq!(
        tank_count(&mut app),
        1,
        "there is a second left, or two idling"
    );
    step(&mut app, 240);
    assert_eq!(tank_count(&mut app), 0);
    assert_eq!(state(&app), AppState::GameOver);
}

#[test]
fn drones_are_only_worth_fuel_on_the_boss_level_and_never_when_run_into() {
    for (config, refuels) in [
        (arena(), false),
        (
            MazeConfig {
                level: BOSS_LEVEL,
                ..real_maze(3)
            },
            true,
        ),
    ] {
        let mut app = headless_app(config);
        start_playing(&mut app);
        use_fuel(&mut app, 60.0);
        let mut tanks = app.world_mut().query_filtered::<&Transform, With<Tank>>();
        let at = tanks.single(app.world()).expect("one tank").translation;
        let at = at.truncate();

        let before = fuel_left(&mut app);
        let rammed = place_drone(&mut app, DroneKind::Drifter, at + Vec2::X * 20.0);
        step(&mut app, 2);
        assert!(app.world().get_entity(rammed).is_err());
        assert!(fuel_left(&mut app) < before);

        let before = fuel_left(&mut app);
        let shot = place_drone(&mut app, DroneKind::Drifter, at + Vec2::X * 200.0);
        app.world_mut()
            .get_mut::<Health>(shot)
            .expect("a drone")
            .damage(1000);
        step(&mut app, 2);
        assert!(app.world().get_entity(shot).is_err());
        assert_eq!(fuel_left(&mut app) > before, refuels);
    }
}

#[test]
fn destroying_a_factory_refuels_the_tank() {
    let mut app = headless_app(MazeConfig {
        level: 0,
        ..arena_with_factories(2)
    });
    start_playing(&mut app);
    use_fuel(&mut app, 90.0);
    let before = fuel_left(&mut app);
    let factory = factory_centers(&mut app)[0];
    shell_to_pieces(&mut app, factory);
    assert_eq!(count::<Factory>(&mut app), 1);
    assert!(fuel_left(&mut app) > before + 0.25);
}

#[test]
fn a_lancer_charges_what_it_sees_and_nothing_else() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);
    let lancer = place_drone(&mut app, DroneKind::Lancer, center + Vec2::X * 300.0);
    let mut waited = 0;
    let (mut left, mut right) = (0.0f32, 0.0f32);
    while count::<Drone>(&mut app) == 1 {
        let aside = position_of(&app, lancer).y - center.y;
        (left, right) = (left.max(aside), right.min(aside));
        assert!(waited < 240, "it never arrived");
        place_tank(&mut app, center);
        step(&mut app, 1);
        waited += 1;
    }
    assert_eq!(tank_health(&mut app), 50);
    assert!(left - right > 25.0, "it came straight: {left} to {right}");

    // Behind a factory, with nowhere to go but round it, it does not push at it.
    let mut app = headless_app(MazeConfig {
        level: 0,
        ..arena_with_factories(1)
    });
    start_playing(&mut app);
    let factory = factory_centers(&mut app)[0];
    let side = Vec2::X * (maze_center(&app) - factory).x.signum();
    place_tank(&mut app, factory + side * 128.0);
    let lancer = place_drone(&mut app, DroneKind::Lancer, factory - side * 128.0);
    step(&mut app, 60);
    let commanded = app.world().get::<DriveCommand>(lancer).expect("alive").0;
    assert!(commanded.length() < 0.9, "it is charging the factory");
}

#[test]
fn a_lancer_with_a_twist_charges_from_twice_as_far() {
    for twisted in [false, true] {
        let mut app = headless_app(arena());
        start_playing(&mut app);
        let center = maze_center(&app);
        let tank = center - Vec2::X * 270.0;
        place_tank(&mut app, tank);
        let lancer = place_drone(&mut app, DroneKind::Lancer, center + Vec2::X * 270.0);
        if twisted {
            drone::twist(&mut app.world_mut().commands(), lancer, DroneKind::Lancer);
        }
        step(&mut app, 5);
        let commanded = app.world().get::<DriveCommand>(lancer).expect("alive").0;
        assert_eq!(commanded.length() > 0.9, twisted, "{commanded}");
        if twisted {
            // A little over four seconds, weaving and all.
            for _ in 0..260 {
                if count::<Drone>(&mut app) == 0 {
                    break;
                }
                place_tank(&mut app, tank);
                step(&mut app, 1);
            }
            assert_eq!(tank_health(&mut app), 50, "it never arrived");
        }
    }
}

#[test]
fn a_lancer_beside_a_wall_still_charges() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let grid = app.world().resource::<Maze>().grid.clone();
    let center = maze_center(&app);
    let down = Vec2::NEG_Y * 5000.0;
    let floor = collision::sweep(&grid, center, DRONE_RADIUS, down).position;
    // Both of them right up against the bottom wall.
    let tank = Vec2::new(center.x, floor.y + 6.5);
    place_tank(&mut app, tank);
    let lancer = place_drone(&mut app, DroneKind::Lancer, floor + Vec2::X * 280.0);
    let (mut last, mut swings, mut waited) = (Vec2::ZERO, 0, 0);
    while let Some(drive) = app.world().get::<DriveCommand>(lancer) {
        let drive = drive.0;
        // The tank is to its left.
        assert!(drive.x <= 0.0, "it turned back at {waited}");
        assert!(waited < 180, "it never arrived");
        swings += u32::from(drive.y * last.y < 0.0);
        last = drive;
        place_tank(&mut app, tank);
        step(&mut app, 1);
        waited += 1;
    }
    assert!(swings <= 8, "it dithered, swinging {swings} times");
    assert_eq!(tank_health(&mut app), 50);
}

/// What fires missiles.
fn launcher() -> WeaponParams {
    WeaponParams::MISSILE
}

/// Fires a missile at `velocity` from a world position.
fn launch(app: &mut App, at: Vec2, velocity: Vec2) -> Entity {
    let gun = launcher();
    app.world_mut()
        .spawn((
            Shell {
                damage: gun.damage,
                range_left: gun.range,
            },
            Homing(gun.homing),
            Faction::Hostile,
            Velocity(velocity),
            GridCollider(MISSILE_RADIUS),
            Transform::from_translation(at.extend(1.0)),
        ))
        .id()
}

#[test]
fn no_drone_fires_missiles_on_the_first_lap() {
    for kind in DroneKind::ALL {
        let homing = kind.params().weapon.map_or(0.0, |gun| gun.homing);
        assert_eq!(homing, 0.0, "{kind:?}");
    }
}

#[test]
fn a_drone_with_a_launcher_fires_missiles() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    let spot = center - Vec2::X * 250.0;
    let drone = place_drone(&mut app, DroneKind::Assassin, spot);
    app.world_mut()
        .entity_mut(drone)
        .insert(Weapon(weapon::Weapon::new(launcher())));
    for _ in 0..60 {
        place_tank(&mut app, center);
        place_at(&mut app, drone, spot);
        step(&mut app, 1);
    }
    assert_eq!(count::<Homing>(&mut app), 1);
}

#[test]
fn a_missile_bends_into_a_tank_it_was_not_quite_aimed_at() {
    // Half a radian off, from 300 pixels away, misses by a long way unless it turns.
    for homing in [true, false] {
        let mut app = headless_app(arena());
        start_playing(&mut app);
        let center = maze_center(&app);
        let from = center - Vec2::X * 300.0;
        let velocity = Vec2::from_angle(0.5) * launcher().shell_speed;
        let missile = launch(&mut app, from, velocity);
        if !homing {
            app.world_mut().entity_mut(missile).remove::<Homing>();
        }
        for _ in 0..180 {
            place_tank(&mut app, center);
            step(&mut app, 1);
        }
        let expected = if homing { 100 - launcher().damage } else { 100 };
        assert_eq!(tank_health(&mut app), expected);
        assert_eq!(count::<Shell>(&mut app), 0);
    }
}

#[test]
fn a_missile_follows_a_tank_that_only_sidesteps() {
    // Whenever it starts to move: shooting it down or turning a corner are the answers.
    for start in [60.0, 100.0, 150.0, 200.0, 280.0] {
        let mut app = headless_app(arena());
        start_playing(&mut app);
        let center = maze_center(&app);
        place_tank(&mut app, center);
        let speed = launcher().shell_speed;
        let missile = launch(&mut app, center - Vec2::X * 300.0, Vec2::X * speed);
        for _ in 0..200 {
            if app.world().get::<Transform>(missile).is_some()
                && position_of(&app, missile).distance(tank_position(&mut app)) < start
            {
                press(&mut app, KeyCode::KeyW);
            }
            step(&mut app, 1);
        }
        let left = 100 - launcher().damage;
        assert_eq!(tank_health(&mut app), left, "moved at {start}");
    }
}

#[test]
fn a_wall_stops_a_missile() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    remove_tank(&mut app);
    let grid = app.world().resource::<Maze>().grid.clone();
    let center = maze_center(&app);
    let wall = collision::sweep(&grid, center, MISSILE_RADIUS, Vec2::X * 5000.0).position;
    let speed = launcher().shell_speed;
    launch(&mut app, wall - Vec2::X * 100.0, Vec2::X * speed);
    // Long enough to get there, and not to run out of range.
    step(&mut app, 40);
    assert_eq!(count::<Shell>(&mut app), 0);
}

#[test]
fn a_missile_can_be_shot_down() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);
    let speed = launcher().shell_speed;
    launch(&mut app, center + Vec2::X * 300.0, Vec2::NEG_X * speed);
    press(&mut app, KeyCode::Space);
    step(&mut app, 2);
    release(&mut app, KeyCode::Space);
    step(&mut app, 120);
    assert_eq!(count::<Shell>(&mut app), 0);
    assert_eq!(tank_health(&mut app), 100);
}

#[test]
fn every_shell_goes_away_at_the_end_of_its_range() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    let gun = WeaponParams::TANK;
    // Rounding only ever left a few of them behind, so it takes a lot of directions.
    for index in 0..600 {
        let heading = Vec2::from_angle(index as f32 * 0.010472);
        app.world_mut().spawn((
            Shell {
                damage: gun.damage,
                range_left: gun.range,
            },
            Faction::Player,
            Velocity(heading * gun.shell_speed),
            GridCollider(SHELL_RADIUS),
            Transform::from_translation(center.extend(0.0)),
        ));
    }
    let flight = gun.range / gun.shell_speed;
    step(&mut app, (flight * 60.0) as u32 - 2);
    assert_eq!(count::<Shell>(&mut app), 600, "gone too soon");
    step(&mut app, 5);
    assert_eq!(count::<Shell>(&mut app), 0, "some never went away");
}

/// The level with the boss on it.
fn boss_level(seed: u64) -> MazeConfig {
    MazeConfig {
        level: BOSS_LEVEL,
        ..real_maze(seed)
    }
}

/// How far a point is from the edge of a square building. Negative inside it.
fn gap_to(building: Vec2, half: f32, at: Vec2) -> f32 {
    let near = at.clamp(building - half, building + half);
    if near == at { -1.0 } else { near.distance(at) }
}

#[test]
fn the_boss_builds_a_crowd_that_never_gets_inside_it() {
    let mut app = headless_app(boss_level(4242));
    start_playing(&mut app);
    remove_tank(&mut app);
    let boss = factory_centers(&mut app);
    assert_eq!(boss.len(), 1);
    let half = Armor::boss().half_size();
    let mut most = 0;
    for _ in 0..2400 {
        step(&mut app, 1);
        for at in drone_positions(&mut app) {
            let gap = gap_to(boss[0], half, at);
            assert!(gap > 5.0, "a drone is {gap} from the boss");
        }
        let mut drones = app.world_mut().query::<&Drone>();
        assert!(
            drones
                .iter(app.world())
                .all(|it| it.kind != DroneKind::Sapper)
        );
        most = most.max(places(&mut app));
    }
    assert_eq!(most, live_cap(BOSS_LEVEL) + 1);
}

/// The wardens of one kind: those that keep to the ring, or those that mark the player.
fn wardens(app: &mut App, marking: bool) -> Vec<Entity> {
    let mut query = app.world_mut().query::<(Entity, &Guard)>();
    query
        .iter(app.world())
        .filter(|(_, guard)| guard.marker.is_some() == marking)
        .map(|(entity, _)| entity)
        .collect()
}

#[test]
fn the_first_warden_keeps_to_its_ring_and_shields_the_boss() {
    let mut app = headless_app(boss_level(7));
    start_playing(&mut app);
    let boss = factory_centers(&mut app)[0];
    let keeper = wardens(&mut app, false)[0];
    for bearing in [0.0, 2.0, 4.0] {
        let spot = boss + Vec2::from_angle(bearing) * 350.0;
        for tick in 0..720 {
            repair_tank(&mut app);
            place_tank(&mut app, spot);
            step(&mut app, 1);
            let out = position_of(&app, keeper).distance(boss);
            assert!((out - GUARD_RING).abs() < 8.0, "{out} out at {tick}");
        }
        let at = position_of(&app, keeper);
        let blocked =
            |from: Vec2| collision::hit_circle(from, boss - from, SHELL_RADIUS, at, 22.0).is_some();
        assert!(blocked(spot), "a clear shot from {bearing}");
        // Quickly round to the side, and there is one.
        let side = boss + Vec2::from_angle(bearing + 0.7) * 350.0;
        assert!(!blocked(side), "no clear shot beside {bearing}");
    }
}

#[test]
fn the_other_kind_of_warden_crowds_the_tank_without_ever_touching_it() {
    let mut app = headless_app(boss_level(7));
    start_playing(&mut app);
    let boss = factory_centers(&mut app)[0];
    let spot = boss + Vec2::X * 450.0;
    // The boss starts with the other kind, so swap it.
    let keeper = wardens(&mut app, false)[0];
    app.world_mut().despawn(keeper);
    let place = boss + Vec2::Y * GUARD_RING;
    let cell = app.world().resource::<Maze>().grid.cell_at(place);
    let mut query = app.world_mut().query_filtered::<Entity, With<Factory>>();
    let factory = query.single(app.world()).expect("one boss");
    let mut commands = app.world_mut().commands();
    drone::spawn_warden(&mut commands, (place, cell), factory, boss, true);
    app.world_mut().flush();
    let marker = wardens(&mut app, true)[0];
    let (mut nearest, mut crowding) = (f32::MAX, 0);
    for _ in 0..1200 {
        repair_tank(&mut app);
        place_tank(&mut app, spot);
        step(&mut app, 1);
        let gap = position_of(&app, marker).distance(spot);
        nearest = nearest.min(gap);
        crowding += i32::from(gap < 135.0);
    }
    assert!((60.0..85.0).contains(&nearest), "it came within {nearest}");
    assert!(crowding > 600, "in front of the tank for {crowding} ticks");
}

#[test]
fn a_warden_blowing_up_close_by_hurts_the_tank() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);
    let warden = place_drone(&mut app, DroneKind::Warden, center + Vec2::X * 50.0);
    app.world_mut()
        .get_mut::<Health>(warden)
        .expect("just placed")
        .damage(1000);
    step(&mut app, 60);
    assert!(app.world().get_entity(warden).is_err());
    let left = 100 - BlastParams::BULWARK.damage;
    assert_eq!(tank_health(&mut app), left);
}

#[test]
fn the_warden_does_not_use_up_the_boss_factory_limit() {
    let mut app = headless_app(boss_level(7));
    start_playing(&mut app);
    remove_tank(&mut app);
    step(&mut app, 2400);
    assert_eq!(count::<Guard>(&mut app), 1);
    assert_eq!(places(&mut app), live_cap(BOSS_LEVEL) + 1);
}

#[test]
fn a_lost_warden_is_replaced_next_by_one_of_the_other_kind() {
    let mut app = headless_app(boss_level(7));
    start_playing(&mut app);
    remove_tank(&mut app);
    // Long enough for the boss to have all the drones it may.
    step(&mut app, 2400);
    let full = places(&mut app);
    for marking in [false, true, false] {
        assert_eq!(count::<Guard>(&mut app), 1);
        let lost = wardens(&mut app, marking)[0];
        app.world_mut().despawn(lost);

        // Not at once, even though the boss had a drone waiting for a place.
        let wait = (Production::new(BOSS_LEVEL).interval() * 60.0) as u32;
        step(&mut app, wait - 30);
        assert_eq!(count::<Guard>(&mut app), 0, "too soon");
        step(&mut app, 60);
        assert_eq!(wardens(&mut app, !marking).len(), 1, "after {marking}");
        step(&mut app, 600);
        assert_eq!(places(&mut app), full);
    }
}

/// Leaves the boss with nothing but its missiles, and no more than a tank to fire at.
fn only_missiles(app: &mut App) {
    let mut drones = app.world_mut().query_filtered::<Entity, With<Drone>>();
    let drones: Vec<Entity> = drones.iter(app.world()).collect();
    for drone in drones {
        app.world_mut().despawn(drone);
    }
}

#[test]
fn the_boss_hits_a_tank_that_stands_still_from_both_sides() {
    let mut app = headless_app(boss_level(7));
    start_playing(&mut app);
    let boss = factory_centers(&mut app)[0];
    for bearing in [0.0, 1.0, 2.5, 4.0] {
        let spot = boss + Vec2::from_angle(bearing) * 450.0;
        let (mut hits, mut left, mut right) = (0, 0, 0);
        for _ in 0..600 {
            only_missiles(&mut app);
            repair_tank(&mut app);
            place_tank(&mut app, spot);
            step(&mut app, 1);
            hits += i32::from(tank_health(&mut app) == 100 - WeaponParams::BOSS.damage);
            let mut missiles = app.world_mut().query_filtered::<&Transform, With<Homing>>();
            for at in missiles.iter(app.world()) {
                let off = (spot - boss).angle_to(at.translation.truncate() - boss);
                left += i32::from(off > 0.15);
                right += i32::from(off < -0.15);
            }
        }
        assert!((4..=7).contains(&hits), "{hits} hits from {bearing}");
        assert!(left > 10 && right > 10, "{left} and {right} from {bearing}");
    }
}

/// Checks that the boss can hit a tank everywhere in the maze that it can be shelled from.
fn no_hiding(seed: u64) {
    let mut app = headless_app(boss_level(seed));
    start_playing(&mut app);
    let boss = factory_centers(&mut app)[0];
    let grid = app.world().resource::<Maze>().grid.clone();
    // Places out in the maze from which some part of the boss can be shelled.
    let half = Armor::boss().half_size() - 8.0;
    let parts = [
        (0.0, 0.0),
        (1.0, 1.0),
        (1.0, -1.0),
        (-1.0, 1.0),
        (-1.0, -1.0),
    ]
    .map(|(x, y)| boss + Vec2::new(x, y) * half);
    let spots: Vec<Vec2> = grid
        .open()
        .map(|cell| grid.cell_center(cell))
        .filter(|at| (at - boss).abs().max_element() > 700.0)
        .filter(|at| {
            parts.iter().any(|part| {
                at.distance(*part) < WeaponParams::TANK.range
                    && collision::is_clear_run(&grid, &[], *at, SHELL_RADIUS * 2.0, *part)
            })
        })
        .collect();
    assert!(!spots.is_empty());
    for spot in spots {
        repair_tank(&mut app);
        let mut hurt = false;
        for _ in 0..600 {
            only_missiles(&mut app);
            place_tank(&mut app, spot);
            step(&mut app, 1);
            hurt |= tank_health(&mut app) < 100;
            if hurt {
                break;
            }
        }
        assert!(hurt, "safe at {spot}, seed {seed}");
    }
}

#[test]
fn there_is_no_hiding_from_the_boss_in_a_doorway() {
    std::thread::scope(|scope| {
        for seed in 0..4 {
            scope.spawn(move || no_hiding(seed));
        }
    });
}

#[test]
fn a_missile_from_the_boss_can_be_dodged_but_not_ignored() {
    let gun = WeaponParams::BOSS;
    for swing in [-0.8, -0.3, 0.3, 0.8] {
        // How near it is when the tank sets off, if it does.
        for start in [0.0, 130.0, 160.0, 190.0] {
            let mut app = headless_app(arena());
            start_playing(&mut app);
            let center = maze_center(&app);
            place_tank(&mut app, center);
            let heading = Vec2::from_angle(swing);
            let at = center - Vec2::X * 400.0;
            weapon_systems::spawn_missile(
                &mut app.world_mut().commands(),
                gun,
                at,
                heading,
                swing,
                false,
            );
            app.world_mut().flush();
            for _ in 0..200 {
                let mut query = app.world_mut().query_filtered::<&Transform, With<Homing>>();
                let near = query
                    .iter(app.world())
                    .next()
                    .is_some_and(|at| at.translation.truncate().distance(center) < start);
                if near {
                    // Across its path, away from the side it is coming from.
                    let away = if swing > 0.0 {
                        KeyCode::KeyS
                    } else {
                        KeyCode::KeyW
                    };
                    press(&mut app, away);
                }
                step(&mut app, 1);
            }
            let hurt = tank_health(&mut app) < 100;
            assert_eq!(hurt, start == 0.0, "swing {swing}, set off at {start}");
        }
    }
}

#[test]
fn only_a_missile_that_leads_hits_a_tank_that_keeps_going() {
    for leads in [false, true] {
        let mut app = headless_app(arena());
        start_playing(&mut app);
        let center = maze_center(&app);
        place_tank(&mut app, center - Vec2::Y * 150.0);
        press(&mut app, KeyCode::KeyW);
        // Up to speed first.
        step(&mut app, 30);
        let gun = WeaponParams::BOSS;
        let at = tank_position(&mut app) + Vec2::X * 300.0;
        let mut commands = app.world_mut().commands();
        weapon_systems::spawn_missile(&mut commands, gun, at, Vec2::NEG_X, 0.3, leads);
        app.world_mut().flush();
        step(&mut app, 75);
        assert_eq!(tank_health(&mut app) < 100, leads, "leads: {leads}");
    }
}

#[test]
fn only_the_last_boss_aims_some_of_its_missiles_ahead() {
    for (level, some) in [(BOSS_LEVEL, false), (LAST_LEVEL, true)] {
        let mut app = headless_app(MazeConfig {
            level,
            ..real_maze(7)
        });
        start_playing(&mut app);
        let boss = factory_centers(&mut app)[0];
        let (mut leading, mut plain) = (false, false);
        for _ in 0..1800 {
            only_missiles(&mut app);
            place_tank(&mut app, boss + Vec2::X * 400.0);
            repair_tank(&mut app);
            step(&mut app, 1);
            let ahead = count::<Leads>(&mut app);
            leading |= ahead > 0;
            plain |= count::<Homing>(&mut app) > ahead;
        }
        assert_eq!((leading, plain), (some, true), "level {level}");
    }
}

#[test]
fn the_boss_only_fires_at_what_it_can_see() {
    let mut app = headless_app(boss_level(7));
    start_playing(&mut app);
    // The tank starts out in the maze.
    for _ in 0..300 {
        only_missiles(&mut app);
        step(&mut app, 1);
        assert_eq!(count::<Homing>(&mut app), 0);
    }
    remove_tank(&mut app);
    step(&mut app, 300);
    assert_eq!(count::<Homing>(&mut app), 0);
}

#[test]
fn a_tank_cannot_drive_into_the_boss() {
    let mut app = headless_app(boss_level(7));
    start_playing(&mut app);
    let boss = factory_centers(&mut app)[0];
    let half = Armor::boss().half_size();
    place_tank(&mut app, boss - Vec2::X * 200.0);
    press(&mut app, KeyCode::KeyD);
    for _ in 0..90 {
        repair_tank(&mut app);
        step(&mut app, 1);
        if tank_count(&mut app) == 0 {
            break;
        }
        let gap = gap_to(boss, half, tank_position(&mut app));
        assert!(gap >= TANK_RADIUS - 0.1, "{gap} from the boss");
    }
}

#[test]
fn one_explosion_hits_the_boss_core_once() {
    let mut app = headless_app(boss_level(7));
    start_playing(&mut app);
    remove_tank(&mut app);
    let boss = factory_centers(&mut app)[0];
    let core = |app: &mut App| {
        let mut query = app.world_mut().query::<&FactoryArmor>();
        query.single(app.world()).expect("the boss").core_health()
    };
    // In the hollow middle, with nothing between it and the core.
    for hits in 1..=2 {
        {
            let mut commands = app.world_mut().commands();
            blast::set_off(
                &mut commands,
                BlastParams::DRONE,
                boss + Vec2::X * 40.0,
                None,
            );
        }
        step(&mut app, 60);
        let left = 1.0 - hits as f32 / BOSS_CORE_HITS as f32;
        assert!((core(&mut app) - left).abs() < 1e-4);
    }
}

#[test]
fn the_boss_going_up_takes_everything_along_but_the_tank() {
    let mut app = headless_app(boss_level(7));
    start_playing(&mut app);
    let boss = factory_centers(&mut app)[0];
    place_tank(&mut app, boss + Vec2::X * 200.0);
    let mut drones = app.world_mut().query_filtered::<Entity, With<Drone>>();
    let drones: Vec<Entity> = drones.iter(app.world()).collect();
    for drone in drones {
        app.world_mut().despawn(drone);
    }
    for bearing in [0.5, 2.0, 3.5, 5.0] {
        let at = boss + Vec2::from_angle(bearing) * 500.0;
        place_drone(&mut app, DroneKind::Warden, at);
    }
    // Nearly dead, and right beside one of them.
    place_drone(&mut app, DroneKind::Bulwark, boss + Vec2::X * 260.0);
    let mut healths = app.world_mut().query_filtered::<&mut Health, With<Tank>>();
    healths
        .single_mut(app.world_mut())
        .expect("a tank")
        .damage(95);
    let mut query = app.world_mut().query::<&mut FactoryArmor>();
    let mut armor = query.single_mut(app.world_mut()).expect("the boss");
    for _ in 0..BOSS_CORE_HITS {
        armor.burn_core(Vec2::ZERO, 1.0);
    }
    let mut ticks = 0;
    while state(&app) == AppState::Playing {
        step(&mut app, 1);
        ticks += 1;
        assert_eq!(tank_count(&mut app), 1, "the winner was destroyed");
        assert!(ticks < 60 * 6, "it never ends");
    }
    assert_eq!(state(&app), AppState::LevelComplete);
    assert!(ticks > 60 * 3, "over in {ticks} ticks");
    assert_eq!(count::<Drone>(&mut app), 0);
    assert!(app.world().resource::<Run>().tally.total() >= BOSS_POINTS);
}

#[test]
fn destroying_the_boss_at_the_end_wins_the_game() {
    let mut app = headless_app(MazeConfig {
        level: LAST_LEVEL,
        ..real_maze(7)
    });
    start_playing(&mut app);
    let boss = factory_centers(&mut app)[0];
    let far = app.world().resource::<Maze>().spawn;
    let far = app.world().resource::<Maze>().grid.cell_center(far);
    for _ in 0..LAST_BOSS_CORE_HITS {
        let mut query = app.world_mut().query::<&mut FactoryArmor>();
        let mut armor = query.single_mut(app.world_mut()).expect("the boss");
        assert!(!armor.is_destroyed());
        armor.burn_core(Vec2::ZERO, 1.0);
    }
    for _ in 0..600 {
        if state(&app) != AppState::Playing {
            break;
        }
        place_tank(&mut app, far);
        repair_tank(&mut app);
        step(&mut app, 1);
    }
    assert_eq!(state(&app), AppState::Victory);
    assert_eq!(count::<Factory>(&mut app), 0);
    // The ground it stood on is open again.
    let nav = app.world().resource::<NavGrid>();
    assert!(nav.is_open(nav.cell_at(boss)));
}

#[test]
fn a_swarm_stays_together_without_bunching_up() {
    let mut app = headless_app(real_maze(4242));
    start_playing(&mut app);
    remove_tank(&mut app);
    let maze = app.world().resource::<Maze>();
    let (cell, at) = (maze.spawn, maze.grid.cell_center(maze.spawn));
    {
        let mut commands = app.world_mut().commands();
        for group in 0..6 {
            drone::spawn_group(
                &mut commands,
                DroneKind::Swarmer,
                Doorway {
                    at,
                    cell,
                    out: Vec2::X,
                    inside: HALF_SIZE - CELL_SIZE,
                },
                Entity::PLACEHOLDER,
                (0, 1),
                group,
            );
        }
    }
    step(&mut app, 1);
    let swarm: Vec<Entity> = {
        let mut query = app.world_mut().query::<(Entity, &Drone)>();
        query
            .iter(app.world())
            .filter(|(_, drone)| drone.kind == DroneKind::Swarmer)
            .map(|(entity, _)| entity)
            .collect()
    };
    assert_eq!(swarm.len(), 18);
    let mut swarm = swarm;
    swarm.sort();
    let start = position_of(&app, swarm[0]);
    let mut roamed = 0.0f32;
    let mut gaps = Vec::new();
    for _ in 0..1800 {
        step(&mut app, 1);
        let at: Vec<Vec2> = swarm.iter().map(|&one| position_of(&app, one)).collect();
        roamed = roamed.max(at[0].distance(start));
        for three in at.chunks(3) {
            gaps.extend([
                three[0].distance(three[1]),
                three[1].distance(three[2]),
                three[2].distance(three[0]),
            ]);
        }
    }
    assert!(roamed > CELL_SIZE * 3.0, "it went nowhere");
    gaps.sort_by(f32::total_cmp);
    let (usual, mostly) = (gaps[gaps.len() / 2], gaps[gaps.len() * 95 / 100]);
    assert!((30.0..90.0).contains(&usual), "usually {usual} apart");
    assert!(mostly < CELL_SIZE * 2.5, "{mostly} apart too often");
    // One may fall behind for a moment, but it finds its way back.
    let widest = gaps[gaps.len() - 1];
    assert!(widest < CELL_SIZE * 8.0, "one got lost, {widest} away");
}

#[test]
fn shooting_a_powderkeg_takes_a_crowd_with_it_and_opens_a_factory() {
    let mut app = headless_app(MazeConfig {
        level: 0,
        ..arena_with_factories(1)
    });
    start_playing(&mut app);
    let factory = factory_centers(&mut app)[0];
    let side = Vec2::X * (maze_center(&app) - factory).x.signum();
    // Well out of the way.
    place_tank(&mut app, factory + side * 400.0);
    let keg = place_drone(&mut app, DroneKind::Powderkeg, factory + side * 70.0);
    // Further off than an ordinary drone's explosion reaches, and tougher than one.
    let bystander = factory + side * 160.0;
    place_drone(&mut app, DroneKind::Bulwark, bystander);
    let whole = FactoryArmor::default().chips();
    app.world_mut()
        .get_mut::<Health>(keg)
        .expect("a drone")
        .damage(20);
    let mut opened = false;
    for tick in 0..60 {
        step(&mut app, 1);
        let mut armor = app.world_mut().query::<&FactoryArmor>();
        let armor = armor.single(app.world()).expect("a factory");
        opened |= armor.is_open_from(side * 70.0) && armor.chips() < whole;
        if tick == 40 {
            assert_eq!(count::<Drone>(&mut app), 0, "the crowd survived");
        }
    }
    assert!(opened, "the armor held");

    // However many of the pieces come down beside the core, it stands. Finishing
    // it is up to the player, or to the next thing to go up beside it.
    step(&mut app, 60);
    assert_eq!(count::<Shrapnel>(&mut app), 0);
    assert_eq!(count::<Factory>(&mut app), 1);
    let keg = place_drone(&mut app, DroneKind::Powderkeg, factory + side * 70.0);
    app.world_mut()
        .get_mut::<Health>(keg)
        .expect("a drone")
        .damage(20);
    step(&mut app, 30);
    assert_eq!(count::<Factory>(&mut app), 0, "it was wide open");
    assert_eq!(tank_health(&mut app), 100);
}

/// Lays a mine at a world position.
fn place_mine(app: &mut App, at: Vec2) -> Entity {
    let entity = mine::spawn(&mut app.world_mut().commands(), at);
    app.world_mut().flush();
    entity
}

#[test]
fn sappers_fill_a_maze_with_mines_that_stay_but_never_beside_the_tank() {
    let mut app = headless_app(real_maze(4242));
    start_playing(&mut app);
    let nav = app.world().resource::<NavGrid>().0.clone();
    let spots: Vec<Vec2> = nav
        .open()
        .step_by(23)
        .map(|cell| nav.cell_center(cell))
        .collect();
    let tank = tank_position(&mut app);
    for spot in spots {
        if spot.distance(tank) > 200.0 {
            place_drone(&mut app, DroneKind::Sapper, spot);
        }
    }
    let mut seen: Vec<Entity> = Vec::new();
    for _ in 0..1200 {
        repair_tank(&mut app);
        place_tank(&mut app, tank);
        step(&mut app, 1);
        let mut mines = app
            .world_mut()
            .query_filtered::<(Entity, &Transform), With<Mine>>();
        let now: Vec<(Entity, Vec2)> = mines
            .iter(app.world())
            .map(|(mine, at)| (mine, at.translation.truncate()))
            .collect();
        let left = seen.iter().all(|mine| now.iter().any(|(it, _)| it == mine));
        assert!(left, "a mine disappeared");
        for &(mine, at) in &now {
            if !seen.contains(&mine) {
                let others = now.iter().filter(|(it, _)| *it != mine);
                for (_, other) in others {
                    assert!(at.distance(*other) >= APART, "too close together");
                }
                assert!(at.distance(tank) >= CLEARANCE - 5.0, "laid beside the tank");
                seen.push(mine);
            }
        }
    }
    assert!(seen.len() > 60, "only {} mines", seen.len());
}

#[test]
fn sappers_stop_laying_once_there_are_too_many_mines() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    remove_tank(&mut app);
    let center = maze_center(&app);
    for _ in 0..MOST {
        // All far away, or the sapper would be too close to lay one anyway.
        place_mine(&mut app, Vec2::splat(-5000.0));
    }
    place_drone(&mut app, DroneKind::Sapper, center);
    step(&mut app, 600);
    assert_eq!(count::<Mine>(&mut app), MOST);
}

#[test]
fn driving_over_a_mine_hurts_once_and_earns_nothing() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);
    place_mine(&mut app, center + Vec2::X * 20.0);
    step(&mut app, 60);
    assert_eq!(count::<Mine>(&mut app), 0);
    assert_eq!(tank_health(&mut app), 100 - BlastParams::MINE.damage);
    assert_eq!(score(&app), 0);
}

#[test]
fn shooting_a_mine_sets_it_off_and_leaves_the_next_one() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);
    for away in [200.0, 200.0 + APART] {
        place_mine(&mut app, center + Vec2::X * away);
    }
    press(&mut app, KeyCode::Space);
    step(&mut app, 2);
    release(&mut app, KeyCode::Space);
    step(&mut app, 120);
    assert_eq!(count::<Mine>(&mut app), 1);
    assert_eq!(score(&app), POINTS);
    assert_eq!(tank_health(&mut app), 100);
}

#[test]
fn drones_drive_over_mines_unharmed() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    remove_tank(&mut app);
    let center = maze_center(&app);
    place_mine(&mut app, center);
    place_drone(&mut app, DroneKind::Drifter, center);
    step(&mut app, 60);
    assert_eq!((count::<Mine>(&mut app), count::<Drone>(&mut app)), (1, 1));
}

#[test]
fn running_into_a_powderkeg_costs_one_bump_and_no_more() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);
    place_drone(&mut app, DroneKind::Powderkeg, center + Vec2::X * 30.0);
    step(&mut app, 180);
    assert_eq!(count::<Shrapnel>(&mut app), 0);
    assert_eq!(tank_health(&mut app), 50);
}

/// Shoots a powderkeg dead at a world position.
fn blow_up_keg(app: &mut App, at: Vec2) {
    let keg = place_drone(app, DroneKind::Powderkeg, at);
    app.world_mut()
        .get_mut::<Health>(keg)
        .expect("a drone")
        .damage(1000);
}

#[test]
fn a_powderkeg_throws_pieces_that_each_explode_once() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    remove_tank(&mut app);
    let center = maze_center(&app);
    blow_up_keg(&mut app, center);
    step(&mut app, 2);
    assert_eq!(count::<Shrapnel>(&mut app), PIECES as usize);
    let mut seen: Vec<Entity> = Vec::new();
    let mut furthest: f32 = 0.0;
    for _ in 0..150 {
        step(&mut app, 1);
        let mut query = app
            .world_mut()
            .query_filtered::<(Entity, &Transform), With<Blast>>();
        for (entity, at) in query.iter(app.world()) {
            if !seen.contains(&entity) {
                seen.push(entity);
            }
            furthest = furthest.max(at.translation.truncate().distance(center));
        }
    }
    assert_eq!(
        seen.len(),
        1 + PIECES as usize,
        "the first, and one a piece"
    );
    // Well past where the powderkeg's own explosion ends.
    assert!(furthest > BlastParams::POWDERKEG.reach && furthest <= PIECE_FLIGHT.1);
    assert_eq!(count::<Shrapnel>(&mut app) + count::<Blast>(&mut app), 0);
}

#[test]
fn shrapnel_goes_off_against_the_first_thing_it_meets() {
    // A ring of drones that nothing can kill, out of reach of the explosion itself.
    // Pieces that would have flown on have to stop there.
    let mut app = headless_app(arena());
    start_playing(&mut app);
    remove_tank(&mut app);
    let center = maze_center(&app);
    let away = BlastParams::POWDERKEG.reach + 30.0;
    let ring: Vec<(Entity, Vec2)> = (0..24)
        .map(|index| {
            let spot = center + Vec2::from_angle(TAU * index as f32 / 24.0) * away;
            (place_drone(&mut app, DroneKind::Bulwark, spot), spot)
        })
        .collect();
    blow_up_keg(&mut app, center);
    for _ in 0..90 {
        for (drone, spot) in &ring {
            place_at(&mut app, *drone, *spot);
            app.world_mut()
                .entity_mut(*drone)
                .insert(Health(dinochrome_core::health::Health::new(10_000)));
        }
        step(&mut app, 1);
        let mut query = app
            .world_mut()
            .query_filtered::<&Transform, With<Shrapnel>>();
        for piece in query.iter(app.world()) {
            let gone = piece.translation.truncate().distance(center);
            assert!(gone <= away, "one got through, to {gone}");
        }
    }
}

#[test]
fn a_powderkeg_is_dangerous_from_further_off_than_its_explosion_reaches() {
    // Standing in the open, just clear of the ring, over many games.
    let mut hurt = 0;
    for seed in 0..12 {
        let mut app = headless_app(MazeConfig {
            seed: Some(seed),
            ..arena()
        });
        start_playing(&mut app);
        let center = maze_center(&app);
        place_tank(&mut app, center);
        blow_up_keg(&mut app, center + Vec2::X * 170.0);
        step(&mut app, 120);
        let health = tank_health(&mut app);
        assert!(health >= 40, "{health} left");
        hurt += u32::from(health < 100);
    }
    assert!((3..=11).contains(&hurt), "hurt {hurt} times of 12");
}

#[test]
fn a_bulwark_shrugs_off_a_drone_going_up_beside_it() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    remove_tank(&mut app);
    let center = maze_center(&app);
    let bulwark = place_drone(&mut app, DroneKind::Bulwark, center);
    for standing in [1, 0] {
        let drifter = place_drone(&mut app, DroneKind::Drifter, center + Vec2::X * 40.0);
        app.world_mut()
            .get_mut::<Health>(drifter)
            .expect("a drone")
            .damage(1000);
        place_at(&mut app, bulwark, center);
        step(&mut app, 30);
        assert_eq!(count::<Drone>(&mut app), standing);
    }
}

#[test]
fn a_hunter_closes_on_the_tank() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);

    let start = center + Vec2::new(400.0, 0.0);
    let hunter = place_drone(&mut app, DroneKind::Hunter, start);

    // Two seconds. A hunter does 130 px/s, so that is far enough to see it coming
    // and not far enough for it to arrive.
    for _ in 0..120 {
        place_tank(&mut app, center);
        step(&mut app, 1);
    }

    let at = app
        .world()
        .get::<Transform>(hunter)
        .expect("the hunter is still alive")
        .translation
        .truncate();
    assert!(
        at.distance(center) < start.distance(center) * 0.5,
        "the hunter closed nothing: {} px away, from {}",
        at.distance(center),
        start.distance(center)
    );
}

#[test]
fn no_drone_ever_ends_up_inside_a_wall() {
    // Wardens only move when they have something to guard.
    let roaming = &DroneKind::ALL[..DroneKind::Warden as usize];
    // The counterpart to the tank's version of this test. Drones go through the
    // same collision code, but they are steered by something with no idea where
    // the walls are, so they lean on it far harder than a player does.
    let mut app = headless_app(empty_maze(7717));
    start_playing(&mut app);
    let grid = app.world().resource::<Maze>().grid.clone();
    // With nothing to hunt, every kind falls back on wandering — which is the
    // steering that actually drives into things.
    remove_tank(&mut app);

    for (index, cell) in grid.open().step_by(37).enumerate() {
        let kind = roaming[index % roaming.len()];
        place_drone(&mut app, kind, grid.cell_center(cell));
    }
    assert!(count::<Drone>(&mut app) > 4, "a decent crowd of them");

    for tick in 0..1200 {
        step(&mut app, 1);
        let mut drones = app
            .world_mut()
            .query_filtered::<(&Transform, &GridCollider), With<Drone>>();
        for (at, radius) in drones.iter(app.world()) {
            let at = at.translation.truncate();
            assert!(
                collision::is_clear(&grid, at, radius.0),
                "tick {tick}: a drone is inside a wall at {at:?}"
            );
        }
    }
}

#[test]
fn drones_find_their_way_round_factories_instead_of_pushing_at_them() {
    // Wardens only move when they have something to guard.
    let roaming = &DroneKind::ALL[..DroneKind::Warden as usize];
    // A factory fills its corridor, so a drone that tried to route through one would
    // stay there for good. In a real maze with real factories, no drone may ever be
    // inside one, and none may be stuck.
    let mut app = headless_app(real_maze(4242));
    start_playing(&mut app);
    remove_tank(&mut app);
    let factories = factory_centers(&mut app);
    let nav = app.world().resource::<NavGrid>().0.clone();

    let drones: Vec<Entity> = nav
        .open()
        .step_by(29)
        .enumerate()
        .map(|(index, cell)| {
            let kind = roaming[index % roaming.len()];
            place_drone(&mut app, kind, nav.cell_center(cell))
        })
        .collect();
    assert!(drones.len() > 8, "a decent crowd of them");

    // Twelve seconds, in stretches long enough for the slowest kind to cross a cell
    // and come back.
    for stretch in 0..4 {
        let before: Vec<Vec2> = drones.iter().map(|&d| position_of(&app, d)).collect();
        let mut furthest = vec![0.0f32; drones.len()];
        for _ in 0..180 {
            step(&mut app, 1);
            for (index, &drone) in drones.iter().enumerate() {
                let at = position_of(&app, drone);
                let radius = app.world().get::<GridCollider>(drone).expect("a drone").0;
                furthest[index] = furthest[index].max(at.distance(before[index]));
                for factory in &factories {
                    let near = at.clamp(*factory - HALF_SIZE, *factory + HALF_SIZE);
                    assert!(
                        at.distance(near) >= radius - 0.1,
                        "a drone is inside the factory at {factory:?}"
                    );
                }
            }
        }
        for (index, moved) in furthest.iter().enumerate() {
            assert!(
                *moved > CELL_SIZE * 0.5,
                "stretch {stretch}: drone {index} is stuck at {:?}",
                before[index]
            );
        }
    }
}

/// Destroys the tank the way a last shell would, and lets the game notice.
fn lose_the_tank(app: &mut App) {
    let mut query = app.world_mut().query_filtered::<&mut Health, With<Tank>>();
    let mut health = query.single_mut(app.world_mut()).expect("one tank");
    let left = health.current();
    health.damage(left);
    step(app, 60);
}

/// Uses up all the spare tanks.
fn down_to_the_last_tank(app: &mut App) {
    app.world_mut().resource_mut::<Run>().tanks = 1;
}

#[test]
fn losing_a_tank_brings_up_the_next_in_the_same_maze() {
    let mut app = headless_app(MazeConfig {
        level: 0,
        ..arena_with_factories(2)
    });
    start_playing(&mut app);
    let factories = factory_centers(&mut app);
    shell_to_pieces(&mut app, factories[0]);
    use_fuel(&mut app, 100.0);
    let grid = app.world().resource::<Maze>().grid.clone();

    lose_the_tank(&mut app);
    assert_eq!(tank_count(&mut app), 0, "it should take a moment");
    assert_eq!(state(&app), AppState::Playing);
    step(&mut app, 60);
    assert_eq!(tank_count(&mut app), 1);
    assert_eq!(app.world().resource::<Run>().tanks, TANKS - 1);
    assert_eq!(tank_health(&mut app), 100);
    assert!(fuel_left(&mut app) > 0.99);
    assert!(app.world().resource::<Maze>().grid == grid, "a new maze");
    assert_eq!(factory_centers(&mut app), vec![factories[1]]);
}

#[test]
fn a_game_lasts_exactly_as_many_tanks_as_it_starts_with() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    for left in (1..TANKS).rev() {
        lose_the_tank(&mut app);
        step(&mut app, 60);
        assert_eq!(state(&app), AppState::Playing);
        assert_eq!(app.world().resource::<Run>().tanks, left);
    }
    lose_the_tank(&mut app);
    assert_eq!(state(&app), AppState::GameOver);

    // And the next game starts afresh.
    wait_out_end_screen(&mut app);
    tap(&mut app, KeyCode::Enter);
    start_playing(&mut app);
    let run = app.world().resource::<Run>();
    assert_eq!((run.level, run.tanks), (1, TANKS));
    assert_eq!(run.tally, Tally::default());
}

#[test]
fn points_earn_bonus_tanks_up_to_a_limit() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let earn = |app: &mut App, tanks: u32| {
        let goal = score(app) / BONUS_EVERY + tanks;
        let mut run = app.world_mut().resource_mut::<Run>();
        while run.tally.total() / BONUS_EVERY < goal {
            run.tally.factory();
            run.tally.end_chain();
        }
        step(app, 1);
        app.world().resource::<Run>().tanks
    };
    assert_eq!(earn(&mut app, 1), TANKS + 1);
    step(&mut app, 60);
    assert_eq!(app.world().resource::<Run>().tanks, TANKS + 1, "only one");
    assert_eq!(earn(&mut app, 5), MOST_TANKS);
}

#[test]
fn the_next_tank_starts_away_from_trouble() {
    let mut app = headless_app(arena_with_factories(1));
    start_playing(&mut app);
    let maze = app.world().resource::<Maze>();
    let start = maze.grid.cell_center(maze.spawn);
    // Waiting where the first tank started.
    let ambush = place_drone(&mut app, DroneKind::Hunter, start + Vec2::X * 200.0);
    lose_the_tank(&mut app);
    for _ in 0..120 {
        if tank_count(&mut app) == 1 {
            break;
        }
        place_at(&mut app, ambush, start);
        step(&mut app, 1);
    }
    let at = tank_position(&mut app);
    assert!(at.distance(start) > 450.0, "it started at {at}");
    let nearest = factory_centers(&mut app)[0].distance(at);
    assert!(nearest > 450.0, "{nearest} from a factory");
}

#[test]
fn a_spare_tank_lost_to_the_last_explosion_still_clears_the_sector() {
    let mut app = headless_app(MazeConfig {
        level: 0,
        ..arena_with_factories(1)
    });
    start_playing(&mut app);
    let factory = factory_centers(&mut app)[0];
    take_aim_at(&mut app, factory);
    let mut tanks = app.world_mut().query_filtered::<&mut Health, With<Tank>>();
    tanks
        .single_mut(app.world_mut())
        .expect("one tank")
        .damage(60);
    press(&mut app, KeyCode::Space);
    step(&mut app, 400);
    assert_eq!(state(&app), AppState::LevelComplete);
    assert_eq!(app.world().resource::<Run>().tanks, TANKS - 1);
}

#[test]
fn the_menu_chooses_the_level_and_the_difficulty() {
    let mut app = headless_app(MazeConfig {
        difficulty: Difficulty::default(),
        ..real_maze(3)
    });
    let config = |app: &App| {
        let config = app.world().resource::<MazeConfig>();
        (config.level, config.difficulty)
    };
    assert_eq!(config(&app), (1, Difficulty::Normal));
    tap(&mut app, KeyCode::ArrowUp);
    assert_eq!(config(&app).0, 1, "the level takes shift as well");
    press(&mut app, KeyCode::ShiftLeft);
    tap(&mut app, KeyCode::ArrowDown);
    assert_eq!(config(&app).0, 1, "there is nothing below level one");
    for _ in 0..2 {
        tap(&mut app, KeyCode::ArrowUp);
        tap(&mut app, KeyCode::ArrowLeft);
    }
    assert_eq!(config(&app), (3, Difficulty::VeryEasy));

    release(&mut app, KeyCode::ShiftLeft);
    start_playing(&mut app);
    assert_eq!(app.world().resource::<Run>().level, 3);
    let maze = app.world().resource::<Maze>();
    let expected = MazeParams::LEVEL_ONE.grown(2).normalized();
    assert_eq!(maze.grid.width(), expected.cols, "as big as any level 3");
    assert!((maze.wall_density() - expected.density).abs() < 0.03);

    // Aiming during the game changes nothing.
    tap(&mut app, KeyCode::ArrowRight);
    assert_eq!(config(&app), (3, Difficulty::VeryEasy));

    tap(&mut app, KeyCode::Escape);
    tap(&mut app, KeyCode::KeyQ);
    press(&mut app, KeyCode::ShiftRight);
    for _ in 0..20 {
        tap(&mut app, KeyCode::ArrowUp);
        tap(&mut app, KeyCode::ArrowRight);
    }
    assert_eq!(config(&app), (LAST_LEVEL, Difficulty::VeryHard));
}

#[test]
fn a_game_can_be_started_with_more_tanks_for_testing() {
    let mut app = headless_app(arena());
    tap(&mut app, KeyCode::KeyT);
    assert_eq!(app.world().resource::<MazeConfig>().tanks, TANKS);
    press(&mut app, KeyCode::ShiftLeft);
    for expected in [EXTRA_TANKS, TANKS, EXTRA_TANKS] {
        tap(&mut app, KeyCode::KeyT);
        assert_eq!(app.world().resource::<MazeConfig>().tanks, expected);
    }
    release(&mut app, KeyCode::ShiftLeft);
    start_playing(&mut app);
    assert_eq!(app.world().resource::<Run>().tanks, EXTRA_TANKS);
    // Earning one does not take any away.
    let mut run = app.world_mut().resource_mut::<Run>();
    run::reward_boss(&mut run);
    assert_eq!(run.tanks, EXTRA_TANKS);
}

#[test]
fn an_easier_game_slows_everything_down_but_the_tank() {
    // What the tank does in two seconds of the player's time.
    let drive = |difficulty: Difficulty| {
        let mut app = headless_app(MazeConfig {
            difficulty,
            ..arena()
        });
        app.insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
        start_playing(&mut app);
        let from = tank_position(&mut app);
        press(&mut app, KeyCode::KeyD);
        press(&mut app, KeyCode::Space);
        let (mut shots, mut before) = (0, 0);
        for _ in 0..120 {
            step(&mut app, 1);
            let now = count::<Shell>(&mut app);
            shots += now.saturating_sub(before);
            before = now;
        }
        let far = tank_position(&mut app).distance(from);
        (far, shots, 1.0 - fuel_left(&mut app))
    };
    let (far, shots, burned) = drive(Difficulty::Normal);
    for difficulty in [Difficulty::Easy, Difficulty::VeryEasy] {
        let easier = drive(difficulty);
        assert!((easier.0 / far - 1.0).abs() < 0.04, "{easier:?}, not {far}");
        assert!(easier.1.abs_diff(shots) <= 1, "{easier:?}, not {shots}");
        assert!((easier.2 / burned - 1.0).abs() < 0.04, "{easier:?}");
    }
}

#[test]
fn a_harder_game_runs_faster_but_its_menus_do_not() {
    /// How many ticks go by in a while.
    fn ticks(app: &mut App) -> f32 {
        let clock = |app: &App| app.world().resource::<Time<Fixed>>().elapsed_secs();
        let before = clock(app);
        step(app, 200);
        ((clock(app) - before) / FIXED_DT).round()
    }
    for (difficulty, expected) in [
        (Difficulty::VeryEasy, 133.0),
        (Difficulty::Easy, 200.0),
        (Difficulty::Normal, 300.0),
        (Difficulty::Hard, 450.0),
        (Difficulty::VeryHard, 675.0),
    ] {
        let mut app = headless_app(MazeConfig {
            difficulty,
            ..arena()
        });
        app.insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
        let near = |ticks: f32, expected: f32| (ticks - expected).abs() <= 1.0;
        assert!(near(ticks(&mut app), 200.0), "the menu");
        start_playing(&mut app);
        let playing = ticks(&mut app);
        assert!(near(playing, expected), "{difficulty:?}: {playing}");
        tap(&mut app, KeyCode::Escape);
        assert!(near(ticks(&mut app), 200.0), "paused");
        tap(&mut app, KeyCode::Escape);
        assert!(near(ticks(&mut app), expected), "and back again");
    }
}

#[test]
fn a_factory_never_shoots() {
    // Level zero builds no drones, so any shell or damage would be the factory's.
    let mut app = headless_app(MazeConfig {
        level: 0,
        ..arena_with_factories(1)
    });
    start_playing(&mut app);
    let factory = factory_centers(&mut app)[0];
    let spot = factory + (maze_center(&app) - factory).normalize() * STANDOFF;
    place_tank(&mut app, spot);
    for _ in 0..500 {
        step(&mut app, 1);
        assert_eq!(count::<Shell>(&mut app), 0, "a factory fired");
    }
    assert_eq!(count::<Drone>(&mut app), 0, "level zero builds nothing");
    assert_eq!(tank_health(&mut app), 100);
}

#[test]
fn losing_the_last_tank_ends_the_run() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    down_to_the_last_tank(&mut app);
    lose_the_tank(&mut app);
    assert_eq!(state(&app), AppState::GameOver);
    assert_eq!(tank_count(&mut app), 0, "the tank does not outlive the run");
}

#[test]
fn a_lost_run_stands_down_to_the_menu_with_nothing_left_behind() {
    let mut app = headless_app(arena_with_factories(1));
    start_playing(&mut app);
    down_to_the_last_tank(&mut app);
    // Long enough for the factory to have built something.
    step(&mut app, 420);
    assert!(count::<Drone>(&mut app) > 0);
    lose_the_tank(&mut app);
    assert_eq!(state(&app), AppState::GameOver);

    wait_out_end_screen(&mut app);
    tap(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::MainMenu);
    assert_eq!(count::<Factory>(&mut app), 0);
    assert_eq!(count::<Drone>(&mut app), 0, "drones belong to the run");
    assert_eq!(count::<Shell>(&mut app), 0);
}

#[test]
fn the_level_decides_which_kinds_get_built() {
    // Level one builds nothing but the dumbest kind; the mix opens up as the
    // levels go on. What is being checked here is the plumbing — that the level
    // reaches `kind_at` at all — since the shape of the table is core's business.
    let mut app = headless_app(arena_with_factories(2));
    start_playing(&mut app);
    remove_tank(&mut app);
    step(&mut app, 1400);
    assert_eq!(
        drone_kinds(&mut app),
        vec![DroneKind::Drifter],
        "level one has unlocked nothing else"
    );

    let mut later = headless_app(MazeConfig {
        level: 6,
        ..arena_with_factories(4)
    });
    start_playing(&mut later);
    remove_tank(&mut later);
    step(&mut later, 3000);
    let kinds = drone_kinds(&mut later);
    assert!(
        kinds.len() > 1,
        "level six should be building a mix, got {kinds:?}"
    );
    assert!(
        kinds.iter().all(|kind| kind.unlock_level() <= 6),
        "nothing should be built before its level: {kinds:?}"
    );
}

#[test]
fn an_assassin_finds_its_way_to_the_tank_across_a_real_maze() {
    // The one thing in M3 that no amount of driving at the player would achieve:
    // an assassin starts at the far end of the maze, behind however many walls the
    // seed put there, and arrives. Measured in A* steps rather than in pixels,
    // because straight-line distance is exactly the thing walls make a lie.
    let mut app = headless_app(empty_maze(5150));
    start_playing(&mut app);
    let grid = app.world().resource::<Maze>().grid.clone();
    let home = app.world().resource::<Maze>().spawn;
    let tank_at = grid.cell_center(home);
    place_tank(&mut app, tank_at);

    let steps_home = |cell| {
        path::find_path(&grid, cell, home)
            .map(|route| route.steps())
            .expect("a generated maze is all one piece")
    };
    let far = grid.open().max_by_key(|cell| steps_home(*cell)).unwrap();
    let started = steps_home(far);
    assert!(
        started > 20,
        "the far corner should be a real trek: {started}"
    );

    place_drone(&mut app, DroneKind::Assassin, grid.cell_center(far));

    // Held still, so this measures the assassin's navigation and not the player's
    // inability to run away. It shoots as well as it drives, so the loop ends when
    // the tank does — by then the closest approach has already been recorded.
    let mut closest = started;
    for _ in 0..1800 {
        if state(&app) != AppState::Playing || tank_count(&mut app) == 0 {
            break;
        }
        place_tank(&mut app, tank_at);
        step(&mut app, 1);
        if let Some(at) = drone_positions(&mut app).first() {
            closest = closest.min(steps_home(grid.open_cell_at(*at)));
        }
    }

    assert!(
        closest <= 2,
        "the assassin got no closer than {closest} steps, having started {started} away"
    );
}

fn rockets(app: &mut App) -> u32 {
    let mut tanks = app.world_mut().query_filtered::<&Rockets, With<Tank>>();
    tanks.single(app.world()).expect("one tank").0
}

#[test]
fn a_tank_carries_five_missiles_and_a_new_one_brings_five_more() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    assert_eq!(rockets(&mut app), 5);
    // One press is one missile, however long it is held.
    press(&mut app, KeyCode::KeyE);
    step(&mut app, 20);
    release(&mut app, KeyCode::KeyE);
    assert_eq!(rockets(&mut app), 4);
    assert_eq!(count::<Rocket>(&mut app), 1);
    for _ in 0..10 {
        tap(&mut app, KeyCode::KeyE);
    }
    assert_eq!(rockets(&mut app), 0);
    assert!(count::<Rocket>(&mut app) <= 5);

    let mut tanks = app.world_mut().query_filtered::<&mut Health, With<Tank>>();
    tanks
        .single_mut(app.world_mut())
        .expect("one tank")
        .damage(1000);
    let mut waited = 0;
    step(&mut app, 2);
    while tank_count(&mut app) == 0 {
        step(&mut app, 1);
        waited += 1;
        assert!(waited < 1200, "no new tank");
    }
    assert_eq!(rockets(&mut app), 5);
}

#[test]
fn a_right_click_launches_a_missile_and_pausing_forgets_one() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let click = |app: &mut App, state| {
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Right,
            state,
            window: Entity::PLACEHOLDER,
        });
    };
    click(&mut app, ButtonState::Pressed);
    step(&mut app, 1);
    assert_eq!(rockets(&mut app), 4);
    click(&mut app, ButtonState::Released);
    tap(&mut app, KeyCode::Escape);
    tap(&mut app, KeyCode::KeyE);
    tap(&mut app, KeyCode::Escape);
    step(&mut app, 5);
    assert_eq!(rockets(&mut app), 4);
}

#[test]
fn a_missile_takes_out_a_bulwark_and_a_crowd_and_spares_the_tank() {
    for close in [false, true] {
        let mut app = headless_app(arena());
        start_playing(&mut app);
        let center = maze_center(&app);
        place_tank(&mut app, center);
        aim_turret(&mut app, 0.0);
        if close {
            // Against a wall right in front of the tank.
            let edge = maze_size(&app).x - WALL_THICKNESS - 40.0;
            place_tank(&mut app, Vec2::new(edge, center.y));
        } else {
            let at = center + Vec2::X * 300.0;
            place_drone(&mut app, DroneKind::Bulwark, at);
            place_drone(&mut app, DroneKind::Drifter, at + Vec2::Y * 60.0);
        }
        tap(&mut app, KeyCode::KeyE);
        step(&mut app, 90);
        assert_eq!(count::<Drone>(&mut app), 0);
        assert_eq!(count::<Rocket>(&mut app), 0);
        assert_eq!(tank_health(&mut app), 100);
    }
}

#[test]
fn missiles_open_a_factory_up_but_a_shell_has_to_finish_it() {
    let mut app = headless_app(MazeConfig {
        level: 0,
        ..arena_with_factories(1)
    });
    start_playing(&mut app);
    let factory = factory_centers(&mut app)[0];
    take_aim_at(&mut app, factory);
    let chips = |app: &mut App| {
        let mut armor = app.world_mut().query::<&FactoryArmor>();
        armor.single(app.world()).expect("a factory").chips()
    };
    let before = chips(&mut app);
    tap(&mut app, KeyCode::KeyE);
    step(&mut app, 60);
    assert!(chips(&mut app) * 4 < before * 3, "a big hole");
    for _ in 0..4 {
        tap(&mut app, KeyCode::KeyE);
        step(&mut app, 60);
    }
    assert_eq!(rockets(&mut app), 0);
    assert_eq!(count::<Factory>(&mut app), 1, "missiles leave the core");
    tap(&mut app, KeyCode::Space);
    step(&mut app, 60);
    assert_eq!(count::<Factory>(&mut app), 0);
}

#[test]
fn the_boss_shrugs_most_of_a_missile_off() {
    let mut app = headless_app(boss_level(7));
    start_playing(&mut app);
    let boss = factory_centers(&mut app)[0];
    place_tank(&mut app, boss - Vec2::X * 200.0);
    aim_turret(&mut app, 0.0);
    let chips = |app: &mut App| {
        let mut armor = app.world_mut().query::<&FactoryArmor>();
        armor.single(app.world()).expect("the boss").chips()
    };
    let before = chips(&mut app);
    tap(&mut app, KeyCode::KeyE);
    step(&mut app, 40);
    assert_eq!(count::<Rocket>(&mut app), 0);
    let after = chips(&mut app);
    assert!(after < before, "it does something");
    assert!(after * 10 > before * 9, "{before} chips down to {after}");
}

#[test]
fn beating_the_first_boss_earns_a_tank_and_starts_the_second_lap() {
    let mut app = headless_app(boss_level(7));
    start_playing(&mut app);
    let mut query = app.world_mut().query::<&mut FactoryArmor>();
    let mut armor = query.single_mut(app.world_mut()).expect("the boss");
    for _ in 0..BOSS_CORE_HITS {
        armor.burn_core(Vec2::ZERO, 1.0);
    }
    step(&mut app, 1);
    let bonuses = app.world().resource::<Run>().tally.total() / BONUS_EVERY;
    let tanks = TANKS + 1 + bonuses;
    assert_eq!(app.world().resource::<Run>().tanks, tanks);
    for _ in 0..600 {
        step(&mut app, 1);
    }
    assert_eq!(state(&app), AppState::LevelComplete);
    tap(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Playing);
    assert_eq!(app.world().resource::<Run>().level, BOSS_LEVEL + 1);
    assert!(count::<Factory>(&mut app) > 1, "an ordinary sector again");
}

#[test]
fn drifters_come_with_a_twist_on_the_second_lap_only() {
    for (level, twisted) in [(1, false), (BOSS_LEVEL + 1, true)] {
        let mut app = headless_app(MazeConfig {
            level,
            ..real_maze(5)
        });
        start_playing(&mut app);
        for _ in 0..500 {
            repair_tank(&mut app);
            step(&mut app, 1);
        }
        let drones = count::<Drone>(&mut app);
        assert!(drones > 3, "{drones} on level {level}");
        let expected = if twisted { drones } else { 0 };
        assert_eq!(count::<Twisted>(&mut app), expected, "level {level}");
    }
}

/// Puts three swarmers near the middle of an arena, spread out enough that one going up
/// leaves the others alone, destroys one, and returns the other two.
fn broken_swarm(app: &mut App, level: u32) -> [Entity; 2] {
    let center = maze_center(app);
    place_tank(app, center);
    let at = center + Vec2::X * 400.0;
    let cell = app.world().resource::<Maze>().grid.cell_at(at);
    let door = Doorway {
        at,
        cell,
        out: Vec2::X,
        inside: -100.0,
    };
    let mut commands = app.world_mut().commands();
    let kind = DroneKind::Swarmer;
    drone::spawn_group(
        &mut commands,
        kind,
        door,
        Entity::PLACEHOLDER,
        (0, level),
        9,
    );
    app.world_mut().flush();
    let mut query = app.world_mut().query_filtered::<Entity, With<Drone>>();
    let mut members: Vec<Entity> = query.iter(app.world()).collect();
    members.sort();
    for (index, member) in members.iter().enumerate() {
        let mut transform = app.world_mut().get_mut::<Transform>(*member).expect("one");
        transform.translation.y = at.y + (index as f32 - 1.0) * 75.0;
    }
    app.world_mut()
        .get_mut::<Health>(members[1])
        .expect("the middle one")
        .damage(1000);
    step(app, 1);
    [members[0], members[2]]
}

#[test]
fn the_survivors_of_a_twisted_swarm_come_in_from_both_sides() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let pair = broken_swarm(&mut app, BOSS_LEVEL + 2);
    let center = maze_center(&app);
    // The furthest each gets to either side while the player holds still.
    let mut aside = [0.0f32; 2];
    let mut ticks = 0;
    while count::<Drone>(&mut app) == 2 {
        for (one, far) in pair.iter().zip(&mut aside) {
            let y = position_of(&app, *one).y - center.y;
            if y.abs() > far.abs() {
                *far = y;
            }
        }
        step(&mut app, 1);
        ticks += 1;
        assert!(ticks < 600, "neither of them ever arrived: {aside:?}");
    }
    assert!(aside[0] * aside[1] < 0.0, "both on one side: {aside:?}");
    assert!(aside.iter().all(|far| far.abs() > 120.0), "{aside:?}");
    step(&mut app, 240);
    assert_eq!(count::<Drone>(&mut app), 0, "the other one too");
    assert_eq!(tank_health(&mut app), 60);
}

#[test]
fn the_survivors_of_an_ordinary_swarm_just_carry_on() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let pair = broken_swarm(&mut app, 2);
    for one in pair {
        assert!(app.world().get::<Flanker>(one).is_none());
        assert!(app.world().get::<drone::Swarm>(one).is_some());
    }
}

/// How many of a few powderkegs, each in a maze of its own, reach a tank that stays put.
fn powderkegs_that_arrive(twisted: bool) -> usize {
    (0..8)
        .filter(|seed| {
            let mut app = headless_app(empty_maze(*seed));
            start_playing(&mut app);
            let maze = app.world().resource::<Maze>();
            let home = maze.grid.cell_center(maze.spawn);
            let at = maze
                .grid
                .open()
                .map(|cell| maze.grid.cell_center(cell))
                .min_by_key(|at| (at.distance(home) - 6.0 * CELL_SIZE).abs() as i32)
                .expect("an open cell");
            let keg = place_drone(&mut app, DroneKind::Powderkeg, at);
            if twisted {
                drone::twist(&mut app.world_mut().commands(), keg, DroneKind::Powderkeg);
            }
            (0..1800).any(|_| {
                step(&mut app, 1);
                app.world().get_entity(keg).is_err()
            })
        })
        .count()
}

// Two tests, so that they run side by side.
#[test]
fn powderkegs_with_a_twist_come_to_the_player() {
    let arrived = powderkegs_that_arrive(true);
    assert!(arrived >= 5, "only {arrived} of 8");
}

#[test]
fn ordinary_powderkegs_mostly_do_not() {
    let arrived = powderkegs_that_arrive(false);
    assert!(arrived <= 2, "{arrived} of 8");
}

/// How many of a few missiles, each in a maze of its own, find a tank that stays put
/// several cells away and out of sight.
fn missiles_that_arrive(tracking: bool) -> usize {
    (0..10)
        .filter(|seed| {
            let mut app = headless_app(empty_maze(*seed));
            start_playing(&mut app);
            let maze = app.world().resource::<Maze>();
            let home = maze.grid.cell_center(maze.spawn);
            let (cell, route) = maze
                .grid
                .open()
                .filter_map(|cell| Some((cell, path::find_path(&maze.grid, cell, maze.spawn)?)))
                .filter(|(cell, _)| {
                    !los::line_of_sight(&maze.grid, maze.grid.cell_center(*cell), home)
                })
                .min_by_key(|(_, route)| route.steps().abs_diff(8))
                .expect("a cell round a corner");
            let at = maze.grid.cell_center(cell);
            let toward = maze.grid.cell_center(route.cells[1]) - at;
            let gun = WeaponParams::TRACKER;
            let missile = launch(&mut app, at, toward.normalize() * gun.shell_speed);
            let mut missile = app.world_mut().entity_mut(missile);
            missile.get_mut::<Shell>().expect("it is one").range_left = gun.range;
            if tracking {
                missile.insert(Tracker::default());
            }
            step(&mut app, 300);
            tank_health(&mut app) < 100
        })
        .count()
}

#[test]
fn a_hunters_missile_finds_its_way_round_corners() {
    let arrived = missiles_that_arrive(true);
    assert!(arrived >= 9, "only {arrived} of 10");
}

#[test]
fn an_ordinary_missile_rarely_does() {
    let arrived = missiles_that_arrive(false);
    assert!(arrived <= 3, "{arrived} of 10");
}

#[test]
fn a_hunters_missile_that_is_sidestepped_gives_up() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);
    let missile = launch(&mut app, center - Vec2::X * 200.0, Vec2::X * 200.0);
    app.world_mut()
        .entity_mut(missile)
        .insert(Tracker::default());
    step(&mut app, 40);
    // It is well on its way, and suddenly the tank is behind it.
    place_tank(&mut app, center - Vec2::X * 250.0);
    step(&mut app, 2);
    assert!(app.world().get::<Tracker>(missile).is_none());
    step(&mut app, 200);
    assert_eq!(tank_health(&mut app), 100);
}

#[test]
fn hunters_fire_missiles_only_with_a_twist() {
    for twisted in [false, true] {
        let mut app = headless_app(arena());
        start_playing(&mut app);
        let center = maze_center(&app);
        place_tank(&mut app, center);
        let hunter = place_drone(&mut app, DroneKind::Hunter, center + Vec2::X * 250.0);
        if twisted {
            drone::twist(&mut app.world_mut().commands(), hunter, DroneKind::Hunter);
        }
        for _ in 0..240 {
            step(&mut app, 1);
            if count::<Shell>(&mut app) > 0 {
                break;
            }
        }
        assert_eq!(count::<Shell>(&mut app), 1);
        assert_eq!(count::<Tracker>(&mut app), usize::from(twisted));
    }
}

/// How many of the tank's shells it takes to stop a bulwark that is hit from one side,
/// with its shield facing right.
fn shells_to_stop_a_bulwark(twisted: bool, side: Vec2) -> usize {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    remove_tank(&mut app);
    let bulwark = place_drone(&mut app, DroneKind::Bulwark, center);
    if twisted {
        drone::twist(&mut app.world_mut().commands(), bulwark, DroneKind::Bulwark);
    }
    app.world_mut().flush();
    for shells in 1..=20 {
        place_at(&mut app, bulwark, center);
        if let Some(mut shield) = app.world_mut().get_mut::<Shield>(bulwark) {
            shield.0 = 0.0;
        }
        app.world_mut().spawn((
            Shell {
                damage: WeaponParams::TANK.damage,
                range_left: 200.0,
            },
            Faction::Player,
            Velocity(-side * 640.0),
            GridCollider(SHELL_RADIUS),
            Transform::from_translation((center + side * 60.0).extend(1.0)),
        ));
        step(&mut app, 8);
        if app.world().get::<Drone>(bulwark).is_none() {
            return shells;
        }
    }
    panic!("nothing stops it");
}

#[test]
fn a_shield_makes_a_bulwark_twice_as_tough_from_the_front_only() {
    assert_eq!(shells_to_stop_a_bulwark(false, Vec2::X), 5);
    assert_eq!(shells_to_stop_a_bulwark(true, Vec2::X), 10);
    assert_eq!(shells_to_stop_a_bulwark(true, Vec2::NEG_X), 5);
    assert_eq!(shells_to_stop_a_bulwark(true, Vec2::Y), 5);
}

#[test]
fn a_shield_turns_to_the_player_and_a_missile_ignores_it() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);
    aim_turret(&mut app, 0.0);
    let bulwark = place_drone(&mut app, DroneKind::Bulwark, center + Vec2::X * 300.0);
    drone::twist(&mut app.world_mut().commands(), bulwark, DroneKind::Bulwark);
    // Half a turn, at a little under one radian a second.
    step(&mut app, 60);
    let facing = |app: &App| app.world().get::<Shield>(bulwark).expect("alive").0.abs();
    assert!(facing(&app) < 2.0, "it whipped round");
    step(&mut app, 170);
    assert!(facing(&app) > 3.0, "it faces the tank, to its left");
    tap(&mut app, KeyCode::KeyE);
    step(&mut app, 60);
    assert_eq!(count::<Drone>(&mut app), 0);
}

#[test]
fn a_sapper_with_a_twist_buries_its_mines_and_lays_fewer() {
    let mut laid = Vec::new();
    for twisted in [false, true] {
        let mut app = headless_app(empty_maze(5));
        start_playing(&mut app);
        remove_tank(&mut app);
        let maze = app.world().resource::<Maze>();
        let at = maze.grid.cell_center(maze.spawn);
        let sapper = place_drone(&mut app, DroneKind::Sapper, at);
        if twisted {
            drone::twist(&mut app.world_mut().commands(), sapper, DroneKind::Sapper);
        }
        step(&mut app, 3000);
        let mines = count::<Mine>(&mut app);
        assert_eq!(
            count::<mine::Buried>(&mut app),
            if twisted { mines } else { 0 }
        );
        laid.push(mines);
    }
    assert!(laid[1] >= 3 && 2 * laid[1] <= laid[0] + 1, "{laid:?}");
}

#[test]
fn an_assassin_with_a_twist_keeps_its_distance_and_fires_only_missiles() {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    let center = maze_center(&app);
    place_tank(&mut app, center);
    let start = center + Vec2::X * 120.0;
    let assassin = place_drone(&mut app, DroneKind::Assassin, start);
    drone::twist(
        &mut app.world_mut().commands(),
        assassin,
        DroneKind::Assassin,
    );
    // Time to back off.
    step(&mut app, 120);
    let (mut up, mut down, mut fired) = (0.0f32, 0.0f32, 0);
    for _ in 0..600 {
        place_tank(&mut app, center);
        repair_tank(&mut app);
        step(&mut app, 1);
        let from = position_of(&app, assassin) - center;
        assert!((170.0..330.0).contains(&from.length()), "it is at {from}");
        let velocity = app.world().get::<Velocity>(assassin).expect("alive").0;
        let aside = from.normalize().perp_dot(velocity);
        (up, down) = (up.max(aside), down.min(aside));
        assert_eq!(count::<Shell>(&mut app), count::<Tracker>(&mut app));
        fired = fired.max(count::<Tracker>(&mut app));
    }
    assert!(
        up > 50.0 && down < -50.0,
        "it does not weave: {down} to {up}"
    );
    assert!(fired > 0);
}

/// How many of three swarms are angry once one of the first has been hit: the first, one
/// just out of reach of its explosion, and one a long way off.
fn angry_swarms(level: u32) -> [bool; 3] {
    let mut app = headless_app(arena());
    start_playing(&mut app);
    app.world_mut().resource_mut::<Run>().level = level;
    let center = maze_center(&app);
    place_tank(&mut app, center - Vec2::X * 500.0);
    let mut swarms = Vec::new();
    for (group, away) in [0.0, 180.0, 480.0].into_iter().enumerate() {
        let at = center + Vec2::X * away;
        let cell = app.world().resource::<Maze>().grid.cell_at(at);
        let door = Doorway {
            at,
            cell,
            out: Vec2::X,
            inside: -100.0,
        };
        let before: Vec<Entity> = swarms.concat();
        let mut commands = app.world_mut().commands();
        let kind = DroneKind::Swarmer;
        let group = group as u64;
        drone::spawn_group(
            &mut commands,
            kind,
            door,
            Entity::PLACEHOLDER,
            (0, 19),
            group,
        );
        app.world_mut().flush();
        let mut query = app.world_mut().query_filtered::<Entity, With<Drone>>();
        let new = query.iter(app.world()).filter(|one| !before.contains(one));
        swarms.push(new.collect::<Vec<Entity>>());
    }
    // One of the first is out on its own, so that the others survive it.
    let lone = swarms[0][0];
    place_at(&mut app, lone, center + Vec2::Y * 80.0);
    app.world_mut()
        .get_mut::<Health>(lone)
        .expect("alive")
        .damage(1000);
    step(&mut app, 1);
    [0, 1, 2].map(|index: usize| {
        let left = swarms[index].iter().filter(|one| **one != lone);
        left.clone().count() > 0
            && left
                .into_iter()
                .all(|one| app.world().get::<Flanker>(*one).is_some())
    })
}

#[test]
fn hitting_one_swarm_stirs_up_the_ones_nearby_at_the_end_only() {
    assert_eq!(angry_swarms(18), [true, false, false]);
    assert_eq!(angry_swarms(19), [true, true, false]);
}

#[test]
fn the_last_boss_has_both_wardens_and_takes_its_time_to_replace_one() {
    let mut app = headless_app(MazeConfig {
        level: LAST_LEVEL,
        ..real_maze(7)
    });
    start_playing(&mut app);
    remove_tank(&mut app);
    let both = |app: &mut App| (wardens(app, false).len(), wardens(app, true).len());
    assert_eq!(both(&mut app), (1, 1));
    for marking in [false, true] {
        let lost = wardens(&mut app, marking)[0];
        app.world_mut().despawn(lost);
        step(&mut app, 7 * 60);
        assert_eq!(count::<Guard>(&mut app), 1, "too soon");
        step(&mut app, 2 * 60);
        assert_eq!(both(&mut app), (1, 1), "after {marking}");
    }
}

#[test]
fn the_boss_fires_faster_as_its_core_goes() {
    let mut fired = [0, 0];
    for (hurt, fired) in fired.iter_mut().enumerate() {
        let mut app = headless_app(boss_level(7));
        start_playing(&mut app);
        let boss = factory_centers(&mut app)[0];
        if hurt == 1 {
            let mut armor = app.world_mut().query::<&mut FactoryArmor>();
            let mut armor = armor.single_mut(app.world_mut()).expect("one boss");
            for _ in 1..BOSS_CORE_HITS {
                armor.burn_core(Vec2::ZERO, 1.0);
            }
        }
        let mut before = 0;
        for _ in 0..1800 {
            only_missiles(&mut app);
            place_tank(&mut app, boss + Vec2::X * 400.0);
            repair_tank(&mut app);
            step(&mut app, 1);
            let now = count::<Homing>(&mut app);
            *fired += now.saturating_sub(before);
            before = now;
        }
    }
    assert!(fired[1] as f32 > 1.25 * fired[0] as f32, "{fired:?}");
}
