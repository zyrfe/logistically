//! Trains at work: services that call at terminals in turn, the wagons worked there by
//! the terminal's equipment, waybills saying where each load came from, deliveries
//! settled with the economy, and rolling stock bought and coupled up.
use crate::{Outcome, PLAYER, Refusal, Simulation, TerminalId};
use logistically_core::{CargoHold, CommodityId, GameTime, HandlingSet, Money, SiteId, Span, TrainId, VehicleId};
use logistically_economy::{Category, Delivery};
use logistically_handling::{Berth, BerthStatus, Blocked, Fittings, Order as Work};
use logistically_rail::{CutId, Destination, Event, Order, RailError, TrainStatus};

/// One call of a service.
#[derive(Clone, PartialEq, Debug)]
pub struct Stop {
    pub terminal: TerminalId,
    /// Unload whatever the wagons carry that the terminal has a store for.
    pub unload: bool,
    /// Then load these, each wagon taking the first it can.
    pub load: Vec<CommodityId>,
    /// Stay until every wagon that can take freight here is full, rather than leaving
    /// once the store runs dry. People and mail never keep a train waiting.
    pub wait_for_full: bool,
    /// With `wait_for_full`, the longest the train stays for a full load before it
    /// goes on with what it has. `None` waits for as long as it takes.
    pub longest_wait: Option<Span>,
}

impl Stop {
    pub fn unload_at(terminal: TerminalId) -> Stop {
        Stop { terminal, unload: true, load: Vec::new(), wait_for_full: false, longest_wait: None }
    }

    pub fn load_at(terminal: TerminalId, load: &[CommodityId], wait_for_full: bool) -> Stop {
        Stop { terminal, unload: true, load: load.to_vec(), wait_for_full, longest_wait: None }
    }

    /// The same call, waiting no longer than this for a full load.
    pub fn at_most(mut self, wait: Span) -> Stop {
        self.longest_wait = Some(wait);
        self
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Phase {
    Travelling,
    Unloading,
    Loading,
}

/// A train's standing orders, and how far through them it is.
#[derive(Clone, Debug)]
pub(crate) struct Service {
    pub stops: Vec<Stop>,
    /// The stop it is bound for or standing at.
    pub next: usize,
    pub phase: Phase,
    /// Vehicles with nothing more to do at this stop.
    pub done: Vec<VehicleId>,
    /// Gone to couple up wagons; the service resumes once they are on.
    pub suspended: bool,
    /// When it came to a stand at the stop it is working.
    pub since: GameTime,
}

/// Part of a vehicle's load and where it was put aboard.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Waybill {
    pub commodity: CommodityId,
    pub from: SiteId,
    pub quantity: f64,
}

/// What a purchase of rolling stock became.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bought {
    /// It had a locomotive at its head, so it is a train, standing at the exchange.
    Train(TrainId),
    /// Wagons standing at the exchange, waiting for a train to collect them.
    Wagons(CutId),
}

/// One vehicle being worked at a terminal this step.
struct Job {
    train: TrainId,
    vehicle: VehicleId,
    terminal: TerminalId,
    position: u16,
    commodity: CommodityId,
    unloading: bool,
}

impl Simulation {
    /// Gives a train a service: it calls at each stop in turn, round and round, and is
    /// worked at each. The terminals get stores for what is loaded and unloaded there if
    /// they lack them, at the railway's cost.
    pub fn set_service(&mut self, train: TrainId, stops: Vec<Stop>) -> Outcome<()> {
        self.refuse_if_bankrupt()?;
        if self.line.railway.train_vehicles(train).is_none() {
            return Err(Refusal::new("There is no such train."));
        }
        if stops.len() < 2 {
            return Err(Refusal::new("A service needs at least two stops."));
        }
        if let Some(bad) = stops.iter().find(|s| s.terminal.index() >= self.stations.len()) {
            return Err(Refusal::new(format!("There is no terminal {}.", bad.terminal.0)));
        }
        if stops.windows(2).any(|w| w[0].terminal == w[1].terminal) {
            return Err(Refusal::new("A service cannot call at the same terminal twice running."));
        }
        // A store for each thing loaded where it is loaded, and where it is next put
        // off: the first stop after that unloads and has someone to take it.
        let count = stops.len();
        for (i, stop) in stops.iter().enumerate() {
            for &c in &stop.load {
                self.ensure_store(stop.terminal, c)?;
                let put_off = (1..count)
                    .map(|k| &stops[(i + k) % count])
                    .find(|s| s.unload && !s.load.contains(&c) && self.wanted_at(s.terminal, c));
                if let Some(s) = put_off {
                    self.ensure_store(s.terminal, c)?;
                }
            }
        }
        self.services.insert(
            train,
            Service { stops, next: 0, phase: Phase::Travelling, done: Vec::new(), suspended: false, since: self.now() },
        );
        if self.line.works_train == Some(train) {
            self.line.shuttle = false;
        }
        self.apply_orders(train)?;
        let names: Vec<String> = self.services[&train].stops.iter().map(|s| self.stations[s.terminal.index()].name.clone()).collect();
        self.note(format!("Train {} now runs {}.", train.0 + 1, names.join(" - ")));
        Ok(())
    }

