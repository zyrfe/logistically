//! The line cut into sections: the stretches that matter when trains are to meet and pass.
//!
//! Track between two switches (or a switch and the end of the rails) is a *chain*: a train
//! let on to one has nowhere to get out of another's way until it comes to the other end,
//! or to the stop it is bound for. Where two chains or more join the same two switches they
//! are the roads of a *loop*, and there trains can pass. A chain is cut where a terminal
//! stands on it, since a train may stand there for hours while the rest of the chain is
//! free. A road of a loop is one section whole, with its platform if it has one.
//!
//! Sections are worked out from the railway as it is, and again whenever track opens or a
//! terminal is built. A section that has not changed keeps its number, and a loop or a
//! junction its name for as long as the game lasts.
use crate::{Simulation, TerminalId};
use glam::DVec2;
use logistically_rail::{Dir, DirEdge, EdgeId, Network, NodeId, Side, TrackPos};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

/// Pieces shorter than this, in metres, are not worth telling apart: a train that overhangs
/// a platform by as much is still at the platform.
const SLIVER: f64 = 1.0;
/// How far short of a signal a train told to wait at it stops, in metres.
const SHORT_OF_SIGNAL: f64 = 2.0;
/// How finely a section's place on the ground is kept, in metres.
const GROUND_STEP: f64 = 100.0;
/// A loop or junction no further than this from where one was, in metres, is the same one.
const SAME_PLACE: f64 = 150.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum SectionKind {
    /// Single track: trains can neither meet nor pass on it.
    Line,
    /// A road of a loop, where a train can stand clear of the others.
    Road,
    /// Where a train stands at a terminal.
    Platform,
}

/// A stretch of track that one train at a time may have.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct Section {
    pub id: usize,
    /// "Ashcombe to the Coldby loop".
    pub name: String,
    pub kind: SectionKind,
    /// The loop it is a road of: "the Coldby loop".
    pub group: Option<Arc<str>>,
    pieces: Vec<(EdgeId, f64, f64)>,
    /// Places along it on the ground, which outlast changes to the track.
    pub ground: Vec<DVec2>,
}

/// Track with no switch between its ends.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Chain {
    /// Each edge, the way the chain runs, and how far along the chain it starts.
    edges: Vec<(DirEdge, f64)>,
    pub length: f64,
    /// Roads of one loop run the same way.
    pub ends: [NodeId; 2],
    /// In order, with where each begins and ends along the chain.
    pub sections: Vec<(Arc<Section>, f64, f64)>,
    /// The other roads of the loop it is a road of, itself included.
    pub roads: Vec<usize>,
    /// Where a train running forward, and one running back, can wait for the line ahead,
    /// and the longest train that would be clear of the switch behind it.
    pub waits: [Option<(TrackPos, f64)>; 2],
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Sections {
    pub chains: Vec<Chain>,
    /// The chain an edge is part of, where along it the edge starts and ends, and whether
    /// it runs the way the chain does.
    #[serde(serialize_with = "logistically_core::saved::sorted_map")]
    on: HashMap<EdgeId, (usize, f64, f64, bool)>,
    next_id: usize,
    /// Loops and junctions that have been given names.
    named: Vec<(DVec2, bool, Arc<str>)>,
}

impl Sections {
    pub fn chain_of(&self, edge: EdgeId) -> Option<usize> {
        self.on.get(&edge).map(|o| o.0)
    }

    /// Whether a train on `de` runs the way its chain does.
    pub fn runs_forward(&self, de: DirEdge) -> Option<bool> {
        self.on.get(&de.edge).map(|o| o.3 == (de.dir == Dir::Forward))
    }

    /// Part of an edge as a stretch of its chain.
    pub fn along(&self, edge: EdgeId, from: f64, to: f64) -> Option<(usize, f64, f64)> {
        let &(chain, start, end, same) = self.on.get(&edge)?;
        Some(if same { (chain, start + from, start + to) } else { (chain, end - to, end - from) })
    }

    pub fn whole_edge(&self, edge: EdgeId) -> Option<(usize, f64, f64)> {
        self.on.get(&edge).map(|o| (o.0, o.1, o.2))
    }

