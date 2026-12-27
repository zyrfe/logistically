//! Every tunable number in the towns subsystem, in one place.
//!
//! Distances are metres, money is in dollars of the 1870s (converted to [`Money`] where
//! used), rates are per month unless named otherwise. Historical notes say where a
//! figure comes from when it comes from anywhere.
//!
//! [`Money`]: logistically_core::Money

// ---------------------------------------------------------------------------------
// Time
// ---------------------------------------------------------------------------------

/// The internal step. Towns change slowly; a month is fine-grained enough for growth,
/// labour and sales, and cheap enough for hundreds of towns.
pub const STEP_DAYS: i64 = 30;

// ---------------------------------------------------------------------------------
// Platting (all in metres)
// ---------------------------------------------------------------------------------

/// Half the width of the railway right-of-way. Land grants commonly gave 100 ft each
/// side of the centreline (about 30 m); the strip is the railway's own land.
pub const ROW_HALF_WIDTH: f64 = 30.0;
/// Clear space each side of the track centreline before trackside lots begin.
pub const TRACK_CLEARANCE: f64 = 9.0;
/// Street width. 80 ft (24 m) was the common platted width; main streets were often
/// 100 ft, which we do not distinguish.
pub const STREET_WIDTH: f64 = 24.0;
/// Alley through the middle of each block (16-20 ft).
pub const ALLEY_WIDTH: f64 = 6.0;
/// Side of a square block between streets (about 300 ft).
pub const BLOCK_SIDE: f64 = 90.0;
/// Frontage of an ordinary town lot: the classic 25 ft lot.
pub const LOT_FRONTAGE: f64 = 7.5;
/// Frontage of a trackside lot on the right-of-way, sized for a warehouse or elevator.
pub const TRACKSIDE_LOT_FRONTAGE: f64 = 20.0;
/// Half the length along the track of the station grounds (depot, platform, freight
/// house), kept by the railway.
pub const STATION_GROUNDS_HALF_LENGTH: f64 = 60.0;
/// Blocks counted outward from the station that a new townsite is platted with.
pub const INITIAL_RINGS: u32 = 1;
/// A townsite is never platted beyond this many rings of blocks; buildings stay small
/// and towns stay compact.
pub const MAX_RINGS: u32 = 8;
/// In the orthogonal plan the town starts on one side of the track; the far side is
/// platted from this ring on ("across the tracks").
pub const ORTHOGONAL_FAR_SIDE_RING: u32 = 2;
/// Lots steeper than this (rise over run) are not platted. 15% is about 8.5 degrees,
/// the limit for a house on a plain footing.
pub const MAX_LOT_SLOPE: f64 = 0.15;
/// Span over which the slope at a lot's centre is measured.
pub const SLOPE_SAMPLE_SPAN: f64 = 4.0;
/// Number of lots reserved for church, school and hall in the first ring.
pub const CIVIC_LOTS: usize = 4;
/// A new addition is platted when fewer vacant residential lots than this remain...
pub const ADDITION_MIN_VACANT_LOTS: usize = 8;
/// ...or when the vacant share of residential lots falls below this.
pub const ADDITION_MIN_VACANT_SHARE: f64 = 0.10;
/// Company-town lots: frontage and depth of a company house lot.
pub const COMPANY_LOT_FRONTAGE: f64 = 12.0;
pub const COMPANY_LOT_DEPTH: f64 = 30.0;
/// Camp tent or bunk-car lots.
pub const CAMP_LOT_FRONTAGE: f64 = 10.0;
pub const CAMP_LOT_DEPTH: f64 = 15.0;

// ---------------------------------------------------------------------------------
// Land and its value (dollars)
// ---------------------------------------------------------------------------------

/// Unimproved prairie, per square metre: about $5 an acre.
pub const RAW_LAND_PER_M2: f64 = 5.0 / 4047.0;
/// Town land per square metre for a town of [`REFERENCE_POPULATION`] at normal demand,
/// before location premiums. Puts an ordinary residential lot near $80.
pub const TOWN_BASE_PER_M2: f64 = 0.25;
pub const REFERENCE_POPULATION: f64 = 500.0;
/// Size factor limits: a hamlet's land is still worth something; a big town's is not
/// unbounded.
pub const SIZE_FACTOR_MIN: f64 = 0.15;
pub const SIZE_FACTOR_MAX: f64 = 6.0;
/// Demand factor limits (occupancy of lots plus people wanting to come).
pub const DEMAND_FACTOR_MIN: f64 = 0.3;
pub const DEMAND_FACTOR_MAX: f64 = 2.5;
/// Premium for a lot right at the station, falling off with walking distance.
pub const STATION_PREMIUM_MAX: f64 = 2.0;
pub const STATION_PREMIUM_DECAY_M: f64 = 250.0;
/// Premium for frontage on the main street (commercial frontage).
pub const MAIN_STREET_PREMIUM: f64 = 1.5;
/// Premium for an industrial lot with a rail siding.
pub const SIDING_PREMIUM: f64 = 1.2;
/// Discount for a lot right on the track (noise, cinders), fading to nothing at
/// [`TRACK_NUISANCE_RADIUS`]. Industrial lots do not mind.
pub const TRACK_NUISANCE: f64 = 0.3;
pub const TRACK_NUISANCE_RADIUS: f64 = 80.0;
/// Industrial plots feel this share of nuisance.
pub const INDUSTRIAL_NUISANCE_SHARE: f64 = 0.25;
/// Nuisance can take away at most this share of town value.
pub const NUISANCE_FLOOR: f64 = -0.9;
/// Discount at the steepest platted slope, scaled linearly from flat.
pub const SLOPE_DISCOUNT_AT_MAX: f64 = 0.4;
/// What a building adds to assessed value.
pub const HOUSE_VALUE: f64 = 600.0;
pub const SHOP_VALUE: f64 = 1200.0;
pub const CIVIC_VALUE: f64 = 1500.0;
pub const WORKS_VALUE: f64 = 2500.0;
pub const DEPOT_VALUE: f64 = 3000.0;
pub const BUNKHOUSE_VALUE: f64 = 300.0;

