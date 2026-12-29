//! Guns: what they fire, and how often they are allowed to.
//!
//! A weapon is a set of numbers and a cooldown. The cooldown lives here rather
//! than in a Bevy timer because fire rate is part of the simulation: it is counted
//! down in fixed ticks, so the same held trigger produces the same shells at the
//! same moments regardless of frame rate.

use glam::Vec2;

use crate::turret::wrap_angle;

/// How far off its nose a missile can still see its target, in radians.
///
/// One that has been sidestepped flies on instead of coming round again.
const SEEKER: f32 = 1.2;

/// How fast a missile that is finding its way turns, in radians per second. Sharply
/// enough to take a corner in a corridor.
const CORNERING: f32 = 10.0;

/// How well a missile that comes round a corner must be pointing at its target to be on
/// it, in radians. After that it steers as any missile does.
pub const ON_TARGET: f32 = 0.2;

/// Turns the velocity of a missile that is finding its way toward the next point on it.
pub fn corner(velocity: Vec2, toward: Vec2, dt: f32) -> Vec2 {
    let off = wrap_angle(toward.to_angle() - velocity.to_angle());
    let most = CORNERING * dt;
    Vec2::from_angle(off.clamp(-most, most)).rotate(velocity)
}

/// How far off a missile's nose its target is, in radians.
pub fn off_nose(velocity: Vec2, toward: Vec2) -> f32 {
    wrap_angle(toward.to_angle() - velocity.to_angle()).abs()
}

/// Whether a missile can no longer see its target, because it has been sidestepped.
pub fn is_past(velocity: Vec2, toward: Vec2) -> bool {
    off_nose(velocity, toward) > SEEKER
}

/// Turns the velocity of a missile toward its target, which is `toward` away from it.
///
/// It turns at `rate` radians per second and never changes speed.
pub fn home_in(velocity: Vec2, toward: Vec2, rate: f32, dt: f32) -> Vec2 {
    let off = wrap_angle(toward.to_angle() - velocity.to_angle());
    if toward == Vec2::ZERO || off.abs() > SEEKER {
        return velocity;
    }
    let most = rate * dt;
    Vec2::from_angle(off.clamp(-most, most)).rotate(velocity)
}

/// How far from its target a missile that comes round the side starts to straighten up,
/// in pixels.
const STRAIGHTEN: f32 = 280.0;

/// How near its target such a missile stops steering and flies straight on, in pixels.
///
/// So holding still gets you hit, and moving across its path at the last moment does not.
pub const COMMIT: f32 = 90.0;

/// Where a missile that comes round the side should head, if its target is `toward` away.
///
/// It keeps the target `swing` radians off its nose, which makes it fly in on a curve. So
/// its bearing keeps changing, and it takes leading to shoot one down.
pub fn swing_in(toward: Vec2, swing: f32) -> Vec2 {
    let share = ((toward.length() - COMMIT) / (STRAIGHTEN - COMMIT)).clamp(0.0, 1.0);
    Vec2::from_angle(swing * share).rotate(toward)
}

/// The furthest ahead a missile looks when it aims at where its target will be, in seconds.
const LONGEST_LEAD: f32 = 1.2;

/// Where a target `toward` away will be by the time a missile gets there, if the target
/// keeps going at `velocity`.
pub fn lead(toward: Vec2, velocity: Vec2, missile_speed: f32) -> Vec2 {
    toward + velocity * (toward.length() / missile_speed).min(LONGEST_LEAD)
}

/// The least and the most a missile from the boss swings to one side, in radians.
pub const SWING: (f32, f32) = (0.3, 0.8);

/// Tunable weapon characteristics.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeaponParams {
    /// Shell speed, in world units per second.
    pub shell_speed: f32,
    /// Seconds between shots.
    pub cooldown: f32,
    /// How far a shell travels before it fizzles out, in world units.
    pub range: f32,
    /// Damage one shell does on impact.
    pub damage: i32,
    /// How fast what it fires turns toward the player, in radians per second. Zero for
    /// a plain shell.
    pub homing: f32,
}

