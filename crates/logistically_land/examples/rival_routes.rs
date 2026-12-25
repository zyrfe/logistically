//! Two routes between the same two points, over the ground of the default map: one short,
//! straight and steep over a gorge, one that goes round by easier ground. Each is planned as
//! the player would plan it and appraised, and the two are set side by side as the planning
//! panel should put them.
//!
//!   cargo run --release -p logistically_land --example rival_routes
//!
//! Add `find` to look for other places on the map with a gorge in the way, and `-- X Z HEADING`
//! to compare the routes from one of them.
use glam::DVec2;
use logistically_core::{Money, SEA_LEVEL, Steady};
use logistically_land::{
    Appraisal, EdgeState, ProjectId, Rules, Segment, Side, Survey, Terms, TrackGraph, World,
    alignment::direction,
};
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashSet},
};

/// Metres between the ends as the crow flies, and to a step of the search for a way.
const APART: f64 = 3000.0;
const STEP: f64 = 250.0;

#[derive(Clone, Copy)]
struct Place {
    from: DVec2,
    heading: f64,
}

impl Place {
    fn to(&self) -> DVec2 {
        self.from + direction(self.heading) * APART
    }
}

/// What a surveyor is told to look for.
struct Brief {
    /// Curves, in metres of radius to the left and to the right; none is straight on.
    curves: &'static [f64],
    /// The steepest grade.
    grade: f64,
    /// The highest bank or deepest cutting they will stand for.
    works: f64,
}

/// What a metre of line so far above the ground, or below it, roughly costs.
fn roughly(off: f64, brief: &Brief) -> Option<f64> {
    if off.abs() > brief.works {
        return None;
    }
    let bank = 0.45 * off.abs() * (5.0 + 1.75 * off.abs());
    // Past some height a bridge is cheaper than a bank.
    Some(12.0 + if off > 0.0 { bank.min(20.0 + 5.0 * off) } else { bank })
}

fn cost(world: &World, leg: &Segment, brief: &Brief) -> Option<f64> {
    let mut sum = 0.0;
    let count = (leg.length / 20.0).ceil() as usize;
    for i in 0..count {
        let s = (i as f64 + 0.5) * leg.length / count as f64;
        let p = leg.point(s);
        let ground = world.terrain.height_at(p.x, p.y);
        if ground < SEA_LEVEL + 1.0 {
            return None;
        }
        sum += roughly(f64::from(leg.height_at(s) - ground), brief)? * leg.length / count as f64;
    }
    Some(sum)
}

/// The cheapest way through by rough reckoning: the legs of it, end to end.
fn find_way(world: &World, place: Place, brief: &Brief) -> Option<(f64, Vec<Segment>)> {
    let to = place.to();
    let end = world.terrain.height_at(to.x, to.y);
    let start = world.terrain.height_at(place.from.x, place.from.y);
    let key = |p: DVec2, heading: f64, height: f32| {
        let turn = (heading.rem_euclid(std::f64::consts::TAU) / 0.2) as i32;
        ((p.x / 60.0) as i32, (p.y / 60.0) as i32, turn, (height / 1.5) as i32)
    };
    // Each way got to: where it stands, what it cost, the leg there and the way before it.
    let mut ways: Vec<(DVec2, f64, f32, f64, Option<(Segment, usize)>)> = vec![(place.from, place.heading, start, 0.0, None)];
    let mut open = BinaryHeap::from([(Reverse(0u64), 0usize, None::<usize>)]);
    let mut lasts: Vec<Segment> = Vec::new();
    let mut seen = HashSet::new();
    while let Some((_, at, last)) = open.pop() {
        let (p, heading, height, spent, _) = ways[at];
        if let Some(last) = last {
            let mut legs = vec![lasts[last]];
            let mut at = at;
            while let Some((leg, before)) = ways[at].4 {
                legs.push(leg);
                at = before;
            }
            legs.reverse();
            let sum = legs.iter().filter_map(|leg| cost(world, leg, brief)).sum();
            return Some((sum, legs));
        }
        if !seen.insert(key(p, heading, height)) || ways.len() > 400_000 {
            continue;
        }
        let left = p.distance(to);
        if (60.0..700.0).contains(&left)
            && let Some(leg) = Segment::tangent_to(p, heading, to)
            && leg.radius().is_none_or(|r| r >= 250.0)
            && leg.length < 900.0
        {
            let leg = leg.with_heights(height, end);
            if leg.grade().abs() <= brief.grade
                && let Some(more) = cost(world, &leg, brief)
            {
                // Settled when it comes off the heap, so that a cheaper one may come first.
                open.push((Reverse(((spent + more) * 100.0) as u64), at, Some(lasts.len())));
                lasts.push(leg);
            }
        }
        for &radius in brief.curves {
            let turn = if radius == 0.0 { 0.0 } else { 0.5 * STEP / radius };
            let target = p + direction(heading + turn) * STEP;
            let Some(leg) = Segment::tangent_to(p, heading, target) else { continue };
            for share in [-1.0, -0.5, 0.0, 0.5, 1.0] {
                let leg = leg.with_heights(height, height + (share * brief.grade * leg.length) as f32);
                let Some(more) = cost(world, &leg, brief) else { continue };
                let (e, spent) = (leg.end(), spent + more);
                if e.distance(to) > 1.6 * APART {
                    continue;
                }
                ways.push((e, leg.heading_at(leg.length), leg.h1, spent, Some((leg, at))));
                open.push((Reverse(((spent + 12.0 * e.distance(to)) * 100.0) as u64), ways.len() - 1, None));
            }
        }
    }
    None
}

