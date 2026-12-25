//! Timetables: when a service leaves its first stop, by the clock and the week, and
//! working out such a timetable from how often a service is wanted.
//!
//! What a player can count on:
//!
//! - Each departure is one turn round the service's stops. Between turns the train
//!   stands at the first of them.
//! - The clock sends the train, not the load. At its first stop it goes on loading
//!   whatever comes until it is due out. Everywhere, once it is free to go, it finishes
//!   loading what is already there and waits for nothing more: neither goods still to
//!   come nor room in a full yard. It always stands the least time a call takes.
//! - A train never leaves before its time. A late one leaves as soon as it can, and how
//!   late is recorded.
//! - No timetable is set that would have two trains on one section of line at once
//!   ([`crate::bookings`](crate::TrainBookingsView)), unless the player insists.
//! - A turn that has not begun when the next is due is dropped, and the log says so.
use crate::bookings::{Busy, ConflictView, Working, minutes};
use crate::turns::{Turn, TurnTime};
use crate::{Outcome, Refusal, Rules, Simulation, TrainId};
use logistically_core::{Calendar, GameTime, Span, TimeOfDay, Weekday, Weekdays};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const DAY: i64 = Span::DAY.0;
const WEEK: i64 = 7 * DAY;
/// The week as a railwayman reads it, from Monday.
const FROM_MONDAY: [Weekday; 7] = [
    Weekday::Monday,
    Weekday::Tuesday,
    Weekday::Wednesday,
    Weekday::Thursday,
    Weekday::Friday,
    Weekday::Saturday,
    Weekday::Sunday,
];

/// A time a train leaves its first stop, on each of a set of days.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Departure {
    pub days: Weekdays,
    pub at: TimeOfDay,
}

/// When a service runs.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Timetable {
    pub departures: Vec<Departure>,
    /// For each stop of the service, how long after a turn's booked departure the train
    /// is held there at the least. The first stop's is not used, and stops past the end
    /// of the list are not held at: the train leaves them once it has been worked.
    pub not_before: Vec<Option<Span>>,
}

impl Timetable {
    /// The same times on each of `days`: "07:00 and 14:30 every working day".
    pub fn at(times: &[TimeOfDay], days: Weekdays) -> Timetable {
        Timetable { departures: times.iter().map(|&at| Departure { days, at }).collect(), not_before: Vec::new() }
    }

    /// The same timetable, with the train held at a stop until this long after each
    /// turn was booked to begin.
    pub fn hold(mut self, stop: usize, after: Span) -> Timetable {
        if self.not_before.len() <= stop {
            self.not_before.resize(stop + 1, None);
        }
        self.not_before[stop] = Some(after);
        self
    }

    /// The first departure at or after a time.
    pub fn next(&self, calendar: &Calendar, time: GameTime) -> Option<GameTime> {
        self.departures.iter().filter_map(|d| calendar.next_on(time, d.days, d.at)).min()
    }

    pub fn turns_a_week(&self) -> u32 {
        self.departures.iter().map(|d| d.days.count()).sum()
    }

    /// "07:00 and 14:30, Mon to Sat; 06:00, Sun".
    pub fn words(&self) -> String {
        let mut groups: Vec<(Weekdays, Vec<TimeOfDay>)> = Vec::new();
        for d in &self.departures {
            match groups.iter_mut().find(|(days, _)| *days == d.days) {
                Some((_, times)) => times.push(d.at),
                None => groups.push((d.days, vec![d.at])),
            }
        }
        let parts: Vec<String> = groups
            .into_iter()
            .map(|(days, mut times)| {
                times.sort();
                let times: Vec<String> = times.iter().map(TimeOfDay::to_string).collect();
                format!("{}, {}", listed(&times), day_words(days))
            })
            .collect();
        parts.join("; ")
    }
}

