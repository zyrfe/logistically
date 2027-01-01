//! Who draws water, where from, and what each gets month by month. Water is counted only in
//! a country: bare land has no rivers to draw on.
use super::{Ask, Key, List, Made, View, note, number, word};
use crate::{
    format::{count, distance, quantity, share, sum},
    sheet::{Tone, Words},
    sim::Sim,
    table::{Button, Cell, Column, Line, Part, cell, toned},
    ui::{Act, Pick},
};
use logistically_core::Money;
use logistically_sim::{WaterUseView, WaterUser, WaterView};

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// How someone stands for water.
#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub enum Standing {
    Enough,
    /// Short in so many months, but not in this one.
    ShortAtTimes(usize),
    ShortNow,
    /// There is no water in reach.
    Dry,
}

impl Standing {
    /// `from` is the share that must be lacking before anyone calls it short.
    pub fn of(one: &WaterUseView, month: u32, from: f64) -> Standing {
        if one.source.is_none() {
            return Standing::Dry;
        }
        let short = |m: usize| f64::from(one.short[m]) > f64::from(one.wanted[m]) * from;
        match (0..12).filter(|m| short(*m)).count() {
            0 => Standing::Enough,
            _ if short(month.clamp(1, 12) as usize - 1) => Standing::ShortNow,
            n => Standing::ShortAtTimes(n),
        }
    }

    pub fn words(self) -> String {
        match self {
            Standing::Enough => "enough".into(),
            Standing::ShortAtTimes(1) => "short 1 month".into(),
            Standing::ShortAtTimes(n) => format!("short {n} months"),
            Standing::ShortNow => "short now".into(),
            Standing::Dry => "none in reach".into(),
        }
    }

    pub fn tone(self) -> Tone {
        match self {
            Standing::Enough => Tone::Good,
            Standing::ShortAtTimes(_) => Tone::Plain,
            Standing::ShortNow | Standing::Dry => Tone::Warn,
        }
    }
}

pub fn standing(sim: &Sim, water: &WaterView, one: &WaterUseView) -> Standing {
    Standing::of(one, water.month, sim.rules.water.short_from)
}

/// Everyone who draws water, or would.
pub fn everyone(water: &WaterView) -> impl Iterator<Item = &WaterUseView> {
    water.towns.iter().chain(&water.works).chain(&water.tanks)
}

/// What one user's card says of its water. Nothing on bare land.
pub fn told(sim: &Sim, user: WaterUser, mut body: Words) -> Words {
    let water = sim.water();
    let Some(one) = everyone(&water).find(|one| one.user == user) else { return body };
    let stands = standing(sim, &water, one);
    let tone = if stands.tone() == Tone::Warn { Tone::Warn } else { Tone::Plain };
    body = body.then("\n\nWater", Tone::Heading);
    if let Some((level, size)) = one.tank {
        body = body.then(
            format!("\nIn its tank: {} of {} m³", count(level), count(size)),
            if level < 0.2 * size { Tone::Warn } else { Tone::Plain },
        );
    }
    body = body.then(format!("\n{}", one.words), tone);
    if one.source.is_some() {
        let m = water.month as usize - 1;
        let (wants, gets) = (f64::from(one.wanted[m]), f64::from(one.given[m]));
        let gets = if one.hoped { format!("could have {}", quantity(gets, "")) } else { format!("gets {}", quantity(gets, "")) };
        body = body.then(format!("\nThis month it wants {} m³ a day and {gets}.", quantity(wants, "")), Tone::Quiet);
    }
    body
}

fn kind(one: &WaterUseView) -> &'static str {
    match one.user {
        WaterUser::Town(_) => "town",
        WaterUser::Works(_) if one.hoped => "planned",
        WaterUser::Works(_) => "works",
        WaterUser::Tank(_) => "tank",
    }
}

/// "A river 1.2 km off, 14 m below", without the months it is short in.
fn source(one: &WaterUseView) -> Option<String> {
    let words = &one.source.as_ref()?.words;
    Some(words.split(';').next().unwrap_or(words).trim_end_matches('.').to_string())
}

