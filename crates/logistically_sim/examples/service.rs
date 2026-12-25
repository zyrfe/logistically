//! What more trains are worth. The sensible opening, and then a calendar year with the
//! town train and the camp train each run a different number of times a day: how many
//! people travelled, what the works made, what the railway earned, and what held each works
//! back. Then four more years of the same, to see what the owners of the works and the
//! people of the towns do about the service they get.
//!
//! `cargo run --release -p logistically_sim --example service`
#[path = "../tests/common/mod.rs"]
mod common;

use common::new_game;
use common::plans::{Sensible, run_sensibly_to, sensible_opening};
use logistically_core::{Money, Span, TimeOfDay, TrainId, Weekdays};
use logistically_economy::Category;
use logistically_sim::{Frequency, Limit, Simulation, SiteId, Timetable};

/// Books a train so many turns a day at the time that gets most out of the way of the
/// others: the proposal as it stands, or up to three hours later. If they still meet
/// somewhere it is booked all the same, and the number of conflicts returned.
fn book(sim: &mut Simulation, train: TrainId, a_day: u32) -> Result<usize, String> {
    let hours = sim.rules.running_hours();
    let plan = sim.propose_timetable(train, Frequency::Daily(a_day), Weekdays::EVERY_DAY, hours).map_err(|r| r.0)?;
    let mut best: Option<(usize, Timetable)> = None;
    for later in (0..180).step_by(10) {
        let mut table = plan.timetable.clone();
        for d in &mut table.departures {
            d.at = TimeOfDay::hm(d.at.hour(), d.at.minute() + later);
        }
        let Ok(conflicts) = sim.timetable_conflicts(train, &table) else { continue };
        if best.as_ref().is_none_or(|(n, _)| conflicts.len() < *n) {
            best = Some((conflicts.len(), table));
        }
    }
    let (conflicts, table) = best.ok_or("no time for it")?;
    sim.insist_on_timetable(train, table).map_err(|r| r.0)?;
    Ok(conflicts)
}

/// Works out what limited a works over the last twelve whole months: how much it ran, and
/// the three greatest causes of lost time.
fn year_of(sim: &Simulation, works: SiteId) -> (f64, f64, String) {
    let months = sim.works_record(works);
    let whole = &months[..months.len().saturating_sub(1)];
    let year = &whole[whole.len().saturating_sub(12)..];
    let n = year.len().max(1) as f64;
    let ran = year.iter().map(|m| m.ran).sum::<f64>() / n;
    let made = year.iter().map(|m| m.made).sum::<f64>();
    let mut lost: Vec<(String, Limit, f64)> = Vec::new();
    for l in year.iter().flat_map(|m| &m.lost) {
        match lost.iter_mut().find(|(w, ..)| *w == l.what) {
            Some((_, _, s)) => *s += l.share / n,
            None => lost.push((l.what.clone(), l.limit, l.share / n)),
        }
    }
    lost.sort_by(|a, b| b.2.total_cmp(&a.2));
    let words: Vec<String> = lost.iter().filter(|l| l.2 > 0.01).take(3).map(|l| format!("{} {:.0}%", l.0, l.2 * 100.0)).collect();
    (ran, made, if words.is_empty() { "nothing but its plant".into() } else { words.join(", ") })
}

fn went(sim: &Simulation, key: &str) -> f64 {
    let c = sim.commodity(key).unwrap();
    sim.cargo_accounts().into_iter().find(|a| a.commodity == c).map_or(0.0, |a| a.went)
}

/// The opening, booked, and settled down to the start of a year.
fn opened(town: u32, camp: u32) -> Result<(Simulation, Sensible, i32), String> {
    let mut sim = new_game();
    let plan = sensible_opening(&mut sim);
    // A few days' running, so that the times are known.
    sim.run_for(Span::days(15));
    book(&mut sim, plan.log_train, camp)?;
    let conflicts = book(&mut sim, plan.town_train, town)?;
    if conflicts > 0 {
        println!("(town {town}, camp {camp}: the trains get in each other's way at {conflicts} places in the timetable)");
    }
    let year = sim.calendar().date(sim.now()).year + 1;
    run_sensibly_to(&mut sim, year, |_| {});
    Ok((sim, plan, year))
}

fn heading() {
    println!(
        "{:>5} {:>5} | {:>7} {:>8} {:>8} | {:>8} {:>8} | {:>8} {:>8} | what held the camp back; what held the mill back",
        "town", "camp", "people", "fares", "freight", "logs", "lumber", "running", "profit"
    );
}

