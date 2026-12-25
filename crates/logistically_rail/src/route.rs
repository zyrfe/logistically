//! Finding a way across the network by travel time.
//!
//! The search runs over directed edges, so it respects direction of travel and switch
//! geometry: from the far end of an edge a train can only go on to the edges on the
//! other side of the node. Turning back needs a reversal, which is allowed where the
//! train stands before it sets off, and mid-route only on an edge marked reversible that
//! is long enough to hold the whole train. An edge closed for the time being is not run on
//! to, though a train that stands on one may leave it.
use crate::Rules;
use crate::network::{DirEdge, EPS, Network};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::BinaryHeap;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Step {
    /// Run along this edge in this direction.
    Edge(DirEdge),
    /// Stop and change ends. The next step runs back the way the train came.
    Reverse,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Route {
    pub steps: Vec<Step>,
    /// Where the head stops on the last edge, as a position along it.
    pub stop: f64,
    /// Estimated seconds.
    pub cost: f64,
}

/// A place the search may begin: the head's edge and position, the routing cost of
/// starting there, and whether getting there means reversing first.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Start {
    pub de: DirEdge,
    pub pos: f64,
    pub cost: f64,
    pub reversed: bool,
}

#[derive(Clone, Copy, PartialEq)]
struct Item {
    cost: f64,
    state: usize,
    /// Set when this item is reaching a target on `state`'s edge: the target, and how
    /// the edge was entered (the state before it, and whether by turning back).
    goal: Option<(usize, u32, bool)>,
}

impl Eq for Item {}

impl Ord for Item {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .cost
            .total_cmp(&self.cost)
            .then_with(|| other.state.cmp(&self.state))
    }
}

impl PartialOrd for Item {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

const NONE: u32 = u32::MAX;

/// Reusable search buffers, so repeated searches do not allocate.
#[derive(Default, Clone, Debug)]
pub(crate) struct Router {
    dist: Vec<f64>,
    entry: Vec<f64>,
    pred: Vec<u32>,
    via_reverse: Vec<bool>,
    touched: Vec<usize>,
}

impl Router {
    fn reset(&mut self, size: usize) {
        if self.dist.len() < size {
            self.dist.resize(size, f64::INFINITY);
            self.entry.resize(size, 0.0);
            self.pred.resize(size, NONE);
            self.via_reverse.resize(size, false);
        }
        for &i in &self.touched {
            self.dist[i] = f64::INFINITY;
            self.pred[i] = NONE;
            self.via_reverse[i] = false;
        }
        self.touched.clear();
    }

    /// Offers a way onto directed edge `i`. One way is kept per directed edge, the
    /// cheapest; but a dearer way that enters the edge further back can still reach
    /// targets on it that the kept way has already passed (a place just behind a train
    /// that must run on to turn back), so those are offered as goals directly.
    #[allow(clippy::too_many_arguments)]
    fn relax(
        &mut self,
        heap: &mut BinaryHeap<Item>,
        offer: Offer<'_>,
        i: usize,
        cost: f64,
        entry: f64,
        pred: u32,
        rev: bool,
    ) {
        if cost < self.dist[i] {
            if self.dist[i].is_infinite() {
                self.touched.push(i);
            }
            self.dist[i] = cost;
            self.entry[i] = entry;
            self.pred[i] = pred;
            self.via_reverse[i] = rev;
            heap.push(Item { cost, state: i, goal: None });
        } else if entry < self.entry[i] - EPS {
            let de = DirEdge::from_index(i);
            for (t, &(tde, stop)) in offer.targets.iter().enumerate() {
                if tde == de && stop >= entry - EPS && stop < self.entry[i] - EPS {
                    let per_metre = seconds_per_metre(offer.net, de, offer.max_speed, offer.rules);
                    let cost = cost + (stop - entry).max(0.0) * per_metre + (offer.extra)(de);
                    heap.push(Item { cost, state: i, goal: Some((t, pred, rev)) });
                }
            }
        }
    }

