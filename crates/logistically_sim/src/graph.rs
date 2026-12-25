//! The train graph: distance along a line against time, one line for each train. Every
//! train's movements are recorded for some days back; the view turns those, and the
//! turns booked, into points to draw for whatever run of terminals is asked for.
//!
//! Positions are kept as places on the ground rather than on the track, so that track
//! split by a switch afterwards does not disturb them.
use crate::bookings::{Edition, Working};
use crate::rating::LegPlan;
use crate::sections::{Section, SectionKind};
use crate::turns::TurnState;
use crate::{Outcome, Refusal, Simulation, TerminalId, TrainId};
use glam::{DVec2, Vec2};
use logistically_core::{GameTime, Span};
use logistically_land::alignment::{Beyond, Segment};
use logistically_rail::{Dir, DirEdge, EdgeId};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::sync::Arc;

/// A train that has moved less than this between looks has not moved, in metres.
const STILL: f32 = 0.5;

/// A train running on takes no longer than this to pass a joint in the track, in seconds.
const ACROSS: f64 = 180.0;
/// Days from a turn's departure to the last it can have track booked: a week's stand after
/// it, and a day to be out.
const LONGEST_TURN: i64 = 8;

/// A stand at a terminal.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Visit {
    terminal: TerminalId,
    arrived: GameTime,
    left: Option<GameTime>,
}

/// Where one train has been.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Track {
    /// The middle of the train, at least every step while it moves; while it stands, only
    /// where the stand begins and ends.
    points: VecDeque<(GameTime, Vec2)>,
    visits: VecDeque<Visit>,
}

impl Track {
    fn add(&mut self, time: GameTime, at: Vec2) {
        let still = |p: Option<&(GameTime, Vec2)>| p.is_some_and(|p| p.1.distance(at) < STILL);
        let count = self.points.len();
        if self.points.back().is_some_and(|p| p.0 >= time) {
            return;
        }
        if count >= 2 && still(self.points.back()) && still(self.points.get(count - 2)) {
            self.points[count - 1].0 = time;
        } else {
            self.points.push_back((time, at));
        }
    }

    fn forget(&mut self, before: GameTime) {
        // The last point before then is kept, for the line on from it.
        while self.points.get(1).is_some_and(|p| p.0 <= before) {
            self.points.pop_front();
        }
        while self.visits.front().is_some_and(|v| v.left.is_some_and(|left| left < before)) {
            self.visits.pop_front();
        }
    }
}

/// Part of the way along one edge, as positions in the direction taken.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stretch {
    pub edge: EdgeId,
    pub dir: Dir,
    from: f64,
    to: f64,
}

impl Stretch {
    pub fn length(&self) -> f64 {
        self.to - self.from
    }
}

/// A stretch of line on the graph.
struct Piece {
    /// Running the way the graph does.
    segment: Segment,
    /// Metres along the graph where it starts.
    start: f64,
}

/// A run of track the graph is drawn along.
struct Run {
    pieces: Vec<Piece>,
    /// How far to the side still counts as on it, in metres.
    aside: f64,
    /// How far past either end still counts as at that end, in metres.
    beyond: f64,
}

impl Run {
    /// How far along the run a place is, if it is on it.
    fn locate(&self, at: DVec2) -> Option<f64> {
        let mut best: Option<(f64, f64)> = None;
        for (i, piece) in self.pieces.iter().enumerate() {
            // No point of a piece is further from its start than its length.
            if piece.segment.point(0.0).distance(at) > piece.segment.length + self.aside.max(self.beyond) {
                continue;
            }
            let (along, side) = piece.segment.project(at);
            let off = piece.segment.point(along).distance(at);
            // A train standing at the last terminal reaches past the middle of it.
            let past_end = match side {
                Beyond::Start => i == 0,
                Beyond::End => i + 1 == self.pieces.len(),
                Beyond::Within => false,
            };
            if off <= if past_end { self.beyond } else { self.aside } && best.is_none_or(|b| off < b.0) {
                best = Some((off, piece.start + along));
            }
        }
        best.map(|b| b.1)
    }
}

// ---- The view --------------------------------------------------------------------------

