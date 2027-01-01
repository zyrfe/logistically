//! The ground: heights on a regular grid of samples, generated on demand and stored only
//! where they have been changed.
use crate::{
    alignment::Segment,
    choices::Crossing,
    noise::Generator,
    watercourses::{Water, WaterKind, Watercourses},
};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    hash::{BuildHasherDefault, Hasher},
    sync::Arc,
};
use logistically_core::{Ground, SEA_LEVEL};

mod saved;

/// Metres between height samples.
pub const CELL: f32 = 2.0;
/// Samples along one side of a stored tile.
pub const TILE: i32 = 64;
/// The world runs from `-WORLD_HALF` to `WORLD_HALF` metres on both axes.
pub const WORLD_HALF: f64 = 524_288.0;

/// A hasher for tile coordinates: they are already well spread, so mixing is enough.
#[derive(Default)]
pub struct TileHasher(u64);

impl Hasher for TileHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.write_u32(u32::from(*b));
        }
    }
    fn write_i32(&mut self, n: i32) {
        self.write_u32(n as u32);
    }
    fn write_u32(&mut self, n: u32) {
        self.0 = (self.0.rotate_left(27) ^ u64::from(n)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
}

/// Tiles are shared with any [`Terrain::snapshot`] taken of them, and copied when next changed.
type TileMap = HashMap<(i32, i32), Arc<Tile>, BuildHasherDefault<TileHasher>>;

#[derive(Clone)]
struct Tile {
    heights: Box<[f32]>,
    /// What has been done to each sample, as [`Mark`] values.
    marks: Box<[u8]>,
}

/// What has happened to a sample of ground. Worked ground is bare earth until something
/// grows back, and whoever draws it from a distance needs to know which way it moved.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Mark {
    Untouched = 0,
    /// Dug, or levelled as formation.
    Lowered = 1,
    /// Filled or heaped.
    Raised = 2,
}

/// One stored tile, for whoever needs to look at every changed sample in an area.
pub struct StoredTile<'a> {
    /// The sample indices of its first corner.
    pub first: (i32, i32),
    /// [`TILE`] rows of [`TILE`] heights, and the matching [`Mark`] values.
    pub heights: &'a [f32],
    pub marks: &'a [u8],
}

/// An inclusive rectangle of samples.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SampleRect {
    pub min: (i32, i32),
    pub max: (i32, i32),
}

impl SampleRect {
    pub fn overlaps(&self, other: &SampleRect) -> bool {
        self.min.0 <= other.max.0
            && self.max.0 >= other.min.0
            && self.min.1 <= other.max.1
            && self.max.1 >= other.min.1
    }
}

pub struct Terrain {
    generator: Generator,
    /// Whether the middle of the map is ordinary country rather than the old home.
    open: bool,
    /// The rivers and lakes cut into it. They follow from the seed and are not saved.
    waters: Option<Arc<Watercourses>>,
    tiles: TileMap,
    /// Areas changed since [`Terrain::take_changes`] was last called.
    changes: Vec<SampleRect>,
}

fn split(ix: i32, iz: i32) -> ((i32, i32), usize) {
    (
        (ix.div_euclid(TILE), iz.div_euclid(TILE)),
        (iz.rem_euclid(TILE) * TILE + ix.rem_euclid(TILE)) as usize,
    )
}

/// The height at a point, interpolated between the four samples round it. A sample that
/// would count for nothing is not asked for, since working one out is what costs: a point
/// on a sample needs only that one, and a point between two only those two.
pub(crate) fn between_samples(x: f64, z: f64, mut sample: impl FnMut(i32, i32) -> f32) -> f32 {
    let (fx, fz) = (x / f64::from(CELL), z / f64::from(CELL));
    let (ix, iz) = (fx.floor(), fz.floor());
    let (tx, tz) = ((fx - ix) as f32, (fz - iz) as f32);
    let (ix, iz) = (ix as i32, iz as i32);
    let a = sample(ix, iz);
    if tx == 0.0 && tz == 0.0 {
        return a;
    }
    if tx == 0.0 {
        return a + (sample(ix, iz + 1) - a) * tz;
    }
    let b = sample(ix + 1, iz);
    if tz == 0.0 {
        return a + (b - a) * tx;
    }
    let c = sample(ix, iz + 1);
    let d = sample(ix + 1, iz + 1);
    let top = a + (b - a) * tx;
    let bottom = c + (d - c) * tx;
    top + (bottom - top) * tz
}

