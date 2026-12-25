//! The roads as a graph: junctions and places joined by stretches of road, and the traffic
//! each carries.
use crate::roads::passage::{CrossingKind, Passage};
use crate::roads::survey::share_out;
use crate::roads::web::{Joint, Piece, Web};
use crate::roads::{CrossingId, CrossingPlace, Mark, RoadClass, Rules, Stretch};
use glam::DVec2;
use std::cmp::Ordering;
use std::collections::{BTreeSet, BinaryHeap};

/// A junction, a place, or somewhere the going changes between wagon road and trail.
#[derive(Clone, Debug)]
pub struct Node {
    pub at: DVec2,
    /// Index of the place that sits here.
    pub place: Option<u32>,
    /// The stretches that end here.
    pub roads: Vec<u32>,
}

#[derive(Clone, Default, Debug)]
pub struct Network {
    pub nodes: Vec<Node>,
    pub stretches: Vec<Stretch>,
    /// In order of id.
    pub crossings: Vec<CrossingPlace>,
}

/// Places whose trade one thread sends out before it asks for more.
const TOGETHER: usize = 32;

/// What a journey is measured by.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Measure {
    /// Hours on the way for one loaded wagon.
    Hours,
    /// Hours of a team's work for each tonne, tolls and the way home included.
    TeamHours,
}

impl Stretch {
    /// The end that is not this one.
    pub(crate) fn other(&self, node: u32) -> u32 {
        if self.ends[0] == node { self.ends[1] } else { self.ends[0] }
    }

    /// Hours for a loaded wagon to go along it, `back` if from its second end to its
    /// first; infinite when a crossing on it is shut.
    pub(crate) fn hours(&self, month: usize, back: bool, rules: &Rules) -> f64 {
        self.going / rules.pace(self.class) + self.climb[back as usize] * rules.climb_hours + self.over[month] as f64
    }

    pub(crate) fn weigh(&self, measure: Measure, month: usize, back: bool, rules: &Rules) -> f64 {
        let hours = self.hours(month, back, rules);
        match measure {
            Measure::Hours => hours,
            Measure::TeamHours => {
                (hours * (1.0 + rules.empty_return) + 2.0 * self.toll[month] as f64) / rules.load(self.class)
            }
        }
    }
}

/// Makes the graph from the roads as they lie. Pieces that follow one another with nothing
/// between, and are alike fit for wheels or not, are one stretch.
pub fn build(web: &Web, rules: &Rules) -> Network {
    let mut net = Network::default();
    let mut node_of: Vec<Option<u32>> = vec![None; web.joints.len()];
    let through = |joint: &Joint| {
        joint.place.is_none()
            && joint.pieces.len() == 2
            && joint.pieces[0] != joint.pieces[1]
            && web.piece(joint.pieces[0]).hard == web.piece(joint.pieces[1]).hard
    };
    for (i, joint) in web.joints.iter().enumerate() {
        if !through(joint) && (joint.place.is_some() || !joint.pieces.is_empty()) {
            node_of[i] = Some(net.node(joint));
        }
    }
    let mut used = vec![false; web.pieces.len()];
    // The second round is for rings of road with no junction on them.
    for round in 0..2 {
        for i in 0..web.joints.len() {
            let joint = &web.joints[i];
            if joint.pieces.is_empty() || (round == 0 && node_of[i].is_none()) {
                continue;
            }
            for &first in &joint.pieces {
                if used[first as usize] {
                    continue;
                }
                let start = *node_of[i].get_or_insert_with(|| net.node(joint));
                let mut made = Stretch {
                    ends: [start; 2],
                    class: RoadClass::CartTrack,
                    traffic: 0.0,
                    length: 0.0,
                    climb: [0.0; 2],
                    line: vec![joint.at],
                    crossings: Vec::new(),
                    hard: false,
                    going: 0.0,
                    over: [0.0; 12],
                    toll: [0.0; 12],
                    pieces: Vec::new(),
                };
                let index = net.stretches.len() as u32;
                let (mut here, mut id) = (i as u32, first);
                loop {
                    used[id as usize] = true;
                    let piece = web.piece(id);
                    let back = piece.ends[0] != here;
                    net.follow(web, &mut made, index, piece, back, rules);
                    made.pieces.push(id);
                    here = piece.ends[usize::from(!back)];
                    if let Some(end) = node_of[here as usize] {
                        made.ends[1] = end;
                        break;
                    }
                    let on = &web.joints[here as usize].pieces;
                    id = if on[0] == id { on[1] } else { on[0] };
                }
                net.nodes[made.ends[0] as usize].roads.push(index);
                if made.ends[1] != made.ends[0] {
                    net.nodes[made.ends[1] as usize].roads.push(index);
                }
                net.stretches.push(made);
            }
        }
    }
    net.crossings.sort_by_key(|c| c.id);
    net
}

