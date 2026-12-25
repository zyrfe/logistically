//! Track booked by time: which section of the line each turn of a timetable has, from when
//! to when, where trains cross, and where two of them want the same section at once.
//!
//! What a player can count on:
//!
//! - One train at a time has a section, from the moment it is let on to that stretch of
//!   line until its last wagon is off it, with a margin either side
//!   ([`crate::Rules::booking_margin`]). A train may not set out along single track to a
//!   place that is taken, so the platform at the far end is booked from then too.
//! - The bookings belong to the times in the timetable: a daily 07:00 has the same ones
//!   every day it runs, and a weekly train books its own days and no others.
//! - The train booked first has the first claim. Each train after it is fitted round those
//!   before: it waits at stops and in loops, for no longer than
//!   [`crate::Rules::crossing_wait_most`], for the line ahead to be clear.
//! - Waiting is no answer if it would keep the train out past its own next turn.
//! - What waiting cannot solve is a conflict, and is kept and shown.
//! - A train stands at its first stop between turns, and has the platform all that time.
//!
//! Bookings are worked out when a timetable is set or taken away, when track opens, and
//! when a train has come to take more or less time over its turns than they allow for. What
//! was booked before is kept for the days the train graph goes back.
use crate::rating::LegPlan;
use crate::sections::{Section, SectionKind, Sections, near_node};
use crate::trains::Service;
use crate::timetable::{Booked, Hours, Departure, Timetable, day_words};
use crate::{Refusal, Simulation, TrainId};
use logistically_core::{GameTime, Span, TimeOfDay, Weekday, Weekdays};
use logistically_rail::{DirEdge, Network, TrackPos};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

pub(crate) const DAY: i64 = Span::DAY.0;
pub(crate) const WEEK: i64 = 7 * DAY;
/// Tries at fitting one departure round the other trains before the conflicts left are
/// taken as they are.
const TRIES: usize = 80;

/// One train's passage along a chain, in seconds after it leaves its last stop.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Visit {
    pub chain: usize,
    /// It runs the way the chain does.
    pub forward: bool,
    /// Its head comes on to the chain.
    pub enter: f64,
    /// Its head is at the end of it, or it has come to its stop.
    pub end: f64,
    /// Each section it takes, when its tail is clear of it, and whether it is standing on
    /// it when the leg ends.
    pub holds: Vec<(Arc<Section>, f64, bool)>,
}

/// A leg of a service as the sections it runs over.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Path {
    pub visits: Vec<Visit>,
    pub seconds: f64,
    pub length: f64,
}

/// A section held for a while, in seconds after the turn is booked to begin.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct Slot {
    pub section: Arc<Section>,
    pub forward: bool,
    pub from: i64,
    pub to: i64,
    /// The leg it is held for: the one it was come to by.
    pub leg: usize,
    /// When the turn is over, if the train then stands here until its next.
    pub rests: Option<i64>,
}

/// A wait in a loop on the way.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct Hold {
    pub leg: usize,
    /// Which visit of the leg it comes at the end of.
    pub visit: usize,
    pub at: TrackPos,
    /// Seconds into the leg's run, had it not stopped, when it stops.
    pub after: f64,
    /// Seconds after the turn began.
    pub from: i64,
    pub until: i64,
    /// The train it waits for.
    pub with: TrainId,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct Crossing {
    pub with: TrainId,
    pub place: Arc<str>,
    pub at: i64,
    pub days: Weekdays,
    pub wait: i64,
}

/// When one side of a conflict has the section, in seconds after the departure of the train
/// the conflict was found for, without margins.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct Side {
    pub from: i64,
    pub to: i64,
    /// When it has nothing more to do there but stand until its next turn.
    rests: Option<i64>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct Conflict {
    pub with: TrainId,
    pub section: Arc<Section>,
    /// They run opposite ways.
    pub opposed: bool,
    /// The train it was found for, and the other.
    pub own: Side,
    pub other: Side,
    /// While both have it, margins included.
    pub from: i64,
    pub to: i64,
    /// The days this train's turn begins on.
    pub days: Weekdays,
}

impl Conflict {
    /// While both have it, or between the one leaving it and the other coming if only
    /// their margins meet.
    pub fn bare(&self) -> (i64, i64) {
        let (a, b) = (self.own.from.max(self.other.from), self.own.to.min(self.other.to));
        (a.min(b), a.max(b))
    }

    /// Whether each side does no more than stand there between its turns.
    fn resting(&self) -> (bool, bool) {
        let until = self.own.to.min(self.other.to);
        let rests = |side: &Side| side.rests.is_some_and(|since| since < until);
        (rests(&self.own), rests(&self.other))
    }
}

/// One departure of a timetable, worked out.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct Working {
    pub departure: Departure,
    /// Arrival at and departure from each stop, the first again at the end.
    pub calls: Vec<(i64, i64)>,
    pub slots: Vec<Slot>,
    pub holds: Vec<Hold>,
    pub crossings: Vec<Crossing>,
    /// Waits at stops for another train to be out of the way: which stop, how long, who.
    pub stop_waits: Vec<(usize, i64, TrainId)>,
    pub conflicts: Vec<Conflict>,
}

impl Working {
    /// Whether it waits anywhere for a train that `about` holds for.
    fn waits_for(&self, about: impl Fn(TrainId) -> bool) -> bool {
        self.holds.iter().map(|h| h.with).chain(self.stop_waits.iter().map(|w| w.2)).any(about)
    }

    pub fn waiting(&self) -> i64 {
        self.holds.iter().map(|h| h.until - h.from).sum::<i64>() + self.stop_waits.iter().map(|w| w.1).sum::<i64>()
    }
}

/// What every train already booked has, by section: seconds from the week's first
/// midnight, without margins.
#[derive(Clone, Debug, Default)]
pub(crate) struct Busy(BTreeMap<usize, Vec<Taken>>);

#[derive(Clone, Debug)]
struct Taken {
    train: TrainId,
    from: i64,
    to: i64,
    forward: bool,
    rests: Option<i64>,
    section: Arc<Section>,
}

impl Busy {
    pub fn add<'a>(&mut self, train: TrainId, workings: impl IntoIterator<Item = &'a Working>) {
        for working in workings {
            for moment in moments(&working.departure) {
                for slot in &working.slots {
                    self.0.entry(slot.section.id).or_default().push(Taken {
                        train,
                        from: moment + slot.from,
                        to: moment + slot.to,
                        forward: slot.forward,
                        rests: slot.rests.map(|r| moment + r),
                        section: slot.section.clone(),
                    });
                }
            }
        }
    }

    /// Every booking of a section that comes within `margin` of being needed in a week
    /// that repeats, moved to the week in which it does.
    fn meeting(&self, section: usize, from: i64, to: i64, margin: i64) -> impl Iterator<Item = (&Taken, i64, i64)> {
        self.0.get(&section).into_iter().flatten().flat_map(move |t| {
            [-WEEK, 0, WEEK]
                .into_iter()
                .map(move |week| (t, t.from + week, t.to + week))
                .filter(move |(_, a, b)| from - margin < b + margin && a - margin < to + margin)
        })
    }
}

/// What was booked, by every train, for as long as that stood.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Edition {
    pub from: GameTime,
    /// The far future, for the one in force.
    pub until: GameTime,
    pub trains: Vec<Drawn>,
}

