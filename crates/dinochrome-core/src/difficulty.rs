//! How hard the game is.
//!
//! Only the speed of the game's clock changes. Everything speeds up together, the
//! player's tank included, so all the balance between them stays as it is, and what
//! gets shorter is the time to think.

/// The choices, easiest first.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Difficulty {
    /// Slower than usual.
    Easy,
    /// The speed the game was balanced at.
    #[default]
    Normal,
    /// Faster than usual.
    Hard,
}

impl Difficulty {
    /// How fast the game's clock runs. Each choice is a quarter faster than the last.
    pub const fn speed(self) -> f32 {
        match self {
            Self::Easy => 0.8,
            Self::Normal => 1.0,
            Self::Hard => 1.25,
        }
    }

    /// What the menu calls it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Easy => "easy",
            Self::Normal => "normal",
            Self::Hard => "hard",
        }
    }

    /// The next one up, if there is one.
    pub const fn harder(self) -> Self {
        match self {
            Self::Easy => Self::Normal,
            Self::Normal | Self::Hard => Self::Hard,
        }
    }

    /// The next one down, if there is one.
    pub const fn easier(self) -> Self {
        match self {
            Self::Easy | Self::Normal => Self::Easy,
            Self::Hard => Self::Normal,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_is_the_usual_speed_and_the_steps_are_even() {
        assert_eq!(Difficulty::default().speed(), 1.0);
        let [easy, normal, hard] =
            [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard].map(Difficulty::speed);
        assert!((normal / easy - hard / normal).abs() < 1e-6);
        assert!(easy < normal);
    }

    #[test]
    fn the_choices_stop_at_both_ends() {
        assert_eq!(Difficulty::Easy.easier(), Difficulty::Easy);
        assert_eq!(Difficulty::Easy.harder().harder(), Difficulty::Hard);
        assert_eq!(Difficulty::Hard.harder(), Difficulty::Hard);
        assert_eq!(Difficulty::Hard.easier().easier(), Difficulty::Easy);
    }
}
