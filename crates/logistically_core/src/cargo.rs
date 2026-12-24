//! What cargo is, and what can carry it.
//!
//! A commodity is counted in its own [`Unit`]; mass and volume follow from the catalog.
//! How it must be handled ([`Handling`]) decides which wagons, stores and machines can
//! take it.
use crate::CommodityId;
use serde::{Deserialize, Serialize};

/// What one unit of a commodity is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Unit {
    Tonne,
    CubicMetre,
    /// Animals.
    Head,
    /// Discrete things: a crate, a coil, a rail, a machine, a container.
    Piece,
    Passenger,
}

/// How a commodity has to be moved and stored.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Handling {
    /// Poured and heaped: coal, ore, grain, gravel, spoil.
    DryBulk,
    /// Pumped: oil, water, chemicals.
    LiquidBulk,
    /// Sacks, barrels, crates, bales: lifted by hand or hoist, kept under cover.
    BreakBulk,
    /// Long or heavy single pieces: rails, bars, coils, ingots, timber, machinery.
    HeavyLong,
    Livestock,
    /// Spoils unless kept cold or moved quickly.
    Perishable,
    /// Anything inside a standard container.
    Container,
    Passenger,
}

impl Handling {
    pub const ALL: [Handling; 8] = [
        Handling::DryBulk,
        Handling::LiquidBulk,
        Handling::BreakBulk,
        Handling::HeavyLong,
        Handling::Livestock,
        Handling::Perishable,
        Handling::Container,
        Handling::Passenger,
    ];

    fn bit(self) -> u16 {
        1 << self as u16
    }
}

/// A set of [`Handling`] classes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub struct HandlingSet(u16);

impl HandlingSet {
    pub const NONE: HandlingSet = HandlingSet(0);

    pub fn of(classes: &[Handling]) -> Self {
        HandlingSet(classes.iter().fold(0, |bits, c| bits | c.bit()))
    }

    pub fn contains(self, class: Handling) -> bool {
        self.0 & class.bit() != 0
    }

    pub fn with(self, class: Handling) -> Self {
        HandlingSet(self.0 | class.bit())
    }
}

/// One kind of cargo.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Commodity {
    pub id: CommodityId,
    /// Stable name for data files and saves: `iron_ore`, `steel_rail`.
    pub key: String,
    /// Name shown to the player.
    pub name: String,
    pub unit: Unit,
    pub handling: Handling,
    pub tonnes_per_unit: f64,
    pub cubic_metres_per_unit: f64,
}

/// Every commodity in the game. Ids are positions in the list.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Catalog {
    items: Vec<Commodity>,
}

impl Catalog {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a commodity and returns its id. A key that is already present is replaced
    /// in place and keeps its id.
    pub fn add(
        &mut self,
        key: &str,
        name: &str,
        unit: Unit,
        handling: Handling,
        tonnes_per_unit: f64,
        cubic_metres_per_unit: f64,
    ) -> CommodityId {
        let id = self
            .id(key)
            .unwrap_or(CommodityId(self.items.len() as u16));
        let item = Commodity {
            id,
            key: key.to_string(),
            name: name.to_string(),
            unit,
            handling,
            tonnes_per_unit,
            cubic_metres_per_unit,
        };
        if id.index() < self.items.len() {
            self.items[id.index()] = item;
        } else {
            self.items.push(item);
        }
        id
    }

    pub fn id(&self, key: &str) -> Option<CommodityId> {
        self.items.iter().find(|c| c.key == key).map(|c| c.id)
    }

    pub fn get(&self, id: CommodityId) -> &Commodity {
        &self.items[id.index()]
    }

