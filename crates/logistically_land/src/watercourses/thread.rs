//! Leads each surveyed river through the lowest ground near its line, and gives it levels.
//!
//! A river is found after the one it joins, so that it can end on that one's line. Rivers
//! that join rivers of the same order are found side by side on as many threads as there
//! are; where two of them want the same bed the earlier in the survey has it and the other
//! looks again, so the result does not hang on the number of threads.
use super::{River, RiverMouth, RiverPoint, SurveyedRiver, lakes::Lake, plain, tuning::*};
use crate::{noise::{perlin, smoothstep}, terrain::TileHasher};
use glam::DVec2;
use logistically_core::SEA_LEVEL;
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap},
    hash::BuildHasherDefault,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
};

type Cell = (i32, i32);
type CellMap<T> = HashMap<Cell, T, BuildHasherDefault<TileHasher>>;
type Height<'a> = &'a (dyn Fn(DVec2) -> f32 + Sync);

/// Cells along each side of a block of them.
const BLOCK: i32 = 16;
/// Metres the banks stand above the sea or a lake where a river meets it.
const LOW_BANK: f32 = 0.5;

/// The squares a river finds its way over, bent so that their lines run every way: a way
/// over straight ones goes by preference along the compass points.
#[derive(Clone, Copy)]
struct Cells {
    seed: u32,
}

impl Cells {
    fn bend(&self, n: usize, at: DVec2) -> DVec2 {
        let (size, by) = CELL_BENDS[n];
        let noise = |what: usize| f64::from(perlin(at.x / size, at.y / size, self.seed ^ (0x7C0 + 2 * n + what) as u32));
        DVec2::new(noise(0), noise(1)) * by
    }

    fn middle(&self, cell: Cell) -> DVec2 {
        let at = DVec2::new((f64::from(cell.0) + 0.5) * STEP, (f64::from(cell.1) + 0.5) * STEP);
        (0..CELL_BENDS.len()).fold(at, |at, n| at + self.bend(n, at))
    }

    fn of(&self, at: DVec2) -> Cell {
        let undo = |to: DVec2, n: usize| (0..8).fold(to, |at, _| 0.2 * at + 0.8 * (to - self.bend(n, at)));
        let at = (0..CELL_BENDS.len()).rev().fold(at, undo) / STEP;
        (at.x.floor() as i32, at.y.floor() as i32)
    }
}

pub(super) fn fit(height: Height, seed: u32, half: f64, surveyed: &[SurveyedRiver], lakes: &[Lake]) -> Vec<River> {
    let order_of = |mut n: usize| {
        let mut order = 0;
        while let RiverMouth::River(next) = surveyed[n].mouth
            && order < surveyed.len()
        {
            n = next;
            order += 1;
        }
        order
    };
    let mut orders: Vec<Vec<usize>> = Vec::new();
    for n in 0..surveyed.len() {
        let order = order_of(n);
        orders.resize_with(orders.len().max(order + 1), Vec::new);
        orders[order].push(n);
    }

    // How far down each river's surveyed line the first other joins it.
    let mut joined = vec![f64::INFINITY; surveyed.len()];
    for river in surveyed {
        if let (RiverMouth::River(parent), Some(end)) = (river.mouth, river.points.last()) {
            let mut along = 0.0;
            let mut best = (f64::INFINITY, 0.0);
            for pair in surveyed[parent].points.windows(2) {
                let run = pair[1].at - pair[0].at;
                let t = ((end.at - pair[0].at).dot(run) / run.length_squared().max(1e-9)).clamp(0.0, 1.0);
                let off = end.at.distance(pair[0].at + run * t);
                if off < best.0 {
                    best = (off, along + run.length() * t);
                }
                along += run.length();
            }
            joined[parent] = joined[parent].min(best.1);
        }
    }

    let mut done: Vec<Option<River>> = surveyed.iter().map(|_| None).collect();
    let mut beds: CellMap<u32> = CellMap::default();
    for mut waiting in orders {
        while !waiting.is_empty() {
            let finder = Finder { height, seed, cells: Cells { seed }, half, surveyed, lakes, joined: &joined, done: &done, beds: &beds };
            let found = side_by_side(&waiting, |n| {
                let river = finder.river(n);
                let cells = bed_cells(finder.cells, &river);
                (river, cells)
            });
            let mut again = Vec::new();
            let mut settled: Vec<u32> = Vec::new();
            for (n, (river, cells)) in waiting.into_iter().zip(found) {
                if cells.iter().any(|c| beds.get(c).is_some_and(|other| settled.contains(other))) {
                    again.push(n);
                    continue;
                }
                for cell in cells {
                    beds.entry(cell).or_insert(n as u32);
                }
                settled.push(n as u32);
                done[n] = Some(river);
            }
            waiting = again;
        }
    }
    done.into_iter().flatten().collect()
}