impl Terrain {
    /// The land of a game with no country: the old home in the middle, bit for bit as it
    /// has always been.
    pub fn new(seed: u32) -> Self {
        Self::of_kind(seed, false)
    }

    /// The land of a game with a country: made and drained as one everywhere, with no old
    /// home in the middle. A country is founded on this ground.
    pub fn open(seed: u32) -> Self {
        Self::of_kind(seed, true)
    }

    fn of_kind(seed: u32, open: bool) -> Self {
        Self {
            generator: Generator { seed },
            open,
            waters: None,
            tiles: TileMap::default(),
            changes: Vec::new(),
        }
    }

    /// The open land with its rivers and lakes cut into it: what a game with a country is
    /// played on.
    pub fn carved(waters: Arc<Watercourses>) -> Self {
        Self { waters: Some(waters.clone()), ..Self::of_kind(waters.seed(), true) }
    }

    /// Cuts rivers and lakes into open land that has none yet, such as a saved game's. What
    /// has been dug or filled stays as it is, and the ground round it is made afresh.
    /// Nothing is done, and `false` comes back, if they are another seed's, or the land is
    /// the old home's, which is never cut, or has its rivers already.
    pub fn set_watercourses(&mut self, waters: Arc<Watercourses>) -> bool {
        if !self.open || self.waters.is_some() || waters.seed() != self.generator.seed {
            return false;
        }
        self.waters = Some(waters);
        let mut tiles = std::mem::take(&mut self.tiles);
        for (key, tile) in &mut tiles {
            let tile = Arc::make_mut(tile);
            for at in 0..tile.heights.len() {
                if tile.marks[at] == Mark::Untouched as u8 {
                    let at_tile = at as i32;
                    tile.heights[at] = self.made(key.0 * TILE + at_tile % TILE, key.1 * TILE + at_tile / TILE);
                }
            }
        }
        self.tiles = tiles;
        let most = (WORLD_HALF / f64::from(CELL)) as i32;
        self.note_change(SampleRect { min: (-most, -most), max: (most, most) });
        true
    }

    /// The rivers and lakes cut into this land.
    pub fn watercourses(&self) -> Option<&Arc<Watercourses>> {
        self.waters.as_ref()
    }

    /// The water that usually stands or runs over a place, as the ground now is: a river, a
    /// lake, or the sea over any other ground below its level.
    pub fn water_at(&self, x: f64, z: f64) -> Option<Water> {
        self.water_over(x, z, self.height_at(x, z))
    }

    /// The same as it would be if the ground there had this height.
    pub fn water_over(&self, x: f64, z: f64, ground: f32) -> Option<Water> {
        self.waters.as_ref().and_then(|waters| waters.water_at(x, z, ground)).or_else(|| {
            (ground < SEA_LEVEL).then(|| Water {
                surface: SEA_LEVEL,
                depth: SEA_LEVEL - ground,
                flood: SEA_LEVEL,
                kind: WaterKind::Sea,
                flowing: false,
                seasonal: false,
            })
        })
    }

