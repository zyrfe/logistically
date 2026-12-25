//! The regions of the country and the normals of its places.
use logistically_climate::{Climate, Kind};
use logistically_core::{Calendar, GameTime, Normals, Sky, Span};

const SEED: u64 = 1870;

fn climate(seed: u64) -> Climate {
    Climate::new(seed, Calendar::new(1870), 43.0)
}

/// Points 32 km apart over the whole country, which are those of the climate's own grid.
fn country() -> impl Iterator<Item = (f64, f64)> {
    (-16..=16).flat_map(|s| (-16..=16).map(move |e| (f64::from(e) * 32e3, f64::from(s) * 32e3)))
}

/// The place with the most of something at sea level.
fn most(sky: &Climate, of: impl Fn(&Normals) -> f64) -> (f64, f64) {
    let worth = |(x, z): &(f64, f64)| of(&sky.normals(*x, *z, 0.0));
    country().max_by(|a, b| worth(a).total_cmp(&worth(b))).expect("the country has places")
}

/// How much more of the rain comes in winter than in summer, in millimetres.
fn winter_rain(normals: &Normals) -> f64 {
    normals.precipitation[0] - normals.precipitation[6]
}

/// Places of every sort under one seed, with their heights.
fn places(sky: &Climate) -> [(&'static str, f64, f64, f64); 9] {
    let at = |name, (x, z): (f64, f64), height| (name, x, z, height);
    let dry = most(sky, |n| -n.yearly_precipitation());
    let wet = most(sky, Normals::yearly_precipitation);
    [
        at("home", (0.0, 0.0), 200.0),
        at("on the way out", (0.0, 128e3), 200.0),
        at("driest", dry, 200.0),
        at("above the driest", dry, 2500.0),
        at("wettest", wet, 200.0),
        at("dry summers", most(sky, winter_rain), 200.0),
        at("north", (0.0, -512e3), 200.0),
        at("south", (0.0, 512e3), 200.0),
        at("high", (-240e3, 16e3), 3500.0),
    ]
}

/// The months of so many years as they came, from the weather every hour.
struct Lived {
    temperature: [f64; 12],
    precipitation: [f64; 12],
    /// The share of all hours that were wet, and what fell in each of them.
    wet: f64,
    rate: f64,
    cloud: f64,
}

fn live(sky: &Climate, x: f64, z: f64, height: f64, years: i64) -> Lived {
    let (mut warmth, mut water, mut hours) = ([0.0; 12], [0.0; 12], [0.0; 12]);
    let (mut wet, mut cloud) = (0.0, 0.0);
    for hour in 0..years * 8766 {
        let time = GameTime(0) + Span::hours(hour);
        // The same as `conditions` gives, without reckoning the snow for every year.
        let now = sky.at(time).weather(x, z, height);
        let month = sky.calendar().date(time).month as usize - 1;
        warmth[month] += now.temperature;
        water[month] += now.precipitation;
        hours[month] += 1.0;
        wet += f64::from(u8::from(now.precipitation > 0.0));
        cloud += now.cloud;
    }
    let all: f64 = hours.iter().sum();
    Lived {
        temperature: std::array::from_fn(|m| warmth[m] / hours[m]),
        precipitation: std::array::from_fn(|m| water[m] / years as f64),
        wet: wet / all,
        rate: water.iter().sum::<f64>() / wet,
        cloud: cloud / all,
    }
}

/// Prints how the years lived compare with the normals, and fails where they differ by
/// more than the tolerances: a share of the year's water, for the year and for its summer
/// half, and degrees in any month.
fn agree(years: i64, tolerance: f64, degrees: f64) {
    let sky = &climate(SEED);
    let places = places(sky);
    let lived: Vec<Lived> = std::thread::scope(|scope| {
        let work = places.map(|(_, x, z, height)| {
            scope.spawn(move || live(&sky.clone(), x, z, height, years))
        });
        work.into_iter().map(|work| work.join().expect("the years are lived through")).collect()
    });
    println!("{years} years: normals, then as lived");
    let mut wrong = Vec::new();
    for ((name, x, z, height), lived) in places.into_iter().zip(&lived) {
        let normals = sky.normals(x, z, height);
        let summer = |water: &[f64; 12]| water[3..9].iter().sum::<f64>();
        let (whole, total) = (normals.yearly_precipitation(), lived.precipitation.iter().sum::<f64>());
        let (half, summers) = (summer(&normals.precipitation), summer(&lived.precipitation));
        let worst = (0..12)
            .map(|m| (lived.temperature[m] - normals.temperature[m]).abs())
            .fold(0.0, f64::max);
        println!(
            "{name:<17}{:>5.0}{:>5.0} km{height:>5.0} m: year {whole:>5.0} {total:>5.0} mm ({:>+5.1}%), \
             Apr-Sep {half:>5.0} {summers:>5.0}, Jan {:>5.1} {:>5.1} C, Jul {:>5.1} {:>5.1} C, \
             worst month {worst:.2} C, wet {:.1}% of hours at {:.2} mm/h, cloud {:.2}; {}",
            x / 1e3,
            z / 1e3,
            100.0 * (total / whole - 1.0),
            normals.temperature[0],
            lived.temperature[0],
            normals.temperature[6],
            lived.temperature[6],
            100.0 * lived.wet,
            lived.rate,
            lived.cloud,
            Kind::of(&normals).name(),
        );
        let off = [(total - whole) / whole, (summers - half) / whole];
        if off.iter().any(|off| off.abs() > tolerance) || worst > degrees {
            wrong.push(name);
        }
    }
    assert!(wrong.is_empty(), "the weather does not average to the normals: {wrong:?}");
}

/// Forty years are few enough to run every time, and leave some chance in the averages.
#[test]
fn the_weather_averages_to_the_normals() {
    agree(40, 0.12, 1.5);
}

/// The tolerance that is promised: 3% of the year's water and 0.3 degrees.
#[test]
#[ignore = "takes minutes: run by hand in a release build"]
fn the_weather_of_eight_hundred_years_averages_closely_to_the_normals() {
    agree(800, 0.03, 0.3);
}

#[test]
fn dry_country_has_fewer_and_lighter_falls_and_clearer_hotter_days() {
    let sky = climate(SEED);
    let (x, z) = most(&sky, |n| -n.yearly_precipitation());
    let even = {
        let mut rules = sky.rules().clone();
        rules.regions.varied = false;
        Climate::with_rules(SEED, *sky.calendar(), 43.0, rules)
    };
    let (dry, home) = (live(&sky, x, z, 100.0, 15), live(&even, x, z, 100.0, 15));
    assert!(dry.wet < 0.35 * home.wet, "{} {}", dry.wet, home.wet);
    assert!(dry.rate < 0.8 * home.rate, "{} {}", dry.rate, home.rate);
    assert!(dry.cloud < 0.5 * home.cloud, "{} {}", dry.cloud, home.cloud);
    assert!(dry.temperature[6] > home.temperature[6] + 2.0);
    // Hotter afternoons, but not hotter nights.
    let july = |sky: &Climate, hour: i64| {
        let days = (0..15).flat_map(|year| (181..212).map(move |day| year * 365 + day));
        days.map(|day| GameTime(0) + Span::days(day) + Span::hours(hour))
            .map(|time| sky.at(time).weather(x, z, 100.0).temperature)
            .sum::<f64>()
            / (15.0 * 31.0)
    };
    assert!(july(&sky, 15) > july(&even, 15) + 4.0);
    assert!(july(&sky, 3) < july(&even, 3) + 1.0);
}

#[test]
fn rain_comes_in_winter_in_one_part_in_summer_in_another_and_evenly_between() {
    for seed in 0..60 {
        let sky = climate(seed);
        let shares: Vec<f64> = country()
            .map(|(x, z)| sky.normals(x, z, 0.0))
            .map(|n| n.precipitation[3..9].iter().sum::<f64>() / n.yearly_precipitation())
            .collect();
        let part = |from: f64, to: f64| {
            shares.iter().filter(|s| (from..to).contains(*s)).count() as f64 / shares.len() as f64
        };
        let parts = [part(0.0, 0.35), part(0.35, 0.6), part(0.6, 1.0)];
        assert!(parts.iter().all(|part| *part > 0.05), "seed {seed}: {parts:.2?}");
    }
}

#[test]
fn more_falls_on_high_ground_up_to_a_level_and_less_above_it() {
    let sky = climate(SEED);
    let gain = |(x, z): (f64, f64), height: f64| {
        sky.normals(x, z, height).yearly_precipitation() / sky.normals(x, z, 0.0).yearly_precipitation()
    };
    let dry = most(&sky, |n| -n.yearly_precipitation());
    let wet = most(&sky, Normals::yearly_precipitation);
    for place in [dry, wet] {
        assert!(gain(place, 1200.0) > 1.3 && gain(place, 2500.0) > gain(place, 1200.0));
        assert!(gain(place, 4000.0) < gain(place, 2500.0));
    }
    assert!(gain(dry, 2000.0) > gain(wet, 2000.0) + 0.5, "mountains stand out most in a desert");
}

#[test]
fn the_usual_sky_has_the_same_normals_and_knows_a_desert() {
    let sky = climate(SEED);
    let (x, z) = most(&sky, |n| -n.yearly_precipitation());
    let normals = sky.normals(x, z, 100.0);
    assert_eq!(sky.usual().normals(x, z, 100.0), normals);
    assert_eq!(Kind::of(&normals), Kind::Desert);
    let outlook = sky.outlook(x, z, 100.0);
    assert!((outlook.precipitation / normals.yearly_precipitation() - 1.0).abs() < 0.35);
    for (usual, normal) in outlook.monthly_temperatures().iter().zip(normals.temperature) {
        assert!((usual - normal).abs() < 2.5, "{usual} {normal}");
    }
}

#[test]
fn every_seed_has_desert_and_steppe_and_wet_country() {
    for seed in 0..60 {
        let sky = climate(seed);
        let water: Vec<f64> =
            country().map(|(x, z)| sky.normals(x, z, 0.0).yearly_precipitation()).collect();
        let share = |from: f64, to: f64| {
            let count = water.iter().filter(|w| (from..to).contains(*w)).count();
            count as f64 / water.len() as f64
        };
        let shares = [share(0.0, 250.0), share(250.0, 500.0), share(500.0, 1400.0), share(1400.0, 1e9)];
        assert!((0.02..0.25).contains(&shares[0]), "seed {seed}: {shares:.2?}");
        assert!(shares[1] > 0.05, "seed {seed}: {shares:.2?}");
        assert!(shares[2] > 0.45, "seed {seed}: {shares:.2?}");
        assert!(shares[3] > 0.01, "seed {seed}: {shares:.2?}");
    }
}
