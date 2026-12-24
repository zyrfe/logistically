//! Bridges, tunnels and construction supplies: lines across rivers and through ridges,
//! the limits on them, splitting track beside them, and a railhead that waits for rails.
use glam::DVec2;
use logistically_core::{GameTime, SEA_LEVEL, Span};
use logistically_land::{
    Anchor, Attach, EdgeId, EdgeState, End, Event, JobStatus, Material, Problem, Proposal, Segment, Side,
    StructureKind, Survey, TrackGraph, World, alignment::direction,
};

/// A world rebuilt round a made-up site: level ground at `level` with `profile` added,
/// in a frame along the company's first stretch of track (`along` from its start,
/// `aside` to the left), and that stretch laid level at `level` from 0 to 400 m along.
struct Site {
    world: World,
    origin: DVec2,
    heading: f64,
}

impl Site {
    fn new(level: f32, length: f64, profile: impl Fn(f64, f64) -> f32) -> Site {
        let world = World::new(1870, 1870);
        let (_, edge) = world.track.edges().next().unwrap();
        let (origin, heading) = (edge.segment.start, edge.segment.heading);
        let mut site = Site { world, origin, heading };
        let cell = f64::from(logistically_land::CELL);
        let corners = [site.at(-60.0, -160.0), site.at(-60.0, 160.0), site.at(length, -160.0), site.at(length, 160.0)];
        let low = corners.iter().fold(DVec2::splat(f64::INFINITY), |a, b| a.min(*b));
        let high = corners.iter().fold(DVec2::splat(f64::NEG_INFINITY), |a, b| a.max(*b));
        let mut heights = Vec::new();
        for iz in (low.y / cell).floor() as i32..=(high.y / cell).ceil() as i32 {
            for ix in (low.x / cell).floor() as i32..=(high.x / cell).ceil() as i32 {
                let p = DVec2::new(f64::from(ix), f64::from(iz)) * cell;
                let (along, aside) = site.frame(p);
                if (-60.0..=length).contains(&along) && aside.abs() <= 160.0 {
                    heights.push((ix, iz, level + profile(along, aside)));
                }
            }
        }
        for (ix, iz, height) in heights {
            site.world.terrain.set_sample(ix, iz, height);
        }
        site.world.terrain.take_changes();
        let mut track = TrackGraph::default();
        let start = track.add_node(origin, level, heading);
        let segment = Segment::straight(origin, site.at(400.0, 0.0)).with_heights(level, level);
        track.extend(start, Side::Forward, segment, Survey::default(), EdgeState::Open);
        site.world.track = track;
        site
    }

    fn at(&self, along: f64, aside: f64) -> DVec2 {
        let forward = direction(self.heading);
        let left = DVec2::new(-forward.y, forward.x);
        self.origin + forward * along + left * aside
    }

    fn frame(&self, p: DVec2) -> (f64, f64) {
        let forward = direction(self.heading);
        let left = DVec2::new(-forward.y, forward.x);
        ((p - self.origin).dot(forward), (p - self.origin).dot(left))
    }

    /// The free end of track nearest a point along the line.
    fn end_near(&self, along: f64) -> Anchor {
        self.world
            .anchors()
            .into_iter()
            .min_by(|a, b| {
                let p = self.at(along, 0.0);
                (a.position - p).length().total_cmp(&(b.position - p).length())
            })
            .unwrap()
            .anchor
    }

    fn propose_to(&self, from: f64, to: f64, lift: f32) -> (Anchor, Proposal) {
        let anchor = self.end_near(from);
        let proposal = self.world.propose(anchor, self.at(to, 0.0), lift).unwrap();
        (anchor, proposal)
    }

    /// Samples on the ground within a stretch of the line, as (index, height).
    fn samples(&self, along: (f64, f64), aside: f64) -> Vec<((i32, i32), f32)> {
        let cell = f64::from(logistically_land::CELL);
        let mut found = Vec::new();
        let mut a = along.0;
        while a <= along.1 {
            let mut s = -aside;
            while s <= aside {
                let p = self.at(a, s);
                let index = ((p.x / cell).round() as i32, (p.y / cell).round() as i32);
                found.push((index, self.world.terrain.sample(index.0, index.1)));
                s += 2.0;
            }
            a += 2.0;
        }
        found
    }
}

