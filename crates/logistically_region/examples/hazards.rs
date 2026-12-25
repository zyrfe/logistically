//! Surveys a line up a made-up mountain valley and over its pass, prints the advice a
//! player would read, lets it live through some winters, and draws the country with what
//! threatens the line.
//!
//! `cargo run --release -p logistically_region --example hazards -- DIR`
use glam::DVec2;
use logistically_core::{Conditions, GameTime, Ground, Normals, Rng, Sky};
use logistically_region::hazards::*;
use logistically_region::{ByMonth, Crossing, Source, WaterKind, Waters};
use std::io::Write;

/// The picture's edges: x from west to east, z from north to south.
const WEST: f64 = -5_500.0;
const EAST: f64 = 5_500.0;
const NORTH: f64 = -12_000.0;
const SOUTH: f64 = 16_000.0;
const PIXEL: f64 = 20.0;
/// Where the valley's head is.
const PASS: f64 = -7_000.0;

fn thalweg(z: f64) -> f64 {
    700.0 * (z / 4_300.0).sin() + 250.0 * (z / 1_700.0).cos()
}

fn floor(z: f64) -> f64 {
    if z > PASS { 1_750.0 - (z - PASS) * 0.042 } else { 1_750.0 - (PASS - z) * 0.05 }
}

struct Alps;

impl Ground for Alps {
    fn height(&self, x: f64, z: f64) -> f32 {
        let wave = |l: f64, a: f64, b: f64| ((x * a + z * b) / l).sin() * ((z * a - x * b) / (l * 1.3)).cos();
        let off = x - thalweg(z);
        let down = ((z - PASS) / (SOUTH - PASS)).clamp(0.0, 1.0);
        let flat = 90.0 + 700.0 * down;
        let away = (off.abs() - flat).max(0.0);
        // The west side is steep and the east gentler; both are cut by gullies.
        let (steep, top) = if off < 0.0 { (0.80, 1_000.0) } else { (0.42, 700.0) };
        // Gullies of uneven size and spacing, wandering as they climb.
        let phase = z / 420.0 + 1.6 * (z / 1_900.0).sin() + 0.8 * (x / 700.0 + z / 2_600.0).sin();
        let deep = 0.20 + 0.12 * (z / 1_300.0 + 0.5).sin();
        let gully = 1.0 - deep * phase.sin().powi(2) * (away / 300.0).min(1.0) * (1.0 - away / 5_000.0).max(0.2);
        let top = top * (1.0 + 0.35 * (z / 2_300.0).sin());
        let side = top * (1.0 - (-away * steep / top).exp() * (1.0 + 0.35 * away * steep / top)) * 1.25 * gully;
        let rough = (away / 200.0).min(1.0) * (25.0 * wave(260.0, 0.5, 0.8) + 8.0 * wave(110.0, 0.9, 0.3));
        let terrace = if off > 0.0 { 9.0 * ((off - 0.55 * flat) / 60.0).clamp(0.0, 1.0) } else { 0.0 };
        (floor(z) + side + rough + terrace + (off.abs() / 300.0).min(1.5)) as f32
    }
}

struct River {
    course: Vec<(DVec2, f32)>,
}

impl River {
    fn new() -> River {
        let mut course = Vec::new();
        let mut z = PASS + 1_500.0;
        while z < SOUTH + 3_000.0 {
            course.push((DVec2::new(thalweg(z), z), (0.8 + (z - PASS) / 23_000.0 * 14.0) as f32));
            z += 100.0;
        }
        River { course }
    }

    fn flow(mean: f32) -> ByMonth {
        // Snow holds the winter back and lets it go in May and June.
        ByMonth([0.3, 0.3, 0.45, 1.1, 2.4, 2.6, 1.5, 0.9, 0.7, 0.7, 0.6, 0.45].map(|s| s * mean))
    }
}

