//! The whole simulation in one headless value.
//!
//! Each subsystem crate knows only its own rules. This crate owns one of each, advances
//! them together, and carries what passes between them: goods between works, stores and
//! wagons; people between towns, jobs and trains; money between the player, businesses
//! and the world outside. The game draws a [`Simulation`] and gives it the player's
//! orders; tests drive one with no window at all.
//!
//! Track is still ordered through the land itself (`sim.land`). The simulation reads the
//! land's events at every step: a switch put in part-way along open line splits it, and
//! the railway and terminals follow without anything moving; finished track opens to
//! trains. [`Simulation::take_up_track`] does this at once, without waiting for a step.
//! The land's events are then kept in [`Simulation::land_events`] for anyone else to read.
//!
//! - [`rules`]: every tunable number this crate adds, and the rolling stock data.
//! - [`line`]: open track mirrored into the rail simulation, and the trains on it.
//! - `map`: laying out a new game: towns, deposits and prospects.
//! - `stations`: terminals on the line, their stores and equipment, and the markets
//!   they serve.
//! - `trains`: train services, working wagons at terminals, buying rolling stock.
//! - [`timetable`]: departures booked by the clock and the week, and proposing them from
//!   how often a service is wanted.
//! - `turns`: every turn a train makes, booked and actual, and how well it keeps time.
//! - `sections`: the line cut into the stretches one train at a time may have.
//! - `bookings`: those stretches booked by time for every timetabled turn, and the
//!   conflicts between trains that want the same one at once.
//! - `right_of_way`: when a train may set out, going by what others have booked.
//! - `graph`: where every train was and when, as the data a train graph is drawn from.
//! - `ventures`: businesses and their works: founding, building, staffing, producing.
//! - `people`: towns, jobs, migration, passengers and mail.
//! - `money`: the player's one account, and deals with businesses and public bodies.
//! - `rating`: what an engine can take over each leg of its service, and how long that
//!   leg should take it.
//! - `upkeep`: what the banks and structures cost to keep, and renewing them.
//! - `weather`: the climate, and what snow, wet and frost do to the line.
//! - `finance`: running costs by kind, credit and loans, solvency and receivership,
//!   statements and the accounts of trains, sites and the line.
//! - `aid`: offers of aid from towns that want the line.
//! - `land`: the company's town lots: holding, listing, selling and buying them.
//! - `save`: the whole game written to a file and read back.
//! - `reports`: the company's statements, balance sheet, history, traffic and news, for
//!   its reports, with the little they need that nothing else records.
//! - `markets`: what the dealers of each town can sell, and what they pay when they have
//!   too much.
//! - `service`: how often trains call, the room they had and how goods waited; what a
//!   journey costs a traveller; the mail kept or missed.
//! - `records`: what each works did with its time, month by month.
//! - `plant`: what the owners of works do about the service they get.
//! - [`country`]: the country at large, founded only when asked for, and what a line across
//!   it would meet.
//! - [`views`]: plain data for the map and its panels.
mod aid;
mod bookings;
pub mod country;
mod finance;
mod graph;
mod land;
pub mod line;
mod map;
mod markets;
mod money;
mod people;
mod plan;
mod plant;
mod rating;
mod records;
mod reports;
mod right_of_way;
pub mod rules;
mod save;
mod sections;
mod service;
mod stations;
pub mod timetable;
mod trains;
mod turns;
mod upkeep;
mod ventures;
pub mod views;
mod weather;

