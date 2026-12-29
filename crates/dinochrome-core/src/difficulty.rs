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
    /// Faster still.
    VeryHard,
}

impl Difficulty {
    /// How fast the game's clock runs.
    pub const fn speed(self) -> f32 {
        match self {
            Self::Easy => 2.0 / 3.0,
            Self::Normal => 1.0,
            Self::Hard => 4.0 / 3.0,
            Self::VeryHard => 1.5,
        }
    }

    /// What the menu calls it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Easy => "easy",
            Self::Normal => "normal",
            Self::Hard => "hard",
            Self::VeryHard => "very hard",
        }
    }

    /// The next one up, if there is one.
    pub const fn harder(self) -> Self {
        match self {
            Self::Easy => Self::Normal,
            Self::Normal => Self::Hard,
            Self::Hard | Self::VeryHard => Self::VeryHard,
        }
    }

    /// The next one down, if there is one.
    pub const fn easier(self) -> Self {
        match self {
            Self::Easy | Self::Normal => Self::Easy,
            Self::Hard => Self::Normal,
            Self::VeryHard => Self::Hard,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_choice_is_faster_than_the_last_and_normal_is_the_usual_speed() {
        assert_eq!(Difficulty::default(), Difficulty::Normal);
        assert_eq!(Difficulty::Normal.speed(), 1.0);
        let mut choice = Difficulty::Easy;
        let mut names = vec![choice.name()];
        while choice.harder() != choice {
            assert!(choice.harder().speed() > choice.speed());
            assert_eq!(choice.harder().easier(), choice);
            choice = choice.harder();
            names.push(choice.name());
        }
        assert_eq!(names, ["easy", "normal", "hard", "very hard"]);
        assert_eq!(Difficulty::Easy.easier(), Difficulty::Easy);
    }
}
