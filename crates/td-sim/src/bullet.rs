//! Projectiles: what weapons fire. A bullet is an object of its own. It is made
//! by the shooter's `Fire_At`, flies a little each tick (or not at all: rifle
//! bullets arrive the moment they are fired), and explodes on reaching its
//! target, when its fuse runs out, or on hitting something tall. The explosion
//! damages whatever is near and leaves an animation.
//!
//! Not ported yet: hitting aircraft in the air, and the nuke.
//!
//! port: BULLET.CPP BulletClass, FLY.CPP FlyClass, FUSE.CPP FuseClass

use td_data::{BULLETS, BulletType, OverlayType};

use crate::coord::{Coordinate, cell_coord, coord_cell, coord_move, direction, distance};
use crate::dir::{Dir, Facing};
use crate::fixed::fixed_to_cardinal;
use crate::layer::ObjectRef;
use crate::target::Target;
use crate::world::World;

/// C++ `GRAVITY`: how fast an arcing shell's climb slows, per tick.
const GRAVITY: i8 = 3;
/// Leptons per pixel step (C++ `PIXEL_LEPTON_W`).
const PIXEL_LEPTON_W: u32 = 10;
/// The puff of smoke a missile leaves behind (C++ `ANIM_SMOKE_PUFF`).
const ANIM_SMOKE_PUFF: i8 = 11;
/// BulletType numbers the original singles out. A bullet's own type (see
/// [`BulletType::type_`]) is what is compared, so the sniper's counts as an
/// ordinary bullet.
const BULLET_BULLET: u8 = 1;
const BULLET_TOW: u8 = 7;
const BULLET_GRENADE: u8 = 11;
/// C++ `WARHEAD_AP`.
const WARHEAD_AP: u8 = 2;

/// A projectile in flight.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Bullet {
    /// Its BulletType number: an index into [`BULLETS`].
    pub btype: u8,
    pub coord: Coordinate,
    /// Which way it flies (C++ `PrimaryFacing`).
    pub facing: Facing,
    /// Damage it carries (C++ `Strength`).
    pub strength: i16,
    /// What it is aimed at (C++ `TarCom`).
    pub tar_com: Option<Target>,
    /// Who fired it, to be blamed for the damage (C++ `Payback`).
    pub payback: Option<ObjectRef>,
    /// Lands off target (C++ `IsInaccurate`).
    pub is_inaccurate: bool,
    /// Not in the original: lands beside its target (see `guns`).
    #[serde(default)]
    pub is_wide: bool,
    /// Not in the original: a missile guided all the way to its target (see
    /// `rocket`).
    #[serde(default)]
    pub is_guided: bool,
    /// Puffs smoke every other tick (C++ `IsToAnimate`).
    pub is_to_animate: bool,
    /// Height above the ground, in leptons (C++ `Altitude`).
    pub altitude: i32,
    /// Climb per tick (C++ `Riser`, a signed char).
    pub riser: i8,
    /// Leptons it moves each tick (C++ FlyClass `SpeedAdd`).
    pub speed_add: u8,
    /// Leptons of movement not yet made (C++ FlyClass `SpeedAccum`).
    pub speed_accum: u32,
    /// Ticks of fuel left (C++ FuseClass `Timer`).
    pub fuse_timer: u8,
    /// Ticks before it can explode (C++ FuseClass `Arming`).
    pub fuse_arming: u8,
    /// Where it is going off (C++ FuseClass `HeadTo`).
    pub fuse_head_to: Coordinate,
    /// How close it got (C++ FuseClass `Proximity`, a short).
    pub fuse_proximity: i16,
}

/// The outcome of a tick's flight (C++ `ImpactType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Impact {
    None,
    Normal,
    Edge,
}

impl Bullet {
    /// A projectile of type `btype`, not yet placed.
    ///
    /// port: BULLET.CPP BulletClass::BulletClass
    pub fn new(btype: u8) -> Self {
        Self {
            btype,
            coord: 0,
            facing: Facing::new(0),
            // ObjectTypeClass's strength for projectiles is 0.
            strength: 0,
            tar_com: None,
            payback: None,
            is_inaccurate: false,
            is_wide: false,
            is_guided: false,
            is_to_animate: false,
            altitude: 0,
            riser: 0,
            speed_add: 0,
            speed_accum: 0,
            fuse_timer: 0,
            fuse_arming: 0,
            fuse_head_to: 0,
            fuse_proximity: 0,
        }
    }

