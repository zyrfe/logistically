//! Who in a country has water enough and who goes short, in which months: the towns that
//! are simulated from the first day, the businesses that want a railway, and a tank at the
//! home terminal. Prints it all; checks nothing.
//!
//! `cargo run --release -p logistically_sim --example water -- [seed] [preview]`; with no
//! seed, 1870, 7 and 42 at the preview grain.
use logistically_core::Span;
use logistically_sim::{Commission, Grain, Simulation, WaterNeed, WaterSourceKind, WaterUseView};
use std::time::Instant;

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

fn short_in(u: &WaterUseView) -> Vec<&'static str> {
    (0..12).filter(|m| u.short[*m] > 0.05 * u.wanted[*m]).map(|m| MONTHS[m]).collect()
}

fn drawn_from(users: &[WaterUseView]) -> String {
    let of = |kind| users.iter().filter(|u| u.source.as_ref().is_some_and(|s| s.kind == kind)).count();
    let none = users.iter().filter(|u| u.source.is_none()).count();
    let [rivers, lakes, wells] = [WaterSourceKind::River, WaterSourceKind::Lake, WaterSourceKind::Well].map(of);
    format!("{rivers} on rivers, {lakes} on lakes, {wells} on wells, {none} on nothing")
}

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let seed: Option<u32> = words.iter().find_map(|w| w.parse().ok());
    let preview = seed.is_none() || words.iter().any(|w| w == "preview");
    let grain = if preview { Grain::Preview } else { Grain::Full };
    for seed in seed.map_or(vec![1870, 7, 42], |s| vec![s]) {
        let ground = Commission::of(seed, 1870, grain).groundwork(&mut |_| {});
        let mut sim = Simulation::in_country(ground, &mut |_| {}).expect("there is somewhere to begin");
        let begun = Instant::now();
        let home = sim.land.home;
        let terminal = sim.build_terminal(home).expect("a terminal goes on the first track");
        println!("Seed {seed}, {grain:?}; home is {}.", sim.home().name);
        let view = sim.water();
        println!("  {} towns: {}; {} with mains", view.towns.len(), drawn_from(&view.towns), view.towns.iter().filter(|t| t.mains).count());
        for t in &view.towns {
            let town = sim.towns().into_iter().find(|x| x.name == t.name).expect("it is a town");
            let short = short_in(t);
            if !short.is_empty() {
                println!("    SHORT {} ({:.0} people) in {}: {}", t.name, town.population, short.join(" "), t.words);
            } else if t.supports.is_some_and(|n| n < town.population * 1.5) {
                println!("    near its limit: {} ({:.0} people): {}", t.name, town.population, t.words);
            }
        }
        println!("  {} businesses: {}", view.works.len(), drawn_from(&view.works));
        for w in &view.works {
            println!("    {}{}: wants {:.1} m3 a day. {}", if short_in(w).is_empty() { "" } else { "SHORT " }, w.name, w.wanted[0], w.words);
        }
        for t in &view.tanks {
            println!("  Tank at {}: wants {:.0} m3 a day. {}", t.name, t.wanted[0], t.words);
        }
        for s in sim.water_sources(home, WaterNeed::Tank) {
            println!("    could draw on: {} {} a month", s.words, s.a_month.with_cents());
        }
        // The rest of the country, which is not simulated: what its people would find.
        let places = sim.country_view().expect("it is founded").settlements;
        let (mut wells, mut dry) = (0, Vec::new());
        let mut no_tank = 0;
        for p in places.iter().filter(|p| !p.own) {
            let best = sim.water_sources(p.at, WaterNeed::Town { people: p.people, mains: false }).into_iter().next();
            wells += usize::from(best.as_ref().is_some_and(|b| b.kind == WaterSourceKind::Well));
            let want = (p.people * 0.025) as f32;
            if best.as_ref().is_none_or(|b| b.short.iter().any(|s| *s > want * 0.05)) {
                dry.push(format!("{} ({:.0} people): {}", p.name, p.people, best.map_or("nothing".into(), |b| b.words)));
            }
            let busy = sim.water_sources(p.at, WaterNeed::Daily(60.0));
            no_tank += usize::from(busy.first().is_none_or(|b| b.short.iter().any(|s| *s > 3.0)));
        }
        println!("  {} settlements of the country with those: {wells} best served by wells, {} short", places.len(), dry.len());
        dry.iter().take(8).for_each(|d| println!("    {d}"));
        println!("    {no_tank} have not 60 m3 a day within 2 km in every month, for four or five trains or a large works");
        let cash = sim.cash();
        sim.run_for(Span::days(365));
        let account = sim.site_account(sim.terminal_view(terminal).expect("just built").site);
        println!("  A year on, with nothing done: {} from {cash}", sim.cash());
        for line in account.into_iter().flat_map(|a| a.costs) {
            println!("    the terminal cost: {} {}", line.label, line.total.with_cents());
        }
        for line in sim.log().iter().filter(|l| [" water ", "water:", "water mains", "The tank"].iter().any(|w| l.text.contains(w))) {
            println!("    {}  {}", sim.calendar().date(line.time), line.text);
        }
        let after = sim.water();
        let short = after.towns.iter().filter(|t| !short_in(t).is_empty()).count();
        println!("  {short} of {} towns short after a year, {} with mains", after.towns.len(), after.towns.iter().filter(|t| t.mains).count());
        println!("  ({:.1} s)", begun.elapsed().as_secs_f64());
    }
}
