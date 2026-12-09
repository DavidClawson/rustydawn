//! Pathfinding: the original's straight-line-then-follow-the-edge search. A
//! mover heads straight for its destination; when something is in the way it
//! looks past the obstacle for open ground, walks round both sides of it, keeps
//! the shorter way, and carries on from there. The finished list is smoothed
//! so diagonal steps replace corners.
//!
//! The search only asks the mover what it costs to enter a cell
//! ([`PathMover::passable`]), so it is the same for every kind of mover.
//!
//! Faithful details worth knowing: a cell's "visited" bit for cells whose
//! number is a multiple of 32 lands in bit 31 of the same word (the original
//! shifts by -1), which is still one bit per cell; and the threat stages only
//! run for members of round-about teams (for everyone else `threat` is -1).
//!
//! port: FINDPATH.CPP

use crate::map::MAP_CELL_TOTAL;

/// A move direction, 0 (north) to 7 (north-west), or one of the markers below.
/// port: DEFINES.H FacingType
pub type FacingType = i8;

/// The end of a move list (C++ `END`, `FACING_NONE`).
pub const END: FacingType = -1;
/// A move removed while smoothing (C++ `EMPTY`).
const EMPTY: FacingType = -2;

/// How blocked a cell is, from free to impassable.
///
/// port: DEFINES.H MoveType
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MoveType {
    Ok,
    /// A cloaked enemy is there.
    Cloak,
    /// Something that is moving is there.
    MovingBlock,
    /// An enemy (or a wall) that could be destroyed is there.
    Destroyable,
    /// A friend that is standing still is there.
    Temp,
    /// Never.
    No,
}

impl MoveType {
    /// The next, more tolerant threshold.
    pub fn next(self) -> MoveType {
        match self {
            MoveType::Ok => MoveType::Cloak,
            MoveType::Cloak => MoveType::MovingBlock,
            MoveType::MovingBlock => MoveType::Destroyable,
            MoveType::Destroyable => MoveType::Temp,
            MoveType::Temp | MoveType::No => MoveType::No,
        }
    }
}

/// Walk the edge clockwise or counter-clockwise.
const CLOCK: FacingType = 1;
const COUNTERCLOCK: FacingType = -1;
/// Moves kept for each edge walk.
const MAX_MLIST_SIZE: usize = 300;
/// Cells an edge walk may take before giving up.
const MAX_PATH_EDGE_FOLLOW: i32 = 400;

/// Cell offsets for the eight directions on the 64-wide map.
///
/// port: CONST.CPP AdjacentCell
const ADJACENT_CELL: [i32; 8] = [-64, -63, 1, 65, 64, 63, -1, -65];

/// The cell next to `cell` in `facing`, wrapping as the original's 16-bit
/// `CELL` does. Off-map cells come out negative or past the end; movers refuse
/// them.
///
/// port: FUNCTION.H Adjacent_Cell (CELL)
pub fn adjacent(cell: i32, facing: FacingType) -> i32 {
    i32::from((cell + ADJACENT_CELL[(facing & 7) as usize]) as i16)
}

fn cell_x(cell: i32) -> i32 {
    cell & 63
}

fn cell_y(cell: i32) -> i32 {
    (cell >> 6) & 63
}

/// The facing (0-7) from one cell towards another.
///
/// port: FINDPATH.CPP CELL_FACING (Dir_Facing(Direction(CELL, CELL)))
pub fn cell_facing(from: i32, to: i32) -> FacingType {
    let dir = crate::coord::desired_facing8(cell_x(from), cell_y(from), cell_x(to), cell_y(to));
    crate::dir::dir_facing(dir) as FacingType
}

/// `facing` turned by `by` eighths, wrapping.
///
/// port: DEFINES.H operator+ (FacingType), FINDPATH.CPP Next_Direction
fn next_direction(facing: FacingType, by: FacingType) -> FacingType {
    (facing.wrapping_add(by)) & 7
}

