//! Cargo at rest. A [`Stock`] is some amount of one commodity in one place, with a limit;
//! the place itself (a pile, a silo, a shed) belongs to whichever subsystem owns it.
//! [`Stocks`] is the one book all of them are kept in, so any subsystem can move cargo
//! between two stocks without knowing who owns either.
use crate::{CommodityId, StockId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Stock {
    pub commodity: CommodityId,
    /// In the commodity's own units.
    pub quantity: f64,
    pub capacity: f64,
}

impl Stock {
    pub fn room(&self) -> f64 {
        (self.capacity - self.quantity).max(0.0)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Stocks {
    items: Vec<Stock>,
}

impl Stocks {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, commodity: CommodityId, capacity: f64) -> StockId {
        self.items.push(Stock {
            commodity,
            quantity: 0.0,
            capacity,
        });
        StockId(self.items.len() as u32 - 1)
    }

    pub fn get(&self, id: StockId) -> &Stock {
        &self.items[id.index()]
    }

    pub fn get_mut(&mut self, id: StockId) -> &mut Stock {
        &mut self.items[id.index()]
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Adds up to `quantity` and returns how much fitted.
    pub fn put(&mut self, id: StockId, quantity: f64) -> f64 {
        let stock = self.get_mut(id);
        let put = quantity.min(stock.room()).max(0.0);
        stock.quantity += put;
        put
    }

    /// Removes up to `quantity` and returns how much there was.
    pub fn take(&mut self, id: StockId, quantity: f64) -> f64 {
        let stock = self.get_mut(id);
        let taken = quantity.min(stock.quantity).max(0.0);
        stock.quantity -= taken;
        taken
    }

    /// Moves up to `quantity` between two stocks of the same commodity, limited by what
    /// the source has and what the destination has room for. Returns the amount moved;
    /// zero if the commodities differ.
    pub fn transfer(&mut self, from: StockId, to: StockId, quantity: f64) -> f64 {
        if from == to || self.get(from).commodity != self.get(to).commodity {
            return 0.0;
        }
        let moved = quantity
            .min(self.get(from).quantity)
            .min(self.get(to).room())
            .max(0.0);
        self.get_mut(from).quantity -= moved;
        self.get_mut(to).quantity += moved;
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transfer_is_limited_at_both_ends() {
        let mut stocks = Stocks::new();
        let pile = stocks.add(CommodityId(0), 100.0);
        let bin = stocks.add(CommodityId(0), 30.0);
        assert_eq!(stocks.put(pile, 250.0), 100.0);
        assert_eq!(stocks.transfer(pile, bin, 50.0), 30.0);
        assert_eq!(stocks.get(pile).quantity, 70.0);
        assert_eq!(stocks.transfer(pile, bin, 50.0), 0.0);
    }

    #[test]
    fn different_commodities_do_not_mix() {
        let mut stocks = Stocks::new();
        let coal = stocks.add(CommodityId(0), 100.0);
        let ore = stocks.add(CommodityId(1), 100.0);
        stocks.put(coal, 10.0);
        assert_eq!(stocks.transfer(coal, ore, 5.0), 0.0);
    }
}
