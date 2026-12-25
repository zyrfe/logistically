//! The service the railway gives: how often trains call at a place, the room they had for
//! what was waiting, how long goods stood, how well the trains kept their times, and what
//! a journey between two towns costs a traveller in time. These are what people, the post
//! office and the owners of works go by (`people`, `plant`), and what the player is shown.
//!
//! A traveller weighs a journey in hours: getting to the station, the run, the fare as
//! hours of a labourer's pay, the gap between trains, and a night away if there is no
//! train back the same day. Each further train closes the gap by less than the one before,
//! which is why the second train of the day matters and the twelfth does not.
use crate::trains::{Stop, unit_name};
use crate::{Simulation, TerminalId};
use logistically_core::{CommodityId, GameTime, SiteId, Span, TownId, TrainId, VehicleId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// What a train had room for and took at a call.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct Offered {
    pub commodity: CommodityId,
    pub space: f64,
    pub loaded: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CallRecord {
    pub terminal: TerminalId,
    pub train: TrainId,
    pub left: GameTime,
    pub offered: Vec<Offered>,
}

/// Calls made and goods left standing, over the last few weeks.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct ServiceLog {
    pub calls: VecDeque<CallRecord>,
    /// Put aboard each train at the stop it is working.
    pub loading: BTreeMap<TrainId, Vec<(CommodityId, f64)>>,
    /// What stood at each place waiting for a train, on average over each day.
    pub standing: BTreeMap<(SiteId, CommodityId), VecDeque<f64>>,
    /// The sum of today's hours so far, and how many.
    pub today: BTreeMap<(SiteId, CommodityId), f64>,
    pub hours: u32,
    /// Journeys a month between towns, as worked out this day: from, to, and how many of
    /// `from`'s people go there and come back.
    pub trips: BTreeMap<(TownId, TownId), f64>,
    pub worked_out: Option<GameTime>,
}

/// How one good has been served at a place, over the last few weeks.
#[derive(Clone, PartialEq, Debug)]
pub struct GoodsServiceView {
    pub commodity: CommodityId,
    pub name: String,
    pub unit: &'static str,
    /// Brought for the trains to take, a week: what they took and what was left.
    pub tendered_a_week: f64,
    /// The room trains calling here had for it, a week.
    pub space_a_week: f64,
    pub carried_a_week: f64,
    /// Standing now, waiting for a train.
    pub standing: f64,
    /// Days it stood before a train took it, on average. `None` if none was taken.
    pub waited_days: Option<f64>,
    pub words: String,
}

/// The service at a works or a town.
#[derive(Clone, PartialEq, Debug)]
pub struct PlaceServiceView {
    pub site: SiteId,
    pub terminal: TerminalId,
    pub calls_a_week: f64,
    /// Of the last `days_seen` days, those on which a train called.
    pub days_served: u32,
    pub days_seen: u32,
    pub goods: Vec<GoodsServiceView>,
    /// The last booked turns of the trains that call here, together: how many were booked,
    /// left on time, left late, and did not run.
    pub booked: usize,
    pub on_time: usize,
    pub late: usize,
    pub dropped: usize,
    pub words: String,
}

/// Travelling from one town to another.
#[derive(Clone, PartialEq, Debug)]
pub struct PairServiceView {
    pub from: TownId,
    pub to: TownId,
    /// Trains a week at an hour people travel.
    pub trains_a_week: f64,
    /// They run to a timetable that people can go by.
    pub booked: bool,
    pub run: Span,
    /// Share of the days with a train on which one can go and be back the same day.
    pub same_day_return: f64,
    /// What the journey costs in time, everything counted, in hours; and how much of that
    /// is the gap between trains.
    pub journey_hours: f64,
    pub gap_hours: f64,
    /// People of `from` who go there and back in a month.
    pub trips_a_month: f64,
    /// The same if there were twice as many trains, evenly spread.
    pub trips_if_doubled: f64,
    pub words: String,
}

