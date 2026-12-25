//! Whether the company may work on a piece of ground: what of a line lies on whose land,
//! which of it the company has a right over, and the stretches its gangs must keep off.
//!
//! What a player can count on, once a country has been founded:
//!
//! - Surveying and planning need nobody's leave.
//! - No gang clears, grades, bores or lays track in a province until the company has its
//!   charter there, nor on anybody's land until it has a right over it. A chartered railway
//!   may enter public land. Where nobody governs there is nobody to ask.
//! - A piece partly held is worked up to the first ground that is not, and no further.
//! - A right is over the ground dealt for, as wide as the right of way: a line moved further
//!   than [`CountryRules::right_slack`](crate::rules::CountryRules::right_slack) aside
//!   must be dealt for again.
//!
//! In a loaded game whose country is still being founded again, track newly ordered waits
//! until it is.
use super::dealings::Deal;
use super::{Country, words};
use crate::rules::CountryRules;
use crate::Simulation;
use glam::DVec2;
use logistically_core::PartyId;
use logistically_land::{EdgeId, ProjectId, ProjectState};
use logistically_region::ProvinceId;
use logistically_region::holdings::When;
use logistically_region::owners::{Claim, Owner};
use logistically_region::provinces::Standing;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The strip of a line over one holding.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Ground {
    /// Unbroken lines, by the points along the middle.
    pub runs: Vec<Vec<DVec2>>,
}

impl Ground {
    /// The ground of some of the legs of a line.
    pub fn of(points: &[DVec2], legs: &[usize]) -> Ground {
        let mut runs: Vec<Vec<DVec2>> = Vec::new();
        let mut last = None;
        for &leg in legs {
            match runs.last_mut().filter(|_| last.is_some_and(|l| l + 1 == leg)) {
                Some(run) => run.push(points[leg + 1]),
                None => runs.push(vec![points[leg], points[leg + 1]]),
            }
            last = Some(leg);
        }
        Ground { runs }
    }

    /// Whether a leg about this point lies on it.
    pub fn covers(&self, middle: DVec2, slack: f64) -> bool {
        self.runs.iter().any(|run| nearest(run, middle).is_some_and(|(off, _)| off <= slack))
    }
}

/// How far a line passes from a place, and whether it is nearest at one of its ends.
pub(super) fn nearest(line: &[DVec2], at: DVec2) -> Option<(f64, bool)> {
    let last = line.len().checked_sub(2)?;
    let from = |(k, leg): (usize, &[DVec2])| {
        let along = leg[1] - leg[0];
        let t = ((at - leg[0]).dot(along) / along.length_squared().max(1e-9)).clamp(0.0, 1.0);
        (at.distance(leg[0] + along * t), (k == 0 && t == 0.0) || (k == last && t == 1.0))
    };
    line.windows(2).enumerate().map(from).min_by(|a, b| a.0.total_cmp(&b.0))
}

/// Square metres of the strip along one leg that lie inside a ring.
fn overlap(outline: &[DVec2], a: DVec2, b: DVec2, width: f64) -> f64 {
    let length = a.distance(b);
    let way = (b - a).normalize_or_zero();
    // Seen from the leg: metres along it, and across it.
    let mut ring: Vec<DVec2> = outline.iter().map(|p| DVec2::new((*p - a).dot(way), (*p - a).dot(way.perp()))).collect();
    let sides: [(DVec2, f64); 4] =
        [(DVec2::X, 0.0), (DVec2::NEG_X, -length), (DVec2::Y, -width / 2.0), (DVec2::NEG_Y, -width / 2.0)];
    for (inward, least) in sides {
        let mut kept = Vec::with_capacity(ring.len() + 2);
        for (k, p) in ring.iter().enumerate() {
            let q = ring[(k + 1) % ring.len()];
            let (dp, dq) = (p.dot(inward) - least, q.dot(inward) - least);
            if dp >= 0.0 {
                kept.push(*p);
            }
            if (dp >= 0.0) != (dq >= 0.0) {
                kept.push(p.lerp(q, dp / (dp - dq)));
            }
        }
        ring = kept;
        if ring.is_empty() {
            return 0.0;
        }
    }
    0.5 * (0..ring.len()).map(|k| ring[k].perp_dot(ring[(k + 1) % ring.len()])).sum::<f64>().abs()
}

