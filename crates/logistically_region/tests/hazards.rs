//! What a line is told of its dangers, and whether they then come to pass.
use glam::DVec2;
use logistically_core::{Conditions, GameTime, Ground, Normals, Rng, Sky};
use logistically_region::hazards::*;
use logistically_region::{ByMonth, Crossing, Dry, Source, WaterKind, Waters};
use std::cell::RefCell;
use std::collections::HashMap;

/// The same year everywhere, 6 C colder with each kilometre of height.
struct Climate {
    mean: f64,
    swing: f64,
    rain: f64,
}

impl Sky for Climate {
    fn conditions(&self, _: GameTime, _: f64, _: f64, _: f64) -> Conditions {
        Conditions::FAIR
    }

    fn normals(&self, _: f64, _: f64, elevation: f64) -> Normals {
        Normals {
            temperature: std::array::from_fn(|m| {
                self.mean - 0.006 * elevation - self.swing * ((m as f64 - 0.5) / 12.0 * std::f64::consts::TAU).cos()
            }),
            precipitation: [self.rain / 12.0; 12],
        }
    }
}

const SNOWY: Climate = Climate { mean: 5.0, swing: 12.0, rain: 1500.0 };
const WET: Climate = Climate { mean: 11.0, swing: 7.0, rain: 1800.0 };
const DESERT: Climate = Climate { mean: 24.0, swing: 9.0, rain: 90.0 };

/// A floor 3 km wide at 900 m, falling gently south, with a slope of 36 degrees 700 m high
/// along its west side.
fn steep_side(x: f64, z: f64) -> f32 {
    let up = (-x * 36f64.to_radians().tan()).clamp(0.0, 700.0);
    (900.0 + up - z * 0.002) as f32
}

/// The same with a side of 24 degrees and 150 m, too gentle for snow to start.
fn earthy_side(x: f64, z: f64) -> f32 {
    (100.0 + (-x * 24f64.to_radians().tan()).clamp(0.0, 150.0) - z * 0.002) as f32
}

fn plain(_: f64, z: f64) -> f32 {
    (300.0 - z * 0.001) as f32
}

/// A river down x = 0 with a plain a metre and a half above its bank out to 600 m, and a
/// terrace 12 m higher beyond.
fn river_valley(x: f64, z: f64) -> f32 {
    let off = x.abs();
    let rise = if off < 60.0 { 0.0 } else if off < 600.0 { 1.0 } else { ((off - 600.0) * 0.1).min(12.0) + 1.0 };
    (200.0 + rise - z * 0.001) as f32
}

struct River(ByMonth);

impl River {
    fn spring() -> River {
        River(ByMonth([20.0, 22.0, 40.0, 90.0, 80.0, 45.0, 25.0, 18.0, 18.0, 24.0, 28.0, 24.0]))
    }
}

impl Waters for River {
    fn sources(&self, at: DVec2, reach: f64) -> Vec<Source> {
        if at.x.abs() > reach {
            return Vec::new();
        }
        vec![Source { kind: WaterKind::River, at: DVec2::new(0.0, at.y), distance: at.x.abs(), flow: self.0 }]
    }

    fn crossings(&self, from: DVec2, to: DVec2) -> Vec<Crossing> {
        if (from.x < 0.0) == (to.x < 0.0) {
            return Vec::new();
        }
        let t = from.x / (from.x - to.x);
        vec![Crossing {
            kind: WaterKind::River,
            at: from.lerp(to, t),
            along: t * from.distance(to),
            width: ByMonth::steady(40.0),
            depth: ByMonth::steady(2.0),
            flow: self.0,
        }]
    }

    fn is_water(&self, at: DVec2) -> bool {
        at.x.abs() < 20.0
    }
}

fn down(x: f64) -> Line {
    Line::along(&[DVec2::new(x, -3_000.0), DVec2::new(x, 3_000.0)])
}

fn in_cutting(x: f64, ground: &dyn Ground, cut: f32) -> Line {
    let level = |z: f64| ground.height(x, z) - cut;
    Line {
        sections: vec![Section { from: 0.0, to: 6_000.0, level: [level(-3_000.0), level(3_000.0)], cut, rock: Some(false), carried: None }],
        ..down(x)
    }
}

