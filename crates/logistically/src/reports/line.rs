//! What the line that stands costs to keep and what harms it: its structures and their
//! age, what is shut or slowed now, and what has struck it against what was advised.
use super::{Ask, Key, List, Made, Structure, View, note, number, word};
use crate::{
    format::{count, day, share},
    sheet::{Tone, Words},
    sim::Sim,
    table::{Button, Cell, Column, Line, Part, cell, toned},
    ui::Act,
};
use logistically_core::Money;
use logistically_land::{EdgeId, Keeping};
use logistically_sim::{HazardRecordLine, Protection, StructureUpkeepView, Wear};

/// Closures told of in the corner of the screen; the rest are only counted there.
const TOLD: usize = 2;

/// Something that costs money and is asked about first.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Order {
    Renew { edge: EdgeId, what: Keeping, from: f64 },
    /// Build a protection along a stretch of the hazard record, by its number.
    Guard(usize, Protection),
}

/// Carries out what a report asks of the simulation, and says what came of it.
pub fn order(ask: Ask, sim: &mut Sim) -> Option<String> {
    Some(match ask {
        Ask::Give(Order::Renew { edge, what, from }) => match sim.renew_structure(edge, what, from) {
            Ok(cost) => format!("{} to be renewed: {cost} paid.", what.name()),
            Err(why) => why.0,
        },
        Ask::Give(Order::Guard(stretch, protection)) => match sim.guard_stretch(stretch, protection) {
            Ok(cost) => format!("Ordered: {cost} paid. The line is guarded from the day it is finished."),
            Err(why) => why.0,
        },
        Ask::RenewAsDue(on) => match sim.set_renew_as_due(on) {
            Ok(()) if on => "Everything will be renewed as it falls due, while there is money.".into(),
            Ok(()) => "Nothing will be renewed without your order.".into(),
            Err(why) => why.0,
        },
        _ => return None,
    })
}

/// The button for an order, and once it is pressed the question and its answers.
fn offer(view: &View, order: Order, label: String, question: String, tip: String) -> Vec<Part> {
    let ask = |ask: Ask| Act::Report(ask);
    if view.desk.weighing == Some(order) {
        return vec![Part::Row(
            Words::toned(question, Tone::Warn),
            vec![Button::new("Yes", ask(Ask::Give(order))).lead(), Button::new("No", ask(Ask::Weigh(None)))],
        )];
    }
    vec![Part::Buttons(vec![Button::new(label, ask(Ask::Weigh(Some(order)))).tip(tip)])]
}

fn days(days: f64) -> String {
    let days = days.ceil().max(1.0);
    format!("{} day{}", count(days), if days == 1.0 { "" } else { "s" })
}

fn times(n: u32) -> String {
    match n {
        0 => "never".into(),
        1 => "once".into(),
        2 => "twice".into(),
        n => format!("{n} times"),
    }
}

// ---- Structures ------------------------------------------------------------------------

fn wear_words(wear: Wear) -> (&'static str, Tone) {
    match wear {
        Wear::Sound => ("sound", Tone::Good),
        Wear::DueSoon => ("due soon", Tone::Plain),
        Wear::Overdue => ("worn out", Tone::Warn),
        Wear::Spent => ("past use", Tone::Warn),
    }
}

