//! Every tunable number the simulation adds to its subsystems, in one place. The
//! subsystems keep their own (land, rail, industry, handling, economy and towns each
//! have a rules or tuning module); what is here is how they are wired together and how
//! a new map is laid out. First guesses for about 1870; expect them to move.
use serde::{Deserialize, Serialize};
use logistically_core::{Handling, HandlingSet, Money};
use logistically_handling::{EquipmentKind, StoreKind};
use logistically_land::Biome;
use logistically_rail::{BrakeKind, Brakes, HoldSpec, Traction, VehicleKind};

/// What a commodity fetches in a town's market and what it costs to make, freight
/// aside. Goods not listed are not traded by any business the map generates.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Price {
    pub key: &'static str,
    /// Dollars a unit at the market.
    pub market: f64,
    /// Dollars a unit to make, wages aside (they are in the business's monthly costs).
    pub make: f64,
    /// Dollars a unit is worth to a works that uses it.
    pub worth_as_input: f64,
    /// Units a month the dealers of a town sell to the country round it, however small
    /// the town. Judgement: a market takes what about one works of 1870 makes.
    pub country_a_month: f64,
    /// Units a month each household of the town buys.
    pub household_a_month: f64,
}

/// A kind of business the map can hold as a prospect: the works it would build and the
/// recipe it would run.
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub struct ProspectKind {
    /// Works kind key in the industry data.
    pub works: &'static str,
    /// The recipe it runs, which decides what it ships and receives.
    pub recipe: &'static str,
    /// Name given to the business, after the place.
    pub suffix: &'static str,
    /// Share of the capital its promoters put up themselves; below one it looks for a
    /// railway to finance the rest.
    pub promoters_share: f64,
    /// The model the game draws its works with, by key in the asset manifest.
    pub model: &'static str,
}

#[derive(Clone, Debug)]
pub struct Rules {
    // ---- The map -------------------------------------------------------------------
    /// Households in the home town at the start.
    pub home_households: f64,
    /// Towns besides home.
    pub other_towns: usize,
    /// Households in each of them at the start, drawn from this range.
    pub town_households: (f64, f64),
    /// How far other towns lie from home, in metres.
    pub town_distance: (f64, f64),
    /// No two towns closer than this, in metres.
    pub town_spacing: f64,
    /// The first prospect lies along the line ahead of the starting track, this far
    /// from home, in metres: the line the player is most likely to build first.
    pub first_prospect_distance: (f64, f64),
    /// And this far to the side of the straight line, either way.
    pub first_prospect_aside: f64,
    /// The village that works it lies this far from it.
    pub village_distance: (f64, f64),
    pub village_households: f64,
    /// A second town lies off the other end of the starting track, this far from home.
    pub second_town_distance: (f64, f64),
    /// Remote deposits lie at least this far from any town, in metres.
    pub remote_distance: f64,
    /// And this far from home.
    pub remote_from_home: (f64, f64),
    /// Further prospects scattered over the land.
    pub scattered_prospects: usize,
    pub scattered_distance: (f64, f64),
    /// What the generated prospects are: the first along the line, the processing works
    /// at home, the remote works, then the scattered ones in turn.
    pub first_prospect: ProspectKind,
    pub home_prospect: ProspectKind,
    pub remote_prospect: ProspectKind,
    pub scattered_kinds: &'static [ProspectKind],
    /// The processing works at home lies this far from the home station, in metres.
    pub home_prospect_distance: (f64, f64),
    /// Footprint of a works, metres along and across.
    pub works_size: (f64, f64),
    /// Jobs on the farms and in the trades around a town, per household it starts with,
    /// paid the least anyone will take. They keep a town steady before the railway
    /// comes, and hands leave them for better-paid work.
    pub hinterland_jobs_per_household: f64,

    // ---- Businesses ----------------------------------------------------------------
    pub prices: &'static [Price],
    /// A month's wages a worker of each class is offered.
    pub wage_unskilled: f64,
    pub wage_skilled: f64,
    /// Share of a works' hands who are skilled.
    pub skilled_share: f64,
    /// Upkeep and overheads a month, as a share of what the works cost to build.
    pub upkeep_share: f64,
    /// Months of wages and upkeep a business raises as working capital on top of what
    /// its works cost, so it can pay its hands before its first goods are sold.
    pub working_capital_months: f64,
    /// Share of the workers in towns within reach a prospect counts on hiring, when it
    /// judges whether it could be staffed.
    pub hireable_share: f64,
    /// Days from a business being founded to its works starting up.
    pub works_build_days: i64,
    /// Average days in a month, for turning daily rates into monthly needs.
    pub days_per_month: f64,

    // ---- Terminals -----------------------------------------------------------------
    /// A terminal is placed on open track no further than this from where it is asked
    /// for, in metres.
    pub terminal_snap: f64,
    /// The stretch of track a terminal takes, and the least it can make do with.
    pub terminal_length: f64,
    pub terminal_min_length: f64,
    /// Wagons that can stand at a terminal's loading spot at once.
    pub terminal_positions: u16,
    /// Seconds a train stands at each call of its service at the least, whether or not
    /// there is anything to load: station work takes its time, and a train with nothing
    /// to carry does not shuttle back and forth without a pause.
    pub stop_dwell: f64,
    /// Hours a train that also carries people or mail waits for a full load of freight
    /// before it goes on with what it has. A train of freight alone waits as long as
    /// it takes.
    pub mixed_train_wait_hours: f64,

    // ---- Timetables and the train graph ---------------------------------------------
    /// The hours trains run when nobody says otherwise, as clock hours: a small railway
    /// of the time kept nobody up at night.
    pub trains_run_from: f64,
    pub trains_run_until: f64,
    /// Share added to the time a turn takes when departures are proposed, so that a
    /// timetable has something in hand for a slow day.
    pub timetable_slack: f64,
    /// Proposed departures fall on whole multiples of this many minutes.
    pub timetable_minutes: i64,
    /// The time a turn takes is the average of the last this many turns.
    pub turns_judged: usize,
    /// When the railway cannot reckon the time of a leg that has not been run (the line
    /// is shut), it is guessed from the speed allowed, with this share added for starting, stopping and climbing.
    pub running_allowance: f64,
    /// A turn that leaves within this many seconds of its booked time is on time.
    pub on_time_within: i64,
    /// How many of the last booked turns a train's timekeeping is judged on.
    pub punctuality_turns: usize,
    /// Departures still to come that a service's panel is given.
    pub departures_shown: usize,
    /// Days back the movements of trains and the turns they made are kept. The last few
    /// turns (`turns_judged`) are kept however old they are.
    pub graph_days: i64,
    /// A train no further than this from a line, in metres, is drawn on its train graph:
    /// wide enough for a loop beside it, too narrow for a branch going elsewhere.
    pub graph_aside: f64,
    /// What turning back on the way counts for, in metres, when finding the way along
    /// the track between two terminals.
    pub graph_reversal: f64,

    // ---- Track booked by time ---------------------------------------------------------
    /// Seconds a train's bookings of the line reach before it comes and after it has gone.
    /// Two trains are therefore never booked nearer together than twice this. Judgement:
    /// rule books of the time had an inferior train clear five minutes before a superior
    /// one was due.
    pub booking_margin: i64,
    /// Seconds after its time a train still has the track it has booked. After that it has
    /// lost its place, and goes when the bookings of others leave room. Judgement, after
    /// the five to ten minutes that rule books allowed for clocks that disagreed.
    pub booking_grace: i64,
    /// The longest a train is booked to wait at one place for others, in seconds.
    /// Judgement: longer than this and another time of day is better.
    pub crossing_wait_most: i64,
    /// Seconds that stopping in a loop and starting again add to a run, over and above the
    /// time it stands. Judgement, from the braking and starting of a train of the time at
    /// 40 km/h.
    pub loop_stop_costs: i64,
    /// Minutes either way a proposed departure may be moved to keep clear of other trains.
    /// Judgement.
    pub departure_moves_most: i64,
    /// Minutes a departure by which another proposal must be better, moved and waited, before
    /// a train that is clear of the others is told to change its times. Judgement.
    pub keeps_times_for: i64,
    /// Bookings are worked out again when a train's turns have come to run this many
    /// seconds behind them. Judgement: less than the grace, so that a train that is always a
    /// little slow does not lose its place every day.
    pub bookings_redrawn_after: i64,
    /// Seconds by which trains booked clear of each other may come to run into each other's
    /// margins before it is called a conflict. Judgement: half of what is kept between two
    /// trains, so that two minutes are still left.
    pub bookings_may_slip: i64,
    /// The time measured for a run counts for no more than this share above the railway's
    /// reckoning of it; the rest was spent waiting for other trains. Judgement: loads and
    /// weather make less difference than this.
    pub run_over_plan: f64,
    /// How far ahead, in seconds, a train without a booking looks for others' before it
    /// sets out. Judgement: longer than any leg and the stand after it.
    pub looks_ahead: i64,
    /// Hours a train waits for room between booked trains before the log says so.
    /// Judgement.
    pub told_kept_after: f64,

