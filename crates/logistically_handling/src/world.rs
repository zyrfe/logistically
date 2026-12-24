//! [`HandlingWorld`]: every store, terminal, link and container this crate owns, the
//! functions that build them, and [`HandlingWorld::advance`], which runs them forward.
//!
//! Time runs in fixed steps of [`TICK_SECONDS`] on a grid of absolute game time. A call
//! runs every whole step that ends at or before `now` and leaves the rest for the next
//! call, so the outcome is the same, to the bit, however the caller slices time (given
//! the same vehicles standing at the same spots). Within a step the order is fixed:
//! links, then terminals in id order, spots in order, machines in order.
use crate::container::{
    Container, ContainerId, ContainerJob, ContainerLocation, Containers, PoolCount, whole_boxes,
};
use crate::engine::{Ctx, Want};
use crate::equipment::{EquipmentKind, Machine, Place};
use crate::error::HandlingError;
use crate::link::{Link, LinkId, LinkKind};
use crate::store::{Store, StoreId, StoreKind, compartment_capacity};
use crate::terminal::{Berth, BerthReport, BerthStatus, Order, Report, Spot, SpotId, Terminal, TerminalId};
use crate::tuning::{CONTAINER_ACCEPTS, CONTAINERISATION_YEAR, EPS, MAX_POSITIONS, TICK_SECONDS};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use logistically_core::{CargoHold, Catalog, CommodityId, GameTime, Handling, Money, SiteId, Span, StockId, Stocks};

/// What has been invented. Set by whoever owns technology; this crate only reads it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Tech {
    pub year: i32,
    /// Containerisation unlocked early (by research or scenario), before its year.
    pub containerisation: bool,
}

impl Tech {
    pub fn new(year: i32) -> Self {
        Tech {
            year,
            containerisation: false,
        }
    }

    pub fn containers_unlocked(&self) -> bool {
        self.containerisation || self.year >= CONTAINERISATION_YEAR
    }

    fn allows(&self, year: i32, needs_containers: bool) -> Result<(), HandlingError> {
        if needs_containers && !self.containers_unlocked() {
            return Err(HandlingError::ContainersLocked);
        }
        // Containerisation unlocked by flag brings its own kit with it.
        if self.year < year && !(needs_containers && self.containerisation) {
            return Err(HandlingError::NotYetAvailable { year });
        }
        Ok(())
    }
}

/// Something built, and what it cost. The caller pays.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Built<T> {
    pub id: T,
    pub cost: Money,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HandlingWorld {
    clock: GameTime,
    tech: Tech,
    container_commodity: Option<CommodityId>,
    stores: Vec<Store>,
    terminals: Vec<Terminal>,
    links: Vec<Link>,
    containers: Containers,
    /// Operating costs not yet collected, in cents; fractions carry over.
    cost_cents: f64,
    /// One past the highest stock id this world refers to.
    stock_floor: usize,
    /// One past the highest commodity id this world refers to.
    commodity_floor: usize,
}

fn fraction(f: f64) -> Result<f64, HandlingError> {
    if (0.0..=1.0).contains(&f) {
        Ok(f)
    } else {
        Err(HandlingError::BadFraction(f))
    }
}

impl HandlingWorld {
    /// An empty world whose clock starts at the last step boundary at or before `start`.
    pub fn new(start: GameTime, tech: Tech) -> Self {
        HandlingWorld {
            clock: GameTime(start.0.div_euclid(TICK_SECONDS) * TICK_SECONDS),
            tech,
            container_commodity: None,
            stores: Vec::new(),
            terminals: Vec::new(),
            links: Vec::new(),
            containers: Containers::default(),
            cost_cents: 0.0,
            stock_floor: 0,
            commodity_floor: 0,
        }
    }

    /// The end of the last step run. Up to one step behind the latest `now`.
    pub fn clock(&self) -> GameTime {
        self.clock
    }

    pub fn tech(&self) -> Tech {
        self.tech
    }

    pub fn set_tech(&mut self, tech: Tech) {
        self.tech = tech;
    }

