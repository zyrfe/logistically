//! What a line across the country passes through.
use glam::DVec2;
use std::collections::BTreeMap;

use super::{Holding, Holdings, LotId};
use crate::provinces::shape;

/// What a line takes from one holding.
#[derive(Clone, PartialEq, Debug)]
pub struct Taking {
    pub holding: Holding,
    /// Metres of the line's middle inside it. Nothing where only the edge of the strip
    /// comes in.
    pub length: f64,
    /// Square metres of the strip inside it.
    pub area: f64,
    /// Metres along the line to where the strip first meets it.
    pub first: f64,
    /// Square metres of each part left when the strip is taken out, the largest first.
    pub left: Vec<f64>,
}

/// Everything a line of some width passes through.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Passage {
    /// The holdings in the order the line meets them.
    pub takings: Vec<Taking>,
    /// Metres of the line in country nobody has surveyed, which is public.
    pub unsurveyed: f64,
    /// Metres of the line over water, and strand and slips of land in no holding, which are
    /// public too.
    pub water: f64,
}

impl Passage {
    /// Metres of the whole line.
    pub fn length(&self) -> f64 {
        self.takings.iter().map(|t| t.length).sum::<f64>() + self.unsurveyed + self.water
    }
}

impl Holdings {
    /// What a line of a given width passes through, with the length and the area taken
    /// from each holding. Public lots are listed with the rest ([`Holding::public`]).
    pub fn passage(&self, line: &[DVec2], width: f64) -> Passage {
        let line = distinct(line);
        // Long legs are looked at in pieces, so that a slanting one does not ask for half
        // a county.
        let legs = legs(&line, 4_000.0);
        let mut passage = Passage::default();
        let mut found: BTreeMap<LotId, Taking> = BTreeMap::new();
        for (a, b, before, [start, end]) in legs {
            let strip = strip(a, b, start, end, width);
            let (low, high) = shape::bounds(&strip);
            let (low, high) = (low.min(a.min(b)), high.max(a.max(b)));
            let mut covered: Vec<(f64, f64)> = Vec::new();
            for holding in self.within(low, high) {
                let Some((inside, area, first)) = met_by(&holding.outline, a, b, &strip, &mut covered) else { continue };
                let taking = found.entry(holding.id).or_insert_with(|| Taking { holding, length: 0.0, area: 0.0, first: f64::INFINITY, left: Vec::new() });
                taking.length += inside;
                taking.area += area;
                taking.first = taking.first.min(before + first);
            }
            covered.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut to = 0.0;
            for (from, end) in covered.into_iter().chain([(1.0, 1.0)]) {
                if from > to {
                    self.gap(a.lerp(b, to), a.lerp(b, from), &mut passage);
                }
                to = f64::max(to, end);
            }
        }
        passage.takings = found.into_values().collect();
        passage.takings.sort_by(|a, b| a.first.total_cmp(&b.first).then(a.holding.id.cmp(&b.holding.id)));
        for taking in &mut passage.takings {
            taking.left = left_over(&taking.holding.outline, &line, width);
        }
        passage
    }

    /// Sorts a stretch of line in no holding into what is unsurveyed and what is not.
    fn gap(&self, a: DVec2, b: DVec2, passage: &mut Passage) {
        let steps = (a.distance(b) / 500.0).ceil().max(1.0);
        for k in 0..steps as usize {
            let length = a.distance(b) / steps;
            let at = a.lerp(b, (k as f64 + 0.5) / steps);
            if self.surveyed(at) || self.wet.at(at).copied().unwrap_or(true) {
                passage.water += length;
            } else {
                passage.unsurveyed += length;
            }
        }
    }
}

/// A line without points that repeat.
fn distinct(line: &[DVec2]) -> Vec<DVec2> {
    let mut line = line.to_vec();
    line.dedup_by(|a, b| a.distance_squared(*b) < 1e-6);
    line
}

/// The straight pieces of a line, none longer than `most`: the ends, the metres before it,
/// and the ways across which its strip begins and ends.
fn legs(line: &[DVec2], most: f64) -> Vec<(DVec2, DVec2, f64, [DVec2; 2])> {
    let mut legs = Vec::new();
    let mut done = 0.0;
    for k in 1..line.len() {
        let (a, b) = (line[k - 1], line[k]);
        let way = (b - a).normalize();
        // At a bend the strips of two legs meet on the line that halves it.
        let end = line.get(k + 1).map_or(way, |n| (way + (*n - b).normalize()).normalize_or(way));
        let start = if k > 1 { ((a - line[k - 2]).normalize() + way).normalize_or(way) } else { way };
        let steps = (a.distance(b) / most).ceil().max(1.0);
        for i in 0..steps as usize {
            let (p, q) = (a.lerp(b, i as f64 / steps), a.lerp(b, (i + 1) as f64 / steps));
            legs.push((p, q, done + a.distance(p), [if i == 0 { start } else { way }, if i + 1 == steps as usize { end } else { way }]));
        }
        done += a.distance(b);
    }
    legs
}

