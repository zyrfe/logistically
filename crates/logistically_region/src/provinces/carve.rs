//! Cutting the map into governments, one border at a time.
//!
//! Each border cuts a piece of the map in two from edge to edge, so that no piece is ever
//! in parts or has another inside it, and neighbours share exactly the same line. An old
//! border is the cheapest way across over a coarse chart on which rivers cost least, then
//! the divides between their basins, then open country. A new one is ruled.
use glam::DVec2;
use logistically_core::{Ground, Rng};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

use super::courses::Courses;
use super::shape::{self, Outline};
use super::{BorderKind, Rules, Town};
use crate::waters::Waters;

/// A cut across a piece: its points, and what the piece of line leading to each follows.
/// The first point leads from nowhere and its kind means nothing.
pub(super) type Cut = Vec<(DVec2, BorderKind)>;

/// The map at the grain at which borders are chosen.
pub(super) struct Chart<'a> {
    rules: &'a Rules,
    ground: &'a (dyn Ground + Sync),
    courses: &'a Courses,
    half: f64,
    side: usize,
    cell: f64,
    dry: Vec<bool>,
    people: Vec<f64>,
    towns: &'a [Town],
    /// Cells beside the divide between two great basins.
    divide: Vec<bool>,
    /// Places on rivers: the river and the number of its point.
    marks: Vec<(u32, u32)>,
    /// For each mark the marks next to it on the water, with metres between.
    along: Vec<Vec<(u32, f64)>>,
    /// Marks near each cell's middle.
    near: Vec<Vec<u32>>,
}

/// A place on the edge of a piece where a border may begin or end.
struct Door {
    at: DVec2,
    /// If a river comes in here: the river, the first of its points inside, and whether it
    /// flows in.
    river: Option<(u32, usize, bool)>,
}

#[derive(PartialEq)]
struct Cost(f64);

impl Eq for Cost {}
impl PartialOrd for Cost {
    fn partial_cmp(&self, other: &Cost) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Cost {
    fn cmp(&self, other: &Cost) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0)
    }
}

const NOWHERE: u32 = u32::MAX;

/// Moves every point but the ends toward the middle of its neighbours, some times over.
fn smooth(line: &mut [DVec2], times: usize) {
    for _ in 0..times {
        let old = line.to_vec();
        for i in 1..line.len().saturating_sub(1) {
            line[i] = old[i] * 0.5 + (old[i - 1] + old[i + 1]) * 0.25;
        }
    }
}

/// Cells beside a divide between basins of at least so many cells, by letting water run
/// over the chart.
fn divides(heights: &[f32], dry: &[bool], side: usize, basin: f64) -> Vec<bool> {
    let n = heights.len();
    let round = |i: usize| {
        let (x, z) = ((i % side) as i64, (i / side) as i64);
        [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)].into_iter().filter_map(move |(dx, dz)| {
            let (a, b) = (x + dx, z + dz);
            (a >= 0 && b >= 0 && a < side as i64 && b < side as i64).then_some((b * side as i64 + a) as usize)
        })
    };
    // Flooded inward from the sea and the edge of the map, each cell drains to the one it
    // was reached from.
    let mut down = vec![NOWHERE; n];
    let mut seen = vec![false; n];
    let mut order = Vec::with_capacity(n);
    let mut waiting = BinaryHeap::new();
    for i in 0..n {
        let (x, z) = (i % side, i / side);
        if !dry[i] || x == 0 || z == 0 || x + 1 == side || z + 1 == side {
            seen[i] = true;
            waiting.push(Reverse((Cost(heights[i] as f64), i as u32)));
        }
    }
    while let Some(Reverse((Cost(level), i))) = waiting.pop() {
        order.push(i as usize);
        for j in round(i as usize) {
            if !seen[j] {
                seen[j] = true;
                down[j] = i;
                waiting.push(Reverse((Cost(level.max(heights[j] as f64)), j as u32)));
            }
        }
    }
    let mut drained: Vec<f64> = dry.iter().map(|d| f64::from(u8::from(*d))).collect();
    let mut greats_above = vec![0u8; n];
    for &i in order.iter().rev() {
        if down[i] != NOWHERE {
            drained[down[i] as usize] += drained[i];
            if drained[i] >= basin {
                greats_above[down[i] as usize] += 1;
            }
        }
    }
    // A great stream keeps its name until it meets another; every slope takes the name of
    // the stream it feeds. Slopes that feed none share the name nought.
    let mut name = vec![0u32; n];
    for &i in &order {
        name[i] = if !dry[i] {
            0
        } else if drained[i] >= basin {
            if down[i] == NOWHERE || !dry[down[i] as usize] || greats_above[down[i] as usize] > 1 { i as u32 + 1 } else { name[down[i] as usize] }
        } else if down[i] == NOWHERE {
            0
        } else {
            name[down[i] as usize]
        };
    }
    (0..n).map(|i| dry[i] && drained[i] < basin && round(i).any(|j| dry[j] && name[j] != name[i])).collect()
}