#[derive(Clone, PartialEq, Debug)]
pub struct GraphStation {
    pub terminal: TerminalId,
    pub name: String,
    /// Metres along the track from the first station.
    pub distance: f64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct GraphPoint {
    pub time: GameTime,
    /// Metres along the track from the first station.
    pub distance: f64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PathKind {
    /// Where the train was.
    Ran,
    /// Where a booked turn should take it, or should have.
    Booked,
    /// Where a booked turn would have taken it, had it run.
    Dropped,
}

/// One line on the graph: a train on the run without a break. A train that leaves the
/// run and comes back has a path for each time.
#[derive(Clone, PartialEq, Debug)]
pub struct GraphPath {
    pub train: TrainId,
    pub name: String,
    pub kind: PathKind,
    /// For a booked turn, when it was booked to begin.
    pub booked: Option<GameTime>,
    /// In order of time.
    pub points: Vec<GraphPoint>,
}

/// A train's call at one of the graph's stations.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct GraphCall {
    pub train: TrainId,
    pub terminal: TerminalId,
    pub arrived: GameTime,
    /// `None` while it stands there still.
    pub left: Option<GameTime>,
}

/// A section of line booked for a train for a while: a rectangle on the graph.
#[derive(Clone, PartialEq, Debug)]
pub struct GraphBooking {
    pub train: TrainId,
    pub section: String,
    pub kind: SectionKind,
    /// When the turn it is booked for was booked to begin.
    pub booked: GameTime,
    /// The train's own time there, without the margin kept either side of it
    /// ([`TrainGraphView::margin`]), and cut to the graph's ends.
    pub from: GameTime,
    pub to: GameTime,
    /// Metres along the track from the first station, the nearer end first. The roads of a
    /// loop lie side by side, so they cover the same metres.
    pub near: f64,
    pub far: f64,
}

/// Track shut or slowed, as [`Simulation::closures`] tells of it: a rectangle on the graph.
#[derive(Clone, PartialEq, Debug)]
pub struct GraphClosure {
    pub from: GameTime,
    /// The end of the graph, if nobody can say when it will be over.
    pub to: GameTime,
    pub near: f64,
    pub far: f64,
    /// Trains may pass, but slowly.
    pub slowed: bool,
    pub words: String,
}

/// Two trains booked on one section at once: a rectangle on the graph.
#[derive(Clone, PartialEq, Debug)]
pub struct GraphConflict {
    /// The lower number first.
    pub trains: [TrainId; 2],
    pub section: String,
    /// While both have it, by their own times. It may be no time at all, if one leaves as
    /// the other comes; if only their margins meet, it is the time between them.
    pub from: GameTime,
    pub to: GameTime,
    pub near: f64,
    pub far: f64,
    /// Who, where, when and by how much.
    pub words: String,
}

/// What a train graph is drawn from. Everything is placed by time and by metres along
/// the one run, so a section of track booked for a while, or fought over by two trains,
/// is a rectangle on the same axes.
#[derive(Clone, PartialEq, Debug)]
pub struct TrainGraphView {
    pub from: GameTime,
    pub to: GameTime,
    /// Metres from the first station to the last.
    pub length: f64,
    pub stations: Vec<GraphStation>,
    pub paths: Vec<GraphPath>,
    pub calls: Vec<GraphCall>,
    /// The track booked for every turn, to go under the trains. What is past is as it was
    /// booked at the time, whatever has been booked since; so are the conflicts.
    pub bookings: Vec<GraphBooking>,
    pub conflicts: Vec<GraphConflict>,
    /// Track along the way that is shut or slowed in this time, snow apart.
    pub closures: Vec<GraphClosure>,
    /// Kept clear of other trains before and after each booking.
    pub margin: Span,
}

impl Simulation {
    // ---- Recording ---------------------------------------------------------------------

    fn record_position(&mut self, train: TrainId, time: GameTime) {
        if let Some(at) = self.line.middle_of(&self.land, train) {
            self.tracks.entry(train).or_default().add(time, at.as_vec2());
        }
    }

    /// Notes where every train is.
    pub(crate) fn record_positions(&mut self, now: GameTime) {
        let before = now + Span::days(-self.rules.graph_days);
        let trains: Vec<TrainId> = self.line.railway.trains().collect();
        for train in trains {
            self.record_position(train, now);
        }
        for track in self.tracks.values_mut() {
            track.forget(before);
        }
    }

