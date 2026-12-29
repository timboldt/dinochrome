//! Fuel: what driving costs, and what earns it back.
//!
//! It burns by distance, so sitting still is free but gets nobody anywhere.
//! Destroying things refills it, which is the point: attacking pays, and wandering
//! about does not.

/// Seconds a full tank lasts at top speed.
const ENDURANCE: f32 = 240.0;

/// How much of a tank destroying a factory is worth.
pub const FACTORY_REFILL: f32 = 0.3;

/// How much of a tank destroying a drone is worth.
pub const DRONE_REFILL: f32 = 0.01;

/// Below this much of a tank, it is time to worry.
const LOW: f32 = 0.2;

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
        self.0 = (self.0 - throttle * dt / ENDURANCE).max(0.0);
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
    fn a_full_tank_lasts_four_minutes_flat_out_and_twice_that_at_half_speed() {
        assert!((seconds_until_dry(1.0) - ENDURANCE).abs() < 1.0);
        assert!((seconds_until_dry(0.5) - ENDURANCE * 2.0).abs() < 2.0);
    }

    #[test]
    fn standing_still_burns_nothing() {
        let mut fuel = Fuel::default();
        fuel.burn(0.0, 1000.0);
        assert_eq!(fuel, Fuel::default());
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
