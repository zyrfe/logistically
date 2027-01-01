//! A country seen before it is played: a picture of the map a seed makes, a name for it
//! and a few words about it, for choosing between seeds.
//!
//! The picture is drawn in layers, one over another ([`LAYERS`]), each from what
//! [`Survey`] knows of the land. The rivers, the towns and the place the company begins take
//! far longer to find, and are painted over it when they are (`map/portrait.rs`).
use crate::{palette, tool::thousands};
use bevy::math::Vec3;
use logistically_core::Rng;
use logistically_land::{WORLD_HALF, noise::Generator};

/// Points across the picture, and heights looked at across each of them.
pub const SIDE: usize = 512;
const FINER: usize = 2;
/// Ground at least this high, in metres, is called mountain; and at least this, upland.
const MOUNTAIN: f32 = 400.0;
const UPLAND: f32 = 150.0;
/// How far the relief is stood up for its shading. A map this wide has hardly any slope
/// between one point and the next.
const STOOD_UP: f32 = 7.0;

/// What is known of a country before it is played.
pub struct Survey {
    /// Heights in metres, [`SIDE`] by [`SIDE`], from the north-west corner eastward.
    heights: Vec<f32>,
}

/// The picture being drawn: linear colours, brought to bytes at the end.
struct Canvas(Vec<Vec3>);

type Layer = fn(&Survey, &mut Canvas);
/// What the picture is made of, lowest first.
const LAYERS: [Layer; 2] = [relief, coast];

/// A country ready to be shown.
#[derive(Clone, Debug)]
pub struct Country {
    pub seed: u32,
    /// What there is to say of it, a line at a time.
    pub facts: Vec<String>,
    /// [`SIDE`] by [`SIDE`] points of red, green, blue and alpha, as sRGB.
    pub pixels: std::sync::Arc<Vec<u8>>,
    /// The height of each of those points, in metres.
    pub heights: std::sync::Arc<Vec<f32>>,
}

/// Works out a country from its seed. It takes a while: not for the thread that draws.
pub fn look_at(seed: u32) -> Country {
    let began = std::time::Instant::now();
    let survey = Survey { heights: heights(&Generator { seed }) };
    let mut canvas = Canvas(vec![Vec3::ZERO; SIDE * SIDE]);
    for layer in LAYERS {
        layer(&survey, &mut canvas);
    }
    let country = Country { seed, facts: facts(&survey), pixels: canvas.bytes().into(), heights: survey.heights.into() };
    bevy::log::info!("The map of seed {seed} was drawn in {:.0} ms", began.elapsed().as_secs_f64() * 1000.0);
    country
}

/// Metres across one point of the picture.
fn grain() -> f64 {
    2.0 * WORLD_HALF / SIDE as f64
}

/// Heights all over the open land a game is played on, each the mean of several, on every thread there is.
fn heights(land: &Generator) -> Vec<f32> {
    let mut heights = vec![0.0; SIDE * SIDE];
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let rows = SIDE.div_ceil(threads);
    let step = grain() / FINER as f64;
    std::thread::scope(|scope| {
        for (part, band) in heights.chunks_mut(rows * SIDE).enumerate() {
            scope.spawn(move || {
                for (i, height) in band.iter_mut().enumerate() {
                    let (col, row) = (i % SIDE, part * rows + i / SIDE);
                    let at = |n: usize, k: usize| -WORLD_HALF + ((n * FINER + k) as f64 + 0.5) * step;
                    let sum: f32 =
                        (0..FINER * FINER).map(|k| land.open_height(at(col, k % FINER), at(row, k / FINER))).sum();
                    *height = sum / (FINER * FINER) as f32;
                }
            });
        }
    });
    heights
}

fn colour(srgb: [f32; 3]) -> Vec3 {
    let [r, g, b, _] = palette::linear(srgb);
    Vec3::new(r, g, b)
}

/// The colour of a height, between the nearest of a run of heights and their colours.
pub fn tint(height: f32, run: &[(f32, [f32; 3])]) -> Vec3 {
    let above = run.iter().position(|(level, _)| *level > height);
    match above {
        Some(0) => colour(run[0].1),
        Some(i) => {
            let ((low, under), (high, over)) = (run[i - 1], run[i]);
            colour(under).lerp(colour(over), (height - low) / (high - low))
        }
        None => run.last().map_or(Vec3::ZERO, |(_, last)| colour(*last)),
    }
}

pub const LAND: [(f32, [f32; 3]); 7] = [
    (0.0, [0.46, 0.56, 0.33]),
    (60.0, [0.55, 0.62, 0.38]),
    (UPLAND, [0.70, 0.69, 0.46]),
    (280.0, [0.72, 0.62, 0.42]),
    (MOUNTAIN, [0.62, 0.50, 0.36]),
    (650.0, [0.60, 0.55, 0.50]),
    (900.0, [0.93, 0.94, 0.95]),
];
pub const SEA: [(f32, [f32; 3]); 3] = [(-90.0, [0.13, 0.27, 0.38]), (-30.0, [0.20, 0.38, 0.48]), (0.0, [0.38, 0.56, 0.62])];