    pub(crate) fn record_arrival(&mut self, train: TrainId, terminal: TerminalId, at: GameTime) {
        self.record_position(train, at);
        let track = self.tracks.entry(train).or_default();
        // A stand cut short by other orders ended no later than this.
        if let Some(last) = track.visits.back_mut() {
            last.left.get_or_insert(at);
        }
        track.visits.push_back(Visit { terminal, arrived: at, left: None });
    }

    pub(crate) fn record_departure(&mut self, train: TrainId, at: GameTime) {
        self.record_position(train, at);
        if let Some(last) = self.tracks.entry(train).or_default().visits.back_mut() {
            last.left = Some(at);
        }
    }

    /// The way a planned leg is run, between its ends: where the middle of the train is
    /// as it passes from each stretch of track to the next, and what share of the leg's
    /// time has gone by then.
    fn shape(&self, plan: &LegPlan) -> Vec<(f64, DVec2)> {
        let net = self.line.railway.network();
        let mut points: Vec<(f64, DVec2)> = Vec::new();
        for pair in plan.passes.windows(2) {
            let (before, pass) = (&pair[0], &pair[1]);
            if pass.enter <= 0.0 {
                continue; // It stood across this joint when it set out.
            }
            let Some(edge) = net.edge(pass.edge) else { continue };
            let Some(at) = self.line.point(&self.land, pass.edge, edge.offset(pass.dir, 0.0)) else { continue };
            // The middle passes a joint about half-way between the head and the tail. A
            // train that stops or turns back across it is taken by its head.
            let tail = before.clear.filter(|t| (pass.enter..=pass.enter + ACROSS).contains(t)).unwrap_or(pass.enter);
            let share = (pass.enter + tail) / 2.0 / plan.seconds.max(1.0);
            if share < 1.0 && points.last().is_none_or(|p| share > p.0) {
                points.push((share, at));
            }
        }
        points
    }

    // ---- The way between terminals -----------------------------------------------------

    /// Where on the railway's track the middle of a terminal is.
    fn middle_of_terminal(&self, terminal: TerminalId) -> Option<(EdgeId, f64)> {
        let station = self.stations.get(terminal.index())?;
        station
            .stretches
            .iter()
            .filter_map(|&(edge, from, to)| {
                let segment = &self.land.track.edge(edge)?.segment;
                let along = segment.project(station.at).0.clamp(from, to);
                Some((segment.point(along).distance(station.at), self.line.rail_edge(edge)?, along))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, edge, along)| (edge, along))
    }

    /// The shortest way along the track between two terminals, turning back only at the
    /// far end of a piece of track and where there is no better way.
    pub(crate) fn way(&self, from: TerminalId, to: TerminalId) -> Option<Vec<Stretch>> {
        let net = self.line.railway.network();
        let (start, goal) = (self.middle_of_terminal(from)?, self.middle_of_terminal(to)?);
        let along = |at: (EdgeId, f64), dir: Dir| net.edge(at.0).map(|e| e.offset(dir, at.1));
        if start.0 == goal.0 {
            let dir = if goal.1 >= start.1 { Dir::Forward } else { Dir::Backward };
            return Some(vec![Stretch { edge: start.0, dir, from: along(start, dir)?, to: along(goal, dir)? }]);
        }
        // Whole millimetres, which can be ordered. An edge's cost is that of its far end;
        // reaching the goal is a state of its own, one for each way of coming at it.
        let whole = |metres: f64| (metres * 1000.0) as u64;
        let mut heap = BinaryHeap::new();
        let mut settled: HashMap<(usize, bool), Option<usize>> = HashMap::new();
        for dir in [Dir::Forward, Dir::Backward] {
            let de = DirEdge::new(start.0, dir);
            heap.push(Reverse((whole(net.length(de) - along(start, dir)?), de.index(), false, None)));
        }
        while let Some(Reverse((cost, state, arrived, before))) = heap.pop() {
            if settled.contains_key(&(state, arrived)) {
                continue;
            }
            settled.insert((state, arrived), before);
            let de = DirEdge::from_index(state);
            if arrived {
                let mut way = vec![Stretch { edge: de.edge, dir: de.dir, from: 0.0, to: along(goal, de.dir)? }];
                let mut before = before;
                while let Some(state) = before {
                    let de = DirEdge::from_index(state);
                    before = settled[&(state, false)];
                    let from = if before.is_none() { along(start, de.dir)? } else { 0.0 };
                    way.push(Stretch { edge: de.edge, dir: de.dir, from, to: net.length(de) });
                }
                way.reverse();
                return Some(way);
            }
            let back = de.reverse();
            let onward = net.next(de).1.map(|next| (next, 0.0)).chain([(back, self.rules.graph_reversal)]);
            for (next, extra) in onward {
                if next.edge == goal.0 {
                    heap.push(Reverse((cost + whole(extra + along(goal, next.dir)?), next.index(), true, Some(state))));
                }
                heap.push(Reverse((cost + whole(extra + net.length(next)), next.index(), false, Some(state))));
            }
        }
        None
    }

