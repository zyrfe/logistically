//! Rivers and lakes cut into the fine ground.
//!
//! Whoever surveys a country's water does it on a coarse grid, so its rivers lie near the
//! valleys rather than in them and stand metres off the ground. [`Watercourses::fit`] takes
//! such a survey as plain data ([`SurveyedRiver`], [`SurveyedLake`]), leads each river
//! through the lowest ground near its surveyed line, gives it banks and a bed that never
//! rise downstream, and draws each lake's shore where the ground meets its level.
//!
//! [`crate::Terrain`] then asks [`Watercourses::carve`] of every height it makes: a flat bed
//! between banks, a flood plain beside a wide river, and valley sides up to the ground as
//! it was. Away from water the height is handed back as it came, to the bit.
//!
//! All of it follows from the seed and the survey, so none of it is saved.
use crate::noise::{Generator, smoothstep};
use glam::DVec2;
use logistically_core::SEA_LEVEL;

mod lakes;
pub use lakes::Lake;
mod thread;

/// Every number that shapes a channel or its valley. Metres unless said otherwise.
pub mod tuning {
    /// Side of the squares a river finds its way over.
    pub const STEP: f64 = 64.0;
    /// The lines of the squares are bent: the size of each bend and how far it moves them.
    pub const CELL_BENDS: [(f64, f64); 3] = [(2_600.0, 600.0), (1_000.0, 230.0), (420.0, 95.0)];
    /// How far it may leave its surveyed line, and how far from the surveyed end of the
    /// line it may meet the sea, a lake or a greater river.
    pub const STRAY: f64 = 900.0;
    pub const STRAY_AT_END: f64 = 1_600.0;
    /// Metres of ground above the river's level, and below it, that are as bad as going
    /// the same distance again.
    pub const CLIMB: f32 = 5.0;
    pub const DIP: f32 = 10.0;
    /// Times the way is found, each with the levels of the last.
    pub const ROUNDS: usize = 2;
    /// How much farther than it is the worst ground counts by chance alone, and over how
    /// many metres that chance changes, with so many of the river's widths more: what makes
    /// a river wind where the ground is flat.
    pub const WINDS: f32 = 1.2;
    pub const WINDS_OVER: f64 = 330.0;
    pub const WINDS_WIDTHS: f64 = 8.0;
    /// What a step into another river's bed counts as, in metres of going.
    pub const ANOTHERS_BED: f32 = 4_000.0;
    /// Points along the finished line are this far apart, and this share of the river's
    /// width more, up to the last.
    pub const SPACING: (f64, f64, f64) = (60.0, 0.35, 160.0);
    /// The finished line swings to either side by up to the first and this many widths, but
    /// no more than the third, over these metres and widths, wherever the ground lets it:
    /// where it stands no more than `SWING_CLIMB` metres higher.
    pub const SWING: (f64, f64, f64) = (45.0, 1.1, 300.0);
    pub const SWING_OVER: (f64, f64) = (260.0, 9.0);
    pub const SWING_CLIMB: f32 = 1.5;
    /// The share of a river's points that lie below its banks where the ground goes up and
    /// down along it: hollows are silted up and rises cut through. Low, so that most of
    /// the work is cutting.
    pub const SILTED: f32 = 0.2;
    /// Banks are silted up no higher than this above the ground: rather than cross a deeper
    /// hollow on a dam of its own a river is cut lower from there down.
    pub const PROUD: f32 = 3.0;
    /// Times the fall of the banks is evened out between each point and its neighbours.
    pub const EVEN_OUT: usize = 24;
    /// A river's last reach before the sea, this many widths long, grows this many times as
    /// wide and as shallow as this; and it goes on over the sea's bed, no farther than so
    /// many metres and widths, until that is well below its own.
    pub const MOUTH_OVER: f64 = 5.0;
    pub const MOUTH_WIDENS: f32 = 2.2;
    pub const MOUTH_DEPTH: f32 = 1.5;
    pub const MOUTH_OUT: (f64, f64) = (300.0, 4.0);
    /// How steeply a river comes down to whatever it runs into, rise over run, and over how
    /// many metres that grows by one in one: gently where they meet, but a mountain stream
    /// may tumble a little way above.
    pub const JOINS_AT: f32 = 0.02;
    pub const JOINS_STEEPER: f32 = 2_000.0;
    /// A survey may set a spring behind a crest it was too coarse to see. A river that would
    /// have to be cut deeper than the first, or dammed up higher than it, within so many
    /// metres of its spring rises on the near side of the crest instead, short of anything
    /// that joins it.
    pub const CREST: f32 = 12.0;
    pub const HEAD: f64 = 8_000.0;
    /// Cuts deeper than this are counted as gorges.
    pub const GORGE: f32 = 40.0;