pub use aid::{AidState, AidView};
pub use finance::{
    AccountLine, AccountView, BondView, CreditView, LoanView, Standing, StatementLine, StatementView, category_label,
};
pub use country::{
    CharterView, CharterWanted, DealingView, GrantsView, LandState, LineDealt, LotStateView, ProjectLandView, RightHeldView,
    WaterNeed, WaterSourceKind, WaterSourceView, WaterUseView, WaterUser, WaterView,
    ClosureCause, ClosureView, GuardOffer, HazardRecordLine, HazardRecordView, StrikeEvent,
    BorderView, ClaimView, CoastView, Commission, Country, CountryView, FoundingStage, Grain, Groundwork, HazardView, HazardsView, HolderKind,
    Feller, Felling, Growth, LineWoodsView, WoodsKindView, WoodsPlaceView, WoodsStretchView, WoodsView, WoodsYearView,
    HomeChoice, HomeTown, HomeView, LakeView, LineLandView, LineProvinceView, LotLandView, ProjectAnswer, ProjectLine, ProvinceView, RemedyView, RightView, RiverView,
    RoadCrossingView, RoadView, SettledLandView, SettlementView, WaterMonths, found_country, prepare_country,
    preview_country,
};
pub use logistically_region::hazards::{Damage as HazardDamage, Kind as HazardKind, Protection, Sureness};
pub use logistically_region::hydrology::LakeKind;
pub use logistically_region::owners::{Disposition, Right as LandRight};
pub use logistically_region::provinces::Standing as ProvinceStanding;
pub use logistically_region::roads::CrossingKind as RoadCrossingKind;
pub use logistically_region::RoadClass;
pub use logistically_region::viability::Rank as SettlementRank;
pub use bookings::{BookingView, ConflictView, CrossingView, SectionView, TrainBookingsView};
pub use sections::SectionKind;
pub use graph::{GraphBooking, GraphCall, GraphClosure, GraphConflict, GraphPath, GraphPoint, GraphStation, PathKind, TrainGraphView};
pub use land::{LandView, LotView, TownLandView};
pub use line::Line;
pub use rating::{LegRating, RatingView};
pub use reports::{
    AskView, BalanceView, Carried, ContractView, FlowView, GrowthView, MonthView, NewsKind, NewsPlace, NewsView, PeriodView,
    Reckoning, Weight,
};
pub use rules::Rules;
pub use save::{SAVE_VERSION, SaveError, SaveHeader, SavedPart, read_header};
pub use weather::{LineWeatherView, PlaceOutlook, PlaceWeather};
pub use markets::MarketView;
pub use money::Answer;
pub use plant::{CheckView, PlantView, ServiceNeedView};
pub use records::{Limit, LostView, WorkMonthView};
pub use service::{GoodsServiceView, MailView, PairServiceView, PlaceServiceView};
pub use stations::TerminalId;
pub use timetable::{Departure, Frequency, Hours, Timetable, TimetableProposal};
pub use trains::{Bought, Stop};
pub use turns::{CallView, PunctualityView, ServiceView, TurnState, TurnTime, TurnView};
pub use logistically_rail::CutId;
pub use logistically_core::{CommodityId, GameTime, Money, SiteId, TownId, TrainId, VehicleId};
pub use logistically_economy::{Category, DealId, LoanId, ProposalId};
pub use logistically_towns::PlotId;
pub use upkeep::{StructureUpkeepView, UpkeepView, Wear};
pub use views::*;

use glam::DVec2;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use logistically_climate::Climate;
use logistically_core::{Calendar, Catalog, Handling, PartyId, Rng, Span, Stocks, Unit};
use logistically_economy::{Economy, Negotiation};
use logistically_handling::{HandlingWorld, Tech};
use logistically_industry::IndustryData;
use logistically_towns::Towns;

/// The player's company, in every ledger and deal.
pub const PLAYER: PartyId = PartyId(1);

/// The simulation runs in steps no longer than this, in seconds: the handling crate's
/// own step, so wagons are worked for as long as they actually stand at a terminal.
const STEP: f64 = 120.0;

/// Why the simulation refused a player's order, in words the player can be shown.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Refusal(pub String);

impl Refusal {
    pub(crate) fn new(reason: impl Into<String>) -> Self {
        Refusal(reason.into())
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refusal {}

pub type Outcome<T> = Result<T, Refusal>;

/// One line of the story so far.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct LogLine {
    pub time: GameTime,
    pub text: String,
}

/// How much of each commodity has entered and left the simulation, so what is inside
/// can be checked against it. Indexed by commodity id.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Tally {
    /// Made by works, or brought into being at a platform or post office (travellers,
    /// mail, migrants boarding).
    pub came: Vec<f64>,
    /// Used up by works, or gone from the simulation into a market, a town or off the
    /// map.
    pub went: Vec<f64>,
}

