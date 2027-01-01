//! People: the jobs every employer posts, the towns' monthly step, migrants getting
//! where they want to go, travellers and mail on the platforms, and company towns.
use crate::map::SiteKind;
use crate::trains::Phase;
use crate::{Outcome, PLAYER, Refusal, Simulation, TerminalId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use logistically_core::{GameTime, Money, PartyId, SiteId, TownId};
use logistically_economy::Category;
use logistically_towns::tuning as town_tuning;
use logistically_towns::{
    Commute, CompanyTerms, CompanyTownSpec, Inputs, JobPosting, MigrationDemand, Origin, P2, TownConditions, TownEvent,
};

/// The farms and trades round a town, as an employer.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct Hinterland {
    pub site: SiteId,
    pub town: TownId,
    pub openings: [u32; 2],
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct People {
    pub hinterland: Vec<Hinterland>,
    /// Daily trips by passenger train from towns to sites, as last worked out.
    pub commutes: Vec<Commute>,
    /// People from off the map who want to settle in each town and are coming by the
    /// railway's passenger trains from home, as of the towns' last month.
    pub bound_for: BTreeMap<TownId, f64>,
    /// The post office, as a party, and whether the railway carries the mail.
    pub post_office: Option<PartyId>,
    pub carries_mail: bool,
    /// Since when it has carried it.
    pub mail_since: Option<GameTime>,
    /// When the towns were last brought up to date.
    pub last_day: Option<GameTime>,
}

impl People {
    pub fn commute_minutes(&self, town: TownId, site: SiteId) -> Option<f64> {
        self.commutes
            .iter()
            .filter(|c| c.town == town && c.site == site && c.minutes <= town_tuning::MAX_COMMUTE_MINUTES)
            .map(|c| c.minutes)
            .min_by(f64::total_cmp)
    }
}

fn p2(v: glam::DVec2) -> P2 {
    P2::new(v.x, v.y)
}

impl Simulation {
    /// Terminals each service calls at, and whether it carries passengers.
    fn routes(&self) -> Vec<(Vec<TerminalId>, bool)> {
        self.services
            .values()
            .map(|s| {
                let passengers = s.stops.iter().any(|stop| stop.load.contains(&self.passengers));
                (s.stops.iter().map(|stop| stop.terminal).collect(), passengers)
            })
            .collect()
    }

    /// Whether a passenger service calls at both terminals.
    pub(crate) fn passenger_link(&self, a: TerminalId, b: TerminalId) -> bool {
        self.routes().iter().any(|(stops, passengers)| *passengers && stops.contains(&a) && stops.contains(&b))
    }

    /// Whether a train of any kind goes between a works' terminal and another: the company
    /// brings the people it houses beside a works out on its own goods trains.
    pub(crate) fn train_to_works(&self, works: SiteId, from: Option<TerminalId>) -> bool {
        let (Some(from), Some(to)) = (from, self.station_serving(works)) else { return false };
        self.routes().iter().any(|(stops, _)| stops.contains(&from) && stops.contains(&to))
    }

    /// The terminal serving a town, if any.
    pub(crate) fn station_of(&self, town: TownId) -> Option<TerminalId> {
        self.stations.iter().position(|s| s.town == Some(town)).map(|i| TerminalId(i as u32))
    }

    fn jobs(&self) -> Vec<JobPosting> {
        let mut jobs = Vec::new();
        let wage = self.rules.wage();
        let floor = [
            Money::dollars(town_tuning::RESERVATION_WAGE_UNSKILLED),
            Money::dollars(town_tuning::RESERVATION_WAGE_SKILLED),
        ];
        for h in &self.people.hinterland {
            if self.towns.town(h.town).is_some_and(|t| !t.abandoned) {
                jobs.push(JobPosting { site: h.site, at: p2(self.site_at(h.site)), openings: h.openings, wage: floor });
            }
        }
        for (v, venture) in self.ventures.iter().enumerate() {
            if venture.works.is_none() {
                continue;
            }
            let workers = f64::from(self.workers_wanted(v));
            let skilled = (workers * self.rules.skilled_share).round();
            jobs.push(JobPosting {
                site: venture.site,
                at: p2(self.site_at(venture.site)),
                openings: [(workers - skilled) as u32, skilled as u32],
                wage,
            });
        }
        let railway = [Money::dollars(self.rules.railway_wage), Money::dollars(self.rules.railway_wage * 1.4)];
        let trains = self.line.railway.trains().count() as u32;
        let depot = self.rules.depot_staff + self.rules.depot_staff_per_train * trains;
        jobs.push(JobPosting { site: self.depot, at: p2(self.site_at(self.depot)), openings: [depot, 0], wage: railway });
        for (i, station) in self.stations.iter().enumerate() {
            let crew = self.handling.workers_needed(TerminalId(i as u32)).unwrap_or(0);
            if crew > 0 {
                jobs.push(JobPosting { site: station.site, at: p2(station.at), openings: [crew, 0], wage: railway });
            }
        }
        jobs
    }

    /// Daily journeys passenger trains make possible: from a town with a station to any
    /// site within walking distance of another station on the same service.
    fn commutes(&self) -> Vec<Commute> {
        let walk = town_tuning::WALK_RADIUS_M;
        let mut out = Vec::new();
        for (stops, passengers) in self.routes() {
            if !passengers {
                continue;
            }
            for &a in &stops {
                let Some(town) = self.stations[a.index()].town else {
                    continue;
                };
                for &b in &stops {
                    if a == b {
                        continue;
                    }
                    let (from, to) = (self.stations[a.index()].at, self.stations[b.index()].at);
                    let minutes = self.rules.commute_overhead + from.distance(to) / self.rules.commute_speed / 60.0;
                    for (i, site) in self.sites.iter().enumerate() {
                        if site.at.distance(to) <= walk && !matches!(site.kind, SiteKind::Market(_)) {
                            out.push(Commute { town, site: SiteId(i as u32), minutes });
                        }
                    }
                }
            }
        }
        out
    }

    fn conditions(&self) -> Vec<TownConditions> {
        let routes = self.routes();
        let mut out = Vec::new();
        for (i, station) in self.stations.iter().enumerate() {
            let Some(town) = station.town else {
                continue;
            };
            let t = TerminalId(i as u32);
            let mut service: f64 = 0.0;
            // Each service counts by how well it can be relied on: goods trains by how
            // often anything calls, passenger trains by how easy they make a journey.
            let (regular, ease) = (self.regularity(t), self.ease_of_travel(town));
            for (stops, passengers) in &routes {
                if stops.contains(&t) {
                    service += self.rules.freight_service * regular;
                    if *passengers {
                        service += self.rules.passenger_service * ease;
                    }
                }
            }
            if service > 0.0 {
                // What wagons bring any town, and what the trains bring this one.
                let goods = town_tuning::DEFAULT_GOODS + (1.0 - town_tuning::DEFAULT_GOODS) * self.town_supplied(town);
                out.push(TownConditions { town, service: service.min(1.0), goods });
            }
        }
        out
    }

    /// The towns' day: once a month by their own clock, they match workers to jobs,
    /// plan who wants to move, grow and build.
    pub(crate) fn run_towns(&mut self, now: GameTime) {
        if self.people.last_day.is_some_and(|d| now - d < logistically_core::Span::DAY) {
            return;
        }
        self.people.last_day = Some(now);
        let jobs = self.jobs();
        self.people.commutes = self.commutes();
        let conditions = self.conditions();
        let inputs = Inputs { jobs: &jobs, commutes: &self.people.commutes, conditions: &conditions };
        let report = match self.towns.advance(now, &inputs, &self.land.terrain) {
            Ok(report) => report,
            Err(error) => {
                self.note(format!("The towns could not be brought up to date: {error:?}"));
                return;
            }
        };
        if report.months > 0 {
            let demand = self.held_to_water(&report.migration);
            self.migrate(&demand);
        }
        for event in self.towns.take_events() {
            self.town_event(event);
        }
        self.take_in_settlements();
        self.water_newcomers();
        self.keep_plots_clear();
    }

    /// Moves people who want to move, as far as there is a way: home lies on the line
    /// to the outside world; passenger trains carry them on from there; elsewhere some
    /// make their own way by road each month.
    fn migrate(&mut self, demand: &[MigrationDemand]) {
        self.people.bound_for.clear();
        let home = self.home_town;
        let home_station = self.station_of(home);
        for d in demand {
            if d.people == 0 {
                continue;
            }
            let Some(to) = self.towns.town(d.to).map(|t| glam::DVec2::new(t.centre().x, t.centre().z)) else {
                continue;
            };
            let to_station = self.station_of(d.to);
            let works = self.towns.town(d.to).and_then(|t| t.housed_for());
            let brought = |from| works.is_some_and(|w| self.train_to_works(w, from));
            let from_home = brought(home_station);
            match d.from {
                Origin::OffMap if d.to == home => {
                    let _ = self.towns.arrive(home, Origin::OffMap, d.people);
                }
                Origin::OffMap => {
                    let by_train = matches!((home_station, to_station), (Some(a), Some(b)) if self.passenger_link(a, b));
                    if from_home {
                        let _ = self.towns.arrive(d.to, Origin::OffMap, d.people);
                    } else if by_train {
                        self.people.bound_for.insert(d.to, f64::from(d.people));
                    } else if to.distance(self.land.home) <= self.rules.road_reach {
                        let n = (f64::from(d.people) * self.rules.road_share).round() as u32;
                        if n > 0 {
                            let _ = self.towns.arrive(d.to, Origin::OffMap, n);
                        }
                    }
                }
                Origin::Town(from) => {
                    let Some(at) = self.towns.town(from).map(|t| glam::DVec2::new(t.centre().x, t.centre().z)) else {
                        continue;
                    };
                    let by_train = matches!((self.station_of(from), to_station), (Some(a), Some(b)) if self.passenger_link(a, b));
                    let n = if by_train || brought(self.station_of(from)) {
                        d.people
                    } else if at.distance(to) <= self.rules.road_reach {
                        (f64::from(d.people) * self.rules.road_share).round() as u32
                    } else {
                        0
                    };
                    let moved = self.towns.board(from, n).unwrap_or(0);
                    if moved > 0 {
                        let _ = self.towns.arrive(d.to, Origin::Town(from), moved);
                    }
                    // Company houses the road leaves empty are filled by hands from beyond
                    // the map, who come by home and out on the company's train.
                    if n < d.people && from_home {
                        let _ = self.towns.arrive(d.to, Origin::OffMap, d.people - n);
                    }
                }
            }
        }
    }

    pub(crate) fn town_event(&mut self, event: TownEvent) {
        self.plot_sold(&event);
        match event {
            TownEvent::CompanyIncome { owner, rent, store, .. } if owner == PLAYER => {
                let _ = self.economy.book(None, Some(PLAYER), rent + store, Category::Operating);
                self.sync_land_funds();
            }
            TownEvent::AdditionPlatted { town, plots, .. } if plots > 0 && self.station_of(town).is_some() => {
                let name = self.towns.town(town).map_or_else(String::new, |t| t.name.clone());
                self.note(format!("{name} has grown enough to plat {plots} more lots."));
            }
            TownEvent::Strike { town, .. } => {
                let name = self.towns.town(town).map_or_else(String::new, |t| t.name.clone());
                self.note(format!("The workers housed at {name} are on strike."));
            }
            TownEvent::TownAbandoned { town } => {
                let name = self.towns.town(town).map_or_else(String::new, |t| t.name.clone());
                self.note(format!("{name} has been abandoned."));
            }
            _ => {}
        }
    }

    /// Room left for people or mail waiting to leave. What arrives is set down in the
    /// same place before it goes into town, so part of it is kept clear: a platform
    /// crowded to its edge would keep everyone on the train.
    fn room_to_wait(&self, store: logistically_core::StockId) -> f64 {
        let stock = self.stocks.get(store);
        (stock.capacity * (1.0 - self.rules.platform_kept_clear) - stock.quantity).max(0.0)
    }

    /// Travellers and mail turning up at platforms and post offices, by the hour.
    pub(crate) fn run_platforms(&mut self) {
        // Nobody comes down to the station in the night.
        let (from, until) = (self.rules.travel_from, self.rules.travel_until);
        let hour = self.calendar().time_of_day(self.now()).as_hours();
        let awake = if (from..until).contains(&hour) { 24.0 / (until - from) } else { 0.0 };
        let hours = self.rules.days_per_month * 24.0;
        let kept = self.mail_kept_lately();
        let home_station = self.station_of(self.home_town);
        for i in 0..self.stations.len() {
            let t = TerminalId(i as u32);
            let Some(town) = self.stations[i].town else {
                continue;
            };
            let population = self.towns.town(town).map_or(0.0, |t| t.population());
            if let Some(platform) = self.stations[i].store_for(self.passengers)
                && self.routes().iter().any(|(stops, passengers)| *passengers && stops.contains(&t))
            {
                let mut people = self.journeys_from(town) * awake / hours;
                if Some(t) == home_station {
                    let coming: f64 = self
                        .people
                        .bound_for
                        .iter()
                        .filter(|(to, _)| self.station_of(**to).is_some_and(|b| self.passenger_link(t, b)))
                        .map(|(_, n)| *n)
                        .sum();
                    people += coming * awake / hours;
                }
                let put = self.stocks.put(platform, people.min(self.room_to_wait(platform)));
                crate::Tally::add(&mut self.tally.came, self.passengers, put);
            }
            if self.people.carries_mail
                && let Some(bags) = self.stations[i].store_for(self.mail)
            {
                // Letters go by the stage when the train cannot be relied on.
                let by_stage = self.rules.mail_by_stage * (1.0 - kept);
                let tonnes = population * self.rules.mail_per_person_month * (1.0 - by_stage) / hours;
                let put = self.stocks.put(bags, tonnes.min(self.room_to_wait(bags)));
                crate::Tally::add(&mut self.tally.came, self.mail, put);
            }
        }
    }

    /// What travellers who came from these places owe at a terminal.
    pub(crate) fn fares_of(&self, terminal: TerminalId, origins: &[(SiteId, f64)], people: f64) -> Money {
        if self.country_record.is_none() {
            return Money::dollars(people * self.rules.fare);
        }
        let from = |site: SiteId| self.stations.iter().position(|s| s.site == site).map(|i| TerminalId(i as u32));
        let fare = |site: SiteId| match from(site).filter(|f| *f != terminal) {
            Some(from) => self.fare_between(from, terminal),
            None => self.rules.fare,
        };
        Money::dollars(origins.iter().map(|(site, n)| n * fare(*site)).sum())
    }

    /// Travellers got off at a terminal: they pay their fares, and any coming to settle
    /// in its town do so.
    pub(crate) fn passengers_arrived(&mut self, terminal: TerminalId, people: f64, fares: Money) {
        let _ = self.economy.book(None, Some(PLAYER), fares, Category::Fares);
        let site = self.stations[terminal.index()].site;
        self.record(crate::finance::About::Site(site), Category::Fares, fares);
        self.sync_land_funds();
        let Some(town) = self.stations[terminal.index()].town else {
            return;
        };
        let Some(waiting) = self.people.bound_for.get_mut(&town) else {
            return;
        };
        let settle = people.min(*waiting).floor();
        if settle >= 1.0 {
            *waiting -= settle;
            let _ = self.towns.arrive(town, Origin::OffMap, settle as u32);
        }
    }

    /// What so many company houses and their store cost to build.
    pub fn company_town_cost(&self, houses: u32) -> Money {
        Money::dollars(town_tuning::COMPANY_HOUSE_COST * f64::from(houses) + town_tuning::COMPANY_STORE_COST)
    }

    /// Builds company housing beside a works: houses and a company store, owned by the
    /// railway, renting to the works' hands. People come to live in them for the jobs.
    pub fn build_company_town(&mut self, works: SiteId, houses: u32) -> Outcome<TownId> {
        let Some(site) = self.sites.get(works.index()) else {
            return Err(Refusal::new("There is no such site."));
        };
        if !matches!(site.kind, SiteKind::Works(_)) {
            return Err(Refusal::new("Company housing goes beside a works."));
        }
        if houses == 0 {
            return Err(Refusal::new("Build at least one house."));
        }
        self.can_pay(self.company_town_cost(houses))?;
        let across = glam::DVec2::new(-site.heading.sin(), site.heading.cos());
        let at = site.at + across * (site.half.y + 120.0);
        let spec = CompanyTownSpec {
            name: format!("{} housing", site.name),
            employer: works,
            owner: PLAYER,
            at: p2(at),
            heading: site.heading,
            houses,
            terms: CompanyTerms { rent: Money::dollars(self.rules.company_rent), store: true, store_markup: 0.1 },
        };
        let town = self
            .towns
            .open_company_town(&spec, &self.land.terrain, self.now())
            .map_err(|e| Refusal::new(format!("The houses could not be built there: {e:?}")))?;
        self.keep_plots_clear();
        let mut paid = Money::ZERO;
        for event in self.towns.take_events() {
            if let TownEvent::CompanyHousingBuilt { cost, .. } = event {
                paid += cost;
            }
        }
        self.charge(paid, Category::Capital);
        let name = spec.name.clone();
        self.add_site(name.clone(), at, glam::DVec2::new(60.0, 30.0), spec.heading, SiteKind::Market(town));
        self.open_ground();
        self.note(format!("Built {name}: {houses} company houses and a store, for {paid}."));
        Ok(town)
    }

    /// Mail carried between the towns the railway serves, for the post office.
    pub(crate) fn open_post_office(&mut self) {
        let party = self.new_party();
        self.people.post_office = Some(party);
        let _ = self.economy.add_public_body(logistically_economy::PublicBody {
            party,
            name: "Post Office".into(),
            site: None,
            budget: Money::dollars(self.rules.mail_subsidy * f64::from(self.rules.mail_months) * 2.0),
            pays_on_arrival_only: false,
        });
    }

    /// Whether a train on a service is working at a terminal now.
    pub(crate) fn standing_at(&self, train: logistically_core::TrainId) -> Option<TerminalId> {
        let service = self.services.get(&train)?;
        (service.phase != Phase::Travelling).then(|| service.stops[service.next].terminal)
    }
}