fn opposite(facing: FacingType) -> FacingType {
    facing ^ 4
}

/// Which side of the line from (x1, z1) to (x2, z2) a point is on: the sign of
/// the cross product, 0 on the line.
///
/// port: FINDPATH.CPP Point_Relative_To_Line
fn point_relative_to_line(x: i32, z: i32, x1: i32, z1: i32, x2: i32, z2: i32) -> i32 {
    (x - x2) * (z1 - z2) - (z - z2) * (x1 - x2)
}

/// What the search needs from the mover.
pub trait PathMover {
    /// What it costs to enter `cell` moving `face` (or `END` for "any way"): 0
    /// for impassable. `threat` is -1 when threat is ignored.
    ///
    /// port: FINDPATH.CPP FootClass::Passable_Cell
    fn passable(&mut self, cell: i32, face: FacingType, threat: i32, threshold: MoveType) -> i32;

    /// A search to `dest` is starting: the threat the mover braves, or -1
    /// to ignore threat (all but members of round-about teams).
    ///
    /// port: FINDPATH.CPP FootClass::Find_Path (unit_threat, DestLocation)
    fn begin(&mut self, _dest: i32) -> i32 {
        -1
    }
}

/// Which cells a path has entered: one bit per cell.
#[derive(Clone)]
struct Overlap([u32; MAP_CELL_TOTAL / 32]);

impl Overlap {
    fn new() -> Self {
        Overlap([0; MAP_CELL_TOTAL / 32])
    }

    /// The original's word and bit: `(cell & 31) - 1`, which for multiples of
    /// 32 shifts by -1, i.e. bit 31 on x86.
    fn slot(cell: i32) -> Option<(usize, u32)> {
        let word = usize::try_from(cell >> 5)
            .ok()
            .filter(|&w| w < MAP_CELL_TOTAL / 32)?;
        Some((word, 1u32 << (((cell & 31) - 1) & 31)))
    }

    fn get(&self, cell: i32) -> bool {
        Self::slot(cell).is_some_and(|(w, bit)| self.0[w] & bit != 0)
    }

    fn set(&mut self, cell: i32) {
        if let Some((w, bit)) = Self::slot(cell) {
            self.0[w] |= bit;
        }
    }

    fn clear(&mut self, cell: i32) {
        if let Some((w, bit)) = Self::slot(cell) {
            self.0[w] &= !bit;
        }
    }
}

/// A path being built.
///
/// port: FOOT.H PathType
#[derive(Clone)]
pub struct Path {
    /// Where the path starts.
    pub start: i32,
    /// The sum of the cells' costs.
    pub cost: i32,
    /// Moves in the list (after [`find_path`], counting the end marker).
    pub length: i32,
    /// The moves, then [`END`].
    pub command: Vec<FacingType>,
    overlap: Overlap,
    last_overlap: i32,
    last_fixup: i32,
}

impl Path {
    fn command_at(&self, index: i32) -> FacingType {
        // The original reads Command[-1] when a loop closes at the very first
        // move; whatever sits there isn't a move back.
        usize::try_from(index)
            .ok()
            .and_then(|i| self.command.get(i))
            .copied()
            .unwrap_or(END)
    }
}

