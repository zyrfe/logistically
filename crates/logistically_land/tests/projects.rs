//! Track planned as a project: held until it is started, changed while it is only a plan,
//! priced as it will turn out, and built by the gangs it was given.
use logistically_core::{Conditions, GameTime, Money, Sky, Span, Steady};
use logistically_land::{
    Anchor, Attach, EdgeId, EdgeState, End, GangId, JobStatus, OutfitId, Planned, Problem, ProjectId, ProjectNews,
    ProjectState, Refusal, Rules, Tally, Warning, WorkPattern, World, alignment::direction,
};

fn sky() -> Steady {
    Steady::default()
}

/// A company with a number of gangs of forty, and money enough.
fn world(gangs: u32) -> World {
    let mut world = World::new(1870, 1870);
    world.rules = Rules::realistic();
    world.rules.spoil_limit = 1e9;
    world.company.crews = gangs;
    world.company.funds = Money::dollars(5e6);
    world.work_by_gangs();
    world
}

fn ids(world: &World) -> Vec<GangId> {
    world.gangs().iter().map(|g| g.id).collect()
}

/// Plans straight track on from a free end, in pieces, the cheapest way or the way with
/// the most to move. Returns the project, its edges and the end reached.
fn plan(world: &mut World, project: Option<ProjectId>, end: usize, pieces: usize, heavy: bool) -> (ProjectId, Vec<EdgeId>, Anchor) {
    let mut from = world.anchors()[end].anchor;
    let (mut project, mut edges) = (project, Vec::new());
    for _ in 0..pieces {
        let a = world.anchors().into_iter().find(|a| a.anchor == from).unwrap();
        let target = a.position + direction(a.heading) * 900.0;
        let lifts: &[f32] = if heavy { &[2.0, -2.0, 4.0, -4.0] } else { &[0.0, 4.0, -4.0, 8.0, -8.0, 12.0, -12.0] };
        let clean = lifts
            .iter()
            .filter_map(|lift| world.propose(from, target, *lift))
            .filter(|p| p.problems.is_empty());
        let by_work = |a: &logistically_land::Proposal, b: &logistically_land::Proposal| a.crew_days.total_cmp(&b.crew_days);
        let best = if heavy { clean.max_by(by_work) } else { clean.min_by(by_work) };
        let Planned { project: id, built } = world.plan_proposal(project, &best.expect("a clean survey")).unwrap();
        project = Some(id);
        edges.extend(built.edges);
        from = built.end.expect("a free end");
    }
    (project.unwrap(), edges, from)
}

fn run_until(world: &mut World, sky: &dyn Sky, done: impl Fn(&World) -> bool) {
    let start = world.now;
    while !done(world) {
        world.advance_under(world.now + Span::HOUR, sky);
        assert!(world.now < start + Span::days(3000), "never done: {:?}", world.jobs);
    }
}

fn finished(id: ProjectId) -> impl Fn(&World) -> bool {
    move |w| w.project(id).unwrap().state() == ProjectState::Finished
}

fn untouched(world: &World, edges: &[EdgeId]) -> bool {
    edges.iter().all(|e| world.track.edge(*e).unwrap().tally == Tally::default())
}

fn near(what: &str, a: f64, b: f64, share: f64, floor: f64) {
    assert!((a - b).abs() <= (share * a.abs().max(b.abs())).max(floor), "{what}: {a} against {b}");
}