impl<'a> Chart<'a> {
    pub fn new(ground: &'a (dyn Ground + Sync), waters: &dyn Waters, courses: &'a Courses, towns: &'a [Town], half: f64, rules: &'a Rules) -> Chart<'a> {
        let side = rules.chart;
        let cell = 2.0 * half / side as f64;
        let at = |i: usize| DVec2::new((i % side) as f64 + 0.5, (i / side) as f64 + 0.5) * cell - half;
        let count = side * side;
        let heights: Vec<f32> = (0..count).map(|i| ground.height(at(i).x, at(i).y)).collect();
        let dry: Vec<bool> = (0..count).map(|i| !ground.is_water(at(i).x, at(i).y) && !waters.is_water(at(i))).collect();
        let divide = divides(&heights, &dry, side, rules.basin / (cell * cell));
        let mut chart = Chart {
            rules,
            ground,
            courses,
            half,
            side,
            cell,
            dry,
            people: vec![0.0; count],
            towns,
            divide,
            marks: Vec::new(),
            along: Vec::new(),
            near: vec![Vec::new(); count],
        };
        for town in towns {
            if let Some(i) = chart.index(town.at) {
                chart.people[i] += town.people;
            }
        }
        chart.mark_rivers();
        chart
    }

    fn index(&self, at: DVec2) -> Option<usize> {
        let p = (at + self.half) / self.cell;
        let on = |v: f64| v >= 0.0 && v < self.side as f64;
        (on(p.x) && on(p.y)).then(|| p.y as usize * self.side + p.x as usize)
    }

    fn centre(&self, i: usize) -> DVec2 {
        DVec2::new((i % self.side) as f64 + 0.5, (i / self.side) as f64 + 0.5) * self.cell - self.half
    }

    fn mark_rivers(&mut self) {
        let rivers = &self.courses.rivers;
        // The points of each river that must be marks, because another joins there.
        let mut joints: Vec<Vec<usize>> = vec![Vec::new(); rivers.len()];
        let great = |r: usize| rivers[r].flow.iter().copied().fold(0.0, f32::max) >= self.rules.border_flow;
        for (r, river) in rivers.iter().enumerate() {
            let (Some(into), Some(end)) = (river.joins, river.points.last()) else { continue };
            if great(r) && into < rivers.len() {
                let nearest = (0..rivers[into].points.len())
                    .min_by(|a, b| rivers[into].points[*a].distance_squared(*end).total_cmp(&rivers[into].points[*b].distance_squared(*end)));
                joints[into].extend(nearest);
            }
        }
        let mut last_of = vec![NOWHERE; rivers.len()];
        let mut mark_at = std::collections::BTreeMap::new();
        for (r, river) in rivers.iter().enumerate() {
            if !great(r) {
                continue;
            }
            let mut previous: Option<u32> = None;
            let (mut run, mut since) = (0.0, f64::INFINITY);
            for k in 0..river.points.len() {
                let step = if k > 0 { river.points[k].distance(river.points[k - 1]) } else { 0.0 };
                run += step;
                since += step;
                let last = k + 1 == river.points.len();
                if river.flow[k] < self.rules.border_flow || !(since >= 0.5 * self.cell || last || joints[r].contains(&k)) {
                    continue;
                }
                let id = self.marks.len() as u32;
                self.marks.push((r as u32, k as u32));
                self.along.push(Vec::new());
                mark_at.insert((r, k), id);
                if let Some(p) = previous {
                    self.along[p as usize].push((id, run));
                    self.along[id as usize].push((p, run));
                }
                previous = Some(id);
                last_of[r] = id;
                (run, since) = (0.0, 0.0);
            }
        }
        for (r, river) in rivers.iter().enumerate() {
            let (Some(into), Some(end)) = (river.joins, river.points.last()) else { continue };
            if !great(r) || into >= rivers.len() || last_of[r] == NOWHERE {
                continue;
            }
            let met = joints[into].iter().min_by(|a, b| {
                rivers[into].points[**a].distance_squared(*end).total_cmp(&rivers[into].points[**b].distance_squared(*end))
            });
            if let Some(&other) = met.and_then(|k| mark_at.get(&(into, *k))) {
                let run = end.distance(self.place(self.cells() + other as usize));
                self.along[last_of[r] as usize].push((other, run));
                self.along[other as usize].push((last_of[r], run));
            }
        }
        for m in 0..self.marks.len() {
            let at = self.place(self.cells() + m);
            let Some(i) = self.index(at) else { continue };
            let (x, z) = ((i % self.side) as i64, (i / self.side) as i64);
            for (dx, dz) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (a, b) = (x + dx, z + dz);
                if a >= 0 && b >= 0 && a < self.side as i64 && b < self.side as i64 {
                    self.near[(b * self.side as i64 + a) as usize].push(m as u32);
                }
            }
        }
    }

    fn cells(&self) -> usize {
        self.side * self.side
    }

    /// Where a node is: the cells first, then the marks on rivers.
    fn place(&self, node: usize) -> DVec2 {
        if node < self.cells() {
            self.centre(node)
        } else {
            let (r, k) = self.marks[node - self.cells()];
            self.courses.rivers[r as usize].points[k as usize]
        }
    }

    /// Square metres of dry land and people in the towns inside a ring.
    pub fn measure(&self, ring: &[DVec2]) -> (f64, f64) {
        let outline = Outline::new(ring.to_vec());
        let mut sum = (0.0, 0.0);
        for i in 0..self.cells() {
            if (self.dry[i] || self.people[i] > 0.0) && outline.contains(self.centre(i)) {
                sum.0 += if self.dry[i] { self.cell * self.cell } else { 0.0 };
                sum.1 += self.people[i];
            }
        }
        sum
    }

    /// The way from a door to every node inside a piece: cost and the node before.
    fn spread(&self, door: &Door, open: &[bool], ring: &[DVec2]) -> (Vec<f64>, Vec<u32>) {
        let nodes = self.cells() + self.marks.len();
        let mut cost = vec![f64::INFINITY; nodes];
        let mut before = vec![NOWHERE; nodes];
        let mut waiting = BinaryHeap::new();
        let mut start = |node: usize, c: f64, waiting: &mut BinaryHeap<Reverse<(Cost, u32)>>| {
            if open[node] && c < cost[node] {
                cost[node] = c;
                waiting.push(Reverse((Cost(c), node as u32)));
            }
        };
        match door.river {
            Some((r, first, inward)) => {
                let mark = (0..self.marks.len()).filter(|m| self.marks[*m].0 == r && if inward { self.marks[*m].1 as usize >= first } else { self.marks[*m].1 as usize <= first });
                let next = if inward { mark.min_by_key(|m| self.marks[*m].1) } else { mark.max_by_key(|m| self.marks[*m].1) };
                if let Some(m) = next {
                    start(self.cells() + m, self.rules.river_cost * door.at.distance(self.place(self.cells() + m)), &mut waiting);
                }
            }
            None => {
                let p = (door.at + self.half) / self.cell - 0.5;
                for z in (p.y - 1.5).ceil() as i64..=(p.y + 1.5).floor() as i64 {
                    for x in (p.x - 1.5).ceil() as i64..=(p.x + 1.5).floor() as i64 {
                        if x < 0 || z < 0 || x >= self.side as i64 || z >= self.side as i64 {
                            continue;
                        }
                        let i = (z * self.side as i64 + x) as usize;
                        let to = self.centre(i);
                        let from = door.at.lerp(to, 1e-3);
                        if open[i] && !shape::edges(ring).any(|(a, b)| shape::crossing(from, to, a, b).is_some()) {
                            start(i, door.at.distance(to), &mut waiting);
                        }
                    }
                }
            }
        }
        while let Some(Reverse((Cost(c), node))) = waiting.pop() {
            let node = node as usize;
            if c > cost[node] {
                continue;
            }
            let mut try_to = |next: usize, step: f64| {
                if open[next] && c + step < cost[next] {
                    cost[next] = c + step;
                    before[next] = node as u32;
                    waiting.push(Reverse((Cost(c + step), next as u32)));
                }
            };
            if node >= self.cells() {
                let m = node - self.cells();
                for (other, run) in &self.along[m] {
                    try_to(self.cells() + *other as usize, run * self.rules.river_cost);
                }
                let here = self.place(node);
                if let Some(i) = self.index(here) {
                    let (x, z) = ((i % self.side) as i64, (i / self.side) as i64);
                    for (dx, dz) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
                        let (a, b) = (x + dx, z + dz);
                        if a >= 0 && b >= 0 && a < self.side as i64 && b < self.side as i64 {
                            let i = (b * self.side as i64 + a) as usize;
                            try_to(i, self.centre(i).distance(here) + self.cell);
                        }
                    }
                }
            } else {
                let (x, z) = ((node % self.side) as i64, (node / self.side) as i64);
                for (dx, dz) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                    let (a, b) = (x + dx, z + dz);
                    if a < 0 || b < 0 || a >= self.side as i64 || b >= self.side as i64 {
                        continue;
                    }
                    let next = (b * self.side as i64 + a) as usize;
                    let step = self.cell * ((dx * dx + dz * dz) as f64).sqrt();
                    let rate = |i: usize| {
                        if !self.dry[i] {
                            self.rules.sea_cost
                        } else if self.divide[i] {
                            self.rules.divide_cost
                        } else {
                            1.0
                        }
                    };
                    try_to(next, step * 0.5 * (rate(node) + rate(next)));
                }
                for &m in &self.near[node] {
                    try_to(self.cells() + m as usize, self.place(self.cells() + m as usize).distance(self.centre(node)) + self.cell);
                }
            }
        }
        (cost, before)
    }

    fn doors(&self, ring: &[DVec2]) -> Vec<Door> {
        let mut doors = Vec::new();
        let round: f64 = shape::edges(ring).map(|(a, b)| a.distance(b)).sum();
        let step = round / self.rules.doors as f64;
        let mut due = 0.5 * step;
        for (a, b) in shape::edges(ring) {
            let length = a.distance(b);
            while due < length {
                doors.push(Door { at: a.lerp(b, due / length), river: None });
                due += step;
            }
            due -= length;
        }
        let outline = Outline::new(ring.to_vec());
        for (r, river) in self.courses.rivers.iter().enumerate() {
            let great = |k: usize| river.flow[k] >= self.rules.border_flow;
            for k in 0..river.points.len() - 1 {
                if !great(k) && !great(k + 1) {
                    continue;
                }
                let (a, b) = (river.points[k], river.points[k + 1]);
                // Rivers that have come to the ring's own line run along it, not through it.
                let runs = outline.runs_in(a.min(b), a.max(b));
                for pair in runs.iter().flat_map(|run| run.windows(2)) {
                    if let Some((t, _)) = shape::crossing(a, b, pair[0], pair[1])
                        && t > 1e-6
                        && t < 1.0 - 1e-6
                    {
                        let (inward, outward) = (outline.contains(b), outline.contains(a));
                        if inward != outward {
                            let at = a.lerp(b, t);
                            doors.push(Door { at, river: Some((r as u32, if inward { k + 1 } else { k }, inward)) });
                        }
                    }
                }
            }
            // One that ends on the ring, because it joins a river that is a border.
            let last = river.points.len() - 1;
            if great(last) && last > 0 && outline.contains(river.points[last - 1]) {
                let end = river.points[last];
                let near = shape::edges(ring).map(|(a, b)| shape::nearest_on(a, b, end).0).min_by(|a, b| a.distance_squared(end).total_cmp(&b.distance_squared(end)));
                if let Some(at) = near.filter(|p| p.distance(end) < 1.0) {
                    doors.push(Door { at, river: Some((r as u32, last - 1, false)) });
                }
            }
        }
        doors
    }

    /// The nodes from one door to another, given how the first spreads.
    fn trail(&self, before: &[u32], end: usize) -> Vec<usize> {
        let mut nodes = vec![end];
        while before[nodes[nodes.len() - 1]] != NOWHERE {
            nodes.push(before[nodes[nodes.len() - 1]] as usize);
        }
        nodes.reverse();
        nodes
    }

    fn along_river(&self, out: &mut Cut, river: u32, from: usize, to: usize) {
        let points = &self.courses.rivers[river as usize].points;
        let kind = BorderKind::River(river);
        if from <= to {
            out.extend(points[from..=to].iter().map(|p| (*p, kind)));
        } else {
            out.extend(points[to..=from].iter().rev().map(|p| (*p, kind)));
        }
    }

    /// The border itself, from the nodes it goes by.
    fn draw(&self, from: &Door, nodes: &[usize], to: &Door) -> Cut {
        let mut cut: Cut = vec![(from.at, BorderKind::Ruled)];
        let mark = |node: usize| (node >= self.cells()).then(|| self.marks[node - self.cells()]);
        if let (Some((r, first, _)), Some((_, k))) = (from.river, mark(nodes[0])) {
            self.along_river(&mut cut, r, first, k as usize);
        }
        for (i, &node) in nodes.iter().enumerate() {
            let previous = if i > 0 { Some(nodes[i - 1]) } else { None };
            match (previous.and_then(mark), mark(node)) {
                (Some((r, j)), Some((s, k))) if r == s => self.along_river(&mut cut, r, j as usize, k as usize),
                (Some((r, _)), Some((s, _))) => cut.push((self.place(node), BorderKind::River(r.min(s)))),
                _ => {
                    let divide = |n: usize| n < self.cells() && self.divide[n];
                    let kind = if divide(node) || previous.is_some_and(divide) { BorderKind::Watershed } else { BorderKind::Ruled };
                    cut.push((self.place(node), kind));
                }
            }
        }
        if let (Some((r, first, _)), Some((_, k))) = (to.river, mark(nodes[nodes.len() - 1])) {
            self.along_river(&mut cut, r, k as usize, first);
            cut.push((to.at, BorderKind::River(r)));
        } else {
            cut.push((to.at, BorderKind::Ruled));
        }
        cut.dedup_by(|a, b| a.0.distance_squared(b.0) < 1e-8);

        // A short way over open ground between two divides goes with them; a long one is
        // ruled straight from end to end.
        let mut out: Cut = Vec::new();
        let mut k = 0;
        while k < cut.len() {
            let mut end = k + 1;
            while end < cut.len() && std::mem::discriminant(&cut[end].1) == std::mem::discriminant(&cut[k].1) {
                end += 1;
            }
            let run = &cut[k..end];
            let start = out.last().map_or(cut[0].0, |p| p.0);
            match run[0].1 {
                BorderKind::Ruled => {
                    let last = run[run.len() - 1];
                    let beside = |p: Option<&(DVec2, BorderKind)>| p.is_some_and(|p| p.1 == BorderKind::Watershed);
                    let short = start.distance(last.0) < 2.5 * self.cell && (beside(out.last()) || beside(cut.get(end)));
                    if out.is_empty() {
                        out.push(run[0]);
                    }
                    if run.len() > 1 || out.len() > 1 {
                        out.push((last.0, if short { BorderKind::Watershed } else { BorderKind::Ruled }));
                    }
                }
                BorderKind::Watershed => {
                    let mut line = vec![start];
                    line.extend(run.iter().map(|p| p.0));
                    let line = self.on_the_crest(line);
                    out.extend(line[1..].iter().map(|p| (*p, BorderKind::Watershed)));
                }
                BorderKind::River(_) => out.extend_from_slice(run),
            }
            k = end;
        }
        out.dedup_by(|a, b| a.0.distance_squared(b.0) < 1e-8);
        let points: Vec<DVec2> = out.iter().map(|p| p.0).collect();
        shape::without_loops(&points).into_iter().map(|(at, from)| (at, out[from].1)).collect()
    }

    /// A way from cell to cell along a divide, drawn over to the highest ground beside it.
    fn on_the_crest(&self, line: Vec<DVec2>) -> Vec<DVec2> {
        let length: f64 = line.windows(2).map(|p| p[0].distance(p[1])).sum();
        let count = ((length / (0.18 * self.cell)).round() as usize).max(2);
        let mut way = Vec::with_capacity(count + 1);
        let (mut k, mut done) = (0, 0.0);
        for i in 0..=count {
            let at = length * i as f64 / count as f64;
            while k + 2 < line.len() && done + line[k].distance(line[k + 1]) < at {
                done += line[k].distance(line[k + 1]);
                k += 1;
            }
            let step = line[k].distance(line[k + 1]).max(1e-9);
            way.push(line[k].lerp(line[k + 1], ((at - done) / step).clamp(0.0, 1.0)));
        }
        smooth(&mut way, 6);
        let moved: Vec<DVec2> = (0..=count)
            .map(|i| {
                if i == 0 || i == count {
                    return way[i];
                }
                let across = (way[i + 1] - way[i - 1]).perp().normalize_or_zero();
                // The ends stay where they are and the rest swings freely.
                let reach = 0.8 * self.cell * (i.min(count - i) as f64 / 6.0).min(1.0);
                let mut best = (f64::NEG_INFINITY, way[i]);
                for j in -8i32..=8 {
                    let off = reach * f64::from(j) / 8.0;
                    let at = way[i] + across * off;
                    let high = f64::from(self.ground.height(at.x, at.y)) - 25.0 * (off / self.cell).powi(2);
                    if high > best.0 {
                        best = (high, at);
                    }
                }
                best.1
            })
            .collect();
        way = moved;
        smooth(&mut way, 3);
        way
    }

    /// Whether a border stays inside the piece it cuts.
    fn stays_in(&self, cut: &Cut, outline: &Outline) -> bool {
        let n = cut.len();
        (1..n).all(|k| {
            let (mut a, mut b) = (cut[k - 1].0, cut[k].0);
            // The ends are on the ring and may touch it there.
            let back = |from: DVec2, to: DVec2| from + (to - from) * (2.0 / from.distance(to).max(4.0));
            if k == 1 {
                a = back(a, b);
            }
            if k == n - 1 {
                b = back(b, a);
            }
            outline.contains(a.lerp(b, 0.5))
                && !outline.runs_in(a.min(b), a.max(b)).iter().flat_map(|run| run.windows(2)).any(|p| shape::crossing(a, b, p[0], p[1]).is_some())
        })
    }

    /// Whether both sides of a cut have enough land to stand on their own.
    fn fair(&self, ring: &[DVec2], cut: &Cut, least: f64) -> Option<[Vec<DVec2>; 2]> {
        let line: Vec<DVec2> = cut.iter().map(|p| p.0).collect();
        shape::cut(ring, &line, 0.5).filter(|two| two.iter().all(|side| self.measure(side).0 >= least))
    }

    /// The best border along rivers and divides that leaves each side at least so many
    /// square metres of land.
    pub fn natural(&self, ring: &[DVec2], least: f64) -> Option<(Cut, [Vec<DVec2>; 2])> {
        let outline = Outline::new(ring.to_vec());
        let nodes = self.cells() + self.marks.len();
        let open: Vec<bool> = (0..nodes)
            .map(|node| {
                let at = self.place(node);
                let clear = if node < self.cells() { 0.4 * self.cell } else { 1.0 };
                outline.contains(at) && !outline.runs_in(at - clear, at + clear).iter().any(|run| shape::distance_to(run, at) < clear)
            })
            .collect();
        let doors = self.doors(ring);
        let whole = shape::area(ring);
        // Each door by itself, so on every thread there is: a country of many rivers has
        // hundreds of doors.
        let spreads = each(doors.len(), |i| self.spread(&doors[i], &open, ring));
        // Where the ways from each door begin: the only places to look for its meeting with
        // another's.
        let begins: Vec<Vec<usize>> = spreads.iter().map(|(cost, before)| (0..nodes).filter(|n| before[*n] == NOWHERE && cost[*n].is_finite()).collect()).collect();
        let meetings = each(doors.len(), |i| {
            let mut tries: Vec<(f64, usize, usize, usize)> = Vec::new();
            for j in i + 1..doors.len() {
                // Where the way from one door meets the first step of the way from the other.
                let (from, to) = (&spreads[i], &spreads[j]);
                let Some(end) = begins[j].iter().copied().filter(|n| from.0[*n].is_finite()).min_by(|a, b| (from.0[*a] + to.0[*a]).total_cmp(&(from.0[*b] + to.0[*b]))) else {
                    continue;
                };
                let mut line = vec![doors[i].at];
                line.extend(self.trail(&from.1, end).iter().map(|n| self.place(*n)));
                line.push(doors[j].at);
                let Some([one, _]) = shape::cut(ring, &line, 0.5) else { continue };
                let share = shape::area(&one) / whole;
                let even = 4.0 * share * (1.0 - share);
                if share > 0.05 && share < 0.95 {
                    tries.push(((from.0[end] + to.0[end]) / whole.sqrt() / (even * even), i, j, end));
                }
            }
            tries
        });
        let mut tries: Vec<_> = meetings.into_iter().flatten().collect();
        tries.sort_by(|a, b| a.0.total_cmp(&b.0));
        tries.into_iter().take(60).find_map(|(_, i, j, end)| {
            let cut = self.draw(&doors[i], &self.trail(&spreads[i].1, end), &doors[j]);
            if cut.len() < 2 || !self.stays_in(&cut, &outline) {
                return None;
            }
            let sides = self.fair(ring, &cut, least)?;
            Some((cut, sides))
        })
    }

    /// The best ruled border, along a parallel or a meridian.
    pub fn ruled(&self, ring: &[DVec2], least: f64, rng: &mut Rng) -> Option<(Cut, [Vec<DVec2>; 2])> {
        let (low, high) = shape::bounds(ring);
        let whole = shape::area(ring);
        let mut tries: Vec<(f64, Cut)> = Vec::new();
        for axis in 0..2 {
            for k in 0..13 {
                let share = 0.2 + 0.05 * (k as f64 + rng.range(-0.3, 0.3));
                let at = low + (high - low) * share;
                let (from, to) = if axis == 0 { (DVec2::new(at.x, low.y - 1.0), DVec2::new(at.x, high.y + 1.0)) } else { (DVec2::new(low.x - 1.0, at.y), DVec2::new(high.x + 1.0, at.y)) };
                let mut met: Vec<f64> = shape::edges(ring).filter_map(|(a, b)| shape::crossing(from, to, a, b)).map(|(t, _)| t).collect();
                met.sort_by(f64::total_cmp);
                for pair in met.windows(2) {
                    let (a, b) = (from.lerp(to, pair[0]), from.lerp(to, pair[1]));
                    if a.distance(b) < self.cell || !shape::contains(ring, a.lerp(b, 0.5)) {
                        continue;
                    }
                    let Some([one, _]) = shape::cut(ring, &[a, b], 0.5) else { continue };
                    let share = shape::area(&one) / whole;
                    if !(0.05..0.95).contains(&share) {
                        continue;
                    }
                    let even = 4.0 * share * (1.0 - share);
                    // Nobody rules a line through a town that is already there.
                    let towns = self.towns.iter().filter(|t| shape::nearest_on(a, b, t.at).0.distance(t.at) < self.rules.clear_of_towns).count();
                    let score = a.distance(b) / whole.sqrt() / (even * even) * rng.range(0.9, 1.1) + 0.3 * towns as f64;
                    tries.push((score, vec![(a, BorderKind::Ruled), (b, BorderKind::Ruled)]));
                }
            }
        }
        tries.sort_by(|a, b| a.0.total_cmp(&b.0));
        tries.into_iter().find_map(|(_, cut)| self.fair(ring, &cut, least).map(|sides| (cut, sides)))
    }
}

/// Works something out for each of so many, on every thread there is, in their order.
fn each<T: Send>(count: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(count.max(1));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut done: Vec<(usize, T)> = std::thread::scope(|scope| {
        let take = || {
            let mut mine = Vec::new();
            loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= count {
                    return mine;
                }
                mine.push((i, work(i)));
            }
        };
        let hands: Vec<_> = (0..threads).map(|_| scope.spawn(take)).collect();
        hands.into_iter().flat_map(|hand| hand.join().unwrap_or_else(|why| std::panic::resume_unwind(why))).collect()
    });
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, made)| made).collect()
}
