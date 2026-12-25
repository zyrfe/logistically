//! Every number behind the survey of the country and the towns put on it.

/// A run from nothing to full, or, with the first figure the larger, from full down to
/// nothing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Ramp(pub f64, pub f64);

impl Ramp {
    /// Where a figure stands between the ends: 0 at the first, 1 at the second, smooth
    /// between and flat beyond.
    pub fn of(self, value: f64) -> f64 {
        let t = ((value - self.0) / (self.1 - self.0)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }
}

/// The numbers. Those marked "source" come from a published figure, quoted from memory;
/// the rest are judgement, and are there to be tuned.
#[derive(Clone, PartialEq, Debug)]
pub struct Rules {
    // The grid.
    /// Metres across a cell of the survey. Judgement: about an hour's walk.
    pub cell: f64,
    /// Metres over which the slope of building ground and fields is measured. Judgement.
    pub slope_span: f64,

    // Water.
    /// Metres within which water is looked for. Judgement: beyond this nobody hauls it.
    pub water_reach: f64,
    /// Metres from the water, from no trouble at all to of no use. Judgement.
    pub water_distance: Ramp,
    /// Cubic metres a second in the driest month below which a river counts as dry.
    /// Judgement: a tenth of a litre a second is a spring that fills a trough.
    pub dry_flow: f64,
    /// What a river that is dry some months is worth against one that never is, before the
    /// share of the year it runs is counted. Judgement: holes dug in the bed, tanks, ponds.
    pub seasonal_worth: f64,
    /// Rain over what the air could take up in a year, from no wells or brooks to as many
    /// as anyone wants. Source for the classes: UNEP's aridity index, under 0.2 arid, 0.2
    /// to 0.5 half-arid, over 0.65 humid. Using it for wells is judgement.
    pub wells: Ramp,
    /// The most that wells and unmapped brooks are worth against a river. Judgement.
    pub wells_worth: f64,
    /// People that wells and brooks can keep in one town. Judgement.
    pub wells_people: f64,
    /// Cubic metres of water a day for each person in a town, with its animals and trades.
    /// Judgement, about the 100 litres of a period town with pipes.
    pub water_per_person: f64,
    /// Width of a river in metres for the square root of its flow in cubic metres a second.
    /// Source: Lacey's regime formula, 4.8.
    pub river_width: f64,

    // Land.
    /// Mean monthly temperature above which crops grow, C. Source: the usual 5 C.
    pub growing_temperature: f64,
    /// Degrees about that over which a month passes from not counting to counting whole.
    pub growing_band: f64,
    /// Millimetres of water that soil holds for plants. Source: Thornthwaite and Mather's
    /// tables, 100 to 150 for most loams.
    pub soil_water: f64,
    /// Share of the water plants could use that a month must have to count as growing.
    /// Judgement.
    pub growing_moisture: f64,
    /// Growing months, from no harvest to a safe one. Judgement: spring wheat stands three
    /// to four months in the field, and the ends of the season are not sure.
    pub season: Ramp,
    /// Share of the growing year's water need that is met, from hopeless to ample.
    pub moisture: Ramp,
    /// Rise over run, from good to too steep to plough. Source: ploughing by horse grows
    /// hard above about 15 in 100.
    pub plough_slope: Ramp,
    /// Rise over run, from good to too steep to graze. Judgement.
    pub pasture_slope: Ramp,
    /// Millimetres of rain a year, from bare ground to sound grazing. Judgement: ranching
    /// began at about 250.
    pub pasture_rain: Ramp,
    /// Months above the growing temperature, from none to enough grass. Judgement.
    pub pasture_months: Ramp,
    /// What pasture is worth to the land layer against ploughland. Judgement.
    pub pasture_worth: f64,
    /// Metres from a river or a fresh lake, from watered by ditch to out of reach. Judgement.
    pub ditch_distance: Ramp,
    /// Metres above it, from watered by ditch to too high. Judgement.
    pub ditch_lift: Ramp,
    /// Square kilometres that one cubic metre a second waters. Source: the common duty of a
    /// litre a second to the hectare, which is 10.
    pub ditch_duty: f64,
    /// What watered land is worth against land with good rain. Judgement.
    pub ditch_worth: f64,

