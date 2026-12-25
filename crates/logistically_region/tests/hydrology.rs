//! Rivers and lakes on made-up ground under made-up skies.
use glam::DVec2;
use logistically_core::{Conditions, GameTime, Ground, Normals, Sky};
use logistically_region::hydrology::{CoursePoint, Hydrology, LakeKind, Mouth, Rise, Rules, Watercourse};
use logistically_region::{WaterKind, Waters};

/// The same climate everywhere, colder with height.
struct Climate {
    temperature: [f64; 12],
    precipitation: [f64; 12],
}

impl Climate {
    fn steady(temperature: f64, precipitation: f64) -> Climate {
        Climate { temperature: [temperature; 12], precipitation: [precipitation; 12] }
    }
}

impl Sky for Climate {
    fn conditions(&self, _: GameTime, _: f64, _: f64, _: f64) -> Conditions {
        Conditions::FAIR
    }

    fn normals(&self, _: f64, _: f64, elevation: f64) -> Normals {
        Normals { temperature: self.temperature.map(|t| t - 0.0065 * elevation), precipitation: self.precipitation }
    }
}

fn wet() -> Climate {
    Climate::steady(8.0, 100.0)
}

/// Winter -6 C and summer 18 C at the sea.
fn seasons() -> [f64; 12] {
    std::array::from_fn(|m| 6.0 - 12.0 * ((m as f64 - 0.5) / 12.0 * std::f64::consts::TAU).cos())
}

const HALF: f64 = 40_000.0;

/// Falls to the south, with a valley down the middle.
fn valley(x: f64, z: f64) -> f32 {
    (400.0 - z * 0.005 + x.abs() * 0.01) as f32
}

/// A bowl 40 km across and 200 m deep in ground that slopes gently south.
fn bowl(x: f64, z: f64) -> f32 {
    let away = (x * x + z * z).sqrt() / 20_000.0;
    (500.0 - z * 0.001 - 200.0 * (1.0 - away * away).max(0.0)) as f32
}

/// Broken hills with a coast to the east.
fn hills(x: f64, z: f64) -> f32 {
    let wave = |l: f64, a: f64, b: f64| ((x * a + z * b) / l).sin() * ((z * a - x * b) / (l * 1.3)).cos();
    (120.0 - x * 0.006 + 90.0 * wave(9000.0, 0.9, 0.4) + 50.0 * wave(3700.0, 0.5, 0.8) + 25.0 * wave(1500.0, 0.3, 0.9)) as f32
}

fn rules() -> Rules {
    Rules { cell: 1000.0, ..Rules::default() }
}

fn survey(ground: &dyn Ground, sky: &dyn Sky) -> Hydrology {
    Hydrology::survey(ground, sky, HALF, &rules())
}

#[test]
fn a_valley_gathers_one_trunk_river_that_reaches_the_low_edge_and_grows() {
    let water = survey(&valley, &wet());
    let trunk = &water.rivers()[0];
    let end = trunk.points[trunk.points.len() - 1];
    assert_eq!(trunk.mouth, Mouth::MapEdge);
    assert!((end.at.y - HALF).abs() < 1.0, "ends at {}", end.at);
    assert!(end.at.x.abs() < 2000.0);
    assert!(trunk.length() > 60_000.0, "{}", trunk.length());
    for pair in trunk.points.windows(2) {
        assert!(pair[1].flow.mean() >= pair[0].flow.mean());
    }
    assert!(end.flow.mean() > trunk.points[0].flow.mean() * 5.0);
    let to_edge = water.rivers().iter().filter(|r| r.mouth == Mouth::MapEdge).count();
    assert!(water.rivers().iter().all(|r| r.id == trunk.id || r.mouth != Mouth::MapEdge || r.points[0].flow.mean() < end.flow.mean() / 5.0), "{to_edge}");
}

