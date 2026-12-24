//! Material handling: stores, loading and unloading equipment, terminals, containers,
//! and fixed links such as conveyors and aerial ropeways.
//!
//! Cargo is always somewhere: in a stock (a store's compartment, in the shared
//! [`logistically_core::Stocks`] book), in a vehicle's [`logistically_core::CargoHold`], in a
//! container, or on the way along a link. Every operation here takes from one of those
//! and puts the same amount in another.
//!
//! - [`tuning`]: every rate, capacity, cost and year, as tables.
//! - [`store`]: store kinds and built stores.
//! - [`equipment`]: equipment kinds and installed machines.
//! - [`terminal`]: terminals, spots, orders for vehicles, and reports on them.
//! - [`link`]: conveyors, ropeways, pipelines and hauls between two stocks.
//! - [`container`]: containers as persistent things, and yard jobs for them.
//! - [`world`]: [`HandlingWorld`], which owns all of the above and runs it forward.
//! - [`error`]: what can be wrong with a request.
mod engine;
pub mod container;
pub mod equipment;
pub mod error;
pub mod link;
pub mod store;
pub mod terminal;
pub mod tuning;
pub mod world;

pub use container::{Container, ContainerId, ContainerJob, ContainerLocation, Containers, Pick, PoolCount};
pub use equipment::{EquipmentKind, EquipmentSpec, Fittings, Machine, Place};
pub use error::HandlingError;
pub use link::{Link, LinkId, LinkKind, LinkSpec, LinkStatus};
pub use store::{Measure, Store, StoreId, StoreKind, StoreSpec};
pub use terminal::{
    Berth, BerthReport, BerthStatus, Blocked, Order, Report, Spot, SpotId, Terminal, TerminalId,
};
pub use world::{Built, HandlingWorld, Tech, add_hold, tallies_match};

#[cfg(test)]
mod table_tests {
    use super::*;

    #[test]
    fn every_table_row_sits_at_its_kinds_index() {
        for (i, k) in StoreKind::ALL.iter().enumerate() {
            assert_eq!(*k as usize, i);
            assert_eq!(k.spec().kind, *k);
        }
        for (i, k) in EquipmentKind::ALL.iter().enumerate() {
            assert_eq!(*k as usize, i);
            assert_eq!(k.spec().kind, *k);
        }
        for (i, k) in LinkKind::ALL.iter().enumerate() {
            assert_eq!(*k as usize, i);
            assert_eq!(k.spec().kind, *k);
        }
    }

    #[test]
    fn equipment_lifts_boxes_exactly_when_it_claims_to_handle_containers() {
        for k in EquipmentKind::ALL {
            let s = k.spec();
            assert_eq!(s.lifts(), s.handles(logistically_core::Handling::Container), "{}", s.name);
            assert!(s.loads || s.unloads, "{}", s.name);
            assert!(s.workers > 0, "{}", s.name);
            assert!(!s.stores.is_empty(), "{}", s.name);
        }
    }

    #[test]
    fn the_earliest_tier_of_everything_is_men_by_hand() {
        // Every class that can be stored has something available in the first year
        // that needs a crew of several and is slow.
        let first = EquipmentKind::ALL
            .iter()
            .map(|k| k.spec())
            .filter(|s| s.year <= 1800)
            .collect::<Vec<_>>();
        for class in [
            logistically_core::Handling::DryBulk,
            logistically_core::Handling::BreakBulk,
            logistically_core::Handling::HeavyLong,
            logistically_core::Handling::Livestock,
            logistically_core::Handling::Passenger,
        ] {
            assert!(first.iter().any(|s| s.handles(class)), "{class:?}");
        }
        assert!(EquipmentKind::ShovelGang.spec().workers >= 4);
    }
}