    // ---- The calendar and the weather ------------------------------------------------
    /// The day a new game begins: month and day of the month. The company's year runs from
    /// January, so its first yearly statement is of a whole year.
    pub opening_day: (u32, u32),
    /// Degrees north of the middle of the map.
    pub home_latitude: f64,
    /// Snow on the rails shallower than this makes no difference to a train, in metres.
    pub snow_slows_from: f64,
    /// Deeper than this no train can push through, and the line is shut, in metres.
    pub snow_shuts_from: f64,
    /// Wind drifts snow into cuttings: up to this many times as deep as in the open, in
    /// one with banks this high or higher on both sides, in metres. Lower banks count in
    /// proportion, and below `snow_drift_from` not at all. The banks are measured this
    /// far to each side of the track.
    pub snow_drift_most: f64,
    pub snow_drift_deep: f64,
    pub snow_drift_from: f64,
    pub snow_drift_aside: f64,
    /// The speed allowed through snow that has only begun to matter, and through as much
    /// as a train can push, in metres a second.
    pub snow_speed: f64,
    pub snow_crawl: f64,
    /// Men turned out to dig when the line is shut, and what each is paid an hour, in
    /// dollars.
    pub snow_shovellers: f64,
    pub snow_shoveller_wage: f64,
    /// Cubic metres of snow a man throws clear in an hour, and how wide a way is dug, in
    /// metres.
    pub snow_dug_per_man_hour: f64,
    pub snow_cut_width: f64,
    /// Metres of a drift that thaw in an hour for each degree above freezing. Recalled: some
    /// 5 mm of water a day for each degree, from snow a third as dense as water.
    pub drift_thaws: f64,
    /// Grip on a wet or frosty rail, and on an iced one, as a share of what it is dry.
    pub wet_adhesion: f64,
    pub ice_adhesion: f64,
    /// Hours a rail stays wet after rain; if it freezes in that time it is iced, for so
    /// many hours, or until a train has run over it or it thaws.
    pub rail_dries_hours: f64,
    pub rail_ice_hours: f64,
    /// At this temperature and below, in degrees Celsius, oil stiffens and rolling
    /// resistance is this many times the usual.
    pub hard_cold: f64,
    pub cold_resistance: f64,

    // ---- Tonnage ratings -----------------------------------------------------------
    /// The speed an engine must be able to keep up on the hardest grade with its rated
    /// load, in metres a second.
    pub rating_speed: f64,
    /// The grip and the rolling resistance engines are rated for, against a dry rail in
    /// summer: an ordinary winter's day, so that a train loaded to its rating gets there
    /// in any weather but ice.
    pub rating_adhesion: f64,
    pub rating_resistance: f64,
    /// No engine is rated at more than this many tonnes behind the tender, however level
    /// the line: the link-and-pin couplings and hand brakes of the time set a limit too.
    pub rating_most: f64,

    // ---- What a terminal costs and serves -------------------------------------------
    /// Station building, sidings and yard, in dollars, before stores and equipment.
    pub terminal_cost: f64,
    /// Sites within this distance of a terminal are served by it: a works' own store
    /// is the terminal's, and a town's market buys and sells there.
    pub serve_reach: f64,
    /// Footprint of a store a terminal builds for one commodity, in square metres.
    pub store_area: f64,
    /// Passenger platforms are smaller.
    pub platform_area: f64,
    /// A works' goods go between its own store and its terminal by horse and cart; the
    /// road is at least this long, in metres.
    pub cart_road_min: f64,

    // ---- The railway's own costs and staff ------------------------------------------
    /// Crews (driver, fireman, brakemen) for each train, a month, in dollars.
    pub crew_wages_per_train: f64,
    /// Upkeep of each vehicle a month, in dollars, whether it runs or not: inspection,
    /// paint, oiling.
    pub upkeep_per_vehicle: f64,
    /// Fuel and stores (coal or wood, water, oil, waste) for each kilometre a train
    /// runs, in dollars.
    pub fuel_per_train_km: f64,
    /// Running repairs for each kilometre run: a locomotive's, and each other
    /// vehicle's, in dollars.
    pub repairs_per_locomotive_km: f64,
    pub repairs_per_wagon_km: f64,
    /// Upkeep of each kilometre of open track a month: section gangs, ties and ballast
    /// replaced, in dollars.
    pub track_upkeep_per_km: f64,
    /// Men at the home depot, and more for each train.
    pub depot_staff: u32,
    pub depot_staff_per_train: u32,
    pub railway_wage: f64,
    /// Where bought vehicles are delivered: their head end stands this far along the
    /// starting track, facing forward, with the rest behind it.
    pub exchange_offset: f64,
    /// Where signals each way divide the exchange siding from the rest of the starting
    /// track, in metres from its first end, so wagons can be delivered while a train
    /// stands at home.
    pub exchange_signal: f64,

    // ---- Towns, people and mail -----------------------------------------------------
    /// Service a town's station gives it, 0 to 1, with goods trains calling, and more
    /// with passenger trains.
    pub freight_service: f64,
    pub passenger_service: f64,
    /// Journeys there and back a month each resident of a station town would make to a
    /// great city, on a journey costing `journey_usual`; a smaller place draws fewer.
    pub trips_per_person_month: f64,
    /// Fare for one journey, whatever its length, in dollars.
    pub fare: f64,
    /// Share of a platform or mail room kept clear of people and bags waiting to leave,
    /// so that however many are waiting, those arriving can still be set down.
    pub platform_kept_clear: f64,
    /// What a traveller and their baggage weigh, in tonnes, and the room they take in
    /// cubic metres; and the room a tonne of mail takes.
    pub passenger_tonnes: f64,
    pub passenger_cubic_metres: f64,
    pub mail_cubic_metres_per_tonne: f64,
    /// Tonnes of mail a month each resident of a station town sends.
    pub mail_per_person_month: f64,
    /// The post office pays this much a month for a mail contract between two towns,
    /// for at least this many tonnes carried.
    pub mail_subsidy: f64,
    pub mail_minimum: f64,
    pub mail_months: u32,
    /// Share of migration demand a month that makes its own way by road, where no
    /// passenger train serves it, and the furthest anyone goes that way, in metres.
    pub road_share: f64,
    pub road_reach: f64,
    /// Average speed of a passenger train door to door, metres a second, and the
    /// minutes lost at each end, for working out commutes.
    pub commute_speed: f64,
    pub commute_overhead: f64,

