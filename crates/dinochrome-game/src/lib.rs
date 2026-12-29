//! Bevy front end for dinochrome.
//!
//! The plugins are split so that the parts which decide *what happens* can run
//! without a renderer:
//!
//! - [`SimPlugin`] — state machine, maze, entities, input, fixed-timestep
//!   movement. Runs headlessly on `MinimalPlugins`; this is what the smoke test
//!   drives.
//! - [`PresentationPlugin`] — camera, sprites, UI overlays, sound. Needs a renderer.
//! - [`DinochromePlugin`] — both of the above; what `main` adds.

pub mod blast;
pub mod camera;
pub mod drone;
pub mod factory;
pub mod flash;
pub mod gallery;
pub mod maze;
pub mod menu;
pub mod mine;
pub mod palette;
pub mod panel;
pub mod player;
pub mod pointer;
pub mod run;
pub mod smooth;
pub mod sound;
pub mod state;
pub mod touch;
pub mod turret;
pub mod view;
pub mod weapon;

use bevy::app::{RunFixedMainLoop, RunFixedMainLoopSystems};
use bevy::ecs::schedule::ScheduleConfigs;
use bevy::ecs::system::ScheduleSystem;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::ui::UiSystems;
use bevy::window::WindowOccluded;
use dinochrome_core::FIXED_HZ;

pub use state::AppState;

/// Building a level: its maze, and everything that starts in it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
struct LevelSetup;

/// Clears away the last level and builds the next.
///
/// Chained because both the tank and the factories are placed on cells the maze
/// picked: neither can be created before the maze they stand in.
fn level_setup() -> ScheduleConfigs<ScheduleSystem> {
    (
        run::clear_field,
        state::reset_ending,
        maze::generate,
        player::spawn_tank,
        factory::spawn_factories,
    )
        .chain()
        .in_set(LevelSetup)
}

/// Draws a level that has just been built. It reads what [`level_setup`] created, so
/// it has to come after it.
fn level_dressing() -> ScheduleConfigs<ScheduleSystem> {
    (
        despawn_all::<maze::MazeWall>,
        despawn_all::<panel::PanelUi>,
        maze::render_walls,
        panel::spawn_panel,
        camera::snap_to_tank,
    )
        .chain()
        .after(LevelSetup)
}

/// Everything that decides what happens in the game.
pub struct SimPlugin;

