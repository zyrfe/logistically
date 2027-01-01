//! Ground kept open by people: towns and works, given as discs, and farmland, given as the
//! share of each cell of a coarse grid that has been taken up.
//!
//! Both are derived: whoever knows of the towns and farms hands them over, and hands them
//! over again when they have changed. Nothing here is saved. A share is not thinned out of
//! the forest evenly. The land is parted into irregular fields a couple of hundred metres
//! across, in farms of a few fields each, and each field has a rank of its own from 0 to 1;
//! a field is open where the share cleared is above its rank. So half-settled country is
//! half fields and half woodlots, and as the share grows more fields are opened and none
//! that was open closes.
use crate::{
    noise,
    squares::{SQUARE, Square, smoothstep, square_middle},
};
use glam::DVec2;
use std::collections::HashMap;

/// Metres across a farm and a field, before they are bent out of shape.
const FARM: f64 = 870.0;
const FIELD: f64 = 230.0;
/// How far their edges are bent, in metres, and over what distance.
const BEND: f64 = 110.0;
const BEND_SCALE: f64 = 340.0;
/// How far the edge of a disc is pushed in and out, as a share of its radius, and over what
/// share of its radius it goes from cleared to not.
const RAGGED: f32 = 0.22;
const EDGE: (f32, f32) = (0.85, 1.15);
/// No disc reaches further than this many of its radiuses: the outer edge pushed as far out
/// as noise can.
const REACH: f64 = 1.5;
/// Metres across the cells that discs are looked up in.
const LOOKUP: f64 = 4096.0;
/// Metres between the places looked at to tell whether a square has changed.
const LOOK: f64 = 20.0;

/// A round piece of ground cleared for a town or a works.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Opening {
    pub middle: DVec2,
    pub radius: f64,
    /// The share of the forest inside that is gone, 0 to 1.
    pub cleared: f32,
}

/// The share of the land that has been cleared, cell by cell over a square of country.
#[derive(Clone, PartialEq, Debug)]
pub struct SettledGrid {
    /// The north-west corner of the first cell: the least `x` and `z`.
    corner: DVec2,
    /// Metres along the side of a cell.
    cell: f64,
    /// Cells along a side.
    across: usize,
    shares: Box<[f32]>,
}

impl SettledGrid {
    /// `shares` are 0 to 1, row by row from the north-west corner, `across` to a row. None if
    /// there are not `across` rows of them, or the cells have no size.
    pub fn new(corner: DVec2, cell: f64, across: usize, shares: Vec<f32>) -> Option<Self> {
        (across > 0 && cell > 0.0 && shares.len() == across * across).then(|| Self {
            corner,
            cell,
            across,
            shares: shares.into_boxed_slice(),
        })
    }

    /// The share at a place, taken evenly between the middles of the cells. None beyond them.
    fn at(&self, at: DVec2) -> f32 {
        let p = (at - self.corner) / self.cell;
        let side = self.across as f64;
        if p.x < 0.0 || p.y < 0.0 || p.x >= side || p.y >= side {
            return 0.0;
        }
        let along = |v: f64| {
            let v = (v - 0.5).clamp(0.0, side - 1.0);
            let i = v as usize;
            (i, (i + 1).min(self.across - 1), (v - i as f64) as f32)
        };
        let ((x0, x1, tx), (z0, z1, tz)) = (along(p.x), along(p.y));
        let row = |z: usize| {
            let (a, b) = (self.shares[z * self.across + x0], self.shares[z * self.across + x1]);
            a + (b - a) * tx
        };
        let (top, bottom) = (row(z0), row(z1));
        top + (bottom - top) * tz
    }

    fn same_cells(&self, other: &SettledGrid) -> bool {
        self.corner == other.corner && self.cell == other.cell && self.across == other.across
    }
}

/// Everything people keep open.
#[derive(Clone, Debug, Default)]
pub(crate) struct Openings {
    discs: Vec<Opening>,
    /// Which discs reach into each cell of [`LOOKUP`].
    lookup: HashMap<(i32, i32), Vec<u32>>,
    grid: Option<SettledGrid>,
}

fn cell_of(v: f64) -> i32 {
    (v / LOOKUP).floor() as i32
}

/// The rank of the field a place is in, spread evenly over 0 to 1.
fn rank(at: DVec2, seed: u32) -> f32 {
    let bend = |salt: u32| BEND * f64::from(noise::perlin(at.x / BEND_SCALE, at.y / BEND_SCALE, seed ^ salt));
    let p = at + DVec2::new(bend(0x0FE1), bend(0x0FE2));
    let draw = |size: f64, salt: u32| {
        let q = p / size;
        (noise::hash(q.x.floor() as i32, q.y.floor() as i32, seed ^ salt) >> 8) as f32 / (1u32 << 24) as f32
    };
    // The mean of two even draws is not itself even: this puts it right.
    let mean = 0.5 * (draw(FARM, 0x0FE3) + draw(FIELD, 0x0FE4));
    if mean < 0.5 { 2.0 * mean * mean } else { 1.0 - 2.0 * (1.0 - mean) * (1.0 - mean) }
}

