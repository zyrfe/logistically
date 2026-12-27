//! Rivers and lakes worked out from the ground and the climate, and the answers to the
//! [`crate::waters::Waters`] questions.
//!
//! [`Hydrology::survey`] goes in this order:
//!
//! 1. The ground is sampled on a square grid and every cell given a neighbour to drain to
//!    ([`drainage`]).
//! 2. The climate's rain and warmth are turned into what runs off each cell in each month,
//!    through a store of snow, one of soil water and one of ground water ([`budget`]).
//! 3. The runoff is carried downstream month by month, losing some to the air and the bed
//!    in dry country. Each large hollow it meets either fills to a lake that spills, or
//!    keeps what water its climate allows ([`flow`]).
//! 4. Where the mean flow is enough to call a river, the cells are joined into smooth
//!    courses with a bed that never rises downstream ([`courses`]), and the lakes and the
//!    sea are given shores ([`shores`]).
//! 5. An index over the shores and courses answers questions about places ([`index`]).
//!
//! Whoever knows the ground more finely may lead the rivers through it and hand back their
//! lines with [`Hydrology::refit`], and fill the lakes on it and hand back their shores with
//! [`Hydrology::refit_lakes`].
//!
//! It is all long-run averages: the same twelve months every year. No year is wetter than
//! another and there are no floods.
mod budget;
mod courses;
mod drainage;
mod flow;
mod index;
mod refit;
mod shores;

pub use refit::{Fitted, FittedLake, FittedMouth, FittedPoint};

use crate::field::Field;
use crate::waters::{ByMonth, WaterKind};
use glam::DVec2;
use logistically_core::{Ground, SEA_LEVEL, Sky};
use serde::{Deserialize, Serialize};

/// Every tunable figure of the survey. "Source" marks a figure taken from published work;
/// "recalled" one that is published but was written down from memory and not looked up
/// again; the rest are judgement.
#[derive(Clone, PartialEq, Debug)]
pub struct Rules {
    /// Metres across one cell of the survey. Judgement: about a kilometre for the real
    /// map, four for a preview.
    pub cell: f64,
    /// Places along each side of a cell at which the ground is looked at to find the lowest,
    /// which is where its water goes. One looks at the middle only. Judgement: coarse cells
    /// step over narrow valleys and find lakes where there are none.
    pub soundings: usize,
    /// Square metres of joined water below sea level, away from the map's edge, that make
    /// a sea and not low-lying land. Judgement.
    pub sea_area: f64,

    /// Degrees C at and below which all that falls is snow. Judgement, for monthly means.
    pub snow_below: f64,
    /// Degrees C at and above which all that falls is rain. Recalled: McCabe and Markstrom
    /// 2007 (USGS OFR 2007-1088) use 3.3.
    pub rain_above: f64,
    /// Millimetres of water melted from lying snow in a month for each degree of the
    /// month's mean above `snow_below`. Judgement: 1.5 mm a degree a day, the low end of
    /// published degree-day factors, as a monthly mean hides the cold days.
    pub melt: f64,
    /// Millimetres of water the soil holds for plants. Recalled: 150, McCabe and Markstrom.
    pub soil: f64,
    /// Share of rain that runs straight off. Recalled: 0.05, McCabe and Markstrom.
    pub direct: f64,
    /// Share of what the soil cannot hold that sinks to the ground water; the rest runs
    /// off in the month. Judgement.
    pub sinking: f64,
    /// Share of the ground water that comes out in springs in a month. Judgement.
    pub springs: f64,
    /// Share of the evaporation the soil could not meet that is drawn up from the ground
    /// water instead. This is what stops springs in a dry summer. Judgement.
    pub drawn_up: f64,
    /// Share of what sinks that goes too deep for that, and comes out evenly all year. It
    /// keeps great rivers running through a frozen winter or a dry summer that stops small
    /// ones. Judgement.
    pub deep: f64,

    /// Evaporation from open water, as a multiple of what plants give off. Judgement.
    pub open_water: f64,
    /// Metres a day that sink through a river's bed in the driest country. It falls to
    /// nothing where the rain matches the evaporation. Judgement: well below what is
    /// measured in sand beds, since not all of a long bed is sand.
    pub seepage: f64,
    /// A river whose flow in a month is below this many cubic metres a second is dry that
    /// month: a trickle between pools. Judgement.
    pub dry_flow: f32,
    /// So is one that falls below this share of its own mean. Judgement.
    pub dry_share: f32,

