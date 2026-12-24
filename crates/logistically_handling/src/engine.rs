//! The working of vehicles and containers within one simulation step: which machine
//! takes which vehicle, how much it moves, and, for vehicles left untouched, why.
//!
//! Every move takes from one place and puts the same amount in another; anything that
//! does not fit goes back where it came from. That is what keeps the books balanced.
use crate::container::{ContainerId, ContainerJob, ContainerLocation, Containers, Pick, whole_boxes};
use crate::equipment::{EquipmentSpec, Fittings, Machine};
use crate::store::{Store, StoreId, StoreKind};
use crate::terminal::{Berth, BerthReport, BerthStatus, Blocked, Order, Spot, Terminal, TerminalId};
use crate::tuning::{EPS, MAX_POSITIONS, TICK_SECONDS};
use logistically_core::{CargoHold, Catalog, CommodityId, GameTime, Handling, StockId, Stocks, VehicleId};

/// A box lift needs this much room; a hair under one absorbs floating-point dust.
const ONE_BOX: f64 = 1.0 - 1e-6;

pub(crate) struct Ctx<'a> {
    pub stocks: &'a mut Stocks,
    pub catalog: &'a Catalog,
    pub stores: &'a [Store],
    pub containers: &'a mut Containers,
    /// The container commodity, if one is set.
    pub boxes: Option<CommodityId>,
    pub containers_unlocked: bool,
    pub cost_cents: &'a mut f64,
}

/// What an order still asks of a hold.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Want {
    Done,
    Refused(CommodityId),
    Locked,
    Load { commodity: CommodityId, limit: f64 },
    Unload { filter: Option<CommodityId> },
    LiftOn { pick: Pick },
    LiftOff { pick: Pick },
}

/// One thing a machine can do next.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    Load { commodity: CommodityId, stock: StockId, limit: f64 },
    /// `limit` is what the hold has of it.
    Unload { commodity: CommodityId, stock: StockId, limit: f64 },
    LiftOn { store: StoreId, stock: StockId, container: Option<ContainerId> },
    LiftOff { store: StoreId, stock: StockId, container: Option<ContainerId> },
}

