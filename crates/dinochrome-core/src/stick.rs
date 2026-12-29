//! A thumbstick on a touch screen.
//!
//! It has no fixed place: it is wherever the thumb came down. If the thumb strays too
//! far from there, the stick follows it, so that turning back always works at once.

use glam::Vec2;

/// How far a stick can be pushed, in pixels of the page: about 8 mm on a phone.
pub const RADIUS: f32 = 48.0;

/// The share of that which does nothing, so that a resting thumb is not a command.
const DEAD: f32 = 0.2;

/// The share of that which is all the way.
const FULL: f32 = 0.7;

/// A thumb on the screen. Everything is in pixels, with Y counting down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stick {
    /// The middle of the stick.
    pub middle: Vec2,
    /// Where the thumb is.
    pub thumb: Vec2,
}

impl Stick {
    /// A thumb that has just come down.
    pub fn new(at: Vec2) -> Self {
        Self {
            middle: at,
            thumb: at,
        }
    }

    /// Moves the thumb, and the stick along with it if it has gone too far.
    pub fn drag(&mut self, to: Vec2) {
        self.thumb = to;
        self.middle = to - (to - self.middle).clamp_length_max(RADIUS);
    }

    /// Which way it is pushed and how hard, from 0 to 1, with Y counting up.
    pub fn push(&self) -> Vec2 {
        let out = (self.thumb - self.middle) / RADIUS;
        let hard = ((out.length() - DEAD) / (FULL - DEAD)).clamp(0.0, 1.0);
        Vec2::new(out.x, -out.y).normalize_or_zero() * hard
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resting_thumb_asks_for_nothing() {
        let mut stick = Stick::new(Vec2::new(100.0, 100.0));
        assert_eq!(stick.push(), Vec2::ZERO);
        stick.drag(Vec2::new(105.0, 97.0));
        assert_eq!(stick.push(), Vec2::ZERO);
    }

    #[test]
    fn it_pushes_the_way_the_thumb_went_and_harder_further_out() {
        let mut stick = Stick::new(Vec2::new(100.0, 100.0));
        // Up the screen is up.
        stick.drag(Vec2::new(100.0, 78.0));
        let half = stick.push();
        assert!(
            half.y > 0.3 && half.y < 0.8 && half.x.abs() < 1e-6,
            "{half}"
        );
        stick.drag(Vec2::new(100.0, 55.0));
        assert!((stick.push() - Vec2::Y).length() < 1e-6);
    }

    #[test]
    fn a_thumb_that_has_strayed_can_turn_back_at_once() {
        let mut stick = Stick::new(Vec2::ZERO);
        stick.drag(Vec2::new(300.0, 0.0));
        assert!((stick.push() - Vec2::X).length() < 1e-6);
        assert!((stick.thumb.distance(stick.middle) - RADIUS).abs() < 1e-3);
        stick.drag(Vec2::new(300.0 - 2.0 * RADIUS, 0.0));
        assert!((stick.push() - Vec2::NEG_X).length() < 1e-6);
    }
}
