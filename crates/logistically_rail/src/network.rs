//! The track network as the rail simulation sees it: nodes with two sides, edges between
//! them, signals on edges, and named locations.
//!
//! Geometry is built by the land crate; the game copies the finished track graph in
//! here as construction completes. An edge runs from its start end (offset 0) to its end
//! end (offset `length`). A node joins edge ends: trains pass through a node from one
//! side to the other, never back out of the side they came in by, so a side holding more
//! than one edge is a switch.
//!
//! The network is also divided into *units*, the smallest pieces of track a train can
//! hold: each node is one unit, and each edge is split into segments by its signals.
//! Units are what the interlocking in `crate::sim` reserves.
use crate::conditions::EdgeCondition;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

macro_rules! local_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
        pub struct $name(pub u32);

        impl $name {
            pub fn index(self) -> usize {
                self.0 as usize
            }
        }
    };
}

local_id!(
    /// A point where edge ends meet.
    NodeId
);
local_id!(
    /// A piece of track between two nodes.
    EdgeId
);
local_id!(
    /// A signal on an edge.
    SignalId
);
local_id!(
    /// A named place trains can be sent to: a platform, a siding, a loading track.
    LocationId
);
local_id!(
    /// The smallest piece of track the interlocking reserves: a node or an edge segment.
    UnitId
);

/// One of a node's two sides. Trains pass from one side to the other.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Side {
    A,
    B,
}

impl Side {
    pub fn other(self) -> Side {
        match self {
            Side::A => Side::B,
            Side::B => Side::A,
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// Direction of travel along an edge.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Dir {
    /// From the start end towards the end end: offsets increase.
    Forward,
    Backward,
}

impl Dir {
    pub fn reverse(self) -> Dir {
        match self {
            Dir::Forward => Dir::Backward,
            Dir::Backward => Dir::Forward,
        }
    }
}

/// An edge taken in one direction. Positions along it ("pos") run from 0 where a train
/// enters to `length` where it leaves, whichever way that is in edge offsets.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct DirEdge {
    pub edge: EdgeId,
    pub dir: Dir,
}

impl DirEdge {
    pub fn new(edge: EdgeId, dir: Dir) -> Self {
        Self { edge, dir }
    }

    pub fn reverse(self) -> Self {
        Self::new(self.edge, self.dir.reverse())
    }

    /// Dense index for per-direction tables: two per edge.
    pub fn index(self) -> usize {
        self.edge.index() * 2 + (self.dir == Dir::Backward) as usize
    }

    pub fn from_index(i: usize) -> Self {
        let dir = if i.is_multiple_of(2) { Dir::Forward } else { Dir::Backward };
        Self::new(EdgeId((i / 2) as u32), dir)
    }
}

/// A point on the track.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct TrackPos {
    pub edge: EdgeId,
    /// Metres from the edge's start end.
    pub offset: f64,
}

/// Which end of an edge.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum End {
    Start,
    End,
}

/// What the game supplies to add an edge.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EdgeSpec {
    pub from: (NodeId, Side),
    pub to: (NodeId, Side),
    /// Metres along the track.
    pub length: f64,
    /// Rail height at the start end, metres.
    pub height_from: f64,
    /// Rail height at the end end, metres.
    pub height_to: f64,
    /// Tightest curve on the edge, metres. Use a large number for straight track.
    pub min_radius: f64,
    /// m/s.
    pub speed_limit: f64,
    /// Whether a train may stop here and turn back mid-route (a headshunt, a terminal
    /// road, a long siding). A standing train may always reverse before it sets off.
    pub reversible: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Edge {
    pub spec: EdgeSpec,
    /// Signals on this edge, ordered by offset.
    pub(crate) signals: Vec<SignalId>,
    /// Interior segment boundaries (distinct signal offsets), ascending.
    pub(crate) bounds: Vec<f64>,
    /// Segment units, one more than `bounds`, ascending by offset.
    pub(crate) segs: Vec<UnitId>,
}

impl Edge {
    pub fn length(&self) -> f64 {
        self.spec.length
    }

