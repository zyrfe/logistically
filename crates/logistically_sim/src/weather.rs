//! Seasons and weather, as they touch the railway. The climate says what the sky does
//! anywhere and at any time; this keeps what the line remembers of it: how deep the snow
//! lies on the rails of each stretch of track, which is not how deep it lies in the
//! fields: the wind drifts it into cuttings, trains clear it and section men dig it out.
//!
//! Once an hour each stretch is looked at in one place, its middle, and the railway told
//! how trains may run over it.
use crate::finance::About;
use crate::trains::rail_refusal;
use crate::{Money, Simulation, TerminalId, TrainId};
use glam::DVec2;
use logistically_climate::{Climate, name_of_day};
use logistically_core::{Conditions, GameTime, Sky};
use logistically_economy::Category;
use logistically_land::alignment::{Segment, direction};
use logistically_rail::{EdgeCondition, EdgeId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What lies on one stretch of track.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
struct Rails {
    /// How many times deeper than in the open snow comes to lie on the worst of it, where
    /// the wind drifts it into cuttings, and how much of it lies so, in metres.
    drift: f64,
    reach: f64,
    /// Snow on the rails at the worst of it, metres.
    snow: f64,
    /// Snow lying in the fields beside it when last looked at, metres.
    beside: f64,
    /// Snow the wind has drifted onto the rails besides, metres, and over how many.
    drifted: f64,
    drifted_over: f64,
    /// Too deep for a train to push through.
    shut: bool,
    /// Section men have been at it since it was shut.
    dug: bool,
    /// Hours the rail stays wet from the last rain, and iced from the last freeze.
    wet: f64,
    iced: f64,
}

impl Rails {
    /// The deepest snow on the rails, and how much of the stretch it lies on.
    fn depth(&self) -> f64 {
        self.snow + self.drifted
    }

    fn lies_over(&self) -> f64 {
        if self.drifted > self.snow { self.drifted_over } else { self.reach }
    }

    fn sweep(&mut self) {
        (self.snow, self.drifted, self.iced) = (0.0, 0.0, 0.0);
    }
}

/// The sky over one stretch of track this hour.
struct Seen {
    edge: EdgeId,
    length: f64,
    /// Its middle, where it was looked at.
    at: DVec2,
    c: Conditions,
}

/// How often along a new piece of track its cuttings are looked at, in metres.
const DRIFT_LOOK: f64 = 50.0;

/// What the line remembers of the weather.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct LineWeather {
    rails: BTreeMap<EdgeId, Rails>,
    /// Some stretch is not as it is on a fine day.
    any: bool,
    /// When the line was last shut, while any of it is, and what digging it out has cost.
    shut_since: Option<GameTime>,
    spent: Money,
}

impl LineWeather {
    pub fn any(&self) -> bool {
        self.any
    }

    pub fn any_shut(&self) -> bool {
        self.shut_since.is_some()
    }

    /// The wind has laid so many metres of snow over some of a stretch. Drifts on one
    /// stretch lie side by side, not one on the other.
    pub fn drift_on_to(&mut self, edge: EdgeId, depth: f64, over: f64) {
        if let Some(rails) = self.rails.get_mut(&edge) {
            rails.drifted_over = if rails.drifted > 0.0 { rails.drifted_over.max(over) } else { over };
            rails.drifted = rails.drifted.max(depth);
        }
    }

    /// A stretch was cut in two by a switch: what lay on it lies on both parts.
    pub fn follow_split(&mut self, first: EdgeId, second: EdgeId) {
        if let Some(rails) = self.rails.get(&first).copied() {
            self.rails.insert(second, rails);
        }
    }
}