/// The mail this month.
#[derive(Clone, PartialEq, Debug)]
pub struct MailView {
    /// Days this month on which a mail train left, and days it should have by now, over
    /// all the post offices on the line.
    pub kept: f64,
    pub due: f64,
    /// Share of the contract's pay earned so far, 0 to 1.
    pub earned: f64,
    pub words: String,
}

/// A journey as a traveller weighs it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Journey {
    trains_a_week: f64,
    booked: bool,
    run: f64,
    return_share: f64,
    gap: f64,
    lateness: f64,
    /// Dollars.
    fare: f64,
    pub hours: f64,
}

/// A departure from one town and its arrival at another, in hours of a week.
#[derive(Clone, Copy, Debug)]
struct Run {
    left: f64,
    came: f64,
}

const DAY_HOURS: f64 = 24.0;
const WEEK_DAYS: f64 = 7.0;

impl Simulation {
    // ---- Keeping the record -------------------------------------------------------

    pub(crate) fn note_loaded(&mut self, train: TrainId, c: CommodityId, quantity: f64) {
        let list = self.service.loading.entry(train).or_default();
        match list.iter_mut().find(|(l, _)| *l == c) {
            Some((_, q)) => *q += quantity,
            None => list.push((c, quantity)),
        }
    }

    /// A train is leaving a stop: what it took there, and what more it could have.
    pub(crate) fn note_call(&mut self, train: TrainId, stop: &Stop, vehicles: &[VehicleId], now: GameTime) {
        let loaded = self.service.loading.remove(&train).unwrap_or_default();
        let offered = stop
            .load
            .iter()
            .map(|&c| {
                let took = loaded.iter().find(|(l, _)| *l == c).map_or(0.0, |(_, q)| *q);
                let railway = &self.line.railway;
                let room: f64 = vehicles.iter().filter_map(|v| Some(railway.vehicle(*v)?.hold.room_for(c, &self.catalog))).sum();
                let each = self.catalog.get(c).tonnes_per_unit;
                let pull = if each > 0.0 { (self.tonnage_left(train, c) / each).max(0.0) } else { f64::INFINITY };
                Offered { commodity: c, space: took + room.min(pull), loaded: took }
            })
            .collect();
        self.service.calls.push_back(CallRecord { terminal: stop.terminal, train, left: now, offered });
        let old = now + Span::days(-i64::from(self.rules.service_days));
        while self.service.calls.front().is_some_and(|c| c.left < old) {
            self.service.calls.pop_front();
        }
    }

    /// What stands at a place waiting for a train: at a works, in its own store and at its
    /// station; at a town, on the platform or in the mail room.
    fn standing_for(&self, site: SiteId, c: CommodityId) -> f64 {
        let at = |t: TerminalId| self.stations[t.index()].store_for(c).map_or(0.0, |s| self.stocks.get(s).quantity);
        match self.ventures.iter().find(|v| v.site == site) {
            Some(v) => {
                let own = v.works.as_ref().and_then(|w| w.stock(c)).map_or(0.0, |s| self.stocks.get(s).quantity);
                own + v.station.map_or(0.0, at)
            }
            None => self.terminal_of(site).map_or(0.0, at),
        }
    }

    /// Everything that is sent from somewhere: what each works makes, and the people and
    /// mail of each town with a station.
    fn sent_from(&self) -> Vec<(SiteId, CommodityId)> {
        let works = self.ventures.iter().filter(|v| v.works.is_some()).map(|v| (v.site, self.main_product(v)));
        let towns = self.stations.iter().filter_map(|s| s.town).flat_map(|t| {
            let market = self.market_of(t);
            [(market, self.passengers), (market, self.mail)]
        });
        works.chain(towns).collect()
    }

    pub(crate) fn main_product(&self, v: &crate::ventures::Venture) -> CommodityId {
        self.industry.recipes[v.recipe.index()].main_output()
    }

