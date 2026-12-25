//! Long lots along rivers and lakes.
//!
//! A river is taken as a chain of straight reaches, each short enough that the bank keeps
//! near it. Within a reach the lots are strips at right angles to it, all parallel, as they
//! are in a seigneury, and only their fronts follow the bank. Where the river bends, two
//! reaches meet along the line that halves the bend: inside it the lots are cut short, and
//! outside it they fan out with a gore between. A gore or a corner less than half a lot wide
//! goes to the lot beside it, so that a slight bend leaves no slivers. Where a river comes back near itself its
//! reaches meet halfway, and a lesser river's lots begin where a greater one's end. So the
//! country of each reach is convex, holds its own stretch of river, and overlaps no other.
use glam::DVec2;

use super::Rules;
use crate::provinces::{Courses, Provinces, shape};

/// One straight reach of a front and the country that belongs to it.
#[derive(Clone, Debug)]
pub(super) struct Reach {
    /// The river or shore it is on: the greater have the lower number.
    course: u32,
    pub from: DVec2,
    to: DVec2,
    /// Unit vector down the reach; its `perp` is the first side.
    pub along: DVec2,
    pub length: f64,
    /// Metres across a lot, near the usual but so that a whole number fit.
    pub lot: f64,
    /// Rows of lots on each side.
    pub rows: usize,
    /// Metres from the middle of the river to its bank.
    bank: f64,
    /// The most that the front wanders from the reach, metres.
    wander: f64,
    /// How the lines on which it meets the reaches before and after lean: metres down the
    /// reach for each metre to the first side. `None` where the front ends.
    leans: [Option<f64>; 2],
    /// Whether the first side and the second are land.
    sides: [bool; 2],
    /// The front itself, with some of what comes before and after.
    front: Vec<DVec2>,
    /// The country it would have if no other were near; and what it has.
    base: Vec<DVec2>,
    pub domain: Vec<DVec2>,
    pub low: DVec2,
    pub high: DVec2,
}

impl Reach {
    /// A place in the reach's own terms: metres down it, and to its first side.
    pub fn place(&self, at: DVec2) -> DVec2 {
        let off = at - self.from;
        DVec2::new(off.dot(self.along), self.along.perp_dot(off))
    }

    pub fn point(&self, place: DVec2) -> DVec2 {
        self.from + self.along * place.x + self.along.perp() * place.y
    }

    pub fn contains(&self, at: DVec2) -> bool {
        at.cmpge(self.low).all() && at.cmple(self.high).all() && shape::contains(&self.domain, at)
    }

    /// How far to one side the water reaches at a distance down the reach.
    fn water(&self, down: f64, side: f64) -> f64 {
        let mut most = f64::NEG_INFINITY;
        for pair in self.front.windows(2) {
            let (a, b) = (self.place(pair[0]), self.place(pair[1]));
            if (a.x > down) != (b.x > down) {
                let v = a.y + (b.y - a.y) * (down - a.x) / (b.x - a.x);
                if v.abs() <= self.wander + 1.0 {
                    most = most.max(v * side);
                }
            }
        }
        if most.is_finite() { most + self.bank } else { self.bank }
    }

    /// The first and last lots of a row on one side, and how far the row runs down the reach
    /// from and to. The outermost lots have whatever is over.
    pub fn numbers(&self, side: f64, row: usize, depth: f64) -> ((i64, i64), (f64, f64)) {
        let deep = self.rows as f64 * depth;
        // How far the row goes past an end at the wider of its front and its back.
        let past = |lean: Option<f64>, way: f64| {
            let at = |v: f64| (lean.unwrap_or(0.0) * v * side * way).clamp(-self.length, deep);
            at(row as f64 * depth).max(at((row + 1) as f64 * depth))
        };
        let (before, after) = (past(self.leans[0], -1.0), past(self.leans[1], 1.0));
        let count = (self.length / self.lot).round() as i64;
        let first = -((before / self.lot).round() as i64);
        let last = count - 1 + (after / self.lot).round() as i64;
        let numbers = if first <= last { (first, last) } else { ((first + last).div_euclid(2), (first + last).div_euclid(2)) };
        (numbers, (-before, self.length + after))
    }