    /// Times the ground is taken to have been worn by its own streams before the drainage
    /// is settled. Judgement: none leaves streams side by side on every slope.
    pub valley_rounds: usize,
    /// Metres a stream draining one square kilometre has cut its valley; how that grows
    /// with the area drained; and the most it comes to. This only steers the streams.
    /// Judgement.
    pub valley: f32,
    pub valley_power: f32,
    pub valley_most: f32,

    /// Metres a hollow must be deep, at the survey's grain, to be kept as a basin. The
    /// outlet of a shallower one is taken to have been cut through by its river.
    /// Judgement.
    pub basin_depth: f32,
    /// Square metres it must cover as well. Judgement.
    pub basin_area: f64,
    /// Metres of water over the whole of a lake that its outlet holds back at mean flow:
    /// what evens out the seasons below a lake. Judgement.
    pub lake_surcharge: f64,
    /// Metres of water in the bottom of a closed basin below which it is only damp.
    /// Judgement.
    pub pan_wet: f64,

    /// Mean flow, cubic metres a second, at which a stream is called a river. Judgement:
    /// at one, a river drains about 100 square kilometres of wet country.
    pub river_flow: f32,
    /// A river that dwindles is followed until its mean flow is below this share of
    /// `river_flow`. Judgement.
    pub river_end: f32,
    /// Metres long a river with no tributaries must be to be kept. Judgement.
    pub shortest: f64,
    /// Bank-full flow as a multiple of the wettest month's mean. Judgement.
    pub bank_full: f32,
    /// Metres wide at a bank-full flow of one cubic metre a second; the width grows as the
    /// square root of the flow. The square root is a source (Leopold and Maddock 1953,
    /// USGS PP 252, going downstream); 4.8 is recalled, from Lacey's regime equation.
    pub width: f32,
    /// Metres deep at a bank-full flow of one cubic metre a second. Judgement.
    pub depth: f32,
    /// How bank-full depth grows with the flow. Source: 0.4, Leopold and Maddock.
    pub depth_power: f32,
    /// How much wider than usual a river is where the ground beside it is flat, and how
    /// much narrower where hills shut it in. The depth changes the other way, so that the
    /// channel still carries the same flow. Judgement.
    pub open_width: f32,
    pub shut_in_width: f32,
    /// Rise over run of the lower of the two valley sides, from the river to one
    /// or two cells away, at which a river is fully shut in. Judgement.
    pub shut_in: f32,
    /// How the width at one place changes with the flow of the month. Recalled: 0.26,
    /// Leopold and Maddock, at a station.
    pub width_at_station: f32,
    /// How the depth at one place does. Recalled: 0.40, the same.
    pub depth_at_station: f32,

    /// Depth over a riffle at low water as a share of the river's mean depth. Pools and
    /// riffles even out as the river rises to its banks. Judgement.
    pub riffle: f32,
    /// How steeply a lake given a new shore deepens from it at least, rise over run, and to
    /// how many metres: its depth at the survey's grain may come to nothing where the lake
    /// is narrow. As the land crate grades the beds of its lakes.
    pub lake_shelf: f32,
    pub lake_shelf_depth: f32,
    /// Centimetres of ice for the square root of each degree-day of frost (Stefan's law).
    /// Recalled: about 1.4 to 1.7 for a river under snow and 1.7 to 2.4 for a lake.
    pub ice_growth: f64,
    /// Centimetres of ice that carry a loaded wagon and its team. Recalled: about ten
    /// inches.
    pub ice_bears: f64,

