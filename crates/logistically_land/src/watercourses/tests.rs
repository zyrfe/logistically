use super::*;
use crate::{Terrain, WORLD_HALF};
use std::sync::{Arc, OnceLock};

const HALF: f64 = 20_000.0;

/// A tilted plain with hummocks on it, falling to a sea in the west.
fn plain(at: DVec2) -> f32 {
    let hummocks = crate::noise::fbm(at.x / 700.0, at.y / 700.0, 3, 5);
    0.004 * (at.x + 12_000.0) as f32 + 6.0 * hummocks
}

fn surveyed(ends: &[(f64, f64)], width: f32, depth: f32, mouth: RiverMouth) -> SurveyedRiver {
    let mut line = Vec::new();
    for w in ends.windows(2) {
        let (a, b) = (DVec2::from(w[0]), DVec2::from(w[1]));
        let count = (a.distance(b) / 500.0).ceil() as usize;
        line.extend((0..count).map(|k| a.lerp(b, k as f64 / count as f64)));
    }
    line.extend(ends.last().map(|e| DVec2::from(*e)));
    let points = line.into_iter().map(|at| SurveyedPoint { at, bank: plain(at), width, depth, usual: 0.4 * depth });
    SurveyedRiver { points: points.collect(), from: None, mouth, seasonal: false }
}

/// A river to the sea and a brook that joins it, and a lake with a river out of it.
fn country() -> &'static Watercourses {
    static MADE: OnceLock<Watercourses> = OnceLock::new();
    MADE.get_or_init(|| {
        let lake = DVec2::new(11_000.0, -11_000.0);
        let ring = (0..24).map(|k| lake + DVec2::from_angle(f64::from(k) * std::f64::consts::TAU / 24.0) * 1_500.0);
        let lakes = [SurveyedLake { level: 90.0, water: LakeWater::Fresh, shore: vec![ring.collect()] }];
        let rivers = [
            surveyed(&[(15_000.0, 3_000.0), (2_000.0, 0.0), (-12_500.0, -2_000.0)], 120.0, 4.0, RiverMouth::Sea),
            surveyed(&[(9_000.0, 11_000.0), (2_000.0, 0.0)], 12.0, 1.0, RiverMouth::River(0)),
            SurveyedRiver { from: Some(0), ..surveyed(&[(9_500.0, -11_000.0), (-12_500.0, -12_000.0)], 30.0, 2.0, RiverMouth::Sea) },
        ];
        Watercourses::fit_to(&plain, 5, HALF, &rivers, &lakes)
    })
}

fn carved(at: DVec2) -> f32 {
    country().carve(at.x, at.y, plain(at))
}

#[test]
fn no_river_runs_uphill_and_the_ground_on_its_line_is_its_bed() {
    let waters = country();
    assert_eq!(waters.rivers().len(), 3);
    for river in waters.rivers() {
        for pair in river.points.windows(2) {
            // It may shoal where it opens out to the sea.
            let last = river.points[river.points.len() - 1].along;
            let shoals = river.mouth == RiverMouth::Sea && last - pair[1].along < 2_500.0;
            assert!(pair[1].bed <= pair[0].bed || shoals, "{pair:?}");
            assert!(pair[1].surface <= pair[0].surface && pair[1].bank <= pair[0].bank);
            assert!(pair[1].along > pair[0].along);
        }
        let last = river.points.len() - 1;
        for (k, p) in river.points.iter().enumerate() {
            assert!(p.bed < p.surface && p.surface <= p.bank, "{p:?}");
            // The last of a tributary lies in the bed of the river it joins.
            if k > 4 && k + 6 < last {
                // Off the shore the sea's own bed may lie deeper.
                let bed = p.bed.min(if p.surface <= SEA_LEVEL { p.ground } else { p.bed });
                assert!((carved(p.at) - bed).abs() < 0.3, "{} on the ground, {p:?}", carved(p.at));
            }
        }
        // It is led by the low ground: hardly anywhere is it far below or above it.
        let far = river.points.iter().filter(|p| !(-3.0..8.0).contains(&p.cut())).count();
        assert!(far * 10 < river.points.len(), "{far} of {}", river.points.len());
    }
    let (river, brook) = (&waters.rivers()[0].points, &waters.rivers()[1].points);
    let joint = brook[brook.len() - 1];
    let (n, met) = waters.nearest_river(joint.at, 500.0).unwrap();
    assert!(n < 2 && met.at.distance(joint.at) < 1.0);
    assert!(river.windows(2).any(|w| w[0].at.distance(joint.at) < 200.0 && (w[0].surface - joint.surface).abs() < 0.2));
    assert_eq!(river[river.len() - 1].surface, SEA_LEVEL);
}