impl Tally {
    pub fn add(list: &mut Vec<f64>, commodity: CommodityId, quantity: f64) {
        if list.len() <= commodity.index() {
            list.resize(commodity.index() + 1, 0.0);
        }
        list[commodity.index()] += quantity;
    }
}

/// Saved with [`Simulation::save`] and read with [`Simulation::load`], which put back what
/// is skipped here; read any other way it has no rules.
#[derive(Serialize, Deserialize)]
pub struct Simulation {
    /// Terrain, track, construction and the company's crews and spoil.
    pub land: logistically_land::World,
    /// The railway on the open track: trains, wagons, signals.
    pub line: Line,
    /// Every commodity in the game: the industry crate's, with travellers and mail.
    #[serde(skip)]
    pub catalog: Catalog,
    #[serde(skip)]
    pub industry: IndustryData,
    /// Every stock of cargo at rest, whoever owns the place it rests in.
    pub stocks: Stocks,
    pub handling: HandlingWorld,
    pub economy: Economy,
    pub towns: Towns,
    #[serde(skip)]
    pub rules: Rules,
    pub(crate) sites: Vec<map::Site>,
    pub(crate) stations: Vec<stations::Station>,
    pub(crate) ventures: Vec<ventures::Venture>,
    pub(crate) services: BTreeMap<TrainId, trains::Service>,
    /// The line cut into stretches one train at a time may have.
    pub(crate) sections: sections::Sections,
    /// Counts the timetables set, so that the first set has the first claim.
    pub(crate) next_booking: u64,
    /// What was booked over the days the train graph goes back, oldest first.
    pub(crate) editions: std::collections::VecDeque<bookings::Edition>,
    #[serde(serialize_with = "logistically_core::saved::sorted_map")]
    pub(crate) waybills: HashMap<VehicleId, Vec<trains::Waybill>>,
    pub(crate) deliveries: Vec<logistically_economy::Delivery>,
    #[serde(serialize_with = "logistically_core::saved::sorted_map")]
    pub(crate) couplings: HashMap<TrainId, CutId>,
    /// Where each train has been lately.
    pub(crate) tracks: BTreeMap<TrainId, graph::Track>,
    /// What has left each terminal by train at least once.
    #[serde(serialize_with = "logistically_core::saved::sorted_set")]
    pub(crate) first_loads: HashSet<(TerminalId, CommodityId)>,
    pub(crate) people: people::People,
    pub(crate) tally: Tally,
    pub(crate) rng: Rng,
    pub(crate) next_party: u32,
    /// How many of the towns' plots have had their ground kept clear of trees.
    plots_reserved: u32,
    /// Whether the player has been told that the gangs stand idle, this time.
    told_gangs_idle: bool,
    pub(crate) passengers: CommodityId,
    pub(crate) mail: CommodityId,
    /// Where the company began: the home town, its market and the railway's depot.
    pub(crate) home_town: TownId,
    pub(crate) depot: SiteId,
    pub(crate) climate: Climate,
    pub(crate) weather: weather::LineWeather,
    /// What threatens the open line, and what has struck it.
    pub(crate) strikes: country::Strikes,
    /// What of the line is worn out or being renewed.
    pub(crate) upkeep: upkeep::Upkeep,
    /// Who draws water in a country, and what tanks and tenders hold.
    pub(crate) water: country::Water,
    pub(crate) finance: finance::Finance,
    pub(crate) aid: Vec<aid::AidOffer>,
    /// Money from each sale of the company's town lots (positive) and paid for lots it
    /// bought (negative), by town.
    pub(crate) land_sales: Vec<(TownId, Money)>,
    /// What the reports need that nothing else keeps.
    pub(crate) books: reports::Books,
    /// The dealers of each town's market.
    pub(crate) markets: markets::Markets,
    /// Calls made and goods left standing, lately.
    pub(crate) service: service::ServiceLog,
    /// The country at large, once it has been surveyed. It is founded again from the
    /// record, and not saved.
    #[serde(skip)]
    pub(crate) country: Option<std::sync::Arc<Country>>,
    /// What has happened to the country, if it was ever surveyed.
    pub(crate) country_record: Option<country::CountryRecord>,
    /// The company's dealings with the owners of the land and the governments.
    pub(crate) dealings: country::Dealings,
    /// Who has cut what in the country's forest.
    pub(crate) woods: country::Woods,
    log: Vec<LogLine>,
    seconds: f64,
    next_hour: GameTime,
    next_month: GameTime,
    /// What the land crate's own purse held when last squared with the ledger.
    land_funds: Money,
    /// Every event the land has reported, in order, once the simulation has acted on
    /// it. The simulation empties the land's own list, so this is where to read them;
    /// whoever reads them may empty this one.
    pub land_events: Vec<logistically_land::Event>,
}

