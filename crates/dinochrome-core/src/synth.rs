//! Every sound in the game, made from scratch out of arithmetic.
//!
//! There are no recordings. Each sound is a short recipe of tones and noise, worked out
//! once when the game starts, which keeps the download small.
//!
//! Also here are the rules for playing them: how loud something is at a distance, and how
//! soon the same sound may start again. Dozens of things can explode in one second, and
//! without rules that is just noise.

use std::f32::consts::TAU;

use crate::blast::BlastParams;
use crate::rng::SimRng;

/// Samples per second. Plenty for sounds like these.
pub const SAMPLE_RATE: u32 = 22_050;

/// The most sounds that may play at once.
pub const MOST_VOICES: usize = 14;

/// Everything within this distance is as loud as it gets, in pixels.
const NEAR: f32 = 250.0;

/// Nothing can be heard from beyond this distance, in pixels.
const FAR: f32 = 1000.0;

/// The kinds of sound.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Sound {
    /// The player's gun.
    Shot,
    /// The player launching a missile.
    Launch,
    /// Anyone else's gun.
    EnemyShot,
    /// A shell biting into a factory's armor.
    Chip,
    /// A hit on the core of the boss.
    Core,
    /// A shell that hurts a drone but does not destroy it.
    Clang,
    /// The player's tank being hurt.
    Hurt,
    /// One of the explosions that follow a bigger one.
    Rumble,
    /// A little explosion.
    Pop,
    /// An ordinary one.
    Blast,
    /// A big one, such as a factory's.
    Boom,
    /// The boss going up.
    Cataclysm,
    /// A missile has been launched at the player.
    Missile,
    /// Fuel is running low.
    LowFuel,
    /// A bonus tank.
    Bonus,
    /// The sector is clear.
    Cleared,
    /// The last tank is gone.
    Defeat,
    /// The boss is beaten.
    Victory,
    /// A swarm has been stirred up.
    Buzz,
}

impl Sound {
    /// All of them.
    pub const ALL: [Self; 19] = [
        Self::Shot,
        Self::Launch,
        Self::EnemyShot,
        Self::Chip,
        Self::Core,
        Self::Clang,
        Self::Hurt,
        Self::Rumble,
        Self::Pop,
        Self::Blast,
        Self::Boom,
        Self::Cataclysm,
        Self::Missile,
        Self::LowFuel,
        Self::Bonus,
        Self::Cleared,
        Self::Defeat,
        Self::Victory,
        Self::Buzz,
    ];

    /// What an explosion sounds like.
    pub fn of_explosion(params: &BlastParams) -> Self {
        let secondary = [
            BlastParams::DEBRIS,
            BlastParams::BOSS_DEBRIS,
            BlastParams::SHRAPNEL,
        ];
        let reach = params.reach;
        if secondary.contains(params) {
            Self::Rumble
        } else if reach < 50.0 {
            Self::Pop
        } else if reach < 100.0 {
            Self::Blast
        } else if reach < 400.0 {
            Self::Boom
        } else {
            Self::Cataclysm
        }
    }

    /// How loud it is up close, from 0 to 1.
    pub const fn volume(self) -> f32 {
        match self {
            Self::EnemyShot | Self::Clang => 0.2,
            Self::Chip => 0.22,
            Self::Shot | Self::Pop => 0.3,
            // Steady notes sound far louder than noise that dies away.
            Self::Missile => 0.14,
            Self::LowFuel => 0.18,
            Self::Buzz => 0.25,
            Self::Bonus | Self::Cleared | Self::Defeat => 0.3,
            Self::Core | Self::Blast | Self::Rumble | Self::Launch => 0.45,
            Self::Victory => 0.5,
            Self::Hurt => 0.6,
            Self::Boom => 0.7,
            Self::Cataclysm => 1.0,
        }
    }

