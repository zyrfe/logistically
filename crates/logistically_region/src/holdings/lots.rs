//! The lots themselves, made when somebody asks.
//!
//! A lot is worked out from the survey alone: from its reach or its district and its
//! numbers, and never from the rectangle it was asked for in. Asked for again, or as part
//! of a larger piece of country, it is the same lot with the same number.
use glam::DVec2;
use logistically_core::Rng;

use super::belts::{Reach, Squares};
use super::{Holdings, LotId, LotKind, Rules};
use crate::provinces::{Course, LandSystem, shape};

const SECTION: f64 = 1_609.344;
/// Townships are six sections square, and a district of the survey ten townships.
pub(super) const DISTRICT: f64 = 60.0 * SECTION;
const QUARTER: f64 = SECTION / 2.0;

const BELT: u64 = 1;
const RULED: u64 = 2;
const PIECE: u32 = 3;
const NUMBERS: u32 = 8;

/// A lot as the survey left it.
pub(super) struct Lot {
    pub id: LotId,
    pub shape: Vec<DVec2>,
    pub kind: LotKind,
    pub piece: usize,
    pub middle: DVec2,
    /// The way its long sides run.
    pub depth: DVec2,
}

impl LotId {
    /// The lot without the number of the piece that a border or a stream cut it into: all
    /// its pieces are taken up together.
    pub(super) fn whole(self) -> u64 {
        self.0 & !((1 << NUMBERS) - 1) & ((1 << 56) - 1)
    }
}

impl LotId {
    pub(crate) fn whole_number(self) -> u64 {
        self.whole()
    }

    /// The lot that this one makes a pair with: the next strip, or the other half of the
    /// half section. Each is the other's.
    pub(crate) fn partner(self, kind: LotKind) -> Option<LotId> {
        let whole = LotId(self.whole());
        match kind {
            LotKind::LongLot { row: 1.., .. } => Some(LotId(whole.0 ^ 1 << NUMBERS)),
            LotKind::LongLot { .. } | LotKind::Section { .. } | LotKind::Irregular => Some(LotId(whole.0 ^ 1 << 23)),
            LotKind::Block => None,
        }
    }
}

/// The rivers' own pieces, sorted into squares, for lots that end at a stream.
#[derive(Clone, Debug)]
pub(super) struct Streams {
    squares: Squares,
    pieces: Vec<(u32, u32)>,
    points: Vec<Vec<DVec2>>,
    widths: Vec<Vec<f32>>,
}

impl Streams {
    pub fn new(rivers: &[Course], half: f64) -> Streams {
        let mut squares = Squares::new(half, 8_192.0);
        let mut pieces = Vec::new();
        for (r, river) in rivers.iter().enumerate() {
            for (k, pair) in river.points.windows(2).enumerate() {
                squares.put(pair[0].min(pair[1]), pair[0].max(pair[1]), pieces.len() as u32);
                pieces.push((r as u32, k as u32));
            }
        }
        Streams { squares, pieces, points: rivers.iter().map(|r| r.points.clone()).collect(), widths: rivers.iter().map(|r| r.width.clone()).collect() }
    }

    /// The runs of rivers that come into a box, the greater rivers first.
    fn runs_in(&self, low: DVec2, high: DVec2) -> Vec<Vec<DVec2>> {
        let mut runs: Vec<(u32, u32, u32)> = Vec::new();
        for i in self.squares.near(low, high) {
            let (r, k) = self.pieces[i as usize];
            let (a, b) = (self.points[r as usize][k as usize], self.points[r as usize][k as usize + 1]);
            if !shape::boxes_meet((a.min(b), a.max(b)), (low, high)) {
                continue;
            }
            match runs.last_mut() {
                Some(run) if run.0 == r && run.2 + 1 == k => run.2 = k,
                _ => runs.push((r, k, k)),
            }
        }
        runs.into_iter().map(|(r, from, to)| self.points[r as usize][from as usize..=to as usize + 1].to_vec()).collect()
    }

    /// Whether a place is between a river's banks, or near enough to them.
    pub fn covers(&self, at: DVec2) -> bool {
        const REACH: f64 = 1_000.0;
        self.squares.near(at - REACH, at + REACH).into_iter().any(|i| {
            let (r, k) = self.pieces[i as usize];
            let line = &self.points[r as usize];
            shape::nearest_on(line[k as usize], line[k as usize + 1], at).0.distance(at) <= 0.5 * f64::from(self.widths[r as usize][k as usize]) + 20.0
        })
    }

