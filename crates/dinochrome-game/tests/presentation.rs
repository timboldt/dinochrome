//! Headless test of the presentation wiring.
//!
//! `tests/smoke.rs` drives [`SimPlugin`] alone, which leaves the parts of the app
//! that only exist to be looked at completely unexercised — and those are exactly
//! where the mistakes that a compiler cannot catch live: two systems in different
//! plugins racing in the same schedule, a `&mut Transform` query that conflicts
//! with another one, a system reading a resource that its ordering does not
//! actually guarantee exists yet.
//!
//! None of that needs a GPU to go wrong. Spawning a `Sprite` or a `Node` is just
//! inserting components, and Bevy validates a system's world access when the
//! schedule containing it first runs, whether or not anything is drawn. So this
//! builds the whole [`DinochromePlugin`] on `MinimalPlugins` and walks it through
//! a full run. Nothing renders; everything is checked.
//!
//! [`SimPlugin`]: dinochrome_game::SimPlugin

use std::f32::consts::FRAC_PI_2;
use std::time::Duration;

use bevy::asset::AssetPlugin;
use bevy::audio::{AudioPlayer, AudioSource};
use bevy::camera::RenderTargetInfo;
use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::input::touch::{TouchInput, TouchPhase};
use bevy::input::{ButtonState, InputPlugin};
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use bevy::ui::UiGlobalTransform;
use bevy::window::{PrimaryWindow, WindowOccluded};
use dinochrome_core::armor::HALF_SIZE;
use dinochrome_core::blast::BlastParams;
use dinochrome_core::maze::MazeParams;
use dinochrome_core::synth::{self, MOST_VOICES, Sound};
use dinochrome_core::weapon::WeaponParams;
use dinochrome_core::{BOSS_LEVEL, Difficulty, DroneKind, FIXED_DT};
use dinochrome_game::blast::{self, Shrapnel, Spark};
use dinochrome_game::drone::{self, DroneArt, Guard, ShieldArt, TwistLight};
use dinochrome_game::factory::{ArmorStrip, Factory, FactoryArmor, FactoryCore};
use dinochrome_game::gallery::Entry;
use dinochrome_game::maze::{Maze, MazeConfig, MazeWall};
use dinochrome_game::menu::{
    GameChoices, Help, LevelCompleteUi, MainMenuUi, PauseUi, SoundButton, Workshop,
};
use dinochrome_game::mine;
use dinochrome_game::palette;
use dinochrome_game::panel::{CompassLamp, Gauge, PanelUi, Readout};
use dinochrome_game::player::{DriveCommand, Fuel, Heading, HullArt, Tank};
use dinochrome_game::pointer::Pointer;
use dinochrome_game::run::Run;
use dinochrome_game::sound::{Muted, Voice};
use dinochrome_game::touch::{Tappable, Thumbs};
use dinochrome_game::turret::{Barrel, Turret};
use dinochrome_game::view::ViewScale;
use dinochrome_game::weapon::{self, Health, MissileArt, Rocket, Rockets, Shell};
use dinochrome_game::{AppState, DinochromePlugin};

/// The whole game, minus a window and a renderer.
fn app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        InputPlugin,
        // `Sprite` and the UI text nodes hold `Handle`s, so the asset server has
        // to exist even though nothing is ever loaded from it.
        AssetPlugin::default(),
        DinochromePlugin,
    ))
    .insert_resource(MazeConfig {
        params: MazeParams::LEVEL_ONE,
        seed: Some(20260729),
        // The plain game: the tank is faster than the rest of it on the easier settings.
        difficulty: Difficulty::Normal,
        ..default()
    })
    // One tick to a frame, and a hair over so that rounding never leaves one out.
    .insert_resource(TimeUpdateStrategy::ManualDuration(
        Duration::from_secs_f32(FIXED_DT / Difficulty::Normal.speed()) + Duration::from_nanos(2),
    ));
    app.update();
    app
}

fn step(app: &mut App, ticks: u32) {
    for _ in 0..ticks {
        app.update();
    }
}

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

fn tap(app: &mut App, key_code: KeyCode) {
    for state in [ButtonState::Pressed, ButtonState::Released] {
        key(app, key_code, state);
        step(app, 1);
    }
}

fn press(app: &mut App, key_code: KeyCode) {
    key(app, key_code, ButtonState::Pressed);
}

fn state(app: &App) -> AppState {
    *app.world().resource::<State<AppState>>().get()
}

fn count<T: Component>(app: &mut App) -> usize {
    app.world_mut()
        .query_filtered::<Entity, With<T>>()
        .iter(app.world())
        .count()
}

#[test]
fn the_menu_is_up_and_the_camera_exists_before_anything_else_does() {
    let mut app = app();
    assert_eq!(state(&app), AppState::MainMenu);
    assert_eq!(count::<Camera2d>(&mut app), 1, "exactly one camera");
    assert_eq!(count::<MainMenuUi>(&mut app), 1);
    assert_eq!(count::<MazeWall>(&mut app), 0, "no maze before a run");
}

#[test]
fn starting_a_run_draws_one_sprite_per_wall_box() {
    let mut app = app();
    tap(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Playing);

    // A wall cell is drawn as the thin bars `wall_boxes` derives for it — one
    // for a straight run or a stub, two where bars cross — so the sprite count
    // tracks the boxes rather than the cells.
    let grid = &app.world().resource::<Maze>().grid;
    let cells = grid.walls().count();
    let expected: usize = grid
        .walls()
        .map(|cell| grid.wall_boxes(cell).iter().count())
        .sum();

    assert!(cells > 0, "a level-one maze has walls");
    assert!(
        expected > cells,
        "a maze with junctions in it needs more boxes than cells: {expected} vs {cells}"
    );
    assert_eq!(
        count::<MazeWall>(&mut app),
        expected,
        "every wall box should have been drawn exactly once"
    );
    assert_eq!(count::<MainMenuUi>(&mut app), 0, "the menu should be gone");
}

#[test]
fn the_tank_gets_its_picture_attached_once_and_it_turns_with_the_hull() {
    let mut app = app();
    tap(&mut app, KeyCode::Enter);
    step(&mut app, 30);

    let mut query = app
        .world_mut()
        .query_filtered::<&Transform, With<HullArt>>();
    assert_eq!(
        query.iter(app.world()).count(),
        1,
        "the tank should end up with one picture and keep it"
    );

    let mut headings = app.world_mut().query::<&mut Heading>();
    headings.single_mut(app.world_mut()).expect("one tank").0 = FRAC_PI_2;
    step(&mut app, 1);
    let front = query.single(app.world()).expect("one hull").rotation * Vec3::X;
    assert!((front - Vec3::Y).length() < 1e-4, "facing {front}");
}

#[test]
fn the_pause_overlay_comes_and_goes_without_disturbing_the_maze() {
    let mut app = app();
    tap(&mut app, KeyCode::Enter);
    let walls = count::<MazeWall>(&mut app);

    tap(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Paused);
    assert_eq!(count::<PauseUi>(&mut app), 1);
    assert_eq!(count::<MazeWall>(&mut app), walls, "the maze stays drawn");

    tap(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Playing);
    assert_eq!(count::<PauseUi>(&mut app), 0, "the overlay should be gone");
    assert_eq!(count::<MazeWall>(&mut app), walls);
}

