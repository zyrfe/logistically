//! The ground at 64 m, kept in sheets as it is asked for, and the slopes that send
//! something down.
//!
//! Every square of ground steep enough is a source. The way down from it is followed over
//! the ground with some momentum, so that snow crosses a valley floor instead of turning
//! along it, until the sight line back to the source is too flat for anything to have come
//! so far. Each square on the way remembers who passes and what share of releases get
//! there. A line's risk is then the sum over the sources whose way it crosses, which does
//! not depend on how finely the ground is cut up: a source counts for its area over the
//! area of one release.
use super::season::Place;
use super::{Country, Earth, Kind, Rules};
use glam::DVec2;
use logistically_core::Ground;
use std::collections::HashMap;

/// Metres from one point of a way down to the next: less than a square, so that none is
/// stepped over.
const STEP: f64 = 48.0;
/// Metres across a square, and squares along a sheet.
pub(super) const CELL: f64 = 64.0;
const SHEET: i32 = 32;
pub(super) const SHEET_WIDTH: f64 = CELL * SHEET as f64;

pub(super) type Cell = (i32, i32);

pub(super) fn cell_of(at: DVec2) -> Cell {
    ((at.x / CELL).floor() as i32, (at.y / CELL).floor() as i32)
}

pub(super) fn middle_of(cell: Cell) -> DVec2 {
    DVec2::new(cell.0 as f64 + 0.5, cell.1 as f64 + 0.5) * CELL
}

fn sheet_of(cell: Cell) -> (Cell, usize) {
    (
        (cell.0.div_euclid(SHEET), cell.1.div_euclid(SHEET)),
        (cell.1.rem_euclid(SHEET) * SHEET + cell.0.rem_euclid(SHEET)) as usize,
    )
}

/// The middle of the sheet a cell of sheets names.
pub(super) fn sheets_within(at: DVec2, reach: f64) -> impl Iterator<Item = Cell> {
    let (low, high) = (((at - reach) / SHEET_WIDTH).floor(), ((at + reach) / SHEET_WIDTH).floor());
    (low.y as i32..=high.y as i32).flat_map(move |z| (low.x as i32..=high.x as i32).map(move |x| (x, z)))
}

/// One square of a slope that sends something down.
#[derive(Clone, Copy, Debug)]
pub(super) struct Source {
    pub kind: Kind,
    pub cell: Cell,
    pub height: f64,
    /// Releases a year from this square for each unit of the place's yearly trigger.
    pub share: f64,
    /// Degrees of slope there.
    pub angle: f64,
    /// Metres wide when it comes down.
    pub width: f64,
    /// Which place's weather it has.
    pub place: usize,
    /// Whether it gathers water.
    pub hollow: bool,
    /// The sight angles, back to the source, that all releases reach and that one in a
    /// hundred does.
    pub reach: [f64; 2],
}

impl Source {
    /// The share of releases that reach a point with this sight angle.
    fn share_at(&self, sight: f64, rules: &Rules) -> f64 {
        rules.farthest.powf(((self.reach[0] - sight) / (self.reach[0] - self.reach[1])).clamp(0.0, 1.0))
    }
}

#[derive(Clone, Copy, Debug)]
struct Pass {
    square: u16,
    source: u32,
    /// Share of releases that come to the edge of the square.
    share: f32,
    /// Metres on the way so far for each metre as the crow flies.
    winding: f32,
}

#[derive(Clone, Debug, Default)]
struct Sheet {
    heights: Vec<f32>,
    passes: Vec<Pass>,
    settled: bool,
    traced: bool,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Relief {
    names: HashMap<Cell, usize>,
    sheets: Vec<Sheet>,
    last: Option<(Cell, usize)>,
    pub sources: Vec<Source>,
    catchments: HashMap<Cell, f64>,
}

fn ramp(v: f64, from: f64, to: f64) -> f64 {
    ((v - from) / (to - from)).clamp(0.0, 1.0)
}

impl Relief {
    fn sheet(&mut self, ground: &dyn Ground, name: Cell) -> usize {
        if let Some((last, i)) = self.last
            && last == name
        {
            return i;
        }
        let i = *self.names.entry(name).or_insert_with(|| {
            let mut heights = Vec::with_capacity((SHEET * SHEET) as usize);
            for iz in 0..SHEET {
                for ix in 0..SHEET {
                    let at = middle_of((name.0 * SHEET + ix, name.1 * SHEET + iz));
                    heights.push(ground.height(at.x, at.y));
                }
            }
            self.sheets.push(Sheet { heights, ..Sheet::default() });
            self.sheets.len() - 1
        });
        self.last = Some((name, i));
        i
    }