    pub fn near(&self, at: DVec2, reach: f64) -> bool {
        self.squares.near(at - reach, at + reach).into_iter().any(|i| {
            let (r, k) = self.pieces[i as usize];
            let line = &self.points[r as usize];
            shape::nearest_on(line[k as usize], line[k as usize + 1], at).0.distance(at) <= reach
        })
    }
}

/// A block of country with its own survey lines.
#[derive(Clone, Copy, Debug)]
pub(super) struct District {
    pub low: DVec2,
    pub high: DVec2,
    pub origin: DVec2,
    pub bearing: f64,
}

fn mix(a: u64, b: u64) -> u64 {
    Rng::new(a ^ b.wrapping_mul(0xA24B_AED4_963E_E407)).next_u64()
}

impl Holdings {
    /// The district of a piece of the map that a place lies in, by its numbers.
    pub(super) fn district_at(&self, piece: usize, at: DVec2) -> (u32, u32) {
        let p = ((at - self.corners[piece]) / DISTRICT).floor();
        (p.x.max(0.0) as u32, p.y.max(0.0) as u32)
    }

    pub(super) fn district(&self, piece: usize, i: u32, j: u32) -> District {
        let low = self.corners[piece] + DVec2::new(f64::from(i), f64::from(j)) * DISTRICT;
        let high = low + DISTRICT;
        let bearing = self.bearings.get(&(piece as u32, i, j)).copied().unwrap_or(0.0);
        // A grid square with the district starts from its corner, and has whole sections.
        District { low, high, origin: if bearing == 0.0 { low } else { (low + high) / 2.0 }, bearing }
    }

    /// The bearing of a district's lines. Where there are only long lots they run with the
    /// greatest rivers near by; where sections lie behind the rivers, by the needle of
    /// whoever surveyed them; elsewhere true to the compass.
    pub(super) fn bearing_of(&self, piece: usize, i: u32, j: u32) -> f64 {
        match self.provinces.all()[piece].system {
            LandSystem::LongLots => {}
            LandSystem::LongLotsThenSections => {
                let mut rng = Rng::new(mix(self.seed ^ 0x6E65_6564, (piece as u64) << 16 | u64::from(i) << 8 | u64::from(j)));
                return rng.range(-self.rules.needle, self.rules.needle);
            }
            LandSystem::Sections | LandSystem::Irregular => return 0.0,
        }
        let low = self.corners[piece] + DVec2::new(f64::from(i), f64::from(j)) * DISTRICT;
        let middle = low + DISTRICT / 2.0;
        let mut trend = DVec2::ZERO;
        for r in self.squares.near(low, low + DISTRICT) {
            let reach: &Reach = &self.reaches[r as usize];
            let at = reach.point(DVec2::new(reach.length / 2.0, 0.0));
            let near = (-(at.distance(middle) / (0.4 * DISTRICT)).powi(2)).exp();
            // Twice the angle, so that up the river and down it are the same way.
            trend += DVec2::from_angle(2.0 * reach.along.to_angle()) * reach.length * near;
        }
        let bearing = trend.to_angle() / 2.0;
        if trend.length() < SECTION { 0.0 } else { bearing }
    }

    /// A small rectangle that a lot is sure to come into, from its number alone.
    pub(super) fn whereabouts(&self, id: LotId) -> Option<(DVec2, DVec2)> {
        let bits = |from: u32, count: u32| id.0 >> from & ((1 << count) - 1);
        let number = |from: u32| bits(from, 14) as f64 - 8192.0;
        if bits(54, 2) == BELT {
            let reach = self.reaches.get(bits(26, 28) as usize)?;
            let side = if bits(25, 1) == 0 { 1.0 } else { -1.0 };
            let ring = reach.lot(side, bits(22, 3) as usize, number(NUMBERS) as i64, self.rules.lot_depth());
            return (!ring.is_empty()).then(|| shape::bounds(&ring));
        }
        let piece = bits(46, 8) as usize;
        let place = DVec2::new(number(23), number(NUMBERS)) + 0.5;
        let province = self.provinces.all().get(piece)?;
        if province.system == LandSystem::Irregular {
            let stake = self.stake(place.x.floor() as i64, place.y.floor() as i64);
            return Some((stake - 1.5 * self.rules.irregular, stake + 1.5 * self.rules.irregular));
        }
        let district = self.district(piece, bits(42, 4) as u32, bits(38, 4) as u32);
        let size = if province.system == LandSystem::LongLots { DVec2::new(self.rules.lot_width, self.rules.lot_depth()) } else { DVec2::splat(QUARTER) };
        let along = DVec2::from_angle(district.bearing);
        let at = district.origin + along * (place.x * size.x) + along.perp() * (place.y * size.y);
        let reach = size.length() / 2.0;
        Some((at - reach, at + reach))
    }

