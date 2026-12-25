//! Squares of ground, and a bounded store of what has been worked out about them.
//!
//! What stands on the land and what lies under it are worked out a square at a time from
//! the seed. Surveys ask about the same ground on every movement of the mouse, so the
//! answers are kept for a while; they can always be worked out again.
use crate::terrain::TileHasher;
use glam::DVec2;
use std::{
    collections::HashMap,
    hash::BuildHasherDefault,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

/// Side of a square of ground, in metres.
pub const SQUARE: f64 = 240.0;

/// A square of ground, counted from the origin: square `(0, 0)` has its lowest corner there.
pub type Square = (i32, i32);

pub(crate) type SquareMap<T> = HashMap<Square, T, BuildHasherDefault<TileHasher>>;

/// The square a point is in.
pub fn square_of(at: DVec2) -> Square {
    ((at.x / SQUARE).floor() as i32, (at.y / SQUARE).floor() as i32)
}

/// The middle of a square.
pub fn square_middle(square: Square) -> DVec2 {
    DVec2::new((f64::from(square.0) + 0.5) * SQUARE, (f64::from(square.1) + 0.5) * SQUARE)
}

/// The squares whose middles are within `reach` metres of a point, nearest first.
pub fn squares_near(at: DVec2, reach: f64) -> Vec<Square> {
    let away = |square: &Square| square_middle(*square).distance(at);
    let mut found = squares_between(at - DVec2::splat(reach), at + DVec2::splat(reach));
    found.retain(|square| away(square) <= reach);
    found.sort_by(|a, b| away(a).total_cmp(&away(b)).then(a.cmp(b)));
    found
}

/// The squares that a box touches.
pub(crate) fn squares_between(low: DVec2, high: DVec2) -> Vec<Square> {
    let (low, high) = (square_of(low), square_of(high));
    (low.0..=high.0)
        .flat_map(|x| (low.1..=high.1).map(move |z| (x, z)))
        .collect()
}

pub(crate) fn smoothstep(low: f32, high: f32, x: f32) -> f32 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Squares looked at lately, and those looked at before them. When the first lot is full
/// it becomes the second and the old second is dropped, so what is in use stays.
struct Shelves<T> {
    /// The land these were worked out for: [`crate::Terrain`]'s name for its ground.
    land: u64,
    recent: SquareMap<Arc<T>>,
    older: SquareMap<Arc<T>>,
}

/// A bounded store of something worked out for each square.
pub(crate) struct Kept<T> {
    shelves: Mutex<Shelves<T>>,
    /// The most squares on each of the two shelves.
    limit: usize,
}

impl<T> Kept<T> {
    /// A store that holds no more than `most` squares.
    pub fn new(most: usize) -> Self {
        Self {
            shelves: Mutex::new(Shelves { land: 0, recent: SquareMap::default(), older: SquareMap::default() }),
            limit: (most / 2).max(1),
        }
    }

    fn open(&self) -> MutexGuard<'_, Shelves<T>> {
        // Nothing can be left half done on the shelves, so a panic elsewhere spoils nothing.
        self.shelves.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What is kept for a square of the land named `land`, worked out by `make`
    /// if it is not there.
    pub fn get(&self, land: u64, square: Square, make: impl FnOnce() -> T) -> Arc<T> {
        {
            let mut shelves = self.open();
            if shelves.land != land {
                shelves.land = land;
                shelves.recent.clear();
                shelves.older.clear();
            }
            if let Some(found) = shelves.recent.get(&square) {
                return found.clone();
            }
            if let Some(found) = shelves.older.remove(&square) {
                self.put(&mut shelves, square, found.clone());
                return found;
            }
        }
        let made = Arc::new(make());
        let mut shelves = self.open();
        if shelves.land == land {
            self.put(&mut shelves, square, made.clone());
        }
        made
    }

    fn put(&self, shelves: &mut Shelves<T>, square: Square, value: Arc<T>) {
        if shelves.recent.len() >= self.limit {
            shelves.older = std::mem::take(&mut shelves.recent);
        }
        shelves.recent.insert(square, value);
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        let shelves = self.open();
        shelves.recent.len() + shelves.older.len()
    }
}

impl<T> Clone for Kept<T> {
    fn clone(&self) -> Self {
        let shelves = self.open();
        Self {
            shelves: Mutex::new(Shelves {
                land: shelves.land,
                recent: shelves.recent.clone(),
                older: shelves.older.clone(),
            }),
            limit: self.limit,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_store_is_bounded_and_keeps_what_is_in_use() {
        let kept = Kept::new(20);
        let mut made = 0;
        for i in 0..200 {
            kept.get(1, (i, 0), || i);
            kept.get(1, (0, 0), || {
                made += 1;
                0
            });
        }
        assert!(kept.len() <= 20, "{}", kept.len());
        assert_eq!(made, 0, "a square asked for all the time was dropped");
        // Another land shares nothing with this one.
        assert_eq!(*kept.get(2, (0, 0), || 7), 7);
    }

    #[test]
    fn squares_near_a_point_come_nearest_first() {
        let at = DVec2::new(-500.0, 130.0);
        let near = squares_near(at, 900.0);
        assert_eq!(near[0], square_of(at));
        assert!(near.windows(2).all(|w| square_middle(w[0]).distance(at) <= square_middle(w[1]).distance(at)));
        assert!(near.iter().all(|s| square_middle(*s).distance(at) <= 900.0));
        // About as many as the circle has room for.
        let expected = std::f64::consts::PI * 900.0 * 900.0 / (SQUARE * SQUARE);
        assert!((near.len() as f64 - expected).abs() < 0.2 * expected, "{}", near.len());
    }
}