/// "a", "a and b", "a, b and c".
fn listed(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

pub(crate) fn day_words(days: Weekdays) -> String {
    match days {
        Weekdays::EVERY_DAY => "every day".into(),
        Weekdays::SIX_DAYS => "Mon to Sat".into(),
        Weekdays::FIVE_DAYS => "Mon to Fri".into(),
        _ => listed(&FROM_MONDAY.iter().filter(|d| days.contains(**d)).map(|d| d.name().to_string()).collect::<Vec<_>>()),
    }
}

/// "50 minutes", "2 hours", "2 hours 10 minutes".
pub(crate) fn span_words(span: Span) -> String {
    let minutes = (span.0 + 30) / 60;
    let count = |n: i64, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    match (minutes / 60, minutes % 60) {
        (0, m) => count(m, "minute"),
        (h, 0) => count(h, "hour"),
        (h, m) => format!("{} {}", count(h, "hour"), count(m, "minute")),
    }
}

/// How often a service is wanted.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Frequency {
    /// This many turns on each of the days it runs.
    Daily(u32),
    /// This many turns a week, spread over the days it may run.
    Weekly(u32),
}

/// The hours of the day in which trains may be out, which may run past midnight.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Hours {
    pub from: TimeOfDay,
    pub length: Span,
}

impl Hours {
    /// Day and night.
    pub const ALL: Hours = Hours { from: TimeOfDay::MIDNIGHT, length: Span::DAY };

    /// From one clock time to the next time the clock shows the other. The same time
    /// twice is the whole day round.
    pub fn between(from: TimeOfDay, until: TimeOfDay) -> Hours {
        let length = (i64::from(until.0) - i64::from(from.0)).rem_euclid(DAY);
        Hours { from, length: Span(if length == 0 { DAY } else { length }) }
    }

    fn words(&self) -> String {
        if self.length.0 >= DAY {
            return "day and night".into();
        }
        let until = TimeOfDay((i64::from(self.from.0) + self.length.0).rem_euclid(DAY) as u32);
        format!("between {} and {until}", self.from)
    }
}

impl Rules {
    /// The hours trains run when nobody says otherwise.
    pub fn running_hours(&self) -> Hours {
        let clock = |hours: f64| TimeOfDay((hours * 3600.0) as u32 % DAY as u32);
        Hours::between(clock(self.trains_run_from), clock(self.trains_run_until))
    }
}

/// A timetable worked out from how often a service is wanted.
#[derive(Clone, PartialEq, Debug)]
pub struct TimetableProposal {
    pub timetable: Timetable,
    /// The time a turn was taken to need, and whether that is measured or guessed.
    pub turn: TurnTime,
    /// Departures moved to keep clear of other trains: the time that was wanted, and the
    /// time proposed.
    pub moved: Vec<(TimeOfDay, TimeOfDay)>,
    /// What was moved, and where the train will cross others, in sentences.
    pub words: Vec<String>,
    /// What could not be kept clear. With any of these, [`Simulation::set_timetable`]
    /// refuses the timetable and [`Simulation::insist_on_timetable`] takes it.
    pub conflicts: Vec<ConflictView>,
}

/// A service's timetable, and where it has got to in it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Booked {
    pub table: Timetable,
    /// When the next turn to begin is booked to.
    pub due: GameTime,
    /// And the one after it. If the first has not begun by then, it is dropped.
    pub then: GameTime,
    /// Trains booked before others have the first claim on the line.
    pub order: u64,
    /// The first turn booked under this table.
    pub begins: GameTime,
    /// It conflicted with others when it was set, and the player insisted.
    pub insisted: bool,
    /// The bookings of each departure in the table, in the same order. None while the
    /// railway cannot say how its legs would be run.
    pub workings: Vec<Arc<Working>>,
    /// Seconds each leg took, and the stand after it, when they were worked out, for each
    /// departure.
    pub drawn_for: Vec<Vec<(i64, i64)>>,
}

impl Booked {
    /// The bookings of the turn that begins at a time.
    pub fn working(&self, calendar: &Calendar, due: GameTime) -> Option<Arc<Working>> {
        working_of(&self.workings, calendar, due)
    }

    /// The turn after the one due becomes the one due.
    pub fn move_on(&mut self, calendar: &Calendar) {
        self.due = self.then;
        self.then = following(&self.table, calendar, self.then);
    }
}

/// Which of a timetable's workings the turn that begins at a time is run to.
pub(crate) fn working_of(workings: &[Arc<Working>], calendar: &Calendar, due: GameTime) -> Option<Arc<Working>> {
    let (day, at) = (calendar.weekday(due), calendar.time_of_day(due));
    workings.iter().find(|w| w.departure.at == at && w.departure.days.contains(day)).cloned()
}

