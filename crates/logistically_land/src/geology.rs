//! Earth over rock: how deep the diggable ground is before bedrock, and so how much of a
//! cutting is dug with shovels and how much must be drilled and blasted.
//!
//! The depth of earth depends only on the seed and the untouched land, so digging does not
//! change it. It is thin on steep and high ground, nothing where bedrock shows as an
//! outcrop, and deep in the lowlands and the bottoms of valleys. It is worked out on a
//! grid of points [`STEP`] apart and interpolated between them; squares of the grid are
//! kept for a while, since surveys ask for thousands of points at a time.
use crate::{
    alignment::{Segment, direction},
    earthworks::Formation,
    noise,
    squares::{Kept, SQUARE, Square, smoothstep, square_of},
    structure::Structure,
    terrain::{CELL, Sampler, Terrain, between_samples},
};
use glam::DVec2;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Metres between the points at which the depth of earth is worked out.
pub const STEP: f64 = 20.0;
/// Steps along one side of a square.
const ACROSS: usize = (SQUARE / STEP) as usize;
/// Points along one side of a square, both edges included.
const SIDE: usize = ACROSS + 1;
/// How many steps away the ground is looked at to tell a hollow from a rise.
const HOLLOW_STEPS: usize = 5;
/// How many steps away a steep slope overhead is looked for.
const FOOT_STEPS: usize = 3;
/// Points along one side of the heights needed for a square: enough all round to look
/// for hollows.
const WIDE: usize = SIDE + 2 * HOLLOW_STEPS;
/// Ground must be below bedrock by this much, in metres, to count as showing rock: more
/// than the rounding of heights.
const SHOWS: f32 = 0.01;

/// Every tunable number for what lies under the ground. All are judgements, chosen so that
/// most of the line is dug in earth and a cutting through a hill or along a steep
/// valley side soon meets rock.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct GeologyRules {
    /// Metres of earth on steep or high ground.
    pub thin: f32,
    /// Metres more on ordinary gentle ground.
    pub ordinary: f32,
    /// Metres more again in the lowlands, and in the bottom of a valley.
    pub lowland: f32,
    pub valley: f32,
    /// Rise over run at which earth starts to thin, and at which it is all thin.
    pub steep: (f32, f32),
    /// Heights in metres between which earth thins.
    pub high: (f32, f32),
    /// The share of the gentle ground's earth that is lost on the highest ground.
    pub high_loss: f32,
    /// Heights in metres below which ground is all lowland, and above which none is.
    pub low: (f32, f32),
    /// How far the ground must lie below the ground 100 m around it, in metres, to be the
    /// bottom of a valley.
    pub hollow: f32,
    /// How much the depth varies from place to place, as a share of it either way, and
    /// over how many metres.
    pub variation: f32,
    pub variation_scale: f64,
    /// Bedrock comes to the surface in patches about this many metres across, on steep or
    /// high ground, where the noise is between these values.
    pub bare_scale: f64,
    pub bare: (f32, f32),
}

impl Default for GeologyRules {
    fn default() -> Self {
        Self {
            thin: 0.3,
            ordinary: 2.2,
            lowland: 3.5,
            valley: 6.0,
            steep: (0.10, 0.45),
            high: (250.0, 650.0),
            high_loss: 0.8,
            low: (20.0, 120.0),
            hollow: 6.0,
            variation: 0.4,
            variation_scale: 350.0,
            bare_scale: 130.0,
            bare: (0.05, 0.30),
        }
    }
}

/// Something dug out, parted into earth and rock: cubic metres, or metres of depth where
/// a single column is asked about.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Dug {
    pub earth: f64,
    pub rock: f64,
}

impl Dug {
    pub fn total(&self) -> f64 {
        self.earth + self.rock
    }

    pub fn add(&mut self, other: Dug) {
        self.earth += other.earth;
        self.rock += other.rock;
    }

    /// The volume of a column this deep over an area.
    pub fn over(self, area: f64) -> Dug {
        Dug { earth: self.earth * area, rock: self.rock * area }
    }
}

/// Parts a column dug from height `top` down to `bottom`, with bedrock at `bedrock`, into
/// metres of earth and of rock. Nothing, if `bottom` is not below `top`.
pub fn split(top: f32, bottom: f32, bedrock: f32) -> Dug {
    let depth = (top - bottom).max(0.0);
    let rock = (bedrock - bottom).clamp(0.0, depth);
    Dug { earth: f64::from(depth - rock), rock: f64::from(rock) }
}

