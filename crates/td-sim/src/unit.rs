//! Vehicles (and the dinosaurs, which the original also treats as vehicles):
//! placement from a scenario's `[UNITS]` section. Driving is in
//! [`crate::drive`].
//!
//! port: UNIT.CPP UnitClass (placement)

use td_data::{ANIM_NONE, InfantryType, UnitType, WEAPON_NONE, WeaponType};

use crate::anim::{ANIM_NAPALM3, ANIM_ON_FIRE_MED, ANIM_SMOKE_M};
use crate::cloak::Cloak;
use crate::combat::{Arms, DamageResult, WARHEAD_FIRE, WARHEAD_LASER};
use crate::coord::xyp_coord;
use crate::dir::DIR_N;
use crate::fixed::cardinal_to_fixed;
use td_formats::{Profile, atoi, strtok};

use crate::coord::{Coordinate, cell_coord, coord_add, coord_cell};
use crate::dir::{DIR_W, Dir, Facing, dir_facing, facing_dir};
use crate::drive::Drive;
use crate::fixed::fixed_to_cardinal;
use crate::foot::Foot;
use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::CellNumber;
use crate::mission::{Countdown, Mission, Missions};
use crate::stage::Stage;
use crate::target::Target;
use crate::world::World;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Unit {
    pub utype: i8,
    pub house: House,
    /// The centre of the unit.
    pub coord: Coordinate,
    /// The body's direction (C++ `PrimaryFacing`).
    pub facing: Facing,
    /// The turret's direction, also the gunboat's body art (C++
    /// `SecondaryFacing`; see the renderer).
    pub turret_facing: Facing,
    pub strength: i16,
    /// Its weapon: reloading, ammunition, kills.
    pub arms: Arms,
    /// Playing its firing animation, for those with one (C++ `IsFiring`).
    pub is_firing: bool,
    /// Can cloak: the stealth tank (C++ `IsCloakable`).
    pub is_cloakable: bool,
    /// Where it is in cloaking or uncloaking (C++ `Cloak`).
    pub cloak: Cloak,
    /// Counts the steps of cloaking and uncloaking, and the wait before
    /// cloaking again (C++ `CloakingDevice`).
    pub cloaking_device: Stage,
    pub missions: Missions,
    /// What it means to attack (C++ `TarCom`).
    pub tar_com: Option<Target>,
    /// Where it means to go (C++ `NavCom`).
    pub nav_com: Option<Target>,
    /// Where it returns to: its post in guard-area mode (C++ `ArchiveTarget`).
    pub archive_target: Option<Target>,
    /// Rolled when the unit is made (see [`World::roll_lemon`]); never true.
    pub is_a_lemon: bool,
    /// On loan: the gunboat and hovercraft, which come and go across the
    /// map's edge (C++ `IsALoaner`).
    pub is_a_loaner: bool,
    /// The scenario trigger attached to it (C++ `ObjectClass::Trigger`).
    pub trigger: Option<usize>,
    /// The next object in the same cell (C++ `ObjectClass::Next`).
    pub next: Option<ObjectRef>,
    /// Which houses have discovered it, one bit per house (C++
    /// `IsDiscoveredByPlayerMask`).
    pub discovered: u16,
    /// Its path, where it is heading, and the rest of its movement.
    pub foot: Foot,
    /// The track it is driving.
    pub drive: Drive,
    /// Who it is talking to by radio: the refinery it is docking at (C++
    /// `RadioClass::Radio`).
    pub radio: Option<ObjectRef>,
    /// Held in place by its radio contact while docking (C++ `IsTethered`).
    pub is_tethered: bool,
    /// Has an animation stuck to it, smoke or fire; still set while it is
    /// being destroyed, after they have let go (C++ `IsAnimAttached`).
    #[serde(default)]
    pub is_anim_attached: bool,
    /// Not in the original: the tick its next flare is ready (see
    /// [`crate::flare`]).
    #[serde(default)]
    pub flare_ready: u32,
    /// Not in the original: the tick the machine gun beside its main
    /// gun can fire again (see [`crate::coax`]).
    #[serde(default)]
    pub coax_ready: u32,
    /// Not in the original: a hit has stopped it for good (see
    /// [`crate::stuck`]), and how far an engineer has got with it.
    #[serde(default)]
    pub is_stuck: bool,
    #[serde(default)]
    pub mended: i32,
    /// A loaned hovercraft heading off the map, done (C++ `IsReturning`).
    pub is_returning: bool,
    /// Off the map: inside a refinery, or not yet brought on (C++
    /// `IsInLimbo`).
    pub is_in_limbo: bool,
    /// Its passengers, first out first (C++ `CargoClass`); see
    /// [`crate::cargo`].
    pub cargo: Vec<ObjectRef>,
    /// The APC's door (C++ `DoorClass`).
    pub door: crate::aircraft::Door,
    /// A harvester's load, in steps of 25 credits (C++ `Tiberium`).
    pub tiberium: u8,
    /// Until the harvester takes its next scoop (C++ `HarvestTimer`).
    pub harvest_timer: Countdown,
    /// Its animation frame counter: the harvester's scoop (C++
    /// `StageClass`).
    pub stage: Stage,
    /// Scooping up Tiberium, which shows (C++ `IsHarvesting`).
    pub is_harvesting: bool,
    /// The refinery a harvester last headed for (C++
    /// `TiberiumUnloadRefinery`).
    pub tiberium_unload_refinery: Option<usize>,
}