pub(crate) fn following(table: &Timetable, calendar: &Calendar, after: GameTime) -> GameTime {
    table.next(calendar, after + Span::SECOND).expect("a timetable in force has a departure on some day")
}

/// What fits into a week, for a turn that keeps the train `away` and then needs
/// `turnround` before the next.
#[derive(Clone, Copy)]
struct Fit {
    away: i64,
    turnround: i64,
    days: Weekdays,
    hours: Hours,
    /// Departures fall on whole multiples of this, in seconds.
    grain: i64,
}

impl Fit {
    /// The least time between two departures.
    fn need(&self) -> i64 {
        (self.away + self.turnround + self.grain - 1) / self.grain * self.grain
    }

    /// Whether a turn can be made within the hours of one day. If trains run day and
    /// night, a turn may take longer than a day.
    fn fits_a_day(&self) -> bool {
        self.away <= self.hours.length.0
    }

    /// `turns` departures a day, in seconds after the hours begin: evenly spread, with
    /// the last back before they end.
    fn day(&self, turns: i64) -> Option<Vec<i64>> {
        if turns <= 1 {
            return Some(vec![0; turns.max(0) as usize]);
        }
        let hours = self.hours.length.0;
        let even = hours / turns;
        // Room to spare is shared out after every turn, the last included; if there is
        // not that much, the last turn need only be back by the end.
        let apart = if even >= self.need() { even } else { (hours - self.away) / (turns - 1) };
        let apart = apart / self.grain * self.grain;
        (apart >= self.need()).then(|| (0..turns).map(|k| k * apart).collect())
    }

    /// `turns` departures a week, or nothing if one train cannot make them.
    fn week(&self, turns: i64) -> Option<Vec<Departure>> {
        let days: Vec<usize> = FROM_MONDAY.iter().filter(|d| self.days.contains(**d)).map(|d| d.index()).collect();
        let count = days.len() as i64;
        if count == 0 || turns < 1 || !(self.fits_a_day() || self.hours.length.0 >= DAY) {
            return None;
        }
        let (each, over) = (turns / count, turns % count);
        // The days with one turn more than the rest, spread evenly among them.
        let more: Vec<i64> = (0..over).map(|k| k * count / over).collect();
        let mut departures: Vec<Departure> = Vec::new();
        let mut moments = Vec::new();
        for (i, &day) in days.iter().enumerate() {
            for after in self.day(each + i64::from(more.contains(&(i as i64))))? {
                // Hours past midnight belong to the day after.
                let moment = day as i64 * DAY + i64::from(self.hours.from.0) + after;
                moments.push(moment.rem_euclid(WEEK));
                let on = Weekday::ALL[(moment / DAY % 7) as usize];
                let at = TimeOfDay((moment % DAY) as u32);
                match departures.iter_mut().find(|d| d.at == at) {
                    Some(d) => d.days = d.days.with(on),
                    None => departures.push(Departure { days: Weekdays::of(&[on]), at }),
                }
            }
        }
        moments.sort_unstable();
        let round = moments.iter().skip(1).copied().chain([moments[0] + WEEK]);
        let apart = moments.iter().zip(round).all(|(a, b)| b - a >= self.need());
        departures.sort_by_key(|d| d.at);
        apart.then_some(departures)
    }

    /// Whether one train can keep to a timetable, within the hours, if the turns of each
    /// departure wait so many seconds for others on the way.
    fn allows(&self, table: &Timetable, waits: &[i64]) -> bool {
        let from = i64::from(self.hours.from.0);
        // When each turn leaves, and how long it is out.
        let mut turns: Vec<(i64, i64)> = table
            .departures
            .iter()
            .zip(waits)
            .flat_map(|(d, wait)| crate::bookings::moments(d).map(move |m| (m, self.away + wait)))
            .collect();
        turns.sort_unstable();
        let Some(&first) = turns.first() else { return false };
        let round = turns.iter().skip(1).map(|t| t.0).chain([first.0 + WEEK]);
        turns.iter().zip(round).all(|((a, away), b)| b - a >= away + self.turnround)
            && (self.hours.length.0 >= DAY
                || turns.iter().all(|(m, away)| (m - from).rem_euclid(DAY) + away <= self.hours.length.0))
    }