/// The legs of a line whose strip takes in more than a sliver of a ring.
pub(super) fn legs_in(outline: &[DVec2], points: &[DVec2], width: f64, sliver: f64) -> Vec<usize> {
    let low = outline.iter().fold(DVec2::INFINITY, |a, b| a.min(*b)) - width;
    let high = outline.iter().fold(DVec2::NEG_INFINITY, |a, b| a.max(*b)) + width;
    let near = |leg: &[DVec2]| leg[0].max(leg[1]).cmpge(low).all() && leg[0].min(leg[1]).cmple(high).all();
    let mut legs = Vec::new();
    for (k, leg) in points.windows(2).enumerate() {
        if near(leg) && overlap(outline, leg[0], leg[1], width) > sliver {
            legs.push(k);
        }
    }
    legs
}

/// A holding under a line, and the legs of the line on it.
pub(super) struct Under {
    pub claim: Claim,
    pub legs: Vec<usize>,
}

impl Country {
    /// Everybody whose land a line needs, in the order it meets them.
    pub(super) fn under(&self, points: &[DVec2], on: When) -> Vec<Under> {
        let r = &self.rules;
        let claims = self.holdings.claims(points, r.right_of_way, on, &self.owners).claims.into_iter();
        claims
            .map(|claim| Under { legs: legs_in(&claim.holding.outline, points, r.right_of_way, r.sliver), claim })
            .filter(|u| !u.legs.is_empty())
            .collect()
    }

    /// The government each leg of a line is under, by its middle.
    pub(super) fn governed(&self, points: &[DVec2]) -> Vec<Option<ProvinceId>> {
        let governments = self.holdings.provinces();
        let along = governments.along(points);
        let (mut k, mut past, mut done) = (0, 0.0, 0.0);
        points
            .windows(2)
            .map(|leg| {
                let length = leg[0].distance(leg[1]);
                let middle = done + length / 2.0;
                done += length;
                while k + 1 < along.len() && past + along[k].1 < middle {
                    past += along[k].1;
                    k += 1;
                }
                let province = governments.get(along.get(k)?.0)?;
                (province.standing != Standing::Unorganised).then_some(province.id)
            })
            .collect()
    }
}

/// Points along a piece of track, `step` metres apart or a little less.
pub(super) fn points_of(segment: &logistically_land::Segment, step: f64) -> Vec<DVec2> {
    let legs = (segment.length / step).ceil().max(1.0) as usize;
    (0..=legs).map(|i| segment.point(segment.length * i as f64 / legs as f64)).collect()
}

/// Joins lines that follow on from each other, either way round.
pub(super) fn chained(lines: impl IntoIterator<Item = Vec<DVec2>>) -> Vec<Vec<DVec2>> {
    let mut runs: Vec<Vec<DVec2>> = Vec::new();
    for mut line in lines {
        let end = runs.last().map(|run| run[run.len() - 1]);
        let meets = |p: DVec2| end.is_some_and(|e| e.distance(p) <= 1.0);
        if !meets(line[0]) && meets(line[line.len() - 1]) {
            line.reverse();
        }
        match runs.last_mut().filter(|_| meets(line[0])) {
            Some(run) => run.extend_from_slice(&line[1..]),
            None => runs.push(line),
        }
    }
    runs
}

/// Why no gang may work on a stretch.
#[derive(Clone, PartialEq, Debug)]
pub(super) enum Bar {
    Charter(ProvinceId),
    /// An owner the company has no right from, and where.
    Owner(Box<Claim>, DVec2),
}

impl Simulation {
    pub(super) fn today(&self) -> When {
        (&self.calendar().date(self.now())).into()
    }

    /// The unbroken lines that some pieces of track make.
    pub(super) fn lines_of(&self, pieces: &[EdgeId]) -> Vec<Vec<DVec2>> {
        let step = self.rules.country.leg;
        chained(pieces.iter().filter_map(|id| Some(points_of(&self.land.track.edge(*id)?.segment, step))))
    }