#[test]
fn a_draft_is_in_the_graph_but_nobody_works_on_it() {
    let mut world = world(2);
    let (id, edges, _) = plan(&mut world, None, 0, 2, false);
    let project = world.project(id).unwrap();
    assert_eq!((project.name(), project.state(), project.pieces()), ("Project 1", ProjectState::Draft, &edges[..]));
    assert_eq!(world.project_of(edges[1]), Some(id));
    let gangs = ids(&world);
    assert!(!world.put_gang_on(gangs[0], edges[0]));
    assert!(world.railheads().is_empty());
    world.advance(world.now + Span::days(20));
    assert!(world.jobs.iter().all(|j| j.status == JobStatus::NotOrdered && !j.is_ordered() && j.project() == Some(id)));
    assert!(untouched(&world, &edges));
    // Nor does a forecast of what is on order include it.
    let forecast = world.forecast(world.now + Span::days(500), &sky());
    assert!(edges.iter().all(|e| forecast.job(*e).is_none_or(|j| j.finishes.is_none())));
    // It is planned track, but not track on order.
    let (drawn, ordered) = (world.track.lengths().0, world.lengths_ordered().0);
    let length: f64 = edges.iter().map(|e| world.track.edge(*e).unwrap().segment.length).sum();
    near("left out of what is on order", drawn - ordered, length, 1e-9, 1e-6);
    assert!(world.rename_project(id, "The camp line"));
    assert_eq!(world.project(id).unwrap().name(), "The camp line");
    assert!(!world.rename_project(ProjectId(99), "None"));
}

#[test]
fn bare_crews_leave_a_draft_alone_and_build_it_when_it_is_started() {
    let mut world = World::new(1870, 1870);
    world.company.crews = 2;
    world.company.funds = Money::dollars(1e6);
    world.rules.spoil_limit = 1e9;
    let (id, edges, _) = plan(&mut world, None, 0, 1, false);
    world.advance(world.now + Span::days(5));
    assert!(untouched(&world, &edges));
    let estimate = world.estimate(id, &sky()).unwrap();
    assert_eq!(estimate.warnings, []);
    let funds = world.company.funds;
    assert!(world.start_project(id, &sky()));
    run_until(&mut world, &sky(), finished(id));
    near("cost", estimate.cost().as_dollars(), (funds - world.company.funds).as_dollars(), 0.01, 1.0);
    let crews = world.company.crews;
    let (id, ..) = plan(&mut world, None, 0, 1, false);
    world.company.crews = 0;
    assert_eq!(world.estimate(id, &sky()).unwrap().warnings, [Warning::NoGang]);
    world.company.crews = crews;
}

#[test]
fn what_was_estimated_is_what_it_takes() {
    for (gangs, heavy) in [(1, false), (2, true), (3, true)] {
        let mut world = world(gangs);
        world.company.spoil = 500.0;
        let (id, edges, _) = plan(&mut world, None, 1, 3, heavy);
        let all = ids(&world);
        assert!(world.assign_gangs(id, &all));
        assert!(world.start_project(id, &sky()));
        let funds = world.company.funds;
        let said = world.project(id).unwrap().estimated().unwrap().clone();
        assert_eq!(said.warnings, []);
        assert_eq!(said.pieces.len(), edges.len());
        run_until(&mut world, &sky(), finished(id));
        let took = world.project_tally(id).unwrap();
        let (a, b) = (&said.total, &took);
        for (what, a, b, share, floor) in [
            ("man-hours", a.hours.total(), b.hours.total(), 0.003, 1.0),
            ("clearing hours", a.hours.clearing, b.hours.clearing, 0.02, 5.0),
            ("rock hours", a.hours.rock, b.hours.rock, 0.005, 20.0),
            ("earth", a.earth, b.earth, 0.005, 20.0),
            ("rock", a.rock, b.rock, 0.005, 20.0),
            ("fill", a.fill, b.fill, 0.005, 20.0),
            ("brought in", a.fill_brought, b.fill_brought, 0.005, 20.0),
            ("left over", a.spoil_left(), b.spoil_left(), 0.005, 20.0),
            ("cost", said.cost().as_dollars(), b.costs.total().as_dollars(), 0.003, 10.0),
        ] {
            near(what, a, b, share, floor);
        }
        // What is counted against the pieces is what the company paid.
        near("paid", (funds - world.company.funds).as_dollars(), took.costs.total().as_dollars(), 0.001, 1.0);
        let days = |t: GameTime| (t - said.made).as_days();
        near("days", days(said.finishes.unwrap()), days(world.now), 0.01, 0.5);
        // The balance adds up.
        let m = said.balance;
        near("fill", m.fill, m.fill_own + m.fill_on_hand + m.brought_in, 1e-6, 0.01);
        near("spoil", m.cut_earth + m.cut_rock + m.bored, m.fill_own + m.left_over, 1e-6, 0.01);
        near("price of fill", m.brought_in_cost.as_dollars(), m.brought_in * world.rules.borrow_cost, 0.001, 1.0);
        assert_eq!(m.on_hand_before, 500.0);
        assert!(m.fill_on_hand <= 500.0 + 1e-6);
        assert_eq!(world.take_project_news(), [ProjectNews::Started(id), ProjectNews::Finished(id)]);
        assert_eq!(world.take_project_news(), []);
        assert_eq!(world.project(id).unwrap().finished(), Some(world.now));
    }
}

