//! Businesses and their works. A business starts as a prospect in the economy, which
//! decides each month whether it has what it needs to open: capital, transport, a
//! market and hands. Once founded, its works is built on its site and runs, staffed by
//! whoever the towns send. Its goods go between the works' own store and its terminal
//! by horse and cart.
use serde::{Deserialize, Serialize};
use crate::plant::Enlarging;
use crate::records::WorkMonth;
use crate::rules::ProspectKind;
use crate::{Simulation, TerminalId};
use logistically_core::{CommodityId, GameTime, Money, SiteId, Span};
use logistically_economy::{AltTransport, BusinessId, Category, SiteStatus, Stage};
use logistically_handling::{LinkId, LinkKind};
use logistically_industry::{Deposit, RecipeId, Stall, Works, WorksKindId};
use logistically_towns::{Shortfall, TownKind};
use std::collections::VecDeque;

/// Nothing moves between sites in this simulation except by the player's railway: no
/// wagon roads, no rival lines. Every business that needs something moved needs the
/// player.
pub(crate) struct NoOtherTransport;

impl AltTransport for NoOtherTransport {
    fn cost_per_unit(&self, _: SiteId, _: SiteId, _: CommodityId) -> Option<Money> {
        None
    }
}

/// A business on the map and the works it runs or would run.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Venture {
    pub kind: ProspectKind,
    pub works_kind: WorksKindId,
    pub tier: usize,
    pub recipe: RecipeId,
    pub site: SiteId,
    pub business: BusinessId,
    /// The deposit it would work, until the works takes it.
    pub deposit: Option<Deposit>,
    pub works: Option<Works>,
    /// When the works will be ready, once the business is founded.
    pub ready_at: Option<GameTime>,
    /// The terminal its goods go through, once one is in reach.
    pub station: Option<TerminalId>,
    /// Cart roads between its store and the terminal's, each with its running cost an
    /// hour.
    pub carts: Vec<(LinkId, Money)>,
    /// Share of its hands at work, as last worked out, and why it is short.
    pub staffing: f64,
    pub shortfall: Option<Shortfall>,
    /// Why it is not producing, or producing slowly, as of its last hour.
    pub stalls: Vec<Stall>,
    pub idle: bool,
    /// Units of its main product made since it opened.
    pub made: f64,
    /// What it did with its time, oldest month first, the one now running last.
    pub record: VecDeque<WorkMonth>,
    /// Plant on order.
    pub enlarging: Option<Enlarging>,
    /// When plant was last put to work or taken out: its owners judge it from then on.
    pub plant_changed: Option<GameTime>,
}

impl Venture {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        kind: ProspectKind,
        works_kind: WorksKindId,
        tier: usize,
        recipe: RecipeId,
        site: SiteId,
        business: BusinessId,
        deposit: Option<Deposit>,
    ) -> Self {
        Venture {
            kind,
            works_kind,
            tier,
            recipe,
            site,
            business,
            deposit,
            works: None,
            ready_at: None,
            station: None,
            carts: Vec::new(),
            staffing: 0.0,
            shortfall: None,
            stalls: Vec::new(),
            idle: true,
            made: 0.0,
            record: VecDeque::new(),
            enlarging: None,
            plant_changed: None,
        }
    }

    /// Its plant, against one works of its kind as first built.
    pub fn size(&self) -> f64 {
        self.works.as_ref().map_or(1.0, Works::size)
    }
}

impl Simulation {
    /// Workers a venture needs at full staffing.
    pub(crate) fn workers_wanted(&self, v: usize) -> u32 {
        let venture = &self.ventures[v];
        Works::workers_for(&self.industry, venture.works_kind, venture.tier, venture.size())
    }

