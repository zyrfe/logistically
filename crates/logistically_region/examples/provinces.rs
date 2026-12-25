//! Founds the provinces of a made-up country and divides its land, and draws two pictures.
//!
//! `cargo run -p logistically_region --example provinces --release -- DIRECTORY [SEED] [CELL_M]`
use std::time::Instant;

use glam::DVec2;
use logistically_core::Ground;
use logistically_region::holdings::{self, Holder, Holdings, When};
use logistically_region::provinces::{BorderKind, LandSystem, Rules, Standing};
use logistically_region::{Survey, Tenure};

#[path = "../tests/provinces_country/mod.rs"]
mod country;

const HALF: f64 = 524_288.0;

/// A square picture of a square of the map.
struct Picture {
    wide: usize,
    low: DVec2,
    metres: f64,
    pixels: Vec<[u8; 3]>,
}

impl Picture {
    fn new(wide: usize, low: DVec2, size: f64, colour: impl Fn(DVec2) -> [u8; 3]) -> Picture {
        let metres = size / wide as f64;
        let pixels = (0..wide * wide).map(|i| colour(low + DVec2::new((i % wide) as f64 + 0.5, (i / wide) as f64 + 0.5) * metres)).collect();
        Picture { wide, low, metres, pixels }
    }

    fn dot(&mut self, at: DVec2, radius: f64, colour: [u8; 3]) {
        let p = (at - self.low) / self.metres;
        let r = radius.max(0.5);
        let end = self.wide as f64 - 1.0;
        if p.x + r < 0.0 || p.y + r < 0.0 || p.x - r > end || p.y - r > end {
            return;
        }
        for y in (p.y - r).max(0.0) as usize..=(p.y + r).min(end) as usize {
            for x in (p.x - r).max(0.0) as usize..=(p.x + r).min(end) as usize {
                if DVec2::new(x as f64 + 0.5, y as f64 + 0.5).distance(p) <= r {
                    self.pixels[y * self.wide + x] = colour;
                }
            }
        }
    }

    fn line(&mut self, points: &[DVec2], radius: f64, colour: [u8; 3]) {
        let (low, high) = (self.low - 50.0 * self.metres, self.low + (self.wide as f64 + 50.0) * self.metres);
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if a.max(b).cmplt(low).any() || a.min(b).cmpgt(high).any() {
                continue;
            }
            let steps = (a.distance(b) / self.metres * 2.0).ceil().max(1.0);
            (0..=steps as usize).for_each(|k| self.dot(a.lerp(b, k as f64 / steps), radius, colour));
        }
    }

    fn fill(&mut self, ring: &[DVec2], colour: [u8; 3]) {
        let ring: Vec<DVec2> = ring.iter().map(|p| (*p - self.low) / self.metres).collect();
        let (low, high) = ring.iter().fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p.y), h.max(p.y)));
        for y in low.max(0.0) as usize..=(high.max(0.0) as usize).min(self.wide - 1) {
            let v = y as f64 + 0.5;
            let mut cuts: Vec<f64> = (0..ring.len())
                .map(|k| (ring[k], ring[(k + 1) % ring.len()]))
                .filter(|(a, b)| (a.y > v) != (b.y > v))
                .map(|(a, b)| a.x + (b.x - a.x) * (v - a.y) / (b.y - a.y))
                .collect();
            cuts.sort_by(f64::total_cmp);
            for pair in cuts.chunks_exact(2) {
                for x in (pair[0] - 0.5).ceil().max(0.0) as usize..((pair[1] - 0.5).ceil().max(0.0) as usize).min(self.wide) {
                    self.pixels[y * self.wide + x] = colour;
                }
            }
        }
    }

    /// A PNG file with its pixels stored as they are, not compressed.
    fn save(&self, path: &str) {
        let crc = |bytes: &[u8]| !bytes.iter().fold(!0u32, |crc, byte| (0..8).fold(crc ^ *byte as u32, |c, _| if c & 1 == 1 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 }));
        let mut raw = Vec::new();
        for row in self.pixels.chunks(self.wide) {
            raw.push(0);
            raw.extend(row.iter().flatten());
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
        header.extend((self.wide as u32).to_be_bytes());
        header.extend((self.wide as u32).to_be_bytes());
        header.extend([8, 2, 0, 0, 0]);
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        for (kind, body) in [(b"IHDR", header), (b"IDAT", data), (b"IEND", Vec::new())] {
            out.extend((body.len() as u32).to_be_bytes());
            let mut chunk = kind.to_vec();
            chunk.extend(body);
            out.extend(&chunk);
            out.extend(crc(&chunk).to_be_bytes());
        }
        match std::fs::write(path, out) {
            Ok(()) => println!("{path}"),
            Err(error) => println!("could not write {path}: {error}"),
        }
    }
}