/// Finds a path from `source` to `dest` with at most `maxlen` moves (the
/// original passes the size of its move buffer), accepting cells blocked up to
/// `threshold`. A path with cost 0 got nowhere. (The original returns no path
/// at all only when it can't get a move buffer, which never happens here.)
///
/// port: FINDPATH.CPP FootClass::Find_Path
pub fn find_path(
    mover: &mut impl PathMover,
    source: i32,
    dest: i32,
    maxlen: usize,
    threshold: MoveType,
) -> Path {
    // Only members of round-about teams weigh threat: none at first, then
    // half their team's risk, then one and a half times it, then any.
    let unit_threat = mover.begin(dest);
    let mut threat = if unit_threat == -1 { -1 } else { 0 };
    let mut threat_stage = 0;

    let mut path = Path {
        start: source,
        cost: 0,
        length: 0,
        command: vec![END; maxlen],
        overlap: Overlap::new(),
        last_overlap: -1,
        last_fixup: -1,
    };
    // Mark the start, or harvesters drive in circles.
    path.overlap.set(source);
    let mut startcell = source;
    let maxlen = maxlen as i32 - 1;

    'list: while path.length < maxlen {
        // top_of_list:
        if startcell == dest {
            break;
        }
        let direction = cell_facing(startcell, dest);
        let mut next = adjacent(startcell, direction);
        let cost = mover.passable(next, direction, threat, threshold);
        if cost != 0 {
            register_cell(mover, &mut path, next, direction, cost, threshold);
        } else {
            if next == dest {
                break;
            }
            let mut left = false;
            let mut right = false;
            let mut pleft = path.clone();
            let mut pright = path.clone();
            for _limiter in 0..5 {
                // Look through the obstacle for open ground (or the destination).
                loop {
                    let newdir = cell_facing(next, dest);
                    next = adjacent(next, newdir);
                    if mover.passable(next, END, threat, threshold) != 0 || next == dest {
                        break;
                    }
                }

                // Walk round both sides, each starting from a copy of the path.
                pleft = edge_copy(&path);
                left = follow_edge(
                    mover,
                    startcell,
                    next,
                    &mut pleft,
                    COUNTERCLOCK,
                    direction,
                    threat,
                    MAX_MLIST_SIZE as i32,
                    threshold,
                );
                pright = edge_copy(&path);
                right = follow_edge(
                    mover,
                    startcell,
                    next,
                    &mut pright,
                    CLOCK,
                    direction,
                    threat,
                    MAX_MLIST_SIZE as i32,
                    threshold,
                );
                if left || right {
                    break;
                }

                // Neither side reaches it: carry on through open ground to the
                // next obstacle, or give up at the destination.
                loop {
                    if next == dest {
                        if threat != -1 {
                            match threat_stage {
                                0 => threat = unit_threat >> 1,
                                1 => threat += unit_threat,
                                _ => threat = -1,
                            }
                            threat_stage += 1;
                            continue 'list;
                        }
                        break 'list;
                    }
                    let newdir = cell_facing(next, dest);
                    next = adjacent(next, newdir);
                    if mover.passable(next, newdir, threat, threshold) == 0 {
                        break;
                    }
                }
            }
            if !left && !right {
                break;
            }
            let which = if right && (!left || pleft.length >= pright.length) {
                &pright
            } else {
                &pleft
            };
            let len = which.length.min(maxlen);
            if len > 0 {
                path.overlap = which.overlap.clone();
                path.command[..len as usize].copy_from_slice(&which.command[..len as usize]);
                path.length = len;
                path.cost = which.cost;
                path.last_overlap = -1;
                path.last_fixup = -1;
            } else {
                break;
            }
        }
        startcell = next;
    }
    // end_of_list:
    if path.length < maxlen {
        path.command[path.length as usize] = END;
        path.length += 1;
    }
    optimize_moves(mover, &mut path, threshold);
    path
}

/// A copy of the path with room for an edge walk's moves.
fn edge_copy(path: &Path) -> Path {
    let mut command = vec![END; MAX_MLIST_SIZE + 2];
    let len = path.length as usize;
    command[..len].copy_from_slice(&path.command[..len]);
    Path {
        command,
        ..path.clone()
    }
}