/// The weather at a place now, in plain figures.
#[derive(Clone, PartialEq, Debug)]
pub struct PlaceWeather {
    /// Degrees Celsius.
    pub temperature: f64,
    /// Snow lying on the ground, centimetres.
    pub snow: f64,
    /// Rain or snow falling, millimetres of water an hour.
    pub falling: f64,
    pub snowing: bool,
    /// The ground is frozen too hard to dig.
    pub frozen: bool,
    pub daylight: bool,
    /// Hours since midnight.
    pub sunrise: f64,
    pub sunset: f64,
    /// "-6 °C, snowing; 24 cm of snow on the ground, which is frozen".
    pub words: String,
}

/// What the years are usually like at a place.
#[derive(Clone, PartialEq, Debug)]
pub struct PlaceOutlook {
    /// Days of the year, 1 to 365, between which snow usually lies and the ground is
    /// usually frozen. 1 and 365 mean all year.
    pub snow: Option<(u32, u32)>,
    pub frozen: Option<(u32, u32)>,
    /// The deepest snow of an average year, centimetres, and its coldest and warmest hours.
    pub deepest_snow: f64,
    pub coldest: f64,
    pub warmest: f64,
    /// "Snow usually lies from 26 Dec to 23 Feb; ground frozen 4 Jan to 1 Mar."
    pub words: String,
}

/// How the weather is on the railway itself.
#[derive(Clone, PartialEq, Debug)]
pub struct LineWeatherView {
    /// Metres of line shut by snow, and metres under a speed limit for it.
    pub shut: f64,
    pub slowed: f64,
    /// The deepest snow on the rails, centimetres.
    pub deepest: f64,
    /// Metres of line with ice on the rails.
    pub iced: f64,
    /// Spent digging the line out since it was last shut.
    pub spent: Money,
    /// "Shut by snow for 1,240 m; section men are digging it out". Empty if the weather
    /// makes no difference to trains.
    pub words: String,
}

impl Simulation {
    /// Seasons and weather over the whole map.
    pub fn climate(&self) -> &Climate {
        &self.climate
    }

    /// The weather at a place now.
    pub fn weather_at(&self, at: DVec2) -> PlaceWeather {
        let c = self.climate.conditions(self.now(), at.x, at.y, self.height_of(at));
        let mut words = format!("{:.0} °C", tidy(c.temperature));
        if c.precipitation > 0.0 {
            words += if c.snowing() { ", snowing" } else { ", raining" };
        }
        let covered = c.snow_depth >= self.climate.rules().snow.covered;
        match (covered, c.frozen) {
            (true, true) => words += &format!("; {:.0} cm of snow on the ground, which is frozen", c.snow_depth * 100.0),
            (true, false) => words += &format!("; {:.0} cm of snow on the ground", c.snow_depth * 100.0),
            (false, true) => words += "; the ground is frozen",
            (false, false) => {}
        }
        PlaceWeather {
            temperature: c.temperature,
            snow: c.snow_depth * 100.0,
            falling: c.precipitation,
            snowing: c.snowing(),
            frozen: c.frozen,
            daylight: c.daylight,
            sunrise: c.sunrise,
            sunset: c.sunset,
            words,
        }
    }

    /// What the years are usually like at a place. Takes some milliseconds: ask when a
    /// place is picked, not every frame.
    pub fn outlook_at(&self, at: DVec2) -> PlaceOutlook {
        let usual = self.climate.outlook(at.x, at.y, self.height_of(at));
        let snow = usual.snow_season(self.climate.rules().snow.covered);
        let frozen = usual.frozen_season();
        let days = |(from, to): (u32, u32)| format!("{} to {}", name_of_day(from), name_of_day(to));
        let snow_words = match snow {
            None => "Snow seldom lies for long".to_string(),
            Some((1, 365)) => "Snow lies all year".into(),
            Some(season) => format!("Snow usually lies from {}", days(season)),
        };
        let frozen_words = match frozen {
            None => "the ground seldom freezes hard".to_string(),
            Some((1, 365)) => "the ground is always frozen".into(),
            Some(season) => format!("ground frozen {}", days(season)),
        };
        PlaceOutlook {
            snow,
            frozen,
            deepest_snow: usual.deepest_snow * 100.0,
            coldest: usual.coldest,
            warmest: usual.warmest,
            words: format!("{snow_words}; {frozen_words}."),
        }
    }