impl Network {
    fn node(&mut self, joint: &Joint) -> u32 {
        self.nodes.push(Node { at: joint.at, place: joint.place, roads: Vec::new() });
        self.nodes.len() as u32 - 1
    }

    /// Adds one more piece to the end of a stretch.
    fn follow(&mut self, web: &Web, made: &mut Stretch, index: u32, piece: &Piece, back: bool, r: &Rules) {
        let offset = made.line.len() as u32 - 1;
        let last = piece.line.len() as u32 - 1;
        let mut marks: Vec<Mark> = piece.marks.clone();
        if back {
            made.line.extend(piece.line.iter().rev().skip(1));
            marks.iter_mut().for_each(|m| m.point = last - m.point);
            marks.reverse();
        } else {
            made.line.extend(piece.line.iter().skip(1));
        }
        made.length += piece.length;
        made.going += piece.going;
        made.climb[0] += piece.climb[usize::from(back)];
        made.climb[1] += piece.climb[usize::from(!back)];
        made.hard = piece.hard;
        for mark in marks {
            let crossing = &web.crossings[&mark.crossing];
            for m in 0..12 {
                made.over[m] += if crossing.shut[m] { f32::INFINITY } else { crossing.hours[m] };
                made.toll[m] += if crossing.toll[m] { r.ferry_toll_hours as f32 } else { 0.0 };
            }
            made.crossings.push(Mark { point: mark.point + offset, ..mark });
            self.crossings.push(CrossingPlace { stretch: index, ..crossing.clone() });
        }
    }

    /// Works out what every stretch carries, from what each pair of places would send
    /// each other over the hours between them, and gives each its class. Done twice, as
    /// traffic keeps to the better roads.
    pub fn count_traffic(&mut self, people: &[f64], rules: &Rules) {
        for s in &mut self.stretches {
            s.class = if s.hard { RoadClass::PackTrail } else { RoadClass::CartTrack };
        }
        let months = self.typical_months();
        for _ in 0..2 {
            for s in &mut self.stretches {
                s.traffic = 0.0;
            }
            for &(month, share) in &months {
                self.send(people, month, share, rules);
            }
            for s in &mut self.stretches {
                s.class = if s.hard || s.traffic < rules.cart_traffic {
                    RoadClass::PackTrail
                } else if s.traffic < rules.wagon_traffic {
                    RoadClass::CartTrack
                } else {
                    RoadClass::WagonRoad
                };
            }
        }
        for c in &mut self.crossings {
            c.traffic = self.stretches[c.stretch as usize].traffic;
        }
    }

    /// The month with most crossings open and, if any are ever shut, the month with
    /// fewest, each with the share of the year it is nearer to.
    fn typical_months(&self) -> Vec<(usize, f64)> {
        let shut: Vec<usize> = (0..12).map(|m| self.crossings.iter().filter(|c| c.shut[m]).count()).collect();
        let open = (0..12).min_by_key(|&m| shut[m]).expect("twelve months");
        let flood = (0..12).max_by_key(|&m| (shut[m], 12 - m)).expect("twelve months");
        if shut[open] == shut[flood] {
            return vec![(open, 1.0)];
        }
        let nearer = shut.iter().filter(|&&s| 2 * s > shut[open] + shut[flood]).count().max(1);
        vec![(open, 1.0 - nearer as f64 / 12.0), (flood, nearer as f64 / 12.0)]
    }