    /// Times a course is evened out between neighbouring cells. Judgement.
    pub smoothing: usize,
    /// Points on a course for each cell it passes. Judgement.
    pub points_per_cell: usize,
    /// Metres wide, in its wettest month, at which a river's bed counts as open water.
    /// Judgement.
    pub wide_river: f32,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules {
            cell: 1024.0,
            soundings: 1,
            sea_area: 400.0e6,
            snow_below: -2.0,
            rain_above: 3.3,
            melt: 45.0,
            soil: 150.0,
            direct: 0.05,
            sinking: 0.5,
            springs: 0.3,
            drawn_up: 0.3,
            deep: 0.1,
            open_water: 1.2,
            seepage: 0.15,
            dry_flow: 0.07,
            dry_share: 0.01,
            valley_rounds: 2,
            valley: 4.0,
            valley_power: 0.4,
            valley_most: 40.0,
            basin_depth: 30.0,
            basin_area: 12.0e6,
            lake_surcharge: 1.0,
            pan_wet: 0.1,
            river_flow: 1.0,
            river_end: 0.25,
            shortest: 4_000.0,
            bank_full: 2.5,
            width: 4.8,
            depth: 0.35,
            depth_power: 0.4,
            open_width: 1.25,
            shut_in_width: 0.55,
            shut_in: 0.05,
            width_at_station: 0.26,
            depth_at_station: 0.40,
            riffle: 0.4,
            lake_shelf: 0.03,
            lake_shelf_depth: 3.0,
            ice_growth: 1.7,
            ice_bears: 25.0,
            smoothing: 3,
            points_per_cell: 2,
            wide_river: 40.0,
        }
    }
}

impl Rules {
    /// The rules for a quick look at a map: cells of 4 km, and otherwise the same country.
    pub fn preview() -> Rules {
        Rules { cell: 4096.0, soundings: 3, ..Rules::default() }
    }

    /// Metres wide and deep when a flow fills the banks, where the river is so many times
    /// as wide as usual. By Manning's law a wide channel carries as much at a depth that
    /// goes as its width to the power of -0.6.
    fn channel(&self, bank_full: f32, spread: f32) -> (f32, f32) {
        let flow = bank_full.max(0.0);
        (self.width * flow.sqrt() * spread, self.depth * flow.powf(self.depth_power) * spread.powf(-0.6))
    }
}

/// A river, by its place in [`Hydrology::rivers`]. The greatest at its mouth is 0. The same
/// survey always gives the same ids; another cell size does not.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub struct RiverId(pub u32);

/// A lake, by its place in [`Hydrology::lakes`]. The widest is 0.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub struct LakeId(pub u32);

/// Where a river begins.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Rise {
    /// Where enough hillside has drained together to call it a river.
    Springs,
    /// It is the outflow of a lake.
    Lake(LakeId),
}

/// Where a river ends.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mouth {
    Sea,
    /// It leaves the map.
    MapEdge,
    /// It joins a greater river, so many metres down that river's course.
    River { id: RiverId, along: f64 },
    /// It runs into a lake, a salt lake or a pan.
    Lake(LakeId),
    /// It sinks into the ground or dries up on the way.
    Lost,
}

/// One point of a river's centre line.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct CoursePoint {
    pub at: DVec2,
    /// Metres down the course from its source.
    pub along: f64,
    /// Metres above the sea of the bottom of the channel. Never rises downstream.
    pub bed: f32,
    /// Metres above the sea of the top of the banks, which is the water level when the
    /// channel is full. Never rises downstream, and is not above the lowest ground the
    /// survey found nearby except just upstream of a lake or the sea.
    pub bank: f32,
    /// Metres across between the banks.
    pub width: f32,
    /// Metres of water when the channel is full.
    pub depth: f32,
    /// Cubic metres a second when the channel is full.
    pub bank_full: f32,
    /// Cubic metres a second in each month.
    pub flow: ByMonth,
}

/// A river from its source to its mouth. Its tributaries are watercourses of their own.
#[derive(Clone, PartialEq, Debug)]
pub struct Watercourse {
    pub id: RiverId,
    pub rise: Rise,
    pub mouth: Mouth,
    /// The centre line, source first; at least two points. A tributary's last point is on
    /// the centre line of the river it joins.
    pub points: Vec<CoursePoint>,
    /// Rivers that join this one and how far down it, source first.
    pub joined_by: Vec<(RiverId, f64)>,
    /// Whether it runs dry for at least a month along half of the course it was surveyed on.
    dry: bool,
}

impl Watercourse {
    /// Metres from source to mouth.
    pub fn length(&self) -> f64 {
        self.points.last().map_or(0.0, |p| p.along)
    }