impl Unit {
    /// A new vehicle of `class`, facing `dir` (turret too), at full strength
    /// and not yet placed.
    ///
    /// port: UNIT.CPP UnitClass::UnitClass
    pub fn new(class: &UnitType, house: House, coord: Coordinate, dir: Dir, frame: u32) -> Self {
        Self {
            next: None,
            discovered: 0,
            utype: class.id,
            house,
            coord,
            facing: Facing::new(dir),
            turret_facing: Facing::new(dir),
            strength: class.strength as i16,
            arms: Arms::new(class.ammo, class.is_two_shooter),
            is_firing: false,
            is_cloakable: class.is_cloakable,
            cloak: Cloak::Uncloaked,
            cloaking_device: Stage::at(1),
            missions: Missions::new(frame),
            tar_com: None,
            nav_com: None,
            archive_target: None,
            is_a_lemon: false,
            is_a_loaner: false,
            trigger: None,
            foot: Foot::new(frame, true),
            drive: Drive::default(),
            radio: None,
            is_tethered: false,
            is_anim_attached: false,
            flare_ready: 0,
            coax_ready: 0,
            is_stuck: false,
            mended: 0,
            is_returning: false,
            is_in_limbo: false,
            cargo: Vec::new(),
            door: crate::aircraft::Door::default(),
            tiberium: 0,
            harvest_timer: Countdown::new(frame, 0),
            stage: Stage::default(),
            is_harvesting: false,
            tiberium_unload_refinery: None,
        }
    }

    pub fn class(&self) -> &'static UnitType {
        UnitType::get(self.utype).expect("units are built from valid types")
    }

    pub fn cell(&self) -> CellNumber {
        coord_cell(self.coord)
    }

    /// Vehicles sort half a cell below their centre, so they draw over infantry and
    /// trees just below them.
    ///
    /// A hovercraft holding a passenger getting out sorts half a cell above
    /// its centre instead, so the passenger draws over it.
    ///
    /// port: UNIT.CPP UnitClass::Sort_Y
    pub fn sort_y(&self) -> Coordinate {
        if self.is_tethered && self.class().name == "LST" {
            return coord_add(self.coord, 0xFF80_0000);
        }
        coord_add(self.coord, 0x0080_0000)
    }
}

