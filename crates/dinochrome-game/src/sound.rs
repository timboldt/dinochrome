//! Playing sounds.
//!
//! Purely for show, like the pictures: this watches what happens and has no say in it.
//! What the sounds are made of, and how loud and how often they play, is in
//! [`dinochrome_core::synth`].

use bevy::audio::{AudioPlayer, AudioSource, PlaybackSettings, Volume};
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use dinochrome_core::SimRng;
use dinochrome_core::synth::{self, MOST_VOICES, SAMPLE_RATE, Sound};

use crate::blast::Blast;
use crate::drone::Drone;
use crate::factory::FactoryArmor;
use crate::player::Tank;
use crate::weapon::{Faction, Health, Shell};

/// Whether the player has turned the sound off.
#[derive(Resource, Debug, Default)]
pub struct Muted(pub bool);

/// The key that turns the sound off and on.
const MUTE_KEY: KeyCode = KeyCode::KeyM;

/// How loud everything is together, which leaves room for several sounds at once.
const MASTER: f32 = 0.5;

/// Quieter than this is not worth playing.
const FAINTEST: f32 = 0.02;

/// How much faster or slower than usual a sound may play, so that repeats differ.
const VARIETY: f32 = 0.08;

/// The sounds, ready to play.
#[derive(Resource)]
pub struct Sounds {
    /// Each with its length in seconds.
    ready: HashMap<Sound, (Handle<AudioSource>, f32)>,
}

/// When each sound last started, and what keeps repeats from being all alike.
#[derive(Resource, Default)]
pub struct Desk {
    started: HashMap<Sound, f32>,
    rng: SimRng,
}

/// A sound that is playing.
///
/// It goes away on time whether or not it was ever heard. A browser plays nothing until
/// the player has pressed a key, and a machine may have no speakers.
#[derive(Component, Debug)]
pub struct Voice {
    /// Which sound it is.
    pub sound: Sound,
    left: f32,
}

/// Works out all the sounds, if there is anything to play them with.
pub fn make_sounds(mut commands: Commands, sources: Option<ResMut<Assets<AudioSource>>>) {
    let Some(mut sources) = sources else {
        return;
    };
    let ready = Sound::ALL.map(|sound| {
        let samples = sound.render();
        let length = samples.len() as f32 / SAMPLE_RATE as f32;
        let bytes = synth::wav(&samples).into();
        (sound, (sources.add(AudioSource { bytes }), length))
    });
    commands.insert_resource(Sounds {
        ready: ready.into_iter().collect(),
    });
}

/// Turns the sound off or on when the player asks for it.
pub fn toggle_mute(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    mut muted: ResMut<Muted>,
    voices: Query<Entity, With<Voice>>,
) {
    if keys.just_pressed(MUTE_KEY) {
        muted.0 = !muted.0;
        for voice in &voices {
            commands.entity(voice).despawn();
        }
    }
}

/// Clears away every sound that is over.
pub fn end_voices(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut voices: Query<(Entity, &mut Voice)>,
) {
    for (entity, mut voice) in &mut voices {
        voice.left -= time.delta_secs();
        if voice.left <= 0.0 {
            commands.entity(entity).despawn();
        }
    }
}

/// Shells that have just been fired.
type Fired<'w, 's> = Query<'w, 's, (&'static Transform, &'static Faction), Added<Shell>>;

/// Hit points that may have gone down.
type Injured<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static Transform, &'static Health, Has<Tank>),
    (Changed<Health>, Or<(With<Tank>, With<Drone>)>),
>;

/// Armor that may have been hit.
type Chipped<'w, 's> =
    Query<'w, 's, (Entity, &'static Transform, &'static FactoryArmor), Changed<FactoryArmor>>;

/// Everything there is to hear.
#[derive(SystemParam)]
pub struct Happenings<'w, 's> {
    fired: Fired<'w, 's>,
    blasts: Query<'w, 's, (&'static Transform, &'static Blast), Added<Blast>>,
    injured: Injured<'w, 's>,
    chipped: Chipped<'w, 's>,
    /// Hit points as they were.
    health: Local<'s, HashMap<Entity, i32>>,
    /// Chips and core as they were.
    armor: Local<'s, HashMap<Entity, (u32, f32)>>,
}

