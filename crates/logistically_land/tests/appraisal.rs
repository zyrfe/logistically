//! Planned lines appraised: what the works along them are, the other ways of building them,
//! what each costs to build and to keep, how long it takes, and that the gangs then build
//! what was chosen for what was said.
use glam::DVec2;
use logistically_core::{Money, Span, Steady};
use logistically_land::{
    Appraisal, Build, CELL, CannotChoose, Category, Country, Cover, CoverRules, Crossing, Danger, Design, EdgeId,
    EdgeState, GeologyRules, Keeping, OutfitId, Planned, ProjectId, ProjectState, Rules, Segment, Side, SiteKind,
    Survey, Terms, TrackGraph, Way, Weighed, WhyNot, WorkKind, World, alignment::direction,
};

const LEVEL: f32 = 60.0;

/// What lies under the ground.
#[derive(Clone, Copy)]
enum Under {
    Earth,
    Rock,
}

/// A made-up strip of country, with 100 m of open track at the start of it and a gang or
/// more of forty.
struct Site {
    world: World,
    origin: DVec2,
    heading: f64,
}

impl Site {
    /// `profile` gives metres above the level of the track, along the line and to the left.
    fn new(year: i32, under: Under, length: f64, profile: impl Fn(f64, f64) -> f32) -> Site {
        let mut world = World::new(1870, year);
        world.rules = Rules::realistic();
        world.rules.spoil_limit = 1e9;
        world.company.funds = Money::dollars(5e7);
        // All the ground is one thing or the other.
        let depth = match under {
            Under::Earth => 1000.0,
            Under::Rock => -1000.0,
        };
        let geology = GeologyRules {
            thin: depth,
            ordinary: 0.0,
            lowland: 0.0,
            valley: 0.0,
            variation: 0.0,
            bare: (10.0, 11.0),
            ..GeologyRules::default()
        };
        world.cover = Cover::with_rules(1870, CoverRules::default(), geology);
        world.work_by_gangs();
        let (origin, heading) = {
            let (_, edge) = world.track.edges().next().unwrap();
            (edge.segment.start, edge.segment.heading)
        };
        let mut site = Site { world, origin, heading };
        let cell = f64::from(CELL);
        let reach = (length + 200.0) / cell;
        let (cx, cz) = ((origin.x / cell) as i32, (origin.y / cell) as i32);
        for iz in cz - reach as i32..=cz + reach as i32 {
            for ix in cx - reach as i32..=cx + reach as i32 {
                let p = DVec2::new(f64::from(ix), f64::from(iz)) * cell;
                let forward = direction(heading);
                let (along, aside) = ((p - origin).dot(forward), (p - origin).dot(DVec2::new(-forward.y, forward.x)));
                if (-150.0..=length + 150.0).contains(&along) && aside.abs() <= 200.0 {
                    site.world.terrain.set_sample(ix, iz, LEVEL + profile(along, aside));
                }
            }
        }
        site.world.terrain.take_changes();
        let mut track = TrackGraph::default();
        let start = track.add_node(origin, LEVEL, heading);
        let segment = Segment::straight(origin, site.at(100.0)).with_heights(LEVEL, LEVEL);
        track.extend(start, Side::Forward, segment, Survey::default(), EdgeState::Open);
        site.world.track = track;
        site
    }

    fn at(&self, along: f64) -> DVec2 {
        self.origin + direction(self.heading) * along
    }

    /// Plans level track on from the far end to each of these distances, for every gang.
    fn plan(&mut self, stops: &[f64]) -> (ProjectId, Vec<EdgeId>) {
        let (mut project, mut edges) = (None, Vec::new());
        for &stop in stops {
            let target = self.at(stop);
            let end = self.world.anchors().into_iter().max_by(|a, b| {
                let along = |p: DVec2| (p - self.origin).dot(direction(self.heading));
                along(a.position).total_cmp(&along(b.position))
            });
            let end = end.unwrap();
            let lift = LEVEL - self.world.terrain.height_at(target.x, target.y);
            let proposal = self.world.propose(end.anchor, target, lift).unwrap();
            assert!(proposal.problems.is_empty(), "{:?}", proposal.problems);
            let Planned { project: id, built } = self.world.plan_proposal(project, &proposal).unwrap();
            project = Some(id);
            edges.extend(built.edges);
        }
        let gangs: Vec<_> = self.world.gangs().iter().map(|g| g.id).collect();
        self.world.assign_gangs(project.unwrap(), &gangs);
        (project.unwrap(), edges)
    }
}

