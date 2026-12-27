//! The shape of the country at large, away from home: a coast, mountain belts, tablelands,
//! hill country and plains, worked out once for a seed on a coarse grid.
//!
//! Noise alone makes a country of closed hollows that no river could cross. So the large
//! shape is made the way real land is: a plan says where the sea is and how steep the
//! country tends to be at each place ([`Plan`]), water is run over it, and each point is
//! raised above the one it drains to by a grade that is steep for a brook and gentle for a
//! great river. Mountains stand where the plan is steep, valleys join, and everything
//! falls toward the sea. [`crate::noise::Generator`] reads the grid between its points and
//! adds the hills, crags and hummocks too small for it.
//!
//! There are two countries to each seed. In the first ([`Relief::new`]) home is given, not
//! made: the grid takes the old generator's heights there and the country grows outward
//! from them. The second ([`Relief::open`]) has no such home: its middle is ordinary
//! country, shaped and drained like the rest.
//!
//! Only arithmetic and square roots are used, never sines or powers, so a seed makes the
//! same country to the last bit on every machine.
use crate::{
    noise::{bend, fbm, hash, home_shape, perlin, smoothstep},
    terrain::WORLD_HALF,
};
use glam::DVec2;
use std::{
    cell::RefCell,
    cmp::Reverse,
    collections::BinaryHeap,
    sync::{Arc, Mutex, OnceLock},
};

/// Every number that shapes the country. Lengths in kilometres unless said otherwise.
pub mod tuning {
    /// Within this many metres of the origin the ground is the old generator's, bit for bit.
    pub const HOME: f64 = 48_000.0;
    /// The change from the old formula to the grid begins up to this much farther out, by a
    /// slow noise so that it makes no ring, and takes this long. Metres.
    pub const HANDOVER_WANDER: f64 = 6_000.0;
    pub const HANDOVER: f64 = 24_000.0;
    /// How many times as soon the change is made along a river's valley, which would
    /// otherwise be stopped by home's hills.
    pub const HANDOVER_VALLEY: f32 = 5.0;
    /// Between these distances the grid itself goes from home's heights to the country's own.
    pub const HOME_SHAPE: (f32, f32) = (49.0, 115.0);
    /// The farther of the two wanders out by up to this, over this distance, and hollows
    /// of home's own are filled to the level they drain at between these.
    pub const HOME_WANDER: (f32, f64) = (75.0, 80.0);
    pub const HOLLOWS_FILLED: (f32, f32) = (50.0, 64.0);
    /// Single massifs like those round home go on in hill country, and in any country this
    /// near home.
    pub const MASSIFS: (f32, f32) = (60.0, 150.0);
    /// Ranges and scarps keep clear of home, growing to full strength between these.
    pub const KEEP_CLEAR: (f32, f32) = (100.0, 210.0);

    /// Cells along one side of the finished grid, which makes them 2,048 m across, and how
    /// many rounds of running water it is given; the first rounds are run on a grid twice
    /// as coarse.
    pub const CELLS: usize = 512;
    pub const COARSE_ROUNDS: usize = 24;
    pub const FINE_ROUNDS: usize = 5;

    /// How far the coast lies from home, and the chance that a second side has one.
    pub const COAST: (f32, f32) = (300.0, 400.0);
    pub const SECOND_COAST: f32 = 0.55;
    /// How far the coast wanders: gulfs and capes, bays and headlands, coves; each the
    /// distance in or out and the size along the shore.
    pub const COAST_WANDER: [(f32, f64); 3] = [(230.0, 230.0), (75.0, 60.0), (22.0, 17.0)];
    /// No sea of the plan's comes nearer home than this.
    pub const DRY: f32 = 165.0;
    /// Islands stand off the shore between these distances, where a noise of this size
    /// passes this height.
    pub const ISLANDS_OFF: (f32, f32) = (12.0, 110.0);
    pub const ISLAND_SIZE: f64 = 45.0;
    pub const ISLAND_AT: f32 = 0.27;
    /// Only stretches of coast where a slower noise is above nothing have any.
    pub const ARCHIPELAGO: f64 = 190.0;
    /// The sea bed: metres deep at the shore, more for each kilometre out, and at most.
    pub const SHELF: (f32, f32, f32) = (5.0, 1.6, 260.0);

    /// No land of the plan's own is lower than this, metres, or it would all be beach.
    pub const SHORE: f32 = 3.0;

    /// Steepness: the grade in metres to the kilometre of a stream that drains one square
    /// kilometre; one that drains `a` of them falls by this over the root of `a`.
    pub const STEEP_PLAIN: f32 = 7.0;
    pub const STEEP_HILLS: f32 = 62.0;
    pub const STEEP_RANGE: f32 = 420.0;
    /// How much steepness varies from place to place at random, and over how far.
    pub const STEEP_VARIES: f32 = 0.9;
    pub const STEEP_VARIES_OVER: f64 = 9.0;

    /// The size of provinces of hill and plain, and of tablelands.
    pub const HILL_PROVINCE: f64 = 210.0;
    pub const TABLELAND: f64 = 330.0;
    /// The noise at which a tableland's scarp begins and ends.
    pub const SCARP: (f32, f32) = (0.07, 0.19);
    /// How far it stands above the country below, metres.
    pub const TABLELAND_RISE: f32 = 420.0;

    /// Mountain belts: how many, half their length, half their width with the foothills,
    /// and how far and over what distance they bend.
    pub const BELTS: (u32, u32) = (3, 4);
    pub const BELT_LENGTH: (f32, f32) = (190.0, 400.0);
    pub const BELT_WIDTH: (f32, f32) = (48.0, 88.0);
    pub const BELT_BEND: f32 = 150.0;
    pub const BELT_BEND_OVER: f64 = 260.0;
    /// A belt is made of chains that run its way: how long and how far apart, and how much
    /// lower the country between them is.
    pub const CHAINS: (f64, f64) = (130.0, 24.0);
    pub const CHAIN_DEPTH: f32 = 1.1;
    /// The highest ground is brought between these, metres, measured where only
    /// `SUMMIT_AREA` square kilometres stand higher. Single peaks and crags top it.
    pub const SUMMIT: (f32, f32) = (1_700.0, 2_150.0);
    pub const SUMMIT_AREA: f32 = 1_500.0;
    /// Heights above the first are drawn in, so that none passes the two together.
    pub const PEAKS: (f32, f32) = (1_750.0, 820.0);

