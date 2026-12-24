//! The monthly step: labour, migration demand, people leaving and being born, company
//! accounts and unrest, building and abandonment, additions, and the land market.
//!
//! Growth follows the economic-base idea: jobs posted by employers (mines, mills, the
//! railway's own crews and depots) bring households; households support a share of
//! local service jobs; houses and shops go up on lots as people arrive. Without basic
//! jobs a town's people drift away. Inputs arrive as plain data each call.
use crate::events::{SaleMethod, TownError, TownEvent};
use crate::labour::{self, Commute, JobPosting, Pool, Reach, Skill, Staffing};
use crate::migration::{MigrationDemand, MigrationMode, Origin};
use crate::plot::{Building, BuildingKind, PlotId, Zone};
use crate::town::{SalePolicy, TownKind};
use crate::tuning as t;
use crate::value::Market;
use crate::world::Towns;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use logistically_core::{GameTime, Ground, Money, PartyId, SiteId, Span, TownId};

/// Conditions at a town this month, from other subsystems.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct TownConditions {
    pub town: TownId,
    /// Passenger and freight service at the station, 0 (none) to 1 (frequent trains
    /// to everywhere that matters).
    pub service: f64,
    /// Basic goods (food, fuel, clothing, tools) on sale, 0 (none) to 1 (plenty).
    pub goods: f64,
}

/// What the rest of the game tells towns each call. Missing towns get no service and
/// [`t::DEFAULT_GOODS`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Inputs<'a> {
    pub jobs: &'a [JobPosting],
    pub commutes: &'a [Commute],
    pub conditions: &'a [TownConditions],
}

/// What an [`Towns::advance`] call produced. Events are taken separately with
/// [`Towns::take_events`].
#[derive(Clone, PartialEq, Debug, Default)]
pub struct AdvanceReport {
    pub months: u32,
    /// Per posting, as of the last month stepped.
    pub staffing: Vec<Staffing>,
    pub migration: Vec<MigrationDemand>,
}

impl Towns {
    /// Brings towns up to `now` in whole months. Many months may pass in one call;
    /// part of a month waits for the next call.
    pub fn advance(&mut self, now: GameTime, inputs: &Inputs, ground: &dyn Ground) -> Result<AdvanceReport, TownError> {
        if now < self.clock {
            return Err(TownError::TimeWentBackwards);
        }
        for j in inputs.jobs {
            if !j.at.is_finite() || j.wage.iter().any(|w| *w < Money::ZERO) {
                return Err(TownError::BadInput("job position not finite or wage negative"));
            }
        }
        if inputs
            .conditions
            .iter()
            .any(|c| !c.service.is_finite() || !c.goods.is_finite())
        {
            return Err(TownError::BadInput("town conditions not finite"));
        }
        let commutes = labour::commute_table(inputs.commutes);
        let step = Span::days(t::STEP_DAYS);
        let mut months = 0;
        while self.clock + step <= now {
            self.clock += step;
            self.step_month(self.clock, inputs, &commutes, ground);
            months += 1;
        }
        Ok(AdvanceReport {
            months,
            staffing: self.staffing.clone(),
            migration: self.demand.clone(),
        })
    }

    fn step_month(&mut self, now: GameTime, inputs: &Inputs, commutes: &HashMap<(TownId, SiteId), f64>, ground: &dyn Ground) {
        self.apply_conditions(inputs.conditions);
        let striking = self.strikes();
        let left = self.match_workers(inputs.jobs, commutes, &striking);
        self.demand = self.plan_migration(inputs.jobs, commutes, &left);
        self.population_change();
        self.company_accounts();
        for n in 0..self.towns.len() {
            if self.towns[n].abandoned {
                continue;
            }
            let id = self.towns[n].id;
            self.occupy_and_abandon(id);
            if matches!(self.towns[n].kind, TownKind::Open) {
                self.grow_buildings(id, now, ground);
            }
            self.update_market(id);
            self.check_ghost(id);
        }
        if self.migration_mode == MigrationMode::SettleDirectlyWithoutTransport {
            for d in std::mem::take(&mut self.demand) {
                let people = match d.from {
                    Origin::Town(from) => self.board(from, d.people).unwrap_or(0),
                    Origin::OffMap => d.people,
                };
                if people > 0 {
                    let _ = self.arrive(d.to, d.from, people);
                }
            }
        }
    }

