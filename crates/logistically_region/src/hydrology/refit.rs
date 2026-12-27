//! Takes back rivers and lakes that have been fitted to ground finer than the survey saw.
use super::shores::area;
use super::{CoursePoint, Hydrology, Lake, LakeId, Mouth, RiverId, Watercourse};
use crate::waters::ByMonth;
use glam::DVec2;
use logistically_core::Ground;

/// Metres from its parent's line at which a tributary's end counts as on it.
const ON_THE_LINE: f64 = 0.5;
/// Metres between the places looked at to find how deep a lake is, and the most of them: a
/// great lake is looked at less finely.
const LOOK: f64 = 200.0;
const LOOKS: f64 = 250_000.0;
/// Metres of water left over the deepest place of a lake in a month when it has any.
const LEAST_WATER: f32 = 0.1;

/// A river's new line.
#[derive(Clone, PartialEq, Debug)]
pub struct Fitted {
    pub id: RiverId,
    /// Source first; at least two points. The last is the mouth: where the river joins a
    /// greater one, the confluence.
    pub points: Vec<FittedPoint>,
    pub mouth: FittedMouth,
}

/// What a river was found to run into.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum FittedMouth {
    /// What the survey has it run into.
    #[default]
    AsSurveyed,
    /// The sea: it comes to a bay that the survey did not see.
    Sea,
}

/// A lake's new shore.
#[derive(Clone, PartialEq, Debug)]
pub struct FittedLake {
    pub id: LakeId,
    /// Metres above the sea of the water in its highest month; for a pan, of the salt.
    pub level: f32,
    /// The shore at that level as closed rings, the last point joining the first: the outer
    /// shore, and then any islands.
    pub shore: Vec<Vec<DVec2>>,
}

/// One point of a river's new line.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FittedPoint {
    pub at: DVec2,
    /// Metres down the river's line as it was before, at the like place. The flow here is
    /// the flow there. The first may be more than nothing: the river then rises lower down.
    pub surveyed: f64,
    /// Metres above the sea of the bottom of the channel and of the top of the banks.
    pub bed: f32,
    pub bank: f32,
    /// Metres across between the banks.
    pub width: f32,
}

impl FittedPoint {
    fn sound(&self) -> bool {
        self.at.is_finite() && self.surveyed.is_finite() && self.bed.is_finite() && self.bank.is_finite() && self.width.is_finite() && self.width > 0.0
    }
}

impl Hydrology {
    /// Moves rivers to new lines. Every answer about places then goes by these: the rivers'
    /// points, what is near, what a line crosses and what is under water. What the water
    /// does is as surveyed: each point has the flow of the old line at the like place, and
    /// the depth that goes with it, and a river is seasonal if it was before. Distances down
    /// a river are measured along its new line, those at which others join it too.
    ///
    /// A river that comes to the sea on the way to another river or a lake ends there. What
    /// it brought is then missing from all the water below the place where it was to have
    /// run in. The channels stay as wide and as deep as they are.
    ///
    /// A river left out keeps its line, but if the one it joins has moved its last point is
    /// set on that one's new line. Lakes stay as they are, but see [`Hydrology::refit_lakes`],
    /// and so does the sea.
    ///
    /// Gives back the rivers it could not move, which keep their lines: those there are none
    /// of, or that come twice, have fewer than two points, or a point that is not a number.
    pub fn refit(&mut self, fitted: &[Fitted]) -> Vec<RiverId> {
        let mut refused = Vec::new();
        let mut moved = vec![false; self.rivers.len()];
        let mut sound = Vec::new();
        for line in fitted {
            let n = line.id.0 as usize;
            let good = line.points.len() >= 2 && line.points.iter().all(FittedPoint::sound);
            if !good || moved.get(n).is_none_or(|m| *m) {
                refused.push(line.id);
                continue;
            }
            moved[n] = true;
            sound.push(line);
        }
        // While distances down a river are still those of the survey.
        let mut strays = vec![false; self.rivers.len()];
        for line in &sound {
            let n = line.id.0 as usize;
            strays[n] = line.mouth == FittedMouth::Sea && self.rivers[n].mouth != Mouth::Sea;
        }
        if strays.contains(&true) {
            self.end_in_the_sea(&strays);
        }
        for line in sound {
            let n = line.id.0 as usize;
            self.rivers[n].points = follow(&self.rivers[n], &line.points);
        }
        if moved.contains(&true) {
            self.rejoin(&moved);
            self.index.set_rivers(&self.rivers, &self.rules);
        }
        refused
    }