pub fn structures(view: &View) -> Made {
    let sim = view.sim;
    let calendar = sim.calendar();
    let upkeep = sim.upkeep();
    let mut parts = vec![
        Part::Figures(vec![
            ("Keeping the line, a year".into(), Words::new(upkeep.a_year.to_string())),
            ("Banks and cuttings".into(), Words::new(upkeep.earthworks.to_string())),
            ("Structures".into(), Words::new((upkeep.a_year - upkeep.earthworks).to_string())),
        ]),
        Part::Row(Words::toned("What the line costs to keep each year, the rails and ties apart.", Tone::Quiet), vec![
            Button::new("Renew everything as it falls due", Act::Report(Ask::RenewAsDue(!upkeep.renew_as_due)))
                .chosen(upkeep.renew_as_due)
                .tip("A standing order, for as long as there is money. It covers what is overdue already"),
        ]),
    ];
    if upkeep.structures.is_empty() {
        parts.push(Part::quiet("There is no bridge, tunnel, culvert or other structure on the open line."));
        return (parts, None);
    }
    let is_it = |s: &StructureUpkeepView, k: Structure| s.edge == k.edge && s.what == k.what && (s.from - k.from).abs() < 0.01;
    if let Some(s) = view.desk.structure.and_then(|k| upkeep.structures.iter().find(|s| is_it(s, k))) {
        parts.extend(one_structure(view, s));
        parts.push(Part::Head("Every structure".into()));
    }
    let mut list = List::new(
        vec![
            Column::words("Structure", 18),
            Column::rest("Where", 20),
            Column::words("Wear", 9).tip("Trains go slowly over what is worn out, and not at all over what is past use"),
            Column::figure("Age", 9).tip("Years since it was built or last renewed"),
            Column::figure("Renew by", 11),
            Column::figure("A year", 8).tip("What it costs a year to keep"),
            Column::figure("Renewal", 10),
        ],
        (4, false),
    );
    for s in &upkeep.structures {
        let (wear, tone) = wear_words(s.wear);
        let name = Structure { edge: s.edge, what: s.what, from: s.from, at: s.at.as_vec2().into() };
        let unknown = |words: &str| (Key::None, toned(words, Tone::Quiet));
        list.row(
            vec![
                (word(s.name), cell(s.name)),
                (word(&s.place), cell(s.place.clone())),
                if s.renewing_until.is_some() {
                    (number(-1.0), toned("renewing", Tone::Heading))
                } else {
                    (number(f64::from(s.wear as u8)), toned(wear, tone))
                },
                s.age.map_or_else(|| unknown("-"), |age| (number(age), cell(if age < 1.0 { "new".into() } else { format!("{age:.0} years") }))),
                s.due.map_or_else(|| unknown("never"), |due| (number(due.0 as f64), cell(day(&calendar, due)))),
                (number(s.a_year.as_dollars()), cell(s.a_year.to_string())),
                if s.lasts.is_some() { (number(s.renewal.as_dollars()), cell(s.renewal.to_string())) } else { unknown("-") },
            ],
            Some(Act::Report(Ask::Structure(name))),
            view.desk.structure.is_some_and(|k| is_it(s, k)),
        );
    }
    let (table, sorted) = list.done(view);
    parts.extend(table);
    (parts, sorted)
}

fn one_structure(view: &View, s: &StructureUpkeepView) -> Vec<Part> {
    let calendar = view.sim.calendar();
    let lasts = s.lasts.map_or("It lasts for ever.".to_string(), |years| format!("One lasts about {years:.0} years."));
    let spent = s.spent.map_or(String::new(), |at| format!(" Left alone it is past use on {}.", day(&calendar, at)));
    let mut parts = vec![
        Part::Head(format!("{} {}", s.name, s.place)),
        Part::Text(Words::new(format!("{:.0} m long, {} when it was built. {lasts}{spent}", s.to - s.from, s.first_cost))),
    ];
    if let Some(until) = s.renewing_until {
        parts.push(Part::Text(Words::toned(format!("It is being renewed, until {}.", day(&calendar, until)), Tone::Heading)));
    } else if s.lasts.is_some() {
        let shut = if s.shut_days > 0.0 { format!("the line is shut there for {}", days(s.shut_days)) } else { "the line stays open".into() };
        parts.extend(offer(
            view,
            Order::Renew { edge: s.edge, what: s.what, from: s.from },
            format!("Renew it: {}, {shut}", s.renewal),
            format!("Renew it now for {}? {}.", s.renewal, capital(&shut)),
            "Paid for at once".into(),
        ));
    }
    parts
}