    // ---- What travellers and the post office go by ----------------------------------
    /// The hours of the day people will set out and arrive in, as clock hours. Trains at
    /// other hours bring nobody. Judgement.
    pub travel_from: f64,
    pub travel_until: f64,
    /// Hours it costs to get to one station and from the other. Judgement.
    pub station_hours: f64,
    /// Dollars an hour of a traveller's day is worth to them: what a labourer earns.
    pub hour_worth: f64,
    /// What an hour of the gap between trains counts for, against an hour on the train:
    /// with a timetable, when one can stay at home till the train is due, and without.
    pub booked_gap_weighs: f64,
    pub unbooked_gap_weighs: f64,
    /// What an hour spent waiting for a late train counts for.
    pub waiting_weighs: f64,
    /// Hours a night away counts for, when there is no train back; and the hours one must
    /// have in the other town for the journey to be worth making. Judgement.
    pub night_away_hours: f64,
    pub errand_hours: f64,
    /// Journeys fall as the hours they cost rise, by this power.
    pub journey_elasticity: f64,
    /// The hours a journey costs at which people travel as often as
    /// `trips_per_person_month` has it, and the most times oftener they ever will.
    pub journey_usual: f64,
    pub trips_most: f64,
    /// People of a town with this many people in it who draw half the visitors a great
    /// city would. Judgement.
    pub town_draws_half: f64,
    /// Days a week the post office wants the mail to go.
    pub mail_days_a_week: f64,
    /// Share of the letters that go by stage when the trains never keep the mail.
    pub mail_by_stage: f64,
    /// Calls a week that make a station as good as any for goods. Judgement.
    pub calls_a_week_enough: f64,
    /// Days of calls and of goods standing that service is judged on.
    pub service_days: u32,

    // ---- Markets ----------------------------------------------------------------------
    /// Months of their sales the dealers' yards hold. Full, they buy no more. Judgement.
    pub yard_months: f64,
    /// How full the yards are when dealers begin to pay less, and the share of the price
    /// they give when the yards are all but full. Judgement.
    pub glut_from: f64,
    pub glut_price: f64,
    /// A store this full has no room.
    pub store_full: f64,

    // ---- What owners of works do about their service ---------------------------------
    /// All judgement. Months of its record a works keeps, and how many of the last its
    /// owners go by when they think of changing its plant.
    pub record_months: usize,
    pub plant_months: usize,
    /// A cause of lost time is named as what limits a works when it cost this share.
    pub limit_shown_from: f64,
    /// They enlarge a works that ran at this share of its plant or better, whose store
    /// was full no more than this share of the time, and whose customers would take at
    /// least this share of what more it would make.
    pub plant_ran: f64,
    pub plant_store_full: f64,
    pub plant_sold: f64,
    /// Plant is added or taken out by this much of a works as first built, up to so many
    /// times that and down to so little.
    pub plant_step: f64,
    pub plant_most: f64,
    pub plant_least: f64,
    /// They cut back a works that lost this share of its time for want of trains.
    pub plant_idle: f64,
    /// Months of costs they keep in hand, and days new plant takes to put in.
    pub plant_reserve_months: f64,
    pub plant_build_days: i64,
    /// Short time: how full its dealers' yards are when a works goes on it, and when it
    /// comes off; how much is cut or restored each month, and the least it works.
    pub short_time_from: f64,
    pub full_time_from: f64,
    pub short_time_step: f64,
    pub short_time_least: f64,

    // ---- Company towns --------------------------------------------------------------
    /// Rent a month for a company house, in dollars.
    pub company_rent: f64,

    // ---- Capital, credit and failure ---------------------------------------------------
    /// What the company's shareholders have paid in at the start, in dollars.
    pub starting_capital: f64,
    /// The gangs of forty the company has of its own when the game begins: the owner's
    /// choice. More can be hired.
    pub starting_gangs: u32,

    /// Ground kept clear of trees and boulders round a works' yard or a depot, in metres
    /// on every side; and round a town plot, in front of it and behind (which clears the
    /// street and the back lane) and to each side. Judgements.
    pub yard_margin: f64,
    pub plot_margin: (f64, f64),
    /// The bank lends on mortgage of the line: up to this share of what the company
    /// has spent on track, terminals, rolling stock and housing, less what it already
    /// owes the bank.
    pub loan_to_value: f64,
    /// Once this many months have passed from the start, the bank also lends on what
    /// the line earns: all the company owes the bank may be no more than this many
    /// times its operating profit (before interest) over the last twelve months.
    pub loan_grace_months: u32,
    pub loan_earnings_multiple: f64,
    /// Yearly interest on a bank loan, and the months over which it is repaid in
    /// equal instalments.
    pub loan_rate: f64,
    pub loan_months: u32,
    /// The smallest loan the bank will write, in dollars.
    pub smallest_loan: f64,
    /// Month ends a company may close overdrawn in a row before its creditors put it
    /// into receivership.
    pub months_overdrawn_to_receivership: u32,

    // ---- Aid from towns ---------------------------------------------------------------
    /// What a town and its county give outright for a line that reaches them in time,
    /// in dollars: a fixed part and so much for each household.
    pub aid_gift_base: f64,
    pub aid_gift_per_household: f64,
    /// Towns of at least this many households also subscribe for the company's bonds:
    /// so much face value for each household, at this coupon, for this many years.
    pub aid_bonds_from_households: f64,
    pub aid_bonds_per_household: f64,
    pub aid_bond_coupon: f64,
    pub aid_bond_years: u32,
    /// The townsite proprietors deed this share of their unsold lots to the railway that
    /// brings the depot, but no more than this many.
    pub aid_lot_share: f64,
    pub aid_lots_most: u32,
    /// Neither the gift nor the bonds are more than this share of what the line to the town
    /// would cost to build: the estimate of a line planned to it, and beside that, or if
    /// there is none, so many dollars for each kilometre from the nearest open track. The
    /// owner has not settled this, nor how much money there is in the game. The figure for a
    /// kilometre is what the estimate comes to for the 6 km first lines of three countries.
    pub aid_gift_cost_share: f64,
    pub aid_bonds_cost_share: f64,
    pub aid_line_cost_per_km: f64,
    /// Months from the start a town gives the railway to arrive: a base, and more for
    /// each kilometre it lies from home.
    pub aid_deadline_months: f64,
    pub aid_deadline_months_per_km: f64,

    // ---- Land ---------------------------------------------------------------------------
    /// A lot the company sells at once goes at auction to local bidders, with the
    /// reserve at this share of its assessed value.
    pub land_sale_reserve: f64,

    // ---- Rolling stock ---------------------------------------------------------------
    pub stock: Vec<StockKind>,
    /// The train the company starts with, head first.
    pub first_train: &'static [&'static str],
    /// The country at large, and what is asked of it.
    pub country: CountryRules,
    /// What hazards do to the open line, and putting it right.
    pub strikes: StrikeRules,
    /// Renewing what wears out.
    pub upkeep: UpkeepRules,
    /// Water for towns, works and engines in a country.
    pub water: WaterRules,
}

/// How the open line is looked over for hazards, and what putting a strike right takes.
/// How often things strike and what they do is in `logistically_region`. All judgement.
#[derive(Clone, PartialEq, Debug)]
pub struct StrikeRules {
    /// Metres along the line of a section it is assessed by, and between looks at the
    /// ground beside it within one.
    pub section: f64,
    pub look: f64,
    /// Hazards of one kind nearer each other than this, in metres, are one in the record
    /// when the line is assessed again.
    pub same_place: f64,
    /// Section men in the party whose round-the-clock work the quoted hours are, and
    /// kilometres of line for each party after the first. They have the snow shovellers'
    /// wage.
    pub party_men: f64,
    pub party_every_km: f64,
    /// How many times faster than one party a place can be worked, however many come.
    pub most_pace: f64,
    /// Share of the price of new track that putting struck track right costs in materials.
    pub track_share: f64,
    /// Metres of bridge rebuilt at the least; metres from a strike to look for the crossing;
    /// and the span and height in metres of a culvert, or height of a bridge, taken to have
    /// been lost where the land has none.
    pub least_bridge: f64,
    pub crossing_within: f64,
    pub plain_culvert: f64,
    pub plain_height: f32,
    /// The share of strikes a protection must stop to be recommended before a stronger one
    /// that costs more, and to be offered at all.
    pub enough: f64,
    pub worth: f64,
    /// Hours a day a party works at a protection beside the open line.
    pub guard_hours: f64,
}