const TINTS: [[f64; 3]; 8] = [
    [226.0, 205.0, 160.0],
    [200.0, 214.0, 170.0],
    [222.0, 190.0, 180.0],
    [190.0, 205.0, 214.0],
    [214.0, 200.0, 216.0],
    [232.0, 222.0, 176.0],
    [186.0, 214.0, 200.0],
    [216.0, 208.0, 196.0],
];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let directory = args.first().cloned().unwrap_or_else(|| ".".into());
    let seed = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(1);
    let cell = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(1024.0);
    let timed = |what: &str, since: Instant| println!("{what}: {:.2} s", since.elapsed().as_secs_f64());

    let begun = Instant::now();
    let country = country::Country::survey(seed, HALF, cell);
    timed("hydrology, viability and towns", begun);
    println!("{} towns, {:.0} people in them", country.towns.len(), country.towns.iter().map(|t| t.people).sum::<f64>());
    let begun = Instant::now();
    let provinces = country.provinces(&Rules::default());
    timed("provinces", begun);
    for p in provinces.all() {
        println!(
            "{:2} {:10} {:11?} {:?} {:4.0} thousand km2, {:6.0} people in {:3} towns, {:?}, next to {:?}",
            p.id.0, p.name, p.standing, p.organised, p.land * 1e-9, p.people, p.settlements.len(), p.system, p.neighbours.iter().map(|n| n.0).collect::<Vec<_>>()
        );
        println!("     {:?}", p.policies);
    }
    let length = |kind: fn(BorderKind) -> bool| provinces.borders().iter().filter(|b| kind(b.kind)).flat_map(|b| b.line.windows(2)).map(|p| p[0].distance(p[1])).sum::<f64>() / 1e3;
    println!(
        "borders on land: {:.0} km along rivers, {:.0} km along divides, {:.0} km ruled",
        length(|k| matches!(k, BorderKind::River(_))),
        length(|k| k == BorderKind::Watershed),
        length(|k| k == BorderKind::Ruled)
    );

    let begun = Instant::now();
    let mut land = Holdings::found(seed, &country.land, &country.water, &country.courses, &country.viability, &country.towns, provinces, &holdings::Rules::default());
    timed("the coarse field to 1870", begun);
    whole_map(&country, &land, &format!("{directory}/map_{seed}_1870.png"));
    let share = |land: &Holdings| {
        let [dry, surveyed, taken] = land.totals();
        println!("{}: {:.1}% of the land surveyed, {:.1}% taken", land.year(), 100.0 * surveyed / dry, 100.0 * taken / dry);
    };
    share(&land);

    // Where a good river runs through a province of long lots and sections, well settled.
    let mut best = (0.0, DVec2::ZERO);
    for river in &country.courses.rivers {
        for (at, flow) in river.points.iter().zip(&river.flow) {
            let mixed = land.provinces().at(*at).is_some_and(|p| p.system == LandSystem::LongLotsThenSections);
            let clear = at.abs().max_element() < HALF - 40_000.0;
            let round = (0..8).map(|k| *at + DVec2::from_angle(k as f64 * 0.785) * 16_000.0).all(|p| land.provinces().at(p).is_some_and(|p| p.system == LandSystem::LongLotsThenSections) && country::dry(&country, p));
            if mixed && clear && round {
                let taken = f64::from(land.taken(*at));
                let score = f64::from(flow.min(300.0)).sqrt() * (1.0 - (taken - 0.65).abs());
                if score > best.0 {
                    best = (score, *at);
                }
            }
        }
    }
    close_up(&country, &land, best.1, 40_000.0, &format!("{directory}/lots_{seed}_1870.png"));
    close_up(&country, &land, best.1, 12_000.0, &format!("{directory}/near_{seed}_1870.png"));
    let begun = Instant::now();
    land.advance(1900);
    timed("thirty years", begun);
    share(&land);
    whole_map(&country, &land, &format!("{directory}/map_{seed}_1900.png"));
    close_up(&country, &land, best.1, 40_000.0, &format!("{directory}/lots_{seed}_1900.png"));
    along_a_line(&land, best.1);
}