    /// Rise over run when travelling in `dir`.
    pub fn grade(&self, dir: Dir) -> f64 {
        let g = (self.spec.height_to - self.spec.height_from) / self.spec.length;
        match dir {
            Dir::Forward => g,
            Dir::Backward => -g,
        }
    }

    pub fn signals(&self) -> &[SignalId] {
        &self.signals
    }

    /// Converts a position along this edge taken in `dir` to an offset, and back (the
    /// mapping is its own inverse).
    pub fn offset(&self, dir: Dir, pos: f64) -> f64 {
        match dir {
            Dir::Forward => pos,
            Dir::Backward => self.spec.length - pos,
        }
    }

    /// The segment a train at `pos` travelling in `dir` is about to run over, with that
    /// segment's far boundary as a position in the same direction.
    pub(crate) fn segment_ahead(&self, dir: Dir, pos: f64) -> (UnitId, f64) {
        let len = self.spec.length;
        match dir {
            Dir::Forward => {
                let i = self.bounds.iter().take_while(|&&b| b <= pos + EPS).count();
                let end = self.bounds.get(i).copied().unwrap_or(len);
                (self.segs[i], end)
            }
            Dir::Backward => {
                let off = len - pos;
                let i = self.bounds.iter().take_while(|&&b| b < off - EPS).count();
                let end_off = if i == 0 { 0.0 } else { self.bounds[i - 1] };
                (self.segs[i], len - end_off)
            }
        }
    }

    /// Segments touched by the offset interval `[lo, hi]`, as (unit, lo, hi) clipped.
    pub(crate) fn segments_in(&self, lo: f64, hi: f64, out: &mut Vec<(UnitId, f64, f64)>) {
        let mut start: f64 = 0.0;
        for (i, &unit) in self.segs.iter().enumerate() {
            let end = self.bounds.get(i).copied().unwrap_or(self.spec.length);
            let a = start.max(lo);
            let b = end.min(hi);
            if b > a + EPS || (hi - lo <= EPS && a <= b + EPS) {
                out.push((unit, a, b));
            }
            start = end;
        }
    }

    pub(crate) fn end_node(&self, dir: Dir) -> (NodeId, Side) {
        match dir {
            Dir::Forward => self.spec.to,
            Dir::Backward => self.spec.from,
        }
    }
}

/// Positions closer than this are the same position, metres.
pub(crate) const EPS: f64 = 1e-6;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Node {
    sides: [Vec<(EdgeId, End)>; 2],
    pub(crate) unit: UnitId,
}

impl Node {
    pub fn side(&self, side: Side) -> &[(EdgeId, End)] {
        &self.sides[side.index()]
    }

    pub fn is_switch(&self, side: Side) -> bool {
        self.sides[side.index()].len() > 1
    }
}

/// How a signal decides whether to let a train past.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum SignalKind {
    /// Clears only when the whole block beyond is empty and unreserved.
    Block,
    /// Clears when the train's own route through the block beyond can be reserved, so
    /// trains on routes that do not cross can pass through a junction together.
    Path,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Signal {
    pub edge: EdgeId,
    pub offset: f64,
    /// Trains travelling this way along the edge obey it; others pass it freely.
    pub facing: Dir,
    pub kind: SignalKind,
}

/// A named place: one or more stretches of track, each given as an edge and an offset
/// range. A train sent there stops with its head at the far end of whichever stretch it
/// reaches first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Location {
    pub name: String,
    pub stretches: Vec<(EdgeId, f64, f64)>,
}

/// What a unit is.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) enum UnitKind {
    Node(NodeId),
    Segment(EdgeId),
    /// A segment that no longer exists (its edge was resplit or removed).
    Retired,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NetworkError {
    NoSuchNode,
    NoSuchEdge,
    NoSuchSignal,
    NoSuchLocation,
    /// A length, radius or speed was zero, negative or not finite.
    BadMeasure,
    /// An offset lies outside the edge.
    OffEdge,
    /// A signal already stands there facing that way.
    SignalExists,
    /// The node still has edges attached.
    NodeInUse,
    /// A train or a standing cut is on it, or a train is routed over it.
    InUse,
    /// An edge cannot be split where a signal stands.
    AtSignal,
}

/// Closer than this to an end of an edge, or to a signal, an edge is not split, metres.
pub(crate) const SPLIT_CLEARANCE: f64 = 1e-3;