    pub fn class(&self) -> &'static BulletType {
        &BULLETS[usize::from(self.btype)]
    }

    /// Moves along its facing at its speed. Returns whether it moved, or went
    /// off the map (when it stays put).
    ///
    /// port: FLY.CPP FlyClass::Physics
    fn physics(&mut self, coord: &mut Coordinate) -> Impact {
        if self.speed_add == 0 {
            return Impact::None;
        }
        let actual = u32::from(self.speed_add) + self.speed_accum;
        self.speed_accum = actual % PIXEL_LEPTON_W;
        let actual = actual - self.speed_accum;
        if actual / PIXEL_LEPTON_W == 0 {
            return Impact::None;
        }
        let newcoord = coord_move(*coord, self.facing.current, actual as u16);
        if newcoord == *coord {
            return Impact::None;
        }
        if newcoord & 0xC000_C000 != 0 {
            return Impact::Edge;
        }
        *coord = newcoord;
        Impact::Normal
    }

    /// Sets the fuse: it may go off after `arming` ticks, and must by
    /// `timeto` (but no sooner than it is armed).
    ///
    /// port: FUSE.CPP FuseClass::Arm_Fuse
    fn arm_fuse(&mut self, location: Coordinate, target: Coordinate, timeto: i32, arming: i32) {
        let timeto = timeto.max(arming);
        self.fuse_timer = timeto.min(0xFF) as u8;
        self.fuse_arming = arming.min(0xFF) as u8;
        self.fuse_head_to = target;
        self.fuse_proximity = distance(location, target) as i16;
    }

    /// Whether it goes off here: once armed, when the fuel runs out, when it
    /// is on its target, or when it is close and starting to fly away.
    ///
    /// port: FUSE.CPP FuseClass::Fuse_Checkup
    fn fuse_checkup(&mut self, newlocation: Coordinate) -> bool {
        self.fuse_timer = self.fuse_timer.saturating_sub(1);
        if self.fuse_arming != 0 {
            self.fuse_arming -= 1;
            return false;
        }
        if self.fuse_timer == 0 {
            return true;
        }
        let proximity = distance(newlocation, self.fuse_head_to);
        if proximity < 0x0010 {
            return true;
        }
        if proximity < 0x0100 && proximity > i32::from(self.fuse_proximity) {
            return true;
        }
        self.fuse_proximity = proximity as i16;
        false
    }
}

impl World {
    /// Fires a projectile from `coord` heading `dir` at its target: an
    /// inaccurate one (or one fired at the ground or a soldier with an
    /// armor-piercing or fueled warhead) picks a nearby spot instead, and a
    /// rifle bullet arrives at once. Returns whether it was placed.
    ///
    /// port: BULLET.CPP BulletClass::Unlimbo, OBJECT.CPP ObjectClass::Unlimbo
    pub(crate) fn bullet_unlimbo(&mut self, id: usize, coord: Coordinate, mut dir: Dir) -> bool {
        // ObjectClass::Unlimbo: a projectile may enter any cell.
        let object = ObjectRef::Bullet(id);
        self.bullets[id].coord = coord;
        self.top_layer.push(object);
        self.logic.push(object);

        let bullet = &self.bullets[id];
        let class = bullet.class();
        let tar_com = bullet.tar_com;
        let mut tcoord = tar_com.map_or(0, |t| self.target_coord(t));
        if !class.is_homing && !class.is_dropping {
            dir = direction(coord, tcoord);
        }
        let at_ground_or_soldier = matches!(
            tar_com,
            Some(Target::Cell(_) | Target::Object(ObjectRef::Infantry(_)))
        );
        if bullet.is_inaccurate
            || class.is_inaccurate
            || (at_ground_or_soldier && (class.warhead == WARHEAD_AP || class.is_fueled))
        {
            if class.is_homing || class.is_arcing {
                let mut scatterdist = (distance(coord, tcoord) / 3).min(0x0200);
                if class.type_ == BULLET_GRENADE {
                    scatterdist = (distance(coord, tcoord) / 4).min(0x0080);
                }
                dir = (i32::from(dir) + (self.rand.irandom(0, 10) - 5)) as Dir;
                let d = self.rand.irandom(0, scatterdist);
                tcoord = self.coord_scatter(tcoord, d as u16);
            } else {
                let d = self.rand.irandom(0, 0x0100);
                tcoord = coord_move(tcoord, dir, d as u16);
            }
            // Not beyond the shooter's reach.
            if let Some(payback) = self.bullets[id].payback
                && !self.in_range_coord(payback, tcoord, 0)
                && !self.in_range_coord(payback, tcoord, 1)
            {
                let reach = self
                    .weapon_range(payback, 0)
                    .max(self.weapon_range(payback, 1));
                let back = distance(coord, tcoord) - reach;
                tcoord = coord_move(tcoord, direction(tcoord, coord), back as u16);
            }
        }

        // (The original's missiles leave the way their shooter faces.)
        if self.bullets[id].is_guided {
            dir = direction(coord, tcoord);
        }
        if self.bullets[id].is_wide {
            let (least, most) = crate::guns::WIDE;
            let d = self.rand.irandom(least, most);
            tcoord = self.coord_scatter(tcoord, d as u16);
            dir = direction(coord, tcoord);
            // A missile is sent there, or it would steer back.
            if class.is_homing {
                self.bullets[id].tar_com = Some(Target::Cell(coord_cell(tcoord)));
            }
        }

        let max_speed = self.flying_speed(self.bullets[id].payback, class);
        let bullet = &mut self.bullets[id];
        if class.max_speed == 255 && class.is_invisible {
            bullet.coord = tcoord;
        }
        let range = if class.range == 0 {
            if class.is_dropping {
                0xFF
            } else {
                distance(tcoord, bullet.coord) / max_speed + 4
            }
        } else {
            class.range
        };
        // MPH_LIGHT_SPEED means it doesn't fly at all.
        let mut speed = if class.max_speed == 255 { 0 } else { max_speed };
        if class.is_arcing {
            speed = (i32::from(class.max_speed) + (distance(bullet.coord, tcoord) >> 5)).max(25);
        }
        if !class.is_dropping {
            bullet.speed_add = fixed_to_cardinal(speed as u32, 255) as u8;
        }
        let at_aircraft = matches!(tar_com, Some(Target::Object(ObjectRef::Aircraft(_))));
        let arming = if at_aircraft { 0 } else { class.arming };
        let here = bullet.coord;
        bullet.arm_fuse(here, tcoord, range, arming);
        bullet.altitude = 0;
        bullet.riser = 0;
        if class.is_arcing {
            bullet.altitude = 1;
            let riser = ((distance(here, tcoord) / 2) / (speed + 1)) * i32::from(GRAVITY);
            bullet.riser = (riser as i8).max(10);
        }
        if class.is_dropping {
            // Pixel_To_Lepton(24).
            bullet.altitude = 0x100;
            bullet.riser = 0;
        }
        bullet.facing = Facing::new(dir);
        true
    }