#[test]
fn abandoning_a_run_clears_the_drawn_maze_and_the_next_run_redraws_it() {
    let mut app = app();

    tap(&mut app, KeyCode::Enter);
    let walls = count::<MazeWall>(&mut app);
    assert!(walls > 0);

    tap(&mut app, KeyCode::Escape);
    tap(&mut app, KeyCode::KeyQ);
    assert_eq!(state(&app), AppState::MainMenu);
    assert_eq!(
        count::<MazeWall>(&mut app),
        0,
        "wall sprites must not survive the run that created them"
    );
    assert_eq!(count::<Tank>(&mut app), 0);

    // The seed is fixed, so the second run is the same maze — and must not end
    // up drawn twice over.
    tap(&mut app, KeyCode::Enter);
    assert_eq!(count::<MazeWall>(&mut app), walls);
}

#[test]
fn every_factory_is_drawn_as_armor_around_a_core() {
    let mut app = app();
    tap(&mut app, KeyCode::Enter);
    step(&mut app, 2);

    let expected = app.world().resource::<Maze>().factories.len();
    assert!(expected > 0, "a level-one maze has factories in it");
    assert_eq!(count::<Factory>(&mut app), expected);
    assert_eq!(count::<FactoryCore>(&mut app), expected, "one core each");

    let armor = drawn_armor(&mut app);
    assert_eq!(armor.len(), expected);
    for (strips, area) in armor {
        assert!(strips > 0, "an invisible factory");
        assert_eq!(area, armor_area(24 * 24 - 12 * 12));
    }
}

#[test]
fn a_bite_out_of_a_factory_disappears_from_the_screen() {
    let mut app = app();
    tap(&mut app, KeyCode::Enter);
    step(&mut app, 2);

    // Bite every factory once, standing in for shells arriving.
    let mut left = Vec::new();
    let mut query = app.world_mut().query::<&mut FactoryArmor>();
    for mut armor in query.iter_mut(app.world_mut()) {
        let from = Vec2::new(HALF_SIZE * 2.0, 0.0);
        let delta = -from;
        let contact = armor.contact(from, delta, 4.0).expect("a hit");
        armor.strike(from + delta * contact.travel, contact);
        left.push(armor.chips());
    }
    step(&mut app, 2);

    for (_, area) in drawn_armor(&mut app) {
        assert_eq!(area, armor_area(left[0]), "drawn exactly as it now stands");
    }
}

#[test]
fn the_tank_gets_one_barrel_and_it_points_where_the_turret_does() {
    let mut app = app();
    tap(&mut app, KeyCode::Enter);
    step(&mut app, 2);

    // Drones carry a barrel too, so "the tank's barrel" has
    // to be found by parentage rather than by being the only one on the field. A
    // barrel that is not a child of the tank would not travel with it anyway,
    // which is the thing actually worth asserting.
    let tank = {
        let mut query = app.world_mut().query_filtered::<Entity, With<Tank>>();
        query.single(app.world()).expect("one tank")
    };
    let mut query = app
        .world_mut()
        .query_filtered::<(&ChildOf, Entity), With<Barrel>>();
    let barrels: Vec<Entity> = query
        .iter(app.world())
        .filter(|(parent, _)| parent.parent() == tank)
        .map(|(_, barrel)| barrel)
        .collect();
    assert_eq!(barrels.len(), 1, "exactly one barrel on the tank");

    aim_turret(&mut app, FRAC_PI_2);
    step(&mut app, 1);
    let rotation = app
        .world()
        .get::<Transform>(barrels[0])
        .expect("the barrel has a transform")
        .rotation;
    // The barrel is drawn along its own +X, so rotating +X by it is the bearing it
    // is showing.
    let showing = (rotation * Vec3::X).truncate().to_angle();
    assert!(
        (showing - FRAC_PI_2).abs() < 1e-4,
        "the barrel is showing {showing}, not the {FRAC_PI_2} the turret is at"
    );
}

/// Moves the mouse to a place in the window, measured from its top left.
fn move_mouse(app: &mut App, to: Vec2) {
    let mut windows = app
        .world_mut()
        .query_filtered::<&mut Window, With<PrimaryWindow>>();
    windows
        .single_mut(app.world_mut())
        .expect("one window")
        .set_cursor_position(Some(to));
}

#[test]
fn the_mouse_points_into_the_world_and_only_takes_over_when_moved() {
    let mut app = app();
    let size = Vec2::new(1280.0, 720.0);
    app.world_mut().spawn((
        Window {
            resolution: (1280, 720).into(),
            ..default()
        },
        PrimaryWindow,
    ));
    // What the renderer would have worked out about the camera.
    let mut cameras = app.world_mut().query::<&mut Camera>();
    let mut camera = cameras.single_mut(app.world_mut()).expect("one camera");
    camera.computed.target_info = Some(RenderTargetInfo {
        physical_size: size.as_uvec2(),
        scale_factor: 1.0,
    });
    camera.computed.clip_from_view = Mat4::orthographic_rh(
        -size.x / 2.0,
        size.x / 2.0,
        -size.y / 2.0,
        size.y / 2.0,
        1000.0,
        -1000.0,
    );
    move_mouse(&mut app, size / 2.0);
    tap(&mut app, KeyCode::Enter);
    step(&mut app, 60);
    assert!(
        !app.world().resource::<Pointer>().in_use(),
        "a mouse lying still has not asked for the turret"
    );

    // Up and to the right of the middle of the screen is that much up and to the
    // right of the camera, with the window's downward Y turned over.
    move_mouse(&mut app, size / 2.0 + Vec2::new(200.0, -100.0));
    step(&mut app, 1);
    let mut views = app.world_mut().query_filtered::<&Transform, With<Camera>>();
    let camera = views.single(app.world()).expect("one camera").translation;
    let target = app
        .world()
        .resource::<Pointer>()
        .target()
        .expect("a target");
    let expected = camera.truncate() + Vec2::new(200.0, 100.0);
    assert!(target.distance(expected) < 1.0, "{target} not {expected}");

    // An arrow key takes over, and a nudge of the desk does not take it back.
    tap(&mut app, KeyCode::ArrowLeft);
    step(&mut app, 2);
    move_mouse(&mut app, size / 2.0 + Vec2::new(202.0, -100.0));
    step(&mut app, 2);
    assert!(!app.world().resource::<Pointer>().in_use());
    move_mouse(&mut app, size / 2.0 + Vec2::new(230.0, -100.0));
    step(&mut app, 2);
    assert!(app.world().resource::<Pointer>().in_use());
}

#[test]
fn the_gallery_shows_everything_and_never_starts_a_game() {
    let mut app = app();
    let entries = |app: &mut App| {
        let mut query = app.world_mut().query::<&Entry>();
        query.iter(app.world()).count()
    };
    assert_eq!(entries(&mut app), 0);

    tap(&mut app, KeyCode::KeyG);
    step(&mut app, 1);
    // Every drone, the mine and the factory.
    assert_eq!(entries(&mut app), DroneKind::ALL.len() + 2);
    let mut texts = app.world_mut().query::<&Text>();
    let words: Vec<String> = texts.iter(app.world()).map(|text| text.0.clone()).collect();
    assert!(words.iter().all(|text| text.is_ascii()), "{words:?}");
    for kind in DroneKind::ALL {
        let worth = format!(
            "{} points, from level {}",
            kind.points(),
            kind.unlock_level()
        );
        assert!(words.contains(&worth), "{kind:?} is missing");
    }

    // The menu's own keys do nothing while it is open.
    let level = app.world().resource::<MazeConfig>().level;
    for code in [KeyCode::Enter, KeyCode::Space, KeyCode::ArrowUp] {
        tap(&mut app, code);
        step(&mut app, 2);
    }
    assert_eq!(state(&app), AppState::MainMenu);
    assert_eq!(app.world().resource::<MazeConfig>().level, level);

    for close in [KeyCode::Escape, KeyCode::KeyG] {
        assert_eq!(entries(&mut app), DroneKind::ALL.len() + 2);
        tap(&mut app, close);
        step(&mut app, 1);
        assert_eq!(entries(&mut app), 0, "{close:?} should close it");
        tap(&mut app, KeyCode::KeyG);
        step(&mut app, 1);
    }
    tap(&mut app, KeyCode::Escape);
    tap(&mut app, KeyCode::Enter);
    step(&mut app, 1);
    assert_eq!(state(&app), AppState::Playing);
}