    /// Relief too small for the grid, in metres: hills on plains and in hill country and
    /// mountains, and crags.
    pub const HILLS_PLAIN: f32 = 5.0;
    pub const HILLS_HILLS: f32 = 85.0;
    pub const HILLS_RANGE: f32 = 110.0;
    pub const CRAGS_RANGE: f32 = 850.0;
    pub const CRAGS_HILLS: f32 = 70.0;
    pub const CRAGS_SCARP: f32 = 60.0;
    pub const CRAGS_MASSIF: f32 = 700.0;
    /// It dies away toward valley floors: whole where fewer square kilometres than the
    /// first drain, gone where more than the second do.
    pub const VALLEY_FLOOR: (f32, f32) = (9.0, 110.0);
    /// A river draining more square kilometres than the first has an unbroken floor; one
    /// draining more than the second has a flood plain, which rises this much as fast as
    /// the country would without it.
    pub const UNBROKEN: f32 = 40.0;
    pub const FLOOD_PLAIN: f32 = 400.0;
    /// A river draining more than this cuts its way out through the country round home.
    pub const CUT_THROUGH: f32 = 400.0;
    pub const FLOOD_PLAIN_RISE: f32 = 0.12;

    /// The open country's grid is bent, so that valleys, which run from point to point of
    /// it, wind and lie at every bearing. One bend is laid over another, each this many
    /// kilometres across and moving things by up to about so many: the great ones turn
    /// whole valleys, the least makes a mountain stream twist. A bend over about a third
    /// of its size would fold the ground over.
    pub const BENDS: [(f64, f64); 4] = [(64.0, 14.5), (23.0, 5.4), (8.5, 2.0), (4.6, 0.8)];
    /// The open country's grid goes this much farther than the map, for the bends to draw on.
    pub const MARGIN: f64 = 1.03;
    /// Metres between the points at which the bend is worked out beforehand.
    pub const BEND_CELL: f64 = 1_024.0;
}
use tuning::*;

/// Points along one side of the finished grid.
const SIDE: usize = CELLS + 1;
/// Countries kept at once: the one being played and the last few looked at.
const KEPT: usize = 4;

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// A chance number in `[0, 1)` for a seed and what it is for.
fn chance(seed: u32, what: i32) -> f32 {
    (hash(what, 77, seed ^ 0x5E1F) >> 8) as f32 / (1u32 << 24) as f32
}

fn within(range: (f32, f32), t: f32) -> f32 {
    lerp(range.0, range.1, t)
}

/// A direction from a chance number, evenly enough spread, without a sine.
fn direction(t: f32) -> (f32, f32) {
    let quarter = (t * 4.0).floor();
    let f = t * 4.0 - quarter;
    let (x, z) = (1.0 - f, f);
    let length = (x * x + z * z).sqrt();
    let (x, z) = (x / length, z / length);
    match quarter as i32 {
        0 => (x, z),
        1 => (-z, x),
        2 => (-x, -z),
        _ => (z, -x),
    }
}

#[derive(Clone, Copy)]
struct Belt {
    middle: (f32, f32),
    along: (f32, f32),
    length: f32,
    width: f32,
    strength: f32,
}

/// Where things are to be, before water has shaped them. Kilometres.
struct Plan {
    seed: u32,
    /// Whether the middle is ordinary country rather than the old home.
    open: bool,
    /// Each coast's direction out to sea and distance from home.
    coasts: Vec<((f32, f32), f32)>,
    belts: Vec<Belt>,
    /// The height the highest summit is brought to.
    summit: f32,
}

/// What the plan says of one point.
#[derive(Clone, Copy, Default)]
struct Site {
    /// The bed's height if it is under the sea.
    sea: Option<f32>,
    /// Steepness from ranges, and from everything else.
    range: f32,
    steep: f32,
    /// Home's height, and how far the country has its own shape rather than home's.
    home: f32,
    own: f32,
    /// How far home's hollows are filled, and how far up on a tableland this is.
    filled: f32,
    table: f32,
    hills: f32,
    crags: f32,
}

