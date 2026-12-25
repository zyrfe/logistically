//! Lays roads over a made-up country that has provinces and holdings, once as it is held
//! and once as if it were wild, and draws the most settled part of it as held:
//! `cargo run -p logistically_region --example roads_held --release -- [seed]
//! [half-width in metres] [file.ppm] [width of the picture in metres]`.
use glam::DVec2;
use logistically_core::{Ground, TownId};
use logistically_region::holdings::{self, Holdings};
use logistically_region::provinces::Rules;
use logistically_region::{Place, RoadClass, RoadRules, Roads, Survey, Tenure, Unsurveyed};
use std::time::Instant;

#[path = "../tests/provinces_country/mod.rs"]
mod country;

const PIXELS: usize = 1600;

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let number = |i: usize, usual: f64| words.get(i).map_or(usual, |w| w.parse().expect("a number"));
    let (seed, half, wide) = (number(0, 1.0) as u64, number(1, 262_144.0), number(3, 90_000.0));
    let country = country::Country::survey(seed, half, 1024.0);
    let provinces = country.provinces(&Rules::default());
    let held = Holdings::found(
        seed,
        &country.land,
        &country.water,
        &country.courses,
        &country.viability,
        &country.towns,
        provinces,
        &holdings::Rules::default(),
    );
    let places: Vec<Place> = (0..)
        .zip(&country.towns)
        .map(|(i, town)| Place { id: TownId(i), at: town.at, people: town.people })
        .collect();
    let lay = |tenure: &dyn Tenure| {
        let start = Instant::now();
        let roads = Roads::lay(&places, &country.land, &country.water, tenure, half, &RoadRules::default());
        println!("{} places joined in {:.2} s, {} groups", places.len(), start.elapsed().as_secs_f64(), roads.groups().len());
        roads
    };
    let mut roads = lay(&Unsurveyed);
    if std::env::var_os("WILD").is_none() {
        roads = lay(&held);
    }
    let Some(file) = words.get(2) else { return };

    // The town with most taken land and most people near it.
    let near = |at: DVec2| places.iter().filter(|p| p.at.distance(at) < wide / 2.0).count() as f64;
    let ruled = |at: DVec2| {
        let round = (0..12).map(|n| at + DVec2::from_angle(n as f64 * 0.524) * wide * 0.3);
        round.filter(|p| held.survey(*p).lines().is_some()).map(|p| held.taken(p) as f64).sum::<f64>()
    };
    let middle = places
        .iter()
        .map(|p| p.at.clamp(DVec2::splat(wide / 2.0 - half), DVec2::splat(half - wide / 2.0)))
        .max_by(|a, b| (near(*a) * ruled(*a)).total_cmp(&(near(*b) * ruled(*b))))
        .expect("there are towns");
    println!("round {middle:.0}");
    let low = middle - wide / 2.0;
    let step = wide / PIXELS as f64;
    let mut pixels: Vec<[u8; 3]> = Vec::with_capacity(PIXELS * PIXELS);
    for i in 0..PIXELS * PIXELS {
        let at = low + DVec2::new((i % PIXELS) as f64 + 0.5, (i / PIXELS) as f64 + 0.5) * step;
        let height = country.land.height(at.x, at.y);
        let lit = 1.0 + ((height - country.land.height(at.x - 200.0, at.y - 200.0)) as f64 / 60.0).clamp(-0.3, 0.2);
        let taken = held.taken(at) as f64;
        let tint = match held.survey(at) {
            Survey::Open => [215.0, 215.0, 200.0],
            Survey::Sections(_) => [235.0, 215.0, 150.0],
            Survey::LongLots(_) => [190.0, 220.0, 150.0],
            Survey::Irregular => [225.0, 190.0, 180.0],
        };
        pixels.push(tint.map(|c| (c * lit * (1.08 - 0.25 * taken)).clamp(0.0, 255.0) as u8));
    }
    let mut line = |points: &[DVec2], radius: f64, colour: [u8; 3]| {
        for w in points.windows(2) {
            let count = (w[0].distance(w[1]) / step * 2.0).ceil().max(1.0);
            for n in 0..=count as usize {
                let at = (w[0].lerp(w[1], n as f64 / count) - low) / step;
                let r = radius.ceil() as i64;
                for (dx, dz) in (-r..=r).flat_map(|dz| (-r..=r).map(move |dx| (dx, dz))) {
                    let (x, z) = (at.x as i64 + dx, at.y as i64 + dz);
                    let on = |v: i64| v >= 0 && v < PIXELS as i64;
                    if on(x) && on(z) && DVec2::new(dx as f64, dz as f64).length() <= radius {
                        pixels[z as usize * PIXELS + x as usize] = colour;
                    }
                }
            }
        }
    };
    for river in &country.courses.rivers {
        line(&river.points, 1.0, [60, 110, 190]);
    }
    for s in roads.stretches() {
        let (radius, colour) = match s.class {
            RoadClass::PackTrail => (0.6, [150, 110, 60]),
            RoadClass::CartTrack => (1.0, [120, 65, 20]),
            RoadClass::WagonRoad => (1.6, [150, 20, 10]),
        };
        line(&s.line, radius, colour);
    }
    for p in &places {
        line(&[p.at, p.at], (p.people.sqrt() / 15.0).clamp(3.0, 8.0), [20, 20, 20]);
    }
    let mut bytes = format!("P6\n{PIXELS} {PIXELS}\n255\n").into_bytes();
    bytes.extend(pixels.iter().flatten());
    std::fs::write(file, bytes).expect("the picture is written");
    println!("{file}");
}