    /// How the weather is on the railway.
    pub fn line_weather(&self) -> LineWeatherView {
        let net = self.line.railway.network();
        let mut view = LineWeatherView { shut: 0.0, slowed: 0.0, deepest: 0.0, iced: 0.0, spent: Money::ZERO, words: String::new() };
        for (edge, rails) in &self.weather.rails {
            let Some(whole) = net.edge(*edge).map(|e| e.length()) else { continue };
            let length = rails.lies_over().min(whole);
            view.deepest = view.deepest.max(rails.depth() * 100.0);
            if rails.shut {
                view.shut += length;
            } else if rails.depth() > self.rules.snow_slows_from {
                view.slowed += length;
            }
            if rails.iced > 0.0 {
                view.iced += whole;
            }
        }
        let mut said = Vec::new();
        if view.shut > 0.0 {
            view.spent = self.weather.spent;
            let digging = if self.trains_want_the_line() { "section men are digging it out" } else { "no train needs it" };
            said.push(format!("Shut by snow for {:.0} m; {digging}", view.shut));
        }
        if view.slowed > 0.0 {
            said.push(format!("Trains slowed by snow over {:.0} m", view.slowed));
        }
        if view.iced > 0.0 {
            said.push(format!("Ice on the rails over {:.0} m", view.iced));
        }
        view.words = said.join(". ");
        view
    }

    fn height_of(&self, at: DVec2) -> f64 {
        f64::from(self.land.terrain.height_at(at.x, at.y))
    }

    /// Where a place on the line is, by the nearest terminal: "2.4 km from Thornhurst".
    pub(crate) fn beside(&self, at: DVec2) -> String {
        let nearest = (0..self.stations.len())
            .map(|i| &self.stations[i])
            .min_by(|a, b| a.at.distance(at).total_cmp(&b.at.distance(at)));
        match nearest {
            Some(s) if s.at.distance(at) < 500.0 => format!("at {}", s.name),
            Some(s) => format!("{:.1} km from {}", s.at.distance(at) / 1000.0, s.name),
            None => format!("{:.1} km from home", self.land.home.distance(at) / 1000.0),
        }
    }

    // ---- The hour's weather ------------------------------------------------------------