fn appraise(world: &World, id: ProjectId) -> Appraisal {
    world.appraise(id, &Steady::default(), &Terms::default()).unwrap()
}

fn cost_of(a: &Appraisal, category: Category) -> f64 {
    a.costs.iter().find(|(c, _)| *c == category).unwrap().1.as_dollars()
}

fn way(site: &Weighed, build: Build) -> &Way {
    site.ways.iter().find(|w| w.build == build).unwrap_or_else(|| panic!("no {build:?} in {site:#?}"))
}

fn finish(world: &mut World, id: ProjectId) {
    let start = world.now;
    while world.project(id).unwrap().state() != ProjectState::Finished {
        world.advance(world.now + Span::hours(6));
        assert!(world.now < start + Span::days(6000), "never done: {:?}", world.jobs);
    }
}

/// A gorge 100 m wide at the top with steep sides, `deep` metres deep.
fn gorge(deep: f32) -> impl Fn(f64, f64) -> f32 {
    move |along, _| {
        let from_side = 60.0 - (along - 400.0).abs();
        -(deep * (from_side / 15.0).clamp(0.0, 1.0) as f32)
    }
}

/// A flat-topped ridge.
fn ridge(high: f32, width: f64) -> impl Fn(f64, f64) -> f32 {
    move |along, _| {
        let from_side = 0.5 * width - (along - 500.0).abs();
        high * (from_side / 20.0).clamp(0.0, 1.0) as f32
    }
}

#[test]
fn a_line_over_level_ground_costs_clearing_light_earthwork_and_track_and_nothing_else() {
    // Never quite level: it undulates by half a metre.
    let mut site = Site::new(1870, Under::Earth, 900.0, |along, _| 0.5 * (along / 60.0).sin() as f32);
    let (id, _) = site.plan(&[800.0]);
    let a = appraise(&site.world, id);
    for category in [Category::Rock, Category::Structures, Category::Shoring, Category::Protection] {
        assert_eq!(cost_of(&a, category), 0.0, "{category:?}");
    }
    let (track, earth) = (cost_of(&a, Category::Track), cost_of(&a, Category::Earth));
    assert!(track > 0.0 && earth > 0.0 && earth < 0.2 * track, "earth {earth}, track {track}");
    assert!(cost_of(&a, Category::Clearing) > 0.0);
    assert!(a.sites.is_empty() && a.critical.is_none() && a.warnings.is_empty(), "{:?}", a.warnings);
}

#[test]
fn a_cut_through_rock_costs_more_takes_longer_and_lists_powder() {
    let cut = |under: Under| {
        let mut site = Site::new(1870, under, 1000.0, ridge(7.0, 300.0));
        let (id, _) = site.plan(&[900.0]);
        appraise(&site.world, id)
    };
    let (earth, rock) = (cut(Under::Earth), cut(Under::Rock));
    assert!(earth.estimate.balance.cut_rock == 0.0 && rock.estimate.balance.cut_earth == 0.0);
    assert!((earth.estimate.balance.cut_earth / rock.estimate.balance.cut_rock - 1.0).abs() < 0.01);
    assert!(rock.estimate.cost() > earth.estimate.cost());
    assert!(rock.crew_days > earth.crew_days);
    assert!(rock.estimate.finishes > earth.estimate.finishes);
    assert!(rock.estimate.total.powder > 10.0 * earth.estimate.total.powder.max(1.0));
}