    /// No channel is narrower than this, so that ground sampled every two metres shows it.
    pub const NARROWEST: f32 = 6.0;
    /// Rise over run of a bank under water; steeper where the channel is too narrow.
    pub const BANK: f32 = 0.5;
    /// The most of half the width the banks may take.
    pub const BANK_SHARE: f32 = 0.6;
    /// A flood plain reaches this many widths past each bank for what the river is wider
    /// than `PLAIN_FROM`, besides `PLAIN_LEAST`, and at most `PLAIN_MOST`.
    pub const PLAIN: f32 = 2.5;
    pub const PLAIN_FROM: f32 = 30.0;
    pub const PLAIN_LEAST: f32 = 6.0;
    pub const PLAIN_MOST: f32 = 700.0;
    /// It narrows to `PLAIN_LEAST` where the river is cut between these depths.
    pub const PLAIN_SHUT: (f32, f32) = (5.0, 20.0);
    /// How far the plain may stand above and below the banks, and how fast it gets there.
    pub const PLAIN_ROUGH: f32 = 0.5;
    pub const PLAIN_SLOPE: f32 = 0.02;
    /// Past the plain the ground is held under a valley side of this slope, eased in over
    /// about `EASE` and a share of the plain's width, which steepens without end toward `REACH`; and over a bank of silt that
    /// falls away likewise. Both reach this many metres farther for each metre the river
    /// is cut or silted up, to `REACH_MOST`, and are steep enough to be done in about the
    /// share `REACH_USED` of that.
    pub const SIDE: f32 = 0.3;
    pub const SIDE_STEEPENS: f32 = 50.0;
    pub const SILT: f32 = 0.04;
    pub const SILT_STEEPENS: f32 = 15.0;
    pub const EASE: f32 = 30.0;
    pub const EASE_PLAIN: f32 = 0.15;
    pub const REACH: f32 = 320.0;
    pub const REACH_MORE: f32 = 4.0;
    pub const REACH_MOST: f32 = 1_000.0;
    pub const REACH_USED: f32 = 0.7;
    /// Parts of a river's line up to this much farther off than the nearest, and this share
    /// more, have a say in its valley's section at a place.
    pub const BLEND: (f32, f32) = (12.0, 0.25);
    /// Ground is silted up only where it stands above the sea, wholly from this height.
    pub const SILT_ABOVE_SEA: f32 = 2.0;

    /// How finely the ground is looked at to draw a lake's shore, and at how many places at
    /// the most.
    pub const SHORE_CELL: f64 = 64.0;
    pub const SHORE_CELLS: f64 = 1_000_000.0;
    /// How far out from its shore the ground is held above a lake.
    pub const LAKE_BANK: f32 = 40.0;
    /// A lake that the fine ground would let out stands behind a bar no higher than this
    /// above where the ground lets it out; it is lowered if it was surveyed higher. The bar
    /// lies about so far outside the surveyed shore, give or take the second, wandering
    /// over the third; and falls away outward by this slope.
    pub const BAR: f32 = 10.0;
    pub const BAR_OUT: (f64, f64, f64) = (60.0, 420.0, 1_100.0);
    pub const BAR_SLOPE: f32 = 0.06;
    /// How steeply a lake's bed goes down from the shore at least, and to what depth that
    /// is insisted on. The ground may lie deeper.
    pub const LAKE_BED: f32 = 0.03;
    pub const LAKE_DEPTH: f32 = 3.0;

    /// Track must stand this far above a river's or a lake's usual water. That it should also
    /// clear the flood is advice: see [`crate::Practice::flood_clearance`].
    pub const LEAST_CLEAR: f32 = 0.5;

    /// Side of the squares by which rivers and shores are looked up.
    pub const LOOKUP: f64 = 512.0;
}
use tuning::*;

/// One point of a surveyed river's centre line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurveyedPoint {
    pub at: DVec2,
    /// The top of the banks, metres above the sea.
    pub bank: f32,
    /// Metres across between the banks.
    pub width: f32,
    /// Metres from the bed to the top of the banks, and from the bed to the water as it
    /// usually stands when there is any.
    pub depth: f32,
    pub usual: f32,
}

