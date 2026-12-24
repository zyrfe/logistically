//! Selling lots: a townsite company's posted prices, private offers, and auctions with
//! price discovery. Proceeds go to the seller; the money is reported as
//! [`TownEvent::PlotSold`] for the ledger to book.
//!
//! Historically the railway land companies opened a town with an auction (excursion
//! trains brought buyers in) and then sold remaining lots from a price list, keeping
//! some back to sell dear once the town had grown. All three are here.
use crate::events::{SaleMethod, TownError, TownEvent};
use crate::plot::{PlotId, Zone};
use crate::town::{SalePolicy, TownKind};
use crate::tuning as t;
use crate::world::Towns;
use serde::{Deserialize, Serialize};
use logistically_core::{Money, PartyId};

/// The most a bidder will pay.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Bid {
    pub bidder: PartyId,
    pub max_price: Money,
}

/// A completed sale.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Sale {
    pub plot: PlotId,
    pub seller: PartyId,
    pub buyer: PartyId,
    pub price: Money,
    pub method: SaleMethod,
}

/// An ascending (English) auction: the highest bidder wins and pays one increment
/// over the runner-up, or the reserve if that is higher, never more than their own
/// limit. Ties go to the earlier bid. Returns the winning bid's index and the price.
pub fn run_auction(reserve: Money, bids: &[Bid]) -> Result<(usize, Money), TownError> {
    if reserve < Money::ZERO || bids.iter().any(|b| b.max_price < Money::ZERO) {
        return Err(TownError::BadInput("negative price"));
    }
    let mut best: Option<usize> = None;
    for (n, b) in bids.iter().enumerate() {
        if best.is_none_or(|w| b.max_price > bids[w].max_price) {
            best = Some(n);
        }
    }
    let winner = best.ok_or(TownError::NoBids)?;
    let top = bids[winner].max_price;
    if top < reserve {
        return Err(TownError::ReserveNotMet { best: top });
    }
    let runner_up = bids
        .iter()
        .enumerate()
        .filter(|(n, _)| *n != winner)
        .map(|(_, b)| b.max_price)
        .max();
    let price = match runner_up {
        Some(second) => (second + Money::dollars(t::AUCTION_INCREMENT)).max(reserve).min(top),
        None => reserve,
    };
    Ok((winner, price))
}

impl Towns {
    /// Whether the plot's owner is the townsite company or railway, offering it, and
    /// what the land (not any building) is assessed at.
    fn offered(&self, plot: PlotId, allow: &[SalePolicy]) -> Result<(PartyId, Money), TownError> {
        let p = self.plot(plot).ok_or(TownError::UnknownPlot(plot))?;
        let town = self.town(p.town).ok_or(TownError::UnknownTown(p.town))?;
        let seller_offers = p.owner == town.townsite_company || p.owner == town.railway;
        if !matches!(town.kind, TownKind::Open)
            || p.zone == Zone::Railway
            || !seller_offers
            || !allow.contains(&town.sale_policy)
        {
            return Err(TownError::NotForSale(plot));
        }
        if p.building.is_some() {
            return Err(TownError::NotVacant(plot));
        }
        Ok((p.owner, p.assessed))
    }

    /// The posted price of a lot under a price list, if it is offered that way.
    pub fn asking_price(&self, plot: PlotId) -> Option<Money> {
        self.offered(plot, &[SalePolicy::PriceList])
            .ok()
            .map(|(_, assessed)| assessed.scaled(t::PRICE_LIST_MARKUP))
    }

    /// Buys a lot from the price list at the asking price, if `offer` meets it.
    pub fn buy_plot(&mut self, plot: PlotId, buyer: PartyId, offer: Money) -> Result<Sale, TownError> {
        let (seller, assessed) = self.offered(plot, &[SalePolicy::PriceList])?;
        let asking = assessed.scaled(t::PRICE_LIST_MARKUP);
        if offer < asking {
            return Err(TownError::OfferTooLow { asking });
        }
        self.complete_sale(plot, seller, buyer, asking, SaleMethod::PriceList)
    }