impl Plugin for SimPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_hz(FIXED_HZ))
            .init_state::<AppState>()
            .init_resource::<maze::MazeConfig>()
            .init_resource::<state::EndScreenOpened>()
            .init_resource::<state::Ending>()
            .init_resource::<state::GalleryOpen>()
            .init_resource::<run::Run>()
            .init_resource::<pointer::Pointer>()
            .init_resource::<touch::Thumbs>()
            .init_resource::<touch::Taps>()
            // The maze and everything in it outlive the pause state, so their
            // lifetime is tied to the level rather than to `Playing`. A level starts
            // on leaving the menu, and on leaving the screen that ends the last one.
            .add_systems(OnExit(AppState::MainMenu), run::start.before(LevelSetup))
            .add_systems(
                OnExit(AppState::LevelComplete),
                run::advance.before(LevelSetup),
            )
            .add_systems(OnExit(AppState::MainMenu), level_setup())
            .add_systems(OnExit(AppState::LevelComplete), level_setup())
            .add_systems(OnEnter(AppState::MainMenu), run::clear_field)
            .add_systems(OnEnter(AppState::Playing), state::set_pace)
            .add_systems(OnExit(AppState::Playing), state::reset_pace)
            // Leaving `Playing` for any reason — paused, cleared, abandoned — has
            // to drop the held controls. Left set, they would be acted on the
            // instant play resumed, so a tank paused mid-throttle would lurch and
            // a held trigger would fire a shell into the pause screen.
            .add_systems(
                OnExit(AppState::Playing),
                (
                    player::clear_drive_input,
                    turret::clear_aim_input,
                    weapon::clear_fire_input,
                    touch::drop_thumbs,
                ),
            )
            .add_systems(
                Update,
                (
                    (
                        (state::choose_game, state::start_game)
                            .chain()
                            .run_if(state::gallery_closed),
                        state::toggle_gallery,
                    )
                        .chain()
                        .run_if(in_state(AppState::MainMenu)),
                    state::toggle_pause
                        .run_if(in_state(AppState::Playing).or_else(in_state(AppState::Paused))),
                    state::quit_to_menu.run_if(in_state(AppState::Paused)),
                    state::leave_level_complete.run_if(
                        in_state(AppState::LevelComplete).and_then(state::end_screen_ready),
                    ),
                    state::leave_the_game.run_if(
                        in_state(AppState::GameOver)
                            .or_else(in_state(AppState::Victory))
                            .and_then(state::end_screen_ready),
                    ),
                ),
            )
            .add_systems(OnEnter(AppState::LevelComplete), state::open_end_screen)
            .add_systems(OnEnter(AppState::GameOver), state::open_end_screen)
            .add_systems(OnEnter(AppState::Victory), state::open_end_screen)
            // `RunFixedMainLoop` runs *before* `Update`, so sampling input in
            // `Update` would feed the simulation input that is already a frame
            // stale. `BeforeFixedMainLoop` is the set Bevy provides for exactly
            // this: read the keyboard, then immediately tick the simulation with
            // what it said.
            .add_systems(
                RunFixedMainLoop,
                (
                    player::sample_drive_input,
                    turret::sample_aim_input,
                    weapon::sample_fire_input,
                    weapon::sample_launch_input,
                )
                    .in_set(RunFixedMainLoopSystems::BeforeFixedMainLoop)
                    .run_if(in_state(AppState::Playing)),
            )
            // One tick, in a fixed order, so the simulation is reproducible rather
            // than merely correct.
            //
            // The shape of it is: the drones decide what they want, then everything
            // moves, then everything shoots, then the dead are counted. Shells move
            // before the guns fire, so a shell spends its first tick sitting at the
            // muzzle where the player can see it leave. The reaping comes after the
            // shells have landed, so a factory destroyed this tick is gone this tick.
            //
            // Whatever is destroyed explodes from the next tick on, and what that
            // reaches is destroyed in turn. The level only ends once it is all over.
            .add_systems(
                FixedUpdate,
                (
                    run::end_chain,
                    drone::steer_drones,
                    (drone::aim_drones, drone::turn_shields).chain(),
                    player::move_hulls,
                    player::burn_fuel,
                    (drone::ram_tank, mine::trip_mines, mine::lay_mines).chain(),
                    turret::slew_turrets,
                    (
                        weapon::guide_missiles,
                        weapon::move_shells,
                        weapon::shoot_down_missiles,
                    )
                        .chain(),
                    (
                        weapon::fire_weapons,
                        weapon::launch_rockets,
                        factory::launch_missiles,
                    )
                        .chain(),
                    (blast::fly_shrapnel, blast::spread).chain(),
                    factory::regrow_armor,
                    factory::build_drones,
                    (drone::destroy_dead_drones, mine::blow_up_mines).chain(),
                    (
                        state::protect_the_winner,
                        player::lose_the_tank_when_it_dies,
                    )
                        .chain(),
                    factory::destroy_dead_factories,
                    (blast::feed_infernos, blast::throw_shrapnel).chain(),
                    (run::award_tanks, state::conclude, player::respawn_tank).chain(),
                )
                    .chain()
                    .run_if(in_state(AppState::Playing)),
            );
    }
}

/// Everything that decides what the game looks like.
pub struct PresentationPlugin;