/// One train's part of an edition.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct Drawn {
    pub train: TrainId,
    /// Its timetable, the first turn made to it, and the bookings of each departure.
    pub table: Option<(Timetable, GameTime, Vec<Arc<Working>>)>,
    /// The turn it was out on, if that was begun under another.
    pub out: Option<(GameTime, Arc<Working>)>,
}

/// When a departure falls, in seconds from the week's first midnight.
pub(crate) fn moments(departure: &Departure) -> impl Iterator<Item = i64> {
    let at = i64::from(departure.at.0);
    departure.days.days().map(move |day| day.index() as i64 * DAY + at)
}

/// Seconds from a departure until the next in its timetable, on the day that comes
/// soonest.
fn until_next(table: &Timetable, departure: &Departure) -> i64 {
    let all: Vec<i64> = table.departures.iter().flat_map(|d| moments(d).collect::<Vec<_>>()).collect();
    moments(departure)
        .flat_map(|from| all.iter().map(move |to| (to - from - 1).rem_euclid(WEEK) + 1))
        .min()
        .unwrap_or(WEEK)
}

impl Path {
    /// Where a train can be told to wait at the end of a visit, if it goes by this road.
    pub fn waits_at(&self, sections: &Sections, visit: usize, road: usize) -> Option<TrackPos> {
        // Not where it stops, or where it stands as the leg begins.
        if visit == 0 || visit + 1 == self.visits.len() || sections.chains[road].roads.is_empty() {
            return None;
        }
        let way = usize::from(!self.visits[visit].forward);
        sections.chains[road].waits[way].filter(|(_, room)| *room >= self.length).map(|w| w.0)
    }

    /// The sections a planned leg runs over. Nothing if the plan is of track since changed.
    pub fn of(plan: &LegPlan, sections: &Sections, net: &Network) -> Option<Path> {
        let mut passes = plan.passes.clone();
        // The track it starts on is given from its tail; put it in the order it leaves it.
        let first = passes.iter().take_while(|p| p.enter <= 0.0).count();
        if let Some(next) = passes.get(first) {
            let from = near_node(net, DirEdge::new(next.edge, next.dir))?;
            let touches = |p: &logistically_rail::EdgePass| {
                net.edge(p.edge).is_some_and(|e| e.spec.from.0 == from || e.spec.to.0 == from)
            };
            if first > 1 && touches(&passes[0]) && !touches(&passes[first - 1]) {
                passes[..first].reverse();
            }
        }
        let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
        for (i, pass) in passes.iter().enumerate() {
            let chain = sections.chain_of(pass.edge)?;
            match groups.last_mut().filter(|g| g.0 == chain) {
                Some(group) => group.1.push(i),
                None => groups.push((chain, vec![i])),
            }
        }
        // The part of a chain that stretches of track cover.
        let covered = |chain: usize, stretches: &[(logistically_rail::EdgeId, f64, f64)]| {
            stretches
                .iter()
                .filter_map(|&(edge, a, b)| sections.along(edge, a, b))
                .filter(|s| s.0 == chain)
                .fold(None, |all: Option<(f64, f64)>, s| {
                    Some(all.map_or((s.1, s.2), |(a, b)| (a.min(s.1), b.max(s.2))))
                })
        };
        let mut visits = Vec::with_capacity(groups.len());
        for (g, (index, group)) in groups.iter().enumerate() {
            let chain = &sections.chains[*index];
            let next = groups.get(g + 1).map(|n| &passes[n.1[0]]);
            let (from, to) = (covered(*index, &plan.starts), covered(*index, &plan.stands));
            let entered = passes[group[0]].enter;
            // Where on the chain it was when it came on, and where it was when it left.
            let begins = if g == 0 || entered <= 0.0 {
                from.unwrap_or((0.0, chain.length))
            } else {
                let pass = passes[group[0]];
                if sections.runs_forward(DirEdge::new(pass.edge, pass.dir))? { (0.0, 0.0) } else { (chain.length, chain.length) }
            };
            let ends = match next {
                Some(next) => {
                    let node = near_node(net, DirEdge::new(next.edge, next.dir))?;
                    if node == chain.ends[1] { (chain.length, chain.length) } else { (0.0, 0.0) }
                }
                None => to.unwrap_or(begins),
            };
            let forward = ends.0 + ends.1 >= begins.0 + begins.1;
            let (mut low, mut high) = (begins.0.min(ends.0), begins.1.max(ends.1));
            // Turned back part-way: it was on everything it ran over.
            for &i in group.iter().filter(|&&i| passes[i].enter > 0.0 && passes[i].clear.is_some()) {
                let (_, a, b) = sections.whole_edge(passes[i].edge)?;
                (low, high) = (low.min(a), high.max(b));
            }
            let mut holds = Vec::new();
            for (section, a, b) in &chain.sections {
                let (a, b) = (a.max(low), b.min(high));
                let stands = next.is_none() && to.is_some_and(|t| b.min(t.1) - a.max(t.0) > 0.0);
                if b - a <= 1.0 && !stands {
                    continue;
                }
                let clear = group
                    .iter()
                    .filter(|&&i| sections.whole_edge(passes[i].edge).is_some_and(|(_, c, d)| c < b && d > a))
                    .map(|&i| passes[i].clear.unwrap_or(plan.seconds))
                    .fold(entered, f64::max);
                holds.push((section.clone(), if stands { plan.seconds } else { clear }, stands));
            }
            let end = next.map_or(plan.seconds, |next| next.enter);
            visits.push(Visit { chain: *index, forward, enter: entered, end, holds });
        }
        // A train that only passes through a loop leaves the platform there to those that
        // call at it: the railway sends it round by another road when one stands there.
        let last = visits.len().saturating_sub(1);
        for visit in visits.iter_mut().take(last).skip(1) {
            let platform = |road: usize| sections.chains[road].sections.iter().any(|s| s.0.kind == SectionKind::Platform);
            let round = sections.chains[visit.chain].roads.iter().copied().find(|&road| !platform(road));
            if let Some(road) = round.filter(|_| platform(visit.chain)) {
                let clear = visit.holds.iter().map(|h| h.1).fold(visit.end, f64::max);
                visit.chain = road;
                visit.holds = sections.chains[road].sections.iter().map(|s| (s.0.clone(), clear, false)).collect();
            }
        }
        Some(Path { visits, seconds: plan.seconds, length: plan.length })
    }
}

/// Everything a departure is fitted from.
struct Fitting<'a> {
    sections: &'a Sections,
    paths: &'a [&'a Path],
    /// Seconds each leg takes, and the least the train then stands.
    legs: &'a [(i64, i64)],
    table: &'a Timetable,
    margin: i64,
    /// What stopping and starting again adds to a run.
    stopping: i64,
    longest: i64,
    /// The least a train stands at its first stop between turns.
    dwell: i64,
    /// Conflicts no longer than this, margins included, are let pass.
    slip: i64,
    /// Arrival at and departure from each stop as it was booked before, if it is to leave none
    /// earlier.
    held: &'a [(i64, i64)],
}

/// Arrival at and departure from each stop, by train and when its turn begins.
type Calls = HashMap<(TrainId, TimeOfDay), Vec<(i64, i64)>>;
/// The bookings of every train with a timetable, and the times they were worked out from.
type BookingsNow = BTreeMap<TrainId, (Vec<Arc<Working>>, Vec<Vec<(i64, i64)>>)>;

