//! New units, which the original never had: their types, weapons and sounds,
//! numbered after EA's so that saves and scenarios keep their meaning. The
//! game's tables ([`UNITS`] and the rest) are EA's, then these.
//!
//! A map can always have them; they can only be built with the option on
//! (`Rules::new_units` in td-sim). Their art and sounds are in `expansion/`.

use crate::{
    AnimTypeInfo, ArmorType, BulletType, SoundContext, SoundEffect, SpeedType, UnitType,
    WeaponType, anims, sounds, units, weapons,
};

/// How many vehicle types are EA's.
pub const EA_UNITS: usize = units::UNITS.len();
const EA_WEAPONS: usize = weapons::WEAPONS.len();
const EA_SOUNDS: usize = sounds::SOUND_EFFECTS.len();
const EA_BULLETS: usize = weapons::BULLETS.len();
const EA_ANIMS: usize = anims::ANIMS.len();

const NEW_UNITS: [UnitType; 3] = [
    // Between the medium tank and the mammoth in strength and price, and as
    // quick as the medium. The machine gun beside the main gun is for
    // soldiers (see `has_coax`).
    UnitType {
        id: EA_UNITS as i8,
        name: "ABRAMS",
        full_name: "Abrams",
        strength: 500,
        armor: ArmorType::Steel,
        ammo: -1,
        sight_range: 4,
        is_selectable: true,
        is_legal_target: true,
        is_two_shooter: false,
        risk: 80,
        reward: 70,
        primary: EA_WEAPONS as i8,
        secondary: EA_WEAPONS as i8 + 1,
        is_piece_of_eight: false,
        is_turret_equipped: true,
        is_radar_equipped: false,
        is_chunky: false,
        is_gigundo: true,
        is_cloakable: false,
        is_animating: false,
        is_harvester: false,
        is_crusher: true,
        is_tracked: true,
        turret_offset: 0,
        is_lock_turret: false,
        speed: SpeedType::Track,
        max_speed: 18,
        rot: 5,
        is_crushable: false,
        explosion: 7,
        is_crew: true,
        is_transporter: false,
        is_fire_anim: false,
        is_immune: false,
        is_buildable: true,
        cost: 1200,
        scenario: 9,
        // As the medium tank: every house but Nod (and the neutrals).
        ownable: 1017,
        pre: 0,
    },
    // Armoured trucks for five soldiers, who get in and out at the back:
    // tougher and slower than the APC, on wheels, so they run nobody over,
    // and with a gun in a turret on the roof. This one's is a machine gun.
    MRAP,
    // This one's is a grenade launcher, for soldiers close together.
    UnitType {
        id: EA_UNITS as i8 + 2,
        name: "MRAPGL",
        full_name: "MRAP Mk 19",
        reward: 45,
        primary: EA_WEAPONS as i8 + 6,
        cost: 900,
        ..MRAP
    },
];

const MRAP: UnitType = UnitType {
    id: EA_UNITS as i8 + 1,
    name: "MRAPMG",
    full_name: "MRAP .50",
    strength: 240,
    armor: ArmorType::Steel,
    ammo: -1,
    sight_range: 4,
    is_selectable: true,
    is_legal_target: true,
    is_two_shooter: false,
    risk: 80,
    reward: 41,
    primary: EA_WEAPONS as i8 + 5,
    secondary: -1,
    is_piece_of_eight: false,
    is_turret_equipped: true,
    is_radar_equipped: false,
    is_chunky: false,
    is_gigundo: true,
    is_cloakable: false,
    is_animating: false,
    is_harvester: false,
    is_crusher: false,
    is_tracked: true,
    turret_offset: 0,
    is_lock_turret: false,
    speed: SpeedType::Wheel,
    max_speed: 25,
    rot: 5,
    is_crushable: false,
    explosion: 3,
    is_crew: false,
    is_transporter: true,
    is_fire_anim: false,
    is_immune: false,
    is_buildable: true,
    cost: 800,
    scenario: 7,
    ownable: 1017,
    // The barracks, as the APC.
    pre: 32768,
};

/// A rocket soldier's weapons, with long guns (see td-sim's `rocket`): set up
/// and aimed, fired from the shoulder, and for soldiers close by.
pub const AIMED_ROCKET: i8 = EA_WEAPONS as i8 + 2;
pub const SNAP_ROCKET: i8 = EA_WEAPONS as i8 + 3;
pub const SIDEARM: i8 = EA_WEAPONS as i8 + 4;

