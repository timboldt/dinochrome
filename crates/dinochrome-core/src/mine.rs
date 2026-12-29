//! Mines, and how a sapper lays them.
//!
//! They are laid just too far apart to set each other off, so that every one has to be
//! dealt with by itself.

/// Radius of a mine, in pixels. The tank sets it off by touching it.
pub const RADIUS: f32 = 8.0;

/// What setting one off, other than by driving over it, is worth.
pub const POINTS: u32 = 5;

/// The most there can be at once, so that a long level does not fill up. A sapper that
/// reaches it stops laying, and no mine ever goes away by itself.
pub const MOST: usize = 120;

/// The nearest any two are laid to each other, in pixels.
pub const APART: f32 = 90.0;

/// How far from the tank one must be laid, in pixels, so that none ever appears right
/// in front of it.
pub const CLEARANCE: f32 = 160.0;

/// How far a sapper drives between one mine and the next, in pixels.
const SPACING: f32 = 110.0;

/// The same for a sapper with a twist, whose mines are hard to see and so should be few.
const SPARING: f32 = 500.0;

/// A sapper's supply of mines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    /// How much further it drives before it lays the next one, in pixels.
    to_go: f32,
    /// How far it drives between one and the next, in pixels.
    spacing: f32,
}

impl Default for Layer {
    fn default() -> Self {
        Self::every(SPACING)
    }
}

impl Layer {
    fn every(spacing: f32) -> Self {
        Self {
            to_go: spacing,
            spacing,
        }
    }

    /// The supply of a sapper with a twist.
    pub fn sparing() -> Self {
        Self::every(SPARING)
    }

    /// Drives `distance` pixels, and returns whether it is time to lay a mine.
    pub fn drive(&mut self, distance: f32) -> bool {
        self.to_go -= distance;
        let due = self.to_go <= 0.0;
        if due {
            self.to_go = self.spacing;
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blast::BlastParams;

    #[test]
    fn a_sapper_lays_one_every_so_often_as_it_drives() {
        let mut layer = Layer::default();
        let laid: Vec<i32> = (1..=330).filter(|_| layer.drive(1.0)).collect();
        assert_eq!(laid, [110, 220, 330]);
    }

    #[test]
    fn a_sapper_with_a_twist_lays_far_fewer() {
        let lay = |mut layer: Layer| (0..5200).filter(|_| layer.drive(1.0)).count();
        assert_eq!(lay(Layer::sparing()), 10);
        assert_eq!(lay(Layer::default()), 47);
    }

    #[test]
    fn a_sapper_that_is_not_moving_lays_nothing() {
        let mut layer = Layer::default();
        assert!((0..10_000).all(|_| !layer.drive(0.0)));
    }

    #[test]
    fn mines_never_set_each_other_off() {
        const { assert!(BlastParams::MINE.reach + RADIUS < APART) };
    }

    #[test]
    fn a_healthy_tank_survives_three_but_not_four() {
        let damage = BlastParams::MINE.damage;
        assert!(damage * 3 < 100 && damage * 4 >= 100);
    }
}
