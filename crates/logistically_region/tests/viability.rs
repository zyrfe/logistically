//! The survey of the country and the towns put on it, tried on countries made for it.
use glam::DVec2;
use logistically_core::Normals;
use logistically_region::viability::{
    settle, settle_more, settle_within, Attraction, Layer, Proposal, Rank, Rules, Settlement, Viability,
};
use logistically_region::{ByMonth, Dry, Waters};

mod viability_doubles;
use viability_doubles::{cold_upland, desert, hills, temperate, year, Climate, Country, Drawn, River};

const HALF: f64 = 150_000.0;

/// A plain a little up from the sea, with a slight roll.
fn plain(x: f64, z: f64) -> f32 {
    (200.0 + 15.0 * hills(x, z, 9000.0, 2)) as f32
}

fn survey(normals: fn() -> Normals, waters: &dyn Waters) -> Viability {
    Viability::survey(&plain, &Climate(move |_, _, _| normals()), waters, HALF, &Rules::default())
}

/// One river from the west edge to the east.
fn river(flow: ByMonth) -> Drawn {
    let course = (0..=30)
        .map(|k| {
            let x = -HALF + f64::from(k) * 10_000.0;
            DVec2::new(x, 20_000.0 * (x / 60_000.0).sin())
        })
        .collect();
    Drawn { rivers: vec![River { course, flow }], ..Drawn::default() }
}

fn people(towns: &[Settlement]) -> f64 {
    towns.iter().map(|t| t.people).sum()
}

#[test]
fn a_desert_without_water_has_no_towns() {
    let viability = survey(desert, &Dry);
    assert!(viability.combined().cells().iter().all(|v| *v < 0.02));
    assert!(viability.people().cells().iter().all(|p| *p < 40.0));
    for seed in 0..20 {
        assert_eq!(settle(seed, &viability, &Rules::default()), []);
    }
    let why = viability.explain(DVec2::ZERO).unwrap();
    assert!(why.words.iter().any(|w| w.contains("No dependable water")), "{why:?}");
    assert!(why.words.iter().any(|w| w.contains("Too dry to farm")), "{why:?}");
}

#[test]
fn a_river_through_the_desert_has_towns_strung_along_it() {
    let waters = river(ByMonth::steady(80.0));
    let viability = survey(desert, &waters);
    let towns = settle(1, &viability, &Rules::default());
    assert!(towns.len() >= 6, "{}", towns.len());
    for town in &towns {
        assert!(waters.rivers[0].nearest(town.at).distance(town.at) < 10_000.0, "{town:?}");
    }
    let (west, east) = towns.iter().fold((0.0f64, 0.0f64), |(w, e), t| (w.min(t.at.x), e.max(t.at.x)));
    assert!(east - west > HALF, "strung out from {west} to {east}");
}

#[test]
fn a_river_that_fails_in_summer_is_worth_less_than_one_that_does_not() {
    let mut fails = ByMonth::steady(80.0);
    fails.0[5..10].fill(0.0);
    let (steady, seasonal) = (survey(desert, &river(ByMonth::steady(80.0))), survey(desert, &river(fails)));
    let at = |v: &Viability| (v.layers_at(DVec2::ZERO).unwrap().water, *v.combined().at(DVec2::ZERO).unwrap());
    assert!(at(&seasonal).0 < 0.5 * at(&steady).0);
    assert!(at(&seasonal).1 < 0.6 * at(&steady).1, "{:?} {:?}", at(&seasonal), at(&steady));
    let towns = |v| people(&settle(1, v, &Rules::default()));
    assert!(towns(&seasonal) < 0.3 * towns(&steady));
}

