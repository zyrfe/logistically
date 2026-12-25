//! The ground in a saved game. Untouched ground comes from the seed again, so all that is
//! written is the seed, which of its two countries this is and, of each stored tile, the samples that have been worked: which
//! they are, as runs along the rows, and how high each now stands. The changes not yet
//! taken by whoever draws the ground are left out: they have it all to draw afresh.
use super::{Mark, TILE, Terrain};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

const SAMPLES: usize = (TILE * TILE) as usize;

#[derive(Serialize, Deserialize)]
struct SavedTerrain {
    seed: u32,
    /// Which of the seed's two countries it is: see [`Terrain::open`].
    open: bool,
    tiles: Vec<SavedTile>,
}

#[derive(Serialize, Deserialize)]
struct SavedTile {
    key: (i32, i32),
    /// Runs of samples with the same mark, from the first corner to the last.
    marks: Vec<(u8, u16)>,
    /// The height of each marked sample, in order.
    heights: Vec<f32>,
}

impl Serialize for Terrain {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let mut tiles: Vec<SavedTile> = self
            .tiles
            .iter()
            .map(|(key, tile)| {
                let mut marks: Vec<(u8, u16)> = Vec::new();
                for &mark in &tile.marks {
                    match marks.last_mut() {
                        Some(run) if run.0 == mark => run.1 += 1,
                        _ => marks.push((mark, 1)),
                    }
                }
                let worked = tile.heights.iter().zip(&tile.marks).filter(|(_, mark)| **mark != 0);
                SavedTile { key: *key, marks, heights: worked.map(|(height, _)| *height).collect() }
            })
            .collect();
        tiles.sort_unstable_by_key(|t| t.key);
        SavedTerrain { seed: self.generator.seed, open: self.open, tiles }.serialize(to)
    }
}

impl<'de> Deserialize<'de> for Terrain {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let saved = SavedTerrain::deserialize(from)?;
        let mut terrain = Terrain::of_kind(saved.seed, saved.open);
        for SavedTile { key, marks, heights } in saved.tiles {
            let samples: usize = marks.iter().map(|run| usize::from(run.1)).sum();
            let worked: usize = marks.iter().filter(|run| run.0 != 0).map(|run| usize::from(run.1)).sum();
            if samples != SAMPLES || worked != heights.len() || marks.iter().any(|run| run.0 > Mark::Raised as u8) {
                return Err(D::Error::custom("a piece of ground is not whole"));
            }
            let tile = terrain.tile_mut(key);
            let mut heights = heights.into_iter();
            let mut at = 0;
            for (mark, run) in marks {
                for i in at..at + usize::from(run) {
                    tile.marks[i] = mark;
                    if mark != 0 {
                        tile.heights[i] = heights.next().unwrap_or_default();
                    }
                }
                at += usize::from(run);
            }
        }
        Ok(terrain)
    }
}
