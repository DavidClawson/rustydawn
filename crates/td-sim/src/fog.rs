//! Fog of war: an option the original never had (it's off unless chosen).
//!
//! The original has only the shroud. Once ground is mapped it stays mapped,
//! and everything on it is in plain view from then on. With [`Rules::fog`]
//! on, there's also what the player's side can see right now: the cells
//! within sight of their units, soldiers, buildings and aircraft. Mapped
//! ground outside it is fogged: the ground
//! still shows, and enemy buildings as they were last seen, but not enemy
//! units, soldiers or aircraft. What glows still shows on mapped ground:
//! explosions, fires, muzzle flashes and shots in flight, the brightest
//! things on a battlefield (they light it at night). What the player's
//! side can't see,
//! the player can't click on and their side can't shoot at, but the
//! ground there can be fired at (Ctrl and a click, the original's force
//! fire).
//!
//! A target that goes out of sight while one of the player's soldiers or
//! vehicles has it is fired at where it was last seen, [`BLIND_SHOTS`]
//! times, with shots that stray; then the shooter waits for something it
//! can see (rather than walking into the dark after it).
//!
//! The original's sight ranges only decided what got mapped, and many are
//! shorter than the weapons they go with (a rifleman sees 1 cell and shoots
//! 2). In the fog each sees as far as its main weapon reaches, if that's
//! further, up to [`FOG_REACH`]: what shoots further than that (artillery,
//! the gunboat, the Obelisk) needs something else to see for it. Mapping
//! still uses the original's ranges.
//!
//! A shot gives the shooter away: one of the computer's side that fires is
//! seen for [`FLASH_TICKS`] by the player's whole side, if any of it is
//! within [`FLASH_RANGE`] (a muzzle flash, or a turret's, carries further
//! than a soldier can be made out). The player's side may fire back at it,
//! and at an enemy building it has seen before, which can't have moved;
//! but shots at anything not in plain sight land off target as the
//! original's inaccurate ones do.
//!
//! The computer's side is as the original's, which sees everything.
//!
//! [`Rules::night`] makes it night, with the fog: the player's units,
//! soldiers and aircraft see half as far (at least the cells next to
//! them); with [`Rules::night_vision`], three quarters as far. Their
//! buildings keep their lights on and see as far as by day while the power
//! holds; in a brownout they see no further than the rest. Ground a burning
//! flare lights is seen as by day: by whoever's daylight sight reaches it.
//! As the dark can't be seen into, what's in it can't be aimed at either,
//! so at night the player's side fires at things only as far as it sees,
//! unless there's a flare up; but it can fire at the ground there (Ctrl
//! and a click).
//!
//! [`Rules::long_sight`] is for today's screens. Everything on the ground,
//! on both sides, sees three times as far as in the original, or
//! [`LONG_REACH`] cells past its main weapon's reach (up to [`FOG_REACH`])
//! if that's further, and at most 10 cells; mapping too. With the fog or at
//! night, the computer's side is in the dark as well: it fires only at what
//! it sees, whether by its own sight, a flare or the flash of a shot, and
//! closes in until it does. It still knows where the player's buildings
//! are, and where to go looking for the rest.
//!
//! The Abrams also has a thermal sight, with the fog or at night: a beam
//! [`BEAM_CELLS`] long and some 20 degrees wide, where its turret points,
//! which sees by day and night alike. With nothing to do the turret sweeps
//! from side to side, until there's an enemy in sight to keep it on. So has
//! a rocket soldier who has set up, with long guns (see [`crate::rocket`]).
//!
//! With none of these on (the default), none of this runs, and the game is
//! exactly the original's.

use crate::coord::{
    Coordinate, cell_coord, coord_cell, coord_x, coord_y, direction, distance, move_delta,
};
use crate::dir::Dir;
use crate::house::House;
use crate::layer::ObjectRef;
use crate::map::{CellNumber, MAP_CELL_TOTAL};
use crate::shroud::{RADIUS_COUNT, RADIUS_OFFSET, cell_distance};
use crate::target::Target;
use crate::world::World;

/// How long a shot gives the shooter away, in ticks (2 seconds).
pub const FLASH_TICKS: u32 = 30;

/// How far off, in cells, the player's side sees a shot from.
pub const FLASH_RANGE: i32 = 10;

/// One of the computer's side that has fired lately.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Flash {
    pub object: ObjectRef,
    /// Seen until this tick.
    pub until: u32,
}

/// How often, in ticks, one doing that looks for an enemy it can see.
const LOOK_AGAIN: u32 = 10;

/// How many shots go at where a target was last seen.
pub const BLIND_SHOTS: u8 = 3;

/// One of the player's side firing at where its target was last seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BlindFire {
    pub shooter: ObjectRef,
    /// Where the target was last seen.
    pub cell: CellNumber,
    /// Shots still to go.
    pub left: u8,
}

/// The furthest, in cells, that a weapon's reach lets its carrier see in
/// the fog (beyond its own sight).
pub const FOG_REACH: u8 = 5;

/// With [`Rules::long_sight`], how far past its weapon's reach, in cells, a
/// thing sees at least.
pub const LONG_REACH: u8 = 4;

/// How far a thermal sight's beam reaches, in cells.
pub const BEAM_CELLS: i32 = 14;

/// The same for a rocket soldier's: as far as he reaches.
pub const ROCKET_BEAM_CELLS: i32 = 12;

/// Half the beam's width at a distance, in 256ths of it: the sine of 10
/// degrees.
const BEAM_SLOPE: i32 = 45;

/// The idle turret's sweep: how far to each side (45 degrees), and the ticks
/// there and back.
const SWEEP: i32 = 32;
const SWEEP_TICKS: i32 = 256;

