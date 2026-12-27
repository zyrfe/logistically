//! Rivers and lakes on made-up ground under made-up skies.
use glam::DVec2;
use logistically_core::{Conditions, GameTime, Ground, Normals, Sky};
use logistically_region::hydrology::{Body, CoursePoint, Fitted, FittedLake, FittedMouth, FittedPoint, Hydrology, LakeKind, Mouth, Rise, RiverId, Rules, Watercourse};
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
        let quick = near.iter().find(|n| matches!(n.body, Body::River { .. })).map(|n| n.distance);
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

/// Every river led through other places, drawn at a finer grain with its bends, starting so
/// many metres lower down, and its own banks two metres lower.
fn led(water: &Hydrology, head: f64, spacing: f64, to: &dyn Fn(DVec2) -> DVec2) -> Vec<Fitted> {
    let lead = |river: &Watercourse| {
        let head = head.min(river.length() * 0.3);
        let parts = ((river.length() - head) / spacing).ceil().max(1.0) as usize;
        let point = |k: usize| {
            let surveyed = head + (river.length() - head) * k as f64 / parts as f64;
            let old = river.at(surveyed);
            FittedPoint { at: to(old.at), surveyed, bed: old.bed - 2.0, bank: old.bank - 2.0, width: old.width }
        };
        Fitted { id: river.id, points: (0..=parts).map(point).collect(), mouth: FittedMouth::AsSurveyed }
    };
    water.rivers().iter().map(lead).collect()
}

/// Everything the general questions answer over a spread of places and lines.
fn answers(water: &Hydrology) -> String {
    let place = |k: i64| DVec2::new((k * 7919 % 80_000) as f64 - HALF, (k * 6101 % 80_000) as f64 - HALF);
    let mut all = format!("{:?} {:?}", water.rivers(), water.lakes());
    for k in 0..300 {
        let (at, to) = (place(k), place(k + 1));
        let crossings = water.crossings(at, to);
        let fords: Vec<_> = crossings.iter().map(|c| water.ford_depth(c)).collect();
        all += &format!("{:?} {crossings:?} {fords:?} {:?} {:?} {}", water.sources(at, 9000.0), water.nearest_river(at, 9000.0), water.ice(at), water.is_water(at));
    }
    all
}

#[test]
fn a_river_led_through_another_place_is_met_there_and_not_where_it_was() {
    let aside = DVec2::new(600.0, 0.0);
    // Wet enough that the trunk is open water.
    let before = survey(&valley, &Climate::steady(8.0, 400.0));
    let mut after = before.clone();
    assert_eq!(after.refit(&led(&before, 0.0, 90.0, &|at| at + aside)), []);

    let trunk = &before.rivers()[0];
    let old = trunk.at(trunk.length() * 0.8);
    assert!(before.is_water(old.at) && !before.is_water(old.at + aside));
    assert!(!after.is_water(old.at) && after.is_water(old.at + aside));

    let across = DVec2::new(3000.0, 0.0);
    // The river may wind over the line more than once.
    let met = |water: &Hydrology, place: DVec2| {
        let met = water.crossings(old.at - across, old.at + across);
        met.into_iter().min_by(|a, b| a.at.distance(place).total_cmp(&b.at.distance(place))).expect("the river is met")
    };
    let (was, is) = (met(&before, old.at), met(&after, old.at + aside));
    assert!(was.at.distance(old.at) < 1.0 && is.at.distance(old.at + aside) < 1.0, "{was:?} {is:?}");
    assert!((is.along - was.along - 600.0).abs() < 1.0);
    assert_eq!((is.flow, after.ice(is.at)), (was.flow, before.ice(is.at)));
    assert!((is.depth.mean() - was.depth.mean()).abs() < 0.01);
    assert!((after.ford_depth(&is).mean() - before.ford_depth(&was).mean()).abs() < 0.01);

    let (id, along) = after.nearest_river(old.at + aside, 100.0).expect("it is there");
    let found = after.river(id).expect("which exists").at(along);
    assert_eq!(id, trunk.id);
    assert!(found.at.distance(old.at + aside) < 1.0 && (found.bank - (old.bank - 2.0)).abs() < 0.01, "{found:?} {old:?}");
    let source = after.sources(old.at, 5000.0).into_iter().find(|s| s.flow == is.flow).expect("a source");
    assert!((source.distance - 600.0).abs() < 60.0, "{source:?}");
}