    /// Gives lakes new shores and levels. What is within the shore is lake from then on and
    /// nothing else is; its area, its volume and its deepest place are measured on `ground`,
    /// which is to be the ground as the lake lies in it. Its water rises and falls through
    /// the year by as many metres as it did, and as much runs into it and out: a lake that
    /// has shrunk would lose less to the air, but that is not worked out again. It stays
    /// the kind of lake it was, joined to the same rivers.
    ///
    /// Gives back the lakes it could not change: those there are none of, or that come
    /// twice, or have no ring of three points or a number that is none. A lake left out
    /// stays as it is.
    pub fn refit_lakes(&mut self, fitted: &[FittedLake], ground: &dyn Ground) -> Vec<LakeId> {
        let mut refused = Vec::new();
        let mut moved = vec![false; self.lakes.len()];
        for new in fitted {
            let n = new.id.0 as usize;
            let sound = new.level.is_finite() && new.shore.iter().flatten().all(|p| p.is_finite());
            let shore: Vec<Vec<DVec2>> = new.shore.iter().filter(|ring| ring.len() > 2).cloned().collect();
            if !sound || shore.is_empty() || moved.get(n).is_none_or(|m| *m) {
                refused.push(new.id);
                continue;
            }
            fill(&mut self.lakes[n], new.level, shore, ground);
            moved[n] = true;
        }
        if moved.contains(&true) {
            self.index.set_lakes(&self.lakes, &moved);
        }
        refused
    }

    /// Ends some rivers in the sea, and takes what they brought out of all they ran into.
    fn end_in_the_sea(&mut self, strays: &[bool]) {
        let count = self.rivers.len();
        // Rivers by their numbers, and lakes by theirs after them; each before what it runs
        // into.
        let into = |water: &Hydrology, n: usize| match water.rivers.get(n) {
            Some(river) => match river.mouth {
                Mouth::River { id, along } => Some((id.0 as usize, along)),
                Mouth::Lake(id) => Some((count + id.0 as usize, 0.0)),
                _ => None,
            },
            None => water.lakes[n - count].outlet.map(|id| (id.0 as usize, 0.0)),
        };
        let mut waiting = vec![0; count + self.lakes.len()];
        for n in 0..waiting.len() {
            if let Some((to, _)) = into(self, n) {
                waiting[to] += 1;
            }
        }
        let mut order: Vec<usize> = (0..waiting.len()).filter(|n| waiting[*n] == 0).collect();
        let mut missing: Vec<Vec<(f64, [f32; 12])>> = vec![Vec::new(); waiting.len()];
        let mut done = 0;
        while done < order.len() {
            let n = order[done];
            done += 1;
            let mut joins = std::mem::take(&mut missing[n]);
            joins.sort_by(|a, b| a.0.total_cmp(&b.0));
            let to = into(self, n);
            let gone = match n.checked_sub(count) {
                None => {
                    let all = self.rivers[n].points.last().map_or([0.0; 12], |p| p.flow.0);
                    let gone = self.lose(n, &joins);
                    if strays[n] { all } else { gone }
                }
                Some(lake) => {
                    let lake = &mut self.lakes[lake];
                    let lost: f32 = joins.iter().map(|j| ByMonth(j.1).mean()).sum();
                    let share = if lost > 0.0 { (lost / lake.outflow.mean().max(1e-6)).min(1.0) } else { 0.0 };
                    let gone = lake.outflow.0.map(|q| q * share);
                    (0..12).for_each(|m| lake.outflow.0[m] -= gone[m]);
                    gone
                }
            };
            if let Some((to, along)) = to {
                if gone.iter().any(|q| *q > 0.0) {
                    missing[to].push((along, gone));
                }
                waiting[to] -= 1;
                if waiting[to] == 0 {
                    order.push(to);
                }
            }
        }
        for n in (0..count).filter(|n| strays[*n]) {
            let id = RiverId(n as u32);
            match std::mem::replace(&mut self.rivers[n].mouth, Mouth::Sea) {
                Mouth::River { id: parent, .. } => self.rivers[parent.0 as usize].joined_by.retain(|j| j.0 != id),
                Mouth::Lake(lake) => self.lakes[lake.0 as usize].fed_by.retain(|r| *r != id),
                _ => {}
            }
        }
    }

    /// Takes water out of a river from some places on, the furthest upstream first, and
    /// says how much of it would still have been there at its end.
    fn lose(&mut self, n: usize, joins: &[(f64, [f32; 12])]) -> [f32; 12] {
        let mut gone = [0.0f32; 12];
        if joins.is_empty() {
            return gone;
        }
        let mut joins = joins.iter().peekable();
        for point in &mut self.rivers[n].points {
            while let Some((_, more)) = joins.next_if(|j| j.0 <= point.along + ON_THE_LINE) {
                (0..12).for_each(|m| gone[m] += more[m]);
            }
            if gone.iter().all(|q| *q <= 0.0) {
                continue;
            }
            for m in 0..12 {
                // A river that dwindles on its way loses some of what is missing too.
                gone[m] = gone[m].min(point.flow.0[m]);
                point.flow.0[m] -= gone[m];
            }
            let dry = self.rules.dry_flow.max(self.rules.dry_share * point.flow.mean());
            point.flow.0.iter_mut().filter(|q| **q < dry).for_each(|q| *q = 0.0);
        }
        gone
    }