/// Places the `[UNITS]` section: `key=HOUSE,TYPE,strength,cell,direction,mission,trigger`.
/// Strength is a fraction of full, out of 256. Entries with an unknown house or
/// type are skipped. Scenario loading skips the "can it go here" check, so units
/// can share cells.
///
/// port: UNIT.CPP UnitClass::Read_INI, UnitClass::UnitClass, UnitClass::Unlimbo,
/// TURRET.CPP TurretClass::Unlimbo, TECHNO.CPP TechnoClass::Unlimbo
pub fn read_ini(ini: &Profile, world: &mut World) {
    for key in ini.entries("UNITS") {
        let value = ini.string("UNITS", &key, 127).unwrap_or_default();
        let mut tokens = strtok(&value, ",");
        let Some(house) = tokens.next().and_then(House::from_name) else {
            continue;
        };
        let Some(class) = tokens.next().and_then(UnitType::from_name) else {
            continue;
        };
        let strength = atoi(tokens.next().unwrap_or_default());
        let cell = atoi(tokens.next().unwrap_or_default()) as CellNumber;
        let dir = atoi(tokens.next().unwrap_or_default()) as Dir;
        let mission = Mission::from_name(tokens.next().unwrap_or_default());
        let trigger = tokens.next().unwrap_or_default();

        // Units start facing one of the eight compass points, turret included.
        let dir = facing_dir(dir_facing(dir));
        let mut unit = Unit::new(class, house, cell_coord(cell), dir, world.frame);
        unit.strength = fixed_to_cardinal(u32::from(class.strength), strength as u32) as i16;
        // UnitClass::Unlimbo: placed outside the playable area, it starts
        // cloaked.
        if unit.is_cloakable && !world.bounds.contains(i32::from(cell)) {
            unit.cloak = Cloak::Cloaked;
        }
        unit.is_a_loaner = matches!(class.name, "BOAT" | "LST");
        // TechnoClass::Unlimbo: locked inside the map once placed there.
        unit.foot.is_locked = world.bounds.contains(i32::from(cell));
        // The gunboat always starts heading west, to sail off the map.
        if class.name == "BOAT" {
            unit.facing = Facing::new(DIR_W);
            // UnitClass::Unlimbo: its wake animates.
            unit.stage.set_rate(2);
        }
        // `new UnitClass`: a heap slot, then the constructor's lemon roll.
        let house = unit.house;
        let Ok(id) = world.units.alloc(unit) else {
            continue;
        };
        world.units[id].is_a_lemon = world.roll_lemon(house);
        world.units[id].trigger = world.attach_trigger(trigger);
        // Unlimbo: into its cells, onto the ground layer, and then (FootClass)
        // revealed to its own house, which has the player's units look around.
        let object = ObjectRef::Unit(id);
        world.place_down(object);
        world.units[id].foot.is_down = true;
        world.mark_threat(object, true);
        world.layer_add(object);
        world.logic.push(object);
        world.unit_enter_idle_mode(id, true);
        world.units[id].missions.commence(world.frame);
        world.revealed(object, house);
        // Read_INI: the scenario's mission (an unknown name changes nothing).
        let frame = world.frame;
        let missions = &mut world.units[id].missions;
        if let Some(mission) = mission {
            missions.assign(mission);
        }
        missions.commence(frame);
        // The gunboat hunts, sailing off the map's west edge.
        if class.name == "BOAT" {
            missions.assign(Mission::Hunt);
            missions.commence(frame);
            let row = i32::from(cell) >> 6;
            let edge = (row * 64 + world.bounds.x - 1) as CellNumber;
            world.assign_destination(object, Some(Target::Cell(edge)));
        }
    }
}

