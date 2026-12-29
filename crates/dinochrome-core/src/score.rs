//! Keeping score.
//!
//! Everything destroyed is worth points, and more the further along a chain of
//! explosions it is: the second thing to go up is worth twice its points, the third
//! three times, and so on up to a limit. So the best way to score is to set off a
//! crowd rather than to pick it off.

use crate::mine;

/// What destroying a factory is worth.
pub const FACTORY_POINTS: u32 = 500;

/// What destroying the boss is worth.
pub const BOSS_POINTS: u32 = 5_000;

/// A bonus tank is earned every time the score passes another of these.
pub const BONUS_EVERY: u32 = 10_000;

/// The most a chain multiplies anything by.
const MAX_MULTIPLIER: u32 = 10;

/// How one sector went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Points scored in it.
    pub points: u32,
    /// Drones destroyed.
    pub drones: u32,
    /// The most things destroyed in one chain.
    pub longest_chain: u32,
    /// Tanks lost.
    pub tanks_lost: u32,
}

/// The score of a whole game, and of the sector being played.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    total: u32,
    sector: Report,
    chain: u32,
    /// Bonus tanks handed out so far.
    bonuses: u32,
}

impl Tally {
    /// Scores a drone worth `points`.
    pub fn drone(&mut self, points: u32) {
        self.sector.drones += 1;
        self.kill(points);
    }

    /// Scores a factory.
    pub fn factory(&mut self) {
        self.kill(FACTORY_POINTS);
    }

    /// Scores the boss.
    pub fn boss(&mut self) {
        self.kill(BOSS_POINTS);
    }

    /// Scores a mine.
    pub fn mine(&mut self) {
        self.kill(mine::POINTS);
    }

    fn kill(&mut self, points: u32) {
        self.chain += 1;
        self.sector.longest_chain = self.sector.longest_chain.max(self.chain);
        let earned = points * self.chain.min(MAX_MULTIPLIER);
        self.total = self.total.saturating_add(earned);
        self.sector.points = self.sector.points.saturating_add(earned);
    }

    /// How many bonus tanks have been earned since this was last asked.
    pub fn take_bonuses(&mut self) -> u32 {
        let earned = self.total / BONUS_EVERY;
        let new = earned - self.bonuses;
        self.bonuses = earned;
        new
    }

    /// The score that earns the next bonus tank.
    pub fn next_bonus(&self) -> u32 {
        (self.total / BONUS_EVERY)
            .saturating_add(1)
            .saturating_mul(BONUS_EVERY)
    }

    /// Notes that everything has stopped exploding, so the next kill starts afresh.
    pub fn end_chain(&mut self) {
        self.chain = 0;
    }

    /// Notes the loss of a tank.
    pub fn tank_lost(&mut self) {
        self.sector.tanks_lost += 1;
    }

    /// Closes the sector's report and starts a new one. The total carries on.
    pub fn next_sector(&mut self) {
        self.sector = Report::default();
        self.chain = 0;
    }

    /// Points scored since the game began.
    pub fn total(&self) -> u32 {
        self.total
    }

    /// How the current sector is going.
    pub fn sector(&self) -> Report {
        self.sector
    }

    /// How many things the chain now going off has destroyed.
    pub fn chain(&self) -> u32 {
        self.chain
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chain_is_worth_more_than_the_same_kills_one_at_a_time() {
        let mut apart = Tally::default();
        let mut chained = Tally::default();
        for _ in 0..4 {
            apart.drone(10);
            apart.end_chain();
            chained.drone(10);
        }
        assert_eq!(apart.total(), 40);
        assert_eq!(chained.total(), 10 + 20 + 30 + 40);
        assert_eq!(apart.sector().longest_chain, 1);
        assert_eq!(chained.sector().longest_chain, 4);
    }

    #[test]
    fn a_bonus_is_earned_once_for_every_so_many_points() {
        let mut tally = Tally::default();
        assert_eq!((tally.take_bonuses(), tally.next_bonus()), (0, BONUS_EVERY));
        tally.kill(BONUS_EVERY - 1);
        assert_eq!(tally.take_bonuses(), 0);
        tally.end_chain();
        tally.kill(1);
        assert_eq!(tally.next_bonus(), BONUS_EVERY * 2);
        assert_eq!(tally.take_bonuses(), 1);
        assert_eq!(tally.take_bonuses(), 0, "only once");
        tally.end_chain();
        tally.kill(BONUS_EVERY * 2);
        assert_eq!(tally.take_bonuses(), 2, "both at once");
    }

    #[test]
    fn the_multiplier_has_a_limit() {
        let mut tally = Tally::default();
        for _ in 0..MAX_MULTIPLIER {
            tally.drone(1);
        }
        let before = tally.total();
        tally.drone(1);
        assert_eq!(tally.total(), before + MAX_MULTIPLIER);
    }

    #[test]
    fn a_new_sector_starts_a_new_report_and_keeps_the_total() {
        let mut tally = Tally::default();
        tally.factory();
        tally.end_chain();
        tally.drone(10);
        tally.tank_lost();
        assert_eq!(
            tally.sector(),
            Report {
                points: FACTORY_POINTS + 10,
                drones: 1,
                longest_chain: 1,
                tanks_lost: 1,
            }
        );
        tally.next_sector();
        assert_eq!(tally.sector(), Report::default());
        assert_eq!(tally.total(), FACTORY_POINTS + 10);
    }
}