#[test]
fn an_estimate_changes_nothing() {
    let mut world = world(1);
    let (id, edges, _) = plan(&mut world, None, 0, 2, true);
    let gangs = ids(&world);
    world.assign_gangs(id, &gangs);
    let (funds, version) = (world.company.funds, format!("{:?} {:?}", world.jobs, world.gangs()));
    let first = world.estimate(id, &sky()).unwrap();
    assert_eq!(world.estimate(id, &sky()).unwrap(), first);
    assert_eq!(world.company.funds, funds);
    assert_eq!(format!("{:?} {:?}", world.jobs, world.gangs()), version);
    assert!(untouched(&world, &edges));
    assert!(world.estimate(ProjectId(99), &sky()).is_none());
}

#[test]
fn lowering_the_line_trades_fill_for_cut() {
    let mut world = world(1);
    let (id, edges, _) = plan(&mut world, None, 0, 2, false);
    let node = world.track.edge(edges[0]).unwrap().b;
    let height = world.track.node(node).unwrap().height;
    let gangs = ids(&world);
    world.assign_gangs(id, &gangs);
    let before = world.estimate(id, &sky()).unwrap().balance;
    assert!(world.can_set_height(node));
    world.set_height(node, height - 1.5).unwrap();
    assert_eq!(world.track.node(node).unwrap().height, height - 1.5);
    assert_eq!(world.track.edge(edges[0]).unwrap().segment.h1, height - 1.5);
    assert_eq!(world.track.edge(edges[1]).unwrap().segment.h0, height - 1.5);
    let after = world.estimate(id, &sky()).unwrap().balance;
    assert!(after.cut_earth + after.cut_rock > before.cut_earth + before.cut_rock);
    assert!(after.fill < before.fill);
    world.set_height(node, height).unwrap();
    let back = world.estimate(id, &sky()).unwrap().balance;
    near("cut put back", back.cut_earth + back.cut_rock, before.cut_earth + before.cut_rock, 0.01, 5.0);

    // Too far, and it is as it was.
    let old = world.track.edge(edges[0]).unwrap().segment;
    let Err(Refusal::Problems(problems)) = world.set_height(node, height + 150.0) else { panic!("it was allowed") };
    assert!(problems.iter().any(|p| matches!(p, Problem::TooSteep { .. })), "{problems:?}");
    assert_eq!(world.track.edge(edges[0]).unwrap().segment, old);
    assert_eq!(world.track.node(node).unwrap().height, height);
    // Where it leaves open track the height is fixed.
    let start = world.track.edge(edges[0]).unwrap().a;
    assert!(!world.can_set_height(start));
    assert_eq!(world.set_height(start, 10.0), Err(Refusal::NotPlanned));
}

