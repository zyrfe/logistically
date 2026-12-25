//! Every tunable number of the climate, in one place. The reference is the lowlands of
//! eastern and central North America. Where a comment says "normals" it means the
//! 1991-2020 station normals of the US weather service, brought to sea level:
//!
//! | Station | Latitude | January | July | Year | Rain and snow |
//! |---|---|---|---|---|---|
//! | Memphis | 35.1 N | 5.6 C | 28.2 C | 17.4 C | 1,395 mm |
//! | St Louis | 38.7 N | | | 14.1 C | about 1,060 mm |
//! | Albany | 42.7 N | -4.2 C | 22.8 C | 9.7 C | 1,033 mm |
//! | Minneapolis | 44.9 N | -8.8 C | 23.5 C | 8.3 C | 803 mm |
//!
//! The 1870s were colder than those years; a degree is taken off for that.
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Rules {
    pub temperature: Temperature,
    pub weather: Weather,
    pub water: Water,
    /// Left out of what was written before there were regions.
    #[serde(default)]
    pub regions: Regions,
    pub snow: Snow,
    pub frost: Frost,
    pub daylight: Daylight,
    pub grid: Grid,
    pub outlook: Outlook,
}

/// The ordinary temperature of a place, before the passing weather is added.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Temperature {
    /// The latitude the next numbers are given for, degrees.
    pub reference_latitude: f64,
    /// Mean over the year at sea level at the reference latitude. Between Albany and
    /// Minneapolis the normals give about 9.5; less a degree for the 1870s.
    pub yearly_mean: f64,
    /// How much the yearly mean falls for each degree of latitude towards the pole.
    /// Memphis to Minneapolis, both at sea level, is about 0.85.
    pub mean_per_degree: f64,
    /// Half the difference between midwinter and midsummer at the reference latitude.
    /// Albany's is 13.5 and Minneapolis's 16.
    pub yearly_swing: f64,
    /// How much the swing grows for each degree towards the pole. Memphis's swing is
    /// 11.3, ten degrees south of Minneapolis.
    pub swing_per_degree: f64,
    /// The day of the year that is coldest on average: about 20 January inland, a month
    /// after the solstice.
    pub coldest_day: f64,
    /// Cooling with height, degrees per kilometre, averaged over the year. Mountain
    /// stations give a little less than the textbook 6.5.
    pub lapse: f64,
    /// How much more than that it is in midsummer, and less in midwinter, when cold air
    /// lies in the valleys.
    pub lapse_swing: f64,
    /// Half the difference between a clear day's low and high. Minneapolis averages 8 to
    /// 10 between low and high over all days, clear and cloudy.
    pub daily_swing: f64,
    /// The share of the daily swing that a full overcast takes away.
    pub overcast_damping: f64,
    /// The hour of the day that is warmest.
    pub warmest_hour: f64,
}

/// One layer of the passing weather: a pattern of patches that drifts and changes.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Layer {
    /// How far apart independent patches are, kilometres.
    pub size: f64,
    /// Days for the pattern to become a different one.
    pub life: f64,
    /// Kilometres a day the pattern moves to the east and to the south.
    pub east: f64,
    pub south: f64,
    /// Its weight against the other layers.
    pub weight: f64,
}

