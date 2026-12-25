//! The country as a road-maker sees it: a grid of points, and what it costs to go from
//! one to the next, or along any line. Every figure of the grid is worked out the first
//! time it is asked for and kept.
//!
//! The grid only finds the way in the large: which valley, which pass, which side of the
//! lake. The line of the road is drawn afterwards, free of it (`course`).
use crate::roads::passage::{Obstacle, Passage, judge};
use crate::roads::{CrossingId, Rules};
use crate::tenure::{Lines, Survey as Layout, Tenure};
use crate::waters::{Crossing, Waters};
use glam::DVec2;
use logistically_core::{Ground, SEA_LEVEL};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap, HashMap};
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::{LazyLock, Mutex};

/// The ways a step is written down; as many again are the same steps from the far end.
/// The first four go to a neighbour. The next four leap two cells, over a river whose bed
/// fills the one between. The last four are a knight's move, so that the way found is not
/// drawn to the eight points of the compass.
const WAYS: [(i32, i32); 12] = [
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (2, 0),
    (2, 2),
    (0, 2),
    (-2, 2),
    (2, 1),
    (1, 2),
    (-1, 2),
    (-2, 1),
];
const LEAPS: std::ops::Range<usize> = 4..8;
/// Room for the ways of one cell.
const ROOM: usize = 16;

const DRY: u8 = 1;
const WET: u8 = 2;

/// A step between two grid points: the point it is written from times sixteen, plus its
/// way.
pub type Step = u32;

/// What going over a piece of ground is like.
#[derive(Clone, Copy, Debug)]
pub struct Going {
    /// Hours it counts for when a road is chosen, water apart.
    pub cost: f64,
    /// Metres a wagon travels for each metre of the line, where the road has to wind to
    /// climb.
    pub winding: f64,
    /// How much slower the going is than on level even ground.
    pub drag: f64,
    /// Too steep or broken for wagons.
    pub hard: bool,
}

/// A step that a road runs along: where on which road, and what it costs by it.
#[derive(Clone, Copy, Debug)]
pub struct OnRoad {
    pub piece: u32,
    /// Metres along the road's line, half way through the step.
    pub along: f64,
    pub cost: f32,
}

/// A bridge, and the step it lets a road take.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bridge {
    pub at: DVec2,
    pub step: Step,
    /// Which of the waters across the step it stands over.
    pub which: u32,
    pub id: CrossingId,
}

/// Spreads the numbers of steps and squares over a table. Quicker than the standard way,
/// which guards against keys chosen to do harm.
#[derive(Clone, Copy, Default)]
pub struct Mix(u64);

impl Hasher for Mix {
    fn finish(&self) -> u64 {
        self.0 ^ self.0 >> 32
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u32(byte as u32);
        }
    }

    fn write_u32(&mut self, n: u32) {
        self.0 = (self.0.rotate_left(5) ^ n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }

    fn write_i32(&mut self, n: i32) {
        self.write_u32(n as u32);
    }
}

pub type Quick<K, V> = HashMap<K, V, BuildHasherDefault<Mix>>;

#[derive(Clone)]
pub struct Survey {
    half: f64,
    cell: f64,
    side: u32,
    height: Vec<f32>,
    /// The lie of the ground, not-a-number until asked for. It is dear to find and nobody
    /// asks it of water.
    rough: Vec<f32>,
    /// How the going varies there for no reason the ground shows, from -1 to 1.
    soft: Vec<f32>,
    /// 0 not looked at, else [`DRY`] or [`WET`].
    wet: Vec<u8>,
    /// Hours for each step, not-a-number until worked out, infinite if it cannot be taken.
    cost: Vec<f32>,
    /// A bit for each step a road runs along, and the particulars of each.
    made: Vec<u16>,
    roads: Quick<Step, OnRoad>,
    /// Wagons a day over each cell and beside it while the roads are being found. Empty
    /// at all other times.
    pub worn: Vec<f32>,
    /// How the land of each cell is held, or not-a-number for the share taken until it is
    /// asked.
    held: Vec<Held>,
    seats: Quick<u32, DVec2>,
    /// Whether a cell's point has been moved.
    moved: Vec<bool>,
    /// Every figure of the grid has been worked out.
    known: bool,
    /// What each step costs a road over new ground, with what those who hold the land make
    /// of it and what is worn off it, while many searches are being made. Empty at all
    /// other times.
    price: Vec<f64>,
    pub bridges: Vec<Bridge>,
}

impl Survey {
    pub fn new(half: f64, rules: &Rules) -> Survey {
        let side = ((2.0 * half / rules.cell).round() as usize).clamp(2, 8192);
        let n = side * side;
        Survey {
            half,
            cell: 2.0 * half / side as f64,
            side: side as u32,
            height: vec![f32::NAN; n],
            rough: vec![f32::NAN; n],
            soft: vec![0.0; n],
            wet: vec![0; n],
            cost: vec![f32::NAN; n * ROOM],
            made: vec![0; n],
            roads: Quick::default(),
            worn: Vec::new(),
            held: vec![UNASKED; n],
            seats: Quick::default(),
            moved: vec![false; n],
            known: false,
            price: Vec::new(),
            bridges: Vec::new(),
        }
    }

    pub fn cell(&self) -> f64 {
        self.cell
    }

    pub fn size(&self) -> usize {
        self.made.len()
    }

    /// Where the grid point of a cell is: the middle of it, or the place that sits there.
    pub fn at(&self, cell: u32) -> DVec2 {
        if self.moved[cell as usize] { self.seats[&cell] } else { self.centre(cell) }
    }

    fn centre(&self, cell: u32) -> DVec2 {
        let (x, z) = (cell % self.side, cell / self.side);
        DVec2::new((x as f64 + 0.5) * self.cell - self.half, (z as f64 + 0.5) * self.cell - self.half)
    }

    pub fn cell_at(&self, at: DVec2) -> Option<u32> {
        let (x, z) = (((at.x + self.half) / self.cell).floor(), ((at.y + self.half) / self.cell).floor());
        let on = |v: f64| v >= 0.0 && v < self.side as f64;
        (on(x) && on(z)).then(|| z as u32 * self.side + x as u32)
    }

