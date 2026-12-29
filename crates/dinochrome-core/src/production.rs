//! A factory's production line: how often it builds, and how it takes being shot.
//!
//! Shooting at a factory frightens it. Each hit on its armor doubles how fast it
//! builds, up to a limit, and it calms down in stages once it is left alone. An
//! attack that is not finished therefore leaves things worse than before it.

use crate::drone::NEST_LEVEL;
use crate::{LAST_LEVEL, is_boss_level};

/// Seconds between drones on the first level, for a factory nobody is bothering.
const FIRST_INTERVAL: f32 = 6.5;

/// How much sooner each drone comes on every level after that, in seconds.
const INTERVAL_STEP: f32 = 0.375;

/// The longest it is on any level but the first. The kinds of drone on levels 2 to 4 have
/// no guns, so what makes those levels harder is that there are more of them.
const LONGEST_AFTER_FIRST: f32 = 5.0;

/// The shortest that gets.
const SHORTEST_INTERVAL: f32 = 3.5;

/// How many of its own drones a factory may have alive at once, when it is calm.
///
/// Three on the first level, then one more on levels 2 and 7, and another on the last
/// level before the boss comes back. A player who parks
/// somewhere safe and farms a factory should run out of things to shoot, and one who
/// drives in should be in danger without being buried.
pub fn live_cap(level: u32) -> usize {
    if level == LAST_LEVEL {
        return LAST_BOSS_CAP;
    }
    if is_boss_level(level) {
        return BOSS_CAP;
    }
    let more = [2, 7].iter().filter(|more| level >= **more).count();
    let nest = if level >= NEST_LEVEL { NEST_MORE } else { 0 };
    3 + more + nest
}

/// How many more a factory may have alive on [`NEST_LEVEL`].
const NEST_MORE: usize = 1;

/// How many the last boss may have alive. Fewer than the first, because they are worse,
/// and because it has two wardens and more missiles.
const LAST_BOSS_CAP: usize = 4;

/// How many the boss may have alive.
const BOSS_CAP: usize = 6;

/// Seconds between drones when the boss is calm.
const BOSS_INTERVAL: f32 = 3.5;

/// How many times over a factory can double its rate.
const MAX_ALARM: u32 = 2;

/// The same for the boss. It takes so many hits that it is alarmed for the whole fight.
const BOSS_ALARM: u32 = 1;

/// How many drones over its usual limit each doubling lets a factory have.
///
/// A factory left alone for a while is already at its limit, and without this it
/// would have no way of showing that it had been hit.
const PANIC_ROOM: usize = 2;

/// Seconds without a hit before a factory calms down by one stage.
const CALM_AFTER: f32 = 4.0;

/// The soonest a factory finishes its first drone, in seconds.
const FIRST_DRONE: f32 = 1.0;

/// One factory's production line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Production {
    /// Seconds between drones when it is calm.
    calm_interval: f32,
    /// Seconds until the next drone is due.
    countdown: f32,
    /// How many times the rate is doubled at the moment.
    alarm: u32,
    /// The most it can be.
    most_alarm: u32,
    /// Seconds until the alarm drops by one stage.
    calm: f32,
}

impl Production {
    /// A calm factory with a full interval to go before its first drone.
    pub fn new(level: u32) -> Self {
        let sooner = INTERVAL_STEP * level.saturating_sub(1) as f32;
        let calm_interval = if is_boss_level(level) {
            BOSS_INTERVAL
        } else if level > 1 {
            (FIRST_INTERVAL - sooner).clamp(SHORTEST_INTERVAL, LONGEST_AFTER_FIRST)
        } else {
            FIRST_INTERVAL
        };
        Self {
            calm_interval,
            countdown: calm_interval,
            alarm: 0,
            most_alarm: if is_boss_level(level) {
                BOSS_ALARM
            } else {
                MAX_ALARM
            },
            calm: 0.0,
        }
    }

    /// The same, but part of the way through its first drone when the level starts.
    ///
    /// `share` is how much of the wait is left, from 0 to 1.
    pub fn part_way(level: u32, share: f32) -> Self {
        let line = Self::new(level);
        let left = share.clamp(0.0, 1.0) * (line.calm_interval - FIRST_DRONE);
        Self {
            countdown: FIRST_DRONE + left,
            ..line
        }
    }

    /// Seconds between drones at the moment.
    pub fn interval(&self) -> f32 {
        self.calm_interval / (1 << self.alarm) as f32
    }

    /// How many drones over its usual limit the factory may have at the moment.
    pub fn extra_room(&self) -> usize {
        self.alarm as usize * PANIC_ROOM
    }

    /// Takes a hit on the armor.
    ///
    /// The drone already on the line is hurried along too, so the first hit is felt
    /// straight away.
    pub fn hit(&mut self) {
        if self.alarm < self.most_alarm {
            self.alarm += 1;
            self.countdown *= 0.5;
        }
        self.calm = CALM_AFTER;
    }