    /// Not in the original, whose missiles turn slowly, and go off where their
    /// target was when they were fired: a guided one keeps straight at its
    /// target until it's there.
    fn guide(&mut self, id: usize) {
        let bullet = &self.bullets[id];
        if !bullet.is_guided || !self.target_legal(bullet.tar_com) {
            return;
        }
        let to = self.target_coord(bullet.tar_com.expect("it's a legal one"));
        let bullet = &mut self.bullets[id];
        bullet.facing = Facing::new(direction(bullet.coord, to));
        let away = distance(bullet.coord, to);
        bullet.fuse_head_to = to;
        bullet.fuse_proximity = away as i16;
        // One more tick takes it there.
        bullet.fuse_timer = if away <= i32::from(bullet.class().max_speed) {
            1
        } else {
            u8::MAX
        };
    }

    /// A projectile's turn: climb or fall, steer, fly, and explode when its
    /// fuse says so.
    ///
    /// Not ported yet: projectiles that hit aircraft in the air.
    ///
    /// port: BULLET.CPP BulletClass::AI
    pub(crate) fn bullet_ai(&mut self, id: usize) {
        let frame = self.frame;
        let bullet = &mut self.bullets[id];
        let class = bullet.class();
        let mut forced = false;
        if class.is_arcing {
            bullet.altitude += i32::from(bullet.riser);
            if bullet.altitude <= 0 {
                forced = true;
            }
            if bullet.riser > -100 {
                bullet.riser -= GRAVITY;
            }
        }
        if class.is_dropping {
            bullet.altitude += i32::from(bullet.riser);
            if bullet.altitude <= 0 {
                forced = true;
            }
            if bullet.riser > -100 {
                bullet.riser -= 1;
            }
        }
        if frame & 1 != 0
            && class.is_homing
            && let Some(t) = bullet.tar_com
            && self.target_legal(Some(t))
        {
            let to = self.target_coord(t);
            let bullet = &mut self.bullets[id];
            bullet.facing.desired = direction(bullet.coord, to);
        }
        self.guide(id);
        let bullet = &mut self.bullets[id];
        let mut coord = bullet.coord;
        if class.is_flame_equipped {
            if bullet.is_to_animate {
                self.create_anim(ANIM_SMOKE_PUFF, coord, 1, 1);
            }
            let bullet = &mut self.bullets[id];
            bullet.is_to_animate = !bullet.is_to_animate;
        }
        let bullet = &mut self.bullets[id];
        if bullet.facing.is_rotating() {
            bullet.facing.rotation_adjust(i32::from(class.rot));
        }

        match bullet.physics(&mut coord) {
            Impact::Edge => self.delete_bullet(id),
            Impact::None | Impact::Normal => {
                if !class.is_high {
                    let cell = coord_cell(coord);
                    if let Some(overlay) = OverlayType::get(self.cells[usize::from(cell)].overlay)
                        && overlay.is_high
                    {
                        forced = true;
                        coord = cell_coord(cell);
                        self.bullets[id].coord = coord;
                    }
                }
                // An anti-aircraft missile close to an aircraft goes off, harder.
                let bullet = &self.bullets[id];
                if class.is_antiaircraft
                    && let Some(t @ Target::Object(ObjectRef::Aircraft(_))) = bullet.tar_com
                    && distance(bullet.coord, self.target_coord(t)) < 0x0080
                {
                    forced = true;
                    let bullet = &mut self.bullets[id];
                    if class.type_ == BULLET_TOW {
                        bullet.strength += bullet.strength / 3;
                    } else {
                        bullet.strength += bullet.strength / 2;
                    }
                }
                let bullet = &mut self.bullets[id];
                if !forced && (class.is_dropping || !bullet.fuse_checkup(coord)) {
                    bullet.coord = coord;
                    if class.type_ == BULLET_BULLET && bullet.strength > 5 {
                        bullet.strength -= 1;
                    }
                } else {
                    let homes = class.is_homing && !bullet.is_guided;
                    if !forced && !class.is_arcing && !homes && bullet.fuse_head_to != 0 {
                        bullet.coord = bullet.fuse_head_to;
                    }
                    let (at, strength, payback, tar_com) = (
                        bullet.coord,
                        bullet.strength,
                        bullet.payback,
                        bullet.tar_com,
                    );
                    // Aimed at an aircraft up in the air, it hits only that,
                    // and only if close enough.
                    match tar_com {
                        Some(t @ Target::Object(ObjectRef::Aircraft(a)))
                            if !self.aircraft[a].is_on_ground_layer() =>
                        {
                            if distance(at, self.target_coord(t)) < 0x0080
                                && !self.misses_drone(a, class.warhead, payback)
                            {
                                let mut damage = i32::from(strength);
                                self.take_damage(
                                    ObjectRef::Aircraft(a),
                                    &mut damage,
                                    0,
                                    class.warhead,
                                    payback,
                                );
                            }
                        }
                        _ => {
                            self.explosion_damage(at, i32::from(strength), payback, class.warhead);
                            // Not in the original: with suppression, it pins
                            // down soldiers near it.
                            self.suppress(at, payback);
                            // Nor this: with long guns, it shakes rocket
                            // soldiers.
                            self.shake_rocketeers(at, payback);
                        }
                    }
                    let mut at = at;
                    if class.is_invisible {
                        at = self.coord_scatter(at, 0x0020);
                        self.bullets[id].coord = at;
                    }
                    if class.explosion != -1
                        && let Some(anim) = self.create_anim(class.explosion, at, 0, 1)
                    {
                        // Read again: the explosion lets go of a target it
                        // destroys.
                        self.anims[anim].sort_target = self.bullets[id].tar_com;
                    }
                    self.delete_bullet(id);
                }
            }
        }
    }

