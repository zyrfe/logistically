//! Founds the country of a seed, says how long each stage took and what is there, asks what
//! a 30 km line from home toward the nearest town of the country would meet, and draws the
//! whole country.
//!
//! `cargo run --release -p logistically_sim --example country -- DIRECTORY [seed] [preview]`
use glam::DVec2;
use logistically_core::Ground;
use logistically_land::Terms;
use logistically_sim::{
    CountryView, FoundingStage, Grain, LakeKind, ProvinceStanding, RoadClass, RoadCrossingKind, SettlementRank, Simulation, SettledLandView,
};
use std::time::Instant;

const PIXELS: usize = 1600;
const START_YEAR: i32 = 1870;
/// Metres of line asked about, and between its points.
const LINE: f64 = 30_000.0;
const POINTS: f64 = 1_000.0;

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let folder = words.first().expect("a directory for the picture");
    let seed = words.get(1).map_or(1870, |w| w.parse().expect("a seed"));
    let grain = if words.iter().any(|w| w == "preview") { Grain::Preview } else { Grain::Full };

    let start = Instant::now();
    let mut sim = Simulation::new(seed, START_YEAR);
    println!("A new game of seed {seed} in {:.2} s", start.elapsed().as_secs_f64());
    let start = Instant::now();
    let mut say = |stage: FoundingStage| eprintln!("{}...", stage.words());
    let half = sim.commission_country(grain).groundwork(&mut say);
    let shown = half.view();
    println!("Its rivers, settlements and provinces, ready to show, in {:.2} s", start.elapsed().as_secs_f64());
    sim.adopt_country(half.finish(&mut say)).expect("nobody has surveyed it yet");
    println!("The country at the grain {grain:?} in {:.2} s:", start.elapsed().as_secs_f64());
    let country = sim.country().expect("just surveyed");
    for (stage, seconds) in country.timings() {
        println!("  {:28} {seconds:7.2} s", stage.words());
    }
    let start = Instant::now();
    let view = country.view();
    assert!(shown.settlements == view.settlements && shown.provinces == view.provinces && shown.rivers == view.rivers);
    println!("  its view for a map in {:.0} ms", start.elapsed().as_secs_f64() * 1e3);
    let start = Instant::now();
    let land = country.settled_land(2_048.0);
    println!("  the settled land in {:.0} ms", start.elapsed().as_secs_f64() * 1e3);
    count(&view, &land);
    ask(&sim, &view);
    plan(&view, seed, &mut sim);
    draw(&sim, &view, &land, &format!("{folder}/country_{seed}_{}.ppm", format!("{grain:?}").to_lowercase()));
    let mut file = Vec::new();
    sim.save(&mut file).expect("it can be saved");
    let kept = sim.saved_parts().into_iter().find(|p| p.name == "country").expect("a part of the state");
    println!("\nA saved game is {:.1} MB, {:.1} of it the country's record", file.len() as f64 / 1e6, kept.bytes as f64 / 1e6);
    let mut again = Simulation::load(&mut &file[..]).expect("it can be loaded");
    let start = Instant::now();
    again.survey_country(grain, &mut |_| {}).expect("it is due");
    let same = again.country_view() == Some(view) && again.digest() == sim.digest();
    println!("Loaded and founded again in {:.2} s: {}", start.elapsed().as_secs_f64(), if same { "the same" } else { "NOT THE SAME" });
}