/// Warm and cold, wet and dry spells.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Weather {
    /// Departures from the ordinary temperature. In order: air masses that pass in a few
    /// days, spells of a week or two, and whole harsh or mild seasons. Travelling
    /// highs and lows are 1,000 to 3,000 km across and move 500 to 1,000 km a day.
    pub warmth: [Layer; 3],
    /// Storms, and the wetter and drier spells they come in.
    pub storms: [Layer; 2],
    /// The spread (standard deviation) of those departures in midsummer, degrees.
    /// Summer days in the northern states vary by about 3.
    pub summer_spread: f64,
    /// What midwinter adds to the spread, for each degree of the yearly swing: brings a
    /// January at 45 N to between 5 and 6, as in the northern states.
    pub winter_spread: f64,
    /// The share of all hours that are wet: about one in eight in the east.
    pub wet_hours: f64,
    /// How the share of wet hours follows the water that falls, as a power of it, where
    /// there is more or less than at home. At 1 dry country would have few falls as heavy
    /// as home's; at 0 as many, all lighter. A judgement between: Las Vegas has about a
    /// tenth of New York's water and a sixth of its wet days.
    pub wet_hours_follow: f64,
    /// The largest share of wet hours in any season anywhere: a judgement, after the
    /// winters of the coast of Washington.
    pub most_wet_hours: f64,
    /// How far short of raining the sky clouds over, in spreads of the storm pattern.
    pub cloud_margin: f64,
    /// Rain or snow heavier than this, in millimetres of water an hour, is a storm.
    pub storm_rate: f64,
}

/// How much rain and snow falls.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Water {
    /// Millimetres of water a year at sea level at the reference latitude: between
    /// Minneapolis's 803 and Albany's 1,033.
    pub yearly: f64,
    /// How much less for each degree towards the pole: Memphis has 1,395 mm.
    pub per_degree: f64,
    /// The least and most a year may have at sea level.
    pub least: f64,
    pub most: f64,
    /// How far midwinter falls below the average, and midsummer rises above it, where
    /// the yearly swing of temperature is the reference one. Minneapolis has 23 mm in
    /// January and 116 in June, Albany is much evener; this lies between. Places with
    /// less of a winter are evener, as Memphis is.
    pub summer_share: f64,
    /// The share more that falls for each kilometre of height, as air is forced up.
    pub per_kilometre: f64,
    /// The height above which it rises no further, metres.
    pub rises_to: f64,
}

/// Regions of moisture, away from home. All of it is judgement, but for what is said of a
/// source; lengths are in kilometres, since they are of the size of the country.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Regions {
    /// Whether there are any. Without them the whole map has the climate of its latitude.
    pub varied: bool,
    /// Within this distance of the origin the climate is the reference one, exactly. Snow
    /// at a place is taken from the four grid points about it, so this is the 48 km that
    /// is promised with the diagonal of the grid (45 km) added.
    pub home: f64,
    /// The distance at which the regions have full play.
    pub blended: f64,
    /// The middles of the dry quarter and the wet one lie between these distances from
    /// home; the edge of the map is at 524.
    pub nearest: f64,
    pub farthest: f64,
    /// How wide each is: at this distance from the middle six tenths of it is left.
    pub radius: f64,
    /// The natural logarithm of what the middle of each has in water against home: -2.2
    /// is a ninth and 0.7 twice.
    pub driest: f64,
    pub wettest: f64,
    /// The size of the drifts of moisture between, and their spread as a logarithm.
    pub drift_size: f64,
    pub drift: f64,
    /// How far places are shifted to bend the outlines of the regions, and over what
    /// distance the bending changes.
    pub bend: f64,
    pub bend_size: f64,
    /// How far from home, in one direction, rain comes wholly in the summer season, and in
    /// the other in the winter one. Between, it goes from home's share to either.
    pub season_width: f64,
    /// The part of the way towards winter rain at which rain is even over the year.
    pub even_at: f64,
    pub season_size: f64,
    pub season_drift: f64,
    /// How far the wet season rises above the average, and the dry one falls below it, at
    /// either end. Sacramento has 97 mm in January and next to none in July (normals);
    /// Denver's plains have five times as much in May to July as in midwinter.
    pub summer_rain: f64,
    pub winter_rain: f64,
    /// The least and most a year may have at sea level, millimetres. Yuma has about 80,
    /// the coast of Washington 2,500 and more.
    pub least: f64,
    pub most: f64,
    /// The height, in metres, above which less falls again, by how much for each
    /// kilometre, and the share it falls to at the least.
    pub rises_to: f64,
    pub falls_per_kilometre: f64,
    pub falls_to: f64,
    /// A season with home's water divided by this is as parched as can be.
    pub parched_at: f64,
    /// What full dryness adds to midsummer, degrees, and to the daily swing, as a share of
    /// it, beyond what the clearer sky does.
    pub parched_heat: f64,
    pub parched_swing: f64,
    /// What it adds to the share gained with each kilometre of height. Mountains in dry
    /// country are far wetter than the plains below: Nevada's have three to five times as
    /// much.
    pub parched_per_kilometre: f64,
}