// ---- Hazards ---------------------------------------------------------------------------

/// What shuts or slows the line now, for the corner of the screen.
pub fn shut_now(sim: &Sim) -> Vec<Line> {
    let closures = sim.closures();
    let more = closures.len().saturating_sub(TOLD);
    let look = |at: bevy::math::DVec2| Act::Look(at.x as f32, at.y as f32);
    let mut lines: Vec<Line> = closures
        .iter()
        .take(TOLD)
        .map(|c| Line::new(vec![toned(format!("{}.", c.words), if c.limit.is_some() { Tone::Plain } else { Tone::Warn })]).act(look(c.at)))
        .collect();
    if more > 0 {
        lines.push(Line::new(vec![toned(format!("And {more} more shut or slowed: see Building, Hazards (U)"), Tone::Warn)]));
    }
    lines
}

fn closures(view: &View) -> Vec<Part> {
    let calendar = view.sim.calendar();
    let lines: Vec<Line> = view
        .sim
        .closures()
        .into_iter()
        .map(|c| {
            let state = if c.limit.is_some() { toned("slowed", Tone::Plain) } else { toned("SHUT", Tone::Warn) };
            let date = |at: Option<logistically_core::GameTime>| at.map_or("-".to_string(), |at| day(&calendar, at));
            Line::new(vec![state, cell(c.words), cell(date(c.since)), cell(date(c.until)), cell(crate::format::sum(c.cost))])
                .act(Act::Look(c.at.x as f32, c.at.y as f32))
        })
        .collect();
    if lines.is_empty() {
        return vec![Part::Text(Words::toned("The whole line is open.", Tone::Good).then(" Snow on the rails is not counted here.", Tone::Quiet))];
    }
    let columns = vec![
        Column::words("", 7),
        Column::rest("Shut or slowed now", 30),
        Column::figure("Since", 11),
        Column::figure("Until", 11).tip("As things stand"),
        Column::figure("Cost so far", 11),
    ];
    vec![Part::Table { columns, sorted: None, lines }]
}

/// "1 in 6 years", "2.1 a year".
fn rate(a_year: f64) -> String {
    match a_year {
        ..=0.0 => "-".into(),
        ..0.7 => format!("1 in {} years", count((1.0 / a_year).round().max(2.0))),
        _ => format!("{a_year:.1} a year"),
    }
}

fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or(String::new(), |c| c.to_uppercase().chain(letters).collect())
}

