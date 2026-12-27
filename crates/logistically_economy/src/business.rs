//! A business: where it is, what it needs moved in or out, what its goods are worth to
//! it, who owns it, what a prospect still lacks before it can open, and its experience
//! of the carriers it has dealt with. Also the site status the game reports for it.
use crate::EconomyError;
use crate::tuning;
use serde::{Deserialize, Serialize};
use logistically_core::{CommodityId, Money, PartyId, SiteId};

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub struct BusinessId(pub u32);

impl BusinessId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// Which way a need moves cargo relative to the business's own site.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Direction {
    /// Wanted delivered here: coal for a mill, wheat for a miller.
    In,
    /// Wanted taken away from here to a market: coal from a mine, flour from a mill.
    Out,
}

/// One flow of cargo the business needs, and the economics that set what it will pay.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Need {
    pub commodity: CommodityId,
    pub direction: Direction,
    /// The other end: where an input is bought, or the market an output is sold in.
    pub counterpart: SiteId,
    /// Units a month the business wants moved when running fully staffed.
    pub per_month: f64,
    /// Price of a unit at the counterpart: what an input costs to buy at its source, or
    /// what an output fetches in its market before competition bites.
    pub counterpart_price: Money,
    /// For an input, what a unit is worth to the business's own production. For an
    /// output, what a unit costs the business to make, freight aside.
    pub own_value: Money,
}

impl Need {
    pub fn input(
        commodity: CommodityId,
        from: SiteId,
        per_month: f64,
        price_there: Money,
        worth_here: Money,
    ) -> Need {
        Need {
            commodity,
            direction: Direction::In,
            counterpart: from,
            per_month,
            counterpart_price: price_there,
            own_value: worth_here,
        }
    }

    pub fn output(
        commodity: CommodityId,
        to_market: SiteId,
        per_month: f64,
        market_price: Money,
        unit_cost: Money,
    ) -> Need {
        Need {
            commodity,
            direction: Direction::Out,
            counterpart: to_market,
            per_month,
            counterpart_price: market_price,
            own_value: unit_cost,
        }
    }
}

/// Where a business is in its life.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Stage {
    /// Not yet open: a claim, a plan, a town's hope.
    Prospect,
    Operating,
    /// Open but losing money or hands; it fails if this goes on.
    Struggling,
    /// Closed. It can be bought.
    Failed,
}

/// What a prospect still lacks, or what an operating business has lost.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Requirement {
    /// This much more capital.
    Capital(Money),
    /// No affordable way to move this need (index into `needs`).
    Transport(usize),
    /// Too few workers: the staffing fraction it has.
    Labour(f64),
    /// The market for this output (index into `needs`) does not cover the cost of making it.
    Market(usize),
    /// Too little water at its site: the share of what it would use that there is.
    Water(f64),
}

/// Shares held by one party.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Holding {
    pub party: PartyId,
    pub shares: u32,
}

/// What the controlling owner decides.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Policy {
    /// Ships only with this carrier, and offers rates only to it.
    pub carrier: Option<PartyId>,
    /// Multiplies every rate the business offers: an owner may pay its own railway over
    /// the odds to move profit into it, or squeeze it.
    pub rate_factor: f64,
}

impl Default for Policy {
    fn default() -> Self {
        Policy {
            carrier: None,
            rate_factor: 1.0,
        }
    }
}

/// Stock of one commodity at a site, in its own units.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct StockLevel {
    pub commodity: CommodityId,
    pub quantity: f64,
    pub capacity: f64,
}

/// What the game reports about a business's site. Wired from the industry, handling and
/// towns crates.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SiteStatus {
    pub site: SiteId,
    /// Share of the workforce it needs that it has, 0 to 1.
    pub staffing: f64,
    pub stocks: Vec<StockLevel>,
    /// Goods of its own standing at the station for a train, over and above `stocks`.
    #[serde(default)]
    pub at_station: Vec<(CommodityId, f64)>,
    /// The share of the water it would use that is to be had there, 0 to 1.
    pub water: f64,
}

impl SiteStatus {
    pub fn new(site: SiteId, staffing: f64) -> Self {
        SiteStatus {
            site,
            staffing,
            stocks: Vec::new(),
            at_station: Vec::new(),
            water: 1.0,
        }
    }

    pub fn with_water(mut self, share: f64) -> Self {
        self.water = share;
        self
    }

    pub fn with_stock(mut self, commodity: CommodityId, quantity: f64, capacity: f64) -> Self {
        self.stocks.push(StockLevel {
            commodity,
            quantity,
            capacity,
        });
        self
    }

    /// Goods of its own standing at the station, offered and not yet carried.
    pub fn with_goods_at_station(mut self, commodity: CommodityId, quantity: f64) -> Self {
        self.at_station.push((commodity, quantity));
        self
    }

    /// Everything of a commodity it has standing, at its works and at the station.
    pub fn waiting(&self, commodity: CommodityId) -> f64 {
        let at_station: f64 = self.at_station.iter().filter(|(c, _)| *c == commodity).map(|(_, q)| q).sum();
        self.stock(commodity).map_or(0.0, |s| s.quantity) + at_station
    }