    fn offset(&self, cell: u32, dx: i32, dz: i32) -> Option<u32> {
        let (x, z) = ((cell % self.side) as i32 + dx, (cell / self.side) as i32 + dz);
        let on = |v: i32| v >= 0 && v < self.side as i32;
        (on(x) && on(z)).then(|| z as u32 * self.side + x as u32)
    }

    /// Cells whose middle is within `rings` cells of this one, nearest first.
    pub fn around(&self, cell: u32, from: DVec2, rings: i32) -> Vec<u32> {
        let mut found: Vec<(f64, u32)> = Vec::new();
        for dz in -rings..=rings {
            for dx in -rings..=rings {
                if let Some(c) = self.offset(cell, dx, dz) {
                    found.push((self.centre(c).distance_squared(from), c));
                }
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        found.into_iter().map(|f| f.1).collect()
    }

    /// The two cells a step joins, the one it is written from first.
    pub fn ends(&self, step: Step) -> (u32, u32) {
        let (from, way) = (step / ROOM as u32, WAYS[step as usize % ROOM]);
        let to = (from as i64 + way.1 as i64 * self.side as i64 + way.0 as i64) as u32;
        (from, to)
    }

    /// The step between two cells that touch.
    pub fn between(&self, a: u32, b: u32) -> Option<Step> {
        let (a, b) = (a.min(b), a.max(b));
        (0..4).map(|way| a * ROOM as u32 + way).find(|&step| {
            let (dx, dz) = WAYS[step as usize % ROOM];
            self.offset(a, dx, dz) == Some(b)
        })
    }

    /// Moves a grid point to a place that sits in its cell, or next to it.
    pub fn sit(&mut self, cell: u32, at: Option<DVec2>) {
        match at {
            Some(at) => self.seats.insert(cell, at),
            None => self.seats.remove(&cell),
        };
        self.moved[cell as usize] = at.is_some();
        self.height[cell as usize] = f32::NAN;
        self.rough[cell as usize] = f32::NAN;
        self.wet[cell as usize] = 0;
        self.forget_round(cell);
    }

    /// Drops the cost of every step at or across a cell.
    fn forget_round(&mut self, cell: u32) {
        self.lose_track();
        for dz in -2..=2 {
            for dx in -2..=2 {
                if let Some(c) = self.offset(cell, dx, dz) {
                    let first = c as usize * ROOM;
                    self.cost[first..first + ROOM].fill(f32::NAN);
                    self.held[c as usize] = UNASKED;
                }
            }
        }
    }

    /// Some figure of the grid is no longer known.
    fn lose_track(&mut self) {
        self.known = false;
        self.price = Vec::new();
    }

    /// The searching is over for now.
    pub fn rest(&mut self) {
        self.price = Vec::new();
        self.worn = Vec::new();
    }

    /// What a step counts for, given what it would if nobody held the land.
    fn weigh(&self, cost: f32, held: &[Held], step: Step, before_claims: bool, rules: &Rules) -> f64 {
        let cost = cost as f64;
        let holder = |cell: u32| &held[cell as usize];
        if !cost.is_finite() || holder(step / ROOM as u32).barred & (1 << (step as usize % ROOM)) != 0 {
            return f64::INFINITY;
        }
        let (a, b) = self.ends(step);
        if before_claims || (holder(a).taken <= 0.0 && holder(b).taken <= 0.0) {
            return cost;
        }
        let way = self.at(b) - self.at(a);
        cost * (holder(a).habit(way, rules).1 + holder(b).habit(way, rules).1) / 2.0
    }

    pub fn add_bridge(&mut self, bridge: Bridge) {
        self.lose_track();
        self.bridges.push(bridge);
        self.cost[bridge.step as usize] = f32::NAN;
    }

    /// Marks a step as run along by a road. Where two roads share a step the first keeps
    /// it.
    pub fn make(&mut self, step: Step, road: OnRoad) {
        self.made[step as usize / ROOM] |= 1 << (step as usize % ROOM);
        self.roads.entry(step).or_insert(road);
    }

    /// Lets a day's traffic wear a cell, and half as much those round it, so that ways
    /// close to each other are drawn together.
    pub fn wear(&mut self, cell: u32, wagons: f32) {
        for dz in -1..=1 {
            for dx in -1..=1 {
                if let Some(c) = self.offset(cell, dx, dz) {
                    self.worn[c as usize] += if (dx, dz) == (0, 0) { wagons } else { wagons / 2.0 };
                }
            }
        }
    }

    /// Forgets what was said of who holds the land, which changes from year to year.
    pub fn ask_again(&mut self) {
        self.lose_track();
        self.held.fill(UNASKED);
    }

    /// Forgets the road that runs along a step, if it is this one.
    pub fn unmake(&mut self, step: Step, piece: u32) {
        if self.road(step).is_some_and(|r| r.piece == piece) {
            self.made[step as usize / ROOM] &= !(1 << (step as usize % ROOM));
            self.roads.remove(&step);
        }
    }

    /// Forgets every road.
    pub fn clear_roads(&mut self) {
        for step in self.roads.keys() {
            self.made[*step as usize / ROOM] = 0;
        }
        self.roads.clear();
    }

    /// The road that runs along a step.
    pub fn road(&self, step: Step) -> Option<OnRoad> {
        let made = self.made[step as usize / ROOM] & (1 << (step as usize % ROOM)) != 0;
        if made { self.roads.get(&step).copied() } else { None }
    }
}

/// Bearings evenly round the compass that favour none of its eight points, and wavelengths
/// from two thirds to twice the size of a patch, long and short mixed.
static WAVES: LazyLock<[(DVec2, f64); 7]> = LazyLock::new(|| {
    std::array::from_fn(|n| {
        let bearing = DVec2::from_angle((8.0 + 180.0 / 7.0 * n as f64).to_radians());
        (bearing, 1.2_f64.powi((n * 3 % 7) as i32))
    })
});

/// How the going varies on ground that looks the same on the survey: soil, scrub, soft
/// places. From -1 to 1, in patches some kilometres across that lie along no particular
/// bearing. It is what keeps a road over a level plain from being a ruled line.
pub fn patches(at: DVec2, across: f64) -> f64 {
    let mut sum = 0.0;
    for (n, (bearing, long)) in WAVES.iter().enumerate() {
        let wave = across * 0.67 * long;
        sum += (at.dot(*bearing) / wave * std::f64::consts::TAU + 1.9 * (n * n) as f64).sin();
    }
    (sum / 2.7).clamp(-1.0, 1.0)
}

/// How the land of a cell is held.
#[derive(Clone, Copy, Debug)]
struct Held {
    taken: f32,
    laid: Laid,
    /// A bit for each step from here whose bars have been asked for, and one for each that
    /// is barred.
    asked: u16,
    barred: u16,
}

#[derive(Clone, Copy, Debug)]
enum Laid {
    Open,
    /// Ruled, with lines at a bearing and at right angles to it. This turns that bearing to
    /// the first axis.
    Lines(DVec2),
    Irregular,
}

const UNASKED: Held = Held { taken: f32::NAN, laid: Laid::Open, asked: 0, barred: 0 };

impl Held {
    /// What a road in this direction counts for, against one over wild ground, and whether
    /// it would be moved on to the lines of a survey. Along the lines it is no further;
    /// aslant, the way round by the lines is up to 1.41 times as far, and where little
    /// land is taken it is cheaper to cut across.
    fn habit(self, way: DVec2, rules: &Rules) -> (bool, f64) {
        let taken = self.taken as f64;
        if taken <= 0.0 {
            return (false, 1.0);
        }
        match self.laid {
            Laid::Open => (false, 1.0),
            Laid::Irregular => (false, 1.0 + rules.bounds_drag * taken),
            Laid::Lines(turn) => {
                let across = 1.0 + rules.trespass * taken * taken;
                let way = turn.rotate(way.normalize_or_zero());
                let round = (way.x.abs() + way.y.abs()).max(1.0);
                if across > round.max(1.02) { (true, round) } else { (false, across) }
            }
        }
    }
}

/// A survey with the ground and the water to fill it from.
pub struct Land<'a> {
    pub survey: &'a mut Survey,
    pub ground: &'a dyn Ground,
    pub waters: &'a dyn Waters,
    pub tenure: &'a dyn Tenure,
    /// The roads being drawn now are older than any claim to the land: they keep to no
    /// survey's lines.
    pub before_claims: bool,
    /// What new ground counts for now, as a part of what it usually does.
    pub fresh: f64,
    pub rules: &'a Rules,
}

impl Land<'_> {
    pub fn height(&mut self, cell: u32) -> f32 {
        let known = self.survey.height[cell as usize];
        if !known.is_nan() {
            return known;
        }
        let at = self.survey.at(cell);
        let height = self.ground.height(at.x, at.y);
        self.survey.height[cell as usize] = height;
        height
    }

