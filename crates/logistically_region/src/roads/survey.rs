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

#[derive(Clone)]
pub struct Survey {
    half: f64,
    cell: f64,
    side: u32,
    height: Vec<f32>,
    rough: Vec<f32>,
    /// 0 not looked at, 1 dry, 2 under water.
    wet: Vec<u8>,
    /// Hours for each step, not-a-number until worked out, infinite if it cannot be taken.
    cost: Vec<f32>,
    /// A bit for each step a road runs along, and the particulars of each.
    made: Vec<u16>,
    roads: HashMap<Step, OnRoad>,
    /// Wagons a day over each cell and beside it while the roads are being found. Empty
    /// at all other times.
    pub worn: Vec<f32>,
    /// How the land of each cell is held, or not-a-number for the share taken until it is
    /// asked.
    held: Vec<Held>,
    /// A bit for each step whose bars have been asked for, and one for each that is barred.
    asked: Vec<u16>,
    barred: Vec<u16>,
    seats: HashMap<u32, DVec2>,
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
            rough: vec![0.0; n],
            wet: vec![0; n],
            cost: vec![f32::NAN; n * ROOM],
            made: vec![0; n],
            roads: HashMap::new(),
            worn: Vec::new(),
            held: vec![UNASKED; n],
            asked: vec![0; n],
            barred: vec![0; n],
            seats: HashMap::new(),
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
        if let Some(at) = self.seats.get(&cell) {
            return *at;
        }
        self.centre(cell)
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
        self.height[cell as usize] = f32::NAN;
        self.wet[cell as usize] = 0;
        self.forget_round(cell);
    }

    /// Drops the cost of every step at or across a cell.
    fn forget_round(&mut self, cell: u32) {
        for dz in -2..=2 {
            for dx in -2..=2 {
                if let Some(c) = self.offset(cell, dx, dz) {
                    let first = c as usize * ROOM;
                    self.cost[first..first + ROOM].fill(f32::NAN);
                    self.held[c as usize] = UNASKED;
                    (self.asked[c as usize], self.barred[c as usize]) = (0, 0);
                }
            }
        }
    }

    pub fn add_bridge(&mut self, bridge: Bridge) {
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
        self.held.fill(UNASKED);
        self.asked.fill(0);
        self.barred.fill(0);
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

/// How the going varies on ground that looks the same on the survey: soil, scrub, soft
/// places. From -1 to 1, in patches some kilometres across that lie along no particular
/// bearing. It is what keeps a road over a level plain from being a ruled line.
pub fn patches(at: DVec2, across: f64) -> f64 {
    const WAVES: usize = 7;
    let mut sum = 0.0;
    for n in 0..WAVES {
        // Bearings evenly round the compass that favour none of its eight points, and
        // wavelengths from two thirds to twice `across`, long and short mixed.
        let bearing = DVec2::from_angle((8.0 + 180.0 / WAVES as f64 * n as f64).to_radians());
        let wave = across * 0.67 * 1.2_f64.powi((n * 3 % WAVES) as i32);
        sum += (at.dot(bearing) / wave * std::f64::consts::TAU + 1.9 * (n * n) as f64).sin();
    }
    (sum / 2.7).clamp(-1.0, 1.0)
}

/// How the land of a cell is held.
#[derive(Clone, Copy, Debug)]
struct Held {
    taken: f32,
    laid: Laid,
}

#[derive(Clone, Copy, Debug)]
enum Laid {
    Open,
    /// Ruled, with lines at this bearing and at right angles to it.
    Lines(f32),
    Irregular,
}

const UNASKED: Held = Held { taken: f32::NAN, laid: Laid::Open };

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
            Laid::Lines(bearing) => {
                let across = 1.0 + rules.trespass * taken * taken;
                let way = DVec2::from_angle(-bearing as f64).rotate(way.normalize_or_zero());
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
        self.survey.rough[cell as usize] = self.ground.slope(at.x, at.y, self.rules.rough_span);
        height
    }

    pub fn rough(&mut self, cell: u32) -> f64 {
        self.height(cell);
        self.survey.rough[cell as usize] as f64
    }

    pub fn is_wet(&mut self, cell: u32) -> bool {
        if self.survey.wet[cell as usize] == 0 {
            let at = self.survey.at(cell);
            let wet = self.height(cell) < SEA_LEVEL || self.waters.is_water(at);
            self.survey.wet[cell as usize] = 1 + wet as u8;
        }
        self.survey.wet[cell as usize] == 2
    }

    /// Hours a step counts for, before anything off for a road already there: what the
    /// ground makes it, and what those who hold the land do.
    pub fn cost(&mut self, step: Step) -> f64 {
        let cost = self.wild_cost(step);
        if !cost.is_finite() || self.is_barred(step) {
            return f64::INFINITY;
        }
        let (a, b) = self.survey.ends(step);
        let way = self.survey.at(b) - self.survey.at(a);
        cost * (self.habit(a, way) + self.habit(b, way)) / 2.0
    }

    fn is_barred(&mut self, step: Step) -> bool {
        let (cell, bit) = (step as usize / ROOM, 1 << (step as usize % ROOM));
        if self.survey.asked[cell] & bit == 0 {
            self.survey.asked[cell] |= bit;
            let (a, b) = self.survey.ends(step);
            if self.tenure.bars(self.survey.at(a), self.survey.at(b)) {
                self.survey.barred[cell] |= bit;
            }
        }
        self.survey.barred[cell] & bit != 0
    }

    fn held(&mut self, cell: u32) -> Held {
        let known = self.survey.held[cell as usize];
        if !known.taken.is_nan() {
            return known;
        }
        let held = self.held_at(self.survey.at(cell));
        self.survey.held[cell as usize] = held;
        held
    }

    fn held_at(&self, at: DVec2) -> Held {
        let taken = self.tenure.taken(at);
        // Not worth asking about, nor a number to keep.
        if taken.is_nan() || taken <= 0.0 {
            return Held { taken: 0.0, laid: Laid::Open };
        }
        let laid = match self.tenure.survey(at) {
            Layout::Open => Laid::Open,
            Layout::Irregular => Laid::Irregular,
            Layout::LongLots(lines) | Layout::Sections(lines) => Laid::Lines(lines.bearing as f32),
        };
        Held { taken, laid }
    }

    /// Hours a step would count for if nobody held the land.
    fn wild_cost(&mut self, step: Step) -> f64 {
        let known = self.survey.cost[step as usize];
        if !known.is_nan() {
            return known as f64;
        }
        let cost = self.span(step).unwrap_or(f64::INFINITY);
        self.survey.cost[step as usize] = cost as f32;
        cost
    }

    /// Whether a road could take a step.
    pub fn open(&mut self, step: Step) -> bool {
        self.span(step).is_some() && !self.is_barred(step)
    }

    /// Hours a step counts for, if a road can take it.
    fn span(&mut self, step: Step) -> Option<f64> {
        let (a, b) = self.survey.ends(step);
        if self.is_wet(a) || self.is_wet(b) {
            return None;
        }
        let (p, q) = (self.survey.at(a), self.survey.at(b));
        let rise = (self.height(a) as f64, self.height(b) as f64);
        let rough = (self.rough(a) + self.rough(b)) / 2.0;
        let mut cost = self.going(p, q, rise, rough)?.cost;
        let mut waters = 0;
        for (i, water) in self.waters.crossings(p, q).into_iter().enumerate() {
            waters += 1;
            let bridged = self.survey.bridges.iter().any(|b| b.step == step && b.which == i as u32);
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

    /// Whether the line between two points dips under the sea.
    fn drowned(&mut self, p: DVec2, q: DVec2) -> bool {
        let pieces = (p.distance(q) / self.survey.cell).ceil().max(1.0) as usize * 2;
        (1..pieces).any(|n| {
            let at = p.lerp(q, n as f64 / pieces as f64);
            let wet = self.survey.cell_at(at).is_none_or(|cell| self.is_wet(cell));
            wet && self.ground.height(at.x, at.y) < SEA_LEVEL
        })
    }

    /// What the going is like from one point to another not far off, given the height of
    /// each and how rough the ground between them is. `None` if it is too steep for any
    /// road.
    fn going(&self, p: DVec2, q: DVec2, (from, to): (f64, f64), rough: f64) -> Option<Going> {
        let r = self.rules;
        let rise = (to - from).abs();
        let straight = p.distance(q).max(1.0);
        let grade = rise / straight;
        let wet = from.max(to) < r.marsh_height && rough < r.marsh_slope && grade < r.marsh_slope;
        let patch = 1.0 + r.patchy * (1.0 + patches((p + q) / 2.0, r.patch));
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

    /// Height and roughness at any point, blended from the grid.
    pub fn lie(&mut self, at: DVec2) -> (f64, f64) {
        let side = self.survey.side;
        let most = (side - 1) as f64;
        let x = ((at.x + self.survey.half) / self.survey.cell - 0.5).clamp(0.0, most);
        let z = ((at.y + self.survey.half) / self.survey.cell - 0.5).clamp(0.0, most);
        let (x0, z0) = (x as u32, z as u32);
        let (x1, z1) = ((x0 + 1).min(side - 1), (z0 + 1).min(side - 1));
        let (tx, tz) = (x - x0 as f64, z - z0 as f64);
        let mut lie = (0.0, 0.0);
        for (cell, share) in [
            (z0 * side + x0, (1.0 - tx) * (1.0 - tz)),
            (z0 * side + x1, tx * (1.0 - tz)),
            (z1 * side + x0, (1.0 - tx) * tz),
            (z1 * side + x1, tx * tz),
        ] {
            if share > 0.0 {
                lie.0 += share * self.height(cell) as f64;
                lie.1 += share * self.rough(cell);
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
            let going = self.going(from, to, (lie.0, next.0), (lie.1 + next.1) / 2.0);
            each(from.distance(to), (lie.0, next.0), going);
            (from, lie) = (to, next);
        }
    }

    /// Hours a straight line counts for as a road, its waters included; infinite if it
    /// cannot be one. Water close to `bridged` is taken as bridged.
    pub fn straight(&mut self, p: DVec2, q: DVec2, bridged: Option<DVec2>) -> f64 {
        if p.distance_squared(q) < 1.0 {
            return 0.0;
        }
        let habit = self.habits(p, q);
        self.along_line(p, q, bridged, habit)
    }

    /// The same for a line of a survey, or one that is as good, whatever is held beside it.
    pub fn along_line(&mut self, p: DVec2, q: DVec2, bridged: Option<DVec2>, habit: f64) -> f64 {
        if self.tenure.bars(p, q) {
            return f64::INFINITY;
        }
        let mut cost = 0.0;
        self.along(p, q, |_, _, going| cost += going.map_or(f64::INFINITY, |g| g.cost));
        cost *= habit;
        if cost.is_infinite() {
            return cost;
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

    /// The steps that leave a cell, with the cell each leads to. A leap is offered only
    /// over a cell that is under water.
    pub fn steps(&mut self, cell: u32, out: &mut Vec<(Step, u32)>) {
        out.clear();
        for (way, (dx, dz)) in WAYS.into_iter().enumerate() {
            for sign in [1, -1] {
                let Some(to) = self.survey.offset(cell, dx * sign, dz * sign) else { continue };
                if LEAPS.contains(&way) {
                    let mid = self.survey.offset(cell, dx * sign / 2, dz * sign / 2);
                    if !mid.is_some_and(|mid| self.is_wet(mid)) {
                        continue;
                    }
                }
                let base = if sign == 1 { cell } else { to };
                out.push((base * ROOM as u32 + way as u32, to));
            }
        }
    }

    /// What a step costs a road being laid now: less where a road runs already, and less
    /// on ground that much traffic has worn.
    fn price(&mut self, step: Step) -> f64 {
        let reuse = self.rules.reuse;
        if let Some(road) = self.survey.road(step) {
            return road.cost as f64 * reuse;
        }
        let cost = self.cost(step) * self.fresh;
        if self.survey.worn.is_empty() || !cost.is_finite() {
            return cost;
        }
        let (a, b) = self.survey.ends(step);
        let worn = (self.survey.worn[a as usize] + self.survey.worn[b as usize]) as f64 / 2.0;
        cost * (1.0 - (1.0 - reuse) * worn / (worn + self.rules.wear as f64))
    }

    /// The cheapest way from one cell to another, and its price.
    pub fn way(&mut self, desk: &mut Desk, from: u32, to: u32) -> Option<(f64, Vec<Step>)> {
        desk.clear(self.survey.size());
        let (start, goal) = (self.survey.centre(from), self.survey.centre(to));
        let line = goal - start;
        let span = line.length().max(1.0);
        let least = (self.rules.hope * self.fresh).max(self.rules.reuse) / self.rules.track_pace.max(self.rules.trail_pace);
        // The seats at the two ends may be up to two cells from their middles.
        let slack = 4.0 * self.survey.cell;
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
            self.steps(cell, &mut steps);
            for &(step, next) in &steps {
                if desk.done[next as usize] {
                    continue;
                }
                let price = self.price(step);
                if !price.is_finite() {
                    continue;
                }
                // Among ways that cost the same on an even plain, the one that keeps
                // nearest the straight line.
                let here = self.survey.centre(next);
                let aside = (line.perp_dot(here - start) / span).abs() / (0.1 * span);
                let total = so_far + price * (1.0 + self.rules.stray * aside.min(1.0));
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
            let (a, b) = self.survey.ends(step);
            cell = if a == cell { b } else { a };
        }
        path.reverse();
        Some((desk.dist[to as usize], path))
    }

    /// Spreads out from several cells at once, each cell going to the one that reaches it
    /// most cheaply. Stops when `enough` says so of a cell and its price.
    pub fn spread(
        &mut self,
        desk: &mut Desk,
        from: &[u32],
        mut enough: impl FnMut(u32, f64) -> bool,
    ) {
        desk.clear(self.survey.size());
        for (owner, &cell) in from.iter().enumerate() {
            desk.set(cell, 0.0, u32::MAX);
            desk.owner[cell as usize] = owner as u32;
            desk.heap.push(Next { rank: 0.0, cell });
        }
        let mut steps = Vec::with_capacity(24);
        while let Some(Next { cell, rank }) = desk.heap.pop() {
            if desk.done[cell as usize] {
                continue;
            }
            desk.done[cell as usize] = true;
            if enough(cell, rank) {
                break;
            }
            self.steps(cell, &mut steps);
            for &(step, next) in &steps {
                if desk.done[next as usize] {
                    continue;
                }
                let total = rank + self.price(step);
                if total < desk.dist[next as usize] {
                    desk.set(next, total, step);
                    desk.owner[next as usize] = desk.owner[cell as usize];
                    desk.heap.push(Next { rank: total, cell: next });
                }
            }
        }
    }

    /// After a spread, the pairs of starting cells whose lands touch, with the price of
    /// the cheapest way between them over that border.
    pub fn borders(&mut self, desk: &Desk) -> Vec<(f64, u32, u32)> {
        let mut best: BTreeMap<(u32, u32), f64> = BTreeMap::new();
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
                    let entry = best.entry((a.min(b), a.max(b))).or_insert(f64::INFINITY);
                    *entry = entry.min(total);
                }
            }
        }
        let mut pairs: Vec<_> = best.into_iter().map(|((a, b), price)| (price, a, b)).collect();
        pairs.sort_by(|x, y| x.0.total_cmp(&y.0).then((x.1, x.2).cmp(&(y.1, y.2))));
        pairs
    }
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