/// Who a railway would have to deal with, and the longest history among them.
fn along_a_line(land: &Holdings, at: DVec2) {
    use logistically_region::owners;
    let rules = owners::Rules::default();
    let on = When { year: 1899, day: 300 };
    let about = |t: &owners::Owner| match t {
        owners::Owner::Person(p) => format!("{}, {}", p.name, p.age(on)),
        owners::Owner::Estate { of, .. } => format!("the estate of {}", of.name),
        other => format!("{other:?}"),
    };
    for reach in [5_000.0, 20_000.0, 100_000.0] {
        let line = [at - DVec2::new(reach, 0.4 * reach), at, at + DVec2::new(reach, 0.1 * reach)];
        let begun = Instant::now();
        let claims = land.claims(&line, 30.0, on, &rules);
        let first = begun.elapsed().as_secs_f64() * 1e3;
        let cheapest: f64 = claims.claims.iter().filter_map(|c| c.offers.iter().map(|o| o.figure.as_dollars()).reduce(f64::min)).sum();
        println!(
            "a line of {:.0} km: {} owners in {first:.1} ms, {:.1} km unsurveyed; {} will not deal, the rest ask at least ${cheapest:.0}",
            claims.length() / 1e3, claims.claims.len(), claims.unsurveyed / 1e3, claims.claims.iter().filter(|c| c.offers.is_empty()).count()
        );
        if reach == 5_000.0 {
            for c in claims.claims.iter().take(14) {
                let offers: Vec<String> = c.offers.iter().map(|o| format!("{:?} {:.0} (x{:.1}, {:.0} days)", o.right, o.figure.as_dollars(), o.multiple, o.days)).collect();
                println!("  {:4.1} km {:36} {:?} {:4.1} of {:5.1} ha, worth {:.0}: {}", c.first / 1e3, about(&c.owner), c.disposition, c.area * 1e-4, c.holding.area() * 1e-4, c.worth.as_dollars(), offers.join(", "));
            }
            let titles = land.owned_within(at - 5_000.0, at + 5_000.0, on, &rules);
            if let Some((_, title)) = titles.iter().max_by_key(|t| t.1.steps.len()) {
                title.steps.iter().for_each(|s| println!("    {} {:?} {}", s.on.year, s.how, about(&s.to)));
            }
        }
    }
}

