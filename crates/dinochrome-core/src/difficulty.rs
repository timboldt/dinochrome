//! How hard the game is.
//!
//! From normal up, only the speed of the game's clock changes. Everything speeds up
//! together, the player's tank included, so all the balance between them stays as it is,
//! and what gets shorter is the time to think.
//!
//! Below normal the clock slows down, but the player's tank does not: it keeps the pace it
//! has on normal. A slow tank in a slow world was easy, but it dragged.

/// The choices, easiest first.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Difficulty {
    /// Slower than the levels were balanced at, for getting through the last of them.
    VeryEasy,
    /// The speed the levels were balanced at, one against another. A beginner can win.
    Easy,
    /// Half as fast again. A good player can win.
    #[default]
    Normal,
    /// Half as fast again as normal.
    Hard,
    /// And half as fast again. Not meant to be beaten.
    VeryHard,
}

impl Difficulty {
    /// How fast the game's clock runs. Each choice is half as fast again as the last.
    pub const fn speed(self) -> f32 {
        match self {
            Self::VeryEasy => 2.0 / 3.0,
            Self::Easy => 1.0,
            Self::Normal => 1.5,
            Self::Hard => 2.25,
            Self::VeryHard => 3.375,
        }
    }

    /// How many times faster than the rest of the game the player's tank and its guns are,
    /// so that they never seem slower than on normal.
    pub fn tank_pace(self) -> f32 {
        (Self::Normal.speed() / self.speed()).max(1.0)
    }

    /// What the menu calls it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::VeryEasy => "very easy",
            Self::Easy => "easy",
            Self::Normal => "normal",
            Self::Hard => "hard",
            Self::VeryHard => "very hard",
        }
    }

    /// The next one up, if there is one.
    pub const fn harder(self) -> Self {
        match self {
            Self::VeryEasy => Self::Easy,
            Self::Easy => Self::Normal,
            Self::Normal => Self::Hard,
            Self::Hard | Self::VeryHard => Self::VeryHard,
        }
    }

    /// The next one down, if there is one.
    pub const fn easier(self) -> Self {
        match self {
            Self::VeryEasy | Self::Easy => Self::VeryEasy,
            Self::Normal => Self::Easy,
            Self::Hard => Self::Normal,
            Self::VeryHard => Self::Hard,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tank_never_seems_slower_than_on_normal() {
        for (choice, seems) in [
            (Difficulty::VeryEasy, 1.5),
            (Difficulty::Easy, 1.5),
            (Difficulty::Normal, 1.5),
            (Difficulty::Hard, 2.25),
            (Difficulty::VeryHard, 3.375),
        ] {
            assert!((choice.tank_pace() * choice.speed() - seems).abs() < 1e-5);
        }
    }

    #[test]
    fn each_choice_is_faster_than_the_last_and_easy_is_the_plain_speed() {
        assert_eq!(Difficulty::default(), Difficulty::Normal);
        assert_eq!(Difficulty::Easy.speed(), 1.0);
        let mut choice = Difficulty::VeryEasy;
        let mut names = vec![choice.name()];
        while choice.harder() != choice {
            let step = choice.harder().speed() / choice.speed();
            assert!((step - 1.5).abs() < 1e-5, "{choice:?}");
            assert_eq!(choice.harder().easier(), choice);
            choice = choice.harder();
            names.push(choice.name());
        }
        assert_eq!(names, ["very easy", "easy", "normal", "hard", "very hard"]);
        assert_eq!(Difficulty::VeryEasy.easier(), Difficulty::VeryEasy);
    }
}