    /// The legs of a holding that the company has no right over yet.
    pub(super) fn wanting(&self, under: &Under, points: &[DVec2]) -> Vec<usize> {
        if under.claim.owner == Owner::Party(crate::PLAYER) {
            return Vec::new();
        }
        let slack = self.rules.country.right_slack;
        let lot = under.claim.holding.id.undivided();
        let rights: Vec<&Ground> = self.dealings.rights.iter().filter(|r| r.lot.undivided() == lot).map(|r| &r.ground).collect();
        let covered = |leg: usize| {
            let middle = points[leg].midpoint(points[leg + 1]);
            rights.iter().any(|g| g.covers(middle, slack))
        };
        under.legs.iter().copied().filter(|leg| !covered(*leg)).collect()
    }

    /// What keeps gangs off a line, leg by leg. None without a country.
    pub(super) fn bars(&self, points: &[DVec2]) -> Option<Vec<(usize, Bar)>> {
        let country = self.country()?;
        let mut bars = Vec::new();
        for (leg, province) in country.governed(points).into_iter().enumerate() {
            if let Some(province) = province.filter(|p| !self.dealings.chartered(*p)) {
                bars.push((leg, Bar::Charter(province)));
            }
        }
        for under in country.under(points, self.today()) {
            // A chartered railway may enter public land, and without a charter it is barred
            // already.
            if under.claim.owner == Owner::Crown {
                continue;
            }
            let wanting = self.wanting(&under, points);
            let claim = Box::new(under.claim);
            let at = |leg: usize| points[leg].midpoint(points[leg + 1]);
            bars.extend(wanting.into_iter().map(|leg| (leg, Bar::Owner(claim.clone(), at(leg)))));
        }
        bars.sort_by_key(|b| b.0);
        Some(bars)
    }

    /// Tells the gangs what ground they must keep off, for track newly ordered and, when
    /// something has changed, for all of it. Does nothing in a game with no country.
    pub(crate) fn mark_possession(&mut self) {
        if self.country_record.is_none() {
            return;
        }
        // A project with a day set starts by itself, and its gangs with it.
        let set = |e: EdgeId| {
            let project = self.land.project_of(e).and_then(|p| self.land.project(p));
            project.is_some_and(|p| matches!(p.state(), ProjectState::Scheduled(_)))
        };
        let wanted: BTreeSet<EdgeId> =
            self.land.jobs.iter().filter(|j| j.is_ordered() || set(j.edge)).map(|j| j.edge).collect();
        self.dealings.marked.retain(|e| wanted.contains(e));
        if wanted.is_empty() {
            self.dealings.stale = false;
            return;
        }
        let all = self.dealings.stale && self.country.is_some();
        let pieces: Vec<EdgeId> = wanted.into_iter().filter(|e| all || !self.dealings.marked.contains(e)).collect();
        let step = self.rules.country.leg;
        for edge in pieces {
            let Some(segment) = self.land.track.edge(edge).map(|e| e.segment) else { continue };
            let points = points_of(&segment, step);
            let Some(bars) = self.bars(&points) else {
                // Nobody can say yet whose land it is.
                self.land.set_closed(edge, vec![(0.0, segment.length)]);
                continue;
            };
            let leg = segment.length / (points.len() - 1) as f64;
            let shut = bars.iter().map(|(k, _)| (*k as f64 * leg, (*k + 1) as f64 * leg)).collect();
            self.land.set_closed(edge, shut);
            self.dealings.marked.insert(edge);
        }
        self.dealings.stale &= !all;
    }

    /// What the gangs on a piece of track are waiting for before they may go on, and for how
    /// long: "Waiting for Ada Moss, who has been asked: 23 days more". None if nothing of it
    /// is closed to them. For the words beside
    /// [`JobStatus::NoRight`](logistically_land::JobStatus::NoRight).
    pub fn awaited(&self, edge: EdgeId) -> Option<String> {
        let job = self.land.jobs.iter().find(|j| j.edge == edge)?;
        if job.closed().is_empty() {
            return None;
        }
        let segment = self.land.track.edge(edge)?.segment;
        let points = points_of(&segment, self.rules.country.leg);
        let Some(bars) = self.bars(&points) else { return Some("Waiting to learn whose land it is".into()) };
        Some(self.bar_words(&bars.first()?.1))
    }

    pub(super) fn bar_words(&self, bar: &Bar) -> String {
        match bar {
            Bar::Charter(province) => {
                let name = self.province_title(*province);
                match self.dealings.charter(*province) {
                    Some(c) => format!("Waiting for the charter of the {name}: {}", self.days_until_words(c.due)),
                    None => format!("No charter in the {name}: nobody has asked for one"),
                }
            }
            Bar::Owner(claim, at) => {
                let (owner, _) = self.owner_words(&claim.owner);
                match self.deal_over(claim, *at) {
                    Some(deal) => self.deal_words(deal, &owner),
                    None => format!("{owner} has not been asked for the land"),
                }
            }
        }
    }

