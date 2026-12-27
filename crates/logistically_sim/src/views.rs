//! Plain data for the map and its panels: what each site is, holds, needs and offers,
//! and why it is in the state it is; towns and their plots; terminals; trains; the
//! ledger; offers and deals. Built fresh on each call, so they are always current.
use crate::map::SiteKind;
use crate::money::describe;
use crate::trains::{Phase, unit_name};
use crate::{PLAYER, Simulation, TerminalId};
use glam::DVec2;
use logistically_core::{CommodityId, Money, SiteId, TownId, TrainId, VehicleId};
use logistically_economy::{AltTransport, BusinessId, Category, Counterparty, DealId, Direction, ProposalId, ProposalStatus, Requirement, Stage};
use logistically_industry::Stall;
use logistically_rail::TrainStatus;
use logistically_towns::{PlotId, Shortfall};

/// An amount of one commodity somewhere.
#[derive(Clone, PartialEq, Debug)]
pub struct Amount {
    pub commodity: CommodityId,
    pub name: String,
    /// " t", " m³" or the like, for printing after the quantity.
    pub unit: &'static str,
    pub quantity: f64,
    /// How much the place can hold, where that means anything.
    pub capacity: Option<f64>,
}

impl Amount {
    /// "21 m³ of logs", "60 passengers".
    pub fn words(&self) -> String {
        let name = self.name.to_lowercase();
        // People are counted, not measured: not "60 passengers of passengers".
        if self.unit.trim() == name {
            format!("{:.0}{}", self.quantity, self.unit)
        } else {
            format!("{:.0}{} of {name}", self.quantity, self.unit)
        }
    }
}

/// What a site is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SiteRole {
    Market(TownId),
    Works,
    Terminal(TerminalId),
    Depot,
}