/// Somewhere a train can be made to wait: a stop, or the end of a visit to a loop.
type Point = (usize, Option<usize>);

/// The choices made for one departure so far.
#[derive(Clone, Default)]
struct Choices {
    waits: HashMap<Point, (i64, TrainId)>,
    /// The road taken through a loop, where it is not the one the railway would choose.
    roads: HashMap<(usize, usize), usize>,
}

/// A booking as it is tried, with the place the train could wait to put it off.
struct Tried {
    slot: Slot,
    before: Option<Point>,
    /// The visit it belongs to, if the train could wait at the end of it.
    here: Option<Point>,
    /// The stop it stands at, if it does.
    stop: Option<Point>,
}

impl Fitting<'_> {
    /// Whether a train can be told to wait at the end of a visit, on this road.
    fn waits_at(&self, leg: usize, visit: usize, road: usize) -> Option<TrackPos> {
        self.paths[leg].waits_at(self.sections, visit, road)
    }

    /// The turn as it goes with these choices.
    fn run(&self, choices: &Choices, next: i64) -> (Vec<Tried>, Vec<(i64, i64)>, Vec<Hold>) {
        let count = self.paths.len();
        let mut tried: Vec<Tried> = Vec::new();
        let mut calls = vec![(0, 0)];
        let mut holds = Vec::new();
        let mut leaves = 0i64;
        let mut before: Option<Point> = None;
        for (leg, path) in self.paths.iter().enumerate() {
            let scale = self.legs[leg].0 as f64 / path.seconds.max(1.0);
            let mut added = 0i64;
            for (v, visit) in path.visits.iter().enumerate() {
                let at = |seconds: f64, added: i64| leaves + (seconds * scale).round() as i64 + added;
                let enter = at(visit.enter, added);
                let road = choices.roads.get(&(leg, v)).copied().unwrap_or(visit.chain);
                let here = self.waits_at(leg, v, road).map(|_| (leg, Some(v)));
                let wait = here.and_then(|p| choices.waits.get(&p)).copied();
                if let Some((wait, with)) = wait.filter(|w| w.0 > 0)
                    && let Some(pos) = self.waits_at(leg, v, road) {
                    let from = at(visit.end, added);
                    holds.push(Hold { leg, visit: v, at: pos, after: visit.end * scale, from, until: from + wait, with });
                    added += wait + self.stopping;
                }
                let mut take = |section: &Arc<Section>, clear: f64, stands: bool| {
                    let to = at(clear, added);
                    // It has stood on this one since it came in.
                    if v == 0
                        && let Some(stood) =
                            tried.iter_mut().rev().find(|t| leg > 0 && t.slot.leg == leg - 1 && t.slot.section.id == section.id)
                        && stood.slot.to >= leaves
                    {
                        stood.slot.to = to;
                        return;
                    }
                    let rests = (stands && leg + 1 == count && next > to).then_some(to);
                    let to = if !stands {
                        to
                    } else if leg + 1 == count {
                        next.max(to)
                    } else {
                        self.leaves(choices, leg, to)
                    };
                    let slot = Slot { section: section.clone(), forward: visit.forward, from: enter, to, leg, rests };
                    tried.push(Tried { slot, before, here, stop: stands.then_some((leg, None)) });
                };
                if road == visit.chain {
                    visit.holds.iter().for_each(|(s, clear, stands)| take(s, *clear, *stands));
                } else {
                    let clear = visit.holds.iter().map(|h| h.1).fold(visit.end, f64::max);
                    self.sections.chains[road].sections.iter().for_each(|(s, ..)| take(s, clear, false));
                }
                before = here.or(before);
            }
            let arrives = leaves + self.legs[leg].0 + added;
            leaves = if leg + 1 == count { next.max(arrives) } else { self.leaves(choices, leg, arrives) };
            calls.push((arrives, leaves));
            before = Some((leg, None));
        }
        (tried, calls, holds)
    }

    /// When the train leaves the stop at the end of a leg, having come to it at `arrives`.
    fn leaves(&self, choices: &Choices, leg: usize, arrives: i64) -> i64 {
        let held = self.table.not_before.get(leg + 1).copied().flatten().map_or(0, |s| s.0);
        let before = self.held.get(leg + 1).map_or(0, |call| call.1);
        (arrives + self.legs[leg].1).max(held).max(before) + choices.waits.get(&(leg, None)).map_or(0, |w| w.0)
    }

    /// Fits a departure round what others have booked, waiting where that helps.
    fn fit(&self, departure: Departure, busy: &Busy) -> Working {
        self.try_to_fit(departure, busy, false).expect("conflicts are allowed")
    }

    /// The same, or nothing as soon as a conflict is found that no waiting solves.
    fn fit_clear(&self, departure: Departure, busy: &Busy) -> Option<Working> {
        self.try_to_fit(departure, busy, true).filter(|w| w.conflicts.is_empty())
    }

    fn try_to_fit(&self, departure: Departure, busy: &Busy, only_clear: bool) -> Option<Working> {
        let days: Vec<i64> = moments(&departure).collect();
        let next = until_next(self.table, &departure);
        let mut choices = Choices::default();
        // It must be back in time for its next turn, waits and all. A turn too long for its
        // timetable as it is cannot be held to that.
        let home = |choices: &Choices| self.run(choices, next).1.last().map_or(0, |c| c.0) + self.dwell;
        let back_by = if home(&choices) <= next { next } else { i64::MAX };
        // Conflicts that no waiting solves: which section, on which leg, with whom.
        let mut given_up: Vec<(usize, usize, TrainId)> = Vec::new();
        let mut tried_roads: Vec<(usize, usize, usize)> = Vec::new();
        for _ in 0..TRIES {
            let (tried, ..) = self.run(&choices, next);
            let mut worst: Option<(&Tried, i64, TrainId)> = None;
            for t in &tried {
                let s = &t.slot;
                if worst.as_ref().is_some_and(|w| w.0.slot.from <= s.from) {
                    continue;
                }
                let need = days
                    .iter()
                    .flat_map(|day| {
                        busy.meeting(s.section.id, day + s.from, day + s.to, self.margin)
                            .filter(move |(_, a, b)| {
                                (day + s.to).min(*b) - (day + s.from).max(*a) + 2 * self.margin > self.slip
                            })
                            .map(move |(who, _, to)| (to + 2 * self.margin - (day + s.from), who.train))
                    })
                    .filter(|(_, who)| !given_up.contains(&(s.section.id, s.leg, *who)))
                    .max_by_key(|n| n.0);
                if let Some((need, who)) = need {
                    worst = Some((t, need, who));
                }
            }
            let Some((t, need, who)) = worst else { break };
            // Another road of the loop, if there is one it has not been put off already.
            if let Some((leg, Some(visit))) = t.here {
                let now = choices.roads.get(&(leg, visit)).copied().unwrap_or(self.paths[leg].visits[visit].chain);
                tried_roads.push((leg, visit, now));
                let other = self.sections.chains[now].roads.iter().copied().find(|&road| {
                    !tried_roads.contains(&(leg, visit, road)) && self.waits_at(leg, visit, road).is_some()
                });
                if let Some(road) = other {
                    choices.roads.insert((leg, visit), road);
                    continue;
                }
                // Neither will do: it must come later instead of standing here.
                choices.waits.remove(&(leg, Some(visit)));
                tried_roads.retain(|r| (r.0, r.1) != (leg, visit));
            }
            // Nor is there any use in waiting at a stop the train comes to later.
            if let Some(stop) = t.stop {
                choices.waits.remove(&stop);
            }
            // Whole minutes, as timetables are written.
            let need = (need + 59) / 60 * 60;
            let solved = t.before.filter(|_| need > 0).is_some_and(|point| {
                let wait = choices.waits.entry(point).or_insert((0, who));
                *wait = (wait.0 + need, who);
                wait.0 <= self.longest
            }) && home(&choices) <= back_by;
            if !solved {
                if only_clear {
                    return None;
                }
                given_up.push((t.slot.section.id, t.slot.leg, who));
                choices = Choices::default();
                tried_roads.clear();
            }
        }
        let (tried, calls, holds) = self.run(&choices, next);
        let slots: Vec<Slot> = tried.into_iter().map(|t| t.slot).collect();
        let mut stop_waits: Vec<(usize, i64, TrainId)> = choices
            .waits
            .iter()
            .filter(|((_, visit), wait)| visit.is_none() && wait.0 > 0)
            .map(|((leg, _), wait)| (leg + 1, wait.0, wait.1))
            .collect();
        stop_waits.sort_by_key(|w| w.0);
        let conflicts = conflicts(&departure, &slots, busy, self.margin, self.slip);
        let crossings = crossings(&departure, &slots, &holds, busy);
        Some(Working { departure, calls, slots, holds, crossings, stop_waits, conflicts })
    }
}

