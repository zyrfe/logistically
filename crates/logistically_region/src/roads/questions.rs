//! What the simulation asks of the roads.
use crate::roads::network::{Groups, Measure, Search};
use crate::roads::passage::CrossingKind;
use crate::roads::{
    CrossingId, CrossingPlace, Place, ProposedPlace, Reason, Roads, RoadClass, Rules, Stretch,
};
use crate::tenure::Tenure;
use crate::waters::Waters;
use glam::DVec2;
use logistically_core::{Ground, TownId};

/// A way from one place to another in one month.
#[derive(Clone, PartialEq, Debug)]
pub struct Route {
    /// Metres travelled.
    pub length: f64,
    /// Hours on the way for a loaded wagon, waits at crossings included and nights not.
    /// On a pack trail it is the pack string's time.
    pub hours: f64,
    /// Metres climbed.
    pub climb: f64,
    /// Metres of it that are pack trail.
    pub trail: f64,
    /// Fords, ferries and bridges in the order they are met.
    pub crossings: Vec<CrossingId>,
    /// The stretches travelled, as indices into [`Roads::stretches`], and whether each is
    /// taken from its second end to its first.
    pub stretches: Vec<(u32, bool)>,
}

/// What moving goods between two places takes.
#[derive(Clone, PartialEq, Debug)]
pub struct Haul {
    /// The way that takes least work, which may not be the quickest.
    pub route: Route,
    /// Hours of a team and its driver for each tonne: out with the load and home without,
    /// waits included, and ferry tolls counted as the hours they would pay for.
    pub team_hours_a_tonne: f64,
}

/// What a pair of places would lose with one crossing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Dependence {
    pub crossing: CrossingId,
    /// More hours the way would take without it; `None` if there would be no way.
    pub extra_hours: Option<f64>,
}

/// What something new would do to the roads.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Change {
    /// Pairs of places near it that would be nearer in time, with the hours between them
    /// before and after, averaged over the months there is a way. `None` before if there
    /// was never one.
    pub nearer: Vec<(TownId, TownId, Option<f64>, f64)>,
    /// Hours of wagons on the road saved each day over those pairs, at the trade they have
    /// before.
    pub hours_saved_a_day: f64,
    /// Wagons a day over the new crossing or through the new place.
    pub traffic: f64,
    /// Fords and ferries the roads would no longer use.
    pub given_up: Vec<CrossingId>,
}

impl Roads {
    pub fn rules(&self) -> &Rules {
        &self.rules
    }

    /// Goes up by one each time the roads or their classes change, so that what is drawn
    /// or worked out from them can be done again. Indices of stretches hold until then.
    pub fn revision(&self) -> u32 {
        self.revision
    }

    pub fn places(&self) -> impl Iterator<Item = &Place> {
        self.seats.iter().map(|s| &s.place)
    }

    /// Every stretch of road: its line, class and traffic, for drawing.
    pub fn stretches(&self) -> &[Stretch] {
        &self.net.stretches
    }

    /// Every ford, ferry and bridge that a road uses.
    pub fn crossings(&self) -> &[CrossingPlace] {
        &self.net.crossings
    }

    pub fn crossing(&self, id: CrossingId) -> Option<&CrossingPlace> {
        self.net.crossing(id)
    }

    /// Where a stretch begins or ends.
    pub fn junction(&self, node: u32) -> DVec2 {
        self.net.nodes[node as usize].at
    }

    /// Metres of road of a class.
    pub fn length_of(&self, class: RoadClass) -> f64 {
        self.net.stretches.iter().filter(|s| s.class == class).fold(0.0, |sum, s| sum + s.length)
    }

    /// The places in groups that can reach each other in some month, the largest group
    /// first. A place on its own is cut off.
    pub fn groups(&self) -> Vec<Vec<TownId>> {
        let mut joined = Groups::new(self.net.nodes.len());
        for s in &self.net.stretches {
            if s.over.iter().any(|h| h.is_finite()) {
                joined.join(s.ends[0], s.ends[1]);
            }
        }
        let mut groups = std::collections::BTreeMap::<u32, Vec<TownId>>::new();
        let mut alone = Vec::new();
        for (seat, node) in self.seats.iter().zip(&self.node_of) {
            match node {
                Some(node) => groups.entry(joined.of(*node)).or_default().push(seat.place.id),
                None => alone.push(vec![seat.place.id]),
            }
        }
        let mut groups: Vec<_> = groups.into_values().chain(alone).collect();
        groups.sort_by_key(|g| (std::cmp::Reverse(g.len()), g[0]));
        groups
    }

    fn node(&self, id: TownId) -> Option<u32> {
        self.node_of[*self.index.get(&id)?]
    }