/// Runs the world until every edge is open, tipping spoil as it piles up.
fn build_everything(world: &mut World, days: i64) {
    let start = world.now;
    for day in 1..=days {
        world.advance(start + Span::days(day));
        while world.company.spoil > world.rules.spoil_limit / 2.0 {
            let side = world.home + DVec2::new(3000.0, 3000.0);
            if world.tip_spoil(side) <= 0.0 {
                break;
            }
        }
        if world.track.edges().all(|(_, e)| e.is_open()) {
            return;
        }
    }
    let states: Vec<_> = world.track.edges().map(|(id, e)| (id, e.state)).collect();
    panic!("not everything opened: {states:?}, jobs {:?}", world.jobs);
}

fn last_edge(world: &World) -> EdgeId {
    world.track.edges().last().unwrap().0
}

/// A plain four metres above the sea with a river 60 m wide, its bed three metres
/// below the sea, from 700 to 760 m along.
fn river() -> Site {
    Site::new(4.0, 1300.0, |along, _| if (700.0..=760.0).contains(&along) { -7.0 } else { 0.0 })
}

#[test]
fn a_line_across_a_river_goes_on_a_trestle_and_leaves_the_water_alone() {
    let mut site = river();
    let (anchor, proposal) = site.propose_to(400.0, 1100.0, 0.0);
    assert!(proposal.problems.is_empty(), "{:?}", proposal.problems);
    assert_eq!(proposal.structures.len(), 1, "{:?}", proposal.structures);
    let quote = proposal.structures[0];
    let trestle = quote.structure;
    assert_eq!(trestle.kind, StructureKind::Trestle);
    assert!(trestle.water);
    // It reaches dry ground each side of the river, which is 300 to 360 m along the piece.
    let margin = site.world.rules.water_margin;
    assert!(trestle.from <= 300.0 - margin + 2.0 && trestle.from > 300.0 - margin - 3.0, "{trestle:?}");
    assert!(trestle.to >= 360.0 + margin - 2.0 && trestle.to < 360.0 + margin + 3.0, "{trestle:?}");
    assert!((trestle.height - 7.0).abs() < 0.1, "{trestle:?}");
    // The proposal says what it costs, and counts it in the whole.
    assert!(quote.cost.as_dollars() > 0.0 && quote.timber > 0.0 && quote.crew_days > 0.0);
    assert!(proposal.cost > quote.cost);
    assert!(proposal.materials.timber > 0.0);

    let before = site.samples((trestle.from + 403.0, trestle.to + 397.0), 40.0);
    let (edge, _) = site.world.commit(anchor, &proposal).unwrap();
    assert_eq!(site.world.track.edge(edge).unwrap().structures, vec![trestle]);
    build_everything(&mut site.world, 400);

    // Not a sample under the trestle, wet or dry, was touched. (The made-up site is all
    // marked as worked ground already, so only the heights tell.)
    for (index, height) in before {
        assert_eq!(site.world.terrain.sample(index.0, index.1), height, "{index:?}");
    }
    // The river is still a river, and the ground beside it graded to the formation.
    let middle = site.at(730.0, 0.0);
    assert!(site.world.terrain.height_at(middle.x, middle.y) < SEA_LEVEL);
    let bank = site.at(600.0, 0.0);
    assert!((site.world.terrain.height_at(bank.x, bank.y) - 4.0).abs() < 0.05);

    // The bents stand on the river bed, about a deck's length apart.
    let edge = site.world.track.edge(edge).unwrap();
    assert!(edge.on_ground(100.0) && !edge.on_ground(330.0));
    let bents = site.world.bents(last_edge(&site.world));
    let spans = (trestle.length() / site.world.rules.bent_spacing).round() as usize;
    assert_eq!(bents.len(), spans - 1);
    let wet = bents.iter().find(|b| (b.at - 330.0).abs() < 6.0).unwrap();
    assert!((wet.ground + 3.0).abs() < 0.05 && (wet.height() - 7.0).abs() < 0.05, "{wet:?}");
}

