//! What a town's market will take. Its dealers sell so much of each good a month: to the
//! households of the town, and to the country round it, which grows with nothing the
//! railway does. What they buy beyond that lies in their yards. As the yards fill they pay
//! less, and when the yards are full they take no more: goods that come then stand unsold
//! in the railway's store at the station, unpaid for, until there is room.
//!
//! So a market has a size, and a second train, or a second works selling the same thing,
//! brings no more money once that size is reached. A works buys the same way: it pays for
//! what it carts from the station, as it has room and use for it, and not for what stands
//! there.
use crate::map::SiteKind;
use crate::rules::Price;
use crate::trains::unit_name;
use crate::{PLAYER, Simulation, Tally, TerminalId};
use logistically_core::{CommodityId, GameTime, Money, SiteId, TownId};
use logistically_economy::Delivery;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Amounts smaller than this are nothing.
const LEAST: f64 = 1e-9;

/// Goods of a shipper's standing unsold at a terminal.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct Unsold {
    pub terminal: TerminalId,
    pub from: SiteId,
    pub quantity: f64,
}

/// One good in one town's market.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Dealers {
    /// Bought by the dealers and not yet sold on.
    pub in_yards: f64,
    /// Bought this month and last.
    pub bought: [f64; 2],
    /// Come for this market and not yet bought, first come first.
    pub unsold: Vec<Unsold>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Markets {
    pub dealers: BTreeMap<(SiteId, CommodityId), Dealers>,
    /// Come for a works and still at the station, by works, first come first. It is the
    /// works' once carted away.
    pub to_cart: BTreeMap<(SiteId, CommodityId), Vec<Unsold>>,
    /// What each shipper sent of each good to each customer, this month and last.
    pub sent: BTreeMap<(SiteId, CommodityId), Vec<(SiteId, [f64; 2])>>,
}

/// One good in a town's market.
#[derive(Clone, PartialEq, Debug)]
pub struct MarketView {
    pub commodity: CommodityId,
    pub name: String,
    /// " t", " m³" or the like, for printing after a quantity.
    pub unit: &'static str,
    /// What the dealers sell a month: as much as they can go on buying at the full price.
    pub sells_a_month: f64,
    /// What they bought this month so far, and in the whole of last month.
    pub bought_this_month: f64,
    pub bought_last_month: f64,
    /// What lies in their yards, and the most they will hold.
    pub in_yards: f64,
    pub yards_hold: f64,
    /// What they give for a unit now, and what they give when they are not overstocked.
    pub price: Money,
    pub full_price: Money,
    /// Standing at the station with nobody to buy it.
    pub unsold: f64,
    /// All that in a sentence.
    pub words: String,
}

impl Simulation {
    /// What a good is worth here, if the town's market deals in it.
    fn dealt_in(&self, c: CommodityId) -> Option<&Price> {
        self.rules.price(&self.catalog.get(c).key)
    }

    /// What the dealers of a market sell of a good in a month.
    pub(crate) fn dealers_sell(&self, market: SiteId, c: CommodityId) -> f64 {
        let SiteKind::Market(town) = self.site(market).kind else {
            return 0.0;
        };
        let Some(price) = self.dealt_in(c) else {
            return 0.0;
        };
        let households = self.towns.town(town).filter(|t| !t.abandoned).map_or(0.0, |t| t.households);
        let country = if households > 0.0 { price.country_a_month } else { 0.0 };
        country + price.household_a_month * households
    }

    fn yards_hold(&self, market: SiteId, c: CommodityId) -> f64 {
        self.dealers_sell(market, c) * self.rules.yard_months
    }

    /// How full the dealers' yards are, 0 to 1.
    pub(crate) fn yards_full(&self, market: SiteId, c: CommodityId) -> f64 {
        let holds = self.yards_hold(market, c);
        let has = self.markets.dealers.get(&(market, c)).map_or(0.0, |d| d.in_yards);
        if holds > 0.0 { (has / holds).min(1.0) } else { 1.0 }
    }

    fn set_dealers_price(&mut self, market: SiteId, c: CommodityId) {
        let (from, least) = (self.rules.glut_from, self.rules.glut_price);
        let over = ((self.yards_full(market, c) - from) / (1.0 - from)).clamp(0.0, 1.0);
        self.economy.set_price_share(market, c, 1.0 - (1.0 - least) * over);
    }

    /// Goods have been put down at a terminal for the market of its town.
    pub(crate) fn come_to_market(&mut self, terminal: TerminalId, market: SiteId, c: CommodityId, from: SiteId, quantity: f64, now: GameTime) {
        let unsold = &mut self.markets.dealers.entry((market, c)).or_default().unsold;
        match unsold.last_mut().filter(|u| u.terminal == terminal && u.from == from) {
            Some(u) => u.quantity += quantity,
            None => unsold.push(Unsold { terminal, from, quantity }),
        }
        self.dealers_buy(market, c, now);
    }

