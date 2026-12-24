//! The company on the land: its money, crews and spoil, the track it has planned, and
//! the clock that turns plans into open track.
//!
//! Construction is physical. A planned edge is only worked once finished track reaches
//! one of its ends, because that is how the crew, the rails and the sleepers get there.
//! A crew then advances the railhead from that end, cutting and filling as it goes, at a
//! pace set by how much earth is in the way.
//!
//! New track may leave from a free end, from a side of a node that already has track (a
//! switch), or from part-way along existing track, which splits that edge in two when
//! the order is placed. It may end in open ground or on existing track, which it must
//! meet tangent to; the alignment is then one arc, or two that meet without a kink. New
//! track may not cross or run on top of existing track without joining it.
//!
//! Where the ground falls away too far or rises too high, the survey puts the line on a
//! trestle or in a tunnel (see [`crate::structure`]). The crew builds them as the
//! railhead reaches them: boring a tunnel is part of the digging, raising a trestle part
//! of the laying.
//!
//! Laying track uses rails and sleepers, and a trestle timber. With
//! [`Rules::supply_materials`] on, these must be delivered to the job with
//! [`World::deliver`] before the railhead can advance over the ground the crew has
//! graded; with it off they are taken as delivered and paid for with the work.
use crate::{
    alignment::{self, Segment},
    earthworks::{self, Caps, Existing, Survey},
    materials::{Material, Materials},
    rules::Rules,
    structure::{self, Bent, Portal, Structure, StructureKind},
    terrain::{Terrain, WORLD_HALF},
    track::{EdgeId, EdgeState, End, NodeId, Side, TrackGraph},
};
use glam::DVec2;
use std::f64::consts::{PI, TAU};
use logistically_core::{Calendar, GameTime, Money, SEA_LEVEL, Span};

pub struct Company {
    pub funds: Money,
    pub crews: u32,
    /// Loose spoil on hand, in cubic metres, waiting to be used as fill or tipped.
    pub spoil: f64,
    /// Running totals, in cubic metres.
    pub cut: f64,
    pub fill: f64,
    pub borrowed: f64,
    pub tipped: f64,
    /// Cubic metres of rock bored out of tunnels, all of it added to the spoil on hand.
    pub bored: f64,
    /// Supplies built into the line so far, whether delivered or taken as delivered.
    pub used: Materials,
}

/// A free end of track that new track can continue from.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Anchor {
    pub node: NodeId,
    pub side: Side,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct AnchorPoint {
    pub anchor: Anchor,
    pub position: DVec2,
    pub height: f32,
    /// The heading track would leave along.
    pub heading: f64,
}

/// Somewhere new track can leave from or arrive at.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Attach {
    /// A side of a node: a free end, or a switch if the side already has track.
    Node(Anchor),
    /// A point `at` metres along an edge from its A end. `toward` is the end of the edge
    /// that the new track's direction of travel points to where it meets the edge: track
    /// leaving from here sets off that way, and trains arriving here run on that way.
    /// Within [`Rules::min_split`] of an end it means the node there.
    Along { edge: EdgeId, at: f64, toward: End },
}

/// Where an attachment is, and the direction of travel of new track there.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pose {
    pub position: DVec2,
    pub height: f32,
    pub heading: f64,
}

/// The nearest point on existing track to somewhere, for choosing where to branch or
/// join.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TrackPoint {
    pub edge: EdgeId,
    /// Metres from the edge's A end.
    pub at: f64,
    pub position: DVec2,
    pub height: f32,
    /// The edge's heading there, from A towards B.
    pub heading: f64,
    /// How far it is from the point asked about.
    pub distance: f64,
}

impl TrackPoint {
    /// Leaving from here towards `target`: the way along the edge that points that way.
    pub fn leaving_towards(&self, target: DVec2) -> Attach {
        let toward = if alignment::direction(self.heading).dot(target - self.position) >= 0.0 {
            End::B
        } else {
            End::A
        };
        Attach::Along { edge: self.edge, at: self.at, toward }
    }

    /// Arriving here from `start`: trains run on away from where they came from.
    pub fn arriving_from(&self, start: DVec2) -> Attach {
        let toward = if alignment::direction(self.heading).dot(self.position - start) >= 0.0 {
            End::B
        } else {
            End::A
        };
        Attach::Along { edge: self.edge, at: self.at, toward }
    }
}

/// Why a proposed segment cannot be built as drawn.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Problem {
    TooShort,
    TooLong,
    TooSharp { radius: f64 },
    TurnsBack,
    TooSteep { grade: f64 },
    CutTooDeep { depth: f32 },
    FillTooHigh { height: f32 },
    /// It crosses water other than on a trestle, or on a deck less than
    /// [`Rules::freeboard`] above it. The survey bridges water by itself, so this is rare.
    UnderWater,
    OffTheMap,
    /// That side of the node already has as many edges as a switch may have.
    SideFull,
    /// The new track does not draw clear of the track it leaves or meets: the two would
    /// lie on top of each other.
    NoSeparation,
    /// The new track crosses, or runs too close beside, track it does not join. There
    /// are no flat crossings yet.
    Crosses,
    /// A trestle would stand higher than [`Rules::max_trestle_height`] above the ground
    /// or the bed of the water.
    TrestleTooHigh { height: f32 },
    /// A trestle would run longer than [`Rules::max_trestle_length`], counting any it
    /// carries straight on from.
    TrestleTooLong { length: f64 },
    /// A tunnel would run longer than [`Rules::max_tunnel_length`], counting any it
    /// carries straight on from.
    TunnelTooLong { length: f64 },
    /// It would need a turnout on a trestle or in a tunnel.
    OnStructure,
}

/// One edge's worth of a proposal.
#[derive(Clone, PartialEq, Debug)]
pub struct Piece {
    pub segment: Segment,
    pub survey: Survey,
    /// The bridges and tunnels the survey chose for it, in order along it.
    pub structures: Vec<Structure>,
}

/// A bridge or tunnel in a proposal, and what it would take.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Quote {
    /// Which of the proposal's pieces it is on.
    pub piece: usize,
    pub structure: Structure,
    /// Dollars paid at the railhead for it, beyond the track on it, and working days for
    /// one crew.
    pub cost: Money,
    pub crew_days: f64,
    /// Cubic metres of timber it uses, and of spoil it yields.
    pub timber: f64,
    pub bore: f64,
}

/// New track as surveyed: what it is, what it would take, and what is wrong with it.
#[derive(Clone, Debug)]
pub struct Proposal {
    /// The first piece. Track that joins existing track may take two pieces: see
    /// `pieces`.
    pub segment: Segment,
    /// What all the pieces would move together.
    pub survey: Survey,
    pub cost: Money,
    /// Working days for one crew.
    pub crew_days: f64,
    pub problems: Vec<Problem>,
    /// Where it leaves from.
    pub from: Attach,
    /// Where it joins existing track, if it does; otherwise it ends in open ground.
    pub to: Option<Attach>,
    /// Every piece in order from `from`, each to become one edge.
    pub pieces: Vec<Piece>,
    /// Turnouts it would lay: one where it leaves track that carries on, one where it
    /// meets track that carries on.
    pub turnouts: u32,
    /// Every bridge and tunnel the survey chose, with what each would take. `cost` and
    /// `crew_days` include them.
    pub structures: Vec<Quote>,
    /// The supplies it would use: rails and sleepers for all of it, timber for its
    /// trestles.
    pub materials: Materials,
}