    /// The share of its workforce a venture could hire from the towns in reach: what a
    /// prospect counts on when it decides whether to open, and what a new works gets
    /// until the towns' next monthly count. Company houses built for it count full.
    pub(crate) fn hands_in_reach(&self, v: usize) -> (f64, Option<Shortfall>) {
        let site = self.ventures[v].site;
        let at = self.site_at(site);
        let walk = logistically_towns::tuning::WALK_RADIUS_M;
        let mut hands = 0.0;
        let mut any = false;
        for town in self.towns.towns().filter(|t| !t.abandoned) {
            let centre = glam::DVec2::new(town.centre().x, town.centre().z);
            let reached = centre.distance(at) <= walk || self.people.commute_minutes(town.id, site).is_some();
            if !reached {
                continue;
            }
            match town.kind {
                TownKind::Company { employer, .. } if employer == site => {
                    let houses: f64 = self
                        .towns
                        .plots_of(town.id)
                        .filter_map(|p| p.building)
                        .map(|b| b.kind.households())
                        .sum();
                    any = true;
                    hands += houses.max(town.households) * town.workers_per_household();
                }
                TownKind::Open => {
                    any = true;
                    hands += town.workforce().iter().sum::<f64>() * self.rules.hireable_share;
                }
                _ => {}
            }
        }
        // Other works close by take their share first.
        for (u, other) in self.ventures.iter().enumerate() {
            if u != v && other.works.is_some() && self.site_at(other.site).distance(at) <= 2.0 * walk {
                hands -= f64::from(self.workers_wanted(u)) * other.staffing;
            }
        }
        let wanted = f64::from(self.workers_wanted(v)).max(1.0);
        let fraction = (hands.max(0.0) / wanted).min(1.0);
        let shortfall = if !any {
            Some(Shortfall::NoReachableWorkers)
        } else if fraction < 1.0 {
            Some(Shortfall::NotEnoughWorkers)
        } else {
            None
        };
        (fraction, shortfall)
    }

    /// Every business's hour: prospects report what hands they could find, founded
    /// businesses build their works, and works run.
    pub(crate) fn run_ventures(&mut self, now: GameTime) {
        for v in 0..self.ventures.len() {
            let business = self.ventures[v].business;
            let Some(stage) = self.economy.business(business).map(|b| b.stage) else {
                continue;
            };
            let open = matches!(stage, Stage::Operating | Stage::Struggling);
            if open && self.ventures[v].works.is_none() && self.ventures[v].ready_at.is_none() {
                let ready = now + Span::days(self.rules.works_build_days);
                self.ventures[v].ready_at = Some(ready);
                let name = self.site(self.ventures[v].site).name.clone();
                let date = self.calendar().date(ready);
                self.note(format!("{name} is founded and is building its works, ready by {date}."));
            }
            if open && self.ventures[v].works.is_none() && self.ventures[v].ready_at.is_some_and(|t| t <= now) {
                self.build_works(v, now);
            }
            if self.ventures[v].works.is_some() && self.ventures[v].station.is_none() {
                self.connect_works(v);
            }
            if self.ventures[v].works.is_some() {
                self.run_works(v, now, open);
                self.finish_plant(v, now);
            } else if stage == Stage::Prospect {
                let (fraction, shortfall) = self.hands_in_reach(v);
                self.ventures[v].staffing = fraction;
                self.ventures[v].shortfall = shortfall;
                let site = self.ventures[v].site;
                let _ = self.economy.report_site(SiteStatus::new(site, fraction));
            }
        }
    }

    fn build_works(&mut self, v: usize, now: GameTime) {
        let year = self.calendar().date(now).year;
        let venture = &mut self.ventures[v];
        let deposit = venture.deposit.take();
        let built = Works::build(
            &self.industry,
            venture.works_kind,
            venture.tier,
            venture.site,
            year,
            now,
            deposit,
            &mut self.stocks,
        );
        let name = self.sites[venture.site.index()].name.clone();
        match built {
            Ok(mut works) => {
                let _ = works.run_only(venture.recipe);
                venture.works = Some(works);
                venture.record.push_back(WorkMonth::new(now));
                self.note(format!("{name}'s works is finished and hiring."));
            }
            Err(refused) => {
                venture.deposit = refused.deposit;
                venture.ready_at = None;
                self.note(format!("{name} could not build its works: {}.", refused.reason));
            }
        }
    }