#[test]
fn what_leaves_the_map_is_what_ran_off_it() {
    let water = survey(&valley, &wet());
    let rate = 1.0e6 / 1000.0 / (365.25 * 86_400.0);
    let ran: f64 = water.runoff().cells().iter().map(|r| *r as f64 * rate).sum();
    let left: f64 = water.rivers().iter().filter(|r| r.mouth == Mouth::MapEdge).map(|r| r.points[r.points.len() - 1].flow.mean() as f64).sum();
    assert!(left > ran * 0.8 && left <= ran * 1.001, "{left} of {ran}");
}

#[test]
fn a_bowl_in_wet_country_fills_and_spills() {
    let water = survey(&bowl, &wet());
    let lake = &water.lakes()[0];
    assert_eq!(lake.kind, LakeKind::Fresh);
    assert!(lake.area > 6.0e8, "{}", lake.area);
    assert!(lake.outflow.least() > 0.0);
    let outlet = water.river(lake.outlet.expect("a river leaves it")).expect("which exists");
    assert_eq!(outlet.rise, Rise::Lake(lake.id));
    assert!(outlet.points[0].bank <= lake.level);
    assert!(water.is_water(lake.at));
    // The shore is one ring round the deepest place, about as wide as the lake.
    assert_eq!(lake.shore.len(), 1);
    let ring = &lake.shore[0];
    let within: f64 = (0..ring.len()).map(|i| ring[i].perp_dot(ring[(i + 1) % ring.len()])).sum::<f64>().abs() / 2.0;
    assert!((within / lake.area - 1.0).abs() < 0.15, "{within} {}", lake.area);
}

#[test]
fn the_same_bowl_in_dry_country_does_not_fill() {
    let water = survey(&bowl, &Climate::steady(24.0, 25.0));
    let lake = &water.lakes()[0];
    assert_ne!(lake.kind, LakeKind::Fresh);
    assert!(lake.area < 2.0e8, "{}", lake.area);
    assert_eq!(lake.outflow.most(), 0.0);
    assert!(lake.outlet.is_none());
    assert!(water.sources(lake.at, 1000.0).iter().all(|s| !s.fresh() && s.kind != WaterKind::Sea));
}

#[test]
fn no_rain_makes_no_rivers() {
    let water = survey(&hills, &Climate::steady(15.0, 0.0));
    assert!(water.rivers().is_empty());
    assert!(water.lakes().iter().all(|l| l.kind == LakeKind::Pan));
}

#[test]
fn a_snowy_mountain_makes_a_spring_peak() {
    let mountain = |x: f64, z: f64| valley(x, z) + 500.0;
    let water = survey(&mountain, &Climate { temperature: seasons(), precipitation: [80.0; 12] });
    let trunk = &water.rivers()[0];
    let flow = trunk.points[trunk.points.len() - 1].flow;
    let peak = (1..=12).max_by(|a, b| flow.month(*a).total_cmp(&flow.month(*b)));
    assert!(matches!(peak, Some(4..=6)), "{flow:?}");
    assert!(flow.month(2) < flow.most() * 0.25, "{flow:?}");
}

#[test]
fn a_dry_summer_makes_a_seasonal_river() {
    let precipitation = [90.0, 80.0, 60.0, 20.0, 5.0, 0.0, 0.0, 0.0, 5.0, 30.0, 70.0, 90.0];
    let water = survey(&valley, &Climate { temperature: seasons().map(|t| t + 14.0), precipitation });
    let trunk = &water.rivers()[0];
    let flow = trunk.points[trunk.points.len() - 1].flow;
    assert!(trunk.seasonal());
    assert!(flow.months_at_most(0.0) >= 1 && flow.months_at_most(0.0) <= 8, "{flow:?}");
    assert_eq!(flow.month(8), 0.0);
    assert!(flow.month(1) > 1.0);
}

