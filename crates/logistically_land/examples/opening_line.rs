//! How long the first line takes, and what it costs, with different numbers of gangs and
//! different hours: the 6.3 km from the company's first track toward the logging camp at
//! Thornhurst, on the default map, laid out as the game's `line-to:` step lays it out.
//!
//!   cargo run -p logistically_land --example opening_line
use glam::DVec2;
use logistically_core::{Conditions, GameTime, Money, Sky, Span, Steady};
use logistically_land::{Cover, Forecast, GeologyRules, Proposal, Rules, Tally, WorkPattern, World};
use std::time::Instant;

/// Where the simulation puts Thornhurst on the map of seed 1870.
const CAMP: DVec2 = DVec2::new(950.0, 6865.0);

/// A made-up year with a hard winter: frozen from December to mid-March under half a
/// metre of snow at the worst, and the sun up from 7:30 to 16:30 in January and from 4:30
/// to 19:30 in July.
struct Winter;

impl Sky for Winter {
    fn conditions(&self, time: GameTime, x: f64, z: f64, elevation: f64) -> Conditions {
        let day = time.as_days_into_year();
        let cold = (std::f64::consts::TAU * (day - 15.0) / 365.0).cos();
        let half = 6.0 - 1.5 * cold;
        Steady(Conditions {
            temperature: 8.0 - 14.0 * cold,
            frozen: cold > 0.6,
            snow_depth: (1.25 * (cold - 0.6)).max(0.0),
            sunrise: 12.0 - half,
            sunset: 12.0 + half,
            ..Conditions::FAIR
        })
        .conditions(time, x, z, elevation)
    }
}

trait DayOfYear {
    fn as_days_into_year(&self) -> f64;
}

impl DayOfYear for GameTime {
    fn as_days_into_year(&self) -> f64 {
        (self.0 as f64 / 86_400.0).rem_euclid(365.0)
    }
}

fn order(world: &mut World) -> f64 {
    let before = world.track.lengths().0;
    loop {
        let anchors = world.anchors();
        let from = anchors
            .iter()
            .min_by(|a, b| a.position.distance(CAMP).total_cmp(&b.position.distance(CAMP)))
            .expect("the line has free ends");
        let left = from.position.distance(CAMP);
        if left < 600.0 {
            return world.track.lengths().0 - before;
        }
        let toward = (CAMP - from.position).normalize();
        let mut best: Option<(f64, Proposal)> = None;
        for share in [1.0, 0.7, 0.4] {
            for swing in [0.0f64, 0.25, -0.25, 0.5, -0.5] {
                for lift in [0.0f32, 4.0, -4.0, 8.0, -8.0, 12.0, -12.0] {
                    let aim = from.position + DVec2::from_angle(swing).rotate(toward) * left.min(1500.0) * share;
                    let Some(p) = world.propose(from.anchor, aim, lift) else { continue };
                    let gained = left - p.segment.end().distance(CAMP);
                    if !p.problems.is_empty() || gained < 40.0 {
                        continue;
                    }
                    let score = p.crew_days / gained;
                    if best.as_ref().is_none_or(|b| score < b.0) {
                        best = Some((score, p));
                    }
                }
            }
        }
        world.commit(from.anchor, &best.expect("a way on").1).expect("a clean survey");
    }
}

/// Works the line until it is open, tipping spoil as the game's script does. Returns the
/// days it took and what it cost.
fn build(world: &mut World, sky: &dyn Sky) -> (f64, Money) {
    let (start, funds) = (world.now, world.company.funds);
    while !world.jobs.is_empty() {
        world.advance_under(world.now + Span::HOUR, sky);
        while world.company.spoil > world.rules.spoil_limit / 2.0 {
            if world.tip_spoil(world.home + DVec2::new(3000.0, 3000.0)) <= 0.0 {
                break;
            }
        }
        assert!(world.now < start + Span::days(3000), "never finished");
    }
    ((world.now - start).as_days(), funds - world.company.funds)
}

fn world(gangs: u32, pattern: Option<WorkPattern>, start: i64) -> (World, f64) {
    let mut world = World::new(1870, 1870);
    // Laid out by the same rules every time, so that every run builds the same line.
    let length = order(&mut world);
    world.company.funds = Money::dollars(5e6);
    world.company.crews = gangs;
    world.now = GameTime(0) + Span::days(start);
    if let Some(pattern) = pattern {
        world.rules.labour = Rules::realistic().labour;
        world.company.pattern = pattern;
        world.work_by_gangs();
    }
    (world, length)
}

