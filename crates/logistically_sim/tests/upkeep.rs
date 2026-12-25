//! Keeping what is built, and renewing what wears out.
mod common;

use common::*;
use glam::DVec2;
use logistically_core::{GameTime, Span};
use logistically_land::{EdgeId, EdgeState, Event, Keeping, LineWork, Segment, Side, Structure, StructureKind, Survey, WorkKind};
use logistically_sim::*;

fn years(n: f64) -> Span {
    Span((n * 365.25 * 86_400.0) as i64)
}

/// A company with money, and one 200 m piece of open track a kilometre from home with a
/// timber trestle on the middle 60 m, built so many years ago.
fn with_trestle(age: f64) -> (Simulation, EdgeId) {
    let mut land = Simulation::opening_land(SEED, 1870);
    land.company.funds = Money::dollars(2_000_000.0);
    let mut sim = Simulation::on(land, SEED);
    let edge = open_track(&mut sim);
    let mut trestle = Structure::new(StructureKind::Trestle, (70.0, 130.0), false);
    (trestle.height, trestle.mean_height) = (8.0, 6.0);
    trestle.built = Some(GameTime(sim.now().0 - years(age).0));
    sim.land.track.edge_mut(edge).unwrap().structures.push(trestle);
    sim.land.events.push(Event::Opened(edge));
    sim.take_up_track();
    (sim, edge)
}

fn open_track(sim: &mut Simulation) -> EdgeId {
    let a = sim.land.home + DVec2::new(0.0, 1_500.0);
    let b = a + DVec2::new(200.0, 0.0);
    let height = sim.land.terrain.height_at(a.x, a.y);
    let track = &mut sim.land.track;
    let from = track.add_node(a, height, 0.0);
    let segment = Segment::straight(a, b).with_heights(height, height);
    track.extend(from, Side::Forward, segment, Survey::default(), EdgeState::Open).unwrap().0
}

fn condition(sim: &Simulation, edge: EdgeId) -> logistically_rail::EdgeCondition {
    sim.line.railway.network().condition(sim.line.rail_edge(edge).unwrap())
}

fn said(sim: &Simulation, words: &str) -> usize {
    sim.log().iter().filter(|l| l.text.contains(words)).count()
}

#[test]
fn a_trestles_upkeep_is_charged_by_the_month_and_listed() {
    let spent = |sim: &mut Simulation| {
        let before = sim.cash();
        sim.run_for(Span::days(32));
        before - sim.cash()
    };
    let (mut with, edge) = with_trestle(1.0);
    let mut without = with_trestle(1.0).0;
    without.land.track.edge_mut(edge).unwrap().structures.clear();
    let view = with.upkeep();
    let [trestle] = &view.structures[..] else { panic!("{view:?}") };
    assert_eq!((trestle.edge, trestle.wear, trestle.from), (edge, Wear::Sound, 70.0));
    assert!((trestle.age.unwrap() - 1.0).abs() < 0.01 && trestle.due.unwrap() > with.now());
    assert_eq!(view.a_year, trestle.a_year + view.earthworks);
    assert!(trestle.a_year > Money::ZERO);
    let more = spent(&mut with) - spent(&mut without);
    let month = trestle.a_year.as_dollars() / 12.0;
    assert!((more.as_dollars() - month).abs() < 0.02, "{more} and not {month}");
}

#[test]
fn a_trestle_falls_due_is_restricted_then_shut_and_renewing_it_costs_what_the_land_says() {
    let (mut sim, edge) = with_trestle(0.0);
    let life = sim.upkeep().structures[0].lasts.unwrap();
    let aged = |at: f64| with_trestle(at * life).0;

    // Some months ahead the company is told, and nothing else happens.
    sim = aged(1.0 - 0.3 / life);
    sim.run_for(Span::days(35));
    assert_eq!(said(&sim, "to be renewed from"), 1);
    assert_eq!(condition(&sim, edge).speed_limit, None);
    assert_eq!(sim.upkeep().structures[0].wear, Wear::DueSoon);

    // Due: trains go slowly over it. It is told once.
    sim.run_for(Span::days(150));
    assert_eq!(said(&sim, "now due for renewal"), 1);
    assert_eq!(condition(&sim, edge).speed_limit, Some(sim.rules.upkeep.worn_speed));
    assert!(!condition(&sim, edge).closed);
    assert!(sim.closures().iter().any(|c| c.limit.is_some() && matches!(c.cause, ClosureCause::WornOut(_))));

    // A quarter of its life later it is shut.
    let mut old = aged(1.0 + sim.rules.upkeep.spent_after);
    old.run_for(Span::days(33));
    assert!(condition(&old, edge).closed);
    assert_eq!(said(&old, "past use, and the line is shut"), 1);

    // Renewed: paid for, shut for the days it says, then as good as new.
    let trestle = old.upkeep().structures[0].clone();
    let offered = old.land.keeping().into_iter().find(|k| matches!(k.what, Keeping::Bridge(_))).unwrap().renewal;
    let cash = old.cash();
    assert_eq!(old.renew_structure(edge, trestle.what, trestle.from).unwrap(), offered);
    assert_eq!(cash - old.cash(), offered);
    assert!(old.renew_structure(edge, trestle.what, trestle.from).is_err(), "it is in hand");
    assert!((trestle.shut_days - 4.0).abs() < 1e-9, "a day and one for each 20 m: {}", trestle.shut_days);
    old.run_for(Span::days(3));
    assert!(condition(&old, edge).closed);
    old.run_for(Span(86_400 + 7_200));
    assert_eq!((condition(&old, edge).closed, condition(&old, edge).speed_limit), (false, None));
    let new = &old.upkeep().structures[0];
    assert_eq!((new.wear, new.renewing_until), (Wear::Sound, None));
    assert_eq!(said(&old, ": renewed, and"), 1);
}

