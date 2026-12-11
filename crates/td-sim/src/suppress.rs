//! Suppression: an option the original never had (it's off unless chosen,
//! with [`crate::fog::Rules::suppression`]).
//!
//! In the original, a soldier is frightened only when hit: he lies flat
//! (unless walking) and gets up when calm. With suppression, a shot that
//! lands within [`SUPPRESS_RANGE`] of the shooter's enemies' soldiers
//! frightens them too, hit or not, for at least [`FEAR_PINNED`] ticks; fire
//! that keeps coming keeps them down. A frightened soldier is pinned:
//!
//! - he goes flat even on the move, and crawls (at half speed), as the
//!   original's soldiers do with its defender advantage turned off;
//! - he fires half as often, and his shots stray as the original's
//!   inaccurate ones do.
//!
//! Lying flat already halves the damage a soldier takes, so it cuts both
//! ways. Vehicles aren't pinned. It's for both sides, day or night: firing
//! at the ground (Ctrl and a click, the original's force fire) into a
//! treeline pins down whoever is in it.

use crate::coord::{Coordinate, distance};
use crate::infantry::FEAR_ANXIOUS;
use crate::layer::ObjectRef;
use crate::world::World;

/// How near a shot must land to pin a soldier down, in leptons (two cells).
pub const SUPPRESS_RANGE: i32 = 0x0200;

/// The fear a shot landing near leaves a soldier with, at least: pinned
/// for three seconds (fear fades by one a tick).
pub const FEAR_PINNED: u8 = 3 * crate::logic::TICKS_PER_SECOND as u8;

impl World {
    /// A shot of `source`'s lands at `at`: with suppression, it pins down
    /// the soldiers of its enemies near it.
    pub(crate) fn suppress(&mut self, at: Coordinate, source: Option<ObjectRef>) {
        if !self.rules.suppression {
            return;
        }
        let Some(house) = source.and_then(|s| self.owner_of(s)) else {
            return;
        };
        let near: Vec<usize> = self
            .infantry
            .iter()
            .filter(|(_, s)| {
                s.foot.is_down
                    && !self.is_ally(house, Some(s.house))
                    && distance(at, s.coord) <= SUPPRESS_RANGE
            })
            .map(|(id, _)| id)
            .collect();
        for id in near {
            let soldier = &mut self.infantry[id];
            soldier.fear = soldier.fear.max(FEAR_PINNED);
        }
    }

    /// The soldier is pinned down: suppression is on, and he's frightened.
    pub(crate) fn is_pinned(&self, object: ObjectRef) -> bool {
        self.rules.suppression
            && matches!(object, ObjectRef::Infantry(i) if self.infantry[i].fear >= FEAR_ANXIOUS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coord::cell_coord;
    use td_data::Theater;
    use td_formats::Profile;

    #[test]
    fn a_near_miss_pins_the_enemy_down() {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[INFANTRY]\r\n\
              0=GoodGuy,E1,256,1300,0,Guard,0,None\r\n\
              1=BadGuy,E1,256,1302,0,Guard,0,None\r\n\
              2=BadGuy,E1,256,1310,0,Guard,0,None\r\n",
        );
        let mut world = World::for_scenario("SCG05EA", &ini, Theater::Temperate);
        crate::infantry::read_ini(&ini, &mut world);
        world.fill_in_data();
        let (gdi, nod, far) = (0, 1, 2);
        let at = cell_coord(1301);
        let shooter = Some(ObjectRef::Infantry(gdi));
        world.suppress(at, shooter);
        assert_eq!(world.infantry[nod].fear, 0, "not without the rule");
        world.rules.suppression = true;
        world.suppress(at, shooter);
        assert_eq!(world.infantry[nod].fear, FEAR_PINNED);
        assert!(world.is_pinned(ObjectRef::Infantry(nod)));
        assert_eq!(world.infantry[far].fear, 0, "too far");
        assert_eq!(world.infantry[gdi].fear, 0, "not the shooter's side");
    }
}
