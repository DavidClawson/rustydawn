//! Aircraft: the state helicopters and planes carry. Flying, landing and
//! their missions are in [`crate::fly`].
//!
//! port: AIRCRAFT.CPP AircraftClass, FLY.CPP FlyClass, DOOR.CPP DoorClass

use td_data::AircraftType;

use crate::combat::Arms;
use crate::coord::{Coordinate, coord_add, coord_cell};
use crate::dir::{DIR_N, DIR_NE, Dir, Facing};
use crate::foot::Foot;
use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::CellNumber;
use crate::mission::Missions;
use crate::stage::Stage;
use crate::target::Target;

/// C++ `FLIGHT_LEVEL`: the altitude, in pixels, of an aircraft in flight.
pub const FLIGHT_LEVEL: i32 = 24;

/// Where a door is in opening or closing (C++ `DoorClass::State`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DoorState {
    #[default]
    Closed,
    Opening,
    Open,
    Closing,
}

/// A transport's door, which takes a few frames to open or close.
///
/// port: DOOR.H DoorClass, DOOR.CPP
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Door {
    pub state: DoorState,
    /// The frame counter (C++ `Control`).
    pub control: Stage,
    /// The last frame (C++ `Stages`, one less than the count asked for).
    pub stages: u16,
}

impl Door {
    pub fn is_closed(&self) -> bool {
        self.state == DoorState::Closed
    }

    pub fn is_open(&self) -> bool {
        self.state == DoorState::Open
    }

    pub fn is_opening(&self) -> bool {
        self.state == DoorState::Opening
    }

    /// One tick: the door moves on a frame, and stops at the last.
    ///
    /// port: DOOR.CPP DoorClass::AI
    pub fn ai(&mut self) {
        if self.control.graphic_logic() && self.control.stage >= self.stages {
            self.control.set_rate(0);
            match self.state {
                DoorState::Opening => self.state = DoorState::Open,
                DoorState::Closing => self.state = DoorState::Closed,
                _ => {}
            }
        }
    }

    /// Starts the door opening, unless it is open or opening.
    ///
    /// port: DOOR.CPP DoorClass::Open_Door
    pub fn open(&mut self, rate: u8, stages: u16) -> bool {
        if !matches!(self.state, DoorState::Closed | DoorState::Closing) {
            return false;
        }
        self.state = DoorState::Opening;
        self.start(rate, stages);
        true
    }

    /// Starts the door closing, unless it is closed or closing.
    ///
    /// port: DOOR.CPP DoorClass::Close_Door
    pub fn close(&mut self, rate: u8, stages: u16) -> bool {
        if !matches!(self.state, DoorState::Open | DoorState::Opening) {
            return false;
        }
        self.state = DoorState::Closing;
        self.start(rate, stages);
        true
    }

    fn start(&mut self, rate: u8, stages: u16) {
        self.stages = stages - 1;
        self.control.stage = 0;
        self.control.set_rate(rate);
    }

    /// The frame to draw: 0 closed, `stages` open.
    ///
    /// port: DOOR.CPP DoorClass::Door_Stage
    pub fn stage(&self) -> u16 {
        match self.state {
            DoorState::Closing => (self.stages.wrapping_sub(1)).wrapping_sub(self.control.stage),
            DoorState::Closed => 0,
            DoorState::Opening => self.control.stage,
            DoorState::Open => self.stages.wrapping_sub(1),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Aircraft {
    pub atype: i8,
    pub house: House,
    /// Its position on the ground; [`altitude`](Self::altitude) lifts it off.
    pub coord: Coordinate,
    /// The direction it flies (C++ `PrimaryFacing`).
    pub facing: Facing,
    /// The direction its body points, which picks its art (C++ `SecondaryFacing`).
    pub body_facing: Facing,
    /// Pixels above the ground; 0 when landed.
    pub altitude: i32,
    pub strength: i16,
    pub arms: Arms,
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
    /// On loan to a team or a reinforcement, to leave once done (C++
    /// `IsALoaner`).
    pub is_a_loaner: bool,
    /// The transport's passengers, first out first (C++ `CargoClass`).
    pub cargo: Vec<ObjectRef>,
    /// The next object in the same cell (C++ `ObjectClass::Next`).
    pub next: Option<ObjectRef>,
    /// Which houses have discovered it, one bit per house.
    pub discovered: u16,
    /// The object it is in radio contact with: its helipad.
    pub radio: Option<ObjectRef>,
    /// Held by its radio contact (C++ `IsTethered`).
    pub is_tethered: bool,
    pub is_in_limbo: bool,
    /// The ground movement state it shares with vehicles; aircraft only use
    /// `is_down`, `is_locked` and `speed` (which nothing changes).
    pub foot: Foot,
    /// Its airspeed: leptons added each tick (C++ `FlyClass::SpeedAdd`), and
    /// the part of a pixel carried over (C++ `SpeedAccum`).
    pub speed_add: u8,
    pub speed_accum: i32,
    /// Coming down, or going up (C++ `IsLanding`, `IsTakingOff`).
    pub is_landing: bool,
    /// A plane's bombing runs left before it leaves (C++ `AttacksRemaining`).
    pub attacks_remaining: u8,
    pub is_taking_off: bool,
    pub door: Door,
    /// The rotor's frame.
    pub stage: Stage,
    /// Not in the original: what a drone has (see [`crate::drone`]).
    #[serde(default)]
    pub drone: Option<crate::drone::Drone>,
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
            facing: Facing::default(),
            body_facing: Facing::default(),
            altitude: FLIGHT_LEVEL,
            strength: class.strength as i16,
            arms: Arms::new(class.ammo, class.is_two_shooter),
            missions: Missions::new(frame),
            tar_com: None,
            nav_com: None,
            archive_target: None,
            is_a_lemon: false,
            is_a_loaner: false,
            cargo: Vec::new(),
            next: None,
            discovered: 0,
            radio: None,
            is_tethered: false,
            is_in_limbo: true,
            foot: Foot::new(frame, false),
            speed_add: 0,
            speed_accum: 0,
            is_landing: false,
            attacks_remaining: 3,
            is_taking_off: false,
            door: Door::default(),
            stage: Stage::default(),
            drone: None,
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
        !self.class().is_fixed_wing
            && self.drone.is_none()
            && self.altitude < FLIGHT_LEVEL - FLIGHT_LEVEL / 3
    }

    /// The body's frame: by its facing, an Orca at speed tilted forward, a
    /// transport with its door open showing the door.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Draw_It
    pub fn shape(&self) -> u16 {
        let mut shape = crate::dir::BODY_SHAPE[crate::dir::facing_to_32(self.body_facing.current)];
        // MPH_MEDIUM_FAST.
        if self.class().name == "ORCA" && self.speed_add >= 30 {
            shape += 32;
        }
        if !self.door.is_closed() {
            shape = 32 + self.door.stage();
        }
        shape
    }

    /// The point to aim at: above its position by its altitude.
    ///
    /// port: AIRCRAFT.CPP AircraftClass::Target_Coord
    pub fn target_coord(&self) -> Coordinate {
        coord_add(crate::coord::xyp_coord(0, -self.altitude), self.coord)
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
