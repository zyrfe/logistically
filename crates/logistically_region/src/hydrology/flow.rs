//! The runoff carried downstream month by month, and what each hollow makes of it.
//!
//! The ground is gone over twice. The first time every hollow is taken to be a lake full
//! to its outlet, and the water that reaches it is weighed against what the air would take
//! from it; since the cells are visited in the order they drain, everything upstream is
//! already decided. The hollows that cannot stay full are then made to drain inwards, and
//! the second time gives the flows that are kept.
use super::budget::Budget;
use super::drainage::{Drainage, Hollow, NONE, downstream_order, joined};
use super::{LakeKind, Rules};
use crate::field::Field;
use crate::waters::ByMonth;

/// Seconds in a month of the year's average length.
pub(super) const MONTH: f64 = 365.25 * 86_400.0 / 12.0;

/// Years a basin's water is followed for at most while it settles.
const YEARS: usize = 60;
/// Parts of a month taken at a time in a closed basin.
const STEPS: usize = 4;

/// The water a hollow holds.
pub(super) struct Basin {
    pub kind: LakeKind,
    /// The cells under water in the highest month, the deepest first.
    pub cells: Vec<u32>,
    pub level: f32,
    pub floor: f32,
    pub depth: ByMonth,
    pub volume: f64,
    pub outflow: ByMonth,
    /// The cell beyond the outlet, if the water leaves by one.
    pub exit: u32,
}

pub(super) struct Flow {
    /// The cell each one drains to. Every cell of a lake drains to one of them.
    pub down: Vec<u32>,
    /// The cells, each before the one it drains to.
    pub order: Vec<u32>,
    /// Cubic metres a second leaving each cell in each month; not kept for lakes.
    pub flow: Vec<[f32; 12]>,
    /// Whether each cell has a river in it.
    pub river: Vec<bool>,
    pub sea: Vec<u32>,
    /// The widest first.
    pub basins: Vec<Basin>,
    /// The basin whose water covers each cell, or `NONE`.
    pub basin_of: Vec<u32>,
}

pub(super) fn mean(flow: &[f32; 12]) -> f32 {
    flow.iter().sum::<f32>() / 12.0
}

/// A hollow while it is being decided.
struct Working {
    basin: Basin,
    /// Cells whose water goes straight to the lake.
    members: Vec<u32>,
    /// The member all the others drain to.
    last: u32,
    inflow: [f64; 12],
    full: bool,
}

impl Flow {
    pub fn of(heights: &Field<f32>, drainage: Drainage, budget: &Budget, rules: &Rules) -> Flow {
        let Drainage { down: natural, sea, hollows, hollow_of } = drainage;
        let mut down = natural.clone();
        let mut working: Vec<Working> = hollows
            .iter()
            .map(|h| {
                h.cells.iter().filter(|i| **i != h.outlet).for_each(|i| down[*i as usize] = h.outlet);
                Working {
                    basin: Basin {
                        kind: LakeKind::Fresh,
                        cells: h.cells.clone(),
                        level: h.spill,
                        floor: heights.cells()[h.cells[0] as usize],
                        depth: ByMonth::ZERO,
                        volume: 0.0,
                        outflow: ByMonth::ZERO,
                        exit: natural[h.outlet as usize],
                    },
                    members: h.cells.clone(),
                    last: h.outlet,
                    inflow: [0.0; 12],
                    full: true,
                }
            })
            .collect();
        let mut member_of = hollow_of;
        let mut order = downstream_order(&down);
        let (mut flow, mut river) = carry(heights, &sea, &down, &order, &member_of, &mut working, &hollows, budget, rules, true);

        if working.iter().any(|w| !w.full) {
            for (w, hollow) in working.iter_mut().zip(&hollows) {
                w.inflow = [0.0; 12];
                if w.full {
                    continue;
                }
                for i in &hollow.cells {
                    down[*i as usize] = natural[*i as usize];
                    member_of[*i as usize] = NONE;
                }
                // The way out from the bottom, turned to lead in.
                let (mut at, mut to) = (hollow.cells[0], NONE);
                loop {
                    let next = std::mem::replace(&mut down[at as usize], to);
                    if at == hollow.outlet || next == NONE {
                        break;
                    }
                    (to, at) = (at, next);
                }
                w.last = hollow.cells[0];
                w.basin.exit = NONE;
            }
            for (id, w) in working.iter().enumerate().filter(|(_, w)| !w.full) {
                for i in &w.members {
                    member_of[*i as usize] = id as u32;
                    down[*i as usize] = if *i == w.last { NONE } else { w.last };
                }
            }
            order = downstream_order(&down);
            (flow, river) = carry(heights, &sea, &down, &order, &member_of, &mut working, &hollows, budget, rules, false);
        }

        let mut basins: Vec<Basin> = working.into_iter().map(|w| w.basin).collect();
        basins.sort_by_key(|b| (std::cmp::Reverse(b.cells.len()), b.cells[0]));
        let mut basin_of = vec![NONE; down.len()];
        for (id, basin) in basins.iter().enumerate() {
            basin.cells.iter().for_each(|i| basin_of[*i as usize] = id as u32);
        }
        // What was taken to be under a lake that proved smaller carries no river.
        for (i, member) in member_of.iter().enumerate() {
            river[i] &= *member == NONE;
        }
        Flow { down, order, flow, river, sea, basins, basin_of }
    }
}