    /// The most turns a week one train can make, counting up in `by`s, below `limit`.
    fn most(&self, by: i64, limit: i64) -> i64 {
        let top = (limit - 1).min(WEEK / self.need().max(1) + by);
        (1..=top / by).rev().map(|n| n * by).find(|&n| self.week(n).is_some()).unwrap_or(0)
    }
}

impl Simulation {
    /// Books a train's service to leave its first stop at set times on set days, from
    /// the first of them still to come. A turn it is already making is finished first.
    /// Refused, saying who with, where and when, if it would have the train on a section
    /// of line that another has booked and no wait on the way would solve it.
    pub fn set_timetable(&mut self, train: TrainId, timetable: Timetable) -> Outcome<()> {
        self.check_timetable(train, &timetable)?;
        // The one it has, and runs to in nobody's way, is not to be refused.
        if self.clear_in_force(train).is_some_and(|b| b.table == timetable) {
            self.refresh_bookings(train);
            return Ok(());
        }
        let workings = self.draw(train, &timetable, &self.busy_without(train));
        if let Some(refusal) = self.refuse_conflicts(train, &workings) {
            return Err(refusal);
        }
        self.book(train, timetable, false)
    }

    /// Books a timetable though it conflicts with others. The conflicts are kept and
    /// shown, and the trains will hold each other up. This is a call of its own so that
    /// nobody does it by not looking: whoever makes it has been told what is wrong.
    pub fn insist_on_timetable(&mut self, train: TrainId, timetable: Timetable) -> Outcome<()> {
        if self.timetable_conflicts(train, &timetable)?.is_empty() {
            return self.set_timetable(train, timetable);
        }
        self.book(train, timetable, true)
    }

    /// What a timetable would conflict with if it were set now.
    pub fn timetable_conflicts(&self, train: TrainId, timetable: &Timetable) -> Outcome<Vec<ConflictView>> {
        self.check_timetable(train, timetable)?;
        if self.clear_in_force(train).is_some_and(|b| b.table == *timetable) {
            return Ok(Vec::new());
        }
        let workings = self.draw(train, timetable, &self.busy_without(train));
        Ok(self.conflict_views(train, &workings))
    }

    fn conflict_views(&self, train: TrainId, workings: &[Working]) -> Vec<ConflictView> {
        workings.iter().flat_map(|w| w.conflicts.iter().map(|c| self.conflict_view(train, train, w, c))).collect()
    }

    /// Whether a timetable makes sense, leaving other trains out of it.
    fn check_timetable(&self, train: TrainId, timetable: &Timetable) -> Outcome<()> {
        self.refuse_if_bankrupt()?;
        let service = self.services.get(&train).ok_or_else(no_service)?;
        if timetable.departures.is_empty() || timetable.departures.iter().any(|d| d.days.is_empty()) {
            return Err(Refusal::new("Every departure needs a time and at least one day."));
        }
        for (i, a) in timetable.departures.iter().enumerate() {
            if timetable.departures[..i].iter().any(|b| b.at == a.at && b.days.days().any(|day| a.days.contains(day))) {
                return Err(Refusal::new(format!("The train is booked to leave twice at {} on the same day.", a.at)));
            }
        }
        if timetable.not_before.len() > service.stops.len() {
            return Err(Refusal::new("The timetable has more stops than the service."));
        }
        self.refuse_sundays(train, timetable)
    }

    fn book(&mut self, train: TrainId, timetable: Timetable, insisted: bool) -> Outcome<()> {
        let (calendar, now) = (self.calendar(), self.now());
        let service = self.services.get_mut(&train).ok_or_else(no_service)?;
        let mut due = timetable.next(&calendar, now).expect("checked: some day has a departure");
        // Booked again in the very second a turn began: that turn has gone.
        if service.running().is_some_and(|turn| turn.booked == Some(due)) {
            due = following(&timetable, &calendar, due);
        }
        let then = following(&timetable, &calendar, due);
        let words = timetable.words();
        service.booked = Some(Booked { table: timetable, due, then, order: self.next_booking, begins: due, insisted, workings: Vec::new(), drawn_for: Vec::new() });
        self.next_booking += 1;
        // Wagons it had finished loading for want of goods can be filled as more come.
        if service.next == 0 {
            service.done.clear();
        }
        let first = service.stops[0].terminal;
        let at = &self.stations[first.index()].name;
        self.note(format!("Train {} is booked to leave {at} at {words}.", train.0 + 1));
        self.redraw_and_tell(&[train]);
        Ok(())
    }