    /// Every river, lake and arm of the sea that a piece of track passes over, in metres from
    /// its A end, from the ground as it is now. What reaches beyond an end of the piece is
    /// as wide as the river is.
    pub fn waters_across(&self, segment: &Segment) -> Vec<Crossing> {
        const LOOK: f64 = 2.0;
        let Some(waters) = &self.waters else { return Vec::new() };
        let count = (segment.length / LOOK).ceil().max(1.0) as usize;
        let step = segment.length / count as f64;
        // Each stretch over water: its ends, its water where deepest, and the river's width.
        let mut found: Vec<(f64, f64, Water)> = Vec::new();
        let mut before: Option<WaterKind> = None;
        for i in 0..=count {
            let s = step * i as f64;
            let p = segment.point(s);
            let here = if waters.touches(p, 0.0) { self.water_at(p.x, p.y) } else { None };
            match (here, found.last_mut()) {
                (Some(here), Some(last)) if before == Some(here.kind) => {
                    last.1 = s;
                    if here.depth > last.2.depth {
                        last.2 = here;
                    }
                }
                (Some(here), _) => found.push((s, s, here)),
                (None, _) => {}
            }
            before = here.map(|w| w.kind);
        }
        found
            .into_iter()
            .map(|(from, to, water)| {
                let mut width = to - from + step;
                if (from <= 0.0 || to >= segment.length) && let WaterKind::River(_) = water.kind {
                    let middle = segment.point(0.5 * (from + to));
                    let river = waters.nearest_river(middle, 2_000.0).map_or(0.0, |(_, point)| f64::from(point.width));
                    width = width.max(river);
                }
                let at = if from <= 0.0 && to < segment.length {
                    to + 0.5 * step - 0.5 * width
                } else if to >= segment.length && from > 0.0 {
                    from - 0.5 * step + 0.5 * width
                } else {
                    0.5 * (from + to)
                };
                Crossing { at, width, depth: water.depth, surface: water.surface, flood_rise: water.flood - water.surface }
            })
            .collect()
    }

    /// Whether this is the open land of [`Terrain::open`].
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// A name for the untouched ground, for whoever keeps what they have worked out about
    /// it: two terrains with the same one are the same before anybody digs.
    pub(crate) fn ground_key(&self) -> u64 {
        u64::from(self.generator.seed) | u64::from(self.open) << 32 | u64::from(self.waters.is_some()) << 33
    }

    /// The untouched height at a sample, worked out afresh.
    fn made(&self, ix: i32, iz: i32) -> f32 {
        let (x, z) = (f64::from(ix) * f64::from(CELL), f64::from(iz) * f64::from(CELL));
        if !self.open {
            return self.generator.height(x, z);
        }
        let ground = self.generator.open_height(x, z);
        self.waters.as_ref().map_or(ground, |waters| waters.carve(x, z, ground))
    }

    /// The same land, of the same kind and with the same rivers, as it was before any digging
    /// or filling.
    pub fn untouched(&self) -> Terrain {
        Terrain { waters: self.waters.clone(), ..Terrain::of_kind(self.generator.seed, self.open) }
    }

    /// The same land as it is at this moment, dug and filled, for somebody on another thread
    /// to read while this one goes on being worked. Cheap: the ground is shared until either
    /// is changed.
    pub fn snapshot(&self) -> Terrain {
        Terrain { tiles: self.tiles.clone(), ..self.untouched() }
    }

    /// The same land as it is now within so many tiles of some points, and untouched
    /// beyond: for a copy to be worked out elsewhere.
    pub(crate) fn copy_near(&self, points: impl Iterator<Item = glam::DVec2>, tiles: i32) -> Terrain {
        let mut copy = self.untouched();
        let mut seen = std::collections::HashSet::new();
        for p in points {
            let index = |v: f64| (v / f64::from(CELL)).floor() as i32;
            let (key, _) = split(index(p.x), index(p.y));
            if !seen.insert(key) {
                continue;
            }
            for near in (-tiles..=tiles).flat_map(|z| (-tiles..=tiles).map(move |x| (key.0 + x, key.1 + z))) {
                if let Some(tile) = self.tiles.get(&near) {
                    copy.tiles.insert(near, tile.clone());
                }
            }
        }
        copy
    }

    /// The height at a sample, in metres.
    pub fn sample(&self, ix: i32, iz: i32) -> f32 {
        let (key, at) = split(ix, iz);
        match self.tiles.get(&key) {
            Some(tile) => tile.heights[at],
            None => self.made(ix, iz),
        }
    }