impl Waters for River {
    fn sources(&self, at: DVec2, reach: f64) -> Vec<Source> {
        let near = self.course.iter().min_by(|a, b| a.0.distance(at).total_cmp(&b.0.distance(at)));
        near.filter(|p| p.0.distance(at) <= reach)
            .map(|p| Source { kind: WaterKind::River, at: p.0, distance: p.0.distance(at), flow: River::flow(p.1) })
            .into_iter()
            .collect()
    }

    fn crossings(&self, from: DVec2, to: DVec2) -> Vec<Crossing> {
        let line = to - from;
        let mut met = Vec::new();
        for leg in self.course.windows(2) {
            let (along, turn) = (leg[1].0 - leg[0].0, line.perp_dot(leg[1].0 - leg[0].0));
            let (t, u) = ((leg[0].0 - from).perp_dot(along) / turn, (leg[0].0 - from).perp_dot(line) / turn);
            if (0.0..1.0).contains(&t) && (0.0..1.0).contains(&u) {
                let flow = River::flow(leg[0].1);
                met.push(Crossing {
                    kind: WaterKind::River,
                    at: from + line * t,
                    along: t * line.length(),
                    width: ByMonth(flow.0.map(|q| 4.8 * q.sqrt())),
                    depth: ByMonth(flow.0.map(|q| 0.35 * q.powf(0.4))),
                    flow,
                });
            }
        }
        met.sort_by(|a, b| a.along.total_cmp(&b.along));
        met
    }

    fn is_water(&self, at: DVec2) -> bool {
        self.sources(at, 12.0).len() == 1
    }
}

/// A snowy inland range: -4 C in January and 18 C in July at the sea, 1,300 mm a year.
struct Range;

impl Sky for Range {
    fn conditions(&self, _: GameTime, _: f64, _: f64, _: f64) -> Conditions {
        Conditions::FAIR
    }

    fn normals(&self, _: f64, _: f64, elevation: f64) -> Normals {
        Normals {
            temperature: std::array::from_fn(|m| 7.0 - 11.0 * ((m as f64 - 0.5) / 12.0 * std::f64::consts::TAU).cos() - 0.006 * elevation),
            precipitation: [130.0, 115.0, 110.0, 95.0, 100.0, 105.0, 90.0, 95.0, 100.0, 115.0, 120.0, 125.0],
        }
    }
}

/// The formation a builder might give it: the ground evened out over 500 m, with a bridge
/// at each river, a trestle where the bank would be over 12 m and a tunnel under more
/// than 18 m.
fn works(points: &[DVec2], water: &River) -> Line {
    let mut line = Line::along(points);
    let length = line.length();
    let at = |along: f64| {
        let mut left = along.clamp(0.0, length);
        for leg in points.windows(2) {
            let d = leg[0].distance(leg[1]);
            if left <= d {
                return leg[0].lerp(leg[1], left / d);
            }
            left -= d;
        }
        points[points.len() - 1]
    };
    let ground = |along: f64| { let p = at(along); Alps.height(p.x, p.y) };
    let level = |along: f64| (-10..=10).map(|k| ground(along + k as f64 * 25.0)).sum::<f32>() / 21.0 + 0.5;
    let mut from = 0.0;
    while from < length {
        let to = (from + 50.0f64).min(length);
        let cut = ground((from + to) / 2.0) - level((from + to) / 2.0);
        let carried = if !water.crossings(at(from), at(to)).is_empty() || cut < -12.0 {
            Some(Carried::Bridge)
        } else if cut > 18.0 {
            Some(Carried::Tunnel)
        } else {
            None
        };
        line.sections.push(Section { from, to, level: [level(from), level(to)], cut: cut.max(0.0), rock: None, carried });
        from = to;
    }
    line
}

struct Picture {
    wide: usize,
    high: usize,
    data: Vec<[f32; 3]>,
}

impl Picture {
    fn dot(&mut self, at: DVec2, radius: f64, colour: [f32; 3], share: f32) {
        let r = (radius / PIXEL).ceil() as i64;
        let (cx, cz) = (((at.x - WEST) / PIXEL) as i64, ((at.y - NORTH) / PIXEL) as i64);
        for z in cz - r..=cz + r {
            for x in cx - r..=cx + r {
                let inside = ((x - cx).pow(2) + (z - cz).pow(2)) as f64 <= (radius / PIXEL).powi(2);
                if inside && x >= 0 && z >= 0 && (x as usize) < self.wide && (z as usize) < self.high {
                    let p = &mut self.data[z as usize * self.wide + x as usize];
                    *p = std::array::from_fn(|i| p[i] + (colour[i] - p[i]) * share);
                }
            }
        }
    }