    /// Whether its store of a commodity has no room for more.
    pub fn is_full_of(&self, commodity: CommodityId) -> bool {
        self.stock(commodity).is_some_and(|s| s.capacity > 0.0 && s.quantity >= tuning::STORE_FULL_SHARE * s.capacity)
    }

    pub fn stock(&self, commodity: CommodityId) -> Option<&StockLevel> {
        self.stocks.iter().find(|s| s.commodity == commodity)
    }
}

/// Everything needed to add a business.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct BusinessSpec {
    /// The business's own party, for its account. The game hands these out.
    pub party: PartyId,
    pub name: String,
    pub site: SiteId,
    pub needs: Vec<Need>,
    /// Wages, upkeep and overheads a month at full staffing.
    pub fixed_per_month: Money,
    /// Capital it must sink into plant before it can open. Zero for a going concern.
    pub capital_required: Money,
    /// Cash it starts with.
    pub cash: Money,
    /// Who holds all its shares at the start.
    pub founder: PartyId,
    /// Starts open rather than as a prospect.
    pub operating: bool,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Business {
    pub id: BusinessId,
    pub party: PartyId,
    pub name: String,
    pub site: SiteId,
    pub stage: Stage,
    pub needs: Vec<Need>,
    pub fixed_per_month: Money,
    pub capital_required: Money,
    /// The part of `capital_required` kept in hand as working capital when it opens,
    /// rather than sunk into the works.
    #[serde(default)]
    pub working_capital: Money,
    /// Capital sunk into it so far; sets what it sells for if it fails.
    pub invested: Money,
    pub owners: Vec<Holding>,
    pub policy: Policy,
    /// The latest report from its site.
    pub status: SiteStatus,
    /// What it lacks, as of the last month.
    pub missing: Vec<Requirement>,
    reliability: Vec<(PartyId, f64)>,
    pub(crate) months_in_debt: u32,
    pub(crate) months_struggling: u32,
    pub(crate) months_waiting: u32,
}

impl Business {
    pub(crate) fn new(id: BusinessId, spec: BusinessSpec) -> Business {
        Business {
            id,
            party: spec.party,
            name: spec.name,
            site: spec.site,
            stage: if spec.operating {
                Stage::Operating
            } else {
                Stage::Prospect
            },
            needs: spec.needs,
            fixed_per_month: spec.fixed_per_month,
            capital_required: spec.capital_required,
            working_capital: Money::ZERO,
            invested: if spec.operating {
                spec.capital_required
            } else {
                Money::ZERO
            },
            owners: vec![Holding {
                party: spec.founder,
                shares: tuning::SHARES_AT_FOUNDING,
            }],
            policy: Policy::default(),
            status: SiteStatus::new(spec.site, if spec.operating { 1.0 } else { 0.0 }),
            missing: Vec::new(),
            reliability: Vec::new(),
            months_in_debt: 0,
            months_struggling: 0,
            months_waiting: 0,
        }
    }

    pub fn is_open(&self) -> bool {
        matches!(self.stage, Stage::Operating | Stage::Struggling)
    }

    pub fn total_shares(&self) -> u32 {
        self.owners.iter().map(|h| h.shares).sum()
    }

    pub fn shares_of(&self, party: PartyId) -> u32 {
        self.owners
            .iter()
            .filter(|h| h.party == party)
            .map(|h| h.shares)
            .sum()
    }

    /// Fraction of the business `party` owns.
    pub fn share_of(&self, party: PartyId) -> f64 {
        let total = self.total_shares();
        if total == 0 {
            0.0
        } else {
            f64::from(self.shares_of(party)) / f64::from(total)
        }
    }

    /// The party holding more than half, if any.
    pub fn controller(&self) -> Option<PartyId> {
        self.owners
            .iter()
            .find(|h| self.share_of(h.party) > tuning::CONTROL_SHARE)
            .map(|h| h.party)
    }

    /// Moves shares between holders; the price is settled by the caller.
    pub(crate) fn move_shares(
        &mut self,
        seller: PartyId,
        buyer: PartyId,
        shares: u32,
    ) -> Result<(), EconomyError> {
        if self.shares_of(seller) < shares {
            return Err(EconomyError::NotEnoughShares);
        }
        if shares == 0 || seller == buyer {
            return Ok(());
        }
        if let Some(h) = self.owners.iter_mut().find(|h| h.party == seller) {
            h.shares -= shares;
        }
        match self.owners.iter_mut().find(|h| h.party == buyer) {
            Some(h) => h.shares += shares,
            None => self.owners.push(Holding {
                party: buyer,
                shares,
            }),
        }
        self.owners.retain(|h| h.shares > 0);
        Ok(())
    }

    /// Issues new shares to `party`, diluting everyone else.
    pub(crate) fn issue_shares(&mut self, party: PartyId, shares: u32) {
        match self.owners.iter_mut().find(|h| h.party == party) {
            Some(h) => h.shares += shares,
            None => self.owners.push(Holding { party, shares }),
        }
    }