    /// Looks at the sky over every stretch of line, sees to the snow on the rails, and
    /// tells the railway how trains may run.
    pub(crate) fn run_weather(&mut self, now: GameTime) {
        let mut seen: Vec<Seen> = Vec::new();
        let mut new = Vec::new();
        {
            let sky = self.climate.at(now);
            for (edge, e) in self.line.railway.network().edges() {
                let Some(land) = self.line.land_edge(edge).and_then(|id| self.land.track.edge(id)) else { continue };
                let middle = land.segment.length / 2.0;
                let at = land.segment.point(middle);
                let height = f64::from(land.segment.height_at(middle));
                let c = sky.conditions(at.x, at.y, height);
                if !self.weather.rails.contains_key(&edge) {
                    let (drift, reach) = self.drifts(&land.segment);
                    new.push((edge, Rails { beside: c.snow_depth, drift, reach, ..Rails::default() }));
                }
                seen.push(Seen { edge, length: e.length(), at, c });
            }
        }
        self.weather.rails.extend(new);
        self.finish_renewals(now);
        self.run_strikes(now);
        let was_shut = self.weather.any_shut();
        let r = &self.rules;
        for Seen { edge, c, .. } in &seen {
            let rails = self.weather.rails.get_mut(edge).expect("every stretch has been taken up");
            // What falls in the fields falls on the rails; what melts or settles there
            // does so here. What was cleared stays cleared.
            rails.snow =
                (rails.snow + (c.snow_depth - rails.beside).max(0.0) * rails.drift).min(c.snow_depth * rails.drift);
            rails.beside = c.snow_depth;
            rails.drifted = (rails.drifted - c.temperature.max(0.0) * r.drift_thaws).max(0.0);
            let raining = c.precipitation > 0.0 && !c.snowing();
            rails.wet = if raining { r.rail_dries_hours } else { (rails.wet - 1.0).max(0.0) };
            rails.iced = match c.temperature {
                t if t > 0.0 => 0.0,
                _ if rails.wet > 0.0 => {
                    rails.wet = 0.0;
                    r.rail_ice_hours
                }
                _ => (rails.iced - 1.0).max(0.0),
            };
            if rails.depth() > r.snow_shuts_from {
                rails.shut = true;
            }
        }
        if !was_shut {
            self.tell_of_shutting(now, &seen);
        }
        self.dig_out(&seen);

        let r = &self.rules;
        let mut conditions = Vec::with_capacity(seen.len());
        for Seen { edge, c, .. } in &seen {
            let rails = self.weather.rails.get_mut(edge).expect("just seen");
            // Dug right out, or melted until a train can push through.
            let clear_at = if rails.dug { r.snow_slows_from } else { r.snow_shuts_from };
            if rails.shut && rails.depth() <= clear_at {
                (rails.shut, rails.dug) = (false, false);
            }
            conditions.push((*edge, condition(r, rails, c)));
        }
        self.weather.any = conditions.iter().any(|(_, c)| *c != EdgeCondition::default()) || self.line_is_shut();
        self.shut_and_slow(&mut conditions);
        if let Err(error) = self.line.railway.set_conditions(conditions) {
            let why = rail_refusal(error);
            self.note(format!("The weather could not be told to the trains. {why}"));
        }
        if self.weather.any_shut() && !self.weather.rails.values().any(|r| r.shut) {
            self.tell_of_opening(now);
        }

        // Running times worked out in the snow do for no other day.
        if !self.weather.any {
            let stale: Vec<TrainId> =
                self.services.iter().filter(|(_, s)| s.planned_in_weather).map(|(t, _)| *t).collect();
            for &train in &stale {
                self.work_out_legs(train);
            }
            if !stale.is_empty() {
                self.redraw_and_tell(&[]);
            }
            for train in stale {
                self.keep_bookings_true(train);
            }
        }
    }

    /// Adds to the hour's weather what strikes, wear and renewals do to the line.
    fn shut_and_slow(&mut self, conditions: &mut [(EdgeId, EdgeCondition)]) {
        if self.upkeep.take_changed() {
            // As soon as the weather leaves them alone, trains are timed afresh.
            self.services.values_mut().for_each(|s| s.planned_in_weather = true);
        }
        let mut told: BTreeMap<EdgeId, bool> = BTreeMap::new();
        for (edge, shut) in self.struck_track().map(|e| (e, true)).chain(self.upkeep.track()) {
            if let Some(edge) = self.line.rail_edge(edge) {
                *told.entry(edge).or_default() |= shut;
            }
        }
        if told.is_empty() {
            return;
        }
        let slow = self.rules.upkeep.worn_speed;
        for (edge, now) in conditions {
            match told.get(edge) {
                Some(true) => now.closed = true,
                Some(false) => now.speed_limit = Some(now.speed_limit.map_or(slow, |v| v.min(slow))),
                None => {}
            }
        }
    }

    /// How much deeper than in the open snow drifts on a piece of track, and over how many
    /// metres: in cuttings, by how far the ground stands above the rails on either side.
    fn drifts(&self, segment: &Segment) -> (f64, f64) {
        let r = &self.rules;
        let count = (segment.length / DRIFT_LOOK).ceil().max(1.0);
        let step = segment.length / count;
        let (mut deepest, mut reach) = (0.0f64, 0.0);
        for k in 0..count as usize {
            let s = (k as f64 + 0.5) * step;
            let (at, aside) = (segment.point(s), direction(segment.heading_at(s)).perp() * r.snow_drift_aside);
            let bank = |p: DVec2| self.height_of(p) - f64::from(segment.height_at(s));
            let depth = bank(at + aside).min(bank(at - aside));
            if depth > r.snow_drift_from {
                deepest = deepest.max(depth);
                reach += step;
            }
        }
        if reach <= 0.0 {
            return (1.0, segment.length);
        }
        (1.0 + (r.snow_drift_most - 1.0) * (deepest / r.snow_drift_deep).min(1.0), reach)
    }

