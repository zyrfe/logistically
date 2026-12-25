//! The vocabulary every simulation crate shares. Small on purpose: a type belongs here
//! only when two or more subsystems must agree on it.
//!
//! - [`id`]: typed handles for the things subsystems refer to across crate lines.
//! - [`time`]: game time in seconds, spans, and the calendar.
//! - [`money`]: exact money in cents.
//! - [`cargo`]: what a commodity is, how it has to be handled, and what a vehicle or
//!   container can hold.
//! - [`stock`]: a quantity of one commodity sitting somewhere, and the book of them.
//! - [`ground`]: the question "how high is the land here", asked without the terrain crate.
//! - [`rng`]: seeded random numbers, so runs repeat.
//! - [`saved`]: collections written to a saved game in a settled order.
//! - [`weather`]: the question "what is the weather doing here", asked without the climate
//!   crate.
pub mod cargo;
pub mod ground;
pub mod id;
pub mod money;
pub mod rng;
pub mod saved;
pub mod stock;
pub mod time;
pub mod weather;

pub use cargo::{CargoHold, Catalog, Commodity, Handling, HandlingSet, Unit};
pub use ground::{Ground, SEA_LEVEL};
pub use id::{CommodityId, PartyId, SiteId, StockId, TownId, TrainId, VehicleId};
pub use money::Money;
pub use rng::Rng;
pub use stock::{Stock, Stocks};
pub use time::{Calendar, Date, GameTime, Span, TimeOfDay, Weekday, Weekdays};
pub use weather::{Conditions, Normals, Sky, Steady};