fn look(line: &Line, ground: &dyn Ground, sky: &dyn Sky, waters: &dyn Waters) -> Assessment {
    assess(line, &Country::new(ground, sky, waters), &Rules::default())
}

fn rate(a: &Assessment, kind: Kind) -> f64 {
    a.hazards.iter().filter(|h| h.kind == kind).map(Hazard::rate).sum()
}

fn told(a: &Assessment) -> String {
    a.hazards.iter().map(|h| format!("{:.0}-{:.0} {} [{:.3}]\n", h.from, h.to, h.advice(), h.rate())).collect()
}

fn protected(line: &Line, kind: Protection) -> Line {
    Line { protections: vec![Protected { kind, from: 0.0, to: line.length() }], ..line.clone() }
}

#[test]
fn the_foot_of_a_snowy_slope_is_avalanche_country_and_across_the_valley_is_not() {
    let foot = look(&down(60.0), &steep_side, &SNOWY, &Dry);
    println!("{}", told(&foot));
    // Six kilometres of it: each kilometre is struck between once in ten winters and
    // several times a winter.
    let per_km = rate(&foot, Kind::Avalanche) / 6.0;
    assert!((0.1..10.0).contains(&per_km), "{per_km}");
    let h = foot.hazards.iter().find(|h| h.kind == Kind::Avalanche).unwrap();
    assert!(h.origin.at[0] < -100.0 && h.origin.at[2] > 1_000.0, "it starts above: {:?}", h.origin.at);
    assert!(h.months.0[6] == 0.0 && h.months.0[7] == 0.0 && h.months.0[1] > 0.0, "{:?}", h.months);
    assert_eq!(rate(&look(&down(1_800.0), &steep_side, &SNOWY, &Dry), Kind::Avalanche), 0.0);
}

#[test]
fn the_risk_does_not_depend_on_which_way_the_valley_runs() {
    let turned = |x: f64, z: f64| {
        let (s, c) = 0.6f64.sin_cos();
        steep_side(x * c + z * s, 0.0)
    };
    let (s, c) = 0.6f64.sin_cos();
    let at = |z: f64| DVec2::new(60.0 * c - z * s, 60.0 * s + z * c);
    // But for the sun, and what squares of 64 m blur.
    let rules = Rules { shade: 0.0, ..Rules::default() };
    let straight = |x: f64, _: f64| steep_side(x, 0.0);
    let a = rate(&assess(&down(60.0), &Country::new(&straight, &SNOWY, &Dry), &rules), Kind::Avalanche);
    let b = rate(&assess(&Line::along(&[at(-3_000.0), at(3_000.0)]), &Country::new(&turned, &SNOWY, &Dry), &rules), Kind::Avalanche);
    assert!((a / b).ln().abs() < 0.4, "{a} {b}");
}

#[test]
fn a_dry_warm_country_has_no_avalanches() {
    assert_eq!(rate(&look(&down(60.0), &steep_side, &DESERT, &Dry), Kind::Avalanche), 0.0);
}

#[test]
fn a_snow_shed_takes_most_of_it_away() {
    let line = down(60.0);
    let bare = rate(&look(&line, &steep_side, &SNOWY, &Dry), Kind::Avalanche);
    let shed = look(&protected(&line, Protection::SnowShed), &steep_side, &SNOWY, &Dry);
    assert!(rate(&shed, Kind::Avalanche) < bare * 0.1);
    assert!(shed.hours() < look(&line, &steep_side, &SNOWY, &Dry).hours());
    // Half as long, half the good.
    let half = Line { protections: vec![Protected { kind: Protection::SnowShed, from: 0.0, to: 3_000.0 }], ..line };
    let left = rate(&look(&half, &steep_side, &SNOWY, &Dry), Kind::Avalanche) / bare;
    assert!((0.45..0.65).contains(&left), "{left}");
}