/// What splitting an edge made, for the railway to carry its holders across.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Split {
    /// The edge that was split; it keeps the part from its start end to the split.
    pub edge: EdgeId,
    /// Where it was split, as an offset on the edge before the split.
    pub at: f64,
    /// Its length before the split.
    pub length: f64,
    pub node: NodeId,
    /// The new edge: the part from the split to the old end end.
    pub rest: EdgeId,
    /// The segment the split fell in: it keeps the part on `edge`.
    pub unit: UnitId,
    /// The new node's unit, and the segment on `rest` cut from `unit`.
    pub node_unit: UnitId,
    pub rest_unit: UnitId,
}

impl Split {
    /// The two halves of the old edge taken in `dir`, in the order a train meets them,
    /// with the length of the first.
    pub fn halves(&self, dir: Dir) -> (DirEdge, f64, DirEdge) {
        match dir {
            Dir::Forward => (DirEdge::new(self.edge, dir), self.at, DirEdge::new(self.rest, dir)),
            Dir::Backward => {
                (DirEdge::new(self.rest, dir), self.length - self.at, DirEdge::new(self.edge, dir))
            }
        }
    }

    /// Where a point given as an offset on the old edge now lies. A point exactly at the
    /// split stays on the first part.
    pub fn place(&self, offset: f64) -> (EdgeId, f64) {
        if offset <= self.at {
            (self.edge, offset)
        } else {
            (self.rest, offset - self.at)
        }
    }
}

impl std::fmt::Display for NetworkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for NetworkError {}

/// The few numbers the movement loop reads for every edge it passes, packed densely so
/// the hot loop does not drag whole edges through the cache.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub(crate) struct EdgeFast {
    pub length: f64,
    /// Rise over run travelling Forward.
    pub grade: f64,
    /// 1 / minimum radius.
    pub curvature: f64,
    /// The edge's own limit, or a temporary one if that is lower.
    pub speed_limit: f64,
    /// From the edge's `EdgeCondition`.
    pub adhesion: f64,
    pub resistance: f64,
    pub closed: bool,
}

impl EdgeFast {
    fn new(spec: &EdgeSpec, condition: &EdgeCondition) -> Self {
        Self {
            length: spec.length,
            grade: (spec.height_to - spec.height_from) / spec.length,
            curvature: 1.0 / spec.min_radius,
            speed_limit: condition.speed_limit.map_or(spec.speed_limit, |v| v.min(spec.speed_limit)),
            adhesion: condition.adhesion,
            resistance: condition.resistance,
            closed: condition.closed,
        }
    }