    /// Every lot whose box meets a rectangle, whether surveyed yet or not.
    pub(super) fn each_lot(&self, low: DVec2, high: DVec2, each: &mut dyn FnMut(Lot)) {
        let (low, high) = (low.max(DVec2::splat(-self.half)), high.min(DVec2::splat(self.half)));
        if low.cmpgt(high).any() {
            return;
        }
        for i in self.squares.near(low, high) {
            let reach = &self.reaches[i as usize];
            if shape::boxes_meet((low, high), (reach.low, reach.high)) {
                self.belt_lots(i, low, high, each);
            }
        }
        let rectangle = vec![low, DVec2::new(high.x, low.y), high, DVec2::new(low.x, high.y)];
        for piece in 0..self.provinces.all().len() {
            let outline = self.provinces.shape(piece);
            if !shape::boxes_meet((low, high), (outline.low, outline.high)) {
                continue;
            }
            let whole = self.provinces.clear_of_borders(low, high);
            if whole && self.provinces.piece_at(low) != Some(piece) {
                continue;
            }
            if !whole && outline.runs_in(low, high).is_empty() && !outline.contains(rectangle[0]) {
                continue;
            }
            match self.provinces.all()[piece].system {
                LandSystem::Irregular => self.irregular_lots(piece, low, high, each),
                system => {
                    let (from, to) = (self.district_at(piece, low.max(outline.low)), self.district_at(piece, high.min(outline.high)));
                    for j in from.1..=to.1 {
                        for i in from.0..=to.0 {
                            self.ruled_lots(piece, (i, j), system == LandSystem::LongLots, low, high, each);
                        }
                    }
                }
            }
        }
    }

    /// Cuts reserves out of a lot, numbers what is left, and passes on what is dry.
    fn pass_on(&self, base: u64, number: usize, ring: Vec<DVec2>, kind: LotKind, piece: usize, depth: DVec2, each: &mut dyn FnMut(Lot)) {
        if number >= 1 << (NUMBERS - PIECE) {
            return;
        }
        let (low, high) = shape::bounds(&ring);
        let mut parts = vec![ring];
        for block in self.blocks.iter().filter(|b| b.reserve) {
            if shape::boxes_meet((low, high), (block.low, block.high)) {
                parts = parts.iter().flat_map(|p| shape::outside(p, &block.outline)).collect();
            }
        }
        for (part, shape) in parts.into_iter().take(1 << PIECE).enumerate() {
            let middle = shape::inner_point(&shape);
            if !self.wet.at(middle).copied().unwrap_or(true) {
                each(Lot { id: LotId(base | (number as u64) << PIECE | part as u64), shape, kind, piece, middle, depth });
            }
        }
    }

    fn belt_lots(&self, i: u32, low: DVec2, high: DVec2, each: &mut dyn FnMut(Lot)) {
        let reach = &self.reaches[i as usize];
        let depth = self.rules.lot_depth();
        let corners = [low, DVec2::new(high.x, low.y), high, DVec2::new(low.x, high.y)].map(|p| reach.place(p));
        let own: Vec<DVec2> = reach.domain.iter().map(|p| reach.place(*p)).collect();
        let (asked, held) = (shape::bounds(&corners), shape::bounds(&own));
        let (from, to) = (asked.0.max(held.0), asked.1.min(held.1));
        if from.cmpgt(to).any() {
            return;
        }
        for (s, side) in [1.0, -1.0].into_iter().enumerate() {
            let (near, far) = if side > 0.0 { (from.y, to.y) } else { (-to.y, -from.y) };
            for row in 0..reach.rows {
                // The first row starts at the water, which may be over the middle line.
                if far < row as f64 * depth && row > 0 || near > (row + 1) as f64 * depth {
                    continue;
                }
                let ((first, last), _) = reach.numbers(side, row, depth);
                for number in ((from.x / reach.lot).floor() as i64).clamp(first, last)..=((to.x / reach.lot).floor() as i64).clamp(first, last) {
                    let ring = reach.lot(side, row, number, depth);
                    if ring.is_empty() || !shape::boxes_meet((low, high), shape::bounds(&ring)) {
                        continue;
                    }
                    let base = BELT << 54 | u64::from(i) << 26 | (s as u64) << 25 | (row as u64) << 22 | ((number + 8192) as u64 & 0x3FFF) << NUMBERS;
                    let kind = LotKind::LongLot { row: row as u8 + 1, number: number as i32 + 1 };
                    let mut count = 0;
                    self.by_piece(ring, |piece, ring| {
                        count += 1;
                        if self.rules.rows(self.provinces.all()[piece].system) > 0 {
                            self.pass_on(base, count - 1, ring, kind, piece, reach.along.perp() * side, each);
                        }
                    });
                }
            }
        }
    }