/// Where a train wants what others have booked, for longer than `slip`.
fn conflicts(departure: &Departure, slots: &[Slot], busy: &Busy, margin: i64, slip: i64) -> Vec<Conflict> {
    let mut out: Vec<Conflict> = Vec::new();
    for slot in slots {
        for day in departure.days.days() {
            let moment = day.index() as i64 * DAY + i64::from(departure.at.0);
            for (who, a, b) in busy.meeting(slot.section.id, moment + slot.from, moment + slot.to, margin) {
                let from = slot.from.max(a - moment) - margin;
                let to = slot.to.min(b - moment) + margin;
                if to - from <= slip {
                    continue;
                }
                let own = Side { from: slot.from, to: slot.to, rests: slot.rests };
                let rests = who.rests.map(|r| r - who.from + a - moment);
                let other = Side { from: a - moment, to: b - moment, rests };
                let same = |c: &&mut Conflict| {
                    c.with == who.train && c.section.id == slot.section.id && (c.own, c.other) == (own, other)
                };
                match out.iter_mut().find(same) {
                    Some(c) => c.days = c.days.with(day),
                    None => out.push(Conflict {
                        with: who.train,
                        section: who.section.clone(),
                        opposed: who.forward != slot.forward,
                        own,
                        other,
                        from,
                        to,
                        days: Weekdays::of(&[day]),
                    }),
                }
            }
        }
    }
    out.sort_by_key(|c| c.from);
    out
}

/// Where a train meets others in the loops it goes through.
fn crossings(departure: &Departure, slots: &[Slot], holds: &[Hold], busy: &Busy) -> Vec<Crossing> {
    let mut out: Vec<Crossing> = Vec::new();
    for slot in slots {
        let Some(place) = &slot.section.group else { continue };
        // Of the bookings of the other roads of the same loop.
        let others = busy.0.values().flatten().filter(|t| {
            t.section.group.as_ref() == Some(place) && t.section.id != slot.section.id && t.forward != slot.forward
        });
        for other in others {
            for day in departure.days.days() {
                let moment = day.index() as i64 * DAY + i64::from(departure.at.0);
                for week in [-WEEK, 0, WEEK] {
                    let (a, b) = (other.from + week - moment, other.to + week - moment);
                    if a >= slot.to || b <= slot.from {
                        continue;
                    }
                    let at = slot.from.max(a);
                    match out.iter_mut().find(|c| c.with == other.train && c.place == *place && (c.at - at).abs() < 60) {
                        Some(c) => c.days = c.days.with(day),
                        None => {
                            let hold = holds.iter().find(|h| h.from >= slot.from && h.until <= slot.to);
                            out.push(Crossing {
                                with: other.train,
                                place: place.clone(),
                                at,
                                days: Weekdays::of(&[day]),
                                wait: hold.map_or(0, |h| h.until - h.from),
                            });
                        }
                    }
                }
            }
        }
    }
    out.sort_by_key(|c| (c.at, c.with));
    out
}

impl Simulation {
    /// Works out bookings: afresh for the trains in `afresh`, with none booked to leave a stop
    /// on its way earlier than in `no_earlier`. The rest keep the ones they have, and only
    /// whom they cross or conflict with is looked at again.
    fn draw_all(&mut self, afresh: &BTreeSet<TrainId>, no_earlier: &Calls) {
        let mut busy = Busy::default();
        for train in self.in_order_booked() {
            let booked = self.services[&train].booked.as_ref().expect("listed as booked");
            // Trains that were clear of each other are not in conflict for a minute's change
            // in how long they take.
            let slip = if booked.insisted { 0 } else { self.rules.bookings_may_slip };
            let (workings, drawn_for) = if afresh.contains(&train) {
                let times = booked.table.departures.iter().map(|d| self.leg_times(train, Some(d.at))).collect();
                (self.draw_letting(train, &booked.table, &busy, slip, no_earlier), times)
            } else {
                let kept = booked.workings.iter().map(|w| {
                    let conflicts = conflicts(&w.departure, &w.slots, &busy, self.rules.booking_margin, slip);
                    let crossings = crossings(&w.departure, &w.slots, &w.holds, &busy);
                    Working { conflicts, crossings, ..(**w).clone() }
                });
                (kept.collect(), booked.drawn_for.clone())
            };
            busy.add(train, &workings);
            let service = self.services.get_mut(&train).expect("listed as booked");
            let booked = service.booked.as_mut().expect("listed as booked");
            booked.workings = workings.into_iter().map(Arc::new).collect();
            booked.drawn_for = drawn_for;
            // The turn it is out on keeps to the new bookings, if it is still in the table.
            let calendar = self.land.calendar;
            if let Some(turn) = service.turns.iter_mut().rev().find(|t| t.state == crate::TurnState::Running)
                && let Some(due) = turn.booked
            {
                let new = booked.working(&calendar, due);
                if turn.working.is_some() && new.is_some() {
                    turn.working = new;
                }
            }
        }
    }

    /// Notes what is booked from now on, if that has changed, so that the past can be shown
    /// as it stood.
    fn keep_edition(&mut self) {
        let (now, calendar) = (self.now(), self.calendar());
        let trains: Vec<Drawn> = self
            .services
            .iter()
            .filter_map(|(&train, service)| {
                let booked = service.booked.as_ref();
                // A turn begun under a timetable it no longer has.
                let out = service.running().and_then(|turn| {
                    let due = turn.booked?;
                    let still = booked.is_some_and(|b| due >= b.begins && b.working(&calendar, due).is_some());
                    if still { None } else { Some((due, turn.working.clone()?)) }
                });
                let table = booked.map(|b| (b.table.clone(), b.begins, b.workings.clone()));
                (table.is_some() || out.is_some()).then_some(Drawn { train, table, out })
            })
            .collect();
        if self.editions.back().is_some_and(|last| last.trains == trains) {
            return;
        }
        let old = now + Span::days(-self.rules.graph_days);
        if let Some(last) = self.editions.back_mut() {
            last.until = now;
        }
        self.editions.retain(|e| e.until > old && e.until > e.from);
        self.editions.push_back(Edition { from: now, until: GameTime(i64::MAX), trains });
    }