    /// Auctions a lot to the given bids. The lot stays unsold if the reserve is not
    /// met.
    pub fn auction_plot(&mut self, plot: PlotId, reserve: Money, bids: &[Bid]) -> Result<Sale, TownError> {
        let (seller, _) = self.offered(plot, &[SalePolicy::PriceList, SalePolicy::AuctionOnly])?;
        let (winner, price) = run_auction(reserve, bids)?;
        self.complete_sale(plot, seller, bids[winner].bidder, price, SaleMethod::Auction)
    }

    /// Bids local demand would make for a lot: a few bidders, each willing to pay
    /// around assessed value, more when many people want to come. All bid as the
    /// town's residents.
    pub fn local_bids(&mut self, plot: PlotId) -> Result<Vec<Bid>, TownError> {
        let p = self.plot(plot).ok_or(TownError::UnknownPlot(plot))?;
        let town = self.town(p.town).ok_or(TownError::UnknownTown(p.town))?;
        let pressure = (town.wanted / town.population().max(50.0)).clamp(0.0, 1.0);
        let (assessed, residents) = (p.assessed, town.residents);
        let mut bids = Vec::with_capacity(t::AUCTION_BIDDERS_PER_LOT);
        for _ in 0..t::AUCTION_BIDDERS_PER_LOT {
            let spread = self.rng.range(-t::AUCTION_BID_SPREAD, t::AUCTION_BID_SPREAD);
            bids.push(Bid {
                bidder: residents,
                max_price: assessed.scaled((1.0 + spread) * (1.0 + 0.5 * pressure)),
            });
        }
        Ok(bids)
    }

    /// An opening-day sale: the best unsold commercial and residential lots go under
    /// the hammer to local bidders and the excursion crowd, reserve at assessed value.
    /// Lots that fail to meet the reserve stay with the company.
    pub fn hold_opening_auction(&mut self, town: logistically_core::TownId) -> Result<Vec<Sale>, TownError> {
        let tw = self.town(town).ok_or(TownError::UnknownTown(town))?;
        let interest = tw.population() + tw.wanted + t::OPENING_AUCTION_CROWD;
        let lots_offered = ((interest / 10.0) * t::AUCTION_LOTS_PER_TEN_PEOPLE).ceil().max(1.0) as usize;
        let mut candidates: Vec<(PlotId, Money)> = self
            .plots_of(town)
            .filter(|p| matches!(p.zone, Zone::Commercial | Zone::Residential))
            .filter(|p| self.offered(p.id, &[SalePolicy::PriceList, SalePolicy::AuctionOnly]).is_ok())
            .map(|p| (p.id, p.assessed))
            .collect();
        candidates.sort_by_key(|c| std::cmp::Reverse(c.1));
        let mut sales = Vec::new();
        for (plot, assessed) in candidates.into_iter().take(lots_offered) {
            let bids = self.local_bids(plot)?;
            if let Ok(sale) = self.auction_plot(plot, assessed, &bids) {
                sales.push(sale);
            }
        }
        Ok(sales)
    }

    /// Puts a vacant lot its owner holds on the price list: settlers buy it at the
    /// asking price when they want a lot, as they buy the townsite company's.
    pub fn list_plot(&mut self, plot: PlotId, owner: PartyId) -> Result<Money, TownError> {
        let p = self.plot(plot).ok_or(TownError::UnknownPlot(plot))?;
        if p.owner != owner || p.zone == Zone::Railway {
            return Err(TownError::NotForSale(plot));
        }
        if p.building.is_some() {
            return Err(TownError::NotVacant(plot));
        }
        let asking = p.assessed.scaled(t::PRICE_LIST_MARKUP);
        self.listed.insert(plot);
        Ok(asking)
    }

    /// Takes a lot off the price list: its owner holds it.
    pub fn unlist_plot(&mut self, plot: PlotId) -> bool {
        self.listed.remove(&plot)
    }

    pub fn is_listed(&self, plot: PlotId) -> bool {
        self.listed.contains(&plot)
    }