    pub(super) fn owner_words(&self, owner: &Owner) -> (String, String) {
        words::owner(owner, self.today(), &|party: PartyId| self.land_owner_name(party))
    }

    pub(super) fn province_title(&self, province: ProvinceId) -> String {
        let known = self.country().and_then(|c| c.holdings.provinces().get(province));
        let kept = || self.dealings.charter(province).map(|c| c.title.clone());
        known.map(words::title).or_else(kept).unwrap_or_else(|| "province".into())
    }

    /// The dealing under way, or refused, for a holding at some place on the line.
    pub(super) fn deal_over(&self, claim: &Claim, at: DVec2) -> Option<&Deal> {
        let (lot, slack) = (claim.holding.id, self.rules.country.right_slack);
        let over = |d: &&Deal| d.lot.undivided() == lot.undivided() && d.ground.covers(at, slack);
        self.dealings.deals.iter().filter(over).max_by_key(|d| d.lot == lot)
    }

    /// The pieces of a project, if there is one.
    pub(super) fn pieces_of(&self, project: ProjectId) -> Option<Vec<EdgeId>> {
        self.land.project(project).map(|p| p.pieces().to_vec())
    }
}

/// Metres of line that some legs come to.
pub(super) fn metres(points: &[DVec2], legs: &[usize]) -> f64 {
    legs.iter().map(|k| points[*k].distance(points[*k + 1])).sum()
}

/// Whether a line newly open runs beside one that was there before: a loop, a siding, a
/// second track. The place where one goes on from the other does not count.
pub(super) fn beside_another(middle: DVec2, others: &[Vec<DVec2>], rules: &CountryRules) -> bool {
    others.iter().any(|line| nearest(line, middle).is_some_and(|(off, at_end)| off < rules.new_line_apart && !at_end))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: [DVec2; 4] = [DVec2::ZERO, DVec2::new(100.0, 0.0), DVec2::new(100.0, 100.0), DVec2::new(0.0, 100.0)];

    #[test]
    fn a_strip_is_measured_where_it_lies() {
        // Whole, half its width, half its length, and clear of it.
        let area = |a: (f64, f64), b: (f64, f64)| overlap(&SQUARE, a.into(), b.into(), 20.0);
        assert!((area((20.0, 50.0), (70.0, 50.0)) - 1_000.0).abs() < 1e-6);
        assert!((area((20.0, 0.0), (70.0, 0.0)) - 500.0).abs() < 1e-6);
        assert!((area((-25.0, 50.0), (25.0, 50.0)) - 500.0).abs() < 1e-6);
        assert_eq!(area((20.0, 150.0), (70.0, 150.0)), 0.0);
        let line: Vec<DVec2> = (-4..=8).map(|k| DVec2::new(f64::from(k) * 25.0, 50.0)).collect();
        assert_eq!(legs_in(&SQUARE, &line, 20.0, 5.0), [4, 5, 6, 7]);
    }

    #[test]
    fn a_right_covers_the_ground_dealt_for_and_no_other() {
        let line: Vec<DVec2> = (0..=8).map(|k| DVec2::new(f64::from(k) * 25.0, 0.0)).collect();
        let ground = Ground::of(&line, &[0, 1, 4, 5]);
        assert_eq!(ground.runs.len(), 2);
        assert!(ground.covers(DVec2::new(30.0, 5.0), 7.5));
        assert!(!ground.covers(DVec2::new(30.0, 9.0), 7.5));
        assert!(!ground.covers(DVec2::new(75.0, 0.0), 7.5));
    }

    #[test]
    fn pieces_that_meet_make_one_line_whichever_way_they_run() {
        let p = |x: f64| DVec2::new(x, 0.0);
        let runs = chained([vec![p(0.0), p(10.0)], vec![p(20.0), p(10.0)], vec![p(50.0), p(60.0)]]);
        assert_eq!(runs, [vec![p(0.0), p(10.0), p(20.0)], vec![p(50.0), p(60.0)]]);
    }
}