    /// Once an hour: what is standing, and at the day's end its average.
    pub(crate) fn watch_goods(&mut self) {
        for key in self.sent_from() {
            *self.service.today.entry(key).or_default() += self.standing_for(key.0, key.1);
        }
        self.service.hours += 1;
        if self.service.hours >= DAY_HOURS as u32 {
            let hours = f64::from(std::mem::take(&mut self.service.hours));
            for (key, sum) in std::mem::take(&mut self.service.today) {
                let days = self.service.standing.entry(key).or_default();
                days.push_back(sum / hours);
                while days.len() > self.rules.service_days as usize {
                    days.pop_front();
                }
            }
        }
    }

    // ---- What travellers go by ----------------------------------------------------

    /// How many days of calls there are to go by at a terminal: since the first of them,
    /// up to `most`.
    fn days_seen(&self, terminal: TerminalId, train: Option<TrainId>, most: f64) -> f64 {
        let first = self.service.calls.iter().find(|c| c.terminal == terminal && train.is_none_or(|t| t == c.train));
        first.map_or(0.0, |c| (self.now() - c.left).as_days().clamp(1.0, most))
    }

    /// The passenger trains from one terminal to another over a week, with whether they
    /// are booked. Unbooked trains are taken from the calls they made this last week.
    fn passenger_runs(&self, a: TerminalId, b: TerminalId) -> (Vec<Run>, bool, f64) {
        let mut runs = Vec::new();
        let mut all_booked = true;
        let mut lateness = 0.0;
        let mut trains = 0.0;
        let calendar = self.calendar();
        let now = self.now();
        for (&train, service) in &self.services {
            let stops = &service.stops;
            let carries = |s: &Stop| s.load.contains(&self.passengers);
            let Some(i) = stops.iter().position(|s| s.terminal == a && carries(s)) else {
                continue;
            };
            let count = stops.len();
            let Some(ahead) = (1..count).find(|k| stops[(i + k) % count].terminal == b) else {
                continue;
            };
            let Some(legs) = self.legs(train) else {
                continue;
            };
            // From leaving `a` to coming to `b`, and from the turn's beginning to leaving `a`.
            let way = |from: usize, legs_on: usize| -> i64 {
                (0..legs_on).map(|k| legs[(from + k) % count].run.0 + if k + 1 < legs_on { legs[(from + k) % count].stand.0 } else { 0 }).sum()
            };
            let run = way(i, ahead) as f64 / 3600.0;
            trains += 1.0;
            let week_hour = |t: GameTime| {
                let day = f64::from(calendar.weekday(t).index() as u32);
                day * DAY_HOURS + calendar.time_of_day(t).as_hours()
            };
            if let Some(booked) = &service.booked {
                for d in &booked.table.departures {
                    let Some(due) = calendar.next_on(now, d.days, d.at) else {
                        continue;
                    };
                    let calls = self.booked_calls(train, due);
                    let left = calls[i].booked_departure.unwrap_or(due);
                    let after = (left - due).as_hours();
                    let run = calls.get(i + ahead).and_then(|c| c.booked_arrival).map_or(run, |at| (at - left).as_hours());
                    for day in d.days.days() {
                        let left = f64::from(day.index() as u32) * DAY_HOURS + d.at.as_hours() + after;
                        runs.push(Run { left, came: left + run });
                    }
                }
                if let Some(p) = self.punctuality(service) {
                    let gap = self.waking_week() / f64::from(booked.table.turns_a_week().max(1));
                    lateness += p.average_late.as_hours().max(0.0) * self.rules.waiting_weighs + gap * p.dropped as f64 / p.booked.max(1) as f64;
                }
            } else {
                all_booked = false;
                let seen = self.days_seen(a, Some(train), WEEK_DAYS);
                let since = now + Span::days(-(WEEK_DAYS as i64));
                let calls = self.service.calls.iter().filter(|c| c.train == train && c.terminal == a && c.left >= since);
                let lefts: Vec<f64> = calls.map(|c| week_hour(c.left)).collect();
                // Less than a week to go by: the week is filled with days like those seen.
                let copies = if seen > 0.0 { (WEEK_DAYS / seen).floor().max(1.0) as usize } else { 0 };
                for k in 0..copies {
                    for &left in &lefts {
                        let left = (left + k as f64 * seen.ceil() * DAY_HOURS).rem_euclid(WEEK_DAYS * DAY_HOURS);
                        runs.push(Run { left, came: left + run });
                    }
                }
            }
        }
        (runs, all_booked, if trains > 0.0 { lateness / trains } else { 0.0 })
    }

