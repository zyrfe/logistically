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
//! - `ventures`: businesses and their works: founding, building, staffing, producing.
//! - `people`: towns, jobs, migration, passengers and mail.
//! - `money`: the player's one account, and deals with businesses and public bodies.
//! - `finance`: running costs by kind, credit and loans, solvency and receivership,
//!   statements and the accounts of trains, sites and the line.
//! - `aid`: offers of aid from towns that want the line.
//! - `land`: the company's town lots: holding, listing, selling and buying them.
//! - [`views`]: plain data for the map and its panels.
mod aid;
mod finance;
mod land;
pub mod line;
mod map;
mod money;
mod people;
mod plan;
pub mod rules;
mod stations;
mod trains;
mod ventures;
pub mod views;

pub use aid::{AidState, AidView};
pub use finance::{
    AccountLine, AccountView, BondView, CreditView, LoanView, Standing, StatementLine, StatementView, category_label,
};
pub use land::{LandView, LotView, TownLandView};
pub use line::Line;
pub use rules::Rules;
pub use money::Answer;
pub use stations::TerminalId;
pub use trains::{Bought, Stop};
pub use logistically_rail::CutId;
pub use logistically_core::{CommodityId, GameTime, Money, SiteId, TownId, TrainId, VehicleId};
pub use logistically_economy::{Category, DealId, LoanId, ProposalId};
pub use logistically_towns::PlotId;
pub use views::*;

use glam::DVec2;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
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
#[derive(Clone, PartialEq, Debug)]
pub struct LogLine {
    pub time: GameTime,
    pub text: String,
}

/// How much of each commodity has entered and left the simulation, so what is inside
/// can be checked against it. Indexed by commodity id.
#[derive(Clone, Debug, Default)]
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

pub struct Simulation {
    /// Terrain, track, construction and the company's crews and spoil.
    pub land: logistically_land::World,
    /// The railway on the open track: trains, wagons, signals.
    pub line: Line,
    /// Every commodity in the game: the industry crate's, with travellers and mail.
    pub catalog: Catalog,
    pub industry: IndustryData,
    /// Every stock of cargo at rest, whoever owns the place it rests in.
    pub stocks: Stocks,
    pub handling: HandlingWorld,
    pub economy: Economy,
    pub towns: Towns,
    pub rules: Rules,
    pub(crate) sites: Vec<map::Site>,
    pub(crate) stations: Vec<stations::Station>,
    pub(crate) ventures: Vec<ventures::Venture>,
    pub(crate) services: BTreeMap<TrainId, trains::Service>,
    pub(crate) waybills: HashMap<VehicleId, Vec<trains::Waybill>>,
    pub(crate) deliveries: Vec<logistically_economy::Delivery>,
    pub(crate) couplings: HashMap<TrainId, CutId>,
    /// What has left each terminal by train at least once.
    pub(crate) first_loads: HashSet<(TerminalId, CommodityId)>,
    pub(crate) people: people::People,
    pub(crate) tally: Tally,
    pub(crate) rng: Rng,
    pub(crate) next_party: u32,
    pub(crate) passengers: CommodityId,
    pub(crate) mail: CommodityId,
    /// Where the company began: the home town, its market and the railway's depot.
    pub(crate) home_town: TownId,
    pub(crate) depot: SiteId,
    pub(crate) finance: finance::Finance,
    pub(crate) aid: Vec<aid::AidOffer>,
    /// Money from each sale of the company's town lots (positive) and paid for lots it
    /// bought (negative), by town.
    pub(crate) land_sales: Vec<(TownId, Money)>,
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
    /// A new game: the land from `seed`, its towns, deposits and prospects laid out
    /// from the same seed, and the company with its starting track and train.
    pub fn new(seed: u32, start_year: i32) -> Self {
        Self::with_seed(logistically_land::World::new(seed, start_year), u64::from(seed))
    }

    /// A simulation of a land that already exists, taken up at its current time. Given
    /// the seed the land was made from, the towns and works are where [`Simulation::new`]
    /// would put them.
    pub fn on(land: logistically_land::World, seed: u32) -> Self {
        Self::with_seed(land, u64::from(seed))
    }

