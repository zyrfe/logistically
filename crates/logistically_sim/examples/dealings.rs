//! Plays one line from survey to possession and says what happened, in words: founds a
//! country, plans a line from home, looks at whose land it needs, deals for all of it, has
//! taken by law what is refused, and builds until it is open and the new year's tax is paid.
//!
//! `cargo run --release -p logistically_sim --example dealings -- [seed] [kilometres] [full]`
use glam::DVec2;
use logistically_core::{Money, Span};
use logistically_sim::{Grain, LandState, ProjectLandView, Simulation};
use std::time::Instant;

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let numbers: Vec<f64> = words.iter().filter_map(|w| w.parse().ok()).collect();
    let seed = numbers.first().map_or(1880, |n| *n as u32);
    let length = numbers.get(1).map_or(3.0, |n| *n) * 1_000.0;
    let grain = if words.iter().any(|w| w == "full") { Grain::Full } else { Grain::Preview };

    let mut land = Simulation::opening_land(seed, 1870);
    land.company.funds = Money::dollars(1_000_000.0);
    let mut sim = Simulation::on(land, seed);
    sim.lay_country_over(grain, &mut |_| {}).expect("nobody has surveyed it yet");
    for charter in sim.charters() {
        println!("{}: {}", charter.title, charter.words);
        charter.terms.iter().for_each(|t| println!("  {t}"));
    }

    // Toward whichever quarter has the most owners who must be asked.
    let home = sim.land.home;
    let line = |way: DVec2| [home + way * 1_000.0, home + way * (1_000.0 + length)];
    let owners = |way: &DVec2| sim.land_along(&line(*way), None).map_or(0, |l| l.claims.iter().filter(|c| !c.public).count());
    let way = (0..8).map(|k| DVec2::from_angle(f64::from(k) * 0.785)).max_by_key(owners).expect("eight ways to go");
    let start = sim.land.anchors().into_iter().max_by(|a, b| a.position.dot(way).total_cmp(&b.position.dot(way))).expect("a free end");
    let (mut from, mut at, mut project) = (start.anchor, start.position, None);
    while start.position.distance(at) < length {
        let tries = [800.0, 500.0, 300.0].into_iter().flat_map(|d| [0.0f32, 5.0, -5.0, 12.0, -12.0].map(|l| (d, l)));
        let turns = tries.flat_map(|(d, l)| [0.0, 0.3, -0.3].map(|t| (DVec2::from_angle(t).rotate(way) * d, l)));
        let clean = turns
            .filter_map(|(step, lift)| Some((step.length(), sim.land.propose(from, at + step, lift)?)))
            .filter(|(_, p)| p.problems.is_empty())
            .min_by(|a, b| (a.1.crew_days / a.0).total_cmp(&(b.1.crew_days / b.0)))
            .map(|c| c.1);
        let Some(planned) = clean.and_then(|p| sim.land.plan_proposal(project, &p)) else { break };
        project = Some(planned.project);
        from = planned.built.end.expect("it ends free");
        at = sim.land.track.node(from.node).expect("just made").position;
    }
    let project = project.expect("some of it could be surveyed");
    sim.land.rename_project(project, "The new line");
    let pieces = sim.land.project(project).expect("just planned").pieces().to_vec();

    let begun = Instant::now();
    let view = sim.project_land(project).expect("there is a country");
    println!("\n{}: {:.1} km planned, its land looked up in {:.1} ms.", sim.date(), start.position.distance(at) / 1e3, begun.elapsed().as_secs_f64() * 1e3);
    tell(&view);
    for charter in view.charters.iter().filter(|c| !c.asked) {
        sim.ask_for_charter(charter.province).expect("it can be asked for");
    }
    // The order is given the same day: the gangs go as far as they may.
    for _ in 0..4 {
        sim.land.hire_gang(40).expect("there is money to take on a gang");
    }
    let gangs: Vec<_> = sim.land.gangs().iter().map(|g| g.id).collect();
    sim.land.assign_gangs(project, &gangs);
    assert!(sim.start_project(project), "there is a gang to do it");
    let dealt = sim.deal_for_project(project).expect("there is land to deal for");
    for (lot, _, lawful) in &dealt.refused {
        if *lawful {
            let _ = sim.take_by_law(&pieces, *lot);
        }
    }
    println!();
    let mut seen = 0;
    let mut told = |sim: &Simulation| {
        for line in sim.log_since(seen).iter().filter(|l| !l.text.contains("asking for a railway") && !l.text.starts_with("End of")) {
            println!("{}  {}", sim.calendar().date(line.time), line.text);
        }
        seen = sim.log().len();
    };
    let (mut slowest, mut days) = (0.0f64, 0);
    while pieces.iter().any(|p| !sim.land.track.edge(*p).expect("planned").is_open()) && days < 1_500 {
        let begun = Instant::now();
        sim.run_for(Span::DAY);
        slowest = slowest.max(begun.elapsed().as_secs_f64());
        days += 1;
        // Tip what the cuttings make beyond what the banks take, off the line.
        for heap in 0..50 {
            if sim.land.company.spoil <= sim.land.rules.spoil_limit / 2.0 {
                break;
            }
            let aside = DVec2::new(900.0 + 40.0 * f64::from(heap % 5), 40.0 * f64::from(heap / 5));
            sim.land.tip_spoil(sim.land.home + aside);
        }
        told(&sim);
        if days % 30 == 0 {
            let waiting = pieces.iter().find_map(|p| sim.awaited(*p)).unwrap_or_else(|| "nobody is waited for".into());
            let open: f64 = pieces.iter().filter_map(|p| sim.land.track.edge(*p)).filter(|e| e.is_open()).map(|e| e.segment.length).sum();
            let states: Vec<String> = sim.land.jobs.iter().filter(|j| j.is_ordered()).map(|j| format!("{:?}", j.status)).collect();
            println!("    {}: {:.1} km open; {waiting}. {}", sim.date(), open.max(0.0) / 1e3, states.join(" "));
        }
    }
    println!("\n{}: open, {days} days after it was ordered; the slowest day took {:.0} ms to work out.", sim.date(), slowest * 1e3);
    tell(&sim.project_land(project).expect("there is a country"));
    let year = sim.calendar().date(sim.now()).year;
    while sim.calendar().date(sim.now()).year == year {
        sim.run_for(Span::DAY);
    }
    sim.run_for(Span::days(32));
    told(&sim);
    println!("\nGranted land: {:?}", sim.land_grants());
    println!("Paid for rights: {}", sim.land_rights().iter().map(|r| r.paid).sum::<Money>());
}

fn tell(view: &ProjectLandView) {
    for lot in &view.lots {
        let deal = lot.deal.map_or(String::new(), |(_, _, figure)| format!(" ({figure})"));
        println!("  {:5.2} km  {:36} {}{deal}", lot.from / 1e3, lot.holding, lot.words);
    }
    let left = view.lots.iter().filter(|l| !matches!(l.state, LandState::Held(_) | LandState::Public)).count();
    println!(
        "  {} may be entered, {left} not; gangs must stop at {}.",
        view.held,
        view.stops_at.map_or("nothing".into(), |s| format!("{:.2} km", s / 1e3))
    );
}