    fn waking_week(&self) -> f64 {
        (self.rules.travel_until - self.rules.travel_from) * WEEK_DAYS
    }

    /// The journey from one town's station to another's, or `None` if no train takes it at
    /// an hour people travel.
    pub(crate) fn journey(&self, a: TerminalId, b: TerminalId) -> Option<Journey> {
        let (from, until) = (self.rules.travel_from, self.rules.travel_until);
        let awake = |r: &Run| {
            let (left, came) = (r.left.rem_euclid(DAY_HOURS), r.came.rem_euclid(DAY_HOURS));
            (from..=until).contains(&left) && (from..=until).contains(&came)
        };
        let (mut out, booked, lateness) = self.passenger_runs(a, b);
        out.retain(awake);
        if out.is_empty() {
            return None;
        }
        let (mut back, _, _) = self.passenger_runs(b, a);
        back.retain(awake);
        let day = |t: f64| (t / DAY_HOURS).floor() as i64;
        let days: BTreeSet<i64> = out.iter().map(|r| day(r.left)).collect();
        let returns = days
            .iter()
            .filter(|&&d| {
                let first = out.iter().filter(|r| day(r.left) == d && day(r.came) == d).map(|r| r.came).fold(f64::INFINITY, f64::min);
                back.iter().any(|r| day(r.left) == d && day(r.came) == d && r.left >= first + self.rules.errand_hours)
            })
            .count();
        // Gaps between trains, counting only the hours people travel in.
        let length = until - from;
        let mut times: Vec<f64> = out.iter().map(|r| day(r.left) as f64 * length + (r.left.rem_euclid(DAY_HOURS) - from)).collect();
        times.sort_by(f64::total_cmp);
        let week = self.waking_week();
        let gaps = times.iter().zip(times.iter().cycle().skip(1)).map(|(a, b)| if b > a { b - a } else { b - a + week });
        // Someone wanting to go at any hour finds themselves in a long gap oftener than a
        // short one.
        let gap = if times.len() == 1 { week } else { gaps.map(|g| g * g).sum::<f64>() / week };
        let mut journey = Journey {
            trains_a_week: times.len() as f64,
            booked,
            run: out.iter().map(|r| r.came - r.left).sum::<f64>() / out.len() as f64,
            return_share: returns as f64 / days.len() as f64,
            gap,
            lateness,
            fare: self.fare_between(a, b),
            hours: 0.0,
        };
        journey.hours = self.weigh(&journey);
        Some(journey)
    }

    /// What a journey costs a traveller, in hours.
    fn weigh(&self, j: &Journey) -> f64 {
        let r = &self.rules;
        let gap = j.gap * if j.booked { r.booked_gap_weighs } else { r.unbooked_gap_weighs };
        r.station_hours + j.run + j.fare / r.hour_worth + gap + j.lateness + r.night_away_hours * (1.0 - j.return_share)
    }

    /// People of one town who go to another and back in a month, on a journey like this.
    fn trips(&self, from: TownId, to: TownId, journey: &Journey) -> f64 {
        let r = &self.rules;
        let people = |t| self.towns.town(t).map_or(0.0, |t| t.population());
        let draw = people(to) / (people(to) + r.town_draws_half);
        let ease = (r.journey_usual / self.weigh(journey)).powf(r.journey_elasticity).min(r.trips_most);
        people(from) * r.trips_per_person_month * draw * ease
    }

