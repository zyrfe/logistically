//! The timetable on a train's card: how it runs, when it is next out and how well it
//! keeps time, and a form for giving it times by how often it is wanted. The simulation
//! works out the times and says when one train cannot keep them; this only asks and
//! shows its answers.
use crate::{
    diagram,
    inspect::Selection,
    served::Served,
    sim::Sim,
    ui::{Act, Pick},
};
use bevy::prelude::*;
use logistically_core::{Calendar, GameTime, Span, TrainId, Weekdays};
use logistically_sim::{Frequency, Hours, ServiceView, Timetable, TurnState};

/// Turns a day, and turns a week, that have a button of their own.
const DAILY: [u32; 5] = [1, 2, 3, 4, 6];
const WEEKLY: [u32; 3] = [1, 2, 3];
/// The most turns a day or a week the form can ask for.
const MOST: u32 = 48;
/// What the form asks for when it is first opened on a train with no timetable.
const AT_FIRST: u32 = 2;
/// The latest turns told of on the page.
const TURNS_TOLD: usize = 3;
/// Meetings and conflicts told of in each list, before the rest are only counted: a few
/// lines each, as the page must fit on the screen with its buttons.
const TOLD: usize = 2;
/// The same for what would come of the times asked for.
const TOLD_OF_WANTED: usize = 3;

/// Something asked for on the timetable page.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ask {
    Open(TrainId),
    Back,
    /// This many turns a day or a week.
    Times(u32),
    More,
    Fewer,
    /// Count by the week and not by the day.
    ByWeek(bool),
    /// Run on Sundays as well as working days.
    Sundays(bool),
    /// Run day and night, and not only in the usual hours.
    Night(bool),
    /// Give the train the times shown.
    Set(TrainId),
    /// Give it them though they conflict with another train's. The page has said how.
    Insist(TrainId),
    Clear(TrainId),
}

/// What the player has chosen on the page and not yet set.
#[derive(Resource, PartialEq)]
pub struct Form {
    /// The train whose page is open.
    open: Option<TrainId>,
    times: u32,
    by_week: bool,
    sundays: bool,
    night: bool,
}

impl Default for Form {
    fn default() -> Self {
        Form { open: None, times: AT_FIRST, by_week: false, sundays: false, night: false }
    }
}

impl Form {
    /// The form filled in with what a train does already, as nearly as it can say it.
    fn of(train: TrainId, timetable: Option<&Timetable>) -> Form {
        let blank = Form { open: Some(train), ..default() };
        let Some(table) = timetable else {
            return blank;
        };
        let days = table.departures.first().map_or(Weekdays::NONE, |d| d.days);
        let sundays = table.departures.iter().any(|d| d.days.contains(logistically_core::Weekday::Sunday));
        let regular = [Weekdays::EVERY_DAY, Weekdays::SIX_DAYS].contains(&days)
            && table.departures.iter().all(|d| d.days == days);
        let times = if regular { table.departures.len() as u32 } else { table.turns_a_week() };
        Form { times: times.clamp(1, MOST), by_week: !regular, sundays, ..blank }
    }

    fn frequency(&self) -> Frequency {
        if self.by_week { Frequency::Weekly(self.times) } else { Frequency::Daily(self.times) }
    }

    fn days(&self) -> Weekdays {
        if self.sundays { Weekdays::EVERY_DAY } else { Weekdays::SIX_DAYS }
    }

    fn hours(&self, sim: &Sim) -> Hours {
        if self.night { Hours::ALL } else { sim.rules.running_hours() }
    }

    /// "2 a day, Mon to Sat, between 06:00 and 20:00".
    fn words(&self, sim: &Sim) -> String {
        format!(
            "{} a {}, {}, {}",
            self.times,
            if self.by_week { "week" } else { "day" },
            if self.sundays { "every day" } else { "Mon to Sat" },
            if self.night { "day and night".to_string() } else { format!("between {}", usual_hours(sim)) }
        )
    }
}

/// "06:00 and 20:00".
fn usual_hours(sim: &Sim) -> String {
    let hours = sim.rules.running_hours();
    let calendar = sim.calendar();
    let from = GameTime(i64::from(hours.from.0));
    format!("{} and {}", hours.from, calendar.time_of_day(from + hours.length))
}