    /// How rough a cell is; how soft is found with it.
    pub fn rough(&mut self, cell: u32) -> f64 {
        if self.survey.rough[cell as usize].is_nan() {
            let (rough, soft) = lie_of(self.ground, self.survey.at(cell), self.rules);
            (self.survey.rough[cell as usize], self.survey.soft[cell as usize]) = (rough, soft);
        }
        self.survey.rough[cell as usize] as f64
    }

    pub fn is_wet(&mut self, cell: u32) -> bool {
        if self.survey.wet[cell as usize] == 0 {
            let at = self.survey.at(cell);
            let wet = self.waters.is_water(at) || self.height(cell) < SEA_LEVEL;
            self.survey.wet[cell as usize] = if wet { WET } else { DRY };
        }
        self.survey.wet[cell as usize] == WET
    }

    /// Works out all that the price of a step hangs on.
    fn know(&mut self, step: Step) {
        if self.survey.known {
            return;
        }
        let known = self.survey.cost[step as usize];
        let cost = if known.is_nan() {
            let cost = self.span(step).unwrap_or(f64::INFINITY) as f32;
            self.survey.cost[step as usize] = cost;
            cost
        } else {
            known
        };
        if cost.is_finite() && !self.is_barred(step) && !self.before_claims {
            let (a, b) = self.survey.ends(step);
            self.held(a);
            self.held(b);
        }
    }