impl Happenings<'_, '_> {
    /// What has happened since the last look, and where.
    fn listen(&mut self) -> Vec<(Sound, Vec2)> {
        let mut heard = Vec::new();
        for (at, side) in &self.fired {
            let sound = match side {
                Faction::Player => Sound::Shot,
                Faction::Hostile => Sound::EnemyShot,
            };
            heard.push((sound, at.translation.truncate()));
        }
        for (at, blast) in &self.blasts {
            heard.push((
                Sound::of_explosion(&blast.params()),
                at.translation.truncate(),
            ));
        }
        for (entity, at, health, is_tank) in &self.injured {
            let now = health.current();
            let before = self.health.insert(entity, now).unwrap_or(now);
            let sound = if is_tank { Sound::Hurt } else { Sound::Clang };
            // What is destroyed makes itself heard anyway.
            if now < before && (is_tank || !health.is_dead()) {
                heard.push((sound, at.translation.truncate()));
            }
        }
        for (entity, at, armor) in &self.chipped {
            let now = (armor.chips(), armor.core_health());
            let before = self.armor.insert(entity, now).unwrap_or(now);
            let at = at.translation.truncate();
            if now.1 < before.1 {
                heard.push((Sound::Core, at));
            } else if now.0 < before.0 {
                heard.push((Sound::Chip, at));
            }
        }
        heard
    }

    /// Forgets everything that is no longer there.
    fn forget(&mut self, exists: impl Fn(Entity) -> bool) {
        self.health.retain(|entity, _| exists(*entity));
        self.armor.retain(|entity, _| exists(*entity));
    }
}

/// Whoever is listening: the tank, and failing that the camera.
type Listeners<'w, 's> = (
    Query<'w, 's, &'static Transform, With<Tank>>,
    Query<'w, 's, &'static Transform, With<Camera2d>>,
);

/// Plays whatever has just happened, as heard from the tank, or from the middle of the
/// screen when there is no tank.
pub fn play_sounds(
    mut commands: Commands,
    (time, muted, sounds): (Res<Time<Real>>, Res<Muted>, Option<Res<Sounds>>),
    mut desk: ResMut<Desk>,
    mut happenings: Happenings,
    (tanks, cameras): Listeners,
    voices: Query<(), With<Voice>>,
    all: Query<()>,
) {
    let mut heard = happenings.listen();
    happenings.forget(|entity| all.contains(entity));
    let Some(sounds) = sounds.filter(|_| !muted.0) else {
        return;
    };
    let ear = tanks
        .iter()
        .chain(&cameras)
        .next()
        .map_or(Vec2::ZERO, |at| at.translation.truncate());
    // Nearest first, because only one of each kind can start at a time.
    heard.sort_by(|a, b| a.1.distance(ear).total_cmp(&b.1.distance(ear)));

    let now = time.elapsed_secs();
    let mut playing = voices.iter().count();
    for (sound, at) in heard {
        let volume = sound.volume() * synth::loudness(at.distance(ear)) * MASTER;
        let last = desk.started.get(&sound);
        let too_soon = last.is_some_and(|last| now - last < sound.gap());
        let too_many = playing >= MOST_VOICES && !sound.is_important();
        if volume < FAINTEST || too_soon || too_many {
            continue;
        }
        desk.started.insert(sound, now);
        playing += 1;
        let speed = desk.rng.range(1.0 - VARIETY, 1.0 + VARIETY);
        let (source, length) = &sounds.ready[&sound];
        commands.spawn((
            Voice {
                sound,
                left: length / speed + 0.2,
            },
            AudioPlayer(source.clone()),
            PlaybackSettings::ONCE
                .with_volume(Volume::Linear(volume))
                .with_speed(speed),
        ));
    }
}