    /// Names the commodity that is an empty container box (counted in pieces, handled
    /// as `Container`). Needed before any container work.
    pub fn set_container_commodity(&mut self, commodity: CommodityId, catalog: &Catalog) -> Result<(), HandlingError> {
        if commodity.index() >= catalog.len() {
            return Err(HandlingError::NoSuchCommodity(commodity));
        }
        let class = catalog.get(commodity).handling;
        if class != Handling::Container {
            return Err(HandlingError::Unsuitable(class));
        }
        self.container_commodity = Some(commodity);
        self.commodity_floor = self.commodity_floor.max(commodity.index() + 1);
        Ok(())
    }

    pub fn container_commodity(&self) -> Option<CommodityId> {
        self.container_commodity
    }

    fn note_stock(&mut self, id: StockId) {
        self.stock_floor = self.stock_floor.max(id.index() + 1);
    }

    // ----- stores -----

    /// Builds a store of `kind` on `footprint_m2` square metres, with one compartment
    /// (a new stock in `stocks`) per commodity, sharing the capacity equally.
    pub fn build_store(
        &mut self,
        stocks: &mut Stocks,
        catalog: &Catalog,
        site: SiteId,
        kind: StoreKind,
        footprint_m2: f64,
        commodities: &[CommodityId],
    ) -> Result<Built<StoreId>, HandlingError> {
        let spec = kind.spec();
        self.tech.allows(spec.year, spec.needs_containerisation)?;
        if !(spec.min_footprint_m2..=spec.max_footprint_m2).contains(&footprint_m2) {
            return Err(HandlingError::BadFootprint {
                min_m2: spec.min_footprint_m2,
                max_m2: spec.max_footprint_m2,
            });
        }
        if commodities.is_empty() {
            return Err(HandlingError::BadCommodityList);
        }
        for (i, &c) in commodities.iter().enumerate() {
            if c.index() >= catalog.len() {
                return Err(HandlingError::NoSuchCommodity(c));
            }
            if commodities[..i].contains(&c) {
                return Err(HandlingError::BadCommodityList);
            }
            let class = catalog.get(c).handling;
            if !spec.suits(class) {
                return Err(HandlingError::Unsuitable(class));
            }
        }
        let compartments: Vec<StockId> = commodities
            .iter()
            .map(|&c| stocks.add(c, compartment_capacity(kind, footprint_m2, commodities.len(), c, catalog)))
            .collect();
        for &s in &compartments {
            self.note_stock(s);
        }
        for &c in commodities {
            self.commodity_floor = self.commodity_floor.max(c.index() + 1);
        }
        let id = StoreId(self.stores.len() as u32);
        self.stores.push(Store {
            kind,
            site,
            footprint_m2,
            compartments,
            commodities: commodities.to_vec(),
        });
        Ok(Built {
            id,
            cost: spec.cost(footprint_m2),
        })
    }

    pub fn store(&self, id: StoreId) -> Option<&Store> {
        self.stores.get(id.index())
    }

    pub fn stores(&self) -> &[Store] {
        &self.stores
    }

    // ----- terminals -----

    pub fn build_terminal(&mut self, site: SiteId) -> TerminalId {
        self.terminals.push(Terminal::new(site));
        TerminalId(self.terminals.len() as u32 - 1)
    }

    pub fn terminal(&self, id: TerminalId) -> Option<&Terminal> {
        self.terminals.get(id.index())
    }

    pub fn terminals(&self) -> &[Terminal] {
        &self.terminals
    }

    fn terminal_mut(&mut self, id: TerminalId) -> Result<&mut Terminal, HandlingError> {
        self.terminals.get_mut(id.index()).ok_or(HandlingError::NoSuchTerminal(id))
    }

    /// Makes a store part of a terminal (for its yard and container pool) without
    /// putting it at a spot.
    pub fn attach_store(&mut self, terminal: TerminalId, store: StoreId) -> Result<(), HandlingError> {
        if self.store(store).is_none() {
            return Err(HandlingError::NoSuchStore(store));
        }
        let t = self.terminal_mut(terminal)?;
        if !t.stores.contains(&store) {
            t.stores.push(store);
        }
        Ok(())
    }