    /// Takes a train off its service; it stops where it next can and waits.
    pub fn end_service(&mut self, train: TrainId) -> Outcome<()> {
        self.refuse_if_bankrupt()?;
        self.services.remove(&train).ok_or_else(|| Refusal::new("That train has no service."))?;
        self.line.order(train, Vec::new(), false).map_err(rail_refusal)?;
        Ok(())
    }

    /// Whether anyone at a terminal would take a commodity off a train.
    fn wanted_at(&self, terminal: TerminalId, c: CommodityId) -> bool {
        c == self.passengers || c == self.mail || self.consignee_at(terminal, c).is_some()
    }

    fn apply_orders(&mut self, train: TrainId) -> Outcome<()> {
        let service = &self.services[&train];
        let mut orders = Vec::new();
        for stop in &service.stops {
            let location = self.stations[stop.terminal.index()].location;
            orders.push(Order::GoTo(Destination::Location(location)));
            orders.push(Order::WaitForRelease);
        }
        // Begin with the stop it is bound for.
        let start = service.next * 2;
        orders.rotate_left(start);
        self.line.order(train, orders, true).map_err(rail_refusal)
    }

    /// Buys vehicles by kind key, head first. They are delivered to the exchange siding
    /// on the starting track; with a locomotive at the head they are a train.
    pub fn buy_vehicles(&mut self, keys: &[&str]) -> Outcome<Bought> {
        if keys.is_empty() {
            return Err(Refusal::new("Choose at least one vehicle."));
        }
        let year = self.calendar().date(self.now()).year;
        let mut kinds = Vec::new();
        let mut cost = Money::ZERO;
        for key in keys {
            let kind = self.rules.stock_kind(key).ok_or_else(|| Refusal::new(format!("There is no vehicle called {key}.")))?;
            if kind.year > year {
                return Err(Refusal::new(format!("The {} cannot be had before {}.", kind.name, kind.year)));
            }
            cost += Money::dollars(kind.price);
            kinds.push(self.line.kind_id(key).ok_or_else(|| Refusal::new(format!("The railway does not know the {key}.")))?);
        }
        let locomotive = self.rules.stock_kind(keys[0]).is_some_and(|k| k.is_locomotive());
        self.can_pay(cost)?;
        let cut = self.line.deliver(&self.land, &kinds, self.rules.exchange_offset).map_err(|e| match e {
            RailError::Occupied => Refusal::new("The exchange siding is occupied; move what stands there first."),
            RailError::DoesNotFit | RailError::Ambiguous => Refusal::new("That many vehicles do not fit on the exchange siding."),
            other => rail_refusal(other),
        })?;
        self.charge(cost, Category::Capital);
        let names: Vec<String> = keys.iter().filter_map(|k| self.rules.stock_kind(k)).map(|k| k.name.to_lowercase()).collect();
        let bought = if locomotive {
            let train = self.line.railway.form_train(cut).map_err(rail_refusal)?;
            // Two trains on a single line with nowhere to pass would meet head on, so the
            // works train stops running up and down of its own accord.
            if self.line.shuttle
                && let Some(works) = self.line.works_train
                && !self.services.contains_key(&works)
            {
                self.line.shuttle = false;
                let _ = self.line.order(works, Vec::new(), false);
                self.note("The works train will stand once it next stops, now there is another train.");
            }
            Bought::Train(train)
        } else {
            Bought::Wagons(cut)
        };
        self.note(format!("Bought {} for {cost}; delivered to the exchange siding.", names.join(", ")));
        Ok(bought)
    }