    /// The least time from the start of one to the start of the next, in seconds.
    pub const fn gap(self) -> f32 {
        match self {
            Self::Shot | Self::Chip => 0.03,
            Self::EnemyShot | Self::Clang | Self::Pop => 0.06,
            Self::Blast | Self::Core => 0.08,
            Self::Rumble | Self::Launch => 0.1,
            Self::Hurt => 0.15,
            Self::Boom | Self::Missile => 0.25,
            Self::Buzz => 0.5,
            Self::Cataclysm
            | Self::LowFuel
            | Self::Bonus
            | Self::Cleared
            | Self::Defeat
            | Self::Victory => 1.0,
        }
    }

    /// Whether it is played even when there are already too many.
    pub const fn is_important(self) -> bool {
        !matches!(
            self,
            Self::EnemyShot | Self::Chip | Self::Clang | Self::Rumble | Self::Pop | Self::Blast
        )
    }

    /// Whether it is made of notes, and so should always be played in the same key.
    pub const fn is_tune(self) -> bool {
        matches!(
            self,
            Self::Missile
                | Self::LowFuel
                | Self::Bonus
                | Self::Cleared
                | Self::Defeat
                | Self::Victory
        )
    }

    /// Works out the sound, one sample after another.
    pub fn render(self) -> Vec<i16> {
        let mut noise = Noise::new(self as u64);
        let samples = match self {
            // A falling zap with a bit of a crack at the start.
            Self::Shot => {
                let mut tone = Tone::default();
                make(0.16, |t| {
                    let zap = tone.square(sweep(880.0, 140.0, t / 0.16));
                    (0.6 * zap + noise.below(4000.0) * decay(t, 0.03)) * decay(t, 0.07)
                })
            }
            // A whoosh that rushes away.
            Self::Launch => make(0.5, |t| {
                noise.below(sweep(500.0, 2600.0, t / 0.5)) * (t / 0.03).min(1.0) * decay(t, 0.16)
            }),
            Self::EnemyShot => {
                let mut tone = Tone::default();
                make(0.14, |t| {
                    tone.triangle(sweep(620.0, 240.0, t / 0.14)) * decay(t, 0.06)
                })
            }
            Self::Chip => make(0.07, |t| noise.above(2500.0) * decay(t, 0.015)),
            // Two notes that do not quite agree, like a cracked bell.
            Self::Core => {
                let (mut low, mut high) = (Tone::default(), Tone::default());
                make(0.4, |t| {
                    (low.triangle(660.0) + 0.7 * high.triangle(1005.0)) * decay(t, 0.12)
                })
            }
            Self::Clang => {
                let (mut low, mut high) = (Tone::default(), Tone::default());
                make(0.12, |t| {
                    (low.square(410.0) + 0.6 * high.square(1130.0)) * decay(t, 0.03)
                })
            }
            Self::Hurt => {
                let mut tone = Tone::default();
                make(0.32, |t| {
                    let growl = tone.square(sweep(190.0, 60.0, t / 0.32));
                    (0.7 * growl + noise.below(900.0)) * decay(t, 0.13)
                })
            }
            // Swells up instead of starting with a crack, so that a string of them rolls.
            Self::Rumble => {
                let mut rumble = explosion(&mut noise, 0.7, (420.0, 80.0), (90.0, 42.0));
                let swell = 0.04 * SAMPLE_RATE as f32;
                for (index, sample) in rumble.iter_mut().enumerate() {
                    *sample *= (index as f32 / swell).min(1.0);
                }
                rumble
            }
            Self::Pop => explosion(&mut noise, 0.25, (3000.0, 400.0), (170.0, 70.0)),
            Self::Blast => explosion(&mut noise, 0.55, (2200.0, 180.0), (130.0, 45.0)),
            Self::Boom => explosion(&mut noise, 1.3, (1600.0, 90.0), (100.0, 32.0)),
            // One great explosion with a string of others rolling after it.
            Self::Cataclysm => {
                let mut whole = explosion(&mut noise, 3.4, (1300.0, 45.0), (85.0, 26.0));
                for (start, loud) in [(0.5, 0.6), (0.95, 0.5), (1.5, 0.55), (2.0, 0.35)] {
                    let after = explosion(&mut noise, 1.1, (700.0, 60.0), (80.0, 28.0));
                    let first = (start * SAMPLE_RATE as f32) as usize;
                    for (sample, more) in whole[first..].iter_mut().zip(after) {
                        *sample += more * loud;
                    }
                }
                whole
            }
            // Wings: a rough note that flutters, high enough for small speakers. It swells up
            // and lasts, to be heard after the explosion that starts it.
            Self::Buzz => {
                let (mut low, mut high) = (Tone::default(), Tone::default());
                make(1.1, |t| {
                    let pitch = 330.0 + 45.0 * (TAU * 4.0 * t).sin();
                    let flutter = 0.6 + 0.4 * (TAU * 30.0 * t).sin();
                    let wings = low.square(pitch) + 0.6 * high.square(pitch * 1.51);
                    wings * flutter * (t / 0.25).min(1.0) * ((1.1 - t) / 0.3).min(1.0)
                })
            }
            // A quick warble.
            Self::Missile => {
                let mut tone = Tone::default();
                make(0.27, |t| {
                    let high = ((t / 0.045) as u32).is_multiple_of(2);
                    tone.square(if high { 1180.0 } else { 880.0 }) * decay(t, 0.2)
                })
            }
            Self::LowFuel => tune(&[(-9, 0.0, 0.1), (-9, 0.17, 0.1)]),
            Self::Bonus => tune(&[
                (0, 0.0, 0.08),
                (4, 0.08, 0.08),
                (7, 0.16, 0.08),
                (12, 0.24, 0.4),
            ]),
            Self::Cleared => tune(&[
                (0, 0.0, 0.13),
                (5, 0.14, 0.13),
                (9, 0.28, 0.2),
                (5, 0.5, 0.7),
                (9, 0.5, 0.7),
                (12, 0.5, 0.7),
            ]),
            Self::Defeat => tune(&[
                (-5, 0.0, 0.25),
                (-9, 0.28, 0.25),
                (-12, 0.56, 0.25),
                (-17, 0.84, 0.9),
                (-24, 0.84, 0.9),
            ]),
            // Up, up again and further, and a big chord to finish.
            Self::Victory => tune(&[
                (0, 0.0, 0.18),
                (4, 0.2, 0.18),
                (7, 0.4, 0.18),
                (12, 0.6, 0.45),
                (4, 0.6, 0.45),
                (9, 1.1, 0.18),
                (12, 1.3, 0.18),
                (14, 1.5, 0.18),
                (16, 1.7, 0.35),
                (7, 1.7, 0.35),
                (14, 2.1, 0.18),
                (11, 2.1, 0.18),
                (12, 2.5, 1.4),
                (7, 2.5, 1.4),
                (4, 2.5, 1.4),
                (-12, 2.5, 1.4),
            ]),
        };
        finish(samples)
    }
}