    /// Takes away a train's timetable: it goes round as fast as it can again.
    pub fn clear_timetable(&mut self, train: TrainId) -> Outcome<()> {
        self.refuse_if_bankrupt()?;
        let service = self.services.get_mut(&train).ok_or_else(no_service)?;
        if service.booked.take().is_none() {
            return Err(Refusal::new("That train has no timetable."));
        }
        self.note(format!("Train {} no longer runs to a timetable.", train.0 + 1));
        self.redraw_and_tell(&[]);
        Ok(())
    }

    /// Works out evenly spread departures for a train's service, `days` being the days
    /// it may run and `hours` the hours it may be out ([`Rules::running_hours`] unless
    /// the player says otherwise). Refuses, saying what would work, if one train cannot
    /// run so often. Departures are then moved, by no more than
    /// `Rules::departure_moves_most`, to where the train keeps clear of the others that are
    /// booked; one that no move would clear is left where it is, and the words say so, and
    /// how many turns would be clear if fewer would. Nothing is booked until the timetable is given to
    /// [`Simulation::set_timetable`].
    pub fn propose_timetable(
        &self,
        train: TrainId,
        frequency: Frequency,
        days: Weekdays,
        hours: Hours,
    ) -> Outcome<TimetableProposal> {
        if !self.services.contains_key(&train) {
            return Err(no_service());
        }
        let asked_for = days;
        let days = self.lawful_days(train, days);
        if days.is_empty() && !asked_for.is_empty() {
            return Err(Refusal::new("No train may run on a Sunday on that way."));
        }
        let turn = self
            .turn_time(train)
            .ok_or_else(|| Refusal::new("There is no way along the track between the stops of that service."))?;
        let count = i64::from(days.count());
        let (wanted, by, each) = match frequency {
            Frequency::Daily(n) => (i64::from(n) * count, count, "a day"),
            Frequency::Weekly(n) => (i64::from(n), 1, "a week"),
        };
        if wanted == 0 {
            return Err(Refusal::new("Choose at least one turn, and at least one day to run it on."));
        }
        let padded = |span: Span| (span.0 as f64 * (1.0 + self.rules.timetable_slack)).ceil() as i64;
        let fit = Fit {
            away: padded(turn.away()),
            turnround: padded(turn.turnround),
            days,
            hours,
            grain: (self.rules.timetable_minutes * 60).max(1),
        };
        let asked_turns = wanted;
        // It may be making as many as that already, though by a hair there is not the time.
        let made = || {
            let now = &self.clear_in_force(train)?.table;
            let same = i64::from(now.turns_a_week()) == wanted && now.departures.iter().all(|d| d.days == days);
            same.then(|| now.departures.clone())
        };
        if let Some(departures) = fit.week(wanted).or_else(made) {
            let wanted = Timetable { departures, not_before: Vec::new() };
            let asked: Vec<TimeOfDay> = wanted.departures.iter().map(|d| d.at).collect();
            let busy = self.busy_without(train);
            let (timetable, workings) = self.best_times(train, wanted, &busy, hours, |table, waits| fit.allows(table, waits));
            let moved: Vec<(TimeOfDay, TimeOfDay)> =
                asked.into_iter().zip(&timetable.departures).map(|(was, d)| (was, d.at)).filter(|(a, b)| a != b).collect();
            let mut words: Vec<String> = moved
                .iter()
                .map(|(was, is)| {
                    // It may have been clear, but only by waiting longer than this moves it.
                    let mut unmoved = timetable.clone();
                    let i = unmoved.departures.iter().position(|d| d.at == *is).expect("moved to it");
                    unmoved.departures[i].at = *was;
                    let workings = self.draw(train, &unmoved, &busy);
                    let clear = workings.get(i).is_some_and(|w| w.conflicts.is_empty());
                    let why = if clear { "so that it waits less for other trains" } else { "to keep clear of other trains" };
                    let by = i64::from(is.0) - i64::from(was.0);
                    let way = if by > 0 { "later" } else { "earlier" };
                    format!("The {was} is moved to {is}, {} {way}, {why}.", minutes(by.abs()))
                })
                .collect();
            // What would work comes first: a page may have room for little more.
            if workings.iter().any(|w| !w.conflicts.is_empty()) {
                words.splice(0..0, self.fewer_that_are_clear(train, &fit, asked_turns, by, each, &busy));
            }
            if days != asked_for {
                words.insert(0, "Sundays are left out: a province on the way allows no trains then.".into());
            }
            words.extend(self.no_time_words(&workings));
            words.extend(self.meeting_words(train, &workings));
            let conflicts = self.conflict_views(train, &workings);
            return Ok(TimetableProposal { timetable, turn, moved, words, conflicts });
        }
        let takes = format!(
            "A turn takes about {}, and the train needs {} before the next",
            span_words(turn.away()),
            span_words(turn.turnround)
        );
        if !fit.fits_a_day() && hours.length.0 < DAY {
            return Err(Refusal::new(format!(
                "{takes}: too long to be out and back {}. Let it run longer hours, or shorten the route.",
                hours.words()
            )));
        }
        let most = fit.most(by, wanted);
        if most > 0 {
            let trains = (wanted + most - 1) / most;
            return Err(Refusal::new(format!(
                "{takes}. Running {}, one train can make {} {each} and no more; {} {each} would take {trains} trains, and somewhere for them to pass.",
                hours.words(),
                most / by,
                wanted / by
            )));
        }
        let weekly = fit.most(1, wanted);
        Err(Refusal::new(match weekly {
            0 => format!("{takes}: too long to make a turn even once a week."),
            n => format!("{takes}: too long for a turn every day. One train could make {n} a week."),
        }))
    }

