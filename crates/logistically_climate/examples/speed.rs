//! How long the climate takes to answer: run it with `--release`.
use logistically_climate::{Climate, Patch};
use logistically_core::{Calendar, GameTime, Sky, Span};
use std::time::Instant;

fn main() {
    let noon = GameTime(0) + Span::days(40) + Span::hours(12);
    let ground = |x: f64, z: f64| ((x / 9e3).sin() * (z / 7e3).cos()).abs() as f32 * 1200.0;

    let begun = Instant::now();
    let climate = Climate::new(1, Calendar::new(1870), 45.0);
    println!("Making a climate: {:.2} ms", begun.elapsed().as_secs_f64() * 1e3);

    for (side, across) in [(65e3, 256), (500e3, 256), (1000e3, 256)] {
        let patch = Patch {
            x: -side / 2.0,
            z: -side / 2.0,
            step: side / f64::from(across),
            across: across as usize,
            down: across as usize,
        };
        let climate = climate.clone();
        for label in ["first look in a year", "each look after"] {
            let begun = Instant::now();
            let snow = climate.at(noon).snow_over(patch, &ground);
            let took = begun.elapsed().as_secs_f64() * 1e3;
            println!("Snow over {:.0} km square, {} points, {label}: {took:.1} ms", side / 1e3, snow.len());
        }
    }

    let begun = Instant::now();
    let mut sum = 0.0;
    for hour in 0..8760 {
        for place in 0..300 {
            let (x, z) = (f64::from(place % 20) * 3e3, f64::from(place / 20) * 4e3);
            let time = GameTime(0) + Span::hours(hour);
            sum += climate.conditions(time, x, z, f64::from(place) * 4.0).temperature;
        }
    }
    let one_by_one = begun.elapsed().as_secs_f64();
    println!("300 places every hour for a year, one by one: {one_by_one:.2} s ({sum:.0})");

    for label in ["first", "again"] {
        let begun = Instant::now();
        let mut sum = 0.0;
        for hour in 0..2 * 8760 {
            for place in 0..5 {
                let time = GameTime(0) + Span::hours(hour);
                let x = f64::from(place) * 5e3;
                sum += climate.usual().conditions(time, x, 0.0, 300.0).temperature;
            }
        }
        let took = begun.elapsed().as_secs_f64() * 1e3;
        println!("Usual sky, 5 places every hour for two years, {label}: {took:.1} ms ({sum:.0})");
    }

    let begun = Instant::now();
    let outlook = climate.outlook(0.0, 0.0, 1500.0);
    let took = begun.elapsed().as_secs_f64() * 1e3;
    println!("One outlook: {took:.1} ms ({:.0} days of snow)", outlook.snow_days);
}
