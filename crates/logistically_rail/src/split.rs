//! Splitting an edge in two under running trains.
//!
//! The land crate splits a piece of track when a branch leaves from part-way along it.
//! Nothing on the ground moves, so nothing in the railway may either: every train, cut,
//! reservation, route, signal and location on the edge is carried across to the two
//! halves exactly. Train state is kept in odometer readings, which do not change; only
//! the names of the edges and units they refer to do.
//!
//! The only unit that changes is the segment the split falls in. It keeps its id for
//! the part on the first half, and two new units (the new node and the part on the
//! second half) are handed to whoever held it, each with the stretch of odometer it
//! covers.
use crate::extent::{Extent, Piece};
use crate::network::{Dir, DirEdge, EPS, EdgeId, Network, NodeId, Signal, SignalId, Split, TrackPos, UnitId};
use crate::railway::{CutId, Destination, Held, Order, RailError, Railway, Train};
use crate::route::Step;
use std::collections::VecDeque;
use logistically_core::TrainId;

impl Railway {
    /// Splits an edge at `offset` metres from its start end into two joined by a new
    /// node, without disturbing anything on it. The edge keeps its id and the part from
    /// its start end to the split, ending on the new node's B side; returns the new node
    /// and the new edge, which leaves the node's A side and runs on to the old end end.
    /// (This matches the land crate's split, whose first part ends on the new node's back
    /// side, when a land node's forward side is taken as side A.) Refused where a signal
    /// stands, or within a millimetre of either end.
    ///
    /// Trains standing, moving, routed or holding reservations over the edge carry on
    /// as if nothing had happened; cuts stay where they stand; signals and locations stay
    /// where they are on the ground. A location stretch that the split cuts in two
    /// becomes two stretches, and a train sent there still stops at the far end of both.
    pub fn split_edge(&mut self, edge: EdgeId, offset: f64) -> Result<(NodeId, EdgeId), RailError> {
        self.ensure_units();
        let split = self.net.split_edge_unchecked(edge, offset)?;
        self.ensure_units();
        // The far end of the edge is the far end of the new piece now.
        if let Some(clear) = self.clearances.remove(&(edge, crate::network::End::End)) {
            self.clearances.insert((split.rest, crate::network::End::End), clear);
        }

        let cuts: Vec<CutId> = self
            .cuts()
            .filter(|(_, c)| c.extent.pieces.iter().any(|p| p.de.edge == edge))
            .map(|(id, _)| id)
            .collect();
        for id in cuts {
            let cut = self.cuts[id.index()].as_mut().expect("listed as live");
            cut.extent = split_extent(&cut.extent, &split);
            self.units[split.unit.index()].cuts.retain(|c| *c != id);
            self.attach_cut(id);
        }

        let holder = self.units[split.unit.index()].train;
        let Railway { net, trains, .. } = self;
        for (i, train) in trains.iter_mut().enumerate() {
            if let Some(train) = train {
                carry_train(net, train, &split, holder == Some(TrainId(i as u32)));
            }
        }
        if let Some(t) = holder {
            let train = self.trains[t.index()].as_ref().expect("holders are live");
            for unit in [split.unit, split.node_unit, split.rest_unit] {
                let holds = train.held.iter().any(|h| h.unit == unit);
                self.units[unit.index()].train = holds.then_some(t);
            }
        }

        // Whoever waited for the old segment waits for all three parts; any part now
        // free lets them look again at once.
        let waiters = self.units[split.unit.index()].waiters.clone();
        for unit in [split.node_unit, split.rest_unit] {
            self.units[unit.index()].waiters = waiters.clone();
        }
        for unit in [split.unit, split.node_unit, split.rest_unit] {
            let state = &self.units[unit.index()];
            if state.train.is_none() && state.cuts.is_empty() && !state.waiters.is_empty() {
                self.wake_waiters(unit);
            }
        }
        Ok((split.node, split.rest))
    }
}

/// An extent laid on the halves of a split edge.
fn split_extent(extent: &Extent, split: &Split) -> Extent {
    let mut pieces = Vec::with_capacity(extent.pieces.len() + 1);
    for p in &extent.pieces {
        if p.de.edge != split.edge {
            pieces.push(*p);
            continue;
        }
        let (first, l1, second) = split.halves(p.de.dir);
        if p.to <= l1 {
            pieces.push(Piece { de: first, ..*p });
        } else if p.from >= l1 {
            pieces.push(Piece { de: second, from: p.from - l1, to: p.to - l1 });
        } else {
            pieces.push(Piece { de: first, from: p.from, to: l1 });
            pieces.push(Piece { de: second, from: 0.0, to: p.to - l1 });
        }
    }
    Extent { pieces }
}