    /// The survey as it stands, to be read by several searches at once.
    pub fn sight(&self) -> Sight<'_> {
        Sight { survey: self.survey, rules: self.rules, before_claims: self.before_claims, fresh: self.fresh }
    }

    /// Hours a step counts for, before anything off for a road already there: what the
    /// ground makes it, and what those who hold the land do.
    pub fn cost(&mut self, step: Step) -> f64 {
        self.know(step);
        self.sight().cost(step)
    }

    fn is_barred(&mut self, step: Step) -> bool {
        let (cell, bit) = (step as usize / ROOM, 1 << (step as usize % ROOM));
        if self.survey.held[cell].asked & bit == 0 {
            self.survey.held[cell].asked |= bit;
            let (a, b) = self.survey.ends(step);
            if self.tenure.bars(self.survey.at(a), self.survey.at(b)) {
                self.survey.held[cell].barred |= bit;
            }
        }
        self.survey.held[cell].barred & bit != 0
    }

    fn held(&mut self, cell: u32) -> Held {
        let known = self.survey.held[cell as usize];
        if !known.taken.is_nan() {
            return known;
        }
        let held = Held { asked: known.asked, barred: known.barred, ..self.held_at(self.survey.at(cell)) };
        self.survey.held[cell as usize] = held;
        held
    }

    fn held_at(&self, at: DVec2) -> Held {
        held_at(self.tenure, at)
    }

    /// Whether a road could take a step.
    pub fn open(&mut self, step: Step) -> bool {
        self.span(step).is_some() && !self.is_barred(step)
    }

    /// Hours a step counts for, if a road can take it and nobody held the land.
    fn span(&mut self, step: Step) -> Option<f64> {
        let (a, b) = self.survey.ends(step);
        if self.is_wet(a) || self.is_wet(b) {
            return None;
        }
        self.rough(a);
        self.rough(b);
        self.sound(self.survey.at(a), self.survey.at(b));
        self.look().span(step)
    }

    fn look(&self) -> Look<'_> {
        Look { survey: self.survey, ground: self.ground, waters: self.waters, rules: self.rules }
    }

    /// Finds whether each cell along a line is under water.
    fn sound(&mut self, p: DVec2, q: DVec2) {
        if !self.survey.known {
            for at in soundings(p, q, self.survey.cell) {
                if let Some(cell) = self.survey.cell_at(at) {
                    self.is_wet(cell);
                }
            }
        }
    }

    /// Whether the line between two points dips under the sea.
    fn drowned(&mut self, p: DVec2, q: DVec2) -> bool {
        self.sound(p, q);
        self.look().drowned(p, q)
    }

    /// The lines ways keep to at a point, if there are any and land enough is taken for
    /// them to matter.
    pub fn lines(&self, at: DVec2) -> Option<Lines> {
        let taken = self.tenure.taken(at) as f64;
        if self.before_claims || self.rules.trespass * taken * taken < 0.02 {
            return None;
        }
        self.tenure.survey(at).lines()
    }

    /// The share of the land taken up where holdings are of any shape, which makes roads
    /// wind along their bounds.
    pub fn winding(&self, at: DVec2) -> f64 {
        let taken = self.tenure.taken(at) as f64;
        let winds = taken > 0.0 && !self.before_claims && self.tenure.survey(at) == Layout::Irregular;
        if winds { taken } else { 0.0 }
    }

    /// The lines a road in this direction would be moved on to at a point.
    pub fn ruled(&self, at: DVec2, way: DVec2) -> Option<Lines> {
        let ruled = !self.before_claims && self.held_at(at).habit(way, self.rules).0;
        if ruled { self.tenure.survey(at).lines() } else { None }
    }

    /// What a step in this direction counts for in a cell, against one over wild ground.
    fn habit(&mut self, cell: u32, way: DVec2) -> f64 {
        if self.before_claims { 1.0 } else { self.held(cell).habit(way, self.rules).1 }
    }

    /// The mean of [`Land::habit`] over a long line.
    fn habits(&mut self, p: DVec2, q: DVec2) -> f64 {
        if self.before_claims {
            return 1.0;
        }
        let pieces = (p.distance(q) / (2.0 * self.survey.cell)).ceil().max(1.0) as usize;
        let mut sum = 0.0;
        for n in 0..pieces {
            let at = p.lerp(q, (n as f64 + 0.5) / pieces as f64);
            sum += self.survey.cell_at(at).map_or(1.0, |cell| self.habit(cell, q - p));
        }
        sum / pieces as f64
    }

    /// Height, roughness and softness at any point, blended from the grid.
    fn lie(&mut self, at: DVec2) -> (f64, f64, f64) {
        let side = self.survey.side;
        let most = (side - 1) as f64;
        let x = ((at.x + self.survey.half) / self.survey.cell - 0.5).clamp(0.0, most);
        let z = ((at.y + self.survey.half) / self.survey.cell - 0.5).clamp(0.0, most);
        let (x0, z0) = (x as u32, z as u32);
        let (x1, z1) = ((x0 + 1).min(side - 1), (z0 + 1).min(side - 1));
        let (tx, tz) = (x - x0 as f64, z - z0 as f64);
        let mut lie = (0.0, 0.0, 0.0);
        for (cell, share) in [
            (z0 * side + x0, (1.0 - tx) * (1.0 - tz)),
            (z0 * side + x1, tx * (1.0 - tz)),
            (z1 * side + x0, (1.0 - tx) * tz),
            (z1 * side + x1, tx * tz),
        ] {
            if share > 0.0 {
                lie.0 += share * self.height(cell) as f64;
                lie.1 += share * self.rough(cell);
                lie.2 += share * self.survey.soft[cell as usize] as f64;
            }
        }
        lie
    }

    /// The going along a line, a piece of about a cell at a time, with each piece's length
    /// and the height at its start and end.
    pub fn along(&mut self, p: DVec2, q: DVec2, mut each: impl FnMut(f64, (f64, f64), Option<Going>)) {
        let pieces = (p.distance(q) / self.survey.cell).round().max(1.0) as usize;
        let mut from = p;
        let mut lie = self.lie(p);
        for n in 1..=pieces {
            let to = if n == pieces { q } else { p.lerp(q, n as f64 / pieces as f64) };
            let next = self.lie(to);
            let going = going(self.rules, from, to, (lie.0, next.0), (lie.1 + next.1) / 2.0, (lie.2 + next.2) / 2.0);
            each(from.distance(to), (lie.0, next.0), going);
            (from, lie) = (to, next);
        }
    }

    /// Hours a straight line counts for as a road, its waters included; infinite if it
    /// cannot be one, or if it is more than `most`. Water close to `bridged` is taken as
    /// bridged.
    pub fn straight(&mut self, p: DVec2, q: DVec2, bridged: Option<DVec2>, most: f64) -> f64 {
        if p.distance_squared(q) < 1.0 {
            return 0.0;
        }
        let habit = self.habits(p, q);
        self.along_line(p, q, bridged, habit, most)
    }

    /// The same for a line of a survey, or one that is as good, whatever is held beside it.
    pub fn along_line(&mut self, p: DVec2, q: DVec2, bridged: Option<DVec2>, habit: f64, most: f64) -> f64 {
        let mut cost = 0.0;
        self.along(p, q, |_, _, going| cost += going.map_or(f64::INFINITY, |g| g.cost));
        cost *= habit;
        // Waters only add to it, and are the slowest to ask about.
        if cost.is_infinite() || cost > most || self.tenure.bars(p, q) {
            return f64::INFINITY;
        }
        let waters = self.waters.crossings(p, q);
        if waters.is_empty() && self.drowned(p, q) {
            return f64::INFINITY;
        }
        for water in waters {
            if bridged.is_some_and(|b| beside(&water, b)) {
                continue;
            }
            cost += match judge(self.waters, &water, self.rules) {
                Obstacle::Passed(passage) => passage.laying_hours(self.rules),
                Obstacle::Nothing => 0.0,
                Obstacle::Barred => return f64::INFINITY,
            };
        }
        cost
    }

    /// The cheapest way from one cell to another, and its price.
    pub fn way(&mut self, desk: &mut Desk, from: u32, to: u32) -> Option<(f64, Vec<Step>)> {
        if self.survey.known { way(&mut self.sight(), desk, from, to) } else { way(self, desk, from, to) }
    }

    /// See [`Sight::borders`].
    pub fn borders(&self, desk: &Desk) -> Vec<(f64, u32, u32, Step)> {
        self.sight().borders(desk)
    }

    /// The steps that leave a cell, with the cell each leads to. A leap is offered only
    /// over a cell that is under water.
    pub fn steps(&mut self, cell: u32, out: &mut Vec<(Step, u32)>) {
        Eyes::steps(self, cell, out);
    }

    /// Spreads out from several cells at once, each cell going to the one that reaches it
    /// most cheaply. Stops when `enough` says so of a cell and its price.
    pub fn spread(&mut self, desk: &mut Desk, from: &[u32], enough: impl FnMut(u32, f64) -> bool) {
        if self.survey.known { spread(&mut self.sight(), desk, from, enough) } else { spread(self, desk, from, enough) }
    }
}