#[test]
fn ground_away_from_water_is_left_to_the_bit_and_there_are_no_steps() {
    let waters = country();
    let (mut left, mut changed) = (0, 0);
    for k in 0..200 * 200 {
        let at = DVec2::new(f64::from(k % 200) - 99.5, f64::from(k / 200) - 99.5) * 180.0;
        let (before, after) = (plain(at), carved(at));
        if !waters.touches(at, 0.0) {
            assert_eq!(before.to_bits(), after.to_bits());
            left += 1;
        }
        changed += usize::from(before.to_bits() != after.to_bits());
        // Nowhere, not even where a lookup square ends, is there a cliff.
        let step = [DVec2::X, DVec2::Y].map(|by| (carved(at + by * 0.5) - after).abs());
        assert!(step.iter().all(|s| *s < 1.5), "{step:?} at {at}");
    }
    assert!(left > 5_000 && changed > 500, "{left} left, {changed} changed");
    for k in 0..4_000 {
        // Across the edges of the squares near the river.
        let z = -4_000.0 + 2.0 * f64::from(k);
        for x in [-LOOKUP, 0.0, LOOKUP] {
            let (a, b) = (carved(DVec2::new(x - 0.01, z)), carved(DVec2::new(x + 0.01, z)));
            assert!((a - b).abs() < 0.1, "{a} and {b} either side of {x} {z}");
        }
    }
}

#[test]
fn a_lake_lies_below_its_level_within_its_shore_and_the_ground_above_it_without() {
    let waters = country();
    let lake = &waters.lakes()[0];
    let mut wet = 0;
    for k in 0..100 * 100 {
        let at = DVec2::new(11_000.0, -11_000.0) + DVec2::new(f64::from(k % 100) - 49.5, f64::from(k / 100) - 49.5) * 45.0;
        let shore = lake.landing(at).distance(at);
        // Its outlet breaks the shore.
        if shore < 1.0 || waters.nearest_river(at, 60.0).is_some() {
            continue;
        }
        let ground = carved(at);
        if lake.holds(at) {
            assert!(ground < lake.level, "{ground} in the lake at {at}, {shore} from the shore");
            let water = waters.water_at(at.x, at.y, ground).unwrap();
            assert!(water.kind == WaterKind::Lake(0) && water.surface == lake.level && !water.flowing);
            wet += 1;
        } else if shore < LAKE_BANK as f64 {
            assert!(ground > lake.level, "{ground} outside the lake at {at}, {shore} from the shore");
            assert!(waters.water_at(at.x, at.y, ground).is_none());
        }
    }
    assert!(wet > 1_000, "{wet}");
}

#[test]
fn water_is_in_the_channel_and_not_on_the_plain() {
    let waters = country();
    let river = &waters.rivers()[0].points;
    let (a, b) = (river[river.len() / 2], river[river.len() / 2 + 1]);
    let across = (b.at - a.at).normalize().perp();
    let at = |off: f64| {
        let p = a.at + across * off;
        waters.water_at(p.x, p.y, carved(p))
    };
    let middle = at(0.0).unwrap();
    assert!(middle.flowing && middle.kind == WaterKind::River(0) && (middle.depth - 1.6).abs() < 0.3, "{middle:?}");
    assert!((middle.flood - middle.surface - 2.4).abs() < 0.3, "{middle:?}");
    assert!(at(40.0).is_some() && at(-40.0).is_some() && at(75.0).is_none() && at(-75.0).is_none());
    // Ground heaped up in the river stands out of the water.
    assert!(waters.water_at(a.at.x, a.at.y, a.surface + 1.0).is_none());
}

