//! Everything that has happened, and what the keys do.
use super::{Ask, View, note};
use crate::{
    format::day,
    sheet::Tone,
    table::{Button, Column, Line, Part, toned},
    ui::{Act, Pick},
};
use logistically_sim::{NewsKind, NewsPlace, Weight};

/// What pressing a line of news does.
pub fn go_to(about: Option<NewsPlace>) -> Option<Act> {
    about.map(|about| {
        Act::GoTo(match about {
            NewsPlace::Train(train) => Pick::Train(train),
            NewsPlace::Site(site) => Pick::Site(site),
        })
    })
}

pub fn tone(weight: Weight) -> Tone {
    match weight {
        Weight::Quiet => Tone::Quiet,
        Weight::Notable => Tone::Plain,
        Weight::Trouble => Tone::Warn,
    }
}

pub fn history(view: &View) -> Vec<Part> {
    let calendar = view.sim.calendar();
    let only = view.desk.only;
    let mut buttons = vec![Button::new("All", Act::Report(Ask::Only(None))).chosen(only.is_none())];
    buttons.extend(
        NewsKind::ALL.map(|kind| Button::new(kind.name(), Act::Report(Ask::Only(Some(kind)))).chosen(only == Some(kind))),
    );
    let mut parts = vec![Part::Choices(buttons)];
    let news: Vec<_> = view.sim.news_since(0).into_iter().filter(|n| only.is_none_or(|kind| kind == n.kind)).collect();
    if news.is_empty() {
        parts.push(note(match only {
            None => "Nothing has happened yet.".to_string(),
            Some(kind) => format!("No news of {} yet.", kind.name().to_lowercase()),
        }));
        return parts;
    }
    let all = news.len();
    let lines: Vec<Line> = news
        .into_iter()
        .rev()
        .take(view.desk.lines)
        .map(|news| {
            let line = Line::new(vec![
                toned(day(&calendar, news.time), Tone::Quiet),
                toned(news.kind.name(), Tone::Quiet),
                toned(news.text, tone(news.weight)),
            ]);
            match go_to(news.about) {
                Some(act) => line.act(act),
                None => line,
            }
        })
        .collect();
    let shown = lines.len();
    parts.push(Part::Table {
        columns: vec![Column::words("Date", 11), Column::words("About", 9), Column::rest("What happened", 30)],
        sorted: None,
        lines,
    });
    parts.extend(super::more(shown, all));
    parts
}

pub fn keys() -> Vec<Part> {
    let reports: Vec<(&str, &str)> = super::Report::ALL.map(|r| (r.key().1, r.tip())).to_vec();
    let groups: [(&str, Vec<(&str, &str)>); 4] = [
        ("Getting about", vec![
            ("W A S D", "Move, or the arrow keys; Shift moves faster"),
            ("Q E", "Turn"),
            ("Wheel", "Nearer and farther"),
            ("Middle drag", "Turn and tilt"),
            ("M", "The map"),
        ]),
        ("The clock", vec![
            ("Space", "Stop, and go on"),
            ("1 to 8", "Real time up to five days a second"),
            ("- and =", "Slower and faster"),
        ]),
        ("Tools", vec![
            ("T", "Plan track; click a ringed end, then where it should go"),
            ("R F", "Raise and lower the far end, or the joint picked"),
            ("Backspace", "Take back the last piece"),
            ("B", "Build a terminal on open track"),
            ("G", "Tip spoil"),
            ("L", "Show the plots of land"),
            ("Esc", "Put down a tool, close a report, then the menu"),
        ]),
        ("The company", [vec![("C", "The company's card: orders, loans, land"), ("V", "The line diagram"), ("F2", "Take a picture")], reports].concat()),
    ];
    let mut parts = Vec::new();
    for (name, keys) in groups {
        parts.push(vec![
            Part::Head(name.into()),
            Part::Keys(keys.into_iter().map(|(key, does)| (key.to_string(), does.to_string())).collect()),
        ]);
    }
    // The company's keys are as many as all the others.
    let company = parts.split_off(parts.len() - 1);
    vec![Part::Beside(vec![parts.concat(), company.concat()])]
}