    pub fn all(&self) -> impl Iterator<Item = &Arc<Section>> {
        self.chains.iter().flat_map(|c| c.sections.iter().map(|s| &s.0))
    }
}

/// The edges of every chain, each the way its chain runs.
fn chains_of(net: &Network) -> Vec<Vec<DirEdge>> {
    // The one way on through a plain joint.
    let onward = |de: DirEdge| -> Option<DirEdge> {
        let (node, mut next) = net.next(de);
        let node = net.node(node?)?;
        (node.side(Side::A).len() == 1 && node.side(Side::B).len() == 1).then(|| next.next()).flatten()
    };
    let mut seen = vec![false; net.edge_slots()];
    let mut chains = Vec::new();
    for (first, _) in net.edges() {
        if seen[first.index()] {
            continue;
        }
        // Back to where the chain begins, or right round a ring.
        let mut de = DirEdge::new(first, Dir::Backward);
        while let Some(next) = onward(de).filter(|n| n.edge != first) {
            de = next;
        }
        let mut chain = vec![de.reverse()];
        seen[de.edge.index()] = true;
        while let Some(next) = onward(chain[chain.len() - 1]).filter(|n| !seen[n.edge.index()]) {
            seen[next.edge.index()] = true;
            chain.push(next);
        }
        chains.push(chain);
    }
    chains
}

/// The node a train leaves `de` by.
fn far_node(net: &Network, de: DirEdge) -> Option<NodeId> {
    net.next(de).0
}

pub(crate) fn near_node(net: &Network, de: DirEdge) -> Option<NodeId> {
    far_node(net, de.reverse())
}

impl Simulation {
    /// Cuts the line into sections afresh.
    pub(crate) fn cut_sections(&mut self) {
        let old = std::mem::take(&mut self.sections);
        let mut new = Sections { next_id: old.next_id, named: old.named.clone(), ..Sections::default() };
        let net = self.line.railway.network();
        for mut edges in chains_of(net) {
            let (Some(mut a), Some(mut b)) = (near_node(net, edges[0]), far_node(net, edges[edges.len() - 1])) else {
                continue;
            };
            if a > b {
                edges = edges.into_iter().rev().map(DirEdge::reverse).collect();
                std::mem::swap(&mut a, &mut b);
            }
            let mut length = 0.0;
            let mut placed = Vec::with_capacity(edges.len());
            for de in edges {
                let end = length + net.length(de);
                new.on.insert(de.edge, (new.chains.len(), length, end, de.dir == Dir::Forward));
                placed.push((de, length));
                length = end;
            }
            let waits = [waiting_place(net, &placed, length, true), waiting_place(net, &placed, length, false)];
            new.chains.push(Chain { edges: placed, length, ends: [a, b], sections: Vec::new(), roads: Vec::new(), waits });
        }

        // Roads of loops, and what the places where chains end are called.
        let mut pairs: HashMap<[NodeId; 2], Vec<usize>> = HashMap::new();
        for (i, chain) in new.chains.iter().enumerate().filter(|(_, c)| c.ends[0] != c.ends[1]) {
            pairs.entry(chain.ends).or_default().push(i);
        }
        let mut loops: Vec<([NodeId; 2], Vec<usize>)> = pairs.into_iter().filter(|(_, roads)| roads.len() > 1).collect();
        loops.sort_by_key(|l| l.1[0]);
        let platforms = self.platforms(&new);
        let mut ends: HashMap<NodeId, Arc<str>> = HashMap::new();
        for (nodes, mut roads) in loops {
            roads.sort_by(|a, b| new.chains[*a].length.total_cmp(&new.chains[*b].length));
            let shortest = &new.chains[roads[0]];
            let Some(at) = self.on_chain(shortest, shortest.length / 2.0) else { continue };
            let own = platforms.iter().find(|p| roads.contains(&p.1)).map(|p| p.0);
            let name = self.name_place(&mut new.named, at, true, own);
            for node in nodes {
                ends.insert(node, name.clone());
            }
            for &road in &roads {
                new.chains[road].roads = roads.clone();
            }
        }
        for i in 0..new.chains.len() {
            for (end, along) in [(0, 0.0), (1, new.chains[i].length)] {
                let node = new.chains[i].ends[end];
                let switch = net.node(node).is_some_and(|n| n.is_switch(Side::A) || n.is_switch(Side::B));
                if switch
                    && !ends.contains_key(&node)
                    && let Some(at) = self.on_chain(&new.chains[i], along)
                {
                    let name = self.name_place(&mut new.named, at, false, None);
                    ends.insert(node, name);
                }
            }
        }

        let kept: Vec<Arc<Section>> = old.all().cloned().collect();
        for i in 0..new.chains.len() {
            let cut = self.cut_chain(&new.chains[i], i, &platforms, &ends);
            for (from, to, name, kind, group) in cut {
                let pieces = pieces_of(&new.chains[i], from, to);
                let section = kept
                    .iter()
                    .find(|s| s.kind == kind && s.name == name && s.group == group && s.pieces == pieces)
                    .cloned()
                    .unwrap_or_else(|| {
                        new.next_id += 1;
                        let steps = ((to - from) / GROUND_STEP).ceil().max(1.0) as usize;
                        let ground = (0..=steps)
                            .filter_map(|k| self.on_chain(&new.chains[i], from + (to - from) * k as f64 / steps as f64))
                            .collect();
                        Arc::new(Section { id: new.next_id, name, kind, group, pieces, ground })
                    });
                new.chains[i].sections.push((section, from, to));
            }
        }
        self.sections = new;
    }