    fn send(&mut self, people: &[f64], month: usize, share: f64, rules: &Rules) {
        let greatest = people.iter().copied().fold(0.0, f64::max);
        // What there is at each node: the road, where it leads and the hours it takes.
        let ways: Vec<Vec<(u32, u32, f64)>> = (0..self.nodes.len() as u32)
            .map(|node| {
                let on = |&road: &u32| {
                    let s = &self.stretches[road as usize];
                    (road, s.other(node), s.hours(month, s.ends[0] != node, rules))
                };
                self.nodes[node as usize].roads.iter().map(on).collect()
            })
            .collect();
        let from_places: Vec<(u32, u32)> =
            self.nodes.iter().zip(0..).filter_map(|(n, i)| n.place.map(|place| (i, place))).collect();
        // What each place sends over each road. The sums are made afterwards in the order
        // of the places, as the last figure of a sum hangs on its order.
        let mut sent: Vec<Vec<(u32, f64)>> = vec![Vec::new(); from_places.len()];
        let shares = from_places.chunks(TOGETHER).zip(sent.chunks_mut(TOGETHER));
        share_out(shares, |(places, sent)| {
            let mut search = Search::default();
            let mut load = vec![0.0; ways.len()];
            for (&(from, place), sent) in places.iter().zip(sent) {
                let here = people[place as usize];
                // Beyond this many hours nobody sends enough to count.
                let reach = (rules.pull * here * greatest / rules.least_trade).sqrt().min(rules.furthest_trade);
                search.go(ways.len(), from, reach, |node, n| ways[node as usize].get(n).copied(), |_| 0.0, None);
                for &node in search.order.iter().rev() {
                    if let Some(other) = self.nodes[node as usize].place
                        && other > place
                    {
                        load[node as usize] +=
                            share * rules.trade(here, people[other as usize], search.dist[node as usize]);
                    }
                    let carried = std::mem::take(&mut load[node as usize]);
                    if node != from && carried > 0.0 {
                        let (road, before) = search.from[node as usize];
                        sent.push((road, carried));
                        load[before as usize] += carried;
                    }
                }
            }
        });
        for (road, carried) in sent.into_iter().flatten() {
            self.stretches[road as usize].traffic += carried;
        }
    }

    /// Stretches that carry nothing and that no place needs to stay joined to the rest.
    pub fn idle(&self) -> Vec<u32> {
        let mut group = Groups::new(self.nodes.len());
        let mut spare = Vec::new();
        for (i, s) in self.stretches.iter().enumerate() {
            if s.traffic > 0.0 {
                group.join(s.ends[0], s.ends[1]);
            } else {
                spare.push(i as u32);
            }
        }
        spare.sort_by(|&a, &b| {
            let going = |i: u32| self.stretches[i as usize].going;
            going(a).total_cmp(&going(b)).then(a.cmp(&b))
        });
        spare.retain(|&i| {
            let [a, b] = self.stretches[i as usize].ends;
            !group.join(a, b)
        });
        // Of what is left, spurs that lead to no place.
        let gone: BTreeSet<u32> = spare.iter().copied().collect();
        let mut degree: Vec<usize> =
            self.nodes.iter().map(|n| n.roads.iter().filter(|r| !gone.contains(r)).count()).collect();
        let mut out = gone;
        let mut ends: Vec<u32> =
            (0..self.nodes.len() as u32).filter(|&n| self.nodes[n as usize].place.is_none()).collect();
        while let Some(node) = ends.pop() {
            if self.nodes[node as usize].place.is_some() || degree[node as usize] != 1 {
                continue;
            }
            let road = *self.nodes[node as usize].roads.iter().find(|r| !out.contains(r)).expect("one road is left");
            out.insert(road);
            let far = self.stretches[road as usize].other(node);
            degree[node as usize] -= 1;
            degree[far as usize] = degree[far as usize].saturating_sub(1);
            ends.push(far);
        }
        out.into_iter().collect()
    }

    pub fn crossing(&self, id: CrossingId) -> Option<&CrossingPlace> {
        self.crossings.binary_search_by_key(&id, |c| c.id).ok().map(|i| &self.crossings[i])
    }
}

/// A search outward from one node of the graph.
#[derive(Default)]
pub struct Search {
    pub dist: Vec<f64>,
    /// The stretch each node was reached by, and the node before it.
    pub from: Vec<(u32, u32)>,
    /// Nodes in the order they were settled.
    pub order: Vec<u32>,
    done: Vec<bool>,
}