    /// The lot of a number in a row on one side (`1.0` or `-1.0`), before anything else
    /// has a claim on it. Empty where the water leaves too little.
    pub fn lot(&self, side: f64, row: usize, number: i64, depth: f64) -> Vec<DVec2> {
        let end = (row + 1) as f64 * depth;
        let start = row as f64 * depth;
        if !self.sides[usize::from(side < 0.0)] {
            return Vec::new();
        }
        let ((first, last), (from, to)) = self.numbers(side, row, depth);
        if number < first || number > last {
            return Vec::new();
        }
        let near: Vec<(f64, f64)> = (0..=4)
            .map(|k| {
                // The same sum for the last edge of one lot and the first of the next.
                let mut down = (number * 4 + k) as f64 * 0.25 * self.lot;
                if k == 0 && number == first {
                    down = down.min(from);
                } else if k == 4 && number == last {
                    down = down.max(to);
                }
                let water = self.water(down, side);
                (down, if row == 0 { water } else { water.max(start) }.min(end))
            })
            .collect();
        let mean = near.iter().map(|n| end - n.1).sum::<f64>() / 5.0;
        if mean < 0.15 * depth {
            return Vec::new();
        }
        let mut ring: Vec<DVec2> = Vec::with_capacity(7);
        let level = near.iter().all(|n| n.1 == start) && row > 0;
        for (k, (down, v)) in near.iter().enumerate() {
            if !level || k == 0 || k == 4 {
                ring.push(self.point(DVec2::new(*down, v * side)));
            }
        }
        ring.push(self.point(DVec2::new(near[4].0, end * side)));
        ring.push(self.point(DVec2::new(near[0].0, end * side)));
        for (on, out) in shape::faces(&self.domain) {
            ring = shape::clip(&ring, on, -out);
            if ring.is_empty() {
                break;
            }
        }
        ring
    }
}

/// Things sorted into squares of the map by the boxes round them.
#[derive(Clone, Debug)]
pub(super) struct Squares {
    half: f64,
    size: f64,
    side: usize,
    held: Vec<Vec<u32>>,
}

impl Squares {
    pub fn new(half: f64, size: f64) -> Squares {
        let side = ((2.0 * half / size).ceil() as usize).max(1);
        Squares { half, size: 2.0 * half / side as f64, side, held: vec![Vec::new(); side * side] }
    }

    fn range(&self, low: f64, high: f64) -> std::ops::RangeInclusive<usize> {
        let index = |v: f64| (((v + self.half) / self.size).floor().max(0.0) as usize).min(self.side - 1);
        index(low)..=index(high)
    }

    pub fn put(&mut self, low: DVec2, high: DVec2, what: u32) {
        for z in self.range(low.y, high.y) {
            for x in self.range(low.x, high.x) {
                self.held[z * self.side + x].push(what);
            }
        }
    }