#[test]
fn a_flood_plain_floods_and_the_terrace_above_does_not() {
    let river = River::spring();
    let low = look(&down(300.0), &river_valley, &WET, &river);
    println!("{}", told(&low));
    let floods = rate(&low, Kind::Flood);
    // Two pieces, each told of the same floods.
    assert!((0.05..2.0).contains(&floods), "{floods}");
    assert!(low.hazards.iter().all(|h| h.kind != Kind::Flood || h.months.0[3] > h.months.0[8]), "worst in the spring");
    assert_eq!(rate(&look(&down(1_000.0), &river_valley, &WET, &river), Kind::Flood), 0.0);
    // A bank three metres high keeps most of them off.
    let raised = Line {
        sections: vec![Section { from: 0.0, to: 6_000.0, level: [207.0, 201.0], cut: 0.0, rock: None, carried: None }],
        ..down(300.0)
    };
    assert!(rate(&look(&raised, &river_valley, &WET, &river), Kind::Flood) < floods * 0.3);
}

#[test]
fn a_river_tops_its_banks_twice_in_three_years() {
    // A line level with the banks.
    let river = River::spring();
    let flat = |x: f64, z: f64| river_valley(x.clamp(-50.0, 50.0), z);
    let banks = |at: DVec2| Some(river_valley(0.0, at.y));
    let country = Country { banks: Some(&banks), ..Country::new(&flat, &WET, &river) };
    let a = assess(&down(100.0), &country, &Rules::default());
    let flood = a.hazards.iter().find(|h| h.kind == Kind::Flood).unwrap();
    assert!((flood.rate() - 0.667).abs() < 0.03, "{}", flood.rate());
}

#[test]
fn a_bridge_may_be_scoured_and_a_larger_one_less() {
    let river = River::spring();
    let line = Line::along(&[DVec2::new(-2_000.0, 0.0), DVec2::new(2_000.0, 0.0)]);
    let small = rate(&look(&line, &river_valley, &WET, &river), Kind::Scour);
    assert!((0.005..0.1).contains(&small), "{small}");
    let large = look(&protected(&line, Protection::LargerWaterway), &river_valley, &WET, &river);
    assert!(rate(&large, Kind::Scour) < small * 0.25);
}

#[test]
fn a_deep_cut_at_the_toe_of_a_wet_slope_slides_and_a_wall_lessens_it() {
    let line = in_cutting(40.0, &earthy_side, 8.0);
    let a = look(&line, &earthy_side, &WET, &Dry);
    println!("{}", told(&a));
    let both = |a: &Assessment| rate(a, Kind::Slide) + rate(a, Kind::CuttingSlip);
    assert!(rate(&a, Kind::Slide) > 0.02 && rate(&a, Kind::CuttingSlip) > 0.05);
    assert!(both(&a) > 1.5 * both(&look(&down(40.0), &earthy_side, &WET, &Dry)), "worse than the same line on the ground");
    let mut walled = protected(&line, Protection::RetainingWall);
    walled.protections.push(Protected { kind: Protection::Drains, ..walled.protections[0] });
    let walled = look(&walled, &earthy_side, &WET, &Dry);
    assert!(both(&walled) < 0.3 * both(&a), "{} {}", both(&walled), both(&a));
    // Dry ground hardly moves.
    assert!(both(&look(&line, &earthy_side, &DESERT, &Dry)) < 0.1 * both(&a));
}

#[test]
fn a_level_line_on_a_dry_plain_has_nothing_to_report() {
    let a = look(&down(0.0), &plain, &DESERT, &Dry);
    assert!(a.hazards.is_empty(), "{}", told(&a));
    assert_eq!(a.stretches.len(), 1);
}

#[test]
fn a_dry_wash_floods_once_in_years() {
    // A shallow valley falling south, crossed from side to side.
    let wash = |x: f64, z: f64| (400.0 - z * 0.01 + x.abs().min(2_000.0) * 0.02) as f32;
    let a = look(&Line::along(&[DVec2::new(-1_500.0, 0.0), DVec2::new(1_600.0, 0.0)]), &wash, &DESERT, &Dry);
    println!("{}", told(&a));
    assert_eq!(a.hazards.len(), 1);
    assert_eq!(a.hazards[0].kind, Kind::Washout);
    assert!((0.01..0.3).contains(&a.hazards[0].rate()), "{}", a.hazards[0].rate());
}