#[test]
fn the_sea_is_no_use_for_drinking() {
    // The west of the map is sea and the rest is desert.
    let ground = |x: f64, z: f64| if x < -50_000.0 { -20.0 } else { plain(x, z) };
    let waters = Drawn::default().with_sea(&ground, HALF);
    let sky = Climate(|_, _, _| desert());
    let viability = Viability::survey(&ground, &sky, &waters, HALF, &Rules::default());
    assert!(viability.layer(Layer::Ways).cells().iter().any(|w| *w > 0.1), "there is a coast");
    assert!(viability.layer(Layer::Water).cells().iter().all(|w| *w < 0.05));
    assert_eq!(settle(3, &viability, &Rules::default()), []);
}

#[test]
fn a_closed_bay_draws_a_larger_town_than_an_open_coast() {
    // A straight coast at x = 0 with one bay cut into it behind a narrow entrance.
    let bay = DVec2::new(9000.0, 0.0);
    let ground = move |x: f64, z: f64| {
        let at = DVec2::new(x, z);
        if x < 0.0 || at.distance(bay) < 6000.0 || (x < 9000.0 && z.abs() < 2100.0) { -20.0 } else { plain(x, z) }
    };
    let waters = Drawn::default().with_sea(&ground, HALF);
    let viability = Viability::survey(&ground, &Climate(|_, _, _| temperate()), &waters, HALF, &Rules::default());
    let inside = viability.explain(bay + DVec2::X * 7500.0).unwrap();
    let open = viability.explain(DVec2::new(1000.0, 90_000.0)).unwrap();
    assert!(inside.words.contains(&"Sheltered coast".to_string()), "{inside:?}");
    assert!(open.words.contains(&"Open coast".to_string()), "{open:?}");
    assert!(inside.viability > open.viability && inside.people > 1.5 * open.people, "{inside:?} {open:?}");
}

#[test]
fn a_salt_lake_is_neither_a_harbour_nor_a_drink_and_a_fresh_one_is_a_drink() {
    let shore = DVec2::new(11_000.0, 0.0);
    let salt = Drawn { salt: vec![(DVec2::ZERO, 10_000.0)], ..Drawn::default() };
    let fresh = Drawn { lakes: vec![(DVec2::ZERO, 10_000.0, ByMonth::steady(5.0))], ..Drawn::default() };
    let salt = survey(desert, &salt);
    assert_eq!(settle(1, &salt, &Rules::default()), []);
    assert_eq!(salt.layers_at(shore).unwrap().ways, 0.0);
    let fresh = survey(desert, &fresh).explain(shore).unwrap();
    assert!(fresh.layers.water > 0.9 && fresh.people > 0.0, "{fresh:?}");
    assert!(fresh.words.contains(&"Lake shore".to_string()), "{fresh:?}");
}

#[test]
fn where_two_rivers_meet_is_better_than_along_either() {
    let mut waters = river(ByMonth::steady(80.0));
    waters.rivers.push(River {
        course: vec![DVec2::new(0.0, -140_000.0), DVec2::ZERO],
        flow: ByMonth::steady(60.0),
    });
    let viability = survey(temperate, &waters);
    let meeting = viability.explain(DVec2::new(1500.0, -1500.0)).unwrap();
    let along = viability.explain(waters.rivers[0].nearest(DVec2::new(70_000.0, 0.0))).unwrap();
    assert!(meeting.words.contains(&"Meeting of two rivers".to_string()), "{meeting:?}");
    assert!(meeting.people > along.people, "{meeting:?} {along:?}");
}

#[test]
fn a_gap_in_the_hills_is_a_pass() {
    // A ridge along x = 0 with a saddle in it at the middle.
    let ground = |x: f64, z: f64| {
        let ridge = 900.0 * (-(x / 9000.0).powi(2)).exp();
        (100.0 + ridge * (1.0 - 0.7 * (-(z / 5000.0).powi(2)).exp())) as f32
    };
    let viability = Viability::survey(&ground, &Climate(|_, _, _| temperate()), &Dry, HALF, &Rules::default());
    let says_pass = |x, z| viability.explain(DVec2::new(x, z)).unwrap().words.contains(&"Pass through the hills".into());
    assert!(says_pass(100.0, 100.0));
    assert!(!says_pass(100.0, 60_000.0) && !says_pass(60_000.0, 100.0));
}