impl Default for StrikeRules {
    fn default() -> Self {
        Self {
            section: 50.0,
            look: 5.0,
            same_place: 250.0,
            party_men: 40.0,
            party_every_km: 20.0,
            most_pace: 2.0,
            track_share: 0.5,
            least_bridge: 10.0,
            crossing_within: 60.0,
            plain_culvert: 3.0,
            plain_height: 4.0,
            enough: 0.6,
            worth: 0.15,
            guard_hours: 10.0,
        }
    }
}

/// How structures are renewed. What each costs and how long it lasts is in
/// `logistically_land`. All judgement.
#[derive(Clone, PartialEq, Debug)]
pub struct UpkeepRules {
    /// Years before a structure is due that the company is told.
    pub warned_before: f64,
    /// Metres a second allowed over one that is overdue, and for how much more of its life
    /// it is still let stand.
    pub worn_speed: f64,
    pub spent_after: f64,
    /// Days the line is shut to renew each kind, and metres done in each day more: the new
    /// work is framed beside the line and put in between trains as far as it can be.
    pub timber_bridge_days: (f64, f64),
    pub other_bridge_days: (f64, f64),
    pub tunnel_days: (f64, f64),
    pub shed_days: (f64, f64),
    pub wall_days: (f64, f64),
    pub culvert_days: f64,
}

impl Default for UpkeepRules {
    fn default() -> Self {
        Self {
            warned_before: 0.5,
            worn_speed: 4.5,
            spent_after: 0.25,
            timber_bridge_days: (1.0, 20.0),
            other_bridge_days: (3.0, 15.0),
            tunnel_days: (2.0, 25.0),
            shed_days: (1.0, 100.0),
            wall_days: (1.0, 20.0),
            culvert_days: 2.0,
        }
    }
}

/// What one recipe of the industry data does with water.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct WorksWater {
    pub recipe: &'static str,
    /// Litres for one run of it.
    pub litres: f64,
    /// Share of that which runs back to the river, from 0 to 1.
    pub returned: f32,
}

const fn uses(recipe: &'static str, litres: f64, returned: f32) -> WorksWater {
    WorksWater { recipe, litres, returned }
}

/// The recipes that need water to make things. One not listed needs only what its hands and
/// teams drink: diggings, camps, farms' crops, smithies and workshops. All are judgement but
/// timber, paper and ore, which are the figures of [`logistically_region::supply::Needs`].
/// Of these the map puts out only the sawmill now, beside the logging camp and the quarry,
/// which are not listed.
const WORKS_WATER: &[WorksWater] = &[
    // Boiler feed: nothing comes back.
    uses("saw_lumber", 400.0, 0.0),
    uses("saw_sleepers", 40.0, 0.0),
    uses("make_plywood", 2_000.0, 0.5),
    uses("mill_flour", 800.0, 0.0),
    uses("crush_rock", 100.0, 0.0),
    uses("spin_and_weave_cotton", 28_000.0, 0.0),
    // Pulp and paper together come to the 200,000 l a tonne of `Needs::paper`.
    uses("grind_pulp", 50_000.0, 0.9),
    uses("cook_sulphite_pulp", 100_000.0, 0.9),
    uses("cook_kraft_pulp", 100_000.0, 0.9),
    uses("make_paper", 100_000.0, 0.9),
    // Ore washed and dressed: `Needs::ore` for each tonne that goes in.
    uses("dress_copper_ore", 40_000.0, 0.9),
    uses("float_copper_ore", 60_000.0, 0.9),
    uses("mine_tin_ore", 10_000.0, 0.9),
    uses("mine_phosphate", 10_000.0, 0.9),
    uses("pelletise_taconite", 10_000.0, 0.9),
    // Cooling and quenching.
    uses("smelt_pig_iron_hot_blast", 20_000.0, 0.9),
    uses("smelt_pig_iron", 20_000.0, 0.9),
    uses("smelt_pig_iron_pellets", 20_000.0, 0.9),
    uses("puddle_and_roll_rails", 10_000.0, 0.8),
    uses("puddle_and_roll_bar", 10_000.0, 0.8),
    uses("puddle_and_roll_plate", 10_000.0, 0.8),
    uses("bessemer_steel", 10_000.0, 0.8),
    uses("open_hearth_steel", 10_000.0, 0.8),
    uses("coke_beehive", 2_000.0, 0.2),
    uses("coke_byproduct", 4_000.0, 0.5),
    uses("carbonise_gas_coal", 1_000.0, 0.2),
    uses("smelt_copper", 10_000.0, 0.8),
    uses("smelt_copper_electrolytic", 10_000.0, 0.8),
    uses("smelt_tin", 5_000.0, 0.8),
    uses("distil_kerosene", 5_000.0, 0.8),
    // Washing, steeping and process water.
    uses("work_nitrate", 3_000.0, 0.0),
    uses("leblanc_soda", 10_000.0, 0.8),
    uses("solvay_soda", 50_000.0, 0.8),
    uses("make_woollen_cloth", 100_000.0, 0.8),
    uses("tan_hides", 50_000.0, 0.8),
    uses("make_beet_sugar", 15_000.0, 0.5),
    uses("make_butter_and_cheese", 3_000.0, 0.8),
    uses("salt_beef", 2_000.0, 0.5),
    uses("can_beef", 5_000.0, 0.5),
    uses("make_ice", 1_500.0, 0.2),
    uses("burn_bricks_in_clamps", 400.0, 0.0),
    uses("raise_cattle", 40_000.0, 0.0),
];

/// Who draws water in a country and how much, and what a railway's tanks cost. How sources
/// share it out is `logistically_region::supply::Rules`, kept here to be changed with the
/// rest. All judgement unless marked.
#[derive(Clone, PartialEq, Debug)]
pub struct WaterRules {
    pub supply: logistically_region::supply::Rules,
    pub needs: logistically_region::supply::Needs,
    /// Metres that people go for water they carry, that a town with mains brings it, and
    /// that a works and a railway lay pipe for it.
    pub town_reach: f64,
    pub mains_reach: f64,
    pub works_reach: f64,
    pub tank_reach: f64,
    /// Cubic metres a day that the one well of a works or a tank brings. A town's people have
    /// their own.
    pub well_a_day: f64,
    /// A town looks for a source with room for so many times its people, and looks again
    /// when its own has less.
    pub grows: f64,
    /// People at which a town builds waterworks, days that takes (each town its own time
    /// between the two), and people at which it has had them since before the game.
    pub mains_people: f64,
    pub mains_days: (i64, i64),
    pub mains_from_start: f64,
    /// Share of what mains bring that runs back to the river through the drains.
    pub mains_returned: f32,
    /// Litres a day for each hand of a works and the teams they drive.
    pub hand_a_day: f64,
    pub works: &'static [WorksWater],
    /// One who lacks no more than this share is not short.
    pub short_from: f64,
    /// Cubic metres in the tender of one engine. Recalled: 2,000 US gallons was usual for a
    /// 4-4-0 of the 1860s. Set to run 62 km with `Needs::light_engine`.
    pub tender: f64,
    /// More of the way to the next water than there is that an engine must have water for.
    pub kept: f64,
    /// Cubic metres a railway's tank holds, about 13,000 US gallons, and the least and most
    /// it is filled by in a day; and how much faster it is filled than engines emptied it
    /// the month before.
    pub tank: f64,
    pub tank_least: f64,
    pub tank_most: f64,
    pub tank_spare: f64,
    /// Dollars a month to keep a pump and for each kilometre of pipe, and for each kilowatt
    /// hour of pumping: some 10 kg of coal in a small engine.
    pub pump_month: f64,
    pub pipe_km_month: f64,
    pub pump_kwh: f64,
    /// Hours a crew that ran dry takes to carry water from a stream, and cubic metres they
    /// bring.
    pub bail_hours: f64,
    pub bailed: f64,
    /// Hours a train waits for a tank to fill before the player is told.
    pub told_after: f64,
}