    /// The quickest way in a month (1 for January). `None` if there is none that month.
    pub fn route(&self, from: TownId, to: TownId, month: u32) -> Option<Route> {
        self.find(from, to, month, Measure::Hours, None).map(|f| f.0)
    }

    /// The way that moves goods with least work in a month, and how much that is.
    pub fn haul(&self, from: TownId, to: TownId, month: u32) -> Option<Haul> {
        self.find(from, to, month, Measure::TeamHours, None)
            .map(|(route, team_hours_a_tonne)| Haul { route, team_hours_a_tonne })
    }

    /// Hours for a loaded wagon from one place to every other that can be reached in a
    /// month, within so many hours. One call costs about as much as a few of
    /// [`Roads::route`].
    pub fn reach(&self, from: TownId, month: u32, within: f64) -> Vec<(TownId, f64)> {
        let Some(node) = self.node(from) else { return Vec::new() };
        let month = month_index(month);
        let mut search = Search::default();
        search.run(&self.net, node, within, |s, back| s.hours(month, back, &self.rules));
        let place = |n: u32| self.net.nodes[n as usize].place.map(|p| self.seats[p as usize].place.id);
        search.order.iter().filter_map(|&n| Some((place(n)?, search.dist[n as usize]))).collect()
    }

    fn find(
        &self,
        from: TownId,
        to: TownId,
        month: u32,
        measure: Measure,
        without: Option<u32>,
    ) -> Option<(Route, f64)> {
        let (start, goal) = (self.node(from)?, self.node(to)?);
        let month = month_index(month);
        let r = &self.rules;
        let there = self.net.nodes[goal as usize].at;
        let least = match measure {
            Measure::Hours => 1.0,
            Measure::TeamHours => (1.0 + r.empty_return) / r.road_load.max(r.track_load).max(r.trail_load),
        } / r.road_pace.max(r.track_pace).max(r.trail_pace);
        let mut search = Search::default();
        search.seek(
            &self.net,
            start,
            f64::MAX,
            |s, back| match without {
                Some(shut) if self.net.crossings[shut as usize].stretch == self.index_of(s) => f64::INFINITY,
                _ => s.weigh(measure, month, back, r),
            },
            |n| self.net.nodes[n as usize].at.distance(there) * least,
            Some(goal),
        );
        if !search.reached(goal) {
            return None;
        }
        let mut route =
            Route { length: 0.0, hours: 0.0, climb: 0.0, trail: 0.0, crossings: Vec::new(), stretches: Vec::new() };
        let mut node = goal;
        while node != start {
            let (road, before) = search.from[node as usize];
            route.stretches.push((road, self.net.stretches[road as usize].ends[0] != before));
            node = before;
        }
        route.stretches.reverse();
        for &(road, back) in &route.stretches {
            let s = &self.net.stretches[road as usize];
            route.length += s.length;
            route.hours += s.hours(month, back, r);
            route.climb += s.climb[back as usize];
            route.trail += if s.class == RoadClass::PackTrail { s.length } else { 0.0 };
            let marks = s.crossings.iter().map(|m| m.crossing);
            if back { route.crossings.extend(marks.rev()) } else { route.crossings.extend(marks) }
        }
        Some((route, search.dist[goal as usize]))
    }

    /// Which stretch this is, by where it lies in the list.
    fn index_of(&self, s: &Stretch) -> u32 {
        self.net.stretches.element_offset(s).expect("a stretch of this network") as u32
    }

    /// The line of a route from its start to its end.
    pub fn line(&self, route: &Route) -> Vec<DVec2> {
        let mut line: Vec<DVec2> = Vec::new();
        for &(road, back) in &route.stretches {
            let points = &self.net.stretches[road as usize].line;
            let skip = usize::from(!line.is_empty());
            if back { line.extend(points.iter().rev().skip(skip)) } else { line.extend(points.iter().skip(skip)) }
        }
        line
    }

    /// Working days a route takes.
    pub fn days(&self, route: &Route) -> f64 {
        route.hours / self.rules.hours_a_day
    }

    /// How many times further it is by road than in a straight line, in a month.
    pub fn detour(&self, from: TownId, to: TownId, month: u32) -> Option<f64> {
        let at = |id| Some(self.seats[*self.index.get(&id)?].place.at);
        let straight = at(from)?.distance(at(to)?);
        let route = self.route(from, to, month)?;
        Some(if straight > 0.0 { (route.length / straight).max(1.0) } else { 1.0 })
    }

