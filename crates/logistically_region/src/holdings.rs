//! Who holds the land, lot by lot.
//!
//! The country is kept at two grains. A coarse field over the whole map says of every cell
//! how it is laid out, when it was surveyed and what share has been taken up. The lots
//! themselves, of which there would be millions, are made as polygons only where somebody
//! asks (`lots`), always the same ones. Each lot has a turn between 0 and 1 drawn from the
//! seed, and is taken once the share taken where it stands has reached its turn; so the
//! lots agree with the field, and as the share never falls nothing taken is given back.
//!
//! - River banks and lake shores in the provinces that favour them are laid out in long
//!   lots, reach by reach (`belts`). A usual rang lot was 3 arpents by 30 (source), here
//!   175.4 m by 1,754 m, and that is the size used. The second row begins at the road
//!   along the back of the first.
//! - Ruled country is the American public survey: townships of 36 sections, each a mile
//!   square, taken up by the quarter. Its roads run on the section lines and take their
//!   width from the land on both sides. The Canadian Dominion survey set 66 or 99 feet
//!   aside for a road between sections; this does not, so that sections tile the country
//!   with no strips between them. There are no correction lines, as the map is flat: each
//!   district has its own origin instead, and in old river provinces its own bearing, as the
//!   needle of its surveyor had.
//! - Irregular country is cut into holdings of any shape, whose corners seek crests and
//!   hollows and which end at every river.
//!
//! Time goes by years. [`Holdings::advance`] carries the country forward; what it does
//! depends only on the seed, the country and the [`Record`] of what has happened, which is
//! all that needs saving.
mod belts;
mod lots;
mod way;

pub(crate) use way::taken_from;
pub use way::{Passage, Taking};

use glam::DVec2;
use logistically_core::{Date, Ground, PartyId, Rng};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::field::Field;
use crate::provinces::{Courses, LandSystem, Organised, Provinces, RailwayAid, Standing, shape};
use crate::tenure::{Lines, ProvinceId, Survey, Tenure};
use crate::viability::{Attraction, Layer, Settlement, Viability};
use crate::waters::Waters;
use belts::{Reach, Squares};
use lots::{District, Lot, Streams};

/// Every tunable number of the holdings. "Source" marks a published figure that was looked
/// up; the rest are judgement.
#[derive(Clone, PartialEq, Debug)]
pub struct Rules {
    /// Metres across a cell of the coarse field.
    pub cell: f64,

    // Long lots.
    /// Metres across a long lot. Source: 3 arpents (Canadian Encyclopedia: a usual holding
    /// was 3 by 30), at 58.47 m to the arpent.
    pub lot_width: f64,
    /// Depth of a long lot as a multiple of its width. Source: the same.
    pub lot_shape: f64,
    /// Rows of long lots each side of a river where sections lie behind, and where nothing
    /// but long lots does.
    pub rows_before_sections: usize,
    pub rows_alone: usize,
    /// Metres between the cross roads that join one row to the next.
    pub cross_roads: f64,
    /// Metres that a front may wander from a straight reach of it.
    pub wander: f64,
    /// Metres long that a reach may be, at least (unless it cannot) and at most.
    pub shortest_reach: f64,
    pub longest_reach: f64,
    /// Square metres of lake that has long lots on its shore.
    pub front_lake: f64,

    /// The most that old surveys in river provinces were turned from true north, radians.
    pub needle: f64,

    /// Metres from one irregular holding to the next: about 64 hectares each.
    pub irregular: f64,

    // Taking up.
    /// The value of the land layer of the viability at which nobody farms, and at which
    /// all that can be is taken in the end.
    pub poorest: f32,
    pub good: f32,
    /// The most of any neighbourhood that is ever taken.
    pub fullest: f32,
    /// The year the oldest settlements began to spread, as far back as time is followed.
    pub begins: i32,
    /// The year on whose first day the settlements are as given, and the game begins.
    pub settled_year: i32,
    /// Years old that a settlement of 250 people is, how many more for each doubling, and
    /// the most.
    pub town_age: (f64, f64, f64),
    /// Metres a year that farms spread from a settlement over good land.
    pub spread: f64,
    /// How much further off land seems when it is at its poorest, and beside water.
    pub poor_seems: f64,
    pub water_seems: f64,
    /// Metres from a settlement beyond which its farms do not go.
    pub town_reach: f64,
    /// Metres from a settlement in which what it adds to the price of land falls to about
    /// a third.
    pub town_worth: f64,
    /// Metres from water that count as beside it.
    pub beside_water: f64,
    /// Years in which about two thirds of a neighbourhood is taken once it is opened.
    pub filling: f64,
    /// The same where a station or the like draws people at full strength.
    pub drawn_filling: f64,
    /// Years that the surveyors go ahead of the settlers.
    pub survey_ahead: f64,

    // Large holdings.
    /// Reserves in each piece of new country, at most, and metres from the middle to the
    /// edge, least and most.
    pub reserves: usize,
    pub reserve_size: (f64, f64),
    /// Metres a reserve keeps from settlements.
    pub reserve_clear: f64,
    /// Kilometres along each side of a land company's block, across and down.
    pub company_block: (f64, f64),
}