/// A world with 100 m of open track that ends where the routes begin, and three gangs.
fn world_at(place: Place) -> World {
    let mut world = World::new(1870, 1870);
    world.rules = Rules::realistic();
    world.company.funds = Money::dollars(1e6);
    world.company.crews = 3;
    world.work_by_gangs();
    let height = world.terrain.height_at(place.from.x, place.from.y);
    let back = place.from - direction(place.heading) * 100.0;
    let mut track = TrackGraph::default();
    let node = track.add_node(back, height, place.heading);
    let leg = Segment::straight(back, place.from).with_heights(height, height);
    track.extend(node, Side::Forward, leg, Survey::default(), EdgeState::Open);
    world.track = track;
    world
}

/// Plans the legs one after another as a project, for every gang.
fn plan(world: &mut World, name: &str, legs: &[Segment]) -> Result<ProjectId, String> {
    let mut project = None;
    let mut at = legs[0].start;
    for leg in legs {
        let anchor = world.anchors().into_iter().min_by(|a, b| a.position.distance(at).total_cmp(&b.position.distance(at)));
        let to = leg.end();
        let lift = leg.h1 - world.terrain.height_at(to.x, to.y);
        let proposal = world.propose(anchor.ok_or("no track")?.anchor, to, lift).ok_or("no curve reaches")?;
        let planned = world.plan_proposal(project, &proposal).ok_or_else(|| format!("{:?}", proposal.problems))?;
        project = Some(planned.project);
        at = to;
    }
    let id = project.ok_or("no legs")?;
    world.rename_project(id, name);
    let gangs: Vec<_> = world.gangs().iter().map(|g| g.id).collect();
    world.assign_gangs(id, &gangs);
    Ok(id)
}

const SHORT: Brief = Brief { curves: &[0.0], grade: 0.025, works: 45.0 };
const ROUND: Brief = Brief { curves: &[0.0, 300.0, -300.0, 600.0, -600.0], grade: 0.008, works: 5.0 };

/// Looks over the map for a gorge with easy ground round it.
fn find() {
    let world = world_at(Place { from: DVec2::ZERO, heading: 0.0 });
    let mut state = 1870u64;
    let mut random = || {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as f64 / (1u64 << 31) as f64
    };
    let mut found = 0;
    for _ in 0..2_000_000 {
        let from = world.home + DVec2::new(random() - 0.5, random() - 0.5) * 300_000.0;
        let place = Place { from: from.round(), heading: (random() * 628.0).round() / 100.0 };
        let ground = |s: f64| {
            let p = place.from + direction(place.heading) * s;
            f64::from(world.terrain.height_at(p.x, p.y))
        };
        let (a, b) = (ground(0.0), ground(APART));
        if (a - b).abs() > 40.0 || a.min(b) < f64::from(SEA_LEVEL) + 3.0 {
            continue;
        }
        let below: Vec<f64> = (0..60).map(|i| a + (b - a) * f64::from(i) / 60.0 - ground(f64::from(i) * 50.0)).collect();
        let deep = below.iter().copied().fold(0.0, f64::max);
        let wide = below.iter().filter(|d| **d > 8.0).count();
        if !(18.0..45.0).contains(&deep) || !(2..=20).contains(&wide) || below.iter().any(|d| *d < -20.0) {
            continue;
        }
        let Some((short, _)) = find_way(&world, place, &SHORT) else { continue };
        let Some((round, legs)) = find_way(&world, place, &ROUND) else { continue };
        let length: f64 = legs.iter().map(|l| l.length).sum();
        println!("{place:.0?} {deep:.0} m deep, {} m wide: ${short:.0}, or ${round:.0} by {length:.0} m", wide * 50);
        found += 1;
        if found == 12 {
            return;
        }
    }
}

impl std::fmt::Debug for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "({}, {}) heading {:.2}", self.from.x, self.from.y, self.heading)
    }
}