    /// The trains with timetables, those booked first before those booked after.
    fn in_order_booked(&self) -> Vec<TrainId> {
        let mut trains: Vec<(u64, TrainId)> =
            self.services.iter().filter_map(|(t, s)| Some((s.booked.as_ref()?.order, *t))).collect();
        trains.sort_unstable();
        trains.into_iter().map(|t| t.1).collect()
    }

    /// What every train but one has booked. These are the bookings in force and not a fresh
    /// drawing of them, which could differ as measured times do, and find conflicts with
    /// trains that are running clear of each other.
    pub(crate) fn busy_without(&self, train: TrainId) -> Busy {
        let mut busy = Busy::default();
        for (&other, service) in self.services.iter().filter(|(t, _)| **t != train) {
            busy.add(other, service.booked.iter().flat_map(|b| &b.workings).map(|w| &**w));
        }
        busy
    }

    /// The times a train could best be given for those `wanted`: moved clear of others as
    /// [`Simulation::clear_of_others`] does, unless it has times now that conflict with
    /// nobody and serve about as well. It would be no help to be told to change those for a
    /// minute's difference in what was last measured.
    pub(crate) fn best_times(
        &self,
        train: TrainId,
        wanted: Timetable,
        busy: &Busy,
        hours: Hours,
        allowed: impl Fn(&Timetable, &[i64]) -> bool,
    ) -> (Timetable, Vec<Working>) {
        let waiting = |workings: &[Working]| workings.iter().map(Working::waiting).sum::<i64>() / 60;
        let clear = |workings: &[Working]| !workings.is_empty() && workings.iter().all(|w| w.conflicts.is_empty());
        let mut sorted = wanted.departures.clone();
        sorted.sort_by_key(|d| d.at);
        // Minutes moved, for a table with as many departures on the same days.
        let moved = |table: &Timetable| {
            let mut times = table.departures.clone();
            times.sort_by_key(|d| d.at);
            let alike = times.len() == sorted.len() && times.iter().zip(&sorted).all(|(a, b)| a.days == b.days);
            let each = || times.iter().zip(&sorted).map(|(a, b)| (i64::from(a.at.0) - i64::from(b.at.0)).abs() / 60);
            (alike && each().all(|m| m <= self.rules.departure_moves_most)).then(|| each().sum::<i64>())
        };
        let (table, workings) = self.clear_of_others(train, wanted, busy, allowed);
        let kept = self.clear_in_force(train).filter(|b| b.table.not_before.is_empty()).and_then(|b| {
            let within = b.workings.iter().all(|w| {
                let out = (i64::from(w.departure.at.0) - i64::from(hours.from.0)).rem_euclid(DAY);
                let back = out + w.calls.last().map_or(0, |c| c.0);
                hours.length.0 >= DAY || back <= hours.length.0 + self.rules.booking_grace
            });
            Some((b, moved(&b.table).filter(|_| within)?))
        });
        if let Some((booked, moves)) = kept {
            let now: Vec<Working> = booked.workings.iter().map(|w| (**w).clone()).collect();
            // Like is compared with like: both by what is measured now, if that will do.
            let again = self.draw(train, &booked.table, busy);
            let cost = moves + waiting(if clear(&again) { &again } else { &now });
            let near = self.rules.keeps_times_for * now.len() as i64;
            let found = moved(&table).unwrap_or(0) + waiting(&workings);
            if !clear(&workings) || cost <= found + near {
                return (booked.table.clone(), now);
            }
        }
        (table, workings)
    }

    /// A train's timetable, if it has one and it conflicts with nobody.
    pub(crate) fn clear_in_force(&self, train: TrainId) -> Option<&Booked> {
        let booked = self.services.get(&train)?.booked.as_ref()?;
        let with = |t: TrainId, w: &Working| w.conflicts.iter().any(|c| t == train || c.with == train);
        let clash = self
            .services
            .iter()
            .any(|(t, s)| s.booked.iter().flat_map(|b| &b.workings).any(|w| with(*t, w)));
        (!booked.workings.is_empty() && !clash).then_some(booked)
    }

    /// Seconds each leg of a service takes, and the least it then stands: on turns booked to
    /// leave at a time of day, if one is given.
    fn leg_times(&self, train: TrainId, at: Option<TimeOfDay>) -> Vec<(i64, i64)> {
        self.legs_at(train, at).unwrap_or_default().iter().map(|l| (l.run.0, l.stand.0)).collect()
    }

    /// Works out the bookings of a timetable, fitted round what is already taken. Nothing
    /// if the railway cannot yet say how a leg would be run.
    pub(crate) fn draw(&self, train: TrainId, table: &Timetable, busy: &Busy) -> Vec<Working> {
        self.draw_letting(train, table, busy, 0, &Calls::new())
    }

    /// The same, letting pass conflicts no longer than `slip`, and leaving no stop on the way
    /// earlier than in `no_earlier`.
    fn draw_letting(
        &self,
        train: TrainId,
        table: &Timetable,
        busy: &Busy,
        slip: i64,
        no_earlier: &Calls,
    ) -> Vec<Working> {
        let fitted = table.departures.iter().map(|d| {
            let held = no_earlier.get(&(train, d.at)).map_or(&[][..], Vec::as_slice);
            self.fitting(train, table, d.at, |f| Fitting { slip: slip.max(f.slip), held, ..f }.fit(*d, busy))
        });
        fitted.collect::<Option<_>>().unwrap_or_default()
    }

    fn fitting<T>(
        &self,
        train: TrainId,
        table: &Timetable,
        at: TimeOfDay,
        with: impl FnOnce(Fitting) -> T,
    ) -> Option<T> {
        let service = self.services.get(&train)?;
        let paths: Vec<&Path> = service.paths.iter().map(Option::as_ref).collect::<Option<_>>()?;
        // A departure it runs clear of others now is as clear in another timetable.
        let runs = |b: &Booked| b.table.departures.iter().any(|d| d.at == at);
        let slip = if self.clear_in_force(train).is_some_and(runs) { self.rules.bookings_may_slip } else { 0 };
        let legs = self.leg_times(train, Some(at));
        if legs.len() != paths.len() || paths.is_empty() {
            return None;
        }
        Some(with(Fitting {
            sections: &self.sections,
            paths: &paths,
            legs: &legs,
            table,
            margin: self.rules.booking_margin,
            stopping: self.rules.loop_stop_costs,
            longest: self.rules.crossing_wait_most,
            dwell: self.rules.stop_dwell as i64,
            slip,
            held: &[],
        }))
    }