    /// How reliable the business believes a carrier to be, 0 to 1.
    pub fn reliability_of(&self, carrier: PartyId) -> f64 {
        self.reliability
            .iter()
            .find(|(p, _)| *p == carrier)
            .map_or(tuning::RELIABILITY_PRIOR, |(_, r)| *r)
    }

    /// Folds one month's experience of a carrier (fraction of what was promised or
    /// needed that it moved) into the business's view of it.
    pub(crate) fn note_service(&mut self, carrier: PartyId, fulfilment: f64) {
        let f = fulfilment.clamp(0.0, 1.0);
        let w = tuning::RELIABILITY_MEMORY;
        match self.reliability.iter_mut().find(|(p, _)| *p == carrier) {
            Some((_, r)) => *r = *r * (1.0 - w) + f * w,
            None => self
                .reliability
                .push((carrier, tuning::RELIABILITY_PRIOR * (1.0 - w) + f * w)),
        }
    }

    pub fn staffing(&self) -> f64 {
        self.status.staffing.clamp(0.0, 1.0)
    }

    /// Staffing a prospect plans on: what its site reports if anything, else full.
    pub(crate) fn planned_staffing(&self) -> f64 {
        if self.stage == Stage::Prospect && self.status.staffing <= 0.0 {
            1.0
        } else {
            self.staffing()
        }
    }

    /// Cost to make one unit of an output, raised when the works is short of hands.
    pub fn unit_cost(&self, need: &Need) -> Money {
        let short = 1.0 - self.planned_staffing();
        need.own_value
            .scaled(1.0 + tuning::UNDERSTAFFED_COST_PENALTY * short)
    }

    /// What the inputs it buys cost, at their prices at source, for each unit of output
    /// it ships: a mill cannot pay more to have its lumber carried than the lumber is
    /// worth after paying for the logs. Spread evenly over every output unit, whatever
    /// its kind; zero for a business that buys nothing in.
    pub fn input_cost_per_output(&self) -> Money {
        let out: f64 = self
            .needs
            .iter()
            .filter(|n| n.direction == Direction::Out)
            .map(|n| n.per_month)
            .sum();
        if out <= 0.0 {
            return Money::ZERO;
        }
        let bought: f64 = self
            .needs
            .iter()
            .filter(|n| n.direction == Direction::In)
            .map(|n| n.counterpart_price.as_dollars() * n.per_month)
            .sum();
        Money::dollars(bought / out)
    }

    /// The (from, to) sites of a need.
    pub fn ends(&self, need: &Need) -> (SiteId, SiteId) {
        match need.direction {
            Direction::In => (need.counterpart, self.site),
            Direction::Out => (self.site, need.counterpart),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quarry() -> Business {
        Business::new(
            BusinessId(0),
            BusinessSpec {
                party: PartyId(10),
                name: "Quarry".into(),
                site: SiteId(1),
                needs: vec![],
                fixed_per_month: Money::dollars(100.0),
                capital_required: Money::ZERO,
                cash: Money::ZERO,
                founder: PartyId(20),
                operating: true,
            },
        )
    }

    #[test]
    fn the_founder_controls_a_new_business() {
        let b = quarry();
        assert_eq!(b.controller(), Some(PartyId(20)));
        assert_eq!(b.share_of(PartyId(20)), 1.0);
    }

    #[test]
    fn selling_half_the_shares_leaves_nobody_in_control() {
        let mut b = quarry();
        b.move_shares(PartyId(20), PartyId(1), 500).unwrap();
        assert_eq!(b.controller(), None);
        b.move_shares(PartyId(20), PartyId(1), 1).unwrap();
        assert_eq!(b.controller(), Some(PartyId(1)));
    }

    #[test]
    fn a_holder_cannot_sell_shares_they_do_not_have() {
        let mut b = quarry();
        assert_eq!(
            b.move_shares(PartyId(1), PartyId(2), 1),
            Err(EconomyError::NotEnoughShares)
        );
    }

    #[test]
    fn bad_service_wears_down_trust_in_a_carrier() {
        let mut b = quarry();
        let before = b.reliability_of(PartyId(1));
        for _ in 0..5 {
            b.note_service(PartyId(1), 0.2);
        }
        assert!(b.reliability_of(PartyId(1)) < before - 0.3);
        assert_eq!(b.reliability_of(PartyId(2)), tuning::RELIABILITY_PRIOR);
    }

    #[test]
    fn an_understaffed_works_makes_dearer_goods() {
        let mut b = quarry();
        let need = Need::output(
            CommodityId(0),
            SiteId(2),
            100.0,
            Money::dollars(5.0),
            Money::dollars(2.0),
        );
        assert_eq!(b.unit_cost(&need), Money::dollars(2.0));
        b.status.staffing = 0.5;
        assert!(b.unit_cost(&need) > Money::dollars(2.5));
    }
}