    /// Whether any train has somewhere to go: nobody digs out a line for no train.
    pub(crate) fn trains_want_the_line(&self) -> bool {
        !self.services.is_empty() || !self.couplings.is_empty() || (self.line.shuttle && self.line.works_train.is_some())
    }

    /// An hour's digging by the section men, by daylight, on the shut stretch nearest
    /// home that is not yet clear.
    fn dig_out(&mut self, seen: &[Seen]) {
        if self.finance.receivership.is_some() || !self.trains_want_the_line() {
            return;
        }
        let home = self.land.home;
        let mut shut: Vec<&Seen> = seen.iter().filter(|s| s.c.daylight && self.weather.rails[&s.edge].shut).collect();
        if shut.is_empty() {
            return;
        }
        shut.sort_by(|a, b| a.at.distance(home).total_cmp(&b.at.distance(home)));
        let men = self.rules.snow_shovellers;
        let whole = men * self.rules.snow_dug_per_man_hour;
        let mut left = whole;
        for Seen { edge, length, .. } in shut {
            let rails = self.weather.rails.get_mut(edge).expect("just seen");
            let drift = rails.drifted_over.min(*length) * self.rules.snow_cut_width;
            if rails.drifted > 0.0 && drift > 0.0 {
                let dug = (rails.drifted * drift).min(left);
                rails.drifted = (rails.drifted - dug / drift).max(0.0);
                rails.dug = true;
                left -= dug;
                if left <= 0.0 {
                    break;
                }
            }
            let area = rails.reach.min(*length) * self.rules.snow_cut_width;
            let dug = (rails.snow * area).min(left);
            rails.snow = (rails.snow - dug / area).max(0.0);
            rails.dug = true;
            left -= dug;
            if left <= 0.0 {
                break;
            }
        }
        // The last hour's work may be less than an hour.
        let cost = Money::dollars(men * self.rules.snow_shoveller_wage * (whole - left) / whole);
        self.weather.spent += cost;
        self.charge_for(cost, Category::Maintenance, About::Line);
    }

    /// Says that snow has shut the line, if it has just done so.
    fn tell_of_shutting(&mut self, now: GameTime, seen: &[Seen]) {
        let shut: Vec<(&Seen, Rails)> =
            seen.iter().map(|s| (s, self.weather.rails[&s.edge])).filter(|(_, rails)| rails.shut).collect();
        let Some((worst, rails)) = shut.iter().max_by(|a, b| a.1.depth().total_cmp(&b.1.depth())) else {
            return;
        };
        let metres: f64 = shut.iter().map(|(s, rails)| rails.lies_over().min(s.length)).sum();
        let next = if self.trains_want_the_line() {
            "Section men are out with shovels."
        } else {
            "No train needs it, so nobody is sent to dig."
        };
        let (depth, place) = (rails.depth() * 100.0, self.beside(worst.at));
        self.weather.shut_since = Some(now);
        self.note(format!("Snow has shut the line: {metres:.0} m of it, with {depth:.0} cm on the rails {place}. {next}"));
    }

    /// Says that all of the line is open again.
    fn tell_of_opening(&mut self, now: GameTime) {
        let hours = self.weather.shut_since.take().map_or(0, |since| (now - since).0 / 3600);
        let spent = std::mem::take(&mut self.weather.spent);
        let took = match hours {
            0..=1 => "an hour".to_string(),
            2..=47 => format!("{hours} hours"),
            _ => format!("{} days", (hours + 12) / 24),
        };
        let how = if spent > Money::ZERO {
            format!("dug out for {}", spent.with_cents())
        } else {
            "the snow has melted enough to push through".into()
        };
        self.note(format!("The line is open again after {took}: {how}."));
    }