    pub fn height(&mut self, ground: &dyn Ground, cell: Cell) -> f64 {
        let (name, square) = sheet_of(cell);
        let sheet = self.sheet(ground, name);
        self.sheets[sheet].heights[square] as f64
    }

    /// The height at a point and which way and how fast the ground falls there, blended
    /// between the middles of the squares.
    fn lie(&mut self, ground: &dyn Ground, at: DVec2) -> (f64, DVec2) {
        let f = at / CELL - 0.5;
        let (low, t) = (f.floor(), f - f.floor());
        let (ix, iz) = (low.x as i32, low.y as i32);
        let a = self.height(ground, (ix, iz));
        let b = self.height(ground, (ix + 1, iz));
        let c = self.height(ground, (ix, iz + 1));
        let d = self.height(ground, (ix + 1, iz + 1));
        let height = (a + (b - a) * t.x) * (1.0 - t.y) + (c + (d - c) * t.x) * t.y;
        let fall = DVec2::new((a - b) * (1.0 - t.y) + (c - d) * t.y, (a - c) * (1.0 - t.x) + (b - d) * t.x) / CELL;
        (height, fall)
    }

    /// Which way and how fast a square falls, from its four neighbours.
    pub fn fall(&mut self, ground: &dyn Ground, (x, z): Cell) -> DVec2 {
        DVec2::new(
            self.height(ground, (x - 1, z)) - self.height(ground, (x + 1, z)),
            self.height(ground, (x, z - 1)) - self.height(ground, (x, z + 1)),
        ) / (2.0 * CELL)
    }

    /// Finds the sources in a sheet and follows each down, once.
    pub fn trace_sheet(&mut self, country: &Country, name: Cell, rules: &Rules, place: &mut dyn FnMut(DVec2, f64) -> (usize, Place)) {
        let i = self.sheet(country.ground, name);
        if std::mem::replace(&mut self.sheets[i].traced, true) {
            return;
        }
        // The least slope that sends anything down.
        let least = rules.earth_slope[0].min(rules.snow_slope[0]).to_radians().tan();
        for iz in 0..SHEET {
            for ix in 0..SHEET {
                let cell = (name.0 * SHEET + ix, name.1 * SHEET + iz);
                let fall = self.fall(country.ground, cell);
                if fall.length() > least {
                    self.start(country, cell, fall, rules, place);
                }
            }
        }
    }

