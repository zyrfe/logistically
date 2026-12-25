//! The line is built by gangs of men on shifts, in the weather of the place, and what
//! building asks of the rest of the game: money, ground kept clear, news and a forecast.
mod common;

use common::*;
use glam::DVec2;
use logistically_core::{Span, Weekday};
use logistically_land::{EdgeId, JobStatus, Patch};

/// Plans a stretch from the free end nearest `toward` as a project of its own.
fn plan_toward(sim: &mut logistically_sim::Simulation, toward: DVec2) -> logistically_land::ProjectId {
    let anchors = sim.land.anchors();
    let from = anchors.iter().min_by(|a, b| a.position.distance(toward).total_cmp(&b.position.distance(toward))).unwrap();
    let way = (toward - from.position).normalize();
    let proposal = [900.0, 600.0, 400.0]
        .iter()
        .flat_map(|d| [0.0f32, 4.0, -4.0, 8.0, -8.0].map(|lift| (*d, lift)))
        .filter_map(|(d, lift)| sim.land.propose(from.anchor, from.position + way * d, lift))
        .find(|p| p.problems.is_empty())
        .expect("a way on surveys");
    sim.land.plan_proposal(None, &proposal).expect("a clean survey can be planned").project
}

#[test]
fn the_company_begins_with_one_gang_which_works_days_and_rests_on_sunday() {
    let mut sim = new_game();
    assert_eq!(sim.land.gangs().len(), 1);
    let camp = sim.works_sites("logging_camp")[0];
    let at = site_at(&sim, camp);
    order_line_to(&mut sim, at);
    let mut worked = 0;
    for _ in 0..28 * 24 {
        let hour = sim.now();
        sim.run_for(Span::HOUR);
        if sim.land.gangs()[0].status().working() {
            let clock = (hour - sim.calendar().midnight(hour)).as_hours();
            assert!((6.0..18.0).contains(&clock), "at work at {clock}");
            assert_ne!(sim.calendar().weekday(hour), Weekday::Sunday);
            worked += 1;
        }
    }
    assert!((150..=260).contains(&worked), "worked {worked} hours in four weeks");
}

#[test]
fn one_gang_opens_the_line_to_the_camp_in_a_summer_and_the_forecast_says_when() {
    let mut sim = new_game();
    // From 1 April: how much of a winter's work the frost takes is anybody's guess.
    sim.run_for(Span::days(90));
    let camp = sim.works_sites("logging_camp")[0];
    let at = site_at(&sim, camp);
    order_line_to(&mut sim, at);
    let began = sim.now();
    let forecast = sim.construction_forecast(began + Span::days(700));
    let said = (forecast.finishes.expect("it is finished within two years") - began).as_days();
    let days = f64::from(wait_for_track(&mut sim));
    eprintln!("one gang: {days} days, forecast {said:.1}");
    assert!((50.0..130.0).contains(&days), "took {days} days");
    assert!((said - days).abs() < days * 0.2, "forecast {said:.1} days, took {days}");
}

#[test]
fn no_tree_stands_in_a_yard_or_on_a_town_plot() {
    let mut sim = new_game();
    let clear = |sim: &logistically_sim::Simulation| {
        let on = |middle, half| sim.land.cover.within(&sim.land.terrain, &Patch { middle, heading: 0.0, half }).len();
        for site in sim.sites() {
            assert_eq!(on(site.at, DVec2::splat(8.0)), 0, "{}", site.name);
        }
        let mut plots = 0;
        for town in sim.towns() {
            for plot in sim.towns.plots_of(town.id) {
                let c = plot.footprint.centre;
                assert_eq!(on(DVec2::new(c.x, c.z), DVec2::splat(4.0)), 0, "a plot of {}", town.name);
                plots += 1;
            }
        }
        plots
    };
    let first = clear(&sim);
    // Towns survey new plots as they grow, and company houses make a town of their own.
    let camp = sim.works_sites("logging_camp")[0];
    sim.build_company_town(camp, 6).unwrap();
    assert!(clear(&sim) > first);
}

#[test]
fn a_planned_project_waits_costs_nothing_and_stops_nothing_until_it_is_started() {
    let mut sim = new_game();
    let camp = sim.works_sites("logging_camp")[0];
    let at = site_at(&sim, camp);
    let away = sim.land.home * 2.0 - at;
    order_line_to(&mut sim, at);
    let project = plan_toward(&mut sim, away);
    let pieces: Vec<EdgeId> = sim.land.project(project).unwrap().pieces().to_vec();
    assert!(!pieces.is_empty());

    // The line on order opens and trains run on it with the plan still on the map.
    let hired = hire_gangs(&mut sim, 4);
    let mut days = 0;
    while sim.land.jobs.iter().any(|j| j.status != JobStatus::NotOrdered) {
        sim.run_for(Span::DAY);
        days += 1;
        assert!(days < 200, "the ordered line never opened: {:?}", sim.land.jobs.iter().map(|j| j.status).collect::<Vec<_>>());
    }
    let ends = [at, sim.land.home].map(|p| terminal_near(&mut sim, p));
    let train = sim.line.works_train.unwrap();
    sim.set_service(train, ends.map(logistically_sim::Stop::unload_at).to_vec()).unwrap();
    let before = sim.property();
    let wages = sim.statement_this_month().amount(logistically_economy::Category::Wages, false);
    sim.run_for(Span::days(5));
    assert_eq!(sim.property(), before, "nothing is spent on a plan");
    // But gangs with nothing to build must be fed, which is wages, and the player is told.
    assert!(sim.statement_this_month().amount(logistically_economy::Category::Wages, false) < wages);
    assert!(sim.log().iter().any(|l| l.text.contains("gangs have no track to build")));
    assert!(pieces.iter().all(|e| sim.line.rail_edge(*e).is_none()));

    // Nobody is on it, so it cannot start.
    assert!(!sim.start_project(project));
    // Started, it is built; both are in the company's log.
    let gangs: Vec<_> = sim.land.gangs().iter().map(|g| g.id).collect();
    sim.land.assign_gangs(project, &gangs);
    let estimate = sim.estimate_project(project).expect("there is such a project");
    assert!(estimate.cost() > logistically_core::Money::ZERO);
    assert!(sim.start_project(project));
    assert!(sim.land.project(project).unwrap().estimated().is_some());
    let name = sim.land.project(project).unwrap().name().to_string();
    wait_for_track(&mut sim);
    pay_off(&mut sim, hired);
    assert!(pieces.iter().all(|e| sim.line.rail_edge(*e).is_some()));
    for what in ["Work ordered on", "Finished"] {
        assert!(sim.log().iter().any(|l| l.text == format!("{what} {name}.")), "{what} {name}");
    }
}

#[test]
fn a_plan_given_up_leaves_the_railway_as_it_was() {
    let mut sim = new_game();
    let away = sim.land.home + DVec2::new(5_000.0, 5_000.0);
    let project = plan_toward(&mut sim, away);
    sim.run_for(Span::days(2));
    sim.land.discard_project(project).unwrap();
    sim.run_for(Span::days(2));
    assert!(sim.land.jobs.is_empty());
    assert_eq!(sim.trains().len(), 1);
}
