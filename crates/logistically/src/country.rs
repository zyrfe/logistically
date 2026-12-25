//! A country seen before it is played: a picture of the map a seed makes, a name for it
//! and a few words about it, for choosing between seeds.
//!
//! The picture is drawn in layers, one over another ([`LAYERS`]), each from what
//! [`Survey`] knows of the land. Rivers, roads and towns are to be more of them: put what
//! they need in the survey, where it is worked out off the main thread, and add a layer.
use crate::{palette, tool::thousands};
use bevy::math::{DVec2, Vec3};
use logistically_core::Rng;
use logistically_land::{WORLD_HALF, noise::Generator};
use logistically_sim::Simulation;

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
    /// Where the company begins.
    home: DVec2,
}

/// The picture being drawn: linear colours, brought to bytes at the end.
struct Canvas(Vec<Vec3>);

type Layer = fn(&Survey, &mut Canvas);
/// What the picture is made of, lowest first.
const LAYERS: [Layer; 3] = [relief, coast, home];

/// A country ready to be shown.
#[derive(Clone, Debug)]
pub struct Country {
    pub seed: u32,
    /// What there is to say of it, a line at a time.
    pub facts: Vec<String>,
    /// [`SIDE`] by [`SIDE`] points of red, green, blue and alpha, as sRGB.
    pub pixels: std::sync::Arc<Vec<u8>>,
    /// Where the company begins.
    pub home: DVec2,
}

/// Works out a country from its seed. It takes a while: not for the thread that draws.
pub fn look_at(seed: u32, year: i32) -> Country {
    let began = std::time::Instant::now();
    let survey = Survey {
        heights: heights(&Generator { seed }),
        home: Simulation::opening_land(seed, year).home,
    };
    let mut canvas = Canvas(vec![Vec3::ZERO; SIDE * SIDE]);
    for layer in LAYERS {
        layer(&survey, &mut canvas);
    }
    let country = Country { seed, home: survey.home, facts: facts(&survey), pixels: canvas.bytes().into() };
    bevy::log::info!("The map of seed {seed} was drawn in {:.0} ms", began.elapsed().as_secs_f64() * 1000.0);
    country
}

/// Metres across one point of the picture.
fn grain() -> f64 {
    2.0 * WORLD_HALF / SIDE as f64
}

/// Heights all over the map, each the mean of several, on every thread there is.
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
                        (0..FINER * FINER).map(|k| land.height(at(col, k % FINER), at(row, k / FINER))).sum();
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

/// A ring round the place the company begins.
fn home(survey: &Survey, canvas: &mut Canvas) {
    let (x, y) = survey.place(survey.home);
    let (ink, paper) = (colour([0.55, 0.05, 0.05]), colour([1.0, 0.97, 0.90]));
    canvas.ring(x, y, 0.0, 3.0, ink);
    canvas.ring(x, y, 8.0, 13.0, paper);
    canvas.ring(x, y, 9.0, 12.0, ink);
}

impl Survey {
    fn height(&self, col: usize, row: usize) -> f32 {
        self.heights[row * SIDE + col]
    }

    /// Where a place on the map comes in the picture, in points from its corner.
    fn place(&self, at: DVec2) -> (f32, f32) {
        let along = |metres: f64| ((metres + WORLD_HALF) / grain()) as f32;
        (along(at.x), along(at.y))
    }

    /// The share of the map that is so high or higher.
    fn above(&self, height: f32) -> f32 {
        self.heights.iter().filter(|h| **h > height).count() as f32 / self.heights.len() as f32
    }
}

impl Canvas {
    /// Paints what lies between two distances of a point, with soft edges.
    fn ring(&mut self, x: f32, y: f32, inner: f32, outer: f32, ink: Vec3) {
        let reach = |middle: f32| {
            let from = (middle - outer - 1.0).max(0.0) as usize;
            from..((middle + outer + 2.0).max(0.0) as usize).min(SIDE)
        };
        for row in reach(y) {
            for col in reach(x) {
                let away = (col as f32 + 0.5 - x).hypot(row as f32 + 0.5 - y);
                let within = |edge: f32| (edge - away + 0.5).clamp(0.0, 1.0);
                let share = within(outer) - if inner > 0.0 { within(inner) } else { 0.0 };
                let point = &mut self.0[row * SIDE + col];
                *point = point.lerp(ink, share);
            }
        }
    }

    fn bytes(self) -> Vec<u8> {
        let byte = |linear: f32| {
            let linear = linear.clamp(0.0, 1.0);
            let shown = if linear <= 0.003_130_8 { linear * 12.92 } else { 1.055 * linear.powf(1.0 / 2.4) - 0.055 };
            (shown * 255.0).round() as u8
        };
        self.0.into_iter().flat_map(|c| [byte(c.x), byte(c.y), byte(c.z), 255]).collect()
    }
}

/// What a glance at the map tells: how much is sea, how the land lies, and where the
/// company begins.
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
    let (x, y) = (survey.home.x / WORLD_HALF, survey.home.y / WORLD_HALF);
    let side = |v: f64, less: &'static str, more: &'static str| if v < -0.2 { less } else if v > 0.2 { more } else { "" };
    let quarter = format!("{}{}", side(y, "north", "south"), side(x, "west", "east"));
    let begins = if quarter.is_empty() { "near the middle".to_string() } else { format!("in the {quarter}") };
    vec![
        format!("{} km from edge to edge", thousands(2.0 * WORLD_HALF / 1000.0)),
        sea,
        lie.to_string(),
        format!("Its highest ground is about {} m", thousands(f64::from(highest / 10.0).round() * 10.0)),
        format!("The company begins {begins}, at the ring"),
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
        let (one, again) = (look_at(7, 1870), look_at(7, 1870));
        assert_eq!(one.facts, again.facts);
        assert_eq!(one.pixels, again.pixels);
        assert_eq!(one.pixels.len(), SIDE * SIDE * 4);
        assert_ne!(one.pixels, look_at(8, 1870).pixels);
    }

    #[test]
    fn neighbouring_seeds_have_names_of_their_own() {
        let names: std::collections::HashSet<String> = (1870..1880).map(name_of).collect();
        assert!(names.len() >= 9, "{names:?}");
    }

    #[test]
    fn the_words_follow_the_land() {
        let mut survey = Survey { heights: vec![30.0; SIDE * SIDE], home: DVec2::new(WORLD_HALF * 0.5, -WORLD_HALF * 0.5) };
        let words = facts(&survey).join("; ");
        assert!(words.contains("No sea at all") && words.contains("low and open") && words.contains("northeast"), "{words}");
        survey.heights[..SIDE * SIDE / 2].fill(-20.0);
        survey.heights[SIDE * SIDE / 2..].fill(700.0);
        let words = facts(&survey).join("; ");
        assert!(words.contains("50% sea") && words.contains("Mountainous"), "{words}");
    }

    #[test]
    fn the_ring_goes_where_home_is() {
        let survey = Survey { heights: vec![30.0; SIDE * SIDE], home: DVec2::new(-WORLD_HALF, WORLD_HALF) };
        assert_eq!(survey.place(survey.home), (0.0, SIDE as f32));
        // At the very corner, so that nothing is painted outside the picture.
        let mut canvas = Canvas(vec![Vec3::ONE; SIDE * SIDE]);
        home(&survey, &mut canvas);
        assert!(canvas.0[(SIDE - 1) * SIDE].x < 0.5);
        assert_eq!(canvas.0[0], Vec3::ONE);
    }
}