fn count(view: &CountryView, land: &SettledLandView) {
    println!(
        "\n{} rivers, {} of them seasonal, the greatest {:.0} m3/s",
        view.rivers.len(),
        view.rivers.iter().filter(|r| r.seasonal).count(),
        view.rivers.first().map_or(0.0, |r| r.flow)
    );
    for kind in [LakeKind::Fresh, LakeKind::Salt, LakeKind::Seasonal, LakeKind::Pan] {
        let of: Vec<_> = view.lakes.iter().filter(|l| l.kind == kind).collect();
        if let Some(first) = of.first() {
            println!("{} x {}, {:.0} km2", of.len(), first.what.to_lowercase(), of.iter().map(|l| l.area).sum::<f64>() * 1e-6);
        }
    }
    println!("{} pieces of coast", view.coasts.len());
    for rank in [SettlementRank::City, SettlementRank::MarketTown, SettlementRank::Village, SettlementRank::Hamlet] {
        let of = view.settlements.iter().filter(|s| s.rank == rank && !s.own);
        let largest = of.clone().next().map_or(String::new(), |s| format!(", the largest {} with {:.0} people", s.name, s.people));
        println!("{:4} {}{largest}", of.count(), rank.name().to_lowercase());
    }
    for own in view.settlements.iter().filter(|s| s.own) {
        let near = view.settlements.iter().filter(|s| !s.own).min_by(|a, b| a.at.distance(own.at).total_cmp(&b.at.distance(own.at)));
        let near = near.map_or(String::new(), |n| format!("{} ({:.0} people) {:.1} km off", n.name, n.people, n.at.distance(own.at) / 1e3));
        println!("the game's own {} ({:.0} people): nearest {near}", own.name, own.people);
    }
    for class in [RoadClass::WagonRoad, RoadClass::CartTrack, RoadClass::PackTrail] {
        let of = view.roads.iter().filter(|r| r.class == class);
        println!("{:7.0} km of {class:?}", of.map(|r| r.length).sum::<f64>() / 1e3);
    }
    for kind in [RoadCrossingKind::Ford, RoadCrossingKind::Ferry, RoadCrossingKind::Bridge] {
        let of = view.crossings.iter().filter(|c| c.kind == kind);
        let shut = of.clone().filter(|c| c.shut.contains(&true)).count();
        println!("{:4} x {kind:?}, {shut} shut for part of the year", of.count());
    }
    let cells = land.taken.len() as f64;
    println!(
        "{:.0}% of the map surveyed, {:.0}% taken up",
        100.0 * land.surveyed.iter().filter(|s| **s).count() as f64 / cells,
        100.0 * land.taken.iter().map(|t| f64::from(*t)).sum::<f64>() / cells
    );
    for p in &view.provinces {
        let capital = p.capital.as_ref().map_or(String::new(), |c| format!(", capital {}", c.0));
        println!("{}: {:.0} km2, {:.0} people{capital}. {}", p.title, p.land, p.people, p.land_system);
        for policy in &p.policies {
            println!("    {policy}");
        }
    }
}

