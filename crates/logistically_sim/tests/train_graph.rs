//! The train graph agrees with where the trains were, and shows what is booked beside it.
mod common;

use common::{build_line_to, new_game, site_at, terminal_near};
use glam::DVec2;
use logistically_core::{GameTime, Span, TimeOfDay, Weekdays};
use logistically_sim::{GraphPath, PathKind, Stop, Timetable};

/// How far along a path the train is at a time.
fn at(path: &GraphPath, time: GameTime) -> Option<f64> {
    let after = path.points.windows(2).find(|w| w[0].time <= time && time <= w[1].time)?;
    let share = (time - after[0].time).0 as f64 / ((after[1].time - after[0].time).0 as f64).max(1.0);
    Some(after[0].distance + (after[1].distance - after[0].distance) * share)
}

#[test]
fn the_graph_agrees_with_where_the_train_was_and_shows_what_is_booked() {
    let mut sim = new_game();
    let camp_at = site_at(&sim, sim.works_sites("logging_camp")[0]);
    build_line_to(&mut sim, camp_at);
    let camp = terminal_near(&mut sim, camp_at);
    let home_at = sim.land.home;
    let home = terminal_near(&mut sim, home_at);
    let train = sim.line.works_train.unwrap();
    sim.set_service(train, vec![Stop::unload_at(home), Stop::unload_at(camp)]).unwrap();
    let midnight = sim.calendar().next_at(sim.now(), TimeOfDay::MIDNIGHT);
    sim.advance(midnight.0 as f64);
    let times = [TimeOfDay::hm(7, 0), TimeOfDay::hm(14, 30)];
    sim.set_timetable(train, Timetable::at(&times, Weekdays::EVERY_DAY)).unwrap();

    // A day watched at odd moments, noting where the train's middle really is.
    let mut seen: Vec<(GameTime, DVec2)> = Vec::new();
    while sim.now() < midnight + Span::DAY {
        sim.run_for(Span::seconds(97));
        let places: Vec<DVec2> = {
            let ours: Vec<_> = sim.line.railway.train_vehicles(train).unwrap().to_vec();
            sim.line
                .vehicles(&sim.land)
                .into_iter()
                .filter(|(v, ..)| ours.contains(v))
                .map(|(_, p, _)| DVec2::new(f64::from(p.x), f64::from(p.z)))
                .collect()
        };
        seen.push((sim.now(), places.iter().sum::<DVec2>() / places.len() as f64));
    }

    let run = sim.graph_run(train).unwrap();
    assert_eq!(run.len(), 2);
    let run = [home, camp];
    let to = midnight + Span::days(2);
    let graph = sim.train_graph(&run, midnight, to).unwrap();
    assert_eq!(graph.stations[0].distance, 0.0);
    assert_eq!(graph.stations[1].distance, graph.length);
    let straight = sim.terminal_view(home).unwrap().at.distance(sim.terminal_view(camp).unwrap().at);
    assert!(graph.length >= straight && graph.length < straight * 1.5, "{} for {straight}", graph.length);

    let ran: Vec<&GraphPath> = graph.paths.iter().filter(|p| p.kind == PathKind::Ran && p.train == train).collect();
    assert!(!ran.is_empty());
    let mut looked = 0;
    for &(time, place) in &seen {
        let Some(distance) = ran.iter().find_map(|p| at(p, time)) else { continue };
        looked += 1;
        // The two agree on how far it is from either end, as far as a winding line and a
        // point every two minutes allow.
        let from_home = place.distance(sim.terminal_view(home).unwrap().at);
        assert!(from_home <= distance + 450.0, "at {time:?}: {from_home:.0} m from home, {distance:.0} m on the graph");
        let from_camp = place.distance(sim.terminal_view(camp).unwrap().at);
        assert!(from_camp <= graph.length - distance + 450.0, "at {time:?}: {from_camp:.0} m from the camp");
        let on = sim.land.track_near(place, 100.0).unwrap().position;
        assert!(on.distance(place) < 30.0);
        if distance < 1.0 {
            assert!(from_home < 60.0, "it was {from_home:.0} m from home at {time:?}");
        }
        if distance > graph.length - 1.0 {
            assert!(place.distance(sim.terminal_view(camp).unwrap().at) < 60.0);
        }
    }
    assert!(looked > 800, "{looked}");
    for path in &graph.paths {
        assert!(path.points.windows(2).all(|w| w[0].time <= w[1].time));
        assert!(path.points.iter().all(|p| p.time >= midnight && p.time <= to && p.distance <= graph.length + 1.0));
        // Nothing on this line runs faster than 72 km/h, on the graph or off it.
        for w in path.points.windows(2) {
            let (far, long) = ((w[1].distance - w[0].distance).abs(), (w[1].time - w[0].time).0 as f64);
            assert!(far <= 20.5 * long + 1.0, "{:?} {far} m in {long} s", path.kind);
        }
    }

    // The calls are the service's own, and the path stands at the station meanwhile.
    let turns = sim.service_view(train).unwrap().turns;
    let first = turns.iter().find(|t| t.booked == Some(midnight + Span::hours(7))).unwrap();
    let there = first.calls[1].arrived.unwrap();
    let call = graph.calls.iter().find(|c| c.terminal == camp && c.arrived == there).unwrap();
    assert_eq!(call.left, first.calls[1].left);
    let standing = ran.iter().find_map(|p| at(p, there + Span::MINUTE)).unwrap();
    assert!((standing - graph.length).abs() < 60.0, "{standing} of {}", graph.length);

    // Yesterday's two turns are drawn as booked, and so are tomorrow's two.
    let booked: Vec<GameTime> =
        graph.paths.iter().filter(|p| p.kind == PathKind::Booked).map(|p| p.booked.unwrap()).collect();
    let due: Vec<GameTime> =
        (0..2).flat_map(|day| times.map(|t| midnight + Span::days(day) + Span(i64::from(t.0)))).collect();
    assert_eq!(booked, due);
    for path in graph.paths.iter().filter(|p| p.kind == PathKind::Booked) {
        assert_eq!(path.points[0].time, path.booked.unwrap());
        assert_eq!(path.points[0].distance, 0.0);
        assert!(path.points.iter().any(|p| p.distance == graph.length), "it goes to the camp");
        assert_eq!(path.points.last().unwrap().distance, 0.0, "and back");
        // It is drawn as the train is reckoned to run, slower uphill than down, and not
        // as one straight line from end to end.
        let there = path.points.iter().position(|p| p.distance == graph.length).unwrap();
        assert!(there > 3, "{:?}", path.points);
        let speeds: Vec<f64> = path.points[..=there]
            .windows(2)
            .filter(|w| w[1].distance - w[0].distance > 200.0)
            .map(|w| (w[1].distance - w[0].distance) / (w[1].time - w[0].time).0 as f64)
            .collect();
        let (least, most) = speeds.iter().fold((f64::MAX, 0.0f64), |(a, b), v| (a.min(*v), b.max(*v)));
        assert!(most > 1.02 * least, "{speeds:?}");
    }

    // The other way up, it is the same line.
    let turned = sim.train_graph(&[camp, home], midnight, to).unwrap();
    assert!((turned.length - graph.length).abs() < 0.01);
    assert!(sim.train_graph(&[camp], midnight, to).is_err());
    assert!(sim.train_graph(&[camp, camp], midnight, to).is_err());
    assert!(sim.train_graph(&run, to, midnight).is_err());
}
