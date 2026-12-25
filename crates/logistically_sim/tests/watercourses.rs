//! The rivers a country is surveyed to have, cut into the ground the game is played on.
mod common;

use common::*;
use glam::DVec2;
use logistically_core::Span;
use logistically_land::{Terrain, World, WORLD_HALF};
use logistically_sim::*;

fn groundwork() -> Groundwork {
    Commission::of(SEED, 1870, Grain::Preview).groundwork(&mut |_| {})
}

/// Heights by the rivers and away from them, to compare one ground with another.
fn heights(terrain: &Terrain) -> Vec<u32> {
    let rivers = terrain.watercourses().expect("it has rivers").rivers();
    let by = rivers.iter().step_by(7).flat_map(|r| r.points.iter().step_by(40)).map(|p| p.at + DVec2::new(9.0, -4.0));
    let step = WORLD_HALF / 20.0;
    let about = (-19..=19).flat_map(|z| (-19..=19).map(move |x| DVec2::new(f64::from(x), f64::from(z)) * step));
    by.chain(about).map(|p| terrain.height_at(p.x, p.y).to_bits()).collect()
}

#[test]
fn a_line_across_a_river_gets_a_bridge_of_its_width_over_its_water() {
    let country = groundwork();
    let rivers = country.watercourses().unwrap().clone();
    let (mut met, mut planned) = (0, 0);
    for river in rivers.rivers().iter().filter(|r| r.points.len() > 200 && !r.seasonal) {
        let k = river.points.len() / 2;
        let p = river.points[k];
        // A river of some size in open country, straight enough to cross once.
        if !(40.0..=130.0).contains(&p.width) || !(0.0..5.0).contains(&p.cut()) || met == 12 {
            continue;
        }
        let down = (river.points[k + 1].at - river.points[k - 1].at).normalize();
        let way = down.perp();
        let start = p.at - way * 330.0;
        let mut world = World::beginning_at(Terrain::carved(rivers.clone()), start, way.to_angle(), 1870);
        let anchors = world.anchors();
        let near = anchors.iter().min_by(|a, b| a.position.distance(p.at).total_cmp(&b.position.distance(p.at))).unwrap();
        let anchor = near.anchor;
        let Some(line) = [0.0f32, 2.0, 4.0, 6.0]
            .into_iter()
            .filter_map(|lift| world.propose(anchor, p.at + way * 330.0, lift))
            .find(|line| line.problems.is_empty())
        else {
            continue;
        };
        met += 1;
        let edge = world.plan_proposal(None, &line).unwrap().built.edges[0];
        let edge = world.track.edge(edge).unwrap();
        let middle = edge.segment.point(0.0).distance(p.at);
        let bridge = edge.structures.iter().find(|s| s.water && s.from < middle && s.to > middle);
        let bridge = bridge.unwrap_or_else(|| panic!("no bridge over {p:?}: {:?}", edge.structures));
        let long = bridge.to - bridge.from;
        let deck = edge.segment.height_at(middle);
        eprintln!("river {:.0} m wide, water at {:.1}, banks at {:.1}: bridge {long:.0} m long, rails at {deck:.1}", p.width, p.surface, p.bank);
        assert!(long >= 0.8 * f64::from(p.width) && long <= 2.5 * f64::from(p.width) + 60.0, "{long} m over {p:?}");
        assert!(deck > p.surface && deck < p.bank + 15.0, "rails at {deck} over {p:?}");
        planned += 1;
    }
    assert!(planned >= 6, "only {planned} of {met}");
}

#[test]
fn a_country_founded_twice_has_the_same_ground_and_a_loaded_game_waits_for_it() {
    let country = groundwork();
    let rivers = country.watercourses().unwrap().clone();
    let again = groundwork();
    assert_eq!(rivers.rivers(), again.watercourses().unwrap().rivers());
    assert_eq!(rivers.lakes(), again.watercourses().unwrap().lakes());
    let ground = heights(&Terrain::carved(rivers.clone()));

    let mut sim = Simulation::in_country(country, &mut |_| {}).unwrap();
    assert!(!sim.waits_for_country());
    assert!(heights(&sim.land.terrain).iter().zip(&ground).filter(|(a, b)| a != b).count() < 5, "all but what home stands on");
    let home = sim.home().at;
    assert!(rivers.nearest_river(home, 60.0).is_none_or(|(_, p)| p.at.distance(home) > f64::from(p.width) / 2.0));
    run_days(&mut sim, 2);
    let played = heights(&sim.land.terrain);
    let mut file = Vec::new();
    sim.save(&mut file).unwrap();

    // Loaded, it knows what kind of ground it has and that the rivers are missing.
    let mut loaded = Simulation::load(&mut &file[..]).unwrap();
    assert!(loaded.land.terrain.is_open() && loaded.land.terrain.watercourses().is_none() && loaded.waits_for_country());
    let (date, digest) = (loaded.date(), loaded.digest());
    loaded.run_for(Span::days(30));
    assert_eq!((loaded.date(), loaded.digest()), (date, digest));
    let anchor = loaded.land.anchors()[0];
    let line = loaded.land.propose(anchor.anchor, anchor.position + DVec2::from_angle(anchor.heading) * 200.0, 0.0);
    assert!(line.is_none_or(|line| loaded.plan_proposal(None, &line).is_none()));

    // The first half of the founding is enough for the ground, and the clock waits for all.
    loaded.cut_rivers(&again).unwrap();
    assert!(loaded.cut_rivers(&again).is_err() && loaded.waits_for_country());
    assert_eq!(heights(&loaded.land.terrain), played);
    let commission = loaded.commission_country().unwrap();
    loaded.adopt_country(commission.found(&mut |_| {})).unwrap();
    assert!(!loaded.waits_for_country());
    assert_eq!(heights(&loaded.land.terrain), played);
    for game in [&mut sim, &mut loaded] {
        run_days(game, 3);
    }
    assert_eq!(sim.digest(), loaded.digest());
}

#[test]
fn a_bare_game_has_no_rivers_cut_and_waits_for_nothing() {
    let mut sim = new_game();
    sim.lay_country_over(Grain::Preview, &mut |_| {}).unwrap();
    assert!(!sim.land.terrain.is_open() && sim.land.terrain.watercourses().is_none() && !sim.waits_for_country());
    assert!(sim.country().unwrap().watercourses().is_none());
    assert!(sim.cut_rivers(&groundwork()).is_err());
    let mut file = Vec::new();
    sim.save(&mut file).unwrap();
    let loaded = Simulation::load(&mut &file[..]).unwrap();
    assert!(!loaded.land.terrain.is_open() && !loaded.waits_for_country());
}