    /// Adds a loading spot with room for `positions` vehicles, reaching `stores` (which
    /// are attached to the terminal too).
    pub fn add_spot(&mut self, terminal: TerminalId, positions: u16, stores: &[StoreId]) -> Result<SpotId, HandlingError> {
        if let Some(&bad) = stores.iter().find(|s| self.store(**s).is_none()) {
            return Err(HandlingError::NoSuchStore(bad));
        }
        if positions == 0 || usize::from(positions) > MAX_POSITIONS {
            return Err(HandlingError::PositionOutOfRange {
                terminal,
                spot: SpotId(0),
                position: 0,
            });
        }
        let t = self.terminal_mut(terminal)?;
        for &s in stores {
            if !t.stores.contains(&s) {
                t.stores.push(s);
            }
        }
        let mut list = stores.to_vec();
        list.dedup();
        t.spots.push(Spot {
            positions,
            stores: list,
            machines: Vec::new(),
        });
        Ok(SpotId(t.spots.len() as u16 - 1))
    }

    /// Lets a spot reach one more store.
    pub fn connect_store(&mut self, terminal: TerminalId, spot: SpotId, store: StoreId) -> Result<(), HandlingError> {
        if self.store(store).is_none() {
            return Err(HandlingError::NoSuchStore(store));
        }
        let t = self.terminal_mut(terminal)?;
        if !t.stores.contains(&store) {
            t.stores.push(store);
        }
        let s = t.spots.get_mut(spot.index()).ok_or(HandlingError::NoSuchSpot(terminal, spot))?;
        if !s.stores.contains(&store) {
            s.stores.push(store);
        }
        Ok(())
    }

    /// Installs equipment at a spot or in the yard and returns what it cost.
    pub fn install(&mut self, terminal: TerminalId, place: Place, kind: EquipmentKind) -> Result<Money, HandlingError> {
        let spec = kind.spec();
        self.tech.allows(spec.year, spec.needs_containerisation)?;
        let t = self.terminal_mut(terminal)?;
        match place {
            Place::Spot(spot) => t
                .spots
                .get_mut(spot.index())
                .ok_or(HandlingError::NoSuchSpot(terminal, spot))?
                .machines
                .push(Machine::new(kind)),
            Place::Yard => {
                // Stuffing and stripping is loose cargo into and out of boxes.
                if spec.rate_per_hour <= 0.0 || !CONTAINER_ACCEPTS.iter().any(|&c| spec.handles(c)) {
                    return Err(HandlingError::WrongPlace);
                }
                t.yard.push(Machine::new(kind));
            }
        }
        Ok(spec.build_cost)
    }

    /// Sets the fraction of its full crew a terminal has at work. Every rate scales by it.
    pub fn set_staffing(&mut self, terminal: TerminalId, staffing: f64) -> Result<(), HandlingError> {
        let f = fraction(staffing)?;
        self.terminal_mut(terminal)?.staffing = f;
        Ok(())
    }

    /// Crew a terminal needs at full staffing.
    pub fn workers_needed(&self, terminal: TerminalId) -> Option<u32> {
        self.terminal(terminal).map(Terminal::workers_needed)
    }

    // ----- links -----