/// The survey as a search sees it. `price` and `steps` may only be asked of steps that
/// have been worked out ([`Land::know`]).
#[derive(Clone, Copy)]
pub struct Sight<'a> {
    pub survey: &'a Survey,
    rules: &'a Rules,
    before_claims: bool,
    fresh: f64,
}

/// What a search asks as it goes: of a survey that is all worked out, or of one that is
/// worked out on the way.
trait Eyes {
    /// The steps that leave a cell, with the cell each leads to. A leap is offered only
    /// over a cell that is under water.
    fn steps(&mut self, cell: u32, out: &mut Vec<(Step, u32)>);
    /// What a step costs a road being laid now: less where a road runs already, and less
    /// on ground that much traffic has worn.
    fn price(&mut self, step: Step) -> f64;
    fn sight(&self) -> Sight<'_>;
}

impl Eyes for Land<'_> {
    fn steps(&mut self, cell: u32, out: &mut Vec<(Step, u32)>) {
        for way in LEAPS {
            for sign in [1, -1] {
                if let Some(mid) = self.survey.offset(cell, WAYS[way].0 * sign / 2, WAYS[way].1 * sign / 2) {
                    self.is_wet(mid);
                }
            }
        }
        self.sight().steps(cell, out);
    }

    fn price(&mut self, step: Step) -> f64 {
        if self.survey.road(step).is_none() {
            self.know(step);
        }
        self.sight().price(step)
    }

    fn sight(&self) -> Sight<'_> {
        Land::sight(self)
    }
}

impl Eyes for Sight<'_> {
    fn steps(&mut self, cell: u32, out: &mut Vec<(Step, u32)>) {
        Sight::steps(self, cell, out);
    }

    fn price(&mut self, step: Step) -> f64 {
        Sight::price(self, step)
    }

    fn sight(&self) -> Sight<'_> {
        *self
    }
}

impl Sight<'_> {
    fn steps(&self, cell: u32, out: &mut Vec<(Step, u32)>) {
        out.clear();
        let side = self.survey.side as i32;
        let (x, z) = (cell as i32 % side, cell as i32 / side);
        let inside = |v: i32| v >= 2 && v < side - 2;
        let clear = inside(x) && inside(z);
        for (way, (dx, dz)) in WAYS.into_iter().enumerate() {
            for sign in [1, -1] {
                let (tx, tz) = (x + dx * sign, z + dz * sign);
                if !clear && (tx < 0 || tz < 0 || tx >= side || tz >= side) {
                    continue;
                }
                let to = (cell as i32 + (dz * side + dx) * sign) as u32;
                if LEAPS.contains(&way) {
                    let mid = cell as i32 + (dz / 2 * side + dx / 2) * sign;
                    if self.survey.wet[mid as usize] != WET {
                        continue;
                    }
                }
                let base = if sign == 1 { cell } else { to };
                out.push((base * ROOM as u32 + way as u32, to));
            }
        }
    }

    /// See [`Land::cost`].
    fn cost(&self, step: Step) -> f64 {
        self.survey.weigh(self.survey.cost[step as usize], &self.survey.held, step, self.before_claims, self.rules)
    }

    fn price(&self, step: Step) -> f64 {
        let reuse = self.rules.reuse;
        if let Some(road) = self.survey.road(step) {
            return road.cost as f64 * reuse;
        }
        if !self.before_claims && let Some(price) = self.survey.price.get(step as usize) {
            return *price * self.fresh;
        }
        self.worn(step)
    }

    /// What a step costs over new ground, as it is worn.
    fn worn(&self, step: Step) -> f64 {
        let cost = self.cost(step) * self.fresh;
        if self.survey.worn.is_empty() || !cost.is_finite() {
            return cost;
        }
        let (a, b) = self.survey.ends(step);
        let worn = (self.survey.worn[a as usize] + self.survey.worn[b as usize]) as f64 / 2.0;
        cost * (1.0 - (1.0 - self.rules.reuse) * worn / (worn + self.rules.wear as f64))
    }
}

/// A survey whose cells are known, with what it takes to find what a step costs.
struct Look<'a> {
    survey: &'a Survey,
    ground: &'a dyn Ground,
    waters: &'a dyn Waters,
    rules: &'a Rules,
}

impl Look<'_> {
    /// See [`Land::span`].
    fn span(&self, step: Step) -> Option<f64> {
        let (a, b) = self.survey.ends(step);
        let s = self.survey;
        let (i, j) = (a as usize, b as usize);
        if s.wet[i] == WET || s.wet[j] == WET {
            return None;
        }
        let (p, q) = (s.at(a), s.at(b));
        let rise = (s.height[i] as f64, s.height[j] as f64);
        let rough = (s.rough[i] as f64 + s.rough[j] as f64) / 2.0;
        let soft = (s.soft[i] + s.soft[j]) as f64 / 2.0;
        let mut cost = going(self.rules, p, q, rise, rough, soft)?.cost;
        let mut waters = 0;
        for (i, water) in self.waters.crossings(p, q).into_iter().enumerate() {
            waters += 1;
            let bridged = s.bridges.iter().any(|b| b.step == step && b.which == i as u32);
            cost += match judge(self.waters, &water, self.rules) {
                _ if bridged => Passage::bridge(self.rules).laying_hours(self.rules),
                Obstacle::Passed(passage) => passage.laying_hours(self.rules),
                Obstacle::Nothing => 0.0,
                Obstacle::Barred => return None,
            };
        }
        // Water that only the ground knows of.
        (waters > 0 || !self.drowned(p, q)).then_some(cost)
    }

    fn drowned(&self, p: DVec2, q: DVec2) -> bool {
        soundings(p, q, self.survey.cell).any(|at| {
            let wet = self.survey.cell_at(at).is_none_or(|cell| self.survey.wet[cell as usize] == WET);
            wet && self.ground.height(at.x, at.y) < SEA_LEVEL
        })
    }
}

