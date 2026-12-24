//! Every tunable number in the industry subsystem, in one place.
//!
//! Rates, costs and quantities that belong to particular commodities, recipes and works
//! live in the data files under `data/`; what is here are the rules that apply to all
//! of them.

/// Below this fraction of its workforce a works cannot run at all: furnaces, kilns and
/// mills need a minimum crew to operate safely, so a skeleton staff produces nothing
/// rather than a trickle. Above it, output is proportional to staffing.
pub const MIN_STAFFING_TO_RUN: f64 = 0.25;

/// How many days of full-rate flow a works' own stocks hold when the works creates
/// them. Enough to ride out a missed train or two without being a warehouse.
pub const STOCK_BUFFER_DAYS: f64 = 10.0;

/// The smallest stock a works creates, in the commodity's own units. Without it a
/// locomotive works making one engine every twenty days would have room for half an
/// engine.
pub const MIN_STOCK_CAPACITY: f64 = 2.0;

/// Upgrading to a tier costs this fraction of building that tier new, in money and in
/// materials, unless the tier names its own upgrade cost. Foundations, buildings and
/// some plant carry over.
pub const UPGRADE_FRACTION: f64 = 0.7;

/// A prospect made with no effort at all is off by up to this fraction either way, for
/// both size and grade.
pub const PROSPECT_BASE_ERROR: f64 = 0.6;

/// Days of prospecting that halve (roughly) the error of a survey: the error falls as
/// one over the square root of `1 + effort / PROSPECT_EFFORT_DAYS`.
pub const PROSPECT_EFFORT_DAYS: f64 = 30.0;

/// Days in a year, for turning yearly regrowth into a daily rate.
pub const DAYS_PER_YEAR: f64 = 365.25;