/// The options that change how the game plays, beyond the original's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Rules {
    /// Fog of war: see the module's notes.
    #[serde(default)]
    pub fog: bool,
    /// Night: see the module's notes. It brings the fog with it.
    #[serde(default)]
    pub night: bool,
    /// Night with night-vision goggles: as [`Rules::night`], but seeing
    /// three quarters as far as by day.
    #[serde(default)]
    pub night_vision: bool,
    /// Suppression: shots landing near soldiers pin them down, hit or not
    /// (see `World::suppress`). Day or night, fog or none.
    #[serde(default)]
    pub suppression: bool,
    /// Aircraft sight: the player's aircraft map the ground within
    /// [`AIRCRAFT_SIGHT`] cells as they fly, and see that far in the fog.
    /// (In the original, every aircraft's sight is 0.)
    #[serde(default)]
    pub aircraft_sight: bool,
    /// New units: the player can build those the original never had (see
    /// td-data's `expansion`). A map can have them either way.
    #[serde(default)]
    pub new_units: bool,
    /// Long sight, for both sides: see the module's notes.
    #[serde(default)]
    pub long_sight: bool,
    /// Long guns, for both sides: see [`crate::guns`]. They bring long
    /// sight with them.
    #[serde(default)]
    pub long_guns: bool,
    /// Side armour, for both sides: tanks are weaker from the side and from
    /// behind (see [`crate::armour`]).
    #[serde(default)]
    pub side_armour: bool,
}

/// How far aircraft see, in cells, with [`Rules::aircraft_sight`].
pub const AIRCRAFT_SIGHT: u8 = 3;

/// The INI section and key where a map says what it's always played with,
/// as a command log's words: `[Rustydawn] Rules=night`. The original
/// passes over both.
pub const MAP_RULES: (&str, &str) = ("Rustydawn", "Rules");

impl Rules {
    /// Turns on the rule a word is for; false if there's none.
    pub fn turn_on(&mut self, word: &str) -> bool {
        match word {
            "fog" => self.fog = true,
            "night" => self.night = true,
            "night-vision" => self.night_vision = true,
            "suppression" => self.suppression = true,
            "aircraft-sight" => self.aircraft_sight = true,
            "new-units" => self.new_units = true,
            "long-sight" => self.long_sight = true,
            "long-guns" => self.long_guns = true,
            "side-armour" => self.side_armour = true,
            _ => return false,
        }
        true
    }

    /// The rules a map is always played with.
    pub fn of_map(ini: &td_formats::Profile) -> Self {
        let mut rules = Self::default();
        let line = ini
            .string(MAP_RULES.0, MAP_RULES.1, 127)
            .unwrap_or_default();
        for word in line.to_ascii_lowercase().split([' ', ',']) {
            rules.turn_on(word);
        }
        rules
    }

    /// These, and those the map always has.
    pub fn with(self, map: Rules) -> Self {
        self.combined(map, |a, b| a || b)
    }

    /// What the player chose, of these rules: the map's own (`map`) only if
    /// they're among `chosen`.
    pub fn chosen_of(self, map: Rules, chosen: Rules) -> Self {
        let maps_only = map.combined(chosen, |map, chosen| map && !chosen);
        self.combined(maps_only, |on, not| on && !not)
    }

    /// Each rule worked out from this one's setting and another's.
    pub fn combined(self, other: Rules, f: impl Fn(bool, bool) -> bool) -> Self {
        Self {
            fog: f(self.fog, other.fog),
            night: f(self.night, other.night),
            night_vision: f(self.night_vision, other.night_vision),
            suppression: f(self.suppression, other.suppression),
            aircraft_sight: f(self.aircraft_sight, other.aircraft_sight),
            new_units: f(self.new_units, other.new_units),
            long_sight: f(self.long_sight, other.long_sight),
            long_guns: f(self.long_guns, other.long_guns),
            side_armour: f(self.side_armour, other.side_armour),
        }
    }

    /// What the player's side sees is worked out: fog of war, or night.
    pub fn fog_of_war(&self) -> bool {
        self.fog || self.is_night()
    }

    /// Both sides have long sight, by itself or with long guns.
    pub fn sees_far(&self) -> bool {
        self.long_sight || self.long_guns
    }

    /// It's night, with or without goggles.
    pub fn is_night(&self) -> bool {
        self.night || self.night_vision
    }

    /// The rules' words in a command log's `rules` line.
    pub fn words(&self) -> Vec<&'static str> {
        let mut words = Vec::new();
        if self.fog {
            words.push("fog");
        }
        if self.night {
            words.push("night");
        }
        if self.night_vision {
            words.push("night-vision");
        }
        if self.suppression {
            words.push("suppression");
        }
        if self.aircraft_sight {
            words.push("aircraft-sight");
        }
        if self.new_units {
            words.push("new-units");
        }
        if self.long_sight {
            words.push("long-sight");
        }
        if self.long_guns {
            words.push("long-guns");
        }
        if self.side_armour {
            words.push("side-armour");
        }
        words
    }
}

/// The cells the player's side can see right now, one bit each.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Sight(Vec<u64>);

impl Sight {
    fn clear(&mut self) {
        self.0.clear();
        self.0.resize(MAP_CELL_TOTAL / 64, 0);
    }

    fn set(&mut self, cell: CellNumber) {
        let c = usize::from(cell);
        self.0[c / 64] |= 1 << (c % 64);
    }

    pub fn has(&self, cell: CellNumber) -> bool {
        let c = usize::from(cell);
        self.0.get(c / 64).is_some_and(|w| w & (1 << (c % 64)) != 0)
    }
}

impl World {
    /// The player's side can see the cell now. Always, without fog.
    pub fn sees(&self, cell: CellNumber) -> bool {
        !self.rules.fog_of_war() || self.sight.has(cell)
    }

    /// The player's side can see the object now (with fog off, everything
    /// the original shows): in plain sight, or by the flash of its shot.
    pub fn sees_object(&self, object: ObjectRef) -> bool {
        self.in_plain_sight(object) || self.glimpsed.contains(&object)
    }

    /// The player's side can see the object plainly now: their own always;
    /// others' when their cell is in sight; trees always. A building is
    /// seen when any of its cells is. What glows (an animation: explosions,
    /// fires, muzzle flashes; or a shot in flight) is seen on any ground
    /// the player has mapped.
    pub fn in_plain_sight(&self, object: ObjectRef) -> bool {
        if !self.rules.fog_of_war() || self.owner_of(object) == Some(self.scenario.player) {
            return true;
        }
        match object {
            ObjectRef::Terrain(_) => true,
            ObjectRef::Building(i) => self.building_in_sight(i),
            // (An animation whose object has just gone is nowhere on the map.)
            ObjectRef::Anim(i) => self.ground_mapped(self.anim_center_coord(i)),
            ObjectRef::Bullet(i) => self.ground_mapped(self.bullets[i].coord),
            _ => self.sees(coord_cell(self.center_coord_of(object))),
        }
    }