#[test]
fn rivers_keep_their_water_when_their_lines_are_moved() {
    // Brooks count as rivers here, so that many join.
    let rules = Rules { river_flow: 0.1, shortest: 1000.0, ..rules() };
    let before = Hydrology::survey(&hills, &Climate { temperature: seasons(), precipitation: [45.0; 12] }, HALF, &rules);
    let mut after = before.clone();
    let bend = |at: DVec2| at + DVec2::new((at.y / 900.0).sin(), (at.x / 700.0).cos()) * 250.0;
    let lines = led(&before, 3000.0, 90.0, &bend);
    assert_eq!(after.refit(&lines), []);
    assert_eq!(after.lakes(), before.lakes());
    assert_eq!(after.rivers().len(), before.rivers().len());
    let mut meetings = 0;
    for ((old, new), line) in before.rivers().iter().zip(after.rivers()).zip(&lines) {
        assert_eq!((new.id, new.rise, new.seasonal()), (old.id, old.rise, old.seasonal()));
        for (point, fitted) in new.points.iter().zip(&line.points) {
            let was = old.at(fitted.surveyed);
            assert_eq!((point.flow, point.bank_full, point.depth), (was.flow, was.bank_full, was.depth));
            assert!(new.at(point.along).at.distance(point.at) < 1e-6);
        }
        assert!(new.points.windows(2).all(|p| p[1].bed <= p[0].bed && p[1].bank <= p[0].bank && p[1].along >= p[0].along));
        assert!(new.joined_by.windows(2).all(|p| p[0].1 <= p[1].1));
        // Whatever joined it still does, on the line where it now is.
        let names = |r: &Watercourse| { let mut all: Vec<RiverId> = r.joined_by.iter().map(|j| j.0).collect(); all.sort(); all };
        assert_eq!(names(old), names(new));
        for (id, along) in &new.joined_by {
            let other = after.river(*id).expect("which exists");
            assert_eq!(other.mouth, Mouth::River { id: new.id, along: *along });
            assert!(other.points[other.points.len() - 1].at.distance(new.at(*along).at) < 0.5);
            meetings += 1;
        }
    }
    assert!(meetings > 10, "{meetings}");
}

#[test]
fn a_river_left_out_is_led_to_the_one_it_joins() {
    let before = survey(&hills, &wet());
    let parent = before.rivers().iter().max_by_key(|r| r.joined_by.len()).expect("rivers");
    let mut after = before.clone();
    let mut lines = led(&before, 0.0, 200.0, &|at| at + DVec2::new(300.0, 200.0));
    lines.retain(|l| l.id == parent.id);
    after.refit(&lines);
    let new = after.river(parent.id).expect("which exists");
    assert!(!new.joined_by.is_empty());
    for (id, along) in &new.joined_by {
        let (old, other) = (before.river(*id).expect("exists"), after.river(*id).expect("exists"));
        let last = old.points.len() - 1;
        assert_eq!(old.points[..last], other.points[..last]);
        assert!(other.points[last].at.distance(new.at(*along).at) < 0.5);
    }
}

