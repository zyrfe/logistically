//! Shared fixtures for the integration tests: a small catalogue and vehicle holds.
#![allow(dead_code)]
use logistically_core::{CargoHold, Catalog, CommodityId, Handling, HandlingSet, Unit};

pub struct Goods {
    pub catalog: Catalog,
    pub coal: CommodityId,
    pub oil: CommodityId,
    pub goods: CommodityId,
    pub boxes: CommodityId,
    pub passengers: CommodityId,
    pub cattle: CommodityId,
}

pub fn goods() -> Goods {
    let mut catalog = Catalog::new();
    let coal = catalog.add("coal", "Coal", Unit::Tonne, Handling::DryBulk, 1.0, 1.2);
    let oil = catalog.add("oil", "Crude oil", Unit::CubicMetre, Handling::LiquidBulk, 0.85, 1.0);
    let goods = catalog.add("goods", "General goods", Unit::Tonne, Handling::BreakBulk, 1.0, 2.5);
    let boxes = catalog.add("container", "Container box", Unit::Piece, Handling::Container, 2.3, 38.0);
    let passengers = catalog.add("passengers", "Passengers", Unit::Passenger, Handling::Passenger, 0.08, 0.5);
    let cattle = catalog.add("cattle", "Cattle", Unit::Head, Handling::Livestock, 0.5, 3.0);
    Goods {
        catalog,
        coal,
        oil,
        goods,
        boxes,
        passengers,
        cattle,
    }
}

/// An open hopper wagon: 20 tonnes of dry bulk.
pub fn hopper() -> CargoHold {
    CargoHold::new(HandlingSet::of(&[Handling::DryBulk]), 20.0, 30.0)
}

pub fn tank_wagon() -> CargoHold {
    CargoHold::new(HandlingSet::of(&[Handling::LiquidBulk]), 30.0, 35.0)
}

pub fn box_van() -> CargoHold {
    CargoHold::new(HandlingSet::of(&[Handling::BreakBulk, Handling::Perishable]), 15.0, 60.0)
}

/// Takes two boxes by volume.
pub fn container_flat() -> CargoHold {
    CargoHold::new(HandlingSet::of(&[Handling::Container]), 60.0, 80.0)
}