    /// Every terminal's stretch of each chain it stands on.
    fn platforms(&self, sections: &Sections) -> Vec<(TerminalId, usize, f64, f64)> {
        let mut out: Vec<(TerminalId, usize, f64, f64)> = Vec::new();
        for (i, station) in self.stations.iter().enumerate() {
            for &(edge, from, to) in &station.stretches {
                let Some((chain, a, b)) = self.line.rail_edge(edge).and_then(|e| sections.along(e, from, to)) else {
                    continue;
                };
                let id = TerminalId(i as u32);
                // Pieces of one platform on either side of a joint are one.
                match out.iter_mut().find(|p| p.0 == id && p.1 == chain && a <= p.3 + SLIVER && b >= p.2 - SLIVER) {
                    Some(p) => (p.2, p.3) = (p.2.min(a), p.3.max(b)),
                    None => out.push((id, chain, a, b)),
                }
            }
        }
        out.sort_by(|a, b| a.1.cmp(&b.1).then(a.2.total_cmp(&b.2)));
        out
    }

    /// Where a point along a chain is on the ground.
    fn on_chain(&self, chain: &Chain, along: f64) -> Option<DVec2> {
        let i = chain.edges.partition_point(|e| e.1 <= along).max(1) - 1;
        let (de, start) = chain.edges[i];
        let edge = self.line.railway.network().edge(de.edge)?;
        self.line.point(&self.land, de.edge, edge.offset(de.dir, along - start))
    }

    /// A loop's or a junction's name: the one it has, or one after the nearest place.
    fn name_place(
        &self,
        named: &mut Vec<(DVec2, bool, Arc<str>)>,
        at: DVec2,
        is_loop: bool,
        own: Option<TerminalId>,
    ) -> Arc<str> {
        let known = named.iter().filter(|n| n.1 == is_loop && n.0.distance(at) < SAME_PLACE);
        if let Some(known) = known.min_by(|a, b| a.0.distance(at).total_cmp(&b.0.distance(at))) {
            return known.2.clone();
        }
        let stations = self.stations.iter().map(|s| (s.name.clone(), s.at));
        let towns = self.towns.towns().map(|t| (t.name.clone(), DVec2::new(t.centre().x, t.centre().z)));
        let nearest = match own {
            Some(own) => Some(self.stations[own.index()].name.clone()),
            None => stations.chain(towns).min_by(|a, b| a.1.distance(at).total_cmp(&b.1.distance(at))).map(|p| p.0),
        };
        let what = if is_loop { "loop" } else { "junction" };
        let base = nearest.map_or_else(|| format!("the {what}"), |place| format!("the {place} {what}"));
        let taken = |name: &str| named.iter().any(|n| &*n.2 == name);
        let name = (1..)
            .map(|n| if n == 1 { base.clone() } else { format!("{base} {n}") })
            .find(|name| !taken(name))
            .expect("numbers do not run out");
        let name: Arc<str> = name.into();
        named.push((at, is_loop, name.clone()));
        name
    }