pub fn hazards(view: &View) -> Made {
    let sim = view.sim;
    let mut parts = closures(view);
    let record = sim.hazard_record();
    if record.stretches.is_empty() {
        parts.push(Part::quiet(if sim.country().is_none() {
            "What threatens the line is not known until the country is surveyed."
        } else {
            "Nothing is known to threaten the open line."
        }));
        return (parts, None);
    }
    parts.push(if record.struck == 0 {
        let held = if record.held > 0 { format!(" Its guards have held off {}.", record.held) } else { String::new() };
        Part::Text(Words::new(format!("Nothing has struck the line yet.{held}")))
    } else {
        Part::Figures(vec![
            ("The line was struck".into(), Words::new(times(record.struck))),
            ("Its guards held off".into(), Words::new(if record.held > 0 { format!("{} more", record.held) } else { "none".into() })),
            (
                "That shut it for".into(),
                Words::new(format!("{} hour{}", count(record.hours), if record.hours.round() == 1.0 { "" } else { "s" })),
            ),
            ("And cost".into(), Words::new(record.cost.to_string())),
        ])
    });
    if let Some((number, line)) = view.desk.stretch.and_then(|n| record.stretches.iter().find(|(m, _)| *m == n)) {
        parts.extend(one_stretch(view, *number, line));
        parts.push(Part::Head("Everything that threatens the line".into()));
    } else {
        parts.push(note("Press a line to go there and see what could guard it."));
    }
    let mut list = List::new(
        vec![
            Column::words("Hazard", 19),
            Column::rest("Where", 18),
            Column::figure("To expect", 14).tip("Strikes to be expected there now, with the guards there are"),
            Column::figure("Advised", 8).tip("Strikes the advice would have had by now"),
            Column::figure("Struck", 7),
            Column::figure("Held", 5).tip("Strikes that a guard kept off the line"),
            Column::figure("Shut, h", 8),
            Column::figure("Cost", 10),
        ],
        (7, true),
    );
    for (n, line) in &record.stretches {
        let gone = line.metres <= 0.0;
        let tally = |n: u32| -> (Key, Cell) { (number(f64::from(n)), cell(if n == 0 { "-".into() } else { n.to_string() })) };
        // Twice what was to be expected, and more than chance would have it.
        let unlucky = f64::from(line.struck) > 2.0 * line.advised + 1.0;
        list.row(
            vec![
                (word(line.name), cell(capital(line.name))),
                (word(&line.place), cell(line.place.clone())),
                if gone { (Key::None, toned("no longer", Tone::Quiet)) } else { (number(line.a_year), cell(rate(line.a_year))) },
                (number(line.advised), cell(format!("{:.1}", line.advised))),
                (number(f64::from(line.struck)), Cell { tone: if unlucky { Tone::Warn } else { Tone::Plain }, ..tally(line.struck).1 }),
                tally(line.held),
                (number(line.hours), cell(if line.hours < 0.5 { "-".into() } else { count(line.hours) })),
                (number(line.cost.as_dollars()), cell(crate::format::sum(line.cost))),
            ],
            Some(Act::Report(Ask::Stretch(*n, line.at.as_vec2().into()))),
            view.desk.stretch == Some(*n),
        );
    }
    let (table, sorted) = list.done(view);
    parts.extend(table);
    (parts, sorted)
}

fn one_stretch(view: &View, number: usize, line: &HazardRecordLine) -> Vec<Part> {
    let since = day(&view.sim.calendar(), line.since);
    let guards = if line.guards.is_empty() {
        "Nothing guards it.".to_string()
    } else {
        let names: Vec<&str> = line.guards.iter().map(|g| g.name()).collect();
        format!("Guarded by {}.", names.join(", "))
    };
    let mut parts = vec![
        Part::Head(format!("{} {}", capital(line.name), line.place)),
        Part::Text(
            Words::new(format!("Over {} m of line. {guards}", count(line.metres))).then(
                format!(
                    "\nSince {since} {}, with {} held off. The advice was {:.1} strikes, or {:.1} with no guard.",
                    if line.struck == 0 { "nothing has struck it".into() } else { format!("it has been struck {}", times(line.struck)) },
                    line.held,
                    line.advised,
                    line.unguarded,
                ),
                Tone::Quiet,
            ),
        ),
    ];
    let offers = view.sim.guards_for(number);
    if offers.is_empty() {
        parts.push(Part::quiet("Nothing more that could be built there would stop enough of them."));
    }
    let short = |cost: Money| if cost > view.sim.land.company.funds { " The company has not the money." } else { "" };
    for o in offers {
        let terms = format!("{}: {}, {} to build, stops {}", o.name, o.cost, days(o.days), share(o.removes));
        parts.extend(offer(
            view,
            Order::Guard(number, o.protection),
            terms,
            format!("Build {} along {} m of line for {}?{}", o.name.to_lowercase(), count(o.metres), o.cost, short(o.cost)),
            "Paid for at once, and built between trains by hired men".into(),
        ));
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_and_times_read_as_words() {
        assert_eq!((rate(0.0), rate(1.0 / 6.0), rate(2.14)), ("-".into(), "1 in 6 years".into(), "2.1 a year".into()));
        assert_eq!([times(0), times(1), times(2), times(5)], ["never", "once", "twice", "5 times"]);
        assert_eq!([days(0.2), days(12.4)], ["1 day", "13 days"]);
    }
}