    fn run_through(&self, terminals: &[TerminalId]) -> Option<(Run, Vec<f64>)> {
        let mut pieces = Vec::new();
        let mut distances = vec![0.0];
        let mut start = 0.0;
        for pair in terminals.windows(2) {
            for stretch in self.way(pair[0], pair[1])? {
                let whole = self.land.track.edge(self.line.land_edge(stretch.edge)?)?.segment;
                let segment = match stretch.dir {
                    Dir::Forward => whole.slice(stretch.from, stretch.to),
                    Dir::Backward => turned(&whole).slice(stretch.from, stretch.to),
                };
                pieces.push(Piece { segment, start });
                start += stretch.length();
            }
            distances.push(start);
        }
        Some((Run { pieces, aside: self.rules.graph_aside, beyond: self.rules.terminal_length }, distances))
    }

    /// The terminals a train's service calls at, each once, in order along the track from
    /// one end: a run to draw its graph along.
    pub fn graph_run(&self, train: TrainId) -> Option<Vec<TerminalId>> {
        let service = self.services.get(&train)?;
        let mut terminals: Vec<TerminalId> = Vec::new();
        for stop in &service.stops {
            if !terminals.contains(&stop.terminal) {
                terminals.push(stop.terminal);
            }
        }
        let apart = |a: TerminalId, b: TerminalId| {
            if a == b { 0.0 } else { self.way(a, b).map_or(f64::INFINITY, |w| w.iter().map(Stretch::length).sum()) }
        };
        let first = terminals[0];
        // The furthest from any of them is an end of the line.
        let end = terminals.iter().copied().max_by(|a, b| apart(first, *a).total_cmp(&apart(first, *b)))?;
        let mut placed: Vec<(f64, TerminalId)> = terminals.iter().map(|&t| (apart(end, t), t)).collect();
        placed.sort_by(|a, b| a.0.total_cmp(&b.0));
        Some(placed.into_iter().map(|(_, t)| t).collect())
    }

