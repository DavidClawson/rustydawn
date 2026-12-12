//! Which shapes an object draws, with which frame, where and in which colours.
//! This is the frame-choosing logic of the original's `Draw_It` functions,
//! separated from the drawing itself (which lives with the renderer).
//!
//! Objects are shown as they are when a scenario finishes loading, before any game
//! logic has run: animations are on their first frame, nothing is moving, firing,
//! harvesting or recoiling, and doors are shut.

use td_data::{
    BSTATE_ACTIVE, BSTATE_AUX1, BSTATE_AUX2, BSTATE_CONSTRUCTION, BSTATE_IDLE, DO_STAND_GUARD,
    DO_STAND_READY, DO_WALK,
};

use crate::aircraft::{Aircraft, FLIGHT_LEVEL};
use crate::building::Building;
use crate::bullet::Bullet;
use crate::coord::{Coordinate, coord_x, coord_y, lepton_to_pixel, move_point};
use crate::dir::{BODY_SHAPE, Dir, HUMAN_SHAPE, dir_facing, facing_to_32};
use crate::fixed::cardinal_to_fixed;
use crate::house::Remap;
use crate::infantry::Infantry;
use crate::unit::Unit;
use crate::world::World;

/// A shape file an object draws from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Art {
    /// `NAME.SHP`, or `NAME.<theater suffix>` for theater-specific buildings.
    Building(i8),
    /// `NAME.SHP`
    Unit(i8),
    /// `NAME.SHP`
    Infantry(i8),
    /// `WAKE.SHP`: the gunboat's wake.
    Wake,
    /// `WEAP2.SHP`: the weapons factory's door, drawn over the building.
    WarFactoryDoor,
    /// `NAMEMAKE.SHP`: a building going up.
    BuildUp(i8),
    /// `NAME.SHP` of an animation type.
    Anim(i8),
    /// `NAME.SHP` of an aircraft type.
    Aircraft(i8),
    /// `RROTOR.SHP` and `LROTOR.SHP`: a helicopter's rotors (the transport
    /// has both, the others only the right one).
    RightRotor,
    LeftRotor,
    /// The shape of a projectile type (its `ini_name`).
    Bullet(u8),
    /// `SELECT.SHP`: the selection boxes, and the repair wrench.
    Select,
    /// `PIPS.SHP`: the pips under a selected transport, harvester or
    /// aircraft.
    Pips,
}

/// The wrench in `SELECT.SHP` (C++ `SELECT_WRENCH`).
pub const SELECT_WRENCH: u16 = 2;

/// One shape draw, centred on (`x`, `y`) in map pixels (SHAPE_CENTER).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sprite {
    pub art: Art,
    pub frame: u16,
    pub x: i32,
    pub y: i32,
    /// The house colours (SHAPE_FADING), if any.
    pub remap: Option<&'static Remap>,
    pub ghost: Ghost,
}

/// How a shape's pixels treat what is already drawn beneath them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ghost {
    /// Drawn over it.
    None,
    /// The shape's shadow colour darkens it; other colours are drawn
    /// (SHAPE_GHOST with the UnitShadow table).
    Shadow,
    /// Every pixel of the shape darkens it: the shadow of something in the
    /// air (SHAPE_FADING with SHAPE_PREDATOR, which the original draws as
    /// SHAPE_GHOST with its SpecialGhost table).
    Shade,
}

/// The map pixel a coordinate falls on.
///
/// port: DISPLAY.CPP DisplayClass::Coord_To_Pixel (with the view at the map's
/// origin)
pub fn coord_pixel(coord: Coordinate) -> (i32, i32) {
    (
        lepton_to_pixel(i32::from(coord_x(coord))),
        lepton_to_pixel(i32::from(coord_y(coord))),
    )
}