    fn apply_conditions(&mut self, conditions: &[TownConditions]) {
        for tw in &mut self.towns {
            tw.service = 0.0;
            tw.goods = t::DEFAULT_GOODS;
        }
        for c in conditions {
            if let Some(tw) = self.towns.get_mut(c.town.index()) {
                tw.service = c.service.clamp(0.0, 1.0);
                tw.goods = c.goods.clamp(0.0, 1.0);
            }
        }
        for tw in &mut self.towns {
            if let TownKind::Company { terms, .. } = tw.kind
                && terms.store
            {
                tw.goods = tw.goods.max(t::COMPANY_STORE_GOODS);
            }
        }
    }

    /// Employers whose housed workers strike this month.
    fn strikes(&mut self) -> Vec<SiteId> {
        let mut out = Vec::new();
        for tw in &mut self.towns {
            if let (Some(employer), false) = (tw.housed_for(), tw.abandoned)
                && tw.unrest > t::STRIKE_THRESHOLD
                && tw.households > 0.0
            {
                out.push(employer);
                tw.unrest *= t::UNREST_AFTER_STRIKE;
                self.events.push(TownEvent::Strike { town: tw.id, employer });
            }
        }
        out
    }

    /// Matches workers to posted jobs and local service work. Returns each town's
    /// workers still out of work, by class.
    fn match_workers(&mut self, jobs: &[JobPosting], commutes: &HashMap<(TownId, SiteId), f64>, striking: &[SiteId]) -> Vec<[f64; 2]> {
        let pools: Vec<Pool> = self
            .towns
            .iter()
            .map(|tw| Pool {
                town: tw.id,
                at: tw.centre(),
                available: if tw.abandoned { [0.0; 2] } else { tw.workforce() },
                housed_for: tw.housed_for(),
            })
            .collect();
        let m = labour::match_labour(&pools, jobs, commutes, striking);
        let mut left_all = Vec::with_capacity(pools.len());
        for (k, tw) in self.towns.iter_mut().enumerate() {
            let wf = pools[k].available;
            let mut left = [wf[0] - m.employed[k][0], wf[1] - m.employed[k][1]];
            let service_jobs = match tw.kind {
                TownKind::Open => t::SERVICE_JOBS_PER_HOUSEHOLD * tw.households * (0.5 + 0.5 * tw.goods),
                TownKind::Company { terms, .. } if terms.store => t::STORE_JOBS_PER_HOUSEHOLD * tw.households,
                _ => 0.0,
            };
            let take_u = service_jobs.min(left[0]).max(0.0);
            left[0] -= take_u;
            let take_s = (service_jobs - take_u).min(left[1]).max(0.0);
            left[1] -= take_s;
            let service = take_u + take_s;
            let employed = m.employed[k][0] + m.employed[k][1] + service;
            let total = wf[0] + wf[1];
            tw.labour = crate::town::LabourStats {
                workforce: wf,
                employed: m.employed[k],
                service_employed: service,
                unemployment: if total > 1e-9 { (1.0 - employed / total).max(0.0) } else { 0.0 },
                mean_wage: if employed > 1e-9 { (m.earnings[k] + service * t::SERVICE_WAGE) / employed } else { 0.0 },
            };
            left_all.push(left);
        }
        self.staffing = m.staffing;
        left_all
    }

    /// Spare housing in a company town or camp, in households (workers in a camp).
    fn spare_housing(&self, town: TownId) -> f64 {
        let Some(tw) = self.town(town) else { return 0.0 };
        let capacity: f64 = self
            .plots_of(town)
            .filter_map(|p| p.building)
            .map(|b| b.kind.households() + b.kind.workers_housed())
            .sum();
        (capacity - tw.households).max(0.0)
    }

