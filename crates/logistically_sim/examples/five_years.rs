//! Five scripted years, played headless. The sensible plan takes the aid a town offers,
//! builds out to a logging camp and on to that town in time, backs the sawmill beside
//! home, runs a passenger and mail train, and sells the lots the town deeds it. The
//! foolish plan (`--foolish`) takes no aid and builds a long line to a distant camp on
//! borrowed money. Prints what happened, as the player would read it, and the
//! company's statement for each year.
//!
//! `cargo run --release -p logistically_sim --example five_years [-- --foolish]`
#[path = "../tests/common/mod.rs"]
mod common;

use common::plans::{foolish_opening, run_sensibly_to, sensible_opening};
use logistically_sim::{AidState, SiteRole, Simulation, StatementView};

/// After this many deliveries, single deliveries are left out of the printout; the
/// month's ends still show how trade is going.
const DELIVERIES_SHOWN: usize = 4;

struct Printer {
    shown: usize,
    delivered: usize,
}

impl Printer {
    fn print(&mut self, sim: &Simulation) {
        for line in sim.log_since(self.shown) {
            let delivery = line.text.starts_with("Delivered");
            if delivery {
                self.delivered += 1;
            }
            let skip = delivery && self.delivered > DELIVERIES_SHOWN;
            let noise = line.text.contains("is asking for a railway") || line.text.starts_with("Sold lot");
            if !skip && !noise {
                println!("{:>11}  {}", sim.calendar().date(line.time).to_string(), line.text);
            }
        }
        self.shown = sim.log().len();
    }
}

fn statement(s: &StatementView) {
    println!("  {}: opening cash {}, closing cash {}", s.period, s.opening_cash, s.closing_cash);
    for l in &s.earnings {
        println!("    {:<36} {:>12}", l.label, l.amount.to_string());
    }
    for l in &s.costs {
        println!("    {:<36} {:>12}", l.label, l.amount.to_string());
    }
    println!("    {:<36} {:>12}", "Trading profit", s.trading_profit.to_string());
    for l in &s.capital {
        println!("    {:<36} {:>12}", l.label, l.amount.to_string());
    }
    println!("    {:<36} {:>12}", "Change in cash", s.net_change.to_string());
}

fn main() {
    let foolish = std::env::args().any(|a| a == "--foolish");
    let mut sim = Simulation::new(1870, 1870);
    println!("A new railway, {}. Paid-in capital {}.", sim.date(), sim.cash());
    let home = sim.towns().into_iter().find(|t| t.id == sim.home_town()).expect("there is a home town");
    println!("Home is {}, {} people.", home.name, home.population.round());
    println!("Prospects:");
    for site in sim.sites().into_iter().filter(|s| s.role == SiteRole::Works) {
        let away = site.at.distance(sim.land.home) / 1000.0;
        println!("  {} ({}), {away:.1} km from home", site.name, site.what);
        for need in &site.needs {
            let way = if need.inbound { "in from" } else { "out to" };
            let offer = need.offer.map(|o| format!(", would pay {} a unit", o.with_cents())).unwrap_or_default();
            println!("    {:.0} a month of {} {way} {}{offer}", need.per_month, need.name.to_lowercase(), need.other_end_name);
        }
    }
    println!("Offers of aid:");
    for a in sim.aid_offers() {
        println!(
            "  {} ({:.1} km): {} gift, {} for bonds, {} lots worth about {}; line by {}",
            a.giver, a.distance_km, a.gift, a.bonds, a.lots, a.lots_value, a.deadline
        );
    }
    println!();

    let mut printer = Printer { shown: sim.log().len(), delivered: 0 };
    if foolish {
        println!("The foolish plan: no aid, a long line to the furthest camp, on credit.");
        foolish_opening(&mut sim);
    } else {
        println!("The sensible plan.");
        sensible_opening(&mut sim);
    }
    printer.print(&sim);
    run_sensibly_to(&mut sim, 1875, |sim| printer.print(sim));
    printer.print(&sim);

    println!();
    println!("After five years, {}:", sim.date());
    println!("  standing: {:?}", sim.standing());
    let credit = sim.credit();
    println!(
        "  cash {}, property {}, debt {} ({} loans, {} bonds), could borrow {}",
        credit.cash,
        credit.property,
        credit.debt,
        credit.loans.len(),
        credit.bonds.len(),
        credit.can_borrow
    );
    let land = sim.company_land();
    println!(
        "  town land held: {} (saleable {}); lots sold for {}, bought for {}",
        land.value, land.saleable_value, land.sold, land.bought
    );
    for t in &land.towns {
        let listed = t.plots.iter().filter(|p| p.listed.is_some()).count();
        println!(
            "    {}: {} lots worth {} ({} saleable, {} listed); sold {}",
            t.name,
            t.plots.len(),
            t.value,
            t.saleable_value,
            listed,
            t.sold
        );
    }
    for a in sim.aid_offers().iter().filter(|a| a.state != AidState::Expired) {
        println!("  aid from {}: {:?}", a.giver, a.state);
    }
    for t in sim.towns().into_iter().filter(|t| t.station.is_some()) {
        println!("  {}: {} people", t.name, t.population.round());
    }
    println!();
    println!("Yearly statements:");
    for s in sim.yearly_statements() {
        statement(&s);
    }
    println!();
    let line = sim.line_account();
    println!("{}: built for {}", line.name, line.built_for);
    for l in &line.earns {
        println!("  earns {:<34} last year {:>10}  in all {:>10}", l.label, l.last_year.to_string(), l.total.to_string());
    }
    for l in &line.costs {
        println!("  costs {:<34} last year {:>10}  in all {:>10}", l.label, l.last_year.to_string(), l.total.to_string());
    }
    println!("  net, last year {}, in all {}", line.net_last_year, line.net_total);
    for t in sim.trains() {
        if let Some(a) = sim.train_account(t.id) {
            println!("{}: net last year {}, in all {}; {}", a.name, a.net_last_year, a.net_total, a.notes.join(" "));
        }
    }
}
