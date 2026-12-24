//! Stores: the piles, bins, silos, tanks, sheds, yards, pens and stacks where cargo rests
//! between moves. A store is a footprint on the ground with one or more compartments,
//! each a [`Stock`](logistically_core::Stock) of one commodity in the shared [`Stocks`] book.
//! What each kind holds, how much per square metre, what it costs and when it can be
//! built is data in [`crate::tuning`].
use crate::tuning::STORE_SPECS;
use serde::{Deserialize, Serialize};
use logistically_core::{Catalog, Commodity, CommodityId, Handling, Money, SiteId, StockId, Stocks};

/// A store, as handed out by [`crate::HandlingWorld::build_store`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub struct StoreId(pub u32);

impl StoreId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// The kinds of store. Each suits particular [`Handling`] classes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum StoreKind {
    OpenPile,
    Bunker,
    Silo,
    Tank,
    Shed,
    Yard,
    StockPens,
    IceHouse,
    ColdStore,
    ContainerStack,
    Platform,
}

impl StoreKind {
    pub const COUNT: usize = 11;
    pub const ALL: [StoreKind; StoreKind::COUNT] = [
        StoreKind::OpenPile,
        StoreKind::Bunker,
        StoreKind::Silo,
        StoreKind::Tank,
        StoreKind::Shed,
        StoreKind::Yard,
        StoreKind::StockPens,
        StoreKind::IceHouse,
        StoreKind::ColdStore,
        StoreKind::ContainerStack,
        StoreKind::Platform,
    ];

    pub fn spec(self) -> &'static StoreSpec {
        &STORE_SPECS[self as usize]
    }
}

/// What a rate or capacity is counted in. Converted to a commodity's own units through
/// the catalogue, so one table entry serves coal and grain alike.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Measure {
    Tonnes,
    CubicMetres,
    /// The commodity's own units: head, pieces, passengers, boxes.
    Units,
}

impl Measure {
    /// `amount` of this measure, in units of `commodity`. A commodity with no mass or
    /// volume per unit is counted one for one rather than as infinite.
    pub fn to_units(self, amount: f64, commodity: &Commodity) -> f64 {
        let per_unit = match self {
            Measure::Tonnes => commodity.tonnes_per_unit,
            Measure::CubicMetres => commodity.cubic_metres_per_unit,
            Measure::Units => 1.0,
        };
        if per_unit > 0.0 {
            amount / per_unit
        } else {
            amount
        }
    }
}

/// One row of the store table.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct StoreSpec {
    pub kind: StoreKind,
    pub name: &'static str,
    pub handles: &'static [Handling],
    pub measure: Measure,
    /// Capacity in `measure` per square metre of footprint.
    pub capacity_per_m2: f64,
    pub min_footprint_m2: f64,
    pub max_footprint_m2: f64,
    pub cost_per_m2: Money,
    /// First year it can be built.
    pub year: i32,
    pub needs_containerisation: bool,
}

impl StoreSpec {
    pub fn suits(&self, handling: Handling) -> bool {
        self.handles.contains(&handling)
    }

    pub fn cost(&self, footprint_m2: f64) -> Money {
        self.cost_per_m2.scaled(footprint_m2)
    }
}

/// A built store.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Store {
    pub kind: StoreKind,
    pub site: SiteId,
    pub footprint_m2: f64,
    pub(crate) compartments: Vec<StockId>,
    /// What each compartment was built for, alongside `compartments`.
    pub(crate) commodities: Vec<CommodityId>,
}

impl Store {
    /// One stock per commodity the store was built for, in that order.
    pub fn compartments(&self) -> &[StockId] {
        &self.compartments
    }

    /// The compartment that holds `commodity`, if any, as the stock book says now.
    pub fn compartment_for(&self, commodity: CommodityId, stocks: &Stocks) -> Option<StockId> {
        self.compartments
            .iter()
            .copied()
            .find(|&s| s.index() < stocks.len() && stocks.get(s).commodity == commodity)
    }

    /// The compartment built for `commodity`, without consulting the stock book.
    pub(crate) fn compartment_of(&self, commodity: CommodityId) -> Option<StockId> {
        self.commodities
            .iter()
            .position(|&c| c == commodity)
            .map(|i| self.compartments[i])
    }

    /// How much of `commodity` this store's footprint would hold if it were the only
    /// compartment.
    pub fn capacity_for(kind: StoreKind, footprint_m2: f64, commodity: &Commodity) -> f64 {
        let spec = kind.spec();
        spec.measure
            .to_units(spec.capacity_per_m2 * footprint_m2, commodity)
    }
}

/// Capacity of each of `n` equal compartments for `commodity`.
pub(crate) fn compartment_capacity(
    kind: StoreKind,
    footprint_m2: f64,
    n: usize,
    commodity: CommodityId,
    catalog: &Catalog,
) -> f64 {
    Store::capacity_for(kind, footprint_m2 / n as f64, catalog.get(commodity))
}