    /// The seed the land was made from.
    pub fn seed(&self) -> u32 {
        self.generator.seed
    }

    /// The height a sample had before any digging or filling.
    pub fn untouched_sample(&self, ix: i32, iz: i32) -> f32 {
        self.made(ix, iz)
    }

    pub fn is_disturbed(&self, ix: i32, iz: i32) -> bool {
        let (key, at) = split(ix, iz);
        self.tiles.get(&key).is_some_and(|tile| tile.marks[at] != 0)
    }

    /// The stored tiles that overlap an area.
    pub fn stored_in(&self, rect: SampleRect) -> Vec<StoredTile<'_>> {
        let low = (rect.min.0.div_euclid(TILE), rect.min.1.div_euclid(TILE));
        let high = (rect.max.0.div_euclid(TILE), rect.max.1.div_euclid(TILE));
        fn view<'a>(key: &(i32, i32), tile: &'a Tile) -> StoredTile<'a> {
            StoredTile {
                first: (key.0 * TILE, key.1 * TILE),
                heights: &tile.heights,
                marks: &tile.marks,
            }
        }
        let within = |key: &(i32, i32)| {
            key.0 >= low.0 && key.0 <= high.0 && key.1 >= low.1 && key.1 <= high.1
        };
        // Whichever is less work: asking for each tile in the area, or sifting them all.
        let asked = (i64::from(high.0 - low.0) + 1) * (i64::from(high.1 - low.1) + 1);
        if asked < self.tiles.len() as i64 {
            let mut found = Vec::new();
            for tz in low.1..=high.1 {
                for tx in low.0..=high.0 {
                    if let Some((key, tile)) = self.tiles.get_key_value(&(tx, tz)) {
                        found.push(view(key, tile));
                    }
                }
            }
            found
        } else {
            self.tiles
                .iter()
                .filter(|(key, _)| within(key))
                .map(|(key, tile)| view(key, tile))
                .collect()
        }
    }

    /// A reader that remembers the last tile it looked in, for loops over many samples.
    pub fn sampler(&self) -> Sampler<'_> {
        Sampler {
            terrain: self,
            key: (i32::MAX, i32::MAX),
            tile: None,
        }
    }

    fn tile_mut(&mut self, key: (i32, i32)) -> &mut Tile {
        if !self.tiles.contains_key(&key) {
            let mut heights = Vec::with_capacity((TILE * TILE) as usize);
            for iz in 0..TILE {
                for ix in 0..TILE {
                    heights.push(self.made(key.0 * TILE + ix, key.1 * TILE + iz));
                }
            }
            let tile = Tile {
                heights: heights.into_boxed_slice(),
                marks: vec![Mark::Untouched as u8; (TILE * TILE) as usize].into_boxed_slice(),
            };
            self.tiles.insert(key, Arc::new(tile));
        }
        Arc::make_mut(self.tiles.get_mut(&key).expect("put there just now"))
    }

    /// Sets a sample's height and marks it as worked ground: raised if it went up,
    /// lowered otherwise. The caller reports the area with [`Terrain::note_change`] when
    /// it is done.
    pub fn set_sample(&mut self, ix: i32, iz: i32, height: f32) {
        let (key, at) = split(ix, iz);
        let tile = self.tile_mut(key);
        let mark = if height > tile.heights[at] + 1e-4 {
            Mark::Raised
        } else {
            Mark::Lowered
        };
        tile.heights[at] = height;
        tile.marks[at] = mark as u8;
    }

    pub fn note_change(&mut self, rect: SampleRect) {
        self.changes.push(rect);
    }

    /// The areas changed since the last call, for whoever draws the ground.
    pub fn take_changes(&mut self) -> Vec<SampleRect> {
        std::mem::take(&mut self.changes)
    }

    /// How many tiles have been changed and are held in memory.
    pub fn stored_tiles(&self) -> usize {
        self.tiles.len()
    }

    /// The height at any point, interpolated between samples.
    pub fn height_at(&self, x: f64, z: f64) -> f32 {
        between_samples(x, z, |ix, iz| self.sample(ix, iz))
    }

    /// The height any point had before any digging or filling: what [`Terrain::height_at`]
    /// says of untouched ground.
    pub fn untouched_height_at(&self, x: f64, z: f64) -> f32 {
        between_samples(x, z, |ix, iz| self.untouched_sample(ix, iz))
    }

    /// Where a ray first meets the ground, if it does within `reach` metres.
    pub fn raycast(&self, origin: Vec3, direction: Vec3, reach: f32) -> Option<Vec3> {
        let direction = direction.normalize_or_zero();
        if direction == Vec3::ZERO {
            return None;
        }
        let above = |t: f32| {
            let p = origin + direction * t;
            p.y - self.height_at(f64::from(p.x), f64::from(p.z))
        };
        let mut before = 0.0;
        let mut clearance = above(0.0);
        if clearance < 0.0 {
            return None;
        }
        while before < reach {
            // Stride by the clearance, but never so far that a ridge is stepped over.
            let step = (clearance * 0.4).clamp(1.0, 4.0 + before * 0.02);
            let after = before + step;
            let next = above(after);
            if next < 0.0 {
                let (mut low, mut high) = (before, after);
                for _ in 0..12 {
                    let mid = 0.5 * (low + high);
                    if above(mid) < 0.0 {
                        high = mid;
                    } else {
                        low = mid;
                    }
                }
                return Some(origin + direction * (0.5 * (low + high)));
            }
            before = after;
            clearance = next;
        }
        None
    }
}