fn techno(art: Art, frame: u16, (x, y): (i32, i32), remap: &'static Remap) -> Sprite {
    Sprite {
        art,
        frame,
        x,
        y,
        remap: Some(remap),
        ghost: Ghost::Shadow,
    }
}

fn health_ratio(max: u16, strength: i16) -> u32 {
    cardinal_to_fixed(u32::from(max), i32::from(strength) as u32)
}

/// A building's frame. `frame_count` is the number of frames in its shape file,
/// which the damage frames are counted back from; `silo_level` how full its
/// house's silos look (see [`World::silo_level`]).
///
/// port: BUILDING.CPP BuildingClass::Draw_It (not under construction)
pub fn building_frame(b: &Building, frame_count: u16, silo_level: u16) -> u16 {
    let class = b.class();
    let damaged = b.health_ratio() < 0x0080;
    // Fetch_Stage, but the obelisk shows its charge.
    let mut shapenum = i32::from(b.stage.stage);
    if class.name == "OBLI" {
        shapenum = if b.is_charged {
            3
        } else if b.is_charging {
            i32::from(b.stage.stage)
        } else {
            0
        };
    }
    if class.is_turret_equipped {
        shapenum = i32::from(BODY_SHAPE[facing_to_32(b.facing.current)]);
        if class.name == "SAM" {
            // Up, the launcher points the way it faces; otherwise (rising,
            // lowering or underground) the frame is the animation stage.
            // SAM_READY to SAM_LOCKING.
            if (2..=6).contains(&b.missions.status) {
                shapenum += 16;
            } else {
                shapenum = i32::from(b.stage.stage);
            }
        }
        if damaged {
            shapenum += 64;
        }
    } else if b.strength <= 1 {
        shapenum = i32::from(frame_count) - 1;
    } else if class.name == "WEAP" {
        shapenum = i32::from(damaged);
    } else if class.name == "SILO" {
        // The fill level shows the house's Tiberium against its storage.
        shapenum += i32::from(silo_level);
        if damaged {
            shapenum += 5;
        }
    } else if damaged {
        if !class.is_simple_damage {
            let end = |s: usize| class.anims[s].start as i32 + class.anims[s].count as i32;
            let largest = [BSTATE_IDLE, BSTATE_ACTIVE, BSTATE_AUX1, BSTATE_AUX2]
                .into_iter()
                .map(end)
                .max()
                .unwrap_or_default();
            shapenum += largest;
        } else {
            shapenum = i32::from(frame_count) - 2;
        }
    }
    shapenum.max(0) as u16
}

/// An animation's frame, centred on its position, which for smoke or fire
/// stuck to something goes along with that. None for one that's about to go
/// and may have lost what it was stuck to.
///
/// Not ported yet: the translucent and white-translucent drawing some types use
/// (the move flash is one), and the Remaster's high-resolution stand-ins.
///
/// port: ANIM.CPP AnimClass::Draw_It
pub fn anim_sprite(world: &World, id: usize) -> Option<Sprite> {
    let a = &world.anims[id];
    if a.attached.is_some() && a.is_to_delete {
        return None;
    }
    let (x, y) = coord_pixel(world.anim_center_coord(id));
    Some(Sprite {
        art: Art::Anim(a.atype),
        frame: a.shape(),
        x,
        y,
        remap: None,
        ghost: Ghost::None,
    })
}

