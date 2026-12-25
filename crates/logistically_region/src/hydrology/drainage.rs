//! Which way each cell drains, and the hollows on the way.
//!
//! Every cell drains to its steepest lower neighbour. That leaves pits, which are joined
//! up from the sea and the map's edge inwards in the order that rising water would find
//! them (a priority flood); where a pit's catchment is first reached, the way from the
//! pit up to that pass is turned round, as if the river had cut through it. The result has
//! no flats and no loops, and streams inside a hollow still gather towards its bottom.
//!
//! Ground made by adding up noise has no valleys, and streams on it run side by side down
//! every slope. So the drainage is worked out more than once: each time every cell is
//! lowered by as much as the water it gathered the time before would have cut into it,
//! which draws its neighbours in. The lowered ground decides which way water goes, and
//! nothing else.
use super::Rules;
use crate::field::Field;
use logistically_core::SEA_LEVEL;
use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap};

/// No cell: the end of the way down.
pub(super) const NONE: u32 = u32::MAX;

/// Marks the cells of a hollow that would be under water, while it is being measured.
const UNDER: u32 = 1 << 31;

/// A hollow deep and wide enough to be kept as a basin.
pub(super) struct Hollow {
    /// The cells that are under water when it is full, the lowest first.
    pub cells: Vec<u32>,
    /// The cell by which it spills, whose way down leads out of it.
    pub outlet: u32,
    /// The height at which it spills.
    pub spill: f32,
}

pub(super) struct Drainage {
    /// The cell each one drains to; `NONE` in the sea, and where water leaves the map.
    pub down: Vec<u32>,
    /// Which sea each cell is in, or `NONE`.
    pub sea: Vec<u32>,
    pub hollows: Vec<Hollow>,
    /// Which hollow each cell is in, or `NONE`.
    pub hollow_of: Vec<u32>,
}

/// The cells round one, by number.
pub(super) fn round(side: usize, cell: u32) -> impl Iterator<Item = (u32, f32)> {
    let (x, z) = (cell as usize % side, cell as usize / side);
    const ROUND: [(i32, i32); 8] = [(0, -1), (-1, 0), (1, 0), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)];
    ROUND.iter().filter_map(move |&(dx, dz)| {
        let (nx, nz) = (x as i32 + dx, z as i32 + dz);
        let on = nx >= 0 && nz >= 0 && (nx as usize) < side && (nz as usize) < side;
        on.then(|| (nz as u32 * side as u32 + nx as u32, if dx != 0 && dz != 0 { std::f32::consts::SQRT_2 } else { 1.0 }))
    })
}

/// A height as a number that sorts the same way.
fn rank(height: f32) -> u32 {
    let bits = height.to_bits();
    if bits >> 31 == 1 { !bits } else { bits | 1 << 31 }
}

/// Whether a cell is on the rim of the map.
pub(super) fn on_edge(side: usize, cell: u32) -> bool {
    let (x, z) = (cell as usize % side, cell as usize / side);
    x == 0 || z == 0 || x + 1 == side || z + 1 == side
}

impl Drainage {
    pub fn of(heights: &Field<f32>, rules: &Rules) -> Drainage {
        let sea = seas(heights, rules);
        // A height that is not a number would spoil the order; it is taken as sea level.
        let ground: Vec<f32> = (heights.cells().iter().zip(&sea))
            .map(|(h, sea)| if *sea != NONE || !h.is_finite() { SEA_LEVEL } else { *h })
            .collect();
        let mut cut = ground.clone();
        let (mut down, mut filled) = drain(heights.side(), &cut, &sea);
        let square_km = (heights.cell() / 1000.0).powi(2) as f32;
        for _ in 0..rules.valley_rounds {
            let mut gathers = vec![square_km; down.len()];
            for i in downstream_order(&down) {
                let to = down[i as usize];
                if to != NONE {
                    gathers[to as usize] += gathers[i as usize];
                }
            }
            for i in (0..cut.len()).filter(|i| sea[*i] == NONE) {
                let deep = (rules.valley * gathers[i].powf(rules.valley_power)).min(rules.valley_most);
                // Never more than half way to the sea, or the coast would be a row of
                // hollows.
                cut[i] = ground[i] - deep.min((ground[i] - SEA_LEVEL).max(0.0) * 0.5);
            }
            (down, filled) = drain(heights.side(), &cut, &sea);
        }
        let (hollows, hollow_of) = hollows(heights, &cut, &filled, &down, &sea, rules);
        Drainage { down, sea, hollows, hollow_of }
    }
}

