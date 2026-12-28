//! Mines, and how a sapper lays them.
//!
//! They come in short strings, close enough together that one going off sets off the
//! rest, with a long gap before the next string.

/// Radius of a mine, in pixels. The tank sets it off by touching it.
pub const RADIUS: f32 = 8.0;

/// What setting one off, other than by driving over it, is worth.
pub const POINTS: u32 = 10;

/// The most there can be at once. The oldest gives way to a new one.
pub const MOST: usize = 24;

/// How far from the tank one must be laid, in pixels, so that none ever appears right
/// in front of it.
pub const CLEARANCE: f32 = 160.0;

/// How many there are in a string.
const STRING: u32 = 3;

/// How far a sapper drives between one mine of a string and the next, in pixels.
const SPACING: f32 = 56.0;

/// How far it drives between one string and the next, in pixels.
const GAP: f32 = 360.0;

/// A sapper's supply of mines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    /// How much further it drives before it lays the next one, in pixels.
    to_go: f32,
    /// How many of the current string it has laid.
    laid: u32,
}

impl Default for Layer {
    /// A sapper gets some way from its factory before it starts.
    fn default() -> Self {
        Self {
            to_go: GAP / 2.0,
            laid: 0,
        }
    }
}

impl Layer {
    /// Drives `distance` pixels, and returns whether it is time to lay a mine.
    pub fn drive(&mut self, distance: f32) -> bool {
        self.to_go -= distance;
        if self.to_go > 0.0 {
            return false;
        }
        self.laid += 1;
        self.to_go = if self.laid == STRING {
            self.laid = 0;
            GAP
        } else {
            SPACING
        };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blast::BlastParams;

    #[test]
    fn mines_come_in_strings_with_a_gap_between_them() {
        let mut layer = Layer::default();
        let laid: Vec<i32> = (0..1500).filter(|_| layer.drive(1.0)).collect();
        let gaps: Vec<i32> = laid.windows(2).map(|two| two[1] - two[0]).collect();
        assert_eq!(laid[0], 179);
        assert_eq!(gaps[..5], [56, 56, 360, 56, 56]);
    }

    #[test]
    fn a_sapper_that_is_not_moving_lays_nothing() {
        let mut layer = Layer::default();
        assert!((0..10_000).all(|_| !layer.drive(0.0)));
    }

    #[test]
    fn one_mine_sets_off_the_next_in_its_string_but_not_the_next_string() {
        let reach = BlastParams::MINE.reach + RADIUS;
        assert!(reach > SPACING);
        assert!(reach < GAP);
    }

    #[test]
    fn a_whole_string_does_not_kill_a_healthy_tank() {
        assert!(BlastParams::MINE.damage * (STRING as i32) < 100);
    }
}