impl Openings {
    pub fn is_empty(&self) -> bool {
        self.discs.is_empty() && self.grid.is_none()
    }

    pub fn discs(&self) -> &[Opening] {
        &self.discs
    }

    pub fn grid(&self) -> Option<&SettledGrid> {
        self.grid.as_ref()
    }

    pub fn set_discs(&mut self, discs: Vec<Opening>) {
        self.lookup.clear();
        for (n, disc) in discs.iter().enumerate() {
            let (low, high) = bounds(disc);
            for x in cell_of(low.x)..=cell_of(high.x) {
                for z in cell_of(low.y)..=cell_of(high.y) {
                    self.lookup.entry((x, z)).or_default().push(n as u32);
                }
            }
        }
        self.discs = discs;
    }

    pub fn set_grid(&mut self, grid: Option<SettledGrid>) {
        self.grid = grid;
    }

    /// The share of the land about a place that is cleared.
    pub fn share(&self, at: DVec2, seed: u32) -> f32 {
        let mut share = self.grid.as_ref().map_or(0.0, |grid| grid.at(at));
        for n in self.lookup.get(&(cell_of(at.x), cell_of(at.y))).into_iter().flatten() {
            let disc = &self.discs[*n as usize];
            let away = at.distance(disc.middle);
            if away >= REACH * disc.radius || disc.cleared <= share {
                continue;
            }
            let scale = (0.6 * disc.radius).clamp(80.0, 900.0);
            let push = 1.0 + RAGGED * noise::fbm(at.x / scale, at.y / scale, 2, seed ^ 0x0FE5);
            let out = (away / disc.radius) as f32 * push;
            share = share.max(disc.cleared * (1.0 - smoothstep(EDGE.0, EDGE.1, out)));
        }
        share.clamp(0.0, 1.0)
    }

    /// Whether a place is in a field, a street or a yard.
    pub fn is_open(&self, at: DVec2, seed: u32) -> bool {
        let share = self.share(at, seed);
        share > 0.0 && (share >= 1.0 || rank(at, seed) < share)
    }

    /// Whether what is open in a square differs between two sets of openings, looked at every
    /// [`LOOK`] metres.
    pub fn differ_in(&self, other: &Openings, square: Square, seed: u32) -> bool {
        let middle = square_middle(square);
        let steps = (0.5 * SQUARE / LOOK) as i32;
        (-steps..=steps).any(|x| {
            (-steps..=steps).any(|z| {
                let at = middle + DVec2::new(f64::from(x), f64::from(z)) * LOOK;
                let (was, is) = (self.share(at, seed), other.share(at, seed));
                was != is && {
                    let rank = rank(at, seed);
                    (rank < was || was >= 1.0) != (rank < is || is >= 1.0)
                }
            })
        })
    }

    /// Boxes of ground, lowest corner and highest, outside which nothing differs between two
    /// sets of openings.
    pub fn differences(&self, other: &Openings) -> Vec<(DVec2, DVec2)> {
        let mut found = Vec::new();
        if self.discs != other.discs {
            let key = |disc: &Opening| {
                (disc.middle.x.to_bits(), disc.middle.y.to_bits(), disc.radius.to_bits(), disc.cleared.to_bits())
            };
            let mine: std::collections::HashSet<_> = self.discs.iter().map(key).collect();
            let theirs: std::collections::HashSet<_> = other.discs.iter().map(key).collect();
            let gone = self.discs.iter().filter(|disc| !theirs.contains(&key(disc)));
            let new = other.discs.iter().filter(|disc| !mine.contains(&key(disc)));
            found.extend(gone.chain(new).map(bounds));
        }
        // A cell's share tells as far as the middles of those round it.
        let around = |grid: &SettledGrid, n: usize| {
            let first = grid.corner + DVec2::new((n % grid.across) as f64, (n / grid.across) as f64) * grid.cell;
            (first - 0.5 * grid.cell, first + 1.5 * grid.cell)
        };
        match (&self.grid, &other.grid) {
            (Some(was), Some(is)) if was.same_cells(is) => {
                let moved = (0..was.shares.len()).filter(|n| was.shares[*n] != is.shares[*n]);
                found.extend(moved.map(|n| around(is, n)));
            }
            (was, is) => {
                for grid in [was, is].into_iter().flatten() {
                    found.extend((0..grid.shares.len()).filter(|n| grid.shares[*n] > 0.0).map(|n| around(grid, n)));
                }
            }
        }
        found
    }
}