#[test]
fn a_line_through_a_ridge_goes_in_a_tunnel_and_leaves_the_hill_above_alone() {
    // A ridge 60 m high, with sides of one in one, from 700 to 1000 m along.
    let ridge = |along: f64, _: f64| -> f32 {
        let rise = (along - 700.0).min(1000.0 - along).clamp(0.0, 60.0);
        rise as f32
    };
    let level = 50.0;
    let mut site = Site::new(level, 1400.0, ridge);
    let (anchor, proposal) = site.propose_to(400.0, 1300.0, 0.0);
    assert!(proposal.problems.is_empty(), "{:?}", proposal.problems);
    assert_eq!(proposal.structures.len(), 1, "{:?}", proposal.structures);
    let quote = proposal.structures[0];
    let tunnel = quote.structure;
    assert_eq!(tunnel.kind, StructureKind::Tunnel);
    // Where the ridge stands more than the threshold above the line: 324 to 576 m along.
    let below = f64::from(site.world.rules.tunnel_below);
    assert!((tunnel.from - (300.0 + below)).abs() < 2.0, "{tunnel:?}");
    assert!((tunnel.to - (600.0 - below)).abs() < 2.0, "{tunnel:?}");
    assert!((tunnel.height - 60.0).abs() < 0.1);
    let bore = tunnel.length() * site.world.rules.bore_area;
    assert!((quote.bore - bore).abs() < 1e-6);
    // The cuttings up to the portals are no deeper than the threshold, give or take
    // the two metres between survey samples on a one-in-one slope.
    assert!(proposal.survey.max_cut <= site.world.rules.tunnel_below + 2.0, "{:?}", proposal.survey);

    let above = site.samples((tunnel.from + 403.0, tunnel.to + 397.0), 40.0);
    let (edge, _) = site.world.commit(anchor, &proposal).unwrap();
    build_everything(&mut site.world, 800);

    for (index, height) in above {
        assert_eq!(site.world.terrain.sample(index.0, index.1), height, "{index:?}");
    }
    // The spoil from the bore is counted, on the edge and for the company.
    let built = site.world.track.edge(edge).unwrap();
    assert!((built.bored - bore).abs() < 1e-6 * bore, "{} vs {bore}", built.bored);
    assert!((site.world.company.bored - bore).abs() < 1e-6 * bore);
    assert!(site.world.company.cut > 0.0, "the approaches are cuttings");
    // The cutting runs at formation level right up to each portal.
    for along in [700.0 + below - 4.0, 1000.0 - below + 4.0] {
        let p = site.at(along, 0.0);
        assert!((site.world.terrain.height_at(p.x, p.y) - level).abs() < 0.05, "{along}");
    }
    let portals = site.world.portals(edge);
    assert_eq!(portals.len(), 2);
    assert!((portals[0].at - tunnel.from).abs() < 1e-9 && (portals[1].at - tunnel.to).abs() < 1e-9);
}

#[test]
fn bridges_and_tunnels_beyond_the_limits_are_refused() {
    // A gorge too deep for any trestle.
    let site = Site::new(60.0, 1200.0, |along, _| if (700.0..=800.0).contains(&along) { -50.0 } else { 0.0 });
    let (anchor, proposal) = site.propose_to(400.0, 1100.0, 0.0);
    assert!(
        proposal.problems.iter().any(|p| matches!(p, Problem::TrestleTooHigh { height } if *height > 49.0)),
        "{:?}",
        proposal.problems
    );
    let mut world = site.world;
    assert!(world.commit(anchor, &proposal).is_none());

    // A valley too wide for one trestle.
    let mut site = Site::new(60.0, 1200.0, |along, _| if (700.0..=800.0).contains(&along) { -20.0 } else { 0.0 });
    site.world.rules.max_trestle_length = 80.0;
    let (_, proposal) = site.propose_to(400.0, 1100.0, 0.0);
    assert!(
        proposal.problems.iter().any(|p| matches!(p, Problem::TrestleTooLong { .. })),
        "{:?}",
        proposal.problems
    );

    // A ridge too broad for one tunnel.
    let mut site = Site::new(60.0, 1200.0, |along, _| if (700.0..=800.0).contains(&along) { 40.0 } else { 0.0 });
    site.world.rules.max_tunnel_length = 80.0;
    let (_, proposal) = site.propose_to(400.0, 1100.0, 0.0);
    assert!(
        proposal.problems.iter().any(|p| matches!(p, Problem::TunnelTooLong { .. })),
        "{:?}",
        proposal.problems
    );
}