impl Plugin for PresentationPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(palette::VOID))
            .init_resource::<sound::Muted>()
            .init_resource::<sound::Desk>()
            .init_resource::<view::ViewScale>()
            .init_resource::<menu::TitleTaps>()
            .init_resource::<touch::ByTouch>()
            // Bevy's own windows add this too, but the tests have none.
            .add_message::<WindowOccluded>()
            .add_systems(
                Startup,
                (
                    camera::spawn,
                    pointer::show_crosshair,
                    sound::make_sounds,
                    touch::make_sticks,
                ),
            )
            .add_systems(
                Update,
                (
                    touch::draw_sticks,
                    (sound::end_voices, sound::toggle_mute, sound::play_sounds).chain(),
                ),
            )
            .add_systems(
                PreUpdate,
                (view::fit_window, touch::read_taps, touch::note_touch)
                    .after(InputSystems)
                    .after(UiSystems::Focus),
            )
            .add_systems(
                RunFixedMainLoop,
                touch::track_thumbs
                    .in_set(RunFixedMainLoopSystems::BeforeFixedMainLoop)
                    .before(player::sample_drive_input)
                    .before(turret::sample_aim_input)
                    .before(weapon::sample_fire_input)
                    .before(weapon::sample_launch_input)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                RunFixedMainLoop,
                pointer::track_pointer
                    .in_set(RunFixedMainLoopSystems::BeforeFixedMainLoop)
                    .before(turret::sample_aim_input)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                RunFixedMainLoop,
                (
                    smooth::restore
                        .in_set(RunFixedMainLoopSystems::BeforeFixedMainLoop)
                        .before(turret::sample_aim_input),
                    smooth::draw_between.in_set(RunFixedMainLoopSystems::AfterFixedMainLoop),
                ),
            )
            .add_systems(FixedFirst, smooth::note_before)
            .add_systems(FixedLast, smooth::note_after)
            .add_systems(OnEnter(AppState::MainMenu), menu::spawn_main_menu)
            .add_systems(
                OnExit(AppState::MainMenu),
                (despawn_all::<menu::MainMenuUi>, level_dressing()),
            )
            .add_systems(OnExit(AppState::LevelComplete), level_dressing())
            .add_systems(
                OnEnter(AppState::MainMenu),
                (despawn_all::<maze::MazeWall>, despawn_all::<panel::PanelUi>),
            )
            .add_systems(OnEnter(AppState::Paused), menu::spawn_pause_overlay)
            .add_systems(OnExit(AppState::Paused), despawn_all::<menu::PauseUi>)
            .add_systems(
                OnEnter(AppState::LevelComplete),
                menu::spawn_level_complete_overlay,
            )
            .add_systems(
                OnExit(AppState::LevelComplete),
                despawn_all::<menu::LevelCompleteUi>,
            )
            .add_systems(OnEnter(AppState::GameOver), menu::spawn_game_over_overlay)
            .add_systems(OnExit(AppState::GameOver), despawn_all::<menu::GameOverUi>)
            .add_systems(OnEnter(AppState::Victory), menu::spawn_victory_overlay)
            .add_systems(OnExit(AppState::Victory), despawn_all::<menu::VictoryUi>)
            .add_systems(
                Update,
                (
                    (
                        menu::draw_choices,
                        menu::open_workshop,
                        menu::draw_sound_button,
                    ),
                    touch::pause_when_hidden.run_if(in_state(AppState::Playing)),
                    gallery::show_gallery
                        .run_if(resource_changed::<state::GalleryOpen>)
                        .after(state::toggle_gallery),
                    player::attach_tank_sprite,
                    weapon::attach_shell_sprites,
                    (weapon::attach_missile_sprites, weapon::sync_missile_art).chain(),
                    (mine::attach_mine_sprites, mine::blink_mines),
                    (
                        blast::attach_sparks,
                        blast::draw_sparks,
                        blast::draw_shrapnel,
                    )
                        .chain(),
                    (
                        drone::attach_drone_sprites,
                        drone::sync_drone_art,
                        drone::sync_shield_art,
                        drone::show_anger,
                    )
                        .chain(),
                    // The armor hangs off what the first of these attaches.
                    (factory::attach_factory_sprites, factory::draw_armor).chain(),
                    player::sync_hull_art,
                    turret::sync_barrels,
                    (flash::end_flashes, flash::start_flashes).chain(),
                    (
                        panel::draw_gauges,
                        (panel::draw_readouts, panel::flash_tanks),
                        panel::draw_compass,
                    ),
                    // Left running while paused so that a glide already in
                    // flight settles instead of freezing half-way.
                    camera::follow_tank
                        .run_if(in_state(AppState::Playing).or_else(in_state(AppState::Paused))),
                ),
            );
    }
}

/// The whole game.
pub struct DinochromePlugin;

impl Plugin for DinochromePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((SimPlugin, PresentationPlugin));
    }
}

/// Despawns every entity carrying the marker `T`, along with its children.
pub fn despawn_all<T: Component>(mut commands: Commands, entities: Query<Entity, With<T>>) {
    for entity in &entities {
        commands.entity(entity).despawn();
    }
}