#[test]
fn a_deep_gorge_offers_a_bank_a_trestle_and_an_iron_bridge_that_cost_the_other_way_round_to_keep() {
    let mut site = Site::new(1870, Under::Earth, 800.0, gorge(20.0));
    let (id, _) = site.plan(&[700.0]);
    let a = appraise(&site.world, id);
    let gorge = a.sites.iter().find(|s| s.kind == SiteKind::Valley).unwrap();
    let (bank, trestle, iron) = (
        way(gorge, Build::Ground),
        way(gorge, Build::Bridge(Design::Timber)),
        way(gorge, Build::Bridge(Design::Iron)),
    );
    assert!(trestle.chosen, "the cheapest is taken: {gorge:#?}");
    assert!(bank.cost > iron.cost && iron.cost > trestle.cost, "{gorge:#?}");
    let to_keep = |w: &Way| (w.totals[1] - w.cost).as_dollars();
    assert!(to_keep(bank) < to_keep(iron) && to_keep(iron) < to_keep(trestle), "{gorge:#?}");
    assert!(trestle.renewals.iter().any(|r| r.0 == 8.0));
    // The appraisal keeps to the estimate, whatever it lays out.
    let laid: Money = a.costs.iter().map(|c| c.1).sum::<Money>() + a.extra_pay;
    assert_eq!(laid, a.estimate.cost());
}

#[test]
fn a_copy_appraised_elsewhere_says_just_what_the_world_would() {
    // The gorge is worked ground: a copy that forgot it would find nothing to cross.
    let mut site = Site::new(1870, Under::Earth, 800.0, gorge(20.0));
    let (id, _) = site.plan(&[700.0]);
    let here = appraise(&site.world, id);
    let copy = site.world.copy_to_appraise(id);
    let there = std::thread::spawn(move || appraise(&copy, id)).join().unwrap();
    assert!(!here.sites.is_empty());
    assert_eq!(here, there);
}

#[test]
fn what_is_cheapest_to_build_may_not_be_cheapest_over_thirty_years() {
    let mut site = Site::new(1870, Under::Earth, 800.0, gorge(11.0));
    let (id, _) = site.plan(&[700.0]);
    let a = appraise(&site.world, id);
    let gorge = a.sites.iter().find(|s| s.kind == SiteKind::Valley).unwrap();
    let (bank, trestle) = (way(gorge, Build::Ground), way(gorge, Build::Bridge(Design::Timber)));
    assert!(trestle.cost < bank.cost, "{gorge:#?}");
    assert!(trestle.totals[1] > bank.totals[1], "{gorge:#?}");
    // Money to be paid later weighs less with interest, and the trestle's is.
    let dear = Terms { interest: 0.08, ..Terms::default() };
    let with = site.world.weigh(id, gorge.edge, gorge.site, &Steady::default(), &dear).unwrap();
    let gap = |g: &Weighed| {
        (way(g, Build::Bridge(Design::Timber)).totals[1] - way(g, Build::Ground).totals[1]).as_dollars()
    };
    assert!(gap(&with) < gap(gorge));
}

#[test]
fn a_high_ridge_offers_a_cutting_and_past_some_depth_a_cheaper_tunnel() {
    let at = |high: f32| {
        let mut site = Site::new(1870, Under::Rock, 1000.0, ridge(high, 300.0));
        let (id, _) = site.plan(&[900.0]);
        appraise(&site.world, id).sites.into_iter().find(|s| s.kind == SiteKind::Ridge).unwrap()
    };
    let (low, high) = (at(12.5), at(26.0));
    let gain = |s: &Weighed| way(s, Build::Ground).cost.as_dollars() - way(s, Build::Tunnel { shafts: 0 }).cost.as_dollars();
    assert!(gain(&high) > 0.0, "{high:#?}");
    assert!(gain(&high) > gain(&low) + 10_000.0, "{low:#?} {high:#?}");
    assert!(way(&high, Build::Tunnel { shafts: 0 }).chosen);
    // In earth, which is cheap to dig, the cutting still wins at the lower height.
    let mut site = Site::new(1870, Under::Earth, 1000.0, ridge(12.5, 300.0));
    let (id, _) = site.plan(&[900.0]);
    let earth = appraise(&site.world, id).sites.into_iter().find(|s| s.kind == SiteKind::Ridge).unwrap();
    assert!(gain(&earth) < 0.0 && way(&earth, Build::Ground).chosen, "{earth:#?}");
    // Past the deepest cutting there is only the tunnel.
    let deep = at(40.0);
    assert!(deep.ways.iter().all(|w| w.build != Build::Ground));
    assert!(deep.refused.iter().any(|(name, why)| name == "Open cutting" && why.contains("30 m")), "{:?}", deep.refused);
}