    fn stroke(&mut self, points: &[DVec2], radius: f64, colour: [f32; 3]) {
        for leg in points.windows(2) {
            let n = (leg[0].distance(leg[1]) / PIXEL * 2.0).ceil().max(1.0) as usize;
            for k in 0..=n {
                self.dot(leg[0].lerp(leg[1], k as f64 / n as f64), radius, colour, 1.0);
            }
        }
    }

    fn fill(&mut self, ring: &[DVec2], colour: [f32; 3], share: f32) {
        for z in 0..self.high {
            for x in 0..self.wide {
                let p = DVec2::new(WEST + x as f64 * PIXEL, NORTH + z as f64 * PIXEL);
                let inside = (0..ring.len()).filter(|i| {
                    let (a, b) = (ring[*i], ring[(i + 1) % ring.len()]);
                    (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y)
                });
                if inside.count() % 2 == 1 {
                    let q = &mut self.data[z * self.wide + x];
                    *q = std::array::from_fn(|i| q[i] + (colour[i] - q[i]) * share);
                }
            }
        }
    }

    fn save(&self, path: &str) {
        let mut out = std::io::BufWriter::new(std::fs::File::create(path).expect("the folder exists"));
        write!(out, "P6\n{} {}\n255\n", self.wide, self.high).unwrap();
        for p in &self.data {
            out.write_all(&p.map(|c| c.clamp(0.0, 255.0) as u8)).unwrap();
        }
    }
}