impl Search {
    /// Goes out to every node within `reach`.
    pub fn run(&mut self, net: &Network, from: u32, reach: f64, weigh: impl Fn(&Stretch, bool) -> f64) {
        self.seek(net, from, reach, weigh, |_| 0.0, None);
    }

    /// The same, stopping at `goal`, and led towards it by `ahead`, which must never say
    /// more than the truth.
    pub fn seek(
        &mut self,
        net: &Network,
        from: u32,
        reach: f64,
        weigh: impl Fn(&Stretch, bool) -> f64,
        ahead: impl Fn(u32) -> f64,
        goal: Option<u32>,
    ) {
        let on = |node: u32, n: usize| {
            let road = *net.nodes[node as usize].roads.get(n)?;
            let stretch = &net.stretches[road as usize];
            Some((road, stretch.other(node), weigh(stretch, stretch.ends[0] != node)))
        };
        self.go(net.nodes.len(), from, reach, on, ahead, goal);
    }

    /// The search itself, over `n` nodes. `on` gives the roads at a node by number: which
    /// it is, the node it leads to and what it takes.
    fn go(
        &mut self,
        n: usize,
        from: u32,
        reach: f64,
        on: impl Fn(u32, usize) -> Option<(u32, u32, f64)>,
        ahead: impl Fn(u32) -> f64,
        goal: Option<u32>,
    ) {
        self.dist.clear();
        self.dist.resize(n, f64::INFINITY);
        self.from.clear();
        self.from.resize(n, (u32::MAX, u32::MAX));
        self.done.clear();
        self.done.resize(n, false);
        self.order.clear();
        let mut heap = BinaryHeap::new();
        self.dist[from as usize] = 0.0;
        heap.push(Reached(ahead(from), from));
        while let Some(Reached(_, node)) = heap.pop() {
            if std::mem::replace(&mut self.done[node as usize], true) {
                continue;
            }
            self.order.push(node);
            if goal == Some(node) {
                break;
            }
            for (road, next, hours) in (0..).map_while(|n| on(node, n)) {
                if self.done[next as usize] {
                    continue;
                }
                let total = self.dist[node as usize] + hours;
                if total < self.dist[next as usize] && total <= reach {
                    self.dist[next as usize] = total;
                    self.from[next as usize] = (road, node);
                    heap.push(Reached(total + ahead(next), next));
                }
            }
        }
    }

    pub fn reached(&self, node: u32) -> bool {
        self.done[node as usize]
    }
}

#[derive(PartialEq)]
struct Reached(f64, u32);

impl Eq for Reached {}

impl Ord for Reached {
    fn cmp(&self, other: &Reached) -> Ordering {
        other.0.total_cmp(&self.0).then(other.1.cmp(&self.1))
    }
}

impl PartialOrd for Reached {
    fn partial_cmp(&self, other: &Reached) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Which things are joined to which.
pub struct Groups(Vec<u32>);

impl Groups {
    pub fn new(n: usize) -> Groups {
        Groups((0..n as u32).collect())
    }

    pub fn of(&mut self, mut i: u32) -> u32 {
        while self.0[i as usize] != i {
            let up = self.0[self.0[i as usize] as usize];
            self.0[i as usize] = up;
            i = up;
        }
        i
    }

    /// Joins two; false if they were joined already.
    pub fn join(&mut self, a: u32, b: u32) -> bool {
        let (a, b) = (self.of(a), self.of(b));
        if a != b {
            self.0[a.max(b) as usize] = a.min(b);
        }
        a != b
    }
}

impl CrossingPlace {
    /// Months of the year in which nothing can cross.
    pub fn months_shut(&self) -> usize {
        self.shut.iter().filter(|s| **s).count()
    }

    pub(crate) fn passage(&self) -> Passage {
        Passage { kind: self.kind, shut: self.shut, hours: self.hours, toll: self.toll }
    }

    /// Whether it is somewhere a settlement could live off: people wait at a ford or a
    /// ferry, and nobody waits at a bridge.
    pub(crate) fn makes_wait(&self) -> bool {
        self.kind != CrossingKind::Bridge
    }
}