/// Where a river ends. Rivers and lakes are named by their places in the survey.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RiverMouth {
    Sea,
    River(usize),
    Lake(usize),
    /// Off the map, or into the ground.
    Nowhere,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SurveyedRiver {
    /// Source first; at least two.
    pub points: Vec<SurveyedPoint>,
    /// The lake it flows out of, if any.
    pub from: Option<usize>,
    pub mouth: RiverMouth,
    /// Whether its bed is dry for part of the year.
    pub seasonal: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LakeWater {
    Fresh,
    Salt,
    /// Water for part of the year.
    Seasonal,
    /// A salt pan: never water.
    Pan,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SurveyedLake {
    pub level: f32,
    pub water: LakeWater,
    /// The shore as closed rings, the last point joining the first: the outer one, then
    /// any islands.
    pub shore: Vec<Vec<DVec2>>,
}

/// One point of a river as it is cut into the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RiverPoint {
    pub at: DVec2,
    /// Metres from the source.
    pub along: f64,
    /// Metres from the source down the surveyed line, at the like place on it.
    pub surveyed: f64,
    /// Heights above the sea: the top of the banks, the water as it usually stands, the bed.
    /// None of them ever rises downstream, but for the bed as a river comes to the sea.
    pub bank: f32,
    pub surface: f32,
    pub bed: f32,
    pub width: f32,
    /// Metres from the centre line to the end of the flood plain.
    pub plain: f32,
    /// How high the ground stood before the river was cut.
    pub ground: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct River {
    pub points: Vec<RiverPoint>,
    pub from: Option<usize>,
    pub mouth: RiverMouth,
    pub seasonal: bool,
}

/// What a stretch of water is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaterKind {
    Sea,
    /// A river and its place in [`Watercourses::rivers`].
    River(usize),
    /// A lake and its place in [`Watercourses::lakes`].
    Lake(usize),
}

/// The water over a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Water {
    /// How high it usually stands, metres above the sea, and how deep it is there.
    pub surface: f32,
    pub depth: f32,
    /// How high it stands when it fills its banks.
    pub flood: f32,
    pub kind: WaterKind,
    pub flowing: bool,
    /// Whether it is gone for part of the year.
    pub seasonal: bool,
}

/// A stretch of river between two of its points.
#[derive(Clone, Copy, Debug)]
struct Reach {
    from: DVec2,
    run: (f32, f32),
    /// One over the square of its length.
    over: f32,
    bank: (f32, f32),
    surface: (f32, f32),
    bed: (f32, f32),
    half: (f32, f32),
    plain: (f32, f32),
    /// How far past the plain its valley reaches, and the slopes of its sides and of silt.
    far: (f32, f32),
    side: (f32, f32),
    silt: (f32, f32),
    long: f32,
    /// It is listed for every place this near it, and has no say beyond.
    says: f32,
    river: u32,
}

/// What a river's valley is like across.
#[derive(Clone, Copy, Default)]
struct Section {
    bank: f32,
    bed: f32,
    half: f32,
    plain: f32,
    far: f32,
    side: f32,
    silt: f32,
}

/// How far a point is from a stretch, and how far down it the nearest place is, 0 to 1.
fn nearest(at: DVec2, from: DVec2, run: (f32, f32), over: f32) -> (f32, f32) {
    let (x, z) = ((at.x - from.x) as f32, (at.y - from.y) as f32);
    let t = ((x * run.0 + z * run.1) * over).clamp(0.0, 1.0);
    let (dx, dz) = (x - run.0 * t, z - run.1 * t);
    ((dx * dx + dz * dz).sqrt(), t)
}

fn part(range: (f32, f32), t: f32) -> f32 {
    range.0 + (range.1 - range.0) * t
}

/// How far above its foot a valley side may stand so many metres past the plain; and how
/// far below it silt may lie. Both grow without end toward `far`, so the ground beyond is
/// met without a step whatever its height.
fn side(past: f32, slope: f32, far: f32, ease: f32) -> f32 {
    away(past, slope, far, ease, SIDE_STEEPENS)
}

fn silt(past: f32, slope: f32, far: f32, ease: f32) -> f32 {
    away(past, slope, far, ease, SILT_STEEPENS)
}

