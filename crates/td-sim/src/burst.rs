//! The grenade launcher on a new armoured truck, which the original never
//! had: each time it fires, it fires three, one after another (see td-data's
//! `WeaponType::burst`). They scatter as a soldier's grenades do, so they
//! catch soldiers standing close together.
//!
//! Nothing is remembered from one to the next: how far the gun has reloaded
//! says which is due.

use crate::combat::FireError;
use crate::layer::ObjectRef;
use crate::world::World;
use td_data::BURST_EVERY;

impl World {
    /// The rest of a burst, whose first has been fired: one more, if it's due
    /// and there's still something to fire at. (The first one's sound is the
    /// whole burst's.)
    pub(crate) fn burst_ai(&mut self, id: usize) {
        let object = ObjectRef::Unit(id);
        let Some(weapon) = self.weapon(object, 0).filter(|w| w.burst() > 1) else {
            return;
        };
        // (As `rearm_delay` sets it.)
        let since = i32::from(weapon.rof) + 3 - self.units[id].arms.arm;
        if since <= 0 || since % BURST_EVERY != 0 || since / BURST_EVERY >= weapon.burst() {
            return;
        }
        let target = self.units[id].tar_com;
        let arm = std::mem::take(&mut self.units[id].arms.arm);
        if self.can_fire(object, target, 0) == FireError::Ok {
            self.fire_at_quietly(object, target, 0);
        }
        self.units[id].arms.arm = arm;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mission::Mission;
    use crate::target::Target;
    use td_data::Theater;
    use td_formats::Profile;

    /// A truck of GDI's on guard, and whatever else the map has.
    fn scene(truck: &str, enemy: &str) -> World {
        let ini = format!(
            "[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n\
             0=GoodGuy,{truck},256,1300,64,Guard,None\r\n{enemy}"
        );
        let ini = Profile::new(ini.as_bytes());
        let mut world = World::for_scenario("MRAP", &ini, Theater::Temperate);
        crate::unit::read_ini(&ini, &mut world);
        crate::infantry::read_ini(&ini, &mut world);
        world.fill_in_data();
        world
    }

    #[test]
    fn three_grenades_go_off_one_after_another() {
        let mut world = scene("MRAPGL", "1=BadGuy,HTNK,256,1303,64,Sleep,None\r\n");
        let me = ObjectRef::Unit(0);
        world.assign_mission(me, Mission::Attack);
        world.assign_target(me, Some(Target::Object(ObjectRef::Unit(1))));
        let mut fired = Vec::new();
        let mut before = 0;
        let mut heard = 0;
        for tick in 0..60 {
            world.tick(&[]);
            let flying = world.bullets.len();
            if flying > before {
                fired.push(tick);
            }
            before = flying;
            heard += world
                .sounds
                .drain(..)
                .filter(|s| {
                    matches!(s, crate::sound::Sound::Effect { voc, .. }
                        if td_data::SOUND_EFFECTS[usize::from(*voc)].name == "MK19")
                })
                .count();
        }
        let first = fired[0];
        assert!(fired.len() >= 3, "{fired:?}");
        assert_eq!(fired[..3], [first, first + 3, first + 6]);
        assert!((1..=2).contains(&heard), "{heard}");
        // It reloads from the first.
        if let Some(next) = fired.get(3) {
            assert!(next - first > 50, "{fired:?}");
        }
    }

    #[test]
    fn soldiers_ride_in_the_trucks() {
        for truck in ["MRAPMG", "MRAPGL"] {
            let mut world = scene(
                truck,
                "[INFANTRY]\r\n0=GoodGuy,E1,256,1302,0,Guard,0,None\r\n\
                 1=GoodGuy,E1,256,1302,1,Guard,0,None\r\n",
            );
            let carrier = ObjectRef::Unit(0);
            for i in 0..2 {
                let soldier = ObjectRef::Infantry(i);
                world.assign_mission(soldier, Mission::Enter);
                world.assign_destination(soldier, Some(Target::Object(carrier)));
            }
            for _ in 0..1000 {
                world.tick(&[]);
            }
            assert_eq!(world.units[0].cargo.len(), 2, "{truck}");
            assert!(world.units[0].door.is_closed());
            assert!(world.can_flare(carrier));
            world.assign_mission(carrier, Mission::Unload);
            for _ in 0..400 {
                world.tick(&[]);
            }
            assert!(world.units[0].cargo.is_empty(), "{truck}");
            assert!(world.units[0].door.is_closed());
            assert!((0..2).all(|i| world.infantry[i].foot.is_down));
        }
    }
}
