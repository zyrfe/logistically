//! What the owners of a works do about the service they get. Each month they look at the
//! last half year. A works that ran close to all its plant could do, whose store was kept
//! clear and whose customers would take more, puts in more plant out of its own till, or,
//! if that is short, asks the railway to put some up. One that stood idle for want of
//! trains takes plant out of use. One whose dealers are overstocked goes on short time.
//! A prospect says before anything is built what service it would need.
//!
//! None of this answers to trains as such: a works with trains to spare and nothing left
//! to sell, or no more hands, does not grow.
use crate::map::SiteKind;
use crate::records::WorkMonth;
use crate::trains::unit_name;
use crate::ventures::Venture;
use crate::{Simulation, TerminalId};
use logistically_core::{CommodityId, GameTime, Money, SiteId, Span};
use logistically_economy::{Direction, Stage};
use logistically_industry::{Cause, Works};
use serde::{Deserialize, Serialize};

/// Plant on order.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct Enlarging {
    pub ready: GameTime,
    /// The size it will be, or a better kind of plant altogether.
    pub to: Plant,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) enum Plant {
    Size(f64),
    NextTier,
}

/// One thing owners look for before they enlarge a works.
#[derive(Clone, PartialEq, Debug)]
pub struct CheckView {
    pub met: bool,
    /// "Its store kept clear: full 3% of the time (at most 5%)".
    pub words: String,
}

/// A works' plant and what its owners mean to do about it.
#[derive(Clone, PartialEq, Debug)]
pub struct PlantView {
    /// Against one works of its kind as first built.
    pub size: f64,
    /// The share of its plant its owners will run, for want of customers.
    pub orders: f64,
    /// Months of its record they go by, and how many they want.
    pub months_seen: usize,
    pub months_wanted: usize,
    /// When plant on order will be ready.
    pub enlarging: Option<GameTime>,
    /// What enlarging would cost its owners.
    pub cost: Money,
    /// What they look for. All met, and it enlarges at the month's end.
    pub checks: Vec<CheckView>,
    pub words: String,
}

/// The service one need of a business calls for.
#[derive(Clone, PartialEq, Debug)]
pub struct ServiceNeedView {
    /// Index into the business's needs.
    pub index: usize,
    pub commodity: CommodityId,
    pub name: String,
    pub inbound: bool,
    pub unit: &'static str,
    /// Units a week at full work.
    pub a_week: f64,
    /// The wagon that suits it, and loads of it a week.
    pub wagon: String,
    pub wagons_a_week: f64,
    /// Trains a week it takes to keep its store from filling, however long they are.
    pub trains_a_week: f64,
    /// Whether it has a station within reach, a rate agreed, and room enough on the trains
    /// that call. The last is `None` before any train has.
    pub station: bool,
    pub rate: bool,
    pub room: Option<bool>,
    pub words: String,
}

impl Simulation {
    /// Averages of a share over the last complete months, if there are enough of them.
    fn lately(&self, venture: &Venture, of: impl Fn(&WorkMonth) -> f64) -> f64 {
        let months: Vec<&WorkMonth> = self.months_judged(venture).collect();
        months.iter().map(|m| of(m)).sum::<f64>() / months.len().max(1) as f64
    }

