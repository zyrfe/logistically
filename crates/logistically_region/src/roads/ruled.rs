//! Roads in country that has been ruled into holdings.
//!
//! The lines a survey leaves for ways make a lattice. A road through such country is found
//! over the lattice, from where it comes in to where it goes out: along one line, round a
//! corner and along another, with few corners, using lines that have a road on them
//! already where it can. The lattice is worked out from the survey alone, so two roads on
//! one line lie exactly one on the other, and are one road.
//!
//! Where the survey changes, or gives out, the road goes from the habit of one country to
//! that of the next at the border.
use crate::roads::course::Stop;
use crate::roads::survey::Land;
use crate::roads::web::Web;
use crate::tenure::{Lines, Survey};
use glam::DVec2;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap};

/// A straight part of a road.
#[derive(Clone, Copy, Debug)]
pub struct Leg {
    pub from: Stop,
    pub to: Stop,
    /// It lies on a survey's line, or goes from one to a door.
    pub ruled: bool,
}

/// Metres between the points at which the country is asked how it is laid out.
const ASK: f64 = 400.0;
/// Metres of ruled or open country below which a road does not change its habit.
const SHORT: f64 = 1200.0;

/// Splits a road into the parts through open country, left as they are, and the parts
/// through ruled country, moved on to the lines.
pub fn keep_to_lines(web: &Web, land: &mut Land, stops: &[Stop]) -> Vec<Leg> {
    let mut points: Vec<(Stop, Option<Lines>)> = Vec::new();
    for w in stops.windows(2) {
        let way = w[1].at - w[0].at;
        let count = (way.length() / ASK).ceil().max(1.0) as usize;
        for n in 0..count {
            let at = w[0].at + way * (n as f64 / count as f64);
            let lines = land.ruled(at + way * (0.5 / count as f64), way);
            points.push((if n == 0 { w[0] } else { Stop::at(at) }, lines));
        }
    }
    let mut legs = Vec::new();
    if points.iter().all(|p| p.1.is_none()) {
        legs.extend(stops.windows(2).map(|w| Leg { from: w[0], to: w[1], ruled: false }));
        return legs;
    }
    points.push((stops[stops.len() - 1], None));
    // Runs of one habit, by the index of the first point of each.
    let last = points.len() - 1;
    let mut runs: Vec<(usize, Option<Lines>)> = Vec::new();
    for (i, &(stop, lines)) in points[..last].iter().enumerate() {
        // A bridge is come to and left straight.
        let by_bridge = stop.bridge.is_some() || points[i + 1].0.bridge.is_some();
        let lines = if by_bridge { None } else { lines };
        if runs.last().is_none_or(|r| r.1 != lines) {
            runs.push((i, lines));
        }
    }
    let ends = |runs: &[(usize, Option<Lines>)], n: usize| runs.get(n + 1).map_or(last, |r| r.0);
    let mut n = 0;
    while n < runs.len() && runs.len() > 1 {
        let (from, to) = (runs[n].0, ends(&runs, n));
        let bridge = points[from..=to].iter().any(|p| p.0.bridge.is_some());
        let far: f64 = points[from..=to].windows(2).map(|w| w[0].0.at.distance(w[1].0.at)).sum();
        if far < SHORT && !bridge {
            // It takes the habit of the run before it, or of the one after.
            if n == 0 {
                runs[1].0 = 0;
                runs.remove(0);
            } else {
                runs.remove(n);
                if n < runs.len() && runs[n].1 == runs[n - 1].1 {
                    runs.remove(n);
                }
            }
            n = 0;
        } else {
            n += 1;
        }
    }
    for n in 0..runs.len() {
        let (from, to) = (runs[n].0, ends(&runs, n));
        let guide: Vec<DVec2> = points[from..=to].iter().map(|p| p.0.at).collect();
        let way = runs[n].1.and_then(|lines| by_lines(web, land, &lines, &guide));
        if let Some(way) = way {
            legs.extend(way.windows(2).map(|w| Leg { from: Stop::at(w[0]), to: Stop::at(w[1]), ruled: true }));
            continue;
        }
        // Only the corners of what was asked about, not every point.
        let mut before = points[from].0;
        for i in from + 1..=to {
            let here = points[i].0;
            let straight = i < to && here.bridge.is_none() && {
                let (a, b) = (here.at - before.at, points[i + 1].0.at - here.at);
                a.perp_dot(b).abs() <= 1e-6 * a.length() * b.length()
            };
            if !straight {
                legs.push(Leg { from: before, to: here, ruled: false });
                before = here;
            }
        }
    }
    legs
}