    /// Works out how many people want to go where, once a day.
    pub(crate) fn work_out_trips(&mut self, now: GameTime) {
        if self.service.worked_out.is_some_and(|t| now - t < Span::DAY) {
            return;
        }
        self.service.worked_out = Some(now);
        let mut trips = BTreeMap::new();
        for (from, to) in self.linked_towns() {
            if let (Some(a), Some(b)) = (self.station_of(from), self.station_of(to))
                && let Some(journey) = self.journey(a, b)
            {
                trips.insert((from, to), self.trips(from, to, &journey));
            }
        }
        self.service.trips = trips;
    }

    /// Every pair of towns a passenger train links, both ways round.
    fn linked_towns(&self) -> BTreeSet<(TownId, TownId)> {
        let mut out = BTreeSet::new();
        for service in self.services.values() {
            let towns: Vec<TownId> = service
                .stops
                .iter()
                .filter(|s| s.load.contains(&self.passengers))
                .filter_map(|s| self.stations[s.terminal.index()].town)
                .collect();
            for &a in &towns {
                out.extend(towns.iter().filter(|b| **b != a).map(|&b| (a, b)));
            }
        }
        out
    }

    /// Journeys a month beginning at a town's station: its own people setting out, and
    /// other towns' going home.
    pub(crate) fn journeys_from(&self, town: TownId) -> f64 {
        self.service.trips.iter().filter(|((a, b), _)| *a == town || *b == town).map(|(_, n)| n).sum()
    }

    /// The best service from a town to any other: 1 for a journey as easy as is usual,
    /// less for a harder one, nothing if there is none.
    pub(crate) fn ease_of_travel(&self, town: TownId) -> f64 {
        let Some(a) = self.station_of(town) else {
            return 0.0;
        };
        self.linked_towns()
            .into_iter()
            .filter(|(from, _)| *from == town)
            .filter_map(|(_, to)| self.journey(a, self.station_of(to)?))
            .map(|j| (self.rules.journey_usual / j.hours).min(1.0))
            .fold(0.0, f64::max)
    }

    /// Whether a terminal had a goods train as often as a week needs, 0 to 1.
    pub(crate) fn regularity(&self, terminal: TerminalId) -> f64 {
        (self.calls_a_week(terminal) / self.rules.calls_a_week_enough).min(1.0)
    }

    pub(crate) fn calls_a_week(&self, terminal: TerminalId) -> f64 {
        let most = f64::from(self.rules.service_days);
        let seen = self.days_seen(terminal, None, most);
        if seen <= 0.0 {
            return 0.0;
        }
        let calls = self.service.calls.iter().filter(|c| c.terminal == terminal).count() as f64;
        // A place called at for less than a week is not yet called at every week.
        calls / seen.max(WEEK_DAYS) * WEEK_DAYS
    }

    // ---- The mail -------------------------------------------------------------------

    /// Days on which a mail train left a terminal, from a time on.
    fn mail_days(&self, terminal: TerminalId, since: GameTime) -> usize {
        let calendar = self.calendar();
        let calls = self.service.calls.iter().filter(|c| c.terminal == terminal && c.left >= since);
        let days: BTreeSet<i64> =
            calls.filter(|c| c.offered.iter().any(|o| o.commodity == self.mail)).map(|c| calendar.midnight(c.left).0).collect();
        days.len()
    }

    /// Days the mail was kept and days it was due, at every post office on the line, from
    /// a time to another.
    fn mail_kept(&self, since: GameTime, until: GameTime) -> (f64, f64) {
        let since = self.people.mail_since.map_or(since, |s| s.max(since));
        let due = ((until - since).as_days() * self.rules.mail_days_a_week / WEEK_DAYS).floor().max(0.0);
        let offices = (0..self.stations.len()).filter(|&i| self.stations[i].town.is_some() && self.stations[i].store_for(self.mail).is_some());
        let mut total = (0.0, 0.0);
        for i in offices {
            total.0 += (self.mail_days(TerminalId(i as u32), since) as f64).min(due);
            total.1 += due;
        }
        total
    }