#[test]
fn a_survey_never_refitted_answers_as_before() {
    let sky = Climate { temperature: seasons(), precipitation: [70.0; 12] };
    let water = survey(&hills, &sky);
    let mut left = water.clone();
    // Nothing to move, and nothing that can be: a river there is none of, one with a single
    // point, and one with a point that is not a number.
    assert_eq!(left.refit(&[]), []);
    let good = led(&water, 0.0, 500.0, &|at| at);
    let mut short = good[0].clone();
    short.points.truncate(1);
    let mut broken = good[1].clone();
    broken.points[1].at.x = f64::NAN;
    let unknown = Fitted { id: RiverId(1_000_000), ..good[0].clone() };
    assert_eq!(left.refit(&[unknown, short, broken]), [RiverId(1_000_000), RiverId(0), RiverId(1)]);
    assert_eq!(answers(&left), answers(&water));

    // The same lines twice over give the same country; a river named twice is moved once.
    let (mut a, mut b) = (water.clone(), water.clone());
    let lines = led(&water, 2000.0, 120.0, &|at| at + DVec2::new(200.0, -150.0));
    let mut twice = lines.clone();
    twice.push(good[0].clone());
    assert_eq!((a.refit(&lines), b.refit(&twice)), (vec![], vec![RiverId(0)]));
    assert_eq!(answers(&a), answers(&b));
    assert_ne!(answers(&a), answers(&water));
}

/// Of the rivers that join another well below its spring, the one with the most water.
fn greatest_joiner(water: &Hydrology) -> (RiverId, RiverId, f64) {
    let joins = water.rivers().iter().filter_map(|r| match r.mouth {
        Mouth::River { id, along } => Some((r, id, along)),
        _ => None,
    });
    let (river, parent, along) = joins
        .max_by(|a, b| a.0.at(a.0.length()).flow.mean().total_cmp(&b.0.at(b.0.length()).flow.mean()))
        .expect("some river joins another");
    (river.id, parent, along)
}

#[test]
fn a_river_that_comes_to_the_sea_first_no_longer_feeds_the_one_it_was_to_join() {
    let rules = Rules { river_flow: 0.1, shortest: 1000.0, ..rules() };
    let before = Hydrology::survey(&hills, &wet(), HALF, &rules);
    let (id, parent, joined) = greatest_joiner(&before);
    let mut lines = led(&before, 0.0, 100.0, &|at| at);
    // It ends half way.
    let line = &mut lines[id.0 as usize];
    line.points.truncate(line.points.len() / 2);
    line.mouth = FittedMouth::Sea;
    let end = line.points[line.points.len() - 1].at;
    let mut after = before.clone();
    assert_eq!(after.refit(&lines), []);

    let river = after.river(id).expect("it is still there");
    assert_eq!((river.mouth, river.points[river.points.len() - 1].at), (Mouth::Sea, end));
    let (old, new) = (before.river(parent).expect("exists"), after.river(parent).expect("exists"));
    assert!(old.joined_by.iter().any(|j| j.0 == id) && new.joined_by.iter().all(|j| j.0 != id));
    let brought = before.river(id).map(|r| r.at(r.length()).flow.mean()).expect("exists");
    assert_eq!(old.at(joined - 600.0).flow, new.at(joined - 600.0).flow);
    // All of it is missing from there to the sea, through whatever the parent runs into.
    let (mut at, mut looked) = (Some((parent, joined + 200.0)), 0);
    while let Some((id, along)) = at {
        let (old, new) = (before.river(id).expect("exists"), after.river(id).expect("exists"));
        for place in [along, old.length()] {
            let lost = old.at(place).flow.mean() - new.at(place).flow.mean();
            assert!((lost / brought - 1.0).abs() < 0.02, "{lost} of {brought}");
            looked += 1;
        }
        at = if let Mouth::River { id, along } = old.mouth { Some((id, along + 200.0)) } else { None };
    }
    assert!(looked > 1);
    // The parent is met as before, and the old way to it no more.
    let old_way = before.river(id).map(|r| r.at(r.length() * 0.75).at).expect("exists");
    assert!(before.nearest_river(old_way, 50.0).is_some_and(|r| r.0 == id));
    assert!(after.nearest_river(old_way, 50.0).is_none_or(|r| r.0 != id));
}