#[test]
fn a_trestle_carried_on_from_track_already_there_counts_its_whole_length() {
    // A valley 20 m deep and 700 m wide, from 600 to 1300 m along.
    let mut site = Site::new(60.0, 1600.0, |along, _| if (600.0..=1300.0).contains(&along) { -20.0 } else { 0.0 });
    // Out to the middle of it, lifted to stay level: 300 m of trestle.
    let (anchor, first) = site.propose_to(400.0, 900.0, 20.0);
    assert!(first.problems.is_empty(), "{:?}", first.problems);
    assert!((first.structures[0].structure.length() - 300.0).abs() < 3.0);
    let (_, next) = site.world.commit(anchor, &first).unwrap();
    // On across: 400 m more of it, 700 m in all, beyond the longest trestle.
    let onward = site.world.propose(next, site.at(1500.0, 0.0), 0.0).unwrap();
    let longest = site.world.rules.max_trestle_length;
    assert!(onward.structures[0].structure.length() < longest);
    assert!(
        onward.problems.iter().any(|p| matches!(p, Problem::TrestleTooLong { length } if (*length - 700.0).abs() < 6.0)),
        "{:?}",
        onward.problems
    );
}

#[test]
fn an_edge_with_a_bridge_splits_beside_it_and_not_on_it() {
    let mut site = river();
    let (anchor, proposal) = site.propose_to(400.0, 1100.0, 0.0);
    let trestle = proposal.structures[0].structure;
    let (edge, _) = site.world.commit(anchor, &proposal).unwrap();

    // On the trestle, or too near it, is refused, and so is a branch from there.
    let middle = (trestle.from + trestle.to) / 2.0;
    assert!(site.world.split_edge(edge, middle).is_none());
    assert!(site.world.split_edge(edge, trestle.from - 1.0).is_none());
    let branch = site.world.propose_from(Attach::Along { edge, at: middle, toward: End::B }, site.at(900.0, 120.0), 0.0);
    assert!(branch.unwrap().problems.contains(&Problem::OnStructure));

    // Beside it, before: the trestle goes with the far part, measured from its new start.
    let (first, second, _) = site.world.split_edge(edge, 100.0).unwrap();
    assert!(site.world.track.edge(first).unwrap().structures.is_empty());
    let moved = &site.world.track.edge(second).unwrap().structures;
    assert_eq!(moved.len(), 1);
    assert!((moved[0].from - (trestle.from - 100.0)).abs() < 1e-9 && (moved[0].to - (trestle.to - 100.0)).abs() < 1e-9);
    // Beside it, after: it stays with the near part.
    let at = trestle.to - 100.0 + 50.0;
    let (near, far, _) = site.world.split_edge(second, at).unwrap();
    assert_eq!(site.world.track.edge(near).unwrap().structures.len(), 1);
    assert!(site.world.track.edge(far).unwrap().structures.is_empty());

    // And it is all still built as surveyed.
    build_everything(&mut site.world, 400);
    let p = site.at(730.0, 0.0);
    assert!(site.world.terrain.height_at(p.x, p.y) < SEA_LEVEL);
}

/// A level plain and a line 500 m on along it, ordered with supplies switched on.
fn supplied_line() -> (Site, EdgeId, f64) {
    let mut site = Site::new(30.0, 1200.0, |_, _| 0.0);
    site.world.rules.supply_materials = true;
    let (anchor, proposal) = site.propose_to(400.0, 900.0, 0.0);
    assert!(proposal.problems.is_empty(), "{:?}", proposal.problems);
    let length = proposal.segment.length;
    let (edge, _) = site.world.commit(anchor, &proposal).unwrap();
    (site, edge, length)
}

