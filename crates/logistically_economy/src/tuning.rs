//! Every tunable number in the economy, in one place. Nothing elsewhere in the crate
//! hard-codes a rate, a threshold or a patience.

/// Share of its price ceiling a business offers when it is in no hurry. It keeps the
/// rest as its own gain from using the railway instead of its alternative.
pub const OFFER_SHARE_CALM: f64 = 0.55;
/// Share of its price ceiling a business offers when it is desperate (inputs run out,
/// or its yard is full of output it cannot move).
pub const OFFER_SHARE_URGENT: f64 = 0.95;
/// Months of a supply need held in stock at which the business stops feeling urgent.
pub const SUPPLY_COVER_MONTHS: f64 = 1.0;

/// Reliability a business assumes of a carrier it has no experience of.
pub const RELIABILITY_PRIOR: f64 = 0.7;
/// Weight of the latest month when a business updates its view of a carrier.
pub const RELIABILITY_MEMORY: f64 = 0.35;
/// How much a binding service-level clause raises the reliability a business expects,
/// as a fraction of the gap to perfect: a railway that pays for failure tries harder.
pub const SERVICE_LEVEL_TRUST: f64 = 0.5;

/// Yearly discount a business applies to money promised in the future, for risk and
/// the time value of money.
pub const DISCOUNT_PER_YEAR: f64 = 0.08;
/// Surplus over its alternative a business wants before it signs, as a fraction of the
/// turnover the deal touches. Below zero surplus it counters or rejects.
pub const ACCEPT_MARGIN: f64 = 0.03;
/// A deal worse than its alternative by more than this fraction of the turnover it
/// touches is rejected outright rather than countered.
pub const REJECT_BELOW: f64 = 0.6;
/// When a business counters a traffic guarantee it offers this share of the volume it
/// expects to produce.
pub const COUNTER_GUARANTEE_SHARE: f64 = 0.85;
/// Shares above this fraction give control of a business.
pub const CONTROL_SHARE: f64 = 0.5;
/// Shares issued when a business is founded.
pub const SHARES_AT_FOUNDING: u32 = 1000;

/// A business whose cash stays below zero this many months in a row is struggling.
pub const MONTHS_IN_DEBT_TO_STRUGGLE: u32 = 2;
/// A struggling business that has not recovered after this many months fails.
pub const MONTHS_STRUGGLING_TO_FAIL: u32 = 6;
/// A prospect that cannot get going in this many months gives up and fails.
pub const PROSPECT_PATIENCE_MONTHS: u32 = 36;
/// An operating business whose staffing stays below this fraction struggles, whatever
/// its cash.
pub const MIN_STAFFING_TO_OPERATE: f64 = 0.4;

/// A prospect does not open where it could have less than this share of the water it would
/// use in a year. Judgement: a mill may stand idle through a dry season, but not most of the
/// year.
pub const MIN_WATER_TO_OPEN: f64 = 0.5;
/// Extra unit cost at zero staffing, scaled down linearly to nothing at full staffing:
/// overtime, poached hands and idle plant make an understaffed works dear.
pub const UNDERSTAFFED_COST_PENALTY: f64 = 0.6;

/// Share of a month's positive profit paid out to owners.
pub const DIVIDEND_PAYOUT: f64 = 0.5;
/// Months of fixed costs a business keeps in cash before it pays any dividend.
pub const CASH_RESERVE_MONTHS: f64 = 3.0;
/// Share of the capital sunk into a failed business that a buyer pays for all of it.
pub const LIQUIDATION_SHARE: f64 = 0.35;
/// Margin the cheapest seller in a contested market adds to its delivered cost when it
/// sets the market price. Too low and equal rivals compete each other into the ground.
pub const COMPETITIVE_MARKUP: f64 = 0.25;

/// Months a business lets an open proposal stand before withdrawing it.
pub const PROPOSAL_LIFETIME_MONTHS: i64 = 3;
/// Missed service months a business asks for before breach when it counters for a
/// service level.
pub const DEFAULT_STRIKES_TO_BREACH: u32 = 3;

/// Share of a business's fixed costs that are wages and so scale with staffing.
pub const FIXED_WAGE_SHARE: f64 = 0.5;
/// Share of profit a prospect offers a railway that finances it, in the ask it posts.
pub const ASK_PROFIT_SHARE: f64 = 0.2;
/// A shipper's store this full, as a share of what it holds, is full: it could make no
/// more, so it is not charged for traffic it had no room to offer. Judgement.
pub const STORE_FULL_SHARE: f64 = 0.95;
/// Length of the deal a prospect asks for.
pub const ASK_MONTHS: u32 = 60;
/// Share of its expected volume a prospect guarantees in the ask it posts.
pub const ASK_GUARANTEE_SHARE: f64 = 0.6;