#[test]
fn a_river_that_no_longer_reaches_a_lake_is_missed_below_its_outlet() {
    let rules = Rules { river_flow: 0.1, shortest: 1000.0, ..rules() };
    let before = Hydrology::survey(&bowl, &wet(), HALF, &rules);
    let lake = &before.lakes()[0];
    let outlet = lake.outlet.expect("a river leaves it");
    let id = lake.fed_by[0];
    let mut lines = led(&before, 0.0, 200.0, &|at| at);
    lines[id.0 as usize].mouth = FittedMouth::Sea;
    let mut after = before.clone();
    after.refit(&lines);
    let brought = before.river(id).map(|r| r.at(r.length()).flow.mean()).expect("exists");
    let new = &after.lakes()[0];
    assert!(!new.fed_by.contains(&id) && new.outlet == Some(outlet));
    assert!(((lake.outflow.mean() - new.outflow.mean()) / brought - 1.0).abs() < 0.02);
    let leaves = |water: &Hydrology| water.river(outlet).expect("exists").points[0].flow.mean();
    assert!(((leaves(&before) - leaves(&after)) / brought - 1.0).abs() < 0.05, "{} {} {brought}", leaves(&before), leaves(&after));
}

#[test]
fn a_lake_lies_within_its_new_shore_and_nowhere_else() {
    let before = survey(&bowl, &wet());
    let old = before.lakes()[0].clone();
    // Round, lower by 80 m, with an island in it.
    let circle = |middle: DVec2, radius: f64, points: usize| -> Vec<DVec2> {
        (0..points).map(|k| middle + DVec2::from_angle(k as f64 / points as f64 * std::f64::consts::TAU) * radius).collect()
    };
    let level = old.level - 80.0;
    let middle = DVec2::new(300.0, -200.0);
    let (radius, isle) = (14_000.0, DVec2::new(6000.0, 0.0));
    let mut island = circle(isle, 1500.0, 90);
    island.reverse();
    let mut after = before.clone();
    let new = FittedLake { id: old.id, level, shore: vec![circle(middle, radius, 900), island] };
    assert_eq!(after.refit_lakes(&[new.clone()], &bowl), []);

    let lake = &after.lakes()[0];
    assert_eq!((lake.level, lake.kind, lake.outlet, &lake.fed_by, lake.outflow), (level, old.kind, old.outlet, &old.fed_by, old.outflow));
    assert!((lake.area / (std::f64::consts::PI * (radius * radius - 1500.0 * 1500.0)) - 1.0).abs() < 0.001);
    assert!((lake.floor - 300.0).abs() < 1.0 && lake.at.length() < 1000.0, "{} at {}", lake.floor, lake.at);
    assert!((lake.depth.most() - (level - lake.floor)).abs() < 0.01 && lake.volume > 0.0);
    for k in 0..4000 {
        let at = DVec2::new((k * 7919 % 50_000) as f64 - 25_000.0, (k * 6101 % 50_000) as f64 - 25_000.0);
        let off = (at.distance(middle) - radius).abs().min((at.distance(isle) - 1500.0).abs());
        let within = at.distance(middle) < radius && at.distance(isle) > 1500.0;
        let near = after.near(at, 200.0).into_iter().any(|n| n.body == Body::Lake(old.id));
        assert!(off < 5.0 || near == (within || off < 200.0), "{at}");
        // A river may run where the lake was.
        assert!(off < 5.0 || !within || after.is_water(at), "{at}");
        assert!(off < 5.0 || within || !after.is_water(at) || after.nearest_river(at, 500.0).is_some(), "{at}");
    }
    // A line over it meets it on either side of the island.
    let met = after.crossings(DVec2::new(-20_000.0, 10.0), DVec2::new(20_000.0, 10.0));
    let lakes: Vec<_> = met.iter().filter(|c| c.kind == WaterKind::Lake).collect();
    assert_eq!(lakes.len(), 2, "{met:?}");
    assert!((lakes[0].width.mean() - 18_200.0).abs() < 30.0 && lakes[0].depth.mean() > 50.0, "{:?}", lakes[0]);
    assert!((lakes[1].width.mean() - 6800.0).abs() < 30.0);

    let mut again = after.clone();
    let broken = FittedLake { shore: vec![vec![DVec2::ZERO; 2]], ..new.clone() };
    let unknown = FittedLake { id: logistically_region::hydrology::LakeId(99), ..new.clone() };
    assert_eq!(again.refit_lakes(&[broken, unknown], &bowl), [old.id, logistically_region::hydrology::LakeId(99)]);
    assert_eq!(answers(&again), answers(&after));
}

