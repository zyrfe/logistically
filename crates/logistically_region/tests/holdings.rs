//! What the division of the land must be: some on a plain made by hand, with one river that
//! winds, and some on a made-up country with real rivers and towns.
use glam::DVec2;
use logistically_core::{Conditions, GameTime, Normals, PartyId, Rng, Sky};
use logistically_region::holdings::{Holder, Holding, Holdings, LotKind, Record, Rules, Setting, When};
use logistically_region::provinces::{Course, LandSystem, Provinces};
use logistically_region::viability::{self, Attraction, Rank, Settlement, Viability};
use logistically_region::{Courses, Dry, ProvinceId, Survey, Tenure, provinces};
use std::sync::OnceLock;

#[path = "provinces_country/mod.rs"]
mod country;
use country::{small, small_rules};

const HALF: f64 = 65_536.0;

struct Mild;

impl Sky for Mild {
    fn conditions(&self, _: GameTime, _: f64, _: f64, _: f64) -> Conditions {
        Conditions::FAIR
    }

    fn normals(&self, _: f64, _: f64, _: f64) -> Normals {
        Normals { temperature: std::array::from_fn(|m| 10.0 - 10.0 * (m as f64 / 12.0 * std::f64::consts::TAU).cos()), precipitation: [70.0; 12] }
    }
}

/// A river down the middle of the plain, with a square bend, a hairpin and some wandering.
fn river() -> Vec<DVec2> {
    let corners = [(-0.1, -1.0), (0.0, -0.5), (0.35, -0.45), (0.38, -0.36), (0.02, -0.3), (0.05, 0.0), (-0.3, 0.2), (0.0, 0.5), (0.1, 1.0)];
    let mut points = Vec::new();
    for pair in corners.windows(2) {
        let (a, b) = (DVec2::new(pair[0].0, pair[0].1) * HALF, DVec2::new(pair[1].0, pair[1].1) * HALF);
        let steps = (a.distance(b) / 500.0).ceil();
        for k in 0..steps as usize {
            let t = k as f64 / steps;
            let wave = 250.0 * (std::f64::consts::TAU * t * (a.distance(b) / 5_000.0).round()).sin();
            points.push(a.lerp(b, t) + (b - a).perp().normalize() * wave);
        }
    }
    points.push(DVec2::new(0.1, 1.0) * HALF);
    points
}

/// The plain laid out in one way or another, with one old town on the river.
fn plain(system: LandSystem) -> Holdings {
    let ground = |_: f64, _: f64| 100.0f32;
    let viability = Viability::survey(&ground, &Mild, &Dry, HALF, &viability::Rules::default());
    let towns = vec![Settlement { at: DVec2::new(3_000.0, 0.0), people: 9_000.0, rank: Rank::City, reasons: Vec::new() }];
    let courses = Courses { rivers: vec![Course::even(river(), 200.0, 120.0)], shores: Vec::new() };
    let mut provinces = Provinces::found(5, &ground, &Dry, &courses, &towns, HALF, &provinces::Rules::default());
    assert_eq!(provinces.all().len(), 1);
    provinces.set_system(ProvinceId(0), system);
    Holdings::found(5, &ground, &Dry, &courses, &viability, &towns, provinces, &Rules::default())
}

fn mixed() -> &'static Holdings {
    static PLAIN: OnceLock<Holdings> = OnceLock::new();
    PLAIN.get_or_init(|| plain(LandSystem::LongLotsThenSections))
}

/// The small country with its land taken up to 1870.
fn settled() -> &'static Holdings {
    static LAND: OnceLock<Holdings> = OnceLock::new();
    LAND.get_or_init(fresh)
}

fn fresh() -> Holdings {
    let c = small();
    Holdings::found(1, &c.land, &c.water, &c.courses, &c.viability, &c.towns, c.provinces(&small_rules()), &Rules::default())
}

fn random_points(seed: u64, low: DVec2, high: DVec2, count: usize) -> Vec<DVec2> {
    let mut rng = Rng::new(seed);
    (0..count).map(|_| DVec2::new(rng.range(low.x, high.x), rng.range(low.y, high.y))).collect()
}