/// The ground wanted along one leg.
fn strip(a: DVec2, b: DVec2, start: DVec2, end: DVec2, width: f64) -> Vec<DVec2> {
    let way = (b - a).normalize();
    let (side, long) = (way.perp() * width / 2.0, way * width);
    shape::clip(&shape::clip(&[a - long - side, b + long - side, b + long + side, a - long + side], a, start), b, -end)
}

/// Metres of a leg inside a ring, square metres of its strip, and metres to where the strip
/// first comes in. Adds the shares of the leg that are inside to `covered`.
fn met_by(outline: &[DVec2], a: DVec2, b: DVec2, strip: &[DVec2], covered: &mut Vec<(f64, f64)>) -> Option<(f64, f64, f64)> {
    let (way, length) = ((b - a).normalize(), a.distance(b));
    let mut met: Vec<f64> = shape::edges(outline).filter_map(|(p, q)| shape::crossing(a, b, p, q)).map(|(t, _)| t).collect();
    met.extend([0.0, 1.0]);
    met.sort_by(f64::total_cmp);
    let (mut inside, mut first) = (0.0, f64::INFINITY);
    for pair in met.windows(2) {
        if pair[1] - pair[0] > 1e-12 && shape::contains(outline, a.lerp(b, (pair[0] + pair[1]) / 2.0)) {
            covered.push((pair[0], pair[1]));
            inside += (pair[1] - pair[0]) * length;
            first = first.min(pair[0] * length);
        }
    }
    // The strip is convex, so what it shares with any holding is exact.
    let part = shape::shared(outline, strip);
    let area = shape::area(&part);
    let nearest = part.iter().map(|p| (*p - a).dot(way)).fold(first, f64::min).max(0.0);
    (area >= 1e-3 || inside > 0.0).then_some((inside, area, nearest))
}

/// What a line takes from one ring, as [`Taking`] has it: length, area, metres to where it
/// begins, and the parts left. `None` if it does not touch it.
pub(crate) fn taken_from(outline: &[DVec2], line: &[DVec2], width: f64) -> Option<(f64, f64, f64, Vec<f64>)> {
    let line = distinct(line);
    let (low, high) = shape::bounds(outline);
    let mut sum: Option<(f64, f64, f64)> = None;
    for (a, b, before, [start, end]) in legs(&line, f64::INFINITY) {
        if !shape::boxes_meet((a.min(b) - width, a.max(b) + width), (low, high)) {
            continue;
        }
        if let Some((inside, area, first)) = met_by(outline, a, b, &strip(a, b, start, end, width), &mut Vec::new()) {
            let s = sum.get_or_insert((0.0, 0.0, f64::INFINITY));
            *s = (s.0 + inside, s.1 + area, s.2.min(before + first));
        }
    }
    sum.map(|(length, area, first)| (length, area, first, left_over(outline, &line, width)))
}

/// The areas of the parts of a holding on either side of a strip along a line.
fn left_over(outline: &[DVec2], line: &[DVec2], width: f64) -> Vec<f64> {
    let (low, high) = shape::bounds(outline);
    let mut runs: Vec<Vec<DVec2>> = Vec::new();
    let mut joined = false;
    for pair in line.windows(2) {
        let near = shape::boxes_meet((pair[0].min(pair[1]), pair[0].max(pair[1])), (low, high));
        match runs.last_mut().filter(|_| joined && near) {
            Some(run) => run.push(pair[1]),
            None if near => runs.push(pair.to_vec()),
            None => {}
        }
        joined = near;
    }
    let whole = shape::area(outline);
    let mut parts: Vec<f64> = shape::split(outline.to_vec(), &runs)
        .iter()
        .map(|part| {
            // Half the strip comes off each side of the line that cut the part.
            let taken: f64 = runs
                .iter()
                .flat_map(|run| run.windows(2))
                .map(|p| {
                    let (a, b) = (p[0], p[1]);
                    let way = (b - a).normalize_or_zero();
                    let side = way.perp() * width / 2.0;
                    shape::area(&shape::shared(part, &[a - side, b - side, b + side, a + side]))
                })
                .sum();
            (shape::area(part) - taken).max(0.0)
        })
        .filter(|a| *a > 1e-6 * whole)
        .collect();
    parts.sort_by(|a, b| b.total_cmp(a));
    parts
}