#[test]
fn the_same_survey_gives_the_same_ground() {
    let again = {
        let first = country();
        let rivers: Vec<SurveyedRiver> = vec![surveyed(&[(9_000.0, 4_000.0), (-12_500.0, 2_000.0)], 40.0, 2.0, RiverMouth::Sea); 2];
        let fit = || Watercourses::fit_to(&plain, 5, HALF, &rivers, &[]);
        let (a, b) = (fit(), fit());
        assert_eq!(a.rivers(), b.rivers());
        first.rivers().len()
    };
    assert_eq!(again, 3);
}

#[test]
fn the_banks_never_rise_and_lie_low_in_the_ground() {
    let ground = [10.0, 9.0, 30.0, 9.5, 8.0, 8.5, 2.0, 7.0, 1.0];
    let banks = thread::falling(&ground);
    assert_eq!(banks.len(), ground.len());
    assert!(banks.windows(2).all(|w| w[1] <= w[0]), "{banks:?}");
    assert!(banks[2] < 10.0 && banks[8] == 1.0);
}

/// Only open land is cut, and only once; what has been dug stays as it was dug.
#[test]
fn terrain_takes_its_rivers_late_without_losing_what_was_dug() {
    let rivers = [surveyed(&[(60_000.0, 0.0), (50_000.0, 0.0)], 50.0, 3.0, RiverMouth::Nowhere)];
    let waters = Arc::new(Watercourses::fit(7, WORLD_HALF, &rivers, &[]));
    let mut old = Terrain::new(7);
    assert!(!old.set_watercourses(waters.clone()) && old.watercourses().is_none());
    assert!(!Terrain::open(8).set_watercourses(waters.clone()));

    let whole = Terrain::carved(waters.clone());
    let mut late = Terrain::open(7);
    let middle = waters.rivers()[0].points[waters.rivers()[0].points.len() / 2].at;
    let (ix, iz) = ((middle.x / 2.0) as i32, (middle.y / 2.0) as i32);
    late.set_sample(ix + 1, iz, 500.0);
    assert!(late.set_watercourses(waters.clone()) && !late.set_watercourses(waters));
    assert_eq!(late.take_changes().len(), 1);
    assert_eq!(late.sample(ix + 1, iz), 500.0);
    for (x, z) in [(ix, iz), (ix, iz + 9), (ix + 700, iz)] {
        assert_eq!(late.sample(x, z).to_bits(), whole.sample(x, z).to_bits());
    }
    assert!(late.sample(ix, iz) < Terrain::open(7).sample(ix, iz));
    assert!(whole.water_at(middle.x, middle.y).is_some_and(|w| w.flowing));
    assert!(whole.untouched().water_at(middle.x, middle.y).is_some());
}

#[test]
fn a_line_meets_each_river_it_crosses_once_and_in_order() {
    let waters = country();
    // Down the map it meets the river out of the lake first and then the river to the sea.
    let (from, to) = (DVec2::new(-4_010.0, -16_000.0), DVec2::new(-4_010.0, 6_000.0));
    let met = waters.crossings(from, to);
    assert_eq!(met.first().map(|m| m.river), Some(2));
    assert_eq!(met.last().map(|m| m.river), Some(0));
    assert!(met.len() % 2 == 0 && met.windows(2).all(|w| w[0].along < w[1].along));
    for m in &met {
        assert!((m.point.at.x - from.x).abs() < 1.0 && (m.point.at.y - from.y - m.along).abs() < 1.0, "{m:?}");
        assert!((0.0..=1.0).contains(&m.square));
        assert_eq!(waters.nearest_river(m.point.at, 5.0).unwrap().0, m.river);
    }
    // In two legs it meets the same, each once, and going back the same the other way.
    let half = from.lerp(to, met[0].along / from.distance(to));
    assert_eq!(waters.crossings(from, half).len() + waters.crossings(half, to).len(), met.len());
    assert_eq!(waters.crossings(to, from).len(), met.len());
    let near = waters.rivers_near(from.lerp(to, 0.5), 12_000.0);
    assert!(near.len() >= 2 && near.windows(2).all(|w| w[0].0 != w[1].0));
}