#[test]
fn a_cutting_on_an_open_snowy_plain_drifts() {
    let cut = look(&in_cutting(0.0, &plain, 3.0), &plain, &SNOWY, &Dry);
    let level = look(&down(0.0), &plain, &SNOWY, &Dry);
    let fence = look(&protected(&in_cutting(0.0, &plain, 3.0), Protection::SnowFence), &plain, &SNOWY, &Dry);
    assert!(rate(&cut, Kind::Drift) > 3.0 * rate(&level, Kind::Drift));
    assert!(rate(&fence, Kind::Drift) < 0.35 * rate(&cut, Kind::Drift));
    let drift = cut.hazards.iter().find(|h| h.kind == Kind::Drift).unwrap();
    assert!(drift.damage.snow > 0.0 && drift.damage.hours == 0.0, "the snow on the rails shuts the line, not the event");
}

#[test]
fn the_same_line_is_told_the_same_twice_whatever_was_asked_between() {
    let country = Country::new(&steep_side, &SNOWY, &Dry);
    let mut survey = Survey::new(Rules::default());
    let first = survey.assess(&down(60.0), &country);
    survey.assess(&Line::along(&[DVec2::new(4_000.0, -9_000.0), DVec2::new(-900.0, 8_000.0)]), &country);
    assert_eq!(first, survey.assess(&down(60.0), &country));
    let mut other = Survey::new(Rules::default());
    other.assess(&Line::along(&[DVec2::new(500.0, 7_000.0), DVec2::new(300.0, -2_000.0)]), &country);
    assert_eq!(first, other.assess(&down(60.0), &country));
}

#[test]
fn stretches_cover_the_line_and_name_its_hazards() {
    let river = River::spring();
    let a = look(&Line::along(&[DVec2::new(-3_000.0, 500.0), DVec2::new(3_000.0, 0.0)]), &river_valley, &WET, &river);
    assert_eq!(a.stretches[0].from, 0.0);
    assert!((a.stretches.last().unwrap().to - a.length).abs() < 1e-6);
    for pair in a.stretches.windows(2) {
        assert_eq!(pair[0].to, pair[1].from);
    }
    let hours: f64 = a.stretches.iter().map(|s| s.hours).sum();
    assert!((hours / a.hours() - 1.0).abs() < 0.01, "{hours} {}", a.hours());
}

#[test]
fn remedies_name_a_way_out() {
    let country = Country::new(&steep_side, &SNOWY, &Dry);
    let mut survey = Survey::new(Rules::default());
    let line = down(60.0);
    let a = survey.assess(&line, &country);
    let h = a.hazards.iter().find(|h| h.kind == Kind::Avalanche).unwrap();
    let remedies = survey.remedies(h, &line, &country);
    for r in &remedies {
        println!("{}", r.words());
    }
    let shed = remedies.iter().find(|r| matches!(r.way, Way::Build(p) if p.kind == Protection::SnowShed)).unwrap();
    assert!(shed.removes > 0.9);
    let moved = remedies.iter().find_map(|r| match &r.way { Way::Move(m) if m.to[0] > 60.0 => Some((m, r)), _ => None }).unwrap();
    assert!(moved.0.metres <= 400.0 && moved.1.removes >= 0.8, "away from the slope, {:?}", moved.0);
    // What is promised is what is then assessed.
    let built = survey.assess(&protected(&line, Protection::SnowShed), &country);
    let again = built.hazards.iter().find(|b| b.kind == h.kind && b.from == h.from).unwrap();
    assert!((again.rate() / shed.left - 1.0).abs() < 1e-3);

    let river = River::spring();
    let country = Country::new(&river_valley, &WET, &river);
    let mut survey = Survey::new(Rules::default());
    let line = down(300.0);
    let a = survey.assess(&line, &country);
    let remedies = survey.remedies(a.hazards.iter().find(|h| h.kind == Kind::Flood).unwrap(), &line, &country);
    assert!(remedies.iter().any(|r| matches!(r.way, Way::Raise(_))));
    assert!(remedies.iter().any(|r| matches!(&r.way, Way::Move(m) if m.to[0] > 600.0)), "{remedies:?}");
}