fn main() {
    let sky = Steady::default();
    let (mut bare, length) = world(2, None, 0);
    let (days, cost) = build(&mut bare, &sky);
    println!("{:.2} km in {} pieces, {:.0} m3 moved", length / 1000.0, bare.track.edges().count() - 1, bare.company.cut + bare.company.fill);
    println!("bare crews round the clock (as before)   {days:6.1} days  {cost}");
    let patterns = [
        ("day shift", WorkPattern::DAY_SHIFT),
        ("two shifts, lamps", WorkPattern::TWO_SHIFTS),
        ("three shifts, lamps", WorkPattern::ROUND_THE_CLOCK),
    ];
    for (name, pattern) in patterns {
        for gangs in [1, 2, 3, 4, 6] {
            let (mut w, _) = world(gangs, Some(pattern), 0);
            let said = days_said(&w, &w.forecast(GameTime(0) + Span::days(1500), &sky));
            let (days, cost) = build(&mut w, &sky);
            println!("{gangs} gangs of 40, {name:<20} {days:6.1} days  {cost}   forecast {said:.1}");
        }
    }
    for (name, start) in [("1 January", 0), ("1 April", 90), ("1 October", 273)] {
        for gangs in [1, 3] {
            let (mut w, _) = world(gangs, Some(WorkPattern::DAY_SHIFT), start);
            let said = days_said(&w, &w.forecast(w.now + Span::days(1500), &Winter));
            let (days, cost) = build(&mut w, &Winter);
            println!("{gangs} gangs, day shift, hard winter, from {name:<10} {days:6.1} days  {cost}   forecast {said:.1}");
        }
    }
    clearing_and_rock();
    let (w, _) = world(4, Some(WorkPattern::DAY_SHIFT), 0);
    let clock = Instant::now();
    for _ in 0..20 {
        std::hint::black_box(w.forecast(GameTime(0) + Span::days(730), &Winter));
    }
    println!("a forecast takes {:.2} ms", clock.elapsed().as_secs_f64() * 1000.0 / 20.0);
}

/// What trees, boulders and rock in the cuttings add to the line, for one gang by day:
/// the same line built with them, and again with nothing in the way and earth all the way
/// down.
fn clearing_and_rock() {
    let (mut with, _) = world(1, Some(WorkPattern::DAY_SHIFT), 0);
    let (mut without, _) = world(1, Some(WorkPattern::DAY_SHIFT), 0);
    let mut rules = *without.cover.rules();
    let c = &mut rules.clearing;
    (c.fell, c.haul, c.grub) = ([0.0; 4], [0.0; 4], [0.0; 4]);
    (c.hole_per_metre3, c.fire, c.muck, c.powder, c.steel) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let deep = GeologyRules { thin: 1e3, ordinary: 1e3, lowland: 1e3, valley: 1e3, ..*without.cover.geology().rules() };
    without.cover = Cover::with_rules(1870, rules, deep);
    if let Some(labour) = &mut without.rules.labour {
        labour.clearing_man_hours = 0.0;
    }
    let sky = Steady::default();
    let (days, cost) = build(&mut with, &sky);
    let (easy_days, easy_cost) = build(&mut without, &sky);
    let mut took = Tally::default();
    for (_, edge) in with.track.edges() {
        took.add(&edge.tally);
    }
    println!("of which, one gang by day: clearing {:.0} man-hours, {}; rock {:.0} man-hours, {}", took.hours.clearing, took.costs.clearing, took.hours.rock, took.costs.rock);
    println!("  {} trees, {} boulders, {:.0} m3 of rock in {:.0} m3 of cuttings, {:.0} kg of powder", took.clearing.trees(), took.clearing.drill.count, took.rock, took.earth + took.rock, took.powder);
    println!("  they add {:.1} days and {}", days - easy_days, cost - easy_cost);
}

fn days_said(world: &World, forecast: &Forecast) -> f64 {
    forecast.finishes.map_or(f64::NAN, |t| (t - world.now).as_days())
}