/// Goes over every cell once, upstream before downstream. The first time (`deciding`) each
/// hollow is found to be full or not.
fn carry(
    heights: &Field<f32>,
    sea: &[u32],
    down: &[u32],
    order: &[u32],
    member_of: &[u32],
    working: &mut [Working],
    hollows: &[Hollow],
    budget: &Budget,
    rules: &Rules,
    deciding: bool,
) -> (Vec<[f32; 12]>, Vec<bool>) {
    let side = heights.side();
    let cell_area = heights.cell().powi(2);
    // Cubic metres a second from a millimetre a month on one cell.
    let rate = (cell_area / 1000.0 / MONTH) as f32;
    let mut flow = vec![[0.0f32; 12]; down.len()];
    let mut river = vec![false; down.len()];
    for &i in order {
        let here = i as usize;
        if sea[here] != NONE {
            continue;
        }
        let member = member_of[here];
        if member != NONE {
            let w = &mut working[member as usize];
            if i != w.last {
                continue;
            }
            if deciding {
                w.full = decide(&hollows[member as usize], w, budget, cell_area);
                if !w.full {
                    let inflow = with_runoff_of(&w.inflow, w.members.iter(), budget, rate);
                    settle_closed(heights, &hollows[member as usize], w, &inflow, budget, rules, cell_area);
                    // Only what is joined to the deepest place by water.
                    w.members = joined(heights, &w.basin.cells, w.basin.level);
                }
            } else if !w.full {
                let inflow = with_runoff_of(&w.inflow, std::iter::empty(), budget, rate);
                settle_closed(heights, &hollows[member as usize], w, &inflow, budget, rules, cell_area);
                w.basin.cells = joined(heights, &w.basin.cells, w.basin.level);
            }
            if w.full {
                fill(w, budget, rules, cell_area, heights);
                if w.basin.exit != NONE {
                    for m in 0..12 {
                        flow[w.basin.exit as usize][m] += w.basin.outflow.0[m];
                    }
                }
            }
            continue;
        }

        let to = down[here];
        let mut q = flow[here];
        let length = if to == NONE {
            heights.cell()
        } else {
            let straight = (to as usize % side == here % side) || (to as usize / side == here / side);
            heights.cell() * if straight { 1.0 } else { std::f64::consts::SQRT_2 }
        } as f32;
        let sinks = rules.seepage as f32 * budget.aridity[here] / 86_400.0;
        for m in 0..12 {
            q[m] += budget.runoff[here][m] * rate;
            let lost = sinks + budget.drying[here][m].max(0.0) / 1000.0 / MONTH as f32;
            q[m] = (q[m] - rules.width * q[m].sqrt() * length * lost).max(0.0);
        }
        let usual = mean(&q);
        // A river too low to count is dry to look at, but the trickle in its bed still goes
        // on to the next: or a great river would dry up because its brooks had.
        let mut seen = q;
        if usual >= rules.river_flow || (river[here] && usual >= rules.river_flow * rules.river_end) {
            river[here] = true;
            let dry = rules.dry_flow.max(rules.dry_share * usual);
            seen.iter_mut().filter(|q| **q < dry).for_each(|q| *q = 0.0);
        } else {
            river[here] = false;
        }
        flow[here] = seen;
        if to == NONE {
            continue;
        }
        river[to as usize] |= river[here] && sea[to as usize] == NONE;
        match member_of[to as usize] {
            NONE => (0..12).for_each(|m| flow[to as usize][m] += q[m]),
            lake => (0..12).for_each(|m| working[lake as usize].inflow[m] += q[m] as f64),
        }
    }
    (flow, river)
}

fn with_runoff_of<'a>(inflow: &[f64; 12], cells: impl Iterator<Item = &'a u32>, budget: &Budget, rate: f32) -> [f64; 12] {
    let mut out = *inflow;
    for i in cells {
        (0..12).for_each(|m| out[m] += (budget.runoff[*i as usize][m] * rate) as f64);
    }
    out
}

