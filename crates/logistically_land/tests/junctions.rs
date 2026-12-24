//! Junctions: track that leaves from part-way along other track or from a switch, track
//! that joins existing track, and track that would cross it.
use glam::DVec2;
use logistically_core::{GameTime, Span};
use logistically_land::{
    Anchor, Attach, EdgeId, EdgeState, End, Event, NodeId, Problem, Side, World,
    alignment::direction,
};

/// A frame laid on the company's first stretch of track: `along` runs from its A end
/// towards its B end, `aside` to the left of that.
struct Frame {
    origin: DVec2,
    heading: f64,
}

impl Frame {
    fn of(world: &World) -> Frame {
        let (_, edge) = world.track.edges().next().unwrap();
        Frame { origin: edge.segment.start, heading: edge.segment.heading }
    }

    fn at(&self, along: f64, aside: f64) -> DVec2 {
        let forward = direction(self.heading);
        let left = DVec2::new(-forward.y, forward.x);
        self.origin + forward * along + left * aside
    }
}

fn first_edge(world: &World) -> EdgeId {
    world.track.edges().next().unwrap().0
}

/// The point on the first stretch `along` metres from its A end, as an attachment.
fn along(world: &World, frame: &Frame, along: f64, toward: End) -> Attach {
    let point = world.track_near(frame.at(along, 0.0), 1.0).expect("track there");
    Attach::Along { edge: point.edge, at: point.at, toward }
}

/// A world whose land round the first stretch of track is level, so that layouts can
/// be drawn without worrying about the ground.
fn level_world(half: f64, centre: (f64, f64)) -> (World, Frame) {
    let mut world = World::new(1870, 1870);
    let frame = Frame::of(&world);
    let level = world.track.nodes().next().unwrap().1.height;
    let middle = frame.at(centre.0, centre.1);
    let cell = f64::from(logistically_land::CELL);
    let (lo, hi) = (((middle - half) / cell).floor(), ((middle + half) / cell).ceil());
    for iz in lo.y as i32..=hi.y as i32 {
        for ix in lo.x as i32..=hi.x as i32 {
            world.terrain.set_sample(ix, iz, level);
        }
    }
    world.terrain.take_changes();
    (world, frame)
}

/// Runs the world until every edge is open.
fn build_everything(world: &mut World) {
    for day in 1..=400 {
        world.advance(GameTime(0) + Span::days(day));
        if world.track.edges().all(|(_, e)| e.is_open()) {
            return;
        }
    }
    let states: Vec<_> = world.track.edges().map(|(id, e)| (id, e.state)).collect();
    panic!("not everything opened: {states:?}, jobs {:?}", world.jobs);
}

/// Nodes with a side holding two edges.
fn switches(world: &World) -> Vec<(NodeId, Side)> {
    let mut found = Vec::new();
    for (id, node) in world.track.nodes() {
        for side in [Side::Forward, Side::Back] {
            if node.edges(side).len() > 1 {
                found.push((id, side));
            }
        }
    }
    found
}

fn counts(world: &World) -> (usize, usize, usize, usize) {
    (world.track.nodes().count(), world.track.edges().count(), world.jobs.len(), world.events.len())
}