    // Ground to build on.
    /// Rise over run, from good building ground to none. Judgement.
    pub building_slope: Ramp,
    /// Metres above the river, from its flood bed to safely dry. Judgement.
    pub flood_rise: Ramp,
    /// How many widths of the river its flood bed reaches to either side. Judgement.
    pub flood_widths: f64,
    /// Metres that a town is set back from the bank. Judgement.
    pub set_back: f64,

    // Getting about before the railway.
    /// Metres from the shore or the river within which a place has the use of it.
    pub shore_reach: f64,
    /// Share of the ways the wind can come from that land closes off, from an open coast to
    /// a good harbour. Judgement: a straight coast is a little over one half.
    pub shelter: Ramp,
    /// Metres out from the shore at which land is looked for. Judgement: beyond the last
    /// the sea has room to rise.
    pub shelter_rings: [f64; 4],
    /// Cubic metres a second in the river's middling year, from no boats to river steamers.
    /// Judgement: the upper Ohio, open to steamers most of the year, carries about 900.
    pub boats: Ramp,
    /// Cubic metres a second above which a river is worth a town at its crossing.
    pub crossing_flow: Ramp,
    /// Metres deep in the driest month that can still be forded. Source: about 0.6 for a
    /// loaded wagon is commonly given.
    pub ford_depth: f64,
    /// Width against the width expected of such a flow, from the usual to a narrows.
    pub narrows: Ramp,
    /// Metres of climb to either side that make a pass, and that make a valley mouth.
    pub pass_climb: Ramp,
    /// What each way of getting about is worth, 0 to 1. Judgement.
    pub harbour_worth: f64,
    pub open_coast_worth: f64,
    pub lake_worth: f64,
    pub boats_worth: f64,
    pub river_mouth_worth: f64,
    pub confluence_worth: f64,
    pub crossing_worth: f64,
    pub pass_worth: f64,
    pub valley_mouth_worth: f64,

    // Climate.
    /// Mean of the coldest month, C, from past bearing to no hardship. Judgement: Winnipeg
    /// is about -17, Yakutsk about -39.
    pub cold: Ramp,
    /// Mean of the warmest month, C, from no summer at all to a fair one. Source: 10 C is
    /// the usual limit of trees.
    pub summer: Ramp,
    /// Mean of the warmest month, C, from easy to hard without water at hand. Judgement.
    pub heat: Ramp,
    /// How much of the climate is lost to full heat with no water. Judgement.
    pub heat_loss: f64,
    /// Metres above the sea, from easy to past bearing. Judgement.
    pub altitude: Ramp,

    // The layers together.
    /// The water layer, from fatal to enough to live on. Judgement.
    pub water_gate: Ramp,
    /// The building layer, from fatal to enough. Judgement.
    pub building_gate: Ramp,
    /// What water, land and ways each add, and together make 1. Judgement.
    pub water_weight: f64,
    pub land_weight: f64,
    pub ways_weight: f64,

    // People.
    /// People to the square kilometre on the best ploughland. Source for the order of it:
    /// the United States census of 1870 classes settled farm country at 7 to 17.
    pub ploughland_people: f64,
    /// People to the square kilometre on the best pasture. Judgement.
    pub pasture_people: f64,
    /// Share of the people who live in a town. Source: about a quarter in the United States
    /// in 1870.
    pub town_share: f64,
    /// Metres of country that trades with a place whatever its roads: a day to market and
    /// back. It is the spread of a bell curve, not an edge. Judgement.
    pub market_reach: f64,
    /// The same for a place with the best ways of getting about.
    pub trade_reach: f64,
    /// How much of that wider country's trade the best placed town could draw. Judgement.
    pub trade_share: f64,
    /// People that fishing and the sea's trade add at the best harbour. Judgement.
    pub sea_people: f64,
    /// People that an attraction of full pull keeps, supplied from outside. Judgement.
    pub attraction_people: f64,