    /// Moves the departures of a timetable, each by no more than the rules allow, to the
    /// times nearest to those asked for at which the train is clear of others, counting a
    /// minute's wait on the way as a minute's move. `allowed` says whether the train could
    /// keep to a table, given the seconds each departure's turn waits. A departure for which
    /// no time is clear stays where it was asked for: moving it would help nobody.
    pub(crate) fn clear_of_others(
        &self,
        train: TrainId,
        mut table: Timetable,
        busy: &Busy,
        allowed: impl Fn(&Timetable, &[i64]) -> bool,
    ) -> (Timetable, Vec<Working>) {
        let reach = self.rules.departure_moves_most;
        let asked = table.departures.clone();
        let mut waits = vec![0; asked.len()];
        for i in 0..asked.len() {
            // Minutes moved and waited, then those waited: of two that cost the same, better
            // the one that stands longer at home and shorter out on the line.
            let mut best: Option<((i64, i64), Departure, i64)> = None;
            for minutes in (0..=reach).flat_map(|m| [m, -m]).skip(1) {
                if best.as_ref().is_some_and(|b| b.0.0 < minutes.abs()) {
                    break;
                }
                let Some(moved) = asked[i].moved(minutes) else { continue };
                table.departures[i] = moved;
                waits[i] = 0;
                if !allowed(&table, &waits) {
                    continue;
                }
                let Some(working) = self.fitting(train, &table, moved.at, |f| f.fit_clear(moved, busy)) else { break };
                let Some(working) = working else { continue };
                waits[i] = working.waiting();
                if !allowed(&table, &waits) {
                    continue;
                }
                let cost = (minutes.abs() + waits[i] / 60, waits[i] / 60);
                if best.as_ref().is_none_or(|b| cost < b.0) {
                    best = Some((cost, moved, waits[i]));
                }
            }
            (table.departures[i], waits[i]) = best.map_or((asked[i], 0), |b| (b.1, b.2));
        }
        // How long a train stands after one turn depends on when the next begins, so a move
        // may have been spoilt by one made after it.
        loop {
            let workings = self.draw(train, &table, busy);
            let spoilt = (0..workings.len())
                .find(|&i| table.departures[i] != asked[i] && !workings[i].conflicts.is_empty());
            let Some(i) = spoilt else { return (table, workings) };
            table.departures[i] = asked[i];
        }
    }

    /// Why no other time was found for a departure, for the player.
    pub(crate) fn no_time_why(&self, working: &Working) -> Option<(TimeOfDay, String)> {
        let c = working.conflicts.iter().max_by_key(|c| c.to - c.from)?;
        let (who, place) = (c.with.0 + 1, &c.section.name);
        let why = match c.resting() {
            (_, true) => format!("Train {who} stands at {place} between its turns"),
            (true, false) => format!("it would stand at {place} between turns when Train {who} wants it"),
            _ => format!("Train {who} has {place} booked"),
        };
        Some((working.departure.at, why))
    }

    /// The departures that could not be moved clear, in sentences: one for each reason,
    /// naming every departure it holds for.
    pub(crate) fn no_time_words(&self, workings: &[Working]) -> Vec<String> {
        let mut told: Vec<(Vec<TimeOfDay>, String)> = Vec::new();
        for (at, why) in workings.iter().filter_map(|w| self.no_time_why(w)) {
            match told.iter_mut().find(|(_, known)| *known == why) {
                Some((times, _)) => times.push(at),
                None => told.push((vec![at], why)),
            }
        }
        let within = minutes(self.rules.departure_moves_most * 60);
        told.into_iter()
            .map(|(times, why)| {
                let times: Vec<String> = times.iter().map(ToString::to_string).collect();
                let (them, are) = if times.len() > 1 { ("they", "are") } else { ("it", "is") };
                format!(
                    "No time within {within} of {} is clear and has the train back for its next turn, so {them} {are} not moved: {why}.",
                    times.join(" or ")
                )
            })
            .collect()
    }

    /// Whether a train's turns have come to take so much longer than its bookings allow that
    /// they are of no use, and if so draws them up again. One that takes less time keeps its
    /// bookings, as a train is not run ahead of its timetable.
    pub(crate) fn keep_bookings_true(&mut self, train: TrainId) {
        let Some(booked) = self.services.get(&train).and_then(|s| s.booked.as_ref()) else { return };
        // How late it would be all along its turn, setting out on time and taking as long as
        // it now does. Waits and stands with time to spare make up for some of it.
        let mut worst = 0i64;
        for (w, drawn_for) in booked.workings.iter().zip(&booked.drawn_for) {
            let mut late = 0i64;
            for (leg, (now, then)) in self.leg_times(train, Some(w.departure.at)).iter().zip(drawn_for).enumerate() {
                late = (late + now.0 - then.0).max(0);
                worst = worst.max(late);
                let waits: i64 = w.holds.iter().filter(|h| h.leg == leg).map(|h| h.until - h.from).sum();
                late = (late - waits).max(0);
                let Some(call) = w.calls.get(leg + 1) else { break };
                if leg + 1 < drawn_for.len() {
                    late = (call.0 + late + now.1 - call.1).max(0);
                    worst = worst.max(late);
                }
            }
        }
        if booked.workings.is_empty() || worst <= self.rules.bookings_redrawn_after {
            return;
        }
        self.redraw_and_tell(&[train]);
    }

    /// Every two trains that conflict, the one booked later first.
    fn clashing(&self) -> BTreeSet<(TrainId, TrainId)> {
        let of = |(train, s): (&TrainId, &Service)| {
            let train = *train;
            let workings: Vec<_> = s.booked.iter().flat_map(|b| b.workings.clone()).collect();
            workings.into_iter().flat_map(move |w| w.conflicts.iter().map(|c| (train, c.with)).collect::<Vec<_>>())
        };
        self.services.iter().flat_map(of).collect()
    }

    fn bookings_now(&self) -> BookingsNow {
        self.services
            .iter()
            .filter_map(|(t, s)| s.booked.as_ref().map(|b| (*t, (b.workings.clone(), b.drawn_for.clone()))))
            .collect()
    }

    fn put_back(&mut self, now: &BookingsNow) {
        for (train, (workings, drawn_for)) in now {
            if let Some(booked) = self.services.get_mut(train).and_then(|s| s.booked.as_mut()) {
                (booked.workings, booked.drawn_for) = (workings.clone(), drawn_for.clone());
            }
        }
    }