    /// The most turns below `wanted` a week, counting down in `by`s, that a train could make
    /// clear of the others, in words.
    fn fewer_that_are_clear(
        &self,
        train: TrainId,
        fit: &Fit,
        wanted: i64,
        by: i64,
        each: &str,
        busy: &Busy,
    ) -> Option<String> {
        (1..=(wanted - 1) / by).rev().find_map(|n| {
            let table = Timetable { departures: fit.week(n * by)?, not_before: Vec::new() };
            let (table, workings) = self.best_times(train, table, busy, fit.hours, |t, waits| fit.allows(t, waits));
            (!workings.is_empty() && workings.iter().all(|w| w.conflicts.is_empty()))
                .then(|| format!("{n} {each} would keep clear of other trains: {}.", table.words()))
        })
    }

    /// The next moment something is booked to happen after now, so that time can stop
    /// there on its way: a train leaves when its clock says, not a step later.
    pub(crate) fn next_booked_moment(&self) -> Option<f64> {
        self.services
            .values()
            .filter(|s| s.booked.is_some())
            .flat_map(|s| {
                let booked = s.booked.iter().flat_map(|b| [b.due, b.then]);
                booked.chain(s.leaves_at()).chain(s.booked_away()).collect::<Vec<_>>()
            })
            .map(|t| t.0 as f64)
            .filter(|t| *t > self.seconds())
            .min_by(f64::total_cmp)
    }

    /// Drops each turn that has not begun though the one after it is due.
    pub(crate) fn drop_missed_turns(&mut self, now: GameTime) {
        let calendar = self.calendar();
        let mut notes = Vec::new();
        for (train, service) in &mut self.services {
            while let Some(booked) = service.booked.as_mut().filter(|b| b.then <= now) {
                let missed = booked.due;
                booked.move_on(&calendar);
                let first = &self.stations[service.stops[0].terminal.index()].name;
                let why = if service.suspended {
                    "it was away collecting wagons".to_string()
                } else if service.next != 0 || service.running().is_some() {
                    "it was not back from the turn before".to_string()
                } else if service.arrived.is_none() && service.phase == crate::trains::Phase::Travelling {
                    format!("it had not got to {first}")
                } else {
                    match &service.kept_by {
                        Some(kept) => format!("it was waiting for Train {} to be clear", kept.train.0 + 1),
                        None => "it was still being worked".to_string(),
                    }
                };
                let date = calendar.date(missed);
                notes.push(format!(
                    "Train {} did not run its {} from {first} on {} {date}: {why}.",
                    train.0 + 1,
                    date.time_of_day(),
                    date.weekday.name(),
                ));
                service.turns.push_back(Turn::dropped(missed));
            }
        }
        for note in notes {
            self.note(note);
        }
    }
}

