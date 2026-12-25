//! The railway: every vehicle, cut and train on one network, and the API the game uses
//! to build, run and look at them.
//!
//! Vehicles are only ever created standing on track ([`Railway::deliver`]) and only ever
//! move by being part of a train. Trains are made from standing cuts and dissolve back
//! into them; coupling and uncoupling move vehicles between a train and a cut without
//! moving them along the track.
//!
//! Not yet serialisable: saving a game needs the queue of wake-ups rebuilt on load.
use crate::extent::{Extent, Piece};
use crate::interlock::{Blocks, UnitState};
use crate::network::{
    Dir, DirEdge, EPS, EdgeId, EdgeSpec, Location, LocationId, Network, NetworkError, NodeId,
    SignalId, TrackPos, UnitId,
};
use crate::physics::Consist;
use crate::route::{Router, Step};
use crate::vehicle::{KindId, Vehicle, VehicleKind, Whereabouts};
use crate::Rules;
use serde::{Deserialize, Serialize};
use std::collections::{BinaryHeap, VecDeque};
use logistically_core::{CargoHold, Catalog, GameTime, Span, TrainId, VehicleId};

/// A standing group of vehicles that is not a train.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub struct CutId(pub u32);

impl CutId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// Who holds a piece of track.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Holder {
    Train(TrainId),
    Cut(CutId),
}