impl Plan {
    fn new(seed: u32, open: bool) -> Plan {
        let at = |what: i32| chance(seed, what);
        // The first coast faces one of the four sides, turned a little; the second, if
        // there is one, a side next to it or across from it.
        let side = (at(1) * 4.0) as i32;
        let facing = |side: i32, turn: f32| {
            let (x, z) = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)][side.rem_euclid(4) as usize];
            let (x, z) = (x - z * turn, z + x * turn);
            let length = f32::sqrt(x * x + z * z);
            (x / length, z / length)
        };
        let mut coasts = vec![(facing(side, (at(2) - 0.5) * 0.7), within(COAST, at(3)))];
        if at(4) < SECOND_COAST {
            let beside = [1, 3, 1, 3, 2][(at(5) * 5.0) as usize];
            coasts.push((facing(side + beside, (at(6) - 0.5) * 0.5), within((COAST.0 + 40.0, COAST.1 + 20.0), at(7))));
        }
        let out = coasts[0].0;
        let shore = (-out.1, out.0);
        let count = BELTS.0 + (at(8) * (BELTS.1 - BELTS.0 + 1) as f32) as u32;
        let belts = (0..count as i32)
            .map(|i| {
                let at = |what: i32| at(20 + i * 10 + what);
                let sign = if at(0) < 0.5 { -1.0 } else { 1.0 };
                // How far out to sea and along the shore its middle lies: the first behind
                // home, the second and third off to either side, the rest anywhere.
                let (seaward, aside, turn) = match i {
                    0 => (-lerp(230.0, 340.0, at(1)), sign * 160.0 * at(2), (at(3) - 0.5) * 0.7),
                    1 => (lerp(-120.0, 170.0, at(1)), sign * lerp(270.0, 400.0, at(2)), 1.0 - 2.0 * at(3)),
                    _ => {
                        let (x, z) = direction(at(1));
                        let far = lerp(260.0, 460.0, at(2));
                        (x * far, z * far, 3.0 * (at(3) - 0.5))
                    }
                };
                let along = (shore.0 + out.0 * turn, shore.1 + out.1 * turn);
                let length = (along.0 * along.0 + along.1 * along.1).sqrt();
                Belt {
                    middle: (out.0 * seaward + shore.0 * aside, out.1 * seaward + shore.1 * aside),
                    along: (along.0 / length, along.1 / length),
                    length: within(BELT_LENGTH, at(4)),
                    width: within(BELT_WIDTH, at(5)),
                    strength: if i == 0 { 1.0 } else { lerp(0.35, 1.0, at(6)) },
                }
            })
            .collect();
        Plan { seed, open, coasts, belts, summit: within(SUMMIT, at(9)) }
    }

    fn site(&self, u: f64, v: f64) -> Site {
        let s = self.seed;
        let (x, z) = ((u / 1000.0) as f32, (v / 1000.0) as f32);
        let from_home = (x * x + z * z).sqrt();
        let noise = |size: f64, octaves: u32, what: u32| fbm(u / (1000.0 * size), v / (1000.0 * size), octaves, s ^ what);

        // Kilometres inland, less than nothing at sea.
        let mut inland = f32::INFINITY;
        for (out, distance) in &self.coasts {
            inland = inland.min(distance - (x * out.0 + z * out.1));
        }
        for (i, (reach, size)) in COAST_WANDER.iter().enumerate() {
            inland += reach * noise(*size, 2, 0x210 + i as u32);
        }
        let island = inland < -ISLANDS_OFF.0
            && inland > -ISLANDS_OFF.1
            && noise(ARCHIPELAGO, 2, 0x221) > 0.0
            && noise(ISLAND_SIZE, 3, 0x220) > ISLAND_AT;
        let sea = (inland < 0.0 && !island && from_home > DRY)
            .then(|| -(SHELF.0 - inland * SHELF.1).min(SHELF.2));

        // Bent coordinates, so that belts are not straight.
        let bx = x + BELT_BEND * noise(BELT_BEND_OVER, 2, 0x230);
        let bz = z + BELT_BEND * noise(BELT_BEND_OVER, 2, 0x231);
        let (mut range, mut foothills) = (0.0f32, 0.0f32);
        for belt in &self.belts {
            let (dx, dz) = (bx - belt.middle.0, bz - belt.middle.1);
            let (run, off) = (dx * belt.along.0 + dz * belt.along.1, dx * belt.along.1 - dz * belt.along.0);
            let ends = 1.0 - smoothstep(0.45, 1.0, run.abs() / belt.length);
            let rise = |width: f32| (1.0 - off.abs() / width).max(0.0) * ends;
            let rise = (rise(belt.width), rise(belt.width * 1.8));
            if rise.1 > 0.0 {
                let chain = fbm(f64::from(run) / CHAINS.0, f64::from(off) / CHAINS.1, 2, s ^ 0x233);
                let chain = (0.85 + CHAIN_DEPTH * chain).clamp(0.15, 1.3);
                range = range.max(belt.strength * chain * smoothstep(0.0, 0.75, rise.0));
                foothills = foothills.max(smoothstep(0.05, 0.6, rise.1));
            }
        }
        let clear = smoothstep(KEEP_CLEAR.0, KEEP_CLEAR.1, from_home);
        range *= clear * (0.9 + 0.6 * noise(80.0, 2, 0x232)).clamp(0.3, 1.2);

        let wander = HOME_WANDER.0 * (0.5 + noise(HOME_WANDER.1, 2, 0x260)).clamp(0.0, 1.0);
        let near = if self.open { 0.0 } else { 1.0 - smoothstep(MASSIFS.0, MASSIFS.1 + wander, from_home) };
        let hilly = smoothstep(-0.22, 0.38, noise(HILL_PROVINCE, 3, 0x240));
        let hilly = hilly.max(0.75 * foothills * clear).max(0.45 * near);
        let massif = smoothstep(0.02, 0.45, noise(18.0, 3, 0x02)) * near.max(hilly * hilly);
        let table = smoothstep(SCARP.0, SCARP.1, noise(TABLELAND, 6, 0x241)) * clear;
        let scarp = 4.0 * table * (1.0 - table);

        let varied = (1.0 + STEEP_VARIES * noise(STEEP_VARIES_OVER, 2, 0x250)).max(0.3);
        // How far the country has its own shape rather than home's.
        let own = if self.open { 1.0 } else { smoothstep(HOME_SHAPE.0, HOME_SHAPE.1 + wander, from_home) };
        Site {
            sea,
            range: varied * STEEP_RANGE * range,
            steep: varied * (STEEP_PLAIN + STEEP_HILLS * hilly * hilly),
            home: if own < 1.0 {
                // Hollows below the sea are home's business, not the country's.
                let home = home_shape(u, v, s);
                lerp(home, home.max(12.0), smoothstep(48.0, 62.0, from_home))
            } else {
                0.0
            },
            own,
            filled: if self.open { 1.0 } else { smoothstep(HOLLOWS_FILLED.0, HOLLOWS_FILLED.1, from_home) },
            table,
            hills: HILLS_PLAIN + HILLS_HILLS * hilly + HILLS_RANGE * range,
            crags: CRAGS_RANGE * (range * range).min(1.0) + CRAGS_HILLS * hilly * hilly + CRAGS_SCARP * scarp + CRAGS_MASSIF * massif,
        }
    }

    /// Every point of the finished grid, with pockets of sea that never reach the open
    /// sea made land.
    fn sites(&self, at: &[DVec2]) -> Vec<Site> {
        let mut sites = vec![Site::default(); SIDE * SIDE];
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(SIDE);
        let rows = SIDE.div_ceil(threads);
        std::thread::scope(|scope| {
            for (part, sites) in sites.chunks_mut(rows * SIDE).enumerate() {
                scope.spawn(move || {
                    for (i, site) in sites.iter_mut().enumerate() {
                        let at = at[i + part * rows * SIDE];
                        *site = self.site(at.x, at.y);
                    }
                });
            }
        });
        let mut open = vec![false; SIDE * SIDE];
        let mut next: Vec<usize> = (0..SIDE * SIDE)
            .filter(|&i| {
                let (ix, iz) = (i % SIDE, i / SIDE);
                (ix == 0 || iz == 0 || ix == CELLS || iz == CELLS) && sites[i].sea.is_some()
            })
            .collect();
        for &i in &next {
            open[i] = true;
        }
        while let Some(i) = next.pop() {
            for (j, _) in neighbours(i, SIDE) {
                if !open[j] && sites[j].sea.is_some() {
                    open[j] = true;
                    next.push(j);
                }
            }
        }
        for (site, open) in sites.iter_mut().zip(open) {
            if !open {
                site.sea = None;
            }
        }
        sites
    }
}