fn away(past: f32, slope: f32, far: f32, ease: f32, steepens: f32) -> f32 {
    if past >= far {
        return f32::INFINITY;
    }
    let share = past / far;
    slope * past * past / (past + ease) + steepens * share * share * share / (1.0 - share)
}

/// Square by square over the whole map, which stretches and shores can matter there.
#[derive(Clone, Debug, Default)]
struct Lookup {
    side: i32,
    /// Where each square's list starts; one more than there are squares.
    starts: Vec<u32>,
    lists: Vec<u32>,
}

impl Lookup {
    /// `boxes` gives for each thing, in order, the places it lies between and how near a
    /// square must be to them to list it.
    fn new(half: f64, things: &[(DVec2, DVec2, f64)]) -> Lookup {
        let side = (2.0 * half / LOOKUP).ceil() as i32;
        let each = |place: &mut dyn FnMut(usize, u32)| {
            for (n, (a, b, reach)) in things.iter().enumerate() {
                let index = |v: f64| (((v + half) / LOOKUP).floor() as i32).clamp(0, side - 1);
                let (low, high) = (a.min(*b) - DVec2::splat(*reach), a.max(*b) + DVec2::splat(*reach));
                let run = *b - *a;
                let over = 1.0 / run.length_squared().max(1e-9);
                for z in index(low.y)..=index(high.y) {
                    for x in index(low.x)..=index(high.x) {
                        let middle = (DVec2::new(f64::from(x), f64::from(z)) + 0.5) * LOOKUP - half;
                        let t = ((middle - *a).dot(run) * over).clamp(0.0, 1.0);
                        // Half a square's diagonal more than the reach.
                        if middle.distance(*a + run * t) <= reach + 0.7072 * LOOKUP {
                            place((z * side + x) as usize, n as u32);
                        }
                    }
                }
            }
        };
        let mut starts = vec![0u32; (side as usize).pow(2) + 1];
        each(&mut |square, _| starts[square + 1] += 1);
        for i in 1..starts.len() {
            starts[i] += starts[i - 1];
        }
        let mut next = starts.clone();
        let mut lists = vec![0; starts[starts.len() - 1] as usize];
        each(&mut |square, n| {
            lists[next[square] as usize] = n;
            next[square] += 1;
        });
        Lookup { side, starts, lists }
    }

    fn square(&self, half: f64, x: f64, z: f64) -> Option<usize> {
        let (i, j) = ((x + half) * (1.0 / LOOKUP), (z + half) * (1.0 / LOOKUP));
        let on = 0.0..f64::from(self.side);
        (on.contains(&i) && on.contains(&j)).then(|| j as usize * self.side as usize + i as usize)
    }

    fn list(&self, square: usize) -> &[u32] {
        &self.lists[self.starts[square] as usize..self.starts[square + 1] as usize]
    }
}

/// A country's rivers and lakes, fitted to its ground.
#[derive(Clone, Debug)]
pub struct Watercourses {
    seed: u32,
    half: f64,
    rivers: Vec<River>,
    lakes: Vec<Lake>,
    reaches: Vec<Reach>,
    lookup: Lookup,
    shores: Vec<lakes::Shore>,
    shore_lookup: Lookup,
    /// The lake each square's middle is in, for the squares that have any shore or lie
    /// inside one, sorted by square.
    inside: Vec<(u32, u32)>,
}

impl Watercourses {
    /// Fits a survey of the open country of `seed` ([`crate::Terrain::open`]) to its ground.
    /// The same seed and survey always give the same rivers. `half` is half the map's side.
    pub fn fit(seed: u32, half: f64, rivers: &[SurveyedRiver], lakes: &[SurveyedLake]) -> Watercourses {
        let ground = Generator { seed };
        let height = |at: DVec2| ground.open_height(at.x, at.y);
        Self::fit_to(&height, seed, half, rivers, lakes)
    }

