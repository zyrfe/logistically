//! Land value, explained.
//!
//! A plot's land is worth its area times a price per square metre made of two parts:
//! what the bare land is worth as farmland, and a town part that depends on the town's
//! size and demand. Location factors (walking distance to the station, main-street
//! frontage, a siding, nuisance, slope) each add or take away a share of the town
//! part. Because the model is additive, every factor's contribution is a plain amount
//! of money, and the amounts sum exactly to the land value: the game can show the
//! player a receipt.
//!
//! ```text
//! land = area * (raw + base * (1 + station + main_street + siding + nuisance + slope))
//! ```
//!
//! What stands on the plot is valued separately as improvements.
use crate::geom::{P2, SiteFrame};
use crate::plot::{Frontage, Plot, Zone};
use crate::tuning as t;
use serde::{Deserialize, Serialize};
use logistically_core::Money;

/// Something that makes land nearby less pleasant: a locomotive yard, a smelter's
/// smoke, a stockyard. Its effect falls off linearly to nothing at `radius`.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Nuisance {
    pub at: P2,
    pub radius: f64,
    /// Share of town land value lost right at the source, 0 to 1.
    pub strength: f64,
}

/// A reason a plot is worth what it is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum ValueFactor {
    /// The land as farmland. Measure: area in square metres.
    RawLand,
    /// The town's size and the demand for its lots. Measure: town price per square
    /// metre in dollars.
    TownSizeAndDemand,
    /// Walking distance to the station. Measure: metres along the streets.
    StationWalk,
    /// Frontage on the main street. Measure: frontage in metres.
    MainStreet,
    /// A rail siding for an industrial plot. Measure: 1.
    Siding,
    /// Nearness to the track, yards and smoke. Measure: share of town value lost.
    Nuisance,
    /// Slope of the plot. Measure: rise over run.
    Slope,
    /// Land is never worth less than farmland: this restores any shortfall below it.
    /// Measure: 0.
    Floor,
}

/// One line of a valuation.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct ValueLine {
    pub factor: ValueFactor,
    pub amount: Money,
    /// What was measured for this factor; see each [`ValueFactor`] for its unit.
    pub measure: f64,
}

/// A plot's value with its breakdown. `land` is the sum of the lines exactly.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Valuation {
    pub land: Money,
    pub improvements: Money,
    pub total: Money,
    pub lines: Vec<ValueLine>,
}

impl Valuation {
    pub fn line(&self, factor: ValueFactor) -> Option<&ValueLine> {
        self.lines.iter().find(|l| l.factor == factor)
    }
}

/// The town-wide part of land value: what a square metre of town land is worth this
/// month before location.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Market {
    pub base_per_m2: f64,
}

impl Market {
    /// From population, the share of residential lots built on, and people wanting to
    /// come relative to the population.
    pub fn new(population: f64, occupancy: f64, pressure: f64) -> Self {
        let size = (population.max(0.0) / t::REFERENCE_POPULATION)
            .sqrt()
            .clamp(t::SIZE_FACTOR_MIN, t::SIZE_FACTOR_MAX);
        let demand = (0.5 + occupancy.clamp(0.0, 1.0) + pressure.clamp(0.0, 1.0))
            .clamp(t::DEMAND_FACTOR_MIN, t::DEMAND_FACTOR_MAX);
        Market {
            base_per_m2: t::TOWN_BASE_PER_M2 * size * demand,
        }
    }
}

/// The location premiums of a plot, each a share of the town part of its value.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Premiums {
    pub station: f64,
    pub main_street: f64,
    pub siding: f64,
    pub nuisance: f64,
    pub slope: f64,
}

impl Premiums {
    pub fn sum(&self) -> f64 {
        self.station + self.main_street + self.siding + self.nuisance + self.slope
    }
}

/// Works out a plot's location premiums. `track` is the frame of the line through the
/// town, if there is one, for track nuisance.
pub fn premiums(plot: &Plot, track: Option<&SiteFrame>, nuisances: &[Nuisance]) -> Premiums {
    let station = t::STATION_PREMIUM_MAX * (-plot.walk_to_station / t::STATION_PREMIUM_DECAY_M).exp();
    let main_street = match (plot.frontage, plot.zone) {
        (Frontage::MainStreet, Zone::Commercial) => t::MAIN_STREET_PREMIUM,
        // A house on the main street, further out, still gains something.
        (Frontage::MainStreet, _) => t::MAIN_STREET_PREMIUM * 0.5,
        _ => 0.0,
    };
    let siding = if plot.siding_access && plot.zone == Zone::Industrial {
        t::SIDING_PREMIUM
    } else {
        0.0
    };
    let centre = plot.footprint.centre;
    let mut nuisance = 0.0;
    if let Some(frame) = track {
        let off = frame.to_local(centre).1.abs();
        nuisance -= t::TRACK_NUISANCE * (1.0 - off / t::TRACK_NUISANCE_RADIUS).max(0.0);
    }
    for n in nuisances {
        if n.radius > 0.0 {
            let d = centre.distance(n.at);
            nuisance -= n.strength.clamp(0.0, 1.0) * (1.0 - d / n.radius).max(0.0);
        }
    }
    if plot.zone == Zone::Industrial || plot.zone == Zone::Railway {
        nuisance *= t::INDUSTRIAL_NUISANCE_SHARE;
    }
    let nuisance = nuisance.max(t::NUISANCE_FLOOR);
    let slope = -t::SLOPE_DISCOUNT_AT_MAX * (plot.slope / t::MAX_LOT_SLOPE).clamp(0.0, 1.0);
    Premiums {
        station,
        main_street,
        siding,
        nuisance,
        slope,
    }
}