/// The land by its height, lit from the north-west, and the sea by its depth.
fn relief(survey: &Survey, canvas: &mut Canvas) {
    let across = 2.0 * grain() as f32;
    for row in 0..SIDE {
        for col in 0..SIDE {
            let height = survey.height(col, row);
            canvas.0[row * SIDE + col] = if height <= 0.0 {
                tint(height, &SEA)
            } else {
                let east = survey.height((col + 1).min(SIDE - 1), row) - survey.height(col.saturating_sub(1), row);
                let south = survey.height(col, (row + 1).min(SIDE - 1)) - survey.height(col, row.saturating_sub(1));
                let up = Vec3::new(-east * STOOD_UP / across, 1.0, -south * STOOD_UP / across).normalize();
                let sun = Vec3::new(-1.0, 1.4, -1.0).normalize();
                let light = up.dot(sun).max(0.0) / sun.y;
                tint(height, &LAND) * (0.35 + 0.65 * light).min(1.5)
            };
        }
    }
}

/// A dark line where the land meets the sea.
fn coast(survey: &Survey, canvas: &mut Canvas) {
    let dry = |col: usize, row: usize| survey.height(col, row) > 0.0;
    for row in 0..SIDE - 1 {
        for col in 0..SIDE - 1 {
            let here = dry(col, row);
            if here != dry(col + 1, row) || here != dry(col, row + 1) {
                canvas.0[row * SIDE + col] *= 0.45;
            }
        }
    }
}

impl Survey {
    fn height(&self, col: usize, row: usize) -> f32 {
        self.heights[row * SIDE + col]
    }

    /// The share of the map that is so high or higher.
    fn above(&self, height: f32) -> f32 {
        self.heights.iter().filter(|h| **h > height).count() as f32 / self.heights.len() as f32
    }
}

impl Canvas {
    fn bytes(self) -> Vec<u8> {
        let byte = |linear: f32| {
            let linear = linear.clamp(0.0, 1.0);
            let shown = if linear <= 0.003_130_8 { linear * 12.92 } else { 1.055 * linear.powf(1.0 / 2.4) - 0.055 };
            (shown * 255.0).round() as u8
        };
        self.0.into_iter().flat_map(|c| [byte(c.x), byte(c.y), byte(c.z), 255]).collect()
    }
}

/// What a glance at the map tells: how much is sea, and how the land lies.
fn facts(survey: &Survey) -> Vec<String> {
    let land = survey.above(0.0);
    let sea = match ((1.0 - land) * 100.0).round() as u32 {
        0 => "No sea at all".to_string(),
        share @ 1..15 => format!("{share}% sea, in bays and sounds"),
        share @ 15..40 => format!("{share}% sea"),
        share => format!("{share}% sea: ports will matter"),
    };
    let of_land = |height: f32| if land > 0.0 { survey.above(height) / land } else { 0.0 };
    let (mountain, upland) = (of_land(MOUNTAIN), of_land(UPLAND));
    let lie = if mountain > 0.15 {
        "Mountainous: hard country to cross"
    } else if mountain > 0.05 {
        "Mountain ranges, with ways between them"
    } else if upland > 0.25 {
        "Rolling uplands"
    } else {
        "Mostly low and open"
    };
    let highest = survey.heights.iter().copied().fold(0.0, f32::max);
    vec![
        format!("{} km from edge to edge", thousands(2.0 * WORLD_HALF / 1000.0)),
        sea,
        lie.to_string(),
        format!("Its highest ground is about {} m", thousands(f64::from(highest / 10.0).round() * 10.0)),
    ]
}

/// A name for the country a seed makes. The same seed always has the same one.
pub fn name_of(seed: u32) -> String {
    const FIRST: [&str; 24] = [
        "Ald", "Bran", "Cald", "Car", "Corr", "Dun", "Elm", "Fen", "Gal", "Hal", "Har", "Kes", "Lang", "Mar", "Mer", "Nor",
        "Pen", "Ravens", "Sel", "Stan", "Thorn", "Wes", "Whit", "Wyn",
    ];
    const LAST: [&str; 16] = [
        "more", "wick", "dale", "mark", "ford", "holm", "land", "ley", "mere", "moor", "ness", "ridge", "shire", "stead",
        "wold", "worth",
    ];
    // Seeds next to each other should not have names next to each other.
    let mut rng = Rng::new(u64::from(seed) ^ 0x6C6F_6769);
    let name = format!("{}{}", FIRST[rng.below(FIRST.len())], LAST[rng.below(LAST.len())]);
    match rng.below(6) {
        0 => format!("The {name} Country"),
        1 => format!("{name} Territory"),
        2 => format!("Upper {name}"),
        3 => format!("New {name}"),
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seed_always_makes_the_same_country() {
        let (one, again) = (look_at(7), look_at(7));
        assert_eq!(one.facts, again.facts);
        assert_eq!(one.pixels, again.pixels);
        assert_eq!(one.pixels.len(), SIDE * SIDE * 4);
        assert_ne!(one.pixels, look_at(8).pixels);
    }

    #[test]
    fn neighbouring_seeds_have_names_of_their_own() {
        let names: std::collections::HashSet<String> = (1870..1880).map(name_of).collect();
        assert!(names.len() >= 9, "{names:?}");
    }

    #[test]
    fn the_words_follow_the_land() {
        let mut survey = Survey { heights: vec![30.0; SIDE * SIDE] };
        let words = facts(&survey).join("; ");
        assert!(words.contains("No sea at all") && words.contains("low and open"), "{words}");
        survey.heights[..SIDE * SIDE / 2].fill(-20.0);
        survey.heights[SIDE * SIDE / 2..].fill(700.0);
        let words = facts(&survey).join("; ");
        assert!(words.contains("50% sea") && words.contains("Mountainous"), "{words}");
    }
}