    fn start(&mut self, country: &Country, cell: Cell, fall: DVec2, rules: &Rules, place: &mut dyn FnMut(DVec2, f64) -> (usize, Place)) {
        let ground = country.ground;
        let at = middle_of(cell);
        let height = self.height(ground, cell);
        if height < 0.0 {
            return;
        }
        let angle = fall.length().atan().to_degrees();
        let (id, weather) = place(at, height);
        let earth = country.earth.map_or_else(|| guess(angle, &weather), |earth| earth(at));
        let add = |relief: &mut Relief, kind, share: f64, width, hollow| {
            let source = Source { kind, cell, height, share, angle, width, place: id, hollow, reach: [90.0, 0.0] };
            if share * weather.yearly_trigger(kind) > 1e-6 {
                relief.follow(country, source, rules);
            }
        };

        let snowy = snow_lies(angle, rules);
        if snowy > 0.0 && weather.yearly_trigger(Kind::Avalanche) > 1e-3 {
            let length = self.snow_length(ground, cell, rules);
            let width = (length * rules.slab[0]).clamp(rules.slab[1], rules.slab[2]);
            // The sun is taken to stand in the south (the reference climate's side).
            let shade = 1.0 - rules.shade * fall.normalize().y;
            let trees = if earth.wooded { rules.in_trees } else { 1.0 };
            add(self, Kind::Avalanche, snowy * shade * trees * rules.large * CELL * CELL / (length * width), width, false);
        }

        // Earth is looked at in every other square each way: slopes of it are broad.
        if cell.0 % 2 == 0 && cell.1 % 2 == 0 && !earth.rock {
            let steep = ramp(angle, rules.earth_slope[0], rules.earth_slope[1]) * (earth.soil as f64 / 1.5).min(1.0);
            if steep > 0.0 {
                let around: f64 = [(2, 0), (-2, 0), (0, 2), (0, -2)].iter().map(|d| self.height(ground, (cell.0 + d.0, cell.1 + d.1))).sum();
                let hollow = ramp(around / 4.0 - height, 2.0, 12.0);
                let share = rules.slides * steep * (1.0 + (rules.hollow - 1.0) * hollow) * 4.0 * CELL * CELL / 1.0e6 / 12.0;
                add(self, Kind::Slide, share, rules.slide_width, hollow > 0.5);
            }
        }

        if earth.rock {
            let crag = ramp(angle, rules.rock_slope[0], rules.rock_slope[1]);
            let share = rules.rockfalls * crag * CELL * CELL / 1.0e6 / 12.0;
            add(self, Kind::Rockfall, share, 15.0, false);
        }
    }

    /// Metres down the slope of the start zone a square lies in.
    fn snow_length(&mut self, ground: &dyn Ground, cell: Cell, rules: &Rules) -> f64 {
        let mut length = CELL;
        for way in [1.0, -1.0] {
            let mut at = middle_of(cell);
            for _ in 0..12 {
                let (_, fall) = self.lie(ground, at);
                if snow_lies(fall.length().atan().to_degrees(), rules) <= 0.0 {
                    break;
                }
                at += fall.normalize() * way * CELL;
                length += CELL;
            }
        }
        (length - 2.0 * CELL).max(CELL)
    }

    fn follow(&mut self, country: &Country, source: Source, rules: &Rules) {
        let id = self.sources.len() as u32;
        let (way, reach) = self.way_down(country.ground, &source, rules);
        let source = Source { reach, ..source };
        self.sources.push(source);
        let start = middle_of(source.cell);
        let (mut last, mut share) = (None, 1.0f64);
        for (i, (at, sight)) in way.into_iter().enumerate() {
            let cell = cell_of(at);
            let before = share;
            share = share.min(source.share_at(sight, rules));
            if last == Some(cell) {
                continue;
            }
            last = Some(cell);
            let winding = (i as f64 * STEP / at.distance(start).max(1.0)).max(1.0) as f32;
            let (name, square) = sheet_of(cell);
            let sheet = self.sheet(country.ground, name);
            let sheet = &mut self.sheets[sheet];
            sheet.passes.push(Pass { square: square as u16, source: id, share: before as f32, winding });
            sheet.settled = false;
        }
    }

    /// The way down from a source with the sight angle back to it, and its reach.
    pub fn way_down(&mut self, ground: &dyn Ground, source: &Source, rules: &Rules) -> (Vec<(DVec2, f64)>, [f64; 2]) {
        let momentum = if source.kind == Kind::Slide { 0.25 } else { 0.6 };
        let gentle = 10f64.to_radians().tan();
        let mut at = middle_of(source.cell);
        let (mut before, fall) = self.lie(ground, at);
        let mut heading = fall.normalize_or_zero();
        let mut way = vec![(at, 90.0)];
        let mut run = 0.0;
        let mut beta = None;
        // The sight angles that nearly all and hardly any reach.
        let mut reach = match source.kind {
            Kind::Avalanche => [rules.near_angle, 15.0],
            Kind::Slide => {
                let [near, far] = if source.hollow { rules.flow_reach } else { rules.slide_reach };
                let gentler = (near - source.angle).max(0.0);
                [near - gentler, (far - gentler).max(8.0)]
            }
            _ => rules.rock_reach,
        };
        while run < rules.reach {
            let (_, fall) = self.lie(ground, at);
            heading = (heading * momentum + fall / 30f64.to_radians().tan()).normalize_or(heading);
            at += heading * STEP;
            run += STEP;
            let height = self.lie(ground, at).0;
            let sight = ((source.height - height) / run).atan().to_degrees();
            if source.kind == Kind::Avalanche && beta.is_none() && run > 2.0 * STEP && (before - height) / STEP <= gentle {
                beta = Some(sight);
                reach[1] = (rules.runout[0] * sight - rules.runout[1]).max(12.0);
                reach[0] = reach[0].max(reach[1] + 4.0);
            }
            if sight < reach[1] {
                break;
            }
            way.push((at, sight));
            before = height;
        }
        (way, reach)
    }