impl Default for Rules {
    fn default() -> Rules {
        Rules {
            cell: 2_048.0,
            lot_width: 175.4,
            lot_shape: 10.0,
            rows_before_sections: 2,
            rows_alone: 4,
            cross_roads: 24.0 * 175.4,
            wander: 500.0,
            shortest_reach: 3_000.0,
            longest_reach: 16_000.0,
            front_lake: 20.0e6,
            needle: 0.2,
            irregular: 800.0,
            poorest: 0.12,
            good: 0.5,
            fullest: 0.94,
            begins: 1780,
            settled_year: 1870,
            town_age: (14.0, 16.0, 82.0),
            spread: 190.0,
            poor_seems: 2.6,
            water_seems: 0.6,
            town_reach: 45_000.0,
            town_worth: 3_000.0,
            beside_water: 2_500.0,
            filling: 12.0,
            drawn_filling: 4.0,
            survey_ahead: 4.0,
            reserves: 2,
            reserve_size: (6_000.0, 14_000.0),
            reserve_clear: 6_000.0,
            company_block: (38.6, 29.0),
        }
    }
}

/// One lot, or one piece of a lot that a border, a stream or a reserve has cut. The same
/// lot has the same number in every game with the same seed and country.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub struct LotId(pub u64);

/// Who holds a piece of land.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Holder {
    /// The public domain.
    Crown,
    /// Whoever took it up, or has it from them: [`crate::owners`] says who that is.
    Settler,
    /// A land company, by its block in [`Holdings::blocks`]: held to be sold.
    LandCompany(u32),
    /// Kept apart, by its block in [`Holdings::blocks`].
    Reserve(u32),
    /// Somebody the simulation knows: a railway, a business.
    Party(PartyId),
}

/// What sort of holding it is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum LotKind {
    /// A strip running back from its front: in a row counted from the water, or in row 0
    /// on a ruled road away from it.
    LongLot { row: u8, number: i32 },
    /// A quarter of a section: the township's numbers east and south in its district, the
    /// section from 1 to 36, and the quarter: north-west, north-east, south-west,
    /// south-east, from 0.
    Section { township: [i32; 2], section: u8, quarter: u8 },
    Irregular,
    /// A holding that does not follow the survey.
    Block,
}

/// A piece of land and who holds it.
#[derive(Clone, PartialEq, Debug)]
pub struct Holding {
    pub id: LotId,
    /// A closed ring, the last point joining the first.
    pub outline: Vec<DVec2>,
    pub holder: Holder,
    pub kind: LotKind,
    /// The year it left the public domain, or was set apart.
    pub taken: Option<i32>,
    pub province: ProvinceId,
    /// The way its long sides run.
    pub depth: DVec2,
}

impl Holding {
    /// Square metres.
    pub fn area(&self) -> f64 {
        shape::area(&self.outline)
    }

    pub fn contains(&self, at: DVec2) -> bool {
        shape::contains(&self.outline, at)
    }

    /// A point well inside it.
    pub fn middle(&self) -> DVec2 {
        shape::inner_point(&self.outline)
    }

    pub fn public(&self) -> bool {
        self.holder == Holder::Crown
    }
}

/// A large holding laid over the survey.
#[derive(Clone, PartialEq, Debug)]
pub struct Block {
    /// A convex ring.
    pub outline: Vec<DVec2>,
    /// A reserve is one holding, cut out of the survey. Otherwise it is a land company's
    /// block: the lots in it that nobody has taken are the company's.
    pub reserve: bool,
    /// Whether it lets a public way through.
    pub admits_way: bool,
    pub year: i32,
    low: DVec2,
    high: DVec2,
}

/// A day of a year.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub struct When {
    pub year: i32,
    /// 1 on 1 January.
    pub day: u32,
}

impl When {
    pub const fn start_of(year: i32) -> When {
        When { year, day: 1 }
    }

    /// Years and parts of a year.
    pub(crate) fn years(self) -> f64 {
        f64::from(self.year) + f64::from(self.day - 1) / 366.0
    }

    pub(crate) fn from_years(years: f64) -> When {
        let year = years.floor();
        When { year: year as i32, day: ((years - year) * 366.0 + 1e-6) as u32 + 1 }
    }
}

impl From<&Date> for When {
    fn from(date: &Date) -> When {
        When { year: date.year, day: date.day_of_year }
    }
}

/// Lots given or sold by name.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Deed {
    pub lots: Vec<LotId>,
    /// `Holder::Settler` puts them back among those whose owners [`crate::owners`] makes up.
    pub to: Holder,
    pub on: When,
}

/// A large holding made after the start.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Setting {
    /// A convex ring, metres east and south.
    pub outline: Vec<[f64; 2]>,
    pub reserve: bool,
    pub admits_way: bool,
    pub year: i32,
}

/// Something that began to draw settlers after the start.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Draw {
    pub at: [f64; 2],
    pub pull: f64,
    pub radius: f64,
    /// It draws from the year after this one.
    pub year: i32,
}

