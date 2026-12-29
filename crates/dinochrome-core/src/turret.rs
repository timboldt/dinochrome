//! Turret traverse.
//!
//! The turret rotates independently of the hull. That is kept from the 1982
//! original and it is most of what makes the tank interesting to drive: where you
//! are going and where you are pointing are two decisions, and in a maze they are
//! usually different.
//!
//! There are two ways to command one. A [`HandTurn`] swings it left or right for as
//! long as it is told to. [`step_angle`] sends it to a *direction* instead, which is what
//! drones, factories and a gamepad's right stick want. Unlike the hull, partial
//! deflection does not mean a slower traverse — where you point is where it goes,
//! at the one rate the mount can manage.
//!
//! Angles are radians counter-clockwise from +X, which is what [`Vec2::to_angle`]
//! and `Vec2::from_angle` use, and are kept folded into `(-PI, PI]` so that the
//! same bearing is always the same number.

use std::f32::consts::{PI, TAU};

use glam::Vec2;

/// Tunable turret characteristics.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TurretParams {
    /// How fast the turret can swing, in radians per second.
    pub traverse: f32,
}

impl TurretParams {
    /// Turret tuning for the player's tank.
    ///
    /// Three quarters of a turn per second, which a [`HandTurn`] has to wind up to:
    /// quick enough to answer something that has just come round a corner, slow
    /// enough that turning to face the other way is a decision with a cost.
    pub const TANK: Self = Self { traverse: PI * 1.5 };

    /// Turret tuning for every drone.
    pub const DRONE: Self = Self { traverse: PI };

    /// The same mount as if its clock ran `pace` times as fast.
    pub fn at_pace(self, pace: f32) -> Self {
        Self {
            traverse: self.traverse * pace,
        }
    }
}

impl Default for TurretParams {
    fn default() -> Self {
        Self::TANK
    }
}

/// Folds an angle into `(-PI, PI]`.
pub fn wrap_angle(angle: f32) -> f32 {
    let folded = angle.rem_euclid(TAU);
    if folded > PI { folded - TAU } else { folded }
}

/// The bearing an aim command points along, or `None` if it is not asking for
/// anything.
///
/// A released stick means "hold where you are", not "return to zero", so the
/// absence of a command has to be distinguishable from a command of zero degrees.
pub fn aim_angle(command: Vec2) -> Option<f32> {
    (command != Vec2::ZERO).then(|| command.to_angle())
}

/// The slowest a hand-turned turret goes, as a fraction of its traverse rate.
const CREEP: f32 = 0.067;

/// How long a turn has to be held to reach the full traverse rate, in seconds.
const WIND_UP: f32 = 0.3;

/// A turret being turned left and right by hand.
///
/// A key is either down or not, so one fixed rate has to be too coarse to line up
/// a distant shot or too slow to face a threat behind. Instead each turn starts at
/// a creep and winds up to the full rate: tap to nudge, hold to swing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HandTurn {
    /// Which way it is turning: 1 left, -1 right, 0 not at all.
    way: f32,
    /// How long it has been turning that way, in seconds.
    held: f32,
}

impl HandTurn {
    /// Turns `current` one tick left (positive `command`) or right (negative).
    ///
    /// Stopping or changing direction starts the wind-up again.
    pub fn step(&mut self, current: f32, command: f32, params: TurretParams, dt: f32) -> f32 {
        let way = if command == 0.0 {
            0.0
        } else {
            command.signum()
        };
        if way != self.way {
            *self = Self { way, held: 0.0 };
        }
        if way == 0.0 {
            return current;
        }
        // Squared, so the creep lasts long enough to be useful.
        let wound = (self.held / WIND_UP).min(1.0).powi(2);
        self.held += dt;
        let rate = params.traverse * (CREEP + (1.0 - CREEP) * wound);
        wrap_angle(current + command.clamp(-1.0, 1.0) * rate * dt)
    }
}