/// The untouched ground at one point of the grid.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Site {
    pub height: f32,
    /// Which way and how fast the ground rises.
    pub rise: (f32, f32),
    /// How far below the ground around it this lies, in metres; negative on a rise.
    pub hollow: f32,
    /// Rise over run of the steepest ground standing above this point close by.
    pub overhead: f32,
    pub soil: f32,
}

impl Site {
    pub fn slope(&self) -> f32 {
        self.rise.0.hypot(self.rise.1)
    }

    fn toward(self, other: Site, t: f32) -> Site {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Site {
            height: mix(self.height, other.height),
            rise: (mix(self.rise.0, other.rise.0), mix(self.rise.1, other.rise.1)),
            hollow: mix(self.hollow, other.hollow),
            overhead: mix(self.overhead, other.overhead),
            soil: mix(self.soil, other.soil),
        }
    }
}

/// The grid over one square of ground.
pub(crate) struct Sheet {
    square: Square,
    sites: Box<[Site]>,
}

impl Sheet {
    /// The untouched ground at a point in this square.
    pub fn at(&self, x: f64, z: f64) -> Site {
        let along = |v: f64, first: i32| {
            let v = ((v - f64::from(first) * SQUARE) / STEP).clamp(0.0, ACROSS as f64);
            let i = (v as usize).min(ACROSS - 1);
            (i, (v - i as f64) as f32)
        };
        let ((ix, tx), (iz, tz)) = (along(x, self.square.0), along(z, self.square.1));
        let row = |iz: usize| self.sites[iz * SIDE + ix].toward(self.sites[iz * SIDE + ix + 1], tx);
        row(iz).toward(row(iz + 1), tz)
    }
}

/// What lies under the land. One serves one land: ask it always about the same terrain.
#[derive(Clone)]
pub struct Geology {
    seed: u32,
    rules: GeologyRules,
    sheets: Kept<Sheet>,
}

impl Geology {
    pub fn new(seed: u32) -> Self {
        Self::with_rules(seed, GeologyRules::default())
    }

    pub fn with_rules(seed: u32, rules: GeologyRules) -> Self {
        // A square's grid is about 5 kB.
        Self { seed, rules, sheets: Kept::new(2048) }
    }

    pub fn rules(&self) -> &GeologyRules {
        &self.rules
    }

    pub(crate) fn sheet(&self, terrain: &Terrain, square: Square) -> Arc<Sheet> {
        self.sheets.get(terrain.ground_key(), square, || self.draw(terrain, square))
    }

    /// Works out the grid over one square.
    fn draw(&self, terrain: &Terrain, square: Square) -> Sheet {
        let place = |square: i32, i: usize| f64::from(square) * SQUARE + (i as f64 - HOLLOW_STEPS as f64) * STEP;
        let samples = |v: f64| (v / f64::from(CELL)).round() as i32;
        let mut heights = Vec::with_capacity(WIDE * WIDE);
        for iz in 0..WIDE {
            for ix in 0..WIDE {
                heights.push(terrain.untouched_sample(samples(place(square.0, ix)), samples(place(square.1, iz))));
            }
        }
        let height = |ix: usize, iz: usize| heights[iz * WIDE + ix];
        let rise = |ix: usize, iz: usize| {
            let run = 2.0 * STEP as f32;
            ((height(ix + 1, iz) - height(ix - 1, iz)) / run, (height(ix, iz + 1) - height(ix, iz - 1)) / run)
        };
        let mut sites = Vec::with_capacity(SIDE * SIDE);
        for iz in HOLLOW_STEPS..HOLLOW_STEPS + SIDE {
            for ix in HOLLOW_STEPS..HOLLOW_STEPS + SIDE {
                let own = height(ix, iz);
                let (h, f) = (HOLLOW_STEPS, FOOT_STEPS);
                let around = 0.25 * (height(ix - h, iz) + height(ix + h, iz) + height(ix, iz - h) + height(ix, iz + h));
                let mut overhead = 0.0f32;
                for (jx, jz) in [(ix - f, iz), (ix + f, iz), (ix, iz - f), (ix, iz + f)] {
                    // Only ground that climbs away from here can drop rocks on it.
                    if height(jx, jz) > own + 0.15 * (f as f32 * STEP as f32) {
                        let (dx, dz) = rise(jx, jz);
                        overhead = overhead.max(dx.hypot(dz));
                    }
                }
                let mut site = Site { height: own, rise: rise(ix, iz), hollow: around - own, overhead, soil: 0.0 };
                site.soil = self.soil(&site, place(square.0, ix), place(square.1, iz));
                sites.push(site);
            }
        }
        Sheet { square, sites: sites.into_boxed_slice() }
    }