/// All that has happened to the land since the country was founded: what a saved game
/// keeps. The seed and the country give the rest.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Record {
    /// The year on whose first day the country stands.
    pub year: i32,
    pub organised: Vec<Organised>,
    pub draws: Vec<Draw>,
    pub settings: Vec<Setting>,
    pub deeds: Vec<Deed>,
}

/// What the coarse field says of one place.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Coarse {
    pub province: Option<ProvinceId>,
    pub survey: Survey,
    /// The year it was surveyed.
    pub surveyed: Option<i32>,
    /// Share taken up, 0 to 1.
    pub taken: f32,
    /// The most that will ever be.
    pub most: f32,
}

/// The land taken up in one cell of the coarse field.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Tilled {
    /// The share that can ever be taken. Nothing in water, or in a reserve.
    pub most: f32,
    /// The share that has been, and how many years ago on average.
    pub taken: f32,
    pub years: f32,
}

/// All of it, cell by cell: rows from the north-west corner.
#[derive(Clone, PartialEq, Debug)]
pub struct Tilth {
    /// The land runs from minus this to this on both axes.
    pub half: f64,
    /// Metres across a cell, and cells along a side.
    pub cell: f64,
    pub side: usize,
    pub cells: Vec<Tilled>,
}

impl Tilth {
    /// The middle of a cell.
    pub fn centre(&self, n: usize) -> DVec2 {
        (DVec2::new((n % self.side) as f64, (n / self.side) as f64) + 0.5) * self.cell - self.half
    }
}

#[derive(Clone, Copy, Debug)]
struct Cell {
    piece: u8,
    /// The share that can ever be taken.
    most: f32,
    /// The year farms reach it from the settlements there at the start.
    opens: f32,
    /// How strongly later things draw people here.
    drawn: f32,
    taken: f32,
    /// The share taken in every year so far, added up.
    held: f32,
    surveyed: i16,
    /// How good the land is, 0 to 1, and how much a town near by adds to its price.
    good: f32,
    town: f32,
}

const NEVER: i16 = i16::MAX;

/// The share taken year by year in cells already looked at.
pub(crate) type Histories = BTreeMap<usize, Vec<f32>>;

/// All the land and who holds it.
#[derive(Clone, Debug)]
pub struct Holdings {
    seed: u64,
    half: f64,
    rules: Rules,
    provinces: Provinces,
    reaches: Vec<Reach>,
    squares: Squares,
    streams: Streams,
    /// The corner from which each piece's districts are counted.
    corners: Vec<DVec2>,
    bearings: BTreeMap<(u32, u32, u32), f64>,
    heights: Field<f32>,
    wet: Field<bool>,
    cells: Field<Cell>,
    blocks: Vec<Block>,
    /// Lots that somebody has by name, and since when.
    named: BTreeMap<LotId, Vec<(Holder, When)>>,
    record: Record,
}

impl Holdings {
    /// Surveys the country and takes it up as far as `Rules::settled_year`.
    pub fn found(
        seed: u64,
        ground: &dyn Ground,
        waters: &dyn Waters,
        courses: &Courses,
        viability: &Viability,
        settlements: &[Settlement],
        provinces: Provinces,
        rules: &Rules,
    ) -> Holdings {
        let half = viability.combined().half();
        let (reaches, squares) = belts::lay_out(courses, &provinces, half, rules);
        let heights = Field::from_fn(half, rules.cell, |at| ground.height(at.x, at.y));
        let streams = Streams::new(&courses.rivers, half);
        // Under a wide river the banks are still land: the lots there front on it.
        let wet = Field::from_fn(half, 0.5 * rules.cell, |at| ground.is_water(at.x, at.y) || (waters.is_water(at) && !streams.covers(at)));
        let mut holdings = Holdings {
            seed,
            half,
            corners: (0..provinces.all().len()).map(|i| provinces.shape(i).low.max(DVec2::splat(-half))).collect(),
            bearings: BTreeMap::new(),
            cells: Field::new(half, rules.cell, Cell { piece: 0, most: 0.0, opens: f32::INFINITY, drawn: 0.0, taken: 0.0, held: 0.0, surveyed: NEVER, good: 0.0, town: 0.0 }),
            streams,
            rules: rules.clone(),
            provinces,
            reaches,
            squares,
            heights,
            wet,
            blocks: Vec::new(),
            named: BTreeMap::new(),
            record: Record { year: rules.begins, ..Record::default() },
        };
        for piece in 0..holdings.corners.len() {
            let to = holdings.district_at(piece, holdings.provinces.shape(piece).high);
            for (i, j) in (0..=to.1).flat_map(|j| (0..=to.0).map(move |i| (i, j))) {
                let bearing = holdings.bearing_of(piece, i, j);
                if bearing != 0.0 {
                    holdings.bearings.insert((piece as u32, i, j), bearing);
                }
            }
        }
        holdings.prospect(viability, settlements);
        holdings.set_apart(settlements);
        holdings.advance(rules.settled_year);
        holdings
    }