/// Whether a hollow gets as much water in a year as it would lose if it were full.
fn decide(hollow: &Hollow, w: &Working, budget: &Budget, cell_area: f64) -> bool {
    let gained: f64 = w.inflow.iter().sum::<f64>() * MONTH;
    let lost: f64 = hollow.cells.iter().map(|i| budget.drying[*i as usize].iter().sum::<f32>() as f64).sum::<f64>() / 1000.0 * cell_area;
    gained > lost
}

/// The seasons of a full lake: its level rises above the outlet until as much leaves as
/// comes in, and what leaves is evened out by the water held back.
fn fill(w: &mut Working, budget: &Budget, rules: &Rules, cell_area: f64, heights: &Field<f32>) {
    let area = w.basin.cells.len() as f64 * cell_area;
    let mut gain = w.inflow.map(|q| q * MONTH);
    for i in &w.basin.cells {
        (0..12).for_each(|m| gain[m] -= budget.drying[*i as usize][m] as f64 / 1000.0 * cell_area);
    }
    let usual = gain.iter().sum::<f64>().max(0.0) / 12.0;
    // Months of flow held back.
    let held = if usual > 0.0 { (rules.lake_surcharge * area / usual).min(1200.0) } else { 0.0 };
    let mut stored = held * usual;
    let mut out = [0.0; 12];
    for _ in 0..YEARS {
        let before = stored;
        for m in 0..12 {
            stored += gain[m];
            out[m] = stored.max(0.0) / (1.0 + held);
            stored -= out[m];
        }
        if (stored - before).abs() <= usual * 1e-3 {
            break;
        }
    }
    let deepest = w.basin.level - w.basin.floor;
    w.basin.kind = LakeKind::Fresh;
    w.basin.outflow = ByMonth(out.map(|o| (o / MONTH) as f32));
    w.basin.depth = ByMonth::steady(deepest);
    w.basin.volume = w.basin.cells.iter().map(|i| (w.basin.level - heights.cells()[*i as usize]).max(0.0) as f64 * cell_area).sum();
}

/// The seasons of a basin with no outflow: its water spreads until the air takes as much
/// as comes in.
fn settle_closed(
    heights: &Field<f32>,
    hollow: &Hollow,
    w: &mut Working,
    inflow: &[f64; 12],
    budget: &Budget,
    rules: &Rules,
    cell_area: f64,
) {
    let height = |k: usize| heights.cells()[hollow.cells[k] as usize] as f64;
    let count = hollow.cells.len();
    // What it holds when the water just reaches each cell in turn.
    let mut holds = Vec::with_capacity(count);
    let mut under = 0.0;
    for k in 0..count {
        if k > 0 {
            under += (height(k) - height(k - 1)) * k as f64 * cell_area;
        }
        holds.push(under);
    }
    let most = under + (hollow.spill as f64 - height(count - 1)).max(0.0) * count as f64 * cell_area;
    let covered = |volume: f64| holds.partition_point(|v| *v <= volume).max(1);
    let level = |volume: f64| {
        let k = covered(volume);
        height(k - 1) + (volume - holds[k - 1]) / (k as f64 * cell_area)
    };
    // The floor of a basin has one climate, near enough: that of its lowest cell.
    let drying = budget.drying[hollow.cells[0] as usize].map(|d| d as f64 / 1000.0);

    let yearly: f64 = inflow.iter().sum::<f64>() * MONTH;
    let taken = drying.iter().sum::<f64>().max(1e-6);
    let spread = (yearly / taken / cell_area) as usize;
    let mut volume = if spread == 0 { 0.0 } else { holds[spread.min(count - 1)] };
    let mut months = [0.0; 12];
    for _ in 0..YEARS {
        let before = volume;
        for m in 0..12 {
            for _ in 0..STEPS {
                volume += inflow[m] * MONTH / STEPS as f64;
                volume -= drying[m] * covered(volume) as f64 * cell_area / STEPS as f64;
                volume = volume.clamp(0.0, most);
            }
            months[m] = volume;
        }
        if (volume - before).abs() <= yearly * 1e-3 {
            break;
        }
    }
    let wet = rules.pan_wet * cell_area;
    let depth = months.map(|v| if v < wet { 0.0 } else { (level(v) - height(0)) as f32 });
    let highest = months.iter().copied().fold(0.0, f64::max);
    let dry_months = depth.iter().filter(|d| **d <= 0.0).count();
    w.basin.kind = match dry_months {
        0 => LakeKind::Salt,
        12 => LakeKind::Pan,
        _ => LakeKind::Seasonal,
    };
    w.basin.depth = ByMonth(depth);
    w.basin.volume = if dry_months == 12 { 0.0 } else { highest };
    w.basin.level = if dry_months == 12 { height(0) + 0.5 } else { level(highest) } as f32;
    w.basin.outflow = ByMonth::ZERO;
    w.basin.cells = hollow.cells.clone();
}