/// Does a piece of work for each of these on every processor there is, answers in order.
fn side_by_side<T: Send>(items: &[usize], work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(items.len());
    let next = AtomicUsize::new(0);
    let out: Mutex<Vec<Option<T>>> = Mutex::new(items.iter().map(|_| None).collect());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(k) else { break };
                    let made = work(*item);
                    out.lock().unwrap_or_else(PoisonError::into_inner)[k] = Some(made);
                }
            });
        }
    });
    out.into_inner().unwrap_or_else(PoisonError::into_inner).into_iter().flatten().collect()
}

/// The cells a river's own bed is in.
fn bed_cells(of: Cells, river: &River) -> Vec<Cell> {
    let mut cells = Vec::new();
    for pair in river.points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let wide = 0.5 * f64::from(a.width.max(b.width));
        let parts = (a.at.distance(b.at) / (0.7 * STEP)).ceil().max(1.0) as usize;
        let across = (b.at - a.at).normalize_or_zero().perp();
        let over = (wide / (0.7 * STEP)).ceil() as i32;
        for i in 0..=parts {
            let at = a.at.lerp(b.at, i as f64 / parts as f64);
            for j in -over..=over {
                cells.push(of.of(at + across * (wide * f64::from(j) / f64::from(over.max(1)))));
            }
        }
    }
    cells.sort_unstable();
    cells.dedup();
    cells
}

/// Sixteen by sixteen cells of the country beside a river's line.
struct Block {
    /// Metres down the surveyed line, or not a number too far from it.
    along: [f32; (BLOCK * BLOCK) as usize],
    /// Not a number until asked for.
    height: [f32; (BLOCK * BLOCK) as usize],
    /// How much farther than it is a step here counts.
    wind: [f32; (BLOCK * BLOCK) as usize],
    cost: [f32; (BLOCK * BLOCK) as usize],
    from: [Cell; (BLOCK * BLOCK) as usize],
}

/// Which stretch of the surveyed line is near each block, and the blocks looked at so far.
struct Corridor<'a> {
    cells: Cells,
    line: &'a [(DVec2, f64)],
    near: CellMap<Vec<u32>>,
    blocks: CellMap<usize>,
    made: Vec<Block>,
}

fn place(cell: Cell) -> (Cell, usize) {
    let block = (cell.0.div_euclid(BLOCK), cell.1.div_euclid(BLOCK));
    (block, (cell.1.rem_euclid(BLOCK) * BLOCK + cell.0.rem_euclid(BLOCK)) as usize)
}

impl<'a> Corridor<'a> {
    fn new(cells: Cells, line: &'a [(DVec2, f64)]) -> Self {
        let mut near: CellMap<Vec<u32>> = CellMap::default();
        let size = STEP * f64::from(BLOCK);
        for (k, pair) in line.windows(2).enumerate() {
            // The bends move a square by no more than all of them together.
            let bent: f64 = CELL_BENDS.iter().map(|b| b.1).sum();
            let reach = bent + if k + 2 == line.len() { STRAY_AT_END } else { STRAY };
            let (low, high) = (pair[0].0.min(pair[1].0) - reach, pair[0].0.max(pair[1].0) + reach);
            for z in (low.y / size).floor() as i32..=(high.y / size).floor() as i32 {
                for x in (low.x / size).floor() as i32..=(high.x / size).floor() as i32 {
                    near.entry((x, z)).or_default().push(k as u32);
                }
            }
        }
        Self { cells, line, near, blocks: CellMap::default(), made: Vec::new() }
    }