    /// How dependable the mail has been these last weeks, 0 to 1.
    pub(crate) fn mail_kept_lately(&self) -> f64 {
        let now = self.now();
        let (kept, due) = self.mail_kept(now + Span::days(-28), now);
        if due > 0.0 { kept / due } else { 1.0 }
    }

    /// The post office takes back the pay for days the mail was not carried, out of what
    /// it has just paid for the month.
    pub(crate) fn dock_mail_pay(&mut self, month: GameTime, entries_before: usize) {
        use logistically_economy::Category;
        let Some(office) = self.people.post_office else {
            return;
        };
        let entries = &self.economy.ledger().entries()[entries_before..];
        let paid: logistically_core::Money = entries
            .iter()
            .filter(|e| e.from == Some(office) && e.to == Some(crate::PLAYER) && e.category == Category::Subsidy)
            .map(|e| e.amount)
            .sum();
        let start = self.calendar().month_start(GameTime(month.0 - 1));
        let (kept, due) = self.mail_kept(start, month);
        if paid <= logistically_core::Money::ZERO || due <= 0.0 || kept >= due {
            return;
        }
        let back = paid.scaled(1.0 - kept / due);
        let _ = self.economy.book(Some(crate::PLAYER), Some(office), back, Category::Penalty);
        self.sync_land_funds();
        self.note(format!("The post office kept back {back} of its {paid}: the mail went on {kept:.0} days of the {due:.0} it was due, over all its offices."));
    }

    // ---- Views ----------------------------------------------------------------------

    /// How the mail contract stands this month, if the railway carries the mail.
    pub fn mail_view(&self) -> Option<MailView> {
        if !self.people.carries_mail {
            return None;
        }
        let now = self.now();
        let (kept, due) = self.mail_kept(self.calendar().month_start(now), now);
        let earned = if due > 0.0 { (kept / due).min(1.0) } else { 1.0 };
        let words = format!(
            "The mail has gone on {kept:.0} of the {due:.0} days it was due this month. The post office pays for days kept, {:.0} a week, not for bags or for more trains.",
            self.rules.mail_days_a_week
        );
        Some(MailView { kept, due, earned, words })
    }

    /// The terminal a works or a town's market uses.
    fn terminal_of(&self, site: SiteId) -> Option<TerminalId> {
        match self.site(site).kind {
            crate::map::SiteKind::Market(town) => self.station_of(town),
            crate::map::SiteKind::Works(v) => self.ventures[v].station.or_else(|| self.station_serving(site)),
            crate::map::SiteKind::Terminal(t) => Some(t),
            crate::map::SiteKind::Depot => None,
        }
    }