/// Snow lying on the ground.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Snow {
    /// Half the width of the band about freezing in which snow and rain fall mixed,
    /// degrees.
    pub mixed_band: f64,
    /// Millimetres of water melted in a day by each degree above freezing, at the winter
    /// solstice and at the summer one, when the sun is high. The usual range of
    /// degree-day melt factors for open ground.
    pub melt_winter: f64,
    pub melt_summer: f64,
    /// Millimetres melted by each millimetre of rain for each degree it is above
    /// freezing. The rain's own heat gives 0.0125; damp air condensing on the snow
    /// gives several times that.
    pub rain_melt: f64,
    /// Density of snow as it falls and when fully settled, kilograms a cubic metre.
    pub fresh_density: f64,
    pub settled_density: f64,
    /// The share of the way to fully settled that snow goes in a day, in frost and in a
    /// thaw. Land-surface models commonly settle fresh snow by about a hundredth an hour
    /// towards 300 kilograms a cubic metre.
    pub settle_cold: f64,
    pub settle_thaw: f64,
    /// The most water the snow can hold, millimetres; more slides off or turns to ice.
    pub most_water: f64,
    /// Ground counts as snow-covered from this depth, metres: the weather service's one
    /// inch.
    pub covered: f64,
    /// The day of the year on which a winter's reckoning begins, in the northern half
    /// of the world: late August, when the least snow lies. Half a year on in the south.
    pub year_starts: i64,
    /// Whole years run before that one where snow could last through a summer, so that a
    /// permanent snowfield is already there.
    pub lead_in_years: i64,
    /// A place whose ordinary midsummer is colder than this gets the lead-in, degrees.
    pub lasting_below: f64,
}

/// Ground frozen hard, by the continuous frozen ground index of Molnau and Bissell (1983).
/// Each day the index keeps a share of itself and gains the day's degrees of frost, or
/// loses its degrees of thaw, as far as they get through the snow.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Frost {
    /// The share kept from one day to the next.
    pub kept: f64,
    /// How fast lying snow shuts out the cold and the warmth, for each metre of depth.
    /// The paper gives 0.4 x 0.08 and 0.4 x 0.5 for each centimetre.
    pub snow_shields_cold: f64,
    pub snow_shields_warmth: f64,
    /// The index, in degree-days, from which the ground is too hard to dig. The paper
    /// counts ground as surely frozen above 83 and surely thawed below 56; a later study
    /// (Follum and others, 2018) found the change close to the lower figure.
    pub hard: f64,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Daylight {
    /// The tilt of the earth, degrees.
    pub tilt: f64,
    /// The winter solstice's day of the year in the northern half: 21 December.
    pub solstice: f64,
    /// How far the middle of the sun is below the horizon when its edge shows, degrees:
    /// half its width and the bending of light.
    pub horizon: f64,
    /// Metres on the ground to a degree of latitude.
    pub metres_per_degree: f64,
}

/// How finely the climate is worked out and remembered. These trade time and memory
/// against detail. Places between the points of the grid are interpolated.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Grid {
    /// Metres between columns of the grid. Storms are hundreds of kilometres across, so
    /// this can be coarse.
    pub spacing: f64,
    /// Metres of height between the levels at which snow and frost are reckoned.
    pub level: f64,
    /// The highest level, metres; ground above it has the snow of this height.
    pub top: f64,
    /// Column-years kept in memory, about 25 kB each and 3 kB more for each level used.
    /// Forgetting one costs only the time to work it out again.
    pub kept: usize,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Outlook {
    /// How many past winters, all before the game begins, an outlook is drawn from.
    pub years: i64,
    /// A break in the snow or the frost of no more than this many days does not end the
    /// season.
    pub longest_break: usize,
    /// How far apart places and heights must be, in metres, before the usual sky works
    /// them out separately. Too little to matter to the weather (25 m of height is
    /// 0.15 degrees), and it lets a railhead move on without starting afresh.
    pub usual_spacing: f64,
    pub usual_level: f64,
    /// Places whose usual weather is kept in memory, about 15 kB each.
    pub usual_kept: usize,
}

