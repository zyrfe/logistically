//! Every tunable number of the hazards.
use super::{Kind, Protection};

/// "Source" marks a figure from published work; "recalled" one that is published but was
/// written down from memory and not looked up again; "measured" one fitted to this game's
/// own climate; the rest are judgement.
#[derive(Clone, PartialEq, Debug)]
pub struct Rules {
    // ---- The survey ----
    /// Metres between stations along a line.
    pub step: f64,
    /// Metres to either side within which slopes are looked at; no path is longer.
    pub reach: f64,
    /// A hazard expected less often than this in a year is neither told nor drawn. Once in
    /// two hundred years.
    pub least_rate: f64,
    /// A month with less than this share of the year's strikes has none.
    pub least_month: f64,
    /// Metres between strikes on the line that still count as one stretch.
    pub gap: f64,
    /// Longest stretch, metres, for one hazard: from slopes and cuttings, and otherwise.
    pub longest: [f64; 2],

    // ---- A place's spread of weather ----
    /// Spread of a month's rain as a share of its mean is the first plus the second over
    /// the square root of the year's millimetres. Measured on `logistically_climate`.
    pub rain_spread: [f64; 2],
    /// Spread of a month's temperature, C: in the warmest month, and more for each degree
    /// colder than it. Measured likewise.
    pub warmth_spread: [f64; 2],
    /// All a month's water falls as snow at a mean below the first, as rain above the
    /// second, C. Recalled: McCabe and Markstrom 2007, as in the hydrology.
    pub snow: [f64; 2],
    /// Millimetres of snow water melted in a month for each degree above -2 C. Recalled: a
    /// degree-day factor of about 3 mm.
    pub melt: f64,
    /// Share of last month's water still in the ground.
    pub carried_over: f64,

    // ---- Avalanches ----
    /// Degrees of slope at which snow never starts, starts freely from and to, and will not
    /// lie. Source: nearly all start between 30 and 45 degrees, most near 38 (McClung and
    /// Schaerer, The Avalanche Handbook).
    pub snow_slope: [f64; 4],
    /// Metres of settled snow that begin to bury rough ground, and that do so entirely.
    pub snow_cover: [f64; 2],
    /// Metres of new snow that bring a slope down once. Recalled: storms of 0.3 to 1 m are
    /// the usual cause.
    pub snow_load: f64,
    /// Share of releases big enough to leave the start zone and run the path. Recalled: most
    /// avalanches are small.
    pub large: f64,
    /// Releases that a month of steady thaw brings.
    pub thaw_load: f64,
    /// How much oftener a slope facing away from the sun runs, and seldomer one facing it.
    pub shade: f64,
    /// Share of the frequency left on slopes below the tree line.
    pub in_trees: f64,
    /// Slab width as a share of the start zone's length down the slope, and its least and
    /// greatest, metres.
    pub slab: [f64; 3],
    /// Runout: the farthest snow reaches is where the sight line back to the start falls to
    /// the first times beta less the second, beta being the sight angle from the first
    /// ground of 10 degrees or less. Recalled: Lied and Bakkehoi 1980, 0.96 and 1.4.
    pub runout: [f64; 2],
    /// Share of releases that come so far; and the sight angle that nearly all reach.
    pub farthest: f64,
    pub near_angle: f64,

    // ---- Slides ----
    /// Degrees of slope below which earth does not run, and from which it does freely.
    pub earth_slope: [f64; 2],
    /// Slides a year on a square kilometre of the worst ground in a month's water of
    /// `wet_month` every month.
    pub slides: f64,
    /// Millimetres of water in a month, with what is left of the last, that count as wet;
    /// how steeply slides grow with it; and the most it comes to.
    pub wet_month: f64,
    pub wet_power: f64,
    pub wet_most: f64,
    /// How many times likelier in a hollow that gathers water.
    pub hollow: f64,
    /// Sight angles all slides reach, and one in a hundred: on open slopes and in hollows.
    /// From a slope gentler than the first, the slope's own angle, and as much less.
    /// Recalled: small slides stop at about 30 degrees, great ones and debris flows at 11
    /// to 15 (Corominas 1996).
    pub slide_reach: [f64; 2],
    pub flow_reach: [f64; 2],
    /// Metres wide when it comes to the line.
    pub slide_width: f64,
    /// Metres of cutting that double the slides reaching the line, by taking away the toe.
    pub toe: f64,
    /// Slips a year in a kilometre of cutting 5 m deep, in deep soil under a steep
    /// hillside, wet every month; and how they grow with depth.
    pub slips: f64,
    pub slip_power: f64,

    // ---- Rockfall ----
    /// Degrees of slope at which rock begins to fall, and does so freely.
    pub rock_slope: [f64; 2],
    /// Falls a year big enough to stop a train, from a square kilometre of crag (in plan)
    /// that freezes and thaws every month.
    pub rockfalls: f64,
    /// Sight angles all falls reach and one in a hundred. Recalled: 27.5 degrees is the
    /// least angle from the crag's foot (Evans and Hungr 1993).
    pub rock_reach: [f64; 2],
    /// Falls a year in a kilometre of rock cutting 5 m deep that freezes and thaws every
    /// month.
    pub cutting_rockfalls: f64,