/// The points between two others at which the ground is asked whether it is under the sea.
fn soundings(p: DVec2, q: DVec2, cell: f64) -> impl Iterator<Item = DVec2> {
    let pieces = (p.distance(q) / cell).ceil().max(1.0) as usize * 2;
    (1..pieces).map(move |n| p.lerp(q, n as f64 / pieces as f64))
}

/// How rough the ground is at a point, and how soft.
fn lie_of(ground: &dyn Ground, at: DVec2, rules: &Rules) -> (f32, f32) {
    (ground.slope(at.x, at.y, rules.rough_span), patches(at, rules.patch) as f32)
}

fn held_at(tenure: &dyn Tenure, at: DVec2) -> Held {
    let taken = tenure.taken(at);
    // Not worth asking about, nor a number to keep.
    if taken.is_nan() || taken <= 0.0 {
        return Held { taken: 0.0, ..UNASKED };
    }
    let laid = match tenure.survey(at) {
        Layout::Open => Laid::Open,
        Layout::Irregular => Laid::Irregular,
        Layout::LongLots(lines) | Layout::Sections(lines) => {
            Laid::Lines(DVec2::from_angle(-(lines.bearing as f32) as f64))
        }
    };
    Held { taken, laid, ..UNASKED }
}

/// What the going is like from one point to another not far off, given the height of
/// each, how rough the ground between them is and how soft. `None` if it is too steep for any
/// road.
fn going(rules: &Rules, p: DVec2, q: DVec2, (from, to): (f64, f64), rough: f64, soft: f64) -> Option<Going> {
    let r = rules;
    let rise = (to - from).abs();
    let straight = p.distance(q).max(1.0);
    let grade = rise / straight;
    let wet = from.max(to) < r.marsh_height && rough < r.marsh_slope && grade < r.marsh_slope;
    let patch = 1.0 + r.patchy * (1.0 + soft);
    let drag = (1.0 + r.rough_drag * rough) * if wet { r.marsh_drag } else { 1.0 };
    let climb = rise * r.climb_hours / 2.0;
    let wagon = (grade / r.wagon_grade).max(1.0);
    let trail = (grade / r.trail_grade).max(1.0);
    let by_wagon = (wagon <= r.most_winding && rough <= r.wagon_slope)
        .then(|| straight * wagon * drag * patch / r.track_pace + climb);
    let by_trail = (trail <= r.most_winding)
        .then(|| (straight * trail * drag * patch / r.trail_pace + climb) * r.trail_worse);
    Some(match (by_wagon, by_trail) {
        (Some(w), Some(t)) if t < w => Going { cost: t, winding: trail, drag, hard: true },
        (Some(w), _) => Going { cost: w, winding: wagon, drag, hard: false },
        (None, Some(t)) => Going { cost: t, winding: trail, drag, hard: true },
        (None, None) => return None,
    })
}


/// Country that several threads may ask about at once.
#[derive(Clone, Copy)]
pub struct Country<'a> {
    pub ground: &'a (dyn Ground + Sync),
    pub waters: &'a (dyn Waters + Sync),
    pub tenure: &'a (dyn Tenure + Sync),
}

/// Grid cells one thread works out before it asks for more.
const SHARE: usize = 4096;

impl Survey {
    /// Works out every figure of the grid that is not known yet, on as many threads as the
    /// machine has to spare. Each figure hangs on nothing but the country, so they are the
    /// same whichever thread finds them.
    pub fn fill(&mut self, country: Country, rules: &Rules) {
        let taken = |s: &mut Vec<f32>| std::mem::take(s);
        let (mut height, mut rough, mut soft) = (taken(&mut self.height), taken(&mut self.rough), taken(&mut self.soft));
        let (mut wet, mut held) = (std::mem::take(&mut self.wet), std::mem::take(&mut self.held));
        let shares = height
            .chunks_mut(SHARE)
            .zip(rough.chunks_mut(SHARE))
            .zip(soft.chunks_mut(SHARE))
            .zip(wet.chunks_mut(SHARE))
            .zip(held.chunks_mut(SHARE))
            .enumerate();
        let here = &*self;
        share_out(shares, |(n, ((((height, rough), soft), wet), held))| {
            for i in 0..height.len() {
                let at = here.at((n * SHARE + i) as u32);
                // The water first: nobody wants the height of its bed.
                if wet[i] == 0 && country.waters.is_water(at) {
                    wet[i] = WET;
                }
                if wet[i] == WET {
                    continue;
                }
                if height[i].is_nan() {
                    height[i] = country.ground.height(at.x, at.y);
                }
                wet[i] = if height[i] < SEA_LEVEL { WET } else { DRY };
                if wet[i] == WET {
                    continue;
                }
                if rough[i].is_nan() {
                    (rough[i], soft[i]) = lie_of(country.ground, at, rules);
                }
                if held[i].taken.is_nan() {
                    held[i] = Held { asked: held[i].asked, barred: held[i].barred, ..held_at(country.tenure, at) };
                }
            }
        });
        (self.height, self.rough, self.soft, self.wet) = (height, rough, soft, wet);

        let mut cost = std::mem::take(&mut self.cost);
        let here = &*self;
        let shares = cost.chunks_mut(SHARE * ROOM).zip(held.chunks_mut(SHARE)).enumerate();
        share_out(shares, |(n, (cost, held))| {
            let look = Look { survey: here, ground: country.ground, waters: country.waters, rules };
            for (i, (cost, held)) in cost.chunks_mut(ROOM).zip(held).enumerate() {
                let cell = (n * SHARE + i) as u32;
                for (way, (dx, dz)) in WAYS.into_iter().enumerate() {
                    let to = here.offset(cell, dx, dz);
                    let over = |mid: u32| here.wet[mid as usize] == WET;
                    let leaps = LEAPS.contains(&way) && !here.offset(cell, dx / 2, dz / 2).is_some_and(over);
                    if to.is_none() || leaps || !cost[way].is_nan() {
                        continue;
                    }
                    let step = cell * ROOM as u32 + way as u32;
                    cost[way] = look.span(step).unwrap_or(f64::INFINITY) as f32;
                    let bit = 1 << way;
                    if cost[way].is_finite() && held.asked & bit == 0 {
                        held.asked |= bit;
                        let (a, b) = here.ends(step);
                        if country.tenure.bars(here.at(a), here.at(b)) {
                            held.barred |= bit;
                        }
                    }
                }
            }
        });
        (self.cost, self.held, self.known) = (cost, held, true);
    }