/// A point of the lattice, by its count of lines each way from the origin.
type Knot = (i32, i32);

/// Where a search over the lattice stands: at a knot, or at a point off it, and which way
/// it came: along the first family of lines, the second, or neither yet.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Mesh {
    Start,
    /// Where the road from the start comes on to one of the four lines round it.
    In(u8),
    Knot(Knot, bool),
    /// The same for the goal.
    Out(u8),
    Goal,
}

struct Lattice<'a> {
    lines: &'a Lines,
    guide: &'a [DVec2],
}

impl Lattice<'_> {
    fn local(&self, at: DVec2) -> DVec2 {
        let v = DVec2::from_angle(-self.lines.bearing).rotate(at - self.lines.origin);
        DVec2::new(v.x / self.lines.between_cross, v.y / self.lines.between)
    }

    fn at(&self, local: DVec2) -> DVec2 {
        let v = DVec2::new(local.x * self.lines.between_cross, local.y * self.lines.between);
        self.lines.origin + DVec2::from_angle(self.lines.bearing).rotate(v)
    }

    fn knot(&self, k: Knot) -> DVec2 {
        self.at(DVec2::new(k.0 as f64, k.1 as f64))
    }

    /// The feet of a point on the four lines round it, each with the knots at the two
    /// ends of the line's side there and whether the side runs along the first family.
    fn feet(&self, at: DVec2) -> [(DVec2, [Knot; 2], bool); 4] {
        let l = self.local(at);
        // A point on a line belongs to it in spite of rounding.
        let near = |v: f64| if (v - v.round()).abs() < 1e-6 { v.round() } else { v };
        let l = DVec2::new(near(l.x), near(l.y));
        let (x, y) = (l.x.floor(), l.y.floor());
        let (i, j) = (x as i32, y as i32);
        [
            (self.at(DVec2::new(l.x, y)), [(i, j), (i + 1, j)], true),
            (self.at(DVec2::new(l.x, y + 1.0)), [(i, j + 1), (i + 1, j + 1)], true),
            (self.at(DVec2::new(x, l.y)), [(i, j), (i, j + 1)], false),
            (self.at(DVec2::new(x + 1.0, l.y)), [(i + 1, j), (i + 1, j + 1)], false),
        ]
    }

    /// Metres from the road as it would have gone in open country.
    fn astray(&self, at: DVec2) -> f64 {
        self.guide
            .windows(2)
            .map(|w| {
                let way = w[1] - w[0];
                let t = ((at - w[0]).dot(way) / way.length_squared().max(1e-9)).clamp(0.0, 1.0);
                (w[0] + way * t).distance(at)
            })
            .fold(f64::INFINITY, f64::min)
    }
}

#[derive(PartialEq)]
struct Ahead(f64, Mesh);

impl Eq for Ahead {}

impl Ord for Ahead {
    fn cmp(&self, other: &Ahead) -> Ordering {
        other.0.total_cmp(&self.0).then(other.1.cmp(&self.1))
    }
}

