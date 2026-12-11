//! The track graph: nodes where pieces of track meet, and edges between them, each one
//! [`Segment`] in some state of being built.
//!
//! A node has a heading and two sides. Track leaving along the heading is on its forward
//! side; track leaving the other way is on its back side. A side with more than one edge
//! will be a switch.
use crate::{alignment::Segment, earthworks::{Survey, Volumes}};
use glam::DVec2;
use std::f64::consts::PI;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct NodeId(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct EdgeId(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Side {
    Forward,
    Back,
}

/// One end of an edge: `A` is where its segment starts.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum End {
    A,
    B,
}

#[derive(Clone, Debug)]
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
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum EdgeState {
    /// Surveyed and ordered; no ground broken.
    Planned,
    /// A crew is working from one end; `progress` metres are finished.
    Building { from: End, progress: f64 },
    /// Finished: trains may run.
    Open,
}

#[derive(Clone, Debug)]
pub struct Edge {
    pub segment: Segment,
    pub a: NodeId,
    pub b: NodeId,
    pub state: EdgeState,
    /// What the survey expected to move, and what has been moved so far.
    pub survey: Survey,
    pub moved: Volumes,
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
}

#[derive(Default)]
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
        }));
        let start = self.nodes[from.0 as usize].as_mut()?;
        match side {
            Side::Forward => start.forward.push(id),
            Side::Back => start.back.push(id),
        }
        self.nodes[to.0 as usize].as_mut()?.back.push(id);
        Some((id, to))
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