/// Adds a step to the path, or, if the path has been to that cell before, cuts
/// the loop out. Returns false when the same loop comes round twice.
///
/// port: FINDPATH.CPP FootClass::Register_Cell
fn register_cell(
    mover: &mut impl PathMover,
    path: &mut Path,
    cell: i32,
    dir: FacingType,
    cost: i32,
    threshold: MoveType,
) -> bool {
    if path.overlap.get(cell) {
        if path.command_at(path.length - 1) == opposite(dir) {
            // Straight back where it came from: drop the last step.
            let pos = adjacent(cell, opposite(dir));
            path.overlap.clear(pos);
            path.length -= 1;
        } else {
            if path.last_overlap == cell {
                return false;
            }
            path.last_overlap = cell;
            // Find where the path first entered the cell, and cut after it.
            let mut pos = path.start;
            let mut idx = 0;
            let mut newlen = 0;
            if pos != cell {
                while idx < path.length {
                    pos = adjacent(pos, path.command[idx as usize]);
                    idx += 1;
                    if pos == cell {
                        break;
                    }
                }
                newlen = idx;
            }
            while idx < path.length {
                let step = path.command[idx as usize];
                pos = adjacent(pos, step);
                path.cost -= mover.passable(pos, step, -1, threshold);
                path.overlap.clear(pos);
                idx += 1;
            }
            path.length = newlen;
        }
    } else {
        path.command[path.length as usize] = dir;
        path.length += 1;
        path.cost += cost;
        path.overlap.set(cell);
    }
    true
}

/// Backs up along the path to the last diagonal step on the far side of the
/// line from the start to the target, so an edge walk round a column doesn't
/// circle forever. Returns false if there is none.
///
/// port: FINDPATH.CPP FootClass::Unravel_Loop
#[allow(clippy::too_many_arguments)]
fn unravel_loop(
    mover: &mut impl PathMover,
    path: &mut Path,
    cell: &mut i32,
    dir: &mut FacingType,
    (sx, sy, dx, dy): (i32, i32, i32, i32),
    threshold: MoveType,
) -> bool {
    let mut curr_dir = *dir;
    let mut curr_pos = adjacent(*cell, opposite(curr_dir));
    let mut idx = path.length;
    let mut last_was_line = false;
    while idx != 0 {
        let list = idx - 1;
        let checkx = cell_x(curr_pos);
        let checky = cell_y(curr_pos);
        if point_relative_to_line(checkx, checky, sx, sy, dx, dy) == 0 || last_was_line {
            if curr_dir & 1 != 0 && curr_pos != path.last_fixup {
                *cell = curr_pos;
                *dir = path.command_at(list - 1);
                path.length = idx;
                path.last_fixup = curr_pos;
                return true;
            }
            last_was_line = !last_was_line;
        }
        let step = path.command[list as usize];
        path.cost -= mover.passable(curr_pos, step, -1, threshold);
        path.overlap.clear(curr_pos);
        curr_dir = step;
        curr_pos = adjacent(curr_pos, opposite(curr_dir));
        idx -= 1;
    }
    false
}