#[test]
fn a_great_river_runs_on_when_the_brooks_that_feed_it_are_dry() {
    // Hard frost from December to March: only the deep ground water runs.
    let precipitation = [30.0, 30.0, 30.0, 40.0, 60.0, 70.0, 60.0, 50.0, 40.0, 40.0, 35.0, 30.0];
    let water = Hydrology::survey(&hills, &Climate { temperature: seasons().map(|t| t - 2.0), precipitation }, 160_000.0, &rules());
    let dry = |r: &&Watercourse| r.seasonal();
    let greatest = water.rivers().iter().filter(dry).map(|r| r.points[r.points.len() - 1].flow.mean()).fold(0.0, f32::max);
    assert!(water.rivers().iter().filter(dry).count() > 5);
    assert!(water.rivers()[0].points[water.rivers()[0].points.len() - 1].flow.mean() > greatest * 2.0, "{greatest}");
    assert!(!water.rivers()[0].seasonal());
}

#[test]
fn a_river_dwindles_as_it_leaves_the_rain_behind() {
    struct Shadow;
    impl Sky for Shadow {
        fn conditions(&self, _: GameTime, _: f64, _: f64, _: f64) -> Conditions {
            Conditions::FAIR
        }
        fn normals(&self, _: f64, z: f64, _: f64) -> Normals {
            Normals { temperature: [20.0; 12], precipitation: [if z < -32_000.0 { 130.0 } else { 0.0 }; 12] }
        }
    }
    let water = survey(&valley, &Shadow);
    let trunk = &water.rivers()[0];
    let (_, most) = trunk.points.iter().map(|p| (p.along, p.flow.mean())).max_by(|a, b| a.1.total_cmp(&b.1)).expect("points");
    assert!(trunk.points[trunk.points.len() - 1].flow.mean() < most * 0.9);
}

#[test]
fn beds_and_banks_never_rise_downstream_even_through_a_meeting() {
    let water = survey(&hills, &wet());
    assert!(water.rivers().len() > 5);
    for river in water.rivers() {
        assert!(river.points.len() >= 2);
        for pair in river.points.windows(2) {
            assert!(pair[1].bed <= pair[0].bed && pair[1].bank <= pair[0].bank && pair[1].along > pair[0].along);
        }
        assert!(river.points.iter().all(|p| p.bed < p.bank && p.at.is_finite()));
        if let Mouth::River { id, along } = river.mouth {
            let end = river.points[river.points.len() - 1];
            let parent = water.river(id).expect("the river it joins");
            assert!(parent.at(along).at.distance(end.at) < 1.0);
            assert!(end.bed <= parent.at(along).bed + 0.01);
            assert!(parent.joined_by.contains(&(river.id, along)));
            assert!(id < river.id, "the greater river keeps its course");
        }
    }
}

#[test]
fn some_rivers_reach_the_sea_and_stop_at_its_shore() {
    let water = survey(&hills, &wet());
    let to_sea: Vec<_> = water.rivers().iter().filter(|r| r.mouth == Mouth::Sea).collect();
    assert!(!to_sea.is_empty());
    for river in to_sea {
        let end = river.points[river.points.len() - 1].at;
        let coast = water.coast().map(|[a, b]| {
            let run = b - a;
            (a + run * ((end - a).dot(run) / run.length_squared()).clamp(0.0, 1.0)).distance(end)
        });
        assert!(coast.fold(f64::MAX, f64::min) < 50.0, "{end}");
    }
}

#[test]
fn a_crossing_reports_width_and_depth_by_month() {
    let water = survey(&valley, &Climate { temperature: seasons(), precipitation: [80.0; 12] });
    let (from, to) = (DVec2::new(-4000.0, 25_300.0), DVec2::new(4000.0, 25_300.0));
    let met = water.crossings(from, to);
    let river = met.iter().max_by(|a, b| a.flow.mean().total_cmp(&b.flow.mean())).expect("the river is met");
    assert_eq!(river.kind, WaterKind::River);
    assert!((river.along - (river.at.x + 4000.0)).abs() < 1.0);
    let (high, low) = if river.flow.month(4) > river.flow.month(2) { (4, 2) } else { (2, 4) };
    assert!(river.width.month(high) > river.width.month(low) && river.depth.month(high) > river.depth.month(low));
    assert!(river.width.least() > 3.0 && river.depth.most() < 10.0, "{river:?}");
    assert!(met.windows(2).all(|p| p[0].along <= p[1].along));
    // In steps, each river is met just as often.
    let steps: usize = (0..80)
        .map(|k| water.crossings(from.lerp(to, k as f64 / 80.0), from.lerp(to, (k + 1) as f64 / 80.0)).len())
        .sum();
    assert_eq!(steps, met.len());
}