    /// The same over any ground, for tests.
    pub(crate) fn fit_to(
        height: &(dyn Fn(DVec2) -> f32 + Sync),
        seed: u32,
        half: f64,
        rivers: &[SurveyedRiver],
        lakes: &[SurveyedLake],
    ) -> Watercourses {
        let lakes: Vec<Lake> = lakes.iter().map(|lake| Lake::fit(height, seed, lake)).collect();
        let rivers = thread::fit(height, seed, half, rivers, &lakes);

        let mut reaches = Vec::with_capacity(rivers.iter().map(|r| r.points.len()).sum());
        for (n, river) in rivers.iter().enumerate() {
            let worked = worked(river);
            for (k, pair) in river.points.windows(2).enumerate() {
                let (a, b) = (&pair[0], &pair[1]);
                let run = b.at - a.at;
                let far = |k: usize| (REACH + REACH_MORE * worked[k]).min(REACH_MOST);
                let slope = |k: usize, own: f32| own.max(worked[k] / (REACH_USED * far(k)));
                let half_width = |p: &RiverPoint| 0.5 * p.width.max(NARROWEST);
                reaches.push(Reach {
                    from: a.at,
                    run: (run.x as f32, run.y as f32),
                    over: (1.0 / run.length_squared().max(1e-6)) as f32,
                    bank: (a.bank, b.bank),
                    surface: (a.surface, b.surface),
                    bed: (a.bed, b.bed),
                    half: (half_width(a), half_width(b)),
                    plain: (a.plain, b.plain),
                    far: (far(k), far(k + 1)),
                    side: (slope(k, SIDE), slope(k + 1, SIDE)),
                    silt: (slope(k, SILT), slope(k + 1, SILT)),
                    long: run.length() as f32,
                    says: a.plain.max(b.plain) + far(k).max(far(k + 1)),
                    river: n as u32,
                });
            }
        }
        let boxes: Vec<_> = reaches
            .iter()
            .map(|r| {
                let to = r.from + DVec2::new(f64::from(r.run.0), f64::from(r.run.1));
                (r.from, to, f64::from(r.says))
            })
            .collect();
        let lookup = Lookup::new(half, &boxes);

        let shores: Vec<lakes::Shore> = lakes.iter().enumerate().flat_map(|(n, lake)| lake.shores(n as u32)).collect();
        let boxes: Vec<_> = shores.iter().map(|s| (s.from, s.to(), f64::from(LAKE_BANK + REACH))).collect();
        let shore_lookup = Lookup::new(half, &boxes);
        let mut inside = Vec::new();
        for (n, lake) in lakes.iter().enumerate() {
            let index = |v: f64| (((v + half) / LOOKUP).floor() as i32).clamp(0, shore_lookup.side - 1);
            for z in index(lake.low.y)..=index(lake.high.y) {
                for x in index(lake.low.x)..=index(lake.high.x) {
                    let middle = (DVec2::new(f64::from(x), f64::from(z)) + 0.5) * LOOKUP - half;
                    if lake.holds(middle) {
                        inside.push(((z * shore_lookup.side + x) as u32, n as u32));
                    }
                }
            }
        }
        inside.sort_unstable();
        Watercourses { seed, half, rivers, lakes, reaches, lookup, shores, shore_lookup, inside }
    }

    /// The seed of the ground these were fitted to.
    pub fn seed(&self) -> u32 {
        self.seed
    }

    /// In the order they were surveyed.
    pub fn rivers(&self) -> &[River] {
        &self.rivers
    }

    /// In the order they were surveyed.
    pub fn lakes(&self) -> &[Lake] {
        &self.lakes
    }

    /// The height of the ground at a place once the rivers and lakes are cut, given what it
    /// was before.
    pub fn carve(&self, x: f64, z: f64, ground: f32) -> f32 {
        let Some(square) = self.lookup.square(self.half, x, z) else { return ground };
        let reaches = self.lookup.list(square);
        let mut height = ground;
        let mut channel = f32::INFINITY;
        let at = DVec2::new(x, z);
        if !reaches.is_empty() {
            let (mut floor, mut roof) = (f32::NEG_INFINITY, f32::INFINITY);
            // The list goes river by river. Each has one cross-section here.
            for reaches in reaches.chunk_by(|a, b| self.reaches[*a as usize].river == self.reaches[*b as usize].river) {
                let Some((off, round, here)) = self.section(at, reaches) else { continue };
                // The corners come back where the valley's reach ends, or it would end in a step.
                let share = ((off - here.plain) / here.far).clamp(0.0, 1.0);
                let past = (round + (off - round) * share * share - here.plain).max(0.0);
                let ease = EASE + EASE_PLAIN * here.plain;
                let rough = ((off - here.half).max(0.0) * PLAIN_SLOPE).min(PLAIN_ROUGH);
                roof = roof.min(here.bank + rough + side(past, here.side, here.far, ease));
                floor = floor.max(here.bank - rough - silt(past, here.silt, here.far, ease));
                if off < here.half + REACH {
                    let slope = ((here.bank - here.bed) / (BANK_SHARE * here.half)).max(BANK);
                    let past = off - here.half;
                    let steeper = if past > 0.0 { past * SIDE_STEEPENS / (REACH - past) } else { 0.0 };
                    channel = channel.min((here.bank + past * slope + steeper).max(here.bed));
                }
            }
            // Cutting wins over silt where two rivers want different things.
            if floor > height {
                height += (floor - height) * smoothstep(SEA_LEVEL, SEA_LEVEL + SILT_ABOVE_SEA, height);
            }
            height = height.min(roof);
        }
        if !self.lakes.is_empty() {
            height = self.carve_lakes(square, at, height);
        }
        height.min(channel)
    }

