//! Aircraft. For now only the ones a scenario starts with: each helipad's free
//! Orca or attack helicopter, parked on the pad.
//!
//! port: AIRCRAFT.CPP AircraftClass (placement only)

use td_data::AircraftType;

use crate::coord::{Coordinate, coord_add, coord_cell};
use crate::dir::{DIR_N, DIR_NE, Dir};
use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::CellNumber;
use crate::mission::Missions;
use crate::target::Target;

/// C++ `FLIGHT_LEVEL`: the altitude, in pixels, of an aircraft in flight.
pub const FLIGHT_LEVEL: i32 = 24;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aircraft {
    pub atype: i8,
    pub house: House,
    /// Its position on the ground; [`altitude`](Self::altitude) lifts it off.
    pub coord: Coordinate,
    /// The direction it flies (C++ `PrimaryFacing`).
    pub facing: Dir,
    /// The direction its body points, which picks its art (C++ `SecondaryFacing`).
    pub body_facing: Dir,
    /// Pixels above the ground; 0 when landed.
    pub altitude: i32,
    pub strength: i16,
    pub ammo: i16,
    pub missions: Missions,
    /// What it means to attack (C++ `TarCom`).
    pub tar_com: Option<Target>,
    /// Where it means to go (C++ `NavCom`).
    pub nav_com: Option<Target>,
    /// Where it returns to: its post in guard-area mode (C++ `ArchiveTarget`).
    pub archive_target: Option<Target>,
    /// Rolled when the aircraft is made (see [`crate::world::World::roll_lemon`]);
    /// never true.
    pub is_a_lemon: bool,
    /// The next object in the same cell (C++ `ObjectClass::Next`).
    pub next: Option<ObjectRef>,
    /// Which houses have discovered it, one bit per house.
    pub discovered: u16,
    /// The object it is in radio contact with: its helipad.
    pub radio: Option<ObjectRef>,
}

impl Aircraft {
    /// A new aircraft in limbo, at flight level.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::AircraftClass (without the lemon roll)
    pub fn new(class: &AircraftType, house: House, frame: u32) -> Self {
        Self {
            atype: class.id,
            house,
            coord: 0,
            facing: 0,
            body_facing: 0,
            altitude: FLIGHT_LEVEL,
            strength: class.strength as i16,
            ammo: class.ammo,
            missions: Missions::new(frame),
            tar_com: None,
            nav_com: None,
            archive_target: None,
            is_a_lemon: false,
            next: None,
            discovered: 0,
            radio: None,
        }
    }

    pub fn class(&self) -> &'static AircraftType {
        AircraftType::get(self.atype).expect("aircraft are built from valid types")
    }

    pub fn cell(&self) -> CellNumber {
        coord_cell(self.coord)
    }

    /// port: AIRCRAFT.CPP AircraftClass::Sort_Y
    pub fn sort_y(&self) -> Coordinate {
        coord_add(self.coord, 0x0080_0000)
    }

    /// Whether it is low enough to be drawn and sorted with the ground objects.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::In_Which_Layer (true for LAYER_GROUND)
    pub fn is_on_ground_layer(&self) -> bool {
        !self.class().is_fixed_wing && self.altitude < FLIGHT_LEVEL - FLIGHT_LEVEL / 3
    }

    /// The direction it parks in on a helipad.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Pose_Dir
    pub fn pose_dir(&self) -> Dir {
        if self.class().name == "TRAN" {
            DIR_N
        } else {
            DIR_NE
        }
    }
}