    /// Goods have been put down at a terminal for a works to cart away.
    pub(crate) fn come_to_works(&mut self, terminal: TerminalId, works: SiteId, c: CommodityId, from: SiteId, quantity: f64) {
        let lots = self.markets.to_cart.entry((works, c)).or_default();
        match lots.last_mut().filter(|l| l.terminal == terminal && l.from == from) {
            Some(l) => l.quantity += quantity,
            None => lots.push(Unsold { terminal, from, quantity }),
        }
    }

    /// What works have carted away since the last hour is theirs, and paid for. What was
    /// meant for one that has closed is offered to the town's dealers instead.
    fn carted_away(&mut self, now: GameTime) {
        for ((works, c), mut lots) in std::mem::take(&mut self.markets.to_cart) {
            let terminals: std::collections::BTreeSet<TerminalId> = lots.iter().map(|l| l.terminal).collect();
            for t in terminals {
                let stands = self.stations[t.index()].store_for(c).map_or(0.0, |s| self.stocks.get(s).quantity);
                let came: f64 = lots.iter().filter(|l| l.terminal == t).map(|l| l.quantity).sum();
                let mut gone = (came - stands).max(0.0);
                for lot in lots.iter_mut().filter(|l| l.terminal == t) {
                    let took = lot.quantity.min(gone);
                    gone -= took;
                    lot.quantity -= took;
                    self.delivered(lot.from, works, c, took, now);
                }
                let consignee = self.consignee_at(t, c).filter(|to| *to != works);
                if let Some(to) = consignee {
                    let market = matches!(self.site(to).kind, SiteKind::Market(_));
                    for lot in lots.iter_mut().filter(|l| l.terminal == t && l.quantity > LEAST) {
                        let left = std::mem::take(&mut lot.quantity);
                        if market {
                            self.come_to_market(t, to, c, lot.from, left, now);
                        } else {
                            self.come_to_works(t, to, c, lot.from, left);
                        }
                    }
                }
            }
            lots.retain(|l| l.quantity > LEAST);
            // Others may have been given the same works' key meanwhile.
            let kept = self.markets.to_cart.entry((works, c)).or_default();
            lots.append(kept);
            *kept = lots;
        }
        self.markets.to_cart.retain(|_, lots| !lots.is_empty());
    }

    /// The dealers buy what stands at the station for them, as far as they have room.
    fn dealers_buy(&mut self, market: SiteId, c: CommodityId, now: GameTime) {
        let room = self.yards_hold(market, c);
        let Some(dealers) = self.markets.dealers.get_mut(&(market, c)) else {
            return;
        };
        let mut lots = std::mem::take(&mut dealers.unsold);
        for lot in &mut lots {
            let store = self.stations[lot.terminal.index()].store_for(c);
            // Whatever else was done with the store, no more can be sold than is in it.
            lot.quantity = lot.quantity.min(store.map_or(0.0, |s| self.stocks.get(s).quantity));
            // A works that uses the good has opened here since: it carts them away.
            let consignee = self.consignee_at(lot.terminal, c);
            if let Some(works) = consignee.filter(|to| *to != market) {
                self.come_to_works(lot.terminal, works, c, lot.from, lot.quantity);
                lot.quantity = 0.0;
                continue;
            }
            let dealers = self.markets.dealers.get_mut(&(market, c)).expect("found above");
            let take = lot.quantity.min(room - dealers.in_yards).max(0.0);
            if take <= LEAST {
                continue;
            }
            let Some(store) = store else {
                continue;
            };
            let taken = self.stocks.take(store, take);
            dealers.in_yards += taken;
            dealers.bought[0] += taken;
            lot.quantity -= taken;
            Tally::add(&mut self.tally.went, c, taken);
            self.delivered(lot.from, market, c, taken, now);
        }
        lots.retain(|l| l.quantity > LEAST);
        self.markets.dealers.get_mut(&(market, c)).expect("found above").unsold = lots;
        self.set_dealers_price(market, c);
    }

    /// Notes goods that reached whoever they were for, to be settled with the economy.
    pub(crate) fn delivered(&mut self, from: SiteId, to: SiteId, c: CommodityId, quantity: f64, now: GameTime) {
        if quantity <= 0.0 {
            return;
        }
        let sent = self.markets.sent.entry((from, c)).or_default();
        match sent.iter_mut().find(|(site, _)| *site == to) {
            Some((_, q)) => q[0] += quantity,
            None => sent.push((to, [quantity, 0.0])),
        }
        match self.deliveries.iter_mut().find(|d| d.from == from && d.to == to && d.commodity == c) {
            Some(d) => d.quantity += quantity,
            None => self.deliveries.push(Delivery { time: now, from, to, commodity: c, quantity, carrier: PLAYER }),
        }
    }

    /// The dealers' hour: they sell what they have, and buy what has been waiting.
    pub(crate) fn run_markets(&mut self, now: GameTime) {
        self.carted_away(now);
        let hours = self.rules.days_per_month * 24.0;
        let trades: Vec<(SiteId, CommodityId)> = self.markets.dealers.keys().copied().collect();
        for (market, c) in trades {
            let sold = self.dealers_sell(market, c) / hours;
            let dealers = self.markets.dealers.get_mut(&(market, c)).expect("listed above");
            dealers.in_yards = (dealers.in_yards - sold).max(0.0);
            self.dealers_buy(market, c, now);
        }
    }