fn row(town: u32, camp: u32) {
    let (mut sim, plan, year) = match opened(town, camp) {
        Ok(opened) => opened,
        Err(why) => return println!("{town:>5} {camp:>5} | {why}"),
    };
    let people = went(&sim, "passengers");
    run_sensibly_to(&mut sim, year + 1, |_| {});
    let years = sim.yearly_statements();
    let y = years.iter().find(|y| y.period == year.to_string()).expect("the year is over");
    let dollars = |c, income| y.amount(c, income).as_dollars();
    let running = dollars(Category::Fuel, false) + dollars(Category::Maintenance, false);
    let (camp_ran, logs, camp_held) = year_of(&sim, plan.camp);
    let (mill_ran, lumber, mill_held) = year_of(&sim, plan.sawmill);
    println!(
        "{town:>5} {camp:>5} | {:>7.0} {:>8.0} {:>8.0} | {logs:>8.0} {lumber:>8.0} | {running:>8.0} {:>8.0} | camp {:.0}%: {camp_held}; mill {:.0}%: {mill_held}",
        went(&sim, "passengers") - people,
        dollars(Category::Fares, true),
        dollars(Category::Freight, true),
        y.trading_profit.as_dollars(),
        camp_ran * 100.0,
        mill_ran * 100.0,
    );
    for (name, site) in [("camp", plan.camp), ("mill", plan.sawmill)] {
        if let Some(p) = sim.plant_view(site) {
            println!("{:>13} {name}: plant {:.2}. {}", "", p.size, p.words);
        }
    }
}

fn longer(town: u32, camp: u32, years: i32) {
    let (mut sim, plan, year) = match opened(town, camp) {
        Ok(opened) => opened,
        Err(why) => return println!("{town} and {camp} a day: {why}"),
    };
    println!("\nTown train {town} a day, camp train {camp} a day:");
    let seen = sim.log().len();
    for y in year..year + years {
        run_sensibly_to(&mut sim, y + 1, |_| {});
        let size = |site| sim.plant_view(site).map_or(0.0, |p| p.size);
        let (_, logs, held) = year_of(&sim, plan.camp);
        let (_, lumber, mill_held) = year_of(&sim, plan.sawmill);
        let profit = sim.yearly_statements().iter().find(|s| s.period == y.to_string()).map_or(Money::ZERO, |s| s.trading_profit);
        let people: Vec<String> =
            sim.towns().into_iter().filter(|t| t.station.is_some()).map(|t| format!("{} {:.0}", t.name, t.population)).collect();
        println!(
            "  {y}: camp plant {:.2}, {logs:.0} logs ({held}); mill plant {:.2}, {lumber:.0} lumber ({mill_held}); profit {profit}; {}",
            size(plan.camp),
            size(plan.sawmill),
            people.join(", ")
        );
    }
    for site in [plan.camp, plan.sawmill] {
        println!("  {}: {}", sim.site_view(site).unwrap().name, sim.plant_view(site).map_or_else(|| "closed".into(), |p| p.words));
    }
    for l in sim.log_since(seen).iter().filter(|l| ["plant", "short time", "full time", "failed", "struggling"].iter().any(|w| l.text.contains(w))) {
        println!("    {} {}", sim.calendar().date(l.time), l.text);
    }
    if let Some(town) = sim.towns().iter().find(|t| t.id == plan.aided_town) {
        for m in sim.market_view(town.id) {
            println!("  {}: {}", town.name, m.words);
        }
        if let Some(p) = sim.pair_service(sim.home_town(), town.id) {
            println!("  {}", p.words);
        }
    }
}

fn main() {
    // `-- 2 1` runs one year of that many trains a day and no more.
    let asked: Vec<u32> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    if let [town, camp] = asked[..] {
        heading();
        return row(town, camp);
    }
    // `-- 2 1 4` runs four.
    if let [town, camp, years] = asked[..] {
        return longer(town, camp, years as i32);
    }
    println!("One year. Money in dollars; running is fuel, repairs and upkeep.\n");
    heading();
    for town in [1, 2, 4, 8] {
        row(town, 2);
    }
    println!();
    heading();
    for camp in [1, 2, 4] {
        row(2, camp);
    }
    println!("\nFour years.");
    for (town, camp) in [(1, 1), (2, 2), (4, 4)] {
        longer(town, camp, 4);
    }
}