    /// The sources whose way passes a square, and the share of each that gets to a point in
    /// it.
    pub fn passing(&mut self, ground: &dyn Ground, cell: Cell, to: DVec2, rules: &Rules, mut each: impl FnMut(u32, f64)) {
        let height = self.lie(ground, to).0;
        let (name, square) = sheet_of(cell);
        let sheet = self.sheet(ground, name);
        let sheet = &mut self.sheets[sheet];
        if !sheet.settled {
            sheet.passes.sort_unstable_by_key(|p| (p.square, p.source));
            sheet.settled = true;
        }
        let from = sheet.passes.partition_point(|p| (p.square as usize) < square);
        for pass in sheet.passes[from..].iter().take_while(|p| p.square as usize == square) {
            let source = &self.sources[pass.source as usize];
            let run = middle_of(source.cell).distance(to) * pass.winding as f64;
            let sight = if run < CELL { 90.0 } else { ((source.height - height) / run).atan().to_degrees() };
            each(pass.source, source.share_at(sight, rules).min(pass.share as f64));
        }
    }

    /// The lowest of the eight squares round one, if it is lower.
    fn drains_to(&mut self, ground: &dyn Ground, cell: Cell) -> Option<Cell> {
        let here = self.height(ground, cell);
        let mut best = (0.0, None);
        for (dx, dz) in ROUND {
            let next = (cell.0 + dx, cell.1 + dz);
            let drop = (here - self.height(ground, next)) / if dx != 0 && dz != 0 { std::f64::consts::SQRT_2 } else { 1.0 };
            if drop > best.0 {
                best = (drop, Some(next));
            }
        }
        best.1
    }

    /// Square kilometres of ground that drain through a square, counted up to a limit.
    /// Water is stopped by any hollow of the ground, so this can fall short.
    pub fn catchment(&mut self, ground: &dyn Ground, cell: Cell, most: f64) -> f64 {
        if let Some(area) = self.catchments.get(&cell) {
            return *area;
        }
        let limit = (most * 1.0e6 / (CELL * CELL)) as usize;
        let mut found = vec![cell];
        let mut next = 0;
        while next < found.len() && found.len() < limit {
            let here = found[next];
            next += 1;
            for (dx, dz) in ROUND {
                let up = (here.0 + dx, here.1 + dz);
                if self.drains_to(ground, up) == Some(here) {
                    found.push(up);
                }
            }
        }
        let area = found.len() as f64 * CELL * CELL / 1.0e6;
        self.catchments.insert(cell, area);
        area
    }
}

const ROUND: [Cell; 8] = [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)];

/// How freely snow starts on a slope of so many degrees.
pub(super) fn snow_lies(angle: f64, rules: &Rules) -> f64 {
    let s = rules.snow_slope;
    ramp(angle, s[0], s[1]) * (1.0 - ramp(angle, s[2], s[3]))
}

/// Soil, rock and trees where nobody has said: soil thins with the slope, rock shows on
/// the steepest, and trees grow where the warmest month is over 10 C and there is rain.
pub(super) fn guess(angle: f64, weather: &Place) -> Earth {
    Earth {
        soil: (3.0 * (1.0 - angle / 45.0)).max(0.0) as f32,
        rock: angle >= 42.0,
        wooded: weather.warmest > 10.0 && weather.yearly > 400.0,
    }
}