impl Default for WaterRules {
    fn default() -> Self {
        Self {
            supply: Default::default(),
            needs: Default::default(),
            town_reach: 3_000.0,
            mains_reach: 15_000.0,
            works_reach: 2_000.0,
            tank_reach: 5_000.0,
            well_a_day: 20.0,
            grows: 1.1,
            mains_people: 5_000.0,
            mains_days: (400, 1_200),
            mains_from_start: 20_000.0,
            mains_returned: 0.6,
            hand_a_day: 25.0,
            works: WORKS_WATER,
            short_from: 0.05,
            tender: 7.5,
            kept: 0.1,
            tank: 50.0,
            tank_least: 10.0,
            tank_most: 200.0,
            tank_spare: 1.25,
            pump_month: 10.0,
            pipe_km_month: 8.0,
            pump_kwh: 0.06,
            bail_hours: 12.0,
            bailed: 2.0,
            told_after: 6.0,
        }
    }
}

/// How the country at large is founded and asked about. Its rivers, towns, provinces,
/// holdings, roads and hazards have rules of their own in `logistically_region`; these are
/// what the simulation adds. All are judgement unless marked.
#[derive(Clone, PartialEq, Debug)]
pub struct CountryRules {
    /// Metres across a cell of the holdings' coarse field, and between the points roads are
    /// found over, for a preview.
    pub preview_holdings_cell: f64,
    pub preview_roads_cell: f64,
    /// Ids of the country's settlements begin here, clear of any town the simulation founds.
    pub first_settlement: u32,
    /// Metres to where one of the simulation's own towns no longer makes the country seem
    /// better to live in.
    pub home_radius: f64,
    /// How strongly a terminal draws settlers, 0 to 1, and metres to where that is gone.
    pub station_pull: f64,
    pub station_radius: f64,
    /// Metres across the strip a railway wants, if nothing else is said. Recalled: 100 feet
    /// was usual.
    pub right_of_way: f64,
    /// Metres along a side of the largest rectangle whose lots are given one by one.
    pub nearest_map: f64,
    /// Metres that a river or a border on the map of the whole country may be drawn from
    /// where it lies, to be drawn with fewer points.
    pub map_line_off: f64,
    /// Metres across the squares by which the public land beside a line is measured.
    pub grant_look: f64,
    /// Squares of 8 km whose slopes are kept once read for hazards.
    pub hazard_squares: usize,

    // ---- Land and law ----------------------------------------------------------------
    /// Metres along the pieces a line is cut into to see whose land each is on; the square
    /// metres of one on a holding that are let pass as a slip of the chain; and how far aside
    /// of the ground dealt for a line may run and still be on it.
    pub leg: f64,
    pub sliver: f64,
    pub right_slack: f64,
    /// Dollars to the lawyers for each dealing.
    pub conveyancing: f64,
    /// The share of a dealing's days before the owner signs, and the days after the papers
    /// are done that one who has signed waits for the money.
    pub agree_share: f64,
    pub option_days: f64,
    /// Dollars for a province's charter, and the days it takes.
    pub charter_fee: f64,
    pub charter_days: f64,
    /// Dollars for a kilometre of line fenced on both sides: some 400 rods of post and rail
    /// at about a dollar.
    pub fence_per_km: f64,
    /// Metres from track already open within which new track is no new line, and earns no aid.
    pub new_line_apart: f64,
    /// The share of granted land that would be sold in a year in country all taken up; what
    /// is added to the share round about that is taken up, where few are; and what a station
    /// near by adds.
    pub grant_sales_a_year: f64,
    pub grant_floor: f64,
    pub grant_by_station: f64,
    /// The most granted land sells for, in times the province's price for public land: within
    /// reach of a station, and elsewhere. It is raw land, whatever town lots near by fetch.
    pub grant_price_by_station: f64,
    pub grant_price: f64,
    /// The share of the usual fare allowed for each cent a kilometre of a province's limit.
    /// See [`CountryRules::fare_share`].
    pub fare_share_per_cent: f64,

    // ---- Beginning in a country --------------------------------------------------------
    /// Metres from the middle of the map within which a company's home is looked for; the
    /// fewest and most people in it; and how many other settlements it must have within how
    /// many metres. The most people is some three times what a bare game's home has.
    pub home_from_middle: f64,
    pub home_people: (f64, f64),
    pub home_neighbours: usize,
    pub home_neighbours_within: f64,
    /// Metres in a straight line that a loaded wagon goes in a day: the 20 miles a day of the
    /// roads' rules, less what roads wind.
    pub day_haul: f64,
    /// A home must have so many square metres of land within so many metres that can be
    /// reached dry-shod, looked at in squares so many metres across.
    pub mainland_least: f64,
    pub mainland_reach: f64,
    pub mainland_look: f64,
    /// The businesses that want transport at the start stand where a railway from home could
    /// come: looked at this many metres out, in squares so many metres across, over no water
    /// wider than the last. A timber trestle may be longer than that
    /// (`logistically_land::Rules::max_trestle_length`), but has its banks to climb to.
    pub rail_reach: f64,
    pub rail_look: f64,
    pub rail_over_water: f64,
    /// Metres from the town within which ground is looked for for the first track, how far
    /// apart the places looked at are, and how many metres of unevenness each metre away
    /// counts for.
    pub home_site_reach: f64,
    pub home_site_look: f64,
    pub home_site_apart: f64,
    /// Metres that the ground under it may rise or fall, metres past its ends that should be
    /// level too, and its least height above the sea.
    pub home_rough: f64,
    pub home_spare: f64,
    pub home_site_height: f32,
    /// How far round the town the country should be easy for a railway, and the metres
    /// between its low ground and its high: the lowest and highest tenth left out.
    pub home_hills_within: f64,
    pub home_hills: f64,
    /// How much wider all that is thrown when nothing does, and how often it may be.
    pub home_relax: f64,
    pub home_relaxed_most: u32,
    /// Metres from water that nothing is built within.
    pub bank: f64,
    /// Metres from home within which the country's settlements are simulated towns from the
    /// first day, and from track or a terminal, planned or built, within which they become so.
    pub simulated_from_home: f64,
    pub simulated_from_track: f64,
    /// Metres from where the country has a town within which its square may be laid out.
    pub town_site_reach: f64,
    /// Metres from home to the town that would work the first camp, and its fewest people.
    pub camp_town_distance: (f64, f64),
    pub camp_town_people: f64,
    /// Years a settlement has stood when it first becomes a simulated town: over so long its
    /// houses went up. How far from track, metres, the middle of a lot must be to have been
    /// built on, and how near its lots a works that is only hoped for may stand.
    pub town_age_years: f64,
    pub lot_from_track: f64,
    pub works_from_lots: f64,
    /// What people do to the forest.
    pub woods: WoodsRules,
}

/// How a country's forest is opened up and cut: see `country/woods.rs`. What grows, how much
/// timber it holds and what it takes to clear for a line are the land crate's. All are
/// judgements unless marked.
#[derive(Clone, PartialEq, Debug)]
pub struct WoodsRules {
    // ---- Logging camps ---------------------------------------------------------------
    /// Metres from a camp that timber is fetched, by ox team and in winter by sledge; the
    /// cubic metres that must stand within that for promoters to want one there; and metres
    /// from any other camp, that they do not work the same trees.
    pub camp_reach: f64,
    pub camp_timber: f64,
    pub camps_apart: f64,
    /// Cubic metres to the hectare of the forest that the industry's figures for a day's
    /// work are for: usual northern forest. A crew yields more in bigger timber, by the ratio
    /// raised to this power, from the least to the most.
    pub usual_timber: f64,
    pub grade_by_timber: f64,
    pub grade: (f64, f64),

    // ---- Farms ------------------------------------------------------------------------
    /// The steps in which the share of a cell that is cleared goes up.
    pub cleared_step: f64,