    pub fn grade(&self, dir: Dir) -> f64 {
        match dir {
            Dir::Forward => self.grade,
            Dir::Backward => -self.grade,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Network {
    nodes: Vec<Option<Node>>,
    edges: Vec<Option<Edge>>,
    /// Indexed like `edges`; zero length for removed edges.
    pub(crate) fast: Vec<EdgeFast>,
    signals: Vec<Option<Signal>>,
    /// Indexed like `signals`: placed by the railway at a junction.
    automatic: Vec<bool>,
    locations: Vec<Option<Location>>,
    /// Edges on which running is not as usual.
    conditions: BTreeMap<EdgeId, EdgeCondition>,
    pub(crate) units: Vec<UnitKind>,
    /// Bumped whenever units or their connections change, so derived tables (blocks)
    /// know to rebuild.
    pub(crate) revision: u64,
}

impl Network {
    pub fn new() -> Self {
        Self::default()
    }

    fn new_unit(&mut self, kind: UnitKind) -> UnitId {
        self.units.push(kind);
        UnitId(self.units.len() as u32 - 1)
    }

    pub fn add_node(&mut self) -> NodeId {
        let id = NodeId(self.nodes.len() as u32);
        let unit = self.new_unit(UnitKind::Node(id));
        self.nodes.push(Some(Node {
            sides: [Vec::new(), Vec::new()],
            unit,
        }));
        self.revision += 1;
        id
    }

    pub fn add_edge(&mut self, spec: EdgeSpec) -> Result<EdgeId, NetworkError> {
        let good = |x: f64| x.is_finite() && x > 0.0;
        if !good(spec.length) || !good(spec.min_radius) || !good(spec.speed_limit) {
            return Err(NetworkError::BadMeasure);
        }
        if !spec.height_from.is_finite() || !spec.height_to.is_finite() {
            return Err(NetworkError::BadMeasure);
        }
        if self.node(spec.from.0).is_none() || self.node(spec.to.0).is_none() {
            return Err(NetworkError::NoSuchNode);
        }
        let id = EdgeId(self.edges.len() as u32);
        let seg = self.new_unit(UnitKind::Segment(id));
        let (from, to) = (spec.from, spec.to);
        self.fast.push(EdgeFast::new(&spec, &self.condition(id)));
        self.edges.push(Some(Edge {
            spec,
            signals: Vec::new(),
            bounds: Vec::new(),
            segs: vec![seg],
        }));
        self.node_mut(from.0).sides[from.1.index()].push((id, End::Start));
        self.node_mut(to.0).sides[to.1.index()].push((id, End::End));
        self.revision += 1;
        Ok(id)
    }

    pub fn add_location(&mut self, location: Location) -> Result<LocationId, NetworkError> {
        for &(edge, a, b) in &location.stretches {
            let e = self.edge(edge).ok_or(NetworkError::NoSuchEdge)?;
            if !(0.0..=e.length()).contains(&a) || !(0.0..=e.length()).contains(&b) || a > b
            {
                return Err(NetworkError::OffEdge);
            }
        }
        self.locations.push(Some(location));
        Ok(LocationId(self.locations.len() as u32 - 1))
    }

    pub fn remove_location(&mut self, id: LocationId) -> Result<Location, NetworkError> {
        self.locations
            .get_mut(id.index())
            .and_then(Option::take)
            .ok_or(NetworkError::NoSuchLocation)
    }

    /// Removing a node is only allowed once nothing is attached to it.
    pub fn remove_node(&mut self, id: NodeId) -> Result<(), NetworkError> {
        let node = self.node(id).ok_or(NetworkError::NoSuchNode)?;
        if !node.sides[0].is_empty() || !node.sides[1].is_empty() {
            return Err(NetworkError::NodeInUse);
        }
        let unit = node.unit;
        self.units[unit.index()] = UnitKind::Retired;
        self.nodes[id.index()] = None;
        self.revision += 1;
        Ok(())
    }

    /// Unchecked: the simulation checks that nothing uses the edge first.
    pub(crate) fn remove_edge_unchecked(&mut self, id: EdgeId) -> Result<(), NetworkError> {
        let edge = self
            .edges
            .get_mut(id.index())
            .and_then(Option::take)
            .ok_or(NetworkError::NoSuchEdge)?;
        self.fast[id.index()] = EdgeFast::default();
        self.conditions.remove(&id);
        for s in &edge.signals {
            self.signals[s.index()] = None;
        }
        for u in &edge.segs {
            self.units[u.index()] = UnitKind::Retired;
        }
        for (node, _) in [edge.spec.from, edge.spec.to] {
            if let Some(Some(n)) = self.nodes.get_mut(node.index()) {
                for side in &mut n.sides {
                    side.retain(|(e, _)| *e != id);
                }
            }
        }
        for loc in self.locations.iter_mut().flatten() {
            loc.stretches.retain(|(e, _, _)| *e != id);
        }
        self.revision += 1;
        Ok(())
    }

    /// Adds a signal without disturbing any other unit: if no segment boundary stands at
    /// its offset yet, the segment it falls in keeps its id for the part below the
    /// offset and a new unit is made for the part above. Returns the signal, and that
    /// (old unit, new unit, offset) if a segment was divided. Unchecked: the railway
    /// carries holders across.
    pub(crate) fn insert_signal_unchecked(
        &mut self,
        signal: Signal,
        automatic: bool,
    ) -> Result<(SignalId, Option<(UnitId, UnitId, f64)>), NetworkError> {
        if !signal.offset.is_finite() {
            return Err(NetworkError::BadMeasure);
        }
        let e = self.edge(signal.edge).ok_or(NetworkError::NoSuchEdge)?;
        if signal.offset <= EPS || signal.offset >= e.length() - EPS {
            return Err(NetworkError::OffEdge);
        }
        let clash = e.signals.iter().any(|s| {
            let s = self.signals[s.index()].as_ref().expect("edge lists live signals");
            (s.offset - signal.offset).abs() < EPS && s.facing == signal.facing
        });
        if clash {
            return Err(NetworkError::SignalExists);
        }
        let offset = signal.offset;
        let edge = signal.edge;
        let id = SignalId(self.signals.len() as u32);
        self.signals.push(Some(signal));
        self.automatic.resize(self.signals.len(), false);
        self.automatic[id.index()] = automatic;
        let at = {
            let signals = &self.signals;
            let e = self.edges[edge.index()].as_ref().expect("checked live edge");
            e.signals
                .iter()
                .take_while(|s| signals[s.index()].as_ref().expect("live signal").offset <= offset)
                .count()
        };
        self.edge_mut(edge).signals.insert(at, id);
        let e = self.edge(edge).expect("checked live edge");
        if e.bounds.iter().any(|b| (b - offset).abs() < EPS) {
            return Ok((id, None));
        }
        let i = e.bounds.iter().filter(|&&b| b < offset).count();
        let old = e.segs[i];
        let new = self.new_unit(UnitKind::Segment(edge));
        let e = self.edge_mut(edge);
        e.bounds.insert(i, offset);
        e.segs.insert(i + 1, new);
        self.revision += 1;
        Ok((id, Some((old, new, offset))))
    }

    /// Whether a signal was placed by the railway itself (at a junction) rather than by
    /// hand.
    pub fn is_automatic(&self, id: SignalId) -> bool {
        self.automatic.get(id.index()).copied().unwrap_or(false)
    }

    pub(crate) fn remove_signal_unchecked(&mut self, id: SignalId) -> Result<(), NetworkError> {
        let signal = self
            .signals
            .get_mut(id.index())
            .and_then(Option::take)
            .ok_or(NetworkError::NoSuchSignal)?;
        self.edge_mut(signal.edge).signals.retain(|s| *s != id);
        self.resplit(signal.edge);
        Ok(())
    }

    /// Splits an edge in two at `at`, joined by a new node. The edge keeps its id and the
    /// part from its start end, which ends on the new node's B side; the new edge leaves
    /// its A side (as the land crate splits track, with forward taken as A). Signals,
    /// segments and locations beyond the split move to the new edge without moving on
    /// the ground. Every unit keeps its id except the segment the split falls in, which
    /// keeps only its first part. Unchecked: the railway carries trains and cuts across.
    pub(crate) fn split_edge_unchecked(&mut self, id: EdgeId, at: f64) -> Result<Split, NetworkError> {
        let edge = self.edge(id).ok_or(NetworkError::NoSuchEdge)?;
        let length = edge.length();
        if !at.is_finite() {
            return Err(NetworkError::BadMeasure);
        }
        if at <= SPLIT_CLEARANCE || at >= length - SPLIT_CLEARANCE {
            return Err(NetworkError::OffEdge);
        }
        if edge.bounds.iter().any(|b| (b - at).abs() < SPLIT_CLEARANCE) {
            return Err(NetworkError::AtSignal);
        }
        let i = edge.bounds.iter().filter(|&&b| b < at).count();
        let unit = edge.segs[i];
        let old = edge.spec.clone();
        let height = old.height_from + (old.height_to - old.height_from) * at / length;

        let node = self.add_node();
        let node_unit = self.node(node).expect("just added").unit;
        let rest = EdgeId(self.edges.len() as u32);
        let rest_unit = self.new_unit(UnitKind::Segment(rest));
        let spec = EdgeSpec {
            from: (node, Side::A),
            to: old.to,
            length: length - at,
            height_from: height,
            ..old.clone()
        };
        let e = self.edge_mut(id);
        let mut keep = std::mem::take(&mut e.signals);
        let rest_bounds: Vec<f64> = e.bounds.split_off(i).into_iter().map(|b| b - at).collect();
        let rest_segs: Vec<UnitId> =
            std::iter::once(rest_unit).chain(e.segs.split_off(i + 1)).collect();
        e.spec.to = (node, Side::B);
        e.spec.length = at;
        e.spec.height_to = height;
        let mut rest_signals = Vec::new();
        keep.retain(|s| {
            let signal = self.signals[s.index()].as_mut().expect("edges list live signals");
            if signal.offset > at {
                signal.edge = rest;
                signal.offset -= at;
                rest_signals.push(*s);
                false
            } else {
                true
            }
        });
        self.edge_mut(id).signals = keep;
        for u in &rest_segs[1..] {
            self.units[u.index()] = UnitKind::Segment(rest);
        }
        self.fast[id.index()].length = at;
        // The weather is the same on both sides of a new switch.
        let condition = self.condition(id);
        self.set_condition(rest, condition);
        self.fast.push(EdgeFast::new(&spec, &condition));
        self.edges.push(Some(Edge { spec, signals: rest_signals, bounds: rest_bounds, segs: rest_segs }));

        let far = self.node_mut(old.to.0);
        if let Some(entry) = far.sides[old.to.1.index()]
            .iter_mut()
            .find(|(e, end)| *e == id && *end == End::End)
        {
            entry.0 = rest;
        }
        let middle = self.node_mut(node);
        middle.sides[Side::B.index()].push((id, End::End));
        middle.sides[Side::A.index()].push((rest, End::Start));

        for loc in self.locations.iter_mut().flatten() {
            let mut stretches = Vec::with_capacity(loc.stretches.len());
            for &(e, a, b) in &loc.stretches {
                if e != id || b <= at {
                    stretches.push((e, a, b));
                } else if a >= at {
                    stretches.push((rest, a - at, b - at));
                } else {
                    stretches.push((id, a, at));
                    stretches.push((rest, 0.0, b - at));
                }
            }
            loc.stretches = stretches;
        }
        self.revision += 1;
        Ok(Split { edge: id, at, length, node, rest, unit, node_unit, rest_unit })
    }

    /// Rebuilds an edge's segments after its signals changed.
    fn resplit(&mut self, edge: EdgeId) {
        let mut offsets: Vec<f64> = self.edge(edge).expect("live edge").signals
            .iter()
            .map(|s| self.signals[s.index()].as_ref().expect("live signal").offset)
            .collect();
        offsets.sort_by(f64::total_cmp);
        offsets.dedup_by(|a, b| (*a - *b).abs() < EPS);
        let sigs = {
            let mut s = self.edge(edge).expect("live edge").signals.clone();
            s.sort_by(|a, b| {
                let oa = self.signals[a.index()].as_ref().map_or(0.0, |s| s.offset);
                let ob = self.signals[b.index()].as_ref().map_or(0.0, |s| s.offset);
                oa.total_cmp(&ob)
            });
            s
        };
        let old = std::mem::take(&mut self.edge_mut(edge).segs);
        for u in old {
            self.units[u.index()] = UnitKind::Retired;
        }
        let segs: Vec<UnitId> = (0..=offsets.len())
            .map(|_| self.new_unit(UnitKind::Segment(edge)))
            .collect();
        let e = self.edge_mut(edge);
        e.signals = sigs;
        e.bounds = offsets;
        e.segs = segs;
        self.revision += 1;
    }

    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id.index())?.as_ref()
    }

    fn node_mut(&mut self, id: NodeId) -> &mut Node {
        self.nodes[id.index()].as_mut().expect("checked live node")
    }

    pub fn edge(&self, id: EdgeId) -> Option<&Edge> {
        self.edges.get(id.index())?.as_ref()
    }

    fn edge_mut(&mut self, id: EdgeId) -> &mut Edge {
        self.edges[id.index()].as_mut().expect("checked live edge")
    }

    pub fn signal(&self, id: SignalId) -> Option<&Signal> {
        self.signals.get(id.index())?.as_ref()
    }

    pub fn location(&self, id: LocationId) -> Option<&Location> {
        self.locations.get(id.index())?.as_ref()
    }

    /// Upper bound on edge ids handed out so far (for sizing per-edge tables).
    pub fn edge_slots(&self) -> usize {
        self.edges.len()
    }

    pub fn edges(&self) -> impl Iterator<Item = (EdgeId, &Edge)> {
        self.edges
            .iter()
            .enumerate()
            .filter_map(|(i, e)| e.as_ref().map(|e| (EdgeId(i as u32), e)))
    }

    pub fn nodes(&self) -> impl Iterator<Item = (NodeId, &Node)> {
        self.nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| n.as_ref().map(|n| (NodeId(i as u32), n)))
    }

