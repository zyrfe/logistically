//! Trees and rocks cleared stage by stage ahead of the digging, rock in cuttings, and what
//! both cost.
use glam::DVec2;
use logistically_core::{Money, Span};
use logistically_land::{
    CELL, Cover, CoverRules, EdgeId, EdgeState, End, GeologyRules, Proposal, Rules, Segment, Side, StructureKind,
    Survey, Thing, TrackGraph, World, alignment::direction, squares_near,
};

/// A company with gangs of forty, and money and room for spoil enough.
fn world(gangs: u32) -> World {
    let mut world = World::new(1870, 1870);
    world.rules = Rules::realistic();
    world.rules.spoil_limit = 1e9;
    world.company.crews = gangs;
    world.company.funds = Money::dollars(5e6);
    world.work_by_gangs();
    world
}

/// Moves the company's track to a hundred metres of its own somewhere else.
fn settle(world: &mut World, at: DVec2, heading: f64) {
    let level = world.terrain.height_at(at.x, at.y);
    let mut track = TrackGraph::default();
    let start = at - direction(heading) * 100.0;
    let node = track.add_node(start, level, heading);
    let segment = Segment::straight(start, at).with_heights(level, level);
    track.extend(node, Side::Forward, segment, Survey::default(), EdgeState::Open);
    world.track = track;
}

/// A line on from there that passes a test, tried up and down.
fn survey_on(world: &World, length: f64, test: impl Fn(&Proposal) -> bool) -> Option<Proposal> {
    let a = world.anchors().into_iter().find(|a| a.anchor.side == Side::Forward)?;
    [0.0f32, 6.0, -6.0, 12.0, -12.0, 20.0, -20.0, 30.0, -30.0]
        .into_iter()
        .filter_map(|lift| world.propose(a.anchor, a.position + direction(a.heading) * length, lift))
        .find(|p| p.problems.is_empty() && test(p))
}

/// Looks over the land for a line of a kilometre that passes a test, and orders it. The
/// place to begin only saves time: it is where one was found.
fn find_line(world: &mut World, begin: u32, test: impl Fn(&World, &Proposal) -> bool) -> EdgeId {
    for i in (begin..4000).chain(0..begin) {
        let at = DVec2::new(f64::from(i % 63) - 31.0, f64::from(i / 63) - 31.0) * 700.0;
        if world.terrain.height_at(at.x, at.y) < 5.0 {
            continue;
        }
        settle(world, at, f64::from(i) * 0.7);
        if let Some(p) = survey_on(world, 1000.0, |p| test(world, p)) {
            return world.commit_proposal(&p).unwrap().edges[0];
        }
    }
    panic!("no such line");
}

fn finish(world: &mut World) {
    let start = world.now;
    while !world.jobs.is_empty() {
        world.advance(world.now + Span::HOUR);
        assert!(world.now < start + Span::days(5000), "never finished");
    }
}

fn along(world: &World, segment: &Segment, stretch: (f64, f64), half_width: f64) -> Vec<Thing> {
    world.cover.along(&world.terrain, segment, stretch, half_width)
}

fn worked(world: &World, at: DVec2) -> bool {
    let cell = f64::from(CELL);
    world.terrain.is_disturbed((at.x / cell).round() as i32, (at.y / cell).round() as i32)
}

/// Whatever stands on ground that has been worked, which should be nothing.
fn standing_on_worked_ground(world: &World, near: DVec2, reach: f64) -> Vec<Thing> {
    let squares = squares_near(near, reach);
    let things = squares.iter().flat_map(|s| world.cover.things_in(&world.terrain, *s));
    things.filter(|t| worked(world, t.at)).collect()
}

const ROCKY: u32 = 578;

/// A line with rocks to be dug out and plenty of trees.
fn rocky(_: &World, p: &Proposal) -> bool {
    p.structures.is_empty() && p.clearing.drill.count >= 3 && p.clearing.trees() >= 25 && p.dug.rock > 200.0
}

#[test]
fn clearing_runs_ahead_of_the_digging_stage_by_stage() {
    let mut world = world(1);
    let edge = find_line(&mut world, ROCKY, rocky);
    let labour = world.rules.labour.clone().unwrap();
    let segment = world.track.edge(edge).unwrap().segment;
    let everything = along(&world, &segment, (0.0, segment.length), world.rules.right_of_way);
    let mut seen = [[false; 4]; 2];
    let mut before: Vec<u8> = vec![0; everything.len()];
    while !world.jobs.is_empty() {
        world.advance(world.now + Span::HOUR);
        let Some(job) = world.jobs.first() else { break };
        let graded = job.graded_stretches().first().map_or(0.0, |s| s.1);
        for (thing, before) in everything.iter().zip(&mut before) {
            let step = world.cover.stage_of(thing.id).step();
            assert!(step >= *before, "nothing goes back");
            *before = step;
            seen[usize::from(thing.is_tree())][usize::from(step)] = true;
            let ahead = segment.project(thing.at).0 - graded;
            let what = format!("{thing:?} at stage {step}, {ahead:.0} m ahead");
            // The stride being dug started up to a stride before the end of what is graded.
            if ahead > labour.clear_ahead {
                assert_eq!(step, 0, "{what}");
            } else if ahead > labour.haul_ahead {
                assert!(step <= 1, "{what}");
            } else if ahead > 0.0 {
                assert!(step <= 2, "{what}");
            }
            if thing.is_tree() && graded > 0.0 && ahead < labour.haul_ahead - world.rules.stride {
                assert!(step >= 2, "{what}");
            } else if thing.is_tree() && graded > 0.0 && ahead < labour.clear_ahead - world.rules.stride {
                assert!(step >= 1, "{what}");
            }
        }
    }
    assert_eq!(seen, [[true; 4]; 2], "every stage of both kinds is to be seen at some time");
}