    // ---- Towns and works --------------------------------------------------------------
    /// Hectares a town keeps open: the least, and for each household its lot, garden and
    /// cow pasture. And the share of them that is clear of trees.
    pub town_hectares: (f64, f64),
    pub town_cleared: f32,
    /// The growth, as a share of the households its ground was opened for, at which a town
    /// takes more.
    pub town_step: f64,
    /// Metres round a works, and round a terminal, that are kept open.
    pub works_radius: f64,
    pub terminal_radius: f64,
    /// Cubic metres of standing timber a household burns in a year where nobody heats a
    /// house, and how much more where winter is hardest. Recalled: a northern farmhouse burnt
    /// 20 to 40 cords, or 45 to 90 cubic metres of split wood. Most of that came from farm
    /// woodlots, tops and fallen trees; this is what is cut from the forest at large.
    pub wood_to_burn: (f64, f64),
    /// Cubic metres of standing timber in a new house, with its barn and fences.
    pub wood_to_build: f64,
    /// The mean temperature of the coldest month where nobody heats a house, and where
    /// winter is hardest.
    pub winter: (f64, f64),
    /// Metres from a town that its wood is fetched.
    pub town_reach: f64,

    // ---- The railway ------------------------------------------------------------------
    /// The share of the timber in its way that will make sleepers; the cubic metres of it in
    /// one, 2.6 m of 18 by 20 cm hewn from the round; and the dollars for the hewing.
    pub hewn_share: f64,
    pub sleeper_timber: f64,
    pub sleeper_hewing: f64,

    // ---- Words ------------------------------------------------------------------------
    /// Cubic metres to the hectare from which timber is called heavy, and light. Below that
    /// it is scrub.
    pub heavy_timber: f32,
    pub light_timber: f32,
}

impl WoodsRules {
    /// The years a farm of its time takes to clear about two thirds of the land it will ever
    /// clear, where this grew, and what share of its land that is. A family clears two or
    /// three hectares of forest a year at best, and keeps a woodlot. Grass needs no clearing.
    pub fn clearing(&self, biome: Biome) -> (f64, f64) {
        match biome {
            Biome::Prairie => (0.0, 1.0),
            Biome::Savanna => (4.0, 0.95),
            Biome::Chaparral | Biome::Juniper => (6.0, 0.9),
            Biome::Riverside => (10.0, 0.85),
            Biome::Northern | Biome::Southern => (18.0, 0.85),
            Biome::Boreal => (22.0, 0.8),
            Biome::Marsh => (25.0, 0.6),
            Biome::Muskeg | Biome::CypressSwamp => (40.0, 0.4),
            Biome::TallConifer => (45.0, 0.8),
            // Desert, bare rock and the like have nothing on them to clear.
            _ => (0.0, 1.0),
        }
    }
}

impl Default for WoodsRules {
    fn default() -> Self {
        Self {
            camp_reach: 5_000.0,
            camp_timber: 200_000.0,
            camps_apart: 5_000.0,
            usual_timber: 207.0,
            grade_by_timber: 0.4,
            grade: (0.6, 1.6),
            cleared_step: 0.02,
            town_hectares: (4.0, 0.8),
            town_cleared: 0.95,
            town_step: 0.05,
            works_radius: 150.0,
            terminal_radius: 130.0,
            wood_to_burn: (4.0, 6.0),
            wood_to_build: 40.0,
            winter: (10.0, -15.0),
            town_reach: 8_000.0,
            hewn_share: 0.35,
            sleeper_timber: 0.2,
            sleeper_hewing: 0.3,
            heavy_timber: 150.0,
            light_timber: 25.0,
        }
    }
}

impl CountryRules {
    /// The most a fare may be under a limit in cents a kilometre, as a share of the usual.
    /// This stands in for the limit itself until rates are settled: the game's fare is one
    /// price for any journey, some ten times what these limits come to over a short one.
    /// The real rule is the least of the fare and `cents / 100 * kilometres`.
    pub fn fare_share(&self, cents: f64) -> f64 {
        (cents * self.fare_share_per_cent).min(1.0)
    }
}

impl Default for CountryRules {
    fn default() -> Self {
        Self {
            preview_holdings_cell: 8_192.0,
            preview_roads_cell: 4_096.0,
            first_settlement: 1 << 24,
            home_radius: 6_000.0,
            station_pull: 0.8,
            station_radius: 15_000.0,
            right_of_way: 30.5,
            nearest_map: 30_000.0,
            map_line_off: 40.0,
            grant_look: 2_048.0,
            hazard_squares: 150,
            leg: 25.0,
            sliver: 5.0,
            right_slack: 7.5,
            conveyancing: 25.0,
            agree_share: 0.6,
            option_days: 60.0,
            charter_fee: 1_000.0,
            charter_days: 60.0,
            fence_per_km: 400.0,
            new_line_apart: 30.0,
            grant_sales_a_year: 0.08,
            grant_floor: 0.1,
            grant_by_station: 2.0,
            grant_price_by_station: 4.0,
            grant_price: 2.0,
            fare_share_per_cent: 0.35,

            home_from_middle: 80_000.0,
            home_people: (600.0, 3_000.0),
            home_neighbours: 3,
            home_neighbours_within: 30_000.0,
            day_haul: 25_000.0,
            mainland_least: 4e9,
            mainland_reach: 60_000.0,
            mainland_look: 2_000.0,
            rail_reach: 30_000.0,
            rail_look: 100.0,
            rail_over_water: 300.0,
            home_site_reach: 1_500.0,
            home_site_look: 100.0,
            home_site_apart: 0.005,
            home_rough: 4.0,
            home_spare: 500.0,
            home_site_height: 3.0,
            home_hills_within: 6_000.0,
            home_hills: 40.0,
            home_relax: 1.5,
            home_relaxed_most: 6,
            bank: 60.0,
            simulated_from_home: 40_000.0,
            simulated_from_track: 20_000.0,
            town_site_reach: 1_000.0,
            camp_town_distance: (4_000.0, 10_000.0),
            town_age_years: 20.0,
            lot_from_track: 45.0,
            works_from_lots: 30.0,
            camp_town_people: 100.0,
            woods: WoodsRules::default(),
        }
    }
}

/// The prices the generated businesses trade at, and how much a market takes. Lumber: the
/// United States sawed some 13,000 million board feet for its 39 million people about 1870,
/// or 0.3 cubic metres a month for each household of 4.5; the country round a small town
/// that is being built buys far more. The rest is judgement.
pub const PRICES: &[Price] = &[
    // Worth to a sawmill was $6.50: more than the mill could pay once its lumber had
    // paid for sawing and freight, so a mill fed at the offered rates lost money.
    Price { key: "logs", market: 4.0, make: 0.8, worth_as_input: 5.5, country_a_month: 1700.0, household_a_month: 0.5 },
    Price { key: "lumber", market: 16.0, make: 2.0, worth_as_input: 20.0, country_a_month: 1300.0, household_a_month: 0.3 },
    Price { key: "sleepers", market: 0.6, make: 0.15, worth_as_input: 0.9, country_a_month: 4000.0, household_a_month: 0.0 },
    Price { key: "pit_props", market: 5.0, make: 1.0, worth_as_input: 8.0, country_a_month: 900.0, household_a_month: 0.0 },
    Price { key: "limestone", market: 2.5, make: 0.5, worth_as_input: 4.0, country_a_month: 3000.0, household_a_month: 0.1 },
    Price { key: "steam_coal", market: 3.5, make: 0.9, worth_as_input: 5.0, country_a_month: 1200.0, household_a_month: 0.3 },
    Price { key: "iron_ore", market: 4.0, make: 1.2, worth_as_input: 6.0, country_a_month: 1500.0, household_a_month: 0.0 },
];

pub const LOGGING: ProspectKind = ProspectKind {
    works: "logging_camp",
    recipe: "fell_timber",
    suffix: "Timber Company",
    promoters_share: 1.0,
    model: "works_shed",
};
pub const SAWMILL: ProspectKind = ProspectKind {
    works: "sawmill",
    recipe: "saw_lumber",
    suffix: "Sawmill",
    promoters_share: 0.5,
    model: "sawmill",
};
pub const QUARRY: ProspectKind = ProspectKind {
    works: "quarry",
    recipe: "quarry_limestone",
    suffix: "Quarry",
    promoters_share: 1.0,
    model: "works_hall",
};
const SCATTERED: &[ProspectKind] = &[LOGGING, QUARRY];