    /// Auctions a vacant lot its owner holds to local bidders, whatever the townsite
    /// company's own sale policy: a railway selling lots it was given. The lot stays
    /// the owner's if no bid meets the reserve.
    pub fn auction_own_plot(&mut self, plot: PlotId, owner: PartyId, reserve: Money) -> Result<Sale, TownError> {
        let p = self.plot(plot).ok_or(TownError::UnknownPlot(plot))?;
        if p.owner != owner || p.zone == Zone::Railway {
            return Err(TownError::NotForSale(plot));
        }
        if p.building.is_some() {
            return Err(TownError::NotVacant(plot));
        }
        let bids = self.local_bids(plot)?;
        let (winner, price) = run_auction(reserve, &bids)?;
        self.complete_sale(plot, owner, bids[winner].bidder, price, SaleMethod::Auction)
    }

    /// Deeds up to `count` vacant town lots from one party to another, as townsite
    /// proprietors gave a railway part of their plat for bringing the depot. Alternate
    /// lots are deeded in the order they were surveyed, so the railway gets a share of
    /// every street, good and poor, as the proprietors kept the rest. Returns the lots
    /// deeded.
    pub fn deed_lots(
        &mut self,
        town: logistically_core::TownId,
        from: PartyId,
        to: PartyId,
        count: u32,
    ) -> Result<Vec<PlotId>, TownError> {
        self.town(town).ok_or(TownError::UnknownTown(town))?;
        let mut lots: Vec<PlotId> = self
            .plots_of(town)
            .filter(|p| p.owner == from && p.building.is_none())
            .filter(|p| matches!(p.zone, Zone::Residential | Zone::Commercial))
            .map(|p| p.id)
            .collect();
        lots.sort();
        let chosen: Vec<PlotId> = lots.iter().copied().step_by(2).take(count as usize).collect();
        for &plot in &chosen {
            self.complete_sale(plot, from, to, Money::ZERO, SaleMethod::Gift)?;
        }
        Ok(chosen)
    }

    pub(crate) fn complete_sale(
        &mut self,
        plot: PlotId,
        seller: PartyId,
        buyer: PartyId,
        price: Money,
        method: SaleMethod,
    ) -> Result<Sale, TownError> {
        let p = self.plot_mut(plot)?;
        p.owner = buyer;
        let town = p.town;
        self.listed.remove(&plot);
        self.events.push(TownEvent::PlotSold {
            town,
            plot,
            seller,
            buyer,
            price,
            method,
        });
        Ok(Sale {
            plot,
            seller,
            buyer,
            price,
            method,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bid(who: u32, dollars: f64) -> Bid {
        Bid {
            bidder: PartyId(who),
            max_price: Money::dollars(dollars),
        }
    }

    #[test]
    fn the_winner_pays_one_increment_over_the_runner_up() {
        let (w, price) = run_auction(Money::dollars(50.0), &[bid(1, 100.0), bid(2, 180.0), bid(3, 120.0)]).unwrap();
        assert_eq!(w, 1);
        assert_eq!(price, Money::dollars(125.0));
    }

    #[test]
    fn a_lone_bidder_pays_the_reserve() {
        let (_, price) = run_auction(Money::dollars(50.0), &[bid(1, 100.0)]).unwrap();
        assert_eq!(price, Money::dollars(50.0));
    }

    #[test]
    fn bids_below_the_reserve_do_not_sell() {
        assert_eq!(
            run_auction(Money::dollars(500.0), &[bid(1, 100.0)]),
            Err(TownError::ReserveNotMet { best: Money::dollars(100.0) })
        );
        assert_eq!(run_auction(Money::dollars(5.0), &[]), Err(TownError::NoBids));
    }

    #[test]
    fn the_price_never_exceeds_the_winners_limit() {
        let (w, price) = run_auction(Money::ZERO, &[bid(1, 100.0), bid(2, 102.0)]).unwrap();
        assert_eq!(w, 1);
        assert_eq!(price, Money::dollars(102.0));
    }
}