/// Builds a line and counts, near it: what the slopes beyond the right of way took, the
/// stumps, and the rocks left as they were.
fn left_beside(begin: u32, test: impl Fn(&World, &Proposal) -> bool) -> [u32; 3] {
    let mut world = world(2);
    let edge = find_line(&mut world, begin, test);
    let segment = world.track.edge(edge).unwrap().segment;
    let before = along(&world, &segment, (0.0, segment.length), 60.0);
    finish(&mut world);
    assert!(standing_on_worked_ground(&world, segment.point(500.0), 900.0).is_empty());
    let mut counts = [0; 3];
    for thing in &before {
        let away = segment.point(segment.project(thing.at).0).distance(thing.at);
        let step = world.cover.stage_of(thing.id).step();
        if worked(&world, thing.at) {
            assert_eq!(step, 3);
            counts[0] += u32::from(away > world.rules.right_of_way);
        } else if thing.is_tree() {
            assert_eq!(step, if away <= world.rules.right_of_way { 2 } else { 0 }, "{thing:?}, {away} m off");
            counts[1] += u32::from(step == 2);
        } else {
            // A boulder part of which stood on worked ground has gone too.
            assert!(step == 0 || step == 3);
            counts[2] += u32::from(step == 0);
        }
    }
    counts
}

#[test]
fn what_is_dug_is_bare_and_beside_it_are_stumps_and_untouched_rocks() {
    // Deep enough that its slopes reach beyond the way that is cleared for any line.
    let [wide, stumps, _] = left_beside(ROCKY, rocky);
    assert!(wide > 0 && stumps > 0, "{wide} beyond the way, {stumps} stumps");
    let [.., rocks] = left_beside(642, |w, p| {
        let beside = || along(w, &p.segment, (0.0, p.segment.length), 45.0).iter().filter(|t| !t.is_tree()).count();
        p.structures.is_empty() && beside() > 20 && p.survey.max_cut < 8.0
    });
    assert!(rocks > 5, "{rocks} rocks");
}

#[test]
fn nothing_is_cleared_over_a_tunnel_and_stumps_are_left_under_a_trestle() {
    for (kind, begin) in [(StructureKind::Tunnel, 2), (StructureKind::Trestle, 3)] {
        let mut world = world(1);
        let clear = 15.0;
        let edge = find_line(&mut world, begin, |w, p| {
            p.structures.len() == 1
                && p.structures[0].structure.kind == kind
                && p.structures[0].structure.length() > 60.0
                && {
                    let st = p.structures[0].structure;
                    let there = along(w, &p.segment, (st.from + clear, st.to - clear), 13.0);
                    there.iter().filter(|t| t.is_tree()).count() >= 3
                }
        });
        let e = world.track.edge(edge).unwrap();
        let (segment, st) = (e.segment, e.structures[0]);
        let there = along(&world, &segment, (st.from + clear, st.to - clear), 13.0);
        finish(&mut world);
        for thing in there {
            let step = world.cover.stage_of(thing.id).step();
            let expected = if kind == StructureKind::Trestle && thing.is_tree() { 2 } else { 0 };
            assert_eq!(step, expected, "{kind:?}: {thing:?}");
        }
    }
}

#[test]
fn nothing_stands_by_the_first_track_or_under_a_heap_of_spoil() {
    let mut world = World::new(1870, 1870);
    let funds = world.company.funds;
    assert!(standing_on_worked_ground(&world, world.home, 600.0).is_empty());
    let first = world.track.edges().next().unwrap().1.segment;
    let beside = along(&world, &first, (0.0, first.length), world.rules.right_of_way);
    assert!(beside.iter().all(|t| !t.is_tree() || t.stage.step() == 2));
    // A heap in the nearest wood.
    let squares = squares_near(world.home, 6000.0);
    let wood = squares.iter().map(|s| world.cover.things_in(&world.terrain, *s)).find(|t| t.len() > 100).unwrap();
    let at = wood[50].at;
    world.company.spoil = 5000.0;
    let placed = world.tip_spoil(at);
    assert!(placed > 4000.0);
    assert!(world.cover.stage_of(wood[50].id).is_gone());
    assert!(standing_on_worked_ground(&world, at, 500.0).is_empty());
    // Only tipping is charged for.
    assert_eq!(funds - world.company.funds, Money::dollars(placed * world.rules.tip_cost));
}