    /// The rule for the depth of earth at a point of the grid.
    pub(crate) fn soil(&self, site: &Site, x: f64, z: f64) -> f32 {
        let r = &self.rules;
        let steep = smoothstep(r.steep.0, r.steep.1, site.slope());
        let high = smoothstep(r.high.0, r.high.1, site.height);
        let gentle = (1.0 - steep) * (1.0 - r.high_loss * high);
        let low = 1.0 - smoothstep(r.low.0, r.low.1, site.height);
        let hollow = smoothstep(0.0, r.hollow, site.hollow);
        let depth = r.thin + gentle * (r.ordinary + r.lowland * low + r.valley * hollow);
        let scale = r.variation_scale;
        let varied = 1.0 + r.variation * (1.6 * noise::fbm(x / scale, z / scale, 2, self.seed ^ 0x6E01)).clamp(-1.0, 1.0);
        let scale = r.bare_scale;
        let patch = smoothstep(r.bare.0, r.bare.1, noise::perlin(x / scale, z / scale, self.seed ^ 0x6E02));
        depth * varied * (1.0 - patch * steep.max(high))
    }

    /// Metres of diggable earth over bedrock at a point, measured from the untouched
    /// ground. Digging does not change the answer.
    pub fn soil_depth(&self, terrain: &Terrain, x: f64, z: f64) -> f32 {
        self.sheet(terrain, square_of(DVec2::new(x, z))).at(x, z).soil
    }

    /// Parts the column at a point into earth and rock, dug from the untouched ground,
    /// whose height the caller gives, down to a new height. In metres of depth.
    pub fn column(&self, terrain: &Terrain, x: f64, z: f64, untouched: f32, formation: f32) -> Dug {
        split(untouched, formation, untouched - self.soil_depth(terrain, x, z))
    }

    /// Whether the surface at a point is bare rock because the ground has been dug below
    /// bedrock there. Never so on untouched ground, or where a cutting has been filled in
    /// again. The nearest ground sample answers for the point.
    pub fn shows_rock(&self, terrain: &Terrain, x: f64, z: f64) -> bool {
        let cell = f64::from(CELL);
        self.reader(terrain).shows_rock((x / cell).round() as i32, (z / cell).round() as i32)
    }

    /// A reader for loops over many samples.
    pub fn reader<'a>(&'a self, terrain: &'a Terrain) -> Strata<'a> {
        Strata { geology: self, terrain, ground: terrain.sampler(), sheet: None }
    }

    /// The earth and rock that a cutting for a stretch of `segment` takes out of the
    /// ground as it is now, in cubic metres. Cross-sections are taken every four metres
    /// and columns every two across them. Stretches on or under `structures` are left out,
    /// and so are the slopes at the ends of a cutting and the formation of track nearby:
    /// for the whole of a survey, call [`Strata::cut`] from the survey's own loop.
    pub fn cut_along(
        &self,
        terrain: &Terrain,
        segment: &Segment,
        stretch: (f64, f64),
        formation: &Formation,
        structures: &[Structure],
    ) -> Dug {
        let mut dug = Dug::default();
        let length = stretch.1 - stretch.0;
        if length <= 0.0 {
            return dug;
        }
        let mut reader = self.reader(terrain);
        let cell = f64::from(CELL);
        let stations = (length / 4.0).ceil() as usize;
        let step = length / stations as f64;
        for i in 0..stations {
            let s = stretch.0 + (i as f64 + 0.5) * step;
            if structures.iter().any(|st| st.covers(s, segment.length)) {
                continue;
            }
            let forward = direction(segment.heading_at(s));
            let (middle, level) = (segment.point(s), segment.height_at(s));
            // As far as the slopes run, with the same slack as the earthworks allow for
            // ground that rises to the side.
            let deep = (reader.surface(middle.x, middle.y).0 - level).max(0.0);
            let reach = (formation.half_width + (deep + 12.0) * formation.cut_run).min(formation.max_reach);
            let columns = (f64::from(reach) / cell).floor() as i32;
            for j in -columns..=columns {
                let out = f64::from(j) * cell;
                let p = middle + DVec2::new(-forward.y, forward.x) * out;
                let beyond = (out.abs() as f32 - formation.half_width).max(0.0);
                let target = level + beyond / formation.cut_run;
                // On a curve a column on the outside stands for more ground.
                let area = cell * step * (1.0 - out * segment.curvature).max(0.0);
                let (top, bedrock) = reader.surface(p.x, p.y);
                dug.add(split(top, target, bedrock).over(area));
            }
        }
        dug
    }
}