#[test]
fn mines_blink_now_and_then_and_not_together() {
    let mut app = app();
    tap(&mut app, KeyCode::Enter);
    step(&mut app, 2);
    let at = Vec2::splat(-500.0);
    let mines: Vec<Entity> = (0..4)
        .map(|_| mine::spawn(&mut app.world_mut().commands(), at))
        .collect();
    app.world_mut().flush();
    step(&mut app, 2);
    assert!(mines.iter().all(|mine| parts_of(&app, *mine) == 3));
    let mut blinked = [false; 4];
    // A little over one round.
    for _ in 0..130 {
        step(&mut app, 1);
        let mut lights = app.world_mut().query::<(&mine::Light, &Visibility)>();
        let lit: Vec<bool> = lights
            .iter(app.world())
            .map(|(_, shown)| *shown != Visibility::Hidden)
            .collect();
        assert_eq!(lit.len(), 4);
        assert!(lit.iter().filter(|lit| **lit).count() <= 1, "together");
        for (blinked, lit) in blinked.iter_mut().zip(lit) {
            *blinked |= lit;
        }
    }
    assert_eq!(blinked, [true; 4]);
}

#[test]
fn every_kind_of_drone_has_its_own_picture_and_only_the_armed_have_a_barrel() {
    let mut app = app();
    tap(&mut app, KeyCode::Enter);
    step(&mut app, 2);
    let mut outlines = Vec::new();
    for kind in DroneKind::ALL {
        let spawn = app.world().resource::<Maze>().spawn;
        let entity = {
            let mut commands = app.world_mut().commands();
            // Off the map, where nothing will bump into it.
            let at = Vec2::splat(-500.0);
            drone::spawn(&mut commands, kind, at, spawn, Entity::PLACEHOLDER, 0)
        };
        step(&mut app, 2);
        let children: Vec<Entity> = app
            .world()
            .get::<Children>(entity)
            .expect("a picture")
            .iter()
            .collect();
        let barrels = children
            .iter()
            .filter(|child| app.world().get::<Barrel>(**child).is_some())
            .count();
        assert_eq!(barrels == 1, kind.params().weapon.is_some(), "{kind:?}");
        let art = children
            .iter()
            .find(|child| app.world().get::<DroneArt>(**child).is_some())
            .expect("its shape");
        let outline: Vec<Option<Vec2>> = app
            .world()
            .get::<Children>(*art)
            .expect("some parts")
            .iter()
            .map(|part| app.world().get::<Sprite>(part).expect("drawn").custom_size)
            .collect();
        assert!(!outlines.contains(&outline), "{kind:?} looks like another");
        outlines.push(outline);
    }
}

#[test]
fn the_two_wardens_are_drawn_in_different_colours() {
    let mut app = app();
    app.world_mut().resource_mut::<MazeConfig>().level = BOSS_LEVEL;
    tap(&mut app, KeyCode::Enter);
    step(&mut app, 2);
    // The boss starts with only one of them.
    let spawn = app.world().resource::<Maze>().spawn;
    let place = (Vec2::splat(-500.0), spawn);
    let mut commands = app.world_mut().commands();
    drone::spawn_warden(&mut commands, place, Entity::PLACEHOLDER, Vec2::ZERO, true);
    step(&mut app, 2);
    let mut guards = app.world_mut().query::<(&Guard, &Children)>();
    let mut seen = Vec::new();
    for (guard, children) in guards.iter(app.world()) {
        let art = app.world().get::<Children>(children[0]).expect("parts");
        for part in art.iter() {
            let color = app.world().get::<Sprite>(part).expect("drawn").color;
            seen.push((guard.marker.is_some(), color));
        }
    }
    assert!(seen.contains(&(true, palette::DRONE_MARKER)));
    assert!(seen.contains(&(false, palette::DRONE_WARDEN)));
    assert!(!seen.contains(&(true, palette::DRONE_WARDEN)));
    assert!(!seen.contains(&(false, palette::DRONE_MARKER)));
}

#[test]
fn shrapnel_is_drawn_while_it_flies() {
    let mut app = app();
    tap(&mut app, KeyCode::Enter);
    step(&mut app, 2);
    let maze = app.world().resource::<Maze>();
    let at = maze.grid.cell_center(maze.spawn);
    // The pieces start on top of the tank, so they have to pass through it.
    let mut tanks = app.world_mut().query_filtered::<Entity, With<Tank>>();
    let tank = tanks.single(app.world()).expect("one tank");
    {
        let mut commands = app.world_mut().commands();
        blast::set_off(&mut commands, BlastParams::POWDERKEG, at, Some(tank));
    }
    // Long enough to be thrown, and not to reach a wall.
    step(&mut app, 4);
    let flying = count::<Shrapnel>(&mut app);
    assert!(flying > 0);
    let mut query = app
        .world_mut()
        .query_filtered::<(), (With<Shrapnel>, With<Sprite>)>();
    assert_eq!(query.iter(app.world()).count(), flying);
}

#[test]
fn an_explosion_is_drawn_as_sparks_that_spread_and_go_away() {
    let mut app = app();
    tap(&mut app, KeyCode::Enter);
    step(&mut app, 2);
    let maze = app.world().resource::<Maze>();
    let at = maze.grid.cell_center(maze.spawn);
    {
        let mut commands = app.world_mut().commands();
        blast::set_off(&mut commands, BlastParams::TANK, at, None);
    }
    let spread = |app: &mut App| {
        let mut query = app.world_mut().query_filtered::<&Transform, With<Spark>>();
        query
            .iter(app.world())
            .map(|spark| spark.translation.truncate().length())
            .fold(0.0, f32::max)
    };
    step(&mut app, 3);
    let early = spread(&mut app);
    step(&mut app, 8);
    assert!(early > 0.0 && spread(&mut app) > early);
    step(&mut app, 60);
    assert_eq!(count::<Spark>(&mut app), 0, "sparks left behind");
}