    /// The terminal nearest a site, if one is within reach of it.
    pub(crate) fn station_serving(&self, site: SiteId) -> Option<TerminalId> {
        let at = self.site_at(site);
        self.stations
            .iter()
            .enumerate()
            .map(|(i, s)| (TerminalId(i as u32), s.at.distance(at)))
            .filter(|(_, d)| *d <= self.rules.serve_reach)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(t, _)| t)
    }

    /// Joins a works to the terminal in reach of it, if there is one: a store at the
    /// terminal for each thing it ships or takes, and a cart road to each.
    fn connect_works(&mut self, v: usize) {
        let site = self.ventures[v].site;
        let Some(terminal) = self.station_serving(site) else {
            return;
        };
        let Some(works) = &self.ventures[v].works else {
            return;
        };
        let distance = self.stations[terminal.index()]
            .at
            .distance(self.site_at(site))
            .max(self.rules.cart_road_min);
        // Only what the recipe it runs makes and uses.
        let recipe = &self.industry.recipes[self.ventures[v].recipe.index()];
        let outputs: Vec<_> = works.outputs().into_iter().filter(|(c, _)| recipe.output_amount(*c) > 0.0).collect();
        let inputs: Vec<_> = works.inputs().into_iter().filter(|(c, _)| recipe.input_amount(*c) > 0.0).collect();
        let mut carts = Vec::new();
        let mut cost = Money::ZERO;
        for (out, (c, stock)) in outputs.iter().map(|o| (true, *o)).chain(inputs.iter().map(|i| (false, *i))) {
            let Ok(store) = self.ensure_store(terminal, c) else {
                continue;
            };
            let (from, to) = if out { (stock, store) } else { (store, stock) };
            match self.handling.build_link(&self.stocks, &self.catalog, LinkKind::CartRoad, from, to, distance) {
                Ok(built) => {
                    cost += built.cost;
                    carts.push((built.id, LinkKind::CartRoad.spec().operating_cost_per_hour));
                }
                Err(error) => self.note(format!("No cart road could be made for {}: {error}", self.catalog.get(c).name)),
            }
        }
        let party = self.economy.business(self.ventures[v].business).map(|b| b.party);
        if let Some(party) = party {
            let _ = self.economy.book(Some(party), None, cost, Category::Capital);
        }
        self.ventures[v].carts = carts;
        self.ventures[v].station = Some(terminal);
        let name = self.site(site).name.clone();
        let station = self.stations[terminal.index()].name.clone();
        self.note(format!("{name} now carts its goods to and from {station}."));
    }

    /// An hour of production.
    fn run_works(&mut self, v: usize, now: GameTime, open: bool) {
        let site = self.ventures[v].site;
        let (fraction, shortfall) = match self.towns.staffing(site) {
            Some(st) => (st.fraction, st.shortfall),
            None => self.hands_in_reach(v),
        };
        let fraction = if open { fraction } else { 0.0 };
        let Some(works) = self.ventures[v].works.as_mut() else {
            return;
        };
        let report = match works.advance(now, fraction, &mut self.stocks) {
            Ok(report) => report,
            Err(error) => {
                let name = self.sites[site.index()].name.clone();
                self.note(format!("{name} could not run: {error:?}"));
                return;
            }
        };
        let mut status = SiteStatus::new(site, fraction.clamp(0.0, 1.0));
        for (c, stock) in works.outputs().into_iter().chain(works.inputs()) {
            let s = self.stocks.get(stock);
            status = status.with_stock(c, s.quantity, s.capacity);
        }
        let main = self.industry.recipes[self.ventures[v].recipe.index()].main_output();
        if let Some(stock) = self.ventures[v].station.and_then(|t| self.stations[t.index()].store_for(main)) {
            status = status.with_goods_at_station(main, self.stocks.get(stock).quantity);
        }
        let customers_full = self.customers_are_full(site, main);
        for &(c, q) in &report.produced {
            crate::Tally::add(&mut self.tally.came, c, q);
        }
        for &(c, q) in &report.consumed {
            crate::Tally::add(&mut self.tally.went, c, q);
        }
        let venture = &mut self.ventures[v];
        let first = venture.made <= 0.0 && report.produced_of(main) > 0.0;
        venture.made += report.produced_of(main);
        if let Some(month) = venture.record.back_mut() {
            month.add(&report, report.produced_of(main), customers_full);
        }
        venture.staffing = fraction;
        venture.shortfall = shortfall;
        venture.stalls = report.stalls;
        venture.idle = report.idle;
        let _ = self.economy.report_site(status);
        if first {
            let name = self.site(site).name.clone();
            let what = self.catalog.get(main).name.to_lowercase();
            self.note(format!("{name} has made its first {what}."));
        }
    }

    /// What each cart road ran up this hour, charged to its business; the rest of the
    /// handling bill is the railway's.
    pub(crate) fn split_handling_costs(&mut self) -> Money {
        let total = self.handling.take_operating_costs();
        let mut carts = Money::ZERO;
        for v in 0..self.ventures.len() {
            let party = self.economy.business(self.ventures[v].business).map(|b| b.party);
            let mut owed = Money::ZERO;
            for &(link, per_hour) in &self.ventures[v].carts {
                // Carts cost what the share of the road's capacity in use costs.
                if let Some(l) = self.handling.link(link) {
                    let full = l.capacity_per_hour() * l.transit_seconds() as f64 / 3600.0;
                    if full > 0.0 {
                        owed += per_hour.scaled((l.in_transit() / full).min(1.0));
                    }
                }
            }
            if let Some(party) = party
                && owed > Money::ZERO
            {
                let _ = self.economy.book(Some(party), None, owed, Category::Operating);
                carts += owed;
            }
        }
        (total - carts).max(Money::ZERO)
    }

}