#[test]
fn pieces_come_out_of_a_draft_from_the_far_end() {
    let mut world = world(1);
    let (id, edges, _) = plan(&mut world, None, 0, 3, false);
    assert_eq!(world.remove_piece(edges[0]), Err(Refusal::HeldUp(edges[1..].to_vec())));
    assert_eq!(world.project(id).unwrap().pieces(), edges);
    assert_eq!(world.remove_piece(edges[2]), Ok(()));
    assert!(world.track.edge(edges[2]).is_none());
    assert_eq!(world.project(id).unwrap().pieces(), &edges[..2]);
    // The way it was undone before works on a draft too.
    world.cancel_last().unwrap();
    assert_eq!(world.project(id).unwrap().pieces(), &edges[..1]);
    // Track can be planned on from what is left.
    let first = world.track.edge(edges[0]).unwrap().b;
    let end = world.anchors().iter().position(|a| a.anchor.node == first).unwrap();
    let (same, more, _) = plan(&mut world, Some(id), end, 1, false);
    assert_eq!((same, world.project(id).unwrap().pieces().len()), (id, 2));
    // Another project hanging from it keeps it from being discarded.
    let far = world.track.edge(more[0]).unwrap().b;
    let end = world.anchors().iter().position(|a| a.anchor.node == far).unwrap();
    let (other, hanging, _) = plan(&mut world, None, end, 1, false);
    assert_eq!(world.discard_project(id), Err(Refusal::HeldUp(hanging)));
    assert_eq!(world.discard_project(other), Ok(()));
    assert_eq!(world.discard_project(id), Ok(()));
    assert!(world.jobs.is_empty() && world.projects.is_empty());
    assert_eq!(world.track.edges().count(), 1);
    assert_eq!(world.anchors().len(), 2);
}

#[test]
fn a_project_under_way_is_no_longer_a_plan() {
    let mut world = world(1);
    let (id, edges, _) = plan(&mut world, None, 0, 2, false);
    let gangs = ids(&world);
    world.assign_gangs(id, &gangs);
    let node = world.track.edge(edges[0]).unwrap().b;
    assert!(world.start_project(id, &sky()));
    assert!(!world.start_project(id, &sky()));
    assert!(!world.schedule_project(id, None));
    assert_eq!(world.remove_piece(edges[1]), Err(Refusal::NotPlanned));
    assert_eq!(world.set_height(node, 0.0), Err(Refusal::NotPlanned));
    assert_eq!(world.discard_project(id), Err(Refusal::NotPlanned));
    let empty = world.new_project();
    assert!(!world.start_project(empty, &sky()), "there is nothing in it");
}

#[test]
fn a_project_starts_by_itself_at_its_time() {
    let mut world = world(1);
    let (id, edges, _) = plan(&mut world, None, 0, 1, false);
    let gangs = ids(&world);
    world.assign_gangs(id, &gangs);
    let at = GameTime(0) + Span::days(9);
    assert!(world.schedule_project(id, Some(at)));
    let said = world.estimate(id, &sky()).unwrap();
    assert!(said.starts.unwrap() >= at);
    world.advance(at);
    assert!(untouched(&world, &edges));
    assert_eq!(world.project(id).unwrap().state(), ProjectState::Scheduled(at));
    world.advance(at + Span::HOUR);
    let project = world.project(id).unwrap();
    assert_eq!((project.state(), project.started()), (ProjectState::UnderWay, Some(at)));
    assert!(project.estimated().is_some());
    run_until(&mut world, &sky(), finished(id));
    near("finish", (said.finishes.unwrap() - at).as_days(), (world.now - at).as_days(), 0.005, 0.25);

    // A time can be taken back.
    let (later, edges, _) = plan(&mut world, None, 0, 1, false);
    let soon = world.now + Span::days(1);
    assert!(world.schedule_project(later, Some(soon)) && world.schedule_project(later, None));
    world.advance(soon + Span::days(3));
    assert_eq!(world.project(later).unwrap().state(), ProjectState::Draft);
    assert!(untouched(&world, &edges));
}