/// Where a line of the finished grid lies, in metres.
fn ordinate(i: usize) -> f64 {
    -WORLD_HALF + i as f64 * (2.0 * WORLD_HALF / CELLS as f64)
}

/// The bends of the open country, first to last.
fn bends(seed: u32) -> impl DoubleEndedIterator<Item = impl Fn(DVec2) -> DVec2> {
    (0..BENDS.len()).map(move |n| {
        let (size, by) = BENDS[n];
        let noise = move |at: DVec2, what: usize| {
            f64::from(perlin(at.x / (1000.0 * size), at.y / (1000.0 * size), seed ^ (0x7B0 + 2 * n + what) as u32))
        };
        move |at: DVec2| DVec2::new(noise(at, 0), noise(at, 1)) * (1000.0 * by)
    })
}

/// Where each point of the finished grid lies on the ground, in metres.
fn places(seed: u32, open: bool) -> Vec<DVec2> {
    let line = |i: usize| ordinate(i) * if open { MARGIN } else { 1.0 };
    let place = |i: usize| {
        let at = DVec2::new(line(i % SIDE), line(i / SIDE));
        // Out through the bends the way the ground came in, the last undone first.
        let undo = |to: DVec2, bend: &dyn Fn(DVec2) -> DVec2| (0..24).fold(to, |at, _| 0.3 * at + 0.7 * (to - bend(at)));
        if open { bends(seed).rev().fold(at, |at, bend| undo(at, &bend)) } else { at }
    };
    let mut places = vec![DVec2::ZERO; SIDE * SIDE];
    side_by_side(&mut places, place);
    places
}

/// Works out every item from its place in the list, on as many threads as there are.
fn side_by_side<T: Send>(out: &mut [T], work: impl Fn(usize) -> T + Sync) {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let each = out.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        for (part, out) in out.chunks_mut(each).enumerate() {
            let work = &work;
            scope.spawn(move || out.iter_mut().enumerate().for_each(|(i, out)| *out = work(i + part * each)));
        }
    });
}

/// How the open country is bent, worked out beforehand every [`BEND_CELL`] metres.
struct Bend {
    /// For each point how far to the east and south the grid is read, and then the hills.
    by: Vec<[f32; 4]>,
}

const BEND_SIDE: usize = (2.0 * WORLD_HALF / BEND_CELL) as usize + 5;

impl Bend {
    fn new(seed: u32) -> Bend {
        let mut by = vec![[0.0; 4]; BEND_SIDE * BEND_SIDE];
        side_by_side(&mut by, |i| {
            let line = |i: usize| (i as f64 - 2.0) * BEND_CELL - WORLD_HALF;
            let at = DVec2::new(line(i % BEND_SIDE), line(i / BEND_SIDE));
            let grid = bends(seed).fold(at, |at, bend| at + bend(at)) - at;
            let (x, z) = bend(at.x, at.y, seed);
            [grid.x as f32, grid.y as f32, (x - at.x) as f32, (z - at.y) as f32]
        });
        Bend { by }
    }

    /// How far a place is moved for the grid, and for the hills on it: a smooth curve
    /// through the neighbourhood of nine points.
    fn at(&self, x: f64, z: f64) -> [f32; 4] {
        let place = |v: f64| {
            let f = ((v + WORLD_HALF) * (1.0 / BEND_CELL) + 2.5).clamp(1.0, BEND_SIDE as f64 - 1.001);
            let t = (f - f.floor()) as f32;
            (f as usize - 1, [0.5 * (1.0 - t) * (1.0 - t), 0.5 + t * (1.0 - t), 0.5 * t * t])
        };
        let ((ix, cx), (iz, cz)) = (place(x), place(z));
        let mut sum = [0.0f32; 4];
        for (j, cz) in cz.iter().enumerate() {
            let row = &self.by[(iz + j).min(BEND_SIDE - 1) * BEND_SIDE + ix..][..3];
            for (by, cx) in row.iter().zip(&cx) {
                let share = cx * cz;
                sum.iter_mut().zip(by).for_each(|(sum, by)| *sum += share * by);
            }
        }
        sum
    }
}

/// The points round one, and how far each is in steps of the grid.
fn neighbours(i: usize, side: usize) -> impl Iterator<Item = (usize, f32)> {
    const ROUND: [(i32, i32); 8] = [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)];
    let (x, z) = ((i % side) as i32, (i / side) as i32);
    ROUND.into_iter().filter_map(move |(dx, dz)| {
        let (nx, nz) = (x + dx, z + dz);
        let on = 0..side as i32;
        (on.contains(&nx) && on.contains(&nz)).then(|| {
            let far = if dx != 0 && dz != 0 { std::f32::consts::SQRT_2 } else { 1.0 };
            (nz as usize * side + nx as usize, far)
        })
    })
}

/// Which way the water goes over a grid of heights.
struct Flow {
    /// Every land point, each after the one it drains to.
    order: Vec<u32>,
    to: Vec<u32>,
    /// Square kilometres drained through each point.
    area: Vec<f32>,
}

const SEA: u32 = u32::MAX;

/// How far one point is from another, in steps of the grid, given where they all lie. On a
/// grid that is not bent, one or the root of two exactly.
fn apart(at: &[(f32, f32)], i: usize, j: usize) -> f32 {
    let (dx, dz) = (at[i].0 - at[j].0, at[i].1 - at[j].1);
    (dx * dx + dz * dz).sqrt()
}

