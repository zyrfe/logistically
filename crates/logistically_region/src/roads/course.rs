//! Drawing the line of a road.
//!
//! The grid gives a chain of points that leads by the right valley and the right pass. A
//! road is not drawn along it. It is pulled straight wherever the straight line costs no
//! more than the chain did, water and grade counted, and what corners are left are moved
//! about for as long as that saves anything. Where it leaves another road or joins one,
//! the junction slides along that road to wherever is best for the traffic that will use
//! it, which makes a branch slant toward where it is going. Last, the line is let bend to
//! the lie of the ground between its corners, and the corners are rounded.
//!
//! All that is for wild country. Where the land has been ruled into holdings and taken up,
//! the road is moved on to the lines the survey left for ways (`ruled`), and there it is
//! straight from corner to corner and bends for nothing.
use crate::roads::passage::{Obstacle, Passage, judge};
use crate::roads::survey::{Land, beside, patches};
use crate::roads::ruled::{Leg, keep_to_lines};
use crate::roads::web::Web;
use crate::roads::{CrossingId, Mark};
use crate::waters::{Crossing, WaterKind};
use glam::DVec2;

/// A point a road is led by. One that is a bridge stays where it is.
#[derive(Clone, Copy, Debug)]
pub struct Stop {
    pub at: DVec2,
    pub bridge: Option<CrossingId>,
}

impl Stop {
    pub fn at(at: DVec2) -> Stop {
        Stop { at, bridge: None }
    }
}

/// Where a new road may leave an old one, or join it.
#[derive(Clone, Debug)]
pub struct Slide {
    pub line: Vec<DVec2>,
    /// Metres along the line at which those who will use the new road come from, or go to.
    pub far: f64,
    /// Metres along it at which the search left it, or came to it.
    pub near: f64,
    /// Hours for each metre of it.
    pub rate: f64,
    /// Metres along it of its crossings, where nothing can join.
    pub crossings: Vec<f64>,
}

/// One end of a new road.
#[derive(Clone, Debug)]
pub enum End {
    Fixed(DVec2),
    Slide(Slide),
}

impl End {
    fn first(&self) -> DVec2 {
        match self {
            End::Fixed(at) => *at,
            End::Slide(s) => point_at(&s.line, s.near),
        }
    }
}

/// A crossing on a new line.
#[derive(Clone, Debug)]
pub struct Found {
    /// Which point of the line it is.
    pub point: usize,
    pub water: Crossing,
    pub passage: Passage,
    /// Its id, if it is a bridge that has one.
    pub id: Option<CrossingId>,
    pub banks: [DVec2; 2],
}

/// The line of a new road, with its crossings.
#[derive(Clone, Debug, Default)]
pub struct Course {
    pub line: Vec<DVec2>,
    pub found: Vec<Found>,
}