#[test]
fn a_long_tunnel_can_be_driven_from_shafts_and_opens_sooner_for_more_work() {
    let mut site = Site::new(1870, Under::Rock, 1300.0, |along, _| {
        let from_side = 300.0 - (along - 650.0).abs();
        35.0 * (from_side / 20.0).clamp(0.0, 1.0) as f32
    });
    // Men enough for every face.
    site.world.company.crews = 8;
    site.world.work_by_gangs();
    let (id, _) = site.plan(&[1200.0]);
    let a = appraise(&site.world, id);
    assert!(a.critical.as_ref().is_some_and(|c| c.sets_the_date() && c.what.contains("tunnel")), "{:?}", a.critical);
    let ridge = a.sites.iter().find(|s| s.kind == SiteKind::Ridge).unwrap();
    let shafts = ridge.ways.iter().find(|w| matches!(w.build, Build::Tunnel { shafts } if shafts > 0)).unwrap();
    // The shafts are more to dig and to keep, though gangs that would have waited idle for room
    // at the faces, and eaten their board, can make up more than that.
    let plain = ridge.ways.iter().find(|w| w.build == Build::Tunnel { shafts: 0 }).unwrap();
    assert!(shafts.crew_days > 0.0 && shafts.a_year > plain.a_year, "{ridge:#?}");
    assert!(shafts.days.unwrap() < -20.0, "{ridge:#?}");
}

#[test]
fn a_cutting_on_a_steep_wet_hillside_calls_for_a_wall_or_flatter_slopes() {
    let hillside = |slope: f32| {
        let mut site = Site::new(1870, Under::Earth, 700.0, move |along, aside| {
            4.0 * ((along as f32 - 150.0) / 50.0).clamp(0.0, 1.0) + slope * aside as f32
        });
        let (id, edges) = site.plan(&[600.0]);
        (site, id, edges[0])
    };
    // Gentle and dry, it stands.
    let (mut site, id, edge) = hillside(0.1);
    assert!(appraise(&site.world, id).sites.iter().all(|s| s.kind != SiteKind::WeakCutting));
    let dry = site.world.estimate(id, &Steady::default()).unwrap().cost();
    // Wet, it does not.
    site.world.set_country(edge, Some(Country { wet: vec![(100.0, 400.0)], ..Country::default() })).unwrap();
    let a = appraise(&site.world, id);
    let cutting = a.sites.iter().find(|s| s.kind == SiteKind::WeakCutting).unwrap();
    let (flat, wall) = (
        way(cutting, Build::Work(WorkKind::FlatterSlopes)),
        way(cutting, Build::Work(WorkKind::RetainingWall)),
    );
    assert!(flat.chosen != wall.chosen && a.estimate.cost() > dry);
    assert!(a.warnings.iter().any(|w| w.contains("would not stand")), "{:?}", a.warnings);
    // On a steep hillside a flatter slope never meets the ground: only a wall will do.
    let (site, id, _) = hillside(0.45);
    let a = appraise(&site.world, id);
    let cutting = a.sites.iter().find(|s| s.kind == SiteKind::WeakCutting).unwrap();
    assert_eq!(cutting.ways.len(), 1);
    assert!(way(cutting, Build::Work(WorkKind::RetainingWall)).chosen);
    assert!(cost_of(&a, Category::Shoring) > 0.0);
}

#[test]
fn a_bank_on_a_steep_hillside_is_benched_or_walled() {
    let bank = |slope: f32| {
        let mut site = Site::new(1870, Under::Earth, 700.0, move |along, aside| {
            -4.0 * ((along as f32 - 150.0) / 50.0).clamp(0.0, 1.0) + slope * aside as f32
        });
        let (id, _) = site.plan(&[600.0]);
        appraise(&site.world, id).sites.into_iter().find(|s| s.kind == SiteKind::SideBank)
    };
    assert!(bank(0.05).is_none());
    assert_eq!(bank(0.28).unwrap().ways.len(), 2);
    let steep = bank(0.45).unwrap();
    assert!(steep.ways.len() == 1 && way(&steep, Build::Work(WorkKind::ToeWall)).chosen);
}