/// The way down from every cell, and the level water would have to rise to over each
/// before it could run away.
fn drain(side: usize, ground: &[f32], sea: &[u32]) -> (Vec<u32>, Vec<f32>) {
        let height = |i: u32| ground[i as usize];
        let count = (side * side) as u32;

        let mut down = vec![NONE; count as usize];
        for i in 0..count {
            if sea[i as usize] != NONE {
                continue;
            }
            let here = height(i);
            let mut steepest = 0.0;
            for (n, away) in round(side, i) {
                // Any way into the sea beats none: the shore is never a pit.
                let fall = (here - height(n)) / away + if sea[n as usize] != NONE { 1e-3 } else { 0.0 };
                if fall > steepest {
                    steepest = fall;
                    down[i as usize] = n;
                }
            }
        }

        // The pit each cell runs down to.
        let mut pit = vec![NONE; count as usize];
        let mut way = Vec::new();
        for i in 0..count {
            let mut at = i;
            while pit[at as usize] == NONE && down[at as usize] != NONE {
                way.push(at);
                at = down[at as usize];
            }
            let end = if pit[at as usize] == NONE { at } else { pit[at as usize] };
            pit[at as usize] = end;
            for w in way.drain(..) {
                pit[w as usize] = end;
            }
        }

        // Water rising from the sea and the edge.
        let mut joined = vec![false; count as usize];
        let mut filled = vec![f32::NAN; count as usize];
        let mut from = vec![NONE; count as usize];
        let mut heap = BinaryHeap::new();
        for i in 0..count {
            if sea[i as usize] != NONE {
                joined[i as usize] = true;
            }
            if sea[i as usize] != NONE || on_edge(side, i) {
                filled[i as usize] = height(i);
                heap.push(Reverse((rank(height(i)), i)));
            }
        }
        while let Some(Reverse((_, i))) = heap.pop() {
            let end = pit[i as usize];
            if !joined[end as usize] {
                joined[end as usize] = true;
                let (mut at, mut to) = (i, from[i as usize]);
                loop {
                    let next = std::mem::replace(&mut down[at as usize], to);
                    if at == end || next == NONE {
                        break;
                    }
                    (at, to) = (next, at);
                }
            }
            for (n, _) in round(side, i) {
                if filled[n as usize].is_nan() {
                    filled[n as usize] = height(n).max(filled[i as usize]);
                    from[n as usize] = i;
                    heap.push(Reverse((rank(filled[n as usize]), n)));
                }
            }
        }

        (down, filled)
}

/// Water below sea level that reaches the edge of the map or is large, numbered.
fn seas(heights: &Field<f32>, rules: &Rules) -> Vec<u32> {
    let side = heights.side();
    let mut sea = vec![NONE; side * side];
    let mut seen = vec![false; side * side];
    let mut next = 0;
    for start in 0..(side * side) as u32 {
        let low = |i: u32| heights.cells()[i as usize] < SEA_LEVEL;
        if seen[start as usize] || !low(start) {
            continue;
        }
        let mut cells = vec![start];
        seen[start as usize] = true;
        let (mut done, mut edge) = (0, false);
        while done < cells.len() {
            let i = cells[done];
            done += 1;
            edge |= on_edge(side, i);
            for (n, _) in round(side, i) {
                if !seen[n as usize] && low(n) {
                    seen[n as usize] = true;
                    cells.push(n);
                }
            }
        }
        if edge || cells.len() as f64 * heights.cell().powi(2) >= rules.sea_area {
            for i in cells {
                sea[i as usize] = next;
            }
            next += 1;
        }
    }
    sea
}