    fn block(&mut self, key: Cell) -> Option<usize> {
        if let Some(found) = self.blocks.get(&key) {
            return Some(*found);
        }
        let near = self.near.get(&key)?;
        const ALL: usize = (BLOCK * BLOCK) as usize;
        let mut block =
            Block { along: [f32::NAN; ALL], height: [f32::NAN; ALL], wind: [1.0; ALL], cost: [f32::INFINITY; ALL], from: [(0, 0); ALL] };
        let end = self.line[self.line.len() - 1];
        for (n, along) in block.along.iter_mut().enumerate() {
            let at = self.cells.middle((key.0 * BLOCK + n as i32 % BLOCK, key.1 * BLOCK + n as i32 / BLOCK));
            let mut best = f64::INFINITY;
            for k in near {
                let (a, b) = (self.line[*k as usize], self.line[*k as usize + 1]);
                let run = b.0 - a.0;
                let t = ((at - a.0).dot(run) / run.length_squared().max(1e-9)).clamp(0.0, 1.0);
                let off = at.distance(a.0 + run * t);
                if off < best {
                    best = off;
                    *along = (a.1 + (b.1 - a.1) * t) as f32;
                }
            }
            if best > STRAY && at.distance(end.0) > STRAY_AT_END {
                *along = f32::NAN;
            }
        }
        self.made.push(block);
        self.blocks.insert(key, self.made.len() - 1);
        Some(self.made.len() - 1)
    }

    fn forget_costs(&mut self) {
        self.made.iter_mut().for_each(|b| b.cost.fill(f32::INFINITY));
    }
}

/// Something that goes one way along a line, read between its points.
struct Falling(Vec<(f32, f32)>);

impl Falling {
    fn at(&self, along: f32) -> f32 {
        let points = &self.0;
        let after = points.partition_point(|p| p.0 <= along);
        if after == 0 {
            return points[0].1;
        }
        let Some(b) = points.get(after) else { return points[after - 1].1 };
        let a = points[after - 1];
        a.1 + (b.1 - a.1) * ((along - a.0) / (b.0 - a.0).max(1e-3))
    }
}

struct Finder<'a> {
    height: Height<'a>,
    seed: u32,
    cells: Cells,
    half: f64,
    surveyed: &'a [SurveyedRiver],
    lakes: &'a [Lake],
    joined: &'a [f64],
    done: &'a [Option<River>],
    beds: &'a CellMap<u32>,
}

/// What a river runs into, as far as its levels care: the lowest its banks and its water
/// may be there, and its bed.
#[derive(Clone, Copy)]
struct End {
    bank: f32,
    surface: f32,
    bed: f32,
    /// Half its width.
    half: f32,
}

