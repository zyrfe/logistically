//! Lakes: their shores drawn on the fine ground, and the ground graded to meet them.
use super::{LakeWater, Lookup, SurveyedLake, Watercourses, nearest, side, tuning::*};
use glam::DVec2;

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
    pub(super) fn fit(height: &(dyn Fn(DVec2) -> f32 + Sync), surveyed: &SurveyedLake) -> Lake {
        let shore: Vec<Vec<DVec2>> =
            surveyed.shore.iter().filter(|ring| ring.len() > 2).map(|ring| redraw(height, ring, surveyed.level)).collect();
        let points = || shore.iter().flatten().copied();
        Lake {
            level: surveyed.level,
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

/// Moves a surveyed ring to where the ground nearest it crosses the lake's level.
fn redraw(height: &(dyn Fn(DVec2) -> f32 + Sync), ring: &[DVec2], level: f32) -> Vec<DVec2> {
    let mut fine: Vec<DVec2> = Vec::new();
    for k in 0..ring.len() {
        let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
        let parts = (a.distance(b) / SHORE_SPACING).ceil().max(1.0) as usize;
        fine.extend((0..parts).map(|i| a.lerp(b, i as f64 / parts as f64)));
    }
    let count = fine.len();
    let around = |line: &[DVec2], k: usize, by: usize| (line[(k + count - by) % count], line[(k + by) % count]);
    let look = 25.0;
    let steps = (SHORE_MOVES / look) as i32;
    let mut moves: Vec<f64> = (0..count)
        .map(|k| {
            let (before, after) = around(&fine, k, 2.min(count / 3).max(1));
            let across = (after - before).normalize_or_zero().perp();
            let wet = |n: i32| height(fine[k] + across * (f64::from(n) * look)) < level;
            // The nearest place either way where wet ground meets dry.
            let here = wet(0);
            (1..=steps)
                .find_map(|n| [n, -n].into_iter().find(|n| wet(*n) != here))
                .map_or(0.0, |n| (f64::from(n) - 0.5 * f64::from(n.signum())) * look)
        })
        .collect();
    // Neighbours that were moved to different shores are drawn together.
    for _ in 0..4 {
        let old = moves.clone();
        for k in 0..count {
            moves[k] = 0.5 * old[k] + 0.25 * (old[(k + count - 1) % count] + old[(k + 1) % count]);
        }
    }
    (0..count)
        .map(|k| {
            let (before, after) = around(&fine, k, 2.min(count / 3).max(1));
            fine[k] + (after - before).normalize_or_zero().perp() * moves[k]
        })
        .collect()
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
            ground.max(lake.level - side(within)).min(lake.level - (within * LAKE_BED).min(least))
        } else {
            let out = -within;
            // The bank stands a little above the water, and falls away beyond as silt does.
            let rise = (out * 2.0 * LAKE_BED).min(1.0);
            ground.max(lake.level + rise - super::silt((out - LAKE_BANK).max(0.0))).min(lake.level + side(out))
        }
    }
}