    /// Who wants to move where. Unfilled jobs draw workers to the nearest place they
    /// could live and reach the job from; a served town with work draws hopefuls.
    /// Movers come from towns with workers to spare, nearest first, and the rest from
    /// off the map.
    fn plan_migration(&mut self, jobs: &[JobPosting], commutes: &HashMap<(TownId, SiteId), f64>, left: &[[f64; 2]]) -> Vec<MigrationDemand> {
        let n = self.towns.len();
        let mut want = vec![[0.0f64; 2]; n];
        let spare: Vec<f64> = (0..n)
            .map(|k| match self.towns[k].kind {
                TownKind::Open => f64::INFINITY,
                _ => self.spare_housing(self.towns[k].id),
            })
            .collect();
        for (j, job) in jobs.iter().enumerate() {
            let Some(st) = self.staffing.get(j) else { continue };
            if st.on_strike {
                continue;
            }
            let mut best: Option<((u8, f64), usize, Reach)> = None;
            for (k, tw) in self.towns.iter().enumerate() {
                if tw.abandoned {
                    continue;
                }
                let Some(r) = labour::reach(tw.id, tw.centre(), tw.housed_for(), job.site, job.at, commutes) else {
                    continue;
                };
                let rank = match r {
                    Reach::Housed if spare[k] > 1e-9 => (0, 0.0),
                    Reach::Walk if matches!(tw.kind, TownKind::Open) => (1, tw.centre().distance(job.at)),
                    Reach::Commute(m) if matches!(tw.kind, TownKind::Open) => (2, m),
                    _ => continue,
                };
                if best.is_none_or(|b| rank.partial_cmp(&b.0) == Some(std::cmp::Ordering::Less)) {
                    best = Some((rank, k, r));
                }
            }
            let Some((_, home, how)) = best else { continue };
            for class in Skill::ALL {
                let c = class.index();
                let vacancy = (st.wanted[c] - st.filled[c]).max(0.0);
                // Nobody moves for a job that pays less than they would take.
                if job.wage[c].as_dollars() * how.wage_share() >= class.reservation_wage() {
                    want[home][c] += vacancy;
                }
            }
        }

        let mut demand = Vec::new();
        // Workers each town could send, in people, nearest destinations first.
        let mut can_send: Vec<f64> = (0..n)
            .map(|k| {
                let tw = &self.towns[k];
                let wf = tw.workforce();
                let excess: f64 = (0..2).map(|c| (left[k][c] - t::FRICTIONAL_UNEMPLOYMENT * wf[c]).max(0.0)).sum();
                excess / tw.workers_per_household() * tw.people_per_household()
            })
            .collect();
        for k in 0..n {
            let tw = &self.towns[k];
            if tw.abandoned {
                continue;
            }
            let wph = tw.workers_per_household();
            let mut households = (want[k][0] + want[k][1]) / wph;
            let mut skilled = want[k][1] / wph;
            if matches!(tw.kind, TownKind::Open)
                && tw.on_line
                && tw.labour.unemployment < t::SPECULATIVE_MAX_UNEMPLOYMENT
            {
                let hopefuls = (t::SPECULATIVE_BASE_HOUSEHOLDS + t::SPECULATIVE_INFLOW * tw.households) * tw.service * tw.goods;
                households += hopefuls;
                skilled += hopefuls * t::DEFAULT_SKILLED_SHARE;
            }
            households = households.min(spare[k]);
            let people = households * tw.people_per_household();
            let skilled_share = if households > 1e-9 { (skilled / households).min(1.0) } else { t::DEFAULT_SKILLED_SHARE };
            let (to, centre) = (tw.id, tw.centre());
            let tw = &mut self.towns[k];
            tw.wanted = people;
            tw.wanted_skilled_share = skilled_share;
            if people < 0.5 {
                continue;
            }
            let mut sources: Vec<usize> = (0..n).filter(|&s| s != k && can_send[s] >= 1.0).collect();
            sources.sort_by(|&a, &b| {
                let da = self.towns[a].centre().distance(centre);
                let db = self.towns[b].centre().distance(centre);
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            });
            let mut remaining = people;
            for s in sources {
                let take = remaining.min(can_send[s]).floor();
                if take >= 1.0 {
                    can_send[s] -= take;
                    remaining -= take;
                    demand.push(MigrationDemand {
                        from: Origin::Town(self.towns[s].id),
                        to,
                        people: take as u32,
                        skilled_share,
                    });
                }
                if remaining < 1.0 {
                    break;
                }
            }
            let rest = remaining.round();
            if rest >= 1.0 {
                demand.push(MigrationDemand {
                    from: Origin::OffMap,
                    to,
                    people: rest as u32,
                    skilled_share,
                });
            }
        }
        demand
    }