#[test]
fn crew_days_in_the_appraisal_are_the_man_hours_the_gangs_then_spend() {
    let mut site = Site::new(1870, Under::Rock, 1000.0, |along, aside| {
        gorge(18.0)(along, aside) + 6.0 * ((40.0 - (along - 650.0).abs()) / 20.0).clamp(0.0, 1.0) as f32
    });
    let (id, _) = site.plan(&[900.0]);
    let a = appraise(&site.world, id);
    let day = site.world.rules.practice.crew_day();
    assert_eq!(day, 1000.0);
    assert!((a.crew_days * day - a.estimate.total.hours.total()).abs() < 1.0);
    let by_trade: f64 = a.crew_days_by_trade().iter().map(|t| t.1).sum();
    assert!((by_trade - a.crew_days).abs() < 1e-6);
    assert!(site.world.start_project(id, &Steady::default()));
    finish(&mut site.world, id);
    let took = site.world.project_tally(id).unwrap();
    // All this ground has been shaped already, so every tree on it is taken out and not only
    // those the survey found in the way: clearing is compared on real ground, in the tests of
    // projects.
    let less_clearing = |h: &logistically_land::ManHours| h.total() - h.clearing;
    let (said, spent) = (less_clearing(&a.work), less_clearing(&took.hours));
    assert!((said - spent).abs() < 0.01 * said, "said {said}, spent {spent}");
}

#[test]
fn a_gang_with_a_steam_shovel_finishes_the_same_crew_days_sooner() {
    let mut site = Site::new(1870, Under::Earth, 1000.0, ridge(8.0, 400.0));
    let (id, _) = site.plan(&[900.0]);
    let by_hand = appraise(&site.world, id);
    let gang = site.world.gangs()[0].id;
    let shovel = site.world.rules.labour.as_ref().unwrap().outfits.iter().position(|o| o.name == "Steam shovel").unwrap();
    site.world.outfit_gang(gang, OutfitId(shovel)).unwrap();
    let by_steam = appraise(&site.world, id);
    assert!((by_hand.crew_days - by_steam.crew_days).abs() < 1e-6);
    assert!(by_steam.estimate.finishes < by_hand.estimate.finishes);
    assert!(by_steam.estimate.total.hours.total() < 0.7 * by_hand.estimate.total.hours.total());
}

#[test]
fn the_same_work_takes_fewer_man_hours_in_a_later_year() {
    let hours = |year: i32| {
        let mut site = Site::new(year, Under::Earth, 1000.0, ridge(8.0, 400.0));
        let (id, _) = site.plan(&[900.0]);
        let a = appraise(&site.world, id);
        (a.crew_days, a.estimate.total.hours.total())
    };
    let (then, now) = (hours(1870), hours(1950));
    assert!((then.0 - now.0).abs() < 1e-6);
    assert!(now.1 < 0.1 * then.1, "{then:?} {now:?}");
}

#[test]
fn a_structure_not_yet_invented_is_not_offered() {
    let offered = |year: i32| {
        let mut site = Site::new(year, Under::Earth, 800.0, gorge(20.0));
        let (_, edges) = site.plan(&[700.0]);
        let edge = site.world.track.edge(edges[0]).unwrap();
        assert_eq!(edge.sites.len(), 1);
        let refused = site.world.choose(edges[0], 0, Build::Bridge(Design::Steel));
        let edge = site.world.track.edge(edges[0]).unwrap();
        (edge.sites[0].options.clone(), refused)
    };
    let (then, refused) = offered(1870);
    assert!(then.contains(&Build::Bridge(Design::Iron)));
    assert!(!then.contains(&Build::Bridge(Design::Steel)) && !then.contains(&Build::Bridge(Design::Concrete)));
    assert_eq!(refused, Err(CannotChoose::Impossible(Some(WhyNot::NotYet(1885)))));
    let (later, taken) = offered(1910);
    assert!(later.contains(&Build::Bridge(Design::Steel)) && later.contains(&Build::Bridge(Design::Concrete)));
    assert_eq!(taken, Ok(()));
}

#[test]
fn an_appraisal_is_the_same_when_made_twice_and_changes_when_a_joint_is_moved() {
    let mut site = Site::new(1870, Under::Earth, 1000.0, gorge(18.0));
    let (id, edges) = site.plan(&[600.0, 900.0]);
    let first = appraise(&site.world, id);
    assert_eq!(first, appraise(&site.world, id));
    let joint = site.world.track.edge(edges[0]).unwrap().b;
    site.world.set_height(joint, LEVEL - 3.0).unwrap();
    let moved = appraise(&site.world, id);
    assert_ne!(first.estimate.cost(), moved.estimate.cost());
    assert!(moved.shape.rise > first.shape.rise);
}