/// How much faster than usual a boss reloads, the more of its core is gone.
///
/// `core` is what is left of it, from 1 down to 0. The last boss is no worse than the
/// first in this: at twice the rate, there was no time left to shoot at it.
pub fn desperation(core: f32) -> f32 {
    1.0 + (1.0 - core.clamp(0.0, 1.0)) * 0.5
}

/// How many rockets a tank carries.
pub const ROCKETS: u32 = 5;

impl WeaponParams {
    /// The same weapon as if its clock ran `pace` times as fast. It reaches no further.
    pub fn at_pace(self, pace: f32) -> Self {
        Self {
            shell_speed: self.shell_speed * pace,
            cooldown: self.cooldown / pace,
            ..self
        }
    }

    /// The player tank's main gun.
    ///
    /// A shell crosses one 64 px cell in a tenth of a second and gives out after
    /// twelve of them. That range is further than the player can see and shorter
    /// than the maze, which is the balance being struck: it rewards looking down a
    /// corridor before committing to it, without letting anyone shell a factory
    /// from the far side of the level.
    pub const TANK: Self = Self {
        shell_speed: 640.0,
        cooldown: 0.45,
        range: 768.0,
        damage: 20,
        homing: 0.0,
    };

    /// The player's missiles, which the code calls rockets to tell them from the homing
    /// kind that the other side fires.
    ///
    /// They fly straight, a little slower than a shell and a little further. What they do
    /// is up to [`BlastParams::ROCKET`](crate::blast::BlastParams::ROCKET). There is no
    /// cooldown, because there are only [`ROCKETS`] of them.
    pub const ROCKET: Self = Self {
        shell_speed: 480.0,
        cooldown: 0.0,
        range: 900.0,
        damage: 0,
        homing: 0.0,
    };

    /// A launcher of homing missiles. No drone carries one yet: it is for the second
    /// lap of levels.
    ///
    /// A missile goes on well past where it was fired from, so that backing away does
    /// not lose it, and turns too sharply to sidestep. Shoot it down, or turn a corner.
    pub const MISSILE: Self = Self {
        shell_speed: 240.0,
        cooldown: 3.5,
        range: 560.0,
        damage: 30,
        homing: 2.4,
    };

    /// What a hunter with a twist fires: a missile that finds its own way through the
    /// maze.
    ///
    /// A little faster than the tank, and good for some fourteen cells, so it can be
    /// neither outrun nor hidden from. Shoot it down, or sidestep it at the last moment.
    pub const TRACKER: Self = Self {
        shell_speed: 200.0,
        cooldown: 3.5,
        range: 900.0,
        damage: 15,
        homing: 2.4,
    };

    /// What the boss fires: a lot of missiles, none of which hurts much.
    ///
    /// The range is enough to cross the whole clearing and go on into the maze, so there
    /// is no shelling the boss in safety from a doorway. They stop steering at
    /// [`COMMIT`], so they can be dodged.
    pub const BOSS: Self = Self {
        shell_speed: 340.0,
        cooldown: 2.0,
        range: 1600.0,
        damage: 12,
        homing: 2.6,
    };
}

impl Default for WeaponParams {
    fn default() -> Self {
        Self::TANK
    }
}

/// A gun, and how long until it can fire again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weapon {
    params: WeaponParams,
    cooldown: f32,
}

impl Weapon {
    /// A weapon loaded and ready to fire.
    pub fn new(params: WeaponParams) -> Self {
        Self {
            params,
            cooldown: 0.0,
        }
    }

    /// What this weapon fires.
    pub fn params(&self) -> WeaponParams {
        self.params
    }

    /// Seconds until it can fire again; zero when it is ready.
    pub fn cooldown(&self) -> f32 {
        self.cooldown
    }

