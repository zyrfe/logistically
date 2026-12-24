//! Migration as demand. People who want to move are not moved: the subsystem says how
//! many want to go from where to where, and the game satisfies that with passenger
//! transport, calling [`crate::Towns::board`] where they get on and
//! [`crate::Towns::arrive`] where they get off. For tests and early integration,
//! [`MigrationMode::SettleDirectlyWithoutTransport`] settles them at once instead.
use serde::{Deserialize, Serialize};
use logistically_core::TownId;

/// Where migrants come from.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Origin {
    Town(TownId),
    /// Beyond the map: the East, the old country. The game brings them in at the map
    /// edge.
    OffMap,
}

/// So many people want to move from one place to another. Standing demand: it is
/// recomputed every month, not added up.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct MigrationDemand {
    pub from: Origin,
    pub to: TownId,
    pub people: u32,
    /// Share of them who are skilled workers.
    pub skilled_share: f64,
}

/// How migration demand is satisfied.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum MigrationMode {
    /// People travel: the game carries them and reports boarding and arrival.
    #[default]
    ByTransport,
    /// A stand-in for tests and early integration: everyone who wants to move is
    /// settled at the destination at the end of each month, without travelling.
    SettleDirectlyWithoutTransport,
}
