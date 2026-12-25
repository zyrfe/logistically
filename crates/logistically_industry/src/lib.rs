//! Commodity chains and the works that run them: recipes, tiers, production.
//!
//! - [`load`]: reads the RON data files (embedded defaults, or a directory) into the
//!   shared [`logistically_core::Catalog`] and this crate's [`IndustryData`] tables.
//! - [`data`]: the loaded tables: recipes, works kinds and tiers, deposit kinds,
//!   made-on-site items and per-commodity facts.
//! - [`validate`]: whole-data-set checks that every chain holds together.
//! - [`deposit`]: natural resources that can be prospected, claimed and worked.
//! - [`works`]: a developed works on a site, with its stocks, tier, upgrades and
//!   time-slice-independent production.
//! - [`chains`]: printouts of upstream trees and a summary, for design review.
//! - [`tuning`]: the subsystem's tunable numbers.
pub mod chains;
pub mod data;
pub mod deposit;
pub mod load;
pub mod tuning;
pub mod validate;
pub mod works;

pub use chains::{summary, upstream_tree, upstream_tree_by_key};
pub use data::{
    Cost, DepositKind, DepositKindId, FinalUse, Good, IndustryData, OnSiteId, OnSiteItem, Recipe,
    RecipeId, Tier, WorksKind, WorksKindId,
};
pub use deposit::{Deposit, DepositError, Reserve, Survey};
pub use load::{LoadError, load_default, load_dir, load_sources};
pub use validate::{Problem, availability, validate};
pub use works::{Cause, Refused, Report, Stall, Works, WorksError, add_lost};
