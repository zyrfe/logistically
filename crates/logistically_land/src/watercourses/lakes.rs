//! Lakes: their shores drawn on the fine ground, and the ground graded to meet them.
use super::{LakeWater, Lookup, SurveyedLake, Watercourses, nearest, side, tuning::*};
use crate::noise::perlin;
use glam::DVec2;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap},
};

/// A lake as it lies in the ground.
#[derive(Clone, Debug, PartialEq)]
pub struct Lake {
    pub level: f32,
    pub water: LakeWater,
    /// The shore as closed rings, the outer one first.
    pub shore: Vec<Vec<DVec2>>,
    /// The box it lies in.
    pub(super) low: DVec2,
    pub(super) high: DVec2,
}

/// One side of a lake's outline.
#[derive(Clone, Copy, Debug)]
pub(super) struct Shore {
    pub from: DVec2,
    run: (f32, f32),
    over: f32,
    lake: u32,
}

impl Shore {
    pub fn to(&self) -> DVec2 {
        self.from + DVec2::new(f64::from(self.run.0), f64::from(self.run.1))
    }
}

/// Whether the line from `p` to `q` crosses the side from `a` to `b`. A side's own end
/// counts for one of the two sides that meet there and not the other.
fn crosses(p: DVec2, q: DVec2, a: DVec2, b: DVec2) -> bool {
    let line = q - p;
    let over = |v: DVec2| line.perp_dot(v - p) > 0.0;
    if over(a) == over(b) {
        return false;
    }
    let edge = b - a;
    let turned = line.perp_dot(edge);
    let t = (a - p).perp_dot(edge) / turned;
    (0.0..1.0).contains(&t)
}

impl Lake {
    pub(super) fn fit(height: &(dyn Fn(DVec2) -> f32 + Sync), seed: u32, surveyed: &SurveyedLake) -> Lake {
        let (level, shore) = settle(height, seed, surveyed).unwrap_or_else(|| (surveyed.level, surveyed.shore.clone()));
        let points = || shore.iter().flatten().copied();
        Lake {
            level,
            water: surveyed.water,
            low: points().fold(DVec2::INFINITY, DVec2::min),
            high: points().fold(DVec2::NEG_INFINITY, DVec2::max),
            shore,
        }
    }

    /// Whether a place is within the outline and on no island.
    pub fn holds(&self, at: DVec2) -> bool {
        if at.cmplt(self.low).any() || at.cmpgt(self.high).any() {
            return false;
        }
        let out = DVec2::new(self.high.x + 10.0, at.y + 0.123);
        self.sides().filter(|(a, b)| crosses(at, out, *a, *b)).count() % 2 == 1
    }

    /// The nearest place on the shore.
    pub(super) fn landing(&self, at: DVec2) -> DVec2 {
        self.sides()
            .map(|(a, b)| a + (b - a) * ((at - a).dot(b - a) / (b - a).length_squared().max(1e-9)).clamp(0.0, 1.0))
            .min_by(|p, q| p.distance_squared(at).total_cmp(&q.distance_squared(at)))
            .unwrap_or(at)
    }

    fn sides(&self) -> impl Iterator<Item = (DVec2, DVec2)> + '_ {
        self.shore.iter().flat_map(|ring| (0..ring.len()).map(move |k| (ring[k], ring[(k + 1) % ring.len()])))
    }

    pub(super) fn shores(&self, lake: u32) -> impl Iterator<Item = Shore> + '_ {
        self.sides().map(move |(a, b)| {
            let run = b - a;
            Shore { from: a, run: (run.x as f32, run.y as f32), over: (1.0 / run.length_squared().max(1e-6)) as f32, lake }
        })
    }
}