    /// The player has mapped the ground at the coordinate; false off the map.
    fn ground_mapped(&self, coord: Coordinate) -> bool {
        self.cells
            .get(usize::from(coord_cell(coord)))
            .is_some_and(|c| c.is_visible(self.scenario.player))
    }

    /// The cells the building stands on.
    pub fn building_cells(&self, building: usize) -> Vec<CellNumber> {
        let object = ObjectRef::Building(building);
        let cell = i32::from(coord_cell(self.coord_of(object)));
        self.occupy_list(object)
            .iter()
            .map(|&offset| cell + i32::from(offset))
            .filter(|n| (0..MAP_CELL_TOTAL as i32).contains(n))
            .map(|n| n as CellNumber)
            .collect()
    }

    /// Any of the building's cells is in sight.
    pub fn building_in_sight(&self, building: usize) -> bool {
        self.building_cells(building)
            .into_iter()
            .any(|c| self.sees(c))
    }

    /// The player can pick the object out: they see it, or it's a building
    /// they have seen before, which stays where they saw it.
    pub fn player_knows(&self, object: ObjectRef) -> bool {
        match object {
            ObjectRef::Building(i) if self.rules.fog_of_war() => {
                self.buildings[i].fog_seen || self.sees_object(object)
            }
            _ => self.sees_object(object),
        }
    }

    /// The cell is shown on the screen: the player's side sees it, or
    /// somebody only watches.
    pub fn shows_cell(&self, cell: CellNumber) -> bool {
        self.is_watched || self.sees(cell)
    }

    /// The object is shown as it is now.
    pub fn shows(&self, object: ObjectRef) -> bool {
        self.is_watched || self.sees_object(object)
    }

    /// The object is on the screen, perhaps as it was last seen.
    pub fn shows_or_remembers(&self, object: ObjectRef) -> bool {
        self.is_watched || self.player_knows(object)
    }

    /// The player has the whole map, if not what's on it.
    pub fn map_ground(&mut self) {
        let player = self.scenario.player.bit();
        for cell in &mut self.cells {
            cell.mapped |= player;
            cell.visible |= player;
        }
    }

    /// The fog spares the shot: the shooter isn't the player's, or what it
    /// aims at is seen, or is a building seen before. With long sight, the
    /// computer's side has to see what it aims at too.
    pub(crate) fn fog_allows(&self, shooter: ObjectRef, target: ObjectRef) -> bool {
        if !self.rules.fog_of_war() {
            true
        } else if self.owner_of(shooter) == Some(self.scenario.player) {
            self.player_knows(target)
        } else {
            !self.is_foe_in_the_dark(shooter) || self.foe_knows(target)
        }
    }

    /// The object is of the computer's side, and has to see what it fires at.
    pub(crate) fn is_foe_in_the_dark(&self, object: ObjectRef) -> bool {
        self.rules.sees_far() && self.rules.fog_of_war() && self.is_foe(object)
    }

    /// One of the computer's side (the villagers have none).
    fn is_foe(&self, object: ObjectRef) -> bool {
        self.owner_of(object)
            .is_some_and(|h| h != self.scenario.player && h != House::Neutral)
    }

    /// The computer's side can pick the object out: by sight or by the flash
    /// of its shot; a building it knows of.
    pub(crate) fn foe_knows(&self, object: ObjectRef) -> bool {
        match object {
            ObjectRef::Unit(_) | ObjectRef::Infantry(_) | ObjectRef::Aircraft(_) => {
                self.foe_sight.has(coord_cell(self.center_coord_of(object)))
                    || self.foe_glimpsed.contains(&object)
            }
            _ => true,
        }
    }

    /// How near one of the computer's side goes to something it can't see,
    /// to fire at it: its weapon's range, or as far as it sees by itself.
    pub(crate) fn range_in_the_dark(&self, object: ObjectRef, range: i32) -> i32 {
        if matches!(object, ObjectRef::Aircraft(_)) || !self.is_foe_in_the_dark(object) {
            return range;
        }
        range.min(i32::from(self.fog_sight(object).0) * 256)
    }

    /// The fog spoils the shot's aim: it's the player's side's, at
    /// something not in plain sight (seen by its flash, or remembered).
    pub(crate) fn fog_spoils_aim(&self, shooter: ObjectRef, target: Target) -> bool {
        self.rules.fog_of_war()
            && self.owner_of(shooter) == Some(self.scenario.player)
            && matches!(target, Target::Object(o) if !self.in_plain_sight(o))
    }

    /// The game goes on (or starts) under these rules, and the map's own.
    /// Without fog, what was worked out for it is let go. New units go on
    /// the sidebar, or off it (but for one being built).
    pub fn set_rules(&mut self, rules: Rules) {
        let rules = rules.with(self.scenario.rules);
        let was = std::mem::replace(&mut self.rules, rules);
        if was.new_units != rules.new_units {
            self.offer_new_units();
        }
        // Everyone looks again, now that they see further.
        if rules.sees_far() && !was.sees_far() {
            for object in self.lookers(|world, o| world.owner_of(o) == Some(world.scenario.player))
            {
                self.look(object, false);
            }
        }
        if !rules.fog_of_war() || !rules.sees_far() {
            self.foe_sight = Sight::default();
            self.foe_glimpsed.clear();
        }
        if !rules.fog_of_war() {
            self.sight = Sight::default();
            self.thermal = Sight::default();
            self.flashes.clear();
            self.glimpsed.clear();
            self.blind.clear();
        }
    }