impl Finder<'_> {
    fn river(&self, n: usize) -> River {
        let surveyed = &self.surveyed[n];
        let mut along = 0.0;
        let mut line: Vec<(DVec2, f64)> = Vec::with_capacity(surveyed.points.len());
        for (k, point) in surveyed.points.iter().enumerate() {
            if k > 0 {
                along += point.at.distance(surveyed.points[k - 1].at);
            }
            line.push((point.at, along));
        }
        let mut corridor = Corridor::new(self.cells, &line);
        let mut levels = Falling(surveyed.points.iter().zip(&line).map(|(p, l)| (l.1 as f32, p.bank)).collect());
        let mut path: Vec<Cell> = Vec::new();
        for _ in 0..ROUNDS {
            let found = self
                .way(n, &mut corridor, &levels, surveyed.mouth)
                // Nothing of the kind it runs into is near: make for the end of its line.
                .or_else(|| self.way(n, &mut corridor, &levels, RiverMouth::Nowhere))
                .unwrap_or_else(|| line.iter().map(|p| self.cells.of(p.0)).collect());
            if found == path {
                break;
            }
            path = found;
            let ground: Vec<f32> = path.iter().map(|c| (self.height)(self.cells.middle(*c))).collect();
            let mut far = 0.0f32;
            levels = Falling(
                path.iter()
                    .zip(falling(&ground))
                    .map(|(cell, level)| {
                        let (block, at) = place(*cell);
                        let along = corridor.block(block).map_or(f32::NAN, |b| corridor.made[b].along[at]);
                        far = far.max(along);
                        (far, level)
                    })
                    .collect(),
            );
        }
        self.finish(n, &line, &path, &mut corridor)
    }

    /// The least costly way from the source to where the river ends, cell by cell.
    fn way(&self, n: usize, corridor: &mut Corridor, levels: &Falling, mouth: RiverMouth) -> Option<Vec<Cell>> {
        let line = corridor.line;
        let end = line[line.len() - 1];
        let source = self.surveyed[n].from.map_or(line[0].0, |lake| self.lakes[lake].landing(line[0].0));
        let (start, last) = (self.cells.of(source), self.cells.of(end.0));
        corridor.forget_costs();
        let widths = self.surveyed[n].points.iter().map(|p| f64::from(p.width));
        let winds_over = WINDS_OVER + WINDS_WIDTHS * widths.sum::<f64>() / self.surveyed[n].points.len() as f64;
        let mut queue: BinaryHeap<Reverse<(u32, Cell)>> = BinaryHeap::new();
        let (block, at) = place(start);
        let block = corridor.block(block)?;
        corridor.made[block].cost[at] = 0.0;
        queue.push(Reverse((0, start)));
        while let Some(Reverse((cost, cell))) = queue.pop() {
            let cost = f32::from_bits(cost);
            let (key, at) = place(cell);
            let own = corridor.block(key)?;
            if cost > corridor.made[own].cost[at] {
                continue;
            }
            let place_of = self.cells.middle(cell);
            let near_end = place_of.distance(end.0) <= STRAY_AT_END;
            let there = match mouth {
                RiverMouth::Sea => near_end && corridor.made[own].height[at] < SEA_LEVEL,
                // The one it joins may have come to the sea already.
                RiverMouth::River(parent) => {
                    near_end && (self.beds.get(&cell) == Some(&(parent as u32)) || corridor.made[own].height[at] < SEA_LEVEL)
                }
                RiverMouth::Lake(lake) => near_end && self.lakes[lake].holds(place_of),
                RiverMouth::Nowhere => cell == last,
            };
            if there {
                let mut path = vec![cell];
                let mut cell = cell;
                while cell != start {
                    let (key, at) = place(cell);
                    cell = corridor.made[corridor.blocks[&key]].from[at];
                    path.push(cell);
                }
                path.reverse();
                return Some(path);
            }
            for (dx, dz) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
                let next = (cell.0 + dx, cell.1 + dz);
                let (next_key, at) = place(next);
                let block = if next_key == key { Some(own) } else { corridor.block(next_key) };
                let Some(block) = block.map(|b| &mut corridor.made[b]) else { continue };
                if block.along[at].is_nan() || block.cost[at] <= cost {
                    continue;
                }
                let there = self.cells.middle(next);
                if block.height[at].is_nan() {
                    block.height[at] = (self.height)(there);
                    let chance = perlin(there.x / winds_over, there.y / winds_over, self.seed ^ 0x71DE);
                    block.wind[at] = 1.0 + WINDS * (0.5 + chance).clamp(0.0, 1.0);
                }
                let above = block.height[at] - levels.at(block.along[at]);
                let bad = above.max(0.0) / CLIMB + (-above).max(0.0) / DIP;
                let run = there.distance(place_of) as f32;
                let taken = self.beds.contains_key(&next);
                let sum = cost + run * (1.0 + bad) * block.wind[at] + if taken { ANOTHERS_BED } else { 0.0 };
                if sum < block.cost[at] {
                    block.cost[at] = sum;
                    block.from[at] = cell;
                    queue.push(Reverse((sum.to_bits(), next)));
                }
            }
        }
        None
    }

    /// How many of a line's first points lie behind a crest its water could not cross: the
    /// river rises at the last such crest near its spring.
    fn head(&self, n: usize, line: &[(DVec2, f64)]) -> usize {
        let whole = line[line.len() - 1].1;
        let far = HEAD.min(0.5 * whole).min(self.joined[n] - STRAY_AT_END);
        let ground: Vec<f32> = line.iter().take_while(|p| p.1 < far).map(|p| (self.height)(p.0)).collect();
        // From below: the last place that stands well above somewhere higher up the line.
        let mut low = f32::INFINITY;
        let mut head = 0;
        let mut crest = (f32::NEG_INFINITY, 0);
        for (k, height) in ground.iter().enumerate() {
            if *height < low {
                low = *height;
                crest = (f32::NEG_INFINITY, k);
            }
            if *height > crest.0 {
                crest = (*height, k);
            }
            if crest.0 > low + CREST && crest.1 == k {
                head = k;
                // Hollows below this one are judged afresh.
                low = *height;
                crest = (f32::NEG_INFINITY, k);
            }
        }
        head
    }

    /// Lets a line swing from side to side as rivers do on flat ground. Gives it back with
    /// its ends where they were.
    fn swing(&self, mut line: Vec<(DVec2, f64, f64)>) -> Vec<(DVec2, f64)> {
        let count = line.len();
        // A river grows all at once where another joins it; its swings grow little by little.
        for _ in 0..40 {
            let old: Vec<f64> = line.iter().map(|p| p.2).collect();
            for k in 1..count - 1 {
                line[k].2 = 0.5 * old[k] + 0.25 * (old[k - 1] + old[k + 1]);
            }
        }
        let mut far = vec![0.0; count];
        for k in 1..count {
            far[k] = far[k - 1] + line[k].0.distance(line[k - 1].0);
        }
        let moves: Vec<DVec2> = line
            .iter()
            .map(|(at, _, width)| {
                let over = SWING_OVER.0 + SWING_OVER.1 * width;
                let most = (SWING.0 + SWING.1 * width).min(SWING.2);
                // Between the two sizes of swing nearest the right one, each double the last:
                // one noise stretched as the river widens would tear the line.
                let (mut doubled, mut more) = (0u32, over / SWING_OVER.0);
                while more >= 2.0 {
                    more *= 0.5;
                    doubled += 1;
                }
                let more = (more - 1.0).max(0.0);
                let noise = |what: u32| {
                    let of_size = |doubled: u32| {
                        let over = SWING_OVER.0 * f64::from(1u32 << doubled);
                        f64::from(perlin(at.x / over, at.y / over, self.seed ^ what))
                    };
                    of_size(doubled) * (1.0 - more) + of_size(doubled + 1) * more
                };
                DVec2::new(noise(0x5A17), noise(0x5A18)) * (1.6 * most)
            })
            .collect();
        let free: Vec<f64> = (0..count)
            .map(|k| {
                let ends = far[k].min(far[count - 1] - far[k]) / (0.5 * (SWING_OVER.0 + SWING_OVER.1 * line[k].2));
                let here = (self.height)(line[k].0) + SWING_CLIMB;
                let free = [1.0, 0.5, 0.25].into_iter().find(|s| (self.height)(line[k].0 + moves[k] * *s) <= here);
                free.unwrap_or(0.0) * ends.min(1.0)
            })
            .collect();
        // Eased in and out over a fair part of a swing, or the line would kink: the least
        // for some way round each point, and then the mean of that.
        let round = |k: usize| {
            let (mut low, mut high) = (k, k);
            let reach = 0.3 * (SWING_OVER.0 + SWING_OVER.1 * line[k].2);
            while low > 0 && far[k] - far[low - 1] <= reach {
                low -= 1;
            }
            while high + 1 < count && far[high + 1] - far[k] <= reach {
                high += 1;
            }
            low..=high
        };
        let least: Vec<f64> = (0..count).map(|k| free[round(k)].iter().copied().fold(1.0, f64::min)).collect();
        let share = (0..count).map(|k| {
            let near = &least[round(k)];
            if k == 0 || k + 1 == count { 0.0 } else { near.iter().sum::<f64>() / near.len() as f64 }
        });
        line.iter().zip(moves).zip(share).map(|(((at, along, _), by), share)| (*at + by * share, *along)).collect()
    }

    /// Lets a river widen and grow shallow as it comes to the sea, and go on over the sea's
    /// bed until that is the deeper, so that no channel is left to end in open water.
    fn open_out(&self, points: &mut Vec<RiverPoint>) {
        let mouth = points[points.len() - 1];
        let width = f64::from(mouth.width);
        let before = points[points.len() - 2].at;
        let mut heading = (mouth.at - before).normalize_or(DVec2::X);
        let step = (0.4 * width).clamp(40.0, 160.0);
        let most = MOUTH_OUT.0 + MOUTH_OUT.1 * width;
        let mut out = 0.0;
        while out < most {
            let last = points[points.len() - 1];
            // Toward the deepest water ahead, turning little by little.
            let ahead = |turn: f64| last.at + DVec2::from_angle(turn).rotate(heading) * (2.0 * step);
            let turn = [0.0, 0.25, -0.25].into_iter().min_by(|a, b| (self.height)(ahead(*a)).total_cmp(&(self.height)(ahead(*b))));
            heading = DVec2::from_angle(turn.unwrap_or(0.0)).rotate(heading);
            let at = last.at + heading * step;
            out += step;
            let ground = (self.height)(at);
            points.push(RiverPoint { at, along: last.along + step, ground, ..mouth });
            if ground < SEA_LEVEL - 2.0 * MOUTH_DEPTH && out > 0.5 * width {
                break;
            }
        }
        let end = points[points.len() - 1].along;
        let over = out + MOUTH_OVER * width;
        for p in points.iter_mut().rev().take_while(|p| end - p.along < over) {
            let near = smoothstep(0.0, 1.0, (1.0 - (end - p.along) / over) as f32);
            p.width *= 1.0 + (MOUTH_WIDENS - 1.0) * near * near;
            let shallow = (p.surface - MOUTH_DEPTH).max(p.bed);
            p.bed += (shallow - p.bed) * near;
            p.plain = p.plain.max(0.5 * p.width + PLAIN_LEAST);
        }
    }

    /// The finished river along a way.
    fn finish(&self, n: usize, survey: &[(DVec2, f64)], path: &[Cell], corridor: &mut Corridor) -> River {
        let surveyed = &self.surveyed[n];
        let whole = survey[survey.len() - 1].1;
        let mut far = 0.0f64;
        let mut line: Vec<(DVec2, f64)> = path
            .iter()
            .map(|cell| {
                let (key, at) = place(*cell);
                let along = corridor.block(key).map_or(f32::NAN, |b| corridor.made[b].along[at]);
                far = far.max(f64::from(along).min(whole));
                (self.cells.middle(*cell), far)
            })
            .collect();
        // The survey may know nothing of a bay that the line comes to first: it ends there.
        let dry = line.iter().rposition(|p| (self.height)(p.0) >= SEA_LEVEL).map_or(0, |k| k + 1);
        let drowned = dry + 1 < line.len() || (dry < line.len() && surveyed.mouth == RiverMouth::Sea);
        let mouth = if drowned { RiverMouth::Sea } else { surveyed.mouth };
        if drowned {
            line.truncate((dry + 1).max(2));
        }
        // Its true ends.
        match surveyed.from {
            Some(lake) => line.insert(0, (self.lakes[lake].landing(survey[0].0), 0.0)),
            None => line[0].1 = 0.0,
        }
        let mut into = None;
        match mouth {
            RiverMouth::River(parent) => {
                if let Some(parent) = &self.done[parent] {
                    let point = nearest_on(parent, line[line.len() - 1].0);
                    into = Some(End { bank: point.bank, surface: point.surface, bed: point.bed, half: 0.5 * point.width });
                    line.push((point.at, whole));
                }
            }
            RiverMouth::Sea => into = Some(End { bank: SEA_LEVEL + LOW_BANK, surface: SEA_LEVEL, bed: f32::NEG_INFINITY, half: 0.0 }),
            RiverMouth::Lake(lake) => {
                let level = self.lakes[lake].level;
                into = Some(End { bank: level + LOW_BANK, surface: level, bed: f32::NEG_INFINITY, half: 0.0 });
            }
            RiverMouth::Nowhere => line.push((survey[survey.len() - 1].0, whole)),
        }
        line.dedup_by(|b, a| b.0.distance(a.0) < 1.0);
        if line.len() == 1 {
            line.push((line[0].0 + DVec2::X, whole));
        }

        let at_survey = |along: f64, value: fn(&super::SurveyedPoint) -> f32| {
            let after = survey.partition_point(|p| p.1 <= along).clamp(1, survey.len() - 1);
            let t = ((along - survey[after - 1].1) / (survey[after].1 - survey[after - 1].1).max(1e-9)).clamp(0.0, 1.0);
            let (a, b) = (value(&surveyed.points[after - 1]), value(&surveyed.points[after]));
            a + (b - a) * t as f32
        };

        // Take out the corners of the cells, over about the river's own width.
        let mut widths: Vec<f64> = line.iter().map(|p| f64::from(at_survey(p.1, |p| p.width))).collect();
        for _ in 0..40 {
            let old = widths.clone();
            for k in 1..widths.len() - 1 {
                widths[k] = 0.5 * old[k] + 0.25 * (old[k - 1] + old[k + 1]);
            }
        }
        let passes: Vec<u32> = widths
            .iter()
            .map(|width| {
                let over = (0.6 * width / STEP).max(1.0);
                (2.0 * over * over + 2.0).min(100.0) as u32
            })
            .collect();
        for pass in 0..passes.iter().copied().max().unwrap_or(0) {
            let before = line.clone();
            for k in 1..line.len() - 1 {
                if pass < passes[k] {
                    line[k].0 = before[k].0 * 0.5 + (before[k - 1].0 + before[k + 1].0) * 0.25;
                }
            }
        }

        if surveyed.from.is_none() {
            let head = self.head(n, &line);
            line.drain(..head);
        }

        let line = self.swing(evenly(&line, |along| f64::from(at_survey(along, |p| p.width))));
        let mut along = 0.0;
        let mut points: Vec<RiverPoint> = Vec::with_capacity(line.len());
        for (k, (at, surveyed)) in line.iter().enumerate() {
            if k > 0 {
                along += at.distance(line[k - 1].0);
            }
            points.push(RiverPoint {
                at: *at,
                along,
                surveyed: *surveyed,
                bank: 0.0,
                surface: 0.0,
                bed: 0.0,
                width: at_survey(*surveyed, |p| p.width),
                plain: 0.0,
                ground: (self.height)(*at),
            });
        }

        // The ground under the whole width of a wide river, not under its middle alone.
        let ground: Vec<f32> = (0..points.len())
            .map(|k| {
                let p = points[k];
                if f64::from(p.width) < STEP {
                    return p.ground;
                }
                let (a, b) = (points[k.saturating_sub(1)].at, points[(k + 1).min(points.len() - 1)].at);
                let across = (b - a).normalize_or_zero().perp() * f64::from(0.4 * p.width);
                (p.ground + (self.height)(p.at + across) + (self.height)(p.at - across)) / 3.0
            })
            .collect();
        let mut banks = falling(&ground);
        let not_proud = |banks: &mut [f32]| {
            let mut low = f32::INFINITY;
            for (bank, ground) in banks.iter_mut().zip(&ground) {
                low = low.min(*bank).min(ground + PROUD);
                *bank = low;
            }
        };
        not_proud(&mut banks);
        // Without the steps where one level stretch gives way to the next, which would each
        // leave a mark on the valley's sides. A mean of what never rises never rises.
        for _ in 0..EVEN_OUT {
            let old = banks.clone();
            for k in 1..old.len() - 1 {
                banks[k] = 0.5 * old[k] + 0.25 * (old[k - 1] + old[k + 1]);
            }
        }
        // That leaves them in the air below a fall.
        not_proud(&mut banks);
        // A river is down at the level of a greater one by the time it reaches its bank.
        let length = points[points.len() - 1].along - f64::from(into.map_or(0.0, |end: End| end.half));
        if let Some(end) = into {
            for (bank, point) in banks.iter_mut().zip(&points) {
                let away = (length - point.along).max(0.0) as f32;
                *bank = bank.min(end.bank + away * (JOINS_AT + away / JOINS_STEEPER)).max(end.bank);
            }
        }
        if let Some(lake) = surveyed.from {
            let least = into.map_or(f32::NEG_INFINITY, |end| end.bank);
            let level = self.lakes[lake].level + LOW_BANK;
            banks.iter_mut().for_each(|bank| *bank = bank.min(level).max(least));
        }
        let (mut bed, mut surface) = (f32::INFINITY, f32::INFINITY);
        for (point, bank) in points.iter_mut().zip(banks) {
            let depth = at_survey(point.surveyed, |p| p.depth).max(0.1);
            let usual = at_survey(point.surveyed, |p| p.usual).clamp(0.0, depth);
            bed = bed.min(bank - depth);
            surface = surface.min(bed + usual);
            if let Some(end) = into {
                // It comes down to the water it runs into, and not over a step.
                let away = (length - point.along).max(0.0) as f32;
                let above = end.surface + away * (JOINS_AT + away / JOINS_STEEPER);
                surface = surface.min(above);
                bed = bed.min(above - usual.max(0.05));
            }
            point.bank = bank;
            point.bed = into.map_or(bed, |end| bed.max(end.bed));
            point.surface = into.map_or(surface, |end| surface.max(end.surface));
        }
        if let Some(lake) = surveyed.from {
            points[0].surface = points[0].surface.max(self.lakes[lake].level).min(points[0].bank);
        }
        let mut cuts: Vec<f32> = points.iter().map(|p| p.ground - p.bank).collect();
        for _ in 0..3 {
            let old = cuts.clone();
            for k in 0..cuts.len() {
                cuts[k] = 0.5 * old[k] + 0.25 * (old[k.saturating_sub(1)] + old[(k + 1).min(old.len() - 1)]);
            }
        }
        for (point, cut) in points.iter_mut().zip(cuts) {
            point.plain = plain(point.width, cut);
        }
        if mouth == RiverMouth::Sea {
            self.open_out(&mut points);
        }
        debug_assert!(points.iter().all(|p| p.at.abs().max_element() <= self.half * 1.1));
        River { points, from: surveyed.from, mouth, seasonal: surveyed.seasonal }
    }
}