/// Metres along a line.
pub fn length(line: &[DVec2]) -> f64 {
    line.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// The point so many metres along a line.
pub fn point_at(line: &[DVec2], along: f64) -> DVec2 {
    let mut left = along.max(0.0);
    for w in line.windows(2) {
        let piece = w[0].distance(w[1]);
        if left <= piece {
            return if piece > 0.0 { w[0].lerp(w[1], left / piece) } else { w[0] };
        }
        left -= piece;
    }
    *line.last().expect("a line has points")
}

/// Hours a straight piece of road between two stops would count for; infinite if there
/// can be none.
fn leg(land: &mut Land, p: Stop, q: Stop) -> f64 {
    leg_within(land, p, q, f64::INFINITY)
}

/// The same, or infinite if it is more than `most`, which is quicker to find.
fn leg_within(land: &mut Land, p: Stop, q: Stop, most: f64) -> f64 {
    let bridged = p.bridge.map(|_| p.at).or(q.bridge.map(|_| q.at));
    // A little over, so that no rounding of a sum tells against a line.
    land.straight(p.at, q.at, bridged, most + 1e-6)
}

/// Draws a road from one end to the other by way of these stops. `None` if no line can be
/// found that keeps out of the water.
pub fn draw(web: &Web, land: &mut Land, start: &End, stops: &[Stop], end: &End) -> Option<Course> {
    let mut all = vec![Stop::at(start.first())];
    for stop in stops.iter().copied().chain([Stop::at(end.first())]) {
        if all[all.len() - 1].at.distance(stop.at) >= 1.0 {
            all.push(stop);
        } else if stop.bridge.is_some() {
            *all.last_mut().expect("there is a first stop") = stop;
        }
    }
    if all.len() < 2 {
        return None;
    }
    let costs: Vec<f64> = all.windows(2).map(|w| leg(land, w[0], w[1])).collect();
    let mut pulled = vec![all[0]];
    pull(land, &all, &costs, &mut pulled);
    for round in 0..land.rules.pulls {
        let last = pulled.len() - 1;
        if let End::Slide(slide) = start {
            pulled[0].at = slip(land, slide, pulled[0], pulled[1]);
        }
        if let End::Slide(slide) = end {
            pulled[last].at = slip(land, slide, pulled[last], pulled[last - 1]);
        }
        if !tidy(land, &mut pulled, round) && round > 0 {
            break;
        }
    }
    if pulled.windows(2).any(|w| leg(land, w[0], w[1]).is_infinite()) {
        return None;
    }
    pulled.dedup_by(|b, a| a.at.distance(b.at) < 1.0 && b.bridge.is_none());
    if pulled.len() < 2 {
        return None;
    }
    let legs = keep_to_lines(web, land, &pulled);
    let (corners, mut found) = corners(land, &legs);
    let line = round_off(land, wander(land, &corners));
    for (i, corner) in line.iter().enumerate() {
        if let Some(n) = corner.mark {
            found[n].point = i;
        }
    }
    Some(Course { line: line.into_iter().map(|c| c.at).collect(), found })
}

/// Keeps of a chain only the stops it needs: none, if the straight line from first to
/// last is as good, else the one furthest from that line and what each half needs.
fn pull(land: &mut Land, stops: &[Stop], costs: &[f64], out: &mut Vec<Stop>) {
    let (first, last) = (stops[0], stops[stops.len() - 1]);
    if stops.len() == 2 {
        out.push(last);
        return;
    }
    let inside = 1..stops.len() - 1;
    let bridge = inside.clone().find(|&i| stops[i].bridge.is_some());
    let enough = costs.iter().sum::<f64>() * EVEN;
    if bridge.is_none() && leg_within(land, first, last, enough) <= enough {
        out.push(last);
        return;
    }
    let way = (last.at - first.at).normalize_or_zero();
    let off = |i: usize| {
        let from = stops[i].at - first.at;
        (from - way * from.dot(way).clamp(0.0, last.at.distance(first.at))).length_squared()
    };
    let split = bridge.unwrap_or_else(|| {
        inside.max_by(|&a, &b| off(a).total_cmp(&off(b)).then(b.cmp(&a))).expect("there is a stop between")
    });
    pull(land, &stops[..=split], &costs[..split], out);
    pull(land, &stops[split..], &costs[split..], out);
}

/// How much dearer a line may be and still pass for as good.
const EVEN: f64 = 1.002;

/// Moves the corners of a line, or does without them, wherever that is cheaper. Whether
/// anything changed.
fn tidy(land: &mut Land, stops: &mut Vec<Stop>, round: usize) -> bool {
    let mut changed = false;
    let mut i = 1;
    while i + 1 < stops.len() {
        let (before, here, after) = (stops[i - 1], stops[i], stops[i + 1]);
        if here.bridge.is_some() {
            i += 1;
            continue;
        }
        let now = leg(land, before, here) + leg(land, here, after);
        if leg_within(land, before, after, now) <= now {
            stops.remove(i);
            changed = true;
            continue;
        }
        let reach = land.survey.cell() * 1.2 / (1 << round.min(3)) as f64;
        let middle = (before.at + after.at) / 2.0;
        let round_about = (0..6).map(|n| here.at + DVec2::from_angle(0.4 + n as f64 * 1.047 + round as f64) * reach);
        let tries: Vec<DVec2> =
            [here.at.lerp(middle, 0.5), here.at.lerp(middle, 0.2)].into_iter().chain(round_about).collect();
        let mut best = (now * 0.999, here.at);
        for at in tries {
            let stop = Stop::at(at);
            let cost = leg_within(land, before, stop, best.0);
            if cost < best.0 {
                let cost = cost + leg_within(land, stop, after, best.0 - cost);
                if cost < best.0 {
                    best = (cost, at);
                }
            }
        }
        if best.1 != here.at {
            stops[i].at = best.1;
            changed = true;
        }
        i += 1;
    }
    // A long leg may do better to bend round a patch of bad going than to run through it.
    let mut i = 0;
    while i + 1 < stops.len() {
        let (p, q) = (stops[i], stops[i + 1]);
        let long = p.at.distance(q.at);
        if long > 4.0 * land.survey.cell() {
            let mut best = (leg(land, p, q) * 0.9995, None);
            let aside = (q.at - p.at).perp();
            for off in [0.04, -0.04, 0.09, -0.09] {
                let stop = Stop::at((p.at + q.at) / 2.0 + aside * off);
                let first = leg_within(land, p, stop, best.0);
                let cost = first + if first < best.0 { leg_within(land, stop, q, best.0 - first) } else { 0.0 };
                if cost < best.0 {
                    best = (cost, Some(stop));
                }
            }
            if let Some(stop) = best.1 {
                stops.insert(i + 1, stop);
                changed = true;
                i += 1;
            }
        }
        i += 1;
    }
    changed
}

/// The best point of an old road for a new one to leave it, on its way to `next`: least
/// hours along the old and over the new together.
fn slip(land: &mut Land, slide: &Slide, now: Stop, next: Stop) -> DVec2 {
    let whole = length(&slide.line);
    let cell = land.survey.cell();
    // Those who go one way along the old road may leave it later than the search did; of
    // those who hardly touch it nothing is known, and the nearest point will do.
    let (low, high, rate) = if (slide.near - slide.far).abs() < 1.0 {
        (slide.near - 4.0 * cell, slide.near + 4.0 * cell, 0.0)
    } else if slide.near > slide.far {
        (slide.far, whole, slide.rate)
    } else {
        (0.0, slide.far, slide.rate)
    };
    let (mut low, mut high) = (low.max(0.0), high.min(whole));
    let mut best = (f64::INFINITY, now.at, slide.near);
    const PARTS: usize = 12;
    for _ in 0..3 {
        for n in 0..=PARTS {
            let along = low + (high - low) * n as f64 / PARTS as f64;
            if slide.crossings.iter().any(|c| (c - along).abs() < CLEAR) {
                continue;
            }
            let at = point_at(&slide.line, along);
            let old = rate * (along - slide.far).abs();
            let cost = old + leg_within(land, Stop::at(at), next, best.0 - old);
            if cost < best.0 {
                best = (cost, at, along);
            }
        }
        let part = (high - low) / PARTS as f64;
        (low, high) = ((best.2 - part).max(low), (best.2 + part).min(high));
    }
    // A junction close to another is the same junction.
    for (end, at) in [(0.0, slide.line[0]), (whole, slide.line[slide.line.len() - 1])] {
        if (best.2 - end).abs() < SAME_PLACE && leg(land, Stop::at(at), next).is_finite() {
            return at;
        }
    }
    best.1
}

/// Metres from a crossing within which no road joins.
const CLEAR: f64 = 400.0;
/// Metres within which two junctions are one.
const SAME_PLACE: f64 = 500.0;

/// A point of a line being drawn.
#[derive(Clone, Copy, Debug)]
struct Corner {
    at: DVec2,
    /// It must stay there, and stay sharp.
    sharp: bool,
    /// Which of the crossings found is there.
    mark: Option<usize>,
    /// The line from here to the next is a survey's, and runs straight.
    ruled: bool,
}

/// The corners of a line with its crossings put in, each between two banks.
fn corners(land: &Land, legs: &[Leg]) -> (Vec<Corner>, Vec<Found>) {
    let r = land.rules;
    let mut found: Vec<Found> = Vec::new();
    let corner = |at: DVec2, sharp: bool, mark: Option<usize>, ruled: bool| Corner { at, sharp, mark, ruled };
    let mut line: Vec<Corner> = vec![corner(legs[0].from.at, true, None, legs[0].ruled)];
    for (i, leg) in legs.iter().enumerate() {
        let (p, q, ruled) = (leg.from, leg.to, leg.ruled);
        let whole = p.at.distance(q.at);
        let way = (q.at - p.at) / whole.max(1e-9);
        let bank = |from: f64, sign: f64, width: f64, room: f64| {
            let mut off = (width / 2.0 + 150.0).min(room);
            while off + 200.0 < room.min(2500.0) && land.waters.is_water(p.at + way * (from + sign * off)) {
                off += 200.0;
            }
            p.at + way * (from + sign * off)
        };
        // The far bank of a bridge this leg sets out from.
        if let Some(n) = p.bridge.and_then(|_| found.len().checked_sub(1)) {
            let at = bank(0.0, 1.0, found[n].water.width.most() as f64, whole * 0.45);
            found[n].banks[1] = at;
            line.push(corner(at, true, None, ruled));
        }
        let mut waters: Vec<(Crossing, Passage)> = Vec::new();
        for water in land.waters.crossings(p.at, q.at) {
            if [p, q].iter().any(|s| s.bridge.is_some() && beside(&water, s.at)) {
                continue;
            }
            if let Obstacle::Passed(passage) = judge(land.waters, &water, r) {
                waters.push((water, passage));
            }
        }
        for n in 0..waters.len() {
            let (water, passage) = waters[n];
            let along = water.at.distance(p.at);
            let back = if n > 0 { (along - waters[n - 1].0.at.distance(p.at)) / 2.0 } else { along * 0.9 };
            let on = match waters.get(n + 1) {
                Some(next) => (next.0.at.distance(p.at) - along) / 2.0,
                None => (whole - along) * 0.9,
            };
            let width = water.width.most() as f64;
            let banks = [bank(along, -1.0, width, back), bank(along, 1.0, width, on)];
            line.push(corner(banks[0], true, None, ruled));
            line.push(corner(water.at, true, Some(found.len()), ruled));
            line.push(corner(banks[1], true, None, ruled));
            found.push(Found { point: 0, water, passage, id: None, banks });
        }
        // The point the next leg sets out from is ruled if that leg is.
        let next = legs.get(i + 1);
        let onward = next.is_some_and(|n| n.ruled);
        if let Some(id) = q.bridge {
            let near = land.waters.crossings(q.at - way * 1500.0, q.at + way * 1500.0);
            let water = near
                .into_iter()
                .filter(|w| beside(w, q.at))
                .min_by(|a, b| a.at.distance(q.at).total_cmp(&b.at.distance(q.at)))
                .unwrap_or(Crossing {
                    kind: WaterKind::River,
                    at: q.at,
                    along: 0.0,
                    width: Default::default(),
                    depth: Default::default(),
                    flow: Default::default(),
                });
            let at = bank(whole, -1.0, water.width.most() as f64, whole * 0.45);
            line.push(corner(at, true, None, ruled));
            line.push(corner(q.at, true, Some(found.len()), onward));
            let water = Crossing { at: q.at, ..water };
            found.push(Found { point: 0, water, passage: Passage::bridge(r), id: Some(id), banks: [at, at] });
        } else {
            line.push(corner(q.at, next.is_none() || ruled || onward, None, onward));
        }
    }
    line.dedup_by(|b, a| {
        let same = b.mark.is_none() && a.mark.is_none() && a.at.distance(b.at) < 0.5;
        if same {
            (a.ruled, a.sharp) = (b.ruled, a.sharp || b.sharp);
        }
        same
    });
    (line, found)
}

/// Takes the kink out of a line at a point where a road that is gone once met it.
pub fn ease(land: &Land, line: &mut Vec<DVec2>, marks: &mut [Mark], kink: usize) {
    let (mut a, mut b) = (kink, kink);
    while a > 0 && length(&line[a..=kink]) < 700.0 {
        a -= 1;
    }
    while b + 1 < line.len() && length(&line[kink..=b]) < 700.0 {
        b += 1;
    }
    if a == kink || b == kink || marks.iter().any(|m| (a..=b).contains(&(m.point as usize))) {
        return;
    }
    let (from, over, to) = (line[a], line[kink], line[b]);
    let curve: Vec<DVec2> = (1..8)
        .map(|n| {
            let t = n as f64 / 8.0;
            from.lerp(over, t).lerp(over.lerp(to, t), t)
        })
        .collect();
    let whole: Vec<DVec2> = [from].into_iter().chain(curve.iter().copied()).chain([to]).collect();
    if whole.windows(2).any(|w| blocked(land, w[0], w[1])) {
        return;
    }
    let (gone, new) = (b - a - 1, curve.len());
    line.splice(a + 1..b, curve);
    for mark in marks.iter_mut().filter(|m| m.point as usize >= b) {
        mark.point = (mark.point as usize + new - gone) as u32;
    }
}

/// Whether anything a wagon would notice lies between two points: water, or land that
/// admits no way.
pub fn blocked(land: &Land, a: DVec2, b: DVec2) -> bool {
    land.tenure.bars(a, b) || land.waters.crossings(a, b).iter().any(|w| judge(land.waters, w, land.rules) != Obstacle::Nothing)
}

/// Lets a line bend to the ground between the points it was found over: along each part
/// that is free to move, the way of least length and grade among points a little to
/// either side. On level ground it is led by the patches of better and worse going.
fn wander(land: &Land, corners: &[Corner]) -> Vec<Corner> {
    let r = land.rules;
    let mut line: Vec<Corner> = Vec::with_capacity(corners.len() * 4);
    for (i, &corner) in corners.iter().enumerate() {
        line.push(corner);
        if let Some(&next) = corners.get(i + 1)
            && corner.mark.is_none()
            && next.mark.is_none()
            && !corner.ruled
        {
            let pieces = (corner.at.distance(next.at) / r.wander_step).round() as usize;
            line.extend((1..pieces).map(|n| Corner {
                at: corner.at.lerp(next.at, n as f64 / pieces as f64),
                sharp: false,
                mark: None,
                ruled: false,
            }));
        }
    }
    let last = line.len() - 1;
    let fixed = |i: usize| i == 0 || i == last || line[i].sharp;
    let aside: Vec<DVec2> = (0..line.len())
        .map(|i| {
            if fixed(i) { DVec2::ZERO } else { (line[i + 1].at - line[i - 1].at).normalize_or_zero().perp() }
        })
        .collect();
    let sides = r.wander_sides as i32;
    let shift = r.wander_step / 6.0;
    // The middle first, so that it is kept where nothing is gained by leaving it.
    let sixths: Vec<i32> = (0..=sides).flat_map(|n| [n, -n]).skip(1).collect();
    let offsets: Vec<f64> = sixths.iter().map(|n| *n as f64 * shift).collect();
    let apart = r.wander_look.max(1) as i32;
    let knots = (sides + apart - 1) / apart;
    let spot = |at: DVec2| (at, land.ground.height(at.x, at.y) as f64);
    let mut moved = vec![0.0; line.len()];
    // For each point, each offset's price so far and the offset before it that gave it.
    let mut layers: Vec<Vec<(f64, usize)>> = vec![vec![(0.0, 0)]];
    let mut before = vec![spot(line[0].at)];
    for i in 1..line.len() {
        let here: Vec<(DVec2, f64)> = if fixed(i) {
            vec![spot(line[i].at)]
        } else {
            // The height is looked at here and there, and taken to run evenly between.
            let looks: Vec<f64> =
                (-knots..=knots).map(|k| spot(line[i].at + aside[i] * (k * apart) as f64 * shift).1).collect();
            sixths
                .iter()
                .map(|&n| {
                    let (k, over) = ((n + knots * apart) / apart, (n + knots * apart) % apart);
                    let low = looks[k as usize];
                    let high = looks.get(k as usize + 1).copied().unwrap_or(low);
                    let height = low + (high - low) * over as f64 / apart as f64;
                    (line[i].at + aside[i] * (n as f64 * shift), height)
                })
                .collect()
        };
        let layer = here
            .iter()
            .enumerate()
            .map(|(o, (at, height))| {
                let held = land.winding(*at);
                let mut soft = r.wander_patchy * (1.0 + patches(*at, r.wander_patch));
                if held > 0.0 {
                    soft += held * r.bounds_bend * (1.0 + patches(*at, r.bounds));
                }
                let mut best = (f64::INFINITY, 0);
                for (n, (from, low)) in before.iter().enumerate() {
                    // Never far aside at once: a road eases over.
                    if here.len() == before.len() && here.len() > 1 && (offsets[n] - offsets[o]).abs() > 4.5 * shift {
                        continue;
                    }
                    let length = at.distance(*from).max(1.0);
                    let grade = (height - low) / length / r.wander_grade;
                    let price = layers[i - 1][n].0 + length * (1.0 + grade * grade + soft);
                    if price < best.0 {
                        best = (price, n);
                    }
                }
                best
            })
            .collect();
        layers.push(layer);
        before = here;
    }
    let mut n = 0;
    for i in (1..line.len()).rev() {
        moved[i] = if fixed(i) { 0.0 } else { offsets[n] };
        n = layers[i][n].1;
    }
    // Back to the line that was found wherever the bend would take it over water.
    loop {
        let at = |i: usize| line[i].at + aside[i] * moved[i];
        let wet: Vec<usize> = (0..last)
            .filter(|&i| (moved[i] != 0.0 || moved[i + 1] != 0.0) && blocked(land, at(i), at(i + 1)))
            .collect();
        if wet.is_empty() {
            break;
        }
        for i in wet {
            (moved[i], moved[i + 1]) = (0.0, 0.0);
        }
    }
    for i in 0..line.len() {
        line[i].at += aside[i] * moved[i];
    }
    line
}

/// Rounds the corners off a line by cutting each until none is left that turns much,
/// leaving alone those that must stay and those where the short way would be over water.
fn round_off(land: &Land, mut line: Vec<Corner>) -> Vec<Corner> {
    const CUTS: usize = 4;
    for cut in 0..CUTS {
        let mut out: Vec<Corner> = Vec::with_capacity(line.len() * 2);
        for (i, &corner) in line.iter().enumerate() {
            if corner.sharp || i == 0 || i + 1 == line.len() {
                out.push(corner);
                continue;
            }
            let at = corner.at;
            let (before, after) = (line[i - 1].at, line[i + 1].at);
            let turn = (at - before).angle_to(after - at).abs();
            let (a, b) = (at.lerp(before, 0.3), at.lerp(after, 0.3));
            if turn < 0.002 && cut + 1 == CUTS {
                continue;
            }
            if turn < land.rules.round_turn || blocked(land, a, b) {
                out.push(corner);
            } else {
                out.extend([Corner { at: a, ..corner }, Corner { at: b, ..corner }]);
            }
        }
        line = out;
    }
    line
}
