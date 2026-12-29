//! Telling a swipe from a thumb that is there to aim.
//!
//! Both start the same way, so it takes a moment to know: a swipe is over quickly, goes
//! far enough and goes straight.

use glam::Vec2;

/// How long a swipe can take, in seconds. A thumb that is down for longer is aiming.
const LONGEST: f32 = 0.25;

/// How far it has to go, in pixels of the screen.
const SHORTEST: f32 = 40.0;

/// How much further than a straight line it may go, as a ratio.
const CROOKED: f32 = 1.2;

/// A thumb on the screen, from when it came down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Press {
    from: Vec2,
    at: Vec2,
    /// How far it has gone, bends and all.
    path: f32,
    age: f32,
}

impl Press {
    /// A thumb that has just come down.
    pub fn new(at: Vec2) -> Self {
        Self {
            from: at,
            at,
            ..Self::default()
        }
    }

    /// A thumb that has been down for a while, so it is not swiping.
    pub fn resting(at: Vec2) -> Self {
        Self {
            age: f32::INFINITY,
            ..Self::new(at)
        }
    }

    /// Follows the thumb to where it is some time later. Y goes down, as on a screen.
    pub fn follow(&mut self, to: Vec2, seconds: f32) {
        self.path += self.at.distance(to);
        self.at = to;
        self.age += seconds;
    }

    /// Whether it has been down for too long to become a swipe.
    pub fn is_held(&self) -> bool {
        self.age > LONGEST
    }

    /// Which way it swiped, if the thumb lets go now and that was a swipe. Y goes up, as
    /// in the maze.
    pub fn swipe(&self) -> Option<Vec2> {
        let way = self.at - self.from;
        let far = way.length();
        let swiped = !self.is_held() && far >= SHORTEST && self.path <= far * CROOKED;
        swiped.then(|| Vec2::new(way.x, -way.y) / far)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A thumb that went through some points, a certain time apart.
    fn through(points: &[(f32, f32)], seconds: f32) -> Press {
        let mut press = Press::new(Vec2::new(300.0, 200.0));
        for (x, y) in points {
            press.follow(Vec2::new(300.0 + x, 200.0 + y), seconds);
        }
        press
    }

    #[test]
    fn a_quick_straight_line_is_a_swipe() {
        let up = through(&[(0.0, -30.0), (0.0, -80.0)], 0.05);
        assert_eq!(up.swipe(), Some(Vec2::Y));
        // Nobody's thumb is perfectly straight.
        let bent = through(&[(30.0, 6.0), (60.0, 8.0), (90.0, 0.0)], 0.05);
        assert_eq!(bent.swipe(), Some(Vec2::X));
    }

    #[test]
    fn a_tap_or_a_slow_slide_is_not() {
        assert_eq!(through(&[(5.0, 3.0)], 0.05).swipe(), None);
        let slow = through(&[(40.0, 0.0), (80.0, 0.0)], 0.2);
        assert!(slow.is_held());
        assert_eq!(slow.swipe(), None);
        assert!(Press::resting(Vec2::ZERO).is_held());
    }

    #[test]
    fn neither_is_going_round_or_back() {
        let corner = through(&[(60.0, 0.0), (60.0, 60.0)], 0.05);
        assert_eq!(corner.swipe(), None);
        let back = through(&[(100.0, 0.0), (45.0, 0.0)], 0.05);
        assert_eq!(back.swipe(), None);
    }
}