impl Ctx<'_> {
    fn kind(&self, store: StoreId) -> StoreKind {
        self.stores[store.index()].kind
    }

    fn compartment(&self, store: StoreId, commodity: CommodityId) -> Option<StockId> {
        self.stores[store.index()].compartment_of(commodity)
    }

    /// Same as [`CargoHold::room_for`], in one pass over the load (same sums in the same
    /// order, so the same answer): this is the hottest question in the simulation.
    fn room(&self, hold: &CargoHold, commodity: CommodityId) -> f64 {
        let def = self.catalog.get(commodity);
        if !hold.accepts.contains(def.handling) {
            return 0.0;
        }
        let (mut tonnes, mut cubic) = (0.0, 0.0);
        for &(c, q) in &hold.load {
            let d = self.catalog.get(c);
            tonnes += q * d.tonnes_per_unit;
            cubic += q * d.cubic_metres_per_unit;
        }
        let by_mass = if def.tonnes_per_unit > 0.0 {
            (hold.max_tonnes - tonnes) / def.tonnes_per_unit
        } else {
            f64::INFINITY
        };
        let by_volume = if def.cubic_metres_per_unit > 0.0 {
            (hold.max_cubic_metres - cubic) / def.cubic_metres_per_unit
        } else {
            f64::INFINITY
        };
        by_mass.min(by_volume).max(0.0)
    }

    fn unloadable(&self, commodity: CommodityId, quantity: f64, filter: Option<CommodityId>) -> bool {
        quantity > EPS && filter.is_none_or(|f| f == commodity) && Some(commodity) != self.boxes
    }

    pub(crate) fn want(&self, order: &Order, hold: &CargoHold, vehicle: VehicleId) -> Want {
        match *order {
            Order::Hold => Want::Done,
            Order::Load { commodity, until } => {
                let class = self.catalog.get(commodity).handling;
                if !hold.accepts.contains(class) {
                    return Want::Refused(commodity);
                }
                let limit = (until - hold.amount(commodity)).min(self.room(hold, commodity));
                if limit > EPS {
                    Want::Load { commodity, limit }
                } else {
                    Want::Done
                }
            }
            Order::Unload { commodity } => {
                if hold.load.iter().any(|&(c, q)| self.unloadable(c, q, commodity)) {
                    Want::Unload { filter: commodity }
                } else {
                    Want::Done
                }
            }
            Order::LiftOn { pick, until } => {
                let Some(b) = self.boxes.filter(|_| self.containers_unlocked) else {
                    return Want::Locked;
                };
                if !hold.accepts.contains(Handling::Container) {
                    return Want::Refused(b);
                }
                if whole_boxes(hold.amount(b)) >= until || hold.room_for(b, self.catalog) < ONE_BOX {
                    Want::Done
                } else {
                    Want::LiftOn { pick }
                }
            }
            Order::LiftOff { pick } => {
                let Some(b) = self.boxes.filter(|_| self.containers_unlocked) else {
                    return Want::Locked;
                };
                if self.vehicle_box(vehicle, hold, b, pick).is_some() {
                    Want::LiftOff { pick }
                } else {
                    Want::Done
                }
            }
        }
    }

    /// A box on the vehicle that `pick` wants: `Some(Some(id))` for a known box,
    /// `Some(None)` for an anonymous one.
    fn vehicle_box(
        &self,
        vehicle: VehicleId,
        hold: &CargoHold,
        b: CommodityId,
        pick: Pick,
    ) -> Option<Option<ContainerId>> {
        if let Some(id) = self.containers.find_on_vehicle(vehicle, pick) {
            return Some(Some(id));
        }
        let known = self.containers.on_vehicle(vehicle).len() as u32;
        (pick.takes_anonymous() && whole_boxes(hold.amount(b)) > known).then_some(None)
    }

    /// A box in a stack that `pick` wants, as for [`Ctx::vehicle_box`].
    fn stack_box(&self, store: StoreId, stock: StockId, pick: Pick) -> Option<Option<ContainerId>> {
        if let Some(id) = self.containers.find_at_stack(store, pick) {
            return Some(Some(id));
        }
        let known = self.containers.at_stack(store).len() as u32;
        (pick.takes_anonymous() && whole_boxes(self.stocks.get(stock).quantity) > known).then_some(None)
    }

    /// The next thing machine `spec` could do for this vehicle, if anything.
    fn plan(
        &self,
        spec: &EquipmentSpec,
        staffing: f64,
        spot_stores: &[StoreId],
        want: Want,
        hold: &CargoHold,
        vehicle: VehicleId,
        fittings: Fittings,
    ) -> Option<Act> {
        if staffing <= 0.0 || (spec.needs_bottom_doors && !fittings.bottom_doors) {
            return None;
        }
        match want {
            Want::Done | Want::Refused(_) | Want::Locked => None,
            Want::Load { commodity, limit } => self.plan_load(spec, spot_stores, commodity, limit),
            Want::Unload { filter } => self.plan_unload(spec, spot_stores, hold, filter),
            Want::LiftOn { pick } => {
                if !spec.loads || !spec.lifts() {
                    return None;
                }
                let b = self.boxes?;
                spot_stores.iter().find_map(|&s| {
                    if self.kind(s) != StoreKind::ContainerStack || !spec.works_store(StoreKind::ContainerStack) {
                        return None;
                    }
                    let stock = self.compartment(s, b)?;
                    let container = self.stack_box(s, stock, pick)?;
                    Some(Act::LiftOn { store: s, stock, container })
                })
            }
            Want::LiftOff { pick } => {
                if !spec.unloads || !spec.lifts() {
                    return None;
                }
                let b = self.boxes?;
                let container = self.vehicle_box(vehicle, hold, b, pick)?;
                spot_stores.iter().find_map(|&s| {
                    if self.kind(s) != StoreKind::ContainerStack || !spec.works_store(StoreKind::ContainerStack) {
                        return None;
                    }
                    let stock = self.compartment(s, b)?;
                    (self.stocks.get(stock).room() >= ONE_BOX).then_some(Act::LiftOff { store: s, stock, container })
                })
            }
        }
    }

    fn plan_load(&self, spec: &EquipmentSpec, stores: &[StoreId], commodity: CommodityId, limit: f64) -> Option<Act> {
        let class = self.catalog.get(commodity).handling;
        if !spec.loads || !spec.handles(class) || spec.rate_per_hour <= 0.0 {
            return None;
        }
        stores.iter().find_map(|&s| {
            if !spec.works_store(self.kind(s)) {
                return None;
            }
            let stock = self.compartment(s, commodity)?;
            (self.stocks.get(stock).quantity > EPS).then_some(Act::Load { commodity, stock, limit })
        })
    }

    fn plan_unload(
        &self,
        spec: &EquipmentSpec,
        stores: &[StoreId],
        hold: &CargoHold,
        filter: Option<CommodityId>,
    ) -> Option<Act> {
        if !spec.unloads || spec.rate_per_hour <= 0.0 {
            return None;
        }
        hold.load.iter().find_map(|&(commodity, q)| {
            if !self.unloadable(commodity, q, filter) || !spec.handles(self.catalog.get(commodity).handling) {
                return None;
            }
            stores.iter().find_map(|&s| {
                if !spec.works_store(self.kind(s)) {
                    return None;
                }
                let stock = self.compartment(s, commodity)?;
                (self.stocks.get(stock).room() > EPS).then_some(Act::Unload { commodity, stock, limit: q })
            })
        })
    }

    /// Carries out `act` for up to `time_left` of a step. Returns the fraction of the
    /// step used, units moved, and whether anything happened at all.
    fn execute(
        &mut self,
        machine: &mut Machine,
        staffing: f64,
        act: Act,
        hold: &mut CargoHold,
        vehicle: Option<VehicleId>,
        time_left: f64,
    ) -> (f64, f64, bool) {
        match act {
            Act::Load { commodity, stock, limit } => {
                self.bulk(machine.spec(), staffing, hold, commodity, stock, Some(limit), time_left)
            }
            Act::Unload { commodity, stock, .. } => {
                self.bulk(machine.spec(), staffing, hold, commodity, stock, None, time_left)
            }
            Act::LiftOn { .. } | Act::LiftOff { .. } => self.lift(machine, staffing, act, hold, vehicle, time_left),
        }
    }

    /// Loose cargo: moves at the machine's rate, in this commodity's units.
    #[allow(clippy::too_many_arguments)]
    fn bulk(
        &mut self,
        spec: &EquipmentSpec,
        staffing: f64,
        hold: &mut CargoHold,
        commodity: CommodityId,
        stock: StockId,
        limit: Option<f64>,
        time_left: f64,
    ) -> (f64, f64, bool) {
        let def = self.catalog.get(commodity);
        let per_step = spec.measure.to_units(spec.rate_per_hour, def) * staffing * TICK_SECONDS as f64 / 3600.0;
        if per_step <= 0.0 {
            return (0.0, 0.0, false);
        }
        let cap = per_step * time_left;
        let moved = match limit {
            Some(limit) => load_within_room(self.stocks, hold, commodity, stock, cap.min(limit)),
            None => unload(self.stocks, self.catalog, hold, commodity, stock, cap),
        };
        (moved / per_step, moved, moved > 0.0)
    }

    /// Boxes: whole lifts, each taking `1 / lifts_per_hour`. A lift part-done at the
    /// end of a step carries on in the next.
    fn lift(
        &mut self,
        machine: &mut Machine,
        staffing: f64,
        act: Act,
        hold: &mut CargoHold,
        vehicle: Option<VehicleId>,
        time_left: f64,
    ) -> (f64, f64, bool) {
        let per_step = machine.spec().lifts_per_hour * staffing * TICK_SECONDS as f64 / 3600.0;
        let (Some(b), Some(vehicle)) = (self.boxes, vehicle) else {
            return (0.0, 0.0, false);
        };
        if per_step <= 0.0 {
            return (0.0, 0.0, false);
        }
        let to_finish = ((1.0 - machine.lift_progress) / per_step).max(0.0);
        if to_finish > time_left {
            machine.lift_progress += per_step * time_left;
            return (time_left, 0.0, true);
        }
        machine.lift_progress = 0.0;
        let moved = match act {
            Act::LiftOn { store, stock, container } => {
                let moved = load(self.stocks, self.catalog, hold, b, stock, 1.0);
                let id = container.unwrap_or_else(|| self.containers.commission(store));
                self.containers.place(id, ContainerLocation::Vehicle(vehicle));
                moved
            }
            Act::LiftOff { store, stock, container } => {
                let moved = unload(self.stocks, self.catalog, hold, b, stock, 1.0);
                match container {
                    Some(id) => self.containers.place(id, ContainerLocation::Stack(store)),
                    None => {
                        self.containers.commission(store);
                    }
                }
                moved
            }
            Act::Load { .. } | Act::Unload { .. } => 0.0,
        };
        (to_finish, moved, true)
    }

    /// Why a vehicle that no machine took this step is not being worked.
    pub(crate) fn diagnose(&self, spot: &Spot, staffing: f64, berth: &Berth) -> BerthStatus {
        match self.want(&berth.order, berth.hold, berth.vehicle) {
            Want::Done => BerthStatus::Done,
            Want::Refused(commodity) => BerthStatus::Blocked(Blocked::HoldRefuses { commodity }),
            Want::Locked => BerthStatus::Blocked(Blocked::ContainersLocked),
            Want::Load { commodity, .. } => {
                to_status(self.bulk_reason(spot, staffing, berth.fittings, commodity, true))
            }
            Want::Unload { filter } => {
                let mut first = None;
                for &(c, q) in &berth.hold.load {
                    if !self.unloadable(c, q, filter) {
                        continue;
                    }
                    match self.bulk_reason(spot, staffing, berth.fittings, c, false) {
                        Ok(()) => return BerthStatus::Waiting,
                        Err(b) => {
                            first.get_or_insert(b);
                        }
                    }
                }
                first.map_or(BerthStatus::Done, BerthStatus::Blocked)
            }
            Want::LiftOn { pick } => to_status(self.lift_reason(spot, staffing, pick, true)),
            Want::LiftOff { pick } => to_status(self.lift_reason(spot, staffing, pick, false)),
        }
    }

    fn bulk_reason(
        &self,
        spot: &Spot,
        staffing: f64,
        fittings: Fittings,
        commodity: CommodityId,
        loading: bool,
    ) -> Result<(), Blocked> {
        let class = self.catalog.get(commodity).handling;
        let with: Vec<(StoreId, StockId)> = spot
            .stores
            .iter()
            .filter_map(|&s| self.compartment(s, commodity).map(|k| (s, k)))
            .collect();
        if with.is_empty() {
            return Err(Blocked::NoStore { commodity });
        }
        let capable: Vec<&EquipmentSpec> = spot
            .machines
            .iter()
            .map(Machine::spec)
            .filter(|e| (if loading { e.loads } else { e.unloads }) && e.handles(class) && e.rate_per_hour > 0.0)
            .collect();
        if capable.is_empty() {
            return Err(Blocked::NoEquipment { handling: class });
        }
        let fitted: Vec<&EquipmentSpec> = capable
            .into_iter()
            .filter(|e| !e.needs_bottom_doors || fittings.bottom_doors)
            .collect();
        if fitted.is_empty() {
            return Err(Blocked::WagonNotFitted);
        }
        let reach: Vec<(StoreId, StockId)> = with
            .iter()
            .copied()
            .filter(|&(s, _)| fitted.iter().any(|e| e.works_store(self.kind(s))))
            .collect();
        let Some(&(first, _)) = reach.first() else {
            return Err(Blocked::NoEquipmentForStore { store: with[0].0 });
        };
        let ready = reach.iter().any(|&(_, k)| {
            let stock = self.stocks.get(k);
            if loading { stock.quantity > EPS } else { stock.room() > EPS }
        });
        if !ready {
            return Err(if loading {
                Blocked::StoreEmpty { store: first }
            } else {
                Blocked::StoreFull { store: first }
            });
        }
        if staffing <= 0.0 {
            return Err(Blocked::NoStaff);
        }
        Ok(())
    }

    fn lift_reason(
        &self,
        spot: &Spot,
        staffing: f64,
        pick: Pick,
        on: bool,
    ) -> Result<(), Blocked> {
        let Some(b) = self.boxes else {
            return Err(Blocked::ContainersLocked);
        };
        let stacks: Vec<(StoreId, StockId)> = spot
            .stores
            .iter()
            .filter(|&&s| self.kind(s) == StoreKind::ContainerStack)
            .filter_map(|&s| self.compartment(s, b).map(|k| (s, k)))
            .collect();
        if stacks.is_empty() {
            return Err(Blocked::NoStore { commodity: b });
        }
        let capable: Vec<&EquipmentSpec> = spot
            .machines
            .iter()
            .map(Machine::spec)
            .filter(|e| e.lifts() && if on { e.loads } else { e.unloads })
            .collect();
        if capable.is_empty() {
            return Err(Blocked::NoEquipment {
                handling: Handling::Container,
            });
        }
        if !capable.iter().any(|e| e.works_store(StoreKind::ContainerStack)) {
            return Err(Blocked::NoEquipmentForStore { store: stacks[0].0 });
        }
        if on {
            if !stacks.iter().any(|&(s, k)| self.stack_box(s, k, pick).is_some()) {
                return Err(Blocked::NoContainer);
            }
        } else if !stacks.iter().any(|&(_, k)| self.stocks.get(k).room() >= ONE_BOX) {
            return Err(Blocked::StoreFull { store: stacks[0].0 });
        }
        if staffing <= 0.0 {
            return Err(Blocked::NoStaff);
        }
        Ok(())
    }

    /// The next thing machine `spec` could do for the vehicle at a berth, if anything.
    fn plan_berth(&self, spec: &EquipmentSpec, staffing: f64, stores: &[StoreId], b: &Berth) -> Option<Act> {
        let want = self.want(&b.order, b.hold, b.vehicle);
        self.plan(spec, staffing, stores, want, b.hold, b.vehicle, b.fittings)
    }

    /// One step of work at one spot. `group` indexes the berths standing at it, in
    /// position order (at most [`MAX_POSITIONS`] of them).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn work_spot(
        &mut self,
        spot: &mut Spot,
        staffing: f64,
        berths: &mut [Berth],
        group: &[usize],
        reports: &mut [BerthReport],
        worked: &mut [bool],
        t0: GameTime,
    ) {
        let n = group.len().min(MAX_POSITIONS);
        let bit = |k: usize| 1u128 << k;
        let at = |berths: &[Berth], v: u32| group[..n].iter().position(|&i| berths[i].vehicle.0 == v);
        // A machine keeps the vehicle it was working, so the others leave it alone.
        let mut claimed = 0u128;
        let mut start = [None; 8];
        for (mi, m) in spot.machines.iter_mut().enumerate() {
            let k = m.current.and_then(|v| at(berths, v));
            match k {
                Some(k) => claimed |= bit(k),
                None => m.current = None,
            }
            if let Some(slot) = start.get_mut(mi) {
                *slot = k;
            }
        }
        let tick = TICK_SECONDS as f64;
        for mi in 0..spot.machines.len() {
            let spec = spot.machines[mi].spec();
            let mut tried = 0u128;
            let mut time_left = 1.0;
            let mut busy = false;
            let mut current = match start.get(mi) {
                Some(&k) => k,
                None => spot.machines[mi].current.and_then(|v| at(berths, v)),
            };
            for _ in 0..(2 * n + 4) {
                if time_left <= EPS {
                    break;
                }
                let mut choice = None;
                if let Some(k) = current {
                    choice = self.plan_berth(spec, staffing, &spot.stores, &berths[group[k]]).map(|a| (k, a));
                    if choice.is_none() {
                        claimed &= !bit(k);
                        current = None;
                    }
                }
                if choice.is_none() {
                    choice = (0..n)
                        .filter(|&k| (claimed | tried) & bit(k) == 0)
                        .find_map(|k| self.plan_berth(spec, staffing, &spot.stores, &berths[group[k]]).map(|a| (k, a)));
                }
                let Some((k, act)) = choice else { break };
                let i = group[k];
                claimed |= bit(k);
                current = Some(k);
                let vehicle = berths[i].vehicle;
                let (used, moved, progressed) =
                    self.execute(&mut spot.machines[mi], staffing, act, berths[i].hold, Some(vehicle), time_left);
                if !progressed {
                    tried |= bit(k);
                    claimed &= !bit(k);
                    current = None;
                    continue;
                }
                busy = true;
                worked[i] = true;
                time_left -= used;
                reports[i].moved += moved;
                // Stopped by its own budget well short of the limit: certainly not
                // finished, so skip asking.
                let short = match act {
                    Act::Load { limit, .. } | Act::Unload { limit, .. } => moved < limit - 2.0 * EPS,
                    _ => false,
                };
                if time_left <= EPS && short {
                    continue;
                }
                let b = &berths[i];
                if self.want(&b.order, b.hold, b.vehicle) == Want::Done {
                    let at = t0.0 as f64 + tick * (1.0 - time_left).clamp(0.0, 1.0);
                    reports[i].finished_at = Some(GameTime(at.round() as i64));
                    current = None;
                }
            }
            spot.machines[mi].current = current.map(|k| berths[group[k]].vehicle.0);
            if !busy {
                spot.machines[mi].lift_progress = 0.0;
            } else if spec.operating_cost_per_hour.0 != 0 {
                *self.cost_cents += spec.operating_cost_per_hour.0 as f64 * (1.0 - time_left) * tick / 3600.0;
            }
        }
    }

    fn job_done(&self, job: &ContainerJob) -> bool {
        let Some(c) = self.containers.get(job.container()) else {
            return true;
        };
        match *job {
            ContainerJob::Stuff { commodity, until, .. } => {
                (until - c.hold.amount(commodity)).min(c.hold.room_for(commodity, self.catalog)) <= EPS
            }
            ContainerJob::Strip { .. } => c.hold.is_empty(),
        }
    }

    fn plan_job(&self, spec: &EquipmentSpec, staffing: f64, terminal_stores: &[StoreId], job: &ContainerJob) -> Option<Act> {
        if staffing <= 0.0 || self.job_done(job) {
            return None;
        }
        let c = self.containers.get(job.container())?;
        // The box must still stand in one of this terminal's stacks.
        let ContainerLocation::Stack(at) = c.location else {
            return None;
        };
        if !terminal_stores.contains(&at) || !terminal_stores.contains(&job.store()) {
            return None;
        }
        match *job {
            ContainerJob::Stuff { commodity, until, store, .. } => {
                let limit = (until - c.hold.amount(commodity)).min(c.hold.room_for(commodity, self.catalog));
                self.plan_load(spec, &[store], commodity, limit)
            }
            ContainerJob::Strip { store, .. } => self.plan_unload(spec, &[store], &c.hold, None),
        }
    }

    /// One step of stuffing and stripping in a terminal's yard.
    pub(crate) fn work_yard(&mut self, id: TerminalId, terminal: &mut Terminal, finished: &mut Vec<(TerminalId, ContainerId)>) {
        let Terminal {
            yard,
            jobs,
            stores,
            staffing,
            ..
        } = terminal;
        let staffing = *staffing;
        let tick = TICK_SECONDS as f64;
        let mut claimed = vec![false; jobs.len()];
        for m in yard.iter_mut() {
            match m.current.and_then(|c| jobs.iter().position(|j| j.container().0 == c)) {
                Some(k) => claimed[k] = true,
                None => m.current = None,
            }
        }
        for m in yard.iter_mut() {
            let spec = m.spec();
            let mut time_left = 1.0;
            let mut busy = false;
            let mut tried = vec![false; jobs.len()];
            for _ in 0..(2 * jobs.len() + 4) {
                if time_left <= EPS {
                    break;
                }
                let current = m.current.and_then(|c| jobs.iter().position(|j| j.container().0 == c));
                let mut choice = current.and_then(|k| self.plan_job(spec, staffing, stores, &jobs[k]).map(|a| (k, a)));
                if choice.is_none() {
                    if let Some(k) = current {
                        claimed[k] = false;
                    }
                    m.current = None;
                    choice = (0..jobs.len())
                        .filter(|&k| !claimed[k] && !tried[k])
                        .find_map(|k| self.plan_job(spec, staffing, stores, &jobs[k]).map(|a| (k, a)));
                }
                let Some((k, act)) = choice else { break };
                claimed[k] = true;
                let cid = jobs[k].container();
                m.current = Some(cid.0);
                // The container's hold is taken out of the registry while it is worked
                // so the registry and the stock book can both be borrowed.
                let mut hold = std::mem::take(&mut self.containers.get_mut(cid).expect("planned").hold);
                let (used, _, progressed) = self.execute(m, staffing, act, &mut hold, None, time_left);
                self.containers.get_mut(cid).expect("planned").hold = hold;
                if !progressed {
                    tried[k] = true;
                    claimed[k] = false;
                    m.current = None;
                    continue;
                }
                busy = true;
                time_left -= used;
                if self.job_done(&jobs[k]) {
                    m.current = None;
                }
            }
            if busy && spec.operating_cost_per_hour.0 != 0 {
                *self.cost_cents += spec.operating_cost_per_hour.0 as f64 * (1.0 - time_left) * tick / 3600.0;
            }
        }
        let mut k = 0;
        while k < jobs.len() {
            if self.job_done(&jobs[k]) {
                let cid = jobs[k].container();
                if let Some(c) = self.containers.get_mut(cid) {
                    c.job_pending = false;
                }
                finished.push((id, cid));
                jobs.remove(k);
            } else {
                k += 1;
            }
        }
    }
}