#[test]
fn a_river_is_narrower_and_deeper_where_hills_shut_it_in() {
    let gorge = |x: f64, z: f64| {
        let shut = (1.0 - ((z - 10_000.0) / 6000.0).powi(2)).max(0.0);
        valley(x, z) + (x.abs().min(4000.0) * 0.08 * shut) as f32
    };
    let water = survey(&gorge, &wet());
    let trunk = &water.rivers()[0];
    let near = |z: f64| trunk.points.iter().min_by(|a, b| (a.at.y - z).abs().total_cmp(&(b.at.y - z).abs())).expect("points");
    let (above, within) = (near(0.0), near(10_000.0));
    // For the flow each carries, as the gorge has gathered more.
    let (width, depth) = (|p: &CoursePoint| p.width / p.bank_full.sqrt(), |p: &CoursePoint| p.depth / p.bank_full.powf(0.4));
    assert!(width(within) < width(above) * 0.7 && depth(within) > depth(above) * 1.2, "{within:?} {above:?}");
}

#[test]
fn wells_give_more_where_more_rain_sinks_in() {
    let (wet, dry) = (survey(&valley, &wet()), survey(&valley, &Climate::steady(22.0, 40.0)));
    let at = DVec2::new(5000.0, 5000.0);
    assert!(wet.ground_water(at).least() > 0.0005, "{:?}", wet.ground_water(at));
    assert!(dry.ground_water(at).most() < wet.ground_water(at).least() / 10.0);
}

#[test]
fn a_ford_is_shallower_than_the_river_and_most_so_at_low_water() {
    let water = survey(&valley, &Climate { temperature: seasons(), precipitation: [80.0; 12] });
    let met = water.crossings(DVec2::new(-4000.0, 25_300.0), DVec2::new(4000.0, 25_300.0));
    let river = met.iter().max_by(|a, b| a.flow.mean().total_cmp(&b.flow.mean())).expect("the river is met");
    let ford = water.ford_depth(river);
    let share: Vec<f32> = (0..12).map(|m| ford.0[m] / river.depth.0[m]).collect();
    assert!(share.iter().all(|s| (0.4..0.8).contains(s)), "{share:?}");
    let (low, high) = ((0..12).min_by(|a, b| river.flow.0[*a].total_cmp(&river.flow.0[*b])), (0..12).max_by(|a, b| river.flow.0[*a].total_cmp(&river.flow.0[*b])));
    assert!(share[low.expect("a month")] < share[high.expect("a month")]);
}

#[test]
fn ice_bears_a_wagon_late_in_a_hard_winter_and_never_in_a_mild_one() {
    let mut hard = seasons().map(|t| t - 8.0);
    hard[3] = 1.0;
    let ice = survey(&valley, &Climate { temperature: hard, precipitation: [50.0; 12] }).ice(DVec2::ZERO);
    assert!(ice[0] && ice[1] && !ice[6] && !ice[10], "{ice:?}");
    assert_eq!(survey(&valley, &wet()).ice(DVec2::ZERO), [false; 12]);
}

