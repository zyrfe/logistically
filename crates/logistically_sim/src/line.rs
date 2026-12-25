//! The railway as the rest of the simulation sees it: open track mirrored into the rail
//! simulation, the train the company starts with, and where every vehicle is.
//!
//! The land crate knows where track lies; the rail crate knows what runs on it. Neither
//! knows the other, so this is where a finished piece of track becomes somewhere a train
//! can go. Wherever opened track makes a switch, the railway signals it itself
//! (`Railway::signal_junctions`), so loops and sidings work with nothing placed by hand.
use glam::{DVec2, DVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use logistically_core::{Catalog, Span, TrainId, VehicleId};
use logistically_land::{self as land, World, alignment::direction};
use logistically_rail::{
    self as rail, Aspect, CutId, Destination, Dir, EdgeSpec, KindId, Location, LocationId, Order,
    RailError, Railway, Signal, SignalKind, TrackPos, TrainStatus, VehicleKind, VehiclePlace,
};

/// Height of the running surface above the formation, in metres.
pub const RAIL_TOP: f32 = 0.42;
/// The works train stops this far short of the end of the rails, in metres.
const BUFFER: f64 = 8.0;
/// Half the length of the stretch of the starting track that counts as home.
const HOME_HALF: f64 = 30.0;
/// How long the works train stands at each end of its run.
const TURNAROUND: Span = Span::minutes(20);
/// The radius given to the rail simulation for straight track, in metres.
const STRAIGHT: f64 = 1.0e6;
/// Which way a vehicle's front points, given by a neighbour, since vehicles do not turn
/// round when their train reverses.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
enum Faces {
    Towards(VehicleId),
    AwayFrom(VehicleId),
}

/// The railway, and how its track corresponds to the land's.
#[derive(Serialize, Deserialize)]
pub struct Line {
    pub railway: Railway,
    #[serde(serialize_with = "logistically_core::saved::sorted_map")]
    nodes: HashMap<land::NodeId, rail::NodeId>,
    #[serde(serialize_with = "logistically_core::saved::sorted_map")]
    edges: HashMap<land::EdgeId, rail::EdgeId>,
    #[serde(serialize_with = "logistically_core::saved::sorted_map")]
    land_edges: HashMap<rail::EdgeId, land::EdgeId>,
    home: Option<LocationId>,
    pub works_train: Option<TrainId>,
    /// Whether the works train still runs its shuttle to the end of the rails. It stops
    /// once the player gives it work of its own.
    pub shuttle: bool,
    #[serde(serialize_with = "logistically_core::saved::sorted_map")]
    faces: HashMap<VehicleId, Faces>,
    /// Pieces of open track split off an edge the railway would not split. They stay
    /// out of the railway rather than become a second track over the same ground.
    #[serde(serialize_with = "logistically_core::saved::sorted_set")]
    unmirrored: HashSet<land::EdgeId>,
    /// Things that went wrong and the player or a log should hear about.
    pub notes: Vec<String>,
    exchange_signal: f64,
}

/// Tracks whose centres are nearer than this foul each other: a train on one would be
/// struck by a train on the other, or there would be no room between them for the mast
/// of a signal. Metres.
const FOULING: f64 = 4.6;
/// How finely, and how far from a switch, the tracks leaving it are compared. Metres.
const CLEAR_STEP: f64 = 5.0;
const CLEAR_REACH: f64 = 400.0;

/// Points every `CLEAR_STEP` along the track that leaves `node` by `edge`, on through
/// plain joints, as far as `CLEAR_REACH` or the end of the rails.
fn trace(world: &World, node: land::NodeId, edge: land::EdgeId) -> Vec<DVec2> {
    let mut points = Vec::new();
    let (mut node, mut edge, mut carried) = (node, edge, 0.0);
    while points.len() as f64 * CLEAR_STEP < CLEAR_REACH {
        let Some(piece) = world.track.edge(edge) else {
            break;
        };
        let forward = piece.a == node;
        let length = piece.segment.length;
        // `carried` is how far past the last point the previous piece ended.
        let mut s = CLEAR_STEP - carried;
        while s <= length && (points.len() as f64) * CLEAR_STEP < CLEAR_REACH {
            points.push(piece.segment.point(if forward { s } else { length - s }));
            s += CLEAR_STEP;
        }
        carried = length - (s - CLEAR_STEP);
        // On through the far node if it is a plain joint.
        let far = if forward { piece.b } else { piece.a };
        let Some(joint) = world.track.node(far) else {
            break;
        };
        let (here, beyond) = if joint.forward.contains(&edge) {
            (&joint.forward, &joint.back)
        } else {
            (&joint.back, &joint.forward)
        };
        if here.len() != 1 || beyond.len() != 1 || beyond[0] == edge {
            break;
        }
        node = far;
        edge = beyond[0];
    }
    points
}

/// How near a point comes to a line drawn through `points` in turn.
fn distance_to(points: &[DVec2], at: DVec2) -> f64 {
    let to_piece = |a: DVec2, b: DVec2| {
        let along = b - a;
        let t = if along.length_squared() > 0.0 { ((at - a).dot(along) / along.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
        (a + along * t).distance(at)
    };
    match points {
        [] => f64::INFINITY,
        [only] => only.distance(at),
        _ => points.windows(2).map(|pair| to_piece(pair[0], pair[1])).fold(f64::INFINITY, f64::min),
    }
}

/// A signal as the game draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SignalPost {
    /// Top of rail under the signal.
    pub position: DVec3,
    /// The way a train it governs travels, in plan.
    pub facing: Vec3,
    pub aspect: Aspect,
    /// Placed by the railway at a junction rather than by hand.
    pub automatic: bool,
}

impl Line {
    /// The railway on a land's open track, with the train the company starts with
    /// (`first_train`, head first, as kind keys) standing at home, and signals each way
    /// `exchange_signal` metres along the starting track closing off the exchange
    /// siding before it.
    pub fn new(
        world: &World,
        catalog: Catalog,
        kinds: Vec<VehicleKind>,
        first_train: &[&str],
        exchange_signal: f64,
    ) -> Self {
        let mut railway =
            Railway::new(rail::Rules::period(), catalog, kinds).expect("the vehicle kinds are valid");
        railway.set_start(world.now);
        let mut line = Line {
            railway,
            nodes: HashMap::new(),
            edges: HashMap::new(),
            land_edges: HashMap::new(),
            home: None,
            works_train: None,
            shuttle: true,
            faces: HashMap::new(),
            unmirrored: HashSet::new(),
            notes: Vec::new(),
            exchange_signal,
        };
        line.sync_with(world, first_train);
        line
    }

    /// Gives a railway read from a saved game the rules and data it runs by, which are not
    /// saved with it.
    pub(crate) fn furnish(&mut self, catalog: Catalog, kinds: Vec<VehicleKind>) {
        self.railway.furnish(rail::Rules::period(), catalog, kinds);
    }

    /// The rail edge a piece of open track became, if it has.
    pub fn rail_edge(&self, edge: land::EdgeId) -> Option<rail::EdgeId> {
        self.edges.get(&edge).copied()
    }

    /// The piece of track a rail edge stands for.
    pub fn land_edge(&self, edge: rail::EdgeId) -> Option<land::EdgeId> {
        self.land_edges.get(&edge).copied()
    }

    /// A kind of vehicle by its key.
    pub fn kind_id(&self, key: &str) -> Option<KindId> {
        (0u32..)
            .map(KindId)
            .map_while(|id| Some((id, self.railway.kind(id)?)))
            .find(|(_, k)| k.key == key)
            .map(|(id, _)| id)
    }

    /// Where a point along a rail edge lies, in plan.
    pub fn point(&self, world: &World, edge: rail::EdgeId, offset: f64) -> Option<DVec2> {
        let segment = &world.track.edge(self.land_edge(edge)?)?.segment;
        Some(segment.point(offset.clamp(0.0, segment.length)))
    }

    /// New vehicles standing on the starting track with their head end `offset` metres
    /// along it, facing forward: the exchange siding where the company takes delivery.
    pub fn deliver(&mut self, world: &World, kinds: &[KindId], offset: f64) -> Result<CutId, RailError> {
        let (first, _) = world.track.edges().next().ok_or(RailError::DoesNotFit)?;
        let edge = self.rail_edge(first).ok_or(RailError::DoesNotFit)?;
        let cut = self.railway.deliver(kinds, TrackPos { edge, offset }, Dir::Forward)?;
        self.note_faces(cut);
        Ok(cut)
    }

    /// Records which way each vehicle of a new cut faces: all the way the cut does.
    fn note_faces(&mut self, cut: CutId) {
        let vehicles = self.railway.cut(cut).map(|c| c.vehicles.clone()).unwrap_or_default();
        for (i, vehicle) in vehicles.iter().enumerate() {
            if i > 0 {
                self.faces.insert(*vehicle, Faces::Towards(vehicles[i - 1]));
            } else if let Some(behind) = vehicles.get(1) {
                self.faces.insert(*vehicle, Faces::AwayFrom(*behind));
            }
        }
    }

    /// Follows the land splitting a piece of track in two at a new node, `at` metres
    /// from its A end: `second` is the new piece from the node on. Nothing moves on the
    /// ground, so nothing moves in the railway. Track not yet open to trains needs
    /// nothing; its pieces are taken up as they open. Call this for every split, in the
    /// order the land made them, before taking up newly opened track.
    pub fn split(&mut self, edge: land::EdgeId, at: f64, second: land::EdgeId, node: land::NodeId) {
        let Some(rail_edge) = self.rail_edge(edge) else {
            return;
        };
        match self.railway.split_edge(rail_edge, at) {
            Ok((rail_node, rail_second)) => {
                self.nodes.insert(node, rail_node);
                self.edges.insert(second, rail_second);
                self.land_edges.insert(rail_second, second);
                // A split makes no switch, but keeps the junction signals honest if
                // later track joins at the new node.
                self.railway.signal_junctions();
            }
            Err(error) => {
                self.unmirrored.insert(second);
                self.notes.push(format!(
                    "The railway could not put a switch {at:.0} m along track {edge:?}: {error}. \
                     Trains will not use the track beyond it."
                ));
            }
        }
    }

    /// Takes up any track that has opened since the last call, and sends the works
    /// train to the new end of the rails while it is still shuttling. Returns whether
    /// any track was taken up.
    pub fn sync(&mut self, world: &World) -> bool {
        self.sync_with(world, &[])
    }

    fn sync_with(&mut self, world: &World, first_train: &[&str]) -> bool {
        let mut grew = false;
        for (id, edge) in world.track.edges() {
            if !edge.is_open() || self.edges.contains_key(&id) || self.unmirrored.contains(&id) {
                continue;
            }
            let (Some(from), Some(to)) = (self.end(world, edge.a, id), self.end(world, edge.b, id)) else {
                continue;
            };
            let radius = edge.segment.radius();
            let spec = EdgeSpec {
                from,
                to,
                length: edge.segment.length,
                height_from: f64::from(edge.segment.h0),
                height_to: f64::from(edge.segment.h1),
                min_radius: radius.unwrap_or(STRAIGHT),
                speed_limit: world.rules.speed_limit(radius),
                // Every line so far ends in a stub, so trains must be able to turn back.
                reversible: true,
            };
            match self.railway.add_edge(spec) {
                Ok(rail_id) => {
                    self.edges.insert(id, rail_id);
                    self.land_edges.insert(rail_id, id);
                    grew = true;
                }
                Err(error) => self.notes.push(format!("Track {id:?} could not be opened to trains: {error}")),
            }
        }
        if self.home.is_none() {
            self.found(world, first_train);
        }
        if grew {
            self.mark_clearances(world);
            self.railway.signal_junctions();
        }
        if grew && self.shuttle {
            self.send_works_train(world);
        }
        grew
    }

    /// Tells the railway how far along each track from each switch a train must stand to
    /// be clear of the tracks beside it, so that it puts its signals there.
    fn mark_clearances(&mut self, world: &World) {
        for (id, node) in world.track.nodes() {
            for side in [&node.forward, &node.back] {
                let open: Vec<land::EdgeId> = side.iter().copied().filter(|e| self.edges.contains_key(e)).collect();
                if open.len() < 2 {
                    continue;
                }
                let traces: Vec<Vec<DVec2>> = open.iter().map(|edge| trace(world, id, *edge)).collect();
                for (i, edge) in open.iter().enumerate() {
                    let others = || traces.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, t)| t);
                    // The first place along this track that is clear of every other.
                    let clear = traces[i]
                        .iter()
                        .position(|at| others().all(|other| distance_to(other, *at) >= FOULING))
                        .unwrap_or(traces[i].len());
                    let metres = (clear as f64 + 1.0) * CLEAR_STEP;
                    let end = match world.track.edge(*edge) {
                        Some(e) if e.a == id => rail::End::Start,
                        _ => rail::End::End,
                    };
                    self.railway.set_clearance(self.edges[edge], end, metres);
                }
            }
        }
    }

    /// The rail node for a land node, and the side of it an edge joins.
    fn end(
        &mut self,
        world: &World,
        node: land::NodeId,
        edge: land::EdgeId,
    ) -> Option<(rail::NodeId, rail::Side)> {
        let side = if world.track.node(node)?.forward.contains(&edge) {
            rail::Side::A
        } else {
            rail::Side::B
        };
        let railway = &mut self.railway;
        let id = *self.nodes.entry(node).or_insert_with(|| railway.add_node());
        Some((id, side))
    }

    /// Names the middle of the starting track as home and stands the first train there.
    fn found(&mut self, world: &World, first_train: &[&str]) {
        let Some((first, edge)) = world.track.edges().next() else {
            return;
        };
        let Some(&rail_edge) = self.edges.get(&first) else {
            return;
        };
        let length = edge.segment.length;
        if self.exchange_signal > 0.0 && self.exchange_signal < length {
            // Path signals, like those at junctions: the home terminal and any loop laid
            // round it take in these signals, and a block signal there would hold a train
            // off the platform while any other stood anywhere on the line beyond.
            for facing in [Dir::Forward, Dir::Backward] {
                let signal = Signal { edge: rail_edge, offset: self.exchange_signal, facing, kind: SignalKind::Path };
                if let Err(error) = self.railway.add_signal(signal) {
                    self.notes.push(format!("The exchange siding could not be signalled: {error}"));
                }
            }
        }
        let (from, to) = ((length / 2.0 - HOME_HALF).max(0.0), (length / 2.0 + HOME_HALF).min(length));
        self.home = self
            .railway
            .add_location(Location { name: "Home".into(), stretches: vec![(rail_edge, from, to)] })
            .ok();

        let kinds: Vec<KindId> = first_train.iter().filter_map(|key| self.kind_id(key)).collect();
        if kinds.is_empty() {
            return;
        }
        let head = TrackPos { edge: rail_edge, offset: to };
        let cut = match self.railway.deliver(&kinds, head, Dir::Forward) {
            Ok(cut) => cut,
            Err(error) => {
                self.notes.push(format!("The first train could not be placed: {error}"));
                return;
            }
        };
        self.note_faces(cut);
        match self.railway.form_train(cut) {
            Ok(train) => self.works_train = Some(train),
            Err(error) => self.notes.push(format!("The first train could not be made up: {error}")),
        }
    }

    /// Gives a train orders, whether it stands or runs: a running train turned round
    /// brakes to a stand first, and one sent on ahead runs on.
    pub fn order(&mut self, train: TrainId, orders: Vec<Order>, repeat: bool) -> Result<(), RailError> {
        self.railway.set_orders(train, orders, repeat)
    }

    /// Whether a train has orders waiting for it to stop. Orders are always handed over
    /// at once now, so never; kept for callers written when they were not.
    pub fn has_pending_orders(&self, _train: TrainId) -> bool {
        false
    }

    /// Has the works train shuttle between home and the end of the rails farthest from
    /// it.
    fn send_works_train(&mut self, world: &World) {
        let (Some(train), Some(home)) = (self.works_train, self.home) else {
            return;
        };
        let far = self
            .edges
            .iter()
            .filter_map(|(land_id, rail_id)| Some((world.track.edge(*land_id)?, *rail_id)))
            .flat_map(|(edge, rail_id)| {
                let length = edge.segment.length;
                let inset = BUFFER.min(length / 2.0);
                [inset, length - inset].map(|offset| {
                    let away = edge.segment.point(offset).distance(world.home);
                    (away, TrackPos { edge: rail_id, offset })
                })
            })
            .max_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, far)) = far else {
            return;
        };
        let orders = vec![
            Order::GoTo(Destination::Track(far)),
            Order::Wait(TURNAROUND),
            Order::GoTo(Destination::Location(home)),
            Order::Wait(TURNAROUND),
        ];
        if let Err(error) = self.order(train, orders, true) {
            self.notes.push(format!("The works train could not be given orders: {error}"));
        }
    }

    /// Runs the trains up to a time in game seconds.
    pub fn advance(&mut self, seconds: f64) {
        self.railway.advance_to(seconds);
    }

    /// Every signal on the line: where it stands, which way it governs, and what it
    /// shows.
    pub fn signals(&self, world: &World) -> Vec<SignalPost> {
        self.railway
            .signal_states()
            .into_iter()
            .filter_map(|s| {
                let segment = &world.track.edge(self.land_edge(s.edge)?)?.segment;
                let offset = s.offset.clamp(0.0, segment.length);
                let at = segment.point(offset);
                let along = direction(segment.heading_at(offset));
                let sign = match s.facing {
                    Dir::Forward => 1.0,
                    Dir::Backward => -1.0,
                };
                Some(SignalPost {
                    position: DVec3::new(at.x, f64::from(segment.height_at(offset) + RAIL_TOP), at.y),
                    facing: Vec3::new(along.x as f32, 0.0, along.y as f32) * sign,
                    aspect: s.aspect,
                    automatic: s.automatic,
                })
            })
            .collect()
    }

    /// Where a vehicle's middle is and the way the track runs under it, in the
    /// direction its train faces. Heights are top of rail.
    pub(crate) fn pose(&self, world: &World, place: &VehiclePlace) -> Option<(DVec3, Vec3)> {
        let segment = &world.track.edge(*self.land_edges.get(&place.edge)?)?.segment;
        let at = segment.point(place.offset);
        let along = direction(segment.heading_at(place.offset));
        let sign = match place.dir {
            Dir::Forward => 1.0,
            Dir::Backward => -1.0,
        };
        let position = DVec3::new(at.x, f64::from(segment.height_at(place.offset) + RAIL_TOP), at.y);
        let tangent = Vec3::new(along.x as f32, segment.grade() as f32, along.y as f32).normalize() * sign;
        Some((position, tangent))
    }

    /// Every vehicle on the line: which it is, where, and the way its front points.
    pub fn vehicles(&self, world: &World) -> Vec<(VehicleId, DVec3, Vec3)> {
        let trains: Vec<TrainId> = self.railway.trains().collect();
        let cuts: Vec<rail::CutId> = self.railway.cuts().map(|(id, _)| id).collect();
        let mut places = Vec::new();
        self.railway.train_vehicle_places(&trains, &mut places);
        self.railway.cut_vehicle_places(&cuts, &mut places);
        let poses: HashMap<VehicleId, (DVec3, Vec3)> = places
            .iter()
            .filter_map(|place| Some((place.vehicle, self.pose(world, place)?)))
            .collect();
        poses
            .iter()
            .map(|(vehicle, (position, tangent))| {
                let toward = match self.faces.get(vehicle) {
                    Some(Faces::Towards(other)) => poses.get(other).map(|(p, _)| *p - *position),
                    Some(Faces::AwayFrom(other)) => poses.get(other).map(|(p, _)| *position - *p),
                    None => None,
                };
                let front = match toward {
                    Some(toward) if toward.dot(tangent.as_dvec3()) < 0.0 => -*tangent,
                    _ => *tangent,
                };
                (*vehicle, *position, front)
            })
            .collect()
    }

    /// Where the middle of a train is, in plan. The middle, so that a train which turns
    /// back at a terminal does not seem to jump its own length.
    pub(crate) fn middle_of(&self, world: &World, train: TrainId) -> Option<DVec2> {
        let extent = self.railway.train_extent(train)?;
        let (at, along) = extent.point_behind_head(extent.length() / 2.0)?;
        let offset = self.railway.network().edge(at.edge)?.offset(at.dir, along);
        self.point(world, at.edge, offset)
    }

    /// One line for the status panel.
    pub fn summary(&self) -> Option<String> {
        let train = self.works_train?;
        let status = match self.railway.train_status(train)? {
            TrainStatus::Idle => "standing, no orders",
            TrainStatus::Running => "running",
            TrainStatus::Held => "held for track ahead",
            TrainStatus::Waiting | TrainStatus::WaitingForRelease => "standing",
            TrainStatus::Stalled => "STALLED on the grade",
            TrainStatus::NoRoute => "no way through",
        };
        let speed = self.railway.train_speed(train).unwrap_or(0.0) * 3.6;
        let cars = self.railway.train_vehicles(train).map_or(0, <[VehicleId]>::len);
        Some(format!("Works train: {status}, {speed:.0} km/h, {cars} vehicles"))
    }

    /// Where the head of the works train is, in plan.
    pub fn works_train_at(&self, world: &World) -> Option<DVec3> {
        let first = *self.railway.train_vehicles(self.works_train?)?.first()?;
        let mut places = Vec::new();
        self.railway.train_vehicle_places(&[self.works_train?], &mut places);
        let place = places.iter().find(|p| p.vehicle == first)?;
        Some(self.pose(world, place)?.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec2;
    use logistically_core::GameTime;
    use logistically_land::EdgeState;

    /// A world with a kilometre ordered off one end of the starting track.
    fn world_with_an_order() -> World {
        let mut world = World::new(1870, 1870);
        let start = world.anchors()[0];
        let target = start.position + direction(start.heading) * 1000.0;
        let proposal = world.propose(start.anchor, target, 0.0).expect("a straight kilometre can be surveyed");
        world.commit(start.anchor, &proposal).expect("and ordered");
        world
    }

    const FIRST_TRAIN: [&str; 5] = ["loco_4_4_0", "tender_4_4_0", "flatcar", "flatcar", "boxcar"];

    fn line_on(world: &World) -> Line {
        let rules = crate::Rules::default();
        let kinds = rules.stock.iter().map(|k| k.vehicle_kind()).collect();
        Line::new(world, Catalog::default(), kinds, &FIRST_TRAIN, 140.0)
    }

    fn far_from_home(line: &Line, world: &World) -> f64 {
        line.works_train_at(world).map_or(0.0, |at| {
            DVec2::new(f64::from(at.x), f64::from(at.z)).distance(world.home)
        })
    }

    #[test]
    fn the_first_train_stands_at_home_on_the_starting_track() {
        let world = World::new(1870, 1870);
        let line = line_on(&world);
        assert!(line.works_train.is_some());
        assert_eq!(line.vehicles(&world).len(), FIRST_TRAIN.len());
        assert!(far_from_home(&line, &world) <= HOME_HALF + 1.0);
    }

    #[test]
    fn the_works_train_runs_to_new_track_only_once_it_is_open() {
        let mut world = world_with_an_order();
        let mut line = line_on(&world);
        let reach = world.rules.starting_track / 2.0;

        // While the new track is being built the train stays on the starting track.
        let mut farthest: f64 = 0.0;
        let mut hour = 0;
        while world.track.edges().any(|(_, e)| e.state != EdgeState::Open) {
            hour += 1;
            assert!(hour < 24 * 400, "the kilometre was never finished");
            world.advance(GameTime(hour * 3600));
            if world.track.edges().all(|(_, e)| e.state == EdgeState::Open) {
                break;
            }
            line.sync(&world);
            line.advance(world.now.0 as f64);
            farthest = farthest.max(far_from_home(&line, &world));
        }
        assert!(farthest <= reach + 1.0, "the train left the open track: {farthest}");

        // Once it opens, the train goes out along it.
        let opened = world.now.0;
        for minute in 1..=180 {
            line.sync(&world);
            line.advance((opened + minute * 60) as f64);
            farthest = farthest.max(far_from_home(&line, &world));
        }
        assert!(farthest > reach + 900.0, "the train never reached the new end: {farthest}");
    }

    #[test]
    fn vehicles_keep_facing_the_same_way_when_the_train_turns_back() {
        let world = World::new(1870, 1870);
        let mut line = line_on(&world);
        let engine = line.railway.train_vehicles(line.works_train.unwrap()).unwrap()[0];
        let facing = |line: &Line| {
            line.vehicles(&world).into_iter().find(|(v, ..)| *v == engine).map(|(_, _, front)| front).unwrap()
        };
        let before = facing(&line);
        // Out to the end of the starting track, a wait, and well into the run back.
        let mut turned = false;
        for minute in 1..=120 {
            line.advance(f64::from(minute) * 60.0);
            assert!(facing(&line).dot(before) > 0.9, "the engine turned round at minute {minute}");
            let train = line.works_train.unwrap();
            turned |= line.railway.train_vehicles(train).unwrap()[0] != engine
                || line.railway.train_status(train) == Some(TrainStatus::Waiting);
        }
        assert!(turned, "the train never got to the end of its run");
    }
}