    /// People leaving by their own means, turnover, births, and camp followers.
    fn population_change(&mut self) {
        for tw in &mut self.towns {
            if tw.abandoned {
                continue;
            }
            let h = tw.households;
            let wf: f64 = tw.workforce().iter().sum();
            let excess_workers = (tw.labour.unemployment - t::FRICTIONAL_UNEMPLOYMENT).max(0.0) * wf;
            let mut leave = t::ROAD_DEPARTURE_RATE * excess_workers / tw.workers_per_household();
            if tw.goods < t::GOODS_SHORTAGE_LINE {
                leave += t::GOODS_SHORTAGE_DEPARTURE * (t::GOODS_SHORTAGE_LINE - tw.goods) / t::GOODS_SHORTAGE_LINE * h;
            }
            if tw.housed_for().is_some() {
                leave += (t::TURNOVER_BASE + t::TURNOVER_AT_FULL_UNREST * tw.unrest) * h;
            }
            let leave = leave.min(h);
            tw.households -= leave;
            if leave * tw.people_per_household() > 0.01 {
                self.events.push(TownEvent::MigrantsLeft {
                    town: tw.id,
                    people: leave * tw.people_per_household(),
                });
            }
            if !tw.is_camp() && tw.labour.unemployment < 0.15 {
                tw.households += tw.households * t::NATURAL_INCREASE_PER_YEAR / 12.0;
            }
            if tw.is_camp() {
                let target = t::CAMP_FOLLOWERS_PER_WORKER * tw.households;
                tw.followers += t::FOLLOWER_RESPONSE * (target - tw.followers);
            }
            tw.peak_households = tw.peak_households.max(tw.households);
        }
    }

    /// Rent and store income for company towns, and unrest in company towns and camps.
    fn company_accounts(&mut self) {
        for n in 0..self.towns.len() {
            let tw = &self.towns[n];
            if tw.abandoned || tw.housed_for().is_none() {
                continue;
            }
            let (id, h, wph) = (tw.id, tw.households, tw.workers_per_household());
            let wage_per_household = if tw.labour.mean_wage > 0.0 {
                tw.labour.mean_wage * wph
            } else {
                t::RESERVATION_WAGE_UNSKILLED * wph
            };
            let mut burden = 0.0;
            if let TownKind::Company { owner, terms, .. } = tw.kind {
                let houses: f64 = self
                    .plots_of(id)
                    .filter_map(|p| p.building)
                    .map(|b| b.kind.households())
                    .sum();
                let occupied = h.min(houses);
                let overcharge = if terms.store {
                    t::HOUSEHOLD_SPENDING * terms.store_markup / (1.0 + terms.store_markup)
                } else {
                    0.0
                };
                let rent = terms.rent.scaled(occupied);
                let store = Money::dollars(overcharge * h);
                if rent > Money::ZERO || store > Money::ZERO {
                    self.events.push(TownEvent::CompanyIncome { town: id, owner, rent, store });
                }
                burden = (terms.rent.as_dollars() + overcharge) / wage_per_household.max(1.0);
            }
            let tw = &mut self.towns[n];
            let reservation = t::RESERVATION_WAGE_UNSKILLED;
            let wage_gap = if tw.labour.mean_wage > 0.0 {
                ((reservation - tw.labour.mean_wage) / reservation).max(0.0)
            } else {
                0.0
            };
            let goods_gap = ((t::GOODS_SHORTAGE_LINE - tw.goods) / t::GOODS_SHORTAGE_LINE).max(0.0);
            let target = (t::UNREST_PER_EXCESS_BURDEN * (burden - t::FAIR_BURDEN).max(0.0)
                + t::UNREST_PER_WAGE_SHORTFALL * wage_gap
                + t::UNREST_PER_GOODS_SHORTFALL * goods_gap)
                .clamp(0.0, 1.0);
            tw.unrest += t::UNREST_RESPONSE * (target - tw.unrest);
        }
    }

    /// Fills homes best first; homes left empty long enough are abandoned.
    fn occupy_and_abandon(&mut self, town: TownId) {
        let Some(tw) = self.town(town) else { return };
        let open = matches!(tw.kind, TownKind::Open);
        let households = tw.households;
        let mut capacity = 0.0;
        let mut homes: Vec<(PlotId, Money, f64)> = self
            .plots_of(town)
            .filter_map(|p| {
                let b = p.building?;
                let cap = b.kind.households() + b.kind.workers_housed();
                capacity += cap;
                (cap > 0.0).then_some((p.id, p.assessed, cap))
            })
            .collect();
        // Only when some homes stand empty does it matter which: the least valuable.
        if households < capacity {
            homes.sort_by_key(|h| std::cmp::Reverse(h.1));
        }
        let mut remaining = households;
        for (id, _, cap) in homes {
            let occupied = remaining > 0.05;
            remaining -= cap;
            let Ok(p) = self.plot_mut(id) else { continue };
            let Some(b) = p.building.as_mut() else { continue };
            b.occupied = occupied;
            b.months_empty = if occupied { 0 } else { b.months_empty + 1 };
            let kind = b.kind;
            if open && b.months_empty >= t::ABANDON_MONTHS && matches!(kind, BuildingKind::House | BuildingKind::Shop) {
                p.building = None;
                self.events.push(TownEvent::BuildingAbandoned { town, plot: id, kind });
            }
        }
    }