    /// Works out again where rivers join, wherever either of the two has moved.
    fn rejoin(&mut self, moved: &[bool]) {
        // Parents first: setting a river's end on another's line changes its own.
        let parent = |river: &Watercourse| if let Mouth::River { id, .. } = river.mouth { Some(id.0 as usize) } else { None };
        let mut joiners: Vec<Vec<usize>> = vec![Vec::new(); self.rivers.len()];
        let mut order: Vec<usize> = Vec::with_capacity(self.rivers.len());
        for (n, river) in self.rivers.iter().enumerate() {
            match parent(river) {
                Some(parent) => joiners[parent].push(n),
                None => order.push(n),
            }
        }
        let mut done = 0;
        while done < order.len() {
            let to = order[done];
            done += 1;
            order.extend(&joiners[to]);
            for n in std::mem::take(&mut joiners[to]) {
                if !moved[n] && !moved[to] {
                    continue;
                }
                let Some(end) = self.rivers[n].points.last().map(|p| p.at) else { continue };
                let (at, along) = nearest(&self.rivers[to].points, end);
                let points = &mut self.rivers[n].points;
                if let [.., before, last] = points.as_mut_slice()
                    && end.distance(at) > ON_THE_LINE
                {
                    last.at = at;
                    last.along = before.along + before.at.distance(at);
                }
                let id = RiverId(to as u32);
                self.rivers[n].mouth = Mouth::River { id, along };
                let own = RiverId(n as u32);
                if let Some(join) = self.rivers[to].joined_by.iter_mut().find(|j| j.0 == own) {
                    join.1 = along;
                }
            }
            self.rivers[to].joined_by.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        }
    }
}

/// The points of a river's new line, with the water of its old one.
fn follow(old: &Watercourse, line: &[FittedPoint]) -> Vec<CoursePoint> {
    let mut points: Vec<CoursePoint> = Vec::with_capacity(line.len());
    let mut surveyed: f64 = 0.0;
    for point in line {
        surveyed = surveyed.max(point.surveyed);
        let water = old.at(surveyed);
        let (along, bed, bank) = match points.last() {
            Some(p) => (p.along + p.at.distance(point.at), point.bed.min(p.bed), point.bank.min(p.bank)),
            None => (0.0, point.bed, point.bank),
        };
        points.push(CoursePoint { at: point.at, along, bed, bank, width: point.width, ..water });
    }
    points
}

/// Lays a lake out anew within a shore of at least one ring.
fn fill(lake: &mut Lake, level: f32, shore: Vec<Vec<DVec2>>, ground: &dyn Ground) {
    let ends = || shore.iter().flatten().copied();
    let (low, high) = (ends().fold(DVec2::INFINITY, DVec2::min), ends().fold(DVec2::NEG_INFINITY, DVec2::max));
    let step = LOOK.max(((high.x - low.x) * (high.y - low.y) / LOOKS).sqrt());
    let mut deepest: Option<(f32, DVec2)> = None;
    let (mut water, mut looks) = (0.0, 0u32);
    let mut z = low.y + 0.5 * step;
    while z < high.y {
        // Where the shore crosses this row: between each two of them is water.
        let mut cuts: Vec<f64> = Vec::new();
        for ring in &shore {
            for k in 0..ring.len() {
                let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                if (a.y > z) != (b.y > z) {
                    cuts.push(a.x + (b.x - a.x) * (z - a.y) / (b.y - a.y));
                }
            }
        }
        cuts.sort_by(f64::total_cmp);
        for pair in cuts.chunks_exact(2) {
            let mut x = pair[0] + 0.5 * step.min(pair[1] - pair[0]);
            while x < pair[1] {
                let floor = ground.height(x, z).min(level);
                if deepest.is_none_or(|d| floor < d.0) {
                    deepest = Some((floor, DVec2::new(x, z)));
                }
                water += f64::from(level - floor);
                looks += 1;
                x += step;
            }
        }
        z += step;
    }
    // The outer shore is the one round the most, and the others are islands in it.
    let areas: Vec<f64> = shore.iter().map(|ring| area(ring).abs()).collect();
    let most = areas.iter().copied().fold(0.0, f64::max);
    lake.area = (2.0 * most - areas.iter().sum::<f64>()).max(0.0);
    lake.volume = lake.area * water / f64::from(looks.max(1));
    let (floor, at) = deepest.unwrap_or((level, shore[0][0]));
    let (was, is) = (lake.depth.most(), level - floor);
    lake.depth = ByMonth(lake.depth.0.map(|d| if d > 0.0 { (is - (was - d)).max(LEAST_WATER) } else { 0.0 }));
    (lake.level, lake.floor, lake.at, lake.shore) = (level, floor, at, shore);
}

/// The nearest place on a line, and how far down the line it is.
fn nearest(points: &[CoursePoint], to: DVec2) -> (DVec2, f64) {
    let mut best = (f64::INFINITY, to, 0.0);
    for pair in points.windows(2) {
        let run = pair[1].at - pair[0].at;
        let t = ((to - pair[0].at).dot(run) / run.length_squared().max(1e-12)).clamp(0.0, 1.0);
        let at = pair[0].at + run * t;
        let off = at.distance_squared(to);
        if off < best.0 {
            best = (off, at, pair[0].along + (pair[1].along - pair[0].along) * t);
        }
    }
    (best.1, best.2)
}