fn ask(sim: &Simulation, view: &CountryView) {
    let home = sim.land.home;
    let town = view
        .settlements
        .iter()
        .filter(|s| !s.own)
        .min_by(|a, b| a.at.distance(home).total_cmp(&b.at.distance(home)))
        .expect("the country has towns");
    let way = (town.at - home).normalize();
    let line = |turn: f64| -> Vec<DVec2> {
        let way = DVec2::from_angle(turn).rotate(way);
        (0..=(LINE / POINTS) as usize).map(|k| home + way * POINTS * k as f64).collect()
    };
    let points = line(0.0);
    println!("\nA line of {:.0} km toward {}, {:.0} km from home:", LINE / 1e3, town.name, town.at.distance(home) / 1e3);

    let start = Instant::now();
    let land = sim.land_along(&points, None).expect("there is a country");
    println!("the land asked in {:.0} ms", start.elapsed().as_secs_f64() * 1e3);
    for p in &land.provinces {
        println!("  {:.1} km in {}. {} {} {}", p.length / 1e3, p.title, p.aid, p.tax, p.taking);
        println!("    for this line: {} and about {:.0} hectares", p.cash, p.hectares);
    }
    println!(
        "  {} owners; the cheapest way through {} ({} of it awards), {:.0} days; {} will not deal, {} cannot be passed; {:.1} km unsurveyed, {:.1} km water",
        land.claims.len(), land.cheapest, land.awards, land.days, land.unwilling, land.barred, land.unsurveyed / 1e3, land.water / 1e3
    );
    for c in land.claims.iter().take(14) {
        let mut offers: Vec<String> = c
            .offers
            .iter()
            .map(|o| format!("{} {}{} in {:.0} days", o.words.to_lowercase(), o.figure, if o.yearly { " a year" } else { "" }, o.days))
            .collect();
        offers.extend(c.award.iter().map(|o| format!("by award {} in {:.0} days", o.figure, o.days)));
        println!(
            "  km {:.1}: {}. {}. {}. {} {}; {:.2} ha wanted, {} parts left, {} severance. {}",
            c.from / 1e3, c.holding, c.owner, c.who, c.came_by, c.temper, c.area / 1e4, c.left.len(), c.severance, offers.join("; ")
        );
    }

    let start = Instant::now();
    let found = sim.hazards_along(&points).expect("there is a country");
    println!("the hazards asked in {:.0} ms", start.elapsed().as_secs_f64() * 1e3);
    let mut moved = points.clone();
    moved[15] += way.perp() * 200.0;
    for (what, line) in [("with a joint moved 200 m", &moved), ("turned by half a degree", &line(0.0087))] {
        let start = Instant::now();
        sim.land_along(line, None);
        let land = start.elapsed().as_secs_f64() * 1e3;
        let start = Instant::now();
        sim.hazards_along(line);
        println!("  {what}: the land {land:.0} ms, the hazards {:.0} ms", start.elapsed().as_secs_f64() * 1e3);
    }
    println!("  shut at most {:.0} hours in a usual year by {} hazards", found.shut_hours, found.hazards.len());
    let mut slowest = 0.0f64;
    let begun = Instant::now();
    for (i, h) in found.hazards.iter().enumerate() {
        let start = Instant::now();
        let remedies = sim.remedies_along(&points, i).expect("there is a country");
        slowest = slowest.max(start.elapsed().as_secs_f64() * 1e3);
        if i < 12 {
            println!("  km {:.1} to {:.1}: {}", h.from / 1e3, h.to / 1e3, h.advice);
            for r in remedies.iter().take(3) {
                println!("      - {}", r.words);
            }
        }
    }
    println!("  remedies for all of them in {:.0} ms, the slowest {slowest:.0} ms", begun.elapsed().as_secs_f64() * 1e3);
    let start = Instant::now();
    let lots = sim.lots_within(home - 5_000.0, home + 5_000.0).expect("small enough");
    println!("{} lots in the 10 km square round home in {:.0} ms", lots.len(), start.elapsed().as_secs_f64() * 1e3);
}