    /// Houses for households without one, shops as the town can support them, church,
    /// school and hall as it grows, and a new addition when vacant lots run low or
    /// settlers cannot find a lot they can afford (outer lots are cheaper, being
    /// further from the station).
    fn grow_buildings(&mut self, town: TownId, now: GameTime, ground: &dyn Ground) {
        let Some(tw) = self.town(town) else { return };
        let h = tw.households;
        let wage = if tw.labour.mean_wage > 0.0 { tw.labour.mean_wage } else { t::RESERVATION_WAGE_UNSKILLED };
        let budget = Money::dollars(wage * t::WORKERS_PER_HOUSEHOLD * t::LOT_AFFORD_MONTHS);
        let (goods, residents, company) = (tw.goods, tw.residents, tw.townsite_company);
        let selling = tw.sale_policy == SalePolicy::PriceList;
        let interest = tw.wanted >= 1.0 || h >= 1.0;
        // One pass over the plots: what stands, and which residential lots are free.
        let (mut units, mut shops, mut civic) = (0.0, 0.0, 0usize);
        let (mut residential, mut vacant) = (0usize, 0usize);
        let mut owned: Vec<(PlotId, Money)> = Vec::new();
        let mut buyable: Vec<(PlotId, Money, Money, PartyId)> = Vec::new();
        for p in self.plots_of(town) {
            match p.building.map(|b| b.kind) {
                Some(BuildingKind::House) => units += 1.0,
                Some(BuildingKind::Shop) => {
                    units += 1.0;
                    shops += 1.0;
                }
                Some(BuildingKind::Church | BuildingKind::School | BuildingKind::Hall) => civic += 1,
                Some(_) => {}
                None if p.zone == Zone::Residential => {
                    let listed = self.listed.contains(&p.id);
                    if p.owner == residents {
                        owned.push((p.id, p.assessed));
                        vacant += 1;
                    } else if (p.owner == company && selling) || listed {
                        vacant += 1;
                        let asking = p.assessed.scaled(t::PRICE_LIST_MARKUP);
                        if asking <= budget {
                            buyable.push((p.id, p.assessed, asking, p.owner));
                        }
                    } else if p.owner == company {
                        vacant += 1;
                    }
                }
                None => {}
            }
            if p.zone == Zone::Residential {
                residential += 1;
            }
        }
        if (h / t::HOUSEHOLDS_PER_SHOP * goods).floor() > shops
            && let Some(plot) = self.lot_for_building(town, Zone::Commercial, budget.scaled(3.0))
        {
            self.raise(town, plot, BuildingKind::Shop, now);
            units += 1.0;
        }
        let need = (h - units).ceil().max(0.0);
        let allowed = (t::BUILDS_PER_MONTH_BASE + t::BUILDS_PER_MONTH_PER_HOUSEHOLD * h).floor();
        let to_build = need.min(allowed) as usize;
        let mut short_of_lots = false;
        if to_build > 0 {
            // Settlers build on lots they already hold first, then buy the best lot
            // they can afford from the price list.
            owned.sort_by_key(|o| std::cmp::Reverse(o.1));
            buyable.sort_by_key(|b| std::cmp::Reverse(b.1));
            let (mut owned, mut buyable) = (owned.into_iter(), buyable.into_iter());
            for _ in 0..to_build {
                let plot = if let Some((id, _)) = owned.next() {
                    id
                } else if let Some((id, _, asking, seller)) = buyable.next()
                    && self.complete_sale(id, seller, residents, asking, SaleMethod::PriceList).is_ok()
                {
                    id
                } else {
                    short_of_lots = true;
                    break;
                };
                self.raise(town, plot, BuildingKind::House, now);
                vacant = vacant.saturating_sub(1);
            }
        }
        let kinds = [BuildingKind::Church, BuildingKind::School, BuildingKind::Hall];
        for (n, threshold) in t::CIVIC_THRESHOLDS.iter().enumerate() {
            if h >= *threshold && civic <= n {
                // Townsite companies gave lots for churches and schools.
                if let Some(plot) = self.lot_for_building(town, Zone::Civic, Money(i64::MAX)) {
                    self.raise(town, plot, kinds[n], now);
                    civic += 1;
                }
            }
        }
        let floor = (t::ADDITION_MIN_VACANT_LOTS as f64).max(t::ADDITION_MIN_VACANT_SHARE * residential as f64);
        if interest && ((vacant as f64) < floor || short_of_lots) {
            let _ = self.plat_addition(town, ground);
        }
    }