#[test]
fn with_supplies_on_the_railhead_waits_for_rails_and_goes_on_when_they_come() {
    let (mut site, edge, length) = supplied_line();
    let world = &mut site.world;
    let rules = world.rules.clone();
    let heads = world.railheads();
    assert_eq!(heads.len(), 1);
    assert!(heads[0].node.is_some(), "open track reaches it");
    assert!((heads[0].needed.rail - length * rules.rail_per_metre).abs() < 1e-9);
    assert!((heads[0].needed.sleepers - length * rules.sleepers_per_metre).abs() < 1e-6);
    assert_eq!(heads[0].needed.timber, 0.0);

    // All the sleepers, but rails for only 200 m. A delivery beyond the need is not taken.
    let sleepers = heads[0].needed.sleepers;
    assert!((world.deliver(edge, Material::Sleepers, sleepers + 500.0) - sleepers).abs() < 1e-9);
    let rails = 200.0 * rules.rail_per_metre;
    assert!((world.deliver(edge, Material::Rail, rails) - rails).abs() < 1e-12);

    world.advance(GameTime(0) + Span::days(30));
    let job = &world.jobs[0];
    assert_eq!(job.status, JobStatus::NoMaterials(Material::Rail));
    assert!(world.events.contains(&Event::Stalled { edge, wants: Material::Rail }));
    let EdgeState::Building { progress, .. } = world.track.edge(edge).unwrap().state else {
        panic!("not started");
    };
    assert!((progress - 200.0).abs() < 1e-6, "laid {progress} m");
    // The crew graded on ahead of the railhead.
    assert!(job.graded() > progress + 100.0, "graded {}", job.graded());
    assert!(job.stock().rail < 1e-9);
    assert!(world.railheads()[0].wanted().rail > 0.0);

    // The rest of the rails come, and the line is finished.
    let wanted = world.railheads()[0].wanted();
    world.deliver(edge, Material::Rail, wanted.rail);
    world.advance(GameTime(0) + Span::days(31));
    assert!(world.events.contains(&Event::Resumed(edge)));
    build_everything(world, 200);
    // It used what the rules say, and nothing was left over.
    assert!((world.company.used.rail - length * rules.rail_per_metre).abs() < 1e-6);
    assert!((world.company.used.sleepers - length * rules.sleepers_per_metre).abs() < 1e-6);
    assert!(world.surplus.is_empty(), "{:?}", world.surplus);
}

#[test]
fn with_supplies_on_a_trestle_takes_the_timber_the_rules_say() {
    let mut site = river();
    site.world.rules.supply_materials = true;
    let (anchor, proposal) = site.propose_to(400.0, 1100.0, 0.0);
    let (edge, _) = site.world.commit(anchor, &proposal).unwrap();
    let world = &mut site.world;
    let needed = world.materials_needed(edge).unwrap();
    assert!((needed.timber - proposal.materials.timber).abs() < 1e-9);
    let trestle = proposal.structures[0].structure;
    let rules = &world.rules;
    let per_metre = rules.trestle_timber + rules.trestle_timber_per_height * f64::from(trestle.mean_height);
    assert!((needed.timber - per_metre * trestle.length()).abs() < 1e-9);

    // Without timber the railhead stops at the river.
    world.deliver(edge, Material::Rail, needed.rail);
    world.deliver(edge, Material::Sleepers, needed.sleepers);
    world.advance(GameTime(0) + Span::days(60));
    assert_eq!(world.jobs[0].status, JobStatus::NoMaterials(Material::Timber));
    let EdgeState::Building { progress, .. } = world.track.edge(edge).unwrap().state else {
        panic!("not started");
    };
    assert!(progress <= trestle.from + 1e-6 && progress > trestle.from - world.rules.stride - 1e-6, "{progress}");

    world.deliver(edge, Material::Timber, needed.timber);
    build_everything(world, 200);
    assert!((world.company.used.timber - needed.timber).abs() < 1e-6);
}

#[test]
fn with_supplies_off_nothing_waits_and_deliveries_change_nothing() {
    let build = |deliver: bool| {
        let mut site = Site::new(30.0, 1200.0, |_, _| 0.0);
        assert!(!site.world.rules.supply_materials, "off by default");
        let (anchor, proposal) = site.propose_to(400.0, 900.0, 0.0);
        let (edge, _) = site.world.commit(anchor, &proposal).unwrap();
        if deliver {
            site.world.deliver(edge, Material::Rail, 1.0);
        }
        let mut statuses = Vec::new();
        for day in 1..=60 {
            site.world.advance(GameTime(0) + Span::days(day));
            statuses.extend(site.world.jobs.iter().map(|j| j.status));
        }
        assert!(site.world.track.edge(edge).unwrap().is_open());
        assert!(!site.world.events.iter().any(|e| matches!(e, Event::Stalled { .. })));
        assert!(!statuses.iter().any(|s| matches!(s, JobStatus::NoMaterials(_))));
        let used = site.world.company.used;
        assert!((used.rail - proposal.segment.length * site.world.rules.rail_per_metre).abs() < 1e-6);
        (site.world.company.funds, site.world.events.clone())
    };
    let (funds, events) = build(false);
    let (with_delivery, with_events) = build(true);
    assert_eq!(funds, with_delivery);
    assert_eq!(events, with_events);
}

