//! The country at large, at a coarse grain: its rivers and lakes and how they run through
//! the year, where water can be had, how well a town could live at each place, and the
//! roads and trails between towns.
//!
//! Everything here reads the ground through [`logistically_core::Ground`] and the climate
//! through [`logistically_core::Sky`], and is a pure function of what it is given: the
//! same ground, sky and seed always make the same country.
//!
//! The three parts meet only in [`field`] and [`waters`]: [`hydrology`] answers the
//! [`waters::Waters`] questions, and [`viability`] and [`roads`] ask them.

pub mod field;
pub mod hazards;
pub mod holdings;
pub mod hydrology;
pub mod owners;
pub mod provinces;
pub mod roads;
pub mod tenure;
pub mod viability;
pub mod supply;
pub mod waters;

pub use field::Field;
pub use tenure::{Lines, ProvinceId, Survey, Tenure, Unsurveyed};
pub use holdings::{Holder, Holding, Holdings};
pub use hydrology::Hydrology;
pub use provinces::{Courses, Provinces};
pub use roads::{
    Change, CrossingId, CrossingKind, CrossingPlace, Dependence, Haul, Mark, Place, ProposedPlace, Reason, Record,
    RoadClass, Roads, Route, Rules as RoadRules, Stretch,
};
pub use viability::{settle, settle_more, settle_within, Settlement, Viability};
pub use waters::{ByMonth, Crossing, Dry, Source, WaterKind, Waters};
