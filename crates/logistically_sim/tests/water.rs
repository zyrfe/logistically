//! Water in a country game: where it comes from, what towns, works and engines want of it,
//! and what happens to them when there is too little. Games in a country of the preview
//! grain; what is dry is made so by changing the rules, for home is never in a desert.
mod common;

use common::*;
use glam::DVec2;
use logistically_core::Span;
use logistically_sim::*;

fn game(seed: u32) -> Simulation {
    let ground = Commission::of(seed, 1870, Grain::Preview).groundwork(&mut |_| {});
    Simulation::in_country(ground, &mut |_| {}).expect("there is somewhere to begin")
}

fn said(sim: &Simulation, what: &str) -> bool {
    sim.log().iter().any(|l| l.text.contains(what))
}

fn home_water(sim: &Simulation) -> WaterUseView {
    let home = WaterUser::Town(sim.home_town());
    sim.water().towns.into_iter().find(|t| t.user == home).expect("home draws water")
}

fn home_people(sim: &Simulation) -> f64 {
    sim.towns.town(sim.home_town()).unwrap().population()
}

#[test]
fn a_bare_game_counts_no_water() {
    let mut sim = new_game();
    sim.rules.water.tender = 0.001;
    sim.rules.water.town_reach = 1.0;
    sim.build_terminal(sim.land.home).unwrap();
    sim.run_for(Span::days(40));
    let view = sim.water();
    assert!(view.towns.is_empty() && view.works.is_empty() && view.tanks.is_empty());
    assert!(sim.water_sources(sim.land.home, WaterNeed::Tank).is_empty());
    assert!(sim.towns().iter().all(|t| t.water.is_empty()));
    assert!(!said(&sim, " water"), "{:?}", sim.log());
}

#[test]
fn the_works_water_is_given_for_recipes_there_are() {
    let sim = new_game();
    let mut seen = std::collections::BTreeSet::new();
    for w in sim.rules.water.works {
        assert!(sim.industry.recipe_by_key(w.recipe).is_some(), "no recipe {}", w.recipe);
        assert!(seen.insert(w.recipe), "{} is given twice", w.recipe);
        assert!(w.litres > 0.0 && (0.0..1.0).contains(&w.returned), "{}", w.recipe);
    }
}

#[test]
fn every_town_and_business_near_home_has_its_source() {
    let mut sim = game(SEED);
    let view = sim.water();
    assert_eq!(view.towns.len(), sim.towns().len());
    assert_eq!(view.works.len(), sim.sites().iter().filter(|s| s.business.is_some()).count());
    assert!(view.tanks.is_empty());
    for t in &view.towns {
        let people = sim.towns().into_iter().find(|x| WaterUser::Town(x.id) == t.user).unwrap().population;
        let source = t.source.as_ref().unwrap_or_else(|| panic!("{} has no water", t.name));
        assert!(source.distance <= sim.rules.water.town_reach && !t.mains && !t.hoped);
        assert!((f64::from(t.wanted[0]) - people * 0.025).abs() < 0.01, "{}: {:?}", t.name, t.wanted);
        assert!(t.supports.unwrap() > people, "{}", t.words);
    }
    for w in &view.works {
        assert!(w.hoped && w.short.iter().all(|s| *s <= 0.0), "{}: {}", w.name, w.words);
    }
    // A sawmill feeds a boiler; a camp and a quarry need only what men and beasts drink.
    let wants = |what: &str| view.works.iter().find(|w| w.name.ends_with(what)).unwrap().wanted[0];
    assert!((wants("Sawmill") - 13.75).abs() < 0.1, "{}", wants("Sawmill"));
    assert!(wants("Timber Company") < 2.0 && wants("Quarry") <= 3.01);

    // A terminal has a tank, which costs its pump and pipe a month and nothing else.
    let terminal = sim.build_terminal(sim.land.home).unwrap();
    let tank = sim.water().tanks.remove(0);
    assert_eq!(tank.user, WaterUser::Tank(terminal));
    assert!(tank.tank.unwrap().0 > 0.0 && tank.a_month > Money::ZERO, "{}", tank.words);
    let best = sim.water_sources(sim.land.home, WaterNeed::Tank).remove(0);
    assert_eq!(best.kind, tank.source.unwrap().kind);
}