/// One line of the comparison.
fn row(what: &str, a: impl ToString, b: impl ToString) {
    println!("  {what:<34}{:>16}{:>16}", a.to_string(), b.to_string());
}

fn compare(a: &Appraisal, b: &Appraisal) {
    row("", "Straight over", "Round");
    let km = |x: &Appraisal| format!("{:.2} km", x.shape.length / 1000.0);
    row("Length", km(a), km(b));
    let grade = |x: &Appraisal| format!("{:.1}% / {:.1}%", 100.0 * x.shape.ruling_out, 100.0 * x.shape.ruling_back);
    row("Ruling grade, out / back", grade(a), grade(b));
    row("Curves", format!("{:.0} deg", a.shape.curvature), format!("{:.0} deg", b.shape.curvature));
    let earth = |x: &Appraisal| format!("{:.0} m3", x.estimate.balance.cut_earth + x.estimate.balance.cut_rock + x.estimate.balance.fill);
    row("Dug and filled", earth(a), earth(b));
    println!("\n  TO BUILD");
    for ((what, x), (_, y)) in a.costs.iter().zip(&b.costs) {
        if *x != Money::ZERO || *y != Money::ZERO {
            row(what.name(), x, y);
        }
    }
    row("Extra pay and board", a.extra_pay, b.extra_pay);
    row("In all", a.estimate.cost(), b.estimate.cost());
    println!("\n  TIME, with three gangs of forty");
    row("Experienced crew-days", format!("{:.0}", a.crew_days), format!("{:.0}", b.crew_days));
    let mut trades: Vec<&str> = Vec::new();
    for (name, _) in a.crew_days_by_trade().into_iter().chain(b.crew_days_by_trade()) {
        if !trades.contains(&name) {
            trades.push(name);
        }
    }
    let of = |x: &Appraisal, name: &str| {
        let days = x.crew_days_by_trade().into_iter().find(|t| t.0 == name).map_or(0.0, |t| t.1);
        format!("{days:.1}")
    };
    for name in trades {
        row(&format!("  {name}"), of(a, name), of(b, name));
    }
    let opens = |x: &Appraisal| {
        let e = &x.estimate;
        e.finishes.map_or("not within reach".into(), |f| format!("{:.0} days", (f - e.made).as_days()))
    };
    row("Opens after", opens(a), opens(b));
    println!("\n  TO KEEP");
    row("Upkeep a year", a.upkeep_a_year(), b.upkeep_a_year());
    for (x, y) in a.over_years.iter().zip(&b.over_years) {
        println!("  Over {} years, a plain sum", x.years);
        row("  building", x.building, y.building);
        row("  upkeep", x.upkeep, y.upkeep);
        row("  renewals", x.renewals, y.renewals);
        row("  working two trains a day each way", x.trains, y.trains);
        row("  in all", x.total(), y.total());
    }
}

fn detail(name: &str, a: &Appraisal) {
    println!("\n{name}");
    for site in &a.sites {
        println!("  {} at {:.0} m, {:.0} m long, {:.0} m", site.name, site.starts, site.length, site.height);
        println!("    {:<34}{:>10}{:>9}{:>11}{:>11}{:>8}", "", "to build", "a year", "10 years", "30 years", "opens");
        for way in &site.ways {
            let mark = if way.chosen { '*' } else { ' ' };
            let days = way.days.map_or("-".into(), |d| format!("{d:+.0} d"));
            let (cost, year) = (way.cost.to_string(), way.a_year.to_string());
            let totals = [way.totals[0].to_string(), way.totals[1].to_string()];
            println!("  {mark} {:<34}{cost:>10}{year:>9}{:>11}{:>11}{days:>8}", way.name, totals[0], totals[1]);
        }
        for (what, why) in &site.refused {
            println!("    {what}: {why}");
        }
        println!("    {}", site.why);
    }
    for warning in &a.warnings {
        println!("  ! {warning}");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "find") {
        return find();
    }
    let given: Vec<f64> = args.iter().filter_map(|a| a.parse().ok()).collect();
    let place = match given[..] {
        [x, z, heading] => Place { from: DVec2::new(x, z), heading },
        _ => Place { from: DVec2::new(23_773.0, -66_404.0), heading: 1.11 },
    };
    let appraise = |name: &str, brief: &Brief| -> Appraisal {
        let mut world = world_at(place);
        let (_, legs) = find_way(&world, place, brief).expect("a way through");
        let id = plan(&mut world, name, &legs).expect("a clean survey");
        world.appraise(id, &Steady::default(), &Terms::default()).expect("the project is there")
    };
    let (short, round) = (appraise("Straight over", &SHORT), appraise("Round", &ROUND));
    println!("From {place:?} to a point {:.1} km off\n", APART / 1000.0);
    compare(&short, &round);
    detail("STRAIGHT OVER", &short);
    detail("ROUND", &round);
}