fn hollows(heights: &Field<f32>, cut: &[f32], filled: &[f32], down: &[u32], sea: &[u32], rules: &Rules) -> (Vec<Hollow>, Vec<u32>) {
    let side = heights.side();
    let height = heights.cells();
    let sunk = |i: u32| sea[i as usize] == NONE && filled[i as usize] > cut[i as usize];
    let mut hollow_of = vec![NONE; height.len()];
    let mut seen = vec![false; height.len()];
    let mut hollows: Vec<Hollow> = Vec::new();
    for start in 0..height.len() as u32 {
        if seen[start as usize] || !sunk(start) {
            continue;
        }
        let spill = filled[start as usize];
        let mut cells = vec![start];
        seen[start as usize] = true;
        let mut done = 0;
        while done < cells.len() {
            let i = cells[done];
            done += 1;
            for (n, _) in round(side, i) {
                if !seen[n as usize] && sunk(n) && filled[n as usize] == spill {
                    seen[n as usize] = true;
                    cells.push(n);
                }
            }
        }
        // The cut ground says where the water goes; the real ground, what it stands on.
        cells.sort_by(|a, b| height[*a as usize].total_cmp(&height[*b as usize]).then(a.cmp(b)));
        if spill - height[cells[0] as usize] < rules.basin_depth {
            continue;
        }
        let under = joined(heights, &cells, spill);
        if (under.len() as f64) * heights.cell().powi(2) < rules.basin_area {
            continue;
        }
        let id = hollows.len() as u32;
        cells.iter().for_each(|i| hollow_of[*i as usize] = id);
        under.iter().for_each(|i| hollow_of[*i as usize] = id | UNDER);
        // The way from the bottom leads out by the pass the water found first. The outlet
        // is the last cell on it that is under water.
        let (mut at, mut outlet) = (cells[0], cells[0]);
        while at != NONE && hollow_of[at as usize] & !UNDER == id {
            if hollow_of[at as usize] & UNDER != 0 {
                outlet = at;
            }
            at = down[at as usize];
        }
        cells.iter().for_each(|i| hollow_of[*i as usize] = NONE);
        under.iter().for_each(|i| hollow_of[*i as usize] = id);
        hollows.push(Hollow { cells: under, outlet, spill });
    }
    (hollows, hollow_of)
}

/// The cells below a level that are joined to the first of them, which is always kept;
/// the lowest first.
pub(super) fn joined(heights: &Field<f32>, cells: &[u32], level: f32) -> Vec<u32> {
    let side = heights.side();
    let below: BTreeSet<u32> =
        cells.iter().copied().filter(|i| heights.cells()[*i as usize] < level).collect();
    let mut seen = BTreeSet::from([cells[0]]);
    let mut out = vec![cells[0]];
    let mut done = 0;
    while done < out.len() {
        let i = out[done];
        done += 1;
        for (n, _) in round(side, i) {
            if below.contains(&n) && seen.insert(n) {
                out.push(n);
            }
        }
    }
    out[1..].sort_by(|a, b| heights.cells()[*a as usize].total_cmp(&heights.cells()[*b as usize]).then(a.cmp(b)));
    out
}

/// The cells in an order in which each comes before the one it drains to.
pub(super) fn downstream_order(down: &[u32]) -> Vec<u32> {
    let mut waiting = vec![0u32; down.len()];
    for to in down.iter().filter(|to| **to != NONE) {
        waiting[*to as usize] += 1;
    }
    let mut order: Vec<u32> = Vec::with_capacity(down.len());
    for start in 0..down.len() as u32 {
        // Followed down at once, so that neighbours in the order are neighbours on the
        // ground and in memory.
        if waiting[start as usize] != 0 {
            continue;
        }
        let mut at = start;
        loop {
            order.push(at);
            waiting[at as usize] = NONE;
            let to = down[at as usize];
            if to == NONE {
                break;
            }
            waiting[to as usize] -= 1;
            if waiting[to as usize] != 0 {
                break;
            }
            at = to;
        }
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rough(x: f64, z: f64) -> f32 {
        ((x * 0.0013).sin() * (z * 0.0017).cos() * 90.0 + (x * 0.0061 + z * 0.0043).sin() * 40.0 + 60.0) as f32
    }

    #[test]
    fn every_cell_has_a_way_down_and_none_goes_round_in_a_ring() {
        let heights = Field::from_fn(20_000.0, 200.0, |at| rough(at.x, at.y));
        let drainage = Drainage::of(&heights, &Rules::default());
        assert_eq!(downstream_order(&drainage.down).len(), heights.cells().len());
        for i in 0..heights.cells().len() as u32 {
            let ends = drainage.down[i as usize] == NONE;
            assert!(!ends || on_edge(heights.side(), i) || drainage.sea[i as usize] != NONE);
        }
    }

    #[test]
    fn flat_ground_drains_off_the_edge() {
        let heights = Field::new(10_000.0, 500.0, 5.0f32);
        let drainage = Drainage::of(&heights, &Rules::default());
        assert_eq!(downstream_order(&drainage.down).len(), heights.cells().len());
        assert!(drainage.hollows.is_empty());
    }

    #[test]
    fn heights_rank_in_their_own_order() {
        let mut heights = [3.0, -2.0, 0.0, -7.5, 1e-3, 900.0];
        heights.sort_by_key(|h| rank(*h));
        assert_eq!(heights, [-7.5, -2.0, 0.0, 1e-3, 3.0, 900.0]);
    }
}