    /// Trains on the move push the snow off the rails they run over.
    pub(crate) fn trains_clear_snow(&mut self) {
        if !self.weather.any {
            return;
        }
        let railway = &self.line.railway;
        for train in railway.trains() {
            if railway.train_speed(train).is_none_or(|v| v < 0.5) {
                continue;
            }
            for piece in railway.train_extent(train).iter().flat_map(|e| &e.pieces) {
                if let Some(rails) = self.weather.rails.get_mut(&piece.de.edge).filter(|r| !r.shut) {
                    rails.sweep();
                }
            }
        }
    }

    /// A train has come from one terminal to another, so all the way between is clear:
    /// short stretches can be run over between one look at the trains and the next.
    pub(crate) fn run_was_cleared(&mut self, from: TerminalId, to: TerminalId) {
        if !self.weather.any {
            return;
        }
        for stretch in self.way(from, to).unwrap_or_default() {
            if let Some(rails) = self.weather.rails.get_mut(&stretch.edge).filter(|r| !r.shut) {
                rails.sweep();
            }
        }
    }
}

/// How trains may run over a stretch in this weather.
fn condition(r: &crate::Rules, rails: &Rails, c: &Conditions) -> EdgeCondition {
    let mut now = EdgeCondition { closed: rails.shut, ..EdgeCondition::default() };
    if rails.depth() > r.snow_slows_from {
        // From the speed of a goods train down to a crawl, in steps a driver would be told.
        let share = ((rails.depth() - r.snow_slows_from) / (r.snow_shuts_from - r.snow_slows_from)).clamp(0.0, 1.0);
        let speed = r.snow_speed + (r.snow_crawl - r.snow_speed) * share;
        now.speed_limit = Some((speed * 2.0).ceil() / 2.0);
    }
    let frosty = c.temperature <= 0.0 && !c.daylight;
    if rails.iced > 0.0 {
        now.adhesion = r.ice_adhesion;
    } else if frosty || c.precipitation > 0.0 || rails.wet > 0.0 {
        now.adhesion = r.wet_adhesion;
    }
    if c.temperature <= r.hard_cold {
        now.resistance = r.cold_resistance;
    }
    now
}

/// A temperature to say: never "-0".
fn tidy(degrees: f64) -> f64 {
    let whole = degrees.round();
    if whole == 0.0 { 0.0 } else { whole }
}

#[cfg(test)]
mod tests {
    use super::*;
    use logistically_core::{Calendar, Span};

    /// A line with some snow country overhead, taken to the middle of its second winter.
    fn midwinter(latitude: f64) -> Simulation {
        let mut sim = Simulation::new(1870, 1870);
        sim.climate = Climate::new(1870, sim.calendar(), latitude);
        sim.run_for(Span::days(400));
        sim
    }

    fn one(sim: &mut Simulation) -> (EdgeId, &mut Rails) {
        let (edge, rails) = sim.weather.rails.iter_mut().next().expect("there is track");
        (*edge, rails)
    }

    #[test]
    fn a_game_begins_on_the_first_of_january() {
        let sim = Simulation::new(1870, 1870);
        assert_eq!(sim.date(), "1 Jan 1870");
        assert_eq!(sim.now(), GameTime(0));
        assert_eq!(*sim.climate().calendar(), Calendar::starting(1870, 1, 1));
        assert!((sim.climate().latitude(0.0) - sim.rules.home_latitude).abs() < 1e-9);
    }

    #[test]
    fn the_outlook_for_a_place_is_given_in_words() {
        let sim = Simulation::new(1870, 1870);
        let here = sim.outlook_at(sim.land.home);
        assert!(here.words.starts_with("Snow usually lies from ") && here.words.contains("; ground frozen "), "{}", here.words);
        assert!(here.coldest < -10.0 && here.warmest > 25.0);
        let now = sim.weather_at(sim.land.home);
        assert!(now.words.contains("°C") && now.sunrise < now.sunset, "{now:?}");
    }