#[test]
fn a_seasonal_river_gives_a_tank_nothing_in_its_dry_months() {
    let mut sim = game(SEED);
    sim.rules.water.well_a_day = 0.0;
    let rivers = sim.country_view().unwrap().rivers;
    let places = rivers.iter().filter(|r| r.seasonal).map(|r| r.points[r.points.len() / 2]);
    let dry = places.filter_map(|at| sim.water_sources(at, WaterNeed::Tank).into_iter().next()).find(|s| {
        s.kind == WaterSourceKind::River && s.spare.contains(&0.0) && s.spare.iter().any(|q| *q > 10.0)
    });
    let dry = dry.expect("some seasonal river has no other water by it");
    for m in 0..12 {
        assert_eq!(dry.short[m] > 0.0, dry.spare[m] < sim.rules.water.tank_least as f32, "{dry:?}");
    }
    assert!(dry.words.starts_with("A river") && dry.words.contains("short in"), "{}", dry.words);
}

#[test]
fn a_town_takes_nobody_in_beyond_its_driest_month() {
    let (mut free, mut dry) = (game(SEED), game(SEED));
    // Everyone uses so much that the wells and rivers are all taken up.
    dry.rules.water.needs.town_carried = 4_000.0;
    for sim in [&mut free, &mut dry] {
        // Work for whoever comes, so that people want to.
        sim.rules.railway_wage *= 2.0;
        sim.rules.depot_staff += 400;
    }
    let before = home_people(&dry);
    for sim in [&mut free, &mut dry] {
        sim.run_for(Span::days(200));
    }
    assert!(said(&dry, "is short of water"), "{}", home_water(&dry).words);
    assert!(!said(&free, "is short of water"));
    assert!(home_water(&dry).supports.unwrap() < before, "{}", home_water(&dry).words);
    // Children are born all the same, and nobody dies of it.
    let grown = (home_people(&free) - before, home_people(&dry) - before);
    assert!(grown.0 > 100.0 && grown.1 < 0.03 * before && grown.1 > -0.05 * before, "{grown:?} of {before}");
    let news = dry.towns().into_iter().find(|t| t.id == dry.home_town()).unwrap().water;
    assert!(news.contains("short in every month"), "{news}");
}

#[test]
fn a_large_town_lays_mains_from_open_water_and_wants_more() {
    let mut sim = game(SEED);
    let carried = home_water(&sim);
    sim.rules.water.mains_people = 100.0;
    sim.rules.water.mains_days = (40, 41);
    sim.run_for(Span::days(35));
    assert!(said(&sim, "voted to lay water mains"));
    assert!(!home_water(&sim).mains);
    sim.run_for(Span::days(70));
    let piped = home_water(&sim);
    assert!(piped.mains && said(&sim, "has its water mains"), "{}", piped.words);
    assert!(piped.wanted[0] > 6.0 * carried.wanted[0]);
    assert!(piped.source.unwrap().kind != WaterSourceKind::Well && piped.short.iter().all(|s| *s <= 0.0));
}

#[test]
fn no_business_opens_where_there_is_no_water() {
    let mut sim = game(SEED);
    sim.rules.water.well_a_day = 0.0;
    sim.rules.water.works_reach = 1.0;
    sim.run_for(Span::days(65));
    let works: Vec<SiteView> = sim.sites().into_iter().filter(|s| s.business.is_some()).collect();
    assert!(!works.is_empty());
    for w in works {
        assert_eq!(w.state, "Prospect");
        assert!(w.why.iter().any(|y| y.contains("no water to be had")), "{}: {:?}", w.name, w.why);
    }
}