fn from_line(line: &[DVec2], at: DVec2) -> f64 {
    line.windows(2)
        .map(|p| {
            let run = p[1] - p[0];
            let t = ((at - p[0]).dot(run) / run.length_squared().max(1e-12)).clamp(0.0, 1.0);
            (p[0] + run * t).distance(at)
        })
        .fold(f64::INFINITY, f64::min)
}

fn holders_of(lots: &[Holding], at: DVec2) -> Vec<&Holding> {
    lots.iter().filter(|h| h.contains(at)).collect()
}

fn long_lot(h: &Holding) -> bool {
    matches!(h.kind, LotKind::LongLot { .. })
}

#[test]
fn long_lots_front_the_river_and_run_back_from_it() {
    let land = mixed();
    let river = river();
    let lots = land.within(DVec2::new(-3_000.0, -15_000.0), DVec2::new(9_000.0, 8_000.0));
    let first: Vec<&Holding> = lots.iter().filter(|h| matches!(h.kind, LotKind::LongLot { row: 1, .. })).collect();
    assert!(first.len() > 100);
    let whole = 175.4 * 1754.0;
    let (mut fronting, mut deep) = (0, 0);
    for lot in &first {
        let near = lot.outline.iter().map(|p| from_line(&river, *p)).fold(f64::INFINITY, f64::min);
        fronting += usize::from(near < 90.0);
        let across = lot.depth.perp();
        let span = |way: DVec2| {
            let (low, high) = lot.outline.iter().map(|p| p.dot(way)).fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v), h.max(v)));
            high - low
        };
        deep += usize::from(span(lot.depth) > 6.0 * span(across));
        assert!(lot.area() < 1.6 * whole);
    }
    assert!(fronting * 100 > first.len() * 93, "{fronting} of {} touch the bank", first.len());
    assert!(deep * 100 > first.len() * 85, "{deep} of {} are long", first.len());
}

#[test]
fn no_two_holdings_overlap_where_the_river_bends() {
    for system in [LandSystem::LongLotsThenSections, LandSystem::LongLots, LandSystem::Irregular, LandSystem::Sections] {
        let other;
        let land = if system == LandSystem::LongLotsThenSections { mixed() } else { other = plain(system); &other };
        let (low, high) = (DVec2::new(-10_000.0, -34_000.0), DVec2::new(28_000.0, -14_000.0));
        let lots = land.within(low, high);
        let river = river();
        let mut bare = 0;
        let points = random_points(3, low, high, 9_000);
        let mut looked = 0;
        for at in &points {
            let held = holders_of(&lots, *at);
            assert!(held.len() <= 1, "{at} is in {:?}", held.iter().map(|h| (h.id, h.kind)).collect::<Vec<_>>());
            // At the edge of the survey a lot goes by its middle, and so may a place in it not.
            let well_in = (0..8).all(|k| land.survey(*at + DVec2::from_angle(f64::from(k) * 0.785) * 1_000.0) != Survey::Open);
            if well_in && land.survey(*at) != Survey::Open && from_line(&river, *at) > 500.0 {
                looked += 1;
                bare += usize::from(held.is_empty());
            }
        }
        assert!(looked > 800, "{looked}");
        assert!(bare * 200 < looked, "{system:?}: {bare} of {looked} places away from the river are in no holding");
    }
}

#[test]
fn sections_tile_their_district_at_its_bearing_without_gaps() {
    let land = mixed();
    let at = DVec2::new(10_000.0, 2_000.0);
    let Survey::Sections(lines) = land.survey(at) else { panic!("{:?}", land.survey(at)) };
    assert!(lines.bearing != 0.0, "an old province's sections are off true north");
    assert_eq!(lines.between, 1_609.344);
    let (low, high) = (at - 2_500.0, at + 2_500.0);
    let lots = land.within(low, high);
    for point in random_points(4, low, high, 3_000) {
        assert_eq!(holders_of(&lots, point).len(), 1, "{point}");
    }
    let along = DVec2::from_angle(lines.bearing);
    let mut whole = 0;
    for lot in lots.iter().filter(|h| h.outline.len() == 4 && (h.area() - 804.672f64.powi(2)).abs() < 1.0) {
        whole += 1;
        for corner in &lot.outline {
            let place = DVec2::new((*corner - lines.origin).dot(along), (*corner - lines.origin).dot(along.perp())) / 804.672;
            assert!((place - place.round()).abs().max_element() < 1e-6);
        }
    }
    assert!(whole > 20, "{whole}");
}