    /// Prices every step for the searches to come, over the ground as it is worn now. The
    /// survey must have been filled.
    pub fn price_all(&mut self, rules: &Rules) {
        let mut price = std::mem::take(&mut self.price);
        price.resize(self.cost.len(), f64::INFINITY);
        let sight = Sight { survey: self, rules, before_claims: false, fresh: 1.0 };
        share_out(price.chunks_mut(SHARE * ROOM).enumerate(), |(n, price)| {
            let first = n * SHARE * ROOM;
            for (i, price) in price.iter_mut().enumerate() {
                if self.cost[first + i].is_finite() {
                    *price = sight.worn((first + i) as Step);
                }
            }
        });
        self.price = price;
    }
}

/// Does each piece of work once, on as many threads as the machine has to spare.
pub fn share_out<T: Send>(work: impl ExactSizeIterator<Item = T> + Send, each: impl Fn(T) + Sync) {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(work.len());
    if threads < 2 {
        work.for_each(each);
        return;
    }
    let work = Mutex::new(work);
    let next = || work.lock().expect("no thread stops while it holds the list").next();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(piece) = next() {
                    each(piece);
                }
            });
        }
    });
}

/// The cheapest way from one cell to another, and its price.
fn way(eyes: &mut impl Eyes, desk: &mut Desk, from: u32, to: u32) -> Option<(f64, Vec<Step>)> {
    let sight = eyes.sight();
    let (rules, survey) = (sight.rules, sight.survey);
    desk.clear(survey.size());
    let (start, goal) = (survey.centre(from), survey.centre(to));
    let line = goal - start;
    let span = line.length().max(1.0);
    let least = (rules.hope * sight.fresh).max(rules.reuse) / rules.track_pace.max(rules.trail_pace);
    // The seats at the two ends may be up to two cells from their middles.
    let (slack, stray) = (4.0 * survey.cell, rules.stray);
    let mut steps = Vec::with_capacity(24);
    desk.set(from, 0.0, u32::MAX);
    desk.heap.push(Next { rank: 0.0, cell: from });
    while let Some(Next { cell, .. }) = desk.heap.pop() {
        if desk.done[cell as usize] {
            continue;
        }
        desk.done[cell as usize] = true;
        if cell == to {
            break;
        }
        let so_far = desk.dist[cell as usize];
        eyes.steps(cell, &mut steps);
        for &(step, next) in &steps {
            if desk.done[next as usize] {
                continue;
            }
            let price = eyes.price(step);
            if !price.is_finite() {
                continue;
            }
            // Among ways that cost the same on an even plain, the one that keeps
            // nearest the straight line.
            let here = eyes.sight().survey.centre(next);
            let aside = (line.perp_dot(here - start) / span).abs() / (0.1 * span);
            let total = so_far + price * (1.0 + stray * aside.min(1.0));
            if total < desk.dist[next as usize] {
                desk.set(next, total, step);
                let rank = total + (here.distance(goal) - slack).max(0.0) * least;
                desk.heap.push(Next { rank, cell: next });
            }
        }
    }
    if !desk.done[to as usize] {
        return None;
    }
    let mut path = Vec::new();
    let mut cell = to;
    while cell != from {
        let step = desk.from[cell as usize];
        path.push(step);
        let (a, b) = eyes.sight().survey.ends(step);
        cell = if a == cell { b } else { a };
    }
    path.reverse();
    Some((desk.dist[to as usize], path))
}

/// Spreads out from several cells at once, each cell going to the one that reaches it
/// most cheaply. Stops when `enough` says so of a cell and its price.
fn spread(
    eyes: &mut impl Eyes,
    desk: &mut Desk,
    from: &[u32],
    mut enough: impl FnMut(u32, f64) -> bool,
) {
    desk.clear(eyes.sight().survey.size());
    // Cells wait in slots by price, each slot narrower than half the cheapest step, so
    // that those in one slot can hardly better each other and need no sorting.
    let sight = eyes.sight();
    let rules = sight.rules;
    let slot = 0.5 * rules.reuse * sight.survey.cell / rules.track_pace.max(rules.trail_pace);
    let mut slots: Vec<Vec<u32>> = vec![from.to_vec()];
    for (owner, &cell) in from.iter().enumerate() {
        desk.set(cell, 0.0, u32::MAX);
        desk.owner[cell as usize] = owner as u32;
    }
    let mut steps = Vec::with_capacity(24);
    let mut now = 0;
    while now < slots.len() {
        let Some(cell) = slots[now].pop() else {
            now += 1;
            continue;
        };
        if desk.done[cell as usize] {
            continue;
        }
        desk.done[cell as usize] = true;
        let so_far = desk.dist[cell as usize];
        if enough(cell, so_far) {
            break;
        }
        eyes.steps(cell, &mut steps);
        for &(step, next) in &steps {
            if desk.done[next as usize] {
                continue;
            }
            let total = so_far + eyes.price(step);
            if total < desk.dist[next as usize] {
                desk.set(next, total, step);
                desk.owner[next as usize] = desk.owner[cell as usize];
                let at = ((total / slot) as usize).max(now);
                if at >= slots.len() {
                    slots.resize_with(at + 1, Vec::new);
                }
                slots[at].push(next);
            }
        }
    }
}

impl Sight<'_> {
    /// [`Land::spread`] over the whole country.
    pub fn spread(mut self, desk: &mut Desk, from: &[u32]) {
        spread(&mut self, desk, from, |_, _| false);
    }

    /// After a spread, the pairs of starting cells whose lands touch, with the price of
    /// the cheapest way between them over that border and the step that crosses it.
    pub fn borders(&self, desk: &Desk) -> Vec<(f64, u32, u32, Step)> {
        let mut best: BTreeMap<(u32, u32), (f64, Step)> = BTreeMap::new();
        let mut steps = Vec::with_capacity(24);
        for from in 0..self.survey.size() as u32 {
            if !desk.done[from as usize] {
                continue;
            }
            self.steps(from, &mut steps);
            for &(step, to) in &steps {
                let (a, b) = (desk.owner[from as usize], desk.owner[to as usize]);
                if to < from || !desk.done[to as usize] || a == b {
                    continue;
                }
                let price = self.price(step);
                if price.is_finite() {
                    let total = desk.dist[from as usize] + price + desk.dist[to as usize];
                    let entry = best.entry((a.min(b), a.max(b))).or_insert((f64::INFINITY, step));
                    if total < entry.0 {
                        *entry = (total, step);
                    }
                }
            }
        }
        let mut pairs: Vec<_> = best.into_iter().map(|((a, b), (price, step))| (price, a, b, step)).collect();
        pairs.sort_by(|x, y| x.0.total_cmp(&y.0).then((x.1, x.2).cmp(&(y.1, y.2))));
        pairs
    }
}

