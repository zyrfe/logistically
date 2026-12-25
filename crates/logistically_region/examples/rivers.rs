//! Surveys a made-up country under four climates and draws each: relief, rivers by flow,
//! seasonal rivers in orange, lakes in blue, salt lakes in violet, pans in white.
//!
//! `cargo run -p logistically_region --example rivers --release -- DIRECTORY [CELL_KM] [SEED]`
use glam::DVec2;
use logistically_core::{Conditions, GameTime, Ground, Normals, Sky};
use logistically_region::hydrology::{Hydrology, LakeKind, Mouth, Rules};
use std::time::Instant;

const HALF: f64 = 524_288.0;

/// Fractal hills: a range down the west, plains to the east, sea to the south-east.
struct Country(u64);

impl Country {
    fn corner(&self, x: i64, z: i64, octave: u64) -> f64 {
        let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (z as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ (self.0 * 77 + octave).wrapping_mul(0x1656_67B1_9E37_79F9);
        h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((h ^ (h >> 31)) >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }

    fn noise(&self, x: f64, z: f64, octave: u64) -> f64 {
        let (ix, iz) = (x.floor(), z.floor());
        let ease = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
        let (tx, tz) = (ease(x - ix), ease(z - iz));
        let (ix, iz) = (ix as i64, iz as i64);
        let at = |a, b| self.corner(ix + a, iz + b, octave);
        let north = at(0, 0) * (1.0 - tx) + at(1, 0) * tx;
        let south = at(0, 1) * (1.0 - tx) + at(1, 1) * tx;
        north * (1.0 - tz) + south * tz
    }
}

impl Ground for Country {
    fn height(&self, x: f64, z: f64) -> f32 {
        let (mut hills, mut size, mut wave) = (0.0, 1.0, 260_000.0);
        for octave in 0..9 {
            hills += size * self.noise(x / wave, z / wave, octave);
            size *= 0.48;
            wave *= 0.5;
        }
        let bend = 90_000.0 * self.noise(z / 300_000.0, 0.5, 90);
        let range = (-((x + 260_000.0 + bend) / 110_000.0).powi(2)).exp();
        let slope = 420.0 - 0.00075 * x - 0.00055 * z;
        (slope + range * 1300.0 * (1.0 + 0.6 * hills) + hills * (130.0 + 500.0 * range)) as f32
    }
}

/// Rain and warmth by month at sea level in the south, with rain falling away eastward.
struct Weather {
    temperature: f64,
    swing: f64,
    rain: [f64; 12],
    /// Share of the rain left at the far east.
    east: f64,
}

impl Sky for Weather {
    fn conditions(&self, _: GameTime, _: f64, _: f64, _: f64) -> Conditions {
        Conditions::FAIR
    }

    fn normals(&self, x: f64, z: f64, elevation: f64) -> Normals {
        let share = 1.0 + (self.east - 1.0) * ((x / HALF + 0.6) / 1.2).clamp(0.0, 1.0);
        let lift = 1.0 + elevation / 1500.0;
        Normals {
            temperature: std::array::from_fn(|m| {
                let season = -((m as f64 - 0.5) / 12.0 * std::f64::consts::TAU).cos();
                self.temperature + self.swing * season - 0.0065 * elevation + z / HALF * 3.5
            }),
            precipitation: self.rain.map(|p| p * share * lift),
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let directory = args.first().cloned().unwrap_or_else(|| ".".into());
    let cell = args.get(1).and_then(|a| a.parse::<f64>().ok()).unwrap_or(1.0) * 1024.0;
    let ground = Country(args.get(2).and_then(|a| a.parse().ok()).unwrap_or(5));
    let skies = [
        ("wet", Weather { temperature: 10.0, swing: 9.0, rain: [60.0; 12], east: 0.8 }),
        ("continental", Weather { temperature: 10.0, swing: 14.0, rain: [25.0, 25.0, 35.0, 45.0, 65.0, 75.0, 65.0, 55.0, 45.0, 35.0, 30.0, 25.0], east: 0.35 }),
        ("dry_summer", Weather { temperature: 16.0, swing: 8.0, rain: [90.0, 80.0, 65.0, 40.0, 20.0, 6.0, 2.0, 4.0, 15.0, 45.0, 75.0, 90.0], east: 0.4 }),
        ("desert", Weather { temperature: 22.0, swing: 9.0, rain: [22.0, 20.0, 16.0, 8.0, 4.0, 1.0, 1.0, 2.0, 3.0, 8.0, 15.0, 20.0], east: 0.4 }),
    ];
    for (name, sky) in &skies {
        let start = Instant::now();
        let water = Hydrology::survey(&ground, sky, HALF, &if cell > 2048.0 { Rules { cell, ..Rules::preview() } } else { Rules { cell, ..Rules::default() } });
        let took = start.elapsed();
        let rivers = water.rivers();
        let count = |kind| water.lakes().iter().filter(|l| l.kind == kind).count();
        let points = rivers.iter().map(|r| r.points.len()).sum::<usize>();
        let length = rivers.iter().map(|r| r.length()).sum::<f64>() / 1000.0;
        println!("{name}: {:.2} s; {} rivers ({} seasonal), {length:.0} km, {points} points", took.as_secs_f64(), rivers.len(), rivers.iter().filter(|r| r.seasonal()).count());
        println!("  lakes: {} fresh, {} salt, {} seasonal, {} pans", count(LakeKind::Fresh), count(LakeKind::Salt), count(LakeKind::Seasonal), count(LakeKind::Pan));
        println!("  water covers {:.2}% of the map", water.lakes().iter().filter(|l| l.kind != LakeKind::Pan).map(|l| l.area).sum::<f64>() / (4.0 * HALF * HALF) * 100.0);
        let mouths = |test: fn(&Mouth) -> bool| rivers.iter().filter(|r| test(&r.mouth)).count();
        println!("  end: {} sea, {} edge, {} lake, {} lost", mouths(|m| *m == Mouth::Sea), mouths(|m| *m == Mouth::MapEdge), mouths(|m| matches!(m, Mouth::Lake(_))), mouths(|m| *m == Mouth::Lost));
        // How far the banks lie below the ground the line runs over.
        let mut cuts: Vec<f32> = rivers.iter().flat_map(|r| &r.points).map(|p| ground.height(p.at.x, p.at.y) - p.bank).collect();
        cuts.sort_by(f32::total_cmp);
        if !cuts.is_empty() {
            let at = |share: f64| cuts[((cuts.len() - 1) as f64 * share) as usize];
            println!("  bank below ground: 1% {:.0} m, half {:.0} m, 90% {:.0} m, 99% {:.0} m, most {:.0} m", at(0.01), at(0.5), at(0.9), at(0.99), at(1.0));
        }
        for river in rivers.iter().take(4) {
            if let Some(end) = river.points.last() {
                println!("  {:?}: {:.0} km, {} join, {:?}, {:.0} m wide, {:.1} m deep, by month {:?}", river.id, river.length() / 1000.0, river.joined_by.len(), river.mouth, end.width, end.depth, end.flow.0.map(|q| q.round()));
            }
        }
        let path = format!("{directory}/rivers_{name}_{}km.png", (cell / 1024.0).round());
        if let Err(error) = std::fs::write(&path, picture(&ground, &water)) {
            println!("  could not write {path}: {error}");
        } else {
            println!("  {path}");
        }
    }
}

const WIDE: usize = 1400;

fn picture(ground: &dyn Ground, water: &Hydrology) -> Vec<u8> {
    let step = 2.0 * HALF / WIDE as f64;
    let place = |i: usize| -HALF + (i as f64 + 0.5) * step;
    let mut pixels = vec![[0u8; 3]; WIDE * WIDE];
    for iz in 0..WIDE {
        for ix in 0..WIDE {
            let (x, z) = (place(ix), place(iz));
            let h = ground.height(x, z);
            let light = 1.0 + ((ground.height(x + step, z) - ground.height(x - step, z)) + (ground.height(x, z + step) - ground.height(x, z - step))) / 700.0;
            let runoff = water.runoff().at(DVec2::new(x, z)).copied().unwrap_or(0.0);
            let green = (runoff / 250.0).clamp(0.0, 1.0);
            let high = (h / 2200.0).clamp(0.0, 1.0);
            let base = if h < 0.0 { [70.0, 110.0, 160.0] } else { [205.0 - 75.0 * green + 30.0 * high, 190.0 - 15.0 * green - 10.0 * high, 140.0 - 40.0 * green + 70.0 * high] };
            let light = if h < 0.0 { 1.0 } else { light.clamp(0.55, 1.3) };
            pixels[iz * WIDE + ix] = base.map(|c: f32| (c * light).clamp(0.0, 255.0) as u8);
        }
    }
    let mut dot = |at: DVec2, radius: f64, colour: [u8; 3]| {
        let (cx, cz) = ((at.x + HALF) / step, (at.y + HALF) / step);
        let r = radius.max(0.5);
        for iz in (cz - r).max(0.0) as usize..=((cz + r) as usize).min(WIDE - 1) {
            for ix in (cx - r).max(0.0) as usize..=((cx + r) as usize).min(WIDE - 1) {
                if (ix as f64 + 0.5 - cx).powi(2) + (iz as f64 + 0.5 - cz).powi(2) <= r * r {
                    pixels[iz * WIDE + ix] = colour;
                }
            }
        }
    };
    let mut line = |a: DVec2, b: DVec2, radius: f64, colour: [u8; 3]| {
        let steps = (a.distance(b) / step * 2.0).ceil().max(1.0) as usize;
        (0..=steps).for_each(|k| dot(a.lerp(b, k as f64 / steps as f64), radius, colour));
    };
    for lake in water.lakes() {
        let colour = match lake.kind {
            LakeKind::Fresh => [30, 80, 200],
            LakeKind::Salt => [150, 60, 190],
            LakeKind::Seasonal => [230, 120, 160],
            LakeKind::Pan => [250, 250, 250],
        };
        // Filled by lines across it at each row of the picture.
        let (low, high) = lake.shore.iter().flatten().fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p.y), h.max(p.y)));
        let mut z = low;
        while z <= high {
            let mut cuts: Vec<f64> = Vec::new();
            for ring in &lake.shore {
                for k in 0..ring.len() {
                    let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                    if (a.y > z) != (b.y > z) {
                        cuts.push(a.x + (b.x - a.x) * (z - a.y) / (b.y - a.y));
                    }
                }
            }
            cuts.sort_by(f64::total_cmp);
            cuts.as_chunks().0.iter().for_each(|[a, b]| line(DVec2::new(*a, z), DVec2::new(*b, z), 0.5, colour));
            z += step * 0.7;
        }
    }
    for river in water.rivers().iter().rev() {
        for pair in river.points.windows(2) {
            let dry = pair[0].flow.least() <= 0.0;
            line(pair[0].at, pair[1].at, (pair[0].flow.mean() as f64).powf(0.3) * 0.4, if dry { [215, 90, 20] } else { [20, 60, 170] });
        }
    }
    png(&pixels)
}

/// A PNG file with its pixels stored as they are, not compressed.
fn png(pixels: &[[u8; 3]]) -> Vec<u8> {
    let crc = |bytes: &[u8]| {
        !bytes.iter().fold(!0u32, |crc, byte| (0..8).fold(crc ^ *byte as u32, |c, _| if c & 1 == 1 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 }))
    };
    let mut raw = Vec::new();
    for row in pixels.chunks(WIDE) {
        raw.push(0);
        row.iter().for_each(|p| raw.extend(p));
    }
    let mut data = vec![0x78, 0x01];
    let count = raw.chunks(65_535).count();
    for (i, block) in raw.chunks(65_535).enumerate() {
        data.push(u8::from(i + 1 == count));
        data.extend((block.len() as u16).to_le_bytes());
        data.extend((!(block.len() as u16)).to_le_bytes());
        data.extend(block);
    }
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), v| ((a + *v as u32) % 65_521, (b + (a + *v as u32) % 65_521) % 65_521));
    data.extend((b << 16 | a).to_be_bytes());
    let mut header = Vec::new();
    header.extend((WIDE as u32).to_be_bytes());
    header.extend((WIDE as u32).to_be_bytes());
    header.extend([8, 2, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, body) in [(b"IHDR", header), (b"IDAT", data), (b"IEND", Vec::new())] {
        out.extend((body.len() as u32).to_be_bytes());
        let mut chunk = kind.to_vec();
        chunk.extend(body);
        out.extend(&chunk);
        out.extend(crc(&chunk).to_be_bytes());
    }
    out
}