/// An aircraft's shapes: its shadow on the ground, its body lifted by its
/// altitude (a hovering helicopter bobbing), then its rotors, blurred to a
/// shade in flight. `frame` is the game's frame count, which stands in for
/// the original's count of times the aircraft was drawn.
///
/// port: AIRCRAFT.CPP AircraftClass::Draw_It (not WINDOW_VIRTUAL, which
/// draws the shadow after the body)
pub fn aircraft_sprites(a: &Aircraft, frame: u32) -> Vec<Sprite> {
    let class = a.class();
    let art = Art::Aircraft(class.id);
    let (x, y) = coord_pixel(a.coord);
    let mut shapenum = BODY_SHAPE[facing_to_32(a.body_facing.current)];
    // AIRCRAFT_ORCA at MPH_MEDIUM_FAST or more leans forward.
    if class.name == "ORCA" && a.speed_add >= 30 {
        shapenum += 32;
    }
    if !a.door.is_closed() {
        shapenum = 32 + a.door.stage();
    }
    let mut jitter = 0;
    if a.altitude == FLIGHT_LEVEL && !class.is_fixed_wing {
        const JITTER: [i32; 16] = [0, 0, 0, 0, 1, 1, 1, 0, 0, 0, 0, 0, -1, -1, -1, 0];
        jitter = JITTER[(frame % 16) as usize];
    }
    let mut out = vec![Sprite {
        art,
        frame: shapenum,
        x: x + 1,
        y: y + 2,
        remap: None,
        ghost: Ghost::Shade,
    }];
    let y = y - a.altitude;
    out.push(techno(art, shapenum, (x, y + jitter), a.house.remap(true)));
    if class.is_rotor_equipped {
        let stage = a.stage.stage;
        let (frame, ghost) = if a.altitude == 0 {
            (stage % 8 + 4, Ghost::Shadow)
        } else {
            (stage % 4, Ghost::Shade)
        };
        let rotor = |art, x: i32, y: i32| Sprite {
            art,
            frame,
            x,
            y: y - 2,
            remap: None,
            ghost,
        };
        if class.name == "TRAN" {
            // The rotors sit fore and aft, further apart seen side on.
            const STRETCH: [u16; 8] = [8, 9, 10, 9, 8, 9, 10, 9];
            let dir = a.body_facing.current;
            let stretch = STRETCH[usize::from(dir_facing(dir))];
            let (x1, y1) = move_point(x as i16, y as i16, dir, stretch);
            out.push(rotor(Art::RightRotor, x1.into(), y1.into()));
            let (x2, y2) = move_point(x1, y1, dir.wrapping_add(128), stretch * 2);
            out.push(rotor(Art::LeftRotor, x2.into(), y2.into()));
        } else {
            out.push(rotor(Art::RightRotor, x, y));
        }
    }
    out
}

/// A projectile's shape, pointing its way (unless its art has one look)
/// and animated for napalm and grenades, with its shadow beneath it when
/// it flies high. Invisible ones (bullets, flames, lasers) draw nothing.
///
/// port: BULLET.CPP BulletClass::Draw_It
pub fn bullet_sprites(b: &Bullet, frame: u32) -> Vec<Sprite> {
    let class = b.class();
    if class.is_invisible {
        return Vec::new();
    }
    let art = Art::Bullet(b.btype);
    let mut shapenum = 0;
    if !class.is_faceless {
        shapenum = BODY_SHAPE[facing_to_32(b.facing.current)];
    }
    match class.name {
        "NAPALM" => shapenum += (frame % 6) as u16,
        "GRENADE" => shapenum += (frame % 8) as u16,
        _ => {}
    }
    let (x, mut y) = coord_pixel(b.coord);
    let mut out = Vec::new();
    if b.altitude != 0 {
        out.push(Sprite {
            art,
            frame: shapenum,
            x,
            y,
            remap: None,
            ghost: Ghost::Shade,
        });
        y -= lepton_to_pixel(b.altitude);
    }
    out.push(Sprite {
        art,
        frame: shapenum,
        x,
        y,
        remap: None,
        ghost: if class.is_translucent {
            Ghost::Shadow
        } else {
            Ghost::None
        },
    });
    out
}

impl World {
    /// How full the house's Tiberium silos look: 0 to 4, its Tiberium
    /// against its storage.
    ///
    /// port: BUILDING.CPP BuildingClass::Draw_It (STRUCT_STORAGE)
    pub fn silo_level(&self, house: crate::house::House) -> u16 {
        let h = house as usize;
        let capacity = self.capacity[h];
        let level = if capacity != 0 {
            self.tiberium[h] * 5 / capacity
        } else {
            0
        };
        level.clamp(0, 4) as u16
    }
}