fn no_service() -> Refusal {
    Refusal::new("That train has no service. Set its route first.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fit(away: i64, turnround: i64, hours: Hours) -> Fit {
        Fit { away: away * 60, turnround: turnround * 60, days: Weekdays::EVERY_DAY, hours, grain: 300 }
    }

    fn working_day() -> Hours {
        Hours::between(TimeOfDay::hm(6, 0), TimeOfDay::hm(20, 0))
    }

    #[test]
    fn two_turns_a_day_are_spread_over_the_hours_trains_run() {
        let departures = fit(80, 20, working_day()).week(14).unwrap();
        assert_eq!(Timetable { departures, not_before: Vec::new() }.words(), "06:00 and 13:00, every day");
    }

    #[test]
    fn two_turns_a_week_fall_on_monday_and_thursday() {
        let six_days = Fit { days: Weekdays::SIX_DAYS, ..fit(80, 20, working_day()) };
        let departures = six_days.week(2).unwrap();
        assert_eq!(Timetable { departures, not_before: Vec::new() }.words(), "06:00, Mon and Thu");
    }

    #[test]
    fn the_last_turn_of_a_full_day_is_back_before_trains_stop_running() {
        // 14 hours hold nine turns of 80 minutes with 15 between them, but not ten.
        let full = fit(80, 15, working_day());
        let last = full.week(9 * 7).unwrap().last().unwrap().at;
        assert!(i64::from(last.0) + 80 * 60 <= 20 * 3600, "{last}");
        assert!(full.week(10 * 7).is_none());
        assert_eq!(full.most(7, 700), 9 * 7);
    }

    #[test]
    fn a_turn_longer_than_a_day_can_still_run_some_days_of_the_week() {
        let long = fit(30 * 60, 60, Hours::ALL);
        assert!(long.week(7).is_none());
        assert_eq!(long.week(3).unwrap()[0].days.count(), 3);
        assert_eq!(long.most(7, 700), 0);
        assert!(fit(30 * 60, 60, working_day()).week(1).is_none());
    }

    #[test]
    fn departures_after_midnight_are_booked_on_the_day_they_fall_on() {
        let night = Hours::between(TimeOfDay::hm(20, 0), TimeOfDay::hm(4, 0));
        let mondays = Fit { days: Weekdays::of(&[Weekday::Monday]), ..fit(60, 20, night) };
        let departures = mondays.week(2).unwrap();
        assert_eq!(Timetable { departures, not_before: Vec::new() }.words(), "00:00, Tue; 20:00, Mon");
    }

    #[test]
    fn a_timetable_of_mixed_days_finds_its_next_departure() {
        let calendar = Calendar::new(1870);
        let mut table = Timetable::at(&[TimeOfDay::hm(7, 0), TimeOfDay::hm(14, 30)], Weekdays::SIX_DAYS);
        table.departures.push(Departure { days: Weekdays::of(&[Weekday::Sunday]), at: TimeOfDay::hm(9, 0) });
        assert_eq!(table.words(), "07:00 and 14:30, Mon to Sat; 09:00, Sun");
        assert_eq!(table.turns_a_week(), 13);
        // 1 January 1870 was a Saturday.
        let after = |hours| table.next(&calendar, GameTime(0) + Span::hours(hours)).unwrap();
        assert_eq!(after(0), GameTime(0) + Span::hours(7));
        assert_eq!(after(8), GameTime(0) + Span::minutes(14 * 60 + 30));
        assert_eq!(after(15), GameTime(0) + Span::hours(24 + 9));
        assert_eq!(after(34), GameTime(0) + Span::hours(48 + 7));
    }
}