    /// A lot cut up by the borders that pass through it.
    fn by_piece(&self, ring: Vec<DVec2>, mut each: impl FnMut(usize, Vec<DVec2>)) {
        let (low, high) = shape::bounds(&ring);
        if self.provinces.clear_of_borders(low, high) {
            if let Some(piece) = self.provinces.piece_at(low) {
                each(piece, ring);
            }
            return;
        }
        for piece in 0..self.provinces.all().len() {
            let outline = self.provinces.shape(piece);
            if shape::boxes_meet((low, high), (outline.low, outline.high)) {
                for part in outline.inside(ring.clone()) {
                    each(piece, part);
                }
            }
        }
    }

    fn in_piece(&self, piece: usize, ring: Vec<DVec2>) -> Vec<Vec<DVec2>> {
        let (low, high) = shape::bounds(&ring);
        if self.provinces.clear_of_borders(low, high) {
            return if self.provinces.piece_at(low) == Some(piece) { vec![ring] } else { Vec::new() };
        }
        self.provinces.shape(piece).inside(ring)
    }

    fn ruled_lots(&self, piece: usize, (i, j): (u32, u32), long: bool, low: DVec2, high: DVec2, each: &mut dyn FnMut(Lot)) {
        let district = self.district(piece, i, j);
        let (low, high) = (low.max(district.low), high.min(district.high));
        if low.cmpgt(high).any() {
            return;
        }
        let along = DVec2::from_angle(district.bearing);
        let across = along.perp();
        let size = if long { DVec2::new(self.rules.lot_width, self.rules.lot_depth()) } else { DVec2::splat(QUARTER) };
        let corners = [low, DVec2::new(high.x, low.y), high, DVec2::new(low.x, high.y)].map(|p| DVec2::new((p - district.origin).dot(along), (p - district.origin).dot(across)) / size);
        let (from, to) = shape::bounds(&corners);
        // Rounding must not add a row beyond the last.
        let (from, to) = ((from + 1e-9).floor(), (to - 1e-9).floor());
        let fronted = self.rules.rows(self.provinces.all()[piece].system) > 0;
        for b in from.y as i64..=to.y as i64 {
            for a in from.x as i64..=to.x as i64 {
                let point = |x: i64, y: i64| district.origin + along * (x as f64 * size.x) + across * (y as f64 * size.y);
                let mut ring = vec![point(a, b), point(a + 1, b), point(a + 1, b + 1), point(a, b + 1)];
                let bounds = shape::bounds(&ring);
                if !shape::boxes_meet((low, high), bounds) {
                    continue;
                }
                if bounds.0.cmplt(district.low - 1e-6).any() || bounds.1.cmpgt(district.high + 1e-6).any() {
                    for (on, keep) in [(district.low, DVec2::X), (district.low, DVec2::Y), (district.high, DVec2::NEG_X), (district.high, DVec2::NEG_Y)] {
                        ring = shape::clip(&ring, on, keep);
                    }
                    if shape::area(&ring) < shape::NOTHING || !shape::boxes_meet((low, high), shape::bounds(&ring)) {
                        continue;
                    }
                }
                let mut parts = self.in_piece(piece, ring);
                if fronted && !parts.is_empty() {
                    for r in self.squares.near(bounds.0, bounds.1) {
                        let reach = &self.reaches[r as usize];
                        if shape::boxes_meet(bounds, (reach.low, reach.high)) {
                            parts = parts.iter().flat_map(|p| shape::outside(p, &reach.domain)).collect();
                        }
                    }
                }
                let base = RULED << 54 | (piece as u64) << 46 | u64::from(i & 15) << 42 | u64::from(j & 15) << 38 | ((a + 8192) as u64 & 0x3FFF) << 23 | ((b + 8192) as u64 & 0x3FFF) << NUMBERS;
                let kind = if long {
                    LotKind::LongLot { row: 0, number: a as i32 }
                } else {
                    let (x, y) = (a.div_euclid(2), b.div_euclid(2));
                    let (column, row) = (x.rem_euclid(6) as u8, y.rem_euclid(6) as u8);
                    // From the north-east corner, back and forth down to the south-east.
                    let section = row * 6 + if row % 2 == 0 { 6 - column } else { column + 1 };
                    LotKind::Section {
                        township: [x.div_euclid(6) as i32, y.div_euclid(6) as i32],
                        section,
                        quarter: (a.rem_euclid(2) + 2 * b.rem_euclid(2)) as u8,
                    }
                };
                for (n, part) in parts.into_iter().enumerate() {
                    self.pass_on(base, n, part, kind, piece, across, each);
                }
            }
        }
    }