fn split_destination(dest: Destination, split: &Split) -> Destination {
    match dest {
        Destination::Track(p) if p.edge == split.edge => {
            let (edge, offset) = split.place(p.offset);
            Destination::Track(TrackPos { edge, offset })
        }
        other => other,
    }
}

/// Renames everything in one train that refers to the split edge. `net` is the network
/// after the split; `held` says whether the train holds the segment the split fell in.
fn carry_train(net: &Network, train: &mut Train, split: &Split, held: bool) {
    let edge = split.edge;
    // Lengths as they were before the split, for readings taken before it.
    let old_length = |de: DirEdge| if de.edge == edge { split.length } else { net.length(de) };

    if held {
        let path = path_of(train, old_length);
        let cut = Divide {
            edge,
            length: split.length,
            at: split.at,
            unit: split.unit,
            low: split.unit,
            node: Some(split.node_unit),
            high: split.rest_unit,
        };
        carry_held(train, &cut, &path);
    }

    // The trail, head first: the second half is under the train only once the head has
    // passed the split.
    let odo = train.odo;
    let mut trail = VecDeque::with_capacity(train.trail.len() + 1);
    let mut front_moved_on = false;
    for (i, &(de, s)) in train.trail.iter().enumerate() {
        if de.edge != edge {
            trail.push_back((de, s));
            continue;
        }
        let (first, l1, second) = split.halves(de.dir);
        if odo > s + l1 + EPS {
            trail.push_back((second, s + l1));
            front_moved_on |= i == 0;
        }
        trail.push_back((first, s));
    }
    // A half wholly behind the tail is dropped, as it would be when the tail left it.
    let tail = odo - train.consist.length;
    while trail.len() > 1 {
        let &(de, s) = trail.back().expect("non-empty");
        if s + net.length(de) <= tail + EPS {
            trail.pop_back();
        } else {
            break;
        }
    }

    // The route: each step over the split edge becomes two, unless it is the last and
    // the train stops short of the split.
    let old_route = std::mem::take(&mut train.route);
    let mut route = Vec::with_capacity(old_route.len() + 2);
    let mut map = Vec::with_capacity(old_route.len() + 1);
    let mut stop = train.route_stop;
    for (k, step) in old_route.iter().enumerate() {
        map.push(route.len());
        match *step {
            Step::Edge(de) if de.edge == edge => {
                let (first, l1, second) = split.halves(de.dir);
                route.push(Step::Edge(first));
                let last = k + 1 == old_route.len();
                if last && stop <= l1 + EPS {
                    stop = stop.min(l1);
                } else {
                    route.push(Step::Edge(second));
                    if last {
                        stop -= l1;
                    }
                }
            }
            other => route.push(other),
        }
    }
    map.push(route.len());
    let doubled = |k: usize| k + 1 < map.len() && map[k + 1] - map[k] == 2;
    let new_index = |k: usize| map.get(k).copied().unwrap_or(route.len());

    let k = train.route_idx;
    let front_on_route = train
        .trail
        .front()
        .is_some_and(|&(de, _)| matches!(old_route.get(k), Some(Step::Edge(r)) if *r == de));
    train.route_idx = new_index(k) + usize::from(front_on_route && front_moved_on && doubled(k));

    let (j, pos, walk_odo) = train.walk;
    train.walk = match old_route.get(j) {
        Some(Step::Edge(de)) if de.edge == edge && doubled(j) => {
            let (_, l1, _) = split.halves(de.dir);
            if pos > l1 + EPS {
                (map[j] + 1, pos - l1, walk_odo)
            } else {
                (map[j], pos.min(l1), walk_odo)
            }
        }
        _ => (new_index(j), pos, walk_odo),
    };

    train.trail = trail;
    train.route = route;
    train.route_stop = stop;
    train.destination = train.destination.map(|d| split_destination(d, split));
    train.detour = train.detour.map(|d| split_destination(d, split));
    for order in &mut train.orders {
        if let Order::GoTo(d) = order {
            *d = split_destination(*d, split);
        }
    }
}