fn pick(sim: &Sim, user: WaterUser) -> Option<Pick> {
    Some(Pick::Site(match user {
        WaterUser::Town(town) => sim.market(town),
        WaterUser::Works(site) => site,
        WaterUser::Tank(terminal) => sim.terminal_view(terminal)?.site,
    }))
}

pub(super) fn page(view: &View) -> Made {
    let sim = view.sim;
    let water = sim.water();
    let month = water.month.clamp(1, 12) as usize - 1;
    let all: Vec<&WaterUseView> = everyone(&water).collect();
    if all.is_empty() {
        let words = if sim.is_in_country() {
            "What water there is will be known once the country has been surveyed."
        } else {
            "Water is not counted on bare land, which has no rivers. In a country every town, works and engine must find some."
        };
        return (vec![Part::quiet(words)], None);
    }
    let short = all.iter().filter(|one| !one.hoped && standing(sim, &water, one).tone() == Tone::Warn).count();
    let cost: Money = water.tanks.iter().map(|one| one.a_month).sum();
    let mut summary = match short {
        0 => Words::toned("Everyone who draws water has enough this month.", Tone::Good),
        1 => Words::toned("One of those who draw water is short of it this month.", Tone::Warn),
        n => Words::toned(format!("{n} of those who draw water are short of it this month."), Tone::Warn),
    };
    if !water.tanks.is_empty() {
        let dry = if cost > Money::ZERO { format!(" The company's tanks cost {cost} a month to fill.") } else { String::new() };
        summary = summary.then(dry, Tone::Plain);
    }
    let mut parts = vec![
        Part::Text(summary),
        note("A river serves whoever is upstream first; at one place people come first, then engines, then works."),
    ];
    match view.desk.water.and_then(|user| all.iter().find(|one| one.user == user)) {
        Some(one) => parts.extend(one_user(sim, one)),
        None => parts.push(note("Press a line to go there and see its year. The map's Water layer (M) draws a line from each to its water.")),
    }
    let mut list = List::new(
        vec![
            Column::words("Who", 20),
            Column::words("What", 8).tip("A business not yet built is planned: it draws nothing, and is told what it could have"),
            Column::rest("Draws on", 24),
            Column::words("Stands", 14),
            Column::figure("Wants", 7).tip("Cubic metres a day, this month"),
            Column::figure("Gets", 7).tip("Cubic metres a day, this month"),
            Column::figure("At worst", 9).tip("Share of what it wants that it gets in its driest month"),
            Column::figure("A month", 8).tip("What the company pays to pump it. Only its own tanks cost it anything"),
        ],
        (3, true),
    );
    for one in all {
        let stands = standing(sim, &water, one);
        // The worst first, and among those alike the thirstiest.
        let rank = match stands {
            Standing::Dry => 40.0,
            Standing::ShortNow => 20.0,
            Standing::ShortAtTimes(n) => n as f64,
            Standing::Enough => 0.0,
        };
        let (wants, gets) = (f64::from(one.wanted[month]), f64::from(one.given[month]));
        let worst = (0..12).map(|m| (one.given[m] / one.wanted[m].max(1e-6)).min(1.0)).fold(1.0, f32::min);
        let figure = |value: f64| -> (Key, Cell) { (number(value), cell(quantity(value, ""))) };
        list.row(
            vec![
                (word(&one.name), cell(one.name.clone())),
                (word(kind(one)), toned(kind(one), if one.hoped { Tone::Quiet } else { Tone::Plain })),
                source(one).map_or((Key::None, toned("nothing in reach", Tone::Warn)), |words| (word(&words), cell(words))),
                (number(rank), toned(stands.words(), stands.tone())),
                figure(wants),
                figure(gets),
                (number(f64::from(worst)), toned(share(f64::from(worst)), if worst < 0.5 { Tone::Warn } else { Tone::Plain })),
                (number(one.a_month.as_dollars()), cell(sum(one.a_month))),
            ],
            Some(Act::Report(Ask::Water(one.user, one.at.as_vec2().into()))),
            view.desk.water == Some(one.user),
        );
    }
    let (table, sorted) = list.done(view);
    parts.extend(table);
    (parts, sorted)
}