#[test]
fn choosing_another_way_changes_the_estimate_by_the_difference_shown() {
    let mut site = Site::new(1870, Under::Earth, 1000.0, gorge(18.0));
    let (id, _) = site.plan(&[900.0]);
    let a = appraise(&site.world, id);
    let gorge = &a.sites[0];
    for w in gorge.ways.iter().filter(|w| !w.chosen) {
        site.world.choose(gorge.edge, gorge.site, w.build).unwrap();
        let after = site.world.estimate(id, &Steady::default()).unwrap();
        assert_eq!(after.cost() - a.estimate.cost(), w.difference, "{}", w.name);
        assert!(site.world.track.edge(gorge.edge).unwrap().sites.iter().any(|s| s.picked && s.build == w.build));
        site.world.unchoose(gorge.edge, gorge.site).unwrap();
        assert_eq!(site.world.estimate(id, &Steady::default()).unwrap().cost(), a.estimate.cost());
    }
}

#[test]
fn a_gorge_over_a_joint_is_carried_one_way_on_both_sides() {
    let mut site = Site::new(1870, Under::Earth, 900.0, gorge(20.0));
    let (id, edges) = site.plan(&[400.0, 800.0]);
    let a = appraise(&site.world, id);
    assert_eq!(a.sites.iter().filter(|s| s.kind == SiteKind::Valley).count(), 1);
    for build in [Build::Ground, Build::Bridge(Design::Masonry)] {
        site.world.choose(edges[0], 0, build).unwrap();
        for edge in &edges {
            let edge = site.world.track.edge(*edge).unwrap();
            assert!(edge.sites.iter().filter(|s| s.kind == SiteKind::Valley).all(|s| s.build == build), "{:?}", edge.sites);
            assert_eq!(edge.structures.len(), usize::from(build != Build::Ground));
        }
    }
}

#[test]
fn what_was_chosen_is_built_paid_for_and_wears_out() {
    let mut site = Site::new(1870, Under::Earth, 1000.0, gorge(14.0));
    let (id, edges) = site.plan(&[900.0]);
    site.world.choose(edges[0], 0, Build::Bridge(Design::Iron)).unwrap();
    site.world.protect(edges[0], WorkKind::SnowShed, 600.0, 700.0).unwrap();
    let said = site.world.estimate(id, &Steady::default()).unwrap();
    assert!(said.total.materials.iron > 0.0 && said.total.materials.stone > 0.0);
    assert!(said.total.costs.protection > Money::ZERO);
    let (funds, used) = (site.world.company.funds, site.world.company.used);
    assert!(site.world.start_project(id, &Steady::default()));
    finish(&mut site.world, id);
    let took = site.world.project_tally(id).unwrap();
    for (what, a, b) in [
        ("structures", said.total.costs.structures, took.costs.structures),
        ("protection", said.total.costs.protection, took.costs.protection),
    ] {
        assert!((a - b).as_dollars().abs() < 2.0, "{what}: {a} said, {b} paid");
    }
    // Every dollar and every tonne in the tally came from the company.
    assert!(((funds - site.world.company.funds) - took.costs.total()).as_dollars().abs() < 5.0);
    assert!((site.world.company.used.iron - used.iron - took.materials.iron).abs() < 1e-6);
    assert!((site.world.company.used.stone - used.stone - took.materials.stone).abs() < 1e-6);

    let edge = site.world.track.edge(edges[0]).unwrap();
    assert!(edge.structures.iter().all(|s| s.built == edge.opened && s.design == Design::Iron));
    let shed = |w: &World| w.keeping().into_iter().find(|k| k.what == Keeping::Work(WorkKind::SnowShed)).unwrap();
    assert!(shed(&site.world).a_year > Money::ZERO && site.world.renewals_due().is_empty());
    site.world.now = edge.opened.unwrap() + Span::days(13 * 366);
    let due = site.world.renewals_due();
    assert_eq!(due.iter().map(|k| k.what).collect::<Vec<_>>(), [Keeping::Work(WorkKind::SnowShed)]);
    assert_eq!(site.world.renew(&due[0]), Some(due[0].renewal));
    assert!(site.world.renewals_due().is_empty());
}