#[test]
fn a_line_taken_in_steps_that_join_on_a_river_meets_it_once() {
    let mut water = survey(&hills, &wet());
    let bend = |at: DVec2| at + DVec2::new((at.y / 900.0).sin(), (at.x / 700.0).cos()) * 250.0;
    water.refit(&led(&water, 0.0, 90.0, &bend));
    let mut looked = 0;
    for river in water.rivers() {
        for k in 1..(river.length() / 300.0) as usize {
            let at = river.at(k as f64 * 300.0).at;
            let across = DVec2::from_angle(k as f64 * 2.4) * 300.0;
            let (from, to) = (at - across, at + across);
            let count = |a: DVec2, b: DVec2| water.crossings(a, b).iter().filter(|c| c.kind == WaterKind::River).count();
            // The middle joint is on the river, as nearly as numbers have it.
            let joints: Vec<DVec2> = (0..=12).map(|i| from.lerp(to, i as f64 / 12.0)).collect();
            let steps: usize = joints.windows(2).map(|p| count(p[0], p[1])).sum();
            // The joints of the steps are rounded too, so a line may pass just by a bend;
            // but never by a river that its two ends lie on either side of.
            let whole = count(from, to);
            assert!(steps % 2 == whole % 2 && steps >= 1, "{steps} in steps and {whole} at once at {at}");
            looked += 1;
        }
    }
    assert!(looked > 300, "{looked}");
}

/// Run as the timing below.
#[test]
#[ignore = "takes seconds; prints how long it takes to move every river of the whole map"]
fn every_river_moved_in_good_time() {
    let sky = Climate { temperature: seasons(), precipitation: [70.0; 12] };
    let before = Hydrology::survey(&hills, &sky, 524_288.0, &Rules::default());
    let bend = |at: DVec2| at + DVec2::new((at.y / 900.0).sin(), (at.x / 700.0).cos()) * 250.0;
    let lines = led(&before, 1000.0, 75.0, &bend);
    let mut after = before.clone();
    let start = std::time::Instant::now();
    after.refit(&lines);
    let took = start.elapsed().as_secs_f64();
    let points = |w: &Hydrology| w.rivers().iter().map(|r| r.points.len()).sum::<usize>();
    println!("{:.3} s for {} rivers, {} points before, {} after", took, before.rivers().len(), points(&before), points(&after));
    for (name, water) in [("before", &before), ("after", &after)] {
        let start = std::time::Instant::now();
        let mut met = 0;
        for k in 0..100_000i64 {
            let at = DVec2::new((k * 7919 % 1_000_000) as f64 - 500_000.0, (k * 610_153 % 1_000_000) as f64 - 500_000.0);
            met += water.crossings(at, at + DVec2::new(1500.0, 900.0)).len();
        }
        let crossings = start.elapsed().as_secs_f64();
        let start = std::time::Instant::now();
        for k in 0..100_000i64 {
            let at = DVec2::new((k * 7919 % 1_000_000) as f64 - 500_000.0, (k * 610_153 % 1_000_000) as f64 - 500_000.0);
            met += usize::from(water.nearest_river(at, 3000.0).is_some()) + usize::from(water.is_water(at));
        }
        println!("{name}: a crossing {:.1} us, near and is_water {:.1} us, {met} met", crossings * 10.0, start.elapsed().as_secs_f64() * 10.0);
    }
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