#[test]
fn lots_are_the_same_whatever_rectangle_they_are_asked_for_in() {
    for (land, middle) in [(mixed(), DVec2::new(1_000.0, 2_000.0)), (settled(), small().towns[0].at)] {
        let small = land.within(middle - 2_500.0, middle + 2_500.0);
        let large = land.within(middle - DVec2::new(9_000.0, 6_000.0), middle + DVec2::new(5_000.0, 11_000.0));
        assert!(small.len() > 20);
        assert_eq!(small, land.within(middle - 2_500.0, middle + 2_500.0));
        for lot in &small {
            assert_eq!(large.iter().find(|h| h.id == lot.id), Some(lot));
            assert_eq!(land.lot(lot.id).as_ref(), Some(lot));
        }
        let mut ids: Vec<_> = large.iter().map(|h| h.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), large.len());
    }
}

#[test]
fn two_provinces_with_different_systems_have_different_lots() {
    let land = settled();
    let mut kinds: Vec<(LandSystem, usize, usize, usize)> = Vec::new();
    for town in small().towns.iter().take(80) {
        let Some(p) = land.provinces().at(town.at) else { continue };
        let lots: Vec<Holding> = land.within(town.at - 3_000.0, town.at + 3_000.0).into_iter().filter(|h| h.province == p.id).collect();
        let count = |test: fn(&Holding) -> bool| lots.iter().filter(|h| test(h)).count();
        kinds.push((p.system, count(long_lot), count(|h| matches!(h.kind, LotKind::Section { .. })), count(|h| h.kind == LotKind::Irregular)));
    }
    for (system, long, sections, irregular) in &kinds {
        match system {
            LandSystem::LongLots => assert!(*sections == 0 && *irregular == 0),
            LandSystem::Sections => assert!(*long == 0 && *irregular == 0),
            LandSystem::Irregular => assert!(*long == 0 && *sections == 0),
            LandSystem::LongLotsThenSections => assert!(*irregular == 0),
        }
    }
    let systems: std::collections::BTreeSet<String> = kinds.iter().map(|k| format!("{:?}", k.0)).collect();
    assert!(systems.len() >= 2, "{systems:?}");
}

#[test]
fn the_share_taken_agrees_with_the_lots() {
    let land = settled();
    let (mut field, mut lots) = (0.0, 0.0);
    for town in small().towns.iter().step_by(7).take(12) {
        let (low, high) = (town.at - 6_000.0, town.at + 6_000.0);
        for lot in land.within(low, high).iter().filter(|h| (h.middle() - town.at).abs().max_element() < 6_000.0) {
            // Each lot by what the field says where it stands.
            field += lot.area() * f64::from(land.taken(lot.middle()));
            lots += if lot.holder == Holder::Settler { lot.area() } else { 0.0 };
        }
    }
    assert!(lots > 100.0e6);
    assert!((lots / field - 1.0).abs() < 0.05, "{:.3}", lots / field);
}

#[test]
fn land_by_a_town_is_taken_in_1870_and_desert_and_mountain_are_not() {
    let land = settled();
    assert_eq!(land.year(), 1870);
    let town = &small().towns[0];
    assert!(land.taken(town.at) > 0.5, "{}", land.taken(town.at));
    let c = small();
    let layer = c.viability.layer(viability::Layer::Land);
    let mut poor = 0;
    for at in random_points(8, DVec2::splat(-130_000.0), DVec2::splat(130_000.0), 20_000) {
        // Poor for as far round as the coarse field can blend.
        let round = [(0.0, 0.0), (6e3, 0.0), (-6e3, 0.0), (0.0, 6e3), (0.0, -6e3)].map(|(x, z)| at + DVec2::new(x, z));
        if round.iter().all(|p| layer.at(*p).is_none_or(|l| *l < 0.05)) {
            poor += 1;
            assert_eq!(land.taken(at), 0.0);
        }
    }
    assert!(poor > 100, "{poor}");
}

