//! How well a town could live at each place, and where towns are.
//!
//! [`Viability::survey`] goes over the whole map once and keeps for every cell a few named
//! layers from 0 to 1 (water, land, building ground, ways, climate), the plain facts behind
//! them, how well a town could live there, and about how many people could live in a town
//! there before the railway. [`settle`] then puts towns on the map: more of them where life
//! is good, larger where the country round can feed more, and the large ones well apart.
//!
//! - [`rules`]: every number that can be tuned.
//! - [`farming`]: what a year's rain and warmth let the ground grow.
//! - [`survey`]: the layers, and saying in words why a place is good or poor.
//! - [`settlement`]: the towns.
pub mod farming;
pub mod rules;
pub mod settlement;
pub mod survey;

pub use rules::Rules;
pub use settlement::{settle, settle_more, settle_within, Proposal, Rank, Settlement};
pub use survey::{Attraction, Explanation, Layer, Layers, Viability, Way};