pub struct TimetablePlugin;

impl Plugin for TimetablePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Form>()
            .add_systems(crate::sim::Replaced, |mut form: ResMut<Form>| *form = Form::default())
            .add_systems(Update, put_away);
    }
}

/// Picking something else closes the page, so the train's own card is there on return.
fn put_away(selection: Res<Selection>, mut form: ResMut<Form>) {
    if form.open.is_some_and(|train| selection.pick != Some(Pick::Train(train))) {
        form.open = None;
    }
}

/// Carries out what was asked on the page, and says what came of it.
pub fn act(ask: Ask, form: &mut Form, sim: &mut Sim) -> Option<String> {
    match ask {
        Ask::Open(train) => {
            *form = Form::of(train, sim.service_view(train).and_then(|s| s.timetable).as_ref());
        }
        Ask::Back => form.open = None,
        Ask::Times(n) => form.times = n,
        Ask::More => form.times = (form.times + 1).min(MOST),
        Ask::Fewer => form.times = form.times.saturating_sub(1).max(1),
        Ask::ByWeek(by_week) => {
            form.by_week = by_week;
            form.times = AT_FIRST;
        }
        Ask::Sundays(on) => form.sundays = on,
        Ask::Night(on) => form.night = on,
        Ask::Set(train) => {
            let set = sim
                .propose_timetable(train, form.frequency(), form.days(), form.hours(sim))
                .and_then(|proposal| {
                    let words = proposal.timetable.words();
                    sim.set_timetable(train, proposal.timetable).map(|()| words)
                });
            return Some(match set {
                Ok(words) => format!("Train {} is booked to leave at {words}.", train.0 + 1),
                Err(why) => why.0,
            });
        }
        Ask::Insist(train) => {
            let set = sim
                .propose_timetable(train, form.frequency(), form.days(), form.hours(sim))
                .and_then(|proposal| {
                    let words = proposal.timetable.words();
                    sim.insist_on_timetable(train, proposal.timetable).map(|()| words)
                });
            return Some(match set {
                Ok(words) => format!("Train {} is booked to leave at {words}, conflicts and all.", train.0 + 1),
                Err(why) => why.0,
            });
        }
        Ask::Clear(train) => {
            return Some(match sim.clear_timetable(train) {
                Ok(()) => format!("Train {} will run as often as it can.", train.0 + 1),
                Err(why) => why.0,
            });
        }
    }
    None
}

/// The lines a train's own card gives its timetable. Nothing for a train with no route.
pub fn summary(sim: &Sim, train: TrainId) -> String {
    let Some(service) = sim.service_view(train) else {
        return String::new();
    };
    format!("\n\n{}", running(sim, &service))
}

/// The buttons a train's own card has for it.
pub fn buttons(train: TrainId) -> [(String, Act); 2] {
    [("Timetable".into(), Act::Timetable(Ask::Open(train))), diagram_button(train)]
}

fn diagram_button(train: TrainId) -> (String, Act) {
    ("Line diagram".into(), Act::Diagram(diagram::Ask::Open(train)))
}

/// How it runs, when it is next out and how it has kept time.
fn running(sim: &Sim, service: &ServiceView) -> String {
    let (calendar, now) = (sim.calendar(), sim.now());
    let mut out = match &service.timetable {
        Some(_) => format!("Leaves at {}", service.runs),
        None => format!("Runs {}", service.runs.to_lowercase()),
    };
    if !service.next.is_empty() {
        let next: Vec<String> = service
            .next
            .iter()
            .map(|&due| format!("{}{}", moment(&calendar, now, due), if due < now { " (late)" } else { "" }))
            .collect();
        out += &format!("\nNext out: {}", next.join(", "));
    }
    if let Some(kept) = &service.punctuality {
        out += &format!("\n{}", kept.words);
    }
    out
}