/// Walks along the edge of an obstacle from `start` until it reaches `target`
/// (a passable cell on the obstacle's far side), turning `search` (clockwise or
/// not) to hug it. Returns whether it got there.
///
/// port: FINDPATH.CPP FootClass::Follow_Edge
#[allow(clippy::too_many_arguments)]
fn follow_edge(
    mover: &mut impl PathMover,
    start: i32,
    target: i32,
    path: &mut Path,
    search: FacingType,
    mut olddir: FacingType,
    threat: i32,
    max_cells: i32,
    threshold: MoveType,
) -> bool {
    let (startx, starty) = (cell_x(start), cell_y(start));
    let (targetx, targety) = (cell_x(target), cell_y(target));
    let mut online = true;
    let mut oldval = 0;
    let mut cellcount = 0;
    let mut forceout = false;
    let mut firstdir: FacingType = -1;
    let mut firstcell = -1;

    path.last_overlap = -1;
    path.last_fixup = -1;
    let mut oldcell = start;
    let mut newdir;
    let mut cost = 0;

    while path.length < max_cells {
        newdir = olddir;
        loop {
            newdir = next_direction(newdir, search);
            let mut forcefail = false;
            if newdir & 1 != 0 {
                // Diagonal: take the straight step instead if that reaches the
                // target, and don't cut back across the start-target line.
                let straight = next_direction(newdir, search);
                if adjacent(oldcell, straight) == target {
                    let c =
                        mover.passable(adjacent(oldcell, straight), straight, threat, threshold);
                    if c != 0 {
                        cost = c;
                        newdir = straight;
                        break;
                    }
                }
                let checkcell = adjacent(oldcell, newdir);
                let checkval = point_relative_to_line(
                    cell_x(checkcell),
                    cell_y(checkcell),
                    startx,
                    starty,
                    targetx,
                    targety,
                );
                forcefail = checkval != 0 && !online && (checkval ^ oldval) < 0;
                if forcefail
                    && path.length > 0
                    && opposite(newdir) == path.command_at(path.length - 1)
                {
                    forcefail = false;
                }
            }
            if newdir == olddir {
                return false;
            }
            let candidate = adjacent(oldcell, newdir);
            if !forcefail {
                let c = mover.passable(candidate, newdir, threat, threshold);
                if c != 0 {
                    cost = c;
                    break;
                }
            }
            if candidate == target {
                forceout = true;
                break;
            }
        }
        let mut newcell = adjacent(oldcell, newdir);

        if !forceout {
            if !register_cell(mover, path, newcell, newdir, cost, threshold) {
                if !unravel_loop(
                    mover,
                    path,
                    &mut newcell,
                    &mut newdir,
                    (startx, starty, targetx, targety),
                    threshold,
                ) {
                    return false;
                }
                newdir = next_direction(newdir, search * 2);
            }
            let val = point_relative_to_line(
                cell_x(newcell),
                cell_y(newcell),
                startx,
                starty,
                targetx,
                targety,
            );
            if val != 0 {
                oldval = val;
                online = false;
            } else {
                online = true;
            }
            cellcount += 1;
            if cellcount == MAX_PATH_EDGE_FOLLOW {
                return false;
            }
        }
        if newcell == target {
            path.command[path.length as usize] = END;
            return true;
        }
        if newcell == firstcell && newdir == firstdir {
            return false;
        }
        if firstcell == -1 {
            firstcell = newcell;
            firstdir = newdir;
        }
        olddir = next_direction(newdir, -search * 3);
        oldcell = newcell;
    }
    false
}

