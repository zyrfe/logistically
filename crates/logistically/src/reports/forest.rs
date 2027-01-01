//! What has been cut from the forest, by whom, and what still stands within reach of each
//! camp and town. Forest grows only in a country: bare land has scattered woods that
//! nobody keeps count of.
use super::{Key, List, Made, View, note, number, word};
use crate::{
    format::{count, distance},
    sheet::{Tone, Words},
    sim::Sim,
    table::{Column, Line, Part, cell, toned},
    ui::{Act, Pick},
};
use logistically_sim::{Feller, Felling, WoodsPlaceView, WoodsView};
use std::sync::{Arc, Mutex};

/// The years of the account that are shown, the latest first.
const YEARS: usize = 12;

/// The forest as it was last counted. Counting what stands round every town takes a good
/// part of a second, so it is done once a month of the game and not each time the page is
/// drawn. A new world is another generation, and is counted afresh.
static COUNTED: Mutex<Option<((u32, i32, u32), Arc<WoodsView>)>> = Mutex::new(None);

fn counted(sim: &Sim) -> Option<Arc<WoodsView>> {
    let date = sim.calendar().date(sim.now());
    let key = (sim.generation(), date.year, date.month);
    let mut kept = COUNTED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((_, view)) = kept.as_ref().filter(|(of, _)| *of == key) {
        return Some(view.clone());
    }
    let view = Arc::new(sim.woods_view()?);
    *kept = Some((key, view.clone()));
    Some(view)
}

fn hectares(cut: Felling) -> String {
    if cut.hectares > 0.0 && cut.hectares < 0.5 { "under 1".into() } else { count(cut.hectares) }
}

fn all_of(by: &[(Feller, Felling)]) -> Felling {
    by.iter().fold(Felling::default(), |sum, (_, cut)| Felling { hectares: sum.hectares + cut.hectares, timber: sum.timber + cut.timber })
}

/// What a place is to the forest.
fn kind(place: &WoodsPlaceView) -> &'static str {
    if place.town.is_some() { "town" } else { "logging camp" }
}

pub(super) fn page(view: &View) -> Made {
    let sim = view.sim;
    let Some(woods) = counted(sim) else {
        let words = if sim.is_in_country() {
            "What forest there is will be known once the country has been surveyed."
        } else {
            "Forest is not counted on bare land, which has only scattered woods. In a country it stands wherever nobody has cut it, and every hectare cut is entered here."
        };
        return (vec![Part::quiet(words)], None);
    };
    let ever = all_of(&woods.ever);
    let summary = if ever.hectares < 0.5 {
        Words::new("Nothing has been cut from the forest since the company began.")
    } else {
        Words::new(format!(
            "{} hectares of forest have been cut since the company began, and {} m³ of timber with them.",
            count(ever.hectares),
            count(ever.timber)
        ))
    };
    let mut parts = vec![
        Part::Text(summary),
        Part::Figures(woods.ever.iter().map(|(who, cut)| (who.name().to_string(), Words::new(format!("{} ha", hectares(*cut))))).collect()),
        note("What farms clear is entered when each year is out. Cut ground is stumps for some years, then saplings, and is forest again in a lifetime unless it is kept open."),
    ];
    if !woods.years.is_empty() {
        parts.push(Part::Head("Year by year".into()));
        let mut columns = vec![Column::rest("Hectares cut by", 8)];
        columns.extend(Feller::ALL.map(|who| Column::figure(who.name(), who.name().chars().count().max(7))));
        columns.push(Column::figure("In all", 8));
        columns.push(Column::figure("Timber", 10).tip("Cubic metres that stood on the ground cut"));
        let lines = woods
            .years
            .iter()
            .rev()
            .take(YEARS)
            .map(|year| {
                let sum = all_of(&year.by);
                let mut cells = vec![cell(year.year.to_string())];
                cells.extend(year.by.iter().map(|(_, cut)| if cut.hectares > 0.0 { cell(hectares(*cut)) } else { toned("-", Tone::Quiet) }));
                cells.push(cell(hectares(sum)));
                cells.push(cell(count(sum.timber)));
                Line::new(cells)
            })
            .collect();
        parts.push(Part::Table { columns, sorted: None, lines });
    }
    parts.push(Part::Head("Who cuts, and what stands in reach".into()));
    if woods.places.is_empty() {
        parts.push(Part::quiet("No town or logging camp is known yet."));
        return (parts, None);
    }
    parts.push(note("Press a line to go there. A logging camp is worked out when nothing stands within its reach."));
    let mut list = List::new(
        vec![
            Column::rest("Who", 20),
            Column::words("What", 12),
            Column::figure("Reach", 7).tip("How far from there wood is fetched"),
            Column::figure("Standing", 10).tip("Cubic metres of timber standing within reach, in round figures"),
            Column::figure("On", 8).tip("Hectares of forest it stands on"),
            Column::figure("This year", 9).tip("Hectares cut this year"),
            Column::figure("In all", 8).tip("Hectares cut since the company began"),
            Column::figure("Timber", 10).tip("Cubic metres cut since the company began"),
        ],
        (6, true),
    );
    for place in &woods.places {
        let bare = place.standing.timber < 1.0;
        let figure = |value: f64| -> (Key, crate::table::Cell) { (number(value), cell(count(value))) };
        list.row(
            vec![
                (word(&place.name), cell(place.name.clone())),
                (word(kind(place)), cell(kind(place))),
                (number(place.reach), cell(distance(place.reach))),
                (number(place.standing.timber), if bare { toned("none", Tone::Warn) } else { cell(count(place.standing.timber)) }),
                figure(place.standing.hectares),
                (number(place.cut_this_year.hectares), cell(hectares(place.cut_this_year))),
                (number(place.cut_ever.hectares), cell(hectares(place.cut_ever))),
                figure(place.cut_ever.timber),
            ],
            Some(Act::GoTo(Pick::Site(place.site))),
            false,
        );
    }
    let (table, sorted) = list.done(view);
    parts.extend(table);
    (parts, sorted)
}
