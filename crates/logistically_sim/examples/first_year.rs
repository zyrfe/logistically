//! The first year of a new game in a country, in words: the line to the nearest business,
//! whose land it needed and what that cost, when it opened, what it carried and earned, and
//! what struck. Prints it all; checks nothing.
//!
//! `cargo run --release -p logistically_sim --example first_year -- [seed] [preview] [alone]`
//!
//! With `alone` the company takes on no gangs beside its own.
#[path = "../tests/common/mod.rs"]
mod common;

use logistically_core::Money;
use logistically_sim::{Commission, Grain, Simulation};
use std::time::Instant;

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let seed = words.iter().find_map(|w| w.parse().ok()).unwrap_or(1870);
    let grain = if words.iter().any(|w| w == "preview") { Grain::Preview } else { Grain::Full };
    let begun = Instant::now();
    let ground = Commission::of(seed, 1870, grain).groundwork(&mut |_| {});
    let mut sim = Simulation::in_country(ground, &mut |_| {}).expect("there is somewhere to begin");
    println!("Seed {seed}, {grain:?}, founded in {:.0} s.", begun.elapsed().as_secs_f64());
    let gangs = if words.iter().any(|w| w == "alone") { 0 } else { 3 };
    let begun = Instant::now();
    let mut said: Vec<(i64, String)> = Vec::new();
    let first_day = sim.now();
    let told = common::first_year::play_with(&mut sim, gangs, &mut |sim, words| said.push((sim.now().0, format!("* {words}"))));
    println!("The year was played in {:.1} s. What the company did has a star; the rest is its log.\n", begun.elapsed().as_secs_f64());
    let dull = |t: &str| t.contains("offers the railway aid") || t.starts_with("Track opened") || t.contains("asking for a railway") || t.starts_with("Delivered");
    said.extend(sim.log().iter().filter(|l| !dull(&l.text)).map(|l| (l.time.0, l.text.clone())));
    said.sort_by_key(|l| l.0);
    for (time, text) in said {
        println!("  {}  {text}", sim.calendar().date(logistically_core::GameTime(time)));
    }
    println!("\nLand and governments");
    let paid: Money = sim.land_rights().iter().map(|r| r.paid).sum();
    println!("  {} rights held, for {paid}", sim.land_rights().len());
    for charter in sim.charters() {
        println!("  {}: {}", charter.title, charter.words);
        charter.terms.iter().for_each(|t| println!("    {t}"));
    }
    println!("\nCarried");
    for f in sim.traffic() {
        println!("  {:.0}{} of {} from {} to {}", f.ever.quantity, f.unit, f.name, f.from_name, f.to_name);
    }
    let year = sim.statement_since_start();
    if let Some(woods) = sim.woods_view() {
        println!("\nThe forest");
        for (who, cut) in woods.ever {
            println!("  {}: {:.0} hectares, {:.0} m³", who.name(), cut.hectares, cut.timber);
        }
    }
    println!("\nThe year's accounts: {} to {}", year.opening_cash, year.closing_cash);
    for (what, lines) in [("Earned", &year.earnings), ("Cost", &year.costs), ("Capital", &year.capital)] {
        lines.iter().for_each(|l| println!("  {what:8} {:30} {}", l.label, l.amount));
    }
    println!("  Trading profit {}", year.trading_profit);
    println!("\nWhat threatens the line, and what struck");
    for (_, h) in sim.hazard_record().stretches.into_iter().filter(|(_, h)| h.a_year > 0.05 || h.struck > 0) {
        println!("  {}, {}: {:.2} a year, struck {} times, shut {:.0} hours, {}", h.name, h.place, h.a_year, h.struck, h.hours, h.cost);
    }
    println!("Open after {:?} days, first load after {:?} of {:.0}, {:.0} carried.",
        told.open_after, told.first_load_after, (sim.now() - first_day).as_days(), told.carried);
}