/// How full a bar is, in percent.
fn gauge(app: &mut App, which: Gauge) -> f32 {
    let mut query = app.world_mut().query::<(&Gauge, &Node)>();
    let (_, node) = query
        .iter(app.world())
        .find(|(gauge, _)| **gauge == which)
        .expect("a bar");
    match node.width {
        Val::Percent(width) => width,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_panel_shows_the_state_of_the_tank_and_goes_away_with_the_run() {
    let mut app = app();
    assert_eq!(count::<PanelUi>(&mut app), 0, "not over the menu");
    tap(&mut app, KeyCode::Enter);
    step(&mut app, 2);
    assert_eq!(count::<PanelUi>(&mut app), 1);
    assert_eq!(gauge(&mut app, Gauge::Armor), 100.0);
    assert!(gauge(&mut app, Gauge::Fuel) > 99.0);

    let mut tanks = app
        .world_mut()
        .query_filtered::<(&mut Health, &mut Fuel), With<Tank>>();
    let (mut health, mut fuel) = tanks.single_mut(app.world_mut()).expect("a tank");
    health.damage(25);
    fuel.burn(1.0, 60.0);
    step(&mut app, 1);
    assert_eq!(gauge(&mut app, Gauge::Armor), 75.0);
    assert!((gauge(&mut app, Gauge::Fuel) - 50.0).abs() < 0.1);
    // One lamp at least, and never more than there are factories.
    let factories = count::<Factory>(&mut app);
    let mut lamps = app
        .world_mut()
        .query_filtered::<&BackgroundColor, With<CompassLamp>>();
    let lit = lamps
        .iter(app.world())
        .filter(|color| color.0 != palette::GAUGE_BACK)
        .count();
    assert!((1..=factories).contains(&lit), "{lit} of {factories}");

    tap(&mut app, KeyCode::Escape);
    tap(&mut app, KeyCode::KeyQ);
    step(&mut app, 2);
    assert_eq!(count::<PanelUi>(&mut app), 0);
}

#[test]
fn the_tank_flashes_when_it_is_hurt_and_then_looks_as_it_did() {
    let mut app = app();
    tap(&mut app, KeyCode::Enter);
    step(&mut app, 3);
    let colors = |app: &mut App| {
        let mut tanks = app.world_mut().query_filtered::<Entity, With<Tank>>();
        let tank = tanks.single(app.world()).expect("a tank");
        let mut children = app.world_mut().query::<&Children>();
        let children = children.query(app.world());
        children
            .iter_descendants(tank)
            .filter_map(|part| app.world().get::<Sprite>(part))
            .map(|sprite| sprite.color)
            .collect::<Vec<_>>()
    };
    let before = colors(&mut app);
    assert!(!before.is_empty());
    let mut tanks = app.world_mut().query_filtered::<&mut Health, With<Tank>>();
    tanks
        .single_mut(app.world_mut())
        .expect("a tank")
        .damage(10);
    step(&mut app, 1);
    assert!(
        colors(&mut app)
            .iter()
            .all(|color| *color == palette::FLASH)
    );
    step(&mut app, 30);
    assert_eq!(colors(&mut app), before);
}

#[test]
fn every_screen_sticks_to_characters_the_font_has() {
    // The built-in font draws anything much beyond ASCII as an empty box.
    let mut app = app();
    for screen in [
        AppState::MainMenu,
        AppState::Playing,
        AppState::Paused,
        AppState::Playing,
        AppState::LevelComplete,
        AppState::GameOver,
        AppState::Victory,
    ] {
        if state(&app) != screen {
            app.world_mut()
                .resource_mut::<NextState<AppState>>()
                .set(screen);
            step(&mut app, 2);
        }
        let mut texts = app.world_mut().query::<&Text>();
        assert!(texts.iter(app.world()).count() > 0, "{screen:?} is blank");
        for text in texts.iter(app.world()) {
            assert!(text.is_ascii(), "{screen:?} says {:?}", text.0);
        }
    }
}

#[test]
fn a_shell_is_drawn_on_the_frame_it_is_fired() {
    let mut app = app();
    tap(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Space);
    // One tick only. In a real maze the tank is usually pointing at a wall a
    // couple of cells away, so a shell's whole life can be over inside two.
    step(&mut app, 1);

    assert_eq!(count::<Shell>(&mut app), 1, "one shell, just fired");
    let mut query = app
        .world_mut()
        .query_filtered::<&Sprite, (With<Shell>, With<Sprite>)>();
    assert_eq!(
        query.iter(app.world()).count(),
        1,
        "a shell has to be drawn on the frame it appears, not the one after"
    );

    // Trigger held for five more seconds. A shell lives 0.9 s and one is fired
    // every 0.45 s, so a couple in the air at once is the ceiling — more than
    // that means dead shells and their sprites are piling up.
    step(&mut app, 300);
    let in_the_air = count::<Shell>(&mut app);
    assert!(in_the_air <= 3, "{in_the_air} shells still in the air");
}

#[test]
fn the_cleared_sector_overlay_shows_the_field_and_gives_way_to_the_next() {
    // `tests/smoke.rs` proves the win condition actually fires; what is being
    // checked here is what happens on the way into and out of the state, so the
    // state is entered directly rather than by fighting through a whole level.
    let mut app = app();
    tap(&mut app, KeyCode::Enter);
    let walls = count::<MazeWall>(&mut app);

    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::LevelComplete);
    step(&mut app, 2);
    assert_eq!(state(&app), AppState::LevelComplete);
    assert_eq!(count::<LevelCompleteUi>(&mut app), 1);
    assert_eq!(
        count::<MazeWall>(&mut app),
        walls,
        "the sector is still there to look at"
    );

    // The screen ignores the keyboard for its first half second.
    step(&mut app, 53);
    tap(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Playing);
    assert_eq!(count::<LevelCompleteUi>(&mut app), 0);
    assert_eq!(count::<PanelUi>(&mut app), 1, "one panel, not two");

    // The old walls are gone, and the new maze is drawn in full.
    let grid = &app.world().resource::<Maze>().grid;
    let boxes: usize = grid
        .walls()
        .map(|cell| grid.wall_boxes(cell).iter().count())
        .sum();
    assert_eq!(count::<MazeWall>(&mut app), boxes);
}

#[test]
fn a_full_run_survives_being_stepped_with_every_system_live() {
    // The catch-all: every schedule in the game actually runs, so every system's
    // world access and ordering gets validated. Everything is held down at once so
    // that driving, aiming and firing are all live while it does.
    let mut app = app();
    tap(&mut app, KeyCode::Enter);

    for held in [
        KeyCode::KeyD,
        KeyCode::KeyW,
        KeyCode::ArrowUp,
        KeyCode::ArrowRight,
        KeyCode::Space,
    ] {
        press(&mut app, held);
    }
    step(&mut app, 300);
    assert_eq!(state(&app), AppState::Playing);
}

/// How much ground this many chips of armor cover, in square pixels.
fn armor_area(chips: u32) -> f32 {
    chips as f32 * 16.0
}

/// For each factory, how many strips its armor is drawn as and the area they cover.
fn drawn_armor(app: &mut App) -> Vec<(usize, f32)> {
    let mut factories = app.world_mut().query_filtered::<Entity, With<Factory>>();
    let factories: Vec<Entity> = factories.iter(app.world()).collect();
    let mut strips = app
        .world_mut()
        .query_filtered::<(&ChildOf, &Sprite), With<ArmorStrip>>();
    factories
        .into_iter()
        .map(|factory| {
            let areas: Vec<f32> = strips
                .iter(app.world())
                .filter(|(parent, _)| parent.parent() == factory)
                .map(|(_, sprite)| {
                    sprite
                        .custom_size
                        .expect("a sized sprite")
                        .element_product()
                })
                .collect();
            (areas.len(), areas.iter().sum())
        })
        .collect()
}

fn aim_turret(app: &mut App, angle: f32) {
    let mut query = app.world_mut().query_filtered::<&mut Turret, With<Tank>>();
    let mut turret = query.single_mut(app.world_mut()).expect("one tank");
    turret.0 = angle;
}

/// The whole game with something to play sounds with, though nothing to hear them on, in
/// the middle of a level and quiet.
fn app_with_sound() -> App {
    let mut app = app();
    app.init_asset::<AudioSource>();
    app.world_mut()
        .run_system_cached(dinochrome_game::sound::make_sounds)
        .expect("sounds");
    tap(&mut app, KeyCode::Enter);
    step(&mut app, 2);
    app
}

/// Every sound that is playing.
fn playing(app: &mut App) -> Vec<Sound> {
    let mut voices = app.world_mut().query::<&Voice>();
    voices.iter(app.world()).map(|voice| voice.sound).collect()
}

/// Sets off an explosion some way from the tank.
fn explode(app: &mut App, params: BlastParams, away: Vec2) {
    let mut tanks = app.world_mut().query_filtered::<&Transform, With<Tank>>();
    let ear = tanks.single(app.world()).expect("a tank");
    let at = ear.translation.truncate() + away;
    blast::set_off(&mut app.world_mut().commands(), params, at, None);
}

#[test]
fn firing_makes_a_sound_that_goes_away_again() {
    let mut app = app_with_sound();
    assert_eq!(playing(&mut app), []);
    tap(&mut app, KeyCode::Space);
    assert_eq!(playing(&mut app), [Sound::Shot]);
    assert_eq!(count::<AudioPlayer>(&mut app), 1);
    // Half a second. Sounds keep to the real clock.
    step(&mut app, 45);
    assert!(!playing(&mut app).contains(&Sound::Shot));
}

#[test]
fn the_tank_being_hurt_can_be_heard() {
    let mut app = app_with_sound();
    let mut tanks = app.world_mut().query_filtered::<&mut Health, With<Tank>>();
    tanks
        .single_mut(app.world_mut())
        .expect("a tank")
        .damage(10);
    step(&mut app, 1);
    assert!(playing(&mut app).contains(&Sound::Hurt));
}

#[test]
fn explosions_sound_as_big_as_they_are_and_only_near_by() {
    for (params, sound) in [
        (BlastParams::SWARMER, Sound::Pop),
        (BlastParams::DRONE, Sound::Blast),
        (BlastParams::CORE, Sound::Boom),
        (BlastParams::BOSS, Sound::Cataclysm),
    ] {
        for (away, heard) in [(100.0, true), (1500.0, false)] {
            let mut app = app_with_sound();
            explode(&mut app, params, Vec2::X * away);
            step(&mut app, 1);
            assert_eq!(playing(&mut app).contains(&sound), heard, "{sound:?}");
        }
    }
}

#[test]
fn a_lot_going_on_at_once_does_not_pile_up() {
    let mut app = app_with_sound();
    for round in 0..200 {
        for index in 0..5 {
            let away = Vec2::from_angle(index as f32) * 150.0;
            explode(&mut app, BlastParams::SWARMER, away);
            explode(&mut app, BlastParams::DRONE, away);
        }
        step(&mut app, 1);
        let voices = playing(&mut app).len();
        assert!(voices <= MOST_VOICES + 5, "{voices} in round {round}");
    }
}

#[test]
fn a_missile_is_announced_from_however_far_away() {
    let mut app = app_with_sound();
    let maze = &app.world().resource::<Maze>().0;
    let tank = maze.grid.cell_center(maze.spawn);
    // The furthest corridor there is, out of earshot of any other sound.
    let at = maze
        .grid
        .open()
        .map(|cell| maze.grid.cell_center(cell))
        .max_by(|a, b| a.distance(tank).total_cmp(&b.distance(tank)))
        .expect("somewhere open");
    assert_eq!(synth::loudness(at.distance(tank)), 0.0);
    let mut commands = app.world_mut().commands();
    weapon::spawn_missile(&mut commands, WeaponParams::BOSS, at, Vec2::X, 0.0, false);
    step(&mut app, 1);
    let heard = playing(&mut app);
    assert!(heard.contains(&Sound::Missile), "{heard:?}");
    assert!(!heard.contains(&Sound::EnemyShot), "{heard:?}");
}

#[test]
fn the_players_missiles_are_drawn_counted_and_heard() {
    let mut app = app_with_sound();
    let line = |app: &mut App| {
        let mut lines = app.world_mut().query::<(&Readout, &Text)>();
        lines
            .iter(app.world())
            .find(|(which, _)| **which == Readout::Missiles)
            .expect("a count of missiles")
            .1
            .0
            .clone()
    };
    step(&mut app, 1);
    assert_eq!(line(&mut app), "MISSILES 5");
    press(&mut app, KeyCode::KeyE);
    step(&mut app, 2);
    assert_eq!(line(&mut app), "MISSILES 4");
    assert_eq!(count::<MissileArt>(&mut app), 1);
    let heard = playing(&mut app);
    assert!(heard.contains(&Sound::Launch), "{heard:?}");
    assert!(!heard.contains(&Sound::Shot), "{heard:?}");
}

#[test]
fn low_fuel_is_mentioned_now_and_then() {
    let mut app = app_with_sound();
    step(&mut app, 60);
    assert!(!playing(&mut app).contains(&Sound::LowFuel));
    let mut warnings = 0;
    let mut before = false;
    // Fifteen seconds.
    for _ in 0..15 * 90 {
        let mut tanks = app
            .world_mut()
            .query_filtered::<(&mut Fuel, &mut Health), With<Tank>>();
        let (mut fuel, mut health) = tanks.single_mut(app.world_mut()).expect("a tank");
        *fuel = Fuel::default();
        fuel.0.burn(1.0, 100.0);
        health.repair();
        step(&mut app, 1);
        let now = playing(&mut app).contains(&Sound::LowFuel);
        warnings += u32::from(now && !before);
        before = now;
    }
    assert_eq!(warnings, 3);
}

#[test]
fn a_bonus_tank_can_be_heard_but_a_new_game_cannot() {
    let mut app = app_with_sound();
    assert!(!playing(&mut app).contains(&Sound::Bonus));
    let mut run = app.world_mut().resource_mut::<Run>();
    run.tally.boss();
    run.tanks += 1;
    step(&mut app, 1);
    assert!(playing(&mut app).contains(&Sound::Bonus));
}

#[test]
fn every_way_a_level_can_end_has_its_own_tune() {
    for (end, tune) in [
        (AppState::LevelComplete, Sound::Cleared),
        (AppState::GameOver, Sound::Defeat),
        (AppState::Victory, Sound::Victory),
    ] {
        let mut app = app_with_sound();
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(end);
        step(&mut app, 2);
        let heard = playing(&mut app);
        let tunes = heard.iter().filter(|sound| sound.is_tune());
        assert_eq!(tunes.collect::<Vec<_>>(), [&tune]);
    }
}

#[test]
fn the_sound_can_be_turned_off_and_on() {
    let mut app = app_with_sound();
    explode(&mut app, BlastParams::DRONE, Vec2::X * 100.0);
    step(&mut app, 1);
    assert!(!playing(&mut app).is_empty());
    tap(&mut app, KeyCode::KeyM);
    assert!(app.world().resource::<Muted>().0);
    explode(&mut app, BlastParams::DRONE, Vec2::X * 100.0);
    step(&mut app, 3);
    assert_eq!(playing(&mut app), []);
    tap(&mut app, KeyCode::KeyM);
    explode(&mut app, BlastParams::DRONE, Vec2::X * 100.0);
    step(&mut app, 1);
    assert_eq!(playing(&mut app), [Sound::Blast]);
}

/// Drives the tank for a while and says how far it was drawn moving in each frame once it
/// was up to speed.
fn strides(difficulty: Difficulty) -> Vec<f32> {
    let mut app = app();
    app.world_mut().resource_mut::<MazeConfig>().difficulty = difficulty;
    app.insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    tap(&mut app, KeyCode::Enter);
    let place = |app: &mut App| {
        let mut tanks = app.world_mut().query_filtered::<&Transform, With<Tank>>();
        let tank = tanks.single(app.world()).expect("a tank");
        tank.translation.truncate()
    };
    // Whichever way is open.
    let maze = &app.world().resource::<Maze>().0;
    let key = [
        (IVec2::X, KeyCode::KeyD),
        (IVec2::NEG_X, KeyCode::KeyA),
        (IVec2::Y, KeyCode::KeyW),
        (IVec2::NEG_Y, KeyCode::KeyS),
    ]
    .into_iter()
    .max_by_key(|(way, _)| {
        (1..20)
            .take_while(|far| maze.grid.is_open(maze.spawn + *way * *far))
            .count()
    })
    .expect("a way out")
    .1;
    press(&mut app, key);
    step(&mut app, (25.0 / difficulty.speed()) as u32);
    let mut before = place(&mut app);
    (0..15)
        .map(|_| {
            step(&mut app, 1);
            let now = place(&mut app);
            let stride = now.distance(before);
            before = now;
            stride
        })
        .collect()
}

#[test]
fn things_move_evenly_at_every_speed() {
    let mut usual = 0.0;
    for difficulty in [
        Difficulty::Normal,
        Difficulty::VeryEasy,
        Difficulty::Easy,
        Difficulty::Hard,
        Difficulty::VeryHard,
    ] {
        let strides = strides(difficulty);
        let mean = strides.iter().sum::<f32>() / strides.len() as f32;
        if difficulty == Difficulty::Normal {
            usual = mean;
        }
        assert!(mean > 1.0, "{difficulty:?}: it should be moving");
        // The tank never seems slower than on normal.
        let expected = difficulty.speed().max(Difficulty::Normal.speed());
        assert!((mean / usual - expected / Difficulty::Normal.speed()).abs() < 0.05);
        for stride in &strides {
            assert!(
                (stride / mean - 1.0).abs() < 0.1,
                "{difficulty:?}: {strides:?}"
            );
        }
    }
}

#[test]
fn the_menu_only_mentions_the_level_once_it_has_been_changed() {
    let mut app = app();
    let choices = |app: &mut App| {
        let mut lines = app.world_mut().query_filtered::<&Text, With<GameChoices>>();
        lines.single(app.world()).expect("one line").0.clone()
    };
    step(&mut app, 1);
    assert_eq!(choices(&mut app), "Difficulty: normal");
    press(&mut app, KeyCode::ShiftLeft);
    tap(&mut app, KeyCode::ArrowUp);
    step(&mut app, 1);
    assert_eq!(
        choices(&mut app),
        "Start at level 2 of 20   Difficulty: normal"
    );
    tap(&mut app, KeyCode::KeyT);
    step(&mut app, 1);
    assert_eq!(
        choices(&mut app),
        "Start at level 2 of 20   8 tanks   Difficulty: normal"
    );
}

#[test]
fn a_drone_with_a_twist_carries_a_light() {
    for (level, lit) in [(1, false), (BOSS_LEVEL + 1, true)] {
        let mut app = app();
        app.world_mut().resource_mut::<MazeConfig>().level = level;
        tap(&mut app, KeyCode::Enter);
        step(&mut app, 400);
        assert!(count::<DroneArt>(&mut app) > 0);
        assert_eq!(count::<TwistLight>(&mut app) > 0, lit, "level {level}");
    }
}

#[test]
fn only_a_bulwark_with_a_twist_shows_a_shield() {
    for (level, shown) in [(6, false), (BOSS_LEVEL + 6, true)] {
        let mut app = app();
        app.world_mut().resource_mut::<MazeConfig>().level = level;
        tap(&mut app, KeyCode::Enter);
        let door = drone::Doorway {
            at: Vec2::splat(400.0),
            cell: IVec2::splat(6),
            out: Vec2::X,
            inside: 0.0,
        };
        let mut commands = app.world_mut().commands();
        let kind = DroneKind::Bulwark;
        drone::spawn_group(
            &mut commands,
            kind,
            door,
            Entity::PLACEHOLDER,
            (0, level),
            1,
        );
        step(&mut app, 2);
        assert_eq!(count::<ShieldArt>(&mut app) > 0, shown, "level {level}");
    }
}

/// How many pieces the picture of something has.
fn parts_of(app: &App, entity: Entity) -> usize {
    app.world()
        .get::<Children>(entity)
        .map_or(0, |parts| parts.len())
}

#[test]
fn a_buried_mine_is_only_a_light() {
    let mut app = app();
    tap(&mut app, KeyCode::Enter);
    step(&mut app, 2);
    let mine = mine::spawn(&mut app.world_mut().commands(), Vec2::splat(-500.0));
    app.world_mut().flush();
    app.world_mut().entity_mut(mine).insert(mine::Buried);
    step(&mut app, 2);
    assert_eq!(parts_of(&app, mine), 1);
    let light = app.world().get::<Children>(mine).expect("a picture")[0];
    assert!(app.world().get::<mine::Light>(light).is_some());
}

#[test]
fn a_swarm_that_is_stirred_up_changes_colour_and_buzzes() {
    for (level, angry) in [(2, false), (BOSS_LEVEL + 2, true)] {
        let mut app = app_with_sound();
        let door = drone::Doorway {
            at: Vec2::splat(400.0),
            cell: IVec2::splat(6),
            out: Vec2::X,
            inside: 0.0,
        };
        let mut commands = app.world_mut().commands();
        let kind = DroneKind::Swarmer;
        drone::spawn_group(
            &mut commands,
            kind,
            door,
            Entity::PLACEHOLDER,
            (0, level),
            77,
        );
        step(&mut app, 2);
        let mut swarm = app.world_mut().query::<(Entity, &drone::Swarm)>();
        let member = swarm
            .iter(app.world())
            .find(|(_, swarm)| swarm.group() == 77)
            .expect("one of them")
            .0;
        // Out of reach of the others, so that they survive it.
        app.world_mut()
            .get_mut::<Transform>(member)
            .expect("placed")
            .translation
            .y += 150.0;
        app.world_mut()
            .get_mut::<Health>(member)
            .expect("alive")
            .damage(1000);
        step(&mut app, 3);
        assert_eq!(playing(&mut app).contains(&Sound::Buzz), angry);
        let mut sprites = app.world_mut().query::<&Sprite>();
        let coloured = sprites
            .iter(app.world())
            .any(|sprite| sprite.color == palette::ANGRY);
        assert_eq!(coloured, angry, "level {level}");
    }
}

/// Gives the game a window of a certain size, as if on a phone.
fn open_window(app: &mut App, size: UVec2) {
    app.world_mut().spawn((
        Window {
            resolution: size.into(),
            ..default()
        },
        PrimaryWindow,
    ));
    step(app, 1);
}

/// A finger doing something on the screen.
fn finger(app: &mut App, id: u64, phase: TouchPhase, position: Vec2) {
    app.world_mut().write_message(TouchInput {
        phase,
        position,
        window: Entity::PLACEHOLDER,
        force: None,
        id,
    });
    step(app, 1);
}

/// The size of a phone's browser, held sideways.
const PHONE: UVec2 = UVec2::new(740, 340);

#[test]
fn the_left_thumb_drives_and_the_right_one_aims_and_fires() {
    let mut app = app();
    open_window(&mut app, PHONE);
    tap(&mut app, KeyCode::Enter);
    let bearing = |app: &mut App| {
        let mut turrets = app.world_mut().query_filtered::<&Turret, With<Tank>>();
        turrets.single(app.world()).expect("a tank").0
    };
    let drive = |app: &mut App| {
        let mut tanks = app
            .world_mut()
            .query_filtered::<&DriveCommand, With<Tank>>();
        tanks.single(app.world()).expect("a tank").0
    };

    // Both at once, each with a mind of its own.
    let (left, right) = (Vec2::new(120.0, 250.0), Vec2::new(600.0, 250.0));
    finger(&mut app, 1, TouchPhase::Started, left);
    assert_eq!(drive(&mut app), Vec2::ZERO, "no push yet");
    assert_eq!(count::<Shell>(&mut app), 0);
    finger(&mut app, 2, TouchPhase::Started, right);
    finger(&mut app, 1, TouchPhase::Moved, left + Vec2::X * 60.0);
    finger(&mut app, 2, TouchPhase::Moved, right - Vec2::Y * 60.0);
    assert!((drive(&mut app) - Vec2::X).length() < 1e-4);
    let mut fired = false;
    for _ in 0..60 {
        step(&mut app, 1);
        fired |= count::<Shell>(&mut app) > 0;
    }
    assert!((bearing(&mut app) - FRAC_PI_2).abs() < 0.01, "up is up");
    assert!(fired);

    // Letting go of one leaves the other alone, and the gun stays where it was.
    finger(&mut app, 2, TouchPhase::Ended, right);
    step(&mut app, 120);
    assert_eq!(count::<Shell>(&mut app), 0);
    assert!((bearing(&mut app) - FRAC_PI_2).abs() < 0.01);
    assert!((drive(&mut app) - Vec2::X).length() < 1e-4);
    finger(&mut app, 1, TouchPhase::Ended, left);
    assert_eq!(drive(&mut app), Vec2::ZERO);
}

#[test]
fn a_finger_still_down_after_a_pause_does_nothing_until_it_lifts() {
    let mut app = app();
    open_window(&mut app, PHONE);
    tap(&mut app, KeyCode::Enter);
    let right = Vec2::new(600.0, 250.0);
    finger(&mut app, 1, TouchPhase::Started, right);
    assert!(app.world().resource::<Thumbs>().aim().is_some());
    tap(&mut app, KeyCode::Escape);
    tap(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Playing);
    step(&mut app, 5);
    assert!(app.world().resource::<Thumbs>().aim().is_none());
    finger(&mut app, 1, TouchPhase::Ended, right);
    finger(&mut app, 1, TouchPhase::Started, right);
    assert!(app.world().resource::<Thumbs>().aim().is_some());
}

/// Clicks a button with the mouse, as Bevy would report it.
fn click(app: &mut App, which: Tappable) {
    let mut buttons = app.world_mut().query::<(&Tappable, &mut Interaction)>();
    let pressed = buttons
        .iter_mut(app.world_mut())
        .find(|(button, _)| **button == which);
    *pressed.expect("on the screen").1 = Interaction::Pressed;
    step(app, 1);
    let mut buttons = app.world_mut().query::<&mut Interaction>();
    for mut interaction in buttons.iter_mut(app.world_mut()) {
        interaction.set_if_neq(Interaction::None);
    }
    step(app, 1);
}

/// Taps a button with a finger of its own.
///
/// Nothing lays the screen out here, so this puts the button under the finger first.
fn push(app: &mut App, which: Tappable) {
    let at = Vec2::new(PHONE.x as f32 - 20.0, 300.0);
    let mut buttons = app
        .world_mut()
        .query::<(&Tappable, &mut ComputedNode, &mut UiGlobalTransform)>();
    let mut found = false;
    for (button, mut node, mut place) in buttons.iter_mut(app.world_mut()) {
        let here = *button == which;
        found |= here;
        node.size = if here { Vec2::splat(30.0) } else { Vec2::ZERO };
        *place = UiGlobalTransform::from_translation(at);
    }
    assert!(found, "{which:?} is not on the screen");
    finger(app, 9, TouchPhase::Started, at);
    finger(app, 9, TouchPhase::Ended, at);
}

#[test]
fn a_whole_game_can_be_started_and_left_without_a_keyboard() {
    let mut app = app();
    open_window(&mut app, PHONE);
    let difficulty = |app: &App| app.world().resource::<MazeConfig>().difficulty;
    push(&mut app, Tappable::Easier);
    assert_eq!(difficulty(&app), Difficulty::Easy);
    // By mouse as well.
    click(&mut app, Tappable::Harder);
    assert_eq!(difficulty(&app), Difficulty::Normal);
    // Only the button starts it.
    finger(&mut app, 1, TouchPhase::Started, Vec2::splat(5.0));
    finger(&mut app, 1, TouchPhase::Ended, Vec2::splat(5.0));
    assert_eq!(state(&app), AppState::MainMenu);
    push(&mut app, Tappable::Deploy);
    assert_eq!(state(&app), AppState::Playing);

    for (screen, after) in [
        (AppState::LevelComplete, AppState::Playing),
        (AppState::GameOver, AppState::MainMenu),
    ] {
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(screen);
        step(&mut app, 60);
        assert_eq!(state(&app), screen);
        finger(&mut app, 1, TouchPhase::Started, Vec2::splat(200.0));
        finger(&mut app, 1, TouchPhase::Ended, Vec2::splat(200.0));
        assert_eq!(state(&app), after);
    }
}

#[test]
fn a_tank_in_the_corner_stays_clear_of_the_thumbs() {
    let mut app = app();
    open_window(&mut app, PHONE);
    let mut cameras = app.world_mut().query::<&mut Camera>();
    let mut camera = cameras.single_mut(app.world_mut()).expect("one camera");
    camera.computed.target_info = Some(RenderTargetInfo {
        physical_size: PHONE,
        scale_factor: 1.0,
    });
    tap(&mut app, KeyCode::Enter);
    // How far the camera is from a tank in the corner of the maze, up and down.
    let off = |app: &mut App| {
        let mut tanks = app
            .world_mut()
            .query_filtered::<&mut Transform, With<Tank>>();
        let mut tank = tanks.single_mut(app.world_mut()).expect("a tank");
        tank.translation.x = 40.0;
        tank.translation.y = 40.0;
        step(app, 90);
        let mut tanks = app.world_mut().query_filtered::<&Transform, With<Tank>>();
        let tank = tanks.single(app.world()).expect("a tank").translation.y;
        let mut views = app
            .world_mut()
            .query_filtered::<&Transform, With<Camera2d>>();
        (views.single(app.world()).expect("one camera").translation.y - tank).abs()
    };
    assert!(off(&mut app) > 100.0, "the view stops at the edge");
    let at = Vec2::new(120.0, 250.0);
    finger(&mut app, 1, TouchPhase::Started, at);
    finger(&mut app, 1, TouchPhase::Ended, at);
    assert!(off(&mut app) < 1.0, "but not for a thumb");
}

#[test]
fn a_small_window_shows_as_much_of_the_maze() {
    let mut app = app();
    let zoom = |app: &mut App| {
        let mut cameras = app.world_mut().query::<&Projection>();
        match cameras.single(app.world()).expect("one camera") {
            Projection::Orthographic(view) => view.scale,
            _ => panic!("not flat"),
        }
    };
    assert_eq!(zoom(&mut app), 1.0);
    open_window(&mut app, PHONE);
    let scale = *app.world().resource::<ViewScale>();
    assert!((zoom(&mut app) * scale.field - 1.0).abs() < 1e-6);
    assert!(scale.text > scale.field, "text has to stay readable");
    assert!(PHONE.y as f32 * zoom(&mut app) > 650.0);
}

#[test]
fn a_swipe_of_the_right_thumb_launches_a_missile_that_way() {
    let mut app = app();
    open_window(&mut app, PHONE);
    tap(&mut app, KeyCode::Enter);
    let rockets = |app: &mut App| {
        let mut tanks = app.world_mut().query::<&Rockets>();
        tanks.single(app.world()).expect("a tank").0
    };
    finger(&mut app, 1, TouchPhase::Started, Vec2::new(120.0, 250.0));
    finger(&mut app, 1, TouchPhase::Moved, Vec2::new(180.0, 250.0));
    // Backwards, so that the gun has to turn all the way round first.
    finger(&mut app, 2, TouchPhase::Started, Vec2::new(560.0, 250.0));
    finger(&mut app, 2, TouchPhase::Moved, Vec2::new(530.0, 250.0));
    finger(&mut app, 2, TouchPhase::Moved, Vec2::new(490.0, 250.0));
    finger(&mut app, 2, TouchPhase::Ended, Vec2::new(490.0, 250.0));
    assert_eq!(rockets(&mut app), 5, "still turning");
    let mut heading = None;
    for _ in 0..60 {
        step(&mut app, 1);
        let (shells, missiles) = (count::<Shell>(&mut app), count::<Rocket>(&mut app));
        assert_eq!(shells, missiles, "a swipe does not fire the gun");
        let mut flying = app
            .world_mut()
            .query_filtered::<&dinochrome_game::player::Velocity, With<Rocket>>();
        if let Some(velocity) = flying.iter(app.world()).next() {
            heading = heading.or(Some(velocity.0.normalize()));
        }
    }
    let heading = heading.expect("launched");
    assert!(heading.distance(Vec2::NEG_X) < 0.05, "{heading}");
    assert_eq!(rockets(&mut app), 4, "just the one");
    let thumbs = app.world().resource::<Thumbs>();
    assert_eq!(thumbs.drive(), Some(Vec2::X), "still driving");
}

#[test]
fn a_tap_fires_one_shell_and_a_held_thumb_keeps_firing() {
    let mut app = app();
    open_window(&mut app, PHONE);
    tap(&mut app, KeyCode::Enter);
    let fired = |app: &mut App, steps: u32| {
        let mut seen = std::collections::HashSet::new();
        for _ in 0..steps {
            step(app, 1);
            let mut shells = app.world_mut().query_filtered::<Entity, With<Shell>>();
            seen.extend(shells.iter(app.world()));
        }
        seen.len()
    };
    let at = Vec2::new(560.0, 250.0);
    finger(&mut app, 1, TouchPhase::Started, at);
    finger(&mut app, 1, TouchPhase::Ended, at);
    assert_eq!(fired(&mut app, 90), 1);

    finger(&mut app, 2, TouchPhase::Started, at);
    assert!(fired(&mut app, 120) >= 3);
    // A slow slide only aims, however straight it is.
    finger(&mut app, 2, TouchPhase::Moved, at - Vec2::X * 80.0);
    finger(&mut app, 2, TouchPhase::Ended, at - Vec2::X * 80.0);
    step(&mut app, 60);
    let mut tanks = app.world_mut().query::<&Rockets>();
    assert_eq!(tanks.single(app.world()).expect("a tank").0, 5);
}

#[test]
fn a_thumb_that_comes_down_before_the_last_one_is_gone_still_counts() {
    let mut app = app();
    open_window(&mut app, PHONE);
    tap(&mut app, KeyCode::Enter);
    let fires = |app: &App| app.world().resource::<Thumbs>().fires();
    let (old, new) = (Vec2::new(500.0, 250.0), Vec2::new(560.0, 200.0));
    finger(&mut app, 1, TouchPhase::Started, old);
    step(&mut app, 60);
    finger(&mut app, 2, TouchPhase::Started, new);
    finger(&mut app, 1, TouchPhase::Ended, old);
    finger(&mut app, 2, TouchPhase::Moved, new + Vec2::X * 60.0);
    step(&mut app, 60);
    assert_eq!(app.world().resource::<Thumbs>().aim(), Some(Vec2::X));
    assert!(fires(&app));

    // A palm that brushes the screen does not take the stick away for good.
    finger(&mut app, 3, TouchPhase::Started, old);
    finger(&mut app, 3, TouchPhase::Ended, old);
    step(&mut app, 10);
    assert!(fires(&app));
    finger(&mut app, 2, TouchPhase::Ended, new);
    step(&mut app, 10);
    assert!(!fires(&app));
}

#[test]
fn the_right_thumb_may_rest_on_the_panel() {
    let mut app = app();
    // A tablet, where the edge of the screen is all panel.
    open_window(&mut app, UVec2::new(1180, 820));
    tap(&mut app, KeyCode::Enter);
    finger(&mut app, 1, TouchPhase::Started, Vec2::new(1140.0, 500.0));
    finger(&mut app, 1, TouchPhase::Moved, Vec2::new(1140.0, 440.0));
    let thumbs = app.world().resource::<Thumbs>();
    assert_eq!(thumbs.aim(), Some(Vec2::Y));
    assert_eq!(thumbs.drive(), None);
}

#[test]
fn everything_on_the_pause_screen_can_be_tapped() {
    let mut app = app();
    open_window(&mut app, PHONE);
    tap(&mut app, KeyCode::Enter);
    push(&mut app, Tappable::Pause);
    assert_eq!(state(&app), AppState::Paused);
    let says = |app: &mut App| {
        let mut buttons = app
            .world_mut()
            .query_filtered::<&Children, With<SoundButton>>();
        let text = buttons.single(app.world()).expect("one button")[0];
        app.world().get::<Text>(text).expect("a word").0.clone()
    };
    step(&mut app, 1);
    assert_eq!(says(&mut app), "SOUND ON");
    push(&mut app, Tappable::Sound);
    assert!(app.world().resource::<Muted>().0);
    assert_eq!(says(&mut app), "SOUND OFF");
    push(&mut app, Tappable::Resume);
    assert_eq!(state(&app), AppState::Playing);
    push(&mut app, Tappable::Pause);
    push(&mut app, Tappable::Quit);
    assert_eq!(state(&app), AppState::MainMenu);
}

#[test]
fn the_game_pauses_when_it_cannot_be_seen() {
    for upright in [false, true] {
        let mut app = app();
        open_window(&mut app, PHONE);
        tap(&mut app, KeyCode::Enter);
        step(&mut app, 5);
        assert_eq!(state(&app), AppState::Playing);
        if upright {
            let mut windows = app.world_mut().query::<&mut Window>();
            let mut window = windows.single_mut(app.world_mut()).expect("one window");
            window.resolution.set(PHONE.y as f32, PHONE.x as f32);
        } else {
            app.world_mut().write_message(WindowOccluded {
                window: Entity::PLACEHOLDER,
                occluded: true,
            });
        }
        step(&mut app, 2);
        assert_eq!(state(&app), AppState::Paused, "upright: {upright}");
    }
}

#[test]
fn tapping_the_title_brings_out_the_buttons_for_testing() {
    let mut app = app();
    open_window(&mut app, PHONE);
    fn shown<T: Component>(app: &mut App) -> bool {
        let mut nodes = app.world_mut().query_filtered::<&Node, With<T>>();
        nodes.single(app.world()).expect("one of them").display == Display::Flex
    }
    for _ in 0..4 {
        push(&mut app, Tappable::Title);
    }
    assert!(!shown::<Workshop>(&mut app) && shown::<Help>(&mut app));
    push(&mut app, Tappable::Title);
    assert!(shown::<Workshop>(&mut app) && !shown::<Help>(&mut app));
    let config = |app: &App| {
        let config = app.world().resource::<MazeConfig>();
        (config.level, config.tanks)
    };
    // The levels go round, so the last ones are not far.
    for (button, expected) in [
        (Tappable::LevelDown, (20, 4)),
        (Tappable::LevelDown, (19, 4)),
        (Tappable::LevelUp, (20, 4)),
        (Tappable::LevelUp, (1, 4)),
        (Tappable::LevelUp, (2, 4)),
        (Tappable::Tanks, (2, 8)),
    ] {
        push(&mut app, button);
        assert_eq!(config(&app), expected, "{button:?}");
    }
}