/// A building's shapes: the building, then (weapons factory only) its
/// door, then the wrench, blinking while it is repaired. A building going
/// up is drawn from its going-up shape (`buildup`, its animation), at its
/// animation stage, and without the door; a building being sold plays it
/// backwards.
///
/// port: BUILDING.CPP BuildingClass::Draw_It, BuildingClass::Remap_Table
pub fn building_sprites(
    b: &Building,
    frame_count: u16,
    silo_level: u16,
    buildup: td_data::BuildingAnim,
) -> Vec<Sprite> {
    let class = b.class();
    let at = coord_pixel(b.center_coord());
    let remap = b.house.remap(false);
    if b.bstate == Some(BSTATE_CONSTRUCTION) {
        let mut frame = i32::from(b.stage.stage);
        if b.missions.current == Some(crate::mission::Mission::Deconstruction) {
            frame = i32::from(buildup.start) + i32::from(buildup.count) - 1 - frame;
        }
        return vec![techno(Art::BuildUp(class.id), frame as u16, at, remap)];
    }
    let mut out = vec![techno(
        Art::Building(class.id),
        building_frame(b, frame_count, silo_level),
        at,
        remap,
    )];
    if class.name == "WEAP" && b.strength > 1 {
        let damaged = if b.health_ratio() < 0x0080 { 10 } else { 0 };
        let door = b.door.stage() + damaged;
        out.push(techno(Art::WarFactoryDoor, door, at, remap));
    }
    if b.is_repairing && b.is_wrench_visible {
        out.push(Sprite {
            art: Art::Select,
            frame: SELECT_WRENCH,
            x: at.0,
            y: at.1,
            remap: None,
            ghost: Ghost::None,
        });
    }
    out
}

/// port: UNIT.CPP Turret_Adjust
const TURRET_ADJUST: [(i8, i8); 32] = [
    (1, 2),
    (-1, 1),
    (-2, 0),
    (-3, 0),
    (-3, 1),
    (-4, -1),
    (-4, -1),
    (-5, -2),
    (-5, -3),
    (-5, -3),
    (-3, -3),
    (-3, -4),
    (-3, -4),
    (-3, -5),
    (-2, -5),
    (-1, -5),
    (0, -5),
    (1, -6),
    (2, -5),
    (3, -5),
    (4, -5),
    (6, -4),
    (6, -3),
    (6, -3),
    (6, -3),
    (5, -1),
    (5, -1),
    (4, 0),
    (3, 0),
    (2, 0),
    (2, 1),
    (1, 2),
];

/// Where a missile launcher's turret sits on its hull.
///
/// port: UNIT.CPP Turret_Adjust
pub fn turret_adjust(dir: Dir) -> (i32, i32) {
    let (x, y) = TURRET_ADJUST[facing_to_32(dir)];
    (i32::from(x), i32::from(y))
}