const NEW_WEAPONS: [WeaponType; 7] = [
    // The bullets and muzzle flashes are EA's: the tanks' shell, and the
    // machine guns'.
    WeaponType {
        name: "ABRAMS_GUN",
        fires: 2,
        attack: 60,
        rof: 60,
        range: 0x0500,
        sound: "ABRAMS_GUN",
        anim: 34,
    },
    // Each shot is a burst, about a second of it. It hits only who it's
    // aimed at: with the guard tower's, which also catches whoever is beside
    // him, no number of rocket soldiers could beat an Abrams.
    WeaponType {
        name: "COAX_50",
        fires: 1,
        attack: 40,
        rof: 15,
        range: 0x0400,
        sound: "FIFTY",
        anim: 50,
    },
    // (Long guns double these ranges.)
    WeaponType {
        name: "AIMED_ROCKET",
        fires: 7,
        attack: 90,
        rof: 150,
        range: 0x0600,
        sound: "BAZOOKA",
        anim: -1,
    },
    WeaponType {
        name: "SNAP_ROCKET",
        fires: 7,
        attack: 45,
        rof: 150,
        range: 0x0280,
        sound: "BAZOOKA",
        anim: -1,
    },
    WeaponType {
        name: "SIDEARM",
        fires: 1,
        attack: 8,
        rof: 20,
        range: 0x0180,
        sound: "RIFLE",
        anim: -1,
    },
    // The MRAPs' guns. This one does twice what the Humvee's does, and a good
    // third of what the Abrams's does: with the Humvee's gun, riflemen
    // at the same cost beat the truck every time.
    WeaponType {
        name: "MRAP_50",
        fires: 1,
        attack: 20,
        rof: 20,
        range: 0x0400,
        sound: "FIFTY",
        anim: 50,
    },
    // Each shot is a burst of grenades (see `WeaponType::burst`).
    WeaponType {
        name: "MK19",
        fires: EA_BULLETS as u8,
        attack: 30,
        rof: 50,
        range: 0x0480,
        sound: "MK19",
        anim: -1,
    },
];

/// The grenade launcher's: as the soldiers' (and drawn as theirs), but three
/// times as fast, and it goes off with a sound of its own.
const NEW_BULLETS: [BulletType; 1] = [BulletType {
    name: "MK19",
    max_speed: 36,
    explosion: EA_ANIMS as i8,
    ..weapons::BULLETS[11]
}];

/// It goes off as a soldier's does, but leaves no crater: there are three at
/// a time.
const NEW_ANIMS: [AnimTypeInfo; 1] = [AnimTypeInfo {
    id: EA_ANIMS as i8,
    is_crater_forming: false,
    sound: "GRENADE_40",
    ..anims::ANIMS[1]
}];

const NEW_SOUNDS: [SoundEffect; 5] = [
    SoundEffect {
        name: "ABRAMS_GUN",
        file: "ABGUN",
        priority: 1,
        context: SoundContext::OneOf(2),
    },
    SoundEffect {
        name: "FIFTY",
        file: "FIFTY",
        priority: 1,
        context: SoundContext::OneOf(3),
    },
    // A burst of three.
    SoundEffect {
        name: "MK19",
        file: "GLAUNCH",
        priority: 1,
        context: SoundContext::OneOf(1),
    },
    SoundEffect {
        name: "GRENADE_40",
        file: "GLBLAST",
        priority: 1,
        context: SoundContext::OneOf(2),
    },
    SoundEffect {
        name: "MRAP_DOOR",
        file: "MRAPDOOR",
        priority: 1,
        context: SoundContext::OneOf(1),
    },
];

/// EA's entries, then the new ones.
macro_rules! joined {
    ($ea:expr, $new:expr, $n:expr) => {{
        let mut all = [$new[0]; $n];
        let mut i = 0;
        while i < $n {
            all[i] = if i < $ea.len() {
                $ea[i]
            } else {
                $new[i - $ea.len()]
            };
            i += 1;
        }
        all
    }};
}

/// Every vehicle type, indexed by its number: EA's, then the new ones.
pub static UNITS: [UnitType; EA_UNITS + NEW_UNITS.len()] =
    joined!(units::UNITS, NEW_UNITS, EA_UNITS + NEW_UNITS.len());