impl Default for Rules {
    fn default() -> Self {
        Self {
            home_households: 220.0,
            other_towns: 4,
            town_households: (40.0, 140.0),
            town_distance: (9_000.0, 20_000.0),
            town_spacing: 5_000.0,
            first_prospect_distance: (5_000.0, 7_500.0),
            first_prospect_aside: 250.0,
            village_distance: (1_200.0, 2_000.0),
            village_households: 45.0,
            second_town_distance: (4_500.0, 7_000.0),
            remote_distance: 6_000.0,
            remote_from_home: (8_000.0, 14_000.0),
            scattered_prospects: 3,
            scattered_distance: (9_000.0, 22_000.0),
            first_prospect: LOGGING,
            home_prospect: SAWMILL,
            remote_prospect: QUARRY,
            scattered_kinds: SCATTERED,
            home_prospect_distance: (400.0, 700.0),
            works_size: (120.0, 80.0),
            hinterland_jobs_per_household: 0.95,

            prices: PRICES,
            wage_unskilled: 30.0,
            wage_skilled: 50.0,
            skilled_share: 0.15,
            upkeep_share: 0.005,
            // Was none: a sawmill opened with its till empty, fell into debt before its
            // first lumber was sold and failed, though it paid its way once working.
            working_capital_months: 2.0,
            hireable_share: 0.75,
            works_build_days: 20,
            days_per_month: 30.44,

            terminal_snap: 150.0,
            terminal_length: 160.0,
            terminal_min_length: 80.0,
            terminal_positions: 24,
            stop_dwell: 600.0,
            mixed_train_wait_hours: 12.0,
            trains_run_from: 6.0,
            trains_run_until: 20.0,
            timetable_slack: 0.1,
            timetable_minutes: 5,
            turns_judged: 5,
            running_allowance: 0.25,
            on_time_within: 300,
            punctuality_turns: 20,
            departures_shown: 5,
            graph_days: 15,
            graph_aside: 40.0,
            graph_reversal: 500.0,
            booking_margin: 120,
            booking_grace: 600,
            crossing_wait_most: 3600,
            loop_stop_costs: 90,
            departure_moves_most: 120,
            bookings_redrawn_after: 300,
            keeps_times_for: 10,
            bookings_may_slip: 120,
            run_over_plan: 0.1,
            looks_ahead: 86_400,
            told_kept_after: 24.0,
            // Judgement: construction can begin at once, with the whole of a building
            // season ahead.
            opening_day: (1, 1),
            // Provisional: the owner has not chosen. Southern Minnesota, central New York.
            home_latitude: 43.0,
            // Judgement: up to the rail head and a little over.
            snow_slows_from: 0.05,
            // Judgement: about the height of a pilot (cowcatcher) with boards nailed to it,
            // as small roads used before they could afford a plough.
            snow_shuts_from: 0.35,
            // Judgement. The climate has no wind, so every fall drifts alike.
            snow_drift_most: 3.0,
            snow_drift_deep: 3.0,
            snow_drift_from: 0.5,
            snow_drift_aside: 10.0,
            // A goods train's ordinary speed, from the rolling stock; and a walk.
            snow_speed: 8.9,
            snow_crawl: 2.5,
            // Judgement: the section gang and as many more hands as a small place can
            // find. Large roads turned out hundreds.
            snow_shovellers: 40.0,
            // A labourer's $1.50 for a ten hour day.
            snow_shoveller_wage: 0.15,
            // Judgement: settled snow is light but must be thrown clear and often twice.
            snow_dug_per_man_hour: 3.0,
            snow_cut_width: 3.0,
            drift_thaws: 0.0006,
            // Wellington 1887, par. 530: one fifth in frost or wet against one quarter dry,
            // and about a tenth where wheels slip and go on slipping.
            wet_adhesion: 0.8,
            ice_adhesion: 0.4,
            // Judgement.
            rail_dries_hours: 3.0,
            rail_ice_hours: 6.0,
            // Judgement for where it begins; the figure is Wellington 1887, par. 629.
            hard_cold: -10.0,
            cold_resistance: 1.4,
            // Baldwin 1881 rates engines at 8 miles an hour, at one fifth of the weight on
            // the drivers.
            rating_speed: 3.6,
            rating_adhesion: 0.8,
            rating_resistance: 1.4,
            // Judgement: some twenty loaded cars.
            rating_most: 500.0,
            terminal_cost: 2_500.0,
            serve_reach: 1_500.0,
            store_area: 1_200.0,
            platform_area: 300.0,
            cart_road_min: 50.0,

            // An 1870 engineer earned about $3 a day, a fireman and a brakeman under $2,
            // a conductor nearly $3: about $240 a month for a train's crew. Was $120.
            crew_wages_per_train: 250.0,
            // Was $5 with no other charge for wear; most wear is now by the kilometre.
            upkeep_per_vehicle: 3.0,
            // American roads of about 1870 spent 15 to 20 cents a train-mile on fuel
            // (about 10 to 12 cents a train-kilometre).
            fuel_per_train_km: 0.12,
            // Repairs of engines ran near 10 cents a train-mile and of cars a cent or
            // two a car-mile.
            repairs_per_locomotive_km: 0.06,
            repairs_per_wagon_km: 0.008,
            // Maintenance of way on light lines ran $600 to $900 a mile a year, about
            // $30 to $45 a kilometre a month.
            track_upkeep_per_km: 35.0,
            // Shop, engine house and office men. Were 12 and 6 a train when nothing else
            // stood for the section gangs; track upkeep is now charged by the kilometre.
            depot_staff: 6,
            depot_staff_per_train: 3,
            railway_wage: 35.0,
            exchange_offset: 110.0,
            exchange_signal: 140.0,

            freight_service: 0.3,
            passenger_service: 0.5,
            // Judgement: as many travellers on two trains a day as there were when every
            // resident of a station town set out 0.4 times a month whatever the service.
            trips_per_person_month: 0.36,
            platform_kept_clear: 0.25,
            fare: 0.6,
            passenger_tonnes: 0.08,
            passenger_cubic_metres: 1.5,
            mail_cubic_metres_per_tonne: 3.0,
            mail_per_person_month: 0.002,
            mail_subsidy: 150.0,
            mail_minimum: 0.5,
            mail_months: 48,
            road_share: 0.3,
            road_reach: 40_000.0,
            commute_speed: 8.0,
            commute_overhead: 15.0,

            travel_from: 5.0,
            travel_until: 22.0,
            station_hours: 0.5,
            // $30 a month for some 26 days of ten hours.
            hour_worth: 0.12,
            // Wardman's review of British practice (2016) has a minute of headway count
            // for a minute of travel when trains are frequent, and for 0.33 to 0.53 when
            // they are two hours apart and people go by the timetable. Judgement that the
            // lower figure holds for longer gaps, and the higher without a timetable.
            booked_gap_weighs: 0.33,
            unbooked_gap_weighs: 1.0,
            // The same source: waiting is customarily valued at twice the time aboard.
            waiting_weighs: 2.0,
            night_away_hours: 5.0,
            errand_hours: 3.0,
            // The same source: British practice uses 0.70 to 1.10 for this. Judgement
            // that travellers of 1870 were much the same.
            journey_elasticity: 0.9,
            // Judgement: two trains a day each way at good hours, a day return.
            journey_usual: 9.0,
            trips_most: 1.5,
            town_draws_half: 500.0,
            // Judgement: every day but Sunday.
            mail_days_a_week: 6.0,
            mail_by_stage: 0.7,
            calls_a_week_enough: 6.0,
            service_days: 35,

            yard_months: 1.0,
            glut_from: 0.5,
            glut_price: 0.5,
            store_full: 0.95,

            record_months: 24,
            plant_months: 6,
            limit_shown_from: 0.05,
            plant_ran: 0.85,
            plant_store_full: 0.05,
            plant_sold: 0.75,
            plant_step: 0.25,
            plant_most: 2.0,
            plant_least: 0.5,
            plant_idle: 0.5,
            plant_reserve_months: 2.0,
            plant_build_days: 60,
            short_time_from: 0.65,
            full_time_from: 0.4,
            short_time_step: 0.2,
            short_time_least: 0.2,

            company_rent: 4.0,

            // The land crate starts every company with $500,000, enough to build three
            // lines with no help from anyone. Paid-in stock of a new western line of the
            // 1870s was often a fifth to a third of its cost, the rest coming from bonds
            // and local aid: this is enough for one good line and the start of a second.
            starting_capital: 250_000.0,
            starting_gangs: 1,

            yard_margin: 15.0,
            plot_margin: (12.0, 2.0),
            // First-mortgage railroad bonds of the day carried 7% and sold below par;
            // western bank money cost 8 to 10%. Lent on half the cost of the property.
            loan_to_value: 0.5,
            // Lenders financed a line while it was building on its promise; after that
            // they looked at its net earnings.
            loan_grace_months: 18,
            loan_earnings_multiple: 6.0,
            loan_rate: 0.08,
            loan_months: 120,
            smallest_loan: 1_000.0,
            months_overdrawn_to_receivership: 3,

            // Midwestern towns and counties voted aid of a few thousand to some tens of
            // thousands of dollars a line, often $5,000 to $7,000 a mile of road built
            // to them, as bonuses, bond subscriptions or stock. These are scaled to the
            // small towns here.
            aid_gift_base: 4_000.0,
            aid_gift_per_household: 120.0,
            aid_bonds_from_households: 80.0,
            aid_bonds_per_household: 150.0,
            aid_bond_coupon: 0.05,
            aid_bond_years: 20,
            // Townsite proprietors commonly gave the railway half the lots of a new town
            // for siting the depot there.
            aid_lot_share: 0.5,
            aid_lots_most: 60,
            aid_gift_cost_share: 0.25,
            aid_bonds_cost_share: 0.25,
            aid_line_cost_per_km: 13_000.0,
            aid_deadline_months: 12.0,
            aid_deadline_months_per_km: 1.0,

            land_sale_reserve: 0.9,

            stock: rolling_stock(),
            first_train: &["loco_4_4_0", "tender_4_4_0", "flatcar", "flatcar", "boxcar"],
            country: CountryRules::default(),
            strikes: StrikeRules::default(),
            upkeep: UpkeepRules::default(),
            water: WaterRules::default(),
        }
    }
}