/// A vehicle's shapes: the gunboat's wake, the body, a radar dish, then the
/// turret. A cloaked unit draws the same shapes, faded or not at all; the
/// Remastered renderer (`WINDOW_VIRTUAL`) draws even a hidden one, shadowy.
///
/// port: UNIT.CPP UnitClass::Draw_It, UnitClass::Remap_Table, TECHNO.CPP
/// TechnoClass::Visual_Character
pub fn unit_sprites(u: &Unit) -> Vec<Sprite> {
    let class = u.class();
    let (x, y) = coord_pixel(u.coord);
    // The MCV and harvester use building colours: Nod's are red, not blue-grey.
    let remap = u.house.remap(!matches!(class.name, "MCV" | "HARV"));
    let health = health_ratio(class.strength, u.strength);
    let mut facing = facing_to_32(u.facing.current);
    let tfacing = facing_to_32(u.turret_facing.current);
    let mut out = Vec::new();

    if class.is_piece_of_eight {
        facing = usize::from(dir_facing(u.facing.current));
    }
    // The gunboat's art comes in a west-going and an east-going set, picked by
    // its heading; the frame within the set follows the turret.
    let (mut shapenum, wake_start, wake_x) = match dir_facing(u.facing.current) {
        1..=3 => (BODY_SHAPE[tfacing] + 96, 0, x),
        _ => (BODY_SHAPE[tfacing], 6, x + 4),
    };
    if class.is_chunky {
        if class.name == "BOAT" {
            out.push(Sprite {
                art: Art::Wake,
                frame: wake_start,
                x: wake_x - 1,
                y: y + 3,
                remap: None,
                ghost: Ghost::None,
            });
            if health < 0x0080 {
                shapenum += 32;
            }
            if health < 0x0040 {
                shapenum += 32;
            }
        } else {
            // The hovercraft's art always runs north-south.
            shapenum = 0;
        }
    } else if u.is_harvesting
        && !u.facing.is_rotating()
        && u.nav_com.is_none()
        && !u.foot.is_driving
    {
        // The harvester's scoop, in one of eight directions.
        const HSTAGE: [u16; 6] = [0, 1, 2, 3, 2, 1];
        shapenum = 32 + ((BODY_SHAPE[facing] + 2) / 4) * 4 + HSTAGE[usize::from(u.stage.stage) % 6];
    } else {
        shapenum = BODY_SHAPE[facing];
        if class.is_animating {
            shapenum = 0;
        }
        if class.is_piece_of_eight {
            shapenum = 0;
            if facing != 0 {
                shapenum = BODY_SHAPE[24 + facing];
            }
        } else if !u.door.is_closed() && matches!(u.facing.current, 32 | 224) {
            // The APC's door can only be drawn opening facing north-east or
            // north-west.
            shapenum = if u.facing.current == 32 { 32 } else { 35 };
            // The new trucks' turrets come before their doors.
            if class.is_mrap() {
                shapenum += 32;
            }
            shapenum += u.door.stage();
        }
    }
    out.push(techno(Art::Unit(class.id), shapenum, (x, y), remap));

    if class.is_radar_equipped {
        out.push(techno(Art::Unit(class.id), 32, (x, y - 5), remap));
    }
    if !class.is_chunky && class.is_turret_equipped {
        let mut shapenum = BODY_SHAPE[tfacing] + 32;
        // UNIT_MSAM, whose scenario name is MLRS (the names are swapped).
        if class.name == "MLRS" {
            match u.arms.ammo {
                0 => shapenum += 64,
                1 => shapenum += 32,
                _ => {}
            }
        }
        let (mut x1, mut y1) = (x, y);
        if matches!(class.name, "MSAM" | "MLRS") {
            let (dx, dy) = turret_adjust(u.facing.current);
            x1 += dx;
            y1 += dy;
        }
        if matches!(class.name, "JEEP" | "BGGY") {
            y1 -= 4;
        }
        out.push(techno(Art::Unit(class.id), shapenum, (x1, y1), remap));
    }
    out
}

