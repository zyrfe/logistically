//! Prints a year at a few places, and what latitude does to the snow, to judge whether
//! the climate is believable: `cargo run -p logistically_climate --example year`.
use logistically_climate::{Climate, Rules, name_of_day};
use logistically_core::{Calendar, GameTime, Sky, Span};

const MONTHS: &str = "   Jul   Aug   Sep   Oct   Nov   Dec   Jan   Feb   Mar   Apr   May   Jun";

fn span(season: Option<(u32, u32)>) -> String {
    season.map_or("none in most years".into(), |(from, to)| {
        if (from, to) == (1, 365) {
            "all year".into()
        } else {
            format!("{} to {}", name_of_day(from), name_of_day(to))
        }
    })
}

fn main() {
    let calendar = Calendar::new(1870);
    let climate = Climate::new(1870, calendar, 42.0);
    println!("One year hour by hour, July 1870 to June 1871, then what is usual there.");
    for (name, latitude, elevation) in [
        ("South and low", 35.0, 100.0),
        ("Middle and low", 42.0, 200.0),
        ("North and low", 48.0, 200.0),
        ("Middle and high", 42.0, 1500.0),
        ("North and high", 48.0, 1500.0),
    ] {
        let z = climate.z_of(latitude);
        // Per month, July first: hours, warmth, days of snow, days of frost, water, depth.
        let mut months = [[0.0f64; 6]; 12];
        let (mut shortest, mut longest) = (24.0f64, 0.0f64);
        let (mut coldest, mut warmest) = (f64::MAX, f64::MIN);
        for hour in 181 * 24..546 * 24 {
            let time = GameTime(0) + Span::hours(hour);
            let now = climate.conditions(time, 0.0, z, elevation);
            let month = &mut months[(calendar.date(time).month as usize + 5) % 12];
            month[0] += 1.0;
            month[1] += now.temperature;
            month[4] += now.precipitation;
            month[5] = month[5].max(now.snow_depth);
            if hour % 24 == 12 {
                month[2] += f64::from(now.snow_depth >= climate.rules().snow.covered);
                month[3] += f64::from(now.frozen);
                shortest = shortest.min(now.day_length());
                longest = longest.max(now.day_length());
            }
            coldest = coldest.min(now.temperature);
            warmest = warmest.max(now.temperature);
        }
        println!("\n{name}: {latitude} N, {elevation} m");
        println!("{:<20}{MONTHS}   Year", "");
        let row = |label: &str, places: usize, year: f64, pick: &dyn Fn(&[f64; 6]) -> f64| {
            print!("  {label:<18}");
            for month in &months {
                print!("{:>6.places$}", pick(month));
            }
            println!("{year:>7.places$}");
        };
        let total = |n: usize| months.iter().map(|month| month[n]).sum::<f64>();
        let deepest = months.iter().map(|month| month[5]).fold(0.0, f64::max);
        row("Mean temp, C", 1, total(1) / total(0), &|m| m[1] / m[0]);
        row("Rain and snow, mm", 0, total(4), &|m| m[4]);
        row("Snow cover, days", 0, total(2), &|m| m[2]);
        row("Deepest snow, cm", 0, deepest * 100.0, &|m| m[5] * 100.0);
        row("Frozen, days", 0, total(3), &|m| m[3]);
        println!(
            "  Coldest {coldest:.0} C, warmest {warmest:.0} C; shortest day {shortest:.1} h, longest {longest:.1} h"
        );
        let usual = climate.outlook(0.0, z, elevation);
        println!(
            "  Usual year: {:.0} days of snow cover, deepest {:.0} cm, {:.0} days frozen, {:.0} C to {:.0} C",
            usual.snow_days, usual.deepest_snow * 100.0, usual.frozen_days, usual.coldest, usual.warmest
        );
        println!(
            "    snow lies {}; 30 cm lies {}; ground frozen {}",
            span(usual.snow_season(climate.rules().snow.covered)),
            span(usual.snow_season(0.3)),
            span(usual.frozen_season())
        );
    }

    println!("\nWhat latitude does at 100 m above the sea (the average of 150 winters)");
    let mut rules = Rules::default();
    rules.outlook.years = 150;
    let long = Climate::with_rules(1870, calendar, 42.0, rules);
    println!("  Latitude  Jan C  Jul C  mm/yr  Snow days  Deepest cm  Frozen days  Snow lies");
    for latitude in (30..=52).rev() {
        let usual = long.outlook(0.0, long.z_of(f64::from(latitude)), 100.0);
        let warmth = usual.monthly_temperatures();
        println!(
            "  {latitude:>5} N {:>7.1}{:>7.1}{:>7.0}{:>11.0}{:>12.0}{:>13.0}  {}",
            warmth[0],
            warmth[6],
            usual.precipitation,
            usual.snow_days,
            usual.deepest_snow * 100.0,
            usual.frozen_days,
            span(usual.snow_season(climate.rules().snow.covered))
        );
    }

    println!("\nSnow line in metres on the 15th, winter 1870-71 (- : no snow at any height)");
    println!("{:<12}{MONTHS}", "");
    for latitude in [35.0, 40.0, 45.0, 50.0] {
        print!("  {latitude} N      ");
        for month in 0..12 {
            // The middle of each month, near enough.
            let time = GameTime(0) + Span::days(195 + month * 365 / 12);
            match climate.snow_line(time, 0.0, climate.z_of(latitude)) {
                Some(height) => print!("{height:>6.0}"),
                None => print!("{:>6}", "-"),
            }
        }
        println!();
    }
}