/// One thing a business needs moved, and what it offers.
#[derive(Clone, PartialEq, Debug)]
pub struct NeedView {
    /// Index into the business's needs, for [`Simulation::offer_rate`].
    pub index: usize,
    pub commodity: CommodityId,
    pub name: String,
    /// In to the business, rather than out of it.
    pub inbound: bool,
    /// Where it comes from or goes to.
    pub other_end: SiteId,
    pub other_end_name: String,
    pub per_month: f64,
    /// " t", " m³" or the like, for printing after a quantity of it; and " a tonne",
    /// " a cubic metre" or the like, for printing after a rate.
    pub unit: &'static str,
    pub per: &'static str,
    /// What it would pay a carrier a unit today, if anything.
    pub offer: Option<Money>,
    /// The rate the railway has under contract, if any.
    pub contract: Option<Money>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct SiteView {
    pub id: SiteId,
    pub name: String,
    /// Plan position of its middle, in metres: x east, y south.
    pub at: DVec2,
    /// Direction its length runs, radians from east toward south.
    pub heading: f64,
    /// Half its length and half its width, in metres.
    pub half_size: DVec2,
    pub role: SiteRole,
    /// What it is, in words: "Logging camp", "Market", "Terminal".
    pub what: String,
    /// The model the game draws it with, by asset key, if one suits it.
    pub model: Option<&'static str>,
    pub holds: Vec<Amount>,
    pub needs: Vec<NeedView>,
    /// "Prospect", "Building", "Working", "Idle", "Failed" and the like.
    pub state: String,
    /// Why it is in that state, a reason a line: "short of 14 workers".
    pub why: Vec<String>,
    pub business: Option<BusinessId>,
    pub owned_by_player: bool,
    /// The terminal its goods go through.
    pub served_by: Option<TerminalId>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct PlotView {
    pub id: PlotId,
    pub centre: DVec2,
    /// Unit vector from the middle toward its street.
    pub facing: DVec2,
    pub frontage: f64,
    pub depth: f64,
    pub zone: String,
    pub building: Option<String>,
    pub value: Money,
    pub owned_by_player: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct TownView {
    pub id: TownId,
    pub name: String,
    pub at: DVec2,
    pub population: f64,
    pub households: f64,
    /// "Town" or "Company town".
    pub kind: String,
    pub on_line: bool,
    pub station: Option<TerminalId>,
    /// Share of its workers without work, 0 to 1.
    pub unemployment: f64,
    /// People who want to come, as of the last month.
    pub wanted: f64,
    /// Where its water comes from and how many it supports. Empty in a bare game.
    pub water: String,
    pub plots: Vec<PlotView>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct StoreView {
    /// "Yard", "Shed", "Platform".
    pub kind: String,
    pub held: Amount,
}

#[derive(Clone, PartialEq, Debug)]
pub struct TerminalView {
    pub id: TerminalId,
    pub site: SiteId,
    pub name: String,
    pub at: DVec2,
    pub heading: f64,
    /// Length of track it takes, in metres.
    pub length: f64,
    pub stores: Vec<StoreView>,
    /// Each machine at its loading spot, by name.
    pub equipment: Vec<String>,
    /// Sites within its reach.
    pub serves: Vec<SiteId>,
    pub town: Option<TownId>,
    pub trains_here: Vec<TrainId>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct VehicleView {
    pub id: VehicleId,
    /// Kind key, which is also the model's name.
    pub kind: String,
    pub name: String,
    pub load: Vec<Amount>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct StopView {
    pub terminal: TerminalId,
    pub name: String,
    pub unload: bool,
    pub load: Vec<String>,
    pub wait_for_full: bool,
    /// With `wait_for_full`, the most hours it waits; `None` is as long as it takes.
    pub longest_wait_hours: Option<f64>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct TrainView {
    pub id: TrainId,
    pub name: String,
    pub status: String,
    pub vehicles: Vec<VehicleView>,
    pub stops: Vec<StopView>,
    /// Index into `stops` of the stop it is bound for or working at.
    pub next_stop: Option<usize>,
    pub working: bool,
    /// What its engine can take over its service; `None` without one.
    pub rating: Option<crate::RatingView>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct EntryView {
    pub date: String,
    pub category: String,
    /// Money in is positive, out negative.
    pub amount: Money,
    pub with: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct LedgerView {
    pub cash: Money,
    /// The month so far, by category: (category, income, cost).
    pub this_month: Vec<(String, Money, Money)>,
    pub last_month_profit: Option<Money>,
    /// The most recent entries, newest last.
    pub recent: Vec<EntryView>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct OfferView {
    pub business: SiteId,
    pub name: String,
    pub need: usize,
    pub commodity: String,
    pub from: SiteId,
    pub to: SiteId,
    pub per_unit: Money,
    pub ceiling: Money,
}

#[derive(Clone, PartialEq, Debug)]
pub struct ProposalView {
    pub id: ProposalId,
    pub business: Option<SiteId>,
    pub from: String,
    pub terms: String,
    pub reasons: Vec<String>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct DealView {
    pub id: DealId,
    pub with: String,
    pub terms: String,
    pub active: bool,
    pub months_left: u32,
}

/// What has come into the simulation and gone out of it, and what is inside now, for
/// one commodity. `inside` always equals `came - went`.
#[derive(Clone, PartialEq, Debug)]
pub struct CargoAccount {
    pub commodity: CommodityId,
    pub name: String,
    pub came: f64,
    pub went: f64,
    pub inside: f64,
}

impl Simulation {
    pub(crate) fn amount(&self, c: CommodityId, quantity: f64, capacity: Option<f64>) -> Amount {
        let goods = self.catalog.get(c);
        Amount { commodity: c, name: goods.name.clone(), unit: unit_name(goods.unit), quantity, capacity }
    }

    /// Every site on the map.
    pub fn sites(&self) -> Vec<SiteView> {
        (0..self.sites.len()).filter_map(|i| self.site_view(SiteId(i as u32))).collect()
    }

    pub fn site_view(&self, id: SiteId) -> Option<SiteView> {
        let site = self.sites.get(id.index())?;
        let mut view = SiteView {
            id,
            name: site.name.clone(),
            at: site.at,
            heading: site.heading,
            half_size: site.half,
            role: SiteRole::Depot,
            what: String::new(),
            model: None,
            holds: Vec::new(),
            needs: Vec::new(),
            state: String::new(),
            why: Vec::new(),
            business: None,
            owned_by_player: false,
            served_by: self.station_serving(id),
        };
        match site.kind {
            SiteKind::Market(town) => {
                view.role = SiteRole::Market(town);
                view.what = "Market".into();
                view.state = if self.station_of(town).is_some() { "On the line".into() } else { "Off the line".into() };
            }
            SiteKind::Depot => {
                view.what = "Depot".into();
                view.model = Some("depot");
                view.state = "Working".into();
                view.owned_by_player = true;
            }
            SiteKind::Terminal(t) => {
                view.role = SiteRole::Terminal(t);
                view.what = "Terminal".into();
                view.model = Some("freight_shed");
                view.owned_by_player = true;
                view.state = "Open".into();
                view.holds = self.stations[t.index()]
                    .stores
                    .iter()
                    .map(|&(c, _, s)| {
                        let stock = self.stocks.get(s);
                        self.amount(c, stock.quantity, Some(stock.capacity))
                    })
                    .collect();
            }
            SiteKind::Works(v) => self.works_view(v, &mut view),
        }
        Some(view)
    }

    fn works_view(&self, v: usize, view: &mut SiteView) {
        let venture = &self.ventures[v];
        let kind = &self.industry.works[venture.works_kind.index()];
        view.role = SiteRole::Works;
        view.what = kind.name.clone();
        view.model = Some(venture.kind.model);
        view.business = Some(venture.business);
        let Some(b) = self.economy.business(venture.business) else {
            return;
        };
        view.owned_by_player = b.controller() == Some(PLAYER);
        for (i, n) in b.needs.iter().enumerate() {
            let goods = self.catalog.get(n.commodity);
            let (from, to) = b.ends(n);
            let contract = self
                .economy
                .active_deals()
                .find_map(|d| (d.counterparty == Counterparty::Business(b.id)).then(|| d.terms.rate_for(n.commodity, from, to)).flatten());
            view.needs.push(NeedView {
                index: i,
                commodity: n.commodity,
                name: goods.name.clone(),
                inbound: n.direction == Direction::In,
                other_end: n.counterpart,
                other_end_name: self.site(n.counterpart).name.clone(),
                per_month: n.per_month,
                unit: unit_name(goods.unit),
                per: crate::money::per_unit_name(goods.unit),
                offer: self.economy.offers().iter().find(|o| o.business == b.id && o.need == i).map(|o| o.per_unit),
                contract,
            });
        }
        if let Some(works) = &venture.works {
            for (c, s) in works.outputs().into_iter().chain(works.inputs()) {
                let stock = self.stocks.get(s);
                view.holds.push(self.amount(c, stock.quantity, Some(stock.capacity)));
            }
        }
        let wanted = f64::from(self.workers_wanted(v));
        let short_of = |fraction: f64, why: Option<Shortfall>| {
            let n = (wanted * (1.0 - fraction)).round();
            let reason = match why {
                Some(Shortfall::NoReachableWorkers) => ": no town or company housing within reach",
                Some(Shortfall::WageTooLow) => ": the wage is too low",
                Some(Shortfall::Strike) => ": on strike",
                _ => "",
            };
            let remedy = self.remedy_for_hands(v).map(|r| format!("; {r}")).unwrap_or_default();
            format!("short of {n:.0} workers{reason}{remedy}")
        };
        match b.stage {
            Stage::Prospect => {
                view.state = "Prospect".into();
                for m in &b.missing {
                    view.why.push(match *m {
                        Requirement::Capital(short) => format!("short of {short} of capital"),
                        Requirement::Labour(_) => short_of(venture.staffing, venture.shortfall),
                        Requirement::Water(_) => self.dry_words(venture.site),
                        Requirement::Transport(i) => {
                            let n = &b.needs[i];
                            let what = self.catalog.get(n.commodity).name.to_lowercase();
                            let agreed = view.needs.get(i).is_some_and(|n| n.contract.is_some());
                            if agreed && self.our_rails().joined_by_rail(venture.site, n.counterpart) {
                                view.why.push("a line joins it now: it decides at the month's end".into());
                                continue;
                            }
                            if agreed {
                                let end = &self.site(n.counterpart).name;
                                view.why.push(format!("a rate is agreed for its {what}, but no line with a terminal at each end joins it to {end}"));
                                continue;
                            }
                            format!("no transport for its {what} ({})", self.site(n.counterpart).name)
                        }
                        Requirement::Market(i) => {
                            let what = self.catalog.get(b.needs[i].commodity).name.to_lowercase();
                            format!("{what} does not sell for what it costs to make")
                        }
                    });
                }
                if b.missing.is_empty() {
                    view.why.push("waiting for the month's end to decide".into());
                }
            }
            Stage::Failed => view.state = "Failed".into(),
            Stage::Operating | Stage::Struggling if venture.works.is_none() => {
                view.state = "Building".into();
                if let Some(ready) = venture.ready_at {
                    view.why.push(format!("works ready by {}", self.calendar().date(ready)));
                }
            }
            Stage::Operating | Stage::Struggling => {
                view.state = if venture.idle { "Idle".into() } else if b.stage == Stage::Struggling { "Struggling".into() } else { "Working".into() };
                for stall in &venture.stalls {
                    view.why.push(match *stall {
                        Stall::Understaffed => short_of(venture.staffing, venture.shortfall),
                        Stall::Starved { commodity, .. } => format!("out of {}", self.catalog.get(commodity).name.to_lowercase()),
                        Stall::OutputFull { commodity, .. } => {
                            let what = self.catalog.get(commodity).name.to_lowercase();
                            if venture.station.is_some() { format!("store full of {what}; the terminal yard is full too") } else { format!("store full of {what}, nothing collecting") }
                        }
                        Stall::Depleted { .. } => "worked out".into(),
                        Stall::RegrowthLimited { .. } => "cut over; working only what grows back".into(),
                        Stall::NoRecipe => "nothing to make".into(),
                        Stall::ShortOfWater => self.dry_words(venture.site),
                    });
                }
                if venture.staffing < 1.0 && !venture.stalls.contains(&Stall::Understaffed) {
                    view.why.push(short_of(venture.staffing, venture.shortfall));
                }
                if venture.station.is_none() {
                    view.why.push("no terminal within reach".into());
                }
            }
        }
    }

    /// Every town and its plots.
    pub fn towns(&self) -> Vec<TownView> {
        self.towns
            .towns()
            .map(|t| TownView {
                id: t.id,
                name: t.name.clone(),
                at: DVec2::new(t.centre().x, t.centre().z),
                population: t.population(),
                households: t.households,
                kind: if t.housed_for().is_some() { "Company town".into() } else { "Town".into() },
                on_line: t.on_line,
                station: self.station_of(t.id),
                unemployment: t.labour.unemployment,
                wanted: t.wanted,
                water: self.town_water_words(t.id),
                plots: self
                    .towns
                    .plots_of(t.id)
                    .map(|p| PlotView {
                        id: p.id,
                        centre: DVec2::new(p.footprint.centre.x, p.footprint.centre.z),
                        facing: DVec2::new(p.footprint.facing.x, p.footprint.facing.z),
                        frontage: p.footprint.frontage,
                        depth: p.footprint.depth,
                        zone: format!("{:?}", p.zone),
                        building: p.building.map(|b| format!("{:?}", b.kind)),
                        value: p.assessed,
                        owned_by_player: p.owner == PLAYER,
                    })
                    .collect(),
            })
            .collect()
    }

    /// Every terminal.
    pub fn terminals(&self) -> Vec<TerminalView> {
        (0..self.stations.len()).filter_map(|i| self.terminal_view(TerminalId(i as u32))).collect()
    }

    pub fn terminal_view(&self, id: TerminalId) -> Option<TerminalView> {
        let s = self.stations.get(id.index())?;
        let stores = s
            .stores
            .iter()
            .map(|&(c, store, stock)| {
                let kind = self.handling.store(store).map_or("Store", |st| st.kind.spec().name).to_string();
                let held = self.stocks.get(stock);
                StoreView { kind, held: self.amount(c, held.quantity, Some(held.capacity)) }
            })
            .collect();
        let equipment = self
            .handling
            .terminal(id)
            .map(|t| t.spots().iter().flat_map(|sp| sp.machines()).map(|m| m.spec().name.to_string()).collect())
            .unwrap_or_default();
        let serves = (0..self.sites.len())
            .map(|i| SiteId(i as u32))
            .filter(|&site| site != s.site && self.site_at(site).distance(s.at) <= self.rules.serve_reach)
            .collect();
        let trains_here = self.services.keys().copied().filter(|t| self.standing_at(*t) == Some(id)).collect();
        Some(TerminalView {
            id,
            site: s.site,
            name: s.name.clone(),
            at: s.at,
            heading: s.heading,
            length: s.length(),
            stores,
            equipment,
            serves,
            town: s.town,
            trains_here,
        })
    }

    /// Every train.
    pub fn trains(&self) -> Vec<TrainView> {
        self.line.railway.trains().filter_map(|t| self.train_view(t)).collect()
    }

    pub fn train_view(&self, id: TrainId) -> Option<TrainView> {
        let railway = &self.line.railway;
        let vehicles = railway
            .train_vehicles(id)?
            .iter()
            .filter_map(|&v| {
                let vehicle = railway.vehicle(v)?;
                let kind = railway.kind(vehicle.kind)?;
                Some(VehicleView {
                    id: v,
                    kind: kind.key.clone(),
                    name: kind.name.clone(),
                    load: vehicle.hold.load.iter().filter(|(_, q)| *q > 1e-9).map(|&(c, q)| self.amount(c, q, None)).collect(),
                })
            })
            .collect();
        let service = self.services.get(&id);
        let stops = service
            .map(|s| {
                s.stops
                    .iter()
                    .map(|stop| StopView {
                        terminal: stop.terminal,
                        name: self.stations[stop.terminal.index()].name.clone(),
                        unload: stop.unload,
                        load: stop.load.iter().map(|&c| self.catalog.get(c).name.clone()).collect(),
                        wait_for_full: stop.wait_for_full,
                        longest_wait_hours: stop.longest_wait.map(|wait| wait.0 as f64 / 3600.0),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let working = service.is_some_and(|s| s.phase != Phase::Travelling);
        let status = match railway.train_status(id)? {
            TrainStatus::Idle => "Standing, no orders",
            TrainStatus::Running => "Running",
            TrainStatus::Held => "Held for track ahead",
            TrainStatus::Waiting => "Standing",
            TrainStatus::WaitingForRelease if working => "Being worked",
            TrainStatus::WaitingForRelease => "Standing",
            TrainStatus::Stalled => "Stalled on the grade",
            TrainStatus::NoRoute => "No way through",
        };
        let held_until = service
            .filter(|s| s.phase == Phase::Loading)
            .and_then(|s| s.leaves_at())
            .filter(|at| *at > self.now());
        let status = match held_until {
            Some(at) => format!("Standing until {}", self.calendar().time_of_day(at)),
            None => match service.and_then(|s| s.kept_by.as_ref()) {
                Some(kept) => kept.words(),
                None => match service.and_then(|s| s.waiting_in_loop()) {
                    Some(at) => format!("Waiting in a loop until {}", self.calendar().time_of_day(at)),
                    None => status.to_string(),
                },
            },
        };
        Some(TrainView {
            id,
            name: format!("Train {}", id.0 + 1),
            status: self.thirst_of(id).unwrap_or(status),
            vehicles,
            stops,
            next_stop: service.map(|s| s.next),
            working,
            rating: self.tonnage_rating(id),
        })
    }

    /// The player's account.
    pub fn ledger(&self) -> LedgerView {
        let ledger = self.economy.ledger();
        let totals = ledger.current(PLAYER);
        let this_month = Category::ALL
            .iter()
            .map(|&c| (format!("{c:?}"), totals.income(c), totals.cost(c)))
            .filter(|(_, i, o)| *i != Money::ZERO || *o != Money::ZERO)
            .collect();
        let mine: Vec<_> = ledger.entries().iter().filter(|e| e.from == Some(PLAYER) || e.to == Some(PLAYER)).collect();
        let recent = mine
            .iter()
            .rev()
            .take(20)
            .rev()
            .map(|e| {
                let (amount, other) = if e.to == Some(PLAYER) { (e.amount, e.from) } else { (-e.amount, e.to) };
                EntryView {
                    date: self.calendar().date(e.time).to_string(),
                    category: format!("{:?}", e.category),
                    amount,
                    with: other.map_or_else(|| "outside".into(), |p| self.party_name(p)),
                }
            })
            .collect();
        LedgerView {
            cash: self.cash(),
            this_month,
            last_month_profit: ledger.last_statement(PLAYER).map(|s| s.profit()),
            recent,
        }
    }

    /// What every business would pay a carrier today.
    pub fn offers(&self) -> Vec<OfferView> {
        self.economy
            .offers()
            .iter()
            .filter(|o| o.only_carrier.is_none_or(|c| c == PLAYER))
            .filter_map(|o| {
                let b = self.economy.business(o.business)?;
                Some(OfferView {
                    business: b.site,
                    name: b.name.clone(),
                    need: o.need,
                    commodity: self.catalog.get(o.commodity).name.clone(),
                    from: o.from,
                    to: o.to,
                    per_unit: o.per_unit,
                    ceiling: o.ceiling,
                })
            })
            .collect()
    }

    /// Proposals waiting for the player's answer: asks businesses have posted for any
    /// railway, and counters to the player's own.
    pub fn proposals(&self) -> Vec<ProposalView> {
        self.economy
            .open_proposals()
            .filter(|p| p.from_counterparty && p.railway.is_none_or(|r| r == PLAYER))
            .map(|p| {
                let (business, from) = match p.counterparty {
                    Counterparty::Business(b) => (self.economy.business(b).map(|b| b.site), self.business_name(b)),
                    Counterparty::Public(party) => (None, self.party_name(party)),
                };
                ProposalView {
                    id: p.id,
                    business,
                    from,
                    terms: describe(&p.terms, self),
                    reasons: p.objections.iter().map(|o| o.describe()).collect(),
                }
            })
            .collect()
    }

    /// The player's deals, signed and ended.
    pub fn deals(&self) -> Vec<DealView> {
        self.economy
            .deals()
            .iter()
            .filter(|d| d.railway == PLAYER)
            .map(|d| DealView {
                id: d.id,
                with: self.party_name(d.counterparty_party),
                terms: describe(&d.terms, self),
                active: d.is_active(),
                months_left: d.months_left,
            })
            .collect()
    }

    /// Whether a proposal is still open.
    pub fn proposal_open(&self, id: ProposalId) -> bool {
        self.economy.proposal(id).is_some_and(|p| p.status == ProposalStatus::Open)
    }

    /// Cargo in and out of the simulation, and what is inside it now: in stores, on
    /// cart roads and in every vehicle's hold.
    pub fn cargo_accounts(&self) -> Vec<CargoAccount> {
        let mut inside = self.handling.tally(&self.stocks);
        for t in self.line.railway.trains() {
            for &v in self.line.railway.train_vehicles(t).unwrap_or(&[]) {
                if let Some(vehicle) = self.line.railway.vehicle(v) {
                    logistically_handling::add_hold(&mut inside, &vehicle.hold);
                }
            }
        }
        for (_, cut) in self.line.railway.cuts() {
            for &v in &cut.vehicles {
                if let Some(vehicle) = self.line.railway.vehicle(v) {
                    logistically_handling::add_hold(&mut inside, &vehicle.hold);
                }
            }
        }
        self.catalog
            .iter()
            .map(|c| {
                let i = c.id.index();
                CargoAccount {
                    commodity: c.id,
                    name: c.name.clone(),
                    came: self.tally.came.get(i).copied().unwrap_or(0.0),
                    went: self.tally.went.get(i).copied().unwrap_or(0.0),
                    inside: inside.get(i).copied().unwrap_or(0.0),
                }
            })
            .filter(|a| a.came > 0.0 || a.went > 0.0 || a.inside > 0.0)
            .collect()
    }

    /// Sites of a kind of works, by works key: where to find the logging camp.
    pub fn works_sites(&self, works_key: &str) -> Vec<SiteId> {
        self.ventures
            .iter()
            .filter(|v| self.industry.works[v.works_kind.index()].key == works_key)
            .map(|v| v.site)
            .collect()
    }

    /// The home town.
    pub fn home_town(&self) -> TownId {
        self.home_town
    }

    /// A town's market site.
    pub fn market(&self, town: TownId) -> SiteId {
        self.market_of(town)
    }
}