#[test]
fn a_temperate_plain_has_many_more_people_than_a_cold_upland() {
    let high = |x: f64, z: f64| plain(x, z) + 1200.0;
    let rules = Rules::default();
    let sky = Climate(|_, _, _| cold_upland());
    let upland = Viability::survey(&high, &sky, &Dry, HALF, &rules);
    let (low, up) = (settle(1, &survey(temperate, &Dry), &rules), settle(1, &upland, &rules));
    assert!(people(&low) > 8.0 * people(&up).max(1.0), "{} and {}", people(&low), people(&up));
    assert!(low.len() > 40 && low.len() > 2 * up.len(), "{} and {}", low.len(), up.len());
}

#[test]
fn few_places_are_large_and_many_are_small() {
    let towns = settle(4, &survey(temperate, &Dry), &Rules::default());
    let half_the_people = people(&towns) / 2.0;
    let mut sum = 0.0;
    let largest = towns.iter().take_while(|t| { sum += t.people; sum < half_the_people }).count();
    assert!(largest * 4 < towns.len(), "{largest} of {} hold half the people", towns.len());
}

/// The varied country, made smaller so that the tests are quick.
fn varied() -> (Country, Viability) {
    let country = Country::new(300_000.0);
    let viability = Viability::survey(&country, &country.sky(), &country.waters, country.half, &Rules::default());
    (country, viability)
}

#[test]
fn a_varied_country_is_settled_as_people_would() {
    let (country, viability) = varied();
    let rules = Rules::default();
    for seed in 1..=5 {
        let towns = settle(seed, &viability, &rules);
        assert!(towns.len() > 60, "{}", towns.len());

        // The largest town is on water.
        let chief = &towns[0];
        assert!(!country.waters.sources(chief.at, 5000.0).is_empty(), "{chief:?}");

        for (i, town) in towns.iter().enumerate() {
            // Nothing stands in the sea or a river.
            assert!(logistically_core::Ground::height(&country, town.at.x, town.at.y) > 0.0, "{town:?}");
            assert!(!country.waters.is_water(town.at), "{town:?}");
            assert_eq!(town.rank, Rank::of(town.people, &rules));
            assert!(!town.reasons.is_empty(), "{town:?}");
            // Large towns are not neighbours.
            for other in &towns[..i] {
                let apart = town.at.distance(other.at);
                assert!(apart > 0.9 * rules.spacing, "{apart}");
                if town.people >= rules.city {
                    assert!(apart > 30_000.0, "{} and {} people {apart} m apart", town.people, other.people);
                }
            }
        }
    }
}

#[test]
fn the_same_seed_gives_the_same_towns_and_another_seed_others() {
    let viability = survey(temperate, &Dry);
    let rules = Rules::default();
    assert_eq!(settle(7, &viability, &rules), settle(7, &survey(temperate, &Dry), &rules));
    let (one, other) = (settle(7, &viability, &rules), settle(8, &viability, &rules));
    let shared = one.iter().filter(|t| other.iter().any(|o| o.at == t.at)).count();
    assert!(shared * 2 < one.len(), "{shared} of {}", one.len());
}

#[test]
fn settling_a_region_gives_the_same_towns_as_settling_the_whole_map() {
    let (_, viability) = varied();
    let rules = Rules::default();
    let around = DVec2::new(-100_000.0, 20_000.0);
    let region = settle_within(2, &viability, &rules, around, 80_000.0);
    let whole = settle(2, &viability, &rules);
    assert!(!region.is_empty() && region.len() < whole.len());
    let inside: Vec<_> = whole.into_iter().filter(|t| t.at.distance(around) <= 80_000.0).collect();
    assert_eq!(region, inside);
}