    // ---- Rivers ----
    /// Times a year a river leaves its banks. Source: banks are full about every year and
    /// a half (Leopold, Wolman and Miller 1964).
    pub bank_full: f64,
    /// A month's highest flow over its mean.
    pub peak: f64,
    /// Spread of the logarithm of a month's peak beyond what its rain explains, in wet
    /// country and in desert. Recalled: the hundred-year flood is about 3 times the mean
    /// yearly one in wet country and 5 to 10 times in dry (Farquharson and others 1992).
    pub flood_spread: [f64; 2],
    /// Metres deep at one cubic metre a second. As the hydrology's own rule.
    pub depth: f64,
    /// How a river's depth grows with its flow. Recalled: 0.4, Leopold and Maddock 1953.
    pub stage: f64,
    /// Metres from a river within which its flood plain is looked for.
    pub plain: f64,
    /// Metres below the formation at which water begins to take the bank.
    pub freeboard: f32,
    /// Flow, as a multiple of bank-full, at which an ordinary bridge loses its footings.
    pub scour: f64,
    /// Metres the snow and rain that feed a river fall above the place it is met.
    pub catchment_above: f64,
    /// Square kilometres that make a watercourse worth telling of, and the most looked for.
    pub wash_area: [f64; 2],
    /// Washouts a year at a culvert draining 5 square kilometres in wet country; how many
    /// times more in desert; and how they grow with the area.
    pub washouts: f64,
    pub wash_dry: f64,
    pub wash_power: f64,

    // ---- Drifts and marsh ----
    /// Metres of new snow that make one drifting storm.
    pub drift_snow: f64,
    /// Metres of cutting that begin to fill with drift, and that do so freely.
    pub drift_cut: [f64; 2],
    /// Share of drifting storms that block a line on the level in open country.
    pub drift_level: f64,
    /// Metres of bank that keep the track blown clear.
    pub drift_bank: f64,
    /// Rise over run, across 400 m, below which country is open to the wind, and below
    /// which it may be marsh.
    pub open_slope: f32,
    pub marsh_slope: f32,
    /// Metres from water, and above it, within which flat ground is marsh.
    pub marsh_reach: f64,
    pub marsh_above: f32,
    /// Year's millimetres of rain over 20 times the mean temperature plus 140: marsh needs
    /// at least this. Source for the measure: Koeppen's limit of dry climates is 1.
    pub marsh_wet: f64,
    /// Sinkings a year in a kilometre of bank 2 m high on marsh.
    pub sinkings: f64,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules {
            step: 50.0,
            reach: 2_500.0,
            least_rate: 0.005,
            least_month: 0.02,
            gap: 200.0,
            longest: [1_000.0, 4_000.0],
            rain_spread: [0.30, 10.5],
            warmth_spread: [1.4, 0.07],
            snow: [-2.0, 3.3],
            melt: 90.0,
            carried_over: 0.4,
            snow_slope: [28.0, 34.0, 42.0, 52.0],
            snow_cover: [0.5, 1.3],
            snow_load: 1.2,
            large: 0.15,
            thaw_load: 0.6,
            shade: 0.25,
            in_trees: 0.25,
            slab: [0.6, 60.0, 250.0],
            runout: [0.96, 1.4],
            farthest: 0.01,
            near_angle: 33.0,
            earth_slope: [16.0, 34.0],
            slides: 0.35,
            wet_month: 200.0,
            wet_power: 2.0,
            wet_most: 8.0,
            hollow: 3.0,
            slide_reach: [32.0, 17.0],
            flow_reach: [28.0, 11.0],
            slide_width: 40.0,
            toe: 6.0,
            slips: 1.0,
            slip_power: 1.3,
            rock_slope: [40.0, 50.0],
            rockfalls: 8.0,
            rock_reach: [40.0, 28.0],
            cutting_rockfalls: 0.6,
            bank_full: 1.0 / 1.5,
            peak: 2.0,
            flood_spread: [0.45, 0.9],
            depth: 0.35,
            stage: 0.4,
            plain: 2_500.0,
            freeboard: 0.3,
            scour: 3.0,
            catchment_above: 300.0,
            wash_area: [1.5, 20.0],
            washouts: 0.015,
            wash_dry: 2.5,
            wash_power: 0.4,
            drift_snow: 0.6,
            drift_cut: [0.5, 2.5],
            drift_level: 0.15,
            drift_bank: 1.0,
            open_slope: 0.06,
            marsh_slope: 0.004,
            marsh_reach: 1_000.0,
            marsh_above: 1.5,
            marsh_wet: 1.8,
            sinkings: 0.25,
        }
    }
}

impl Rules {
    /// The share of a hazard's strikes that a protection keeps off the metres it covers.
    /// Judgement throughout; the period's snow sheds were held to be nearly proof.
    pub fn removes(&self, protection: Protection, kind: Kind) -> f64 {
        use Kind::*;
        use Protection::*;
        match (protection, kind) {
            (SnowShed, Avalanche) => 0.92,
            (SnowShed, Drift) => 0.98,
            (SnowShed, Rockfall | CuttingRockfall) => 0.3,
            (Gallery, Avalanche | Drift) => 0.97,
            (Gallery, Rockfall | CuttingRockfall) => 0.95,
            (Gallery, Slide) => 0.6,
            (DeflectingWall, Avalanche) => 0.6,
            (DeflectingWall, Slide) => 0.5,
            (RockCatch, Rockfall) => 0.7,
            (RockCatch, CuttingRockfall) => 0.8,
            (RetainingWall, CuttingSlip) => 0.7,
            (RetainingWall, Slide) => 0.25,
            (Drains, CuttingSlip) => 0.5,
            (Drains, Slide) => 0.2,
            (Riprap, Flood) => 0.7,
            (Riprap, Scour) => 0.4,
            (LargerWaterway, Scour) => 0.8,
            (LargerWaterway, Washout) => 0.85,
            (SnowFence, Drift) => 0.7,
            (MattressAndDrains, SoftGround) => 0.8,
            _ => 0.0,
        }
    }
}