impl Rules {
    /// Wages and upkeep a month of a works with these hands and this much money in its
    /// plant.
    pub fn works_month_costs(&self, workers: u32, plant: Money) -> Money {
        let wage = self.wage_unskilled * (1.0 - self.skilled_share) + self.wage_skilled * self.skilled_share;
        Money::dollars(f64::from(workers) * wage) + plant.scaled(self.upkeep_share)
    }

    pub fn price(&self, key: &str) -> Option<&Price> {
        self.prices.iter().find(|p| p.key == key)
    }

    /// The store a terminal builds for a handling class.
    pub fn store_for(&self, handling: Handling) -> Option<StoreKind> {
        Some(match handling {
            Handling::DryBulk => StoreKind::OpenPile,
            Handling::LiquidBulk => StoreKind::Tank,
            Handling::BreakBulk => StoreKind::Shed,
            Handling::HeavyLong => StoreKind::Yard,
            Handling::Livestock => StoreKind::StockPens,
            Handling::Perishable => StoreKind::IceHouse,
            Handling::Passenger => StoreKind::Platform,
            Handling::Container => return None,
        })
    }

    /// The equipment a terminal installs to work a handling class, and how many.
    pub fn equipment_for(&self, handling: Handling) -> Option<(EquipmentKind, usize)> {
        Some(match handling {
            Handling::DryBulk => (EquipmentKind::ShovelGang, 2),
            Handling::LiquidBulk => (EquipmentKind::SteamPump, 1),
            Handling::BreakBulk | Handling::Perishable => (EquipmentKind::PorterGang, 2),
            Handling::HeavyLong => (EquipmentKind::SteamCrane, 1),
            Handling::Livestock => (EquipmentKind::CattleRamp, 1),
            Handling::Passenger => (EquipmentKind::PlatformEdge, 1),
            Handling::Container => return None,
        })
    }

    pub fn stock_kind(&self, key: &str) -> Option<&StockKind> {
        self.stock.iter().find(|k| k.key == key)
    }

    pub fn wage(&self) -> [Money; 2] {
        [Money::dollars(self.wage_unskilled), Money::dollars(self.wage_skilled)]
    }
}

/// One kind of rolling stock, as written in `data/rolling_stock_period.ron`.
#[derive(Clone, PartialEq, Debug, Deserialize)]
pub struct StockKind {
    pub key: String,
    pub name: String,
    /// First year it can be bought.
    pub year: i32,
    /// Dollars, delivered.
    pub price: f64,
    pub length: f64,
    pub tare_tonnes: f64,
    /// Metres a second.
    pub max_speed: f64,
    #[serde(default)]
    pub power_kw: f64,
    #[serde(default)]
    pub tractive_effort_kn: f64,
    /// Weight on a locomotive's driving wheels, which limits what it can pull. Zero, or
    /// not given: no limit but the effort.
    #[serde(default)]
    pub drivers_tonnes: f64,
    /// The weight its brakes are set for: about its empty weight. Zero, or not given,
    /// and no air brakes either: nothing is said about brakes.
    #[serde(default)]
    pub braked_tonnes: f64,
    /// Brakes worked by air from the engine, rather than by hand. On a locomotive, it
    /// carries the pump.
    #[serde(default)]
    pub air_brakes: bool,
    #[serde(default)]
    pub accepts: Vec<Handling>,
    #[serde(default)]
    pub max_tonnes: f64,
    #[serde(default)]
    pub max_cubic_metres: f64,
}

impl StockKind {
    pub fn is_locomotive(&self) -> bool {
        self.power_kw > 0.0
    }

    /// The kind as the rail simulation sees it.
    pub fn vehicle_kind(&self) -> VehicleKind {
        VehicleKind {
            key: self.key.clone(),
            name: self.name.clone(),
            length: self.length,
            tare_tonnes: self.tare_tonnes,
            max_speed: self.max_speed,
            traction: self.is_locomotive().then_some(Traction {
                power_kw: self.power_kw,
                max_tractive_effort_kn: self.tractive_effort_kn,
                drivers_tonnes: (self.drivers_tonnes > 0.0).then_some(self.drivers_tonnes),
            }),
            hold: (!self.accepts.is_empty()).then(|| HoldSpec {
                accepts: HandlingSet::of(&self.accepts),
                max_tonnes: self.max_tonnes,
                max_cubic_metres: self.max_cubic_metres,
            }),
            brakes: (self.braked_tonnes > 0.0 || self.air_brakes).then_some(Brakes {
                kind: if self.air_brakes { BrakeKind::Air } else { BrakeKind::Hand },
                braked_tonnes: self.braked_tonnes,
            }),
        }
    }
}

/// The rolling stock data shipped with the game.
pub fn rolling_stock() -> Vec<StockKind> {
    ron::from_str(include_str!("../data/rolling_stock_period.ron"))
        .expect("the rolling stock data shipped with the game parses")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rolling_stock_data_reads_and_every_kind_is_valid() {
        let rules = Rules::default();
        assert!(rules.stock.len() >= 6);
        for key in rules.first_train {
            assert!(rules.stock_kind(key).is_some(), "{key}");
        }
        let loco = rules.stock_kind("loco_4_4_0").unwrap();
        assert!(loco.vehicle_kind().traction.is_some());
        let coach = rules.stock_kind("coach").unwrap().vehicle_kind();
        assert!(coach.hold.unwrap().accepts.contains(Handling::Passenger));
    }

    #[test]
    fn every_generated_trade_has_a_price() {
        let rules = Rules::default();
        for key in ["logs", "lumber", "limestone"] {
            let price = rules.price(key).unwrap();
            assert!(price.market > price.make, "{key}");
        }
    }
}