    /// Cuts the line afresh and brings the bookings up to date, and says so if trains now
    /// conflict that did not. Called whenever the track, a terminal, a train or a timetable
    /// changes. Those of the trains `changed`, and of any with none yet or whose track is no
    /// longer as it was, are worked out again. The rest are left alone if they can be, since
    /// others have been fitted round them and the player has been told of them.
    pub(crate) fn redraw_and_tell(&mut self, changed: &[TrainId]) {
        let ways = |sim: &Simulation, train: &TrainId| -> Vec<usize> {
            let paths = sim.services[train].paths.iter().flatten();
            paths.flat_map(|p| p.visits.iter().flat_map(|v| v.holds.iter().map(|h| h.0.id))).collect()
        };
        let order = self.in_order_booked();
        let went: Vec<Vec<usize>> = order.iter().map(|t| ways(self, t)).collect();
        self.cut_sections();
        let net = self.line.railway.network();
        for service in self.services.values_mut() {
            service.paths = service
                .legs
                .iter()
                .map(|leg| leg.plan.as_ref().and_then(|plan| Path::of(plan, &self.sections, net)))
                .collect();
        }
        let there: BTreeSet<usize> = self.sections.all().map(|s| s.id).collect();
        let mut afresh: BTreeSet<TrainId> = changed.iter().copied().filter(|t| order.contains(t)).collect();
        for (train, went) in order.iter().zip(&went) {
            let workings = &self.services[train].booked.as_ref().expect("listed as booked").workings;
            let stands = workings.iter().flat_map(|w| &w.slots).all(|s| there.contains(&s.section.id));
            if workings.is_empty() || !stands || *went != ways(self, train) {
                afresh.insert(*train);
            }
        }
        // Trains that wait for one which is no longer booked, or no longer before them.
        let place = |t: TrainId| order.iter().position(|o| *o == t);
        let needless: BTreeSet<TrainId> = order
            .iter()
            .enumerate()
            .filter(|(i, train)| {
                let gone = |with: TrainId| place(with).is_none_or(|p| p > *i);
                let workings = &self.services[train].booked.as_ref().expect("listed as booked").workings;
                !afresh.contains(train) && workings.iter().any(|w| w.waits_for(gone))
            })
            .map(|(_, train)| *train)
            .collect();

        let before = self.clashing();
        let newly = |sim: &Simulation| -> Vec<(TrainId, TrainId)> {
            sim.clashing().into_iter().filter(|&(a, b)| !before.contains(&(a, b)) && !before.contains(&(b, a))).collect()
        };
        let was = self.bookings_now();
        let calls: Calls = was
            .iter()
            .flat_map(|(train, (workings, _))| workings.iter().map(|w| ((*train, w.departure.at), w.calls.clone())))
            .collect();
        self.draw_all(&afresh, &Calls::new());
        if !newly(self).is_empty() {
            // Those booked after them are fitted round them again; and failing that, with
            // nobody booked to go on earlier than before, into the way of another.
            let first = order.iter().position(|t| afresh.contains(t)).unwrap_or(order.len());
            let after: BTreeSet<TrainId> = order[first..].iter().copied().collect();
            let tries = [(&after, &Calls::new()), (&after, &calls)];
            let solved = after != afresh
                && tries.into_iter().any(|(trains, no_earlier)| {
                    self.put_back(&was);
                    self.draw_all(trains, no_earlier);
                    newly(self).is_empty()
                });
            if !solved {
                self.put_back(&was);
                self.draw_all(&afresh, &Calls::new());
            }
        }
        if !needless.is_empty() {
            let (settled, clashes) = (self.bookings_now(), newly(self).len());
            self.draw_all(&needless, &Calls::new());
            if newly(self).len() > clashes {
                self.put_back(&settled);
                self.draw_all(&BTreeSet::new(), &Calls::new());
            }
        }
        self.keep_edition();
        for (train, with) in newly(self) {
            self.note(format!(
                "The timetables of Train {} and Train {} now conflict: see the line diagram.",
                train.0 + 1,
                with.0 + 1
            ));
        }
    }

    /// Books a train's timetable again by what its turns now take, if that leaves it and
    /// everybody else clear.
    pub(crate) fn refresh_bookings(&mut self, train: TrainId) {
        let (was, clashes) = (self.bookings_now(), self.clashing());
        self.draw_all(&BTreeSet::from([train]), &Calls::new());
        if !self.clashing().is_subset(&clashes) {
            self.put_back(&was);
            self.draw_all(&BTreeSet::new(), &Calls::new());
        }
        self.keep_edition();
    }

    // ---- In words ------------------------------------------------------------------------

    /// A conflict found for `train`, told from the side of `lead`, which is one of the two.
    pub(crate) fn conflict_view(&self, lead: TrainId, train: TrainId, working: &Working, c: &Conflict) -> ConflictView {
        let clock = |after: i64| after_departure(&working.departure, after);
        let ours = lead == train;
        let with = if ours { c.with } else { train };
        let (a, b) = (lead.0 + 1, with.0 + 1);
        let (own_rests, other_rests) = c.resting();
        let ((one, one_rests), (two, two_rests)) =
            if ours { ((c.own, own_rests), (c.other, other_rests)) } else { ((c.other, other_rests), (c.own, own_rests)) };
        let times = |side: Side| format!("{} to {}", clock(side.from), clock(side.to));
        let (one, two) = (times(one), times(two));
        let (from, to) = c.bare();
        let days = shifted(c.days, &working.departure, from);
        let on = day_words(days);
        let place = &c.section.name;
        let mut cure = None;
        let words = if one_rests || two_rests {
            let (what, rover) = match (one_rests, two_rests) {
                (true, true) => {
                    (format!("Train {a} and Train {b} both stand at {place} between turns, {one} and {two}"), "one of them".into())
                }
                (true, false) => {
                    (format!("Train {a} stands at {place} between turns, {one}, when Train {b} wants it, {two}"), format!("Train {a}"))
                }
                _ => (format!("Train {a} wants {place}, {one}, while Train {b} stands there between turns, {two}"), format!("Train {b}")),
            };
            // A terminal has one track, so the second must have its own.
            let remedy = format!(
                "A second terminal on a track beside it, or a route for {rover} that begins elsewhere, would keep them apart at {place}."
            );
            let words = format!("{what}, {on}. {remedy}");
            cure = Some(remedy);
            words
        } else {
            let what = match c.section.kind {
                SectionKind::Platform | SectionKind::Road => format!("Train {a} and Train {b} both want {place}"),
                SectionKind::Line if c.opposed => format!("Train {a} would meet Train {b} head-on on {place}"),
                SectionKind::Line => format!("Train {a} and Train {b} would be too close together on {place}"),
            };
            let over = minutes((c.to - c.from + 59) / 60 * 60);
            let margin = self.rules.booking_margin;
            let how = if c.own.from < c.other.to && c.other.from < c.own.to {
                format!("{over} at once, counting the {} kept clear either side of each", minutes(margin))
            } else {
                format!("{over} too close: {} is kept between two trains", minutes(2 * margin))
            };
            format!("{what}: {one} and {two}, {on} ({how}).")
        };
        ConflictView {
            train: lead,
            with,
            section: place.clone(),
            from: clock(from),
            to: clock(to),
            overlap: Span(c.to - c.from),
            days,
            between_turns: one_rests || two_rests,
            what: match &cure {
                Some(cure) => words[..words.len() - cure.len()].trim_end().to_string(),
                None => words.clone(),
            },
            words,
        }
    }

    fn crossing_view(&self, working: &Working, c: &Crossing) -> CrossingView {
        let at = after_departure(&working.departure, c.at);
        let days = shifted(c.days, &working.departure, c.at);
        let mut words = format!("crosses Train {} at {} at {at}", c.with.0 + 1, c.place);
        if c.wait > 0 {
            words += &format!(", waiting {}", minutes(c.wait));
        }
        if c.days != working.departure.days {
            words += &format!(" ({})", day_words(days));
        }
        CrossingView {
            departure: working.departure.at,
            with: c.with,
            place: c.place.to_string(),
            at,
            days,
            wait: Span(c.wait),
            words,
        }
    }