#[test]
fn only_the_gangs_given_to_a_project_work_on_it() {
    let mut world = world(3);
    let gangs = ids(&world);
    let (id, edges, _) = plan(&mut world, None, 0, 2, true);
    world.assign_gangs(id, &gangs[1..2]);
    assert!(!world.assign_gangs(id, &[GangId(99)]));
    assert_eq!(world.project(id).unwrap().gangs(), &gangs[1..2]);
    assert!(world.start_project(id, &sky()));
    assert!(!world.put_gang_on(gangs[0], edges[0]));
    let at = |w: &World, g: usize| w.gang(gangs[g]).unwrap().at();
    for _ in 0..14 * 24 {
        world.advance(world.now + Span::HOUR);
        assert_eq!((at(&world, 0), at(&world, 2)), (None, None));
    }
    assert!(!untouched(&world, &edges));
    // Handed over while under way.
    assert!(world.assign_gangs(id, &[gangs[0], gangs[2]]));
    world.advance(world.now + Span::days(3));
    assert_eq!(at(&world, 1), None);
    assert!(at(&world, 0).is_some() && at(&world, 2).is_some());
    run_until(&mut world, &sky(), finished(id));
}

#[test]
fn a_project_goes_ahead_of_what_its_gangs_had_to_do() {
    let mut world = world(1);
    let gang = ids(&world)[0];
    // Ordered the old way at one end of the line, and planned at the other.
    let a = &world.anchors()[0];
    let (from, target) = (a.anchor, a.position + direction(a.heading) * 900.0);
    let p = [0.0f32, 4.0, -4.0, 8.0].into_iter().filter_map(|l| world.propose(from, target, l)).find(|p| p.problems.is_empty());
    let old = world.commit_proposal(&p.unwrap()).unwrap().edges[0];
    let other_end = world.track.edges().next().unwrap().1.a;
    let end = world.anchors().iter().position(|a| {
        a.anchor.node == other_end || world.track.node(a.anchor.node).unwrap().edge_count() == 1 && world.track.edges().all(|(id, e)| id != old || (e.a != a.anchor.node && e.b != a.anchor.node))
    });
    let (id, edges, _) = plan(&mut world, None, end.unwrap(), 2, false);
    assert!(world.set_gang_queue(gang, &[old]));
    world.assign_gangs(id, &[gang]);
    world.advance(GameTime(0) + Span::hours(12));
    let said = world.estimate(id, &sky()).unwrap();
    assert_eq!(said.other_work.len(), 1);
    assert_eq!(said.other_work[0].jobs, [old]);
    world.start_project(id, &sky());
    run_until(&mut world, &sky(), finished(id));
    assert!(!world.track.edge(old).unwrap().is_open());
    assert!(edges.iter().all(|e| world.track.edge(*e).unwrap().is_open()));
    near("finish", (said.finishes.unwrap() - said.made).as_days(), (world.now - said.made).as_days(), 0.005, 0.25);
    run_until(&mut world, &sky(), |w| w.jobs.is_empty());
}