#[test]
fn an_embankment_hands_over_to_a_trestle_with_its_end_slope_under_the_first_bents() {
    // A valley 30 m deep with sides of one in two, its floor from 800 to 900 m along.
    let valley = |along: f64, _: f64| -> f32 {
        let down = ((along - 740.0).min(960.0 - along) / 2.0).clamp(0.0, 30.0);
        -down as f32
    };
    let level = 60.0;
    let mut site = Site::new(level, 1300.0, valley);
    let (anchor, proposal) = site.propose_to(400.0, 1200.0, 0.0);
    assert!(proposal.problems.is_empty(), "{:?}", proposal.problems);
    assert_eq!(proposal.structures.len(), 1, "{:?}", proposal.structures);
    let trestle = proposal.structures[0].structure;
    // It starts where the bank would stand higher than the threshold: 30 m down the side.
    let above = f64::from(site.world.rules.trestle_above);
    assert!((trestle.from - (340.0 + 2.0 * above)).abs() < 2.5, "{trestle:?}");
    assert!(proposal.survey.max_fill <= site.world.rules.trestle_above + 1.0);
    let floor = site.samples((820.0, 880.0), 30.0);
    site.world.commit(anchor, &proposal).unwrap();
    build_everything(&mut site.world, 400);

    let height = |along: f64| {
        let p = site.at(along, 0.0);
        site.world.terrain.height_at(p.x, p.y)
    };
    let start = 400.0 + trestle.from;
    // The bank is at formation level up to the abutment...
    assert!((height(start - 2.0) - level).abs() < 0.05);
    // ...and its end slope runs out under the first bents, above the natural ground...
    let natural = level + valley(start + 8.0, 0.0);
    assert!(height(start + 8.0) > natural + 1.0, "{} vs {natural}", height(start + 8.0));
    assert!(height(start + 8.0) < level - 1.0);
    // ...as far as the bulkhead.
    let run = f64::from(site.world.rules.formation.abutment_run);
    assert!((height(start + run + 3.0) - (level + valley(start + run + 3.0, 0.0))).abs() < 0.05);
    // ...while the valley floor under the middle of the trestle is untouched.
    for (index, before) in floor {
        assert_eq!(site.world.terrain.sample(index.0, index.1), before, "{index:?}");
    }
}

/// Heights of the ground in a square round a point, two metres apart.
fn ground_round(world: &World, at: DVec2, half: i32) -> Vec<f32> {
    let mut heights = Vec::new();
    for dz in -half..=half {
        for dx in -half..=half {
            let p = at + DVec2::new(f64::from(dx), f64::from(dz)) * 2.0;
            heights.push(world.terrain.height_at(p.x, p.y));
        }
    }
    heights
}

#[test]
fn no_fill_lies_under_a_trestle_across_a_node_or_under_its_free_end() {
    // As the track tool lays it: out from the end of the line, climbing onto a trestle,
    // then on along the trestle to a free end in mid-air.
    let mut world = World::new(1870, 1870);
    let mut end = world.anchors()[1];
    let mut edges = Vec::new();
    for ahead in [700.0, 200.0] {
        let target = end.position + direction(end.heading) * ahead;
        let proposal = world.propose_from(Attach::Node(end.anchor), target, 18.0).unwrap();
        assert!(proposal.problems.is_empty(), "{:?}", proposal.problems);
        let built = world.commit_proposal(&proposal).unwrap();
        edges.extend(built.edges);
        let free = built.end.unwrap();
        end = world.anchors().into_iter().find(|a| a.anchor == free).unwrap();
    }
    let segments: Vec<Segment> = edges.iter().map(|&e| world.track.edge(e).unwrap().segment).collect();
    let first = world.track.edge(edges[0]).unwrap().structures.clone();
    assert_eq!(first.len(), 1);
    assert!(first[0].to >= segments[0].length - 1e-6, "the first piece ends on the trestle");
    let second = world.track.edge(edges[1]).unwrap().structures.clone();
    assert!(second.len() == 1 && second[0].from <= 1e-6 && second[0].to >= segments[1].length - 1e-6);

    // Round the node in mid-air and the free end, and along the trestle beyond the
    // abutment run of the bank it starts from.
    let node = segments[0].end();
    let tip = segments[1].end();
    let clear = first[0].from + f64::from(world.rules.formation.abutment_run) + 4.0;
    let along = |world: &World| -> Vec<f32> {
        let mut heights = Vec::new();
        for (segment, from) in [(segments[0], clear), (segments[1], 0.0)] {
            let mut s = from;
            while s <= segment.length {
                for aside in [-20.0, -10.0, 0.0, 10.0, 20.0] {
                    let p = segment.point(s) + direction(segment.heading_at(s) + std::f64::consts::FRAC_PI_2) * aside;
                    heights.push(world.terrain.height_at(p.x, p.y));
                }
                s += 2.0;
            }
        }
        heights
    };
    let before = (ground_round(&world, node, 20), ground_round(&world, tip, 20), along(&world));
    build_everything(&mut world, 600);
    assert!(world.track.edges().all(|(_, e)| e.is_open()));
    let after = (ground_round(&world, node, 20), ground_round(&world, tip, 20), along(&world));
    for (name, was, now) in [("node", &before.0, &after.0), ("free end", &before.1, &after.1), ("trestle", &before.2, &after.2)] {
        let worst = was.iter().zip(now).map(|(a, b)| (b - a).abs()).fold(0.0f32, f32::max);
        assert!(worst < 1e-3, "the ground under the {name} moved by {worst} m");
    }
}