    /// Where the first settler of a cell of irregular country drove a stake.
    fn stake(&self, x: i64, z: i64) -> DVec2 {
        let mut rng = Rng::new(mix(self.seed ^ 0x57A6, (x as u64) << 32 ^ (z as u64 & 0xFFFF_FFFF)));
        let off = DVec2::new(rng.unit(), rng.unit()) * 0.8 + 0.1;
        (DVec2::new(x as f64, z as f64) + off) * self.rules.irregular
    }

    /// A corner moved to the nearest crest where the ground swells and to the nearest
    /// hollow where it dips. It never jumps, so that a corner shared by three holdings is
    /// moved alike for each.
    fn to_the_lie(&self, at: DVec2) -> DVec2 {
        let span = 0.5 * self.heights.cell();
        let h = |p: DVec2| f64::from(self.heights.sample(p.clamp(DVec2::splat(1.0 - self.half), DVec2::splat(self.half - 1.0))).unwrap_or(0.0));
        let (e, w, s, n) = (h(at + DVec2::X * span), h(at - DVec2::X * span), h(at + DVec2::Y * span), h(at - DVec2::Y * span));
        let up = DVec2::new(e - w, s - n) / (2.0 * span);
        let swell = h(at) - (e + w + s + n) / 4.0;
        at + up / (up.length() + 0.01) * (swell / 6.0).tanh() * 0.14 * self.rules.irregular
    }

    fn irregular_lots(&self, piece: usize, low: DVec2, high: DVec2, each: &mut dyn FnMut(Lot)) {
        let size = self.rules.irregular;
        let (from, to) = ((low / size).floor() - 2.0, (high / size).floor() + 2.0);
        for z in from.y as i64..=to.y as i64 {
            for x in from.x as i64..=to.x as i64 {
                let stake = self.stake(x, z);
                if (stake - low).cmplt(DVec2::splat(-2.0 * size)).any() || (stake - high).cmpgt(DVec2::splat(2.0 * size)).any() {
                    continue;
                }
                let mut ring = [(-2.0, -2.0), (2.0, -2.0), (2.0, 2.0), (-2.0, 2.0)].map(|(a, b)| stake + DVec2::new(a, b) * size).to_vec();
                for dz in -2..=2 {
                    for dx in -2..=2 {
                        if dx != 0 || dz != 0 {
                            let other = self.stake(x + dx, z + dz);
                            ring = shape::clip(&ring, (stake + other) / 2.0, stake - other);
                        }
                    }
                }
                let ring: Vec<DVec2> = ring.into_iter().map(|p| self.to_the_lie(p)).collect();
                let bounds = shape::bounds(&ring);
                if !shape::boxes_meet((low, high), bounds) {
                    continue;
                }
                let base = RULED << 54 | (piece as u64) << 46 | ((x + 8192) as u64 & 0x3FFF) << 23 | ((z + 8192) as u64 & 0x3FFF) << NUMBERS;
                let mut n = 0;
                for part in self.in_piece(piece, ring) {
                    let streams = self.streams.runs_in(bounds.0, bounds.1);
                    for part in if streams.is_empty() { vec![part] } else { shape::split(part, &streams) } {
                        self.pass_on(base, n, part, LotKind::Irregular, piece, DVec2::Y, each);
                        n += 1;
                    }
                }
            }
        }
    }

    pub(crate) fn turn_of(&self, id: LotId) -> f32 {
        self.turn(id)
    }

    /// A lot's place in the order in which its neighbourhood is taken up, 0 to 1.
    pub(super) fn turn(&self, id: LotId) -> f32 {
        ((mix(self.seed ^ 0x7075_726E, id.whole()) >> 40) as f64 / (1u64 << 24) as f64) as f32
    }
}

impl Rules {
    /// Metres from the front of a long lot to its back.
    pub fn lot_depth(&self) -> f64 {
        self.lot_width * self.lot_shape
    }

    /// Rows of long lots on each side of a river under a land system.
    pub(super) fn rows(&self, system: LandSystem) -> usize {
        match system {
            LandSystem::LongLots => self.rows_alone,
            LandSystem::LongLotsThenSections => self.rows_before_sections,
            LandSystem::Sections | LandSystem::Irregular => 0,
        }
    }
}