/// Made-up weather for a run of years, the same whoever asks.
struct Years<'a> {
    sky: &'a Climate,
    rules: Rules,
    kept: RefCell<HashMap<(i64, i64), MonthWeather>>,
}

impl Years<'_> {
    fn at(&self, spot: Spot, month: i64) -> MonthWeather {
        *self.kept.borrow_mut().entry((month, spot.elevation as i64)).or_insert_with(|| {
            let mut rng = Rng::new(99).fork(month as u64);
            let normals = self.sky.normals(spot.x, spot.z, spot.elevation);
            MonthWeather::draw(&normals, month.rem_euclid(12) as u32 + 1, &self.rules, &mut rng)
        })
    }
}

/// Runs an assessed line through so many years: strikes and holds by hazard and month.
fn live(a: &Assessment, sky: &Climate, years: i64, seed: u64) -> (Vec<[f64; 12]>, Vec<[f64; 12]>) {
    let weather = Years { sky, rules: Rules::default(), kept: RefCell::default() };
    let mut struck = vec![[0.0; 12]; a.hazards.len()];
    let mut held = struck.clone();
    for month in 0..years * 12 {
        let m = month.rem_euclid(12);
        let ask = |spot: Spot, ago: u32| weather.at(spot, month - ago as i64);
        let b = befalls(a, (month / 12) as i32, m as u32 + 1, &ask, seed, &weather.rules);
        for (events, counts) in [(&b.struck, &mut struck), (&b.held, &mut held)] {
            for e in events {
                let h = &a.hazards[e.hazard];
                assert!(e.kind == h.kind && e.along >= h.from && e.along <= h.to && (0.0..1.0).contains(&e.when));
                counts[e.hazard][m as usize] += 1.0;
            }
        }
    }
    (struck, held)
}

#[test]
fn over_a_thousand_years_what_befalls_is_what_was_advised() {
    let river = River::spring();
    let cases: [(&str, Line, &dyn Ground, &Climate, &dyn Waters); 4] = [
        ("snow", down(60.0), &steep_side, &SNOWY, &Dry),
        ("cut", in_cutting(40.0, &earthy_side, 8.0), &earthy_side, &WET, &Dry),
        ("river", Line::along(&[DVec2::new(300.0, 1_000.0), DVec2::new(300.0, 6_500.0), DVec2::new(-900.0, 6_900.0)]), &river_valley, &WET, &river),
        ("drift", in_cutting(0.0, &plain, 3.0), &plain, &SNOWY, &Dry),
    ];
    for (name, line, ground, sky, waters) in cases {
        let a = look(&line, ground, sky, waters);
        let (struck, held) = live(&a, sky, 1_000, 5);
        assert!(held.iter().flatten().all(|h| *h == 0.0));
        for kind in Kind::ALL {
            let expected = rate(&a, kind) * 1_000.0;
            if expected == 0.0 {
                continue;
            }
            let ours = || a.hazards.iter().zip(&struck).filter(|(h, _)| h.kind == kind);
            let seen: f64 = ours().map(|(_, s)| s.iter().sum::<f64>()).sum();
            println!("{name} {kind:?}: advised {expected:.0}, befell {seen:.0}");
            // Within 6%, and what chance allows: three deviations, a flood counting once
            // for every stretch it covers.
            let together = if kind == Kind::Flood { ours().count() as f64 } else { 1.0 };
            assert!((seen - expected).abs() < 0.06 * expected + 3.0 * (expected * together).sqrt(), "{name} {kind:?}: {seen} of {expected}");
            for (h, s) in ours() {
                for m in 0..12 {
                    assert!(s[m] == 0.0 || h.months.0[m] > 0.0, "{kind:?} struck in month {}", m + 1);
                }
            }
        }
        // One flood has one day, however many places it takes.
        let mut days: HashMap<i32, f64> = HashMap::new();
        for year in 0..200 {
            let ask = |spot: Spot, ago: u32| MonthWeather::draw(&sky.normals(0.0, 0.0, spot.elevation), (15 - ago) % 12 + 1, &Rules::default(), &mut Rng::new(year as u64 * 12 + 20 - ago as u64));
            for e in befalls(&a, year, 4, &ask, 5, &Rules::default()).struck.iter().filter(|e| e.kind == Kind::Flood) {
                assert_eq!(*days.entry(year).or_insert(e.when), e.when);
            }
        }
        // The same again is the same.
        assert_eq!(live(&a, sky, 50, 5), live(&a, sky, 50, 5));
    }
}