#[test]
fn where_trestle_edges_meet_there_is_one_bent_at_the_node() {
    use logistically_land::{NodeId, Structure};
    let mut world = World::new(1870, 1870);
    let level = world.track.nodes().next().unwrap().1.height;
    let deck = level + 12.0;
    let o = world.home + DVec2::new(0.0, 3000.0);
    let x = |d: f64| o + DVec2::new(d, 0.0);
    let trestle = |length: f64| Structure {
        kind: StructureKind::Trestle,
        from: 0.0,
        to: length,
        height: 12.0,
        mean_height: 12.0,
        water: false,
    };
    // Lays a 100 m trestle edge between two points, leaving `from` on `side`.
    let lay = |track: &mut TrackGraph, from: NodeId, side: Side, to: DVec2| -> (EdgeId, NodeId) {
        let start = track.node(from).unwrap().position;
        let segment = Segment::straight(start, to).with_heights(deck, deck);
        let (edge, far) = track.extend(from, side, segment, Survey::default(), EdgeState::Open).unwrap();
        track.edge_mut(edge).unwrap().structures = vec![trestle(segment.length)];
        (edge, far)
    };
    let bents_at = |world: &World, at: DVec2| -> usize {
        world
            .track
            .edges()
            .flat_map(|(id, _)| world.bents(id))
            .filter(|b| (b.position - at).length() < 1e-6)
            .count()
    };

    // A to B: one edge runs on from the end of the other.
    let mut track = TrackGraph::default();
    let n0 = track.add_node(x(0.0), deck, 0.0);
    let (_, n1) = lay(&mut track, n0, Side::Forward, x(100.0));
    lay(&mut track, n1, Side::Forward, x(200.0));
    world.track = track;
    assert_eq!(bents_at(&world, x(100.0)), 1, "A to B");
    // The free ends in mid-air have one each too.
    assert_eq!(bents_at(&world, x(0.0)), 1);
    assert_eq!(bents_at(&world, x(200.0)), 1);

    // A to A: both edges leave the middle node, one each way.
    let mut track = TrackGraph::default();
    let middle = track.add_node(x(100.0), deck, 0.0);
    lay(&mut track, middle, Side::Forward, x(200.0));
    let back = Segment::straight(x(100.0), x(0.0)).with_heights(deck, deck);
    let (edge, _) = track.extend(middle, Side::Back, back, Survey::default(), EdgeState::Open).unwrap();
    track.edge_mut(edge).unwrap().structures = vec![trestle(100.0)];
    world.track = track;
    assert_eq!(bents_at(&world, x(100.0)), 1, "A to A");

    // B to B: both edges arrive at the middle node, one from each side.
    let mut track = TrackGraph::default();
    let left = track.add_node(x(0.0), deck, 0.0);
    let (_, middle) = lay(&mut track, left, Side::Forward, x(100.0));
    let right = track.add_node(x(200.0), deck, std::f64::consts::PI);
    let segment = Segment::straight(x(200.0), x(100.0)).with_heights(deck, deck);
    let edge = track.connect(right, Side::Forward, middle, Side::Forward, segment, Survey::default(), EdgeState::Open).unwrap();
    track.edge_mut(edge).unwrap().structures = vec![trestle(100.0)];
    world.track = track;
    assert_eq!(bents_at(&world, x(100.0)), 1, "B to B");
}