    /// After sight is worked out: the player's soldiers and vehicles whose
    /// target has gone out of sight turn on where it was last seen; those
    /// done with that (or given other orders) are let go.
    pub(crate) fn blind_fire_ai(&mut self) {
        if !self.rules.fog_of_war() {
            return;
        }
        for fire in std::mem::take(&mut self.blind) {
            let on_it = self.exists(fire.shooter)
                && self.tar_com_of(fire.shooter) == Some(Target::Cell(fire.cell));
            if on_it && fire.left == 0 {
                self.assign_target(fire.shooter, None);
            } else if on_it {
                // An enemy in sight and in reach comes first.
                let seen = if self.frame.is_multiple_of(LOOK_AGAIN) {
                    self.greatest_threat(fire.shooter, crate::combat::THREAT_RANGE)
                } else {
                    None
                };
                match seen {
                    Some(Target::Object(o)) if self.in_plain_sight(o) => {
                        self.assign_target(fire.shooter, seen);
                    }
                    _ => self.blind.push(fire),
                }
            }
        }
        let player = self.scenario.player;
        let shooters: Vec<ObjectRef> = self
            .infantry
            .iter()
            .filter(|(_, s)| s.house == player)
            .map(|(i, _)| ObjectRef::Infantry(i))
            .chain(
                self.units
                    .iter()
                    .filter(|(_, u)| u.house == player)
                    .map(|(i, _)| ObjectRef::Unit(i)),
            )
            .collect();
        for shooter in shooters {
            if let Some(Target::Object(target)) = self.tar_com_of(shooter)
                && self.exists(target)
                && !self.fog_allows(shooter, target)
            {
                let cell = coord_cell(self.center_coord_of(target));
                self.assign_target(shooter, Some(Target::Cell(cell)));
                self.blind.push(BlindFire {
                    shooter,
                    cell,
                    left: BLIND_SHOTS,
                });
            }
        }
    }

    /// A shot at `target` is one at where a target was last seen: it
    /// counts, and it strays.
    pub(crate) fn blind_shot(&mut self, shooter: ObjectRef, target: Target) -> bool {
        let Target::Cell(cell) = target else {
            return false;
        };
        match self
            .blind
            .iter_mut()
            .find(|f| f.shooter == shooter && f.cell == cell)
        {
            Some(fire) => {
                fire.left = fire.left.saturating_sub(1);
                true
            }
            None => false,
        }
    }

    /// Notes a shot by the computer's side, which gives the shooter away (as
    /// the player's do, with long sight).
    pub(crate) fn note_flash(&mut self, shooter: ObjectRef) {
        let players = self.owner_of(shooter) == Some(self.scenario.player);
        if !self.rules.fog_of_war() || (players && !self.rules.sees_far()) {
            return;
        }
        let until = self.frame + FLASH_TICKS;
        match self.flashes.iter_mut().find(|f| f.object == shooter) {
            Some(flash) => flash.until = until,
            None => self.flashes.push(Flash {
                object: shooter,
                until,
            }),
        }
    }

    /// How far an object sees in the fog, in cells, now and by day (or in
    /// a flare's light). By day: its sight, or as far as its main weapon
    /// reaches (up to [`FOG_REACH`]) if that's further, and at least its own
    /// and the next cells. At night, half that (three quarters with
    /// goggles), except for buildings while their house has the power.
    fn fog_sight(&self, object: ObjectRef) -> (u8, u8) {
        if let Some(kind) = self.drone_kind(object) {
            return (kind.sight(), kind.sight());
        }
        let sight = match object {
            ObjectRef::Unit(i) => self.units[i].class().sight_range,
            ObjectRef::Infantry(i) => self.infantry[i].class().sight_range,
            ObjectRef::Building(i) => self.buildings[i].class().sight_range,
            ObjectRef::Aircraft(_) if self.rules.aircraft_sight => AIRCRAFT_SIGHT,
            ObjectRef::Aircraft(_) => 0,
            _ => return (0, 0),
        };
        let primary = td_data::WeaponType::get(self.weapons_of(object).0);
        let reach = primary.map_or(0, |w| {
            ((w.range + 255) / 256).clamp(0, i32::from(FOG_REACH)) as u8
        });
        let day = if self.rules.sees_far() {
            let past = if reach > 0 { reach + LONG_REACH } else { 0 };
            (sight * 3).max(past)
        } else {
            sight.max(reach)
        }
        .clamp(1, 10);
        let day = if self.is_set_up(object) { 10 } else { day };
        let lit = match object {
            ObjectRef::Building(i) => {
                let h = self.buildings[i].house as usize;
                self.power[h] >= self.drain[h]
            }
            _ => false,
        };
        let now = if lit || !self.rules.is_night() {
            day
        } else if self.rules.night_vision {
            (day * 3).div_ceil(4)
        } else {
            day.div_ceil(2)
        };
        (now.max(1), day)
    }

    /// How far an object maps the ground around it, whose sight in the
    /// original is `original`: with long sight, as far as it sees.
    pub(crate) fn mapping_sight(&self, object: ObjectRef, original: u8) -> u8 {
        if self.rules.sees_far() && original > 0 {
            original.max(self.fog_sight(object).0)
        } else {
            original
        }
    }

    /// Everything that looks around, of those `of` picks.
    fn lookers(&self, of: impl Fn(&World, ObjectRef) -> bool) -> Vec<ObjectRef> {
        self.layer
            .iter()
            .map(|entry| entry.object)
            .chain(self.air_layer.iter().copied())
            .chain(self.top_layer.iter().copied())
            .filter(|&o| {
                matches!(
                    o,
                    ObjectRef::Unit(_)
                        | ObjectRef::Infantry(_)
                        | ObjectRef::Building(_)
                        | ObjectRef::Aircraft(_)
                ) && of(self, o)
            })
            .collect()
    }

    /// The thermal sight in use, if the object has one: which way it
    /// points, and how many cells it reaches.
    pub fn beam(&self, object: ObjectRef) -> Option<(Dir, i32)> {
        if !self.rules.sees_far() || !self.rules.fog_of_war() {
            return None;
        }
        match object {
            ObjectRef::Unit(i) => {
                let unit = &self.units[i];
                (unit.class().has_thermal_sights() && !unit.is_in_limbo && unit.strength > 0)
                    .then_some((unit.turret_facing.current, BEAM_CELLS))
            }
            ObjectRef::Infantry(i) => {
                let soldier = &self.infantry[i];
                (soldier.rocketeer.is_set_up && soldier.foot.is_down && soldier.strength > 0)
                    .then_some((soldier.rocketeer.aim, ROCKET_BEAM_CELLS))
            }
            _ => None,
        }
    }