    fn with_seed(mut land: logistically_land::World, seed: u64) -> Self {
        let rules = Rules::default();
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
        let now = land.now;
        let year = land.calendar.date(now).year;
        let kinds = rules.stock.iter().map(|k| k.vehicle_kind()).collect();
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
        let mut sim = Simulation {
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
            waybills: HashMap::new(),
            deliveries: Vec::new(),
            couplings: HashMap::new(),
            first_loads: HashSet::new(),
            people: people::People::default(),
            tally: Tally::default(),
            rng,
            next_party: PLAYER.0 + 1,
            passengers,
            mail,
            home_town: TownId(0),
            depot: SiteId(0),
            finance: finance::Finance { metered_to: now.0 as f64, ..finance::Finance::default() },
            aid: Vec::new(),
            land_sales: Vec::new(),
            log: Vec::new(),
            seconds: now.0 as f64,
            next_hour: GameTime(now.0 - now.0.rem_euclid(3600)) + Span::HOUR,
            next_month: Calendar::new(year).next_month_start(now),
        };
        sim.next_month = sim.calendar().next_month_start(now);
        sim.open_post_office();
        sim.lay_out_map();
        sim.post_aid_offers();
        sim.economy.refresh_offers(&ventures::NoOtherTransport);
        sim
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
    /// call, from a fraction of a second to years; a time in the past does nothing.
    pub fn advance(&mut self, seconds: f64) {
        while self.seconds < seconds {
            let boundary = ((self.seconds / STEP).floor() + 1.0) * STEP;
            let to = boundary.min(seconds);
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
        self.meter_trains(to);
        let entries = self.economy.ledger().entries().len();
        let stops: Vec<(TrainId, usize)> = self.services.iter().map(|(t, s)| (*t, s.next)).collect();
        self.work_trains(now);
        self.credit_trains(entries, &stops);
        while self.next_hour <= now {
            let hour = self.next_hour;
            self.hourly(hour);
            self.next_hour += Span::HOUR;
        }
    }

    /// Everything that is worked out by the hour rather than by the step.
    fn hourly(&mut self, now: GameTime) {
        self.run_ventures(now);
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
        self.run_economy(now);
        while self.next_month <= now {
            let month = self.next_month;
            self.month_report(month);
            self.check_solvency(month);
            self.expire_aid();
            self.next_month = self.calendar().next_month_start(month);
        }
    }

    /// Construction: the land crate's hours, its spending squared with the ledger, and
    /// new track handed to the railway.
    fn run_land(&mut self, now: GameTime) {
        if self.land.now + Span::HOUR > now {
            return;
        }
        self.land.advance(now);
        self.square_land_funds();
        self.take_land_events(now);
        self.line.sync(&self.land);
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
        self.line.sync(&self.land);
        for note in std::mem::take(&mut self.line.notes) {
            self.note(note);
        }
    }

    /// Acts on what the land has reported, in order: splits carried into the railway
    /// and the stations on it, opened track logged and reported.
    fn take_land_events(&mut self, now: GameTime) {
        let events = std::mem::take(&mut self.land.events);
        for event in &events {
            match *event {
                logistically_land::Event::Opened(edge) => {
                    if let Some(e) = self.land.track.edge(edge) {
                        let length = e.segment.length;
                        self.note(format!("Track opened: {length:.0} m more of line."));
                        let _ = self.economy.report_track_built(PLAYER, length / 1000.0, now);
                    }
                }
                logistically_land::Event::Split { edge, at, second, node, .. } => {
                    self.line.split(edge, at, second, node);
                    for station in &mut self.stations {
                        station.follow_split(edge, at, second);
                    }
                }
                // Materials at the railhead are not carried yet: the land's supply rule
                // is off, so these do not happen.
                logistically_land::Event::Started(_)
                | logistically_land::Event::Stalled { .. }
                | logistically_land::Event::Resumed(_) => {}
            }
        }
        self.land_events.extend(events);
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