#[test]
fn a_line_over_a_lake_crosses_its_width() {
    let water = survey(&bowl, &wet());
    let met = water.crossings(DVec2::new(-30_000.0, 100.0), DVec2::new(30_000.0, 100.0));
    let lake: Vec<_> = met.iter().filter(|c| c.kind == WaterKind::Lake).collect();
    assert_eq!(lake.len(), 1);
    assert!((25_000.0..42_000.0).contains(&lake[0].width.mean()), "{}", lake[0].width.mean());
    assert!((100.0..=200.0).contains(&lake[0].depth.mean()), "{}", lake[0].depth.mean());
    assert!(lake[0].at.x.abs() < 2000.0);
}

#[test]
fn sources_come_nearest_first_and_each_water_once() {
    let water = survey(&hills, &wet());
    let mut some = 0;
    for k in 0..200 {
        let at = DVec2::new((k * 7919 % 80_000) as f64 - HALF, (k * 6101 % 80_000) as f64 - HALF);
        let near = water.near(at, 12_000.0);
        assert!(near.windows(2).all(|p| p[0].distance <= p[1].distance));
        assert!(near.iter().all(|n| n.distance <= 12_000.0 && (n.at.distance(at) - n.distance).abs() < 1e-6));
        // The nearest river is the one a search of every point finds.
        let slow = water.rivers().iter().flat_map(|r| r.points.windows(2)).map(|p| {
            let run = p[1].at - p[0].at;
            (p[0].at + run * ((at - p[0].at).dot(run) / run.length_squared()).clamp(0.0, 1.0)).distance(at)
        });
        let slow = slow.fold(f64::MAX, f64::min);
        let quick = near.iter().find(|n| matches!(n.body, logistically_region::hydrology::Body::River { .. })).map(|n| n.distance);
        if slow <= 12_000.0 {
            assert!(quick.is_some_and(|q| (q - slow).abs() < 1e-6), "{quick:?} {slow}");
            some += 1;
        }
    }
    assert!(some > 100);
}

#[test]
fn the_survey_is_the_same_every_time() {
    let sky = Climate { temperature: seasons(), precipitation: [70.0; 12] };
    let (a, b) = (survey(&hills, &sky), survey(&hills, &sky));
    assert_eq!(a.rivers(), b.rivers());
    assert_eq!(a.lakes(), b.lakes());
}

#[test]
fn a_map_wholly_under_the_sea_or_wholly_flat_is_no_trouble() {
    let sea = survey(&|_: f64, _: f64| -50.0f32, &wet());
    assert!(sea.rivers().is_empty() && sea.is_water(DVec2::ZERO));
    let flat = survey(&|_: f64, _: f64| 10.0f32, &wet());
    assert!(!flat.is_water(DVec2::new(100.0, 100.0)) || !flat.rivers().is_empty());
    assert!(flat.crossings(DVec2::ZERO, DVec2::ZERO).is_empty());
}

/// Run in release: `cargo test -p logistically_region --release --test hydrology -- --ignored --nocapture`.
#[test]
#[ignore = "takes seconds; prints how long a survey of the whole map takes"]
fn a_million_cells_in_good_time() {
    let sky = Climate { temperature: seasons(), precipitation: [70.0; 12] };
    for rules in [Rules::default(), Rules::preview()] {
        let cell = rules.cell;
        let start = std::time::Instant::now();
        let water = Hydrology::survey(&hills, &sky, 524_288.0, &rules);
        println!("{cell} m cells: {:.2} s, {} rivers, {} lakes", start.elapsed().as_secs_f64(), water.rivers().len(), water.lakes().len());
        let start = std::time::Instant::now();
        let mut met = 0;
        for k in 0..50_000u64 {
            let at = |n: u64| (k.wrapping_mul(n) % 1_000_000) as f64 - 500_000.0;
            let from = DVec2::new(at(7919), at(6101));
            met += water.sources(from, 10_000.0).len() + water.crossings(from, from + DVec2::new(1000.0, 400.0)).len();
        }
        println!("  50,000 places asked for sources within 10 km and one crossing: {:.2} s, {met} answers", start.elapsed().as_secs_f64());
    }
}