/// How loud something is at a distance, from 1 right here to 0 out of earshot.
pub fn loudness(distance: f32) -> f32 {
    let far = ((distance - NEAR) / (FAR - NEAR)).clamp(0.0, 1.0);
    (1.0 - far) * (1.0 - far)
}

/// Wraps samples up as a WAV file, with one channel of 16-bit samples.
pub fn wav(samples: &[i16]) -> Vec<u8> {
    let size = samples.len() as u32 * 2;
    let mut file = Vec::with_capacity(44 + size as usize);
    file.extend(b"RIFF");
    file.extend((36 + size).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16u32.to_le_bytes());
    // Plain samples, one channel.
    file.extend(1u16.to_le_bytes());
    file.extend(1u16.to_le_bytes());
    file.extend(SAMPLE_RATE.to_le_bytes());
    file.extend((SAMPLE_RATE * 2).to_le_bytes());
    // Bytes and bits to a sample.
    file.extend(2u16.to_le_bytes());
    file.extend(16u16.to_le_bytes());
    file.extend(b"data");
    file.extend(size.to_le_bytes());
    for sample in samples {
        file.extend(sample.to_le_bytes());
    }
    file
}

/// Asks for each sample of a sound that lasts `length` seconds, given its time.
fn make(length: f32, mut sample: impl FnMut(f32) -> f32) -> Vec<f32> {
    (0..(length * SAMPLE_RATE as f32) as usize)
        .map(|index| sample(index as f32 / SAMPLE_RATE as f32))
        .collect()
}