    /// The train graph for a run of terminals, in order along the line, between two
    /// times: where each train was, and where booked turns should take it. Movements are
    /// kept for `Rules::graph_days`.
    pub fn train_graph(&self, run: &[TerminalId], from: GameTime, to: GameTime) -> Outcome<TrainGraphView> {
        if run.len() < 2 || run.iter().enumerate().any(|(i, t)| run[..i].contains(t)) {
            return Err(Refusal::new("A train graph needs two terminals or more, each named once."));
        }
        if let Some(bad) = run.iter().find(|t| t.index() >= self.stations.len()) {
            return Err(Refusal::new(format!("There is no terminal {}.", bad.0)));
        }
        if to <= from {
            return Err(Refusal::new("A train graph must end later than it begins."));
        }
        let (line, distances) =
            self.run_through(run).ok_or_else(|| Refusal::new("There is no way along the track between those terminals."))?;
        let stations = run
            .iter()
            .zip(&distances)
            .map(|(&terminal, &distance)| GraphStation {
                terminal,
                name: self.stations[terminal.index()].name.clone(),
                distance,
            })
            .collect();

        let mut paths = Vec::new();
        let mut add = |train: TrainId, kind: PathKind, booked: Option<GameTime>, places: &[(GameTime, Option<f64>)]| {
            let name = format!("Train {}", train.0 + 1);
            let drawn = unbroken(places, from, to);
            paths.extend(drawn.into_iter().map(|points| GraphPath { train, name: name.clone(), kind, booked, points }));
        };
        for (&train, track) in &self.tracks {
            let first = track.points.partition_point(|p| p.0 < from).saturating_sub(1);
            let last = (track.points.partition_point(|p| p.0 <= to) + 1).min(track.points.len());
            let places: Vec<_> =
                track.points.range(first.min(last)..last).map(|(time, at)| (*time, line.locate(at.as_dvec2()))).collect();
            add(train, PathKind::Ran, None, &places);
        }
        for (&train, service) in &self.services {
            let place = |t: TerminalId| {
                run.iter().position(|r| *r == t).map(|i| distances[i]).or_else(|| line.locate(self.stations[t.index()].at))
            };
            // How each leg is run, as (share of its time gone, place), once for all turns.
            let shapes: Vec<Vec<(f64, Option<f64>)>> = service
                .legs
                .iter()
                .map(|leg| {
                    let points = leg.plan.as_ref().map_or_else(Vec::new, |plan| self.shape(plan));
                    points.into_iter().map(|(share, at)| (share, line.locate(at))).collect()
                })
                .collect();
            let mut plan = |kind: PathKind, booked: GameTime, calls: &[crate::turns::Call], working: Option<&Working>| {
                let mut places = Vec::new();
                for (i, call) in calls.iter().enumerate() {
                    let at = place(call.terminal);
                    if let Some(before) = i.checked_sub(1)
                        && let (Some(left), Some(arrives)) = (calls[before].booked_departure, call.booked_arrival)
                        && let Some(shape) = shapes.get(before)
                    {
                        // Waits in loops on the way: when into the run, and how long for.
                        let waits: Vec<(f64, i64, Option<f64>)> = working
                            .iter()
                            .flat_map(|w| &w.holds)
                            .filter(|h| h.leg == before)
                            .map(|h| {
                                let at = self.line.point(&self.land, h.at.edge, h.at.offset);
                                (h.after, h.until - h.from + self.rules.loop_stop_costs, at.and_then(|at| line.locate(at)))
                            })
                            .collect();
                        let run = ((arrives - left).0 - waits.iter().map(|w| w.1).sum::<i64>()) as f64;
                        let mut waited = 0;
                        let mut waits = waits.into_iter().peekable();
                        for (share, at) in shape.iter().copied().chain([(1.0, None)]) {
                            while let Some((after, wait, place)) = waits.next_if(|w| w.0 <= run * share) {
                                let stops = left + Span(after.round() as i64 + waited);
                                waited += wait;
                                places.extend([(stops, place), (stops + Span(wait), place)]);
                            }
                            if share < 1.0 {
                                places.push((left + Span((run * share).round() as i64 + waited), at));
                            }
                        }
                    }
                    for time in [call.booked_arrival, call.booked_departure].into_iter().flatten() {
                        places.push((time, at));
                    }
                }
                add(train, kind, Some(booked), &places);
            };
            for turn in &service.turns {
                let Some(booked) = turn.booked.filter(|b| *b < to) else { continue };
                if turn.state == TurnState::Dropped {
                    plan(PathKind::Dropped, booked, &self.booked_calls(train, booked), None);
                } else {
                    plan(PathKind::Booked, booked, &turn.calls, turn.working.as_deref());
                }
            }
            if let Some(b) = &service.booked {
                let mut next = Some(b.due);
                while let Some(due) = next.filter(|due| *due < to) {
                    let working = b.working(&self.calendar(), due);
                    plan(PathKind::Booked, due, &self.booked_calls(train, due), working.as_deref());
                    next = b.table.next(&self.calendar(), due + Span::SECOND);
                }
            }
        }

        let mut calls: Vec<GraphCall> = self
            .tracks
            .iter()
            .flat_map(|(&train, track)| track.visits.iter().map(move |v| (train, v)))
            .filter(|(_, v)| run.contains(&v.terminal) && v.arrived <= to && v.left.is_none_or(|left| left >= from))
            .map(|(train, v)| GraphCall { train, terminal: v.terminal, arrived: v.arrived, left: v.left })
            .collect();
        calls.sort_by_key(|c| c.arrived);
        let (bookings, conflicts) = self.booked_on(&line, from, to);
        let margin = Span(self.rules.booking_margin);
        let closures = self
            .closures()
            .into_iter()
            .filter_map(|c| {
                let ends = c.reaches.iter().flat_map(|(edge, a, b)| {
                    let segment = self.land.track.edge(*edge).map(|e| e.segment);
                    segment.into_iter().flat_map(move |s| [s.point(*a), s.point(*b)])
                });
                let along: Vec<f64> = ends.filter_map(|at| line.locate(at)).collect();
                let near = along.iter().copied().reduce(f64::min)?;
                let far = along.iter().copied().reduce(f64::max)?;
                let begins = c.since.unwrap_or(from).max(from);
                let ends = c.until.unwrap_or(to).min(to);
                (begins < ends).then_some(GraphClosure { from: begins, to: ends, near, far, slowed: c.limit.is_some(), words: c.words })
            })
            .collect();
        Ok(TrainGraphView { from, to, length: distances[distances.len() - 1], stations, paths, calls, bookings, conflicts, closures, margin })
    }