/// A soldier's shape at `frame`: its animation's frame for its facing, drawn 2
/// pixels left of and 4 below its spot. As in the Remaster, a soldier who
/// stopped walking within the last two frames but still has a path is drawn
/// walking, so it doesn't flicker between steps.
///
/// Not ported yet: the boxing frames.
///
/// port: INFANTRY.CPP InfantryClass::Draw_It (WINDOW_VIRTUAL)
pub fn infantry_sprite(i: &Infantry, frame: u32) -> Sprite {
    let class = i.class();
    let (x, y) = coord_pixel(i.coord);
    let facenum = HUMAN_SHAPE[facing_to_32(i.facing)];
    let mut doit = i.doing.unwrap_or(DO_STAND_READY);
    if doit == DO_STAND_READY
        && i.stop_driver_frame != -1
        && frame as i32 - i.stop_driver_frame <= 2
        && i.foot.path[0] != crate::path::END
    {
        doit = DO_WALK;
    }
    let mut stage = i32::from(i.stage.stage);
    // Not in the original: a drone team throwing its drone up, or flying it.
    if let Some((does, step)) = i.pilot.pose(frame)
        && matches!(doit, DO_STAND_READY | DO_STAND_GUARD)
    {
        (doit, stage) = (does, step);
    }
    let control = class.do_controls[doit];
    let mut shapenum = stage % i32::from(control.count.max(1));
    if control.jump != 0 {
        shapenum += i32::from(facenum) * i32::from(control.jump);
    }
    shapenum += i32::from(control.frame);
    techno(
        Art::Infantry(class.id),
        shapenum.max(0) as u16,
        (x - 2, y + 4),
        i.house.remap(true),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::house::House;
    use crate::infantry::STOPPING_COORD_ABS;
    use td_data::{BuildingType, InfantryType, UnitType};

    const NO_ANIM: td_data::BuildingAnim = td_data::BuildingAnim {
        start: 0,
        count: 0,
        rate: 0,
    };

    /// A building that has just begun its idle animation.
    fn idle_stage(class: &BuildingType) -> crate::stage::Stage {
        let mut stage = crate::stage::Stage::default();
        stage.stage = class.anims[BSTATE_IDLE].start as u16;
        stage
    }

    fn building(name: &str, facing: Dir, ratio: u32) -> Building {
        let class = BuildingType::from_name(name).unwrap();
        let mut b = Building::new(class, House::Bad, 0x0A00_0A00, facing, 0);
        b.bstate = Some(BSTATE_IDLE);
        b.stage = idle_stage(class);
        b.strength = crate::fixed::fixed_to_cardinal(u32::from(class.max_strength), ratio) as i16;
        b
    }

    fn unit(name: &str, facing: Dir, turret: Dir) -> Unit {
        let class = UnitType::from_name(name).unwrap();
        let mut u = Unit::new(class, House::Bad, 0x0A80_0A80, facing, 0);
        u.turret_facing = crate::dir::Facing::new(turret);
        u
    }

    #[test]
    fn buildings_draw_centred_in_red_for_nod() {
        let b = building("HAND", 0, 256);
        let s = building_sprites(&b, 10, 0, b.class().anims[0]);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].frame, 0);
        assert_eq!(s[0].remap.unwrap().name, "red");
        assert_eq!((s[0].x, s[0].y), coord_pixel(b.center_coord()));
    }

    #[test]
    fn damage_frames() {
        // Simple damage: the second-to-last frame.
        let class = BuildingType::from_name("HQ").unwrap();
        let b = building("HQ", 0, 100);
        let expected = if class.is_simple_damage {
            8
        } else {
            let a = class.anims[BSTATE_IDLE];
            (a.start + a.count) as u16
        };
        assert_eq!(building_frame(&b, 10, 0), expected);
        // Turrets add 64 when damaged; the facing picks the frame.
        assert_eq!(building_frame(&building("GUN", 64, 256), 128, 0), 24);
        assert_eq!(building_frame(&building("GUN", 64, 100), 128, 0), 88);
        // The SAM site starts underground.
        assert_eq!(building_frame(&building("SAM", 64, 256), 128, 0), 0);
        // One hit point left: the last frame.
        let mut b = building("NUKE", 0, 256);
        b.strength = 1;
        assert_eq!(building_frame(&b, 7, 0), 6);
    }

    #[test]
    fn weapons_factory_draws_its_door() {
        let s = building_sprites(&building("WEAP", 0, 256), 4, 0, NO_ANIM);
        assert_eq!(s.len(), 2);
        assert_eq!(s[1].art, Art::WarFactoryDoor);
        assert_eq!(s[1].frame, 0);
        let s = building_sprites(&building("WEAP", 0, 100), 4, 0, NO_ANIM);
        assert_eq!((s[0].frame, s[1].frame), (1, 10));
    }

    #[test]
    fn a_building_sold_goes_up_backwards_and_one_repaired_shows_a_wrench() {
        // A going-up shape of 20 frames, at its fifth.
        let buildup = td_data::BuildingAnim {
            start: 0,
            count: 20,
            rate: 3,
        };
        let mut b = building("NUKE", 0, 256);
        b.bstate = Some(BSTATE_CONSTRUCTION);
        b.stage.stage = 4;
        let s = building_sprites(&b, 7, 0, buildup);
        assert_eq!((s[0].art, s[0].frame), (Art::BuildUp(b.btype), 4));
        b.missions.current = Some(crate::mission::Mission::Deconstruction);
        let s = building_sprites(&b, 7, 0, buildup);
        assert_eq!(s[0].frame, 15);

        let mut b = building("NUKE", 0, 100);
        b.is_repairing = true;
        assert_eq!(building_sprites(&b, 7, 0, buildup).len(), 1, "blinked off");
        b.is_wrench_visible = true;
        let s = building_sprites(&b, 7, 0, buildup);
        assert_eq!((s[1].art, s[1].frame), (Art::Select, SELECT_WRENCH));
        assert_eq!((s[1].x, s[1].y, s[1].remap), (s[0].x, s[0].y, None));
    }

    #[test]
    fn tanks_draw_body_then_turret_in_unit_colours() {
        let s = unit_sprites(&unit("MTNK", 64, 128));
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].frame, BODY_SHAPE[8]);
        assert_eq!(s[1].frame, BODY_SHAPE[16] + 32);
        assert_eq!(s[0].remap.unwrap().name, "ltblue");
        // Nod's harvester is red.
        assert_eq!(
            unit_sprites(&unit("HARV", 0, 0))[0].remap.unwrap().name,
            "red"
        );
    }

    #[test]
    fn jeeps_raise_their_gun_and_launchers_shift_theirs() {
        let s = unit_sprites(&unit("JEEP", 0, 0));
        assert_eq!(s[1].y, s[0].y - 4);
        let s = unit_sprites(&unit("MLRS", 0, 0));
        assert_eq!((s[1].x - s[0].x, s[1].y - s[0].y), (1, 2));
    }

    #[test]
    fn gunboat_draws_its_wake_first() {
        let mut u = unit("BOAT", crate::dir::DIR_W, 0);
        u.house = House::Good;
        let s = unit_sprites(&u);
        assert_eq!(s[0].art, Art::Wake);
        assert_eq!(s[0].frame, 6);
        assert_eq!((s[0].x, s[0].y), (s[1].x + 3, s[1].y + 3));
    }

    #[test]
    fn dinosaurs_have_eight_facings() {
        assert_eq!(unit_sprites(&unit("TREX", 0, 0))[0].frame, 0);
        // East: compass point 2, frame BODY_SHAPE[26] = 6.
        assert_eq!(unit_sprites(&unit("TREX", 64, 64))[0].frame, 6);
    }

    #[test]
    fn infantry_stand_ready_by_facing() {
        let class = InfantryType::from_name("E1").unwrap();
        let soldier = Infantry::new(class, House::Good, 0x0A80_0A80, 64, 0);
        let s = infantry_sprite(&soldier, 0);
        let c = class.do_controls[DO_STAND_READY];
        assert_eq!(
            i32::from(s.frame),
            i32::from(c.frame) + i32::from(HUMAN_SHAPE[8]) * i32::from(c.jump)
        );
        let (x, y) = coord_pixel(soldier.coord);
        assert_eq!((s.x, s.y), (x - 2, y + 4));
        let _ = STOPPING_COORD_ABS;
    }
}