/// Plays notes, each given as semitones above the C in the middle of the treble staff,
/// when it starts, and how long it lasts, in seconds.
fn tune(notes: &[(i32, f32, f32)]) -> Vec<f32> {
    const C: f32 = 523.25;
    let end = notes.iter().map(|note| note.1 + note.2).fold(0.0, f32::max);
    let mut whole = make(end, |_| 0.0);
    for &(step, start, length) in notes {
        let pitch = C * (step as f32 / 12.0).exp2();
        let mut tone = Tone::default();
        let note = make(length, |t| {
            // Soft edges, so that no note starts or stops with a click.
            let edge = (t.min(length - t) / 0.006).min(1.0);
            tone.square(pitch) * edge * decay(t, length)
        });
        let first = (start * SAMPLE_RATE as f32) as usize;
        for (sample, more) in whole[first..].iter_mut().zip(note) {
            *sample += more;
        }
    }
    whole
}

/// Noise that gets duller as it dies away, over a thump that gets deeper.
fn explosion(
    noise: &mut Noise,
    length: f32,
    (bright, dull): (f32, f32),
    (high, low): (f32, f32),
) -> Vec<f32> {
    let mut thump = Tone::default();
    make(length, |t| {
        let share = t / length;
        let roar = noise.below(sweep(bright, dull, share)) * 2.0;
        (roar + 0.8 * thump.sine(sweep(high, low, share))) * decay(t, length * 0.28)
    })
}

/// Brings a sound up to full volume, takes the clicks off its ends, and rounds it off.
fn finish(mut samples: Vec<f32>) -> Vec<i16> {
    /// Seconds the ends take to fade.
    const FADE: f32 = 0.004;

    let fade = FADE * SAMPLE_RATE as f32;
    let count = samples.len();
    for (index, sample) in samples.iter_mut().enumerate() {
        let from_end = index.min(count - 1 - index) as f32;
        *sample *= (from_end / fade).min(1.0);
    }
    let peak = samples
        .iter()
        .fold(f32::EPSILON, |peak, it| peak.max(it.abs()));
    let scale = 0.9 * f32::from(i16::MAX) / peak;
    samples.iter().map(|it| (it * scale) as i16).collect()
}

/// Goes from one pitch to another, evenly to the ear.
fn sweep(from: f32, to: f32, share: f32) -> f32 {
    from * (to / from).powf(share)
}

/// Dies away. After `time` seconds, about a third is left.
fn decay(t: f32, time: f32) -> f32 {
    (-t / time).exp()
}

/// A steady tone whose pitch can change as it goes.
#[derive(Default)]
struct Tone {
    /// How far through a wave it is, from 0 to 1.
    phase: f32,
}

impl Tone {
    fn advance(&mut self, pitch: f32) -> f32 {
        self.phase = (self.phase + pitch / SAMPLE_RATE as f32).fract();
        self.phase
    }

    fn sine(&mut self, pitch: f32) -> f32 {
        (self.advance(pitch) * TAU).sin()
    }

    fn square(&mut self, pitch: f32) -> f32 {
        if self.advance(pitch) < 0.5 { 1.0 } else { -1.0 }
    }

    fn triangle(&mut self, pitch: f32) -> f32 {
        4.0 * (self.advance(pitch) - 0.5).abs() - 1.0
    }
}

/// Hiss, which can be made duller or thinner.
struct Noise {
    rng: SimRng,
    smooth: f32,
}

impl Noise {
    fn new(seed: u64) -> Self {
        Self {
            rng: SimRng::from_seed(seed),
            smooth: 0.0,
        }
    }

    /// Only what is below a pitch.
    fn below(&mut self, pitch: f32) -> f32 {
        let raw = self.rng.range(-1.0, 1.0);
        let follow = 1.0 - (-TAU * pitch / SAMPLE_RATE as f32).exp();
        self.smooth += follow * (raw - self.smooth);
        self.smooth
    }