/// A unit cut in two at a point on an edge: by a split (with a new node between the
/// parts) or by a new signal.
pub(crate) struct Divide {
    pub edge: EdgeId,
    /// The edge's length when the train's readings were taken.
    pub length: f64,
    /// Where it was cut, as an offset on the edge then.
    pub at: f64,
    pub unit: UnitId,
    /// The parts below and above the cut (by offset), and the node between, if any.
    pub low: UnitId,
    pub node: Option<UnitId>,
    pub high: UnitId,
}

/// Hands the parts of a divided unit to the train, each with the stretch of its
/// odometer it covers. `path` gives the reading at which the head enters each edge under
/// and ahead of the train, as the edges were before the cut.
pub(crate) fn carry_held(train: &mut Train, cut: &Divide, path: &[(DirEdge, f64)]) {
    let old = std::mem::take(&mut train.held);
    let mut held = VecDeque::with_capacity(old.len() + 2);
    let all = |h: Held, held: &mut VecDeque<Held>| {
        for unit in [Some(cut.low), cut.node, Some(cut.high)].into_iter().flatten() {
            held.push_back(Held { unit, ..h });
        }
    };
    for h in old {
        if h.unit != cut.unit {
            held.push_back(h);
            continue;
        }
        let found = path.iter().find(|(de, s)| {
            de.edge == cut.edge && h.start >= s - 1e-6 && h.end <= s + cut.length + 1e-6
        });
        let Some(&(de, s)) = found else {
            // Not expected; holding every part for the whole stretch is safe.
            all(h, &mut held);
            continue;
        };
        let at = s + match de.dir {
            Dir::Forward => cut.at,
            Dir::Backward => cut.length - cut.at,
        };
        let (first, second) = match de.dir {
            Dir::Forward => (cut.low, cut.high),
            Dir::Backward => (cut.high, cut.low),
        };
        if h.end <= at + EPS {
            held.push_back(Held { unit: first, ..h });
        } else if h.start >= at - EPS {
            held.push_back(Held { unit: second, ..h });
        } else {
            held.push_back(Held { unit: first, start: h.start, end: at });
            if let Some(node) = cut.node {
                held.push_back(Held { unit: node, start: at, end: at });
            }
            held.push_back(Held { unit: second, start: at, end: h.end });
        }
    }
    train.held = held;
}

/// Where the head enters each edge under and ahead of the train: tail first, then the
/// route ahead of the head up to any reversal. `length` gives each edge's length as it
/// was when the readings were taken.
pub(crate) fn path_of(train: &Train, length: impl Fn(DirEdge) -> f64) -> Vec<(DirEdge, f64)> {
    let mut path: Vec<(DirEdge, f64)> = train.trail.iter().rev().copied().collect();
    if let Some(&(front, s)) = train.trail.front()
        && matches!(train.route.get(train.route_idx), Some(Step::Edge(de)) if *de == front)
    {
        let (mut prev, mut entry) = (front, s);
        for step in &train.route[train.route_idx + 1..] {
            let Step::Edge(de) = *step else { break };
            entry += length(prev);
            path.push((de, entry));
            prev = de;
        }
    }
    path
}

impl Railway {
    /// Puts a signal on the track, even under trains and standing vehicles: the segment
    /// it falls in is cut in two, and whoever held it holds the part or parts their
    /// stretch covers. Nothing moves and no reservation is lost.
    pub fn add_signal(&mut self, signal: Signal) -> Result<SignalId, RailError> {
        self.place_signal(signal, false)
    }

    pub(crate) fn place_signal(&mut self, signal: Signal, automatic: bool) -> Result<SignalId, RailError> {
        self.ensure_units();
        let edge = signal.edge;
        let (id, divided) = self.net.insert_signal_unchecked(signal, automatic)?;
        self.ensure_units();
        let Some((unit, high, at)) = divided else {
            return Ok(id);
        };
        let length = self.net.length(DirEdge::new(edge, Dir::Forward));
        let cut = Divide { edge, length, at, unit, low: unit, node: None, high };
        let cuts = self.units[unit.index()].cuts.clone();
        for c in cuts {
            self.units[unit.index()].cuts.retain(|x| *x != c);
            self.attach_cut(c);
        }
        if let Some(t) = self.units[unit.index()].train {
            let net = &self.net;
            let train = self.trains[t.index()].as_mut().expect("holders are live");
            let path = path_of(train, |de| net.length(de));
            carry_held(train, &cut, &path);
            for u in [unit, high] {
                let holds = train.held.iter().any(|h| h.unit == u);
                self.units[u.index()].train = holds.then_some(t);
            }
        }
        self.units[high.index()].waiters = self.units[unit.index()].waiters.clone();
        Ok(id)
    }
}