    /// Where a chain is cut, and what the parts are called.
    #[allow(clippy::type_complexity)]
    fn cut_chain(
        &self,
        chain: &Chain,
        index: usize,
        platforms: &[(TerminalId, usize, f64, f64)],
        ends: &HashMap<NodeId, Arc<str>>,
    ) -> Vec<(f64, f64, String, SectionKind, Option<Arc<str>>)> {
        let here: Vec<_> = platforms.iter().filter(|p| p.1 == index).collect();
        let station = |t: TerminalId| self.stations[t.index()].name.clone();
        let is_road = !chain.roads.is_empty();
        let group = is_road.then(|| ends[&chain.ends[0]].clone());
        if is_road && here.len() <= 1 {
            let (name, kind) = match here.first() {
                Some(p) => (format!("the platform at {}", station(p.0)), SectionKind::Platform),
                None => {
                    let which = chain.roads.iter().position(|r| *r == index).unwrap_or(0);
                    let track = match which {
                        0 => "main track".to_string(),
                        1 => "loop track".to_string(),
                        n => format!("loop track {n}"),
                    };
                    (format!("{}, {track}", ends[&chain.ends[0]]), SectionKind::Road)
                }
            };
            return vec![(0.0, chain.length, name, kind, group)];
        }
        // What is at each cut, in order along the chain.
        let end = |i: usize| ends.get(&chain.ends[i]).map_or_else(|| "the end of the line".to_string(), |n| n.to_string());
        let mut out = Vec::new();
        let (mut at, mut last) = (0.0, end(0));
        let between = |a: &str, b: &str, from: f64, to: f64| {
            let away = |along| self.on_chain(chain, along).map_or(0.0, |p| p.distance(self.land.home));
            // Read outward from home, but never from the end of the line.
            let outward = !a.starts_with("the end") && (b.starts_with("the end") || away(from) <= away(to));
            if outward { format!("{a} to {b}") } else { format!("{b} to {a}") }
        };
        for p in here {
            let name = station(p.0);
            if p.2 - at > SLIVER {
                out.push((at, p.2, between(&last, &name, at, p.2), SectionKind::Line, None));
            }
            out.push((p.2, p.3, format!("the platform at {name}"), SectionKind::Platform, group.clone()));
            (at, last) = (p.3, name);
        }
        if chain.length - at > SLIVER {
            out.push((at, chain.length, between(&last, &end(1), at, chain.length), SectionKind::Line, None));
        }
        out
    }
}

fn pieces_of(chain: &Chain, from: f64, to: f64) -> Vec<(EdgeId, f64, f64)> {
    let ends = chain.edges.iter().skip(1).map(|e| e.1).chain([chain.length]);
    chain
        .edges
        .iter()
        .zip(ends)
        .filter(|((_, start), end)| *start < to && *end > from)
        .map(|(&(de, start), end)| (de.edge, (from - start).max(0.0), to.min(end) - start))
        .collect()
}

/// Where a train can wait at the end of a chain: short of the last signal that faces it.
fn waiting_place(net: &Network, edges: &[(DirEdge, f64)], length: f64, forward: bool) -> Option<(TrackPos, f64)> {
    let mut best: Option<(f64, TrackPos)> = None;
    for &(de, start) in edges {
        let edge = net.edge(de.edge)?;
        let run = if forward { de } else { de.reverse() };
        for signal in edge.signals().iter().filter_map(|s| net.signal(*s)).filter(|s| s.facing == run.dir) {
            let along = start + edge.offset(de.dir, signal.offset);
            let gone = if forward { along } else { length - along };
            let stop = edge.offset(run.dir, signal.offset) - SHORT_OF_SIGNAL;
            if stop > 0.0 && best.is_none_or(|b| gone > b.0) {
                best = Some((gone, TrackPos { edge: de.edge, offset: edge.offset(run.dir, stop) }));
            }
        }
    }
    best.map(|(gone, at)| (at, gone - 2.0 * SHORT_OF_SIGNAL))
}
