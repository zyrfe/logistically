//! Draws a few districts from above, before and after their rivers and lakes are cut into
//! the ground: on the left the uncut ground with the surveyed lines over it, on the right
//! the ground a game is played on with the water that stands in it.
//! `cargo run --release -p logistically_sim --example carved -- FOLDER`
use glam::DVec2;
use logistically_land::watercourses::{RiverMouth, River, SurveyedRiver, WaterKind, Watercourses};
use logistically_land::{Terrain, WORLD_HALF};
use logistically_region::hydrology::{Hydrology, Rules};
use logistically_sim::country::surveyed_water;
use std::{io::Write, path::Path, sync::Arc};

const SIDE: usize = 560;

/// A picture file without compression.
fn png(path: &Path, width: usize, rgb: &[u8]) {
    let mut table = [0u32; 256];
    for (n, entry) in table.iter_mut().enumerate() {
        *entry = (0..8).fold(n as u32, |c, _| if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 });
    }
    let mut raw = Vec::new();
    for row in rgb.chunks(width * 3) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut packed = vec![0x78, 0x01];
    let blocks = raw.chunks(65_535).count();
    for (n, block) in raw.chunks(65_535).enumerate() {
        packed.push(u8::from(n + 1 == blocks));
        packed.extend_from_slice(&(block.len() as u16).to_le_bytes());
        packed.extend_from_slice(&(!(block.len() as u16)).to_le_bytes());
        packed.extend_from_slice(block);
    }
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), byte| {
        let a = (a + u32::from(*byte)) % 65_521;
        (a, (b + a) % 65_521)
    });
    packed.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut head = Vec::new();
    head.extend_from_slice(&(width as u32).to_be_bytes());
    head.extend_from_slice(&((rgb.len() / width / 3) as u32).to_be_bytes());
    head.extend_from_slice(&[8, 2, 0, 0, 0]);
    for (name, body) in [(b"IHDR", &head), (b"IDAT", &packed), (b"IEND", &Vec::new())] {
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        let crc = name.iter().chain(body).fold(!0u32, |c, byte| table[((c ^ u32::from(*byte)) & 255) as usize] ^ (c >> 8));
        out.extend_from_slice(name);
        out.extend_from_slice(body);
        out.extend_from_slice(&(!crc).to_be_bytes());
    }
    std::fs::File::create(path).and_then(|mut f| f.write_all(&out)).expect("the picture can be written");
}

fn draw(land: &Terrain, over: &[SurveyedRiver], middle: DVec2, step: f64) -> Vec<[u8; 3]> {
    let at = |i: i32, j: i32| middle + DVec2::new(f64::from(i - SIDE as i32 / 2), f64::from(j - SIDE as i32 / 2)) * step;
    let wide = SIDE as i32 + 1;
    let heights: Vec<f32> = (0..wide * wide).map(|k| { let p = at(k % wide, k / wide); land.height_at(p.x, p.y) }).collect();
    let (low, high) = heights.iter().fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
    let mut out = Vec::new();
    for j in 0..SIDE as i32 {
        for i in 0..SIDE as i32 {
            let h = |i: i32, j: i32| heights[(j * wide + i) as usize];
            let (sx, sz) = ((h(i + 1, j) - h(i, j)) / step as f32, (h(i, j + 1) - h(i, j)) / step as f32);
            let light = ((1.0 + 2.2 * (sx + sz)) / (1.0 + 4.0 * (sx * sx + sz * sz)).sqrt()).clamp(0.15, 1.5) / 1.5;
            let t = ((h(i, j) - low) / (high - low).max(60.0)).clamp(0.0, 1.0);
            let ground = [110.0 + 130.0 * t, 150.0 + 60.0 * t, 90.0 + 100.0 * t].map(|c| c * (0.35 + 0.95 * light));
            let p = at(i, j);
            let colour = match land.water_at(p.x, p.y) {
                Some(water) => {
                    let deep = (water.depth / 6.0).clamp(0.0, 1.0);
                    let shade = 1.0 - 0.5 * deep;
                    match water.kind {
                        // A river that has come down to the sea is drawn as the sea is.
                        _ if water.surface <= 0.0 => [70.0 * shade, 120.0 * shade, 175.0 * shade],
                        WaterKind::Sea => [70.0 * shade, 120.0 * shade, 175.0 * shade],
                        _ => [60.0 * shade, 140.0 * shade, 225.0 * shade],
                    }
                }
                None => ground,
            };
            out.push(colour.map(|c| c.clamp(0.0, 255.0) as u8));
        }
    }
    for pair in over.iter().flat_map(|r| r.points.windows(2)) {
        let long = pair[0].at.distance(pair[1].at);
        for k in 0..(long / step) as i32 {
            let p = (pair[0].at.lerp(pair[1].at, f64::from(k) * step / long) - middle) / step + SIDE as f64 / 2.0;
            let reach = (f64::from(pair[0].width) * 0.5 / step).max(0.5);
            for (x, z) in [(p.x, p.y), (p.x + reach, p.y), (p.x - reach, p.y), (p.x, p.y + reach), (p.x, p.y - reach)] {
                if (0.0..SIDE as f64).contains(&x) && (0.0..SIDE as f64).contains(&z) {
                    out[z as usize * SIDE + x as usize] = [200, 30, 40];
                }
            }
        }
    }
    out
}

