//! What the ground, the water and the weather may do to a line of railway: the advice a
//! surveyor would give before it is built, and what then befalls it over the years.
//!
//! The two agree because they are one reckoning. For each hazard there is a function that
//! says how likely it is to strike in a month of given weather ([`season`]). An event is
//! drawn from that function and the month's real weather ([`befalls`]); the advice is the
//! same function averaged over the spread of weather the place's normals imply. A hazard
//! too rare to report is also never drawn.
//!
//! - [`relief`]: the ground at 64 m, and which slopes send down snow, earth or rock, how
//!   far, and how often.
//! - [`season`]: a month's weather, the snow lying, and what sets each hazard off.
//! - [`river`]: how high a river rises and how often, from its twelve monthly means.
//! - [`Survey::assess`]: the hazards along a line. The slow part, reading the ground
//!   within 2.5 km, is kept in the [`Survey`], so a line redrawn nearby is quick.
//! - [`Survey::remedies`]: what would lessen one of them.
//! - [`befalls`]: what a month of real weather does to an assessed line.
//! - [`levels`]: how bad each hazard is over the whole country, for a map.
//!
//! Left out: rain shadow and wind (the climate has neither, so lee slopes and drifting
//! are not told apart by direction), blown sand and rails buckled by heat (nothing here
//! says where sand lies or how the rails were laid), fire, and earthquakes.
mod advice;
mod assess;
mod country;
mod events;
mod relief;
mod remedy;
mod river;
mod rules;
mod season;

pub use advice::{how_often, month_words};
pub use assess::Survey;
pub use country::{levels, Levels};
pub use events::{befalls, Befallen, Event};
pub use remedy::{Move, Remedy, Way};
pub use rules::Rules;
pub use season::{days_of, MonthWeather, Spot, Watch};

use crate::hydrology::Hydrology;
use crate::waters::{ByMonth, Waters};
use glam::DVec2;
use logistically_core::{Ground, Sky};
use serde::{Deserialize, Serialize};

/// What may strike a line.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum Kind {
    /// Snow from an open slope above.
    Avalanche,
    /// Earth from a hillside above; in a hollow, a flow of mud and stones.
    Slide,
    /// Rock from crags above.
    Rockfall,
    /// The side of the line's own cutting coming in.
    CuttingSlip,
    /// Rock from the sides of the line's own cutting.
    CuttingRockfall,
    /// A river over its banks and over or through the line's bank.
    Flood,
    /// A flood taking a bridge's footings.
    Scour,
    /// A cloudburst down a small or dry watercourse, taking the culvert and the bank.
    Washout,
    /// Snow blown on to the line much deeper than it falls.
    Drift,
    /// Marsh that lets the bank sink.
    SoftGround,
}

impl Kind {
    pub const ALL: [Kind; 10] = [
        Kind::Avalanche,
        Kind::Slide,
        Kind::Rockfall,
        Kind::CuttingSlip,
        Kind::CuttingRockfall,
        Kind::Flood,
        Kind::Scour,
        Kind::Washout,
        Kind::Drift,
        Kind::SoftGround,
    ];
}

/// Something built to keep a hazard off the line. The simulation maps these to the land
/// crate's catalogue.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum Protection {
    /// A timber roof that carries snow over the line.
    SnowShed,
    /// A roof strong enough for rock as well as snow.
    Gallery,
    /// A wall or mound above the line that turns a slide aside.
    DeflectingWall,
    /// A ditch and a fence or wall at the foot of a rock face.
    RockCatch,
    /// Walls holding the sides of a cutting.
    RetainingWall,
    /// Stone-filled drains that keep a slope from soaking.
    Drains,
    /// Stone facing on a bank beside water. If the bank is raised as well, that is told by
    /// the formation level.
    Riprap,
    /// Longer spans, deeper footings, or a bigger culvert.
    LargerWaterway,
    SnowFence,
    /// Brushwood mattress and side drains under a bank on marsh.
    MattressAndDrains,
}

impl Protection {
    pub const ALL: [Protection; 10] = [
        Protection::SnowShed,
        Protection::Gallery,
        Protection::DeflectingWall,
        Protection::RockCatch,
        Protection::RetainingWall,
        Protection::Drains,
        Protection::Riprap,
        Protection::LargerWaterway,
        Protection::SnowFence,
        Protection::MattressAndDrains,
    ];
}

/// A protection standing on a line, in metres from its start.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Protected {
    pub kind: Protection,
    pub from: f64,
    pub to: f64,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Carried {
    Bridge,
    Tunnel,
}

/// How a stretch of the line lies in the ground.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Section {
    /// Metres from the start of the line.
    pub from: f64,
    pub to: f64,
    /// Metres above the sea of the formation at each end.
    pub level: [f32; 2],
    /// Metres of ground standing above the formation at the deeper side of the cutting;
    /// nothing on a bank.
    pub cut: f32,
    /// Whether the cutting is mostly in rock, if that is known.
    pub rock: Option<bool>,
    pub carried: Option<Carried>,
}

/// A line of route, and as much as is known of how it is built. Where no section covers
/// it, it is taken to lie on the ground, with a bridge over each river.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Line {
    pub points: Vec<[f64; 2]>,
    /// In order and not overlapping.
    pub sections: Vec<Section>,
    pub protections: Vec<Protected>,
}