fn relief() -> Picture {
    let (wide, high) = (((EAST - WEST) / PIXEL) as usize, ((SOUTH - NORTH) / PIXEL) as usize);
    let mut data = Vec::new();
    for iz in 0..high {
        for ix in 0..wide {
            let (x, z) = (WEST + ix as f64 * PIXEL, NORTH + iz as f64 * PIXEL);
            let h = Alps.height(x, z);
            let (dx, dz) = (Alps.height(x + 20.0, z) - h, Alps.height(x, z + 20.0) - h);
            let light = (0.75 + (dx + dz) / 45.0).clamp(0.3, 1.1);
            let t = ((h - 800.0) / 1_800.0).clamp(0.0, 1.0);
            data.push([(150.0 + 80.0 * t) * light, (165.0 + 60.0 * t) * light, (125.0 + 100.0 * t) * light]);
        }
    }
    Picture { wide, high, data }
}

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let water = River::new();
    let country = Country::new(&Alps, &Range, &water);
    // Up the west side of the river, close under the steep slopes, across it, then along
    // the east side to the pass and down the other side.
    let mut points = Vec::new();
    let mut z = SOUTH - 500.0;
    while z > NORTH + 500.0 {
        let half = 90.0 + 700.0 * ((z - PASS) / (SOUTH - PASS)).clamp(0.0, 1.0);
        let side = if z > 11_000.0 { 0.2 } else if z > 5_000.0 { -0.9 } else if z > 500.0 { -0.45 } else { 0.6 };
        points.push(DVec2::new(thalweg(z) + side * half, z));
        z -= 500.0;
    }
    let line = works(&points, &water);
    let mut survey = Survey::new(Rules::default());
    let start = std::time::Instant::now();
    let advice = survey.assess(&line, &country);
    println!("{:.1} km surveyed in {:?}; shut {:.0} hours in a usual year\n", advice.length / 1_000.0, start.elapsed(), advice.hours());
    for hazard in &advice.hazards {
        println!("km {:.1} to {:.1}: {}", hazard.from / 1_000.0, hazard.to / 1_000.0, hazard.advice());
        if hazard.rate() * hazard.damage.hours > 5.0 || hazard.kind == Kind::Flood {
            for remedy in survey.remedies(hazard, &line, &country).iter().take(4) {
                println!("      - {}", remedy.words());
            }
        }
    }

    println!("\nThe first five years:");
    let weather = |spot: Spot, month: i64| {
        let mut rng = Rng::new(4).fork(month as u64);
        MonthWeather::draw(&Range.normals(spot.x, spot.z, spot.elevation), month.rem_euclid(12) as u32 + 1, survey.rules(), &mut rng)
    };
    for month in 0..60i64 {
        let m = month as u32 % 12 + 1;
        let year = 1870 + month as i32 / 12;
        for e in befalls(&advice, year, m, &|spot, ago| weather(spot, month - ago as i64), 4, survey.rules()).struck {
            let does = if e.damage.snow > 0.0 { format!("{:.1} m of snow", e.damage.snow) } else { format!("shut {:.0} hours", e.damage.hours) };
            println!("  {year}-{m:02}: {} at km {:.1}, {does}", e.kind.name(), e.along / 1_000.0);
        }
    }

    let mut picture = relief();
    let plan = |ring: &[[f64; 2]]| ring.iter().map(|p| DVec2::from(*p)).collect::<Vec<_>>();
    let colour = |kind| match kind {
        Kind::Avalanche => [90.0, 150.0, 255.0],
        Kind::Slide | Kind::CuttingSlip => [150.0, 90.0, 30.0],
        Kind::Rockfall | Kind::CuttingRockfall => [90.0, 90.0, 90.0],
        _ => [60.0, 200.0, 210.0],
    };
    for h in &advice.hazards {
        picture.fill(&plan(&h.origin.outline), colour(h.kind), if h.kind == Kind::Slide { 0.25 } else { 0.4 });
    }
    let river: Vec<DVec2> = water.course.iter().map(|p| p.0).collect();
    picture.stroke(&river, 25.0, [30.0, 80.0, 190.0]);
    for h in &advice.hazards {
        picture.stroke(&plan(&h.origin.path), 22.0, colour(h.kind));
    }
    // The line from green, through yellow, to red at two days shut a year on a kilometre.
    let along = |s: f64| {
        let mut left = s;
        for leg in points.windows(2) {
            let d = leg[0].distance(leg[1]);
            if left <= d {
                return leg[0].lerp(leg[1], left / d);
            }
            left -= d;
        }
        points[points.len() - 1]
    };
    picture.stroke(&points, 60.0, [20.0, 20.0, 20.0]);
    for s in &advice.stretches {
        let risk = (s.hours / ((s.to - s.from) / 1_000.0) / 48.0).sqrt().min(1.0) as f32;
        let colour = [510.0 * risk.min(0.5), 510.0 * (1.0 - risk).min(0.5) * 0.85, 0.0];
        let n = ((s.to - s.from) / 20.0).ceil() as usize;
        for k in 0..=n {
            picture.dot(along(s.from + (s.to - s.from) * k as f64 / n as f64), 40.0, colour, 1.0);
        }
    }
    picture.save(&format!("{dir}/line.ppm"));

    // The country as the map layer would show it: a picture for each of three hazards.
    let field = levels(&country, 16_000.0, 500.0, survey.rules());
    let mut wide = Picture { wide: 0, high: 0, data: Vec::new() };
    let one = relief();
    wide.wide = one.wide * 3;
    wide.high = one.high;
    for z in 0..one.high {
        for kind in [Kind::Avalanche, Kind::Slide, Kind::Flood] {
            for x in 0..one.wide {
                let at = DVec2::new(WEST + x as f64 * PIXEL, NORTH + z as f64 * PIXEL);
                let shade = field.at(at).map_or(0.0, |l| l.shade(kind)) * 0.8;
                let p = one.data[z * one.wide + x];
                wide.data.push(std::array::from_fn(|i| p[i] + ([225.0, 30.0, 30.0][i] - p[i]) * shade));
            }
        }
    }
    wide.save(&format!("{dir}/levels.ppm"));
    println!("\nPictures in {dir}");
}