    /// The river so many metres down its course; past either end, the end. The flow is
    /// that of the last point passed, so that a tributary's water is there only below
    /// where it joins.
    pub fn at(&self, along: f64) -> CoursePoint {
        let after = self.points.partition_point(|p| p.along <= along).clamp(1, self.points.len() - 1);
        let (a, b) = (&self.points[after - 1], &self.points[after]);
        let t = ((along - a.along) / (b.along - a.along).max(1e-9)).clamp(0.0, 1.0);
        let mix = |p: f32, q: f32| p + (q - p) * t as f32;
        CoursePoint {
            at: a.at.lerp(b.at, t),
            along: along.clamp(0.0, self.length()),
            bed: mix(a.bed, b.bed),
            bank: mix(a.bank, b.bank),
            width: mix(a.width, b.width),
            depth: mix(a.depth, b.depth),
            bank_full: a.bank_full,
            flow: if t >= 1.0 { b.flow } else { a.flow },
        }
    }

    /// Whether it runs dry for at least a month along half of its course or more, as
    /// surveyed.
    pub fn seasonal(&self) -> bool {
        self.dry
    }
}

/// What a hollow in the ground makes of the water that reaches it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum LakeKind {
    /// Full to its outlet, and fresh.
    Fresh,
    /// More dries up than comes in, so it lies below its outlet and is salt.
    Salt,
    /// It holds water for part of the year.
    Seasonal,
    /// A salt pan: what little reaches it never stands.
    Pan,
}

/// A lake, or a basin that would hold one in a wetter climate.
#[derive(Clone, PartialEq, Debug)]
pub struct Lake {
    pub id: LakeId,
    pub kind: LakeKind,
    /// The deepest place in it.
    pub at: DVec2,
    /// Metres above the sea of the water in its highest month; for a pan, of the salt.
    pub level: f32,
    /// Metres above the sea of the bottom at `at`, at the survey's grain.
    pub floor: f32,
    /// Metres of water over the deepest place in each month.
    pub depth: ByMonth,
    /// Square metres of water in its highest month; for a pan, of the salt.
    pub area: f64,
    /// Cubic metres it holds in its highest month.
    pub volume: f64,
    /// Cubic metres a second that leave by the outlet in each month: nothing unless the
    /// lake is fresh.
    pub outflow: ByMonth,
    /// The shore at `level` as closed rings, the last point joining the first: the outer
    /// shore, and then any islands.
    pub shore: Vec<Vec<DVec2>>,
    /// Rivers that run into it.
    pub fed_by: Vec<RiverId>,
    /// The river that leaves it, if what leaves is enough for one.
    pub outlet: Option<RiverId>,
}

impl Lake {
    /// What the [`crate::waters::Waters`] answers call it. A pan is not water at all.
    pub fn water(&self) -> Option<WaterKind> {
        match self.kind {
            LakeKind::Fresh | LakeKind::Seasonal => Some(WaterKind::Lake),
            LakeKind::Salt => Some(WaterKind::SaltLake),
            LakeKind::Pan => None,
        }
    }
}

/// A country's water, surveyed.
#[derive(Clone, Debug)]
pub struct Hydrology {
    rules: Rules,
    heights: Field<f32>,
    runoff: Field<f32>,
    recharge: Field<f32>,
    /// A bit for each month, January lowest, in which water there bears a wagon.
    ice: Field<u16>,
    rivers: Vec<Watercourse>,
    lakes: Vec<Lake>,
    index: index::Index,
}

impl Hydrology {
    /// Works out the water of a square map from `-half` to `half` metres on both axes. The
    /// same ground, sky and rules always give the same rivers.
    pub fn survey(ground: &dyn Ground, sky: &dyn Sky, half: f64, rules: &Rules) -> Hydrology {
        let heights = Field::from_fn(half, rules.cell, |at| ground.height(at.x, at.y));
        let budget = budget::Budget::of(&heights, sky, rules);
        let floors = floors(ground, &heights, rules);
        let drainage = drainage::Drainage::of(&floors, rules);
        let flow = flow::Flow::of(&floors, drainage, &budget, rules);
        let shores = shores::Shores::of(&heights, &flow);
        let (rivers, lakes) = courses::trace(ground, &heights, &flow, &shores, rules);
        let index = index::Index::of(&heights, shores, &rivers, &lakes, rules);
        let field = |values: Vec<f32>| {
            let mut field = Field::new(half, rules.cell, 0.0);
            field.cells_mut().copy_from_slice(&values);
            field
        };
        let mut ice = Field::new(half, rules.cell, 0);
        ice.cells_mut().copy_from_slice(&budget.ice);
        Hydrology {
            rules: rules.clone(),
            ice,
            runoff: field(budget.runoff.iter().map(|m| m.iter().sum()).collect()),
            recharge: field(budget.recharge),
            heights,
            rivers,
            lakes,
            index,
        }
    }