/// The first year with its train at work, then a drought made by the rules: the camp, the
/// train and a saved game.
#[test]
fn a_line_with_too_little_water_stands_and_goes_on_when_it_has_more() {
    let mut sim = game(SEED);
    let told = first_year::play(&mut sim, &mut |_, _| {});
    assert!(told.carried > 0.0);
    // Where there is plenty nobody hears of it, and the tanks have been drawn on.
    assert!(!said(&sim, "for want of water") && !said(&sim, "out of water"));
    let tanks = sim.water().tanks;
    assert!(tanks.len() >= 2 && tanks.iter().all(|t| t.short.iter().all(|s| *s <= 0.0)));
    let train = sim.trains().into_iter().find(|t| !t.stops.is_empty()).expect("a train is at work").id;
    let ran = |sim: &Simulation| sim.works_record(told.works).last().unwrap().clone();

    // Its wells give a tenth of what the camp could use.
    let kept = sim.rules.water.clone();
    sim.rules.water.hand_a_day = 1_000.0;
    sim.rules.water.well_a_day = 5.0;
    sim.rules.water.works_reach = 1.0;
    sim.run_for(Span::days(62));
    let month = ran(&sim);
    assert!(month.lost.iter().any(|l| l.limit == Limit::Water && l.share > 0.2), "{}", month.words);
    assert!(month.words.contains("short of water"), "{}", month.words);
    assert!(said(&sim, "is held back for want of water"));
    let why = sim.site_view(told.works).unwrap().why;
    assert!(why.iter().any(|w| w.starts_with("short of water: ")), "{why:?}");

    // A saved game goes on the same.
    let mut file = Vec::new();
    sim.save(&mut file).unwrap();
    let mut again = Simulation::load(&mut &file[..]).unwrap();
    assert!(again.water().towns.is_empty(), "nothing is known until the country is back");
    let commission = again.commission_country().unwrap();
    again.adopt_country(commission.found(&mut |_| {})).unwrap();
    again.rules = sim.rules.clone();
    assert_eq!(again.water(), sim.water());

    // A tender that cannot reach the next tank keeps the train where it is, and says so.
    for sim in [&mut sim, &mut again] {
        sim.rules.water = kept.clone();
        sim.rules.water.tender = 0.1;
        sim.run_for(Span::days(4));
    }
    assert_eq!(again.digest(), sim.digest());
    let status = sim.train_view(train).unwrap().status;
    assert!(status.starts_with("Waiting for water. Its tender takes it"), "{status}");
    assert!(said(&sim, "for want of water. Its tender takes it 1 km"), "{status}");
    // How far it is comes from the track, and is no less than the crow flies.
    let ends: Vec<DVec2> = sim.terminals().iter().map(|s| s.at).collect();
    let far = ends[0].distance(ends[1]) / 1000.0;
    let km: f64 = status.split(" and it has ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
    assert!(km >= far.floor() && km < 2.0 * far + 1.0, "{status}: {far} km apart");
    let carried = sim.train_account(train).unwrap();

    // Sent out regardless, it runs dry on the way, and its crew carry water to it.
    sim.rules.water.kept = -1.0;
    sim.run_for(Span::days(3));
    assert!(said(&sim, "has run out of water on the line"));
    sim.rules.water = kept;
    sim.run_for(Span::days(20));
    let status = sim.train_view(train).unwrap().status;
    assert!(!status.contains("ater"), "{status}");
    assert_ne!(sim.train_account(train).unwrap().earns, carried.earns, "it is at work again");
    assert_conserved(&sim);
}

#[test]
fn a_dry_tank_costs_a_train_its_water_but_not_its_way_home() {
    let mut sim = game(SEED);
    sim.rules.water.tank_reach = 1.0;
    sim.rules.water.well_a_day = 0.0;
    let at: DVec2 = sim.land.home;
    sim.build_terminal(at).unwrap();
    let tank = sim.water().tanks.remove(0);
    assert!(tank.source.is_none() && tank.tank == Some((0.0, sim.rules.water.tank)) && tank.a_month == Money::ZERO);
    assert_eq!(tank.words, "No water in reach.");
    assert!(said(&sim, "stands empty: there is no water within"));
    assert!(sim.water_sources(at, WaterNeed::Tank).is_empty());
    // Water found later fills it.
    sim.rules.water = Rules::default().water;
    sim.run_for(Span::days(40));
    assert!(sim.water().tanks[0].tank.unwrap().0 > 40.0);
}