    pub fn iter(&self) -> impl Iterator<Item = &Commodity> {
        self.items.iter()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// The cargo space of one vehicle or container: what it accepts, its limits, and what
/// is in it now, in each commodity's own units.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct CargoHold {
    pub accepts: HandlingSet,
    pub max_tonnes: f64,
    pub max_cubic_metres: f64,
    pub load: Vec<(CommodityId, f64)>,
}

impl CargoHold {
    pub fn new(accepts: HandlingSet, max_tonnes: f64, max_cubic_metres: f64) -> Self {
        Self {
            accepts,
            max_tonnes,
            max_cubic_metres,
            load: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.load.is_empty()
    }

    pub fn amount(&self, commodity: CommodityId) -> f64 {
        self.load
            .iter()
            .find(|(c, _)| *c == commodity)
            .map_or(0.0, |(_, q)| *q)
    }

    pub fn tonnes(&self, catalog: &Catalog) -> f64 {
        self.load
            .iter()
            .map(|(c, q)| q * catalog.get(*c).tonnes_per_unit)
            .sum()
    }

    pub fn cubic_metres(&self, catalog: &Catalog) -> f64 {
        self.load
            .iter()
            .map(|(c, q)| q * catalog.get(*c).cubic_metres_per_unit)
            .sum()
    }

    /// How many more units of `commodity` fit: zero if this hold cannot take its
    /// handling class, otherwise whichever of mass and volume runs out first.
    pub fn room_for(&self, commodity: CommodityId, catalog: &Catalog) -> f64 {
        let def = catalog.get(commodity);
        if !self.accepts.contains(def.handling) {
            return 0.0;
        }
        let by_mass = if def.tonnes_per_unit > 0.0 {
            (self.max_tonnes - self.tonnes(catalog)) / def.tonnes_per_unit
        } else {
            f64::INFINITY
        };
        let by_volume = if def.cubic_metres_per_unit > 0.0 {
            (self.max_cubic_metres - self.cubic_metres(catalog)) / def.cubic_metres_per_unit
        } else {
            f64::INFINITY
        };
        by_mass.min(by_volume).max(0.0)
    }

    /// Puts in up to `quantity` units and returns how many went in.
    pub fn put(&mut self, commodity: CommodityId, quantity: f64, catalog: &Catalog) -> f64 {
        let taken = quantity.min(self.room_for(commodity, catalog)).max(0.0);
        if taken > 0.0 {
            match self.load.iter_mut().find(|(c, _)| *c == commodity) {
                Some((_, q)) => *q += taken,
                None => self.load.push((commodity, taken)),
            }
        }
        taken
    }

    /// Takes out up to `quantity` units and returns how many came out.
    pub fn take(&mut self, commodity: CommodityId, quantity: f64) -> f64 {
        let Some(at) = self.load.iter().position(|(c, _)| *c == commodity) else {
            return 0.0;
        };
        let taken = quantity.min(self.load[at].1).max(0.0);
        self.load[at].1 -= taken;
        if self.load[at].1 <= 1e-9 {
            self.load.swap_remove(at);
        }
        taken
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> (Catalog, CommodityId, CommodityId) {
        let mut catalog = Catalog::new();
        let coal = catalog.add("coal", "Coal", Unit::Tonne, Handling::DryBulk, 1.0, 1.2);
        let oil = catalog.add("oil", "Crude oil", Unit::Tonne, Handling::LiquidBulk, 1.0, 1.15);
        (catalog, coal, oil)
    }

    #[test]
    fn a_hold_refuses_cargo_it_cannot_handle() {
        let (catalog, coal, oil) = catalog();
        let mut hopper = CargoHold::new(HandlingSet::of(&[Handling::DryBulk]), 30.0, 40.0);
        assert_eq!(hopper.put(oil, 10.0, &catalog), 0.0);
        assert_eq!(hopper.put(coal, 10.0, &catalog), 10.0);
    }

    #[test]
    fn a_hold_fills_to_whichever_limit_comes_first() {
        let (catalog, coal, _) = catalog();
        // Volume runs out at 24 / 1.2 = 20 tonnes, before the 30 tonne mass limit.
        let mut hopper = CargoHold::new(HandlingSet::of(&[Handling::DryBulk]), 30.0, 24.0);
        assert!((hopper.put(coal, 100.0, &catalog) - 20.0).abs() < 1e-9);
        assert!((hopper.take(coal, 5.0) - 5.0).abs() < 1e-9);
        assert!((hopper.take(coal, 100.0) - 15.0).abs() < 1e-9);
        assert!(hopper.is_empty());
    }

    #[test]
    fn catalog_keys_resolve() {
        let (catalog, coal, _) = catalog();
        assert_eq!(catalog.id("coal"), Some(coal));
        assert_eq!(catalog.id("unobtainium"), None);
    }
}
