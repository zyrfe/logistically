//! The timetable on a train's card: how it runs, when it is next out and how well it
//! keeps time, and a form for giving it times by how often it is wanted. The simulation
//! works out the times and says when one train cannot keep them; this only asks and
//! shows its answers.
use crate::{
    diagram,
    inspect::{Selection, capital},
    served::Served,
    sheet::{Tone, Words},
    sim::Sim,
    table::{Button, Part},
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
/// lines each, so that the page is not a long one.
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
    /// Whether the page is open, for whichever train it is.
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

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
        // Pressed again, what is chosen already changes nothing.
        Ask::ByWeek(by_week) if by_week == form.by_week => {}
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

/// What a train's own card says of its timetable, with the buttons for it. Nothing for a
/// train with no route.
pub fn summary(sim: &Sim, train: TrainId) -> Vec<Part> {
    let Some(service) = sim.service_view(train) else {
        return Vec::new();
    };
    let mut parts = vec![Part::Head("Its timetable".into())];
    parts.extend(running(sim, &service));
    parts.push(Part::Buttons(vec![Button::new("Timetable", Act::Timetable(Ask::Open(train))), diagram_button(train)]));
    parts
}

fn diagram_button(train: TrainId) -> Button {
    Button::new("Line diagram", Act::Diagram(diagram::Ask::Open(train)))
}

/// How it runs, when it is next out and how it has kept time.
fn running(sim: &Sim, service: &ServiceView) -> Vec<Part> {
    let (calendar, now) = (sim.calendar(), sim.now());
    let mut facts = vec![match &service.timetable {
        Some(_) => ("Leaves at".to_string(), Words::new(&service.runs)),
        None => ("Runs".to_string(), Words::new(service.runs.to_lowercase())),
    }];
    if !service.next.is_empty() {
        let mut next = Words::default();
        for (i, &due) in service.next.iter().enumerate() {
            next = next.then(format!("{}{}", if i == 0 { "" } else { ", " }, moment(&calendar, now, due)), Tone::Plain);
            if due < now {
                next = next.then(" (late)", Tone::Warn);
            }
        }
        facts.push(("Next out".to_string(), next));
    }
    let mut parts = vec![Part::Facts(facts)];
    if let Some(kept) = &service.punctuality {
        let tone = if kept.late + kept.dropped == 0 { Tone::Good } else { Tone::Plain };
        parts.push(Part::Small(Words::toned(&kept.words, tone)));
    }
    parts
}

/// The page, as the card shows it: buttons beside its name, what it says, and at the foot
/// what gives the train the times asked for.
pub struct TimesPage {
    pub beside: Vec<Button>,
    pub parts: Vec<Part>,
    pub foot: Vec<Part>,
}

/// The page itself, if it is open for this train.
pub fn page(sim: &Sim, served: &Served, form: &Form, train: TrainId) -> Option<TimesPage> {
    if form.open != Some(train) {
        return None;
    }
    let ask = |label: &str, ask: Ask| Button::new(label, Act::Timetable(ask));
    let back = ask("Back", Ask::Back).tip("To the train's own card");
    let Some(service) = sim.service_view(train) else {
        let none = Part::Small(Words::new("It has no route to run. Set one first."));
        return Some(TimesPage { beside: vec![back], parts: vec![none], foot: Vec::new() });
    };
    let mut parts = running(sim, &service);

    parts.push(Part::Head("Times wanted".into()));
    parts.push(Part::Choices(vec![
        ask("Count by the day", Ask::ByWeek(false)).chosen(!form.by_week),
        ask("Count by the week", Ask::ByWeek(true)).chosen(form.by_week),
    ]));
    let unit = if form.by_week { "week" } else { "day" };
    let often = if form.by_week { &WEEKLY[..] } else { &DAILY[..] };
    parts.push(Part::Choices(
        often.iter().map(|&n| ask(&format!("{n} a {unit}"), Ask::Times(n)).chosen(form.times == n)).collect(),
    ));
    parts.push(Part::Buttons(vec![
        ask("+ One more", Ask::More).only_if(form.times < MOST, format!("{MOST} a {unit} is the most.")),
        ask("- One fewer", Ask::Fewer).only_if(form.times > 1, format!("Once a {unit} is the fewest.")),
    ]));
    parts.push(Part::Choices(vec![
        ask("Working days only", Ask::Sundays(false)).chosen(!form.sundays),
        ask("Every day", Ask::Sundays(true)).chosen(form.sundays),
    ]));
    parts.push(Part::Choices(vec![
        ask("Usual hours only", Ask::Night(false)).chosen(!form.night),
        ask("Day and night", Ask::Night(true)).chosen(form.night),
    ]));

    // What would come of it, which stays in sight at the foot with the button for it.
    let mut foot = vec![Part::Head("The times this gives".into())];
    let proposal = sim.propose_timetable(train, form.frequency(), form.days(), form.hours(sim));
    let table = service.timetable.as_ref();
    // How it does now makes way for what is being asked for, once that is something else.
    // The same request can bring other times than it did, as turns and other trains change.
    let as_it_is = *form == Form::of(train, table) || proposal.as_ref().is_ok_and(|p| table == Some(&p.timetable));
    let mut buttons = Vec::new();
    let asked = Words::new(format!("{}.", capital(&form.words(sim))));
    match proposal {
        Ok(proposal) if table == Some(&proposal.timetable) => {
            foot.push(Part::Small(asked.then("\nThat is the timetable it has.", Tone::Good)));
        }
        Ok(proposal) => {
            foot.push(Part::Small(asked.then(format!("\nIt would leave at {}.", proposal.timetable.words()), Tone::Plain)));
            if proposal.conflicts.is_empty() {
                buttons.push(ask("Set this timetable", Ask::Set(train)).lead());
            } else {
                parts.push(Part::Head("In the way of others".into()));
                parts.extend(conflicts(&proposal.conflicts, TOLD));
                foot.push(Part::Small(Words::new("Some of these are in the way of other trains. Choose something else, or insist and let them hold each other up.")));
                buttons.push(ask("Insist on these times", Ask::Insist(train)));
            }
            parts.extend(paragraphs(&proposal.words, TOLD_OF_WANTED, Tone::Quiet));
        }
        Err(why) => {
            foot.push(Part::Small(asked));
            foot.push(Part::Warning(Words::new(format!("It cannot be done: {}", why.0))));
        }
    }
    if table.is_some() {
        buttons.push(ask("Run as often as it can", Ask::Clear(train)));
    }

    if let Some(turn) = service.turn_time {
        parts.push(Part::Head("A turn".into()));
        let facts = [
            ("Takes about", span_words(turn.away())),
            ("Running", span_words(turn.running)),
            ("At stops", span_words(turn.standing)),
            ("Needed before the next", span_words(turn.turnround)),
        ];
        parts.push(Part::Facts(facts.map(|(name, long)| (name.to_string(), Words::new(long))).into()));
        if !turn.measured {
            parts.push(Part::Small(Words::toned("Some of this is a guess until it has been round.", Tone::Quiet)));
        }
    }
    if as_it_is {
        parts.extend(turns_told(sim, &service));
        parts.extend(booked(sim, &service));
    }
    parts.extend(journeys(sim, served, train));
    if !buttons.is_empty() {
        foot.push(Part::Buttons(buttons));
    }
    Some(TimesPage { beside: vec![diagram_button(train), back], parts, foot })
}

/// What people make of the trains between the towns this one calls at, and what they would
/// make of twice as many: what there is to gain by adding to them.
fn journeys(sim: &Sim, served: &Served, train: TrainId) -> Vec<Part> {
    let Some(view) = sim.train_view(train) else {
        return Vec::new();
    };
    let calls = |station| view.stops.iter().any(|stop| Some(stop.terminal) == station);
    let towns: Vec<_> = sim.towns().into_iter().filter(|t| t.station.is_some() && calls(t.station)).map(|t| t.id).collect();
    let pairs = served.pairs(sim).into_iter().filter(|p| towns.contains(&p.from) && towns.contains(&p.to));
    let words: Vec<String> = pairs.map(|p| p.words).collect();
    if words.is_empty() { Vec::new() } else { told("Travellers", &words) }
}

/// Where a train with a timetable meets others, what is in its way, and how much track it
/// has booked, which is more than can be listed here and is on the line diagram.
fn booked(sim: &Sim, service: &ServiceView) -> Vec<Part> {
    let Some(view) = sim.train_bookings(service.train) else {
        return Vec::new();
    };
    let mut parts = Vec::new();
    if !view.conflicts.is_empty() {
        parts.push(Part::Head("In conflict".into()));
        parts.extend(conflicts(&view.conflicts, TOLD));
    }
    if !view.meetings.is_empty() {
        parts.extend(told("Meets others", &view.meetings));
    }
    if !view.bookings.is_empty() {
        let words = format!("It has booked {} stretches of track: see the line diagram.", view.bookings.len());
        parts.push(Part::Small(Words::toned(words, Tone::Quiet)));
    }
    parts
}

/// Conflicts as a list, with the cure for trains at rest told once after it.
fn conflicts(found: &[logistically_sim::ConflictView], most: usize) -> Vec<Part> {
    let what: Vec<String> = found.iter().map(|c| c.what.clone()).collect();
    let mut parts = vec![Part::Warning(Words::new(list(&what, most)))];
    if found.iter().any(|c| c.between_turns) {
        let cure = "A train stands at its first stop between turns. A second terminal beside that one, \
                    or a route that begins elsewhere, would keep them apart.";
        parts.push(Part::Small(Words::toned(cure, Tone::Quiet)));
    }
    parts
}

fn told(head: &str, lines: &[String]) -> Vec<Part> {
    let mut parts = vec![Part::Head(head.into())];
    parts.extend(paragraphs(lines, TOLD, Tone::Plain));
    parts
}

/// The first few, each standing apart as it runs to several lines, and how many more.
fn paragraphs(lines: &[String], most: usize, tone: Tone) -> Vec<Part> {
    let mut parts: Vec<Part> = lines.iter().take(most).map(|line| Part::Small(Words::toned(line, tone))).collect();
    if lines.len() > most {
        parts.push(Part::Small(Words::toned(format!("and {} more", lines.len() - most), Tone::Quiet)));
    }
    parts
}

/// The first few lines, and how many more there are.
fn list(lines: &[String], most: usize) -> String {
    let mut out = lines.iter().take(most).cloned().collect::<Vec<_>>().join("\n");
    if lines.len() > most {
        out += &format!("\nand {} more", lines.len() - most);
    }
    out
}

/// The last few turns it was booked to make, newest first.
fn turns_told(sim: &Sim, service: &ServiceView) -> Vec<Part> {
    let (calendar, now) = (sim.calendar(), sim.now());
    let mut facts = Vec::new();
    for turn in service.turns.iter().rev().filter(|turn| turn.booked.is_some()).take(TURNS_TOLD) {
        let Some(booked) = turn.booked else { continue };
        let (left, tone) = match turn.late {
            Some(late) if late.0 >= Span::MINUTE.0 => (format!("left {} late", span_words(late)), Tone::Warn),
            _ => ("left on time".to_string(), Tone::Good),
        };
        let what = match turn.state {
            TurnState::Dropped => Words::toned("did not run", Tone::Warn),
            TurnState::Running => Words::toned(left, tone).then(", out now", Tone::Plain),
            TurnState::Finished => Words::toned(left, tone),
        };
        facts.push((moment(&calendar, now, booked), what));
    }
    if facts.is_empty() { Vec::new() } else { vec![Part::Head("Its last turns".into()), Part::Facts(facts)] }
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
        assert_eq!(list(&lines[..3], 3), "1\n2\n3");
        assert_eq!(list(&lines, 3), "1\n2\n3\nand 2 more");
    }

    #[test]
    fn a_moment_far_off_is_given_its_date() {
        let calendar = Calendar::new(1870);
        let six = |day| GameTime(0) + Span::days(day) + Span::hours(6);
        assert_eq!(moment(&calendar, GameTime(0), six(2)), "Mon 06:00");
        assert_eq!(moment(&calendar, GameTime(0), six(9)), "Mon 10 Jan 06:00");
    }
}