    /// Sends a train to couple up standing wagons. Its service, if it has one, resumes
    /// once they are on.
    pub fn collect_wagons(&mut self, train: TrainId, wagons: CutId) -> Outcome<()> {
        self.refuse_if_bankrupt()?;
        if self.line.railway.cut(wagons).is_none() {
            return Err(Refusal::new("Those wagons are no longer standing on their own."));
        }
        self.line
            .order(train, vec![Order::GoTo(Destination::Couple(wagons))], false)
            .map_err(rail_refusal)?;
        if let Some(service) = self.services.get_mut(&train) {
            service.suspended = true;
            service.phase = Phase::Travelling;
            service.done.clear();
        }
        if self.line.works_train == Some(train) {
            self.line.shuttle = false;
        }
        self.couplings.insert(train, wagons);
        Ok(())
    }

    /// Who at a terminal takes a commodity unloaded there: a works using it, or the
    /// market of the town it serves.
    pub(crate) fn consignee_at(&self, terminal: TerminalId, c: CommodityId) -> Option<SiteId> {
        let works = self.ventures.iter().find(|v| {
            v.station == Some(terminal)
                && v.works.as_ref().is_some_and(|w| w.inputs().iter().any(|(i, _)| *i == c))
                && self.economy.business(v.business).is_some_and(|b| b.is_open())
        });
        if let Some(v) = works {
            return Some(v.site);
        }
        let town = self.stations[terminal.index()].town?;
        let key = &self.catalog.get(c).key;
        self.rules.price(key).map(|_| self.market_of(town))
    }

    /// Who loaded a commodity at a terminal: the works whose goods it is, or else the
    /// terminal itself.
    fn shipper_at(&self, terminal: TerminalId, c: CommodityId) -> SiteId {
        self.ventures
            .iter()
            .find(|v| v.station == Some(terminal) && v.works.as_ref().is_some_and(|w| w.outputs().iter().any(|(o, _)| *o == c)))
            .map_or(self.stations[terminal.index()].site, |v| v.site)
    }

    /// One step of the trains' work at terminals, and of everything else the handling
    /// crate runs (cart roads).
    pub(crate) fn work_trains(&mut self, now: GameTime) {
        self.take_rail_events();
        let mut jobs = Vec::new();
        let mut used = vec![0u16; self.stations.len()];
        let trains: Vec<TrainId> = self.services.keys().copied().collect();
        for train in trains {
            self.gather_jobs(train, &mut used, &mut jobs);
        }

        // The holds are handed to the handling crate for the step, then put back.
        let mut holds: Vec<CargoHold> = jobs
            .iter()
            .map(|j| {
                let hold = self.line.railway.hold_mut(j.vehicle).expect("a worked vehicle has a hold");
                std::mem::replace(hold, CargoHold::new(HandlingSet::NONE, 0.0, 0.0))
            })
            .collect();
        let before: Vec<f64> = jobs.iter().zip(&holds).map(|(j, h)| h.amount(j.commodity)).collect();
        let report = {
            let mut berths: Vec<Berth> = jobs
                .iter()
                .zip(holds.iter_mut())
                .map(|(j, hold)| Berth {
                    terminal: j.terminal,
                    spot: self.stations[j.terminal.index()].spot,
                    position: j.position,
                    vehicle: j.vehicle,
                    hold,
                    fittings: Fittings::NONE,
                    order: if j.unloading {
                        Work::Unload { commodity: Some(j.commodity) }
                    } else {
                        Work::fill(j.commodity)
                    },
                })
                .collect();
            self.handling.advance(now, &mut self.stocks, &self.catalog, &mut berths)
        };
        let after: Vec<f64> = jobs.iter().zip(&holds).map(|(j, h)| h.amount(j.commodity)).collect();
        for (j, hold) in jobs.iter().zip(holds) {
            if let Some(h) = self.line.railway.hold_mut(j.vehicle) {
                *h = hold;
            }
        }
        let report = match report {
            Ok(report) => report,
            Err(error) => {
                self.note(format!("Wagons could not be worked: {error}"));
                return;
            }
        };
        let (people, mail) = (self.passengers, self.mail);
        for (k, job) in jobs.iter().enumerate() {
            let moved = (after[k] - before[k]).abs();
            if moved > 0.0 {
                if job.unloading {
                    self.unloaded(job, moved, now);
                } else {
                    let from = self.shipper_at(job.terminal, job.commodity);
                    self.waybills.entry(job.vehicle).or_default().push(Waybill {
                        commodity: job.commodity,
                        from,
                        quantity: moved,
                    });
                }
            }
            let Some(service) = self.services.get_mut(&job.train) else {
                continue;
            };
            let stop = &service.stops[service.next];
            // Freight is waited for, up to the stop's limit; people and mail are not.
            let overdue = stop.longest_wait.is_some_and(|longest| now - service.since >= longest);
            let wait = stop.wait_for_full && !overdue && job.commodity != people && job.commodity != mail;
            let finished = match report.berths[k].status {
                BerthStatus::Working | BerthStatus::Waiting => false,
                BerthStatus::Done => !job.unloading,
                BerthStatus::Blocked(Blocked::StoreFull { .. }) => false,
                BerthStatus::Blocked(Blocked::StoreEmpty { .. }) => !wait,
                BerthStatus::Blocked(_) => true,
            };
            if finished {
                service.done.push(job.vehicle);
            }
        }
    }