    pub(crate) fn close_markets_month(&mut self) {
        for dealers in self.markets.dealers.values_mut() {
            dealers.bought = [0.0, dealers.bought[0]];
        }
        for sent in self.markets.sent.values_mut() {
            for (_, q) in sent.iter_mut() {
                *q = [0.0, q[0]];
            }
            sent.retain(|(_, q)| q[1] > 0.0);
        }
        self.markets.sent.retain(|_, sent| !sent.is_empty());
    }

    /// The customers a works has sent a good to this month and last, with how much.
    pub(crate) fn customers_of(&self, works: SiteId, c: CommodityId) -> Vec<(SiteId, f64)> {
        let sent = self.markets.sent.get(&(works, c));
        sent.into_iter().flatten().map(|&(to, q)| (to, q[0] + q[1])).filter(|(_, q)| *q > 0.0).collect()
    }

    /// Whether none of a works' customers has room for more of what it makes: more trains
    /// would then sell it nothing more.
    pub(crate) fn customers_are_full(&self, works: SiteId, c: CommodityId) -> bool {
        let customers = self.customers_of(works, c);
        !customers.is_empty() && customers.iter().all(|&(to, _)| self.has_no_room(to, c))
    }

    fn has_no_room(&self, to: SiteId, c: CommodityId) -> bool {
        let full = self.rules.store_full;
        match self.site(to).kind {
            SiteKind::Market(_) => self.markets.dealers.get(&(to, c)).is_some_and(|d| d.unsold.iter().any(|u| u.quantity > LEAST)),
            SiteKind::Works(v) => {
                let venture = &self.ventures[v];
                let stock = |s| {
                    let s = self.stocks.get(s);
                    s.quantity >= full * s.capacity
                };
                let own = venture.works.as_ref().and_then(|w| w.stock(c)).is_some_and(stock);
                let yard = venture.station.and_then(|t| self.stations[t.index()].store_for(c)).is_some_and(stock);
                own && yard
            }
            _ => false,
        }
    }

    /// Every good a town's market deals in that has come to it by rail, or that a business
    /// sells there or would.
    pub fn market_view(&self, town: TownId) -> Vec<MarketView> {
        let market = self.market_of(town);
        self.catalog
            .iter()
            .map(|c| c.id)
            .filter(|&c| {
                self.dealt_in(c).is_some()
                    && (self.markets.dealers.contains_key(&(market, c))
                        || self.economy.businesses().iter().any(|b| b.needs.iter().any(|n| n.counterpart == market && n.commodity == c)))
            })
            .map(|c| {
                let goods = self.catalog.get(c);
                let dealers = self.markets.dealers.get(&(market, c)).cloned().unwrap_or_default();
                let full_price = self.dealt_in(c).map_or(Money::ZERO, |p| Money::dollars(p.market));
                let share = self.economy.price_share(market, c);
                let sells = self.dealers_sell(market, c);
                let unsold: f64 = dealers.unsold.iter().map(|u| u.quantity).sum();
                let (unit, name) = (unit_name(goods.unit), goods.name.to_lowercase());
                let mut words = format!("The dealers sell {}{unit} of {name} a month", crate::trains::thousands(sells));
                if unsold > 0.5 {
                    words += &format!("; their yards are full, and {unsold:.0}{unit} stands unsold at the station");
                } else if share < 0.995 {
                    words += &format!("; they are overstocked, and pay {} for what fetched {}", full_price.scaled(share).with_cents(), full_price.with_cents());
                } else {
                    words += &format!(" and pay {}", full_price.with_cents());
                }
                MarketView {
                    commodity: c,
                    name: goods.name.clone(),
                    unit,
                    sells_a_month: sells,
                    bought_this_month: dealers.bought[0],
                    bought_last_month: dealers.bought[1],
                    in_yards: dealers.in_yards,
                    yards_hold: self.yards_hold(market, c),
                    price: full_price.scaled(share),
                    full_price,
                    unsold,
                    words: words + ".",
                }
            })
            .collect()
    }

    /// How well a town is supplied with what its households buy, 0 to 1: what its dealers
    /// have bought or had in hand lately against what the households use.
    pub(crate) fn town_supplied(&self, town: TownId) -> f64 {
        let market = self.market_of(town);
        let households = self.towns.town(town).map_or(0.0, |t| t.households);
        let mut wanted = 0;
        let mut met = 0.0;
        for c in self.catalog.iter().map(|c| c.id) {
            let Some(use_a_month) = self.dealt_in(c).map(|p| p.household_a_month * households).filter(|u| *u > 0.0) else {
                continue;
            };
            wanted += 1;
            if let Some(d) = self.markets.dealers.get(&(market, c)) {
                met += (d.bought[0].max(d.bought[1]).max(d.in_yards) / use_a_month).min(1.0);
            }
        }
        if wanted > 0 { met / f64::from(wanted) } else { 0.0 }
    }
}
