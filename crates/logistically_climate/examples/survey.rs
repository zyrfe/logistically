//! Draws the normals of the whole country at sea level, for three seeds, and counts how
//! much of it has each kind of climate:
//! `cargo run --release -p logistically_climate --example survey -- DIRECTORY`.
//!
//! Each picture has a row for each seed: yearly rain and snow, the mean of January, the
//! mean of July, the share of the rain that falls from April to September, and the kinds.
//! North is up. White lines are at 250, 500 and 1,400 mm.
use logistically_climate::{Climate, Kind, describe};
use logistically_core::{Calendar, Normals, Sky};
use std::time::Instant;

/// The country's edge, metres.
const SIDE: f64 = 1_048_000.0;
/// Pixels along the edge of one map, and between maps.
const PIXELS: usize = 262;
const GAP: usize = 8;
const SEEDS: [u64; 3] = [1, 7, 1870];

type Colour = [u8; 3];
/// Colours at rising values, blended between.
type Scale<'a> = &'a [(f64, Colour)];

const WATER: Scale = &[
    (60.0, [150, 70, 30]),
    (250.0, [225, 170, 95]),
    (500.0, [240, 230, 150]),
    (800.0, [130, 190, 100]),
    (1400.0, [40, 120, 130]),
    (2400.0, [25, 40, 120]),
];
const WARMTH: Scale = &[
    (-12.0, [90, 60, 150]),
    (-5.0, [70, 120, 210]),
    (0.0, [190, 225, 240]),
    (15.0, [120, 180, 90]),
    (22.0, [245, 220, 100]),
    (30.0, [200, 50, 30]),
];
const SUMMER: Scale =
    &[(0.1, [30, 60, 160]), (0.5, [240, 240, 235]), (0.9, [190, 90, 20])];

fn colour(scale: Scale, value: f64) -> Colour {
    let next = scale.iter().position(|(at, _)| *at >= value).unwrap_or(scale.len() - 1).max(1);
    let ((a, from), (b, to)) = (scale[next - 1], scale[next]);
    let part = ((value - a) / (b - a)).clamp(0.0, 1.0);
    std::array::from_fn(|n| {
        (f64::from(from[n]) + (f64::from(to[n]) - f64::from(from[n])) * part) as u8
    })
}

fn colour_of(kind: Kind) -> Colour {
    match kind {
        Kind::Desert => [225, 150, 80],
        Kind::DrySteppe => [235, 215, 130],
        Kind::DrySummers => [170, 160, 50],
        Kind::Temperate => [120, 180, 90],
        Kind::Wet => [30, 110, 90],
        Kind::ColdWinters => [130, 170, 220],
        Kind::Alpine => [200, 200, 210],
    }
}

