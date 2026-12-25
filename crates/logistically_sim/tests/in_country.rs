//! A game in a country: it begins at one of the country's own towns, its towns are the
//! country's settlements, it is saved and comes back the same, and its first year can be
//! played. Founded at the preview grain; `cargo run --release -p logistically_sim --example
//! first_year` plays the year at the full one.
mod common;

use common::*;
use glam::DVec2;
use logistically_core::{Ground, Money, Span};
use logistically_sim::*;
use std::collections::BTreeSet;

fn groundwork(seed: u32) -> Groundwork {
    Commission::of(seed, 1870, Grain::Preview).groundwork(&mut |_| {})
}

fn game(seed: u32) -> Simulation {
    Simulation::in_country(groundwork(seed), &mut |_| {}).expect("there is somewhere to begin")
}

#[test]
fn a_bare_game_has_no_country_and_cannot_be_given_one() {
    let mut sim = new_game();
    assert!(!sim.is_in_country() && !sim.waits_for_country());
    let refused = sim.survey_country(&mut |_| {}).unwrap_err();
    assert!(refused.0.contains("begin a new game in a country"), "{refused}");
    assert!(sim.commission_country().is_err());
    let founded = found_country(SEED, 1870, Grain::Preview, &mut |_| {});
    assert!(sim.adopt_country(founded).unwrap_err().0.contains("other ground"));
    let home = sim.home();
    assert_eq!((home.town, home.at, home.province), (sim.home_town(), sim.land.home, None));
}

#[test]
fn a_game_in_a_country_begins_at_one_of_its_towns_and_comes_back_from_a_file() {
    let ground = groundwork(SEED);
    let chosen = ground.home().expect("there is somewhere to begin");
    assert_eq!(ground.home().as_ref(), Some(&chosen));
    let rules = Rules::default().country;
    assert!(chosen.from_middle <= rules.home_from_middle && chosen.relaxed == 0 && chosen.words.is_none());
    assert!((rules.home_people.0..=rules.home_people.1).contains(&chosen.people));
    assert!(chosen.at.distance(chosen.place) <= rules.home_site_reach && chosen.neighbours >= rules.home_neighbours);
    let mut sim = Simulation::in_country(ground, &mut |_| {}).unwrap();

    // Home is the town that was chosen, with its track, its charter and its land.
    let home = sim.home();
    assert_eq!((home.town, &home.name, home.at), (chosen.town, &chosen.name, chosen.at));
    assert_eq!(home.province.as_deref(), Some(chosen.province.as_str()));
    assert_eq!(home.at, sim.land.home);
    assert_eq!(sim.date(), new_game().date());
    assert_eq!(sim.cash(), new_game().cash());
    assert!((sim.open_track_km() - new_game().open_track_km()).abs() < 1e-9);
    assert!(sim.charters().iter().any(|c| c.title == chosen.province));
    let track = sim.land.track.edges().next().unwrap().1.segment;
    let land = sim.land_rights();
    assert!(!land.is_empty() && land.iter().all(|r| r.paid == Money::ZERO && r.right == LandRight::Sale));
    let under = sim.land_along(&[track.start, track.end()], None).unwrap();
    assert!(under.claims.iter().all(|c| land.iter().any(|r| r.lot == c.lot)));

    // Every town is one of the country's, by its number, name, place and people.
    let view = sim.country_view().unwrap();
    let own: BTreeSet<TownId> = view.settlements.iter().filter(|s| s.own).map(|s| s.id).collect();
    assert_eq!(own, sim.towns().iter().map(|t| t.id).collect());
    assert!(own.len() > 3 && own.len() < view.settlements.len() / 4);
    for town in sim.towns() {
        let place = view.settlements.iter().find(|s| s.id == town.id).unwrap();
        assert_eq!(place.name, town.name);
        assert!(place.at.distance(town.at) <= rules.town_site_reach.max(rules.home_site_reach));
        assert!((place.people - town.population).abs() <= 1.0, "{}: {} and {}", town.name, place.people, town.population);
    }
    let near = |s: &&SettlementView| s.at.distance(home.at) <= rules.simulated_from_home;
    assert!(view.settlements.iter().filter(near).filter(|s| !s.own).count() <= 1, "all but one hemmed in by water");

    // The businesses stand on dry ground, and each has a name of its own.
    let works: Vec<SiteView> = sim.sites().into_iter().filter(|s| s.business.is_some()).collect();
    assert!(works.len() >= 4, "{}", works.len());
    assert_eq!(works.iter().map(|w| &w.name).collect::<BTreeSet<_>>().len(), works.len());
    for w in &works {
        assert!(!sim.land.terrain.is_water(w.at.x, w.at.y) && w.at.distance(home.at) < 30_000.0);
        let mut shores = view.lakes.iter().flat_map(|l| &l.shores).flatten();
        assert!(shores.all(|p| p.distance(w.at) > 1.0));
    }

    // It is a game like any other: goods balance, and no time passes in a loaded one until
    // its country is back.
    run_days(&mut sim, 3);
    let mut file = Vec::new();
    sim.save(&mut file).unwrap();
    let mut again = Simulation::load(&mut &file[..]).unwrap();
    assert!(again.is_in_country() && again.waits_for_country() && again.country_is_due());
    again.run_for(Span::days(5));
    assert_eq!((again.date(), again.digest()), (sim.date(), sim.digest()));
    let commission = again.commission_country().unwrap();
    assert_eq!(commission.grain(), Grain::Preview);
    again.adopt_country(commission.found(&mut |_| {})).unwrap();
    assert!(!again.waits_for_country());
    assert_eq!(again.country_view(), sim.country_view());

    // Track planned toward a settlement far off makes a town of it, in both games alike.
    let far = view.settlements.iter().filter(|s| !s.own && s.rank >= SettlementRank::Village);
    let far = far.min_by(|a, b| a.at.distance(home.at).total_cmp(&b.at.distance(home.at))).unwrap().clone();
    let aided = |sim: &Simulation| sim.aid_offers().iter().any(|a| a.town == far.id);
    assert!(!aided(&sim) && far.at.distance(home.at) > rules.simulated_from_home - 1.0);
    for game in [&mut sim, &mut again] {
        plan_until_within(game, far.at, rules.simulated_from_track - 500.0);
        game.run_for(Span::days(40));
        let town = game.towns().into_iter().find(|t| t.id == far.id).expect("it is a town now");
        assert_eq!(town.name, far.name);
        assert!(aided(game));
        assert!(game.country_view().unwrap().settlements.iter().any(|s| s.id == far.id && s.own));
        assert_conserved(game);
    }
    assert_eq!(again.log(), sim.log());
    assert_eq!(again.digest(), sim.digest());
}