    /// The same country with everything on a record done to it over again.
    pub fn replay(mut self, record: &Record) -> Holdings {
        for year in self.record.year.min(record.year)..=record.year {
            self.advance(year);
            for act in record.organised.iter().filter(|a| a.year == year) {
                self.organise(*act);
            }
            for setting in record.settings.iter().filter(|s| s.year == year) {
                self.set_block(setting.clone());
            }
            for draw in record.draws.iter().filter(|d| d.year == year) {
                self.draw(*draw);
            }
            for deed in record.deeds.iter().filter(|d| d.on.year == year) {
                self.convey(deed.clone());
            }
        }
        self
    }

    /// How good each cell is and when the first farms come to it.
    fn prospect(&mut self, viability: &Viability, settlements: &[Settlement]) {
        let rules = self.rules.clone();
        let (land, climate) = (viability.layer(Layer::Land), viability.layer(Layer::Climate));
        let mut rng = Rng::new(self.seed ^ 0x0066_6F75_6E64_6564);
        let side = self.cells.side();
        let mut worth = vec![0.0f32; side * side];
        for z in 0..side {
            for x in 0..side {
                let at = self.cells.centre(x, z);
                let good = land.sample(at).unwrap_or(0.0) * climate.sample(at).unwrap_or(0.0);
                let piece = self.provinces.piece_at(at).unwrap_or(0) as u8;
                let t = ((good - rules.poorest) / (rules.good - rules.poorest)).clamp(0.0, 1.0);
                worth[z * side + x] = t;
                let wet = self.wet.at(at).copied().unwrap_or(true);
                let cell = self.cells.get_mut(x, z);
                cell.piece = piece;
                cell.good = t;
                cell.most = if wet { 0.0 } else { rules.fullest * t * t * (3.0 - 2.0 * t) };
            }
        }
        let beside: Vec<bool> = (0..side * side).map(|i| self.cells.cells()[i].most > 0.0 && self.streams.near(self.cells.centre(i % side, i / side), rules.beside_water)).collect();
        for town in settlements {
            let (young, doubling, oldest) = rules.town_age;
            let age = (young + doubling * (town.people / 250.0).max(0.25).log2() + rng.range(-6.0, 6.0)).clamp(4.0, oldest);
            let begun = f64::from(rules.settled_year) - age;
            let reach = (rules.town_reach / self.cells.cell()).ceil() as i64;
            let Some((cx, cz)) = self.cells.cell_at(town.at) else { continue };
            for z in (cz as i64 - reach).max(0)..=(cz as i64 + reach).min(side as i64 - 1) {
                for x in (cx as i64 - reach).max(0)..=(cx as i64 + reach).min(side as i64 - 1) {
                    let i = z as usize * side + x as usize;
                    let far = self.cells.centre(x as usize, z as usize).distance(town.at);
                    if far > rules.town_reach {
                        continue;
                    }
                    let seems = far * (1.0 + (rules.poor_seems - 1.0) * (1.0 - f64::from(worth[i]))) * if beside[i] { rules.water_seems } else { 1.0 };
                    let cell = &mut self.cells.cells_mut()[i];
                    cell.opens = cell.opens.min((begun + seems / rules.spread) as f32);
                    cell.town = cell.town.max(((town.people / 1000.0).sqrt() * (-far / rules.town_worth).exp()) as f32);
                }
            }
        }
    }