/// The same line with its points as far apart as [`SPACING`] has them, and the width of the
/// river at each.
fn evenly(line: &[(DVec2, f64)], width: impl Fn(f64) -> f64) -> Vec<(DVec2, f64, f64)> {
    let space = |width: f64| (SPACING.0 + SPACING.1 * width).min(SPACING.2);
    let first = line[0];
    let mut out = vec![(first.0, first.1, width(first.1))];
    let mut due = space(out[0].2);
    for pair in line.windows(2) {
        let long = pair[0].0.distance(pair[1].0);
        let mut done = 0.0;
        while long - done >= due {
            done += due;
            let t = done / long;
            let along = pair[0].1 + (pair[1].1 - pair[0].1) * t;
            let width = width(along);
            out.push((pair[0].0.lerp(pair[1].0, t), along, width));
            due = space(width);
        }
        due -= long - done;
    }
    let last = line[line.len() - 1];
    let end = (last.0, last.1, width(last.1));
    // The last but one gives way to the end if it is close.
    if out.len() > 1 && out[out.len() - 1].0.distance(end.0) < 0.5 * space(end.2) {
        out.pop();
    }
    out.push(end);
    out
}

fn nearest_on(river: &River, at: DVec2) -> RiverPoint {
    let mut best = (f64::INFINITY, river.points[0]);
    for pair in river.points.windows(2) {
        let run = pair[1].at - pair[0].at;
        let t = ((at - pair[0].at).dot(run) / run.length_squared().max(1e-9)).clamp(0.0, 1.0);
        let off = at.distance(pair[0].at + run * t);
        if off < best.0 {
            best = (off, RiverPoint::between(&pair[0], &pair[1], t as f32));
        }
    }
    best.1
}

/// The line that never rises and lies nearest some heights, counting it as worse to stand
/// above the ground than below: over each level stretch, [`SILTED`] of the ground is lower.
pub(super) fn falling(ground: &[f32]) -> Vec<f32> {
    let level = |sorted: &[f32]| sorted[((sorted.len() - 1) as f32 * SILTED) as usize];
    let mut runs: Vec<Vec<f32>> = Vec::new();
    for height in ground {
        let mut run = vec![*height];
        while let Some(before) = runs.pop_if(|before| level(before) <= level(&run)) {
            let (mut into, more) = if before.len() < run.len() { (run, before) } else { (before, run) };
            for height in more {
                into.insert(into.partition_point(|h| *h < height), height);
            }
            run = into;
        }
        runs.push(run);
    }
    runs.iter().flat_map(|run| std::iter::repeat_n(level(run), run.len())).collect()
}