#[test]
fn a_river_met_just_where_two_legs_of_a_line_join_is_met_once() {
    let waters = country();
    let mut looked = 0;
    for (n, river) in waters.rivers().iter().enumerate() {
        for pair in river.points.windows(2).skip(5).step_by(7) {
            // Not on a corner of the line, where a hair's breadth could lead past both.
            for share in [0.31, 0.5, 0.77] {
                let at = pair[0].at.lerp(pair[1].at, share);
                let across = (pair[1].at - pair[0].at).normalize().perp();
                for turn in [-0.7, 0.0, 0.4] {
                    let by = DVec2::from_angle(turn).rotate(across) * 30.0;
                    let of = |from, to| waters.crossings(from, to).iter().filter(|m| m.river == n).count();
                    if of(at - by, at + by) != 1 {
                        continue;
                    }
                    assert_eq!(of(at - by, at) + of(at, at + by), 1, "river {n} at {at}, {turn}");
                    looked += 1;
                }
            }
        }
    }
    assert!(looked > 300, "{looked}");
}

#[test]
fn track_is_told_of_a_river_under_the_joint_of_two_pieces() {
    use crate::alignment::Segment;
    let rivers = [surveyed(&[(60_000.0, 0.0), (50_000.0, 0.0)], 12.0, 2.0, RiverMouth::Nowhere)];
    let land = Terrain::carved(Arc::new(Watercourses::fit(7, WORLD_HALF, &rivers, &[])));
    let river = &land.watercourses().unwrap().rivers()[0];
    for pair in river.points.windows(2).skip(5).step_by(9) {
        let across = (pair[1].at - pair[0].at).normalize().perp() * 200.0;
        let at = pair[0].at;
        for piece in [Segment::straight(at - across, at), Segment::straight(at, at + across)] {
            assert!(!land.waters_across(&piece).is_empty(), "at {at}");
        }
    }
}

#[test]
fn a_gorge_s_sides_sweep_along_the_river_without_ribs_or_slots() {
    // A steep even slope with a ridge across it that the river must cut through.
    let ground = |at: DVec2| (0.1 * (at.x + 9_000.0) + 120.0 * (1.0 - ((at.x + 3_000.0) / 900.0).powi(2)).max(0.0)) as f32;
    let mut river = surveyed(&[(8_000.0, 130.0), (-8_000.0, 130.0)], 14.0, 1.2, RiverMouth::Nowhere);
    river.points.iter_mut().for_each(|p| p.bank = ground(p.at));
    let waters = Watercourses::fit_to(&ground, 5, HALF, &[river], &[]);
    let deepest = waters.rivers()[0].points.iter().map(|p| p.cut()).fold(0.0, f32::max);
    assert!(deepest > 40.0, "{deepest}");

    // Beside it the valley's foot falls now faster and now slower as the river does, but not
    // by turns from each point of the line to the next, some sixty metres on.
    let foot = |at: DVec2| {
        let square = waters.lookup.square(HALF, at.x, at.y).unwrap();
        waters.section(at, waters.lookup.list(square)).map(|(.., here)| here.bank)
    };
    for side in [-220.0, 220.0] {
        let line = waters.rivers()[0].points.windows(2).filter(|w| (-5_000.0..-1_000.0).contains(&w[0].at.x));
        let places = line.flat_map(|w| (0..6).map(|k| w[0].at.lerp(w[1].at, f64::from(k) / 6.0) + DVec2::Y * side));
        let feet: Vec<f32> = places.filter_map(foot).collect();
        assert!(feet.len() > 300, "{}", feet.len());
        let turns: Vec<bool> = feet.windows(5).map(|w| (w[0] - w[1]) - (w[3] - w[4])).filter(|by| by.abs() > 0.3).map(|by| by > 0.0).collect();
        let ribs = turns.windows(2).filter(|w| w[0] != w[1]).count();
        assert!(ribs < 12, "{ribs}");
    }

    // Nor is there a step where one square's list of stretches gives way to the next's.
    let carved = |at: DVec2| waters.carve(at.x, at.y, ground(at));
    for k in 0..2_000 {
        let along = -5_000.0 + 2.0 * f64::from(k);
        for edge in [-7.0 * LOOKUP, -6.0 * LOOKUP, -5.0 * LOOKUP, -LOOKUP, 0.0, LOOKUP] {
            for (a, b) in [((edge - 0.01, along), (edge + 0.01, along)), ((along, edge - 0.01), (along, edge + 0.01))] {
                let step = (carved(a.into()) - carved(b.into())).abs();
                assert!(step < 0.2, "{step} at {a:?}");
            }
        }
    }
}