    /// The vehicles of one train to work at its stop this step, if it is standing
    /// there; moves it on when there is nothing left to do.
    fn gather_jobs(&mut self, train: TrainId, used: &mut [u16], jobs: &mut Vec<Job>) {
        let Some(service) = self.services.get(&train) else {
            return;
        };
        if service.suspended {
            return;
        }
        let stop = service.stops[service.next].clone();
        let station = &self.stations[stop.terminal.index()];
        let standing = self.line.railway.train_status(train) == Some(TrainStatus::WaitingForRelease)
            && self.line.railway.stopped_at(train) == Some(station.location);
        if !standing {
            return;
        }
        let vehicles = self.line.railway.train_vehicles(train).map(<[VehicleId]>::to_vec).unwrap_or_default();
        let positions = self.rules.terminal_positions;
        let now = self.now();
        let dwell = Span::seconds(self.rules.stop_dwell as i64);
        loop {
            let service = self.services.get_mut(&train).expect("checked");
            if service.phase == Phase::Travelling {
                service.phase = if stop.unload { Phase::Unloading } else { Phase::Loading };
                service.done.clear();
                service.since = now;
            }
            let phase = service.phase;
            let done = service.done.clone();
            let mut found = Vec::new();
            for &vehicle in &vehicles {
                if done.contains(&vehicle) {
                    continue;
                }
                let Some(hold) = self.line.railway.vehicle(vehicle).map(|v| &v.hold) else {
                    continue;
                };
                let station = &self.stations[stop.terminal.index()];
                let commodity = match phase {
                    Phase::Unloading => hold
                        .load
                        .iter()
                        .find(|(c, q)| *q > 1e-9 && station.store_for(*c).is_some())
                        .map(|(c, _)| *c),
                    _ => stop
                        .load
                        .iter()
                        .copied()
                        .find(|&c| station.store_for(c).is_some() && hold.room_for(c, &self.catalog) > 1e-6),
                };
                let Some(commodity) = commodity else {
                    continue;
                };
                let slot = &mut used[stop.terminal.index()];
                if *slot >= positions {
                    break;
                }
                found.push(Job {
                    train,
                    vehicle,
                    terminal: stop.terminal,
                    position: *slot,
                    commodity,
                    unloading: phase == Phase::Unloading,
                });
                *slot += 1;
            }
            if !found.is_empty() {
                jobs.extend(found);
                return;
            }
            let service = self.services.get_mut(&train).expect("checked");
            match phase {
                Phase::Unloading => {
                    service.phase = Phase::Loading;
                    service.done.clear();
                }
                // A call takes its time even with nothing to load.
                _ if now - service.since < dwell => return,
                _ => {
                    service.phase = Phase::Travelling;
                    service.done.clear();
                    service.next = (service.next + 1) % service.stops.len();
                    let _ = self.line.railway.release(train);
                    self.note_first_loads(train, &stop, &vehicles);
                    let now = self.now();
                    self.flush_deliveries(now);
                    return;
                }
            }
        }
    }

    /// Logs the first time each thing leaves each terminal by train.
    fn note_first_loads(&mut self, train: TrainId, stop: &Stop, vehicles: &[VehicleId]) {
        for &c in &stop.load {
            if self.first_loads.contains(&(stop.terminal, c)) {
                continue;
            }
            let aboard: f64 = vehicles
                .iter()
                .filter_map(|v| self.line.railway.vehicle(*v))
                .map(|v| v.hold.amount(c))
                .sum();
            if aboard > 1e-6 {
                self.first_loads.insert((stop.terminal, c));
                let goods = self.catalog.get(c);
                let load = quantity_words(aboard, goods);
                let at = self.stations[stop.terminal.index()].name.clone();
                self.note(format!("First load: {load} left {at} on train {}.", train.0 + 1));
            }
        }
    }