/// What an order placed.
#[derive(Clone, Debug, PartialEq)]
pub struct Built {
    /// The new edges, in order from where the track leaves.
    pub edges: Vec<EdgeId>,
    /// The free end at the far side, if the track ends in open ground.
    pub end: Option<Anchor>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JobStatus {
    /// Finished track does not reach either end yet.
    NoAccess,
    /// Reachable, but every crew is busy.
    NoCrew,
    Working,
    /// The crew is standing idle: too much spoil on hand and nowhere to put it.
    SpoilFull,
    /// The crew is standing idle: the company cannot pay.
    NoFunds,
    /// The railhead cannot advance for want of this supply at the job. The crew grades
    /// on ahead until there is no more ground to grade, then stands idle.
    NoMaterials(Material),
}

/// An ordered piece of construction: one edge, from plan to open track.
#[derive(Clone, Debug)]
pub struct Job {
    pub edge: EdgeId,
    pub status: JobStatus,
    has_crew: bool,
    /// Hours of work still owed for ground already moved.
    owed_hours: f64,
    /// Turnouts to lay when the crew arrives.
    turnouts: u32,
    /// Metres graded from the end the crew works from: as far as the railhead, or further
    /// while it waits for supplies.
    graded: f64,
    /// Supplies delivered and not yet used.
    stock: Materials,
    /// Supplies built in so far.
    used: Materials,
    /// Whether it last reported waiting for supplies.
    stalled: bool,
}

impl Job {
    fn new(edge: EdgeId, turnouts: u32) -> Self {
        Self {
            edge,
            status: JobStatus::NoAccess,
            has_crew: false,
            owed_hours: 0.0,
            turnouts,
            graded: 0.0,
            stock: Materials::default(),
            used: Materials::default(),
            stalled: false,
        }
    }

    /// Supplies delivered to it and not yet used.
    pub fn stock(&self) -> Materials {
        self.stock
    }

    /// Supplies built in so far.
    pub fn used(&self) -> Materials {
        self.used
    }

    /// Metres graded from the end the crew works from, which may be ahead of the
    /// railhead while it waits for supplies.
    pub fn graded(&self) -> f64 {
        self.graded
    }
}

/// A job as the supply train sees it: where to bring supplies, what is there, and what
/// the rest of the job will use.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Railhead {
    pub edge: EdgeId,
    pub status: JobStatus,
    /// The node a train reaches it by: the end the crew works from, or the end open track
    /// reaches. None if open track reaches neither end yet.
    pub node: Option<NodeId>,
    /// Supplies on hand at the job.
    pub held: Materials,
    /// Supplies the rest of the job will use, held or not.
    pub needed: Materials,
}