#[test]
fn a_branch_from_part_way_along_track_splits_it_only_when_ordered() {
    let mut world = World::new(1870, 1870);
    let frame = Frame::of(&world);
    let main = first_edge(&world);
    let from = along(&world, &frame, 150.0, End::B);
    let before = counts(&world);
    let proposal = world.propose_from(from, frame.at(650.0, 60.0), 0.0).unwrap();
    assert!(proposal.problems.is_empty(), "{:?}", proposal.problems);
    assert_eq!(proposal.turnouts, 1);
    assert!(proposal.cost.as_dollars() > world.rules.turnout_cost);
    // Surveying changed nothing.
    assert_eq!(counts(&world), before);
    assert_eq!(world.track.edge(main).unwrap().segment.length, world.rules.starting_track);

    let built = world.commit_proposal(&proposal).unwrap();
    assert_eq!(built.edges.len(), 1);
    assert!(built.end.is_some());
    let split = world.events.iter().find_map(|e| match *e {
        Event::Split { edge, at, first, second, node } => Some((edge, at, first, second, node)),
        _ => None,
    });
    let (edge, at, first, second, node) = split.expect("the main line was split");
    assert_eq!((edge, first), (main, main));
    assert!((at - 150.0).abs() < 1e-6);
    assert!((world.track.edge(main).unwrap().segment.length - 150.0).abs() < 1e-6);
    assert!((world.track.edge(second).unwrap().segment.length - 250.0).abs() < 1e-6);
    assert!(world.track.edge(second).unwrap().is_open());
    // The branch leaves on the same side of the new node as the line onward: a switch.
    let n = world.track.node(node).unwrap();
    assert_eq!(n.back, vec![main]);
    assert_eq!(n.forward, vec![second, built.edges[0]]);
    assert_eq!(switches(&world), vec![(node, Side::Forward)]);
    // The two free ends of the line are still there, and the branch's own.
    assert_eq!(world.anchors().len(), 3);

    // The crew lays the turnout first, and it is paid for.
    let funds = world.company.funds;
    world.advance(GameTime(0) + Span::hours(2));
    assert!((funds - world.company.funds).as_dollars() >= world.rules.turnout_cost);
    build_everything(&mut world);
}

#[test]
fn a_branch_that_does_not_draw_clear_of_its_track_is_refused() {
    let world = World::new(1870, 1870);
    let frame = Frame::of(&world);
    // Straight on along the line it leaves.
    let from = along(&world, &frame, 100.0, End::B);
    let proposal = world.propose_from(from, frame.at(350.0, 0.0), 0.0).unwrap();
    assert!(proposal.problems.contains(&Problem::NoSeparation), "{:?}", proposal.problems);
    // From the start of the line, on the side the line already leaves by.
    let start = world.track.edge(first_edge(&world)).unwrap().a;
    let anchor = Anchor { node: start, side: Side::Forward };
    let proposal = world.propose(anchor, frame.at(300.0, 0.0), 0.0).unwrap();
    assert!(proposal.problems.contains(&Problem::NoSeparation), "{:?}", proposal.problems);
    // Diverging, it is fine.
    let proposal = world.propose(anchor, frame.at(600.0, 80.0), 0.0).unwrap();
    assert!(proposal.problems.is_empty(), "{:?}", proposal.problems);
}

#[test]
fn a_side_takes_no_more_edges_than_a_switch_has() {
    let mut world = World::new(1870, 1870);
    let frame = Frame::of(&world);
    let from = along(&world, &frame, 150.0, End::B);
    let proposal = world.propose_from(from, frame.at(650.0, 60.0), 0.0).unwrap();
    world.commit_proposal(&proposal).unwrap();
    let node = world.track.edge(first_edge(&world)).unwrap().b;
    let anchor = Anchor { node, side: Side::Forward };
    let third = world.propose(anchor, frame.at(650.0, -60.0), 0.0).unwrap();
    assert!(third.problems.contains(&Problem::SideFull), "{:?}", third.problems);
    assert!(world.commit(anchor, &third).is_none());
    // The other side of the same node is a plain end of the line and may branch.
    let back = Anchor { node, side: Side::Back };
    let other = world.propose(back, frame.at(-300.0, -60.0), 0.0).unwrap();
    assert!(!other.problems.contains(&Problem::SideFull), "{:?}", other.problems);
}

#[test]
fn new_track_that_crosses_other_track_is_refused() {
    let mut world = World::new(1870, 1870);
    let frame = Frame::of(&world);
    let from = along(&world, &frame, 100.0, End::B);
    let first = world.propose_from(from, frame.at(500.0, 200.0), 0.0).unwrap();
    assert!(first.problems.is_empty(), "{:?}", first.problems);
    world.commit_proposal(&first).unwrap();
    // Leaving the line further on and curving back over the first branch.
    let from = along(&world, &frame, 250.0, End::A);
    let crossing = world.propose_from(from, frame.at(-150.0, 200.0), 0.0).unwrap();
    assert!(crossing.problems.contains(&Problem::Crosses), "{:?}", crossing.problems);
    assert!(world.commit_proposal(&crossing).is_none());
}