    /// Cheapest route from any start to any target `(edge, stop position)`.
    /// `extra` adds a cost for running over an edge (used to steer round blockages).
    #[allow(clippy::too_many_arguments)]
    pub fn find(
        &mut self,
        net: &Network,
        rules: &Rules,
        starts: &[Start],
        targets: &[(DirEdge, f64)],
        train_length: f64,
        max_speed: f64,
        extra: &dyn Fn(DirEdge) -> f64,
    ) -> Option<Route> {
        self.reset(net.edge_slots() * 2);
        let mut heap = BinaryHeap::new();
        let offer = Offer { net, rules, targets, max_speed, extra };
        for s in starts {
            if net.edge(s.de.edge).is_some() {
                self.relax(&mut heap, offer, s.de.index(), s.cost, s.pos, NONE, s.reversed);
            }
        }
        while let Some(item) = heap.pop() {
            if let Some((target, pred, rev)) = item.goal {
                return Some(self.rebuild(item.state, pred, rev, targets[target].1, item.cost));
            }
            let i = item.state;
            if item.cost > self.dist[i] {
                continue;
            }
            let de = DirEdge::from_index(i);
            let Some(edge) = net.edge(de.edge) else { continue };
            let len = edge.length();
            let entry = self.entry[i];
            let per_metre = seconds_per_metre(net, de, max_speed, rules);
            let extra_here = extra(de);
            for (t, &(tde, stop)) in targets.iter().enumerate() {
                if tde == de && stop >= entry - EPS {
                    let cost = item.cost + (stop - entry).max(0.0) * per_metre + extra_here;
                    let goal = Some((t, self.pred[i], self.via_reverse[i]));
                    heap.push(Item { cost, state: i, goal });
                }
            }
            let out = item.cost + (len - entry).max(0.0) * per_metre + extra_here;
            let (_, next) = net.next(de);
            for n in next.filter(|n| !net.fast(n.edge).closed) {
                self.relax(&mut heap, offer, n.index(), out, 0.0, i as u32, false);
            }
            if edge.spec.reversible && len >= train_length - EPS {
                let back = de.reverse();
                let cost = out + rules.reversal_cost;
                self.relax(&mut heap, offer, back.index(), cost, train_length.min(len), i as u32, true);
            }
        }
        None
    }

    /// The route ending on directed edge `last`, entered from `pred` (turning back if
    /// `rev`).
    fn rebuild(&self, last: usize, pred: u32, rev: bool, stop: f64, cost: f64) -> Route {
        let mut chain = Vec::new();
        let mut p = pred;
        while p != NONE {
            chain.push(p as usize);
            p = self.pred[p as usize];
            if chain.len() > self.touched.len() + 1 {
                break; // Defensive: a corrupt chain must not loop forever.
            }
        }
        chain.reverse();
        let mut steps = Vec::with_capacity(chain.len() + 2);
        for &i in &chain {
            if self.via_reverse[i] {
                steps.push(Step::Reverse);
            }
            steps.push(Step::Edge(DirEdge::from_index(i)));
        }
        if rev {
            steps.push(Step::Reverse);
        }
        steps.push(Step::Edge(DirEdge::from_index(last)));
        Route { steps, stop, cost }
    }
}

/// What every offer of a way onto an edge needs to see, to price targets on it.
#[derive(Clone, Copy)]
struct Offer<'a> {
    net: &'a Network,
    rules: &'a Rules,
    targets: &'a [(DirEdge, f64)],
    max_speed: f64,
    extra: &'a dyn Fn(DirEdge) -> f64,
}

/// Routing cost of a metre: time at the edge's limit (or the train's), scaled up when the
/// edge is signalled only for the other direction.
fn seconds_per_metre(net: &Network, de: DirEdge, max_speed: f64, rules: &Rules) -> f64 {
    if net.edge(de.edge).is_none() {
        return f64::INFINITY;
    }
    let v = net.fast(de.edge).speed_limit.min(max_speed).max(0.1);
    let (fwd, bwd) = net.signal_facings(de.edge);
    let (ours, theirs) = match de.dir {
        crate::Dir::Forward => (fwd, bwd),
        crate::Dir::Backward => (bwd, fwd),
    };
    if theirs && !ours {
        rules.against_signals_factor / v
    } else {
        1.0 / v
    }
}
