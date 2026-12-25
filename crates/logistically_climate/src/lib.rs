//! Seasons and weather as a function of place and time. Answers the
//! [`logistically_core::Sky`] question for the rest of the simulation.
//!
//! Everything follows from a seed, a calendar, the latitude of the map's origin and the
//! [`Rules`]; nothing has to be advanced or saved. The same place and time get the same
//! answer whatever was asked before.
//!
//! - [`rules`]: every tunable number, and where it comes from.
//! - [`pattern`]: the drifting patterns behind warm and cold, wet and dry spells.
//! - [`region`]: where the country is wet and where dry, and when its rain comes.
//! - [`season`]: the ordinary weather of a latitude and a day, and the sun's hours.
//! - [`mod@column`]: one winter at one place, reckoned through once: snow lying and melting,
//!   and frost in the ground.
//! - [`climate`]: the [`Climate`] itself, which keeps a grid of columns and answers
//!   between them.
//! - [`outlook`]: what a place's years are usually like, for planning.
//! - [`kind`]: a name and a sentence for a climate, from its normals alone.
//! - [`usual`]: the same as a sky, for forecasts that must not know what is to come.
pub mod climate;
pub mod column;
pub mod kind;
pub mod outlook;
pub mod pattern;
pub mod region;
pub mod rules;
pub mod season;
pub mod usual;

pub use climate::{Climate, Moment, Patch, Weather};
pub use kind::{Kind, describe};
pub use outlook::{Outlook, TypicalDay, name_of_day};
pub use rules::Rules;
pub use usual::Usual;