    /// The crossings the way between two places uses in a month, and what each is worth to
    /// them: the one they can least do without first.
    pub fn depends_on(&self, from: TownId, to: TownId, month: u32) -> Vec<Dependence> {
        let Some(route) = self.route(from, to, month) else { return Vec::new() };
        let mut all: Vec<Dependence> = route
            .crossings
            .iter()
            .map(|&crossing| {
                let i = self.net.crossings.binary_search_by_key(&crossing, |c| c.id).expect("a crossing in use");
                let other = self.find(from, to, month, Measure::Hours, Some(i as u32));
                Dependence { crossing, extra_hours: other.map(|o| o.0.hours - route.hours) }
            })
            .collect();
        let rank = |d: &Dependence| d.extra_hours.unwrap_or(f64::INFINITY);
        all.sort_by(|a, b| rank(b).total_cmp(&rank(a)));
        all
    }

    /// Crossings busy enough to keep a settlement and far from any place there is, the
    /// busiest first, and no two of them close together.
    pub fn proposed_places(&self) -> Vec<ProposedPlace> {
        let apart = self.rules.settlement_apart;
        let mut busy: Vec<&CrossingPlace> = self
            .net
            .crossings
            .iter()
            .filter(|c| c.makes_wait() && c.traffic >= self.rules.settlement_traffic)
            .filter(|c| self.seats.iter().all(|s| s.place.at.distance(c.at) >= apart))
            .collect();
        busy.sort_by(|a, b| b.traffic.total_cmp(&a.traffic).then(a.id.cmp(&b.id)));
        let mut out: Vec<ProposedPlace> = Vec::new();
        for c in busy {
            let near = c.banks[0].distance(c.at) <= c.banks[1].distance(c.at);
            let at = c.banks[usize::from(!near)];
            if out.iter().all(|p| p.at.distance(at) >= apart) {
                let reason = match c.kind {
                    CrossingKind::Ferry => Reason::Ferry,
                    _ => Reason::Ford { months_shut: c.months_shut() as u32 },
                };
                out.push(ProposedPlace { at, reason, crossing: c.id, traffic: c.traffic });
            }
        }
        out
    }

    /// Hours between two places averaged over the months there is a way.
    fn usual_hours(&self, from: TownId, to: TownId) -> Option<f64> {
        let open: Vec<f64> = (1..=12).filter_map(|m| self.route(from, to, m)).map(|r| r.hours).collect();
        (!open.is_empty()).then(|| open.iter().sum::<f64>() / open.len() as f64)
    }

    /// What a bridge would do, without building it. `None` where there is no water. It
    /// takes as long as building it.
    pub fn if_bridged(&self, at: DVec2, ground: &dyn Ground, waters: &dyn Waters, tenure: &dyn Tenure) -> Option<Change> {
        let mut after = self.clone();
        let (id, near) = after.bridge(at, ground, waters, tenure)?;
        after.settle(ground, waters, tenure);
        let mut change = self.compare(&after, &near);
        change.traffic = after.crossing(id).map_or(0.0, |c| c.traffic);
        Some(change)
    }

    /// What founding a place would do to the roads round it, without founding it.
    pub fn if_founded(&self, place: Place, ground: &dyn Ground, waters: &dyn Waters, tenure: &dyn Tenure) -> Change {
        let mut after = self.clone();
        if !after.add_place(place, ground, waters, tenure) {
            return Change::default();
        }
        let mut near: Vec<u32> = (0..self.seats.len() as u32).collect();
        let away = |i: &u32| self.seats[*i as usize].place.at.distance(place.at);
        near.sort_by(|a, b| away(a).total_cmp(&away(b)).then(a.cmp(b)));
        near.truncate(self.rules.neighbours);
        let mut change = self.compare(&after, &near);
        if let Some(node) = after.node(place.id) {
            let roads = &after.net.nodes[node as usize].roads;
            // Traffic that goes through is counted on the way in and on the way out.
            change.traffic = roads.iter().map(|&r| after.net.stretches[r as usize].traffic).sum::<f64>() / 2.0;
        }
        change
    }

    fn compare(&self, after: &Roads, near: &[u32]) -> Change {
        let mut change = Change::default();
        for (i, &a) in near.iter().enumerate() {
            for &b in &near[i + 1..] {
                let (a, b) = (self.seats[a as usize].place, self.seats[b as usize].place);
                let Some(now) = after.usual_hours(a.id, b.id) else { continue };
                let before = self.usual_hours(a.id, b.id);
                if before.is_none_or(|h| now < h - 0.01) {
                    change.nearer.push((a.id, b.id, before, now));
                    if let Some(h) = before {
                        change.hours_saved_a_day += self.rules.trade(a.people, b.people, h) * (h - now);
                    }
                }
            }
        }
        change.given_up =
            self.net.crossings.iter().map(|c| c.id).filter(|id| after.crossing(*id).is_none()).collect();
        change
    }
}

/// The index of a month from its number, 1 for January.
fn month_index(month: u32) -> usize {
    month.clamp(1, 12) as usize - 1
}