impl Default for Rules {
    fn default() -> Self {
        Rules {
            temperature: Temperature {
                reference_latitude: 45.0,
                yearly_mean: 8.5,
                mean_per_degree: 0.85,
                yearly_swing: 15.0,
                swing_per_degree: 0.45,
                coldest_day: 20.0,
                lapse: 6.0,
                lapse_swing: 1.0,
                daily_swing: 6.0,
                overcast_damping: 0.7,
                warmest_hour: 15.0,
            },
            weather: Weather {
                warmth: [
                    Layer { size: 1400.0, life: 5.0, east: 500.0, south: 150.0, weight: 1.0 },
                    Layer { size: 2500.0, life: 12.0, east: 0.0, south: 0.0, weight: 0.75 },
                    Layer { size: 4000.0, life: 75.0, east: 0.0, south: 0.0, weight: 0.45 },
                ],
                storms: [
                    Layer { size: 450.0, life: 1.5, east: 900.0, south: -150.0, weight: 1.0 },
                    Layer { size: 1800.0, life: 8.0, east: 400.0, south: 0.0, weight: 0.45 },
                ],
                summer_spread: 2.7,
                winter_spread: 0.2,
                wet_hours: 0.125,
                wet_hours_follow: 0.75,
                most_wet_hours: 0.4,
                cloud_margin: 1.0,
                storm_rate: 2.0,
            },
            water: Water {
                yearly: 920.0,
                per_degree: 35.0,
                least: 250.0,
                most: 1500.0,
                summer_share: 0.45,
                per_kilometre: 0.4,
                rises_to: 3000.0,
            },
            regions: Regions::default(),
            snow: Snow {
                mixed_band: 1.0,
                melt_winter: 2.0,
                melt_summer: 5.5,
                rain_melt: 0.05,
                fresh_density: 100.0,
                settled_density: 300.0,
                settle_cold: 0.2,
                settle_thaw: 0.4,
                most_water: 2000.0,
                covered: 0.025,
                year_starts: 235,
                lead_in_years: 2,
                lasting_below: 8.0,
            },
            frost: Frost {
                kept: 0.97,
                snow_shields_cold: 3.2,
                snow_shields_warmth: 20.0,
                hard: 56.0,
            },
            daylight: Daylight {
                tilt: 23.44,
                solstice: 355.0,
                horizon: 0.833,
                metres_per_degree: 111_195.0,
            },
            grid: Grid { spacing: 32_000.0, level: 100.0, top: 4500.0, kept: 4096 },
            outlook: Outlook {
                years: 15,
                longest_break: 7,
                usual_spacing: 1000.0,
                usual_level: 25.0,
                usual_kept: 1024,
            },
        }
    }
}

impl Default for Regions {
    fn default() -> Self {
        Regions {
            varied: true,
            home: 94.0,
            blended: 160.0,
            nearest: 350.0,
            farthest: 410.0,
            radius: 190.0,
            driest: 2.2,
            wettest: 0.7,
            drift_size: 380.0,
            drift: 0.25,
            bend: 70.0,
            bend_size: 260.0,
            season_width: 420.0,
            even_at: 0.45,
            season_size: 450.0,
            season_drift: 0.3,
            summer_rain: 0.75,
            winter_rain: 0.88,
            least: 70.0,
            most: 2600.0,
            rises_to: 2500.0,
            falls_per_kilometre: 0.25,
            falls_to: 0.4,
            parched_at: 5.0,
            parched_heat: 3.0,
            parched_swing: 0.3,
            parched_per_kilometre: 0.6,
        }
    }
}