#[test]
fn a_split_piece_stays_in_its_project() {
    let mut world = world(1);
    let (id, edges, _) = plan(&mut world, None, 0, 2, false);
    let (first, second, _) = world.split_edge(edges[0], 400.0).unwrap();
    assert_eq!(world.project(id).unwrap().pieces(), [first, second, edges[1]]);
    assert!(world.jobs.iter().all(|j| j.project() == Some(id) && !j.is_ordered()));
    // A branch from the middle of a planned piece splits it as well.
    let segment = world.track.edge(second).unwrap().segment;
    let side = segment.point(200.0) + direction(segment.heading + 0.4) * 600.0;
    let branch = [0.0f32, 3.0, -3.0, 6.0, -6.0]
        .into_iter()
        .filter_map(|lift| world.propose_from(Attach::Along { edge: second, at: 200.0, toward: End::B }, side, lift))
        .find(|p| p.problems.is_empty())
        .expect("a branch");
    world.plan_proposal(Some(id), &branch).unwrap();
    assert_eq!(world.project(id).unwrap().pieces().len(), 5);
    let gangs = ids(&world);
    world.assign_gangs(id, &gangs);
    let said = world.estimate(id, &sky()).unwrap();
    assert_eq!(said.total.turnouts, 1);
    world.start_project(id, &sky());
    // And once it is under way.
    world.advance(world.now + Span::days(4));
    let last = edges[1];
    world.split_edge(last, 300.0).unwrap();
    run_until(&mut world, &sky(), finished(id));
    let took = world.project_tally(id).unwrap();
    assert_eq!(world.project(id).unwrap().pieces().len(), 6);
    assert_eq!(took.turnouts, 1);
    near("man-hours", said.total.hours.total(), took.hours.total(), 0.03, 1.0);
    near("cost", said.cost().as_dollars(), took.costs.total().as_dollars(), 0.03, 1.0);
    assert!(world.jobs.is_empty());
}

#[test]
fn removing_a_branch_takes_its_switch_with_it() {
    let mut world = world(1);
    let (id, edges, _) = plan(&mut world, None, 0, 1, false);
    let segment = world.track.edge(edges[0]).unwrap().segment;
    let side = segment.point(300.0) + direction(segment.heading + 0.4) * 600.0;
    let branch = [0.0f32, 3.0, -3.0, 6.0, -6.0]
        .into_iter()
        .filter_map(|lift| world.propose_from(Attach::Along { edge: edges[0], at: 300.0, toward: End::B }, side, lift))
        .find(|p| p.problems.is_empty())
        .expect("a branch");
    let built = world.plan_proposal(Some(id), &branch).unwrap().built;
    let turnouts = |w: &World| w.estimate(id, &sky()).unwrap().total.turnouts;
    assert_eq!(turnouts(&world), 1);
    let through = *world.project(id).unwrap().pieces().iter().find(|e| **e != edges[0] && !built.edges.contains(e)).unwrap();
    // Without the way straight on, the branch is the only way and has no switch.
    let mut other = world.sketch();
    other.remove_piece(through).unwrap();
    assert_eq!(turnouts(&other), 0);
    world.remove_piece(built.edges[0]).unwrap();
    assert_eq!(turnouts(&world), 0);
}

#[test]
fn a_projects_own_hours_are_kept() {
    let days = |pattern: Option<WorkPattern>| {
        let mut world = world(1);
        let (id, ..) = plan(&mut world, None, 0, 2, false);
        let gangs = ids(&world);
        world.assign_gangs(id, &gangs);
        assert!(world.set_project_pattern(id, pattern));
        assert_eq!(world.project(id).unwrap().pattern(), pattern);
        let said = world.estimate(id, &sky()).unwrap();
        world.start_project(id, &sky());
        run_until(&mut world, &sky(), finished(id));
        let days = (world.now - said.made).as_days();
        near("finish", (said.finishes.unwrap() - said.made).as_days(), days, 0.005, 0.25);
        (days, said.total.costs.premiums)
    };
    let (usual, late) = (days(None), days(Some(WorkPattern::ROUND_THE_CLOCK)));
    assert!(late.0 < 0.6 * usual.0, "{} against {}", late.0, usual.0);
    assert!(late.1 > usual.1);
}