/// Smooths the path: a turn and a turn back become one diagonal step, a U-turn
/// cancels out. Then recounts the cost and length (the length includes the end
/// marker).
///
/// port: FINDPATH.CPP FootClass::Optimize_Moves
fn optimize_moves(mover: &mut impl PathMover, path: &mut Path, threshold: MoveType) -> i32 {
    const TRANS: [FacingType; 8] = [0, 0, 1, 2, 3, -2, -1, 0];
    let len = path.length as usize;
    if len < path.command.len() {
        path.command[len] = END;
    }
    let mut cell = path.start;
    if path.length > 1 {
        let mut cmd2 = 1;
        while path.command[cmd2] != END {
            let mut cmd1 = cmd2 - 1;
            while path.command[cmd1] == EMPTY && cmd1 != 0 {
                cmd1 -= 1;
            }
            if path.command[cmd1] == EMPTY {
                cmd2 += 1;
                continue;
            }
            let c1 = path.command[cmd1];
            let newcmd = TRANS[((path.command[cmd2] - c1) & 7) as usize];
            if newcmd == 3 {
                // A U-turn: both go.
                path.command[cmd1] = EMPTY;
                path.command[cmd2] = EMPTY;
                cmd2 += 1;
                continue;
            }
            if newcmd != 0 {
                let newdir;
                if c1 & 1 != 0 {
                    newdir = next_direction(c1, if newcmd < 0 { -1 } else { 1 });
                    if newcmd.abs() == 1 {
                        if mover.passable(adjacent(cell, newdir), newdir, -1, threshold) != 0 {
                            path.command[cmd2] = newdir;
                            path.command[cmd1] = newdir;
                        }
                        cell = adjacent(cell, path.command[cmd1]);
                        cmd2 += 1;
                        continue;
                    }
                } else {
                    newdir = next_direction(c1, newcmd);
                }
                path.command[cmd2] = newdir;
                path.command[cmd1] = EMPTY;
                while path.command[cmd1] == EMPTY && cmd1 != 0 {
                    cmd1 -= 1;
                }
                if path.command[cmd1] != EMPTY {
                    cell = adjacent(cell, next_direction(path.command[cmd1], 4));
                } else {
                    cell = path.start;
                }
                continue;
            }
            cell = adjacent(cell, c1);
            cmd2 += 1;
        }
    }

    // Close the gaps and recount.
    let mut write = 0;
    let mut read = 0;
    let mut cell = path.start;
    path.cost = 0;
    path.length = 0;
    while path.command[read] != END {
        let step = path.command[read];
        if step != EMPTY {
            cell = adjacent(cell, step);
            path.cost += mover.passable(cell, step, -1, threshold);
            path.length += 1;
            path.command[write] = step;
            write += 1;
        }
        read += 1;
    }
    path.length += 1;
    path.command[write] = END;
    path.length
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Open ground with some cells blocked.
    struct Grid(Vec<i32>);

    impl PathMover for Grid {
        fn passable(
            &mut self,
            cell: i32,
            _face: FacingType,
            _threat: i32,
            _threshold: MoveType,
        ) -> i32 {
            i32::from(!self.0.contains(&cell))
        }
    }

    fn moves(path: &Path) -> Vec<FacingType> {
        path.command
            .iter()
            .copied()
            .take_while(|&f| f != END)
            .collect()
    }

    /// Where a list of moves ends up.
    fn walk(start: i32, moves: &[FacingType]) -> i32 {
        moves.iter().fold(start, |cell, &f| adjacent(cell, f))
    }

    #[test]
    fn neighbours_and_facings() {
        let middle = 20 * 64 + 20;
        assert_eq!(adjacent(middle, 0), middle - 64);
        assert_eq!(adjacent(middle, 2), middle + 1);
        assert_eq!(adjacent(middle, 5), middle + 63);
        for f in 0..8 {
            assert_eq!(cell_facing(middle, adjacent(middle, f)), f);
        }
    }

    #[test]
    fn straight_across_open_ground() {
        let start = 20 * 64 + 20;
        let path = find_path(&mut Grid(vec![]), start, start + 5, 200, MoveType::Temp);
        assert_eq!(moves(&path), vec![2; 5]);
        assert_eq!(path.cost, 5);
    }

    #[test]
    fn round_a_wall() {
        // A wall three cells long straight across the way east.
        let start = 20 * 64 + 20;
        let wall = vec![start + 2 - 64, start + 2, start + 2 + 64];
        let path = find_path(
            &mut Grid(wall.clone()),
            start,
            start + 4,
            200,
            MoveType::Temp,
        );
        let route = moves(&path);
        assert_eq!(walk(start, &route), start + 4);
        let mut cell = start;
        for &f in &route {
            cell = adjacent(cell, f);
            assert!(!wall.contains(&cell), "walked into the wall at {cell}");
        }
        // Over the wall's end and back: two diagonals each side of it.
        assert_eq!(route.len(), 4);
    }

    #[test]
    fn nowhere_to_go() {
        // The destination is walled in on every side.
        let start = 20 * 64 + 20;
        let dest = start + 6;
        let ring = (0..8).map(|f| adjacent(dest, f)).collect();
        let path = find_path(&mut Grid(ring), start, dest, 200, MoveType::Temp);
        assert_ne!(walk(start, &moves(&path)), dest);
    }
}