#[test]
fn a_mine_brings_a_camp_to_the_desert_and_no_further_than_its_reach() {
    let mut viability = survey(desert, &Dry);
    let at = DVec2::new(40_000.0, -25_000.0);
    viability.set_attractions(&[Attraction { at, pull: 1.0, radius: 15_000.0, words: "Silver mine".into() }]);
    assert!(*viability.combined().at(at).unwrap() > 0.6);
    assert!(*viability.combined().at(at + DVec2::new(20_000.0, 0.0)).unwrap() < 0.02);
    assert_eq!(viability.explain(at).unwrap().words[0], "Silver mine");
    let camps: Vec<_> = (0..40).flat_map(|seed| settle(seed, &viability, &Rules::default())).collect();
    assert!(!camps.is_empty());
    for camp in &camps {
        assert!(camp.at.distance(at) < 15_000.0);
        assert_eq!(camp.reasons[0], "Silver mine");
    }
    viability.set_attractions(&[]);
    assert!(*viability.combined().at(at).unwrap() < 0.02, "and it goes when the mine does");
}

#[test]
fn towns_added_later_leave_the_old_ones_alone() {
    let waters = river(ByMonth::steady(80.0));
    let viability = survey(temperate, &waters);
    let rules = Rules::default();
    let old = settle(1, &viability, &rules);
    // A gap in the towns, and a place on top of one.
    let gap = (0..200)
        .map(|k| DVec2::new(-100_000.0 + 1000.0 * f64::from(k), 60_000.0))
        .find(|p| old.iter().all(|t| t.at.distance(*p) > rules.later_spacing))
        .expect("there is room between the towns");
    let ferry = |at| Proposal { at, pull: 0.2, words: "Ferry over the river".into() };
    let proposals =
        [ferry(gap), ferry(gap + DVec2::X * 500.0), ferry(old[0].at + DVec2::X * 100.0), ferry(DVec2::splat(1e9))];
    let new = settle_more(1, &old, &proposals, &viability, &rules);
    assert_eq!(new.len(), 1, "{new:?}");
    assert_eq!(new[0].at, gap);
    assert_eq!(new[0].reasons[0], "Ferry over the river");
    assert_eq!(new, settle_more(1, &old, &proposals, &viability, &rules));
}

#[test]
fn a_place_can_be_explained() {
    let waters = river(ByMonth::steady(80.0));
    let viability = survey(temperate, &waters);
    let why = viability.explain(DVec2::ZERO).unwrap();
    assert!(why.words.contains(&"River that never runs dry, close by".to_string()), "{why:?}");
    assert!(why.words.iter().any(|w| w.starts_with("Good ploughland, ")), "{why:?}");
    assert!(viability.explain(DVec2::splat(2.0 * HALF)).is_none());

    let frozen = survey(|| year(-20.0, 18.0, 200.0), &Dry);
    let why = frozen.explain(DVec2::ZERO).unwrap();
    assert!(why.words.iter().any(|w| w.starts_with("Bitter winters")), "{why:?}");
    assert!(why.viability < 0.05);
}

#[test]
#[ignore = "a timing, for release builds"]
fn viability_of_the_full_map_takes_a_few_seconds() {
    let half = 524_288.0;
    let ground = |x: f64, z: f64| (300.0 + 400.0 * viability_doubles::fractal(x, z, 60_000.0, 8, 0.5, 1)) as f32;
    let rules = Rules::default();
    let begun = std::time::Instant::now();
    let viability = Viability::survey(&ground, &Climate(|_, _, _| temperate()), &Dry, half, &rules);
    let surveyed = begun.elapsed();
    let towns = settle(1, &viability, &rules);
    println!("survey {surveyed:?}, settling {:?}, {} towns", begun.elapsed() - surveyed, towns.len());
    assert!(surveyed.as_secs_f64() < 10.0);
}