    /// The crossings and waits of a set of workings, in sentences, one for a departure.
    pub(crate) fn meeting_words(&self, train: TrainId, workings: &[Working]) -> Vec<String> {
        let service = &self.services[&train];
        let count = service.stops.len();
        workings
            .iter()
            .filter_map(|w| {
                let mut parts: Vec<String> = w.crossings.iter().map(|c| self.crossing_view(w, c).words).collect();
                for &(stop, wait, who) in &w.stop_waits {
                    let place = &self.stations[service.stops[stop % count].terminal.index()].name;
                    parts.push(format!("waits {} at {place} for Train {} to be clear", minutes(wait), who.0 + 1));
                }
                for h in &w.holds {
                    // A wait that is not for a train met there is for the line beyond.
                    if !w.crossings.iter().any(|c| c.wait == h.until - h.from) {
                        parts.push(format!(
                            "waits {} in a loop at {} for the line ahead",
                            minutes(h.until - h.from),
                            after_departure(&w.departure, h.from)
                        ));
                    }
                }
                (!parts.is_empty()).then(|| format!("The {} {}.", w.departure.at, parts.join("; ")))
            })
            .collect()
    }

    /// Everything a train has booked, where it crosses others, and what it conflicts with,
    /// for a panel. Nothing if it has no timetable.
    pub fn train_bookings(&self, train: TrainId) -> Option<TrainBookingsView> {
        let booked = self.services.get(&train)?.booked.as_ref()?;
        let mut view = TrainBookingsView {
            train,
            bookings: Vec::new(),
            crossings: Vec::new(),
            meetings: Vec::new(),
            conflicts: Vec::new(),
            margin: Span(self.rules.booking_margin),
        };
        for w in &booked.workings {
            for slot in &w.slots {
                let (from, to) = (after_departure(&w.departure, slot.from), after_departure(&w.departure, slot.to));
                let days = shifted(w.departure.days, &w.departure, slot.from);
                view.bookings.push(BookingView {
                    departure: w.departure.at,
                    section: slot.section.name.clone(),
                    kind: slot.section.kind,
                    from,
                    to,
                    length: Span(slot.to - slot.from),
                    days,
                    words: format!("{}: {from} to {to}, {}", slot.section.name, day_words(days)),
                });
            }
            view.crossings.extend(w.crossings.iter().map(|c| self.crossing_view(w, c)));
            view.conflicts.extend(w.conflicts.iter().map(|c| self.conflict_view(train, train, w, c)));
        }
        let plain: Vec<Working> = booked.workings.iter().map(|w| (**w).clone()).collect();
        view.meetings = self.meeting_words(train, &plain);
        // Those found when a train booked later was fitted round this one.
        for (&other, service) in self.services.iter().filter(|(t, _)| **t != train) {
            for w in service.booked.iter().flat_map(|b| &b.workings) {
                view.conflicts.extend(w.conflicts.iter().filter(|c| c.with == train).map(|c| self.conflict_view(train, other, w, c)));
            }
        }
        Some(view)
    }

    /// Every section the line is cut into now.
    pub fn sections(&self) -> Vec<SectionView> {
        let mut out = Vec::new();
        for chain in &self.sections.chains {
            for (section, from, to) in &chain.sections {
                out.push(SectionView { name: section.name.clone(), kind: section.kind, length: to - from });
            }
        }
        out
    }

    /// Why a timetable cannot simply be set, if other trains are in its way.
    pub(crate) fn refuse_conflicts(&self, train: TrainId, workings: &[Working]) -> Option<Refusal> {
        let all: Vec<ConflictView> =
            workings.iter().flat_map(|w| w.conflicts.iter().map(|c| self.conflict_view(train, train, w, c))).collect();
        let first = all.first()?;
        let more = match all.len() - 1 {
            0 => String::new(),
            1 => " There is one more like it.".into(),
            n => format!(" There are {n} more like it."),
        };
        Some(Refusal::new(format!("{}{more} Choose other times, or insist on these.", first.words)))
    }
}

/// The clock so long after a departure.
fn after_departure(departure: &Departure, after: i64) -> TimeOfDay {
    TimeOfDay((i64::from(departure.at.0) + after).rem_euclid(DAY) as u32)
}

/// The days something falls on that comes so long after a departure on `days`.
fn shifted(days: Weekdays, departure: &Departure, after: i64) -> Weekdays {
    let later = (i64::from(departure.at.0) + after).div_euclid(DAY);
    days.days().fold(Weekdays::NONE, |all, day| {
        all.with(Weekday::ALL[(day.index() as i64 + later).rem_euclid(7) as usize])
    })
}

/// "6 min", "2 h 10 min".
pub(crate) fn minutes(seconds: i64) -> String {
    let minutes = (seconds + 30) / 60;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

// ---- Views -----------------------------------------------------------------------------

/// A stretch of the line that one train at a time may have.
#[derive(Clone, PartialEq, Debug)]
pub struct SectionView {
    pub name: String,
    pub kind: SectionKind,
    /// Metres.
    pub length: f64,
}

/// One section booked for one departure of a timetable. Times are the train's own, without
/// the margin kept either side of them.
#[derive(Clone, PartialEq, Debug)]
pub struct BookingView {
    pub departure: TimeOfDay,
    pub section: String,
    pub kind: SectionKind,
    pub from: TimeOfDay,
    pub to: TimeOfDay,
    pub length: Span,
    /// The days it is booked from `from` on, which are the next day's for a turn that runs
    /// past midnight.
    pub days: Weekdays,
    /// "Ashcombe to the Coldby loop: 07:00 to 07:21, every day".
    pub words: String,
}

/// Two trains meeting where they can pass.
#[derive(Clone, PartialEq, Debug)]
pub struct CrossingView {
    pub departure: TimeOfDay,
    pub with: TrainId,
    pub place: String,
    pub at: TimeOfDay,
    pub days: Weekdays,
    /// How long this train waits there; nothing if the other does the waiting.
    pub wait: Span,
    /// "crosses Train 2 at the Coldby loop at 07:42, waiting 6 min".
    pub words: String,
}

/// Two trains booked on one section at once.
#[derive(Clone, PartialEq, Debug)]
pub struct ConflictView {
    pub train: TrainId,
    pub with: TrainId,
    pub section: String,
    /// While both have it, by the trains' own times; if only their margins meet, from the
    /// one leaving it to the other coming.
    pub from: TimeOfDay,
    pub to: TimeOfDay,
    /// How long both have it, with the margins either side of each counted in.
    pub overlap: Span,
    pub days: Weekdays,
    /// One of them, or both, would only be standing there between turns.
    pub between_turns: bool,
    /// Told from the side of `train`: who, where, when each has it, and by how much they
    /// overlap, or what would cure it if one only stands there between turns.
    pub words: String,
    /// The same without the cure, for a list where the cure is told once.
    pub what: String,
}

/// What one train has booked, for a panel.
#[derive(Clone, PartialEq, Debug)]
pub struct TrainBookingsView {
    pub train: TrainId,
    /// By departure, in the order it comes to them.
    pub bookings: Vec<BookingView>,
    pub crossings: Vec<CrossingView>,
    /// The crossings and waits in sentences, one for each departure that has any.
    pub meetings: Vec<String>,
    /// With trains booked before it and after it.
    pub conflicts: Vec<ConflictView>,
    /// Kept clear of other trains before and after each booking. The times given leave it
    /// out.
    pub margin: Span,
}

impl Departure {
    /// The same departure some minutes later or earlier, if that is still on the same day.
    fn moved(self, minutes: i64) -> Option<Departure> {
        let at = i64::from(self.at.0) + minutes * 60;
        (0..DAY).contains(&at).then_some(Departure { at: TimeOfDay(at as u32), ..self })
    }
}