    /// The last complete months of a works' record, since its plant was last changed.
    fn months_judged<'a>(&self, venture: &'a Venture) -> impl Iterator<Item = &'a WorkMonth> + use<'a> {
        let since = venture.plant_changed;
        let complete = venture.record.len().saturating_sub(1);
        venture.record.iter().take(complete).filter(move |m| since.is_none_or(|t| m.start >= t)).rev().take(self.rules.plant_months)
    }

    /// What a month's full work of a works' main product comes to at its present size.
    fn full_month(&self, v: usize) -> f64 {
        let venture = &self.ventures[v];
        let product = self.main_product(venture);
        let recipe = &self.industry.recipes[venture.recipe.index()];
        let tier = &self.industry.works[venture.works_kind.index()].tiers[venture.tier];
        let grade = venture.works.as_ref().and_then(|w| w.deposit()).map_or(1.0, |d| d.grade);
        tier.capacity * venture.size() * grade / recipe.work.max(1e-9) * recipe.output_amount(product) * self.rules.days_per_month
    }

    /// Units a month more that the customers a works can reach would take at a good price:
    /// the markets it sells in, the works it feeds, and the market it was built for.
    fn room_to_sell(&self, v: usize) -> f64 {
        let venture = &self.ventures[v];
        let c = self.main_product(venture);
        let mut customers: Vec<SiteId> = self.customers_of(venture.site, c).into_iter().map(|(to, _)| to).collect();
        if let Some(b) = self.economy.business(venture.business) {
            for n in b.needs.iter().filter(|n| n.direction == Direction::Out && n.commodity == c) {
                let reached = matches!(self.site(n.counterpart).kind, SiteKind::Market(t) if self.station_of(t).is_some());
                if reached && !customers.contains(&n.counterpart) {
                    customers.push(n.counterpart);
                }
            }
        }
        customers.into_iter().map(|to| self.would_take_more(to, c)).sum()
    }

    fn would_take_more(&self, to: SiteId, c: CommodityId) -> f64 {
        match self.site(to).kind {
            SiteKind::Market(_) => {
                let bought = self.markets.dealers.get(&(to, c)).map_or(0.0, |d| d.bought[1]);
                (self.dealers_sell(to, c) - bought).max(0.0)
            }
            SiteKind::Works(u) => {
                let uses = self
                    .economy
                    .business(self.ventures[u].business)
                    .into_iter()
                    .flat_map(|b| &b.needs)
                    .filter(|n| n.direction == Direction::In && n.commodity == c)
                    .map(|n| n.per_month)
                    .sum::<f64>();
                let had: f64 = self.markets.sent.iter().filter(|((_, g), _)| *g == c).flat_map(|(_, s)| s).filter(|(s, _)| *s == to).map(|(_, q)| q[1]).sum();
                (uses - had).max(0.0)
            }
            _ => 0.0,
        }
    }

    /// The next plant a works could put in, and its cost: more of the same up to a limit,
    /// then the next kind if the year has it.
    fn next_plant(&self, v: usize) -> Option<(Plant, Money, f64)> {
        let venture = &self.ventures[v];
        let size = venture.size();
        let kind = &self.industry.works[venture.works_kind.index()];
        let tier = &kind.tiers[venture.tier];
        let step = self.rules.plant_step;
        if size + step <= self.rules.plant_most + 1e-9 {
            return Some((Plant::Size(size + step), tier.cost.money.scaled(step), (size + step) / size));
        }
        let next = kind.tiers.get(venture.tier + 1)?;
        let year = self.calendar().date(self.now()).year;
        // Not one that burns something nobody brings.
        let runs = next.recipes.contains(&venture.recipe) && next.supplies.is_empty() && next.capacity > tier.capacity * size;
        if next.year > year || !runs {
            return None;
        }
        Some((Plant::NextTier, kind.upgrade_cost(venture.tier + 1)?.money, next.capacity / (tier.capacity * size)))
    }

    /// What the owners look for before they enlarge, and whether it is so.
    fn growth_checks(&self, v: usize, cost: Money, by: f64) -> Vec<CheckView> {
        let r = &self.rules;
        let venture = &self.ventures[v];
        let percent = |x: f64| format!("{:.0}%", (x * 100.0).max(0.0).abs());
        let mut checks = Vec::new();
        let seen = self.months_judged(venture).count();
        checks.push(CheckView { met: seen >= r.plant_months, words: format!("{seen} month{} of steady work seen (wants {})", if seen == 1 { "" } else { "s" }, r.plant_months) });
        let ran = self.lately(venture, WorkMonth::share_ran);
        checks.push(CheckView { met: ran >= r.plant_ran, words: format!("Ran at {} of its plant (wants {})", percent(ran), percent(r.plant_ran)) });
        let full = self.lately(venture, |m| m.share_lost(|c| matches!(c, Cause::StoreFull(_))));
        checks.push(CheckView {
            met: full <= r.plant_store_full,
            words: format!("Trains kept its store clear: full {} of the time (at most {})", percent(full), percent(r.plant_store_full)),
        });
        let c = self.main_product(venture);
        // What the new plant could make over what the old did make, not over what it could.
        let made = self.lately(venture, |m| if m.days > 0.0 { m.made / m.days * r.days_per_month } else { 0.0 });
        let more = (self.full_month(v) * by - made).max(0.0);
        let room = self.room_to_sell(v);
        let goods = self.catalog.get(c);
        let unit = unit_name(goods.unit);
        checks.push(CheckView {
            met: room >= more * r.plant_sold,
            words: format!("Customers would take {room:.0}{unit} a month more (the new plant would make {more:.0}{unit} more)"),
        });
        let profit = self.profit_lately(v);
        checks.push(CheckView { met: profit > Money::ZERO, words: format!("Its trade pays: {profit} over the same months") });
        let (cash, reserve) = self.till(v);
        checks.push(CheckView { met: cash >= cost + reserve, words: format!("{cost} to spend and {reserve} in hand (has {cash})") });
        checks
    }

    /// What a business made over the months its owners go by.
    fn profit_lately(&self, v: usize) -> Money {
        let venture = &self.ventures[v];
        let Some(b) = self.economy.business(venture.business) else {
            return Money::ZERO;
        };
        let months = self.months_judged(venture).count();
        let statements: Vec<_> = self.economy.ledger().statements_for(b.party).collect();
        statements.iter().rev().take(months).map(|s| s.profit()).sum()
    }

    /// A business's cash, and what its owners will not spend below.
    fn till(&self, v: usize) -> (Money, Money) {
        let b = self.economy.business(self.ventures[v].business);
        b.map_or((Money::ZERO, Money::ZERO), |b| (self.economy.cash(b.party), b.fixed_per_month.scaled(self.rules.plant_reserve_months)))
    }

    /// The owners' month: every works judged on its record, once the month's money is
    /// settled.
    pub(crate) fn judge_plant(&mut self, now: GameTime) {
        for v in 0..self.ventures.len() {
            let open = self.economy.business(self.ventures[v].business).is_some_and(|b| b.is_open());
            if !open || self.ventures[v].works.is_none() {
                continue;
            }
            self.set_hours_to_orders(v);
            if self.ventures[v].enlarging.is_some() || self.ventures[v].station.is_none() {
                continue;
            }
            if self.months_judged(&self.ventures[v]).count() < self.rules.plant_months {
                continue;
            }
            if !self.enlarge(v, now) {
                self.cut_back(v, now);
            }
        }
    }

    /// Short time while the dealers it sells to are overstocked, full time again once they
    /// are not.
    fn set_hours_to_orders(&mut self, v: usize) {
        let venture = &self.ventures[v];
        let c = self.main_product(venture);
        let markets: Vec<(SiteId, f64)> =
            self.customers_of(venture.site, c).into_iter().filter(|(to, _)| matches!(self.site(*to).kind, SiteKind::Market(_))).collect();
        let sold: f64 = markets.iter().map(|m| m.1).sum();
        let full = if sold > 0.0 { markets.iter().map(|&(to, q)| self.yards_full(to, c) * q).sum::<f64>() / sold } else { 0.0 };
        let (most, least, step) = (self.rules.short_time_from, self.rules.full_time_from, self.rules.short_time_step);
        let site = venture.site;
        let Some(works) = self.ventures[v].works.as_mut() else {
            return;
        };
        let before = works.orders();
        let after = if full >= most {
            (before - step).max(self.rules.short_time_least)
        } else if full <= least {
            (before + step).min(1.0)
        } else {
            before
        };
        if (after - before).abs() < 1e-9 {
            return;
        }
        works.set_orders(after);
        let (name, goods) = (self.site(site).name.clone(), self.catalog.get(c).name.to_lowercase());
        if before >= 1.0 {
            self.note(format!("{name} goes on short time: the dealers have more {goods} than they can sell."));
        } else if after >= 1.0 {
            self.note(format!("{name} is back on full time."));
        }
    }

    fn enlarge(&mut self, v: usize, now: GameTime) -> bool {
        let Some((to, cost, by)) = self.next_plant(v) else {
            return false;
        };
        let checks = self.growth_checks(v, cost, by);
        let (last, others) = checks.split_last().expect("there are always checks");
        if !others.iter().all(|c| c.met) {
            return false;
        }
        let name = self.site(self.ventures[v].site).name.clone();
        let business = self.ventures[v].business;
        if !last.met {
            // Everything but the money: it asks the railway that serves it so well.
            let (cash, reserve) = self.till(v);
            if self.economy.ask_for_capital(business, cost + reserve - cash) {
                self.note(format!("{name} would put in more plant, but is short of {}; it asks the railway to put it up.", cost + reserve - cash));
            }
            return true;
        }
        if self.economy.resize_business(business, 1.0, self.fixed_costs(v, None), cost).is_err() {
            return false;
        }
        let ready = now + Span::days(self.rules.plant_build_days);
        self.ventures[v].enlarging = Some(Enlarging { ready, to });
        let date = self.calendar().date(ready);
        let words = match to {
            Plant::Size(size) => format!("{size:.2} times the plant it was built with"),
            Plant::NextTier => "a better kind of plant".into(),
        };
        self.note(format!("{name} has been well served and can sell more: it is putting in {words}, for {cost} of its own, ready by {date}."));
        true
    }

    /// A works that has stood idle much of half a year for want of transport takes some of
    /// its plant out of use, and lets the hands go.
    fn cut_back(&mut self, v: usize, now: GameTime) {
        let r = &self.rules;
        let venture = &self.ventures[v];
        let idle = self.lately(venture, |m| m.share_lost(|c| matches!(c, Cause::StoreFull(_) | Cause::Input(_))));
        let size = venture.size();
        let to = (size - r.plant_step).max(r.plant_least);
        if idle < r.plant_idle || to >= size - 1e-9 {
            return;
        }
        let name = self.site(venture.site).name.clone();
        // Which of the two it was: goods that nobody took, or goods that did not come.
        let full = self.lately(venture, |m| m.share_lost(|c| matches!(c, Cause::StoreFull(_))));
        let want = if full >= idle / 2.0 { "trains to clear its store" } else { "goods brought to it" };
        self.note(format!("{name} stood idle {:.0}% of the last {} months for want of {want}, and is taking plant out of use.", idle * 100.0, r.plant_months));
        self.change_plant(v, Plant::Size(to), now);
    }

    /// A business's costs by the month at its size now, or at another.
    fn fixed_costs(&self, v: usize, plant: Option<Plant>) -> Money {
        let venture = &self.ventures[v];
        let (tier, size) = match plant {
            Some(Plant::NextTier) => (venture.tier + 1, 1.0),
            Some(Plant::Size(size)) => (venture.tier, size),
            None => (venture.tier, venture.size()),
        };
        let workers = Works::workers_for(&self.industry, venture.works_kind, tier, size);
        let built = self.industry.works[venture.works_kind.index()].tiers[tier].cost.money.scaled(size);
        self.rules.works_month_costs(workers, built)
    }

    /// Puts plant that has been built to work, or takes some out of it. Its needs, its
    /// costs and the hands it looks for follow.
    fn change_plant(&mut self, v: usize, to: Plant, now: GameTime) {
        let before = self.full_month(v);
        let fixed = self.fixed_costs(v, Some(to));
        let year = self.calendar().date(now).year;
        let venture = &mut self.ventures[v];
        let Some(works) = venture.works.as_mut() else {
            return;
        };
        let changed = match to {
            Plant::Size(size) => works.resize(&self.industry, size, &mut self.stocks),
            Plant::NextTier => works.upgrade(&self.industry, year, &mut self.stocks).map(|_| ()),
        };
        if let Err(error) = changed {
            let name = self.sites[venture.site.index()].name.clone();
            self.note(format!("{name} could not change its plant: {error}."));
            return;
        }
        venture.tier = works.tier();
        let _ = works.run_only(venture.recipe);
        venture.plant_changed = Some(now);
        let business = venture.business;
        let by = self.full_month(v) / before.max(1e-9);
        let _ = self.economy.resize_business(business, by, fixed, Money::ZERO);
    }

    /// Plant on order that is ready by now begins work.
    pub(crate) fn finish_plant(&mut self, v: usize, now: GameTime) {
        let Some(order) = self.ventures[v].enlarging.filter(|e| e.ready <= now) else {
            return;
        };
        self.ventures[v].enlarging = None;
        self.change_plant(v, order.to, now);
        let name = self.site(self.ventures[v].site).name.clone();
        let hands = self.workers_wanted(v);
        self.note(format!("{name}'s new plant is at work; it wants {hands} hands now."));
    }

    // ---- Views ----------------------------------------------------------------------

    /// A works' plant and what its owners look for before they put in more. `None` until
    /// the works is built.
    pub fn plant_view(&self, site: SiteId) -> Option<PlantView> {
        let v = self.ventures.iter().position(|v| v.site == site)?;
        let venture = &self.ventures[v];
        let works = venture.works.as_ref()?;
        let next = self.next_plant(v);
        let (cost, checks) = next.map_or((Money::ZERO, Vec::new()), |(_, cost, by)| (cost, self.growth_checks(v, cost, by)));
        let words = match (venture.enlarging, checks.iter().find(|c| !c.met)) {
            (Some(e), _) => format!("New plant ready by {}.", self.calendar().date(e.ready)),
            (None, _) if venture.station.is_none() => "It will not enlarge without a railway.".into(),
            (None, _) if next.is_none() => "It has all the plant that can be had for it.".into(),
            (None, None) => "It means to put in more plant at the month's end.".into(),
            (None, Some(check)) => format!("What keeps it from putting in more plant: {}.", check.words),
        };
        Some(PlantView {
            size: works.size(),
            orders: works.orders(),
            months_seen: self.months_judged(venture).count(),
            months_wanted: self.rules.plant_months,
            enlarging: venture.enlarging.map(|e| e.ready),
            cost,
            checks,
            words,
        })
    }

    /// The service a business calls for, need by need: what its owners want to see before
    /// they build, and what a works at full output takes.
    pub fn service_needs(&self, site: SiteId) -> Vec<ServiceNeedView> {
        let Some(v) = self.ventures.iter().position(|v| v.site == site) else {
            return Vec::new();
        };
        let venture = &self.ventures[v];
        let Some(b) = self.economy.business(venture.business).filter(|b| b.stage != Stage::Failed) else {
            return Vec::new();
        };
        let year = self.calendar().date(self.now()).year;
        let station: Option<TerminalId> = venture.station.or_else(|| self.station_serving(site));
        let service = self.place_service(site);
        b.needs
            .iter()
            .enumerate()
            .map(|(index, n)| {
                let goods = self.catalog.get(n.commodity);
                // A works at work sends what its deposit yields, not what its owners hoped.
                let product = venture.works.is_some() && n.direction == Direction::Out && n.commodity == self.main_product(venture);
                let a_month = if product { self.full_month(v) } else { n.per_month };
                let a_week = a_month / self.rules.days_per_month * 7.0;
                // The wagon that takes most of it.
                let (wagon, load) = self
                    .rules
                    .stock
                    .iter()
                    .filter(|k| k.year <= year && k.accepts.contains(&goods.handling))
                    .map(|k| {
                        let by = |room: f64, each: f64| if each > 0.0 { room / each } else { f64::INFINITY };
                        (k, by(k.max_tonnes, goods.tonnes_per_unit).min(by(k.max_cubic_metres, goods.cubic_metres_per_unit)))
                    })
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .map_or((String::from("wagon"), f64::INFINITY), |(k, load)| (k.name.to_lowercase(), load));
                let wagons_a_week = if load.is_finite() && load > 0.0 { a_week / load } else { 0.0 };
                let trains_a_week = 7.0 / logistically_industry::tuning::STOCK_BUFFER_DAYS;
                let (from, to) = b.ends(n);
                let rate = self.economy.active_deals().any(|d| d.counterparty_party == b.party && d.terms.rate_for(n.commodity, from, to).is_some());
                let inbound = n.direction == Direction::In;
                let room = service
                    .as_ref()
                    .filter(|_| !inbound)
                    .and_then(|s| s.goods.iter().find(|g| g.commodity == n.commodity))
                    .filter(|g| g.space_a_week > 0.0)
                    .map(|g| g.space_a_week >= a_week);
                let mut lacks = Vec::new();
                if station.is_none() {
                    lacks.push(format!("a station within {:.1} km", self.rules.serve_reach / 1000.0));
                }
                if !rate {
                    lacks.push("a rate agreed".to_string());
                }
                if room == Some(false) {
                    lacks.push("more room on the trains that call".to_string());
                }
                let unit = unit_name(goods.unit);
                let mut words = format!(
                    "{a_week:.0}{unit} of {} a week {}, some {:.0} {wagon} loads, with a train at least every {:.0} days",
                    goods.name.to_lowercase(),
                    if inbound { "in" } else { "out" },
                    wagons_a_week.ceil(),
                    logistically_industry::tuning::STOCK_BUFFER_DAYS
                );
                if !lacks.is_empty() {
                    words += &format!("; wants {}", lacks.join(" and "));
                }
                ServiceNeedView {
                    index,
                    commodity: n.commodity,
                    name: goods.name.clone(),
                    inbound,
                    unit,
                    a_week,
                    wagon,
                    wagons_a_week,
                    trains_a_week,
                    station: station.is_some(),
                    rate,
                    room,
                    words: words + ".",
                }
            })
            .collect()
    }
}