    /// The best vacant lot of a zone the residents already own or can buy from the
    /// price list within `budget`; bought if need be.
    fn lot_for_building(&mut self, town: TownId, zone: Zone, budget: Money) -> Option<PlotId> {
        let tw = self.town(town)?;
        let (residents, company, policy) = (tw.residents, tw.townsite_company, tw.sale_policy);
        let mut owned: Option<(PlotId, Money)> = None;
        let mut buyable: Option<(PlotId, Money, Money, PartyId)> = None;
        for p in self.plots_of(town) {
            if p.zone != zone || p.building.is_some() {
                continue;
            }
            let listed = self.listed.contains(&p.id) && zone != Zone::Civic;
            if p.owner == residents {
                if owned.is_none_or(|o| p.assessed > o.1) {
                    owned = Some((p.id, p.assessed));
                }
            } else if (p.owner == company && policy == SalePolicy::PriceList) || listed {
                let asking = if zone == Zone::Civic { Money::ZERO } else { p.assessed.scaled(t::PRICE_LIST_MARKUP) };
                if asking <= budget && buyable.is_none_or(|b| p.assessed > b.1) {
                    buyable = Some((p.id, p.assessed, asking, p.owner));
                }
            }
        }
        if let Some((id, _)) = owned {
            return Some(id);
        }
        let (id, _, price, seller) = buyable?;
        let method = if zone == Zone::Civic { SaleMethod::Offer } else { SaleMethod::PriceList };
        self.complete_sale(id, seller, residents, price, method).ok()?;
        Some(id)
    }

    fn raise(&mut self, town: TownId, plot: PlotId, kind: BuildingKind, now: GameTime) {
        let Ok(p) = self.plot_mut(plot) else { return };
        p.building = Some(Building {
            kind,
            built: now,
            occupied: true,
            months_empty: 0,
        });
        let owner = p.owner;
        self.events.push(TownEvent::Built { town, plot, kind, owner });
    }

    fn update_market(&mut self, town: TownId) {
        let Some(tw) = self.town(town) else { return };
        let (mut lots, mut built, mut homes) = (0.0, 0.0, 0.0);
        for p in self.plots_of(town) {
            if p.zone == Zone::Residential {
                lots += 1.0;
                if p.building.is_some() {
                    built += 1.0;
                }
            }
            homes += p.building.map_or(0.0, |b| b.kind.households() + b.kind.workers_housed());
        }
        let occupancy = if lots > 0.0 { built / lots } else { 0.0 };
        let pop = tw.population();
        // Demand: people on their way, and people here living in tents and shacks.
        let unhoused = (tw.households - homes).max(0.0) * tw.people_per_household();
        let market = Market::new(pop, occupancy, (tw.wanted + unhoused) / pop.max(50.0));
        if let Ok(tw) = self.town_mut(town) {
            tw.market = market;
        }
        self.reassess(town);
    }

    fn check_ghost(&mut self, town: TownId) {
        let Some(tw) = self.town(town) else { return };
        if !matches!(tw.kind, TownKind::Open)
            || tw.households >= t::GHOST_TOWN_HOUSEHOLDS
            || tw.peak_households < t::GHOST_TOWN_PEAK_HOUSEHOLDS
        {
            return;
        }
        let homes_left = self
            .plots_of(town)
            .any(|p| matches!(p.building.map(|b| b.kind), Some(BuildingKind::House | BuildingKind::Shop)));
        if !homes_left && let Ok(tw) = self.town_mut(town) {
            tw.abandoned = true;
            tw.households = 0.0;
            self.events.push(TownEvent::TownAbandoned { town });
        }
    }
}