    pub fn signals(&self) -> impl Iterator<Item = (SignalId, &Signal)> {
        self.signals
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.as_ref().map(|s| (SignalId(i as u32), s)))
    }

    pub fn locations(&self) -> impl Iterator<Item = (LocationId, &Location)> {
        self.locations
            .iter()
            .enumerate()
            .filter_map(|(i, l)| l.as_ref().map(|l| (LocationId(i as u32), l)))
    }

    pub fn length(&self, de: DirEdge) -> f64 {
        self.fast.get(de.edge.index()).map_or(0.0, |f| f.length)
    }

    /// How running over an edge differs from usual just now.
    pub fn condition(&self, edge: EdgeId) -> EdgeCondition {
        self.conditions.get(&edge).copied().unwrap_or_default()
    }

    /// Unchecked: the railway sees to the trains.
    pub(crate) fn set_condition(&mut self, edge: EdgeId, condition: EdgeCondition) {
        if condition == EdgeCondition::default() {
            self.conditions.remove(&edge);
        } else {
            self.conditions.insert(edge, condition);
        }
        if let Some(e) = self.edge(edge)
            && edge.index() < self.fast.len()
        {
            self.fast[edge.index()] = EdgeFast::new(&e.spec, &condition);
        }
    }

    /// Whether any edge is other than as usual.
    pub(crate) fn has_conditions(&self) -> bool {
        !self.conditions.is_empty()
    }

    pub(crate) fn any_closed(&self) -> bool {
        self.conditions.values().any(|c| c.closed)
    }

    pub(crate) fn fast(&self, edge: EdgeId) -> EdgeFast {
        self.fast.get(edge.index()).copied().unwrap_or_default()
    }

    /// Edges a train can run onto after leaving `de` at its far end, and the node it
    /// passes through. Empty at a dead end.
    pub fn next(&self, de: DirEdge) -> (Option<NodeId>, impl Iterator<Item = DirEdge> + '_) {
        let edge = self.edges[de.edge.index()].as_ref();
        let (node, side) = match edge {
            Some(e) => {
                let (n, s) = e.end_node(de.dir);
                (Some(n), s)
            }
            None => (None, Side::A),
        };
        let list: &[(EdgeId, End)] = match node.and_then(|n| self.node(n)) {
            Some(n) => n.side(side.other()),
            None => &[],
        };
        let iter = list.iter().map(|&(e, end)| {
            DirEdge::new(
                e,
                match end {
                    End::Start => Dir::Forward,
                    End::End => Dir::Backward,
                },
            )
        });
        (node, iter)
    }

    /// The signal at `pos` along `de` that a train travelling along `de` must obey.
    pub(crate) fn facing_signal_at(&self, de: DirEdge, pos: f64) -> Option<SignalId> {
        let e = self.edge(de.edge)?;
        let off = e.offset(de.dir, pos);
        e.signals.iter().copied().find(|s| {
            let s = self.signals[s.index()].as_ref().expect("live signal");
            s.facing == de.dir && (s.offset - off).abs() < 1e-3
        })
    }

    /// Whether any signal placed by hand on the edge faces forward, and whether any
    /// faces backward. (Junction signals say nothing about which way a line is worked.)
    pub(crate) fn signal_facings(&self, edge: EdgeId) -> (bool, bool) {
        let Some(e) = self.edge(edge) else {
            return (false, false);
        };
        let mut fwd = false;
        let mut bwd = false;
        for s in e.signals.iter().filter(|s| !self.is_automatic(**s)) {
            match self.signals[s.index()].as_ref().map(|s| s.facing) {
                Some(Dir::Forward) => fwd = true,
                Some(Dir::Backward) => bwd = true,
                None => {}
            }
        }
        (fwd, bwd)
    }

    pub(crate) fn unit_count(&self) -> usize {
        self.units.len()
    }
}