/// One user's year.
fn one_user(sim: &Sim, one: &WaterUseView) -> Vec<Part> {
    let from = sim.rules.water.short_from;
    let mut words = Words::new(one.words.clone());
    if let Some((level, size)) = one.tank {
        words = words.then(format!("\nIn its tank: {} of {} m³.", count(level), count(size)), Tone::Plain);
    }
    // People without mains go for it themselves.
    let piped = !matches!(one.user, WaterUser::Town(_)) || one.mains;
    if let Some(source) = one.source.as_ref().filter(|source| piped && source.distance >= 1.0) {
        let how = if source.by_gravity {
            "it runs there by itself".to_string()
        } else {
            format!("a pump of {} kW", quantity(source.power_kw.max(0.1), ""))
        };
        words = words.then(format!("\n{} of pipe, and {how}.", distance(source.distance)), Tone::Quiet);
    }
    let mut columns = vec![Column::rest("m³ a day", 9)];
    columns.extend(MONTHS.map(|month| Column::figure(month, 5)));
    let row = |name: &str, of: &[f32; 12], tone: &dyn Fn(usize) -> Tone| {
        let mut cells = vec![cell(name)];
        cells.extend((0..12).map(|m| toned(quantity(f64::from(of[m]), ""), tone(m))));
        Line::new(cells)
    };
    let short = |m: usize| f64::from(one.short[m]) > f64::from(one.wanted[m]) * from;
    let mut lines = vec![
        row("Wants", &one.wanted, &|_| Tone::Plain),
        row(if one.hoped { "Could have" } else { "Gets" }, &one.given, &|m| if short(m) { Tone::Warn } else { Tone::Good }),
    ];
    if let Some(source) = one.source.as_ref().filter(|s| s.spare.iter().all(|spare| *spare < 100_000.0)) {
        lines.push(row("Left over", &source.spare, &|_| Tone::Quiet));
    }
    let mut parts = vec![Part::Head(one.name.clone())];
    let card = pick(sim, one.user).map(|pick| Button::new("See its card", Act::GoTo(pick)));
    parts.push(Part::Row(words, card.into_iter().collect()));
    parts.push(Part::Table { columns, sorted: None, lines });
    parts.push(Part::Head("Everyone who draws water".into()));
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::DVec2;
    use logistically_sim::{SiteId, WaterSourceKind, WaterSourceView};

    fn user(short: &[usize]) -> WaterUseView {
        let lack = std::array::from_fn(|m| if short.contains(&(m + 1)) { 5.0 } else { 0.05 });
        let source = WaterSourceView {
            kind: WaterSourceKind::River,
            at: DVec2::ZERO,
            distance: 1200.0,
            lift: 14.0,
            by_gravity: false,
            power_kw: 0.2,
            a_month: Money::ZERO,
            spare: [0.0; 12],
            short: lack,
            words: "A river 1.2 km off, 14 m below; short in Aug.".into(),
        };
        WaterUseView {
            user: WaterUser::Works(SiteId(0)),
            name: "Mill".into(),
            at: DVec2::ZERO,
            source: Some(source),
            wanted: [10.0; 12],
            given: lack.map(|lack: f32| 10.0 - lack),
            short: lack,
            hoped: false,
            a_month: Money::ZERO,
            supports: None,
            mains: false,
            tank: None,
            words: String::new(),
        }
    }

    #[test]
    fn a_shortage_now_is_told_from_one_at_other_times() {
        let of = |short: &[usize], month| Standing::of(&user(short), month, 0.02);
        assert_eq!(of(&[], 8), Standing::Enough, "a twentieth part of a cubic metre is not a shortage");
        assert_eq!(of(&[8, 9], 8), Standing::ShortNow);
        assert_eq!(of(&[8, 9], 1), Standing::ShortAtTimes(2));
        assert_eq!(Standing::of(&WaterUseView { source: None, ..user(&[]) }, 1, 0.02), Standing::Dry);
        assert!(Standing::Dry > Standing::ShortNow && Standing::ShortNow > Standing::ShortAtTimes(3));
    }

    #[test]
    fn a_source_is_named_without_its_months() {
        assert_eq!(source(&user(&[8])).as_deref(), Some("A river 1.2 km off, 14 m below"));
    }
}