    /// Builds a link of `kind` carrying from one stock to another `distance_m` apart.
    pub fn build_link(
        &mut self,
        stocks: &Stocks,
        catalog: &Catalog,
        kind: LinkKind,
        from: StockId,
        to: StockId,
        distance_m: f64,
    ) -> Result<Built<LinkId>, HandlingError> {
        let spec = kind.spec();
        self.tech.allows(spec.year, false)?;
        for s in [from, to] {
            if s.index() >= stocks.len() {
                return Err(HandlingError::NoSuchStock(s));
            }
        }
        let commodity = stocks.get(from).commodity;
        if from == to || stocks.get(to).commodity != commodity {
            return Err(HandlingError::MismatchedEnds);
        }
        if commodity.index() >= catalog.len() {
            return Err(HandlingError::NoSuchCommodity(commodity));
        }
        let def = catalog.get(commodity);
        if !spec.suits(def.handling) {
            return Err(HandlingError::Unsuitable(def.handling));
        }
        if !(distance_m > 0.0 && distance_m <= spec.max_distance_m) {
            return Err(HandlingError::BadDistance {
                max_m: spec.max_distance_m,
            });
        }
        let transit_s = distance_m / spec.speed_m_per_s;
        let slots = ((transit_s / TICK_SECONDS as f64).round() as usize).max(1);
        let per_tick = spec.measure.to_units(spec.capacity_per_hour, def) * TICK_SECONDS as f64 / 3600.0;
        self.note_stock(from);
        self.note_stock(to);
        self.commodity_floor = self.commodity_floor.max(commodity.index() + 1);
        let id = LinkId(self.links.len() as u32);
        self.links.push(Link {
            kind,
            from,
            to,
            distance_m,
            per_tick,
            slots: VecDeque::from(vec![0.0; slots]),
            staffing: 1.0,
            status: Default::default(),
        });
        Ok(Built {
            id,
            cost: spec.cost_per_m.scaled(distance_m),
        })
    }

    pub fn link(&self, id: LinkId) -> Option<&Link> {
        self.links.get(id.index())
    }

    pub fn links(&self) -> &[Link] {
        &self.links
    }

    pub fn set_link_staffing(&mut self, id: LinkId, staffing: f64) -> Result<(), HandlingError> {
        let f = fraction(staffing)?;
        self.links.get_mut(id.index()).ok_or(HandlingError::NoSuchLink(id.0))?.staffing = f;
        Ok(())
    }

    // ----- containers -----

    pub fn container(&self, id: ContainerId) -> Option<&Container> {
        self.containers.get(id)
    }

    pub fn containers(&self) -> &Containers {
        &self.containers
    }

    fn container_work_allowed(&self) -> Result<CommodityId, HandlingError> {
        match self.container_commodity {
            Some(b) if self.tech.containers_unlocked() => Ok(b),
            _ => Err(HandlingError::ContainersLocked),
        }
    }

    /// Gives ids to boxes that reached a stack as plain goods (by a link, or put there
    /// by another subsystem). Boxes lifted off vehicles get ids on their own.
    pub fn commission_containers(&mut self, stocks: &Stocks, store: StoreId) -> Result<Vec<ContainerId>, HandlingError> {
        let b = self.container_work_allowed()?;
        let s = self.store(store).ok_or(HandlingError::NoSuchStore(store))?;
        if s.kind != StoreKind::ContainerStack {
            return Err(HandlingError::Unsuitable(Handling::Container));
        }
        let stock = s.compartment_for(b, stocks).ok_or(HandlingError::StoreLacksCommodity(store, b))?;
        let known = self.containers.at_stack(store).len() as u32;
        let new = whole_boxes(stocks.get(stock).quantity).saturating_sub(known);
        Ok((0..new).map(|_| self.containers.commission(store)).collect())
    }