/// Runs water from every point to the sea. Hollows fill until they spill.
/// `at` is where each point lies, in steps of the grid.
fn drain(sites: &[&Site], at: &[(f32, f32)], heights: &[f32], side: usize, spacing: f32) -> Flow {
    // A height as a whole number that sorts the same way, so that the queue is exact.
    let key = |h: f32| {
        let bits = h.to_bits() as i32;
        bits ^ (((bits >> 31) as u32) >> 1) as i32
    };
    // Across a filled hollow the water wanders by chance, not along the rows of the grid.
    let chance = |i: usize| hash(i as i32, 9, 0x3A7);
    let mut level = heights.to_vec();
    let mut rank = vec![u32::MAX; heights.len()];
    let mut queued = vec![false; heights.len()];
    let mut queue = BinaryHeap::new();
    for (i, site) in sites.iter().enumerate() {
        if site.sea.is_some() {
            queued[i] = true;
            rank[i] = 0;
            queue.push(Reverse((key(level[i]), chance(i), i as u32)));
        }
    }
    let mut to = vec![SEA; heights.len()];
    let mut order = Vec::with_capacity(heights.len());
    while let Some(Reverse((_, _, i))) = queue.pop() {
        let i = i as usize;
        if sites[i].sea.is_none() {
            order.push(i as u32);
            rank[i] = order.len() as u32;
            // Down the steepest way among those the water has already come from.
            let mut best = f32::NEG_INFINITY;
            for (j, _) in neighbours(i, side) {
                let fall = (level[i] - level[j]) / apart(at, i, j);
                if rank[j] < rank[i] && fall > best {
                    best = fall;
                    to[i] = j as u32;
                }
            }
        }
        for (j, _) in neighbours(i, side) {
            if !queued[j] {
                queued[j] = true;
                level[j] = level[j].max(level[i]);
                queue.push(Reverse((key(level[j]), chance(j), j as u32)));
            }
        }
    }
    let mut area = vec![spacing * spacing; heights.len()];
    for &i in order.iter().rev() {
        area[to[i as usize] as usize] += area[i as usize];
    }
    Flow { order, to, area }
}

/// One round: every point stands above the one it drains to by the grade of its stream.
/// `ranges` scales the steepness of mountains, and `keep` is how much of the old height
/// is kept, which stops the streams from swinging about between rounds.
fn grade(sites: &[&Site], at: &[(f32, f32)], heights: &mut [f32], flow: &Flow, spacing: f32, ranges: f32, keep: f32) {
    // How much of the tablelands' rise each point's stream has climbed on its way up from
    // the sea: a stream that leaves one and comes to another does not climb twice.
    let mut climbed = vec![0.0f32; heights.len()];
    for &i in &flow.order {
        let i = i as usize;
        let to = flow.to[i] as usize;
        let site = sites[i];
        climbed[i] = (climbed[to] + (site.table - sites[to].table).max(0.0)).min(1.0);
        if site.own <= 0.0 {
            heights[i] = site.home;
            continue;
        }
        let run = spacing * apart(at, i, to);
        let steep = site.steep + site.range * ranges;
        let graded = heights[to].max(SHORE)
            + run * steep / flow.area[i].sqrt()
            // Up onto a tableland, whatever the size of the stream.
            + TABLELAND_RISE * (climbed[i] - climbed[to]);
        heights[i] = lerp(lerp(site.home, graded, site.own), heights[i], keep);
    }
}

/// Raises hollows to the level they drain at, except where the ground is home's.
fn fill(sites: &[&Site], at: &[(f32, f32)], heights: &mut [f32], side: usize, spacing: f32) -> Flow {
    let flow = drain(sites, at, heights, side, spacing);
    for &i in &flow.order {
        let (i, to) = (i as usize, flow.to[i as usize] as usize);
        heights[i] = heights[i].max(lerp(heights[i], heights[to], sites[i].filled));
    }
    flow
}

/// The height that only `SUMMIT_AREA` stands above.
fn summit(heights: &[f32], spacing: f32) -> f32 {
    let mut heights = heights.to_vec();
    let above = (SUMMIT_AREA / (spacing * spacing)) as usize;
    *heights.select_nth_unstable_by(above, |a, b| b.total_cmp(a)).1
}

/// The finished grid.
pub struct Relief {
    points: Vec<Point>,
    /// None round the old home, where the grid is as straight as it ever was.
    bend: Option<Bend>,
}

/// The country at one point of the grid: its height, and how much the hills and crags too
/// small for the grid add to it, in metres.
#[derive(Clone, Copy, Default, Debug)]
pub struct Point {
    pub height: f32,
    pub hills: f32,
    pub crags: f32,
    /// Whether this is the floor of a river's valley, 0 to 1.
    pub valley: f32,
}

impl Relief {
    /// The country round the old home.
    pub fn new(seed: u32) -> Relief {
        Self::from_plan(&Plan::new(seed, false))
    }

    /// The country with no old home in it.
    pub fn open(seed: u32) -> Relief {
        Self::from_plan(&Plan::new(seed, true))
    }