/// Vehicles standing still, in order from the head end of `extent`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cut {
    pub vehicles: Vec<VehicleId>,
    pub extent: Extent,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Destination {
    Location(LocationId),
    Track(TrackPos),
    /// Run up to a standing cut and couple to it.
    Couple(CutId),
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Order {
    GoTo(Destination),
    Wait(Span),
    /// Wait until [`Railway::release`] is called, for example by the loading crate.
    WaitForRelease,
}

/// Which part of a train stays a train when it is split.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Keep {
    Front,
    Rear,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum TrainStatus {
    /// No orders left.
    Idle,
    /// On its way to a destination (moving, or about to).
    Running,
    /// Stopped at a signal or the end of its reservation, waiting for track ahead.
    Held,
    /// Carrying out a wait order.
    Waiting,
    WaitingForRelease,
    /// Not powerful enough to move here.
    Stalled,
    /// No way to the destination exists; it will look again.
    NoRoute,
}

/// What a signal shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Aspect {
    Clear,
    Danger,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Event {
    Arrived { train: TrainId, destination: Destination },
    /// Stopped short of track someone else holds. `signal` is the signal it stands at,
    /// if any.
    Held { train: TrainId, signal: Option<SignalId>, blocked_by: Holder },
    Stalled { train: TrainId, edge: EdgeId },
    NoRoute { train: TrainId, destination: Destination },
    Coupled { train: TrainId, cut: CutId, vehicles: usize },
    Uncoupled { train: TrainId, cut: CutId, vehicles: usize },
    /// The dispatcher sent a train out of the way of others it was holding up, to `to`;
    /// it waits there until they have gone by, then carries on with its orders.
    GivingWay { train: TrainId, to: TrackPos },
    /// Trains stuck waiting for each other with nowhere any of them can go to let the
    /// others by: the track layout (or the orders) make it impossible. `stretch` is the
    /// track they stand on and want. Reported once, until one of them moves again.
    Gridlock { trains: Vec<TrainId>, stretch: Vec<EdgeId> },
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Timed {
    pub time: GameTime,
    pub event: Event,
}

/// Where one vehicle is, for drawing: the middle of the vehicle, and the direction its
/// train faces (the head end points along `dir`).
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct VehiclePlace {
    pub vehicle: VehicleId,
    pub edge: EdgeId,
    pub offset: f64,
    pub dir: Dir,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RailError {
    Network(NetworkError),
    NoSuchTrain,
    NoSuchCut,
    NoSuchVehicle,
    NoSuchKind,
    /// A vehicle kind with a zero or negative length, speed or mass.
    BadKind,
    NothingToPlace,
    /// The vehicles would not fit there: off the end of the track.
    DoesNotFit,
    /// The track behind the place branches, so where the vehicles stand is ambiguous.
    Ambiguous,
    /// Track there is already taken by a train or vehicles.
    Occupied,
    /// The train must be standing still.
    NotStopped,
    /// The train and cut ends are not close enough to couple.
    NotAdjacent,
    /// A split index outside the train.
    BadIndex,
}

impl From<NetworkError> for RailError {
    fn from(e: NetworkError) -> Self {
        RailError::Network(e)
    }
}

impl std::fmt::Display for RailError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for RailError {}

/// One unit a train holds, with where it starts and ends on the train's odometer.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct Held {
    pub unit: UnitId,
    pub start: f64,
    pub end: f64,
}

/// How the current leg of the reservation finishes.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) enum LegEnd {
    Arrive,
    Reverse,
    Couple(CutId),
    /// Come to a stand, then look at the orders again: a moving train was given orders
    /// it cannot take on the move.
    Stop,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Train {
    pub vehicles: Vec<VehicleId>,
    pub consist: Consist,
    pub mass_dirty: bool,
    /// Edges under the train, head first, each with the odometer reading at which the
    /// head entered it. The odometer only ever grows along the direction of travel.
    pub trail: VecDeque<(DirEdge, f64)>,
    pub odo: f64,
    pub v: f64,
    pub a: f64,
    /// Current phase: constant acceleration `a` from `t0` until `t1`.
    pub t0: f64,
    pub t1: f64,
    pub generation: u32,
    /// Units held, in travel order from the tail.
    pub held: VecDeque<Held>,
    /// The head may not pass this odometer reading.
    pub limit: f64,
    pub route: Vec<Step>,
    pub route_idx: usize,
    pub route_stop: f64,
    pub destination: Option<Destination>,
    /// Where the next reservation resumes: route step, position along it, odometer.
    pub walk: (usize, f64, f64),
    /// Odometer reading of the last switch before the walk cursor, so the train is only
    /// ever told to wait where it stands clear of it.
    pub walk_switch: f64,
    pub walk_done: Option<LegEnd>,
    pub orders: Vec<Order>,
    pub order_idx: usize,
    pub repeat: bool,
    pub needs_plan: bool,
    pub status: TrainStatus,
    pub at_location: Option<LocationId>,
    pub held_since: f64,
    /// When the train that last refused it track should have cleared it.
    pub retry_at: f64,
    pub wait_until: f64,
    pub last_replan: f64,
    pub reported: bool,
    /// Track on its route has been closed since it was last looked at.
    pub line_closed: bool,
    /// Who it was last refused track by, while held.
    pub blocked_by: Option<Holder>,
    /// Somewhere the dispatcher sent it to get out of others' way, before it carries on
    /// with its orders.
    pub detour: Option<Destination>,
    /// The trains it is getting out of the way of: set when the dispatcher sends it to a
    /// refuge, and kept once it is there, while it waits for them to go by.
    pub yielding: Vec<TrainId>,
    /// The trains it last gave way to, each with its `progress` then: it is not sent
    /// back for one of them again until that one has got somewhere.
    pub gave_way_to: Vec<(TrainId, u32)>,
    /// Counts its arrivals at the destinations of its orders, and new orders: a train
    /// whose count has not changed has not got anywhere.
    pub progress: u32,
    /// When the dispatcher last looked at a jam this train is in.
    pub last_untangle: f64,
    /// Whether a gridlock it is in has been reported, so it is reported once.
    pub gridlock_reported: bool,
}

impl Train {
    pub fn is_stopped(&self) -> bool {
        self.v <= 1e-9 && self.a.abs() <= 1e-12
    }
}

/// A wake-up in the event queue, packed into one integer so the heap compares cheaply:
/// time (as order-preserving bits) above train id above generation, inverted so the
/// standard max-heap pops the earliest first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub(crate) struct Wake(u128);

impl Wake {
    pub fn new(time: f64, train: u32, generation: u32) -> Self {
        let bits = time.to_bits();
        let ordered = if bits >> 63 == 1 { !bits } else { bits | (1 << 63) };
        let key = (u128::from(ordered) << 64) | (u128::from(train) << 32) | u128::from(generation);
        Wake(!key)
    }

    pub fn time(self) -> f64 {
        let ordered = ((!self.0) >> 64) as u64;
        let bits = if ordered >> 63 == 1 { ordered & !(1 << 63) } else { !ordered };
        f64::from_bits(bits)
    }

    pub fn train(self) -> u32 {
        ((!self.0) >> 32) as u32
    }

    pub fn generation(self) -> u32 {
        (!self.0) as u32
    }
}

#[derive(Serialize, Deserialize)]
pub struct Railway {
    #[serde(skip)]
    pub(crate) rules: Rules,
    pub(crate) net: Network,
    #[serde(skip)]
    pub(crate) catalog: Catalog,
    #[serde(skip)]
    pub(crate) kinds: Vec<VehicleKind>,
    pub(crate) vehicles: Vec<Option<Vehicle>>,
    pub(crate) trains: Vec<Option<Train>>,
    pub(crate) cuts: Vec<Option<Cut>>,
    pub(crate) units: Vec<UnitState>,
    pub(crate) blocks: Blocks,
    #[serde(skip)]
    pub(crate) router: Router,
    #[serde(serialize_with = "logistically_core::saved::sorted_heap")]
    pub(crate) queue: BinaryHeap<Wake>,
    pub(crate) now: f64,
    pub(crate) events: Vec<Timed>,
    /// The network revision junction signals were last placed for.
    pub(crate) signalled_revision: Option<u64>,
    /// How far from the switch at an end of an edge a junction signal must stand for a
    /// train held at it to be clear of the other tracks there, where the game has said.
    #[serde(serialize_with = "logistically_core::saved::sorted_map")]
    pub(crate) clearances: std::collections::HashMap<(crate::network::EdgeId, crate::network::End), f64>,
    /// What the dispatcher last worked out each train needs next, by train index, with
    /// what it depended on.
    pub(crate) needs: Vec<Option<crate::dispatch::CachedNeed>>,
}

impl Railway {
    pub fn new(rules: Rules, catalog: Catalog, kinds: Vec<VehicleKind>) -> Result<Self, RailError> {
        if kinds.iter().any(|k| !k.is_valid()) {
            return Err(RailError::BadKind);
        }
        Ok(Self {
            rules,
            net: Network::new(),
            catalog,
            kinds,
            vehicles: Vec::new(),
            trains: Vec::new(),
            cuts: Vec::new(),
            units: Vec::new(),
            blocks: Blocks::default(),
            router: Router::default(),
            queue: BinaryHeap::new(),
            now: 0.0,
            events: Vec::new(),
            signalled_revision: None,
            clearances: std::collections::HashMap::new(),
            needs: Vec::new(),
        })
    }

    pub fn rules(&self) -> &Rules {
        &self.rules
    }

    pub fn now(&self) -> GameTime {
        GameTime(self.now as i64)
    }

    /// Starts the clock somewhere other than zero. Only before anything has run.
    pub fn set_start(&mut self, time: GameTime) {
        if self.queue.is_empty() {
            self.now = time.0 as f64;
        }
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// Replaces the commodity catalog (for example after a data reload). Every train's
    /// mass is recomputed.
    pub fn set_catalog(&mut self, catalog: Catalog) {
        self.catalog = catalog;
        for t in self.trains.iter_mut().flatten() {
            t.mass_dirty = true;
        }
    }

    /// Gives a railway read from a saved game what it runs by, which is not saved with it:
    /// the kinds must be those it had, in the same order.
    pub fn furnish(&mut self, rules: Rules, catalog: Catalog, kinds: Vec<VehicleKind>) {
        self.rules = rules;
        self.catalog = catalog;
        self.kinds = kinds;
    }

    pub fn add_kind(&mut self, kind: VehicleKind) -> Result<KindId, RailError> {
        if !kind.is_valid() {
            return Err(RailError::BadKind);
        }
        self.kinds.push(kind);
        Ok(KindId(self.kinds.len() as u32 - 1))
    }

    pub fn kind(&self, id: KindId) -> Option<&VehicleKind> {
        self.kinds.get(id.index())
    }

    // ---- Network -------------------------------------------------------------------

    pub fn network(&self) -> &Network {
        &self.net
    }

    pub fn add_node(&mut self) -> NodeId {
        self.net.add_node()
    }

    pub fn add_edge(&mut self, spec: EdgeSpec) -> Result<EdgeId, RailError> {
        Ok(self.net.add_edge(spec)?)
    }

    pub fn add_location(&mut self, location: Location) -> Result<LocationId, RailError> {
        Ok(self.net.add_location(location)?)
    }

    /// Trains already sent there find no route and report it.
    pub fn remove_location(&mut self, id: LocationId) -> Result<Location, RailError> {
        Ok(self.net.remove_location(id)?)
    }

    pub fn remove_node(&mut self, id: NodeId) -> Result<(), RailError> {
        Ok(self.net.remove_node(id)?)
    }

    /// Refused while any train or cut stands on the edge, or any train's route uses it.
    pub fn remove_edge(&mut self, id: EdgeId) -> Result<(), RailError> {
        let edge = self.net.edge(id).ok_or(NetworkError::NoSuchEdge)?;
        if self.edge_is_held(edge.segs.iter().copied()) {
            return Err(NetworkError::InUse.into());
        }
        let routed = self.trains.iter().flatten().any(|t| {
            t.route.iter().any(|s| matches!(s, Step::Edge(de) if de.edge == id))
                || t.trail.iter().any(|(de, _)| de.edge == id)
        });
        if routed {
            return Err(NetworkError::InUse.into());
        }
        self.net.remove_edge_unchecked(id)?;
        Ok(())
    }

    pub fn remove_signal(&mut self, id: SignalId) -> Result<(), RailError> {
        let signal = self.net.signal(id).ok_or(NetworkError::NoSuchSignal)?;
        let edge = self.net.edge(signal.edge).ok_or(NetworkError::NoSuchEdge)?;
        if self.edge_is_held(edge.segs.iter().copied()) {
            return Err(NetworkError::InUse.into());
        }
        Ok(self.net.remove_signal_unchecked(id)?)
    }

    fn edge_is_held(&self, mut segs: impl Iterator<Item = UnitId>) -> bool {
        segs.any(|u| {
            self.units
                .get(u.index())
                .is_some_and(|s| s.train.is_some() || !s.cuts.is_empty())
        })
    }

    // ---- Vehicles and cuts ---------------------------------------------------------

    /// New vehicles, delivered as one standing cut whose head end is at `head` and which
    /// extends back from it against `facing`. The first kind is at the head end.
    pub fn deliver(&mut self, kinds: &[KindId], head: TrackPos, facing: Dir) -> Result<CutId, RailError> {
        if kinds.is_empty() {
            return Err(RailError::NothingToPlace);
        }
        let mut length = 0.0;
        for k in kinds {
            length += self.kinds.get(k.index()).ok_or(RailError::NoSuchKind)?.length;
        }
        let extent = self.standing_place(head, facing, length)?;
        self.check_free(&extent, None)?;
        let cut = CutId(self.cuts.len() as u32);
        let mut vehicles = Vec::with_capacity(kinds.len());
        for &k in kinds {
            let kind = &self.kinds[k.index()];
            let hold = kind
                .hold
                .map(|h| CargoHold::new(h.accepts, h.max_tonnes, h.max_cubic_metres))
                .unwrap_or_default();
            self.vehicles.push(Some(Vehicle { kind: k, hold, whereabouts: Whereabouts::Cut(cut) }));
            vehicles.push(VehicleId(self.vehicles.len() as u32 - 1));
        }
        self.cuts.push(Some(Cut { vehicles, extent }));
        self.attach_cut(cut);
        Ok(cut)
    }

    /// The track vehicles `length` metres long would stand on with their head end at `head`,
    /// facing `facing`. It need not be free.
    pub fn standing_place(&self, head: TrackPos, facing: Dir, length: f64) -> Result<Extent, RailError> {
        let edge = self.net.edge(head.edge).ok_or(NetworkError::NoSuchEdge)?;
        if !(0.0..=edge.length()).contains(&head.offset) {
            return Err(NetworkError::OffEdge.into());
        }
        // Lay the cut out from its head backwards, then turn it round.
        let back = DirEdge::new(head.edge, facing.reverse());
        let mut pieces = Vec::new();
        let mut de = back;
        let mut pos = edge.offset(back.dir, head.offset);
        let mut need = length;
        loop {
            let len = self.net.length(de);
            let take = need.min(len - pos);
            pieces.push(Piece { de, from: pos, to: pos + take });
            need -= take;
            if need <= EPS {
                break;
            }
            let (_, next) = self.net.next(de);
            let next: Vec<DirEdge> = next.collect();
            match next.as_slice() {
                [] => return Err(RailError::DoesNotFit),
                [one] => {
                    de = *one;
                    pos = 0.0;
                }
                _ => return Err(RailError::Ambiguous),
            }
        }
        Ok(Extent { pieces }.reversed(&self.net))
    }

    /// Checks that nothing else stands on `extent`: no train holds its units (except
    /// `allow`), and no cut overlaps it.
    pub(crate) fn check_free(&mut self, extent: &Extent, allow: Option<TrainId>) -> Result<(), RailError> {
        self.ensure_units();
        let mut units = Vec::new();
        extent.units(&self.net, &mut units);
        for u in units {
            let state = &self.units[u.index()];
            if state.train.is_some() && state.train != allow {
                return Err(RailError::Occupied);
            }
            for c in &state.cuts {
                let other = &self.cuts[c.index()].as_ref().expect("live cut").extent;
                if other.overlaps(extent, &self.net) {
                    return Err(RailError::Occupied);
                }
            }
        }
        Ok(())
    }

    pub(crate) fn attach_cut(&mut self, cut: CutId) {
        self.ensure_units();
        let mut units = Vec::new();
        self.cuts[cut.index()].as_ref().expect("live cut").extent.units(&self.net, &mut units);
        for u in units {
            let cuts = &mut self.units[u.index()].cuts;
            if !cuts.contains(&cut) {
                cuts.push(cut);
            }
        }
    }

    pub(crate) fn detach_cut(&mut self, cut: CutId) -> Option<Cut> {
        let c = self.cuts.get_mut(cut.index())?.take()?;
        let mut units = Vec::new();
        c.extent.units(&self.net, &mut units);
        for u in units {
            self.units[u.index()].cuts.retain(|x| *x != cut);
            self.wake_waiters(u);
        }
        Some(c)
    }

    pub fn vehicle(&self, id: VehicleId) -> Option<&Vehicle> {
        self.vehicles.get(id.index())?.as_ref()
    }

    pub fn cut(&self, id: CutId) -> Option<&Cut> {
        self.cuts.get(id.index())?.as_ref()
    }

    pub fn cuts(&self) -> impl Iterator<Item = (CutId, &Cut)> {
        self.cuts
            .iter()
            .enumerate()
            .filter_map(|(i, c)| c.as_ref().map(|c| (CutId(i as u32), c)))
    }

    /// Mutable access to one vehicle's hold, for loading and unloading. If the vehicle
    /// is in a train, the train's mass is recomputed before it next moves.
    pub fn hold_mut(&mut self, id: VehicleId) -> Option<&mut CargoHold> {
        let v = self.vehicles.get_mut(id.index())?.as_mut()?;
        if let Whereabouts::Train(t) = v.whereabouts
            && let Some(Some(train)) = self.trains.get_mut(t.index())
        {
            train.mass_dirty = true;
        }
        Some(&mut v.hold)
    }

    /// Every hold in a train, head first, for loading and unloading.
    pub fn train_holds_mut(&mut self, id: TrainId) -> Option<impl Iterator<Item = (VehicleId, &mut CargoHold)>> {
        let train = self.trains.get_mut(id.index())?.as_mut()?;
        train.mass_dirty = true;
        let ids = &train.vehicles;
        let vehicles = &mut self.vehicles;
        // Vehicles of one train are distinct, so hand out each hold once.
        let mut wanted: Vec<(usize, usize)> = ids.iter().enumerate().map(|(o, v)| (v.index(), o)).collect();
        wanted.sort_unstable();
        let mut picked: Vec<(usize, VehicleId, &mut CargoHold)> = Vec::with_capacity(wanted.len());
        let mut w = wanted.iter().peekable();
        for (i, slot) in vehicles.iter_mut().enumerate() {
            if let Some(&&(vi, order)) = w.peek()
                && vi == i
            {
                w.next();
                if let Some(v) = slot.as_mut() {
                    picked.push((order, VehicleId(i as u32), &mut v.hold));
                }
            }
        }
        picked.sort_unstable_by_key(|p| p.0);
        Some(picked.into_iter().map(|(_, id, h)| (id, h)))
    }

    // ---- Trains ----------------------------------------------------------------------

    /// Makes a standing cut into a train, in place.
    pub fn form_train(&mut self, cut: CutId) -> Result<TrainId, RailError> {
        let extent = self.cut(cut).ok_or(RailError::NoSuchCut)?.extent.clone();
        self.ensure_units();
        let mut units = Vec::new();
        extent.units(&self.net, &mut units);
        if units.iter().any(|u| self.units[u.index()].train.is_some()) {
            return Err(RailError::Occupied);
        }
        let c = self.detach_cut(cut).expect("checked live cut");
        let id = TrainId(self.trains.len() as u32);
        for v in &c.vehicles {
            self.vehicles[v.index()].as_mut().expect("live vehicle").whereabouts = Whereabouts::Train(id);
        }
        self.trains.push(Some(Train {
            vehicles: c.vehicles,
            consist: Consist::default(),
            mass_dirty: true,
            trail: VecDeque::new(),
            odo: 0.0,
            v: 0.0,
            a: 0.0,
            t0: self.now,
            t1: self.now,
            generation: 0,
            held: VecDeque::new(),
            limit: 0.0,
            route: Vec::new(),
            route_idx: 0,
            route_stop: 0.0,
            destination: None,
            walk: (0, 0.0, 0.0),
            walk_switch: f64::NEG_INFINITY,
            walk_done: None,
            orders: Vec::new(),
            order_idx: 0,
            repeat: false,
            needs_plan: false,
            status: TrainStatus::Idle,
            at_location: None,
            held_since: 0.0,
            retry_at: f64::INFINITY,
            wait_until: 0.0,
            last_replan: f64::NEG_INFINITY,
            reported: false,
            line_closed: false,
            blocked_by: None,
            detour: None,
            yielding: Vec::new(),
            gave_way_to: Vec::new(),
            progress: 0,
            last_untangle: f64::NEG_INFINITY,
            gridlock_reported: false,
        }));
        self.refresh_consist(id);
        self.place(id, &extent, 0.0).expect("units were checked free");
        Ok(id)
    }

    /// Turns a standing train back into a cut, in place.
    pub fn dissolve_train(&mut self, id: TrainId) -> Result<CutId, RailError> {
        self.settle(id)?;
        let extent = self.extent_now(id).ok_or(RailError::NoSuchTrain)?;
        self.release_all(id);
        let train = self.trains[id.index()].take().expect("checked live train");
        let cut = CutId(self.cuts.len() as u32);
        for v in &train.vehicles {
            self.vehicles[v.index()].as_mut().expect("live vehicle").whereabouts = Whereabouts::Cut(cut);
        }
        self.cuts.push(Some(Cut { vehicles: train.vehicles, extent }));
        self.attach_cut(cut);
        Ok(cut)
    }

    /// Gives a train new orders, replacing the old. With `repeat`, it starts again from
    /// the first order after the last.
    pub fn set_orders(&mut self, id: TrainId, orders: Vec<Order>, repeat: bool) -> Result<(), RailError> {
        let now = self.now;
        let train = self.train_mut(id)?;
        train.orders = orders;
        train.order_idx = 0;
        train.repeat = repeat;
        train.needs_plan = true;
        train.detour = None;
        train.yielding.clear();
        train.progress = train.progress.wrapping_add(1);
        self.schedule(id, now);
        Ok(())
    }

    /// Ends a [`Order::WaitForRelease`] (or a timed wait early).
    pub fn release(&mut self, id: TrainId) -> Result<(), RailError> {
        let now = self.now;
        let train = self.train_mut(id)?;
        if matches!(train.status, TrainStatus::WaitingForRelease | TrainStatus::Waiting) {
            train.order_idx += 1;
            train.needs_plan = true;
            self.schedule(id, now);
        }
        Ok(())
    }

    /// Couples a standing train to a cut whose end is within reach of either of the
    /// train's ends. The train closes the gap; the cut's vehicles do not move.
    pub fn couple(&mut self, id: TrainId, cut: CutId) -> Result<(), RailError> {
        self.settle(id)?;
        let train_ext = self.extent_now(id).ok_or(RailError::NoSuchTrain)?;
        let c = self.cut(cut).ok_or(RailError::NoSuchCut)?;
        let (cut_ext, cut_vehicles) = (c.extent.clone(), c.vehicles.clone());
        let reach = self.rules.couple_reach;
        let net = &self.net;
        let train_vehicles = self.trains[id.index()].as_ref().expect("live").vehicles.clone();
        let train_len = train_ext.length();
        let cut_len = cut_ext.length();
        // Try the train's front, then its rear (by looking at the train reversed).
        let mut found = None;
        for at_front in [true, false] {
            let t = if at_front { train_ext.clone() } else { train_ext.reversed(net) };
            for flip in [false, true] {
                let c = if flip { cut_ext.reversed(net) } else { cut_ext.clone() };
                if let Some(bridge) = bridge(net, &t, &c, reach) {
                    let joined = t.join(&bridge).join(&c);
                    let (front, _) = joined.split(train_len + cut_len).unwrap_or((joined.clone(), Extent::default()));
                    let mut cv = cut_vehicles.clone();
                    if flip {
                        cv.reverse();
                    }
                    let (ext, vehicles) = if at_front {
                        (front, cv.into_iter().chain(train_vehicles.iter().copied()).collect::<Vec<_>>())
                    } else {
                        let mut v: Vec<VehicleId> = train_vehicles.to_vec();
                        cv.reverse();
                        v.extend(cv);
                        (front.reversed(net), v)
                    };
                    found = Some((ext, vehicles));
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }
        let (extent, vehicles) = found.ok_or(RailError::NotAdjacent)?;
        // The gap closed must not be anyone else's track.
        let mut units = Vec::new();
        extent.units(&self.net, &mut units);
        if units.iter().any(|u| self.units[u.index()].train.is_some_and(|t| t != id)) {
            return Err(RailError::Occupied);
        }
        let c = self.detach_cut(cut).expect("checked live cut");
        let n = c.vehicles.len();
        for v in &c.vehicles {
            self.vehicles[v.index()].as_mut().expect("live vehicle").whereabouts = Whereabouts::Train(id);
        }
        let odo = self.trains[id.index()].as_ref().expect("live").odo;
        self.release_all(id);
        let train = self.trains[id.index()].as_mut().expect("live");
        train.vehicles = vehicles;
        train.mass_dirty = true;
        self.refresh_consist(id);
        self.place(id, &extent, odo + reach + 1.0).expect("units were checked free");
        let now = self.now;
        let train = self.trains[id.index()].as_mut().expect("live");
        if train.destination == Some(Destination::Couple(cut)) {
            train.order_idx += 1;
        }
        train.needs_plan = true;
        self.push_event(Event::Coupled { train: id, cut, vehicles: n });
        self.schedule(id, now);
        Ok(())
    }

    /// Splits a standing train between vehicles `at - 1` and `at` (counted from the
    /// head). The part named by `keep` stays a train; the other becomes a standing cut.
    pub fn uncouple(&mut self, id: TrainId, at: usize, keep: Keep) -> Result<CutId, RailError> {
        self.settle(id)?;
        let extent = self.extent_now(id).ok_or(RailError::NoSuchTrain)?;
        let train = self.trains[id.index()].as_ref().expect("checked live");
        if at == 0 || at >= train.vehicles.len() {
            return Err(RailError::BadIndex);
        }
        let front_len: f64 = train.vehicles[..at]
            .iter()
            .map(|v| self.kinds[self.vehicles[v.index()].as_ref().expect("live").kind.index()].length)
            .sum();
        let (front_ext, rear_ext) = extent.split(front_len).ok_or(RailError::BadIndex)?;
        let odo = train.odo;
        let mut vehicles = train.vehicles.clone();
        let rest = vehicles.split_off(at);
        let (train_ext, train_vs, cut_ext, cut_vs, head_odo) = match keep {
            Keep::Front => (front_ext, vehicles, rear_ext, rest, odo),
            Keep::Rear => (rear_ext, rest, front_ext, vehicles, odo - front_len),
        };
        let cut = CutId(self.cuts.len() as u32);
        let n = cut_vs.len();
        for v in &cut_vs {
            self.vehicles[v.index()].as_mut().expect("live vehicle").whereabouts = Whereabouts::Cut(cut);
        }
        self.cuts.push(Some(Cut { vehicles: cut_vs, extent: cut_ext }));
        self.release_all(id);
        self.attach_cut(cut);
        let train = self.trains[id.index()].as_mut().expect("live");
        train.vehicles = train_vs;
        train.mass_dirty = true;
        train.needs_plan = true;
        self.refresh_consist(id);
        self.place(id, &train_ext, head_odo).expect("the train's own units");
        self.push_event(Event::Uncoupled { train: id, cut, vehicles: n });
        let now = self.now;
        self.schedule(id, now);
        Ok(cut)
    }

    pub(crate) fn train_mut(&mut self, id: TrainId) -> Result<&mut Train, RailError> {
        self.trains.get_mut(id.index()).and_then(Option::as_mut).ok_or(RailError::NoSuchTrain)
    }

    pub(crate) fn push_event(&mut self, event: Event) {
        self.events.push(Timed { time: GameTime(self.now.floor() as i64), event });
    }

    /// Brings a train's state up to now and checks it is standing.
    fn settle(&mut self, id: TrainId) -> Result<(), RailError> {
        let train = self.trains.get(id.index()).and_then(Option::as_ref).ok_or(RailError::NoSuchTrain)?;
        let (odo, v) = train.state_at(self.now);
        if v > 1e-6 || (odo - train.odo).abs() > 1e-6 || train.a.abs() > 1e-12 {
            return Err(RailError::NotStopped);
        }
        Ok(())
    }

    pub(crate) fn refresh_consist(&mut self, id: TrainId) {
        let Some(Some(train)) = self.trains.get_mut(id.index()) else { return };
        let (vehicles, kinds, catalog) = (&self.vehicles, &self.kinds, &self.catalog);
        let c = Consist::of(
            train.vehicles.iter().map(|v| {
                let vehicle = vehicles[v.index()].as_ref().expect("live vehicle");
                (&kinds[vehicle.kind.index()], vehicle.hold.tonnes(catalog))
            }),
            &self.rules,
        );
        train.consist = c;
        train.mass_dirty = false;
    }

    // ---- Queries ---------------------------------------------------------------------

    pub fn trains(&self) -> impl Iterator<Item = TrainId> + '_ {
        self.trains
            .iter()
            .enumerate()
            .filter_map(|(i, t)| t.as_ref().map(|_| TrainId(i as u32)))
    }

    pub fn train_vehicles(&self, id: TrainId) -> Option<&[VehicleId]> {
        Some(&self.trains.get(id.index())?.as_ref()?.vehicles)
    }

    pub fn train_status(&self, id: TrainId) -> Option<TrainStatus> {
        Some(self.trains.get(id.index())?.as_ref()?.status)
    }

    /// m/s, now.
    pub fn train_speed(&self, id: TrainId) -> Option<f64> {
        let t = self.trains.get(id.index())?.as_ref()?;
        Some(t.state_at(self.now).1)
    }

    /// Mass including loads, tonnes.
    pub fn train_tonnes(&self, id: TrainId) -> Option<f64> {
        Some(self.trains.get(id.index())?.as_ref()?.consist.mass / 1000.0)
    }

    /// What a train can do as it now stands, loads included.
    pub fn train_consist(&self, id: TrainId) -> Option<Consist> {
        let train = self.trains.get(id.index())?.as_ref()?;
        let vehicle = |v: &VehicleId| {
            let vehicle = self.vehicles[v.index()].as_ref().expect("live vehicle");
            (&self.kinds[vehicle.kind.index()], vehicle.hold.tonnes(&self.catalog))
        };
        Some(Consist::of(train.vehicles.iter().map(vehicle), &self.rules))
    }

    /// What a train of these kinds, each with so many tonnes of load, could do.
    pub fn consist(&self, vehicles: &[(KindId, f64)]) -> Result<Consist, RailError> {
        if vehicles.iter().any(|(k, _)| self.kind(*k).is_none()) {
            return Err(RailError::NoSuchKind);
        }
        Ok(Consist::of(vehicles.iter().map(|&(k, load)| (&self.kinds[k.index()], load)), &self.rules))
    }

    /// The location a train is standing at, if it arrived at one and has not left.
    pub fn stopped_at(&self, id: TrainId) -> Option<LocationId> {
        let t = self.trains.get(id.index())?.as_ref()?;
        if t.is_stopped() { t.at_location } else { None }
    }

    /// The track the train stands on now.
    pub fn train_extent(&self, id: TrainId) -> Option<Extent> {
        self.extent_now(id)
    }

    /// Appends the place of every vehicle in the given trains, as of now.
    pub fn train_vehicle_places(&self, trains: &[TrainId], out: &mut Vec<VehiclePlace>) {
        for &id in trains {
            if let (Some(ext), Some(t)) = (self.extent_now(id), self.trains[id.index()].as_ref()) {
                self.places_along(&ext, &t.vehicles, out);
            }
        }
    }

    /// Appends the place of every vehicle in the given cuts.
    pub fn cut_vehicle_places(&self, cuts: &[CutId], out: &mut Vec<VehiclePlace>) {
        for &id in cuts {
            if let Some(c) = self.cut(id) {
                self.places_along(&c.extent, &c.vehicles, out);
            }
        }
    }

    fn places_along(&self, ext: &Extent, vehicles: &[VehicleId], out: &mut Vec<VehiclePlace>) {
        let mut back = 0.0;
        for &v in vehicles {
            let len = self.kinds[self.vehicles[v.index()].as_ref().expect("live").kind.index()].length;
            if let Some((de, pos)) = ext.point_behind_head(back + len / 2.0) {
                let e = self.net.edge(de.edge).expect("live edge");
                out.push(VehiclePlace { vehicle: v, edge: de.edge, offset: e.offset(de.dir, pos), dir: de.dir });
            }
            back += len;
        }
    }

    /// Events since the last call.
    pub fn drain_events(&mut self) -> std::vec::Drain<'_, Timed> {
        self.events.drain(..)
    }
}

/// The short stretch of track joining the head of `t` to the tail of `c`, if they are
/// within `reach` of each other along the track.
fn bridge(net: &Network, t: &Extent, c: &Extent, reach: f64) -> Option<Extent> {
    let (hde, hpos) = t.head()?;
    let (cde, cpos) = c.tail()?;
    if hde == cde {
        let gap = cpos - hpos;
        return (gap >= -1e-3 && gap <= reach).then(|| Extent {
            pieces: vec![Piece { de: hde, from: hpos, to: cpos.max(hpos) }],
        });
    }
    let len = net.length(hde);
    let (_, mut next) = net.next(hde);
    let gap = len - hpos + cpos;
    (next.any(|n| n == cde) && gap <= reach).then(|| Extent {
        pieces: vec![Piece { de: hde, from: hpos, to: len }, Piece { de: cde, from: 0.0, to: cpos }],
    })
}

#[cfg(test)]
mod tests {
    use super::Wake;

    #[test]
    fn wake_ups_pop_earliest_first_and_unpack_intact() {
        let mut heap = std::collections::BinaryHeap::new();
        for (t, id) in [(5.5, 1), (-2.0, 7), (5.5, 0), (1e9, 3), (0.0, 2)] {
            heap.push(Wake::new(t, id, 9));
        }
        let order: Vec<(f64, u32)> = std::iter::from_fn(|| heap.pop()).map(|w| (w.time(), w.train())).collect();
        assert_eq!(order, vec![(-2.0, 7), (0.0, 2), (5.5, 0), (5.5, 1), (1e9, 3)]);
        assert_eq!(Wake::new(3.0, 4, 77).generation(), 77);
    }
}