    /// A river's cross-section at a place, from those of its stretches that are listed there;
    /// how far off its line is; and the same without the corners of the line. The section is
    /// a mean along the line, the nearest of it counting the most and what is farther off
    /// than [`BLEND`] allows not at all, so that a valley's sides sweep along the river: they
    /// neither leap from one part's section to another's within a bend nor show its points.
    fn section(&self, at: DVec2, reaches: &[u32]) -> Option<(f32, f32, Section)> {
        // The square of how far off a stretch is, with the foot of the place on its line.
        let look = |reach: &Reach| {
            let (x, z) = ((at.x - reach.from.x) as f32, (at.y - reach.from.y) as f32);
            let foot = (x * reach.run.0 + z * reach.run.1) * reach.over;
            let t = foot.clamp(0.0, 1.0);
            let (dx, dz) = (x - reach.run.0 * t, z - reach.run.1 * t);
            (dx * dx + dz * dz, t, foot, (x, z))
        };
        let mut best = (f32::INFINITY, 0.0, &self.reaches[*reaches.first()? as usize]);
        for n in reaches {
            let reach = &self.reaches[*n as usize];
            let (off, t, ..) = look(reach);
            if off < best.0 {
                best = (off, t, reach);
            }
        }
        let (off, t, reach) = (best.0.sqrt(), best.1, best.2);
        if off >= part(reach.plain, t) + REACH_MOST {
            return None;
        }
        let within = off + BLEND.0 + BLEND.1 * off;
        let (mut sum, mut all, mut toward) = (Section::default(), 0.0, (0.0, 0.0));
        for reach in reaches.iter().map(|n| &self.reaches[*n as usize]) {
            let (away, _, foot, (x, z)) = look(reach);
            let within = within.min(reach.says);
            if away >= within * within {
                continue;
            }
            // How far to either side of the foot the stretch's line is within reach.
            let (dx, dz) = (x - reach.run.0 * foot, z - reach.run.1 * foot);
            let half = (within * within - dx * dx - dz * dz).max(1e-3).sqrt();
            let ends = |t: f32| ((t - foot) * reach.long / half).clamp(-1.0, 1.0);
            let (a, b) = (ends(0.0), ends(1.0));
            // A part `v` of the way from the foot to where the reach ends counts as
            // `(1 - v^2)^2`. These are the whole of that from `a` to `b`, and of it times `v`.
            let whole = |v: f32| v * (1.0 + v * v * (0.2 * v * v - 2.0 / 3.0));
            let moment = |v: f32| v * v * (0.5 + v * v * (v * v / 6.0 - 0.5));
            let share = whole(b) - whole(a);
            if share <= 1e-6 {
                continue;
            }
            let t = (foot + (moment(b) - moment(a)) / share * half / reach.long).clamp(0.0, 1.0);
            // As it counts over metres, and the less the nearer the place is to being out
            // of reach.
            let share = share * half * (half * half).powi(2);
            all += share;
            toward.0 += share * (reach.run.0 * t - x);
            toward.1 += share * (reach.run.1 * t - z);
            sum.bank += share * part(reach.bank, t);
            sum.bed += share * part(reach.bed, t);
            sum.half += share * part(reach.half, t);
            sum.plain += share * part(reach.plain, t);
            sum.far += share * part(reach.far, t);
            sum.side += share * part(reach.side, t);
            sum.silt += share * part(reach.silt, t);
        }
        if all <= 0.0 {
            return None;
        }
        let over = 1.0 / all;
        let round = (toward.0 * toward.0 + toward.1 * toward.1).sqrt() * over;
        Some((off, round, Section {
            bank: sum.bank * over,
            bed: sum.bed * over,
            half: sum.half * over,
            plain: sum.plain * over,
            far: sum.far * over,
            side: sum.side * over,
            silt: sum.silt * over,
        }))
    }