    // Towns.
    /// Viability from which anyone settles, to where everyone would. Judgement.
    pub settling: Ramp,
    /// Of the cells that could have a town and are far enough from others, the share that
    /// get one where viability is best. Judgement.
    pub settled_share: f64,
    /// Metres between towns in the best country.
    pub spacing: f64,
    /// The most metres between towns that poor country asks.
    pub widest_spacing: f64,
    /// Spread of luck and history in a town's size, as the deviation of its logarithm.
    /// Judgement: what makes a few large and many small.
    pub luck: f64,
    /// Metres round a town of a thousand people within which it takes the trade of others.
    pub shadow: f64,
    /// How that grows with the town's people, as a power. Judgement.
    pub shadow_growth: f64,
    /// How hard it bears on the size of the others, as a power. Judgement.
    pub shadow_weight: f64,
    /// Fewest people that make a place on the map.
    pub fewest_people: f64,
    /// People from which a place is a village, a market town and a city.
    pub village: f64,
    pub market_town: f64,
    pub city: f64,
    /// Metres from a town within which nobody starts another later on.
    pub later_spacing: f64,
}

impl Default for Rules {
    fn default() -> Self {
        Rules {
            cell: 4096.0,
            slope_span: 150.0,

            water_reach: 20_000.0,
            water_distance: Ramp(20_000.0, 500.0),
            dry_flow: 0.0001,
            seasonal_worth: 0.5,
            wells: Ramp(0.25, 0.9),
            wells_worth: 0.6,
            wells_people: 4000.0,
            water_per_person: 0.1,
            river_width: 4.8,

            growing_temperature: 5.0,
            growing_band: 5.0,
            soil_water: 120.0,
            growing_moisture: 0.5,
            season: Ramp(3.0, 7.0),
            moisture: Ramp(0.25, 0.8),
            plough_slope: Ramp(0.18, 0.05),
            pasture_slope: Ramp(0.6, 0.2),
            pasture_rain: Ramp(120.0, 450.0),
            pasture_months: Ramp(1.0, 5.0),
            pasture_worth: 0.25,
            ditch_distance: Ramp(8000.0, 2000.0),
            ditch_lift: Ramp(60.0, 15.0),
            ditch_duty: 10.0,
            ditch_worth: 0.85,

            building_slope: Ramp(0.2, 0.04),
            flood_rise: Ramp(0.5, 4.0),
            flood_widths: 3.0,
            set_back: 300.0,

            shore_reach: 5000.0,
            shelter: Ramp(0.6, 0.9),
            shelter_rings: [2500.0, 5000.0, 10_000.0, 18_000.0],
            boats: Ramp(10.0, 600.0),
            crossing_flow: Ramp(3.0, 60.0),
            ford_depth: 0.6,
            narrows: Ramp(1.0, 0.5),
            pass_climb: Ramp(80.0, 400.0),
            harbour_worth: 0.8,
            open_coast_worth: 0.2,
            lake_worth: 0.35,
            boats_worth: 0.6,
            river_mouth_worth: 0.5,
            confluence_worth: 0.35,
            crossing_worth: 0.35,
            pass_worth: 0.3,
            valley_mouth_worth: 0.25,

            cold: Ramp(-38.0, -8.0),
            summer: Ramp(5.0, 14.0),
            heat: Ramp(24.0, 36.0),
            heat_loss: 0.7,
            altitude: Ramp(4500.0, 1800.0),

            water_gate: Ramp(0.03, 0.4),
            building_gate: Ramp(0.0, 0.6),
            water_weight: 0.25,
            land_weight: 0.45,
            ways_weight: 0.3,

            ploughland_people: 14.0,
            pasture_people: 0.8,
            town_share: 0.25,
            market_reach: 8000.0,
            trade_reach: 45_000.0,
            trade_share: 0.4,
            sea_people: 4000.0,
            attraction_people: 2500.0,

            settling: Ramp(0.05, 0.7),
            settled_share: 0.12,
            spacing: 11_000.0,
            widest_spacing: 40_000.0,
            luck: 0.8,
            shadow: 14_000.0,
            shadow_growth: 0.4,
            shadow_weight: 1.5,
            fewest_people: 40.0,
            village: 200.0,
            market_town: 1500.0,
            city: 10_000.0,
            later_spacing: 4000.0,
        }
    }
}