impl Simulation {
    /// A new bare game, with no country round it (for one in a country see
    /// [`Simulation::in_country`]): the land from `seed`, its towns, deposits and prospects laid out
    /// from the same seed, and the company with its starting track and train. It begins
    /// at the start of `start_year` (`Rules::opening_day`).
    pub fn new(seed: u32, start_year: i32) -> Self {
        Self::with_seed(Self::opening_land(seed, start_year), u64::from(seed))
    }

    /// The land a new game begins on, at the time of year it begins, for a caller that
    /// means to do something to it before handing it to [`Simulation::on`].
    pub fn opening_land(seed: u32, start_year: i32) -> logistically_land::World {
        Self::on_opening_day(logistically_land::World::new(seed, start_year), start_year)
    }

    fn on_opening_day(mut land: logistically_land::World, start_year: i32) -> logistically_land::World {
        let (month, day) = Rules::default().opening_day;
        land.calendar = Calendar::starting(start_year, month, day);
        land.company.crews = Rules::default().starting_gangs;
        land
    }

    /// A simulation of a land that already exists, taken up at its current time. Given
    /// the seed the land was made from, the towns and works are where [`Simulation::new`]
    /// would put them. The land's calendar is the game's: [`Simulation::opening_land`]
    /// sets the day it begins on.
    pub fn on(land: logistically_land::World, seed: u32) -> Self {
        Self::with_seed(land, u64::from(seed))
    }

    /// Every commodity in the game and the industry data, with travellers and mail.
    fn goods(rules: &Rules) -> (Catalog, IndustryData, CommodityId, CommodityId) {
        let mut catalog = Catalog::new();
        let industry =
            logistically_industry::load_default(&mut catalog).expect("the industry data shipped with the game loads");
        let passengers = catalog.add(
            "passengers",
            "Passengers",
            Unit::Passenger,
            Handling::Passenger,
            rules.passenger_tonnes,
            rules.passenger_cubic_metres,
        );
        let mail = catalog.add("mail", "Mail", Unit::Tonne, Handling::BreakBulk, 1.0, rules.mail_cubic_metres_per_tonne);
        (catalog, industry, passengers, mail)
    }

    fn vehicle_kinds(rules: &Rules) -> Vec<logistically_rail::VehicleKind> {
        rules.stock.iter().map(|k| k.vehicle_kind()).collect()
    }

    fn with_seed(land: logistically_land::World, seed: u64) -> Self {
        let mut sim = Self::untenanted(land, seed);
        sim.redraw_and_tell(&[]);
        sim.open_post_office();
        sim.lay_out_map();
        sim.keep_plots_clear();
        sim.post_aid_offers();
        sim.economy.refresh_offers(&ventures::NoOtherTransport);
        sim
    }