#[test]
fn an_estimate_says_what_is_wrong() {
    let mut world = world(1);
    let gangs = ids(&world);
    let (id, edges, _) = plan(&mut world, None, 0, 1, true);
    let of = |w: &World, id| w.estimate(id, &sky()).unwrap();
    // Nobody to do it: priced as if there were, with no dates.
    let e = of(&world, id);
    assert_eq!(e.warnings, [Warning::NoGang]);
    assert_eq!((e.starts, e.finishes), (None, None));
    assert!(e.cost() > Money::ZERO && e.length > 800.0);
    world.assign_gangs(id, &gangs);
    let priced = of(&world, id);
    assert_eq!(priced.warnings, []);
    near("alone", e.cost().as_dollars(), priced.cost().as_dollars(), 0.005, 1.0);
    // It leads from another draft.
    let far = world.track.edge(edges[0]).unwrap().b;
    let end = world.anchors().iter().position(|a| a.anchor.node == far).unwrap();
    let (next, ..) = plan(&mut world, None, end, 1, false);
    world.assign_gangs(next, &gangs);
    let e = of(&world, next);
    assert_eq!((e.warnings, e.finishes), (vec![Warning::NoAccess], None));
    // Too little money, by how much.
    let funds = std::mem::replace(&mut world.company.funds, Money::dollars(100.0));
    let short = of(&world, id);
    assert_eq!(short.warnings, [Warning::ShortOfFunds(short.cost() - Money::dollars(100.0))]);
    world.company.funds = funds;
    // Nowhere to put the spoil.
    world.rules.spoil_limit = 100.0;
    let e = of(&world, id);
    if e.balance.most_on_hand > 100.0 {
        assert!(e.balance.must_tip);
        assert!(e.warnings.iter().any(|w| matches!(w, Warning::TooMuchSpoil { most } if *most > 100.0)), "{:?}", e.warnings);
    } else {
        panic!("a line that leaves no spoil: {:?}", e.balance);
    }
    world.rules.spoil_limit = 1e9;
    // Longer than it will look ahead.
    world.rules.estimate_days = 3;
    assert!(of(&world, id).warnings.contains(&Warning::TooLong));
}

#[test]
fn a_better_outfit_brings_the_finish_forward() {
    let mut world = world(1);
    let gang = ids(&world)[0];
    let (id, ..) = plan(&mut world, None, 0, 2, true);
    world.assign_gangs(id, &[gang]);
    let before = world.estimate(id, &sky()).unwrap();
    world.outfit_gang(gang, logistically_land::OutfitId(1)).unwrap();
    let after = world.estimate(id, &sky()).unwrap();
    assert!(after.finishes.unwrap() < before.finishes.unwrap());
    assert!(after.total.hours.total() < before.total.hours.total());
}

#[test]
fn a_disbanded_gang_leaves_its_projects() {
    let mut world = world(2);
    let gangs = ids(&world);
    let (id, ..) = plan(&mut world, None, 0, 1, false);
    world.assign_gangs(id, &gangs);
    world.disband_gang(gangs[0]);
    assert_eq!(world.project(id).unwrap().gangs(), &gangs[1..]);
}

#[test]
fn weather_moves_the_finish_and_is_paid_for() {
    let frozen = Steady(Conditions { frozen: true, temperature: -10.0, ..Conditions::FAIR });
    let mut world = world(1);
    let (id, edges, _) = plan(&mut world, None, 0, 1, true);
    let gangs = ids(&world);
    world.assign_gangs(id, &gangs);
    let fair = world.estimate(id, &sky()).unwrap();
    let cold = world.estimate(id, &frozen).unwrap();
    assert!(cold.finishes.is_none_or(|t| t > fair.finishes.unwrap()), "{:?}", cold.finishes);
    world.start_project(id, &frozen);
    if cold.finishes.is_some() {
        run_until(&mut world, &frozen, finished(id));
        near("cost", cold.cost().as_dollars(), world.project_tally(id).unwrap().costs.total().as_dollars(), 0.005, 0.25);
    }
    assert!(edges.iter().all(|e| world.track.edge(*e).unwrap().state != EdgeState::Open || cold.finishes.is_some()));
}

