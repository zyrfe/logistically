//! What to call a climate, for a card or a map: a short name and one sentence, from
//! nothing but its [`Normals`].
use logistically_core::Normals;

/// The kinds of climate, by names in common use. The limits are set for this game, after
/// Köppen's where he has one.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Alpine,
    Desert,
    DrySteppe,
    ColdWinters,
    DrySummers,
    Wet,
    Temperate,
}

/// A month is too cold for trees if the warmest is no warmer than this, degrees: Köppen's
/// line for tundra.
const NO_TREES: f64 = 10.0;
/// Millimetres a year below which country is desert, and below which it is steppe. The
/// first is the usual round figure; the second is a judgement, near the edge of farming
/// without irrigation.
const DESERT: f64 = 250.0;
const STEPPE: f64 = 500.0;
/// Millimetres a year from which country is called wet: a judgement.
const WET: f64 = 1400.0;
/// Snow lies all winter where the coldest month is colder than this, degrees: from this
/// climate's own snow in the lowlands. Köppen's line for cold winters is -3.
const COLD: f64 = -5.0;
/// Köppen's dry summer: its driest month has less than 40 mm, and less than a third of
/// what the wettest month of winter has.
const DRY_MONTH: f64 = 40.0;
const DRY_SHARE: f64 = 1.0 / 3.0;
/// The share of the year's water in one half of it that is "most": a judgement.
const MOST: f64 = 0.6;

impl Kind {
    /// In the order a legend would have them, from dry to wet and then cold.
    pub const ALL: [Kind; 7] = [
        Kind::Desert,
        Kind::DrySteppe,
        Kind::DrySummers,
        Kind::Temperate,
        Kind::Wet,
        Kind::ColdWinters,
        Kind::Alpine,
    ];

    pub fn of(normals: &Normals) -> Kind {
        let year = Year::of(normals);
        let water = normals.yearly_precipitation();
        if year.warmest < NO_TREES {
            Kind::Alpine
        } else if water < DESERT {
            Kind::Desert
        } else if water < STEPPE {
            Kind::DrySteppe
        } else if year.coldest < COLD {
            Kind::ColdWinters
        } else if year.driest_of_summer < DRY_MONTH.min(DRY_SHARE * year.wettest_of_winter) {
            Kind::DrySummers
        } else if water >= WET {
            Kind::Wet
        } else {
            Kind::Temperate
        }
    }

    /// A few words, in lower case.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Alpine => "alpine",
            Kind::Desert => "desert",
            Kind::DrySteppe => "dry steppe",
            Kind::ColdWinters => "cold, snowy winters",
            Kind::DrySummers => "temperate, dry summers",
            Kind::Wet => "temperate, wet",
            Kind::Temperate => "temperate",
        }
    }
}

/// One sentence about a climate, as `About 310 mm a year, most of it in winter; summers
/// hot and dry, winters mild.`
pub fn describe(normals: &Normals) -> String {
    let year = Year::of(normals);
    let water = normals.yearly_precipitation();
    // To the nearest ten: nobody measured closer.
    let rounded = (water / 10.0).round() * 10.0;
    let when = if year.summer_water >= MOST * water {
        "most of it in summer"
    } else if year.summer_water <= (1.0 - MOST) * water {
        "most of it in winter"
    } else {
        "spread over the year"
    };
    let summers = match year.warmest {
        t if t >= 22.0 => "hot",
        t if t >= 17.0 => "warm",
        t if t >= NO_TREES => "cool",
        _ => "cold",
    };
    let and_dry = if year.driest_of_summer < DRY_MONTH { " and dry" } else { "" };
    let winters = match year.coldest {
        t if t >= 2.0 => "mild",
        t if t >= COLD => "cool",
        _ if year.wettest_of_winter < 25.0 => "cold and dry",
        _ => "cold and snowy",
    };
    format!("About {rounded:.0} mm a year, {when}; summers {summers}{and_dry}, winters {winters}.")
}

/// The halves of a year, whichever half of the world it is in.
struct Year {
    warmest: f64,
    coldest: f64,
    /// Water in the warmer six months, and the extremes of a month in each half.
    summer_water: f64,
    driest_of_summer: f64,
    wettest_of_winter: f64,
}

impl Year {
    fn of(normals: &Normals) -> Year {
        // April to September, or the other six months where those are the warmer.
        let northern = |month: usize| (3..9).contains(&month);
        let warmth = |half: bool| -> f64 {
            (0..12).filter(|m| northern(*m) == half).map(|m| normals.temperature[m]).sum()
        };
        let summer = warmth(true) >= warmth(false);
        let water = |half: bool| {
            (0..12).filter(move |m| (northern(*m) == summer) == half).map(|m| normals.precipitation[m])
        };
        Year {
            warmest: normals.temperature.iter().copied().fold(f64::MIN, f64::max),
            coldest: normals.temperature.iter().copied().fold(f64::MAX, f64::min),
            summer_water: water(true).sum(),
            driest_of_summer: water(true).fold(f64::MAX, f64::min),
            wettest_of_winter: water(false).fold(0.0, f64::max),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Months from a January, a July, and water in January and in July.
    fn normals(january: f64, july: f64, wet_january: f64, wet_july: f64) -> Normals {
        let between = |a: f64, b: f64| {
            std::array::from_fn(|month| {
                let winter = (std::f64::consts::TAU * month as f64 / 12.0).cos();
                (a + b) / 2.0 + (a - b) / 2.0 * winter
            })
        };
        Normals {
            temperature: between(january, july),
            precipitation: between(wet_january, wet_july),
        }
    }

    #[test]
    fn climates_have_the_names_people_give_them() {
        for (climate, kind) in [
            (normals(12.0, 33.0, 12.0, 4.0), Kind::Desert),
            (normals(-3.0, 23.0, 12.0, 55.0), Kind::DrySteppe),
            (normals(8.0, 24.0, 97.0, 1.0), Kind::DrySummers),
            (normals(-4.0, 23.0, 70.0, 100.0), Kind::Temperate),
            (normals(4.0, 17.0, 250.0, 40.0), Kind::Wet),
            (normals(-9.0, 22.0, 25.0, 110.0), Kind::ColdWinters),
            (normals(-9.0, 7.0, 90.0, 90.0), Kind::Alpine),
            (Normals::FAIR, Kind::Temperate),
        ] {
            assert_eq!(Kind::of(&climate), kind, "{}", describe(&climate));
        }
    }

    #[test]
    fn a_sentence_says_when_it_rains_and_what_the_seasons_are_like() {
        assert_eq!(
            describe(&normals(8.0, 24.0, 97.0, 1.0)),
            "About 590 mm a year, most of it in winter; summers hot and dry, winters mild."
        );
        assert_eq!(
            describe(&normals(-9.0, 21.0, 25.0, 110.0)),
            "About 810 mm a year, most of it in summer; summers warm, winters cold and snowy."
        );
    }

    #[test]
    fn the_southern_half_of_the_world_has_its_summer_in_january() {
        let south = normals(24.0, 8.0, 1.0, 97.0);
        assert_eq!(Kind::of(&south), Kind::DrySummers);
        assert!(describe(&south).contains("most of it in winter"));
    }
}