impl Ground for Terrain {
    fn height(&self, x: f64, z: f64) -> f32 {
        self.height_at(x, z)
    }

    fn is_water(&self, x: f64, z: f64) -> bool {
        self.water_at(x, z).is_some()
    }
}

pub struct Sampler<'a> {
    terrain: &'a Terrain,
    key: (i32, i32),
    tile: Option<&'a Tile>,
}

impl Sampler<'_> {
    fn seek(&mut self, key: (i32, i32)) {
        if key != self.key {
            self.key = key;
            self.tile = self.terrain.tiles.get(&key).map(|tile| &**tile);
        }
    }

    pub fn height(&mut self, ix: i32, iz: i32) -> f32 {
        let (key, at) = split(ix, iz);
        self.seek(key);
        match self.tile {
            Some(tile) => tile.heights[at],
            None => self.terrain.made(ix, iz),
        }
    }

    /// Whether water stands over a sample where the ground has this height.
    pub fn is_under_water(&self, ix: i32, iz: i32, ground: f32) -> bool {
        self.terrain.water_over(f64::from(ix) * f64::from(CELL), f64::from(iz) * f64::from(CELL), ground).is_some()
    }

    pub fn is_disturbed(&mut self, ix: i32, iz: i32) -> bool {
        let (key, at) = split(ix, iz);
        self.seek(key);
        self.tile.is_some_and(|tile| tile.marks[at] != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untouched_land_is_the_same_every_time() {
        let a = Terrain::new(7);
        let b = Terrain::new(7);
        assert_eq!(a.sample(120, -4000), b.sample(120, -4000));
        assert_ne!(a.sample(120, -4000), Terrain::new(8).sample(120, -4000));
    }

    #[test]
    fn an_edit_changes_one_sample_and_leaves_its_neighbours() {
        let mut terrain = Terrain::new(7);
        let beside = terrain.sample(-63, 10);
        terrain.set_sample(-64, 10, 500.0);
        assert_eq!(terrain.sample(-64, 10), 500.0);
        assert_eq!(terrain.sample(-63, 10), beside);
        assert!(terrain.is_disturbed(-64, 10));
        assert!(!terrain.is_disturbed(-63, 10));
        assert_eq!(terrain.stored_tiles(), 1);
    }

    #[test]
    fn heights_between_samples_are_interpolated() {
        let mut terrain = Terrain::new(7);
        for (ix, iz, h) in [(0, 0, 10.0), (1, 0, 20.0), (0, 1, 10.0), (1, 1, 20.0)] {
            terrain.set_sample(ix, iz, h);
        }
        assert!((terrain.height_at(1.0, 1.0) - 15.0).abs() < 1e-4);
    }

    /// Leaving out the samples that count for nothing changes no height by so much as a bit.
    #[test]
    fn samples_left_out_change_nothing() {
        let terrain = Terrain::new(1870);
        let all_four = |x: f64, z: f64| {
            let (fx, fz) = (x / f64::from(CELL), z / f64::from(CELL));
            let (ix, iz) = (fx.floor(), fz.floor());
            let (tx, tz) = ((fx - ix) as f32, (fz - iz) as f32);
            let at = |i: i32, j: i32| terrain.untouched_sample(ix as i32 + i, iz as i32 + j);
            let top = at(0, 0) + (at(1, 0) - at(0, 0)) * tx;
            let bottom = at(0, 1) + (at(1, 1) - at(0, 1)) * tx;
            top + (bottom - top) * tz
        };
        let cell = f64::from(CELL);
        // Round home, and far out in the country beyond it.
        for middle in [0, 90_000] {
            for k in 0..500 {
                let (x, z) = (f64::from(middle + k * 37 - 9_000) * cell, f64::from(k * 53 - 13_000) * cell);
                for (dx, dz) in [(0.0, 0.0), (0.3, 0.0), (0.0, 0.7), (0.3, 0.7)] {
                    let (x, z) = (x + dx * cell, z + dz * cell);
                    assert_eq!(terrain.height_at(x, z).to_bits(), all_four(x, z).to_bits(), "at {x}, {z}");
                }
            }
        }
    }

    #[test]
    fn a_ray_from_above_lands_on_the_ground() {
        let terrain = Terrain::new(7);
        let ground = terrain.height_at(300.0, 300.0);
        let origin = Vec3::new(300.0, ground + 800.0, 300.0);
        let hit = terrain.raycast(origin, Vec3::NEG_Y, 5000.0).unwrap();
        assert!((hit.y - ground).abs() < 0.05);
        let slanted = terrain
            .raycast(origin, Vec3::new(0.6, -0.5, 0.3), 20_000.0)
            .unwrap();
        let there = terrain.height_at(f64::from(slanted.x), f64::from(slanted.z));
        assert!((slanted.y - there).abs() < 0.5);
    }

    /// Half a million metres out, samples are still told apart, edits still land where they
    /// were made, and a ray finds the ground to within what an `f32` can say of a place.
    #[test]
    fn the_far_corners_of_the_map_are_as_exact_as_home() {
        let mut terrain = Terrain::new(7);
        for (sx, sz) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
            let (ix, iz) = (sx * 260_001, sz * 259_999);
            let (x, z) = (f64::from(ix) * 2.0, f64::from(iz) * 2.0);
            assert!(x.abs() < WORLD_HALF && z.abs() < WORLD_HALF);
            let beside = terrain.sample(ix + 1, iz);
            assert_eq!(terrain.height_at(x, z), terrain.sample(ix, iz));
            terrain.set_sample(ix, iz, 700.0);
            assert_eq!(terrain.height_at(x, z), 700.0);
            assert_eq!(terrain.sample(ix + 1, iz), beside);
            let (rx, rz) = (x + 401.0, z + 333.0);
            let ground = terrain.height_at(rx, rz);
            let from = Vec3::new(rx as f32, ground + 900.0, rz as f32);
            let hit = terrain.raycast(from, Vec3::NEG_Y, 5_000.0).unwrap();
            assert!((hit.y - ground).abs() < 0.1, "{} against {ground}", hit.y);
        }
        assert_eq!(terrain.stored_tiles(), 4);
    }
}