/// Reads what lies under the ground, remembering the last square it looked in.
pub struct Strata<'a> {
    geology: &'a Geology,
    terrain: &'a Terrain,
    ground: Sampler<'a>,
    sheet: Option<Arc<Sheet>>,
}

impl Strata<'_> {
    /// As [`Geology::soil_depth`].
    pub fn soil_depth(&mut self, x: f64, z: f64) -> f32 {
        let square = square_of(DVec2::new(x, z));
        if self.sheet.as_ref().is_none_or(|sheet| sheet.square != square) {
            self.sheet = Some(self.geology.sheet(self.terrain, square));
        }
        self.sheet.as_ref().map_or(0.0, |sheet| sheet.at(x, z).soil)
    }

    /// The height of the ground at a point as it is now, and of bedrock there.
    pub fn surface(&mut self, x: f64, z: f64) -> (f32, f32) {
        // Untouched ground need only be worked out once for both.
        let mut dug = false;
        let ground = &mut self.ground;
        let height = between_samples(x, z, |ix, iz| {
            dug |= ground.is_disturbed(ix, iz);
            ground.height(ix, iz)
        });
        let untouched = if dug { self.terrain.untouched_height_at(x, z) } else { height };
        (height, untouched - self.soil_depth(x, z))
    }

    fn bedrock_under(&mut self, ix: i32, iz: i32, untouched: f32) -> f32 {
        let cell = f64::from(CELL);
        untouched - self.soil_depth(f64::from(ix) * cell, f64::from(iz) * cell)
    }

    /// Parts what is dug at a sample, from its height now down to `target`, into metres of
    /// earth and of rock. Made to be called where [`crate::earthworks::survey_around`]
    /// has worked out both: times the area of a column, it adds up to the survey's cut.
    /// Loose fill tipped on the ground counts as earth.
    pub fn cut(&mut self, ix: i32, iz: i32, current: f32, target: f32) -> Dug {
        if target >= current {
            return Dug::default();
        }
        let untouched = if self.ground.is_disturbed(ix, iz) {
            self.terrain.untouched_sample(ix, iz)
        } else {
            current
        };
        let bedrock = self.bedrock_under(ix, iz, untouched);
        split(current, target, bedrock)
    }

    /// Whether a sample is bare rock: see [`Geology::shows_rock`].
    pub fn shows_rock(&mut self, ix: i32, iz: i32) -> bool {
        if !self.ground.is_disturbed(ix, iz) {
            return false;
        }
        let untouched = self.terrain.untouched_sample(ix, iz);
        let bedrock = self.bedrock_under(ix, iz, untouched);
        self.ground.height(ix, iz) < bedrock - SHOWS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::earthworks::{Caps, grade, survey};

    const FORMATION: Formation =
        Formation { half_width: 5.0, cut_run: 1.5, fill_run: 2.0, max_reach: 65.0, abutment_run: 12.0 };

    /// Points scattered over the land, each with its soil and slope, height and hollow.
    fn scattered(terrain: &Terrain, geology: &Geology) -> Vec<(DVec2, Site)> {
        let mut found = Vec::new();
        for i in -80..80 {
            for j in -80..80 {
                let p = DVec2::new(f64::from(i) * 397.0, f64::from(j) * 391.0);
                found.push((p, geology.sheet(terrain, square_of(p)).at(p.x, p.y)));
            }
        }
        found
    }

    fn mean(values: impl Iterator<Item = f32>) -> f32 {
        let (mut sum, mut count) = (0.0, 0);
        for value in values {
            sum += value;
            count += 1;
        }
        assert!(count >= 20, "only {count} places to judge by");
        sum / count as f32
    }

    #[test]
    fn the_depth_is_the_same_in_any_order_and_after_digging() {
        let mut terrain = Terrain::new(1870);
        let (a, b) = (Geology::new(1870), Geology::new(1870));
        let points: Vec<DVec2> =
            (0..300).map(|i| DVec2::new(f64::from(i) * 97.3 - 9000.0, f64::from(i * i % 577) * 13.0)).collect();
        let first: Vec<f32> = points.iter().map(|p| a.soil_depth(&terrain, p.x, p.y)).collect();
        for p in &points {
            let (ix, iz) = ((p.x / 2.0) as i32, (p.y / 2.0) as i32);
            terrain.set_sample(ix, iz, -40.0);
        }
        let mut again: Vec<f32> = points.iter().rev().map(|p| b.soil_depth(&terrain, p.x, p.y)).collect();
        again.reverse();
        assert_eq!(first, again);
        let other = Geology::new(1871);
        assert!(points.iter().zip(&first).any(|(p, d)| other.soil_depth(&terrain, p.x, p.y) != *d));
    }

    #[test]
    fn earth_is_thin_where_steep_and_high_and_deep_in_valleys_and_lowlands() {
        let terrain = Terrain::new(1870);
        let geology = Geology::new(1870);
        let all = scattered(&terrain, &geology);
        let of = |test: &dyn Fn(&Site) -> bool| mean(all.iter().filter(|(_, s)| test(s)).map(|(_, s)| s.soil));
        let steep = of(&|s| s.slope() > 0.45);
        let high = of(&|s| s.height > 500.0);
        let gentle = of(&|s| s.slope() < 0.1 && s.height > 120.0 && s.height < 250.0 && s.hollow < 0.0);
        let low = of(&|s| s.slope() < 0.1 && s.height > 0.0 && s.height < 20.0);
        let valley = of(&|s| s.slope() < 0.1 && s.hollow > 6.0 && s.height < 250.0);
        println!("soil: steep {steep:.2} high {high:.2} gentle {gentle:.2} low {low:.2} valley {valley:.2}");
        assert!(steep < 0.5 && high < 1.2);
        assert!(gentle > 1.5 && gentle < 4.0);
        assert!(low > 1.8 * gentle && valley > 2.0 * gentle);
        assert!(all.iter().all(|(_, s)| s.soil >= 0.0 && s.soil < 25.0));
    }

    #[test]
    fn the_depth_varies_smoothly_even_from_square_to_square() {
        let terrain = Terrain::new(1870);
        let geology = Geology::new(1870);
        for j in 0..20 {
            let z = f64::from(j) * 731.0 - 7000.0;
            let mut before = geology.soil_depth(&terrain, -3000.0, z);
            for i in 1..3000 {
                let next = geology.soil_depth(&terrain, -3000.0 + f64::from(i) * 2.0, z);
                assert!((next - before).abs() < 1.5, "{before} to {next} at step {i}, row {j}");
                before = next;
            }
        }
    }

    #[test]
    fn earth_and_rock_make_up_the_depth_of_the_cut() {
        let terrain = Terrain::new(1870);
        let geology = Geology::new(1870);
        for (p, _) in scattered(&terrain, &geology).iter().step_by(7) {
            let ground = terrain.height_at(p.x, p.y);
            let soil = geology.soil_depth(&terrain, p.x, p.y);
            for depth in [0.2f32, 3.0, 12.0] {
                let dug = geology.column(&terrain, p.x, p.y, ground, ground - depth);
                assert!((dug.total() - f64::from(depth)).abs() < 1e-3);
                assert!((dug.earth - f64::from(depth.min(soil))).abs() < 1e-3);
            }
            assert_eq!(geology.column(&terrain, p.x, p.y, ground, ground + 2.0), Dug::default());
        }
        // Filled ground above bedrock is earth; ground already dug into rock is all rock.
        assert_eq!(split(12.0, 6.0, 8.0), Dug { earth: 4.0, rock: 2.0 });
        assert_eq!(split(7.0, 6.0, 8.0), Dug { earth: 0.0, rock: 1.0 });
    }

    /// A line dug well below the ground across rising country.
    fn cutting(terrain: &Terrain) -> Segment {
        let (from, to) = (DVec2::new(100.0, 100.0), DVec2::new(700.0, 400.0));
        let low = (0..=60)
            .map(|i| {
                let p = from.lerp(to, f64::from(i) / 60.0);
                terrain.height_at(p.x, p.y)
            })
            .fold(f32::INFINITY, f32::min);
        Segment::straight(from, to).with_heights(low - 6.0, low - 6.0)
    }

    #[test]
    fn a_cutting_parts_into_the_volume_the_survey_measures() {
        let mut terrain = Terrain::new(3);
        let geology = Geology::new(3);
        let segment = cutting(&terrain);
        let caps = Caps { start: false, end: false };
        let surveyed = survey(&terrain, &segment, &FORMATION, caps, 1).volumes.cut;
        let whole = (0.0, segment.length);
        let dug = geology.cut_along(&terrain, &segment, whole, &FORMATION, &[]);
        assert!((dug.total() - surveyed).abs() < 0.03 * surveyed, "{dug:?} against {surveyed}");
        assert!(dug.rock > 0.0 && dug.earth > 0.0);

        // Stretches add up to the whole.
        let mut parts = geology.cut_along(&terrain, &segment, (0.0, 200.0), &FORMATION, &[]);
        parts.add(geology.cut_along(&terrain, &segment, (200.0, segment.length), &FORMATION, &[]));
        assert!((parts.rock - dug.rock).abs() < 0.03 * dug.rock);

        // The per-sample reader, called as the survey would, agrees with both.
        let before = Terrain::new(3);
        grade(&mut terrain, &segment, &FORMATION, whole, whole, caps);
        let mut reader = geology.reader(&before);
        let mut sum = Dug::default();
        for tile in terrain.stored_in(crate::SampleRect { min: (-200, -200), max: (600, 600) }) {
            for (i, height) in tile.heights.iter().enumerate() {
                let (ix, iz) = (tile.first.0 + i as i32 % crate::TILE, tile.first.1 + i as i32 / crate::TILE);
                sum.add(reader.cut(ix, iz, before.sample(ix, iz), *height).over(4.0));
            }
        }
        assert!((sum.total() - surveyed).abs() < 0.01 * surveyed, "{sum:?} against {surveyed}");
        assert!((sum.rock - dug.rock).abs() < 0.05 * dug.rock, "{} against {}", sum.rock, dug.rock);
        // Nothing is left to dig.
        assert!(geology.cut_along(&terrain, &segment, whole, &FORMATION, &[]).total() < 0.03 * surveyed);
    }

    /// Prints what parting a long cut costs. The bound is loose, so that a busy machine passes.
    #[test]
    fn a_long_line_is_quick_to_part() {
        use std::time::Instant;
        let terrain = Terrain::new(1870);
        let geology = Geology::new(1870);
        let segment = Segment::straight(DVec2::new(5000.0, -2500.0), DVec2::new(7500.0, -2500.0));
        let level = terrain.height_at(5000.0, -2500.0);
        let segment = segment.with_heights(level, level);
        let whole = (0.0, segment.length);
        geology.cut_along(&terrain, &segment, whole, &FORMATION, &[]);
        let start = Instant::now();
        let dug = geology.cut_along(&terrain, &segment, whole, &FORMATION, &[]);
        let along = start.elapsed().as_secs_f64() * 1e3;
        // The extra work a survey's own loop would do for as many samples as it visits.
        let heights: Vec<(i32, f32)> = (2500..3750).map(|ix| (ix, terrain.sample(ix, -1250))).collect();
        let mut reader = geology.reader(&terrain);
        let start = Instant::now();
        let mut sum = Dug::default();
        for _ in 0..16 {
            for (ix, height) in &heights {
                sum.add(reader.cut(*ix, -1250, *height, height - 5.0));
            }
        }
        println!("2.5 km: {dug:?} in {along:.2} ms; {} reads in {:.2} ms", 16 * heights.len(), start.elapsed().as_secs_f64() * 1e3);
        assert!((sum.total() - 5.0 * 16.0 * heights.len() as f64).abs() < 1.0);
        assert!(along < 250.0);
    }

    #[test]
    fn rock_shows_only_where_the_ground_was_dug_below_bedrock() {
        let mut terrain = Terrain::new(3);
        let geology = Geology::new(3);
        let (ix, iz) = (400, 700);
        let (x, z) = (800.0, 1400.0);
        let (ground, soil) = (terrain.sample(ix, iz), geology.soil_depth(&terrain, x, z));
        assert!(soil > 0.1);
        assert!(!geology.shows_rock(&terrain, x, z));
        terrain.set_sample(ix, iz, ground - 0.5 * soil);
        assert!(!geology.shows_rock(&terrain, x, z));
        terrain.set_sample(ix, iz, ground - soil - 1.0);
        assert!(geology.shows_rock(&terrain, x, z));
        assert!(!geology.shows_rock(&terrain, x + 2.0, z));
        terrain.set_sample(ix, iz, ground);
        assert!(!geology.shows_rock(&terrain, x, z));
    }
}