    /// Everyone with a thermal sight in use.
    pub fn beams(&self) -> impl Iterator<Item = (ObjectRef, Dir, i32)> + '_ {
        let units = self.units.ids().iter().map(|&i| ObjectRef::Unit(i));
        let soldiers = self.infantry.ids().iter().map(|&i| ObjectRef::Infantry(i));
        units
            .chain(soldiers)
            .filter_map(|o| self.beam(o).map(|(dir, cells)| (o, dir, cells)))
    }

    /// Marks the cells in a beam: those whose middle is in it, or within
    /// half a cell of it.
    fn beam_around(&self, object: ObjectRef, facing: Dir, cells: i32, sight: &mut Sight) {
        let from = self.center_coord_of(object);
        let (x, y) = (
            i32::from(coord_cell(from) & 0x3F),
            i32::from(coord_cell(from) >> 6),
        );
        for cy in (y - cells).max(0)..=(y + cells).min(63) {
            for cx in (x - cells).max(0)..=(x + cells).min(63) {
                let cell = (cy * 64 + cx) as CellNumber;
                let to = cell_coord(cell);
                let away = distance(from, to);
                if away > cells * 256 || !self.bounds.contains(i32::from(cell)) {
                    continue;
                }
                // The beam's middle, as far off.
                let (dx, dy) = move_delta(facing, away as u16);
                let off = |to: i16, from: i16, d: i16| {
                    (i32::from(to) - i32::from(from) - i32::from(d)).abs()
                };
                let dx = off(coord_x(to), coord_x(from), dx);
                let dy = off(coord_y(to), coord_y(from), dy);
                if dx.max(dy) + dx.min(dy) / 2 <= away * BEAM_SLOPE / 256 + 128 {
                    sight.set(cell);
                }
            }
        }
    }

    /// Where an idle vehicle with a thermal sight turns its turret (and a
    /// rocket soldier his sight): to the nearest enemy soldier or vehicle its
    /// side sees, in the beam's reach; with none, from side to side (or a
    /// rocket soldier all round, if nothing has him watch one way).
    pub(crate) fn scan(&self, me: ObjectRef) -> Option<Dir> {
        self.beam(me)?;
        if let Some(dir) = self.seen_in_beams_reach(me) {
            return Some(dir);
        }
        let (front, number) = match me {
            ObjectRef::Unit(i) => (self.units[i].facing.current, i),
            ObjectRef::Infantry(i) => match self.watched_way(i) {
                Some(front) => (front, i),
                None => return Some(self.look_round(i)),
            },
            _ => return None,
        };
        // Each starts somewhere else in its sweep.
        let at = (self.frame as i32 + number as i32 * 97).rem_euclid(SWEEP_TICKS);
        let side = (at - SWEEP_TICKS / 2).abs() * 4 * SWEEP / SWEEP_TICKS - SWEEP;
        Some((i32::from(front) + side) as Dir)
    }

    /// Which way the nearest enemy soldier or vehicle is that the object's
    /// side sees, in reach of its thermal sight.
    pub(crate) fn seen_in_beams_reach(&self, me: ObjectRef) -> Option<Dir> {
        let (_, cells) = self.beam(me)?;
        let (house, here) = (self.owner_of(me)?, self.center_coord_of(me));
        let sight = if house == self.scenario.player {
            &self.sight
        } else {
            &self.foe_sight
        };
        let movers = self
            .units
            .iter()
            .filter(|(_, u)| !u.is_in_limbo && u.strength > 0)
            .map(|(i, u)| (ObjectRef::Unit(i), u.house));
        let soldiers = self
            .infantry
            .iter()
            .filter(|(_, s)| s.strength > 0)
            .map(|(i, s)| (ObjectRef::Infantry(i), s.house));
        movers
            .chain(soldiers)
            .filter(|&(_, h)| h != House::Neutral && !self.is_ally(house, Some(h)))
            .map(|(o, _)| self.center_coord_of(o))
            .filter(|&at| sight.has(coord_cell(at)))
            .map(|at| (distance(here, at), at))
            .filter(|&(away, _)| away <= cells * 256)
            .min()
            .map(|(_, at)| direction(here, at))
    }

    /// What the beams of `of`'s side see that nothing else of theirs
    /// does; added to `sight`.
    fn see_by_beam(&self, of: impl Fn(&World, ObjectRef) -> bool, sight: &mut Sight) -> Sight {
        let mut thermal = Sight::default();
        for (object, facing, cells) in self.beams() {
            if of(self, object) {
                if thermal.0.is_empty() {
                    thermal.clear();
                }
                self.beam_around(object, facing, cells, &mut thermal);
            }
        }
        for (beam, seen) in thermal.0.iter_mut().zip(&mut sight.0) {
            let eyes = *seen;
            *seen |= *beam;
            *beam &= !eyes;
        }
        thermal
    }

    /// Marks in `sight` what each of them sees: around itself, and by day's
    /// reach what's `lit`.
    fn see_around(&self, lookers: &[ObjectRef], lit: Option<&Sight>, sight: &mut Sight) {
        for &object in lookers {
            let (now, day) = self.fog_sight(object);
            let cell = match object {
                ObjectRef::Building(i) => coord_cell(self.buildings[i].center_coord()),
                _ => coord_cell(self.center_coord_of(object)),
            };
            Self::sight_around(sight, cell, now, None);
            if lit.is_some() && day > now {
                Self::sight_around(sight, cell, day, lit);
            }
        }
    }

    /// Marks every cell within `range` of `cell` as in sight (only those in
    /// `only`, if given).
    fn sight_around(sight: &mut Sight, cell: CellNumber, range: u8, only: Option<&Sight>) {
        let range = usize::from(range.min(10));
        let x = i32::from(cell & 0x3F);
        for &offset in &RADIUS_OFFSET[..RADIUS_COUNT[range]] {
            let n = i32::from(cell) + i32::from(offset);
            if !(0..MAP_CELL_TOTAL as i32).contains(&n) {
                continue;
            }
            let n = n as CellNumber;
            if (i32::from(n & 0x3F) - x).abs() > range as i32
                || cell_distance(n, cell) > range as i32
            {
                continue;
            }
            if only.is_none_or(|o| o.has(n)) {
                sight.set(n);
            }
        }
    }

    /// Works out what the player's side sees now, at the end of each tick,
    /// and notes the enemy buildings they've seen. Ground seen in a flare's
    /// light or through a thermal sight is mapped too, if it wasn't.
    pub(crate) fn refresh_sight(&mut self) {
        if !self.rules.fog_of_war() {
            return;
        }
        let player = self.scenario.player;
        let lookers = self.lookers(|world, o| world.owner_of(o) == Some(player));
        let foes = if self.rules.sees_far() {
            self.lookers(Self::is_foe)
        } else {
            Vec::new()
        };
        // The ground the flares light (anyone's), seen by day.
        let mut lit = Sight::default();
        lit.clear();
        let flares: Vec<(CellNumber, u8)> = self
            .flares
            .iter()
            .filter_map(|f| Some((coord_cell(f.ground()), f.light()?)))
            .collect();
        for &(cell, radius) in &flares {
            let x = i32::from(cell & 0x3F);
            for &offset in &RADIUS_OFFSET[..RADIUS_COUNT[usize::from(radius.min(10))]] {
                let n = i32::from(cell) + i32::from(offset);
                if (0..MAP_CELL_TOTAL as i32).contains(&n)
                    && (n % 64 - x).abs() <= i32::from(radius)
                    && cell_distance(n as CellNumber, cell) <= i32::from(radius)
                {
                    lit.set(n as CellNumber);
                }
            }
        }
        let by_flare = (!flares.is_empty()).then_some(&lit);
        let mut sight = std::mem::take(&mut self.sight);
        sight.clear();
        self.see_around(&lookers, by_flare, &mut sight);
        self.thermal = self.see_by_beam(|w, o| w.owner_of(o) == Some(player), &mut sight);
        self.sight = sight;
        if self.rules.sees_far() {
            let mut sight = std::mem::take(&mut self.foe_sight);
            sight.clear();
            self.see_around(&foes, by_flare, &mut sight);
            self.see_by_beam(Self::is_foe, &mut sight);
            self.foe_sight = sight;
        }
        if !flares.is_empty() || !self.thermal.0.is_empty() {
            for cell in 0..MAP_CELL_TOTAL as CellNumber {
                if self.sight.has(cell)
                    && self.bounds.contains(i32::from(cell))
                    && !self.cells[usize::from(cell)].is_mapped(player)
                {
                    self.map_cell(cell, player, true);
                }
            }
        }
        // Shots give their shooters away to the other side nearby.
        let frame = self.frame;
        self.flashes.retain(|f| f.until > frame);
        let flashes = std::mem::take(&mut self.flashes);
        self.glimpsed.clear();
        self.foe_glimpsed.clear();
        for flash in &flashes {
            if !self.exists(flash.object) {
                continue;
            }
            let at = self.center_coord_of(flash.object);
            let players = self.owner_of(flash.object) == Some(player);
            let near = if players { &foes } else { &lookers }
                .iter()
                .any(|&o| crate::coord::distance(self.center_coord_of(o), at) <= FLASH_RANGE * 256);
            if near && players {
                self.foe_glimpsed.push(flash.object);
            } else if near && !self.in_plain_sight(flash.object) {
                self.glimpsed.push(flash.object);
            }
        }
        self.flashes = flashes;
        // Enemy buildings in sight are remembered.
        let seen: Vec<usize> = self
            .buildings
            .iter()
            .filter(|(_, b)| !b.fog_seen && b.house != player)
            .map(|(i, _)| i)
            .filter(|&i| self.sees_object(ObjectRef::Building(i)))
            .collect();
        for i in seen {
            self.buildings[i].fog_seen = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use td_data::Theater;
    use td_formats::Profile;

    use super::*;
    use crate::command::Command;
    use crate::flare::{FLARE_HANG, FLARE_RISE};

    /// A GDI rifleman (soldier 0) and a Nod one (1) six cells east, and a
    /// Nod power plant (building 0) twelve cells east; GDI is the player.
    fn standoff(fog: bool) -> World {
        explored(
            fog,
            b"[Basic]\r\nPlayer=GoodGuy\r\n[INFANTRY]\r\n\
              0=GoodGuy,E1,256,1300,0,Guard,0,None\r\n\
              1=BadGuy,E1,256,1306,0,Guard,0,None\r\n\
              [STRUCTURES]\r\n0=BadGuy,NUKE,256,1312,0,None\r\n",
        )
    }

    /// The scenario, with the whole map mapped, as if explored: only the
    /// fog hides anything.
    fn explored(fog: bool, ini: &[u8]) -> World {
        let ini = Profile::new(ini);
        let mut world = World::for_scenario("SCG05EA", &ini, Theater::Temperate);
        world.rules.fog = fog;
        crate::infantry::read_ini(&ini, &mut world);
        crate::building::read_ini(&ini, &mut world);
        world.fill_in_data();
        for cell in &mut world.cells.iter_mut() {
            cell.mapped |= world.scenario.player.bit();
            cell.visible |= world.scenario.player.bit();
        }
        world
    }

    #[test]
    fn without_fog_nothing_changes() {
        let mut world = standoff(false);
        world.tick(&[]);
        assert!(world.sees(1306) && world.sees_object(ObjectRef::Infantry(1)));
        assert!(world.sight.0.is_empty(), "no sight is worked out");
    }

    #[test]
    fn the_fog_hides_what_the_player_cant_see() {
        let mut world = standoff(true);
        world.tick(&[]);
        // A rifleman sees as far as his rifle reaches: 2 cells.
        assert!(world.sees(1302) && !world.sees(1303));
        assert!(world.sees_object(ObjectRef::Infantry(0)));
        assert!(!world.sees_object(ObjectRef::Infantry(1)));
        assert!(!world.player_knows(ObjectRef::Building(0)));
        // Nor can he click on it.
        assert_eq!(world.close_object(crate::coord::cell_coord(1306)), None);
    }

    #[test]
    fn a_building_once_seen_is_remembered() {
        let mut world = explored(
            true,
            b"[Basic]\r\nPlayer=GoodGuy\r\n[INFANTRY]\r\n\
              0=GoodGuy,E1,256,1300,0,Guard,0,None\r\n\
              [STRUCTURES]\r\n0=BadGuy,NUKE,256,1312,0,None\r\n",
        );
        world.tick(&[]);
        // Walk up to the power plant and back.
        world.tick(&[Command::Select(ObjectRef::Infantry(0)), Command::Move(1310)]);
        let mut seen = false;
        for _ in 0..600 {
            world.tick(&[]);
            seen |= world.building_in_sight(0);
            if seen {
                break;
            }
        }
        assert!(seen, "the soldier got the plant in sight");
        assert!(world.buildings[0].fog_seen);
        world.tick(&[Command::Move(1300)]);
        for _ in 0..600 {
            world.tick(&[]);
        }
        assert!(!world.building_in_sight(0));
        assert!(world.player_knows(ObjectRef::Building(0)));
    }

    #[test]
    fn at_night_a_flare_shows_what_daylight_would() {
        // A Humvee sees 4 cells by day; a Nod soldier 3 cells off, and
        // another 6 cells off, both under the flare.
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n\
              0=GoodGuy,JEEP,256,1300,0,Guard,None\r\n\
              [INFANTRY]\r\n0=BadGuy,E1,256,1303,0,Guard,0,None\r\n\
              1=BadGuy,E1,256,1306,0,Guard,0,None\r\n",
        );
        let mut world = World::for_scenario("SCG05EA", &ini, Theater::Temperate);
        world.rules.night = true;
        crate::unit::read_ini(&ini, &mut world);
        crate::infantry::read_ini(&ini, &mut world);
        world.fill_in_data();
        assert_eq!(world.fog_sight(ObjectRef::Unit(0)), (2, 4));
        world.tick(&[Command::Select(ObjectRef::Unit(0))]);
        assert!(!world.sees_object(ObjectRef::Infantry(0)), "in the dark");
        world.tick(&[Command::Flare(1305)]);
        for _ in 0..FLARE_RISE + 2 {
            world.tick(&[]);
        }
        assert!(world.sees_object(ObjectRef::Infantry(0)), "lit up");
        assert!(!world.sees_object(ObjectRef::Infantry(1)), "lit, too far");
        assert!(world.cells[1303].is_mapped(world.scenario.player));
        for _ in 0..FLARE_HANG {
            world.tick(&[]);
        }
        assert!(world.flares.is_empty());
        // (The Humvee has shot the first soldier meanwhile.)
        assert!(!world.sees(1303), "dark again");
    }

    #[test]
    fn night_vision_sees_further_than_the_naked_eye() {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n\
              0=GoodGuy,MTNK,256,1300,0,Guard,None\r\n",
        );
        let mut world = World::for_scenario("SCG05EA", &ini, Theater::Temperate);
        crate::unit::read_ini(&ini, &mut world);
        world.fill_in_data();
        let tank = ObjectRef::Unit(0);
        world.rules.fog = true;
        assert_eq!(world.fog_sight(tank), (5, 5));
        world.rules.night = true;
        assert_eq!(world.fog_sight(tank), (3, 5));
        world.rules.night = false;
        world.rules.night_vision = true;
        assert_eq!(world.fog_sight(tank), (4, 5));
    }

    #[test]
    fn what_glows_shows_through_the_fog() {
        let mut world = turret_at_night();
        world.refresh_sight();
        let turret = ObjectRef::Building(0);
        assert!(!world.sees_object(turret), "out of sight in the dark");
        let blast_at = |world: &mut World, at| {
            let anim = world
                .create_anim(crate::anim::ANIM_ART_EXP1, at, 0, 1)
                .expect("room for an explosion");
            world.in_plain_sight(ObjectRef::Anim(anim))
        };
        let at = world.center_coord_of(turret);
        assert!(blast_at(&mut world, at), "on mapped ground, in the dark");
        let far = crate::coord::cell_coord(2000);
        assert!(!blast_at(&mut world, far), "not on unmapped ground");
    }

    #[test]
    fn a_lost_target_draws_three_shots_where_it_was() {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n\
              0=GoodGuy,MTNK,256,1300,0,Guard,None\r\n\
              1=BadGuy,LTNK,256,1305,0,Guard,None\r\n",
        );
        let mut world = World::for_scenario("SCG05EA", &ini, Theater::Temperate);
        crate::unit::read_ini(&ini, &mut world);
        world.fill_in_data();
        let (tank, enemy) = (ObjectRef::Unit(0), ObjectRef::Unit(1));
        world.assign_target(tank, Some(Target::Object(enemy)));
        world.blind_fire_ai();
        assert!(world.blind.is_empty(), "nothing without fog");
        world.rules.night = true;
        world.refresh_sight();
        assert!(!world.sees_object(enemy));
        world.blind_fire_ai();
        let cell = Target::Cell(1305);
        assert_eq!(world.tar_com_of(tank), Some(cell));
        for _ in 0..BLIND_SHOTS {
            assert!(world.blind_shot(tank, cell), "a shot that strays");
        }
        world.blind_fire_ai();
        assert_eq!(world.tar_com_of(tank), None, "done");
        assert!(world.blind.is_empty());
        assert!(!world.blind_shot(tank, cell), "the ground, now");
    }

    /// A GDI tank at night, and a Nod gun turret 4 cells east: beyond the
    /// tank's 3 cells of night sight, within the turret's reach.
    fn turret_at_night() -> World {
        let ini = Profile::new(
            b"[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n\
              0=GoodGuy,MTNK,256,1300,0,Guard,None\r\n\
              [STRUCTURES]\r\n0=BadGuy,GUN,256,1304,0,None\r\n",
        );
        let mut world = World::for_scenario("SCG05EA", &ini, Theater::Temperate);
        world.rules.night = true;
        crate::unit::read_ini(&ini, &mut world);
        crate::building::read_ini(&ini, &mut world);
        world.fill_in_data();
        world
    }

    #[test]
    fn a_shot_gives_the_shooter_away() {
        let mut world = turret_at_night();
        let (tank, turret) = (ObjectRef::Unit(0), ObjectRef::Building(0));
        world.tick(&[]);
        assert!(!world.sees_object(turret), "hidden in the dark");
        assert!(!world.fog_allows(tank, turret));
        let mut shot = None;
        for tick in 0..60 {
            world.tick(&[]);
            if !world.flashes.is_empty() {
                shot = Some(tick);
                break;
            }
        }
        assert!(shot.is_some(), "the turret fires");
        assert!(world.sees_object(turret) && !world.in_plain_sight(turret));
        assert!(world.fog_allows(tank, turret), "the tank may fire back");
        assert!(world.fog_spoils_aim(tank, Target::Object(turret)));
        assert!(world.buildings[0].fog_seen);
        // Once the flash is past, the turret is remembered: still a target,
        // and still a blind shot.
        world.flashes.clear();
        world.tick(&[]);
        assert!(!world.sees_object(turret));
        assert!(world.player_knows(turret) && world.fog_allows(tank, turret));
        assert!(world.fog_spoils_aim(tank, Target::Object(turret)));
    }

    #[test]
    fn without_fog_shots_give_nothing_away() {
        let mut world = turret_at_night();
        world.rules = Rules::default();
        for _ in 0..60 {
            world.tick(&[]);
        }
        assert!(world.flashes.is_empty() && world.glimpsed.is_empty());
        let (tank, turret) = (ObjectRef::Unit(0), ObjectRef::Building(0));
        assert!(!world.fog_spoils_aim(tank, Target::Object(turret)));
    }

    /// GDI's Abrams and, nine cells east of it, Nod's light tank, at night
    /// with long sight; the Abrams looks east. No flare.
    fn tanks_at_night() -> World {
        let ini = b"[Basic]\r\nPlayer=GoodGuy\r\n[UNITS]\r\n\
              0=GoodGuy,ABRAMS,256,1300,64,Sleep,None\r\n\
              1=BadGuy,LTNK,256,1309,192,Sleep,None\r\n";
        let mut world = explored(false, ini);
        crate::unit::read_ini(&Profile::new(ini), &mut world);
        world.set_rules(Rules {
            night: true,
            long_sight: true,
            ..Rules::default()
        });
        world.refresh_sight();
        world
    }

    #[test]
    fn long_sight_is_three_times_the_originals_or_past_the_weapons_reach() {
        let mut world = standoff(true);
        let rifleman = ObjectRef::Infantry(0);
        assert_eq!(world.fog_sight(rifleman), (2, 2));
        world.rules.long_sight = true;
        assert_eq!(world.fog_sight(rifleman), (6, 6));
        assert_eq!(world.mapping_sight(rifleman, 1), 6);
        world.rules.night = true;
        assert_eq!(world.fog_sight(rifleman), (3, 6));
    }

    #[test]
    fn a_thermal_sight_looks_where_the_turret_points() {
        let mut world = tanks_at_night();
        let (abrams, light) = (ObjectRef::Unit(0), ObjectRef::Unit(1));
        assert_eq!(world.fog_sight(abrams), (5, 10));
        assert!(world.in_plain_sight(light), "it's in the beam");
        assert!(world.thermal.has(1309) && !world.thermal.has(1303));
        assert!(world.sees(1300 + 14) && !world.sees(1300 + 15));
        // The beam is some five cells wide at its end, no more.
        assert!(world.sees(1300 + 13 + 2 * 64) && !world.sees(1300 + 13 + 4 * 64));
        assert_eq!(
            world.scan(ObjectRef::Unit(0)),
            Some(63),
            "it stays on the tank"
        );
        // Turned away, it sees no further than the rest by night.
        world.units[0].turret_facing = crate::dir::Facing::new(0);
        world.refresh_sight();
        assert!(!world.in_plain_sight(light));
        assert!(world.sees(1300 - 10 * 64));
        // With no one in sight it sweeps, 45 degrees to each side.
        let turns: Vec<i32> = (0..256)
            .map(|frame| {
                world.frame = frame;
                i32::from(world.scan(ObjectRef::Unit(0)).unwrap())
            })
            .collect();
        assert_eq!(turns.iter().min(), Some(&32));
        assert_eq!(turns.iter().max(), Some(&96));
        assert!(turns.windows(2).all(|t| (t[0] - t[1]).abs() <= 1));
        // By day without fog there's nothing for it to do.
        world.set_rules(Rules {
            long_sight: true,
            ..Rules::default()
        });
        assert_eq!(world.scan(ObjectRef::Unit(0)), None);
    }

    #[test]
    fn with_long_sight_the_computer_is_in_the_dark_too() {
        let mut world = tanks_at_night();
        let (abrams, light) = (ObjectRef::Unit(0), ObjectRef::Unit(1));
        assert!(!world.foe_knows(abrams) && !world.fog_allows(light, abrams));
        assert_eq!(world.range_in_the_dark(light, 8 * 256), 5 * 256);
        // A shot gives the Abrams away, for a while.
        world.note_flash(abrams);
        world.refresh_sight();
        assert!(world.fog_allows(light, abrams));
        world.frame += FLASH_TICKS;
        world.refresh_sight();
        assert!(!world.fog_allows(light, abrams));
        // Without long sight, it sees everything, as ever.
        world.set_rules(Rules {
            night: true,
            ..Rules::default()
        });
        world.refresh_sight();
        assert!(world.fog_allows(light, abrams));
        assert_eq!(world.range_in_the_dark(light, 8 * 256), 8 * 256);
    }

    #[test]
    fn a_map_can_have_its_own_rules() {
        let ini = Profile::new(b"[Rustydawn]\r\nRules=Night, new-units sideways\r\n");
        let mut world = World::for_scenario("NIGHT", &ini, Theater::Temperate);
        assert!(world.rules.night && world.rules.new_units && !world.rules.fog);
        // Whatever is chosen, and shown apart from it.
        let mut chosen = Rules {
            suppression: true,
            ..Rules::default()
        };
        world.set_rules(chosen);
        assert!(world.rules.night && world.rules.suppression);
        let map = world.scenario.rules;
        assert_eq!(world.rules.chosen_of(map, chosen), chosen);
        chosen.night = true;
        assert_eq!(world.rules.chosen_of(map, chosen), chosen);
        // EA's maps have none.
        let world = World::for_scenario("SCG01EA", &Profile::new(b""), Theater::Temperate);
        assert_eq!(world.rules, Rules::default());
    }
}