    fn from_plan(plan: &Plan) -> Relief {
        let seed = plan.seed;
        let places = places(seed, plan.open);
        let sites = plan.sites(&places);
        let fine: Vec<&Site> = sites.iter().collect();
        let coarse_side = CELLS / 2 + 1;
        let coarse: Vec<&Site> =
            (0..coarse_side * coarse_side).map(|i| &sites[(i / coarse_side) * 2 * SIDE + (i % coarse_side) * 2]).collect();
        let step = 2.0 * WORLD_HALF / CELLS as f64 * if plan.open { MARGIN } else { 1.0 };
        let spacing = (step / 1000.0) as f32;
        let in_steps = |step: f64| move |at: &DVec2| ((at.x / step) as f32, (at.y / step) as f32);
        let at: Vec<(f32, f32)> = places.iter().map(in_steps(step)).collect();
        let coarse_at: Vec<(f32, f32)> = (0..coarse_side * coarse_side)
            .map(|i| in_steps(2.0 * step)(&places[(i / coarse_side) * 2 * SIDE + (i % coarse_side) * 2]))
            .collect();

        // From a rough start, let the streams find their ways and the summits their height.
        let mut heights: Vec<f32> = coarse
            .iter()
            .enumerate()
            .map(|(i, site)| {
                let jitter = (hash(i as i32, 5, seed) >> 16) as f32 / 65_536.0;
                site.sea.unwrap_or(lerp(site.home, 60.0 + site.steep + site.range + 25.0 * jitter, site.own))
            })
            .collect();
        let mut ranges = 1.0;
        for round in 0..COARSE_ROUNDS {
            let flow = drain(&coarse, &coarse_at, &heights, coarse_side, spacing * 2.0);
            grade(&coarse, &coarse_at, &mut heights, &flow, spacing * 2.0, ranges, 0.4);
            if round % 4 == 3 {
                ranges = (ranges * plan.summit / summit(&heights, spacing * 2.0)).clamp(0.3, 4.0);
            }
        }

        // The same again, finer.
        let mut heights: Vec<f32> = (0..SIDE * SIDE)
            .map(|i| {
                let (ix, iz) = (i % SIDE, i / SIDE);
                let at = |x: usize, z: usize| heights[z * coarse_side + x];
                let (x0, z0, x1, z1) = (ix / 2, iz / 2, ix.div_ceil(2), iz.div_ceil(2));
                sites[i].sea.unwrap_or(0.25 * (at(x0, z0) + at(x1, z0) + at(x0, z1) + at(x1, z1)).max(SHORE))
            })
            .collect();
        for round in 0..FINE_ROUNDS {
            let flow = drain(&fine, &at, &heights, SIDE, spacing);
            ranges = (ranges * (plan.summit / summit(&heights, spacing)).clamp(0.8, 1.25)).clamp(0.3, 4.0);
            let keep = if round + 1 < FINE_ROUNDS { 0.35 } else { 0.0 };
            grade(&fine, &at, &mut heights, &flow, spacing, ranges, keep);
        }

        for (height, site) in heights.iter_mut().zip(&sites) {
            let over = (*height - PEAKS.0).max(0.0);
            if site.own >= 1.0 && over > 0.0 {
                *height = PEAKS.0 + over / (1.0 + over / PEAKS.1);
            }
        }

        // Near home the ground is part home's, and home's rim would hold the water in. Cut
        // each river its valley through, as deep as it would lie if the ground were the
        // country's alone; then fill whatever hollows are left.
        let given = |i: usize| sites[i].own <= 0.0 || sites[i].sea.is_some();
        let flow = drain(&fine, &at, &heights, SIDE, spacing);
        let mut bed = heights.clone();
        for &i in &flow.order {
            let (i, to) = (i as usize, flow.to[i as usize] as usize);
            if sites[i].own < 1.0 && !given(i) {
                bed[i] = bed[to].max(SHORE) + spacing * STEEP_PLAIN / flow.area[i].sqrt();
                if flow.area[i] > CUT_THROUGH {
                    heights[i] = heights[i].min(bed[i]);
                }
            }
        }
        let flow = fill(&fine, &at, &mut heights, SIDE, spacing);
        let mut plain = vec![false; SIDE * SIDE];
        for &i in &flow.order {
            let (i, to) = (i as usize, flow.to[i as usize] as usize);
            plain[i] |= flow.area[i] > UNBROKEN;
            // A valley that runs corner to corner is dammed between the points beside it:
            // bring the lower of the two down to its floor.
            let (beside, across) = ((i / SIDE) * SIDE + to % SIDE, (to / SIDE) * SIDE + i % SIDE);
            if flow.area[i] > UNBROKEN && beside != i && beside != to {
                let low = if heights[beside] < heights[across] { beside } else { across };
                if !given(low) {
                    heights[low] = heights[low].min((0.5 * (heights[i] + heights[to])).max(SHORE));
                    plain[low] = true;
                }
            }
            if flow.area[i] > FLOOD_PLAIN && !given(i) {
                for (j, _) in neighbours(i, SIDE) {
                    if !given(j) && heights[j] > heights[i] {
                        heights[j] = lerp(heights[i], heights[j], lerp(1.0, FLOOD_PLAIN_RISE, sites[j].filled));
                        plain[j] = true;
                    }
                }
            }
        }

        // The floors by home may have been laid lower than home lets them drain.
        fill(&fine, &at, &mut heights, SIDE, spacing);

        let points = (0..SIDE * SIDE)
            .map(|i| {
                let site = &sites[i];
                if site.sea.is_some() {
                    return Point { height: heights[i], hills: 1.0, crags: 0.0, valley: 0.0 };
                }
                let floor = smoothstep(VALLEY_FLOOR.0.sqrt(), VALLEY_FLOOR.1.sqrt(), flow.area[i].sqrt());
                let shore = neighbours(i, SIDE).any(|(j, _)| sites[j].sea.is_some());
                let floor = if plain[i] { 0.9f32.max(floor) } else { floor };
                let share = (1.0 - 0.97 * floor) * (0.3 + 0.7 * site.own) * if shore { 0.4 } else { 1.0 };
                Point { height: heights[i], hills: site.hills * share, crags: site.crags * share, valley: if plain[i] { 1.0 } else { 0.0 } }
            })
            .collect();
        Relief { points, bend: plan.open.then(|| Bend::new(seed)) }
    }

    /// The open country at a place, in metres, and the place as the hills on it are bent.
    /// The grid's lines are bent with the ground and leave no straight crease in it.
    pub fn open_at(&self, x: f64, z: f64) -> (Point, f64, f64) {
        let [gx, gz, hx, hz] = self.bend.as_ref().map_or([0.0; 4], |bend| bend.at(x, z));
        let grid = |v: f64, by: f32| (v + f64::from(by)) * (1.0 / MARGIN);
        (self.read(grid(x, gx), grid(z, gz), |t| t * t * (3.0 - 2.0 * t)), x + f64::from(hx), z + f64::from(hz))
    }

    /// The country at a place, in metres. Heights follow a smooth curve through the grid's
    /// points; beyond the edge of the map the edge goes on.
    pub fn at(&self, u: f64, v: f64) -> Point {
        self.read(u, v, |t| t)
    }