#[test]
fn building_a_branch_leaves_the_formation_of_the_line_at_its_design_height() {
    let mut world = World::new(1870, 1870);
    let frame = Frame::of(&world);
    let main = first_edge(&world);
    let from = along(&world, &frame, 100.0, End::B);
    // Lifted well above the ground, so the branch climbs away at the ruling grade and its
    // embankment would bury the line it leaves.
    let proposal = world.propose_from(from, frame.at(500.0, 40.0), 30.0).unwrap();
    assert!(proposal.problems.is_empty(), "{:?}", proposal.problems);
    assert!(proposal.segment.grade() > 0.9 * world.rules.max_grade);
    world.commit_proposal(&proposal).unwrap();
    build_everything(&mut world);

    let rest = world.track.node(world.track.edge(main).unwrap().b).unwrap().forward[0];
    for id in [main, rest] {
        let segment = world.track.edge(id).unwrap().segment;
        let forward = direction(segment.heading);
        let left = DVec2::new(-forward.y, forward.x);
        let mut s = 0.0;
        while s <= segment.length {
            let on = segment.point(s);
            let design = segment.height_at(s);
            for aside in [-4.0, -2.0, 0.0, 2.0, 4.0] {
                let p = on + left * aside;
                let ground = world.terrain.height_at(p.x, p.y);
                assert!((ground - design).abs() < 0.05, "{id:?} at {s} m, {aside} m aside: {ground} not {design}");
            }
            s += 5.0;
        }
    }
}

#[test]
fn a_passing_loop_can_be_laid_and_built() {
    let (mut world, frame) = level_world(500.0, (200.0, 0.0));
    let from = along(&world, &frame, 30.0, End::B);
    let out = world.propose_from(from, frame.at(190.0, 8.0), 0.0).unwrap();
    assert!(out.problems.is_empty(), "{:?}", out.problems);
    let free = world.commit_proposal(&out).unwrap().end.unwrap();

    let start = world.track.node(free.node).unwrap().position;
    let point = world.track_near(frame.at(370.0, 0.0), 1.0).unwrap();
    let to = point.arriving_from(start);
    let before = counts(&world);
    let back = world.propose_join(Attach::Node(free), to).unwrap();
    assert_eq!(counts(&world), before, "surveying a join changes nothing");
    assert!(back.problems.is_empty(), "{:?}", back.problems);
    assert_eq!(back.turnouts, 1);
    let last = back.pieces.last().unwrap().segment;
    assert!((last.end() - frame.at(370.0, 0.0)).length() < 1e-3);
    let built = world.commit_proposal(&back).unwrap();
    assert!(built.end.is_none());

    // Two switches, facing each other; no free ends but the line's own two.
    assert_eq!(switches(&world).len(), 2);
    assert_eq!(world.anchors().len(), 2);
    build_everything(&mut world);
    assert!(world.jobs.is_empty());
}

#[test]
fn a_wye_can_be_laid() {
    let (mut world, frame) = level_world(500.0, (200.0, 150.0));
    // The first curve leaves the line heading one way and turns off to the left.
    let from = along(&world, &frame, 40.0, End::B);
    let first = world.propose_from(from, frame.at(200.0, 160.0), 0.0).unwrap();
    assert!(first.problems.is_empty(), "{:?}", first.problems);
    let stem = world.commit_proposal(&first).unwrap().end.unwrap();

    // The second leaves the line heading the other way and meets the end of the first,
    // making a switch there.
    let from = along(&world, &frame, 360.0, End::A);
    let meet = Anchor { node: stem.node, side: Side::Back };
    let second = world.propose_join(from, Attach::Node(meet)).unwrap();
    assert!(second.problems.is_empty(), "{:?}", second.problems);
    assert_eq!(second.pieces.len(), 1, "a quarter circle fits");
    assert_eq!(second.turnouts, 2);
    world.commit_proposal(&second).unwrap();

    // And the stem runs on from where they meet.
    let onward = world.propose(stem, frame.at(200.0, 600.0), 0.0).unwrap();
    assert!(onward.problems.is_empty(), "{:?}", onward.problems);
    world.commit(stem, &onward).unwrap();
    assert_eq!(switches(&world).len(), 3);
    build_everything(&mut world);
}