// ---------------------------------------------------------------------------------
// Ownership and sales (dollars)
// ---------------------------------------------------------------------------------

/// Government price for public land: the $1.25 an acre minimum of the land acts.
pub const PUBLIC_LAND_PER_HA: f64 = 1.25 * 2.471;
/// What a railway asks another party for grant land, per hectare.
pub const GRANT_LAND_PER_HA: f64 = 5.0 * 2.471;
/// Buying out a settler's claim for a townsite, per hectare: well above farm value.
pub const PRIVATE_CLAIM_PER_HA: f64 = 20.0 * 2.471;
/// The townsite company's posted price as a multiple of assessed land value.
pub const PRICE_LIST_MARKUP: f64 = 1.15;
/// Smallest step by which an auction bid beats the one before.
pub const AUCTION_INCREMENT: f64 = 5.0;
/// Opening-day auctions: lots offered per ten interested people.
pub const AUCTION_LOTS_PER_TEN_PEOPLE: f64 = 1.0;
/// Bidders per lot offered at an auction, and the spread of what they will pay
/// around assessed value.
pub const AUCTION_BIDDERS_PER_LOT: usize = 3;
pub const AUCTION_BID_SPREAD: f64 = 0.35;
/// Settlers will pay at most this many months of wages for a lot.
pub const LOT_AFFORD_MONTHS: f64 = 6.0;

// ---------------------------------------------------------------------------------
// Population
// ---------------------------------------------------------------------------------

/// People per family household.
pub const HOUSEHOLD_SIZE: f64 = 4.5;
/// Workers per family household.
pub const WORKERS_PER_HOUSEHOLD: f64 = 1.3;
/// Skilled share of a new town's workers, and of arrivals with no particular trade.
pub const DEFAULT_SKILLED_SHARE: f64 = 0.2;
/// Births over deaths, per year, in a settled town.
pub const NATURAL_INCREASE_PER_YEAR: f64 = 0.012;
/// Unemployment a town tolerates without people leaving.
pub const FRICTIONAL_UNEMPLOYMENT: f64 = 0.06;
/// Share of the excess unemployed households who leave by road each month, whether or
/// not a train will take them.
pub const ROAD_DEPARTURE_RATE: f64 = 0.08;
/// Goods availability below which people start to leave, and how fast.
pub const GOODS_SHORTAGE_LINE: f64 = 0.3;
pub const GOODS_SHORTAGE_DEPARTURE: f64 = 0.1;
/// Goods availability when no one reports any: local farms and wagon freight.
pub const DEFAULT_GOODS: f64 = 0.5;
/// Monthly inflow of hopeful households into a well-served town, per household.
pub const SPECULATIVE_INFLOW: f64 = 0.005;
/// A town smaller than this with no buildings left is abandoned.
pub const GHOST_TOWN_HOUSEHOLDS: f64 = 0.5;

// ---------------------------------------------------------------------------------
// Building
// ---------------------------------------------------------------------------------

/// Houses a town can raise in a month: a base plus a share of households (carpenters
/// and lumber are limited).
pub const BUILDS_PER_MONTH_BASE: f64 = 2.0;
pub const BUILDS_PER_MONTH_PER_HOUSEHOLD: f64 = 0.05;
/// Households per shop, when goods are available.
pub const HOUSEHOLDS_PER_SHOP: f64 = 12.0;
/// Households at which the first church, school and hall are built.
pub const CIVIC_THRESHOLDS: [f64; 3] = [25.0, 50.0, 150.0];
/// Months a house stands empty before it is abandoned and pulled down.
pub const ABANDON_MONTHS: u32 = 18;
/// In a town that has stood for years, one residential lot in so many was passed over
/// while those about it were built on.
pub const STANDING_GAP_ONE_IN: u32 = 9;
/// Workers per camp bunkhouse.
pub const BUNKHOUSE_WORKERS: u32 = 40;

