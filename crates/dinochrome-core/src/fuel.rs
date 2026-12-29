//! Fuel: the clock the player is up against.
//!
//! It is always burning, faster on the move, and destroying a factory is what earns it
//! back. So there is no sitting still, and no wandering about shooting drones for
//! points: the way to keep going is to get on with the level.

/// Seconds a full tank lasts at top speed.
const ENDURANCE: f32 = 120.0;

/// How fast a tank that is standing still burns fuel, as a share of top speed's rate.
const IDLING: f32 = 0.5;

/// How much of a tank destroying a factory is worth.
pub const FACTORY_REFILL: f32 = 0.5;

/// How much of a tank destroying a drone is worth on the boss's level, where there is no
/// other way to refuel. Anywhere else it is worth nothing.
pub const BOSS_DRONE_REFILL: f32 = 0.02;

/// Below this much of a tank, it is time to worry.
const LOW: f32 = 0.25;

/// Seconds between one warning that fuel is low and the next.
pub const WARNING_INTERVAL: f32 = 6.0;

/// What is left in the tank's tank.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fuel(f32);

impl Default for Fuel {
    fn default() -> Self {
        Self(1.0)
    }
}

impl Fuel {
    /// Burns one tick's worth, driving at `throttle` of top speed.
    pub fn burn(&mut self, throttle: f32, dt: f32) {
        let rate = IDLING + (1.0 - IDLING) * throttle;
        self.0 = (self.0 - rate * dt / ENDURANCE).max(0.0);
    }

    /// Puts some back, up to a full tank.
    pub fn refill(&mut self, amount: f32) {
        self.0 = (self.0 + amount).min(1.0);
    }

    /// How much is left, from 1 for a full tank to 0 for a dry one.
    pub fn fraction(&self) -> f32 {
        self.0
    }

    /// Whether there is little enough left to worry about.
    pub fn is_low(&self) -> bool {
        self.0 < LOW
    }

    /// Whether there is none.
    pub fn is_empty(&self) -> bool {
        self.0 == 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FIXED_DT;

    fn seconds_until_dry(throttle: f32) -> f32 {
        let mut fuel = Fuel::default();
        let mut ticks = 0;
        while !fuel.is_empty() {
            fuel.burn(throttle, FIXED_DT);
            ticks += 1;
        }
        ticks as f32 * FIXED_DT
    }

    #[test]
    fn a_full_tank_lasts_two_minutes_flat_out_and_four_standing_still() {
        assert!((seconds_until_dry(1.0) - 120.0).abs() < 1.0);
        assert!((seconds_until_dry(0.0) - 240.0).abs() < 1.0);
        let half_speed = seconds_until_dry(0.5);
        assert!(half_speed > 121.0 && half_speed < 239.0);
    }

    #[test]
    fn a_factory_is_worth_a_minute_flat_out() {
        let mut fuel = Fuel::default();
        fuel.burn(1.0, 90.0);
        let before = fuel.fraction();
        fuel.refill(FACTORY_REFILL);
        fuel.burn(1.0, 60.0);
        assert!((fuel.fraction() - before).abs() < 1e-5);
    }

    #[test]
    fn a_tank_cannot_be_overfilled_and_warns_before_it_is_dry() {
        let mut fuel = Fuel::default();
        fuel.refill(FACTORY_REFILL);
        assert_eq!(fuel.fraction(), 1.0);
        assert!(!fuel.is_low());
        fuel.burn(1.0, ENDURANCE * 0.9);
        assert!(fuel.is_low() && !fuel.is_empty());
        fuel.refill(FACTORY_REFILL);
        assert!(!fuel.is_low());
    }
}