    /// Queues stuffing or stripping of a box standing in one of the terminal's stacks,
    /// for the terminal's yard equipment.
    pub fn queue_container_job(
        &mut self,
        stocks: &Stocks,
        catalog: &Catalog,
        terminal: TerminalId,
        job: ContainerJob,
    ) -> Result<(), HandlingError> {
        self.container_work_allowed()?;
        let t = self.terminal(terminal).ok_or(HandlingError::NoSuchTerminal(terminal))?;
        let cid = job.container();
        let c = self.containers.get(cid).ok_or(HandlingError::NoSuchContainer(cid))?;
        match c.location {
            ContainerLocation::Stack(s) if t.stores.contains(&s) => {}
            _ => return Err(HandlingError::ContainerNotHere(cid)),
        }
        if c.job_pending {
            return Err(HandlingError::JobPending(cid));
        }
        let store_id = job.store();
        if !t.stores.contains(&store_id) {
            return Err(HandlingError::StoreNotAtTerminal(store_id));
        }
        let store = self.store(store_id).ok_or(HandlingError::NoSuchStore(store_id))?;
        match job {
            ContainerJob::Stuff { commodity, until, .. } => {
                if commodity.index() >= catalog.len() {
                    return Err(HandlingError::NoSuchCommodity(commodity));
                }
                if until.is_nan() {
                    return Err(HandlingError::BadQuantity(until));
                }
                let class = catalog.get(commodity).handling;
                if !c.hold.accepts.contains(class) {
                    return Err(HandlingError::Unsuitable(class));
                }
                if store.compartment_for(commodity, stocks).is_none() {
                    return Err(HandlingError::StoreLacksCommodity(store_id, commodity));
                }
            }
            ContainerJob::Strip { .. } => {
                if let Some(&(missing, _)) =
                    c.hold.load.iter().find(|(k, _)| store.compartment_for(*k, stocks).is_none())
                {
                    return Err(HandlingError::StoreLacksCommodity(store_id, missing));
                }
            }
        }
        self.containers.get_mut(cid).expect("checked").job_pending = true;
        self.terminals[terminal.index()].jobs.push(job);
        Ok(())
    }

    pub fn cancel_container_job(&mut self, terminal: TerminalId, container: ContainerId) -> Result<(), HandlingError> {
        let t = self.terminal_mut(terminal)?;
        let at = t
            .jobs
            .iter()
            .position(|j| j.container() == container)
            .ok_or(HandlingError::NoSuchJob(container))?;
        t.jobs.remove(at);
        if let Some(c) = self.containers.get_mut(container) {
            c.job_pending = false;
        }
        Ok(())
    }

    /// Boxes standing in a terminal's stacks. Boxes without ids count as empty.
    pub fn pool(&self, stocks: &Stocks, terminal: TerminalId) -> Option<PoolCount> {
        let t = self.terminal(terminal)?;
        let mut count = PoolCount::default();
        for &s in &t.stores {
            let store = &self.stores[s.index()];
            if store.kind != StoreKind::ContainerStack {
                continue;
            }
            let known = self.containers.at_stack(s);
            let loaded = known
                .iter()
                .filter(|&&id| !self.containers.get(id).is_some_and(|c| c.hold.is_empty()))
                .count() as u32;
            let boxes: u32 = store
                .compartments
                .iter()
                .filter(|&&k| k.index() < stocks.len() && Some(stocks.get(k).commodity) == self.container_commodity)
                .map(|&k| whole_boxes(stocks.get(k).quantity))
                .sum();
            count.loaded += loaded;
            count.empty += boxes.max(known.len() as u32) - loaded;
        }
        Some(count)
    }

    /// How many empty boxes a terminal should keep; `None` for no target.
    pub fn set_pool_target(&mut self, terminal: TerminalId, empties: Option<u32>) -> Result<(), HandlingError> {
        self.terminal_mut(terminal)?.pool_target = empties;
        Ok(())
    }

    /// Terminals with a pool target and how far off it they are: positive has empties
    /// to send away, negative needs them. Balanced terminals are left out.
    pub fn repositioning(&self, stocks: &Stocks) -> Vec<(TerminalId, i64)> {
        (0..self.terminals.len())
            .filter_map(|i| {
                let id = TerminalId(i as u32);
                let target = self.terminals[i].pool_target?;
                let pool = self.pool(stocks, id)?;
                let surplus = i64::from(pool.empty) - i64::from(target);
                (surplus != 0).then_some((id, surplus))
            })
            .collect()
    }

    // ----- running -----

    /// Operating costs (fuel, upkeep; not wages) run up since the last call, in whole
    /// cents; fractions of a cent carry over.
    pub fn take_operating_costs(&mut self) -> Money {
        let whole = self.cost_cents.floor();
        self.cost_cents -= whole;
        Money(whole as i64)
    }