impl Line {
    /// A line on the ground with nothing known of its works.
    pub fn along(points: &[DVec2]) -> Line {
        Line { points: points.iter().map(|p| [p.x, p.y]).collect(), ..Line::default() }
    }

    /// Metres from end to end.
    pub fn length(&self) -> f64 {
        self.points.windows(2).map(|p| DVec2::from(p[0]).distance(p[1].into())).sum()
    }
}

/// What lies on the bedrock at a place.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Earth {
    /// Metres of soil.
    pub soil: f32,
    /// Whether bare rock shows.
    pub rock: bool,
    /// Whether trees stand there.
    pub wooded: bool,
}

/// Everything the assessment reads.
#[derive(Clone, Copy)]
pub struct Country<'a> {
    pub ground: &'a dyn Ground,
    pub sky: &'a dyn Sky,
    pub waters: &'a dyn Waters,
    /// The soil, rock and trees at a place. Without it they are guessed from the slope
    /// and the climate, and the advice is less sure.
    pub earth: Option<&'a dyn Fn(DVec2) -> Earth>,
    /// Metres above the sea of the top of the banks of the river at a point of its course:
    /// see [`banks`]. Without it, the lowest ground within 120 m across the river there.
    pub banks: Option<&'a dyn Fn(DVec2) -> Option<f32>>,
}

impl<'a> Country<'a> {
    pub fn new(ground: &'a dyn Ground, sky: &'a dyn Sky, waters: &'a dyn Waters) -> Country<'a> {
        Country { ground, sky, waters, earth: None, banks: None }
    }
}

/// The level of the banks as the hydrology knows it, for [`Country::banks`].
pub fn banks(water: &Hydrology) -> impl Fn(DVec2) -> Option<f32> + '_ {
    move |at| {
        let (id, along) = water.nearest_river(at, water.heights().cell())?;
        Some(water.river(id)?.at(along).bank)
    }
}

/// How sure the advice is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum Sureness {
    /// Little was known: the works or the soil were guessed.
    Guess,
    Rough,
    Good,
}

/// What one strike does, on the average or in the event. Money and gangs are left to the
/// simulation.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Damage {
    /// Hours the line would be shut with a gang at hand. Nothing for a drift: the
    /// simulation's own snow on the rails decides that.
    pub hours: f64,
    /// Metres of track to be put right.
    pub metres: f64,
    /// Cubic metres of snow, earth or rock to be taken off the line.
    pub clear: f64,
    /// Cubic metres of bank to be made good.
    pub fill: f64,
    /// Metres of snow added to what lies on the track over those metres.
    pub snow: f64,
    /// Whether a bridge or culvert has to be rebuilt.
    pub bridge: bool,
}

/// Where a hazard comes from, for drawing.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Origin {
    /// The start of the worst path, the river, or the cutting itself: x, z and height.
    pub at: [f64; 3],
    /// The slopes it starts from, or the flooded ground; a closed ring, or nothing.
    pub outline: Vec<[f64; 2]>,
    /// The way it comes, start first; ends at or beyond the line. May be nothing.
    pub path: Vec<[f64; 2]>,
}

/// One hazard on one stretch of a line.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Hazard {
    pub kind: Kind,
    /// Metres from the start of the line.
    pub from: f64,
    pub to: f64,
    /// The middle of the stretch.
    pub at: [f64; 2],
    pub origin: Origin,
    /// Strikes expected in a year in each month with the protections there are; nothing in
    /// a month means it never strikes then.
    pub months: ByMonth,
    /// The same with no protection.
    pub bare: ByMonth,
    /// What a usual strike does.
    pub damage: Damage,
    pub sure: Sureness,
    /// How the weather sets it off: used by [`befalls`].
    pub watch: Watch,
}

impl Hazard {
    /// Strikes expected in a year, with the protections there are.
    pub fn rate(&self) -> f64 {
        self.months.0.iter().map(|m| *m as f64).sum()
    }

    /// The same with none.
    pub fn bare_rate(&self) -> f64 {
        self.bare.0.iter().map(|m| *m as f64).sum()
    }

    pub fn length(&self) -> f64 {
        self.to - self.from
    }
}

/// A piece of the line on which the same hazards bear throughout.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Stretch {
    pub from: f64,
    pub to: f64,
    /// Places in [`Assessment::hazards`].
    pub hazards: Vec<usize>,
    /// Hours a year this stretch may expect to be shut by them, as its share by length.
    pub hours: f64,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Assessment {
    pub length: f64,
    /// By where they begin.
    pub hazards: Vec<Hazard>,
    /// From one end to the other, with no gaps; many have no hazards.
    pub stretches: Vec<Stretch>,
    /// The protections that were counted.
    pub protections: Vec<Protected>,
}

impl Assessment {
    /// Hours a year the whole line may expect to be shut, leaving out snow on the rails.
    /// Each hazard's hours are added, so places one flood shuts together count apart: an
    /// upper bound.
    pub fn hours(&self) -> f64 {
        self.hazards.iter().map(|h| h.rate() * h.damage.hours).sum()
    }
}

/// Assesses one line with nothing kept: see [`Survey`] for a line that is being moved.
pub fn assess(line: &Line, country: &Country, rules: &Rules) -> Assessment {
    Survey::new(rules.clone()).assess(line, country)
}