    /// Removes a projectile: out of its layer and the logic, and its slot
    /// freed.
    ///
    /// port: BULLET.CPP BulletClass::~BulletClass, OBJECT.CPP ObjectClass::Limbo
    pub(crate) fn delete_bullet(&mut self, id: usize) {
        let object = ObjectRef::Bullet(id);
        self.top_layer.retain(|&o| o != object);
        self.logic.retain(|&o| o != object);
        self.bullets.free(id);
    }

    /// Makes a projectile of the weapon's type aimed at `target`, owned by
    /// `payback` and carrying `strength`. Returns its id, or `None` when the
    /// heap is full.
    pub(crate) fn create_bullet(
        &mut self,
        btype: u8,
        target: Target,
        payback: ObjectRef,
        strength: i16,
    ) -> Option<usize> {
        let mut bullet = Bullet::new(btype);
        bullet.tar_com = Some(target);
        bullet.payback = Some(payback);
        bullet.strength = strength;
        self.bullets.alloc(bullet).ok()
    }

    /// A random spot up to `distance` leptons from `coord` (or `coord` itself
    /// when that would be off the map).
    ///
    /// port: COORD.CPP Coord_Scatter (not locked to a spot)
    pub(crate) fn coord_scatter(&mut self, coord: Coordinate, distance: u16) -> Coordinate {
        // DIR_N to DIR_MAX (254).
        let dir = self.rand.irandom(0, 254) as Dir;
        let newcoord = coord_move(coord, dir, distance);
        if newcoord & 0xC000_C000 != 0 {
            coord
        } else {
            newcoord
        }
    }
}