    /// Everything in the squares a box touches, in order and each once.
    pub fn near(&self, low: DVec2, high: DVec2) -> Vec<u32> {
        let mut found: Vec<u32> = Vec::new();
        for z in self.range(low.y, high.y) {
            for x in self.range(low.x, high.x) {
                found.extend_from_slice(&self.held[z * self.side + x]);
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    pub fn at(&self, at: DVec2) -> &[u32] {
        &self.held[self.range(at.y, at.y).start() * self.side + self.range(at.x, at.x).start()]
    }
}

/// A line that keeps a lesser reach out of a greater one's country: a point on it and the
/// way the lesser lies. `None` if no line does.
fn apart(greater: &[DVec2], from: DVec2, to: DVec2) -> Option<(DVec2, DVec2)> {
    let mut best: Option<(f64, DVec2, DVec2)> = None;
    let mut offer = |gap: f64, on: DVec2, out: DVec2| {
        if best.is_none_or(|b| gap > b.0) {
            best = Some((gap, on, out));
        }
    };
    for (on, out) in shape::faces(greater) {
        offer((from - on).dot(out).min((to - on).dot(out)), on, out);
    }
    let across = (to - from).perp().normalize_or_zero();
    for out in [across, -across] {
        if let Some(on) = greater.iter().copied().max_by(|a, b| a.dot(out).total_cmp(&b.dot(out))) {
            offer((from - on).dot(out), on, out);
        }
    }
    best.filter(|b| b.0 > -1.0).map(|(_, on, out)| (on, out))
}

/// The line halfway between two pieces of line that do not touch, as [`apart`] gives it for
/// the first.
fn halfway(a: (DVec2, DVec2), b: (DVec2, DVec2)) -> Option<(DVec2, DVec2)> {
    if shape::crossing(a.0, a.1, b.0, b.1).is_some() {
        return None;
    }
    let pairs = [
        (a.0, shape::nearest_on(b.0, b.1, a.0).0),
        (a.1, shape::nearest_on(b.0, b.1, a.1).0),
        (shape::nearest_on(a.0, a.1, b.0).0, b.0),
        (shape::nearest_on(a.0, a.1, b.1).0, b.1),
    ];
    let (p, q) = pairs.into_iter().min_by(|x, y| x.0.distance_squared(x.1).total_cmp(&y.0.distance_squared(y.1)))?;
    Some((p.lerp(q, 0.5), (p - q).try_normalize()?))
}

/// The points at which a line is broken into reaches: as long as they can be while the line
/// keeps near.
fn breaks(points: &[DVec2], rules: &Rules) -> Vec<usize> {
    let mut out = vec![0];
    let mut from = 0;
    while from + 1 < points.len() {
        let mut end = from + 1;
        for next in from + 2..points.len() {
            let length = points[from].distance(points[next]);
            let near = points[from + 1..next].iter().all(|p| shape::nearest_on(points[from], points[next], *p).0.distance(*p) <= rules.wander);
            if length > rules.longest_reach || (!near && length > rules.shortest_reach && points[from].distance(points[end]) >= rules.shortest_reach) {
                break;
            }
            end = next;
        }
        out.push(end);
        from = end;
    }
    out
}

/// Every reach of the country, and where to find those near a place.
pub(super) fn lay_out(courses: &Courses, provinces: &Provinces, half: f64, rules: &Rules) -> (Vec<Reach>, Squares) {
    // Each front: its points, which run of them is great enough, its bank and its sides.
    let mut fronts: Vec<(Vec<DVec2>, f64, [bool; 2])> = Vec::new();
    for shore in &courses.shores {
        let area = shape::signed_area(shore);
        if area.abs() >= rules.front_lake {
            let mut points = shore.clone();
            points.push(shore[0]);
            fronts.push((points, 0.0, [area < 0.0, area > 0.0]));
        }
    }
    for river in &courses.rivers {
        for run in (0..river.points.len()).collect::<Vec<_>>().chunk_by(|a, b| (river.flow[*a] >= provinces.front_flow()) == (river.flow[*b] >= provinces.front_flow())) {
            if run.len() > 1 && river.flow[run[0]] >= provinces.front_flow() {
                let bank = run.iter().map(|k| f64::from(river.width[*k])).sum::<f64>() / run.len() as f64 / 2.0;
                fronts.push((run.iter().map(|k| river.points[*k]).collect(), bank, [true; 2]));
            }
        }
    }

    let mut reaches: Vec<Reach> = Vec::new();
    let mut bases = Squares::new(half, 8_192.0);
    let depth = rules.lot_depth();
    for (course, (points, bank, sides)) in fronts.iter().enumerate() {
        let first = reaches.len();
        let breaks = breaks(points, rules);
        for pair in breaks.windows(2) {
            let (mut from, mut to) = (points[pair[0]], points[pair[1]]);
            let Some(along) = (to - from).try_normalize() else { continue };
            let middle = from.lerp(to, 0.5);
            let rows = [along.perp(), -along.perp()]
                .into_iter()
                .filter_map(|side| provinces.piece_at(middle + side * 1_000.0))
                .map(|i| rules.rows(provinces.all()[i].system))
                .max()
                .unwrap_or(0);
            if rows == 0 {
                continue;
            }
            // What a greater front has already is left to it.
            let margin = DVec2::splat(1.0);
            let mut kept = true;
            for i in bases.near(from.min(to) - margin, from.max(to) + margin) {
                let greater = &reaches[i as usize];
                if greater.course == course as u32 {
                    continue;
                }
                let (mut a, mut b) = (0.0f64, 1.0f64);
                for (on, out) in shape::faces(&greater.base) {
                    let (p, q) = ((from - on).dot(out), (to - on).dot(out));
                    if p > 0.0 && q > 0.0 {
                        (a, b) = (1.0, 0.0);
                    } else if p > 0.0 {
                        a = a.max(p / (p - q));
                    } else if q > 0.0 {
                        b = b.min(p / (p - q));
                    }
                }
                if a >= b {
                    continue;
                }
                let (p, q) = (from.lerp(to, a), from.lerp(to, b));
                if from.distance(p) >= q.distance(to) { to = p } else { from = q }
                if from.distance(to) < 0.5 * rules.shortest_reach {
                    kept = false;
                    break;
                }
            }
            if !kept || from.distance(to) < 4.0 * rules.lot_width {
                continue;
            }
            let length = from.distance(to);
            let wander = points[pair[0]..=pair[1]].iter().map(|p| along.perp_dot(*p - from).abs()).fold(0.0, f64::max);
            let around = 24;
            reaches.push(Reach {
                course: course as u32,
                from,
                to,
                along,
                length,
                lot: length / (length / rules.lot_width).round().max(1.0),
                rows,
                bank: *bank,
                wander,
                leans: [None; 2],
                sides: *sides,
                front: points[pair[0].saturating_sub(around)..(pair[1] + around + 1).min(points.len())].to_vec(),
                base: Vec::new(),
                domain: Vec::new(),
                low: DVec2::ZERO,
                high: DVec2::ZERO,
            });
        }
        // The country of each, cut where it meets the next one down the same front.
        for i in first..reaches.len() {
            let r = &reaches[i];
            let deep = r.rows as f64 * depth;
            let meets = |at: DVec2, ends: fn(&Reach) -> DVec2| (first..reaches.len()).find(|j| *j != i && ends(&reaches[*j]).distance_squared(at) < 1e-6);
            let (before, after) = (meets(r.from, |o| o.to), meets(r.to, |o| o.from));
            let side = |land: bool| if land { deep } else { r.wander + r.bank + 1.0 };
            let (left, right) = (side(r.sides[0]), side(r.sides[1]));
            let (start, end) = (if before.is_some() { -deep } else { 0.0 }, r.length + if after.is_some() { deep } else { 0.0 });
            let lean = |other: Option<usize>| {
                let across = (r.along + reaches[other?].along).normalize_or(r.along);
                Some(-r.along.perp().dot(across) / r.along.dot(across).max(1e-6))
            };
            let leans = [lean(before), lean(after)];
            let mut base: Vec<DVec2> = [(start, -right), (end, -right), (end, left), (start, left)].map(|(u, v)| r.point(DVec2::new(u, v))).to_vec();
            if let Some(j) = before {
                base = shape::clip(&base, r.from, (r.along + reaches[j].along).normalize_or(r.along));
            }
            if let Some(j) = after {
                base = shape::clip(&base, r.to, -(r.along + reaches[j].along).normalize_or(r.along));
            }
            let (low, high) = shape::bounds(&base);
            let r = &mut reaches[i];
            (r.base, r.low, r.high, r.leans) = (base, low, high, leans);
        }
        for i in first..reaches.len() {
            if !reaches[i].base.is_empty() {
                bases.put(reaches[i].low, reaches[i].high, i as u32);
            }
        }
        for i in first..reaches.len() {
            let r = &reaches[i];
            let mut domain = r.base.clone();
            for j in bases.near(r.low, r.high) {
                let other = &reaches[j as usize];
                if j as usize == i || domain.is_empty() || !shape::boxes_meet((r.low, r.high), (other.low, other.high)) {
                    continue;
                }
                let line = if other.course != r.course {
                    apart(&other.base, r.from, r.to)
                } else if other.from.distance_squared(r.to) < 1e-6 || other.to.distance_squared(r.from) < 1e-6 {
                    continue;
                } else {
                    halfway((r.from, r.to), (other.from, other.to))
                };
                domain = match line {
                    Some((on, keep)) => shape::clip(&domain, on, keep),
                    None => Vec::new(),
                };
            }
            reaches[i].domain = domain;
        }
    }
    let mut squares = Squares::new(half, 8_192.0);
    for (i, r) in reaches.iter_mut().enumerate() {
        if !r.domain.is_empty() {
            (r.low, r.high) = shape::bounds(&r.domain);
            squares.put(r.low, r.high, i as u32);
        }
    }
    (reaches, squares)
}
