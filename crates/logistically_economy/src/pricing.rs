//! How a business prices what it offers a carrier. The price is per unit at the
//! business's own site and comes from the business's economics alone:
//!
//! - the *headroom*: what a unit is worth to it less what it costs at the other end (an
//!   input's value in production less its purchase price; an output's market price less
//!   its cost of making and of the inputs bought to make it). Pay more than this and
//!   moving the unit loses money.
//! - the *alternative*: its next-best way to move a unit, such as a wagon team. Nobody
//!   pays the railway more than that. With no alternative it can only do without, so
//!   the headroom alone is the ceiling.
//! - the *urgency*: how short of an input, or how full of unshipped output, it is. A calm
//!   business offers part of its ceiling; a desperate one offers nearly all of it.
//!
//! Distance hauled appears nowhere: a mine pays the same to have coal taken to market
//! whether the railway goes straight there or round the hills.
use crate::business::{Business, Direction};
use crate::tuning;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use logistically_core::{CommodityId, Money, PartyId, SiteId};

/// The cost per unit of the best way to move a commodity between two sites without
/// the railways in this simulation: wagon teams, river boats, pack mules. `None` means
/// there is no practical way.
pub trait AltTransport {
    fn cost_per_unit(&self, from: SiteId, to: SiteId, commodity: CommodityId) -> Option<Money>;

    /// Whether a railway's line joins two sites, so that a contract with it can be carried
    /// out. One made in advance is a promise: no business opens on the strength of it alone.
    fn joined_by_rail(&self, _from: SiteId, _to: SiteId) -> bool {
        true
    }
}

impl<F: Fn(SiteId, SiteId, CommodityId) -> Option<Money>> AltTransport for F {
    fn cost_per_unit(&self, from: SiteId, to: SiteId, commodity: CommodityId) -> Option<Money> {
        self(from, to, commodity)
    }
}

/// A table of alternative costs. Pairs are looked up in either direction, first for the
/// commodity and then for any commodity.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AltTable {
    by_commodity: HashMap<(SiteId, SiteId, CommodityId), Money>,
    any: HashMap<(SiteId, SiteId), Money>,
}

impl AltTable {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&mut self, a: SiteId, b: SiteId, commodity: CommodityId, per_unit: Money) {
        self.by_commodity.insert(ordered(a, b, commodity), per_unit);
    }

    pub fn set_any(&mut self, a: SiteId, b: SiteId, per_unit: Money) {
        let (x, y, _) = ordered(a, b, CommodityId(0));
        self.any.insert((x, y), per_unit);
    }
}

fn ordered(a: SiteId, b: SiteId, c: CommodityId) -> (SiteId, SiteId, CommodityId) {
    if a <= b { (a, b, c) } else { (b, a, c) }
}

impl AltTransport for AltTable {
    fn cost_per_unit(&self, from: SiteId, to: SiteId, commodity: CommodityId) -> Option<Money> {
        let key = ordered(from, to, commodity);
        self.by_commodity
            .get(&key)
            .or_else(|| self.any.get(&(key.0, key.1)))
            .copied()
    }
}

/// A standing price a business will pay any carrier (or the one its owner names) for
/// moving one unit of a need.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Offer {
    pub business: crate::business::BusinessId,
    /// Index into the business's needs.
    pub need: usize,
    pub commodity: CommodityId,
    pub direction: Direction,
    pub from: SiteId,
    pub to: SiteId,
    pub per_unit: Money,
    /// The most it could ever pay: the lesser of its headroom and its alternative.
    pub ceiling: Money,
    /// 0 calm to 1 desperate.
    pub urgency: f64,
    /// Set when the owner's policy restricts shipping to one carrier.
    pub only_carrier: Option<PartyId>,
}

/// Profit a business makes on one unit of a need before paying to move it, at the
/// given price for the counterpart end (market price for outputs).
pub fn headroom(business: &Business, need_index: usize, counterpart_price: Money) -> Option<Money> {
    let need = business.needs.get(need_index)?;
    Some(match need.direction {
        Direction::In => need.own_value - counterpart_price,
        Direction::Out => {
            counterpart_price - business.unit_cost(need) - business.input_cost_per_output()
        }
    })
}

/// The most a business could pay to move one unit: its headroom, capped by its
/// alternative.
pub fn ceiling(headroom: Money, alternative: Option<Money>) -> Money {
    match alternative {
        Some(alt) => headroom.min(alt),
        None => headroom,
    }
}

/// How pressing a need is, 0 to 1, from stock on hand at the business's site.
pub fn urgency(business: &Business, need_index: usize) -> f64 {
    let Some(need) = business.needs.get(need_index) else {
        return 0.0;
    };
    let stock = business.status.stock(need.commodity);
    match need.direction {
        Direction::In => {
            let cover = need.per_month * tuning::SUPPLY_COVER_MONTHS * business.planned_staffing();
            let held = stock.map_or(0.0, |s| s.quantity);
            if cover <= 0.0 {
                0.0
            } else {
                (1.0 - held / cover).clamp(0.0, 1.0)
            }
        }
        Direction::Out => stock.map_or(0.0, |s| {
            if s.capacity <= 0.0 {
                0.0
            } else {
                (s.quantity / s.capacity).clamp(0.0, 1.0)
            }
        }),
    }
}

