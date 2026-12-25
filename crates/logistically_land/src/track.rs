//! The track graph: nodes where pieces of track meet, and edges between them, each one
//! [`Segment`] in some state of being built.
//!
//! A node has a heading and two sides. Track leaving along the heading is on its forward
//! side; track leaving the other way is on its back side. A side with more than one edge
//! is a switch: trains pass through a node from one side to the other.
use crate::{
    alignment::Segment,
    choices::{Country, Site},
    clearing::Clearing,
    earthworks::{Profile, Survey, Volumes},
    linework::{self, LineWork},
    structure::{Structure, StructureKind},
    tally::Tally,
};
use glam::DVec2;
use logistically_core::GameTime;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub struct NodeId(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub struct EdgeId(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Side {
    Forward,
    Back,
}

/// One end of an edge: `A` is where its segment starts.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum End {
    A,
    B,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Node {
    pub position: DVec2,
    pub height: f32,
    pub heading: f64,
    pub forward: Vec<EdgeId>,
    pub back: Vec<EdgeId>,
}

impl Node {
    pub fn edges(&self, side: Side) -> &[EdgeId] {
        match side {
            Side::Forward => &self.forward,
            Side::Back => &self.back,
        }
    }

    /// The heading of track leaving this node on a side.
    pub fn heading_out(&self, side: Side) -> f64 {
        match side {
            Side::Forward => self.heading,
            Side::Back => self.heading + PI,
        }
    }

    /// The side that track leaving this node along `heading` is on.
    pub fn side_leaving(&self, heading: f64) -> Side {
        if (heading - self.heading).cos() >= 0.0 {
            Side::Forward
        } else {
            Side::Back
        }
    }

    pub fn edge_count(&self) -> usize {
        self.forward.len() + self.back.len()
    }
}

impl Side {
    pub fn other(self) -> Side {
        match self {
            Side::Forward => Side::Back,
            Side::Back => Side::Forward,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum EdgeState {
    /// Surveyed and ordered; no ground broken.
    Planned,
    /// A crew is working from one end; `progress` metres are finished.
    Building { from: End, progress: f64 },
    /// Finished: trains may run.
    Open,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Edge {
    pub segment: Segment,
    pub a: NodeId,
    pub b: NodeId,
    pub state: EdgeState,
    /// What the survey expected to move, and what has been moved so far.
    pub survey: Survey,
    pub moved: Volumes,
    /// The bridges and tunnels on it, in order from its A end. Elsewhere the track lies
    /// on graded formation.
    pub structures: Vec<Structure>,
    /// Cubic metres of spoil bored out of its tunnels so far.
    pub bored: f64,
    /// How what the survey expected lies along it, and what stands in its way.
    pub profile: Profile,
    pub clearing: Clearing,
    /// What building it has taken so far. After a split the first part keeps the count
    /// of what was done before.
    pub tally: Tally,
    /// Culverts, walls, drains, sheds and the rest along it, in no particular order.
    pub works: Vec<LineWork>,
    /// Where there is more than one way to carry it, and which was chosen. Only on the
    /// pieces of projects worked by gangs: see [`crate::choices`].
    pub sites: Vec<Site>,
    /// The streams it crosses and the wet ground, if anyone has said.
    pub country: Option<Country>,
    /// When it opened. None for track that was there from the start.
    pub opened: Option<GameTime>,
}

impl Edge {
    /// The stretch of the segment that exists on the ground, as distances along it.
    pub fn built(&self) -> Option<(f64, f64)> {
        match self.state {
            EdgeState::Planned => None,
            EdgeState::Open => Some((0.0, self.segment.length)),
            EdgeState::Building { progress, .. } if progress <= 0.0 => None,
            EdgeState::Building { from: End::A, progress } => Some((0.0, progress)),
            EdgeState::Building { from: End::B, progress } => {
                Some((self.segment.length - progress, self.segment.length))
            }
        }
    }

    pub fn is_open(&self) -> bool {
        self.state == EdgeState::Open
    }

    /// The bridge or tunnel at a distance from the A end, if the track is not on the
    /// ground there. Where it meets a bank or a cutting part-way along the edge counts as
    /// on the ground; an end of the edge on it counts as on it.
    pub fn structure_at(&self, s: f64) -> Option<&Structure> {
        self.structures.iter().find(|st| st.covers(s, self.segment.length))
    }

    /// Whether the track lies on graded formation at a distance from the A end.
    pub fn on_ground(&self, s: f64) -> bool {
        self.structure_at(s).is_none()
    }

    /// The structure of a kind that reaches one end of the edge, if there is one.
    pub fn structure_at_end(&self, end: End, kind: StructureKind) -> Option<&Structure> {
        const EPS: f64 = 1e-6;
        self.structures.iter().find(|st| {
            st.kind == kind
                && match end {
                    End::A => st.from <= EPS,
                    End::B => st.to >= self.segment.length - EPS,
                }
        })
    }

    /// The node at one end.
    pub fn node(&self, end: End) -> NodeId {
        match end {
            End::A => self.a,
            End::B => self.b,
        }
    }
}

/// The states of the two parts of an edge of length `length` split `at` metres from its
/// A end. A crew working from one end is on whichever part holds its railhead; ground
/// it has finished is open, ground ahead of it planned.
pub fn split_state(state: EdgeState, at: f64, length: f64) -> (EdgeState, EdgeState) {
    match state {
        EdgeState::Planned | EdgeState::Open => (state, state),
        EdgeState::Building { from: End::A, progress } => {
            if at <= progress {
                (EdgeState::Open, EdgeState::Building { from: End::A, progress: progress - at })
            } else {
                (state, EdgeState::Planned)
            }
        }
        EdgeState::Building { from: End::B, progress } => {
            let rest = length - at;
            if rest <= progress {
                (EdgeState::Building { from: End::B, progress: progress - rest }, EdgeState::Open)
            } else {
                (EdgeState::Planned, state)
            }
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct TrackGraph {
    nodes: Vec<Option<Node>>,
    edges: Vec<Option<Edge>>,
}

impl TrackGraph {
    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id.0 as usize)?.as_ref()
    }

    pub fn edge(&self, id: EdgeId) -> Option<&Edge> {
        self.edges.get(id.0 as usize)?.as_ref()
    }

    pub fn edge_mut(&mut self, id: EdgeId) -> Option<&mut Edge> {
        self.edges.get_mut(id.0 as usize)?.as_mut()
    }

    pub fn nodes(&self) -> impl Iterator<Item = (NodeId, &Node)> {
        self.nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| Some((NodeId(i as u32), n.as_ref()?)))
    }

    pub fn edges(&self) -> impl Iterator<Item = (EdgeId, &Edge)> {
        self.edges
            .iter()
            .enumerate()
            .filter_map(|(i, e)| Some((EdgeId(i as u32), e.as_ref()?)))
    }

    pub fn add_node(&mut self, position: DVec2, height: f32, heading: f64) -> NodeId {
        self.nodes.push(Some(Node {
            position,
            height,
            heading,
            forward: Vec::new(),
            back: Vec::new(),
        }));
        NodeId(self.nodes.len() as u32 - 1)
    }

    /// Adds an edge along `segment` leaving `from` on `side`, with a new node at its far
    /// end. Returns the edge and the new node, or None if `from` does not exist.
    pub fn extend(
        &mut self,
        from: NodeId,
        side: Side,
        segment: Segment,
        survey: Survey,
        state: EdgeState,
    ) -> Option<(EdgeId, NodeId)> {
        self.node(from)?;
        let to = self.add_node(segment.end(), segment.h1, segment.heading_at(segment.length));
        let id = EdgeId(self.edges.len() as u32);
        self.edges.push(Some(Edge {
            segment,
            a: from,
            b: to,
            state,
            survey,
            moved: Volumes::default(),
            structures: Vec::new(),
            bored: 0.0,
            profile: Profile::default(),
            clearing: Clearing::default(),
            tally: Tally::default(),
            works: Vec::new(),
            sites: Vec::new(),
            country: None,
            opened: None,
        }));
        let start = self.nodes[from.0 as usize].as_mut()?;
        match side {
            Side::Forward => start.forward.push(id),
            Side::Back => start.back.push(id),
        }
        self.nodes[to.0 as usize].as_mut()?.back.push(id);
        Some((id, to))
    }

    /// Adds an edge along `segment` from `from` on `from_side` to an existing node `to` on
    /// `to_side`. The caller has made sure the segment meets that node. None if either
    /// node does not exist.
    #[allow(clippy::too_many_arguments)]
    pub fn connect(
        &mut self,
        from: NodeId,
        from_side: Side,
        to: NodeId,
        to_side: Side,
        segment: Segment,
        survey: Survey,
        state: EdgeState,
    ) -> Option<EdgeId> {
        self.node(from)?;
        self.node(to)?;
        let id = EdgeId(self.edges.len() as u32);
        self.edges.push(Some(Edge {
            segment,
            a: from,
            b: to,
            state,
            survey,
            moved: Volumes::default(),
            structures: Vec::new(),
            bored: 0.0,
            profile: Profile::default(),
            clearing: Clearing::default(),
            tally: Tally::default(),
            works: Vec::new(),
            sites: Vec::new(),
            country: None,
            opened: None,
        }));
        for (node, side) in [(from, from_side), (to, to_side)] {
            let node = self.nodes[node.0 as usize].as_mut()?;
            match side {
                Side::Forward => node.forward.push(id),
                Side::Back => node.back.push(id),
            }
        }
        Some(id)
    }

    /// Splits an edge `at` metres from its A end into two joined by a new node, without
    /// changing the track on the ground. The edge keeps its id and the part from its A end;
    /// the new edge runs on from the new node to the old B end, and takes the old edge's
    /// place at that node. What was surveyed is shared out by length, what was moved by
    /// the length built in each part, and the bridges and tunnels go with the part they
    /// are on. Returns the new edge and node, or None if the edge does not exist, `at` is
    /// not inside it, or it falls inside a bridge or tunnel.
    pub fn split(&mut self, id: EdgeId, at: f64) -> Option<(EdgeId, NodeId)> {
        let edge = self.edge(id)?.clone();
        let length = edge.segment.length;
        if !(at > 0.0 && at < length) || edge.structure_at(at).is_some() {
            return None;
        }
        let segment = edge.segment;
        let (first_state, second_state) = split_state(edge.state, at, length);
        let share = at / length;
        let survey = |part: f64| Survey {
            volumes: Volumes {
                cut: edge.survey.volumes.cut * part,
                fill: edge.survey.volumes.fill * part,
            },
            ..edge.survey
        };
        // Built length in the first part, over built length in all.
        let moved_share = match edge.built() {
            Some((from, to)) if to > from => (to.min(at) - from.min(at)) / (to - from),
            _ => share,
        };
        let moved = |part: f64| Volumes {
            cut: edge.moved.cut * part,
            fill: edge.moved.fill * part,
        };
        let (first_structures, rest_structures): (Vec<Structure>, Vec<Structure>) =
            edge.structures.iter().partition(|st| st.to <= at);
        let rest_structures: Vec<Structure> = rest_structures.iter().map(|st| st.shifted(at)).collect();
        // Spoil bored, by the length of tunnel each part holds within what is built.
        let bored_in = |structures: &[Structure], offset: f64| -> f64 {
            let Some((from, to)) = edge.built() else { return 0.0 };
            structures
                .iter()
                .filter(|st| st.kind == StructureKind::Tunnel)
                .map(|st| st.overlap(from - offset, to - offset))
                .sum()
        };
        let (bored_first, bored_rest) = (bored_in(&first_structures, 0.0), bored_in(&rest_structures, at));
        let bored_share = if bored_first + bored_rest > 0.0 {
            bored_first / (bored_first + bored_rest)
        } else {
            moved_share
        };
        let far_side = self.node(edge.b)?.side_leaving(segment.heading_at(length) + PI);

        let node = self.add_node(segment.point(at), segment.height_at(at), segment.heading_at(at));
        let rest = EdgeId(self.edges.len() as u32);
        self.edges.push(Some(Edge {
            segment: segment.slice(at, length),
            a: node,
            b: edge.b,
            state: second_state,
            survey: survey(1.0 - share),
            moved: moved(1.0 - moved_share),
            structures: rest_structures,
            bored: edge.bored * (1.0 - bored_share),
            profile: edge.profile.slice(at, length),
            clearing: edge.clearing.slice(at, length),
            tally: Tally::default(),
            works: linework::sliced(&edge.works, at, length),
            sites: edge.sites.iter().filter_map(|site| site.clipped(at, length)).collect(),
            country: edge.country.as_ref().map(|country| country.sliced(at, length)),
            opened: edge.opened,
        }));
        let first = self.edge_mut(id)?;
        first.works = linework::sliced(&edge.works, 0.0, at);
        first.sites = edge.sites.iter().filter_map(|site| site.clipped(0.0, at)).collect();
        first.country = edge.country.as_ref().map(|country| country.sliced(0.0, at));
        first.segment = segment.slice(0.0, at);
        first.b = node;
        first.state = first_state;
        first.survey = survey(share);
        first.moved = moved(moved_share);
        first.structures = first_structures;
        first.bored = edge.bored * bored_share;
        first.profile = edge.profile.slice(0.0, at);
        first.clearing = edge.clearing.slice(0.0, at);

        let far = self.nodes[edge.b.0 as usize].as_mut()?;
        let list = match far_side {
            Side::Forward => &mut far.forward,
            Side::Back => &mut far.back,
        };
        match list.iter_mut().find(|e| **e == id) {
            Some(slot) => *slot = rest,
            // Rounding put it on the other side: look there.
            None => {
                let other = match far_side {
                    Side::Forward => &mut far.back,
                    Side::Back => &mut far.forward,
                };
                if let Some(slot) = other.iter_mut().rev().find(|e| **e == id) {
                    *slot = rest;
                }
            }
        }
        let middle = self.nodes[node.0 as usize].as_mut()?;
        middle.back.push(id);
        middle.forward.push(rest);
        Some((rest, node))
    }

    /// Removes an edge that has not been started, and its far node if nothing else uses
    /// it. Returns false if the edge is missing or ground has been broken.
    pub fn remove_planned(&mut self, id: EdgeId) -> bool {
        let Some(edge) = self.edge(id) else {
            return false;
        };
        if edge.state != EdgeState::Planned {
            return false;
        }
        let (a, b) = (edge.a, edge.b);
        for node in [a, b] {
            if let Some(node) = self.nodes[node.0 as usize].as_mut() {
                node.forward.retain(|e| *e != id);
                node.back.retain(|e| *e != id);
            }
        }
        if self
            .node(b)
            .is_some_and(|n| n.forward.is_empty() && n.back.is_empty())
        {
            self.nodes[b.0 as usize] = None;
        }
        self.edges[id.0 as usize] = None;
        true
    }

    /// Removes a node that has no track. False if it has any or does not exist.
    pub(crate) fn remove_bare_node(&mut self, id: NodeId) -> bool {
        let bare = self.node(id).is_some_and(|n| n.edge_count() == 0);
        if bare {
            self.nodes[id.0 as usize] = None;
        }
        bare
    }

    pub(crate) fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.nodes.get_mut(id.0 as usize)?.as_mut()
    }

    /// Whether finished track reaches this node.
    pub fn is_reached(&self, id: NodeId) -> bool {
        self.node(id).is_some_and(|node| {
            node.forward
                .iter()
                .chain(&node.back)
                .any(|e| self.edge(*e).is_some_and(Edge::is_open))
        })
    }

    /// The end of an edge that finished track reaches, if either does.
    pub fn reached_end(&self, id: EdgeId) -> Option<End> {
        let edge = self.edge(id)?;
        if self.is_reached(edge.a) {
            Some(End::A)
        } else if self.is_reached(edge.b) {
            Some(End::B)
        } else {
            None
        }
    }

    /// Metres of track planned, under construction (all of each such edge), and open.
    pub fn lengths(&self) -> (f64, f64, f64) {
        let mut totals = (0.0, 0.0, 0.0);
        for (_, edge) in self.edges() {
            match edge.state {
                EdgeState::Planned => totals.0 += edge.segment.length,
                EdgeState::Building { .. } => totals.1 += edge.segment.length,
                EdgeState::Open => totals.2 += edge.segment.length,
            }
        }
        totals
    }
}