    /// What is booked along a run between two times, and what conflicts there.
    fn booked_on(&self, line: &Run, from: GameTime, to: GameTime) -> (Vec<GraphBooking>, Vec<GraphConflict>) {
        let mut places: HashMap<usize, Option<(f64, f64)>> = HashMap::new();
        let mut place = |section: &Arc<Section>| {
            *places.entry(section.id).or_insert_with(|| {
                let on: Vec<f64> = section.ground.iter().filter_map(|at| line.locate(*at)).collect();
                let near = on.iter().copied().fold(f64::INFINITY, f64::min);
                let far = on.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                (far - near > 1.0).then_some((near, far))
            })
        };
        let (mut bookings, mut conflicts) = (Vec::new(), Vec::new());
        for edition in self.editions.iter().filter(|e| e.from < to && e.until > from) {
            let (from, to) = (from.max(edition.from), to.min(edition.until));
            let turns = self.turns_booked(edition, from, to);
            for (train, due, working) in &turns {
                let (train, due) = (*train, *due);
                for slot in &working.slots {
                    let (a, b) = ((due + Span(slot.from)).max(from), (due + Span(slot.to)).min(to));
                    if a >= b {
                        continue;
                    }
                    let Some((near, far)) = place(&slot.section) else { continue };
                    // One booking still, if others were changed in the middle of it.
                    let before = bookings.iter_mut().rev().find(|x: &&mut GraphBooking| {
                        x.train == train && x.booked == due && x.section == slot.section.name && x.to == a && a == edition.from
                    });
                    if let Some(before) = before {
                        before.to = b;
                        continue;
                    }
                    bookings.push(GraphBooking {
                        train,
                        section: slot.section.name.clone(),
                        kind: slot.section.kind,
                        booked: due,
                        from: a,
                        to: b,
                        near,
                        far,
                    });
                }
                for c in &working.conflicts {
                    let (a, b) = c.bare();
                    let (a, b) = (due + Span(a), due + Span(b));
                    if b < from || a > to || a == to {
                        continue;
                    }
                    // Only if the other's turn is one that was to be made: it may not have
                    // begun its timetable yet, or not run that day.
                    let met = turns.iter().any(|(who, theirs, working)| {
                        *who == c.with
                            && working.slots.iter().any(|s| {
                                s.section.id == c.section.id && *theirs + Span(s.from) == due + Span(c.other.from)
                            })
                    });
                    let Some((near, far)) = place(&c.section).filter(|_| met) else { continue };
                    let trains = [train.min(c.with), train.max(c.with)];
                    let words = self.conflict_view(trains[0], train, working, c).words;
                    let (a, b) = (a.max(from), b.min(to));
                    let before = conflicts.iter_mut().rev().find(|x: &&mut GraphConflict| {
                        x.trains == trains && x.words == words && x.to == a && a == edition.from
                    });
                    if let Some(before) = before {
                        before.to = b;
                        continue;
                    }
                    let section = c.section.name.clone();
                    conflicts.push(GraphConflict { trains, section, from: a, to: b, near, far, words });
                }
            }
        }
        bookings.sort_by_key(|b| (b.from, b.train));
        conflicts.sort_by_key(|c| c.from);
        (bookings, conflicts)
    }