#[test]
fn a_closed_circuit_can_be_laid() {
    let (mut world, frame) = level_world(800.0, (200.0, 300.0));
    let ends = world.anchors();
    let start_end = ends.iter().find(|a| (a.position - frame.at(0.0, 0.0)).length() < 1.0).unwrap().anchor;
    let mut at = ends.iter().find(|a| (a.position - frame.at(400.0, 0.0)).length() < 1.0).unwrap().anchor;
    for target in [(700.0, 300.0), (400.0, 600.0), (0.0, 600.0), (-300.0, 300.0)] {
        let proposal = world.propose(at, frame.at(target.0, target.1), 0.0).unwrap();
        assert!(proposal.problems.is_empty(), "{target:?}: {:?}", proposal.problems);
        at = world.commit(at, &proposal).unwrap().1;
    }
    let close = world.propose_join(Attach::Node(at), Attach::Node(start_end)).unwrap();
    assert!(close.problems.is_empty(), "{:?}", close.problems);
    assert_eq!(close.turnouts, 0, "joining a free end needs no switch");
    world.commit_proposal(&close).unwrap();
    assert!(world.anchors().is_empty(), "a circuit has no free ends");
    assert!(switches(&world).is_empty());
    build_everything(&mut world);
}

#[test]
fn a_join_must_arrive_tangent_and_within_the_ruling_grade() {
    let (mut world, frame) = level_world(500.0, (200.0, 0.0));
    // A siding that climbs away from the line.
    let from = along(&world, &frame, 30.0, End::B);
    let out = world.propose_from(from, frame.at(190.0, 8.0), 10.0).unwrap();
    assert!(out.problems.is_empty(), "{:?}", out.problems);
    let free = world.commit_proposal(&out).unwrap().end.unwrap();
    let start = world.track.node(free.node).unwrap();
    let (position, height) = (start.position, start.height);
    assert!(height > world.track.nodes().next().unwrap().1.height + 4.0);

    // Back down to the line too soon is too steep: the height at both ends is fixed.
    let soon = world.track_near(frame.at(260.0, 0.0), 1.0).unwrap().arriving_from(position);
    let steep = world.propose_join(Attach::Node(free), soon).unwrap();
    assert!(steep.problems.iter().any(|p| matches!(p, Problem::TooSteep { .. })), "{:?}", steep.problems);
    // Further on it makes the grade, and arrives along the line, not across it.
    let later = world.track_near(frame.at(395.0, 0.0), 1.0).unwrap();
    let fine = world.propose_join(Attach::Node(free), later.arriving_from(position)).unwrap();
    let last = fine.pieces.last().unwrap().segment;
    let arriving = last.heading_at(last.length);
    assert!(logistically_land::alignment::turn(arriving, frame.heading).abs() < 1e-6);
    assert!((last.h1 - later.height).abs() < 1e-4);
    // A hairpin back to the line behind it cannot be laid.
    let behind = world.track_near(frame.at(100.0, 0.0), 1.0).unwrap();
    let hairpin = world.propose_join(Attach::Node(free), behind.arriving_from(frame.at(400.0, 0.0)));
    assert!(hairpin.is_none_or(|p| !p.problems.is_empty()));
}