fn main() {
    let folder = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let calendar = Calendar::new(1870);
    let panels = 5;
    let (width, height) =
        (panels * (PIXELS + GAP) - GAP, SEEDS.len() * (PIXELS + GAP) - GAP);
    let mut image = vec![[255u8; 3]; width * height];
    println!("Share of the country at sea level, %");
    print!("{:>6}", "seed");
    Kind::ALL.iter().for_each(|kind| print!("{:>24}", kind.name()));
    println!("{:>12}{:>12}", "driest, mm", "wettest, mm");
    for (row, seed) in SEEDS.into_iter().enumerate() {
        let climate = Climate::new(seed, calendar, 43.0);
        let step = SIDE / PIXELS as f64;
        let place = |n: usize| (n as f64 + 0.5) * step - SIDE / 2.0;
        let map: Vec<Normals> = (0..PIXELS * PIXELS)
            .map(|n| climate.normals(place(n % PIXELS), place(n / PIXELS), 0.0))
            .collect();
        let water = |n: usize| map[n].yearly_precipitation();
        for n in 0..map.len() {
            let summer = map[n].precipitation[3..9].iter().sum::<f64>() / water(n);
            let edge = [250.0, 500.0, 1400.0].iter().any(|line| {
                let beside = [n + 1, n + PIXELS];
                beside.iter().any(|m| *m < map.len() && (water(n) < *line) != (water(*m) < *line))
            });
            let colours = [
                if edge { [255; 3] } else { colour(WATER, water(n)) },
                colour(WARMTH, map[n].temperature[0]),
                colour(WARMTH, map[n].temperature[6]),
                colour(SUMMER, summer),
                colour_of(Kind::of(&map[n])),
            ];
            for (panel, colour) in colours.into_iter().enumerate() {
                let x = panel * (PIXELS + GAP) + n % PIXELS;
                image[(row * (PIXELS + GAP) + n / PIXELS) * width + x] = colour;
            }
        }
        print!("{seed:>6}");
        for kind in Kind::ALL {
            let count = map.iter().filter(|normals| Kind::of(normals) == kind).count();
            print!("{:>24.1}", 100.0 * count as f64 / map.len() as f64);
        }
        let ends = (0..map.len()).map(water).fold((f64::MAX, 0.0f64), |(a, b), w| (a.min(w), b.max(w)));
        println!("{:>12.0}{:>12.0}", ends.0, ends.1);
        // By water alone: much of the wet country may be in the cold north.
        let drier = |line: f64| {
            100.0 * (0..map.len()).filter(|n| water(*n) < line).count() as f64 / map.len() as f64
        };
        println!(
            "       under 250 mm {:.1}, 250 to 500 {:.1}, 500 to 1,400 {:.1}, over 1,400 {:.1}",
            drier(250.0), drier(500.0) - drier(250.0), drier(1400.0) - drier(500.0), 100.0 - drier(1400.0)
        );
    }
    let path = format!("{folder}/climate_survey.png");
    std::fs::write(&path, png(width, height, &image)).expect("the folder can be written to");
    println!("Wrote {path}");

    let climate = Climate::new(1870, calendar, 43.0);
    println!("\nSome places under seed 1870");
    for (x, z, height) in [
        (0.0, 0.0, 200.0),
        (-400.0, -400.0, 200.0),
        (400.0, -400.0, 200.0),
        (-400.0, 400.0, 200.0),
        (400.0, 400.0, 200.0),
        (0.0, 0.0, 2500.0),
    ] {
        let normals = climate.normals(x * 1000.0, z * 1000.0, height);
        println!("  {x:>5} {z:>5} km, {height:>4} m: {}. {}", Kind::of(&normals).name(), describe(&normals));
    }

    let begun = Instant::now();
    let mut sum = 0.0;
    for n in 0..1_000_000 {
        let (x, z) = (f64::from(n % 1000) * 1048.0 - 524e3, f64::from(n / 1000) * 1048.0 - 524e3);
        sum += climate.normals(x, z, 200.0).precipitation[0];
    }
    println!("\nA million normals: {:.2} s ({sum:.0})", begun.elapsed().as_secs_f64());
}

/// A PNG with its pixels stored as they are, which any reader takes.
fn png(width: usize, height: usize, pixels: &[Colour]) -> Vec<u8> {
    let mut raw = Vec::new();
    for row in pixels.chunks(width) {
        raw.push(0);
        raw.extend(row.iter().flatten());
    }
    let mut packed = vec![0x78, 0x01];
    let blocks = raw.chunks(0xFFFF).count();
    for (n, block) in raw.chunks(0xFFFF).enumerate() {
        packed.push(u8::from(n + 1 == blocks));
        packed.extend((block.len() as u16).to_le_bytes());
        packed.extend((!(block.len() as u16)).to_le_bytes());
        packed.extend(block);
    }
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), byte| {
        let a = (a + u32::from(*byte)) % 65_521;
        (a, (b + a) % 65_521)
    });
    packed.extend((b << 16 | a).to_be_bytes());

    let mut file = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut chunk = |name: &[u8; 4], data: &[u8]| {
        file.extend((data.len() as u32).to_be_bytes());
        let body = [name.as_slice(), data].concat();
        let sum = body.iter().fold(u32::MAX, |sum, byte| {
            (0..8).fold(sum ^ u32::from(*byte), |s, _| if s & 1 == 1 { s >> 1 ^ 0xEDB8_8320 } else { s >> 1 })
        });
        file.extend(&body);
        file.extend((!sum).to_be_bytes());
    };
    let mut header = [(width as u32).to_be_bytes(), (height as u32).to_be_bytes()].concat();
    // Eight bits each of red, green and blue.
    header.extend([8, 2, 0, 0, 0]);
    chunk(b"IHDR", &header);
    chunk(b"IDAT", &packed);
    chunk(b"IEND", &[]);
    file
}