    /// The company on its land, with no town or business anywhere yet.
    fn untenanted(mut land: logistically_land::World, seed: u64) -> Self {
        let rules = Rules::default();
        let (catalog, industry, passengers, mail) = Self::goods(&rules);
        let now = land.now;
        let calendar = land.calendar;
        let year = calendar.date(now).year;
        let latitude = rules.home_latitude;
        let kinds = Self::vehicle_kinds(&rules);
        // Building is done by gangs of men, on shifts, by daylight, in the weather.
        land.work_by_gangs();
        let line = Line::new(&land, catalog.clone(), kinds, rules.first_train, rules.exchange_signal);
        let mut economy = Economy::new(land.calendar, now, Negotiation::Negotiable);
        // The company's paid-in capital is this crate's rule, not the land's: what the
        // land has already spent at the start is kept.
        let funds = (land.company.funds - Money::dollars(land.rules.starting_funds)
            + Money::dollars(rules.starting_capital))
        .max(Money::ZERO);
        economy.add_railway(PLAYER, funds).expect("starting funds are not negative");
        land.company.funds = economy.cash(PLAYER);
        let mut rng = Rng::new(seed);
        let towns = Towns::new(rng.next_u64(), now);
        Simulation {
            land_funds: land.company.funds,
            land_events: Vec::new(),
            land,
            line,
            catalog,
            industry,
            stocks: Stocks::new(),
            handling: HandlingWorld::new(now, Tech::new(year)),
            economy,
            towns,
            rules,
            sites: Vec::new(),
            stations: Vec::new(),
            ventures: Vec::new(),
            services: BTreeMap::new(),
            sections: sections::Sections::default(),
            next_booking: 0,
            editions: Default::default(),
            waybills: HashMap::new(),
            deliveries: Vec::new(),
            couplings: HashMap::new(),
            tracks: BTreeMap::new(),
            first_loads: HashSet::new(),
            people: people::People::default(),
            tally: Tally::default(),
            rng,
            next_party: PLAYER.0 + 1,
            plots_reserved: 0,
            told_gangs_idle: false,
            passengers,
            mail,
            home_town: TownId(0),
            depot: SiteId(0),
            climate: Climate::new(seed, calendar, latitude),
            weather: weather::LineWeather::default(),
            strikes: Default::default(),
            upkeep: Default::default(),
            water: Default::default(),
            finance: finance::Finance { metered_to: now.0 as f64, ..finance::Finance::default() },
            aid: Vec::new(),
            land_sales: Vec::new(),
            books: reports::Books::default(),
            markets: markets::Markets::default(),
            service: service::ServiceLog::default(),
            country: None,
            country_record: None,
            dealings: Default::default(),
            woods: Default::default(),
            log: Vec::new(),
            seconds: now.0 as f64,
            next_hour: GameTime(now.0 - now.0.rem_euclid(3600)) + Span::HOUR,
            next_month: calendar.next_month_start(now),
        }
    }

    /// Game seconds since the start, with the fraction.
    pub fn seconds(&self) -> f64 {
        self.seconds
    }

    /// The current game time, in whole seconds.
    pub fn now(&self) -> GameTime {
        GameTime(self.seconds.floor() as i64)
    }

    pub fn calendar(&self) -> Calendar {
        self.land.calendar
    }

    /// Today's date as the player reads it: `3 Mar 1870`.
    pub fn date(&self) -> String {
        self.calendar().date(self.now()).to_string()
    }

    /// Runs everything up to a time in game seconds. Any amount of time may pass in one
    /// call, from a fraction of a second to years; a time in the past does nothing. Nor
    /// does any time pass while [`Simulation::waits_for_country`].
    pub fn advance(&mut self, seconds: f64) {
        if self.waits_for_country() {
            return;
        }
        while self.seconds < seconds {
            let boundary = ((self.seconds / STEP).floor() + 1.0) * STEP;
            // A train booked for seven leaves at seven, not at the next step after it.
            let booked = self.next_booked_moment().unwrap_or(f64::INFINITY);
            let to = boundary.min(seconds).min(booked);
            self.seconds = to;
            self.step(to);
        }
    }

    /// Runs everything for a span of game time from now.
    pub fn run_for(&mut self, span: Span) {
        let until = self.seconds + span.0 as f64;
        self.advance(until);
    }

    /// One step, ending at `to` seconds.
    fn step(&mut self, to: f64) {
        let now = GameTime(to.floor() as i64);
        self.square_land_funds();
        // Track ordered since the last step may have split open track.
        self.take_land_events(now);
        self.run_land(now);
        self.line.advance(to);
        self.trains_clear_snow();
        self.meter_trains(to);
        let entries = self.economy.ledger().entries().len();
        let stops: Vec<(TrainId, usize)> = self.services.iter().map(|(t, s)| (*t, s.next)).collect();
        self.drop_missed_turns(now);
        self.work_trains(now);
        if to.rem_euclid(STEP) == 0.0 {
            self.record_positions(now);
        }
        self.credit_trains(entries, &stops);
        while self.next_hour <= now {
            let hour = self.next_hour;
            self.hourly(hour);
            self.next_hour += Span::HOUR;
        }
    }