/// Every weapon, indexed by its number: EA's, then the new ones.
pub static WEAPONS: [WeaponType; EA_WEAPONS + NEW_WEAPONS.len()] = joined!(
    weapons::WEAPONS,
    NEW_WEAPONS,
    EA_WEAPONS + NEW_WEAPONS.len()
);

/// Every sound effect, indexed by its number: EA's, then the new ones.
pub static SOUND_EFFECTS: [SoundEffect; EA_SOUNDS + NEW_SOUNDS.len()] = joined!(
    sounds::SOUND_EFFECTS,
    NEW_SOUNDS,
    EA_SOUNDS + NEW_SOUNDS.len()
);

/// Every projectile, indexed by its number: EA's, then the new ones.
pub static BULLETS: [BulletType; EA_BULLETS + NEW_BULLETS.len()] = joined!(
    weapons::BULLETS,
    NEW_BULLETS,
    EA_BULLETS + NEW_BULLETS.len()
);

/// Every animation, indexed by its number: EA's, then the new ones.
pub static ANIMS: [AnimTypeInfo; EA_ANIMS + NEW_ANIMS.len()] =
    joined!(anims::ANIMS, NEW_ANIMS, EA_ANIMS + NEW_ANIMS.len());

/// Ticks from one grenade of a burst to the next, as in its sound.
pub const BURST_EVERY: i32 = 3;

impl WeaponType {
    /// How many it fires at a time, [`BURST_EVERY`] ticks apart: one, but
    /// for the grenade launcher.
    pub fn burst(&self) -> i32 {
        if self.name == "MK19" { 3 } else { 1 }
    }
}

impl UnitType {
    /// Not one of EA's.
    pub fn is_new(&self) -> bool {
        self.id as usize >= EA_UNITS
    }

    /// Its second weapon is a machine gun beside the first, which it turns
    /// on soldiers while the first reloads. (EA's units fire the second only
    /// when the first can't.)
    pub fn has_coax(&self) -> bool {
        self.name == "ABRAMS"
    }

    /// One of the two armoured trucks.
    pub fn is_mrap(&self) -> bool {
        matches!(self.name, "MRAPMG" | "MRAPGL")
    }

    /// Soldiers get in and out by a door at its back: EA's APC, and the new
    /// trucks.
    pub fn has_back_door(&self) -> bool {
        self.name == "APC" || self.is_mrap()
    }

    /// Its gunner has a thermal sight, which looks where the turret points
    /// (with td-sim's `Rules::long_sight`).
    pub fn has_thermal_sights(&self) -> bool {
        self.name == "ABRAMS"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_units_come_after_eas() {
        assert_eq!(EA_UNITS, 22);
        for (unit, ea) in UNITS.iter().zip(&units::UNITS) {
            assert_eq!(unit, ea);
            assert!(!unit.is_new());
        }
        let abrams = UnitType::from_name("ABRAMS").unwrap();
        assert!(abrams.is_new() && abrams.id == 22);
        let weapon = |id| WeaponType::get(id).unwrap().name;
        assert_eq!(weapon(abrams.primary), "ABRAMS_GUN");
        assert_eq!(weapon(abrams.secondary), "COAX_50");
        for (i, (name, gun)) in [("MRAPMG", "MRAP_50"), ("MRAPGL", "MK19")]
            .into_iter()
            .enumerate()
        {
            let mrap = UnitType::from_name(name).unwrap();
            assert_eq!(usize::from(mrap.id as u8), EA_UNITS + 1 + i);
            assert_eq!(weapon(mrap.primary), gun);
            assert!(mrap.is_transporter && mrap.has_back_door());
        }
        let grenade = WeaponType::get(AIMED_ROCKET + 4).unwrap().bullet();
        assert_eq!((grenade.name, grenade.ini_name), ("MK19", "BOMB"));
        let blast = AnimTypeInfo::get(grenade.explosion).unwrap();
        assert!(SoundEffect::number(blast.sound).is_some());
        assert_eq!(SoundEffect::number("GRENADE_40"), Some(EA_SOUNDS + 3));
        for (i, anim) in ANIMS.iter().enumerate() {
            assert_eq!(usize::from(anim.id as u8), i);
        }
        for weapon in &NEW_WEAPONS {
            assert!(SoundEffect::number(weapon.sound).is_some());
        }
    }
}
