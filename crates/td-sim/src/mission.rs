//! Missions: what each vehicle, soldier, aircraft and building is doing, and
//! the state machine that wakes it up to keep doing it.
//!
//! Every object has a current mission and a queued one. Giving an order only
//! queues it; `commence` makes the queued mission current and wakes the object at
//! once. Each mission handler returns how many ticks to sleep before it runs
//! again.
//!
//! port: MISSION.CPP MissionClass, FTIMER.H TCountDownTimerClass

/// port: DEFINES.H MissionType
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum Mission {
    Sleep,
    Attack,
    Move,
    Retreat,
    Guard,
    Sticky,
    Enter,
    Capture,
    Harvest,
    GuardArea,
    Return,
    Stop,
    Ambush,
    Hunt,
    TimedHunt,
    Unload,
    Sabotage,
    Construction,
    Deconstruction,
    Repair,
    Rescue,
    Missile,
}

impl Mission {
    pub const ALL: [Mission; 22] = [
        Mission::Sleep,
        Mission::Attack,
        Mission::Move,
        Mission::Retreat,
        Mission::Guard,
        Mission::Sticky,
        Mission::Enter,
        Mission::Capture,
        Mission::Harvest,
        Mission::GuardArea,
        Mission::Return,
        Mission::Stop,
        Mission::Ambush,
        Mission::Hunt,
        Mission::TimedHunt,
        Mission::Unload,
        Mission::Sabotage,
        Mission::Construction,
        Mission::Deconstruction,
        Mission::Repair,
        Mission::Rescue,
        Mission::Missile,
    ];

    /// The name scenario files use.
    ///
    /// port: MISSION.CPP MissionClass::Missions
    pub fn name(self) -> &'static str {
        match self {
            Mission::Sleep => "Sleep",
            Mission::Attack => "Attack",
            Mission::Move => "Move",
            Mission::Retreat => "Retreat",
            Mission::Guard => "Guard",
            Mission::Sticky => "Sticky",
            Mission::Enter => "Enter",
            Mission::Capture => "Capture",
            Mission::Harvest => "Harvest",
            Mission::GuardArea => "Area Guard",
            Mission::Return => "Return",
            Mission::Stop => "Stop",
            Mission::Ambush => "Ambush",
            Mission::Hunt => "Hunt",
            Mission::TimedHunt => "Timed Hunt",
            Mission::Unload => "Unload",
            Mission::Sabotage => "Sabotage",
            Mission::Construction => "Construction",
            Mission::Deconstruction => "Selling",
            Mission::Repair => "Repair",
            Mission::Rescue => "Rescue",
            Mission::Missile => "Missile",
        }
    }

    /// Case-insensitive lookup by name; `None` (C++ `MISSION_NONE`) if unknown.
    ///
    /// port: MISSION.CPP MissionClass::Mission_From_Name
    pub fn from_name(name: &str) -> Option<Mission> {
        Mission::ALL
            .into_iter()
            .find(|m| m.name().eq_ignore_ascii_case(name))
    }
}

/// A countdown measured in game frames: it remembers the frame it was set on,
/// so it needs no ticking.
///
/// port: FTIMER.H TCountDownTimerClass
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Countdown {
    started: i32,
    delay: i32,
}

impl Countdown {
    /// A countdown of `delay` frames from `frame`.
    pub fn new(frame: u32, delay: i32) -> Self {
        Self {
            started: frame as i32,
            delay,
        }
    }

    /// Frames left, never below 0.
    pub fn time(&self, frame: u32) -> i32 {
        (self.delay - (frame as i32 - self.started)).max(0)
    }

    pub fn expired(&self, frame: u32) -> bool {
        self.time(frame) == 0
    }
}

/// One object's missions.
///
/// port: MISSION.H MissionClass (Mission, SuspendedMission, MissionQueue,
/// Status, Timer)
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Missions {
    /// What it is doing; `None` before its first mission starts.
    pub current: Option<Mission>,
    /// A mission put aside to come back to.
    pub suspended: Option<Mission>,
    /// The next mission, which starts at the next [`commence`](Self::commence).
    pub queued: Option<Mission>,
    /// A mission handler's own progress, reset when a mission starts.
    pub status: i32,
    /// When the current mission's handler runs next.
    pub timer: Countdown,
}

impl Missions {
    /// No mission yet.
    ///
    /// port: MISSION.CPP MissionClass::MissionClass
    pub fn new(frame: u32) -> Self {
        Self {
            current: None,
            suspended: None,
            queued: None,
            status: 0,
            timer: Countdown::new(frame, 0),
        }
    }

    /// The mission it is on, or the one it is about to start.
    ///
    /// port: MISSION.CPP MissionClass::Get_Mission
    pub fn get(&self) -> Option<Mission> {
        self.current.or(self.queued)
    }

    /// Queues a mission, unless it is the current one already.
    ///
    /// port: MISSION.CPP MissionClass::Assign_Mission
    pub fn assign(&mut self, order: Mission) {
        if self.current == Some(order) {
            return;
        }
        self.queued = Some(order);
    }

    /// Starts the queued mission, if there is one, with its handler due at once.
    /// Returns whether a mission started.
    ///
    /// port: MISSION.CPP MissionClass::Commence
    pub fn commence(&mut self, frame: u32) -> bool {
        let Some(next) = self.queued.take() else {
            return false;
        };
        self.current = Some(next);
        self.timer = Countdown::new(frame, 0);
        self.status = 0;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip_in_enum_order() {
        for (i, m) in Mission::ALL.into_iter().enumerate() {
            assert_eq!(m as usize, i);
            assert_eq!(Mission::from_name(&m.name().to_uppercase()), Some(m));
        }
        assert_eq!(Mission::from_name("None"), None);
    }

    #[test]
    fn orders_wait_for_commence() {
        let mut m = Missions::new(0);
        m.assign(Mission::Guard);
        assert_eq!((m.current, m.get()), (None, Some(Mission::Guard)));
        m.timer = Countdown::new(0, 50);
        assert!(m.commence(7));
        assert_eq!(m.current, Some(Mission::Guard));
        assert!(m.timer.expired(7));
        // Assigning the current mission again changes nothing.
        m.assign(Mission::Guard);
        assert!(!m.commence(8));
    }

    #[test]
    fn countdowns_count_frames() {
        let t = Countdown::new(10, 5);
        assert_eq!(
            (t.time(10), t.time(14), t.time(15), t.time(99)),
            (5, 1, 0, 0)
        );
        assert!(!t.expired(14) && t.expired(15));
    }
}