impl World {
    /// Damage to a vehicle. One destroyed blows up, may let a crewman out,
    /// and goes; one badly hurt starts smoking. A computer's crusher hit
    /// from close by drives over the soldier who did it.
    ///
    /// Not ported yet: the harvester running home to its refinery and
    /// calling for help, transports' passengers, and the MHQ's house giving
    /// up.
    ///
    /// port: UNIT.CPP UnitClass::Take_Damage
    pub(crate) fn unit_take_damage(
        &mut self,
        id: usize,
        damage: &mut i32,
        distance: i32,
        warhead: u8,
        source: Option<ObjectRef>,
    ) -> DamageResult {
        let object = ObjectRef::Unit(id);
        let class = self.units[id].class();
        if class.name == "BOAT" && warhead == WARHEAD_LASER {
            *damage = i32::from(self.units[id].strength) * 3;
        }
        // Not in the original.
        if let Some(shooter) = source {
            *damage = *damage * self.armour_percent(object, shooter, warhead) / 100;
        }
        let player = self.scenario.player;
        let select = self.selection.contains(&object) && self.units[id].house == player;
        let res = self.foot_take_damage(object, damage, distance, warhead, source);
        let coord = self.units[id].coord;
        let house = self.units[id].house;
        if res == DamageResult::Destroyed {
            self.death_announcement(object, source);
            if class.explosion != ANIM_NONE {
                let mut anim = class.explosion;
                // UNIT_MSAM, whose scenario name is MLRS.
                if class.name == "MLRS" && self.units[id].arms.ammo != 0 {
                    anim = ANIM_NAPALM3;
                }
                if matches!(class.name, "TRIC" | "TREX" | "RAPT" | "STEG") {
                    self.sound_effect("DINODIE1", coord);
                }
                self.create_anim(anim, coord, 0, 1);
                if class.explosion == ANIM_NAPALM3 {
                    self.explosion_damage(coord, 200, source, WARHEAD_FIRE);
                }
                // (A heavy vehicle shakes the screen.)
            }
            self.foot_mark(object, false);
            // Half the time a crewman climbs out.
            if class.is_crew && !class.is_transporter && self.rand.irandom(0, 1) == 0 {
                let crewman = if class.primary == WEAPON_NONE {
                    "C1"
                } else {
                    "E1"
                };
                let crewman = InfantryType::from_name(crewman).expect("crewmen exist");
                if let Some(i) = self.create_infantry(crewman, house) {
                    self.infantry[i].is_technician = class.primary == WEAPON_NONE;
                    if self.infantry_unlimbo(i, coord, DIR_N, false) {
                        let max = i32::from(self.infantry[i].class().strength);
                        self.infantry[i].strength = self.rand.irandom(5, max / 2) as i16;
                        self.infantry_scatter(i, 0, true, false);
                        let mission = if self.is_human(house) {
                            Mission::Guard
                        } else {
                            Mission::Hunt
                        };
                        self.assign_mission(ObjectRef::Infantry(i), mission);
                        if select {
                            self.select_object(ObjectRef::Infantry(i));
                        }
                    } else {
                        self.infantry.free(i);
                    }
                }
            }
            if class.name == "LST" {
                // Kill_Cargo: the hovercraft's passengers go down with it.
                while let Some(passenger) = self.unit_detach_object(id) {
                    self.record_the_kill(passenger, source);
                    self.delete_limbo_object(passenger);
                }
            } else {
                self.unit_lose_passengers(id, source);
            }
            debug_assert!(
                class.name != "MHQ",
                "the MHQ's house giving up isn't ported"
            );
            self.delete_unit(id);
            return res;
        }
        // Not in the original: a solid hit may stop it.
        if res != DamageResult::None {
            self.maybe_stuck(id, *damage, warhead);
        }
        let health = cardinal_to_fixed(
            u32::from(class.strength),
            i32::from(self.units[id].strength) as u32,
        );
        if health < 0x0080
            && !self.has_anim_attached(object)
            && !matches!(class.name, "VICE" | "STEG" | "TREX" | "TRIC" | "RAPT")
            && let Some(anim) =
                self.create_anim(ANIM_SMOKE_M, coord_add(coord, xyp_coord(0, -8)), 0, 1)
        {
            self.anim_attach_to(anim, object);
        }
        if res == DamageResult::Half && class.name == "BOAT" {
            let x = self.rand.irandom(0, 16) - 8;
            if let Some(anim) =
                self.create_anim(ANIM_ON_FIRE_MED, coord_add(coord, xyp_coord(x, -2)), 0, 1)
            {
                self.anim_attach_to(anim, object);
            }
        }
        // Smart defense is off in a campaign. A computer's unarmed vehicle, or
        // its crusher hit by a soldier close by (not with a flamethrower), runs
        // the soldier down; a harvester only from build level 9 on. (The
        // oracle plays on normal difficulty.) Otherwise a harvester with a
        // load, at half strength or less, heads for a refinery.
        if let Some(source) = source
            && self.units[id].foot.team.is_none()
            && !self.units[id].is_tethered
            && !self.is_human(house)
            && !self.is_ally(house, self.owner_of(source))
        {
            let close = WeaponType::get(class.primary).is_some_and(|w| {
                crate::coord::distance(coord, self.object_target_coord(source)) < 0x0180
                    && w.bullet().warhead != WARHEAD_FIRE
            });
            if (class.primary == WEAPON_NONE || close)
                && (!class.is_harvester || self.scenario.build_level > 8)
                && class.is_crusher
                && self.is_crushable(source)
            {
                self.assign_destination(object, Some(Target::Object(source)));
                self.assign_mission(object, Mission::Move);
            } else if class.is_harvester && health < 0x0080 {
                let pips = crate::fixed::fixed_to_cardinal(7, self.tiberium_load(id));
                if pips != 0
                    && let Some(b) = self.find_docking_bay(object, "PROC")
                    && self.transmit(
                        object,
                        crate::harvest::Radio::Hello,
                        Some(ObjectRef::Building(b)),
                    ) == crate::harvest::Radio::Roger
                {
                    self.assign_mission(object, Mission::Enter);
                }
            }
        }
        // A computer's harvester calls for help.
        if class.is_harvester
            && !self.is_human(house)
            && let Some(source) = source
        {
            self.base_is_attacked(object, source);
        }
        res
    }