fn to_status(r: Result<(), Blocked>) -> BerthStatus {
    match r {
        Ok(()) => BerthStatus::Waiting,
        Err(b) => BerthStatus::Blocked(b),
    }
}

/// Moves up to `max` from a stock into a hold; whatever the hold refuses goes back.
pub(crate) fn load(
    stocks: &mut Stocks,
    catalog: &Catalog,
    hold: &mut CargoHold,
    commodity: CommodityId,
    stock: StockId,
    max: f64,
) -> f64 {
    let taken = stocks.take(stock, max);
    let put = hold.put(commodity, taken, catalog);
    if put < taken {
        stocks.put(stock, taken - put);
    }
    put
}

/// As [`load`], for a quantity already known to fit the hold (it is within the limit
/// worked out from the hold's room this step), so the room need not be worked out again.
fn load_within_room(stocks: &mut Stocks, hold: &mut CargoHold, commodity: CommodityId, stock: StockId, max: f64) -> f64 {
    let taken = stocks.take(stock, max);
    if taken > 0.0 {
        match hold.load.iter_mut().find(|(c, _)| *c == commodity) {
            Some((_, q)) => *q += taken,
            None => hold.load.push((commodity, taken)),
        }
    }
    taken
}

/// Moves up to `max` from a hold into a stock; whatever the stock refuses goes back.
/// A remainder too small to matter is taken too, so no dust is left to be dropped.
pub(crate) fn unload(
    stocks: &mut Stocks,
    catalog: &Catalog,
    hold: &mut CargoHold,
    commodity: CommodityId,
    stock: StockId,
    max: f64,
) -> f64 {
    let have = hold.amount(commodity);
    let mut amount = max.min(have);
    if have - amount <= EPS && stocks.get(stock).room() >= have {
        amount = have;
    }
    let taken = hold.take(commodity, amount);
    let put = stocks.put(stock, taken);
    if put < taken {
        hold.put(commodity, taken - put, catalog);
    }
    put
}