#[test]
fn a_project_nobody_is_on_does_not_start() {
    let mut world = world(2);
    let gangs = ids(&world);
    let (id, edges, _) = plan(&mut world, None, 0, 1, false);
    assert_eq!(world.estimate(id, &sky()).unwrap().warnings, [Warning::NoGang]);
    assert!(!world.start_project(id, &sky()), "no gang is assigned");
    assert_eq!(world.project(id).unwrap().state(), ProjectState::Draft);
    // Nor does the clock start it: it waits, still set down for its day.
    let at = world.now + Span::days(1);
    assert!(world.schedule_project(id, Some(at)));
    world.advance(world.now + Span::days(3));
    assert_eq!(world.project(id).unwrap().state(), ProjectState::Scheduled(at));
    assert!(untouched(&world, &edges));
    // With a gang on it, it goes at the next hour.
    assert!(world.assign_gangs(id, &gangs[..1]));
    world.advance(world.now + Span::days(1));
    assert_eq!(world.project(id).unwrap().state(), ProjectState::UnderWay);
}

#[test]
fn gangs_and_outfits_are_bought_with_money_in_hand() {
    let mut world = world(1);
    let gang = ids(&world)[0];
    let labour = world.rules.labour.clone().unwrap();
    let (place, dear) = labour.outfits.iter().enumerate().find(|(_, o)| o.price > 0.0).expect("an outfit that costs something");
    let (better, dear) = (OutfitId(place), *dear);
    world.company.funds = Money::dollars(dear.price - 1.0);
    assert_eq!(world.outfit_gang(gang, better), None);
    assert_eq!(world.gang(gang).unwrap().outfit(), OutfitId(0), "it keeps what it had");
    world.company.funds = Money::dollars(f64::from(labour.gang_men) * labour.hire_cost - 1.0);
    let funds = world.company.funds;
    assert_eq!(world.hire_gang(labour.gang_men), None);
    assert_eq!((world.gangs().len(), world.company.funds), (1, funds));
    world.company.funds = Money::dollars(dear.price + f64::from(labour.gang_men) * labour.hire_cost);
    assert_eq!(world.outfit_gang(gang, better), Some(Money::dollars(dear.price)));
    assert!(world.hire_gang(labour.gang_men).is_some());
    assert_eq!(world.company.funds, Money::ZERO);
}

/// Trees still standing untouched within the cleared way of open track that is on the
/// ground: there should be none.
fn standing_in_the_way(world: &World) -> Vec<String> {
    let mut found = Vec::new();
    for (id, edge) in world.track.edges().filter(|(_, e)| e.state == EdgeState::Open) {
        let segment = edge.segment;
        for thing in world.cover.along(&world.terrain, &segment, (0.0, segment.length), world.rules.right_of_way) {
            let s = segment.project(thing.at).0;
            let away = segment.point(s).distance(thing.at);
            let covered = edge.structures.iter().any(|st| st.from <= s && s <= st.to);
            if thing.is_tree() && thing.stage.is_untouched() && away <= world.rules.right_of_way && !covered {
                found.push(format!("{id:?} at {s:.0} of {:.0} m, {away:.1} m off: {thing:?}", segment.length));
            }
        }
    }
    found
}

#[test]
fn no_tree_is_left_standing_in_the_way_of_a_project() {
    for (gangs, lowered) in [(1, false), (2, false), (2, true)] {
        let mut world = world(gangs);
        let (id, edges, _) = plan(&mut world, None, 0, 4, false);
        if lowered {
            let node = world.track.edge(edges[1]).unwrap().node(End::B);
            let height = world.track.node(node).unwrap().height;
            world.set_height(node, height - 3.0).ok();
        }
        let all = ids(&world);
        world.assign_gangs(id, &all);
        assert!(world.start_project(id, &sky()));
        run_until(&mut world, &sky(), finished(id));
        let found = standing_in_the_way(&world);
        assert!(found.is_empty(), "{gangs} gangs, lowered {lowered}: {} standing:\n{}", found.len(), found.join("\n"));
    }
}