fn improvements(plot: &Plot) -> f64 {
    plot.building.map_or(0.0, |b| b.kind.value())
}

/// The quick assessment used every month: the same sum as [`valuation`], from the
/// cached premium total.
pub fn assess(plot: &Plot, market: Market) -> Money {
    let area = plot.footprint.area();
    let town = (market.base_per_m2 * (1.0 + plot.location_premium)).max(0.0);
    Money::dollars(area * (t::RAW_LAND_PER_M2 + town) + improvements(plot))
}

/// A plot's value with every factor shown.
pub fn valuation(plot: &Plot, market: Market, track: Option<&SiteFrame>, nuisances: &[Nuisance]) -> Valuation {
    let p = premiums(plot, track, nuisances);
    let area = plot.footprint.area();
    let town_total = area * market.base_per_m2;
    let line = |factor, dollars: f64, measure| ValueLine {
        factor,
        amount: Money::dollars(dollars),
        measure,
    };
    let mut lines = vec![
        line(ValueFactor::RawLand, area * t::RAW_LAND_PER_M2, area),
        line(ValueFactor::TownSizeAndDemand, town_total, market.base_per_m2),
        line(ValueFactor::StationWalk, town_total * p.station, plot.walk_to_station),
        line(ValueFactor::MainStreet, town_total * p.main_street, plot.footprint.frontage),
        line(ValueFactor::Siding, town_total * p.siding, 1.0),
        line(ValueFactor::Nuisance, town_total * p.nuisance, -p.nuisance),
        line(ValueFactor::Slope, town_total * p.slope, plot.slope),
    ];
    // Drop factors that do not apply, so the receipt only lists real reasons.
    lines.retain(|l| {
        l.amount != Money::ZERO || matches!(l.factor, ValueFactor::RawLand | ValueFactor::TownSizeAndDemand)
    });
    let town_part: Money = lines
        .iter()
        .filter(|l| l.factor != ValueFactor::RawLand)
        .map(|l| l.amount)
        .sum();
    if town_part < Money::ZERO {
        lines.push(ValueLine {
            factor: ValueFactor::Floor,
            amount: -town_part,
            measure: 0.0,
        });
    }
    let land: Money = lines.iter().map(|l| l.amount).sum();
    let improvements = Money::dollars(improvements(plot));
    Valuation {
        land,
        improvements,
        total: land + improvements,
        lines,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Footprint;
    use crate::plot::PlotId;
    use logistically_core::{PartyId, TownId};

    fn plot(walk: f64, frontage: Frontage, zone: Zone) -> Plot {
        Plot {
            id: PlotId(0),
            town: TownId(0),
            footprint: Footprint {
                centre: P2::new(0.0, 200.0),
                facing: P2::new(0.0, -1.0),
                frontage: 7.5,
                depth: 42.0,
            },
            frontage,
            zone,
            owner: PartyId(1),
            building: None,
            slope: 0.0,
            walk_to_station: walk,
            siding_access: false,
            assessed: Money::ZERO,
            location_premium: 0.0,
        }
    }

    #[test]
    fn the_breakdown_sums_to_the_land_value() {
        let mut p = plot(120.0, Frontage::MainStreet, Zone::Commercial);
        p.slope = 0.05;
        let nuisances = [Nuisance {
            at: P2::new(0.0, 150.0),
            radius: 300.0,
            strength: 0.6,
        }];
        let v = valuation(&p, Market::new(800.0, 0.5, 0.2), None, &nuisances);
        let sum: Money = v.lines.iter().map(|l| l.amount).sum();
        assert_eq!(sum, v.land);
        assert!(v.line(ValueFactor::Nuisance).unwrap().amount < Money::ZERO);
        assert!(v.line(ValueFactor::Slope).unwrap().amount < Money::ZERO);
    }

    #[test]
    fn heavy_nuisance_never_takes_land_below_farm_value() {
        let p = plot(2000.0, Frontage::SideStreet, Zone::Residential);
        let mut q = p.clone();
        q.slope = t::MAX_LOT_SLOPE;
        let nuisances = [Nuisance {
            at: P2::new(0.0, 200.0),
            radius: 500.0,
            strength: 1.0,
        }];
        let v = valuation(&q, Market::new(100.0, 0.0, 0.0), None, &nuisances);
        assert!(v.land >= v.line(ValueFactor::RawLand).unwrap().amount);
        assert!(v.line(ValueFactor::Floor).is_some());
    }

    #[test]
    fn the_quick_assessment_agrees_with_the_full_valuation() {
        let mut p = plot(300.0, Frontage::SideStreet, Zone::Residential);
        p.location_premium = premiums(&p, None, &[]).sum();
        let market = Market::new(600.0, 0.3, 0.0);
        let full = valuation(&p, market, None, &[]);
        let quick = assess(&p, market);
        assert!((full.total.0 - quick.0).abs() <= 3, "{} vs {}", full.total.0, quick.0);
    }

    #[test]
    fn bigger_busier_towns_have_dearer_land() {
        assert!(Market::new(2000.0, 0.8, 0.5).base_per_m2 > Market::new(200.0, 0.1, 0.0).base_per_m2);
    }
}