    /// Puts reserves in new country and land companies' blocks in ruled country.
    fn set_apart(&mut self, settlements: &[Settlement]) {
        let rules = self.rules.clone();
        for piece in 0..self.provinces.all().len() {
            let province = self.provinces.all()[piece].clone();
            let mut rng = Rng::new(self.seed ^ 0x0072_6573_6572_7665).fork(piece as u64);
            let (low, high) = (self.provinces.shape(piece).low, self.provinces.shape(piece).high);
            let place = |rng: &mut Rng, size: f64, clear: f64, blocks: &[Block]| {
                (0..60).find_map(|_| {
                    let at = DVec2::new(rng.range(low.x, high.x), rng.range(low.y, high.y));
                    let round = (0..8).map(|k| at + DVec2::from_angle(f64::from(k) * 0.785) * size);
                    let good = round.chain([at]).all(|p| self.provinces.piece_at(p) == Some(piece) && !self.wet.at(p).copied().unwrap_or(true));
                    let alone = settlements.iter().all(|s| s.at.distance(at) > size + clear)
                        && blocks.iter().all(|b| b.low.distance(at).min(b.high.distance(at)).min(((b.low + b.high) / 2.0).distance(at)) > size + 30_000.0);
                    (good && alone).then_some(at)
                })
            };
            if province.standing != Standing::Province {
                for _ in 0..rules.reserves {
                    let size = rng.range(rules.reserve_size.0, rules.reserve_size.1);
                    let Some(at) = place(&mut rng, size, rules.reserve_clear, &self.blocks) else { continue };
                    // Six corners on an ellipse are always convex.
                    let (turn, flat) = (rng.range(0.0, 1.0), rng.range(0.6, 1.0));
                    let outline: Vec<DVec2> = (0..6)
                        .map(|k| {
                            let on = DVec2::from_angle(turn + (f64::from(k) + rng.range(-0.25, 0.25)) * std::f64::consts::TAU / 6.0) * size;
                            at + DVec2::new(on.x, on.y * flat)
                        })
                        .collect();
                    self.blocks.push(Block::new(outline, true, false, province.organised.unwrap_or(rules.settled_year)));
                }
            } else if matches!(province.system, LandSystem::Sections | LandSystem::LongLotsThenSections) {
                let size = DVec2::new(rules.company_block.0, rules.company_block.1) * 500.0;
                let Some(at) = place(&mut rng, size.length(), 0.0, &self.blocks).or_else(|| place(&mut rng, size.length(), -0.8 * size.length(), &self.blocks)) else { continue };
                let (i, j) = self.district_at(piece, at);
                let along = DVec2::from_angle(self.district(piece, i, j).bearing);
                let outline = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(a, b)| at + along * (a * size.x) + along.perp() * (b * size.y)).to_vec();
                self.blocks.push(Block::new(outline, false, true, province.organised.unwrap_or(rules.settled_year)));
            }
        }
    }

    /// The share taken in a cell when a year is over, and whether it is surveyed by then.
    fn year_on(&self, cell: &Cell, drawn: f32, taken: f32, year: i32) -> (f32, bool) {
        let governed = self.provinces.all()[cell.piece as usize].organised.is_some_and(|y| year >= y);
        if !governed || cell.most <= 0.0 {
            return (taken, false);
        }
        let mut rate = drawn * (1.0 / self.rules.drawn_filling) as f32;
        if year as f32 >= cell.opens {
            rate += (1.0 / self.rules.filling) as f32;
        }
        let surveyed = drawn > 0.0 || year as f32 >= cell.opens - self.rules.survey_ahead as f32;
        (taken + (cell.most - taken) * (1.0 - (-rate).exp()), surveyed)
    }

    /// Carries the country forward to the first day of a year. Going back does nothing.
    pub fn advance(&mut self, year: i32) {
        while self.record.year < year {
            let next = self.record.year + 1;
            for i in 0..self.cells.cells().len() {
                let cell = self.cells.cells()[i];
                if cell.most <= 0.0 {
                    continue;
                }
                let (taken, surveyed) = self.year_on(&cell, cell.drawn, cell.taken, next - 1);
                let cell = &mut self.cells.cells_mut()[i];
                cell.held += cell.taken;
                cell.taken = taken;
                if surveyed && cell.surveyed == NEVER {
                    cell.surveyed = next as i16 - 1;
                }
            }
            self.record.year = next;
        }
    }

    /// The year on whose first day the country stands.
    pub fn year(&self) -> i32 {
        self.record.year
    }

    /// What has happened since the country was founded, to be saved.
    pub fn record(&self) -> &Record {
        &self.record
    }

    pub fn provinces(&self) -> &Provinces {
        &self.provinces
    }

    /// Changes what a government does. The simulation keeps what it has changed.
    pub fn set_policies(&mut self, id: ProvinceId, policies: crate::provinces::Policies) {
        self.provinces.set_policies(id, policies);
    }

    pub fn rules(&self) -> &Rules {
        &self.rules
    }

    pub(crate) fn seed(&self) -> u64 {
        self.seed
    }

    /// Something new draws settlers from now on: a station, a mine, a new town.
    pub fn attract(&mut self, attraction: &Attraction) {
        self.draw(Draw { at: attraction.at.to_array(), pull: attraction.pull, radius: attraction.radius, year: self.record.year });
    }

    fn draw(&mut self, draw: Draw) {
        let at = DVec2::from_array(draw.at);
        let side = self.cells.side();
        for i in 0..side * side {
            let here = self.cells.centre(i % side, i / side);
            if here.distance_squared(at) < draw.radius * draw.radius {
                self.cells.cells_mut()[i].drawn += draw.pull_at(here);
            }
        }
        self.record.draws.push(draw);
    }

    /// Gives a government to country that had none; it is surveyed from then on.
    pub fn organise(&mut self, act: Organised) {
        if self.provinces.get(act.id).is_some_and(|p| p.standing == Standing::Unorganised) {
            self.provinces.organise(act);
            self.record.organised.push(act);
        }
    }

    /// Sets a large holding over the survey from now on. A reserve takes in whatever lots
    /// were there; a company's block takes only what is still public.
    pub fn set_block(&mut self, setting: Setting) {
        let outline: Vec<DVec2> = setting.outline.iter().map(|p| DVec2::from_array(*p)).collect();
        self.blocks.push(Block::new(outline, setting.reserve, setting.admits_way, setting.year));
        self.record.settings.push(setting);
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// Puts lots in somebody's name, whoever had them: a sale, a taking, a grant.
    pub fn convey(&mut self, deed: Deed) {
        for lot in &deed.lots {
            self.named.entry(*lot).or_default().push((deed.to, deed.on));
        }
        self.record.deeds.push(deed);
    }

    /// Everybody whose name the simulation has put a lot in, and when, the first first.
    pub fn conveyed(&self, lot: LotId) -> &[(Holder, When)] {
        self.named.get(&lot).map_or(&[], Vec::as_slice)
    }

    /// The share of the land taken up round a place this year.
    fn share(&self, at: DVec2) -> f32 {
        let Some(cell) = self.cells.at(at) else { return 0.0 };
        if self.provinces.all()[cell.piece as usize].organised.is_none() { 0.0 } else { blend(&self.cells, at, |i| self.cells.cells()[i].taken) }
    }

    /// The share taken up in each cell in every year since the beginning, for [`Holdings::share_in`].
    fn history(&self, i: usize) -> Vec<f32> {
        let cell = &self.cells.cells()[i];
        let side = self.cells.side();
        let here = self.cells.centre(i % side, i / side);
        let mut taken = 0.0;
        (self.rules.begins + 1..=self.record.year)
            .map(|year| {
                let mut drawn = 0.0;
                for draw in self.record.draws.iter().filter(|d| d.year < year && here.distance_squared(DVec2::from_array(d.at)) < d.radius * d.radius) {
                    drawn += draw.pull_at(here);
                }
                taken = self.year_on(cell, drawn, taken, year - 1).0;
                taken
            })
            .collect()
    }

    /// Whether the surveyors have been.
    fn surveyed(&self, at: DVec2) -> bool {
        self.cells.at(at).is_some_and(|c| c.surveyed != NEVER) || self.share(at) > 0.0
    }

    /// What bears on the price of land at a place: how good it is, 0 to 1; how much a town
    /// adds, about 1 at a town of a thousand people; and how strongly a station or the like
    /// draws people.
    pub fn standing_at(&self, at: DVec2) -> [f64; 3] {
        self.cells.at(at).map_or([0.0; 3], |c| [c.good, c.town, c.drawn].map(f64::from))
    }

    /// The coarse field at a place.
    pub fn coarse(&self, at: DVec2) -> Option<Coarse> {
        let cell = self.cells.at(at)?;
        Some(Coarse {
            province: self.province(at),
            survey: self.survey(at),
            surveyed: (cell.surveyed != NEVER).then_some(i32::from(cell.surveyed)),
            taken: self.share(at),
            most: cell.most,
        })
    }

    /// How much of every cell has been taken up, and for how long.
    pub fn tilth(&self) -> Tilth {
        let side = self.cells.side();
        let governed: Vec<bool> = self.provinces.all().iter().map(|p| p.organised.is_some()).collect();
        let cells = self.cells.cells().iter().enumerate().map(|(i, cell)| {
            let kept = || {
                let at = self.cells.centre(i % side, i / side);
                self.blocks.iter().any(|b| b.reserve && b.contains(at))
            };
            if cell.most <= 0.0 || kept() {
                return Tilled::default();
            }
            let taken = if governed[cell.piece as usize] { cell.taken } else { 0.0 };
            Tilled { most: cell.most, taken, years: if taken > 0.0 { cell.held / taken } else { 0.0 } }
        });
        Tilth { half: self.half, cell: self.cells.cell(), side, cells: cells.collect() }
    }

    /// Square metres of dry land, how much of it is surveyed, and how much taken up.
    pub fn totals(&self) -> [f64; 3] {
        let side = self.cells.side();
        let size = self.cells.cell() * self.cells.cell();
        let mut sum = [0.0; 3];
        for (i, cell) in self.cells.cells().iter().enumerate() {
            if !self.wet.at(self.cells.centre(i % side, i / side)).copied().unwrap_or(true) {
                sum[0] += size;
                sum[1] += if cell.surveyed != NEVER { size } else { 0.0 };
                sum[2] += size * f64::from(cell.taken);
            }
        }
        sum
    }

    /// The year in which a place that is taken by now was taken.
    fn taken_up(&self, at: DVec2, turn: f32, known: &mut Histories) -> i32 {
        for (i, _) in corners(&self.cells, at) {
            known.entry(i).or_insert_with(|| self.history(i));
        }
        let year = (0..(self.record.year - self.rules.begins) as usize).find(|k| blend(&self.cells, at, |i| known[&i][*k]) > turn);
        year.map_or(self.record.year - 1, |k| self.rules.begins + k as i32)
    }

    /// The year settlers took up a lot, whoever has it now; `None` if they have not.
    pub(crate) fn settled(&self, holding: &Holding, known: &mut Histories) -> Option<i32> {
        let (at, turn) = (holding.middle(), self.turn(holding.id));
        match holding.holder {
            Holder::Settler => holding.taken,
            Holder::Reserve(_) => None,
            _ => (self.share(at) > turn).then(|| self.taken_up(at, turn, known)),
        }
    }

    /// The lot of a number as it stands now: `None` if there is no such lot, or nobody has
    /// surveyed it.
    pub fn lot(&self, id: LotId) -> Option<Holding> {
        let survey = LotId(id.0 & ((1 << 56) - 1));
        if survey.0 >> 54 == 3 {
            let i = (survey.0 & 0xFFFF) as usize;
            return self.blocks.get(i).filter(|b| b.reserve).map(|_| self.block_holding(i));
        }
        let (low, high) = self.whereabouts(survey)?;
        self.within(low, high).into_iter().find(|h| h.id == survey)
    }

    /// A made lot with its holder. `known` keeps the histories of cells already looked at.
    fn settle_up(&self, lot: Lot, known: &mut Histories) -> Holding {
        let (mut holder, mut taken) = (Holder::Crown, None);
        let turn = self.turn(lot.id);
        let block = || self.blocks.iter().position(|b| !b.reserve && b.contains(lot.middle));
        if let Some((to, on)) = self.conveyed(lot.id).last() {
            (holder, taken) = (*to, (*to != Holder::Crown).then_some(on.year));
        } else if self.share(lot.middle) > turn {
            // Most of a lot's cells have been looked at for its neighbours already.
            (holder, taken) = (Holder::Settler, Some(self.taken_up(lot.middle, turn, known)));
        } else if let Some(i) = block() {
            (holder, taken) = (Holder::LandCompany(i as u32), Some(self.blocks[i].year));
        }
        Holding { id: lot.id, outline: lot.shape, holder, kind: lot.kind, taken, province: ProvinceId(lot.piece as u32), depth: lot.depth }
    }

    fn block_holding(&self, i: usize) -> Holding {
        let block = &self.blocks[i];
        let middle = shape::centroid(&block.outline);
        Holding {
            id: LotId(3 << 54 | i as u64),
            outline: block.outline.clone(),
            holder: Holder::Reserve(i as u32),
            kind: LotKind::Block,
            taken: Some(block.year),
            province: ProvinceId(self.provinces.piece_at(middle).unwrap_or(0) as u32),
            depth: DVec2::Y,
        }
    }

    /// Every holding in surveyed country that meets a rectangle, whole, public land by the
    /// lot among them. Lots are in the order of their numbers within each survey.
    pub fn within(&self, low: DVec2, high: DVec2) -> Vec<Holding> {
        let mut out = Vec::new();
        let mut known = BTreeMap::new();
        self.each_lot(low, high, &mut |lot| {
            if self.surveyed(lot.middle) || self.named.contains_key(&lot.id) {
                out.push(self.settle_up(lot, &mut known));
            }
        });
        for (i, block) in self.blocks.iter().enumerate().filter(|(_, b)| b.reserve) {
            if shape::boxes_meet((low, high), (block.low, block.high)) {
                out.push(self.block_holding(i));
            }
        }
        out
    }

    /// The holding a place lies in: none in unsurveyed country, in water, or on the strand
    /// that a winding bank leaves outside the lots.
    pub fn at(&self, at: DVec2) -> Option<Holding> {
        self.within(at, at).into_iter().find(|h| h.contains(at))
    }

    /// Every public lot whose middle is within a distance of a place, nearest first.
    pub fn public_near(&self, at: DVec2, distance: f64) -> Vec<Holding> {
        let mut out: Vec<(f64, Holding)> = self
            .within(at - distance, at + distance)
            .into_iter()
            .filter(Holding::public)
            .map(|h| (h.middle().distance(at), h))
            .filter(|h| h.0 <= distance)
            .collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id.cmp(&b.1.id)));
        out.into_iter().map(|h| h.1).collect()
    }

    /// The public lots within so many metres of a line and within one province, surveyed
    /// yet or not: every other one, or all.
    fn beside(&self, line: &[DVec2], each_side: f64, province: Option<ProvinceId>, alternate: bool) -> Vec<LotId> {
        const TILE: f64 = 8_192.0;
        let (low, high) = shape::bounds(line);
        let (from, to) = (((low - each_side) / TILE).floor(), ((high + each_side) / TILE).floor());
        let mut found = Vec::new();
        for z in from.y as i64..=to.y as i64 {
            for x in from.x as i64..=to.x as i64 {
                let corner = DVec2::new(x as f64, z as f64) * TILE;
                if shape::distance_to(line, corner + TILE / 2.0) > each_side + 0.71 * TILE {
                    continue;
                }
                self.each_lot(corner, corner + TILE, &mut |lot| {
                    // Each lot belongs to the tile its middle is in.
                    let mine = (lot.middle / TILE).floor() == DVec2::new(x as f64, z as f64);
                    let odd = match lot.kind {
                        LotKind::Section { section, .. } => section % 2 == 1,
                        LotKind::LongLot { row, number } => (number.div_euclid(8) + i32::from(row)).rem_euclid(2) == 1,
                        LotKind::Irregular | LotKind::Block => lot.id.whole() >> 8 & 1 == 1,
                    };
                    if mine
                        && (odd || !alternate)
                        && province.is_none_or(|p| p.0 as usize == lot.piece)
                        && !self.named.contains_key(&lot.id)
                        && self.share(lot.middle) <= self.turn(lot.id)
                        && !self.blocks.iter().any(|b| b.contains(lot.middle))
                        && shape::distance_to(line, lot.middle) <= each_side
                    {
                        found.push(lot.id);
                    }
                });
            }
        }
        found.sort_unstable();
        found
    }

    /// Gives a railway the odd-numbered sections of public land within so many metres of a
    /// line in one province, whether surveyed yet or not. Where the land is not in
    /// sections it is every other block of eight long lots, or every other holding. What
    /// is held already is passed over and nothing is given for it elsewhere.
    pub fn grant_alternate(&mut self, line: &[DVec2], each_side: f64, province: ProvinceId, to: PartyId, on: When) -> Deed {
        let deed = Deed { lots: self.beside(line, each_side, Some(province), true), to: Holder::Party(to), on };
        self.convey(deed.clone());
        deed
    }

    /// Gives a railway all the public land within so many metres of a line.
    pub fn grant_strip(&mut self, line: &[DVec2], each_side: f64, to: PartyId, on: When) -> Deed {
        let deed = Deed { lots: self.beside(line, each_side, None, false), to: Holder::Party(to), on };
        self.convey(deed.clone());
        deed
    }

    /// Gives what each province along a line gives in land for it. Aid in money is not
    /// land: [`Provinces::along`] says how much of a line is in each province.
    pub fn grant_by_policy(&mut self, line: &[DVec2], to: PartyId, on: When) -> Vec<(ProvinceId, Deed)> {
        let mut met: Vec<ProvinceId> = self.provinces.along(line).into_iter().map(|p| p.0).collect();
        met.sort();
        met.dedup();
        met.into_iter()
            .filter_map(|id| {
                let province = self.provinces.get(id).filter(|p| p.standing != Standing::Unorganised)?;
                let RailwayAid::AlternateSections { each_side } = province.policies.aid else { return None };
                Some((id, self.grant_alternate(line, each_side, id, to, on)))
            })
            .collect()
    }
}