/// Plans up to 8 km toward the nearest town and asks the one question about all of it. What
/// was planned is taken away again.
fn plan(view: &CountryView, seed: u32, sim: &mut Simulation) {
    let home = sim.land.home;
    let near = |at: DVec2| move |a: &DVec2, b: &DVec2| a.distance(at).total_cmp(&b.distance(at));
    let town = view.settlements.iter().filter(|s| !s.own).map(|s| s.at).min_by(near(home)).expect("the country has towns");
    let start = sim.land.anchors().into_iter().min_by(|a, b| near(town)(&a.position, &b.position)).expect("a free end");
    let (mut from, mut at, mut project) = (start.anchor, start.position, None);
    while start.position.distance(at) < 8_000.0 {
        let tries = [800.0, 500.0, 300.0].into_iter().flat_map(|d| [0.0f32, 5.0, -5.0, 12.0, -12.0].map(|l| (d, l)));
        let way = (town - at).normalize();
        let turns = tries.flat_map(|(d, l)| [0.0, 0.3, -0.3].map(|t| (DVec2::from_angle(t).rotate(way) * d, l)));
        let clean = turns.filter_map(|(step, lift)| sim.land.propose(from, at + step, lift)).find(|p| p.problems.is_empty());
        let Some(planned) = clean.and_then(|p| sim.land.plan_proposal(project, &p)) else { break };
        project = Some(planned.project);
        let last = planned.built.edges.last().expect("a piece");
        at = sim.land.track.edge(*last).expect("just planned").segment.end();
        let Some(end) = planned.built.end else { break };
        from = end;
    }
    let Some(project) = project else {
        println!("\nNo line could be planned from home with seed {seed}");
        return;
    };
    let ms = |start: Instant| start.elapsed().as_secs_f64() * 1e3;
    let terms = Terms::default();
    let begun = Instant::now();
    sim.land.appraise(project, sim.climate(), &terms);
    let alone = ms(begun);
    let begun = Instant::now();
    let answer = sim.appraise_project(project, &terms).expect("it is planned");
    let first = ms(begun);
    let begun = Instant::now();
    sim.appraise_project(project, &terms);
    println!(
        "\nA project of {} pieces: the appraisal alone in {alone:.0} ms, all three in {first:.0} ms and again in {:.0} ms",
        sim.land.project(project).map_or(0, |p| p.pieces().len()),
        ms(begun)
    );
    println!("  to build {}, to keep {} a year", answer.appraisal.estimate.cost(), answer.appraisal.upkeep_a_year());
    for line in &answer.lines {
        println!(
            "  {:.1} km: {} owners, {} for the land; {} hazards, shut at most {:.0} hours a year",
            line.land.length / 1e3, line.land.claims.len(), line.land.cheapest, line.hazards.hazards.len(), line.hazards.shut_hours
        );
        for (h, remedies) in line.hazards.hazards.iter().zip(&line.remedies) {
            println!("  km {:.1} to {:.1}: {}", h.from / 1e3, h.to / 1e3, h.advice);
            for r in remedies {
                let price = r.price.map_or(if r.builds.is_some() { ", no price" } else { "" }.into(), |p| format!(", {p}"));
                println!("      - {}{price}", r.words);
            }
        }
    }
    let begun = Instant::now();
    let pieces = sim.land.project(project).expect("still planned").pieces().to_vec();
    let told: Vec<_> = pieces.iter().filter_map(|id| Some((*id, sim.country_for(*id)?))).collect();
    let water: usize = told.iter().map(|t| t.1.crossings.len()).sum();
    let wet: f64 = told.iter().flat_map(|t| &t.1.wet).map(|w| w.1 - w.0).sum::<f64>() + 0.0;
    println!("  told of {water} waters and {wet:.0} m of wet ground in {:.0} ms", ms(begun));
    for (id, country) in told {
        if let Err(why) = sim.land.set_country(id, Some(country)) {
            println!("    refused for a piece: {why:?}");
        }
    }
    let after = sim.land.appraise(project, sim.climate(), &terms).expect("still planned");
    println!("  with that the line would cost {} instead of {}", after.estimate.cost(), answer.appraisal.estimate.cost());
    println!("  taken away again: {}", sim.land.discard_project(project).is_ok());
}

struct Picture {
    pixels: Vec<[f64; 3]>,
    half: f64,
}

impl Picture {
    fn blot(&mut self, at: DVec2, radius: f64, colour: [f64; 3], share: f64) {
        let middle = (at / self.half + 1.0) * 0.5 * PIXELS as f64;
        let reach = radius.ceil() as i64;
        for (dx, dy) in (-reach..=reach).flat_map(|dy| (-reach..=reach).map(move |dx| (dx, dy))) {
            let (x, y) = (middle.x as i64 + dx, middle.y as i64 + dy);
            let on = |v: i64| (0..PIXELS as i64).contains(&v);
            if on(x) && on(y) && ((dx * dx + dy * dy) as f64).sqrt() <= radius {
                let p = &mut self.pixels[y as usize * PIXELS + x as usize];
                *p = std::array::from_fn(|i| p[i] + (colour[i] - p[i]) * share);
            }
        }
    }