    /// The turns of an edition that may have track booked between two times.
    fn turns_booked(&self, edition: &Edition, from: GameTime, to: GameTime) -> Vec<(TrainId, GameTime, Arc<Working>)> {
        let calendar = self.calendar();
        let mut turns = Vec::new();
        for drawn in &edition.trains {
            if let Some((due, working)) = &drawn.out {
                // Where it stood when that turn was over is for its new timetable to say.
                let mut working = (**working).clone();
                for slot in &mut working.slots {
                    slot.to = slot.rests.unwrap_or(slot.to);
                }
                working.conflicts.clear();
                turns.push((drawn.train, *due, Arc::new(working)));
            }
            let Some((table, begins, workings)) = &drawn.table else { continue };
            // A turn has its last platform until the next, which may be a week away.
            let mut next = table.next(&calendar, (*begins).max(from + Span::days(-LONGEST_TURN)));
            while let Some(due) = next.filter(|due| *due < to) {
                let working = crate::timetable::working_of(workings, &calendar, due);
                turns.extend(working.map(|w| (drawn.train, due, w)));
                next = table.next(&calendar, due + Span::SECOND);
            }
        }
        turns
    }
}

/// The same piece of track, run the other way.
fn turned(segment: &Segment) -> Segment {
    Segment {
        start: segment.end(),
        heading: segment.heading_at(segment.length) + std::f64::consts::PI,
        length: segment.length,
        curvature: -segment.curvature,
        h0: segment.h1,
        h1: segment.h0,
    }
}

/// The unbroken lines through places in order of time, cut to begin and end within
/// `from` and `to`. A place with no distance is off the run, and breaks the line.
fn unbroken(places: &[(GameTime, Option<f64>)], from: GameTime, to: GameTime) -> Vec<Vec<GraphPoint>> {
    let mut lines: Vec<Vec<GraphPoint>> = Vec::new();
    let mut open = false;
    for pair in places.windows(2) {
        let ((t0, Some(d0)), (t1, Some(d1))) = (pair[0], pair[1]) else {
            open = false;
            continue;
        };
        if t1 <= from || t0 >= to {
            open = false;
            continue;
        }
        let at = |time: GameTime| {
            let share = (time - t0).0 as f64 / ((t1 - t0).0 as f64).max(1.0);
            GraphPoint { time, distance: d0 + (d1 - d0) * share }
        };
        if !open {
            lines.push(vec![at(t0.max(from))]);
        }
        lines.last_mut().expect("just opened").push(at(t1.min(to)));
        open = true;
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_cut_at_the_edges_of_the_graph_and_broken_where_the_train_leaves_it() {
        let place = |t, d| (GameTime(t), d);
        let places =
            [place(0, Some(0.0)), place(100, Some(1000.0)), place(200, None), place(300, Some(500.0)), place(400, Some(0.0))];
        let lines = unbroken(&places, GameTime(50), GameTime(350));
        let point = |t, distance| GraphPoint { time: GameTime(t), distance };
        assert_eq!(lines, vec![vec![point(50, 500.0), point(100, 1000.0)], vec![point(300, 500.0), point(350, 250.0)]]);
    }

    #[test]
    fn a_standing_train_is_kept_as_the_two_ends_of_its_stand() {
        let mut track = Track::default();
        for minute in 0..60 {
            track.add(GameTime(minute * 60), Vec2::new(5.0, 5.0));
        }
        track.add(GameTime(3600), Vec2::new(500.0, 5.0));
        assert_eq!(track.points.iter().map(|p| p.0.0).collect::<Vec<_>>(), vec![0, 59 * 60, 3600]);
        track.forget(GameTime(59 * 60 + 10));
        assert_eq!(track.points.len(), 2, "the point the line comes from is kept");
    }
}