impl Draw {
    fn pull_at(&self, at: DVec2) -> f32 {
        let whole = Attraction { at: DVec2::from_array(self.at), pull: self.pull, radius: self.radius, words: String::new() };
        whole.pull_at(at) as f32
    }
}

impl Block {
    fn new(outline: Vec<DVec2>, reserve: bool, admits_way: bool, year: i32) -> Block {
        let (low, high) = shape::bounds(&outline);
        Block { outline, reserve, admits_way, year, low, high }
    }

    pub fn contains(&self, at: DVec2) -> bool {
        at.cmpge(self.low).all() && at.cmple(self.high).all() && shape::contains(&self.outline, at)
    }
}

/// The four cells whose middles are round a place, and how much each counts.
fn corners(cells: &Field<Cell>, at: DVec2) -> [(usize, f32); 4] {
    let most = cells.side() - 1;
    let p = ((at + cells.half()) / cells.cell() - 0.5).clamp(DVec2::ZERO, DVec2::splat(most as f64));
    let (x, z) = (p.x as usize, p.y as usize);
    let (tx, tz) = ((p.x - x as f64) as f32, (p.y - z as f64) as f32);
    let (x1, z1) = ((x + 1).min(most), (z + 1).min(most));
    let i = |x: usize, z: usize| z * cells.side() + x;
    [(i(x, z), (1.0 - tx) * (1.0 - tz)), (i(x1, z), tx * (1.0 - tz)), (i(x, z1), (1.0 - tx) * tz), (i(x1, z1), tx * tz)]
}

