//! What the company has from governments and landowners: its charters and their terms, the
//! rights it has over other people's land and is dealing for, what it was granted, and the
//! taxes it has paid.
use super::View;
use crate::{
    format::{count, day, distance, sum},
    sheet::{Tone, Words},
    table::{Column, Line, Part, cell, toned},
};
use logistically_core::Money;
use logistically_sim::{CharterView, GrantsView, LandState};

/// Rights listed, the newest first.
const RIGHTS: usize = 40;

pub fn page(view: &View) -> Vec<Part> {
    let sim = view.sim;
    let charters = sim.charters();
    if charters.is_empty() && sim.country().is_none() {
        return vec![Part::quiet("There are no governments or owners to deal with until the country is surveyed.")];
    }
    let mut parts = charter_parts(view, &charters);
    parts.extend(taxes(&charters));
    parts.extend(dealings(view));
    parts.extend(rights(view));
    parts.push(Part::Head("Land granted".into()));
    parts.push(granted(&sim.land_grants()));
    parts
}

fn charter_parts(view: &View, charters: &[CharterView]) -> Vec<Part> {
    let mut parts = vec![Part::Head("Charters".into())];
    if charters.is_empty() {
        parts.push(Part::quiet("The company has no charter. One is asked for on the Land part of a planned line."));
    }
    let calendar = view.sim.calendar();
    for c in charters {
        let (words, tone) = if c.held { (format!("granted {}", day(&calendar, c.due)), Tone::Good) } else { (c.words.clone(), Tone::Warn) };
        let track = if c.track > 0.0 { format!(", with {} of line open", distance(c.track)) } else { String::new() };
        parts.push(Part::Text(
            Words::toned(format!("{}  ", c.title), Tone::Heading).then(words, tone).then(track, Tone::Plain).then(format!("\n{}", c.terms.join(" ")), Tone::Quiet),
        ));
    }
    parts
}

fn taxes(charters: &[CharterView]) -> Vec<Part> {
    let mut years: Vec<i32> = charters.iter().flat_map(|c| &c.taxes).map(|t| t.0).collect();
    years.sort_unstable();
    years.dedup();
    let mut parts = vec![Part::Head("Taxes".into())];
    if years.is_empty() {
        parts.push(Part::quiet("None has been charged yet. Each province charges at the new year, for the year gone."));
        return parts;
    }
    // The last few years, and all there ever was.
    let shown = &years[years.len().saturating_sub(5)..];
    let mut columns = vec![Column::rest("Province", 24)];
    columns.extend(shown.iter().map(|year| Column::figure(year.to_string(), 9)));
    columns.push(Column::figure("In all", 10));
    let lines = charters
        .iter()
        .filter(|c| !c.taxes.is_empty())
        .map(|c| {
            let paid = |year: &i32| c.taxes.iter().filter(|t| t.0 == *year).map(|t| t.1).sum::<Money>();
            let mut cells = vec![cell(c.title.clone())];
            cells.extend(shown.iter().map(|year| cell(sum(paid(year)))));
            cells.push(cell(c.taxes.iter().map(|t| t.1).sum::<Money>().to_string()));
            Line::new(cells)
        })
        .collect();
    parts.push(Part::Table { columns, sorted: None, lines });
    parts
}

fn dealings(view: &View) -> Vec<Part> {
    let dealings = view.sim.dealings();
    if dealings.is_empty() {
        return Vec::new();
    }
    let lines: Vec<Line> = dealings
        .iter()
        .take(view.desk.lines)
        .map(|d| {
            let refused = d.state == LandState::Refused;
            Line::new(vec![
                cell(d.owner.clone()),
                toned(d.words.clone(), if refused { Tone::Warn } else { Tone::Plain }),
                cell(if refused { "-".into() } else { d.figure.to_string() }),
            ])
        })
        .collect();
    let columns = vec![Column::words("Owner", 26), Column::rest("How it stands", 40), Column::figure("Figure", 9)];
    let mut parts = vec![Part::Head("Being dealt for".into())];
    let shown = lines.len();
    parts.push(Part::Table { columns, sorted: None, lines });
    parts.extend(super::more(shown, dealings.len()));
    parts
}

fn rights(view: &View) -> Vec<Part> {
    let rights = view.sim.land_rights();
    let mut parts = vec![Part::Head("Rights over land".into())];
    if rights.is_empty() {
        parts.push(Part::quiet("None had yet. What the company stood on when the country was surveyed needs none."));
        return parts;
    }
    let calendar = view.sim.calendar();
    let paid: Money = rights.iter().map(|r| r.paid).sum();
    let rent: Money = rights.iter().filter_map(|r| r.rent).map(|r| r.0).sum();
    let rented = if rent > Money::ZERO { format!(", and {rent} a year in rent") } else { String::new() };
    parts.push(Part::Text(Words::new(format!("{} had, for {paid}{rented}.", crate::projects::plural(rights.len(), "right")))));
    let most = RIGHTS.max(view.desk.lines);
    let lines: Vec<Line> = rights
        .iter()
        .rev()
        .take(most)
        .map(|r| {
            Line::new(vec![
                cell(r.from.clone()),
                cell(r.holding.clone()),
                cell(r.words),
                cell(day(&calendar, r.since)),
                cell(sum(r.paid)),
                cell(r.rent.map_or("-".into(), |(yearly, _)| yearly.to_string())),
            ])
        })
        .collect();
    let columns = vec![
        Column::words("From", 24),
        Column::rest("Holding", 24),
        Column::words("What", 28),
        Column::figure("Since", 11),
        Column::figure("Paid", 9),
        Column::figure("Rent", 8).tip("Each year"),
    ];
    let shown = lines.len();
    parts.push(Part::Table { columns, sorted: None, lines });
    parts.extend(super::more(shown, rights.len()));
    parts
}

fn granted(g: &GrantsView) -> Part {
    if g.ever <= 0.0 {
        return Part::quiet("No province has granted the company any land.");
    }
    Part::Text(
        Words::new(format!("{} hectares granted, and {} sold to settlers for {}.", count(g.ever), count(g.sold), g.fetched)).then(
            format!("\n{} hectares still held in {}, worth about {} today.", count(g.hectares), crate::projects::plural(g.lots, "lot"), g.worth),
            Tone::Quiet,
        ),
    )
}