/// The cells a spread went by from where it started to a cell, that one first.
pub fn traced(survey: &Survey, desk: &Desk, cell: u32) -> Vec<u32> {
    let mut cells = vec![cell];
    let mut here = cell;
    while desk.from[here as usize] != u32::MAX {
        let (a, b) = survey.ends(desk.from[here as usize]);
        here = if a == here { b } else { a };
        cells.push(here);
    }
    cells
}

/// Whether a piece of water is the one a bridge at a point stands over.
pub fn beside(water: &Crossing, bridge: DVec2) -> bool {
    water.at.distance(bridge) <= water.width.most() as f64 / 2.0 + 150.0
}

/// The next cell to look at, cheapest first.
#[derive(Clone, Copy, PartialEq)]
pub struct Next {
    pub rank: f64,
    pub cell: u32,
}

impl Eq for Next {}

impl Ord for Next {
    fn cmp(&self, other: &Next) -> Ordering {
        other.rank.total_cmp(&self.rank).then(other.cell.cmp(&self.cell))
    }
}

impl PartialOrd for Next {
    fn partial_cmp(&self, other: &Next) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Working space for a search, used again so that a short search on a great map does not
/// pay for the whole of it.
#[derive(Default)]
pub struct Desk {
    pub dist: Vec<f64>,
    pub owner: Vec<u32>,
    from: Vec<Step>,
    pub done: Vec<bool>,
    touched: Vec<u32>,
    heap: BinaryHeap<Next>,
}

impl Desk {
    fn clear(&mut self, size: usize) {
        self.heap.clear();
        if self.dist.len() != size {
            self.dist = vec![f64::INFINITY; size];
            self.owner = vec![u32::MAX; size];
            self.from = vec![u32::MAX; size];
            self.done = vec![false; size];
            self.touched.clear();
        }
        for cell in self.touched.drain(..) {
            let i = cell as usize;
            (self.dist[i], self.owner[i], self.from[i], self.done[i]) = (f64::INFINITY, u32::MAX, u32::MAX, false);
        }
    }

    fn set(&mut self, cell: u32, dist: f64, from: Step) {
        let i = cell as usize;
        if self.dist[i] == f64::INFINITY {
            self.touched.push(cell);
        }
        self.dist[i] = dist;
        self.from[i] = from;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::waters::{ByMonth, Source, WaterKind};

    /// A river down the middle, a lake in the west and holdings in the south.
    struct Middling;

    impl Waters for Middling {
        fn sources(&self, _at: DVec2, _reach: f64) -> Vec<Source> {
            Vec::new()
        }

        fn crossings(&self, from: DVec2, to: DVec2) -> Vec<Crossing> {
            if (from.x < 0.0) == (to.x < 0.0) {
                return Vec::new();
            }
            let t = from.x / (from.x - to.x);
            let (at, steady) = (from.lerp(to, t), ByMonth::steady);
            let along = t * from.distance(to);
            vec![Crossing { kind: WaterKind::River, at, along, width: steady(40.0), depth: steady(1.0), flow: steady(30.0) }]
        }

        fn is_water(&self, at: DVec2) -> bool {
            at.distance(DVec2::new(-9000.0, 3000.0)) < 2500.0
        }
    }

    impl Tenure for Middling {
        fn survey(&self, at: DVec2) -> Layout {
            let lines = Lines { origin: DVec2::ZERO, bearing: 0.3, between: 1600.0, between_cross: 1600.0 };
            if at.x > 5000.0 { Layout::Irregular } else { Layout::Sections(lines) }
        }

        fn taken(&self, at: DVec2) -> f32 {
            (at.y / 10_000.0) as f32
        }

        fn bars(&self, from: DVec2, to: DVec2) -> bool {
            from.midpoint(to).distance(DVec2::new(8000.0, 8000.0)) < 2000.0
        }
    }

    #[test]
    fn the_grid_is_the_same_filled_at_once_or_asked_a_step_at_a_time() {
        let ground = |x: f64, z: f64| ((x / 2500.0).sin() * 90.0 + (z / 3100.0).cos() * 70.0 + 100.0) as f32;
        let (rules, half) = (Rules::default(), 40_000.0);
        let country = Middling;
        let bare = || {
            let mut survey = Survey::new(half, &rules);
            survey.sit(820, Some(survey.at(820) + DVec2::new(300.0, -200.0)));
            survey.worn = (0..survey.size()).map(|i| (i % 7) as f32).collect();
            survey
        };
        let (mut filled, mut asked) = (bare(), bare());
        filled.fill(Country { ground: &ground, waters: &country, tenure: &country }, &rules);
        filled.price_all(&rules);
        let land = |survey| Land {
            survey,
            ground: &ground,
            waters: &country,
            tenure: &country,
            before_claims: false,
            fresh: 1.0,
            rules: &rules,
        };
        let (at_once, mut by_steps) = (land(&mut filled), land(&mut asked));
        let (mut one, mut other) = (Vec::new(), Vec::new());
        let (mut open, mut shut) = (0, 0);
        // From the far end back, as no search would come.
        for cell in (0..at_once.survey.size() as u32).rev() {
            at_once.sight().steps(cell, &mut one);
            by_steps.steps(cell, &mut other);
            assert_eq!(one, other);
            for &(step, _) in &one {
                let price = at_once.sight().price(step);
                assert_eq!(price.to_bits(), Eyes::price(&mut by_steps, step).to_bits(), "step {step}");
                if price.is_finite() { open += 1 } else { shut += 1 }
            }
        }
        assert!(open > 10_000 && shut > 100, "{open} open, {shut} shut");
    }
}