/// The lake as the fine ground holds it: its shore follows the ground at its level, and
/// where the ground would let it out it ends in a bar near its surveyed shore. Its level is
/// the surveyed one, or as high as such a bar can hold it if that is lower. None if there
/// would be hardly any lake.
fn settle(height: &(dyn Fn(DVec2) -> f32 + Sync), seed: u32, surveyed: &SurveyedLake) -> Option<(f32, Vec<Vec<DVec2>>)> {
    let sides: Vec<(DVec2, DVec2)> = surveyed
        .shore
        .iter()
        .filter(|ring| ring.len() > 2)
        .flat_map(|ring| (0..ring.len()).map(move |k| (ring[k], ring[(k + 1) % ring.len()])))
        .collect();
    let ends = || sides.iter().map(|s| s.0);
    let margin = BAR_OUT.0 + BAR_OUT.1 + 4.0 * SHORE_CELL;
    let (low, high) = (ends().reduce(DVec2::min)? - margin, ends().reduce(DVec2::max)? + margin);
    // A very great lake is looked at less finely.
    let cell = SHORE_CELL.max(((high.x - low.x) * (high.y - low.y) / SHORE_CELLS).sqrt());
    let (wide, deep) = (((high.x - low.x) / cell) as usize + 1, ((high.y - low.y) / cell) as usize + 1);
    let place = |i: usize| low + DVec2::new((i % wide) as f64, (i / wide) as f64) * cell;
    let round = |i: usize| {
        let (x, z) = (i % wide, i / wide);
        [(x > 0, i.wrapping_sub(1)), (x + 1 < wide, i + 1), (z > 0, i.wrapping_sub(wide)), (z + 1 < deep, i + wide)]
            .into_iter()
            .filter_map(|(on, j)| on.then_some(j))
    };

    // Metres outside the line a bar would lie on; less than nothing within it.
    let mut out: Vec<f32> = Vec::with_capacity(wide * deep);
    let mut inside: Vec<bool> = Vec::with_capacity(wide * deep);
    for i in 0..wide * deep {
        let at = place(i);
        let away = sides.iter().map(|(a, b)| {
            let run = *b - *a;
            at.distance(*a + run * ((at - *a).dot(run) / run.length_squared().max(1e-9)).clamp(0.0, 1.0))
        });
        let away = away.fold(f64::INFINITY, f64::min);
        let far = DVec2::new(high.x + 10.0, at.y + 0.123);
        inside.push(sides.iter().filter(|(a, b)| crosses(at, far, *a, *b)).count() % 2 == 1);
        let wander = f64::from(perlin(at.x / BAR_OUT.2, at.y / BAR_OUT.2, seed ^ 0x8A2));
        let line = BAR_OUT.0 + BAR_OUT.1 * wander.clamp(-1.0, 1.0);
        out.push((if inside[i] { -away } else { away } - line) as f32);
    }
    let ground: Vec<f32> = (0..wide * deep).map(|i| height(place(i))).collect();
    let start = (0..wide * deep).filter(|i| inside[*i]).min_by(|a, b| ground[*a].total_cmp(&ground[*b]))?;

    // Fill it from its deepest place until it would run out past the line of the bar.
    let mut level = ground[start];
    let mut queued = vec![false; wide * deep];
    let mut queue = BinaryHeap::from([Reverse((0i64, start))]);
    queued[start] = true;
    let key = |h: f32| (f64::from(h) * 1024.0) as i64;
    while let Some(Reverse((_, i))) = queue.pop() {
        if out[i] >= 0.0 || level >= surveyed.level {
            break;
        }
        level = level.max(ground[i]);
        for j in round(i) {
            if !std::mem::replace(&mut queued[j], true) {
                queue.push(Reverse((key(ground[j]), j)));
            }
        }
    }
    let level = surveyed.level.min(level + BAR);

    // What is under water, joined to the deepest place, and how far in height or on the
    // bar each place is from the water's edge.
    let edge = |i: usize| (ground[i] - level).max(out[i] * 0.1);
    let mut wet = vec![false; wide * deep];
    let mut next = vec![start];
    wet[start] = edge(start) < 0.0;
    while let Some(i) = next.pop() {
        for j in round(i) {
            if !wet[j] && edge(j) < 0.0 {
                wet[j] = true;
                next.push(j);
            }
        }
    }
    if wet.iter().filter(|w| **w).count() < 12 {
        return None;
    }
    let value = |i: usize| if wet[i] { edge(i).min(-1e-3) } else { edge(i).max(1e-3) };

    // The line round it, square by square between the places looked at, water on the left.
    let mut leads: BTreeMap<(usize, usize), (usize, usize)> = BTreeMap::new();
    for z in 0..deep - 1 {
        for x in 0..wide - 1 {
            let i = z * wide + x;
            let corners = [i, i + 1, i + 1 + wide, i + wide];
            let side = |k: usize| (corners[k].min(corners[(k + 1) % 4]), corners[k].max(corners[(k + 1) % 4]));
            let turns = |k: usize| (wet[corners[k]], wet[corners[(k + 1) % 4]]);
            // Out of the water over one side and into it again over the next that does.
            for k in (0..4).filter(|k| turns(*k) == (true, false)) {
                if let Some(back) = (1..4).map(|n| (k + n) % 4).find(|n| turns(*n) == (false, true)) {
                    leads.insert(side(k), side(back));
                }
            }
        }
    }
    let on = |(a, b): (usize, usize)| {
        let (va, vb) = (value(a), value(b));
        place(a).lerp(place(b), f64::from(va / (va - vb)).clamp(0.05, 0.95))
    };
    let mut rings: Vec<Vec<DVec2>> = Vec::new();
    while let Some((first, _)) = leads.first_key_value() {
        let first = *first;
        let (mut at, mut ring) = (first, Vec::new());
        while let Some(next) = leads.remove(&at) {
            ring.push(on(at));
            at = next;
        }
        if at != first || ring.len() < 10 {
            continue;
        }
        for _ in 0..2 {
            let old = ring.clone();
            for k in 0..old.len() {
                ring[k] = 0.5 * old[k] + 0.25 * (old[(k + old.len() - 1) % old.len()] + old[(k + 1) % old.len()]);
            }
        }
        rings.push(ring);
    }
    // The outer shore is the longest, and any others go round islands.
    rings.sort_by_key(|ring| Reverse(ring.len()));
    (!rings.is_empty()).then_some((level, rings))
}