impl PartialOrd for Ahead {
    fn partial_cmp(&self, other: &Ahead) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The best way over a survey's lines from the first point of a guide to its last, as the
/// points it goes by. `None` if the lines give none.
fn by_lines(web: &Web, land: &mut Land, lines: &Lines, guide: &[DVec2]) -> Option<Vec<DVec2>> {
    let (start, goal) = (guide[0], guide[guide.len() - 1]);
    // Coarse points are enough to say how far astray a road is.
    let coarse: Vec<DVec2> = guide.iter().copied().step_by(8).chain([goal]).collect();
    let lattice = Lattice { lines, guide: &coarse };
    let (from, to) = (lattice.feet(start), lattice.feet(goal));
    let r = land.rules;
    let room = (start.distance(goal) * 0.3).max(3.0 * lines.between.max(lines.between_cross));
    let place = |m: Mesh| match m {
        Mesh::Start => start,
        Mesh::In(n) => from[n as usize].0,
        Mesh::Knot(k, _) => lattice.knot(k),
        Mesh::Out(n) => to[n as usize].0,
        Mesh::Goal => goal,
    };
    let least = r.reuse * r.front / r.track_pace.max(r.trail_pace);
    let mut priced: BTreeMap<(Mesh, Mesh), f64> = BTreeMap::new();
    let long_lots = matches!(land.tenure.survey((start + goal) / 2.0), Survey::LongLots(_));
    let mut price = |land: &mut Land, a: Mesh, b: Mesh| {
        // The way a knot was come to by makes no difference to the line.
        let bare = |m: Mesh| if let Mesh::Knot(k, _) = m { Mesh::Knot(k, false) } else { m };
        let key = (bare(a).min(bare(b)), bare(a).max(bare(b)));
        *priced.entry(key).or_insert_with(|| {
            let (p, q) = (place(a), place(b));
            let far = p.distance(q);
            if far < 0.5 {
                return 0.0;
            }
            let cost = land.along_line(p, q, None, 1.0, f64::INFINITY);
            let road = [0.25, 0.5, 0.75].into_iter().all(|t| web.nearest(p.lerp(q, t), 1.0).is_some());
            let astray = lattice.astray((p + q) / 2.0);
            if astray > room {
                return f64::INFINITY;
            }
            // From a door to the nearest line is over somebody's holding.
            let door = matches!(a, Mesh::Start) || matches!(b, Mesh::Goal);
            let held = if door { 1.0 + r.trespass } else { 1.0 };
            let front = long_lots && [p, q].iter().all(|at| (lattice.local(*at).y * lines.between).abs() < 1.0);
            let kept = if front { r.front } else { 1.0 };
            cost * held * kept * if road { r.reuse } else { 1.0 + r.ruled_stray * astray / room }
        })
    };
    let mut best: BTreeMap<Mesh, (f64, Mesh)> = BTreeMap::from([(Mesh::Start, (0.0, Mesh::Start))]);
    let mut done = std::collections::BTreeSet::new();
    let mut heap = BinaryHeap::from([Ahead(0.0, Mesh::Start)]);
    while let Some(Ahead(_, here)) = heap.pop() {
        if !done.insert(here) {
            continue;
        }
        if here == Mesh::Goal {
            break;
        }
        let so_far = best[&here].0;
        // Where one can go from here, and whether that means turning a corner.
        let mut next: Vec<(Mesh, bool)> = Vec::new();
        let outs = |along: bool, side: [Knot; 2], next: &mut Vec<(Mesh, bool)>, turning: &dyn Fn(bool) -> bool| {
            for (n, (_, ends, first)) in to.iter().enumerate() {
                if *first == along && *ends == side {
                    next.push((Mesh::Out(n as u8), turning(*first)));
                }
            }
        };
        match here {
            Mesh::Start => next.extend((0..4).map(|n| (Mesh::In(n), false))),
            Mesh::In(n) => {
                let (_, ends, first) = from[n as usize];
                next.extend(ends.map(|k| (Mesh::Knot(k, first), false)));
                outs(first, ends, &mut next, &|_| false);
            }
            Mesh::Knot((i, j), came) => {
                for (k, first) in [((i + 1, j), true), ((i - 1, j), true), ((i, j + 1), false), ((i, j - 1), false)] {
                    next.push((Mesh::Knot(k, first), first != came));
                    let side = [(i, j).min(k), (i, j).max(k)];
                    outs(first, side, &mut next, &|first| first != came);
                }
            }
            Mesh::Out(_) => next.push((Mesh::Goal, false)),
            Mesh::Goal => {}
        }
        for (there, turning) in next {
            if done.contains(&there) {
                continue;
            }
            let total = so_far + price(land, here, there) + if turning { r.corner_hours } else { 0.0 };
            if total.is_finite() && best.get(&there).is_none_or(|b| total < b.0) {
                best.insert(there, (total, here));
                heap.push(Ahead(total + place(there).distance(goal) * least, there));
            }
        }
    }
    if !done.contains(&Mesh::Goal) {
        return None;
    }
    let mut way = vec![goal];
    let mut here = Mesh::Goal;
    while here != Mesh::Start {
        here = best[&here].1;
        way.push(place(here));
    }
    way.reverse();
    way.dedup_by(|b, a| a.distance(*b) < 0.5);
    (way.len() > 1).then_some(way)
}