#[test]
fn protection_holds_what_it_promised_and_strikes_nowhere_new() {
    let line = down(60.0);
    let bare = look(&line, &steep_side, &SNOWY, &Dry);
    let shed = look(&protected(&line, Protection::SnowShed), &steep_side, &SNOWY, &Dry);
    let total = |v: &[[f64; 12]]| v.iter().flatten().sum::<f64>();
    let only = |a: &Assessment, v: &[[f64; 12]]| -> Vec<[f64; 12]> {
        a.hazards.iter().zip(v).filter(|(h, _)| h.kind == Kind::Avalanche).map(|(_, c)| *c).collect()
    };
    let (struck, _) = live(&bare, &SNOWY, 1_000, 5);
    let (through, held) = live(&shed, &SNOWY, 1_000, 5);
    let (struck, through, held) = (only(&bare, &struck), only(&shed, &through), only(&shed, &held));
    // The shed stands in the same history: what it held is what would have struck.
    assert_eq!(total(&struck), total(&through) + total(&held));
    let share = total(&through) / total(&struck);
    assert!((share - 0.08).abs() < 0.02, "{share}");
}

#[test]
fn nothing_strikes_where_nothing_was_advised() {
    let a = look(&down(0.0), &plain, &DESERT, &Dry);
    let (struck, held) = live(&a, &DESERT, 1_000, 5);
    assert!(struck.is_empty() && held.is_empty());
}

#[test]
fn strikes_follow_the_weather() {
    let a = look(&down(60.0), &steep_side, &SNOWY, &Dry);
    let normals = |spot: Spot, m: u32| {
        let n = SNOWY.normals(spot.x, spot.z, spot.elevation);
        let m = (24 + 1 - m as usize) % 12; // February, and back from it
        MonthWeather { precipitation: n.precipitation[m], temperature: n.temperature[m] }
    };
    let count = |change: &dyn Fn(u32, MonthWeather) -> MonthWeather| -> usize {
        (0..400).map(|y| befalls(&a, y, 2, &|s, ago| change(ago, normals(s, ago)), 3, &Rules::default()))
            .map(|b| b.struck.iter().filter(|e| e.kind == Kind::Avalanche).count()).sum()
    };
    let usual = count(&|_, w| w);
    let heavy = count(&|ago, w| if ago == 0 { MonthWeather { precipitation: w.precipitation * 2.5, ..w } } else { w });
    let bare = count(&|_, w| MonthWeather { precipitation: w.precipitation * 0.1, ..w });
    let thaw = count(&|ago, w| if ago == 0 { MonthWeather { precipitation: 0.0, temperature: 1.0 } } else { w });
    assert!(heavy > 2 * usual && bare == 0 && thaw > 0, "{usual} {heavy} {bare} {thaw}");
}

#[test]
fn an_event_falls_on_a_day_that_explains_it() {
    let a = look(&down(60.0), &steep_side, &SNOWY, &Dry);
    let mut days = vec![MonthWeather { precipitation: 0.0, temperature: -10.0 }; 28];
    days[11].precipitation = 40.0;
    let ask = |spot: Spot, _: u32| MonthWeather { precipitation: 200.0, temperature: -5.0 - spot.elevation * 0.0 };
    let struck = (0..50).flat_map(|y| befalls(&a, y, 2, &ask, 3, &Rules::default()).struck);
    let mut any = false;
    for mut event in struck.filter(|e| e.kind == Kind::Avalanche) {
        event.on_its_day(&days);
        assert_eq!((event.when * 28.0) as usize, 11);
        any = true;
    }
    assert!(any);
}