    /// The service at a works or a town's market, or `None` if it has no station.
    pub fn place_service(&self, site: SiteId) -> Option<PlaceServiceView> {
        if site.index() >= self.sites.len() {
            return None;
        }
        let terminal = self.terminal_of(site)?;
        let most = f64::from(self.rules.service_days);
        let seen = self.days_seen(terminal, None, most);
        let calls: Vec<&CallRecord> = self.service.calls.iter().filter(|c| c.terminal == terminal).collect();
        let calendar = self.calendar();
        // The days looked back over touch one more date than there are days.
        let days_seen = (seen.round() as u32).max(1);
        let days_served = calls.iter().map(|c| calendar.midnight(c.left).0).collect::<BTreeSet<_>>().len().min(days_seen as usize) as u32;
        let weeks = (seen / WEEK_DAYS).max(1.0);
        let goods = self
            .sent_from()
            .into_iter()
            .filter(|(s, _)| *s == site)
            .map(|(_, c)| {
                let sum = |what: fn(&Offered) -> f64| -> f64 {
                    // A sum of nothing is minus nothing.
                    calls.iter().flat_map(|r| &r.offered).filter(|o| o.commodity == c).map(what).sum::<f64>() / weeks + 0.0
                };
                let (space, carried) = (sum(|o| o.space), sum(|o| o.loaded));
                let standing = self.standing_for(site, c);
                let days = self.service.standing.get(&(site, c));
                let average = days.filter(|d| !d.is_empty()).map_or(standing, |d| d.iter().sum::<f64>() / d.len() as f64);
                let waited_days = (carried > 0.0).then(|| average / (carried / WEEK_DAYS));
                let goods = self.catalog.get(c);
                let unit = unit_name(goods.unit);
                let mut words = format!("{carried:.0}{unit} taken a week, in room for {space:.0}; {standing:.0} standing now");
                if let Some(days) = waited_days {
                    words += &format!(", after waiting {days:.0} days on average");
                }
                GoodsServiceView {
                    commodity: c,
                    name: goods.name.clone(),
                    unit,
                    tendered_a_week: carried + standing / weeks,
                    space_a_week: space,
                    carried_a_week: carried,
                    standing,
                    waited_days,
                    words: words + ".",
                }
            })
            .collect();
        let calling = self.services.values().filter(|s| s.stops.iter().any(|stop| stop.terminal == terminal));
        let (mut booked, mut on_time, mut late, mut dropped) = (0, 0, 0, 0);
        for p in calling.filter_map(|s| self.punctuality(s)) {
            booked += p.booked;
            on_time += p.on_time;
            late += p.late;
            dropped += p.dropped;
        }
        let calls_a_week = self.calls_a_week(terminal);
        let mut words = if calls.is_empty() {
            "No train has called here lately".to_string()
        } else {
            format!("{calls_a_week:.0} trains a week; one called on {days_served} of the last {days_seen} days")
        };
        if booked > 0 {
            words += &format!(". Of the last {booked} booked, {on_time} left on time");
            if dropped > 0 {
                words += &format!(" and {dropped} did not run");
            }
        } else if !calls.is_empty() {
            words += ", at no fixed time";
        }
        Some(PlaceServiceView {
            site,
            terminal,
            calls_a_week,
            days_served,
            days_seen,
            goods,
            booked,
            on_time,
            late,
            dropped,
            words: words + ".",
        })
    }

    /// Travelling from one town to another by the railway, or `None` if no passenger train
    /// links them at an hour people travel.
    pub fn pair_service(&self, from: TownId, to: TownId) -> Option<PairServiceView> {
        let j = self.linked_towns().contains(&(from, to)).then(|| self.journey(self.station_of(from)?, self.station_of(to)?)).flatten()?;
        let trips = self.trips(from, to, &j);
        let doubled = self.trips(from, to, &Journey { gap: j.gap / 2.0, return_share: 1.0, ..j });
        let name = |t| self.towns.town(t).map_or_else(String::new, |t| t.name.clone());
        let back = match j.return_share {
            s if s >= 0.99 => "one can be back the same day",
            s if s > 0.0 => "one can be back the same day on some days",
            _ => "there is no train back the same day",
        };
        let words = format!(
            "{} to {}: {:.0} trains a week{}, {back}. {trips:.0} people a month make the journey; twice the trains would make it {doubled:.0}.",
            name(from),
            name(to),
            j.trains_a_week,
            if j.booked { "" } else { " at no fixed times" },
        );
        Some(PairServiceView {
            from,
            to,
            trains_a_week: j.trains_a_week,
            booked: j.booked,
            run: Span((j.run * 3600.0).round() as i64),
            same_day_return: j.return_share,
            journey_hours: j.hours,
            gap_hours: j.gap,
            trips_a_month: trips,
            trips_if_doubled: doubled,
            words,
        })
    }

    /// Every pair of towns passenger trains link, each way.
    pub fn pair_services(&self) -> Vec<PairServiceView> {
        self.linked_towns().into_iter().filter_map(|(a, b)| self.pair_service(a, b)).collect()
    }
}