    /// Total of each commodity (indexed by id) in the whole stock book, on the move in
    /// links, and inside containers. Add vehicle holds with [`add_hold`] to get the
    /// world's total.
    pub fn tally(&self, stocks: &Stocks) -> Vec<f64> {
        let mut totals = vec![0.0; self.commodity_floor];
        let mut add = |c: CommodityId, q: f64| {
            if c.index() >= totals.len() {
                totals.resize(c.index() + 1, 0.0);
            }
            totals[c.index()] += q;
        };
        for i in 0..stocks.len() {
            let s = stocks.get(StockId(i as u32));
            add(s.commodity, s.quantity);
        }
        for l in &self.links {
            if l.from.index() < stocks.len() {
                add(stocks.get(l.from).commodity, l.in_transit());
            }
        }
        for c in self.containers.iter() {
            for &(k, q) in &c.hold.load {
                add(k, q);
            }
        }
        totals
    }

    /// Runs every whole step up to `now`, working the vehicles in `berths` (each
    /// assumed to stand where it says for the whole call), and reports on each berth.
    /// Nothing changes if any berth is invalid.
    pub fn advance(
        &mut self,
        now: GameTime,
        stocks: &mut Stocks,
        catalog: &Catalog,
        berths: &mut [Berth],
    ) -> Result<Report, HandlingError> {
        if now < self.clock {
            return Err(HandlingError::TimeWentBackwards);
        }
        if stocks.len() < self.stock_floor {
            return Err(HandlingError::NoSuchStock(StockId(self.stock_floor as u32 - 1)));
        }
        if catalog.len() < self.commodity_floor {
            return Err(HandlingError::NoSuchCommodity(CommodityId(self.commodity_floor as u16 - 1)));
        }
        let (order, groups) = self.validate(catalog, berths)?;
        let mut reports: Vec<BerthReport> = berths
            .iter()
            .map(|b| BerthReport {
                vehicle: b.vehicle,
                status: BerthStatus::Waiting,
                moved: 0.0,
                finished_at: None,
            })
            .collect();
        let mut worked = vec![false; berths.len()];
        let mut finished_jobs = Vec::new();
        let with_jobs: Vec<usize> = (0..self.terminals.len()).filter(|&i| !self.terminals[i].jobs.is_empty()).collect();

        let HandlingWorld {
            clock,
            tech,
            container_commodity,
            stores,
            terminals,
            links,
            containers,
            cost_cents,
            ..
        } = self;
        let mut ctx = Ctx {
            stocks,
            catalog,
            stores,
            containers,
            boxes: *container_commodity,
            containers_unlocked: tech.containers_unlocked(),
            cost_cents,
        };
        let step = Span(TICK_SECONDS);
        let mut ticks = 0;
        while *clock + step <= now {
            let t0 = *clock;
            worked.fill(false);
            for link in links.iter_mut() {
                let ran = link.tick(ctx.stocks);
                *ctx.cost_cents +=
                    link.kind.spec().operating_cost_per_hour.0 as f64 * ran * TICK_SECONDS as f64 / 3600.0;
            }
            for g in &groups {
                let t = &mut terminals[g.terminal];
                let staffing = t.staffing;
                let members = &order[g.members.clone()];
                ctx.work_spot(&mut t.spots[g.spot], staffing, berths, members, &mut reports, &mut worked, t0);
            }
            for &i in &with_jobs {
                ctx.work_yard(TerminalId(i as u32), &mut terminals[i], &mut finished_jobs);
            }
            *clock = t0 + step;
            ticks += 1;
        }
        for g in &groups {
            let t = &terminals[g.terminal];
            let spot = &t.spots[g.spot];
            for &i in &order[g.members.clone()] {
                let b = &berths[i];
                let held = spot.machines.iter().any(|m| m.current == Some(b.vehicle.0));
                reports[i].status = if ctx.want(&b.order, b.hold, b.vehicle) == Want::Done {
                    BerthStatus::Done
                } else if worked[i] || held {
                    BerthStatus::Working
                } else {
                    ctx.diagnose(spot, t.staffing, b)
                };
            }
        }
        Ok(Report {
            berths: reports,
            finished_jobs,
            ticks,
        })
    }