/// The page itself, if it is open for this train: its words and its buttons.
pub fn page(sim: &Sim, served: &Served, form: &Form, train: TrainId) -> Option<(String, Vec<(String, Act)>)> {
    if form.open != Some(train) {
        return None;
    }
    let ask = |label: &str, ask: Ask| (label.to_string(), Act::Timetable(ask));
    let Some(service) = sim.service_view(train) else {
        return Some(("It has no route to run. Set one first.".into(), vec![ask("Back", Ask::Back)]));
    };
    let mut body = running(sim, &service);
    if let Some(turn) = service.turn_time {
        body += &format!(
            "\n\nA turn takes about {}: {} running and {} at stops. It then needs {} before the next.{}",
            span_words(turn.away()),
            span_words(turn.running),
            span_words(turn.standing),
            span_words(turn.turnround),
            if turn.measured { "" } else { " Some of this is a guess until it has been round." }
        );
    }
    let proposal = sim.propose_timetable(train, form.frequency(), form.days(), form.hours(sim));
    // How it does now makes way for what is being asked for, once that is something else.
    // The same request can bring other times than it did, as turns and other trains change.
    let table = service.timetable.as_ref();
    if *form == Form::of(train, table) || proposal.as_ref().is_ok_and(|p| table == Some(&p.timetable)) {
        body += &turns_told(sim, &service);
        body += &booked(sim, &service);
    }

    body += &journeys(sim, served, train);
    body += &format!("\n\nWANTED: {}", form.words(sim));
    let mut actions = Vec::new();
    let unit = if form.by_week { "week" } else { "day" };
    for &n in if form.by_week { &WEEKLY[..] } else { &DAILY[..] } {
        actions.push(ask(&format!("{n} a {unit}"), Ask::Times(n)));
    }
    actions.push(ask("+ One more", Ask::More));
    actions.push(ask("- One fewer", Ask::Fewer));
    actions.push(if form.by_week {
        ask("Count by the day", Ask::ByWeek(false))
    } else {
        ask("Count by the week", Ask::ByWeek(true))
    });
    actions.push(if form.sundays {
        ask("Working days only", Ask::Sundays(false))
    } else {
        ask("Every day", Ask::Sundays(true))
    });
    actions.push(if form.night {
        ask("Usual hours only", Ask::Night(false))
    } else {
        ask("Day and night", Ask::Night(true))
    });
    match proposal {
        Ok(proposal) if service.timetable.as_ref() == Some(&proposal.timetable) => {
            body += "\nThat is the timetable it has.";
        }
        Ok(proposal) => {
            body += &format!("\nIt would leave at {}.", proposal.timetable.words());
            body += &list(&proposal.words, TOLD_OF_WANTED);
            if proposal.conflicts.is_empty() {
                actions.push(ask("Set this timetable", Ask::Set(train)));
            } else {
                body += &format!("\nIN THE WAY OF OTHERS:{}", conflicts(&proposal.conflicts, TOLD));
                body += "\nChoose something else, or insist and let them hold each other up.";
                actions.push(ask("Insist on these times", Ask::Insist(train)));
            }
        }
        Err(why) => body += &format!("\nCANNOT BE DONE: {}", why.0),
    }
    if service.timetable.is_some() {
        actions.push(ask("Run as often as it can", Ask::Clear(train)));
    }
    actions.push(diagram_button(train));
    actions.push(ask("Back", Ask::Back));
    Some((body, actions))
}

/// What people make of the trains between the towns this one calls at, and what they would
/// make of twice as many: what there is to gain by adding to them.
fn journeys(sim: &Sim, served: &Served, train: TrainId) -> String {
    let Some(view) = sim.train_view(train) else {
        return String::new();
    };
    let calls = |station| view.stops.iter().any(|stop| Some(stop.terminal) == station);
    let towns: Vec<_> = sim.towns().into_iter().filter(|t| t.station.is_some() && calls(t.station)).map(|t| t.id).collect();
    let pairs = served.pairs(sim).into_iter().filter(|p| towns.contains(&p.from) && towns.contains(&p.to));
    let words: Vec<String> = pairs.map(|p| p.words).collect();
    if words.is_empty() { String::new() } else { format!("\n\nTravellers:{}", list(&words, TOLD)) }
}

/// Where a train with a timetable meets others, what is in its way, and how much track it
/// has booked, which is more than can be listed here and is on the line diagram.
fn booked(sim: &Sim, service: &ServiceView) -> String {
    let Some(view) = sim.train_bookings(service.train) else {
        return String::new();
    };
    let mut out = String::new();
    if !view.meetings.is_empty() {
        out += &format!("\n\nMeets others:{}", list(&view.meetings, TOLD));
    }
    if !view.conflicts.is_empty() {
        out += &format!("\n\nIN CONFLICT:{}", conflicts(&view.conflicts, TOLD));
    }
    if !view.bookings.is_empty() {
        out += &format!("\n\nIt has booked {} stretches of track: see the line diagram.", view.bookings.len());
    }
    out
}