    /// `ease` is how what stands on the grid goes from one point to the next.
    fn read(&self, u: f64, v: f64, ease: impl Fn(f32) -> f32) -> Point {
        let place = |v: f64| {
            let f = ((v + WORLD_HALF) * (CELLS as f64 / (2.0 * WORLD_HALF))).clamp(0.0, CELLS as f64 - 1e-6);
            (f as usize, (f - f.floor()) as f32)
        };
        let ((ix, tx), (iz, tz)) = (place(u), place(v));
        let curve = |t: f32| {
            let (t2, t3) = (t * t, t * t * t);
            [
                0.5 * (-t3 + 2.0 * t2 - t),
                0.5 * (3.0 * t3 - 5.0 * t2 + 2.0),
                0.5 * (-3.0 * t3 + 4.0 * t2 + t),
                0.5 * (t3 - t2),
            ]
        };
        let (cx, cz) = (curve(tx), curve(tz));
        let mut height = 0.0;
        for (j, cz) in cz.iter().enumerate() {
            let row = (iz + j).saturating_sub(1).min(CELLS) * SIDE;
            let mut sum = 0.0;
            for (i, cx) in cx.iter().enumerate() {
                sum += cx * self.points[row + (ix + i).saturating_sub(1).min(CELLS)].height;
            }
            height += cz * sum;
        }
        let (tx, tz) = (ease(tx), ease(tz));
        let at = |dx: usize, dz: usize| self.points[(iz + dz) * SIDE + ix + dx];
        let between = |value: fn(&Point) -> f32| {
            lerp(lerp(value(&at(0, 0)), value(&at(1, 0)), tx), lerp(value(&at(0, 1)), value(&at(1, 1)), tx), tz)
        };
        Point { height, hills: between(|p| p.hills), crags: between(|p| p.crags), valley: between(|p| p.valley) }
    }
}

/// The floors of the open country's valleys that drain more than so many square kilometres,
/// each from its head to where it joins another or meets the sea, as the ground has them:
/// for measuring which way valleys run.
pub fn valley_floors(seed: u32, least: f32) -> Vec<Vec<DVec2>> {
    let plan = Plan::new(seed, true);
    let places = places(seed, true);
    let sites = plan.sites(&places);
    let relief = Relief::from_plan(&plan);
    let heights: Vec<f32> = relief.points.iter().map(|p| p.height).collect();
    let step = 2.0 * WORLD_HALF / CELLS as f64 * MARGIN;
    let at: Vec<(f32, f32)> = places.iter().map(|at| ((at.x / step) as f32, (at.y / step) as f32)).collect();
    let flow = drain(&sites.iter().collect::<Vec<_>>(), &at, &heights, SIDE, (step / 1000.0) as f32);
    let on_grid = |i: usize| DVec2::new(ordinate(i % SIDE), ordinate(i / SIDE)) * MARGIN;
    let bend = relief.bend.as_ref().expect("the open country is bent");
    let on_ground = |to: DVec2, near: DVec2| {
        (0..60).fold(near, |at, _| {
            let [x, z, ..] = bend.at(at.x, at.y);
            0.4 * at + 0.6 * (to - DVec2::new(f64::from(x), f64::from(z)))
        })
    };
    let mut joined = vec![false; heights.len()];
    let mut seen = vec![false; heights.len()];
    for &i in &flow.order {
        if flow.area[i as usize] > least && flow.to[i as usize] != SEA {
            joined[flow.to[i as usize] as usize] = true;
        }
    }
    let mut floors = Vec::new();
    for &i in flow.order.iter().rev().filter(|i| flow.area[**i as usize] > least && !joined[**i as usize]) {
        let (mut i, mut floor) = (i as usize, Vec::new());
        while flow.to[i] != SEA {
            let to = flow.to[i] as usize;
            floor.extend((0..8).map(|k| {
                let part = f64::from(k) / 8.0;
                on_ground(on_grid(i).lerp(on_grid(to), part), places[i].lerp(places[to], part))
            }));
            if std::mem::replace(&mut seen[i], true) || seen[to] {
                break;
            }
            i = to;
        }
        floors.push(floor);
    }
    floors
}

type Shared = Arc<OnceLock<Relief>>;
/// A seed, and whether it is the open country.
type Which = (u32, bool);
static MADE: Mutex<Vec<(Which, Shared)>> = Mutex::new(Vec::new());
thread_local! {
    static LAST: RefCell<Option<(Which, Shared)>> = const { RefCell::new(None) };
}