#[test]
fn each_stage_is_paid_for_when_it_is_done() {
    let mut world = world(1);
    let edge = find_line(&mut world, ROCKY, rocky);
    let rules = world.cover.rules().clearing;
    let labour = world.rules.labour.clone().unwrap();
    while world.track.edge(edge).unwrap().tally.clearing.trees() == 0 {
        world.advance(world.now + Span::HOUR);
    }
    // Trees are down ahead that have not been hauled off, and paid for.
    let half = world.track.edge(edge).unwrap().tally;
    assert!(half.clearing.trees() > half.clearing.haul.iter().sum::<u32>());
    finish(&mut world);
    let done = world.track.edge(edge).unwrap().tally;
    assert_eq!(done.clearing.trees(), done.clearing.haul.iter().sum::<u32>());
    let toil = done.clearing.toil(&rules);
    let length = world.track.edge(edge).unwrap().segment.length;
    let expected = toil.man_hours + length * labour.clearing_man_hours;
    assert!((done.hours.clearing - expected).abs() < 1e-6 * expected);
    assert!((done.costs.clearing.as_dollars() - labour.clearing_cost(&toil)).abs() < 1.0);
    assert!(half.costs.clearing < done.costs.clearing);
    let powder = (done.clearing.drill.volume + done.rock) * rules.powder;
    assert!(powder > 0.0 && (done.powder - powder).abs() < 1e-6 * powder);
}

#[test]
fn rock_costs_more_than_earth_and_the_survey_says_so() {
    let with = |soil: f32| {
        let mut world = world(1);
        let geology = GeologyRules { thin: soil, ordinary: 0.0, lowland: 0.0, valley: 0.0, ..GeologyRules::default() };
        // The same bare land over different ground.
        let mut rules = CoverRules::default();
        (rules.growth.thickest, rules.growth.lone, rules.growth.copse) = (0.0, 0.0, 0.0);
        (rules.scatter.meadow, rules.scatter.steep) = (0.0, 0.0);
        (rules.scatter.steep_field, rules.scatter.foot_field, rules.scatter.high_field) = (0.0, 0.0, 0.0);
        world.cover = Cover::with_rules(1870, rules, geology);
        let a = world.anchors()[1];
        let p = [-4.0f32, -8.0, -12.0, -16.0]
            .into_iter()
            .filter_map(|lift| world.propose(a.anchor, a.position + direction(a.heading) * 700.0, lift))
            .find(|p| p.problems.is_empty() && p.survey.volumes.cut > 5000.0)
            .unwrap();
        let hours = world.man_hours(&p);
        world.commit(a.anchor, &p).unwrap();
        let funds = world.company.funds;
        finish(&mut world);
        let edge = world.track.edges().last().unwrap().1;
        assert!((hours.total() - edge.tally.hours.total()).abs() < 0.03 * hours.total());
        let spent = (funds - world.company.funds).as_dollars();
        let brought = edge.tally.costs.fill_brought.as_dollars();
        assert!((p.cost.as_dollars() + brought - spent).abs() < 0.03 * spent, "{} against {spent}", p.cost);
        (p, world.now, spent, edge.tally)
    };
    let (earth, rock) = (with(60.0), with(0.0));
    let cut = earth.0.survey.volumes.cut;
    assert!((cut - rock.0.survey.volumes.cut).abs() < 1e-6 * cut);
    assert!(earth.0.dug.earth > 0.99 * cut && rock.0.dug.rock > 0.9 * cut, "{:?} {:?}", earth.0.dug, rock.0.dug);
    assert!(rock.0.cost > earth.0.cost && rock.0.crew_days > 1.5 * earth.0.crew_days);
    assert!(rock.1 > earth.1 && rock.2 > earth.2);
    assert!((rock.3.rock - rock.0.dug.rock).abs() < 0.03 * rock.3.rock);
    assert!(rock.3.powder > 0.0 && earth.3.powder < 0.01 * rock.3.powder);
}

#[test]
fn a_split_leaves_each_part_what_stands_in_its_way() {
    let mut world = world(1);
    let edge = find_line(&mut world, ROCKY, rocky);
    let segment = world.track.edge(edge).unwrap().segment;
    let whole = world.track.edge(edge).unwrap().profile.between(0.0, segment.length).cut();
    let (first, second, _) = world.split_edge(edge, 480.0).unwrap();
    let cut = |id: EdgeId| {
        let e = world.track.edge(id).unwrap();
        e.profile.between(0.0, e.segment.length).cut()
    };
    assert!((cut(first) + cut(second) - whole).abs() < 1e-3 * whole);
    // There is no slope at the new end between them.
    assert_eq!(world.track.edge(first).unwrap().profile.end(End::B).cut(), 0.0);
    finish(&mut world);
    assert!(standing_on_worked_ground(&world, segment.point(500.0), 900.0).is_empty());
    let way = along(&world, &segment, (0.0, segment.length), world.rules.right_of_way);
    assert!(way.iter().all(|t| !t.is_tree() || t.stage.step() >= 2));
}