    /// Advances by one tick, and returns whether a drone is due.
    pub fn tick(&mut self, dt: f32) -> bool {
        if self.alarm > 0 {
            self.calm -= dt;
            if self.calm <= 0.0 {
                self.alarm -= 1;
                self.calm = CALM_AFTER;
            }
        }
        self.countdown -= dt;
        self.countdown <= 0.0
    }

    /// Starts on the next drone.
    pub fn restart(&mut self) {
        self.countdown = self.interval();
    }

    /// Holds a drone that has nowhere to go for `seconds` more.
    pub fn hold(&mut self, seconds: f32) {
        self.countdown = seconds;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BOSS_LEVEL, FIXED_DT};

    const INTERVAL: f32 = FIRST_INTERVAL;

    /// How many drones come out in `seconds`.
    fn built_in(line: &mut Production, seconds: f32) -> u32 {
        let mut built = 0;
        for _ in 0..(seconds / FIXED_DT).round() as u32 {
            if line.tick(FIXED_DT) {
                built += 1;
                line.restart();
            }
        }
        built
    }

    #[test]
    fn a_calm_factory_builds_on_the_interval() {
        assert_eq!(built_in(&mut Production::new(1), INTERVAL * 4.0 + 0.5), 4);
    }

    #[test]
    fn a_factory_part_way_through_ships_sooner_but_never_at_once() {
        assert_eq!(Production::part_way(1, 0.0).countdown, FIRST_DRONE);
        assert_eq!(Production::part_way(1, 1.0), Production::new(1));
        let half = Production::part_way(1, 0.5);
        assert!(half.countdown > FIRST_DRONE && half.countdown < INTERVAL);
        assert_eq!(half.interval(), INTERVAL, "only the first is sooner");
    }

    #[test]
    fn hits_shorten_the_interval_down_to_a_floor() {
        let mut line = Production::new(1);
        let mut before = line.interval();
        for _ in 0..MAX_ALARM {
            line.hit();
            assert_eq!(line.interval(), before / 2.0);
            before = line.interval();
        }
        for _ in 0..50 {
            line.hit();
        }
        assert_eq!(line.interval(), before, "past the floor");
        assert!(line.countdown > 0.0, "hits alone never build a drone");
    }

    #[test]
    fn there_is_only_extra_room_while_frightened() {
        let mut line = Production::new(1);
        assert_eq!(line.extra_room(), 0);
        for _ in 0..50 {
            line.hit();
        }
        assert_eq!(line.extra_room(), MAX_ALARM as usize * PANIC_ROOM);
        built_in(&mut line, CALM_AFTER * (MAX_ALARM + 1) as f32);
        assert_eq!(line.extra_room(), 0);
    }

    #[test]
    fn a_factory_left_alone_calms_right_down_and_no_further() {
        let mut line = Production::new(1);
        for _ in 0..MAX_ALARM {
            line.hit();
        }
        built_in(&mut line, CALM_AFTER * 0.9);
        assert!(line.interval() < INTERVAL / 2.0, "calmed too soon");
        built_in(&mut line, CALM_AFTER * MAX_ALARM as f32);
        assert_eq!(line.interval(), INTERVAL);
        built_in(&mut line, 60.0);
        assert_eq!(line.interval(), INTERVAL);
    }

    #[test]
    fn a_hit_keeps_a_frightened_factory_frightened() {
        let mut line = Production::new(1);
        line.hit();
        for _ in 0..10 {
            built_in(&mut line, CALM_AFTER * 0.8);
            line.hit();
        }
        assert_eq!(line.interval(), INTERVAL / (1 << MAX_ALARM) as f32);
    }

    #[test]
    fn factories_get_busier_with_the_level_up_to_a_limit() {
        for level in (1..12).filter(|level| ![BOSS_LEVEL - 1, BOSS_LEVEL].contains(level)) {
            let (now, next) = (Production::new(level), Production::new(level + 1));
            assert!(next.interval() <= now.interval());
            assert!(live_cap(level + 1) >= live_cap(level));
        }
        assert_eq!((live_cap(1), live_cap(2), live_cap(6)), (3, 4, 4));
        assert_eq!((live_cap(7), live_cap(18)), (5, 5));
        // The last level before the boss comes back is the fullest.
        assert_eq!((live_cap(19), live_cap(u32::MAX)), (6, 6));
        assert!(Production::new(2).interval() < Production::new(1).interval());
        assert_eq!(Production::new(9).interval(), SHORTEST_INTERVAL);
        assert_eq!(Production::new(u32::MAX).interval(), SHORTEST_INTERVAL);
    }

    #[test]
    fn the_boss_has_more_drones_but_panics_less() {
        assert!(live_cap(BOSS_LEVEL) > live_cap(BOSS_LEVEL - 1));
        assert!(live_cap(LAST_LEVEL) < live_cap(BOSS_LEVEL));
        assert_eq!(Production::new(LAST_LEVEL), Production::new(BOSS_LEVEL));
        let mut boss = Production::new(BOSS_LEVEL);
        for _ in 0..5 {
            boss.hit();
        }
        assert_eq!(boss.interval(), BOSS_INTERVAL / 2.0);
        assert_eq!(live_cap(BOSS_LEVEL + 1), live_cap(BOSS_LEVEL - 1));
    }
}