#[test]
fn splitting_track_under_construction_keeps_the_crew_at_its_railhead() {
    let mut world = World::new(1870, 1870);
    world.company.crews = 1;
    let frame = Frame::of(&world);
    let end = world.anchors().into_iter().find(|a| (a.position - frame.at(400.0, 0.0)).length() < 1.0).unwrap();
    let proposal = world.propose(end.anchor, frame.at(1400.0, 0.0), 0.0).unwrap();
    assert!(proposal.problems.is_empty(), "{:?}", proposal.problems);
    let (edge, _) = world.commit(end.anchor, &proposal).unwrap();
    let mut day = 0;
    let progress = loop {
        day += 1;
        world.advance(GameTime(0) + Span::hours(6 * day));
        if let EdgeState::Building { progress, .. } = world.track.edge(edge).unwrap().state
            && progress > 300.0
        {
            break progress;
        }
        assert!(day < 400, "never got going");
    };
    world.events.clear();
    let moved = world.track.edge(edge).unwrap().moved.total();

    // Behind the railhead: the finished part opens, the crew carries on beyond.
    let (_, second, _) = world.split_edge(edge, 100.0).unwrap();
    assert!(world.track.edge(edge).unwrap().is_open());
    assert!(world.events.contains(&Event::Opened(edge)));
    assert!(matches!(
        world.track.edge(second).unwrap().state,
        EdgeState::Building { from: End::A, progress: p } if (p - (progress - 100.0)).abs() < 1e-9
    ));
    assert_eq!(world.jobs.len(), 1);
    assert_eq!(world.jobs[0].edge, second);
    let shared = world.track.edge(edge).unwrap().moved.total() + world.track.edge(second).unwrap().moved.total();
    assert!((shared - moved).abs() < 1e-6 * moved.max(1.0));

    // Ahead of it: the far part is planned, and ordered right after.
    let (_, ahead, _) = world.split_edge(second, 700.0).unwrap();
    assert_eq!(world.track.edge(ahead).unwrap().state, EdgeState::Planned);
    assert_eq!(world.jobs.iter().map(|j| j.edge).collect::<Vec<_>>(), vec![second, ahead]);

    // Too near an end is refused.
    assert!(world.split_edge(ahead, 2.0).is_none());
    build_everything(&mut world);
    let total: f64 = world.track.edges().map(|(_, e)| e.segment.length).sum();
    assert!((total - world.rules.starting_track - 1000.0).abs() < 1e-6);
}

#[test]
fn splitting_a_planned_edge_orders_both_parts() {
    let mut world = World::new(1870, 1870);
    let frame = Frame::of(&world);
    let end = world.anchors().into_iter().find(|a| (a.position - frame.at(400.0, 0.0)).length() < 1.0).unwrap();
    let proposal = world.propose(end.anchor, frame.at(900.0, 0.0), 0.0).unwrap();
    let (edge, _) = world.commit(end.anchor, &proposal).unwrap();
    let (_, second, node) = world.split_edge(edge, 200.0).unwrap();
    assert_eq!(world.jobs.iter().map(|j| j.edge).collect::<Vec<_>>(), vec![edge, second]);
    assert!(world.track.node(node).is_some());
    let survey = |id| world.track.edge(id).unwrap().survey.volumes.total();
    assert!((survey(edge) + survey(second) - proposal.survey.volumes.total()).abs() < 1e-6);
    build_everything(&mut world);
}

#[test]
fn a_branch_near_the_end_of_an_edge_leaves_from_the_node_there() {
    let mut world = World::new(1870, 1870);
    let frame = Frame::of(&world);
    let main = first_edge(&world);
    let near_start = Attach::Along { edge: main, at: 2.0, toward: End::B };
    let proposal = world.propose_from(near_start, frame.at(500.0, 80.0), 0.0).unwrap();
    let start = world.track.edge(main).unwrap().a;
    assert_eq!(proposal.from, Attach::Node(Anchor { node: start, side: Side::Forward }));
    assert!(proposal.problems.is_empty(), "{:?}", proposal.problems);
    world.commit_proposal(&proposal).unwrap();
    assert!(!world.events.iter().any(|e| matches!(e, Event::Split { .. })), "no split was needed");
    assert_eq!(world.track.node(start).unwrap().forward.len(), 2);
}
