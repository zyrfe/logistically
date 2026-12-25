//! Bare crews, the way the rules are by default, work at the pace and the prices they
//! always have. The figures were recorded before trees, rock and projects came in.
use glam::DVec2;
use logistically_core::{Money, Span};
use logistically_land::{Attach, End, World, alignment::direction};

/// A long line out of each end of the starting track, one on high banks and one in deep
/// cuttings, and a branch.
fn scene() -> World {
    let mut world = World::new(1870, 1870);
    world.company.funds = Money::dollars(5e6);
    world.company.crews = 2;
    for end in world.anchors() {
        let mut from = end.anchor;
        for i in 0..3 {
            let a = world.anchors().into_iter().find(|a| a.anchor == from).unwrap();
            let aim = a.position + direction(a.heading + 0.1 * (f64::from(i) - 1.0)) * 1100.0;
            let proposal = [0.0f32, 5.0, -5.0, 10.0, -10.0, 15.0, -15.0]
                .into_iter()
                .filter_map(|lift| world.propose(from, aim, lift))
                .filter(|p| p.problems.is_empty())
                .max_by(|a, b| a.survey.volumes.total().total_cmp(&b.survey.volumes.total()))
                .unwrap();
            from = world.commit(from, &proposal).unwrap().1;
        }
    }
    let (edge, e) = world.track.edges().next().unwrap();
    let side = e.segment.point(200.0) + direction(e.segment.heading + 0.35) * 700.0;
    let proposal = world.propose_from(Attach::Along { edge, at: 200.0, toward: End::B }, side, 0.0).unwrap();
    assert_eq!(proposal.turnouts, 1);
    world.commit_proposal(&proposal).unwrap();
    world
}

#[test]
fn bare_crews_take_as_long_and_cost_as_much_as_before() {
    let mut world = scene();
    let mut hours = 0;
    while !world.jobs.is_empty() {
        world.advance(world.now + Span::HOUR);
        hours += 1;
        if hours % 24 == 0 && world.company.spoil > 20_000.0 {
            world.tip_spoil(world.home + DVec2::new(3000.0, 3000.0));
        }
        assert!(hours < 30_000);
    }
    let c = &world.company;
    assert_eq!(hours, 18_816);
    assert!((c.funds.as_dollars() - 4_171_306.73).abs() < 1.0, "{}", c.funds.with_cents());
    for (now, before) in
        [(c.cut, 1_232_329.8), (c.fill, 1_060_656.7), (c.borrowed, 7_837.1), (c.tipped, 159_999.7), (c.rock, 0.0)]
    {
        assert!((now - before).abs() < 1.0, "{now} against {before}");
    }
}

#[test]
fn a_bare_crew_clears_its_way_as_it_grades_for_nothing() {
    let mut world = World::new(1870, 1870);
    world.company.crews = 1;
    let a = world.anchors()[0];
    let proposal = world.propose(a.anchor, a.position + direction(a.heading) * 1200.0, 0.0).unwrap();
    assert!(proposal.clearing.trees() > 0);
    let labour_free = proposal.survey.volumes.total() * world.rules.earth_cost + 1200.0 * world.rules.track_cost;
    assert!((proposal.cost.as_dollars() - labour_free).abs() < 1.0);
    let (edge, _) = world.commit(a.anchor, &proposal).unwrap();
    world.advance(world.now + Span::hours(4));
    let segment = world.track.edge(edge).unwrap().segment;
    let graded = world.jobs[0].graded();
    let trees = |world: &World, stretch| {
        let things = world.cover.along(&world.terrain, &segment, stretch, world.rules.right_of_way);
        things.into_iter().filter(|t| t.is_tree()).collect::<Vec<_>>()
    };
    assert!(graded > 0.0 && graded < segment.length);
    // Nothing is touched ahead of the crew, and nothing stands behind it.
    assert!(trees(&world, (graded + 1e-3, segment.length)).iter().all(|t| t.stage.is_untouched()));
    while !world.jobs.is_empty() {
        world.advance(world.now + Span::DAY);
    }
    assert!(trees(&world, (0.0, segment.length)).iter().all(|t| t.stage.step() == 2));
    assert!(world.track.edge(edge).unwrap().tally.clearing.trees() > 0);
    assert_eq!(world.track.edge(edge).unwrap().tally.costs.clearing, Money::ZERO);
}