#[test]
fn streams_are_given_culverts_and_rivers_bridges() {
    let mut site = Site::new(1870, Under::Earth, 900.0, |along, _| if along > 180.0 { -5.0 } else { 0.0 });
    let (id, edges) = site.plan(&[800.0]);
    let water = |at: f64, width: f64, depth: f32| Crossing { at, width, depth, surface: LEVEL - 5.0, flood_rise: 1.0 };
    let country = Country { crossings: vec![water(200.0, 2.0, 0.3), water(450.0, 40.0, 3.0)], wet: Vec::new() };
    site.world.set_country(edges[0], Some(country)).unwrap();
    let a = appraise(&site.world, id);
    let stream = a.sites.iter().find(|s| s.kind == SiteKind::Stream).unwrap();
    let (timber, stone) = (
        way(stream, Build::Work(WorkKind::TimberCulvert)),
        way(stream, Build::Work(WorkKind::StoneCulvert)),
    );
    assert!(timber.chosen && timber.cost < stone.cost && !timber.renewals.is_empty() && stone.renewals.is_empty());
    let river = a.sites.iter().find(|s| s.kind == SiteKind::River).unwrap();
    assert!(river.length >= 40.0 && river.ways.iter().all(|w| w.build != Build::Ground));
    assert!(way(river, Build::Bridge(Design::Timber)).chosen);
    // Deep water must be crossed at one leap, which timber cannot do.
    let deep = Country { crossings: vec![water(450.0, 40.0, 12.0)], wet: Vec::new() };
    site.world.set_country(edges[0], Some(deep)).unwrap();
    let a = appraise(&site.world, id);
    let river = a.sites.iter().find(|s| s.kind == SiteKind::River).unwrap();
    assert!(way(river, Build::Bridge(Design::Iron)).chosen, "{river:#?}");
    // A flood that comes up to the deck is warned of.
    let high = Crossing { flood_rise: 4.5, ..water(450.0, 40.0, 3.0) };
    site.world.set_country(edges[0], Some(Country { crossings: vec![high], wet: Vec::new() })).unwrap();
    assert!(appraise(&site.world, id).warnings.iter().any(|w| w.contains("clear of the flood")));
}

#[test]
fn every_danger_has_something_good_against_it_at_a_price() {
    let mut site = Site::new(1870, Under::Earth, 1000.0, ridge(6.0, 300.0));
    let (id, edges) = site.plan(&[900.0]);
    // In a cutting, and on a bank a little way below: between them everything has a place.
    let offers = site.world.protections(edges[0], 300.0, 400.0);
    assert!(offers.iter().all(|o| o.cost > Money::ZERO && o.cost_per_metre > Money::ZERO));
    assert!(offers.iter().all(|o| o.kind != WorkKind::Riprap), "there is no bank there");
    for danger in [
        Danger::Avalanche,
        Danger::Slide,
        Danger::Rockfall,
        Danger::CuttingSlip,
        Danger::CuttingRockfall,
        Danger::Flood,
        Danger::Scour,
        Danger::Washout,
        Danger::Drift,
        Danger::SoftGround,
    ] {
        assert!(WorkKind::PROTECTION.iter().any(|k| k.good_against().contains(&danger)), "{danger:?}");
    }
    let before = site.world.estimate(id, &Steady::default()).unwrap().cost();
    let gallery = offers.iter().find(|o| o.kind == WorkKind::RockGallery).unwrap();
    site.world.protect(edges[0], WorkKind::RockGallery, 300.0, 400.0).unwrap();
    let after = site.world.estimate(id, &Steady::default()).unwrap();
    assert!((after.total.costs.protection - gallery.cost).as_dollars().abs() < 1.0);
    assert!(after.cost() > before);
    site.world.unprotect(edges[0], WorkKind::RockGallery, 300.0, 400.0).unwrap();
    assert_eq!(site.world.estimate(id, &Steady::default()).unwrap().cost(), before);
}