/// Advances a turret angle by one tick.
///
/// Turns whichever way round is shorter, and lands exactly on `desired` rather
/// than stepping past it and hunting back and forth across it forever.
pub fn step_angle(current: f32, desired: f32, params: TurretParams, dt: f32) -> f32 {
    let error = wrap_angle(desired - current);
    let limit = params.traverse * dt;
    if error.abs() <= limit {
        wrap_angle(desired)
    } else {
        // Exactly half a turn away is a tie, and `copysign` breaks it the same
        // way every time, which is all the simulation needs of it.
        wrap_angle(current + limit.copysign(error))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FIXED_DT;

    const P: TurretParams = TurretParams::DRONE;
    const TANK: TurretParams = TurretParams::TANK;

    /// Runs `ticks` simulation steps aiming at a constant bearing.
    fn run(mut angle: f32, desired: f32, ticks: u32) -> f32 {
        for _ in 0..ticks {
            angle = step_angle(angle, desired, P, FIXED_DT);
        }
        angle
    }

    /// Bearings spread around the circle, including both ends of the fold.
    const BEARINGS: [f32; 8] = [0.0, 0.7, PI * 0.5, 2.5, PI, -2.5, -PI * 0.5, -0.7];

    #[test]
    fn wrap_angle_leaves_angles_already_in_range_alone() {
        for angle in [0.0, 0.5, -0.5, PI, -PI + 0.001] {
            assert!(
                (wrap_angle(angle) - angle).abs() < 1e-6,
                "{angle} came back as {}",
                wrap_angle(angle)
            );
        }
    }

    #[test]
    fn wrap_angle_folds_whole_turns_away() {
        for turns in [-3.0, -1.0, 1.0, 2.0, 7.0] {
            let folded = wrap_angle(0.75 + turns * TAU);
            assert!((folded - 0.75).abs() < 1e-4, "{turns} turns gave {folded}");
        }
    }

    #[test]
    fn wrap_angle_always_lands_in_the_documented_half_open_range() {
        // Half a degree at a time, twice round in each direction.
        for step in -1440..=1440 {
            let angle = step as f32 * TAU / 720.0;
            let folded = wrap_angle(angle);
            assert!(
                folded > -PI - 1e-6 && folded <= PI + 1e-6,
                "{angle} folded to {folded}"
            );
        }
    }

    #[test]
    fn aim_angle_reads_a_direction_as_a_bearing() {
        assert_eq!(aim_angle(Vec2::X), Some(0.0));
        assert_eq!(aim_angle(Vec2::Y), Some(PI * 0.5));
        assert_eq!(aim_angle(Vec2::NEG_Y), Some(-PI * 0.5));
        // Length does not matter, only direction.
        let partial = aim_angle(Vec2::new(0.1, 0.1)).expect("a command");
        assert!((partial - PI * 0.25).abs() < 1e-6, "got {partial}");
    }

    #[test]
    fn no_aim_command_is_not_a_command_to_aim_at_zero() {
        assert_eq!(aim_angle(Vec2::ZERO), None);
    }

    #[test]
    fn a_bearing_within_reach_is_reached_exactly() {
        // One tick of traverse is PI/60; a hair less than that is one tick away.
        let desired = 0.05;
        assert_eq!(step_angle(0.0, desired, P, FIXED_DT), desired);
        // And it stays there rather than hunting around it.
        assert_eq!(step_angle(desired, desired, P, FIXED_DT), desired);
    }

    #[test]
    fn one_tick_never_swings_further_than_the_traverse_rate() {
        let limit = P.traverse * FIXED_DT;
        for from in BEARINGS {
            for to in BEARINGS {
                let stepped = step_angle(from, to, P, FIXED_DT);
                let swung = wrap_angle(stepped - from).abs();
                assert!(
                    swung <= limit + 1e-6,
                    "{from} to {to} swung {swung}, over the {limit} it may"
                );
            }
        }
    }

    #[test]
    fn the_turret_takes_the_short_way_round_the_fold() {
        // Just short of half a turn one way to just short of half a turn the
        // other: 0.28 radians the short way, and 6.0 the long way.
        let from = 3.0;
        let to = -3.0;
        let stepped = step_angle(from, to, P, FIXED_DT);
        assert!(
            wrap_angle(stepped - from) > 0.0,
            "should have kept turning the same way through the fold, got {stepped}"
        );
        // And it gets there in the few ticks the short way needs, not the
        // hundred and fifteen the long way would.
        let arrived = run(from, to, 6);
        assert!((arrived - to).abs() < 1e-4, "got {arrived}");
    }

    #[test]
    fn every_bearing_is_reachable_from_every_other_within_half_a_turn_of_traverse() {
        // The furthest any bearing can be from any other is half a turn, and half
        // a turn at PI rad/s takes a second. So 60 ticks is the worst case with
        // nothing to spare, which is the point of checking it: a turret that took
        // the long way round would need twice that.
        for from in BEARINGS {
            for to in BEARINGS {
                let arrived = run(from, to, 61);
                assert!(
                    (wrap_angle(arrived - to)).abs() < 1e-4,
                    "{from} never got to {to}, stalled at {arrived}"
                );
            }
        }
    }

    /// Turns by hand from zero for `ticks`, returning how far it got.
    fn by_hand(command: f32, ticks: u32) -> f32 {
        let mut hand = HandTurn::default();
        (0..ticks).fold(0.0, |angle, _| hand.step(angle, command, TANK, FIXED_DT))
    }

    #[test]
    fn turning_by_hand_goes_left_for_positive_and_mirrors_for_negative() {
        assert!(by_hand(1.0, 10) > 0.0);
        assert!((by_hand(1.0, 10) + by_hand(-1.0, 10)).abs() < 1e-5);
        assert_eq!(by_hand(0.0, 10), 0.0);
    }

    #[test]
    fn a_tap_nudges_and_a_hold_swings() {
        // The quickest tap, and an ordinary one of about a twelfth of a second.
        assert!(by_hand(1.0, 1).to_degrees() < 0.5);
        assert!(by_hand(1.0, 5).to_degrees() < 2.0);
        // Turning right round is still quick.
        assert!(by_hand(1.0, 33) > PI * 0.5, "a quarter turn");
        // Held long enough, it is going at the full rate and no faster.
        let last = by_hand(1.0, 41) - by_hand(1.0, 40);
        assert!((last - TANK.traverse * FIXED_DT).abs() < 1e-5, "got {last}");
    }

    #[test]
    fn letting_go_or_changing_direction_starts_slow_again() {
        for interruption in [0.0, -1.0] {
            let mut hand = HandTurn::default();
            for _ in 0..60 {
                hand.step(0.0, 1.0, TANK, FIXED_DT);
            }
            hand.step(0.0, interruption, TANK, FIXED_DT);
            let nudge = hand.step(0.0, 1.0, TANK, FIXED_DT);
            assert_eq!(nudge, by_hand(1.0, 1), "after {interruption}");
        }
    }

    #[test]
    fn turning_by_hand_carries_on_through_the_fold() {
        let mut hand = HandTurn::default();
        assert!(hand.step(PI - 1e-3, 1.0, TANK, FIXED_DT) < 0.0);
    }

    #[test]
    fn stepping_is_deterministic() {
        assert_eq!(run(0.3, -2.9, 17), run(0.3, -2.9, 17));
    }
}