fn bounds(disc: &Opening) -> (DVec2, DVec2) {
    let reach = DVec2::splat(REACH * disc.radius);
    (disc.middle - reach, disc.middle + reach)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEED: u32 = 1870;

    fn grid(share: impl Fn(usize, usize) -> f32) -> Openings {
        let shares = (0..400).map(|n| share(n % 20, n / 20)).collect();
        let mut openings = Openings::default();
        openings.set_grid(SettledGrid::new(DVec2::splat(-20_000.0), 2000.0, 20, shares));
        openings
    }

    /// The share of the ground open between two corners.
    fn open(openings: &Openings, low: DVec2, high: DVec2) -> f64 {
        let (mut open, mut all) = (0.0, 0.0);
        let mut x = low.x;
        while x < high.x {
            let mut z = low.y;
            while z < high.y {
                open += f64::from(u8::from(openings.is_open(DVec2::new(x, z), SEED)));
                all += 1.0;
                z += 37.0;
            }
            x += 37.0;
        }
        open / all
    }

    #[test]
    fn a_share_of_the_land_is_that_share_in_fields() {
        let all = DVec2::splat(19_900.0);
        for share in [0.05f32, 0.25, 0.5, 0.8] {
            let openings = grid(|_, _| share);
            let found = open(&openings, -all, all);
            assert!((found - f64::from(share)).abs() < 0.04, "{found} of the land open for a share of {share}");
            // In blocks: a place 40 m from an open one is nearly always open too.
            let (mut near, mut tried) = (0, 0);
            for i in 0..20_000 {
                let at = DVec2::new(f64::from(i % 141) * 283.0 - 19_900.0, f64::from(i / 141) * 281.0 - 19_900.0);
                if openings.is_open(at, SEED) {
                    tried += 1;
                    near += i32::from(openings.is_open(at + DVec2::new(28.0, 28.0), SEED));
                }
            }
            assert!(f64::from(near) > 0.75 * f64::from(tried), "{near} of {tried}");
        }
        assert_eq!(open(&grid(|_, _| 0.0), -all, all), 0.0);
        assert_eq!(open(&grid(|_, _| 1.0), -all, all), 1.0);
    }

    #[test]
    fn no_line_shows_where_cells_meet() {
        let openings = grid(|x, _| if x < 10 { 0.1 } else { 0.7 });
        let strip = |from: f64| open(&openings, DVec2::new(from, -19_000.0), DVec2::new(from + 400.0, 19_000.0));
        let strips: Vec<f64> = (-4..4).map(|i| strip(f64::from(i) * 400.0)).collect();
        println!("{strips:.2?}");
        // It rises over a cell's width, not at a stroke.
        assert!(strips.windows(2).all(|w| (w[1] - w[0]).abs() < 0.3));
        assert!(strips[0] < 0.25 && strips[7] > 0.5);
    }

    #[test]
    fn only_ground_whose_share_moved_differs() {
        let before = grid(|x, z| if (x + z) % 3 == 0 { 0.4 } else { 0.2 });
        let after = grid(|x, z| match (x, z) {
            (5, 7) => 0.9,
            _ if (x + z) % 3 == 0 => 0.4,
            _ => 0.2,
        });
        let boxes = before.differences(&after);
        assert_eq!(boxes.len(), 1);
        let corner = DVec2::new(-10_000.0, -6000.0);
        assert_eq!(boxes[0], (corner - 1000.0, corner + 3000.0));
        let mut differ = 0;
        for x in -83..83 {
            for z in -83..83 {
                if before.differ_in(&after, (x, z), SEED) {
                    differ += 1;
                    let middle = square_middle((x, z));
                    let near = middle.clamp(boxes[0].0, boxes[0].1);
                    assert!(near.distance(middle) < SQUARE);
                }
            }
        }
        assert!(differ > 20, "{differ}");
        assert!(before.differences(&before.clone()).is_empty());
    }

    #[test]
    fn a_disc_is_open_inside_with_a_ragged_edge() {
        let disc = Opening { middle: DVec2::new(3000.0, -500.0), radius: 1500.0, cleared: 1.0 };
        let mut openings = Openings::default();
        openings.set_discs(vec![disc]);
        let ring = |out: f64| {
            let at = |i: i32| disc.middle + DVec2::from_angle(f64::from(i) * 0.02) * disc.radius * out;
            (0..314).filter(|i| openings.is_open(at(*i), SEED)).count() as f64 / 314.0
        };
        assert_eq!(ring(0.6), 1.0);
        let edge = ring(1.0);
        assert!(edge > 0.2 && edge < 0.8, "{edge}");
        assert_eq!(ring(REACH), 0.0);
        // Nothing is cut off square where the lookup stops.
        assert!(ring(REACH - 0.05) < 0.01);
    }
}