#[test]
fn everything_can_be_renewed_as_it_falls_due_and_not_without_money() {
    let life = with_trestle(0.0).0.upkeep().structures[0].lasts.unwrap();
    let (mut sim, edge) = with_trestle(life - 0.05);
    sim.set_renew_as_due(true).unwrap();
    sim.run_for(Span::days(32));
    assert_eq!(said(&sim, "Renewing "), 1);
    assert_eq!(condition(&sim, edge).speed_limit, None);
    assert_eq!(said(&sim, "now due for renewal"), 0, "it was renewed at once");

    let (mut poor, edge) = with_trestle(life + 0.1);
    let all = poor.cash() - Money::dollars(100.0);
    poor.land.company.funds -= all;
    let trestle = poor.upkeep().structures[0].clone();
    poor.run_for(Span::HOUR);
    let refused = poor.renew_structure(edge, trestle.what, trestle.from).unwrap_err();
    assert!(refused.0.contains("the company has"), "{refused}");
}

#[test]
fn a_fence_slows_nobody_and_a_renewal_costs_no_days() {
    let (mut sim, edge) = with_trestle(0.0);
    let since = Some(GameTime(sim.now().0 - years(30.0).0));
    let fence = LineWork {
        kind: WorkKind::SnowFence, from: 0.0, to: 60.0, height: 0.0, width: 0.0, run: 0.0, asked: true, built: since, renewed: None,
    };
    sim.land.track.edge_mut(edge).unwrap().works.push(fence);
    sim.run_for(Span::days(32));
    assert_eq!(said(&sim, "no guard to the line"), 1);
    assert_eq!((condition(&sim, edge).closed, condition(&sim, edge).speed_limit), (false, None));
    sim.renew_structure(edge, Keeping::Work(WorkKind::SnowFence), 0.0).unwrap();
    let view = sim.upkeep();
    let fence = view.structures.iter().find(|s| s.name == "Snow fences").unwrap_or_else(|| panic!("{view:?}"));
    assert_eq!((fence.wear, fence.shut_days, fence.renewing_until), (Wear::Sound, 0.0, None));
}

#[test]
fn a_game_saved_with_a_renewal_in_hand_goes_on_the_same() {
    let life = with_trestle(0.0).0.upkeep().structures[0].lasts.unwrap();
    let (mut sim, edge) = with_trestle(life + 0.1);
    sim.run_for(Span::days(32));
    let trestle = sim.upkeep().structures[0].clone();
    sim.renew_structure(edge, trestle.what, trestle.from).unwrap();
    sim.run_for(Span::days(1));
    let mut file = Vec::new();
    sim.save(&mut file).unwrap();
    let mut loaded = Simulation::load(&mut file.as_slice()).unwrap();
    assert_eq!(loaded.digest(), sim.digest());
    assert!(condition(&loaded, edge).closed);
    for game in [&mut sim, &mut loaded] {
        game.run_for(Span::days(40));
        assert!(!condition(game, edge).closed);
    }
    assert_eq!(loaded.digest(), sim.digest());
}

#[test]
fn a_train_waits_while_the_line_is_shut_and_goes_on_when_it_is_open() {
    use logistically_rail::{Destination, Order, TrackPos};
    let mut sim = new_game();
    // A second piece on the end of the first.
    let (home, first) = sim.land.track.edges().next().map(|(id, e)| (id, e.clone())).unwrap();
    let (end, heading) = (first.segment.end(), first.segment.heading_at(first.segment.length));
    let height = first.segment.h1;
    let segment = Segment::straight(end, end + DVec2::from_angle(heading) * 300.0).with_heights(height, height);
    let track = &mut sim.land.track;
    let (edge, _) = track.extend(first.b, Side::Forward, segment, Survey::default(), EdgeState::Open).unwrap();
    sim.land.events.push(Event::Opened(edge));
    sim.take_up_track();
    let rail = |id| sim.line.rail_edge(id).unwrap();
    let (home, beyond) = (rail(home), rail(edge));
    let train = sim.line.works_train.unwrap();
    let to = |edge, offset| Order::GoTo(Destination::Track(TrackPos { edge, offset }));
    sim.line.order(train, vec![to(beyond, 280.0), to(home, 20.0)], true).unwrap();
    let moves = |sim: &mut Simulation| {
        let mut seen = 0;
        for _ in 0..120 {
            sim.run_for(Span::minutes(2));
            seen += usize::from(sim.line.railway.train_speed(train).is_some_and(|v| v > 0.5));
        }
        seen
    };
    assert!(moves(&mut sim) > 0, "it runs up and down");
    let mut trestle = Structure::new(StructureKind::Trestle, (100.0, 140.0), false);
    (trestle.height, trestle.mean_height, trestle.built) = (6.0, 5.0, Some(GameTime(-years(50.0).0)));
    sim.land.track.edge_mut(edge).unwrap().structures.push(trestle);
    sim.run_for(Span::days(32));
    assert!(condition(&sim, edge).closed);
    // It may have been caught beyond, and then comes home and stays.
    moves(&mut sim);
    assert_eq!(moves(&mut sim), 0, "it is held");
    assert_eq!(said(&sim, "while the line is shut"), 1);
    let trestle = sim.upkeep().structures[0].clone();
    sim.renew_structure(edge, trestle.what, trestle.from).unwrap();
    sim.run_for(Span::days(4));
    assert!(!condition(&sim, edge).closed);
    assert!(moves(&mut sim) > 0, "it goes on by itself");
}