#[test]
fn more_is_taken_in_1890_and_nothing_is_given_back() {
    let mut land = fresh();
    let boxes: Vec<DVec2> = small().towns.iter().step_by(9).take(8).map(|t| t.at).collect();
    let before: Vec<Holding> = boxes.iter().flat_map(|at| land.within(*at - 5_000.0, *at + 5_000.0)).filter(|h| h.holder == Holder::Settler).collect();
    let share = land.totals();
    land.advance(1890);
    assert!(land.totals()[2] > 1.2 * share[2], "{:?} then {:?}", share, land.totals());
    let after: std::collections::BTreeMap<_, _> = boxes.iter().flat_map(|at| land.within(*at - 5_000.0, *at + 5_000.0)).map(|h| (h.id, h)).collect();
    for lot in &before {
        let now = &after[&lot.id];
        assert_eq!((now.holder, now.taken, &now.outline), (lot.holder, lot.taken, &lot.outline));
        assert!(lot.taken.unwrap() < 1870);
    }
    assert!(after.values().filter(|h| h.holder == Holder::Settler).count() > before.len());
}

/// Good land that is still mostly empty.
fn empty_and_good(land: &Holdings) -> DVec2 {
    random_points(12, DVec2::splat(-100_000.0), DVec2::splat(100_000.0), 20_000)
        .into_iter()
        .find(|at| land.provinces().at(*at).is_some() && land.taken(*at) < 0.02 && land.coarse(*at).unwrap().most > 0.8 && small().towns.iter().all(|t| t.at.distance(*at) > 5_000.0))
        .expect("there is good land to spare")
}

#[test]
fn a_new_station_brings_the_land_round_it_into_holdings() {
    let mut land = fresh();
    let at = empty_and_good(&land);
    let mut without = land.clone();
    land.attract(&Attraction { at, pull: 0.8, radius: 15_000.0, words: "Station".into() });
    land.advance(1880);
    without.advance(1880);
    assert!(land.taken(at) > without.taken(at) + 0.4, "{} against {}", land.taken(at), without.taken(at));
    assert!(land.at(at).is_some());
}

#[test]
fn a_record_plays_back_to_the_same_country() {
    let mut land = fresh();
    let at = empty_and_good(&land);
    land.advance(1874);
    land.attract(&Attraction { at, pull: 0.7, radius: 12_000.0, words: "Station".into() });
    let line = [at - DVec2::new(20_000.0, 0.0), at + DVec2::new(20_000.0, 3_000.0)];
    land.grant_strip(&line, 1_500.0, PartyId(4), When { year: 1874, day: 90 });
    let square = [(-4e3, -4e3), (4e3, -4e3), (4e3, 4e3), (-4e3, 4e3)].map(|(x, z)| (at + DVec2::new(x, 20_000.0 + z)).to_array()).to_vec();
    land.set_block(Setting { outline: square, reserve: true, admits_way: false, year: 1874 });
    land.advance(1885);
    let record: Record = land.record().clone();
    let again = fresh().replay(&record);
    assert_eq!(again.record(), land.record());
    let (low, high) = (at - DVec2::new(9_000.0, 9_000.0), at + DVec2::new(9_000.0, 25_000.0));
    assert_eq!(again.within(low, high), land.within(low, high));
    assert_eq!(again.totals(), land.totals());
}

#[test]
fn a_railway_grant_gives_alternate_sections_along_a_line() {
    let mut land = plain(LandSystem::Sections);
    let line = [DVec2::new(-30_000.0, 30_000.0), DVec2::new(30_000.0, 36_000.0)];
    let railway = PartyId(7);
    let deed = land.grant_alternate(&line, 9_656.0, ProvinceId(0), railway, When { year: 1870, day: 40 });
    assert!(deed.lots.len() > 200, "{}", deed.lots.len());
    let lots = land.within(DVec2::new(-31_000.0, 20_000.0), DVec2::new(31_000.0, 47_000.0));
    let mut given = 0;
    for lot in &lots {
        let LotKind::Section { section, .. } = lot.kind else { panic!("{:?}", lot.kind) };
        assert!((1..=36).contains(&section));
        let near = from_line(&line, lot.middle()) <= 9_656.0;
        if deed.lots.contains(&lot.id) {
            given += 1;
            assert!(section % 2 == 1 && near);
            assert_eq!(lot.holder, Holder::Party(railway));
        } else {
            // Whatever was not given was even, too far off, or somebody's already.
            assert!(section % 2 == 0 || !near || lot.holder == Holder::Settler, "{lot:?}");
        }
    }
    assert!(given > 100);
    assert_eq!(land.record().deeds, vec![deed]);
    // Four quarters to a section, and sections that touch are not both odd.
    let odd = |h: &Holding| matches!(h.kind, LotKind::Section { section, .. } if section % 2 == 1);
    let here = land.at(DVec2::new(6_000.0, 3_000.0)).unwrap();
    let next = land.at(here.middle() + DVec2::new(1_609.344, 0.0)).unwrap();
    assert_ne!(odd(&here), odd(&next));
}