    pub fn rules(&self) -> &Rules {
        &self.rules
    }

    /// Every river, by id.
    pub fn rivers(&self) -> &[Watercourse] {
        &self.rivers
    }

    /// Every lake and pan, by id.
    pub fn lakes(&self) -> &[Lake] {
        &self.lakes
    }

    pub fn river(&self, id: RiverId) -> Option<&Watercourse> {
        self.rivers.get(id.0 as usize)
    }

    pub fn lake(&self, id: LakeId) -> Option<&Lake> {
        self.lakes.get(id.0 as usize)
    }

    /// Metres above the sea of the ground at the middle of each cell, as sampled.
    pub fn heights(&self) -> &Field<f32> {
        &self.heights
    }

    /// Millimetres of water that run off each cell in a year.
    pub fn runoff(&self) -> &Field<f32> {
        &self.runoff
    }

    /// Millimetres of water that sink to the ground water under each cell in a year and
    /// are not drawn up again: what wells can live on.
    pub fn recharge(&self) -> &Field<f32> {
        &self.recharge
    }

    /// The shore of the sea as separate pieces of line, in no particular order.
    pub fn coast(&self) -> impl Iterator<Item = [DVec2; 2]> + '_ {
        self.index.coast()
    }

    /// Metres wide and deep at a point of a river in each month.
    pub fn width_and_depth(&self, point: &CoursePoint) -> (ByMonth, ByMonth) {
        let mut out = (ByMonth::ZERO, ByMonth::ZERO);
        for m in 0..12 {
            let share = point.flow.0[m] / point.bank_full.max(1e-6);
            if share > 0.0 {
                out.0.0[m] = point.width * share.powf(self.rules.width_at_station);
                out.1.0[m] = point.depth * share.powf(self.rules.depth_at_station);
            }
        }
        out
    }

    /// The river within `reach` metres whose course passes nearest a place, and how many
    /// metres down it.
    pub fn nearest_river(&self, at: DVec2, reach: f64) -> Option<(RiverId, f64)> {
        self.near(at, reach).into_iter().find_map(|near| match near.body {
            Body::River { id, along } => Some((id, along)),
            _ => None,
        })
    }

    /// All the water within `reach` metres of a place, nearest first, named so that it can
    /// be drawn from: at most one answer for each river, lake or sea. Pans are left out.
    pub fn near(&self, at: DVec2, reach: f64) -> Vec<Near> {
        self.index.near(self, at, reach)
    }
}

/// The lowest ground found in each cell. Dry land stays above the sea.
fn floors(ground: &dyn Ground, heights: &Field<f32>, rules: &Rules) -> Field<f32> {
    let mut floors = heights.clone();
    let count = rules.soundings;
    if count < 2 {
        return floors;
    }
    for iz in 0..heights.side() {
        for ix in 0..heights.side() {
            let floor = floors.get_mut(ix, iz);
            if *floor < SEA_LEVEL {
                continue;
            }
            let corner = heights.centre(ix, iz) - heights.cell() * 0.5;
            let step = heights.cell() / count as f64;
            for k in 0..count * count {
                let at = corner + DVec2::new((k % count) as f64 + 0.5, (k / count) as f64 + 0.5) * step;
                *floor = floor.min(ground.height(at.x, at.y)).max(SEA_LEVEL);
            }
        }
    }
    floors
}

/// A particular piece of water.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Body {
    /// A river, so many metres down its course.
    River { id: RiverId, along: f64 },
    Lake(LakeId),
    Sea,
}

/// A piece of water near a place.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Near {
    pub body: Body,
    /// The nearest point of it.
    pub at: DVec2,
    /// Metres away; nothing for a place that is in it.
    pub distance: f64,
}