/// The lots of a square of country, as they would look from the air.
fn close_up(country: &country::Country, land: &Holdings, middle: DVec2, size: f64, path: &str) {
    let low = middle - size / 2.0;
    let begun = Instant::now();
    let held = land.within(low, low + size);
    let took = begun.elapsed();
    let count = |test: &dyn Fn(&&holdings::Holding) -> bool| held.iter().filter(test).count();
    println!(
        "{} lots in a square of {:.0} km round {:.0}, {:.0} km in {:.0} ms: {} long lots by the water, {} public, {} settled",
        held.len(), size / 1e3, middle.x / 1e3, middle.y / 1e3, took.as_secs_f64() * 1e3,
        count(&|h| matches!(h.kind, holdings::LotKind::LongLot { row: 1.., .. })), count(&|h| h.public()), count(&|h| h.holder == Holder::Settler)
    );
    let mut picture = Picture::new(1600, low, size, |_| [150, 148, 138]);
    for lot in &held {
        let n = lot.id.0.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40;
        let vary = (n % 41) as f64 - 20.0;
        let colour = match lot.holder {
            Holder::Crown => [98.0 + 0.2 * vary, 122.0 + 0.2 * vary, 84.0],
            Holder::Settler if n % 5 == 0 => [196.0 + vary, 178.0 + vary, 120.0 + vary],
            Holder::Settler => [152.0 + vary, 176.0 + vary * 0.8, 104.0 + vary],
            Holder::LandCompany(_) => [176.0, 160.0, 176.0],
            Holder::Reserve(_) => [120.0, 100.0, 90.0],
            Holder::Party(_) => [200.0, 120.0, 90.0],
        };
        picture.fill(&lot.outline, colour.map(|c: f64| c as u8));
    }
    for lot in &held {
        let mut ring = lot.outline.clone();
        ring.push(ring[0]);
        picture.line(&ring, 0.5, [72, 78, 56]);
    }
    for river in &country.courses.rivers {
        for (pair, width) in river.points.windows(2).zip(&river.width) {
            picture.line(pair, (f64::from(*width) / picture.metres / 2.0).max(0.7), [58, 92, 132]);
        }
    }
    picture.save(path);
}

fn whole_map(country: &country::Country, land: &Holdings, path: &str) {
    let provinces = land.provinces();
    let ground = &country.land;
    let base = |at: DVec2, step: f64| {
        let h = ground.height(at.x, at.y);
        if h < 0.0 {
            return [120, 155, 190];
        }
        let light = 1.0 + ((h - ground.height(at.x - step, at.y - step)) as f64 / 260.0).clamp(-0.3, 0.2);
        let tint = provinces.at(at).map_or([212.0; 3], |p| TINTS[p.id.0 as usize % 8]);
        let taken = f64::from(land.taken(at));
        let surveyed = if land.survey(at) == Survey::Open { 1.0 } else { 0.95 };
        let mixed = [0, 1, 2].map(|k| tint[k] * surveyed * (1.0 - taken) + [70.0, 120.0, 40.0][k] * taken);
        mixed.map(|c| (c * light).clamp(0.0, 255.0) as u8)
    };
    let mut picture = Picture::new(1400, DVec2::splat(-HALF), 2.0 * HALF, |at| base(at, 1500.0));
    for river in country.courses.rivers.iter().rev() {
        let wide = f64::from(river.flow.iter().copied().fold(0.0, f32::max)).powf(0.3) * 0.3;
        picture.line(&river.points, wide, [70, 110, 175]);
    }
    for border in provinces.borders() {
        let colour = match border.kind {
            BorderKind::River(_) => [150, 20, 90],
            BorderKind::Watershed => [120, 60, 20],
            BorderKind::Ruled => [20, 20, 20],
        };
        picture.line(&border.line, 1.6, colour);
    }
    for town in &country.towns {
        picture.dot(town.at, (town.people / 1000.0).sqrt().clamp(0.8, 4.0), [90, 50, 40]);
    }
    for p in provinces.all().iter().filter(|p| p.standing != Standing::Unorganised) {
        if let Some(at) = p.capital_at {
            picture.dot(at, 7.0, [255, 255, 255]);
            picture.dot(at, 5.0, [200, 0, 0]);
        }
    }
    for block in land.blocks() {
        let mut ring = block.outline.clone();
        ring.push(ring[0]);
        picture.line(&ring, 0.8, if block.reserve { [160, 60, 20] } else { [90, 40, 130] });
    }
    picture.save(path);
}