    /// Everything that is worked out by the hour rather than by the step.
    fn hourly(&mut self, now: GameTime) {
        self.run_weather(now);
        self.run_water(now);
        self.run_ventures(now);
        self.run_markets(now);
        self.watch_goods();
        self.work_out_trips(now);
        self.run_platforms();
        self.charge_hourly_costs();
        self.run_towns(now);
        let month_ends = self.next_month <= now;
        if month_ends {
            // Anything still being unloaded counts in the month it was unloaded in.
            let entries = self.economy.ledger().entries().len();
            self.flush_deliveries(now);
            self.credit_trains(entries, &[]);
            self.charge_monthly_costs();
        }
        let entries = self.economy.ledger().entries().len();
        self.run_economy(now);
        while self.next_month <= now {
            let month = self.next_month;
            self.dock_mail_pay(month, entries);
            self.close_markets_month();
            self.turn_records(month);
            self.judge_plant(month);
            self.month_report(month);
            self.book_people(month);
            self.check_solvency(month);
            self.expire_aid();
            let date = self.calendar().date(month);
            if date.month == 1 {
                self.charge_taxes(date.year - 1);
                self.country_new_year(date.year);
            }
            self.land_office_month(month);
            self.look_over_structures(month);
            self.strikes_new_month(month);
            self.water_new_month(month);
            self.woods_new_month();
            self.next_month = self.calendar().next_month_start(month);
        }
        self.run_land_office(now);
    }

    /// Construction: the land crate's hours, its spending squared with the ledger, and
    /// new track handed to the railway.
    fn run_land(&mut self, now: GameTime) {
        if self.land.now + Span::HOUR > now {
            return;
        }
        let idle = !self.land.jobs.iter().any(|j| j.is_ordered());
        self.mark_possession();
        self.land.advance_under(now, &self.climate);
        if idle {
            self.feed_idle_gangs();
        } else {
            self.lay_hewn_sleepers();
            self.square_land_funds();
        }
        self.take_land_events(now);
        if self.line.sync(&self.land) {
            self.work_out_all_legs();
            self.redraw_and_tell(&[]);
        }
        for note in std::mem::take(&mut self.line.notes) {
            self.note(note);
        }
    }

    /// Carries changes just made to the land's track into the railway now rather than
    /// at the next step: chiefly a switch put in part-way along open track, which splits
    /// it. Advancing time does this anyway.
    pub fn take_up_track(&mut self) {
        let now = self.now();
        self.take_land_events(now);
        if self.line.sync(&self.land) {
            self.work_out_all_legs();
            self.redraw_and_tell(&[]);
        }
        for note in std::mem::take(&mut self.line.notes) {
            self.note(note);
        }
    }