    /// Only what is above a pitch.
    fn above(&mut self, pitch: f32) -> f32 {
        let raw = self.rng.range(-1.0, 1.0);
        let follow = 1.0 - (-TAU * pitch / SAMPLE_RATE as f32).exp();
        self.smooth += follow * (raw - self.smooth);
        raw - self.smooth
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How often a sound crosses zero in a second, which goes up with its pitch.
    fn crossings(samples: &[i16]) -> f32 {
        let count = samples
            .windows(2)
            .filter(|pair| (pair[0] < 0) != (pair[1] < 0))
            .count();
        count as f32 * SAMPLE_RATE as f32 / samples.len() as f32
    }

    #[test]
    fn every_sound_is_loud_enough_and_neither_clips_nor_clicks() {
        for sound in Sound::ALL {
            let samples = sound.render();
            let peak = samples.iter().map(|it| i32::from(*it).abs()).max();
            let peak = peak.expect("not empty");
            assert!(
                (28_000..32_000).contains(&peak),
                "{sound:?} peaks at {peak}"
            );
            assert_eq!(samples[0], 0, "{sound:?} starts with a click");
            assert_eq!(samples[samples.len() - 1], 0, "{sound:?} ends with one");
            // Nothing that pushes the speaker to one side and holds it there.
            let sum: i64 = samples.iter().map(|it| i64::from(*it)).sum();
            let mean = sum / samples.len() as i64;
            assert!(mean.abs() < 2500, "{sound:?} is off centre by {mean}");
        }
    }

    #[test]
    fn bigger_explosions_are_longer_and_deeper() {
        let sizes = [Sound::Pop, Sound::Blast, Sound::Boom, Sound::Cataclysm];
        for pair in sizes.windows(2) {
            let (small, big) = (pair[0].render(), pair[1].render());
            assert!(big.len() > small.len(), "{pair:?}");
            assert!(crossings(&big) < crossings(&small), "{pair:?}");
            assert!(pair[1].volume() > pair[0].volume(), "{pair:?}");
        }
    }

    #[test]
    fn what_follows_an_explosion_is_a_low_rumble() {
        for params in [
            BlastParams::DEBRIS,
            BlastParams::BOSS_DEBRIS,
            BlastParams::SHRAPNEL,
        ] {
            assert_eq!(Sound::of_explosion(&params), Sound::Rumble);
        }
        assert_eq!(Sound::of_explosion(&BlastParams::SWARMER), Sound::Pop);
        let rumble = crossings(&Sound::Rumble.render());
        assert!(rumble * 2.0 < crossings(&Sound::Pop.render()));
        assert!(rumble < crossings(&Sound::Blast.render()));
    }

    #[test]
    fn a_sound_is_the_same_every_time() {
        assert_eq!(Sound::Boom.render(), Sound::Boom.render());
    }

    #[test]
    fn all_of_them_together_are_small() {
        let samples: usize = Sound::ALL.iter().map(|it| it.render().len()).sum();
        assert!(samples * 2 < 800_000, "{} bytes", samples * 2);
    }

    #[test]
    fn things_get_quieter_with_distance_until_they_cannot_be_heard() {
        assert_eq!(loudness(0.0), 1.0);
        assert_eq!(loudness(NEAR), 1.0);
        assert!(loudness(500.0) < 0.6 && loudness(500.0) > loudness(800.0));
        assert_eq!(loudness(FAR), 0.0);
        assert_eq!(loudness(5000.0), 0.0);
    }

    #[test]
    fn a_wav_file_says_how_long_it_is() {
        let file = wav(&[1, -2, 3]);
        assert_eq!(file.len(), 44 + 6);
        assert_eq!(&file[..4], b"RIFF");
        assert_eq!(&file[8..16], b"WAVEfmt ");
        assert_eq!(file[4..8], 42u32.to_le_bytes());
        assert_eq!(file[40..44], 6u32.to_le_bytes());
        assert_eq!(file[46..48], (-2i16).to_le_bytes());
    }
}