/// Plans track toward a place, however steep, until some of it is near enough.
fn plan_until_within(sim: &mut Simulation, place: DVec2, reach: f64) {
    sim.land.rules.max_grade = 0.2;
    let mut project = None;
    for _ in 0..200 {
        let anchors = sim.land.anchors();
        let a = anchors.iter().min_by(|a, b| a.position.distance(place).total_cmp(&b.position.distance(place))).unwrap();
        if a.position.distance(place) < reach {
            break;
        }
        let way = (place - a.position).normalize();
        let turns = [0.0f64, 0.3, -0.3, 0.6, -0.6];
        let tries = [900.0, 500.0, 300.0].into_iter().flat_map(|d| turns.map(|t| (d, t)));
        let mut lifted = tries.flat_map(|(d, t)| [0.0f32, 8.0, -8.0, 20.0, -20.0].map(|l| (d, t, l)));
        let next = lifted.find_map(|(d, t, l)| {
            let p = sim.land.propose(a.anchor, a.position + DVec2::from_angle(t).rotate(way) * d, l)?;
            p.problems.is_empty().then_some(p)
        });
        project = Some(sim.land.plan_proposal(project, &next.expect("a way on surveys")).unwrap().project);
    }
    sim.land.rules.max_grade = logistically_land::Rules::default().max_grade;
}

#[test]
fn the_first_year_of_a_company_in_a_country_can_be_played() {
    let mut sim = game(SEED);
    let mut said = Vec::new();
    let told = first_year::play(&mut sim, &mut |sim, words| said.push(format!("{}  {words}", sim.date())));
    let story = said.join("\n");
    eprintln!("{story}");
    assert!(told.project.is_some() && told.distance < 25_000.0, "{story}");
    assert!(told.open_after.is_some_and(|d| d > 20), "land and building take time: {story}");
    assert!(told.first_load_after.is_some() && told.carried > 0.0, "{story}");
    assert!(sim.cash() > Money::ZERO, "{}: {story}", sim.cash());
    assert!(sim.land_rights().len() > 1);
    assert_conserved(&sim);
}