    /// Takes a vehicle off the map and frees its slot.
    ///
    /// port: UNIT.CPP UnitClass::~UnitClass (see [`World::unit_limbo`])
    pub(crate) fn delete_unit(&mut self, id: usize) {
        while let Some(passenger) = self.unit_detach_object(id) {
            self.delete_limbo_object(passenger);
        }
        self.leave_team(ObjectRef::Unit(id));
        self.unit_limbo(id);
        self.units.retire(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use td_data::Theater;

    use crate::layer::Layer;

    fn load(ini: &[u8]) -> (Vec<Unit>, Layer) {
        let mut world = World::for_tests(Theater::Temperate);
        read_ini(&Profile::new(ini), &mut world);
        (world.units.values().cloned().collect(), world.layer)
    }

    #[test]
    fn reads_house_type_strength_cell_and_facing() {
        let (units, layer) = load(b"[UNITS]\r\n0=GoodGuy,MTNK,128,2000,64,Guard,None\r\n");
        assert_eq!(units.len(), 1);
        let u = &units[0];
        assert_eq!(u.house, House::Good);
        assert_eq!(u.class().name, "MTNK");
        assert_eq!(u.cell(), 2000);
        assert_eq!(u.coord, cell_coord(2000));
        assert_eq!((u.facing.current, u.turret_facing.current), (64, 64));
        assert_eq!(i32::from(u.strength), i32::from(u.class().strength) / 2);
        assert_eq!(u.missions.current, Some(Mission::Guard));
        assert_eq!(u.cloak, Cloak::Uncloaked);
        assert_eq!(layer.len(), 1);
    }

    #[test]
    fn a_damaged_tanks_smoke_is_drawn_on_the_tank() {
        let mut world = World::for_tests(Theater::Temperate);
        let ini = b"[UNITS]\r\n0=GoodGuy,MTNK,256,2000,64,Guard,None\r\n";
        read_ini(&Profile::new(ini), &mut world);
        let tank = ObjectRef::Unit(0);
        let center = world.center_coord_of(tank);
        let above = coord_add(center, xyp_coord(0, -8));
        let smoke = world.create_anim(ANIM_SMOKE_M, above, 0, 1).unwrap();
        world.anim_attach_to(smoke, tank);
        let place = |world: &World| {
            let s = crate::sprites::anim_sprite(world, smoke).unwrap();
            (s.x, s.y)
        };
        let (x, y) = place(&world);
        let pixel = |lepton: i16| (i32::from(lepton) * 24 + 128) / 256;
        assert_eq!(x, pixel(crate::coord::coord_x(center)));
        assert_eq!(y, pixel(crate::coord::coord_y(center)) - 8);
        // And it goes along with the tank.
        world.units[0].coord = coord_add(world.units[0].coord, 0x0100_0200);
        assert_eq!(place(&world), (x + 48, y + 24));
    }

    #[test]
    fn facing_snaps_to_compass_points() {
        let (units, _) = load(b"[UNITS]\r\n0=BadGuy,LTNK,256,2000,100,Guard,None\r\n");
        assert_eq!(units[0].facing.current, 96);
    }

    #[test]
    fn skips_unknown_houses_and_types() {
        let (units, _) = load(b"[UNITS]\r\n0=Nobody,MTNK,256,1,0\r\n1=GoodGuy,NOPE,256,1,0\r\n");
        assert!(units.is_empty());
    }

    #[test]
    fn gunboats_face_west_and_stealth_tanks_off_map_start_cloaked() {
        let (units, _) =
            load(b"[UNITS]\r\n0=GoodGuy,BOAT,256,2000,0,Guard\r\n1=BadGuy,STNK,256,0,0,Guard\r\n");
        assert_eq!(units[0].facing.current, DIR_W);
        assert_eq!(units[0].turret_facing.current, 0);
        assert_eq!(units[1].cloak, Cloak::Cloaked);
    }
}