/// The business's current offer for one of its needs, or `None` if moving it at any
/// price would lose money, or the need does not exist.
pub fn price_offer(
    business: &Business,
    need_index: usize,
    counterpart_price: Money,
    alt: &dyn AltTransport,
) -> Option<Offer> {
    let need = business.needs.get(need_index)?;
    let (from, to) = business.ends(need);
    let ceiling = ceiling(
        headroom(business, need_index, counterpart_price)?,
        alt.cost_per_unit(from, to, need.commodity),
    );
    if ceiling <= Money::ZERO {
        return None;
    }
    let urgency = urgency(business, need_index);
    let share = tuning::OFFER_SHARE_CALM
        + (tuning::OFFER_SHARE_URGENT - tuning::OFFER_SHARE_CALM) * urgency;
    // The owner's factor may push an offer past the ceiling: that is the owner choosing
    // to move profit into its railway, not the business's own judgement.
    let per_unit = ceiling.scaled(share * business.policy.rate_factor.max(0.0));
    Some(Offer {
        business: business.id,
        need: need_index,
        commodity: need.commodity,
        direction: need.direction,
        from,
        to,
        per_unit,
        ceiling,
        urgency,
        only_carrier: business.policy.carrier,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::business::{BusinessId, BusinessSpec, Need};

    const COAL: CommodityId = CommodityId(0);

    fn mill() -> Business {
        Business::new(
            BusinessId(0),
            BusinessSpec {
                party: PartyId(10),
                name: "Mill".into(),
                site: SiteId(1),
                needs: vec![Need::input(
                    COAL,
                    SiteId(2),
                    100.0,
                    Money::dollars(2.0),
                    Money::dollars(8.0),
                )],
                fixed_per_month: Money::ZERO,
                capital_required: Money::ZERO,
                cash: Money::ZERO,
                founder: PartyId(20),
                operating: true,
            },
        )
    }

    #[test]
    fn an_offer_never_exceeds_the_cost_of_the_wagon_teams() {
        let mill = mill();
        let teams = |_: SiteId, _: SiteId, _: CommodityId| Some(Money::dollars(3.0));
        let offer = price_offer(&mill, 0, Money::dollars(2.0), &teams).unwrap();
        assert_eq!(offer.ceiling, Money::dollars(3.0));
        assert!(offer.per_unit <= offer.ceiling);
    }

    #[test]
    fn with_no_alternative_the_ceiling_is_what_the_cargo_is_worth() {
        let mill = mill();
        let offer = price_offer(&mill, 0, Money::dollars(2.0), &AltTable::new()).unwrap();
        assert_eq!(offer.ceiling, Money::dollars(6.0));
    }

    #[test]
    fn the_offer_rises_as_stock_runs_down() {
        let mut mill = mill();
        let alt = AltTable::new();
        mill.status = mill.status.clone().with_stock(COAL, 100.0, 500.0);
        let calm = price_offer(&mill, 0, Money::dollars(2.0), &alt).unwrap();
        mill.status.stocks[0].quantity = 10.0;
        let short = price_offer(&mill, 0, Money::dollars(2.0), &alt).unwrap();
        assert!(short.per_unit > calm.per_unit);
        assert!(short.urgency > 0.8);
    }

    #[test]
    fn a_business_offers_nothing_when_moving_the_cargo_would_lose_money() {
        let mill = mill();
        assert!(price_offer(&mill, 0, Money::dollars(9.0), &AltTable::new()).is_none());
        assert!(price_offer(&mill, 7, Money::dollars(2.0), &AltTable::new()).is_none());
    }

    #[test]
    fn a_works_that_buys_its_inputs_offers_only_what_is_left_after_paying_for_them() {
        // Lumber sells at $16 and costs $2 to saw, but each unit takes $7.20 of logs.
        let mut mill = mill();
        mill.needs = vec![
            Need::input(COAL, SiteId(2), 180.0, Money::dollars(4.0), Money::dollars(6.0)),
            Need::output(CommodityId(1), SiteId(3), 100.0, Money::dollars(16.0), Money::dollars(2.0)),
        ];
        assert_eq!(mill.input_cost_per_output(), Money::dollars(7.2));
        assert_eq!(headroom(&mill, 1, Money::dollars(16.0)), Some(Money::dollars(6.8)));
        // The input's own headroom is unchanged.
        assert_eq!(headroom(&mill, 0, Money::dollars(4.0)), Some(Money::dollars(2.0)));
    }

    #[test]
    fn the_alternative_table_works_in_both_directions() {
        let mut table = AltTable::new();
        table.set(SiteId(5), SiteId(1), COAL, Money::dollars(4.0));
        table.set_any(SiteId(1), SiteId(9), Money::dollars(7.0));
        assert_eq!(
            table.cost_per_unit(SiteId(1), SiteId(5), COAL),
            Some(Money::dollars(4.0))
        );
        assert_eq!(
            table.cost_per_unit(SiteId(9), SiteId(1), COAL),
            Some(Money::dollars(7.0))
        );
        assert_eq!(table.cost_per_unit(SiteId(2), SiteId(3), COAL), None);
    }
}