    /// Cargo came off a vehicle at a terminal: settle what it was for.
    fn unloaded(&mut self, job: &Job, quantity: f64, now: GameTime) {
        let c = job.commodity;
        let station = &self.stations[job.terminal.index()];
        let (site, compartment) = (station.site, station.store_for(c));
        // Which loads it was, oldest first.
        let mut origins: Vec<(SiteId, f64)> = Vec::new();
        let mut left = quantity;
        if let Some(bills) = self.waybills.get_mut(&job.vehicle) {
            for bill in bills.iter_mut().filter(|b| b.commodity == c) {
                let take = bill.quantity.min(left);
                if take > 0.0 {
                    bill.quantity -= take;
                    left -= take;
                    origins.push((bill.from, take));
                }
            }
            bills.retain(|b| b.quantity > 1e-9);
        }
        if left > 1e-9 {
            origins.push((site, left));
        }

        if c == self.passengers {
            if let Some(stock) = compartment {
                let gone = self.stocks.take(stock, quantity);
                crate::Tally::add(&mut self.tally.went, c, gone);
            }
            self.passengers_arrived(job.terminal, quantity);
            return;
        }
        let consignee = if c == self.mail { Some(site) } else { self.consignee_at(job.terminal, c) };
        let Some(to) = consignee else {
            return;
        };
        // A market buys what is unloaded for it at once; a works carts it away itself.
        let market = matches!(self.site(to).kind, crate::map::SiteKind::Market(_)) || c == self.mail;
        if market && let Some(stock) = compartment {
            let gone = self.stocks.take(stock, quantity);
            crate::Tally::add(&mut self.tally.went, c, gone);
        }
        for (from, q) in origins {
            match self.deliveries.iter_mut().find(|d| d.from == from && d.to == to && d.commodity == c) {
                Some(d) => d.quantity += q,
                None => self.deliveries.push(Delivery { time: now, from, to, commodity: c, quantity: q, carrier: PLAYER }),
            }
        }
    }

    /// Settles the deliveries made since the last call with the economy.
    pub(crate) fn flush_deliveries(&mut self, now: GameTime) {
        for mut d in std::mem::take(&mut self.deliveries) {
            d.time = now;
            let before = self.economy.cash(PLAYER);
            if let Err(error) = self.economy.record_delivery(d) {
                self.note(format!("A delivery could not be settled: {error:?}"));
                continue;
            }
            let earned = self.economy.cash(PLAYER) - before;
            self.sync_land_funds();
            let goods = self.catalog.get(d.commodity);
            let load = quantity_words(d.quantity, goods);
            let (from, to) = (self.site(d.from).name.clone(), self.site(d.to).name.clone());
            let paid = if earned > Money::ZERO { format!("; paid {earned} freight") } else { String::new() };
            self.note(format!("Delivered {load} from {from} to {to}{paid}."));
        }
    }

    fn take_rail_events(&mut self) {
        let events: Vec<Event> = self.line.railway.drain_events().map(|t| t.event).collect();
        for event in events {
            match event {
                Event::Coupled { train, vehicles, .. } if self.couplings.remove(&train).is_some() => {
                    self.note(format!("Train {} picked up {vehicles} wagons.", train.0 + 1));
                    if let Some(service) = self.services.get_mut(&train) {
                        service.suspended = false;
                        let _ = self.apply_orders(train);
                    }
                }
                Event::Gridlock { trains, .. } => {
                    let names: Vec<String> = trains.iter().map(|t| (t.0 + 1).to_string()).collect();
                    self.note(format!(
                        "Trains {} are stuck waiting for each other on single track with no loop \
                         where they can pass. Give one of them other orders, or lay a passing loop.",
                        names.join(", ")
                    ));
                }
                Event::GivingWay { train, .. } => {
                    self.note(format!("Train {} is setting back to let others pass.", train.0 + 1));
                }
                _ => {}
            }
        }
    }
}

pub(crate) fn rail_refusal(error: RailError) -> Refusal {
    Refusal::new(format!("The railway refused: {error}."))
}

/// "21 m³ of logs", "60 passengers": an amount of something, in words.
pub(crate) fn quantity_words(quantity: f64, goods: &logistically_core::Commodity) -> String {
    let (unit, name) = (unit_name(goods.unit), goods.name.to_lowercase());
    // People are counted, not measured: "60 passengers", not "60 passengers of passengers".
    if unit.trim() == name {
        format!("{quantity:.0}{unit}")
    } else {
        format!("{quantity:.0}{unit} of {name}")
    }
}

pub(crate) fn unit_name(unit: logistically_core::Unit) -> &'static str {
    use logistically_core::Unit;
    match unit {
        Unit::Tonne => " t",
        Unit::CubicMetre => " m³",
        Unit::Passenger => " passengers",
        Unit::Head => " head",
        Unit::Piece => " pieces",
    }
}