    fn stroke(&mut self, line: &[DVec2], radius: f64, colour: [f64; 3]) {
        let pixel = 2.0 * self.half / PIXELS as f64;
        for leg in line.windows(2) {
            let steps = (leg[0].distance(leg[1]) / pixel).ceil().max(1.0) as usize;
            for k in 0..=steps {
                self.blot(leg[0].lerp(leg[1], k as f64 / steps as f64), radius, colour, 1.0);
            }
        }
    }
}

fn draw(sim: &Simulation, view: &CountryView, land: &SettledLandView, path: &str) {
    let ground = &sim.land.terrain;
    let place = |i: usize| (DVec2::new((i % PIXELS) as f64 + 0.5, (i / PIXELS) as f64 + 0.5) / PIXELS as f64 * 2.0 - 1.0) * view.half;
    let pixels = (0..PIXELS * PIXELS).map(|i| {
        let at = place(i);
        let h = f64::from(ground.height(at.x, at.y));
        if h < 0.0 {
            return [120.0, 160.0, 200.0];
        }
        let cell = ((at + land.half) / land.cell).floor();
        let cell = cell.y as usize * land.side + cell.x as usize;
        let light = (1.0 + (h - f64::from(ground.height(at.x - 700.0, at.y - 700.0))) / 350.0).clamp(0.7, 1.2);
        let high = (h / 2_000.0).clamp(0.0, 1.0);
        let wild = [214.0 - 40.0 * high, 212.0 - 50.0 * high, 190.0 - 40.0 * high];
        let farms = [226.0, 200.0, 110.0];
        let taken = f64::from(land.taken[cell]) * 0.9 + if land.surveyed[cell] { 0.08 } else { 0.0 };
        std::array::from_fn(|k| (wild[k] + (farms[k] - wild[k]) * taken) * light)
    });
    let mut picture = Picture { pixels: pixels.collect(), half: view.half };
    for coast in &view.coasts {
        picture.stroke(&coast.line, 0.5, [40.0, 70.0, 110.0]);
    }
    for lake in &view.lakes {
        let colour = if lake.kind == LakeKind::Fresh { [50.0, 100.0, 190.0] } else { [170.0, 90.0, 170.0] };
        for shore in &lake.shores {
            picture.stroke(shore, 0.8, colour);
        }
    }
    for river in view.rivers.iter().rev() {
        let colour = if river.seasonal { [150.0, 160.0, 210.0] } else { [60.0, 110.0, 200.0] };
        picture.stroke(&river.points, if river.flow > 100.0 { 1.2 } else { 0.5 }, colour);
    }
    for road in &view.roads {
        let (radius, colour) = match road.class {
            RoadClass::PackTrail => (0.4, [170.0, 140.0, 90.0]),
            RoadClass::CartTrack => (0.5, [130.0, 80.0, 30.0]),
            RoadClass::WagonRoad => (1.0, [150.0, 30.0, 20.0]),
        };
        picture.stroke(&road.line, radius, colour);
    }
    for border in &view.borders {
        picture.stroke(&border.line, 1.2, [120.0, 40.0, 140.0]);
    }
    for s in &view.settlements {
        let radius = match s.rank {
            _ if s.own => 3.0,
            SettlementRank::City => 6.0,
            SettlementRank::MarketTown => 4.0,
            SettlementRank::Village => 2.2,
            SettlementRank::Hamlet => 1.2,
        };
        picture.blot(s.at, radius, if s.own { [0.0, 150.0, 60.0] } else { [20.0, 20.0, 20.0] }, 1.0);
    }
    for p in view.provinces.iter().filter(|p| p.standing != ProvinceStanding::Unorganised) {
        if let Some((_, at)) = &p.capital {
            picture.blot(*at, 3.0, [250.0, 230.0, 60.0], 1.0);
        }
    }
    let mut bytes = format!("P6 {PIXELS} {PIXELS} 255\n").into_bytes();
    bytes.extend(picture.pixels.iter().flatten().map(|v| v.clamp(0.0, 255.0) as u8));
    std::fs::write(path, bytes).expect("the picture can be written");
    println!("\n{path}");
}