    /// The water that usually stands or runs over a place where the ground now has this
    /// height. The sea is over any other ground below [`SEA_LEVEL`].
    pub fn water_at(&self, x: f64, z: f64, ground: f32) -> Option<Water> {
        let square = self.lookup.square(self.half, x, z)?;
        let at = DVec2::new(x, z);
        let mut found: Option<Water> = None;
        let river = |n: &u32| self.reaches[*n as usize].river;
        for reaches in self.lookup.list(square).chunk_by(|a, b| river(a) == river(b)) {
            // Each river's own water is that of the nearest place on it.
            let near = reaches.iter().map(|n| {
                let reach = &self.reaches[*n as usize];
                (reach, nearest(at, reach.from, reach.run, reach.over))
            });
            let Some((reach, (off, t))) = near.min_by(|a, b| a.1.0.total_cmp(&b.1.0)) else { continue };
            let half = part(reach.half, t);
            let surface = part(reach.surface, t);
            // Where a river runs out into a greater one, the lower water is the one that is there.
            if off <= half && surface > ground && found.is_none_or(|water| surface < water.surface) {
                found = Some(Water {
                    surface,
                    depth: surface - ground,
                    flood: part(reach.bank, t),
                    kind: WaterKind::River(reach.river as usize),
                    flowing: true,
                    seasonal: self.rivers[reach.river as usize].seasonal,
                });
            }
        }
        if found.is_some() {
            return found;
        }
        let (lake, _) = self.lake_at(square, at).filter(|(_, off)| *off >= 0.0)?;
        let standing = &self.lakes[lake];
        (standing.water != LakeWater::Pan && standing.level > ground).then(|| Water {
            surface: standing.level,
            depth: standing.level - ground,
            flood: standing.level,
            kind: WaterKind::Lake(lake),
            flowing: false,
            seasonal: standing.water == LakeWater::Seasonal,
        })
    }

    /// Whether any river or lake can have changed the ground within `reach` metres of a place.
    pub fn touches(&self, at: DVec2, reach: f64) -> bool {
        let index = |v: f64| (((v + self.half) / LOOKUP).floor() as i32).clamp(0, self.lookup.side - 1);
        (index(at.y - reach)..=index(at.y + reach)).any(|z| {
            (index(at.x - reach)..=index(at.x + reach)).any(|x| {
                let square = (z * self.lookup.side + x) as usize;
                !self.lookup.list(square).is_empty()
                    || !self.shore_lookup.list(square).is_empty()
                    || self.inside.binary_search_by_key(&(square as u32), |i| i.0).is_ok()
            })
        })
    }

    /// The nearest point of a river's centre line within so many metres: which river, and the
    /// river there.
    pub fn nearest_river(&self, at: DVec2, within: f64) -> Option<(usize, RiverPoint)> {
        self.rivers_near(at, within).into_iter().next()
    }

    /// Every river whose centre line comes within so many metres of a place, each at its
    /// nearest point, the nearest first.
    pub fn rivers_near(&self, at: DVec2, within: f64) -> Vec<(usize, RiverPoint)> {
        // For each river how near it comes, and on which stretch and how far down it.
        let mut best: Vec<(u32, f32, u32, f32)> = Vec::new();
        let index = |v: f64| (((v + self.half) / LOOKUP).floor() as i32).clamp(0, self.lookup.side - 1);
        for z in index(at.y - within)..=index(at.y + within) {
            for x in index(at.x - within)..=index(at.x + within) {
                for n in self.lookup.list((z * self.lookup.side + x) as usize) {
                    let reach = &self.reaches[*n as usize];
                    let (off, t) = nearest(at, reach.from, reach.run, reach.over);
                    if f64::from(off) > within {
                        continue;
                    }
                    match best.iter_mut().find(|b| b.0 == reach.river) {
                        // Of two as near, the one further up, whichever square came first.
                        Some(b) if (off, *n) < (b.1, b.2) => *b = (reach.river, off, *n, t),
                        Some(_) => {}
                        None => best.push((reach.river, off, *n, t)),
                    }
                }
            }
        }
        best.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        best.into_iter().map(|(river, _, n, t)| (river as usize, self.on_reach(n as usize, t))).collect()
    }