#[test]
fn a_line_across_the_country_lists_the_holdings_it_crosses() {
    for land in [mixed(), settled()] {
        let at = if land.year() == 1870 && land.provinces().all().len() == 1 { DVec2::ZERO } else { small().towns[0].at };
        let line = [at + DVec2::new(-24_000.0, -9_000.0), at + DVec2::new(1_000.0, 500.0), at + DVec2::new(12_000.0, 14_000.0), at + DVec2::new(26_000.0, 13_000.0)];
        let length: f64 = line.windows(2).map(|p| p[0].distance(p[1])).sum();
        let passage = land.passage(&line, 30.0);
        assert!((passage.length() - length).abs() < 1e-3 * length, "{} of {length}", passage.length());
        assert!(passage.takings.len() > 30);
        assert!(passage.takings.windows(2).all(|p| p[0].first <= p[1].first));
        for t in &passage.takings {
            assert!(t.area <= t.holding.area() + 1e-6);
            // A clean cut takes its width for every metre, more or less a corner.
            assert!((t.area - 30.0 * t.length).abs() < 30.0 * 220.0, "{} m and {} m2", t.length, t.area);
            let left: f64 = t.left.iter().sum();
            assert!((left + t.area - t.holding.area()).abs() < 0.01 * t.holding.area() + 2_000.0);
        }
        assert!(passage.takings.iter().any(|t| t.left.len() == 2));
    }
}

#[test]
fn public_land_near_a_place_is_listed_nearest_first() {
    let land = mixed();
    let at = DVec2::new(10_000.0, 4_000.0);
    let found = land.public_near(at, 6_000.0);
    assert!(!found.is_empty());
    assert!(found.iter().all(|h| h.public() && h.middle().distance(at) <= 6_000.0));
    assert!(found.windows(2).all(|p| p[0].middle().distance(at) <= p[1].middle().distance(at)));
}

#[test]
fn a_reserve_is_one_holding_and_bars_the_way() {
    let mut land = mixed().clone();
    let at = DVec2::new(12_000.0, 3_000.0);
    let ring: Vec<[f64; 2]> = (0..6).map(|k| (at + DVec2::from_angle(k as f64 * 1.047) * 4_000.0).to_array()).collect();
    land.set_block(Setting { outline: ring, reserve: true, admits_way: false, year: 1870 });
    let held = land.at(at).unwrap();
    assert!(matches!(held.holder, Holder::Reserve(_)));
    assert!(land.bars(at - DVec2::X * 9_000.0, at + DVec2::X * 9_000.0));
    assert!(!land.bars(at + DVec2::new(-9_000.0, 9_000.0), at + DVec2::new(9_000.0, 9_000.0)));
    let lots = land.within(at - 6_000.0, at + 6_000.0);
    for point in random_points(6, at - 5_500.0, at + 5_500.0, 1_500) {
        assert!(holders_of(&lots, point).len() <= 1);
    }
}

#[test]
fn the_roads_see_the_survey_and_the_province() {
    let land = mixed();
    let at = DVec2::new(3_000.0, -3_000.0);
    let Survey::LongLots(lines) = land.survey(at) else { panic!("{:?}", land.survey(at)) };
    assert_eq!(lines.between, 1_754.0);
    // The river runs nearly north and south there, and so does the front.
    assert!(DVec2::from_angle(lines.bearing).y.abs() > 0.95);
    assert_eq!(land.province(at), Some(ProvinceId(0)));
    assert!(land.taken(at) > 0.5);
    let far = DVec2::new(-60_000.0, -60_000.0);
    assert_eq!(land.survey(far), Survey::Open);
    assert_eq!(land.taken(far), 0.0);
    assert!(land.at(far).is_none());
}