// ---------------------------------------------------------------------------------
// Labour (wages in dollars per month)
// ---------------------------------------------------------------------------------

/// The least a worker of each class will take: what farming or the next town offers.
pub const RESERVATION_WAGE_UNSKILLED: f64 = 25.0;
pub const RESERVATION_WAGE_SKILLED: f64 = 45.0;
/// Walking distance from a town's station to a job, about forty minutes on foot.
pub const WALK_RADIUS_M: f64 = 3000.0;
/// Longest daily one-way commute anyone will make.
pub const MAX_COMMUTE_MINUTES: f64 = 75.0;
/// Commuting eats into the wage: at this many minutes each way the wage is worth
/// nothing.
pub const COMMUTE_ZERO_WAGE_MINUTES: f64 = 240.0;
/// Local service jobs (shops, trades, carting) per household, at full goods supply.
pub const SERVICE_JOBS_PER_HOUSEHOLD: f64 = 0.35;
/// Wage of a local service job.
pub const SERVICE_WAGE: f64 = 35.0;

// ---------------------------------------------------------------------------------
// Company towns and camps (dollars)
// ---------------------------------------------------------------------------------

/// Cost of a company house, a company store, and a camp bunkhouse.
pub const COMPANY_HOUSE_COST: f64 = 450.0;
pub const COMPANY_STORE_COST: f64 = 2000.0;
pub const BUNKHOUSE_COST: f64 = 400.0;
/// Cost of moving a camp, per bunkhouse.
pub const CAMP_MOVE_COST_PER_BUNKHOUSE: f64 = 60.0;
/// What a household spends a month at the store.
pub const HOUSEHOLD_SPENDING: f64 = 25.0;
/// Goods availability a company store guarantees, whatever the line delivers.
pub const COMPANY_STORE_GOODS: f64 = 0.7;
/// Turnover: share of company-housed workers leaving each month, at no unrest, and the
/// extra at full unrest. Remote company towns historically lost a third or more of
/// their men a year.
pub const TURNOVER_BASE: f64 = 0.03;
pub const TURNOVER_AT_FULL_UNREST: f64 = 0.15;
/// Share of the wage taken by rent and store overcharge that workers accept as fair.
pub const FAIR_BURDEN: f64 = 0.2;
/// How strongly an unfair burden, a wage below the reservation wage, and a goods
/// shortage each push unrest (0..1).
pub const UNREST_PER_EXCESS_BURDEN: f64 = 2.0;
pub const UNREST_PER_WAGE_SHORTFALL: f64 = 1.5;
pub const UNREST_PER_GOODS_SHORTFALL: f64 = 1.0;
/// Unrest moves this share of the way to its target each month.
pub const UNREST_RESPONSE: f64 = 0.3;
/// Above this, the company's workers strike for the month.
pub const STRIKE_THRESHOLD: f64 = 0.7;
/// Camp followers (saloon keepers, merchants, freighters) per camp worker. "Hell on
/// Wheels" towns of the Union Pacific had several hundred for a few thousand graders.
pub const CAMP_FOLLOWERS_PER_WORKER: f64 = 0.3;
/// A camp that stayed at least this many months beside a station leaves a town
/// behind when it moves: North Platte and Cheyenne were winter camps.
pub const CAMP_SETTLE_MONTHS: f64 = 4.0;
/// Share of camp followers who stay when the camp moves on, and their household size.
pub const CAMP_FOLLOWERS_WHO_STAY: f64 = 0.5;
pub const CAMP_FOLLOWER_HOUSEHOLD_SIZE: f64 = 2.0;
/// Skilled workers out of work take unskilled jobs if the wage is at least this share
/// of their own reservation wage.
pub const SKILLED_DOWNGRADE_SHARE: f64 = 0.7;
/// Households a month drawn to a newly served town by the railway alone, before it
/// has any people of its own (pioneers, storekeepers, the station agent's family),
/// at full service and goods.
pub const SPECULATIVE_BASE_HOUSEHOLDS: f64 = 1.5;
/// Unemployment above which no one comes on speculation.
pub const SPECULATIVE_MAX_UNEMPLOYMENT: f64 = 0.1;
/// People at an opening-day lot auction who are not (yet) residents: buyers brought
/// in by excursion train, as the townsite companies did.
pub const OPENING_AUCTION_CROWD: f64 = 40.0;
/// A town that once had this many households and has lost every house is a ghost town.
pub const GHOST_TOWN_PEAK_HOUSEHOLDS: f64 = 5.0;
/// Share of company households working in the company store.
pub const STORE_JOBS_PER_HOUSEHOLD: f64 = 0.05;
/// After a strike, unrest falls to this share of what it was.
pub const UNREST_AFTER_STRIKE: f64 = 0.5;
/// Camp followers move toward their target number by this share each month (they
/// follow by wagon road; see the crate notes).
pub const FOLLOWER_RESPONSE: f64 = 0.5;