impl Watercourses {
    /// The lake whose shore is nearest a place, or that it is in the middle of, and how far
    /// inside the shore it is; less than nothing outside. None far from any.
    pub(super) fn lake_at(&self, square: usize, at: DVec2) -> Option<(usize, f32)> {
        let shores = self.shore_lookup.list(square);
        let held = self.inside.partition_point(|i| (i.0 as usize) < square);
        let held = self.inside.get(held).filter(|i| i.0 as usize == square).map(|i| i.1);
        if shores.is_empty() {
            return held.map(|lake| (lake as usize, f32::INFINITY));
        }
        let mut best = (f32::INFINITY, 0);
        for n in shores {
            let shore = &self.shores[*n as usize];
            let (off, _) = nearest(at, shore.from, shore.run, shore.over);
            if off < best.0 {
                best = (off, shore.lake);
            }
        }
        // From the middle of the square to here, each side crossed is a step in or out.
        let Lookup { side, .. } = self.shore_lookup;
        let (i, j) = (square as i32 % side, square as i32 / side);
        let middle = (DVec2::new(f64::from(i), f64::from(j)) + 0.5) * LOOKUP - self.half;
        let sides = shores.iter().map(|n| &self.shores[*n as usize]).filter(|s| s.lake == best.1);
        let crossed = sides.filter(|s| crosses(middle, at, s.from, s.to())).count();
        let inside = (held == Some(best.1)) != (crossed % 2 == 1);
        Some((best.1 as usize, if inside { best.0 } else { -best.0 }))
    }

    /// Lays the ground below the lake's level within its shore and above it without, with
    /// both meeting the level at the shore itself.
    pub(super) fn carve_lakes(&self, square: usize, at: DVec2, ground: f32) -> f32 {
        let Some((lake, within)) = self.lake_at(square, at) else { return ground };
        let lake = &self.lakes[lake];
        if within >= 0.0 {
            let least = if lake.water == LakeWater::Pan { 0.2 } else { LAKE_DEPTH };
            ground.max(lake.level - side(within, SIDE, REACH, EASE)).min(lake.level - (within * LAKE_BED).min(least))
        } else {
            let out = -within;
            // The bank stands a little above the water, and falls away beyond as silt does.
            let rise = (out * 2.0 * LAKE_BED).min(1.0);
            ground.max(lake.level + rise - super::silt((out - LAKE_BANK).max(0.0), BAR_SLOPE, REACH, EASE)).min(lake.level + side(out, SIDE, REACH, EASE))
        }
    }
}
