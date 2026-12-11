//! The figures on the score screen after a mission is won.
//!
//! port: SCORE.CPP ScoreClass::Presentation (the statistics before the show)

use crate::fixed::{cardinal_to_fixed, fixed_to_cardinal};
use crate::house::House;
use crate::world::World;

/// What the score screen shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Score {
    /// The player's side.
    pub house: House,
    /// Minutes played, rounded up (a mission won in its first minute shows 1).
    pub minutes: u32,
    /// Percent: the player's objects still in play against those plus losses.
    pub leadership: u32,
    /// Percent: money left against the money there was to spend.
    pub efficiency: u32,
    /// The score: 46 to 100, times the build level + 1.
    pub total: u32,
    /// Units (not buildings) lost by GDI, Nod and the civilians (C++ `GKilled`,
    /// `NKilled`, `CKilled`).
    pub units_lost: [u32; 3],
    /// Buildings lost by GDI, Nod and the civilians (`GBKilled`...).
    pub buildings_lost: [u32; 3],
    /// Money left: credits and stored Tiberium.
    pub money: i32,
    /// The scenario number, for the hall of fame.
    pub level: u16,
}

/// The houses the score screen counts, in its order.
const SIDES: [House; 3] = [House::Good, House::Bad, House::Neutral];

impl World {
    /// The player's score, as worked out when the score screen opens.
    ///
    /// port: SCORE.CPP ScoreClass::Presentation
    pub fn score(&self) -> Score {
        let house = self.scenario.player;
        let h = house as usize;
        let minutes = self.frame * 4 / 3600 + 1;

        let mut leadership = self
            .logic
            .iter()
            .filter(|&&o| self.owner_of(o) == Some(house))
            .count() as u32;
        let units_lost = SIDES.map(|s| self.houses[s as usize].units_lost);
        let buildings_lost = SIDES.map(|s| self.houses[s as usize].buildings_lost);
        if leadership == 0 {
            leadership = 1;
        }
        // The losses counted are always GDI's, whichever side the player is on.
        let leadership =
            cardinal_to_fixed(units_lost[0] + buildings_lost[0] + leadership, leadership);
        let leadership = fixed_to_cardinal(100, leadership).min(100);

        let harvested = match house {
            House::Good => self.harvested_credits[House::Good as usize],
            _ => self.harvested_credits[House::Bad as usize],
        };
        let money = self.available_money(house);
        let mut efficiency = cardinal_to_fixed(
            (harvested + self.initial_credits[h] + 1) as u32,
            (money + 1) as u32,
        );
        if efficiency == 0 {
            efficiency = 1;
        }
        let efficiency = fixed_to_cardinal(100, efficiency).min(100);

        let total = ((leadership * 40 + 4600 + efficiency * 14) / 100).max(1)
            * (self.scenario.build_level + 1);
        Score {
            house,
            minutes,
            leadership,
            efficiency,
            total,
            units_lost,
            buildings_lost,
            money,
            level: self.scenario.number,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        let ini = td_formats::Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[GoodGuy]\r\nCredits=50\r\n\
              [UNITS]\r\n0=GoodGuy,MTNK,256,1236,0,Guard,None\r\n\
              1=GoodGuy,MTNK,256,1238,0,Guard,None\r\n\
              2=BadGuy,LTNK,256,1300,0,Guard,None\r\n",
        );
        let mut world = World::for_scenario("SCG03EA", &ini, td_data::Theater::Temperate);
        world.credits = crate::house::read_credits(&ini);
        world.initial_credits = world.credits;
        crate::unit::read_ini(&ini, &mut world);
        world
    }

    #[test]
    fn a_fresh_mission_scores_full_marks_for_leadership() {
        let world = world();
        let score = world.score();
        assert_eq!(score.house, House::Good);
        assert_eq!(world.initial_credits[House::Good as usize], 5000);
        assert_eq!((score.minutes, score.leadership), (1, 100));
        // All 5000 credits kept: 5001/5001 of 256 is 256, 100%.
        assert_eq!(score.efficiency, 100);
        // (4000 + 4600 + 1400) / 100 = 100, times build level 3 + 1.
        assert_eq!(score.total, 400);
        assert_eq!(score.level, 3);
    }

    #[test]
    fn losses_time_and_spending_lower_the_score() {
        let mut world = world();
        let g = House::Good as usize;
        world.frame = 900 * 12 + 899;
        world.houses[g].units_lost = 1;
        world.houses[g].buildings_lost = 1;
        world.houses[House::Bad as usize].units_lost = 7;
        world.harvested_credits[g] = 1000;
        world.credits[g] = 2000;
        let score = world.score();
        assert_eq!(score.minutes, 13);
        // Two tanks against two lost: 2*256/4 = 128, 50%.
        assert_eq!(score.leadership, 50);
        // 2001*256/6001 = 85, so 85*100/256 rounded = 33.
        assert_eq!(score.efficiency, 33);
        assert_eq!(score.total, (2000 + 4600 + 33 * 14) / 100 * 4);
        assert_eq!(score.units_lost, [1, 7, 0]);
        assert_eq!(score.buildings_lost, [1, 0, 0]);
        assert_eq!(score.money, 2000);
    }
}