/// Reads a seed's country, `open` or round the old home, making it the first time anyone asks (about a second of work)
/// and remembering it after. A country is wholly given by its seed, so this is only a
/// saving of time.
pub fn with<R>(seed: u32, open: bool, read: impl FnOnce(&Relief) -> R) -> R {
    let which = (seed, open);
    LAST.with_borrow_mut(|last| {
        if last.as_ref().is_none_or(|(kept, _)| *kept != which) {
            let mut made = MADE.lock().unwrap_or_else(|broken| broken.into_inner());
            let at = made.iter().position(|(kept, _)| *kept == which);
            let entry = at.map_or_else(|| (which, Shared::default()), |at| made.remove(at));
            made.push(entry.clone());
            if made.len() > KEPT {
                made.remove(0);
            }
            *last = Some(entry);
        }
        let (_, shared) = last.as_ref().expect("just put there");
        read(shared.get_or_init(|| if open { Relief::open(seed) } else { Relief::new(seed) }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::noise::Generator;

    const SEEDS: [u32; 3] = [1870, 7, 42];

    /// Heights over the whole map, `side` by `side`, from the north-west corner.
    fn survey(seed: u32, side: usize) -> Vec<f32> {
        let land = Generator { seed };
        let step = 2.0 * WORLD_HALF / side as f64;
        let at = |i: usize| -WORLD_HALF + (i as f64 + 0.5) * step;
        (0..side * side).map(|i| land.height(at(i % side), at(i / side))).collect()
    }

    #[test]
    fn a_seed_always_makes_the_same_country() {
        let (a, b) = (Relief::new(7), Relief::new(7));
        assert!(a.points.iter().zip(&b.points).all(|(a, b)| a.height.to_bits() == b.height.to_bits()));
        let land = Generator { seed: 7 };
        let before = land.height(300_000.0, -200_000.0);
        Generator { seed: 8 }.height(300_000.0, -200_000.0);
        assert_eq!(before, land.height(300_000.0, -200_000.0));
    }

    #[test]
    fn every_country_has_a_coast_high_mountains_and_mostly_land() {
        for seed in SEEDS {
            let heights = survey(seed, 512);
            let share = |f: &dyn Fn(f32) -> bool| heights.iter().filter(|h| f(**h)).count() as f32 / heights.len() as f32;
            let sea = share(&|h| h < 0.0);
            assert!((0.08..0.45).contains(&sea), "seed {seed}: {sea} sea");
            let top = heights.iter().copied().fold(0.0, f32::max);
            assert!((2_100.0..3_800.0).contains(&top), "seed {seed}: highest {top}");
            assert!(share(&|h| h > 1000.0) > 0.005, "seed {seed}");
            // At least two sides of the map are mostly land.
            let side = 512;
            let wet = |f: &dyn Fn(usize) -> usize| (0..side).filter(|k| heights[f(*k)] < 0.0).count() > side / 2;
            let sides = [wet(&|k| k), wet(&|k| (side - 1) * side + k), wet(&|k| k * side), wet(&|k| k * side + side - 1)];
            assert!((1..=2).contains(&sides.iter().filter(|w| **w).count()), "seed {seed}: {sides:?}");
        }
    }

    /// Clear of home the grid itself has no hollow at all: from any point there is a way
    /// to the sea or to home that never climbs. The open country has none anywhere.
    #[test]
    fn the_large_shape_drains() {
        for (seed, open) in SEEDS.iter().flat_map(|seed| [(*seed, false), (*seed, true)]) {
            let plan = Plan::new(seed, open);
            let places = places(seed, open);
            let sites = plan.sites(&places);
            let at: Vec<(f32, f32)> = places.iter().map(|at| ((at.x / 2048.0) as f32, (at.y / 2048.0) as f32)).collect();
            let relief = Relief::from_plan(&plan);
            let heights: Vec<f32> = relief.points.iter().map(|p| p.height).collect();
            let flow = drain(&sites.iter().collect::<Vec<_>>(), &at, &heights, SIDE, 2.048);
            let mut level = heights.clone();
            let (mut looked, mut deep) = (0, 0);
            for &i in &flow.order {
                let (i, to) = (i as usize, flow.to[i as usize] as usize);
                // What reaches home is home's to deal with.
                if sites[i].filled >= 1.0 {
                    level[i] = level[i].max(level[to]);
                    looked += 1;
                    deep += usize::from(level[i] > heights[i] + 0.01);
                }
            }
            assert_eq!(deep, 0, "seed {seed}, open {open}: {deep} points of the grid lie in hollows");
            assert!(!open || looked == flow.order.len());
        }
    }

    /// The two countries of a seed are one plan: the same coast, the same high country, and
    /// ground much alike far out. But no water runs through the old home, and it does run
    /// through the open middle, so the rivers below it stand at other levels; the open
    /// ground is not the other's to the bit even there.
    #[test]
    fn the_open_country_is_the_same_country_without_the_old_home() {
        for seed in SEEDS {
            let land = Generator { seed };
            let (mut far, mut coast, mut alike) = (0, 0, 0);
            for k in 0..64 * 64 {
                let at = |i: i32| (f64::from(i) - 31.5) * 16_000.0;
                let (x, z) = (at(k % 64), at(k / 64));
                let (old, open) = (land.height(x, z), land.open_height(x, z));
                let out = x.hypot(z);
                if out < HOME {
                    assert_ne!(old.to_bits(), open.to_bits(), "seed {seed} at {x} {z}");
                    assert!(open > 0.0, "seed {seed}: sea in the middle at {x} {z}");
                }
                if out > 200_000.0 {
                    far += 1;
                    coast += usize::from((old < 0.0) != (open < 0.0));
                    alike += usize::from((old - open).abs() < 100.0);
                }
            }
            assert!(coast * 100 < far, "seed {seed}: {coast} of {far} are sea in only one");
            assert!(alike * 100 > far * 60, "seed {seed}: only {alike} of {far} are alike");
        }
    }

    /// The hand-over from home to the country is no steeper than home itself is.
    #[test]
    fn there_is_no_step_where_home_ends() {
        for seed in SEEDS {
            let land = Generator { seed };
            // The slope that one place in a thousand along rays from home is steeper than.
            let steep = |from: f64, to: f64| {
                let mut slopes = Vec::new();
                for ray in 0..160 {
                    let (dx, dz) = direction(ray as f32 / 160.0);
                    let at = |r: f64| land.height(f64::from(dx) * r, f64::from(dz) * r);
                    let mut r = from;
                    while r < to {
                        slopes.push((at(r + 20.0) - at(r)).abs() / 20.0);
                        r += 100.0;
                    }
                }
                slopes.sort_by(f32::total_cmp);
                slopes[slopes.len() * 999 / 1000]
            };
            let home = steep(10_000.0, 47_900.0);
            for (from, to) in [(47_900.0, 60_000.0), (60_000.0, 80_000.0), (80_000.0, 120_000.0)] {
                let over = steep(from, to);
                assert!(over < home * 1.2, "seed {seed}, from {from} m: {over} against {home}");
            }
        }
    }

    /// The open country's grid is bent and nowhere folded over or crushed, or two places
    /// would be one, and a valley would run into itself.
    #[test]
    fn the_bends_fold_nothing_over() {
        for seed in SEEDS {
            let bend = Bend::new(seed);
            let on_grid = |x: f64, z: f64| {
                let [gx, gz, ..] = bend.at(x, z);
                DVec2::new(x + f64::from(gx), z + f64::from(gz))
            };
            let mut areas = Vec::new();
            for k in 0..500 * 500 {
                let (x, z) = (f64::from(k % 500 - 250) * 2_090.0, f64::from(k / 500 - 250) * 2_090.0);
                let here = on_grid(x, z);
                areas.push((on_grid(x + 200.0, z) - here).perp_dot(on_grid(x, z + 200.0) - here) / 40_000.0);
            }
            areas.sort_by(f64::total_cmp);
            eprintln!("seed {seed}: least {:.2}, 1% {:.2}, half {:.2}, 99% {:.2}, most {:.2}", areas[0], areas[2_500], areas[125_000], areas[247_500], areas[249_999]);
            assert!(areas[0] > 0.02, "seed {seed}: {}", areas[0]);
            // And each point of the grid was put where the ground reads it, or near it.
            let places = places(seed, true);
            let mut off: Vec<f64> = (0..SIDE * SIDE)
                .filter(|i| places[*i].abs().max_element() < WORLD_HALF)
                .map(|i| on_grid(places[i].x, places[i].y).distance(DVec2::new(ordinate(i % SIDE), ordinate(i / SIDE)) * MARGIN))
                .collect();
            off.sort_by(f64::total_cmp);
            eprintln!("  points off by {:.0} m, half; {:.0} m, 99%; {:.0} m at most", off[off.len() / 2], off[off.len() * 99 / 100], off[off.len() - 1]);
            assert!(off[off.len() * 99 / 100] < 400.0, "seed {seed}");
        }
    }
}