    #[test]
    fn deep_snow_shuts_the_line_until_section_men_have_dug_it_out() {
        let mut sim = midwinter(54.0);
        assert!(sim.weather_at(sim.land.home).snow > 15.0, "{:?}", sim.weather_at(sim.land.home));
        // The works train keeps its track clear; let it lie idle and a fall come.
        let idle = sim.line.works_train.unwrap();
        sim.line.shuttle = false;
        sim.line.order(idle, Vec::new(), false).unwrap();
        sim.run_for(Span::days(1));
        let (edge, rails) = one(&mut sim);
        (rails.drift, rails.snow) = (3.0, 0.45);
        sim.run_for(Span::HOUR);
        assert!(sim.line.railway.network().condition(edge).closed);
        assert!(sim.log().iter().any(|l| l.text.contains("Snow has shut the line") && l.text.contains("nobody is sent")));
        sim.run_for(Span::days(2));
        assert!(sim.line_weather().shut > 0.0, "no train wants it, so nobody digs");

        // A train with somewhere to go: now they dig, by day, for money.
        let cash = sim.cash();
        sim.line.shuttle = true;
        sim.run_for(Span::days(4));
        assert_eq!(sim.line_weather().shut, 0.0, "{:?}", sim.line_weather());
        assert!(!sim.line.railway.network().condition(edge).closed);
        assert!(sim.log().iter().any(|l| l.text.contains("open again") && l.text.contains("dug out for")));
        assert!(sim.cash() < cash);
    }

    #[test]
    fn snow_slows_trains_and_a_train_that_runs_clears_it() {
        let mut sim = midwinter(54.0);
        sim.line.shuttle = false;
        let train = sim.line.works_train.unwrap();
        sim.line.order(train, Vec::new(), false).unwrap();
        sim.run_for(Span::HOUR);
        let (edge, rails) = one(&mut sim);
        rails.snow = 0.2;
        sim.run_weather(sim.now());
        let limit = sim.line.railway.network().condition(edge).speed_limit.expect("a speed limit");
        assert!((2.5..8.9).contains(&limit), "{limit}");
        assert!(sim.line_weather().words.contains("slowed by snow"), "{}", sim.line_weather().words);
        // Sent up and down again, it pushes the snow off.
        sim.line.shuttle = true;
        let to = |offset| logistically_rail::Order::GoTo(logistically_rail::Destination::Track(logistically_rail::TrackPos { edge, offset }));
        sim.line.order(train, vec![to(380.0), to(20.0)], true).unwrap();
        sim.run_for(Span::minutes(50));
        assert!(one(&mut sim).1.snow < 0.05, "{:?}", one(&mut sim).1);
    }

    #[test]
    fn rain_that_freezes_ices_the_rails_until_it_thaws_or_wears_off() {
        let r = crate::Rules::default();
        let cold = Conditions { temperature: -4.0, ..Conditions::FAIR };
        let iced = Rails { iced: 3.0, drift: 1.0, reach: 100.0, ..Rails::default() };
        assert_eq!(condition(&r, &iced, &cold).adhesion, r.ice_adhesion);
        let dry = Rails { iced: 0.0, ..iced };
        assert_eq!(condition(&r, &dry, &cold).adhesion, 1.0, "a cold dry day is no trouble");
        let night = Conditions { daylight: false, ..cold };
        assert_eq!(condition(&r, &dry, &night).adhesion, r.wet_adhesion, "frost");
        let bitter = Conditions { temperature: -20.0, ..cold };
        assert_eq!(condition(&r, &dry, &bitter).resistance, r.cold_resistance);
        assert_eq!(condition(&r, &dry, &Conditions::FAIR), EdgeCondition::default());
    }
}