fn blend(cells: &Field<Cell>, at: DVec2, value: impl Fn(usize) -> f32) -> f32 {
    corners(cells, at).into_iter().map(|(i, w)| if w > 0.0 { w * value(i) } else { 0.0 }).sum()
}

impl Tenure for Holdings {
    fn survey(&self, at: DVec2) -> Survey {
        let Some(piece) = self.provinces.piece_at(at) else { return Survey::Open };
        if !self.surveyed(at) {
            return Survey::Open;
        }
        let system = self.provinces.all()[piece].system;
        if system == LandSystem::Irregular {
            return Survey::Irregular;
        }
        let depth = self.rules.lot_depth();
        let long = |origin, bearing| Survey::LongLots(Lines { origin, bearing, between: depth, between_cross: self.rules.cross_roads });
        if system.fronts_rivers()
            && let Some(reach) = self.squares.at(at).iter().map(|i| &self.reaches[*i as usize]).find(|r| r.contains(at))
        {
            return long(reach.from, reach.along.to_angle());
        }
        let (i, j) = self.district_at(piece, at);
        let District { origin, bearing, .. } = self.district(piece, i, j);
        match system {
            LandSystem::LongLots => long(origin, bearing),
            _ => Survey::Sections(Lines { origin, bearing, between: 1_609.344, between_cross: 1_609.344 }),
        }
    }

    fn taken(&self, at: DVec2) -> f32 {
        self.share(at)
    }

    fn bars(&self, from: DVec2, to: DVec2) -> bool {
        self.blocks.iter().filter(|b| !b.admits_way && b.reserve).any(|b| {
            shape::boxes_meet((from.min(to), from.max(to)), (b.low, b.high))
                && (b.contains(from) || b.contains(to) || shape::edges(&b.outline).any(|(p, q)| shape::crossing(from, to, p, q).is_some()))
        })
    }

    fn province(&self, at: DVec2) -> Option<ProvinceId> {
        self.provinces.at(at).map(|p| p.id)
    }
}