    /// Counts one simulation tick off the cooldown.
    pub fn tick(&mut self, dt: f32) {
        self.cooldown = (self.cooldown - dt).max(0.0);
    }

    /// True if pulling the trigger right now would produce a shell.
    pub fn is_ready(&self) -> bool {
        self.cooldown <= 0.0
    }

    /// Fires if the weapon is ready, and reports whether it did.
    ///
    /// Callers are expected to spawn a shell exactly when this returns true, so it
    /// must not be called speculatively — it is the round leaving the barrel.
    pub fn fire(&mut self) -> bool {
        if !self.is_ready() {
            return false;
        }
        self.cooldown = self.params.cooldown;
        true
    }
}

impl Default for Weapon {
    fn default() -> Self {
        Self::new(WeaponParams::TANK)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missile_that_leads_aims_ahead_of_a_moving_target_only() {
        let toward = Vec2::new(340.0, 0.0);
        assert_eq!(lead(toward, Vec2::ZERO, 340.0), toward);
        assert_eq!(
            lead(toward, Vec2::Y * 180.0, 340.0),
            Vec2::new(340.0, 180.0)
        );
        // But never very far ahead.
        let far = lead(toward * 10.0, Vec2::Y * 100.0, 340.0);
        assert!((far.y - 100.0 * LONGEST_LEAD).abs() < 1e-3);
    }

    #[test]
    fn a_boss_reloads_faster_as_it_loses_its_core() {
        assert_eq!((desperation(1.0), desperation(0.0)), (1.0, 1.5));
        assert!(desperation(0.25) > desperation(0.75));
    }

    #[test]
    fn a_tracker_is_faster_than_the_tank_and_corners_within_a_corridor() {
        let gun = WeaponParams::TRACKER;
        assert!(gun.shell_speed > crate::hull::HullParams::TANK.max_speed);
        assert!(gun.shell_speed / CORNERING < 24.0, "too wide a turn");
        let up = corner(Vec2::X * 200.0, Vec2::Y, 1.0);
        assert!(up.normalize().distance(Vec2::Y) < 1e-3 && (up.length() - 200.0).abs() < 0.01);
        assert!(is_past(Vec2::X, Vec2::NEG_X) && !is_past(Vec2::X, Vec2::X));
    }
    use crate::FIXED_DT;

    /// Holds the trigger down for `ticks` and counts the shells that come out.
    fn held(weapon: &mut Weapon, ticks: u32) -> u32 {
        let mut shells = 0;
        for _ in 0..ticks {
            weapon.tick(FIXED_DT);
            if weapon.fire() {
                shells += 1;
            }
        }
        shells
    }

    #[test]
    fn a_missile_that_swings_in_arrives_from_the_side() {
        let gun = WeaponParams::BOSS;
        for swing in [SWING.0, SWING.1, -SWING.0, -SWING.1] {
            let mut at = Vec2::X * -500.0;
            let mut velocity = Vec2::from_angle(swing) * gun.shell_speed;
            let mut ticks = 0;
            while at.length() > 20.0 {
                velocity = home_in(velocity, swing_in(-at, swing), gun.homing, 1.0 / 60.0);
                at += velocity / 60.0;
                ticks += 1;
                assert!(ticks < 240, "{swing} never got there");
            }
            let from = at.angle_to(Vec2::NEG_X);
            assert!(from.abs() > 0.3 && from * swing > 0.0, "{swing}: {from}");
        }
    }

    #[test]
    fn a_fresh_weapon_can_fire_at_once() {
        let mut weapon = Weapon::default();
        assert!(weapon.is_ready());
        assert!(weapon.fire());
    }

    #[test]
    fn firing_locks_the_trigger_out_for_the_cooldown() {
        let mut weapon = Weapon::default();
        assert!(weapon.fire());
        assert!(!weapon.is_ready());
        assert!(!weapon.fire(), "a second shot in the same tick");
        assert_eq!(weapon.cooldown(), WeaponParams::TANK.cooldown);
    }

    #[test]
    fn a_failed_trigger_pull_does_not_extend_the_cooldown() {
        // Otherwise holding the trigger down would keep resetting the timer and
        // the gun would never fire again.
        let mut weapon = Weapon::default();
        weapon.fire();
        weapon.tick(FIXED_DT);
        let after_a_tick = weapon.cooldown();
        for _ in 0..10 {
            assert!(!weapon.fire());
        }
        assert_eq!(weapon.cooldown(), after_a_tick);
    }

    #[test]
    fn the_cooldown_runs_out_after_exactly_the_time_it_says() {
        let mut weapon = Weapon::default();
        weapon.fire();
        // 0.45 s at 60 Hz is 27 ticks.
        let ticks = (WeaponParams::TANK.cooldown / FIXED_DT).round() as u32;
        for tick in 1..ticks {
            weapon.tick(FIXED_DT);
            assert!(!weapon.is_ready(), "ready {tick} ticks in, too early");
        }
        weapon.tick(FIXED_DT);
        assert!(weapon.is_ready(), "should be ready after {ticks} ticks");
    }

    #[test]
    fn the_cooldown_never_runs_below_zero() {
        let mut weapon = Weapon::default();
        weapon.fire();
        for _ in 0..600 {
            weapon.tick(FIXED_DT);
        }
        assert_eq!(
            weapon.cooldown(),
            0.0,
            "an unbounded debt would delay a shot"
        );
    }

    #[test]
    fn a_held_trigger_fires_at_the_rate_the_cooldown_sets() {
        // Three seconds at one shot every 0.45 s: the first is free, then six more.
        let mut weapon = Weapon::default();
        let shells = held(&mut weapon, 180);
        assert_eq!(shells, 7, "3 s of held trigger");
    }

    #[test]
    fn fire_rate_does_not_depend_on_how_the_ticks_are_grouped() {
        let mut all_at_once = Weapon::default();
        let mut in_bursts = Weapon::default();
        let one_go = held(&mut all_at_once, 300);
        let split: u32 = (0..10).map(|_| held(&mut in_bursts, 30)).sum();
        assert_eq!(one_go, split);
        assert_eq!(all_at_once, in_bursts);
    }

    #[test]
    fn a_weapon_keeps_the_params_it_was_built_with() {
        let params = WeaponParams {
            shell_speed: 100.0,
            cooldown: 1.0,
            range: 200.0,
            damage: 3,
            homing: 0.0,
        };
        let mut weapon = Weapon::new(params);
        assert_eq!(weapon.params(), params);
        weapon.fire();
        assert_eq!(weapon.cooldown(), 1.0);
    }

    const TICK: f32 = 1.0 / 60.0;

    #[test]
    fn a_missile_turns_no_faster_than_its_rate_and_keeps_its_speed() {
        let velocity = Vec2::X * 200.0;
        let turned = home_in(velocity, Vec2::new(1.0, 1.0), 1.2, TICK);
        assert!((turned.to_angle() - 1.2 * TICK).abs() < 1e-5);
        assert!((turned.length() - 200.0).abs() < 1e-2);
        let other = home_in(velocity, Vec2::new(1.0, -1.0), 1.2, TICK);
        assert!((other.to_angle() + 1.2 * TICK).abs() < 1e-5);
    }

    #[test]
    fn a_missile_does_not_turn_past_its_target() {
        let velocity = Vec2::X * 200.0;
        let toward = Vec2::from_angle(0.001);
        let turned = home_in(velocity, toward, 1.2, TICK);
        assert!((turned.to_angle() - 0.001).abs() < 1e-5);
    }

    #[test]
    fn a_missile_that_has_been_sidestepped_flies_on() {
        let velocity = Vec2::X * 200.0;
        for toward in [Vec2::NEG_X, Vec2::Y, Vec2::new(-1.0, 1.0), Vec2::ZERO] {
            assert_eq!(home_in(velocity, toward, 1.2, TICK), velocity);
        }
    }
}
