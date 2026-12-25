//! The country at large in the simulation: the same for a seed every time, there only when
//! asked for, and answering for a line. Founded at the preview grain, which takes seconds;
//! the full grain is tried once, by hand:
//! `cargo test --release -p logistically_sim --test country -- --ignored`.
mod common;

use common::*;
use glam::DVec2;
use logistically_core::{Money, Span};
use logistically_land::{ProjectId, Terms};
use logistically_sim::*;
use std::collections::BTreeSet;
use std::sync::OnceLock;

/// The country the tests share.
fn country() -> &'static Country {
    static FOUNDED: OnceLock<Country> = OnceLock::new();
    FOUNDED.get_or_init(|| new_game().commission_overlay(Grain::Preview).found(&mut |_| {}))
}

/// A new game with its country surveyed.
fn surveyed() -> Simulation {
    let mut sim = new_game();
    sim.lay_country_over(Grain::Preview, &mut |_| {}).expect("nobody has surveyed it yet");
    sim
}

/// FNV-1a over everything a value says of itself.
fn digest(value: &impl std::fmt::Debug) -> u64 {
    format!("{value:?}").bytes().fold(0xcbf2_9ce4_8422_2325, |sum, b| (sum ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}

/// A line from home toward the nearest large town of the country.
fn line(home: DVec2, view: &CountryView, length: f64) -> Vec<DVec2> {
    let towns = view.settlements.iter().filter(|s| !s.own && s.rank >= SettlementRank::MarketTown);
    let town = towns.min_by(|a, b| a.at.distance(home).total_cmp(&b.at.distance(home))).unwrap();
    let way = (town.at - home).normalize();
    (0..=(length / 1_000.0) as usize).map(|k| home + way * 1_000.0 * k as f64).collect()
}

#[test]
fn a_country_can_be_founded_on_another_thread_and_the_game_can_hold_it() {
    fn shared<T: Send + Sync>() {}
    shared::<Simulation>();
    shared::<Country>();
    shared::<Commission>();
}

#[test]
fn without_a_country_there_are_no_answers_and_nothing_else_is_changed() {
    let sim = new_game();
    let line = [sim.land.home, sim.land.home + DVec2::new(9_000.0, 0.0)];
    assert!(sim.country().is_none() && !sim.country_is_due());
    assert!(sim.country_view().is_none());
    assert!(sim.land_along(&line, None).is_none());
    assert!(sim.hazards_along(&line).is_none() && sim.remedies_along(&line, 0).is_none());
    assert!(sim.lots_within(line[0], line[1]).is_none());
}

#[test]
fn the_same_seed_founds_the_same_country_and_a_game_goes_on_beside_it_as_before() {
    let mut told = Vec::new();
    let mut sim = new_game();
    // On another thread, as the game would.
    let commission = sim.commission_overlay(Grain::Preview);
    let (send, receive) = std::sync::mpsc::channel();
    let founded = std::thread::spawn(move || commission.found(&mut |stage| send.send(stage).unwrap())).join().unwrap();
    told.extend(receive);
    assert_eq!(told, FoundingStage::ALL);
    assert_eq!(founded.timings().len(), told.len());
    sim.adopt_country(founded).unwrap();
    assert_eq!(digest(&sim.country_view().unwrap()), digest(&country().view()));
    assert!(sim.lay_country_over(Grain::Preview, &mut |_| {}).is_err());

    // Questions change nothing, and the country leaves the rest of the game alone.
    let view = sim.country_view().unwrap();
    let points = line(sim.land.home, &view, 20_000.0);
    let before = sim.digest();
    sim.land_along(&points, None).unwrap();
    sim.hazards_along(&points).unwrap();
    assert_eq!(sim.digest(), before);
    let mut plain = new_game();
    for game in [&mut sim, &mut plain] {
        game.run_for(Span::days(10));
    }
    assert_eq!(sim.log(), plain.log());
    for (a, b) in sim.saved_parts().iter().zip(&plain.saved_parts()).filter(|(a, _)| a.name != "country") {
        assert_eq!(a, b);
    }
}

#[test]
fn the_view_holds_together() {
    let view = country().view();
    let on_map = |p: &DVec2| p.abs().max_element() <= view.half + 1.0;
    assert!(view.rivers.len() > 100 && view.coasts.iter().any(|c| c.closed || c.line.len() > 10));
    for river in &view.rivers {
        assert_eq!(river.points.len(), river.widths.len());
        assert!(river.points.len() > 1 && river.points.iter().all(on_map));
    }
    let names: BTreeSet<&str> = view.settlements.iter().map(|s| s.name.as_str()).collect();
    let ids: BTreeSet<TownId> = view.settlements.iter().map(|s| s.id).collect();
    assert_eq!((names.len(), ids.len()), (view.settlements.len(), view.settlements.len()));

    // The game's own towns are there under their own names and ids, with a road to each.
    let sim = new_game();
    for town in sim.towns() {
        let place = view.settlements.iter().find(|s| s.id == town.id).expect("the country knows of it");
        assert!(place.own && place.name == town.name && place.at == town.at);
        let ends = view.roads.iter().flat_map(|r| [r.line[0], r.line[r.line.len() - 1]]);
        let nearest = ends.map(|e| e.distance(town.at)).fold(f64::INFINITY, f64::min);
        assert!(nearest < 1.0, "the nearest road to {} ends {nearest:.0} m off", town.name);
    }
    assert_eq!(view.settlements.iter().filter(|s| s.own).count(), sim.towns().len());

    assert!((2..=24).contains(&view.provinces.len()));
    for p in &view.provinces {
        assert!(p.outline.len() > 2 && p.land > 0.0);
        assert_eq!(p.policies.is_empty(), p.standing == ProvinceStanding::Unorganised);
        assert_eq!(p.capital.is_some(), p.standing != ProvinceStanding::Unorganised);
    }
    assert!(view.borders.iter().all(|b| b.between[0] != b.between[1]));
    let land = country().settled_land(16_384.0);
    assert_eq!((land.side * land.side, land.taken.len()), (land.taken.len(), land.surveyed.len()));
    assert!(land.taken.iter().any(|t| *t > 0.3) && land.taken.contains(&0.0));
}

#[test]
fn a_line_is_told_whose_land_it_crosses_and_what_threatens_it() {
    let sim = surveyed();
    let view = sim.country_view().unwrap();
    let points = line(sim.land.home, &view, 40_000.0);
    let land = sim.land_along(&points, None).unwrap();
    assert!((land.length - 40_000.0).abs() < 1.0, "{}", land.length);
    let crossed: f64 = land.provinces.iter().map(|p| p.length).sum();
    assert!((crossed - land.length).abs() < 1.0);
    assert!(land.claims.iter().any(|c| c.public) && land.claims.iter().any(|c| !c.public));
    let mut least = Money::ZERO;
    for claim in &land.claims {
        assert!(!claim.owner.is_empty() && claim.came_by.ends_with('.') && claim.area > 0.0 && !claim.ours);
        least += claim.cheapest().map_or(Money::ZERO, |o| o.figure);
    }
    assert_eq!(least, land.cheapest);
    assert!(land.barred <= land.unwilling && land.awards <= land.cheapest);
    // The same owners again, and a wider strip wants more.
    assert_eq!(sim.land_along(&points, None).unwrap(), land);
    let wide = sim.land_along(&points, Some(100.0)).unwrap();
    let area = |l: &LineLandView| l.claims.iter().map(|c| c.area).sum::<f64>();
    assert!(area(&wide) > 2.0 * area(&land));

    // The lots of a near map are the ones the line meets there.
    let (low, high) = (points[20] - 3_000.0, points[20] + 3_000.0);
    let lots = sim.lots_within(low, high).unwrap();
    for claim in land.claims.iter().filter(|c| (18_500.0..21_500.0).contains(&c.from)) {
        let lot = lots.iter().find(|l| l.lot == claim.lot).expect("it is on the map");
        assert_eq!((&lot.owner, lot.public), (&claim.owner, claim.public));
    }
    assert!(sim.lots_within(DVec2::splat(-90_000.0), DVec2::splat(90_000.0)).is_none());

    let found = sim.hazards_along(&points).unwrap();
    assert!((found.length - 40_000.0).abs() < 1.0);
    assert!(found.hazards.iter().all(|h| h.a_year > 0.0 && h.to > h.from && !h.advice.is_empty()));
    // What the desk kept of other lines makes no difference.
    let mut moved = points.clone();
    moved[10] += DVec2::new(300.0, 300.0);
    sim.hazards_along(&moved).unwrap();
    assert_eq!(sim.hazards_along(&points).unwrap(), found);
    assert_eq!(country().hazards_along(&points), found);
    if !found.hazards.is_empty() {
        let remedies = sim.remedies_along(&points, 0).unwrap();
        assert!(remedies.iter().all(|r| r.removes > 0.0 && !r.words.is_empty()));
    }
    assert!(sim.remedies_along(&points, found.hazards.len()).unwrap().is_empty());
    // Lines that are hardly lines are no trouble.
    for short in [&points[..0], &points[..1]] {
        assert!(sim.land_along(short, None).unwrap().claims.is_empty());
        assert!(sim.hazards_along(short).unwrap().hazards.is_empty());
    }
}

/// Plans up to so many pieces of about 600 m toward a place, as one project.
fn plan_toward(sim: &mut Simulation, toward: DVec2, pieces: usize) -> ProjectId {
    let anchors = sim.land.anchors();
    let nearest = anchors.iter().min_by(|a, b| a.position.distance(toward).total_cmp(&b.position.distance(toward))).unwrap();
    let (mut from, mut at, mut project) = (nearest.anchor, nearest.position, None);
    for _ in 0..pieces {
        let way = (toward - at).normalize();
        let lifts = [0.0f32, 4.0, -4.0, 8.0, -8.0, 14.0, -14.0];
        let tries = [600.0, 400.0, 250.0].into_iter().flat_map(|d| lifts.map(|lift| (d, lift)));
        let Some(proposal) = tries
            .filter_map(|(d, lift)| sim.land.propose(from, at + way * d, lift))
            .find(|p| p.problems.is_empty())
        else {
            break;
        };
        let planned = sim.land.plan_proposal(project, &proposal).expect("a clean survey can be planned");
        project = Some(planned.project);
        let last = *planned.built.edges.last().unwrap();
        at = sim.land.track.edge(last).unwrap().segment.end();
        let Some(end) = planned.built.end else { break };
        from = end;
    }
    project.expect("a way on surveys")
}

#[test]
fn a_planned_project_is_answered_for_whole() {
    let mut sim = surveyed();
    let toward = line(sim.land.home, &sim.country_view().unwrap(), 20_000.0)[20];
    let project = plan_toward(&mut sim, toward, 6);
    let terms = Terms { alternatives: false, ..Terms::default() };
    let before = sim.digest();
    let answer = sim.appraise_project(project, &terms).unwrap();
    assert_eq!(Some(&answer.appraisal), sim.land.appraise(project, &sim.climate().usual(), &terms).as_ref());
    assert_eq!(answer.lines.len(), 1, "one piece on from another is one line");
    let whole = &answer.lines[0];
    let sections = sim.land.sections(project, 50.0);
    assert_eq!(whole.points.len(), sections.len() + 1);
    let track = sections.last().unwrap().ends;
    assert!(whole.starts == 0.0 && (whole.land.length - track).abs() < 0.01 * track);
    assert_eq!(sim.land_along(&whole.points, None).unwrap(), whole.land);
    assert_eq!(whole.remedies.len(), whole.hazards.hazards.len());
    let built: Vec<_> = whole.remedies.iter().flatten().filter(|r| r.builds.is_some()).collect();
    assert!(whole.remedies.iter().flatten().all(|r| r.price.is_none() || r.builds.is_some()));
    assert!(built.is_empty() || built.iter().any(|r| r.price.is_some_and(|p| p > Money::ZERO)), "{built:?}");
    // Asked again it says the same, and asking changes nothing.
    assert_eq!(sim.appraise_project(project, &terms).unwrap(), answer);
    assert_eq!(sim.digest(), before);

    // What the country says of each piece is taken by the land crate, and is about it.
    for id in sim.land.project(project).unwrap().pieces().to_vec() {
        let length = sim.land.track.edge(id).unwrap().segment.length;
        let told = sim.country_for(id).unwrap();
        for c in &told.crossings {
            assert!(c.at + 0.5 * c.width > 0.0 && c.at - 0.5 * c.width < length && c.flood_rise >= 0.0, "{c:?}");
        }
        assert!(told.wet.iter().all(|w| w.0 >= 0.0 && w.0 < w.1 && w.1 <= length + 1.0));
        sim.land.set_country(id, Some(told)).expect("a planned piece can be told of its water");
    }
    assert!(sim.appraise_project(project, &terms).is_some());

    // Without a country there is the appraisal alone.
    let mut bare = new_game();
    let project = plan_toward(&mut bare, toward, 1);
    let answer = bare.appraise_project(project, &terms).unwrap();
    assert!(answer.lines.is_empty());
    let piece = bare.land.project(project).unwrap().pieces()[0];
    assert!(bare.country_for(piece).is_none());
}

#[test]
fn a_loaded_game_founds_its_country_again_as_it_was() {
    let mut sim = surveyed();
    let home = sim.land.home;
    let taken = |sim: &Simulation| {
        let land = sim.country().unwrap().settled_land(8_192.0);
        land.taken.iter().map(|t| f64::from(*t)).sum::<f64>()
    };
    let first = taken(&sim);
    // A terminal draws settlers from the next year on.
    terminal_near(&mut sim, home);
    let mut file = Vec::new();
    sim.save(&mut file).unwrap();
    let mut again = Simulation::load(&mut &file[..]).unwrap();
    assert!(again.country_is_due() && again.country().is_none());
    assert_eq!(again.digest(), sim.digest());

    // The years turn while the loaded game's country is still being founded.
    let commission = again.commission_overlay(Grain::Full);
    assert_eq!(commission.grain(), Grain::Preview, "the country it was played in");
    for game in [&mut sim, &mut again] {
        game.run_for(Span::days(366));
        assert!(game.date().contains("1871"));
    }
    assert_eq!(again.digest(), sim.digest());
    again.adopt_country(commission.found(&mut |_| {})).unwrap();
    assert_eq!(again.country().unwrap().year(), 1871);
    assert_eq!(digest(&again.country_view()), digest(&sim.country_view()));
    let land = |s: &Simulation| s.country().unwrap().settled_land(8_192.0);
    assert_eq!(land(&again), land(&sim));
    let points = line(home, &sim.country_view().unwrap(), 20_000.0);
    assert_eq!(again.land_along(&points, None), sim.land_along(&points, None));
    assert_eq!(again.digest(), sim.digest());
    assert!(taken(&sim) > first);

    // Another game's country is not to be had.
    let other = Simulation::new(7, 1870).commission_overlay(Grain::Preview);
    assert_ne!(other.grain(), Grain::Full);
    assert!(new_game().adopt_country(other.found(&mut |_| {})).is_err());
}

/// The first half of a founding must be what the whole has.
fn same_groundwork(half: &CountryView, whole: &CountryView) {
    assert!(!half.whole && half.roads.is_empty() && half.crossings.is_empty());
    assert!(whole.whole && !whole.roads.is_empty());
    let whole = CountryView { whole: false, roads: Vec::new(), crossings: Vec::new(), ..whole.clone() };
    assert_eq!(digest(half), digest(&whole));
    assert_eq!(half, &whole);
}

#[test]
fn a_country_can_be_founded_in_two_halves() {
    fn sent<T: Send>() {}
    sent::<Groundwork>();
    let mut told = Vec::new();
    let half = Simulation::new(SEED, 1870).commission_overlay(Grain::Preview).groundwork(&mut |stage| told.push(stage));
    assert_eq!(told, FoundingStage::ALL[..4]);
    let view = half.view();
    // The game begins, some time goes by, and the rest is founded beside it.
    let mut sim = new_game();
    let rest = std::thread::spawn(move || half.finish(&mut |_| {}));
    sim.run_for(Span::days(3));
    let founded = rest.join().unwrap();
    assert_eq!(founded.timings().len(), FoundingStage::ALL.len());
    sim.adopt_country(founded).unwrap();
    same_groundwork(&view, &sim.country_view().unwrap());
    assert_eq!(digest(&sim.country_view()), digest(&Some(country().view())));
}

#[test]
#[ignore = "founds a country at the full grain and the first half of one: a minute, even in release"]
fn the_preview_of_a_seed_is_the_country_the_player_gets() {
    let whole = found_country(SEED, 1870, Grain::Full, &mut |_| {});
    same_groundwork(&preview_country(SEED, 1870), &whole.view());
}

#[test]
#[ignore = "founds two countries at the full grain: minutes, even in release"]
fn the_full_grain_founds_the_same_country_twice() {
    let found = || found_country(SEED, 1870, Grain::Full, &mut |_| {}).view();
    assert_eq!(digest(&found()), digest(&found()));
}