    /// Where the straight line from one place to another crosses the centre line of a river,
    /// in the order it is met. Where one line ends and another starts on a river just one of
    /// the two meets it.
    pub fn crossings(&self, from: DVec2, to: DVec2) -> Vec<Met> {
        let run = to - from;
        let length = run.length();
        if length <= 0.0 {
            return Vec::new();
        }
        // A square lists every stretch within `REACH` of it, so looks this close miss none.
        let looks = (length / (0.5 * LOOKUP)).ceil() as usize;
        let mut near: Vec<u32> = Vec::new();
        for k in 0..=looks {
            let at = from + run * (k as f64 / looks as f64);
            if let Some(square) = self.lookup.square(self.half, at.x, at.y) {
                near.extend(self.lookup.list(square));
            }
        }
        near.sort_unstable();
        near.dedup();
        let mut out = Vec::new();
        for n in near {
            let reach = &self.reaches[n as usize];
            let down = DVec2::new(f64::from(reach.run.0), f64::from(reach.run.1));
            let (a, b) = (run.perp_dot(reach.from - from), run.perp_dot(reach.from + down - from));
            if (a >= 0.0) == (b >= 0.0) {
                continue;
            }
            // By the side of the stretch that each end is on, which comes out the same for
            // every line with that end; how far along it is met is rounded.
            let side = |end: DVec2| down.perp_dot(end - reach.from) >= 0.0;
            if side(from) == side(to) {
                continue;
            }
            let u = a / (a - b);
            let t = ((reach.from + down * u - from).dot(run) / (length * length)).clamp(0.0, 1.0);
            out.push(Met {
                river: reach.river as usize,
                point: self.on_reach(n as usize, u as f32),
                along: t * length,
                square: (run.perp_dot(down) / (length * down.length())).abs(),
            });
        }
        out.sort_by(|a, b| a.along.total_cmp(&b.along));
        out
    }

    /// The river so far down one of its stretches, 0 to 1.
    fn on_reach(&self, n: usize, t: f32) -> RiverPoint {
        // A river of k points has k - 1 stretches, all together and in their order.
        let river = self.reaches[n].river;
        let first = self.reaches.partition_point(|r| r.river < river);
        let points = &self.rivers[river as usize].points;
        RiverPoint::between(&points[n - first], &points[n - first + 1], t)
    }
}

/// A river met by a straight line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Met {
    /// Which river, and the river there.
    pub river: usize,
    pub point: RiverPoint,
    /// Metres along the line.
    pub along: f64,
    /// 1 where the line crosses squarely, down to 0 where it runs with the river.
    pub square: f64,
}

impl RiverPoint {
    fn between(a: &RiverPoint, b: &RiverPoint, t: f32) -> RiverPoint {
        let far = f64::from(t);
        RiverPoint {
            at: a.at.lerp(b.at, far),
            along: a.along + (b.along - a.along) * far,
            surveyed: a.surveyed + (b.surveyed - a.surveyed) * far,
            bank: part((a.bank, b.bank), t),
            surface: part((a.surface, b.surface), t),
            bed: part((a.bed, b.bed), t),
            width: part((a.width, b.width), t),
            plain: part((a.plain, b.plain), t),
            ground: part((a.ground, b.ground), t),
        }
    }

    /// How deep the river is cut: the ground as it was above the water.
    pub fn cut(&self) -> f32 {
        self.ground - self.surface
    }
}

/// How deep a river is cut or silted up at each of its points, more or less: what its
/// valley's sides have to make good.
fn worked(river: &River) -> Vec<f32> {
    let mut worked: Vec<f32> = river.points.iter().map(|p| (p.ground - p.bank).abs()).collect();
    for _ in 0..12 {
        let old = worked.clone();
        for k in 0..old.len() {
            worked[k] = 0.5 * old[k] + 0.25 * (old[k.saturating_sub(1)] + old[(k + 1).min(old.len() - 1)]);
        }
    }
    worked
}

/// How far a river's flood plain reaches from its centre line.
fn plain(width: f32, cut: f32) -> f32 {
    let more = (PLAIN * (width - PLAIN_FROM).max(0.0)).min(PLAIN_MOST);
    0.5 * width.max(NARROWEST) + PLAIN_LEAST + more * (1.0 - smoothstep(PLAIN_SHUT.0, PLAIN_SHUT.1, cut))
}

#[cfg(test)]
mod tests;