    /// Acts on what the land has reported, in order: splits carried into the railway
    /// and the stations on it, opened track logged and reported.
    fn take_land_events(&mut self, now: GameTime) {
        let events = std::mem::take(&mut self.land.events);
        let mut split = false;
        for event in &events {
            match *event {
                logistically_land::Event::Opened(edge) => {
                    self.strikes.line_changed();
                    if self.country_record.is_some() {
                        self.dealings.openings.push(edge);
                    }
                    if let Some(e) = self.land.track.edge(edge) {
                        let length = e.segment.length;
                        let hewn = self.railway_felled(edge).map_or_else(String::new, |words| format!(" {words}"));
                        self.note(format!("Track opened: {length:.0} m more of line.{hewn}"));
                        let _ = self.economy.report_track_built(PLAYER, length / 1000.0, now);
                    }
                }
                logistically_land::Event::Split { edge, at, second, node, .. } => {
                    self.line.split(edge, at, second, node);
                    self.strikes.follow_split(edge, at, second);
                    self.upkeep.follow_split(edge, at, second);
                    self.dealings.follow_split(edge, second);
                    if let (Some(first), Some(second)) = (self.line.rail_edge(edge), self.line.rail_edge(second)) {
                        self.weather.follow_split(first, second);
                        split = true;
                    }
                    for station in &mut self.stations {
                        station.follow_split(edge, at, second);
                    }
                }
                // Materials at the railhead are not carried yet: the land's supply rule
                // is off, so these do not happen.
                logistically_land::Event::Started(_) => self.told_gangs_idle = false,
                logistically_land::Event::Stalled { .. }
                | logistically_land::Event::Resumed(_) => {}
            }
        }
        self.land_events.extend(events);
        for news in self.land.take_project_news() {
            let (project, what) = match news {
                logistically_land::ProjectNews::Started(id) => (id, "Work ordered on"),
                logistically_land::ProjectNews::Finished(id) => (id, "Finished"),
            };
            if let Some(name) = self.land.project(project).map(|p| p.name().to_string()) {
                self.note(format!("{what} {name}."));
            }
            if matches!(news, logistically_land::ProjectNews::Started(_)) {
                self.tell_of_closed_ground(project);
            }
        }
        // Running times are kept by stretch of track, and those have changed.
        if split {
            self.work_out_all_legs();
            self.redraw_and_tell(&[]);
        }
        self.look_over_line();
    }

    /// How the track on order is expected to go: when each piece starts and opens, which
    /// gang works where, what holds it up and what it will cost, if the sky does what it
    /// usually does at that time of year. It looks no further than `until`. It takes some
    /// milliseconds: ask when a panel opens or once an hour, not every frame.
    pub fn construction_forecast(&self, until: GameTime) -> logistically_land::Forecast {
        self.land.forecast(until, &self.climate.usual())
    }

    /// The same as if these planned projects were started now.
    pub fn construction_forecast_with(
        &self,
        planned: &[logistically_land::ProjectId],
        until: GameTime,
    ) -> logistically_land::Forecast {
        self.land.forecast_with(planned, until, &self.climate.usual())
    }

    /// What a project would take, in time, money and materials, if it were started now under
    /// the usual weather for the time of year. None if there is no such project. It takes
    /// some milliseconds: ask when the plan changes, not every frame.
    pub fn estimate_project(&self, project: logistically_land::ProjectId) -> Option<logistically_land::Estimate> {
        self.land.estimate(project, &self.climate.usual())
    }

    /// Orders a planned project. The estimate the land keeps, to compare with what it comes
    /// to, is made under the usual weather too, for that is all anybody could know of the
    /// days to come. False if there is no such project, it has nothing in it, it has
    /// started already, no gang is assigned to it, or the game waits for its country.
    pub fn start_project(&mut self, project: logistically_land::ProjectId) -> bool {
        if self.waits_for_country() {
            return false;
        }
        let started = self.land.start_project(project, &self.climate.usual());
        if started {
            self.mark_possession();
        }
        started
    }

    /// Hands out a new party id: a business, its promoters, a town's people.
    pub(crate) fn new_party(&mut self) -> PartyId {
        let party = PartyId(self.next_party);
        self.next_party += 1;
        party
    }

    pub(crate) fn note(&mut self, text: impl Into<String>) {
        let time = self.now();
        self.log.push(LogLine { time, text: text.into() });
    }

    /// Everything that has happened, oldest first.
    pub fn log(&self) -> &[LogLine] {
        &self.log
    }

    /// What has happened since the log was `seen` lines long.
    pub fn log_since(&self, seen: usize) -> &[LogLine] {
        &self.log[seen.min(self.log.len())..]
    }

    /// A commodity by its key.
    pub fn commodity(&self, key: &str) -> Option<CommodityId> {
        self.catalog.id(key)
    }

    pub(crate) fn site(&self, id: SiteId) -> &map::Site {
        &self.sites[id.index()]
    }

    pub(crate) fn site_at(&self, id: SiteId) -> DVec2 {
        self.sites[id.index()].at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_only_runs_forwards() {
        let mut sim = Simulation::new(1870, 1870);
        sim.advance(3600.5);
        sim.advance(100.0);
        assert_eq!(sim.seconds(), 3600.5);
        assert_eq!(sim.land.now, GameTime(3600));
    }
}