#[test]
fn a_proposal_is_appraised_as_it_would_be_once_planned() {
    let mut site = Site::new(1870, Under::Earth, 1000.0, gorge(16.0));
    let end = site.at(900.0);
    let from = site.world.anchors().into_iter().max_by(|a, b| {
        (a.position - site.origin).length().total_cmp(&(b.position - site.origin).length())
    });
    let proposal = site.world.propose(from.unwrap().anchor, end, 0.0).unwrap();
    let gangs: Vec<_> = site.world.gangs().iter().map(|g| g.id).collect();
    let terms = Terms::default();
    let before = site.world.appraise_proposal(None, &proposal, &gangs, &Steady::default(), &terms).unwrap();
    assert!(site.world.projects.is_empty(), "nothing is planned by asking");
    let (id, _) = site.plan(&[900.0]);
    assert_eq!(before, appraise(&site.world, id));
}

#[test]
fn stretches_follow_one_another_and_hold_all_that_is_spent_on_the_ground() {
    let mut site = Site::new(1870, Under::Earth, 1200.0, |along, aside| {
        gorge(18.0)(along, aside) + ridge(7.0, 200.0)(along - 250.0, aside)
    });
    let (id, _) = site.plan(&[600.0, 1100.0]);
    let a = appraise(&site.world, id);
    assert_eq!(a.stretches[0].starts, 0.0);
    for pair in a.stretches.windows(2) {
        assert!((pair[0].ends - pair[1].starts).abs() < 1e-6);
    }
    assert!((a.stretches.last().unwrap().ends - a.estimate.length).abs() < 1e-6);
    let laid: f64 = a.stretches.iter().map(|s| s.takes.costs.total().as_dollars()).sum();
    let all = (a.estimate.cost() - a.extra_pay).as_dollars();
    assert!((laid - all).abs() < 0.001 * all, "{laid} of {all}");
    assert!(a.stretches.iter().any(|s| s.rests_on == Keeping::Bridge(Design::Timber)));
    assert!(a.stretches.iter().any(|s| s.rests_on == Keeping::Cutting));
    let brought: f64 = a.estimate.pieces.iter().flat_map(|p| &p.brought).map(|b| b.volume).sum();
    assert!((brought - a.estimate.balance.brought_in).abs() < 20.0 + 0.02 * brought);
}

#[test]
fn a_line_is_told_in_sections_and_the_ground_at_a_point() {
    let mut site = Site::new(1870, Under::Rock, 900.0, |along, aside| {
        let ridge = 8.0 * ((60.0 - (along - 300.0).abs()) / 20.0).clamp(0.0, 1.0) as f32;
        ridge + gorge(20.0)(along - 300.0, aside)
    });
    let (id, _) = site.plan(&[450.0, 850.0]);
    let sections = site.world.sections(id, 50.0);
    assert!(sections.iter().all(|s| s.to - s.from <= 50.0 + 1e-6));
    assert_eq!(sections[0].starts, 0.0);
    assert!(sections.windows(2).all(|w| (w[0].ends - w[1].starts).abs() < 1e-6 && w[0].end.distance(w[1].start) < 0.01));
    assert!((sections.last().unwrap().ends - 750.0).abs() < 1.0);
    let cut = sections.iter().max_by(|a, b| a.cutting.total_cmp(&b.cutting)).unwrap();
    assert!((cut.cutting - 8.0).abs() < 0.5 && cut.rock && cut.on.is_none(), "{cut:?}");
    assert!(sections.iter().any(|s| s.on.is_some() && s.bank > 15.0));
    // All rock and no soil here; and somewhere on the map there are trees on deep earth.
    let at = site.at(300.0);
    let here = site.world.cover.earth_at(&site.world.terrain, at.x, at.y);
    assert!(here.bare_rock || here.soil_depth < 0.1, "{here:?}");
    let fresh = World::new(1870, 1870);
    let earth: Vec<_> = (0..400)
        .map(|i| fresh.home + DVec2::new(f64::from(i % 20), f64::from(i / 20)) * 90.0)
        .map(|p| fresh.cover.earth_at(&fresh.terrain, p.x, p.y))
        .collect();
    assert!(earth.iter().any(|e| e.trees && !e.bare_rock) && earth.iter().any(|e| !e.trees && e.soil_depth > 0.5));
}