fn main() {
    let folder = std::env::args().nth(1).expect("a folder to write to");
    let tell = |name: &str, river: &River, k: usize| {
        let p = river.points[k];
        println!("  {name}: at {:.0}, river {:.0} m wide, water at {:.1} m, ground was {:.1}, plain to {:.0} m", p.at, p.width, p.surface, p.ground, p.plain);
    };
    for seed in [1870, 7] {
        let sim = logistically_sim::Simulation::new(seed, 1870);
        let open = Terrain::open(seed);
        let survey = Hydrology::survey(&open, sim.climate(), WORLD_HALF, &Rules::default());
        let (rivers, lakes) = surveyed_water(&survey);
        let waters = Arc::new(Watercourses::fit(seed, WORLD_HALF, &rivers, &lakes));
        let land = Terrain::carved(waters.clone());
        println!("seed {seed}");
        let middle = |r: &River| r.points.len() / 2;
        let all = waters.rivers();
        let mut views: Vec<(&str, DVec2, f64)> = Vec::new();
        if let Some((r, k)) = all.iter().find_map(|r| r.points.iter().position(|p| p.width > 250.0 && p.plain > 600.0 && p.bank > 20.0).map(|k| (r, k + 10))) {
            tell("plain", r, k);
            views.push(("plain", r.points[k].at, 8.0));
        }
        if let Some(r) = all.iter().find(|r| matches!(r.mouth, RiverMouth::River(p) if all[p].points.last().unwrap().width > 200.0) && r.points.last().unwrap().width > 70.0) {
            tell("confluence", r, r.points.len() - 1);
            views.push(("confluence", r.points.last().unwrap().at, 6.0));
        }
        let steep = |r: &River| { let (a, b) = (r.points[0], r.points[middle(r)]); f64::from(a.bank - b.bank) / b.along };
        if let Some(r) = all.iter().filter(|r| r.points.len() > 60).max_by(|a, b| steep(a).total_cmp(&steep(b))) {
            tell("mountain", r, middle(r));
            views.push(("mountain", r.points[middle(r)].at, 6.0));
        }
        for (name, r) in ["lake", "lake2", "lake3"].into_iter().zip(all.iter().filter(|r| r.from.is_some())) {
            tell(name, r, 0);
            let lake = r.from.unwrap();
            println!("    lake level {:.1}, surveyed {:.1}", waters.lakes()[lake].level, lakes[lake].level);
            views.push((name, r.points[0].at, 14.0));
        }
        if let Some(r) = all.iter().filter(|r| r.mouth == RiverMouth::Sea).nth(1) {
            tell("mouth", r, r.points.len() - 1);
            views.push(("mouth", r.points.last().unwrap().at, 8.0));
        }
        let small = all.iter().find(|r| r.points[middle(r)].at.length() < 30_000.0 && r.points[middle(r)].width < 40.0);
        if let Some(r) = small {
            tell("middle", r, middle(r));
            views.push(("middle", r.points[middle(r)].at, 3.0));
        }
        // The districts first drawn, while the valleys still ran along the relief's grid.
        views.extend(match seed {
            7 => vec![
                ("was-mountain", DVec2::new(32_735.0, 345_845.0), 6.0),
                ("was-lake", DVec2::new(20_921.0, 368_355.0), 14.0),
                ("was-mouth", DVec2::new(311_840.0, -269_920.0), 8.0),
                ("was-confluence", DVec2::new(-23_222.0, -23_384.0), 6.0),
            ],
            _ => vec![("was-mountain", DVec2::new(328_677.0, 94_017.0), 6.0), ("was-mouth", DVec2::new(-437_152.0, -270_304.0), 8.0)],
        });
        for (name, at, step) in views {
            let (before, after) = (draw(&open, &rivers, at, step), draw(&land, &[], at, step));
            let mut rgb = Vec::new();
            for row in 0..SIDE {
                rgb.extend(before[row * SIDE..][..SIDE].iter().flatten());
                rgb.extend([255u8; 30]);
                rgb.extend(after[row * SIDE..][..SIDE].iter().flatten());
            }
            png(&Path::new(&folder).join(format!("{name}-{seed}.png")), 2 * SIDE + 10, &rgb);
        }
    }
}