#[test]
fn the_map_shows_which_valley_is_avalanche_country() {
    let side = |x: f64, z: f64| if z > 0.0 { steep_side(x, z) } else { plain(x, z) + 600.0 };
    let map = levels(&Country::new(&side, &SNOWY, &Dry), 8_000.0, 2_000.0, &Rules::default());
    let at = |x: f64, z: f64| map.at(DVec2::new(x, z)).unwrap().shade(Kind::Avalanche);
    assert!(at(-900.0, 5_000.0) > 0.3, "{}", at(-900.0, 5_000.0));
    assert_eq!(at(5_000.0, 5_000.0), 0.0);
    assert_eq!(at(-900.0, -5_000.0), 0.0);
}

#[test]
fn the_words_read_as_words() {
    assert_eq!(how_often(0.125, true), "about once in eight winters");
    assert_eq!(how_often(0.011, false), "about once in 90 years");
    assert_eq!(how_often(2.0, true), "about twice a winter");
    let mut months = ByMonth::ZERO;
    for m in [11, 0, 1, 2] {
        months.0[m] = 1.0;
    }
    assert_eq!(month_words(&months), "December to March");
}

/// `cargo test --release -p logistically_region --test hazards -- --ignored --nocapture`
#[test]
#[ignore]
fn how_long_it_takes() {
    // Ridges a kilometre high every seven kilometres, with a coarse roughness.
    let hills = |x: f64, z: f64| {
        let wave = |l: f64, a: f64, b: f64| ((x * a + z * b) / l).sin() * ((z * a - x * b) / (l * 1.3)).cos();
        (900.0 + 500.0 * wave(1_100.0, 0.9, 0.4) + 120.0 * wave(370.0, 0.5, 0.8) + 20.0 * wave(90.0, 0.3, 0.9)) as f32
    };
    let river = River::spring();
    let country = Country::new(&hills, &SNOWY, &river);
    let mut survey = Survey::new(Rules::default());
    let mut line = Line::along(&[DVec2::new(1_000.0, -25_000.0), DVec2::new(-800.0, 0.0), DVec2::new(900.0, 25_000.0)]);
    let time = |what: &str, f: &mut dyn FnMut()| {
        let start = std::time::Instant::now();
        f();
        println!("{what}: {:?}", start.elapsed());
    };
    time("50 km, first time", &mut || drop(survey.assess(&line, &country)));
    time("50 km, again", &mut || drop(survey.assess(&line, &country)));
    line.points[1] = [-500.0, 200.0];
    time("50 km, a joint moved 360 m", &mut || drop(survey.assess(&line, &country)));
    let a = survey.assess(&line, &country);
    println!("{} hazards", a.hazards.len());
    time("remedies for one", &mut || drop(survey.remedies(&a.hazards[0], &line, &country)));
    let sky = |_: Spot, _: u32| MonthWeather { precipitation: 125.0, temperature: -5.0 };
    time("a month's events", &mut || drop(befalls(&a, 1870, 1, &sky, 1, &Rules::default())));
    time("the whole map, 1,024 km at 4 km", &mut || drop(levels(&country, 512_000.0, 4_096.0, &Rules::default())));
}

#[test]
#[ignore]
fn floods_over_twenty_thousand_years() {
    let river = River::spring();
    let line = Line::along(&[DVec2::new(300.0, -3_000.0), DVec2::new(300.0, 500.0), DVec2::new(-900.0, 900.0)]);
    let a = look(&line, &river_valley, &WET, &river);
    let (struck, _) = live(&a, &WET, 20_000, 5);
    for (h, s) in a.hazards.iter().zip(&struck).filter(|(h, _)| matches!(h.kind, Kind::Flood | Kind::Scour)) {
        let (advised, befell) = (h.rate() * 20_000.0, s.iter().sum::<f64>());
        println!("{:?}: advised {advised:.0}, befell {befell:.0}", h.kind);
        assert!((befell / advised - 1.0).abs() < 0.1);
    }
}