    /// Checks every berth and sorts them into spots, in position order: returns the
    /// berth indices in that order, and each spot's range of them.
    fn validate(&self, catalog: &Catalog, berths: &[Berth]) -> Result<(Vec<usize>, Vec<Group>), HandlingError> {
        let known = |c: CommodityId| {
            if c.index() < catalog.len() {
                Ok(())
            } else {
                Err(HandlingError::NoSuchCommodity(c))
            }
        };
        for b in berths.iter() {
            let t = self.terminal(b.terminal).ok_or(HandlingError::NoSuchTerminal(b.terminal))?;
            let spot = t.spots.get(b.spot.index()).ok_or(HandlingError::NoSuchSpot(b.terminal, b.spot))?;
            if b.position >= spot.positions {
                return Err(HandlingError::PositionOutOfRange {
                    terminal: b.terminal,
                    spot: b.spot,
                    position: b.position,
                });
            }
            for &(c, _) in &b.hold.load {
                known(c)?;
            }
            match b.order {
                Order::Load { commodity, until } => {
                    known(commodity)?;
                    if until.is_nan() {
                        return Err(HandlingError::BadQuantity(until));
                    }
                    if Some(commodity) == self.container_commodity {
                        return Err(HandlingError::UseLiftOrders);
                    }
                }
                Order::Unload { commodity: Some(c) } => known(c)?,
                Order::LiftOn { pick: crate::container::Pick::Holding(c), .. }
                | Order::LiftOff { pick: crate::container::Pick::Holding(c) } => known(c)?,
                _ => {}
            }
        }
        let mut order: Vec<usize> = (0..berths.len()).collect();
        let key = |i: usize| (berths[i].terminal, berths[i].spot, berths[i].position);
        // Callers usually hand berths over in the same order every time; skip the sort then.
        if !order.is_sorted_by_key(|&i| key(i)) {
            order.sort_unstable_by_key(|&i| key(i));
        }
        for w in order.windows(2) {
            let (a, b) = (&berths[w[0]], &berths[w[1]]);
            if (a.terminal, a.spot, a.position) == (b.terminal, b.spot, b.position) {
                return Err(HandlingError::PositionTaken {
                    terminal: a.terminal,
                    spot: a.spot,
                    position: a.position,
                });
            }
        }
        let mut vehicles: Vec<_> = berths.iter().map(|b| b.vehicle).collect();
        vehicles.sort_unstable();
        if let Some(w) = vehicles.windows(2).find(|w| w[0] == w[1]) {
            return Err(HandlingError::VehicleTwice(w[0]));
        }
        let mut groups: Vec<Group> = Vec::new();
        for (at, &i) in order.iter().enumerate() {
            let b = &berths[i];
            let (t, s) = (b.terminal.index(), b.spot.index());
            match groups.last_mut() {
                Some(g) if g.terminal == t && g.spot == s => g.members.end = at + 1,
                _ => groups.push(Group {
                    terminal: t,
                    spot: s,
                    members: at..at + 1,
                }),
            }
        }
        Ok((order, groups))
    }
}

/// The berths standing at one spot, as a range of the sorted berth order.
struct Group {
    terminal: usize,
    spot: usize,
    members: std::ops::Range<usize>,
}

/// Adds what a vehicle hold carries to a [`HandlingWorld::tally`].
pub fn add_hold(totals: &mut Vec<f64>, hold: &CargoHold) {
    for &(c, q) in &hold.load {
        if c.index() >= totals.len() {
            totals.resize(c.index() + 1, 0.0);
        }
        totals[c.index()] += q;
    }
}

/// True when two tallies agree to within a small tolerance relative to their size.
pub fn tallies_match(a: &[f64], b: &[f64]) -> bool {
    let n = a.len().max(b.len());
    (0..n).all(|i| {
        let x = a.get(i).copied().unwrap_or(0.0);
        let y = b.get(i).copied().unwrap_or(0.0);
        (x - y).abs() <= EPS.max(1e-9 * x.abs().max(y.abs()))
    })
}