impl Railhead {
    /// What still has to be brought.
    pub fn wanted(&self) -> Materials {
        self.needed.short_of(self.held)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Event {
    Started(EdgeId),
    Opened(EdgeId),
    /// An edge was split in two at a new node, `at` metres from its A end. `first` is
    /// always `edge`, which keeps the part from its A end to `node`; `second` is new and
    /// runs from `node` to the old B end. Nothing moved on the ground.
    Split {
        edge: EdgeId,
        at: f64,
        first: EdgeId,
        second: EdgeId,
        node: NodeId,
    },
    /// The railhead on this edge has stopped for want of a supply. Only with
    /// [`Rules::supply_materials`] on.
    Stalled { edge: EdgeId, wants: Material },
    /// The railhead on this edge is moving again after a [`Event::Stalled`].
    Resumed(EdgeId),
}

/// An attachment found, and what is there.
struct Resolved {
    /// As given, or the node meant where a point along an edge is near its end.
    attach: Attach,
    pose: Pose,
    /// Edges already on the side new track would join.
    on_side: usize,
    /// Whether it is a node with no track at all.
    lone: bool,
    /// Track new track may touch while it draws clear of here.
    near: Vec<EdgeId>,
}

pub struct World {
    pub terrain: Terrain,
    pub track: TrackGraph,
    pub company: Company,
    pub rules: Rules,
    pub calendar: Calendar,
    pub now: GameTime,
    pub jobs: Vec<Job>,
    pub events: Vec<Event>,
    /// Where the company starts: the middle of its first stretch of track.
    pub home: DVec2,
    /// Supplies left lying at a node when the job they were for was withdrawn, split or
    /// finished with some to spare and no other job there to take them. Collect them
    /// with [`World::take_surplus`].
    pub surplus: Vec<(NodeId, Materials)>,
}

impl World {
    /// A new world: untouched land, and a company with a short stretch of open track on
    /// a level site near the middle of the map.
    pub fn new(seed: u32, start_year: i32) -> Self {
        let rules = Rules::default();
        let mut terrain = Terrain::new(seed);
        let mut track = TrackGraph::default();
        let (home, heading) = find_site(&terrain);
        let level = terrain.height_at(home.x, home.y);
        let half = crate::alignment::direction(heading) * (0.5 * rules.starting_track);
        let segment = Segment::straight(home - half, home + half).with_heights(level, level);
        let open = Caps {
            start: true,
            end: true,
        };
        earthworks::grade(
            &mut terrain,
            &segment,
            &rules.formation,
            (0.0, segment.length),
            (0.0, segment.length),
            open,
        );
        let first = track.add_node(segment.start, level, segment.heading);
        track.extend(first, Side::Forward, segment, Survey::default(), EdgeState::Open);
        Self {
            terrain,
            track,
            company: Company {
                funds: Money::dollars(rules.starting_funds),
                crews: rules.starting_crews,
                spoil: 0.0,
                cut: 0.0,
                fill: 0.0,
                borrowed: 0.0,
                tipped: 0.0,
                bored: 0.0,
                used: Materials::default(),
            },
            rules,
            calendar: Calendar::new(start_year),
            now: GameTime(0),
            jobs: Vec::new(),
            events: Vec::new(),
            home,
            surplus: Vec::new(),
        }
    }

    /// Every free end of track, planned or built.
    pub fn anchors(&self) -> Vec<AnchorPoint> {
        let mut found = Vec::new();
        for (id, node) in self.track.nodes() {
            for side in [Side::Forward, Side::Back] {
                if node.edges(side).is_empty() {
                    found.push(AnchorPoint {
                        anchor: Anchor { node: id, side },
                        position: node.position,
                        height: node.height,
                        heading: node.heading_out(side),
                    });
                }
            }
        }
        found
    }

    /// Surveys a segment from an end of track to a point. The far end sits on the ground
    /// there, raised or lowered by `lift`, but no steeper from the start than the rules
    /// allow: where the land climbs faster than a train can, the line cuts or fills.
    /// The side may already have track, making a switch. None if the node does not exist
    /// or no curve from it reaches the point.
    pub fn propose(&self, anchor: Anchor, target: DVec2, lift: f32) -> Option<Proposal> {
        self.propose_from(Attach::Node(anchor), target, lift)
    }

    /// As [`World::propose`], from any attachment: a free end, a side of a node that
    /// already has track, or a point part-way along an edge. Nothing changes until the
    /// proposal is committed.
    pub fn propose_from(&self, from: Attach, target: DVec2, lift: f32) -> Option<Proposal> {
        let start = self.resolve(from, false)?;
        let rules = &self.rules;
        let segment = Segment::tangent_to(start.pose.position, start.pose.heading, target)?;
        let rise = (rules.max_grade * segment.length) as f32;
        let ground = self.terrain.height_at(target.x, target.y) + lift;
        let height = start.pose.height;
        let end = ground
            .clamp(height - rise, height + rise)
            .max(SEA_LEVEL + rules.freeboard);
        let segment = segment.with_heights(height, end);
        Some(self.assess(start, None, vec![segment]))
    }

    /// Surveys track from one attachment to another, arriving tangent to the track it
    /// meets: one arc if one fits, otherwise two that meet without a kink, as gentle as
    /// the rules allow. The height at each end is that of the track there, and the grade
    /// is steady between them. None if either attachment does not exist or no such
    /// alignment exists.
    pub fn propose_join(&self, from: Attach, to: Attach) -> Option<Proposal> {
        let start = self.resolve(from, false)?;
        let end = self.resolve(to, true)?;
        let rules = &self.rules;
        let (a, b) = (start.pose, end.pose);
        let mut best: Option<(bool, f64, Vec<Segment>)> = None;
        for pieces in alignment::joins(a.position, a.heading, b.position, b.heading) {
            if pieces.len() > 1 && pieces.iter().any(|p| p.length < rules.min_split) {
                continue;
            }
            let tightest = pieces
                .iter()
                .filter_map(Segment::radius)
                .fold(f64::INFINITY, f64::min);
            let fits = tightest >= rules.min_radius
                && pieces
                    .iter()
                    .all(|p| p.sweep() <= rules.max_sweep && p.length <= rules.max_length);
            if fits && pieces.len() == 1 {
                // One arc that fits is as simple as track gets.
                best = Some((true, f64::NEG_INFINITY, pieces));
                break;
            }
            let length: f64 = pieces.iter().map(|p| p.length).sum();
            // Prefer whatever fits, then the shortest; failing that, the gentlest.
            let better = match &best {
                None => true,
                Some((best_fits, score, _)) => {
                    if fits != *best_fits {
                        fits
                    } else if fits {
                        length < *score
                    } else {
                        -tightest < *score
                    }
                }
            };
            if better {
                best = Some((fits, if fits { length } else { -tightest }, pieces));
            }
        }
        let (_, _, pieces) = best?;
        let total: f64 = pieces.iter().map(|p| p.length).sum();
        let mut done = 0.0;
        let rise = b.height - a.height;
        let pieces = pieces
            .into_iter()
            .map(|p| {
                let h0 = a.height + rise * (done / total) as f32;
                done += p.length;
                let h1 = a.height + rise * (done / total) as f32;
                p.with_heights(h0, h1)
            })
            .collect();
        Some(self.assess(start, Some(end), pieces))
    }

    /// Where an attachment is and which way new track runs there: leaving it, or
    /// `arriving` at it.
    pub fn pose_of(&self, attach: Attach, arriving: bool) -> Option<Pose> {
        Some(self.resolve(attach, arriving)?.pose)
    }

    /// The point on any track, planned or built, nearest to `point`, if one lies within
    /// `reach` metres.
    pub fn track_near(&self, point: DVec2, reach: f64) -> Option<TrackPoint> {
        let mut best: Option<TrackPoint> = None;
        for (id, edge) in self.track.edges() {
            let segment = &edge.segment;
            if (segment.start - point).length() > segment.length + reach {
                continue;
            }
            let (at, _) = segment.project(point);
            let on = segment.point(at);
            let distance = (on - point).length();
            if distance <= reach && best.is_none_or(|b| distance < b.distance) {
                best = Some(TrackPoint {
                    edge: id,
                    at,
                    position: on,
                    height: segment.height_at(at),
                    heading: segment.heading_at(at),
                    distance,
                });
            }
        }
        best
    }

    /// Finds where an attachment is, with the point part-way along an edge that is
    /// within `min_split` of an end taken as the node there.
    fn resolve(&self, attach: Attach, arriving: bool) -> Option<Resolved> {
        let rules = &self.rules;
        match attach {
            Attach::Node(anchor) => {
                let node = self.track.node(anchor.node)?;
                let out = node.heading_out(anchor.side);
                Some(Resolved {
                    attach,
                    pose: Pose {
                        position: node.position,
                        height: node.height,
                        heading: if arriving { out + PI } else { out },
                    },
                    on_side: node.edges(anchor.side).len(),
                    lone: node.edge_count() == 0,
                    near: self.edges_near_node(anchor.node),
                })
            }
            Attach::Along { edge: id, at, toward } => {
                let edge = self.track.edge(id)?;
                let length = edge.segment.length;
                if !(0.0..=length).contains(&at) {
                    return None;
                }
                let heading = edge.segment.heading_at(at) + if toward == End::A { PI } else { 0.0 };
                let end = if at < rules.min_split && at <= length - at {
                    Some(edge.a)
                } else if at > length - rules.min_split {
                    Some(edge.b)
                } else {
                    None
                };
                if let Some(node_id) = end {
                    let node = self.track.node(node_id)?;
                    let side = node.side_leaving(if arriving { heading + PI } else { heading });
                    return self.resolve(Attach::Node(Anchor { node: node_id, side }), arriving);
                }
                let mut near = vec![id];
                for n in [edge.a, edge.b] {
                    for e in self.edges_near_node(n) {
                        if !near.contains(&e) {
                            near.push(e);
                        }
                    }
                }
                Some(Resolved {
                    attach,
                    pose: Pose {
                        position: edge.segment.point(at),
                        height: edge.segment.height_at(at),
                        heading,
                    },
                    on_side: 1,
                    lone: false,
                    near,
                })
            }
        }
    }

    /// The edges at a node and at the nodes next to it: the track new track may touch
    /// while it draws clear of a turnout there.
    fn edges_near_node(&self, id: NodeId) -> Vec<EdgeId> {
        let mut found: Vec<EdgeId> = Vec::new();
        let Some(node) = self.track.node(id) else {
            return found;
        };
        for &e in node.forward.iter().chain(&node.back) {
            if !found.contains(&e) {
                found.push(e);
            }
            let Some(edge) = self.track.edge(e) else { continue };
            for n in [edge.a, edge.b] {
                let Some(next) = self.track.node(n) else { continue };
                for &f in next.forward.iter().chain(&next.back) {
                    if !found.contains(&f) {
                        found.push(f);
                    }
                }
            }
        }
        found
    }

    /// Built track that new work must not disturb, other than `except`.
    fn formation_to_keep(&self, except: Option<EdgeId>) -> Vec<Existing> {
        self.track
            .edges()
            .filter(|(id, _)| Some(*id) != except)
            .filter_map(|(_, edge)| Some(Existing::new(edge.segment, edge.built()?, &self.rules.formation)))
            .collect()
    }

    /// Checks and prices pieces of new track from `start`, ending on existing track at
    /// `end` or in open ground.
    fn assess(&self, start: Resolved, end: Option<Resolved>, segments: Vec<Segment>) -> Proposal {
        let rules = &self.rules;
        let mut problems = Vec::new();
        let mut note = |problem: Problem| {
            if !problems.contains(&problem) {
                problems.push(problem);
            }
        };
        let total: f64 = segments.iter().map(|s| s.length).sum();
        if total < rules.min_length {
            note(Problem::TooShort);
        }
        for segment in &segments {
            if segment.length > rules.max_length {
                note(Problem::TooLong);
            }
            if let Some(radius) = segment.radius().filter(|r| *r < rules.min_radius) {
                note(Problem::TooSharp { radius });
            }
            if segment.sweep() > rules.max_sweep {
                note(Problem::TurnsBack);
            }
            if segment.grade().abs() > rules.max_grade + 1e-6 {
                note(Problem::TooSteep { grade: segment.grade() });
            }
            if segment.end().abs().max_element() > WORLD_HALF - 100.0 {
                note(Problem::OffTheMap);
            }
        }
        if start.on_side >= rules.edges_per_side
            || end.as_ref().is_some_and(|e| e.on_side >= rules.edges_per_side)
        {
            note(Problem::SideFull);
        }
        if self.turnout_on_structure(&start) || end.as_ref().is_some_and(|e| self.turnout_on_structure(e)) {
            note(Problem::OnStructure);
        }
        // A hopeless curve is not worth measuring, and could be enormous.
        let measurable = total <= rules.max_length * 1.5;
        if measurable && let Some(problem) = self.fouling(&segments, &start.near, end.as_ref().map(|e| e.near.as_slice())) {
            note(problem);
        }
        let keep = if measurable { self.formation_to_keep(None) } else { Vec::new() };
        let mut pieces = Vec::with_capacity(segments.len());
        let mut whole = Survey::default();
        let last = segments.len() - 1;
        for (i, segment) in segments.iter().enumerate() {
            let structures = if measurable {
                structure::plan(&self.terrain, segment, rules)
            } else {
                Vec::new()
            };
            let survey = if measurable {
                let caps = Caps {
                    start: i == 0 && start.lone && !self.reached(start.attach),
                    end: i == last && end.is_none(),
                };
                earthworks::survey_around(&self.terrain, segment, &rules.formation, caps, 2, &keep, &structures)
            } else {
                Survey::default()
            };
            whole.volumes.add(survey.volumes);
            whole.max_cut = whole.max_cut.max(survey.max_cut);
            whole.max_fill = whole.max_fill.max(survey.max_fill);
            if measurable && self.crosses_water(segment, &structures) {
                note(Problem::UnderWater);
            }
            pieces.push(Piece { segment: *segment, survey, structures });
        }
        if whole.max_cut > rules.max_cut {
            note(Problem::CutTooDeep { depth: whole.max_cut });
        }
        if whole.max_fill > rules.max_fill {
            note(Problem::FillTooHigh { height: whole.max_fill });
        }
        for problem in self.structure_limits(&start, end.as_ref(), &pieces) {
            note(problem);
        }
        let mut quotes = Vec::new();
        let mut materials = rules.track_materials().scaled(total);
        let (mut structure_dollars, mut structure_hours) = (0.0, 0.0);
        for (i, piece) in pieces.iter().enumerate() {
            for st in &piece.structures {
                let rates = rules.structure_rates(st);
                let length = st.length();
                structure_dollars += rates.dollars * length;
                structure_hours += rates.hours * length;
                materials.timber += rates.timber * length;
                quotes.push(Quote {
                    piece: i,
                    structure: *st,
                    cost: Money::dollars(rates.dollars * length),
                    crew_days: rates.hours * length / 24.0,
                    timber: rates.timber * length,
                    bore: rates.bore * length,
                });
            }
        }
        let turnouts = u32::from(start.on_side > 0) + u32::from(end.as_ref().is_some_and(|e| e.on_side > 0));
        let earth = whole.volumes.total();
        Proposal {
            cost: Money::dollars(
                earth * rules.earth_cost
                    + total * rules.track_cost_here()
                    + f64::from(turnouts) * rules.turnout_cost
                    + structure_dollars,
            ),
            crew_days: (earth / rules.earth_per_hour
                + total / rules.track_per_hour
                + f64::from(turnouts) * rules.turnout_hours
                + structure_hours)
                / 24.0,
            segment: segments[0],
            survey: whole,
            problems,
            from: start.attach,
            to: end.map(|e| e.attach),
            pieces,
            turnouts,
            structures: quotes,
            materials,
        }
    }

    /// Whether new track leaving or arriving at an attachment would need a turnout on a
    /// trestle or in a tunnel, or within [`Rules::min_split`] of one.
    fn turnout_on_structure(&self, at: &Resolved) -> bool {
        let margin = self.rules.min_split;
        match at.attach {
            Attach::Along { edge, at: s, .. } => self
                .track
                .edge(edge)
                .is_some_and(|e| structure::near(&e.structures, s, margin)),
            Attach::Node(anchor) => {
                at.on_side > 0
                    && self.track.node(anchor.node).is_some_and(|node| {
                        node.forward.iter().chain(&node.back).any(|&id| {
                            self.track.edge(id).is_some_and(|e| {
                                let s = if e.a == anchor.node { 0.0 } else { e.segment.length };
                                structure::near(&e.structures, s, margin)
                            })
                        })
                    })
            }
        }
    }

    /// How far a structure of `kind` runs on from a node along existing track, not
    /// counting edge `except`: the longest such run through structures that fill whole
    /// edges.
    fn carried_on(&self, node: NodeId, kind: StructureKind, except: Option<EdgeId>, depth: u32) -> f64 {
        let Some(n) = self.track.node(node) else { return 0.0 };
        let mut longest: f64 = 0.0;
        for &id in n.forward.iter().chain(&n.back) {
            if Some(id) == except {
                continue;
            }
            let Some(edge) = self.track.edge(id) else { continue };
            let end = if edge.a == node { End::A } else { End::B };
            let Some(st) = edge.structure_at_end(end, kind) else { continue };
            let mut length = st.length();
            let whole = st.from <= 1e-6 && st.to >= edge.segment.length - 1e-6;
            if whole && depth < 64 {
                let other = if end == End::A { edge.b } else { edge.a };
                length += self.carried_on(other, kind, Some(id), depth + 1);
            }
            longest = longest.max(length);
        }
        longest
    }

    /// What is wrong with the bridges and tunnels in a proposal: each one measured whole,
    /// across the pieces it runs through and on into track already there.
    fn structure_limits(&self, start: &Resolved, end: Option<&Resolved>, pieces: &[Piece]) -> Vec<Problem> {
        let rules = &self.rules;
        // Kind, start, end and height, in metres along the whole proposal.
        let mut runs: Vec<(StructureKind, f64, f64, f32)> = Vec::new();
        let mut offset = 0.0;
        for piece in pieces {
            for st in &piece.structures {
                let (from, to) = (offset + st.from, offset + st.to);
                match runs.last_mut() {
                    Some(last) if last.0 == st.kind && (from - last.2).abs() < 1e-6 => {
                        last.2 = to;
                        last.3 = last.3.max(st.height);
                    }
                    _ => runs.push((st.kind, from, to, st.height)),
                }
            }
            offset += piece.segment.length;
        }
        let total = offset;
        let mut lengths: Vec<f64> = runs.iter().map(|r| r.2 - r.1).collect();
        if let (Some(first), Attach::Node(anchor)) = (runs.first(), start.attach)
            && first.1 <= 1e-6
        {
            lengths[0] += self.carried_on(anchor.node, first.0, None, 0);
        }
        if let (Some(last), Some(Attach::Node(anchor))) = (runs.last(), end.map(|e| e.attach))
            && last.2 >= total - 1e-6
        {
            let i = lengths.len() - 1;
            lengths[i] += self.carried_on(anchor.node, last.0, None, 0);
        }
        let mut problems = Vec::new();
        for (run, length) in runs.iter().zip(lengths) {
            match run.0 {
                StructureKind::Trestle => {
                    if run.3 > rules.max_trestle_height {
                        problems.push(Problem::TrestleTooHigh { height: run.3 });
                    }
                    if length > rules.max_trestle_length {
                        problems.push(Problem::TrestleTooLong { length });
                    }
                }
                StructureKind::Tunnel => {
                    if length > rules.max_tunnel_length {
                        problems.push(Problem::TunnelTooLong { length });
                    }
                }
            }
        }
        problems
    }

    fn reached(&self, attach: Attach) -> bool {
        match attach {
            Attach::Node(anchor) => self.track.is_reached(anchor.node),
            Attach::Along { .. } => true,
        }
    }

    /// Whether new track would foul existing track. Near where it leaves, it may touch
    /// the track there (`start`) until it draws clear, which it must do within the
    /// turnout length; likewise near where it joins (`end`). Anywhere else, coming within
    /// the clearance of any track is a crossing.
    fn fouling(&self, segments: &[Segment], start: &[EdgeId], end: Option<&[EdgeId]>) -> Option<Problem> {
        let rules = &self.rules;
        let clearance = rules.clearance;
        let total: f64 = segments.iter().map(|s| s.length).sum();
        if total <= 0.0 {
            return None;
        }
        // Samples a metre apart can miss no crossing: any track crossing the new line
        // passes within half a metre of one of them.
        let count = (total / 1.0).ceil().max(1.0) as usize;
        let mut samples = Vec::with_capacity(count + 1);
        let (mut low, mut high) = (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY));
        let mut piece = 0;
        let mut before = 0.0;
        for i in 0..=count {
            let d = total * i as f64 / count as f64;
            while piece + 1 < segments.len() && d > before + segments[piece].length {
                before += segments[piece].length;
                piece += 1;
            }
            let p = segments[piece].point((d - before).min(segments[piece].length));
            low = low.min(p);
            high = high.max(p);
            samples.push((d, p));
        }
        let margin = DVec2::splat(clearance + 1.0);
        let candidates: Vec<(EdgeId, Existing)> = self
            .track
            .edges()
            .map(|(id, e)| (id, Existing::new(e.segment, (0.0, e.segment.length), &self.rules.formation)))
            .filter(|(_, e)| {
                let (min, max) = e.bounds();
                min.x <= high.x + margin.x && max.x >= low.x - margin.x && min.y <= high.y + margin.y && max.y >= low.y - margin.y
            })
            .collect();
        // For each sample: near the start's track, near the end's, near any other.
        let flags: Vec<(bool, bool, bool)> = samples
            .iter()
            .map(|&(_, p)| {
                let mut flags = (false, false, false);
                for (id, e) in &candidates {
                    let (min, max) = e.bounds();
                    if p.x < min.x - margin.x || p.y < min.y - margin.y || p.x > max.x + margin.x || p.y > max.y + margin.y {
                        continue;
                    }
                    let (s, _) = e.segment.project(p);
                    if (e.segment.point(s) - p).length() >= clearance {
                        continue;
                    }
                    let in_start = start.contains(id);
                    let in_end = end.is_some_and(|end| end.contains(id));
                    flags.0 |= in_start;
                    flags.1 |= in_end;
                    flags.2 |= !in_start && !in_end;
                }
                flags
            })
            .collect();
        let clear_of_start = samples
            .iter()
            .zip(&flags)
            .find(|(_, f)| !f.0)
            .map_or(f64::INFINITY, |((d, _), _)| *d);
        let clear_of_end = match end {
            None => f64::INFINITY,
            Some(_) => samples
                .iter()
                .zip(&flags)
                .rev()
                .find(|(_, f)| !f.1)
                .map_or(f64::NEG_INFINITY, |((d, _), _)| *d),
        };
        if clear_of_start > rules.turnout_length
            || (end.is_some() && total - clear_of_end > rules.turnout_length)
            || clear_of_start > clear_of_end
        {
            return Some(Problem::NoSeparation);
        }
        for (&(d, _), f) in samples.iter().zip(&flags) {
            let by_start = d < clear_of_start;
            let by_end = end.is_some() && d > clear_of_end;
            if f.2 || (f.0 && !by_start && !by_end) || (f.1 && !by_end && !by_start) {
                return Some(Problem::Crosses);
            }
        }
        None
    }

    /// Whether a segment would cross water anywhere but on a trestle, or on a trestle
    /// too near the water.
    fn crosses_water(&self, segment: &Segment, structures: &[Structure]) -> bool {
        let steps = (segment.length / 10.0).ceil().max(1.0) as usize;
        (0..=steps).any(|i| {
            let s = segment.length * i as f64 / steps as f64;
            let p = segment.point(s);
            if self.terrain.height_at(p.x, p.y) >= SEA_LEVEL {
                return false;
            }
            let bridged = structures
                .iter()
                .any(|st| st.kind == StructureKind::Trestle && s >= st.from - 1e-6 && s <= st.to + 1e-6);
            !bridged || segment.height_at(s) < SEA_LEVEL + self.rules.freeboard
        })
    }

    /// Orders a surveyed segment built. Returns the new edge and the free end at its far
    /// side, or None if the proposal has problems, was not made from this anchor, or the
    /// track has changed since. For a proposal that joins existing track, returns the last
    /// new edge and the side of the node it joins that trains run on to.
    pub fn commit(&mut self, anchor: Anchor, proposal: &Proposal) -> Option<(EdgeId, Anchor)> {
        if proposal.from != Attach::Node(anchor) {
            return None;
        }
        let built = self.commit_proposal(proposal)?;
        let last = *built.edges.last()?;
        let end = match built.end {
            Some(end) => end,
            None => {
                let edge = self.track.edge(last)?;
                let node = self.track.node(edge.b)?;
                let side = node.side_leaving(edge.segment.heading_at(edge.segment.length));
                Anchor { node: edge.b, side }
            }
        };
        Some((last, end))
    }

    /// Orders any proposal built: splitting the edges it leaves from or joins part-way
    /// along, and adding an edge for each piece. None, changing nothing, if it has
    /// problems or the track it attaches to has changed since it was surveyed.
    pub fn commit_proposal(&mut self, proposal: &Proposal) -> Option<Built> {
        if !proposal.problems.is_empty() || proposal.pieces.is_empty() {
            return None;
        }
        let rules = &self.rules;
        let first = proposal.pieces.first()?.segment;
        let last = proposal.pieces.last()?.segment;
        let same = |pose: Pose, at: DVec2, height: f32, heading: f64| {
            (pose.position - at).length() < 1e-3
                && (pose.height - height).abs() < 1e-3
                && alignment::turn(pose.heading, heading).abs() < 1e-6
        };
        let start = self.resolve(proposal.from, false)?;
        if !same(start.pose, first.start, first.h0, first.heading) || start.on_side >= rules.edges_per_side {
            return None;
        }
        let mut end_turnout = false;
        if let Some(to) = proposal.to {
            let end = self.resolve(to, true)?;
            if !same(end.pose, last.end(), last.h1, last.heading_at(last.length))
                || end.on_side >= rules.edges_per_side
            {
                return None;
            }
            end_turnout = end.on_side > 0;
            if let (Attach::Along { edge: a, at: x, .. }, Attach::Along { edge: b, at: y, .. }) = (start.attach, end.attach)
                && a == b
                && (x - y).abs() < rules.min_split
            {
                return None;
            }
        }

        let start_heading = start.pose.heading;
        let (from_node, from_side, split) = self.settle(start.attach, start_heading, false)?;
        let to = match proposal.to {
            None => None,
            Some(to) => {
                let end = self.resolve(to, true)?;
                // The start's split may have moved the edge the end lies on.
                let attach = match (end.attach, split) {
                    (Attach::Along { edge, at, toward }, Some((split_edge, split_at, second)))
                        if edge == split_edge && at > split_at =>
                    {
                        Attach::Along { edge: second, at: at - split_at, toward }
                    }
                    (attach, _) => attach,
                };
                let end = self.resolve(attach, true)?;
                let (node, side, _) = self.settle(end.attach, end.pose.heading, true)?;
                Some((node, side))
            }
        };

        let count = proposal.pieces.len();
        let mut edges = Vec::with_capacity(count);
        let (mut node, mut side) = (from_node, from_side);
        let mut end = None;
        for (i, piece) in proposal.pieces.iter().enumerate() {
            let turnouts = u32::from(i == 0 && start.on_side > 0) + u32::from(i + 1 == count && end_turnout);
            let edge = match (i + 1 == count, to) {
                (true, Some((to, to_side))) => self.track.connect(
                    node,
                    side,
                    to,
                    to_side,
                    piece.segment,
                    piece.survey,
                    EdgeState::Planned,
                )?,
                _ => {
                    let (edge, far) =
                        self.track.extend(node, side, piece.segment, piece.survey, EdgeState::Planned)?;
                    (node, side) = (far, Side::Forward);
                    end = Some(Anchor { node: far, side: Side::Forward });
                    edge
                }
            };
            if let Some(e) = self.track.edge_mut(edge) {
                e.structures = piece.structures.clone();
            }
            self.jobs.push(Job::new(edge, turnouts));
            edges.push(edge);
        }
        Some(Built {
            edges,
            end: if to.is_some() { None } else { end },
        })
    }

    /// Turns a resolved attachment into a node and side to attach new track to,
    /// splitting the edge if it is part-way along one. Returns the split made, if any,
    /// as (edge, where, new second part).
    fn settle(&mut self, attach: Attach, heading: f64, arriving: bool) -> Option<(NodeId, Side, Option<(EdgeId, f64, EdgeId)>)> {
        match attach {
            Attach::Node(anchor) => Some((anchor.node, anchor.side, None)),
            Attach::Along { edge, at, .. } => {
                let split = self.split_edge(edge, at)?;
                let node = self.track.node(split.2)?;
                let side = node.side_leaving(if arriving { heading + PI } else { heading });
                Some((split.2, side, Some((edge, at, split.1))))
            }
        }
    }

    /// Splits an edge in two at a new node `at` metres from its A end, as a turnout
    /// part-way along it needs. Nothing moves on the ground. The edge keeps its id and
    /// the part from its A end; returns `(edge, second part, new node)`. Planned, open
    /// and part-built edges may all be split: a crew at work carries on with whichever
    /// part holds its railhead, ground it has finished opens, and the rest is ordered
    /// as its own job right after, with any supplies the crew's part will not need.
    /// Bridges and tunnels go with the part they are on. Reported as [`Event::Split`].
    /// None if the edge does not exist, either part would be shorter than
    /// [`Rules::min_split`], or the split would fall on a bridge or in a tunnel or within
    /// [`Rules::min_split`] of one.
    pub fn split_edge(&mut self, edge: EdgeId, at: f64) -> Option<(EdgeId, EdgeId, NodeId)> {
        let old = self.track.edge(edge)?;
        let length = old.segment.length;
        if !(at >= self.rules.min_split && at <= length - self.rules.min_split)
            || structure::near(&old.structures, at, self.rules.min_split)
        {
            return None;
        }
        let old_state = old.state;
        let (second, node) = self.track.split(edge, at)?;
        self.events.push(Event::Split { edge, at, first: edge, second, node });
        if let Some(index) = self.jobs.iter().position(|j| j.edge == edge) {
            let state = |id: EdgeId| self.track.edge(id).map(|e| e.state);
            let (first_state, second_state) = (state(edge)?, state(second)?);
            let (working, other) = if matches!(second_state, EdgeState::Building { .. }) {
                (second, edge)
            } else {
                (edge, second)
            };
            self.jobs[index].edge = working;
            // Ground graded ahead of the railhead is counted from the crew's end.
            if let (EdgeState::Building { progress: before, .. }, Some(part)) = (old_state, self.track.edge(working)) {
                let now = match part.state {
                    EdgeState::Building { progress, .. } => progress,
                    _ => 0.0,
                };
                let job = &mut self.jobs[index];
                job.graded = (job.graded - (before - now)).clamp(now, part.segment.length);
            }
            // The crew's part keeps what it will use; the rest goes to the other part.
            let need = self.needed_for(&self.jobs[index]);
            let stock = self.jobs[index].stock;
            let mut keep = Materials::default();
            for m in Material::ALL {
                *keep.get_mut(m) = stock.get(m).min(need.get(m));
            }
            let mut spare = stock;
            spare.take(keep);
            self.jobs[index].stock = keep;
            let other_state = if other == edge { first_state } else { second_state };
            match other_state {
                EdgeState::Open => {
                    self.events.push(Event::Opened(other));
                    if !spare.is_empty() {
                        self.surplus.push((node, spare));
                    }
                }
                _ => {
                    let mut job = Job::new(other, 0);
                    job.stock = spare;
                    self.jobs.insert(index + 1, job);
                }
            }
        }
        Some((edge, second, node))
    }

    /// Withdraws the most recently ordered edge, if no ground has been broken on it. Any
    /// supplies delivered to it are left at the node it would have started from.
    pub fn cancel_last(&mut self) -> Option<EdgeId> {
        let job = self.jobs.last()?;
        if job.has_crew {
            return None;
        }
        let edge = job.edge;
        let (stock, start) = (job.stock, self.track.edge(edge)?.a);
        if !self.track.remove_planned(edge) {
            return None;
        }
        self.jobs.pop();
        if !stock.is_empty() {
            self.surplus.push((start, stock));
        }
        Some(edge)
    }

    /// Hauls spoil on hand to a point and tips it there. Returns the volume placed.
    pub fn tip_spoil(&mut self, at: DVec2) -> f64 {
        let volume = self.company.spoil.min(self.rules.tip_load);
        if volume < 1.0 || self.terrain.height_at(at.x, at.y) < SEA_LEVEL {
            return 0.0;
        }
        let placed = earthworks::tip(&mut self.terrain, at, volume, self.rules.tip_run);
        self.company.spoil = (self.company.spoil - placed).max(0.0);
        self.company.tipped += placed;
        self.company.funds -= Money::dollars(placed * self.rules.tip_cost);
        placed
    }

    pub fn crews_working(&self) -> u32 {
        self.jobs.iter().filter(|j| j.has_crew).count() as u32
    }

    /// Delivers supplies to the job building `edge`, as a works train unloading at its
    /// railhead would. Takes no more than the rest of the job will use beyond what is
    /// already there, and returns how much it took; the rest stays with whoever brought
    /// it. Nothing is taken if no job is building that edge.
    pub fn deliver(&mut self, edge: EdgeId, material: Material, quantity: f64) -> f64 {
        let Some(index) = self.jobs.iter().position(|j| j.edge == edge) else {
            return 0.0;
        };
        let need = self.needed_for(&self.jobs[index]).get(material);
        let held = self.jobs[index].stock.get(material);
        let taken = quantity.min(need - held).max(0.0);
        *self.jobs[index].stock.get_mut(material) += taken;
        taken
    }

    /// Every job, with the supplies it holds and the supplies the rest of it will use.
    pub fn railheads(&self) -> Vec<Railhead> {
        self.jobs
            .iter()
            .filter_map(|job| {
                let edge = self.track.edge(job.edge)?;
                let node = match edge.state {
                    EdgeState::Building { from, .. } => Some(edge.node(from)),
                    _ => self.track.reached_end(job.edge).map(|end| edge.node(end)),
                };
                Some(Railhead {
                    edge: job.edge,
                    status: job.status,
                    node,
                    held: job.stock,
                    needed: self.needed_for(job),
                })
            })
            .collect()
    }

    /// The supplies the rest of the job on `edge` will use, held or not. None if no job
    /// is building it.
    pub fn materials_needed(&self, edge: EdgeId) -> Option<Materials> {
        self.jobs.iter().find(|j| j.edge == edge).map(|job| self.needed_for(job))
    }

    /// Takes away the supplies left lying at nodes; see [`World::surplus`].
    pub fn take_surplus(&mut self) -> Vec<(NodeId, Materials)> {
        std::mem::take(&mut self.surplus)
    }

    /// What laying the rest of a job's track will use.
    fn needed_for(&self, job: &Job) -> Materials {
        let Some(edge) = self.track.edge(job.edge) else {
            return Materials::default();
        };
        let length = edge.segment.length;
        let stretch = match edge.state {
            EdgeState::Planned => (0.0, length),
            EdgeState::Building { from, progress } => along(from, length, progress, length),
            EdgeState::Open => return Materials::default(),
        };
        laying(&self.rules, &edge.structures, stretch).0
    }

    /// The trestle bents on an edge, for drawing, spaced about [`Rules::bent_spacing`]
    /// apart between the ends of each trestle. Where a trestle reaches an end of the
    /// edge, at a node in mid-air, there is a bent at the node too: exactly one, drawn
    /// with whichever edge there has the lowest id, however the edges meet. The ground is
    /// read as it is now.
    pub fn bents(&self, id: EdgeId) -> Vec<Bent> {
        let Some(edge) = self.track.edge(id) else {
            return Vec::new();
        };
        let segment = &edge.segment;
        let length = segment.length;
        let spacing = self.rules.bent_spacing.max(1.0);
        let mut bents = Vec::new();
        for st in edge.structures.iter().filter(|st| st.kind == StructureKind::Trestle) {
            let spans = (st.length() / spacing).round().max(1.0) as usize;
            let at_node = |end: End, s: f64| {
                let reaches = match end {
                    End::A => s <= 1e-6,
                    End::B => s >= length - 1e-6,
                };
                reaches && self.first_trestle_at(edge.node(end)) == Some(id)
            };
            let first = if at_node(End::A, st.from) { 0 } else { 1 };
            let last = if at_node(End::B, st.to) { spans } else { spans - 1 };
            for k in first..=last {
                let at = st.from + st.length() * k as f64 / spans as f64;
                let position = segment.point(at);
                bents.push(Bent {
                    at,
                    position,
                    heading: segment.heading_at(at),
                    deck: segment.height_at(at),
                    ground: self.terrain.height_at(position.x, position.y),
                });
            }
        }
        bents
    }

    /// Of the edges at a node whose trestles reach it, the one with the lowest id.
    fn first_trestle_at(&self, node: NodeId) -> Option<EdgeId> {
        let n = self.track.node(node)?;
        n.forward
            .iter()
            .chain(&n.back)
            .copied()
            .filter(|&id| {
                self.track.edge(id).is_some_and(|e| {
                    [End::A, End::B]
                        .into_iter()
                        .any(|end| e.node(end) == node && e.structure_at_end(end, StructureKind::Trestle).is_some())
                })
            })
            .min_by_key(|id| id.0)
    }

    /// The tunnel portals on an edge, for drawing: one at each end of each tunnel, unless
    /// the tunnel carries straight on into the next edge there.
    pub fn portals(&self, id: EdgeId) -> Vec<Portal> {
        let Some(edge) = self.track.edge(id) else {
            return Vec::new();
        };
        let segment = &edge.segment;
        let length = segment.length;
        let mut portals = Vec::new();
        for st in edge.structures.iter().filter(|st| st.kind == StructureKind::Tunnel) {
            for (at, end, outward) in [(st.from, End::A, PI), (st.to, End::B, 0.0)] {
                let at_end = match end {
                    End::A => at <= 1e-6,
                    End::B => at >= length - 1e-6,
                };
                if at_end && self.carried_on(edge.node(end), StructureKind::Tunnel, Some(id), 64) > 0.0 {
                    continue;
                }
                portals.push(Portal {
                    at,
                    position: segment.point(at),
                    facing: segment.heading_at(at) + outward,
                    height: segment.height_at(at),
                });
            }
        }
        portals
    }

    /// Runs the world forward to `until`, an hour at a time.
    pub fn advance(&mut self, until: GameTime) {
        while self.now + Span::HOUR <= until {
            self.now += Span::HOUR;
            self.hour();
        }
    }

    fn hour(&mut self) {
        // Free crews go to the oldest orders that finished track now reaches.
        let mut free = self.company.crews.saturating_sub(self.crews_working());
        for job in &mut self.jobs {
            if job.has_crew {
                continue;
            }
            let Some(from) = self.track.reached_end(job.edge) else {
                job.status = JobStatus::NoAccess;
                continue;
            };
            if free == 0 {
                job.status = JobStatus::NoCrew;
                continue;
            }
            free -= 1;
            job.has_crew = true;
            job.status = JobStatus::Working;
            job.graded = 0.0;
            // Switches and crossings are laid first, and paid for when the crew arrives.
            let turnouts = f64::from(std::mem::take(&mut job.turnouts));
            job.owed_hours += turnouts * self.rules.turnout_hours;
            self.company.funds -= Money::dollars(turnouts * self.rules.turnout_cost);
            if let Some(edge) = self.track.edge_mut(job.edge) {
                edge.state = EdgeState::Building {
                    from,
                    progress: 0.0,
                };
            }
            self.events.push(Event::Started(job.edge));
        }

        for index in 0..self.jobs.len() {
            if self.jobs[index].has_crew {
                self.work(index);
            }
        }
        self.pass_on_leftovers();
        let track = &self.track;
        self.jobs
            .retain(|job| !track.edge(job.edge).is_some_and(|e| e.is_open()));
    }

    /// Supplies left over at a finished job go to another job at either end of its edge,
    /// or are left lying at its B end.
    fn pass_on_leftovers(&mut self) {
        for index in 0..self.jobs.len() {
            let Some(edge) = self.track.edge(self.jobs[index].edge) else { continue };
            if !edge.is_open() || self.jobs[index].stock.is_empty() {
                continue;
            }
            let (a, b) = (edge.a, edge.b);
            let stock = std::mem::take(&mut self.jobs[index].stock);
            let next = self.jobs.iter().position(|job| {
                self.track
                    .edge(job.edge)
                    .is_some_and(|e| !e.is_open() && [e.a, e.b].iter().any(|n| *n == a || *n == b))
            });
            match next {
                Some(other) => self.jobs[other].stock.add(stock),
                None => self.surplus.push((b, stock)),
            }
        }
    }

    /// Records whether a job's railhead is waiting for supplies, reporting a change.
    fn note_supply(&mut self, index: usize, short: Option<Material>) {
        let job = &mut self.jobs[index];
        match short {
            Some(wants) => {
                job.status = JobStatus::NoMaterials(wants);
                if !job.stalled {
                    job.stalled = true;
                    self.events.push(Event::Stalled { edge: job.edge, wants });
                }
            }
            None => {
                job.status = JobStatus::Working;
                if job.stalled {
                    job.stalled = false;
                    self.events.push(Event::Resumed(job.edge));
                }
            }
        }
    }

    /// One crew's hour on one job. Each step grades a stride of ground and lays track
    /// over it, boring any tunnel and raising any trestle on the way. If the supplies for
    /// the track are not at the job, the crew grades on ahead and the railhead waits.
    fn work(&mut self, index: usize) {
        let id = self.jobs[index].edge;
        let mut hours = 1.0;
        let owed = self.jobs[index].owed_hours.min(hours);
        self.jobs[index].owed_hours -= owed;
        hours -= owed;

        while hours > 0.0 {
            let Some(edge) = self.track.edge(id) else {
                return;
            };
            let EdgeState::Building { from, progress } = edge.state else {
                return;
            };
            let segment = edge.segment;
            let length = segment.length;
            let structures = edge.structures.clone();
            let (node_a, node_b) = (edge.a, edge.b);
            if self.company.spoil > self.rules.spoil_limit {
                self.jobs[index].status = JobStatus::SpoilFull;
                return;
            }
            if self.company.funds <= Money::ZERO {
                self.jobs[index].status = JobStatus::NoFunds;
                return;
            }

            // Laid as far as `progress`, graded as far as `graded`, both from the end the
            // crew set out from.
            let graded = self.jobs[index].graded.clamp(progress, length);
            let ahead = graded > progress;
            let lay_to = (progress + self.rules.stride).min(if ahead { graded } else { length });
            let (needs, lay_dollars, lay_hours) =
                laying(&self.rules, &structures, along(from, length, progress, lay_to));
            let short = if self.rules.supply_materials {
                needs.first_short(&self.jobs[index].stock)
            } else {
                None
            };
            self.note_supply(index, short);
            let grade_to = match short {
                None if ahead => graded,
                None => lay_to,
                Some(_) => (graded + self.rules.stride).min(length),
            };
            if short.is_some() && grade_to <= graded {
                // Everything is graded; the crew waits for supplies.
                return;
            }

            let mut dollars = 0.0;
            let mut took = 0.0;
            if grade_to > graded {
                let (built, window) = (along(from, length, 0.0, grade_to), along(from, length, graded, grade_to));
                // The end the crew set out from joins finished track; the far end is open
                // ground until something is built beyond it.
                let caps = Caps {
                    start: from == End::B && !self.track.is_reached(node_a),
                    end: from == End::A && !self.track.is_reached(node_b),
                };
                let keep = self.formation_to_keep(Some(id));
                let moved = earthworks::grade_around(
                    &mut self.terrain,
                    &segment,
                    &self.rules.formation,
                    built,
                    window,
                    caps,
                    &keep,
                    &structures,
                );
                let (bore, bore_dollars, bore_hours) = boring(&self.rules, &structures, window);

                let company = &mut self.company;
                company.cut += moved.cut;
                company.fill += moved.fill;
                company.spoil += moved.cut;
                let from_spoil = moved.fill.min(company.spoil);
                company.spoil -= from_spoil;
                let borrowed = moved.fill - from_spoil;
                company.borrowed += borrowed;
                company.spoil += bore;
                company.bored += bore;
                dollars = moved.total() * self.rules.earth_cost + borrowed * self.rules.borrow_cost + bore_dollars;
                took = moved.total() / self.rules.earth_per_hour + bore_hours;

                let edge = self.track.edge_mut(id).expect("the edge was just read");
                edge.moved.add(moved);
                edge.bored += bore;
                self.jobs[index].graded = grade_to;
            }

            let mut opened = false;
            if short.is_none() {
                let step = lay_to - progress;
                dollars += step * self.rules.track_cost_here() + lay_dollars;
                took += step / self.rules.track_per_hour + lay_hours;
                let job = &mut self.jobs[index];
                if self.rules.supply_materials {
                    job.stock.take(needs);
                }
                job.used.add(needs);
                self.company.used.add(needs);
                let edge = self.track.edge_mut(id).expect("the edge was just read");
                if lay_to >= length {
                    edge.state = EdgeState::Open;
                    self.events.push(Event::Opened(id));
                    opened = true;
                } else {
                    edge.state = EdgeState::Building {
                        from,
                        progress: lay_to,
                    };
                }
            }
            self.company.funds -= Money::dollars(dollars);

            if took > hours {
                self.jobs[index].owed_hours += took - hours;
            }
            hours -= took;
            if opened {
                return;
            }
        }
    }
}

/// A stretch measured from the end a crew works from, as distances from the edge's A end.
fn along(from: End, length: f64, near: f64, far: f64) -> (f64, f64) {
    match from {
        End::A => (near, far),
        End::B => (length - far, length - near),
    }
}

/// What laying track over a stretch of an edge takes, the stretch given from its A end:
/// the supplies, and the dollars and crew hours for raising any trestle on it.
fn laying(rules: &Rules, structures: &[Structure], (a, b): (f64, f64)) -> (Materials, f64, f64) {
    let mut materials = rules.track_materials().scaled(b - a);
    let (mut dollars, mut hours) = (0.0, 0.0);
    for st in structures.iter().filter(|st| st.kind == StructureKind::Trestle) {
        let length = st.overlap(a, b);
        if length > 0.0 {
            let rates = rules.structure_rates(st);
            materials.timber += rates.timber * length;
            dollars += rates.dollars * length;
            hours += rates.hours * length;
        }
    }
    (materials, dollars, hours)
}

/// What boring the tunnels in a stretch of an edge takes: the spoil, dollars and hours.
fn boring(rules: &Rules, structures: &[Structure], (a, b): (f64, f64)) -> (f64, f64, f64) {
    let (mut bore, mut dollars, mut hours) = (0.0, 0.0, 0.0);
    for st in structures.iter().filter(|st| st.kind == StructureKind::Tunnel) {
        let length = st.overlap(a, b);
        if length > 0.0 {
            let rates = rules.structure_rates(st);
            bore += rates.bore * length;
            dollars += rates.dollars * length;
            hours += rates.hours * length;
        }
    }
    (bore, dollars, hours)
}

/// Looks for somewhere level, not far from the middle of the map and comfortably above
/// the sea, and the direction in which the ground there is flattest.
fn find_site(terrain: &Terrain) -> (DVec2, f64) {
    let mut best = (f32::INFINITY, DVec2::ZERO);
    let spacing = 400.0;
    for gz in -15..=15 {
        for gx in -15..=15 {
            let at = DVec2::new(f64::from(gx) * spacing, f64::from(gz) * spacing);
            let here = terrain.height_at(at.x, at.y);
            if !(8.0..=220.0).contains(&here) {
                continue;
            }
            let mut rough = 0.0f32;
            for step in 0..8 {
                let direction = crate::alignment::direction(TAU * f64::from(step) / 8.0);
                for reach in [150.0, 300.0, 600.0] {
                    let p = at + direction * reach;
                    rough = rough.max((terrain.height_at(p.x, p.y) - here).abs());
                }
            }
            // Prefer the middle of the map, a little.
            let score = rough + (at.length() / 1000.0) as f32;
            if score < best.0 {
                best = (score, at);
            }
        }
    }
    let at = best.1;
    let here = terrain.height_at(at.x, at.y);
    let mut flattest = (f32::INFINITY, 0.0);
    for step in 0..16 {
        let heading = TAU * f64::from(step) / 32.0;
        let direction = crate::alignment::direction(heading);
        let rough: f32 = (-6..=6)
            .map(|k| {
                let p = at + direction * (f64::from(k) * 50.0);
                (terrain.height_at(p.x, p.y) - here).abs()
            })
            .sum();
        if rough < flattest.0 {
            flattest = (rough, heading);
        }
    }
    (at, flattest.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        World::new(1870, 1870)
    }

    /// The free end to build from, and a point some way ahead of it.
    fn ahead(world: &World, distance: f64, aside: f64) -> (Anchor, DVec2) {
        let point = world.anchors()[0];
        let forward = crate::alignment::direction(point.heading);
        let left = DVec2::new(-forward.y, forward.x);
        (point.anchor, point.position + forward * distance + left * aside)
    }

    #[test]
    fn a_new_company_has_open_track_with_two_free_ends() {
        let world = world();
        let (planned, building, open) = world.track.lengths();
        assert_eq!((planned, building), (0.0, 0.0));
        assert!((open - world.rules.starting_track).abs() < 1e-6);
        assert_eq!(world.anchors().len(), 2);
        // The track sits on formation that was graded for it.
        let level = world.terrain.height_at(world.home.x, world.home.y);
        let node = world.track.nodes().next().unwrap().1;
        assert!((node.height - level).abs() < 1e-3);
    }

    #[test]
    fn a_curve_too_sharp_is_refused() {
        let mut world = world();
        let (anchor, target) = ahead(&world, 60.0, 60.0);
        let proposal = world.propose(anchor, target, 0.0).unwrap();
        assert!(proposal
            .problems
            .iter()
            .any(|p| matches!(p, Problem::TooSharp { .. })));
        assert!(world.commit(anchor, &proposal).is_none());
    }

    #[test]
    fn the_far_end_never_climbs_faster_than_the_ruling_grade() {
        let world = world();
        let (anchor, target) = ahead(&world, 800.0, 100.0);
        let proposal = world.propose(anchor, target, 200.0).unwrap();
        assert!(proposal.segment.grade() <= world.rules.max_grade + 1e-6);
    }

    #[test]
    fn ordered_track_is_built_from_the_railhead_and_opens() {
        let mut world = world();
        let (anchor, target) = ahead(&world, 700.0, 80.0);
        let proposal = world.propose(anchor, target, 0.0).unwrap();
        assert!(proposal.problems.is_empty(), "{:?}", proposal.problems);
        let funds = world.company.funds;
        let (edge, next) = world.commit(anchor, &proposal).unwrap();

        // A second piece beyond it has no access until the first is open.
        let onward = world.anchors().into_iter().find(|a| a.anchor == next).unwrap();
        let further = onward.position + crate::alignment::direction(onward.heading) * 500.0;
        let second = world.propose(next, further, 0.0).unwrap();
        assert!(second.problems.is_empty(), "{:?}", second.problems);
        let (beyond, _) = world.commit(next, &second).unwrap();

        world.advance(GameTime(0) + Span::hours(3));
        let state = world.track.edge(edge).unwrap().state;
        assert!(matches!(state, EdgeState::Building { from: End::B, progress } if progress > 0.0) ||
                matches!(state, EdgeState::Building { from: End::A, progress } if progress > 0.0));
        assert_eq!(world.track.edge(beyond).unwrap().state, EdgeState::Planned);
        assert_eq!(world.jobs[1].status, JobStatus::NoAccess);

        world.advance(GameTime(0) + Span::days(400));
        assert!(world.track.edge(edge).unwrap().is_open());
        assert!(world.track.edge(beyond).unwrap().is_open());
        assert!(world.jobs.is_empty());
        assert!(world.company.funds < funds);

        // The ground under the new track is at formation level.
        let segment = world.track.edge(edge).unwrap().segment;
        let middle = segment.point(segment.length / 2.0);
        let ground = world.terrain.height_at(middle.x, middle.y);
        assert!((ground - segment.height_at(segment.length / 2.0)).abs() < 0.05);
        // And what was moved is close to what the survey said.
        let edge = world.track.edge(edge).unwrap();
        let (expected, moved) = (edge.survey.volumes.total(), edge.moved.total());
        assert!((expected - moved).abs() < 0.15 * moved.max(100.0), "{expected} vs {moved}");
    }

    #[test]
    fn only_as_many_jobs_are_worked_as_there_are_crews() {
        let mut world = world();
        world.company.crews = 1;
        let ends = world.anchors();
        for point in &ends {
            let target = point.position + crate::alignment::direction(point.heading) * 600.0;
            let proposal = world.propose(point.anchor, target, 0.0).unwrap();
            assert!(proposal.problems.is_empty(), "{:?}", proposal.problems);
            world.commit(point.anchor, &proposal).unwrap();
        }
        world.advance(GameTime(0) + Span::hours(2));
        assert_eq!(world.crews_working(), 1);
        assert_eq!(world.jobs[1].status, JobStatus::NoCrew);
    }

    #[test]
    fn a_planned_edge_can_be_withdrawn_until_ground_is_broken() {
        let mut world = world();
        let (anchor, target) = ahead(&world, 500.0, 0.0);
        let proposal = world.propose(anchor, target, 0.0).unwrap();
        world.commit(anchor, &proposal).unwrap();
        assert!(world.cancel_last().is_some());
        assert_eq!(world.anchors().len(), 2);

        world.commit(anchor, &proposal).unwrap();
        world.advance(GameTime(0) + Span::hours(2));
        assert!(world.cancel_last().is_none());
    }

    #[test]
    fn tipping_spoil_raises_the_ground_and_empties_the_pile() {
        let mut world = world();
        world.company.spoil = 6000.0;
        let at = world.home + DVec2::new(150.0, 150.0);
        let before = world.terrain.height_at(at.x, at.y);
        let placed = world.tip_spoil(at);
        assert!((placed - 6000.0).abs() < 100.0);
        assert!(world.terrain.height_at(at.x, at.y) > before + 3.0);
        assert!(world.company.spoil < 100.0);
    }
}