/// Conflicts as a list, with the cure for trains at rest told once after it.
fn conflicts(found: &[logistically_sim::ConflictView], most: usize) -> String {
    let what: Vec<String> = found.iter().map(|c| c.what.clone()).collect();
    let mut out = list(&what, most);
    if found.iter().any(|c| c.between_turns) {
        out += "\n  A train stands at its first stop between turns. A second terminal beside that one, \
                or a route that begins elsewhere, would keep them apart.";
    }
    out
}

/// The first few lines, and how many more there are.
fn list(lines: &[String], most: usize) -> String {
    let mut out: String = lines.iter().take(most).map(|line| format!("\n  {line}")).collect();
    if lines.len() > most {
        out += &format!("\n  and {} more", lines.len() - most);
    }
    out
}

/// The last few turns it was booked to make, newest first.
fn turns_told(sim: &Sim, service: &ServiceView) -> String {
    let (calendar, now) = (sim.calendar(), sim.now());
    let mut out = String::new();
    for turn in service.turns.iter().rev().filter(|turn| turn.booked.is_some()).take(TURNS_TOLD) {
        let Some(booked) = turn.booked else { continue };
        let left = match turn.late {
            Some(late) if late.0 >= Span::MINUTE.0 => format!("left {} late", span_words(late)),
            _ => "left on time".to_string(),
        };
        let what = match turn.state {
            TurnState::Dropped => "DID NOT RUN".to_string(),
            TurnState::Running => format!("{left}, out now"),
            TurnState::Finished => left,
        };
        out += &format!("\n  {}: {what}", moment(&calendar, now, booked));
    }
    if out.is_empty() { out } else { format!("\n\nIts last turns:{out}") }
}

/// "Tue 06:00", with the date as well when it is not within days of now.
fn moment(calendar: &Calendar, now: GameTime, at: GameTime) -> String {
    let date = calendar.date(at);
    if (at - now).0.abs() < Span::days(6).0 {
        format!("{} {}", date.weekday.name(), date.time_of_day())
    } else {
        format!("{} {} {} {}", date.weekday.name(), date.day, date.month_name(), date.time_of_day())
    }
}

/// "50 min", "2 h", "2 h 10 min".
fn span_words(span: Span) -> String {
    let minutes = (span.0 + 30) / 60;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use logistically_core::{TimeOfDay, Weekday};

    #[test]
    fn the_form_opens_on_what_the_train_does_already() {
        let train = TrainId(0);
        let times = [TimeOfDay::hm(6, 0), TimeOfDay::hm(13, 0), TimeOfDay::hm(17, 0)];
        let form = Form::of(train, Some(&Timetable::at(&times, Weekdays::EVERY_DAY)));
        assert_eq!((form.frequency(), form.days()), (Frequency::Daily(3), Weekdays::EVERY_DAY));
        let twice = Timetable::at(&times[..1], Weekdays::of(&[Weekday::Monday, Weekday::Thursday]));
        let form = Form::of(train, Some(&twice));
        assert_eq!((form.frequency(), form.days()), (Frequency::Weekly(2), Weekdays::SIX_DAYS));
        assert_eq!(Form::of(train, None).frequency(), Frequency::Daily(AT_FIRST));
    }

    #[test]
    fn a_long_list_is_cut_short_and_counted() {
        let lines: Vec<String> = (1..=5).map(|n| n.to_string()).collect();
        assert_eq!(list(&lines[..3], 3), "\n  1\n  2\n  3");
        assert_eq!(list(&lines, 3), "\n  1\n  2\n  3\n  and 2 more");
    }

    #[test]
    fn a_moment_far_off_is_given_its_date() {
        let calendar = Calendar::new(1870);
        let six = |day| GameTime(0) + Span::days(day) + Span::hours(6);
        assert_eq!(moment(&calendar, GameTime(0), six(2)), "Mon 06:00");
        assert_eq!(moment(&calendar, GameTime(0), six(9)), "Mon 10 Jan 06:00");
    }
}
