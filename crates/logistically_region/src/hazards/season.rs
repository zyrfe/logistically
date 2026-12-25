//! A month's weather and what it sets off, and the spread of months a place can expect.
use super::{Kind, Rules};
use crate::waters::ByMonth;
use logistically_core::{Calendar, GameTime, Normals, Rng, Sky, Span};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// Somewhere to ask the weather of.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Spot {
    pub x: f64,
    pub z: f64,
    /// Metres above the sea.
    pub elevation: f64,
}

/// The weather of one month, or of one day, at a spot.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct MonthWeather {
    /// Millimetres of water, as rain or snow.
    pub precipitation: f64,
    /// Mean, degrees Celsius.
    pub temperature: f64,
}

impl MonthWeather {
    /// The month made up of these days.
    pub fn of(days: &[MonthWeather]) -> MonthWeather {
        MonthWeather {
            precipitation: days.iter().map(|d| d.precipitation).sum(),
            temperature: days.iter().map(|d| d.temperature).sum::<f64>() / days.len().max(1) as f64,
        }
    }
}

/// The days of the month a time lies in, read from the sky every six hours: about 120
/// questions. The sky answers for days to come as well as for days past.
pub fn days_of(sky: &dyn Sky, calendar: &Calendar, month: GameTime, spot: Spot) -> Vec<MonthWeather> {
    let (from, to) = (calendar.month_start(month), calendar.next_month_start(month));
    let days = (to.0 - from.0) / Span::DAY.0;
    (0..days)
        .map(|day| {
            let mut sum = MonthWeather::default();
            for quarter in 0..4 {
                let time = GameTime(from.0 + day * Span::DAY.0 + (quarter * 6 + 3) * Span::HOUR.0);
                let c = sky.conditions(time, spot.x, spot.z, spot.elevation);
                sum.precipitation += c.precipitation * 6.0;
                sum.temperature += c.temperature / 4.0;
            }
            sum
        })
        .collect()
}

/// What a month did on the ground.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Seen {
    temperature: f64,
    /// Metres of new snow.
    fresh: f64,
    /// Metres of settled snow lying in the middle of the month.
    lying: f64,
    /// Millimetres of rain and of snow melted, and of water in the ground with what the
    /// last month left.
    melt: f64,
    water: f64,
    pub soaked: f64,
}

/// Snow on the ground and water in it, carried from month to month.
#[derive(Clone, Copy, Debug, Default)]
struct Store {
    snow: f64,
    water: f64,
}

/// Kilograms in a cubic metre of new and of settled snow. Recalled.
const NEW_SNOW: f64 = 100.0;
const SETTLED: f64 = 330.0;

fn ramp(v: f64, from: f64, to: f64) -> f64 {
    ((v - from) / (to - from)).clamp(0.0, 1.0)
}

impl Store {
    fn pass(&mut self, w: MonthWeather, rules: &Rules) -> Seen {
        let snow = w.precipitation * (1.0 - ramp(w.temperature, rules.snow[0], rules.snow[1]));
        let melt = (rules.melt * (w.temperature + 2.0).max(0.0)).min(self.snow + snow);
        let lying = (self.snow + 0.5 * (snow - melt)).max(0.0);
        let water = w.precipitation - snow + melt;
        let soaked = water + rules.carried_over * self.water;
        self.snow += snow - melt;
        self.water = water;
        Seen { temperature: w.temperature, fresh: snow / NEW_SNOW, lying: lying / SETTLED, melt, water, soaked }
    }
}

/// How strongly a month sets a hazard off. Rates are proportional to it, but only its
/// ratio to its own average matters to an event. `usual` is the place's mean monthly water.
fn trigger(kind: Kind, seen: &Seen, usual: f64, rules: &Rules) -> f64 {
    let frost = (-(seen.temperature / 4.0).powi(2)).exp();
    match kind {
        Kind::Avalanche => {
            let cover = ramp(seen.lying, rules.snow_cover[0], rules.snow_cover[1]);
            // The first thaws bring wet snow down; what still lies in a warm month has
            // settled and drained.
            let thaw = rules.thaw_load * (seen.melt / 150.0).min(1.5) * (1.0 - ramp(seen.temperature, 1.0, 5.0));
            cover * (seen.fresh / rules.snow_load + thaw)
        }
        Kind::Slide | Kind::CuttingSlip => (seen.soaked / rules.wet_month).powf(rules.wet_power).min(rules.wet_most),
        Kind::Rockfall | Kind::CuttingRockfall => {
            0.05 + frost * (0.3 + 0.7 * (seen.water / 50.0).min(1.0)) + 0.2 * (seen.water / rules.wet_month).min(3.0)
        }
        Kind::Washout => (seen.water / usual.max(1.0)).powi(2).min(40.0),
        Kind::Drift => seen.fresh / rules.drift_snow * ramp(seen.temperature, 1.0, -4.0),
        Kind::SoftGround => (seen.water / 80.0).min(3.0),
        Kind::Flood | Kind::Scour => 1.0,
    }
}

/// How the weather sets a hazard off, as [`super::befalls`] needs it.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Watch {
    /// Where to ask the weather: the start zone, the river's hills, or the line.
    pub spot: Spot,
    /// The month, 0 for January, at whose start last winter's snow is taken to be gone.
    pub(super) bare_from: u8,
    pub(super) usual: f32,
    /// The average trigger in each month; for a river, the average water in the ground.
    pub(super) expected: ByMonth,
    /// For a river: the flow it takes over each month's own, as a logarithm, and the
    /// spread of the month's peak.
    pub(super) river: Option<(ByMonth, f32)>,
}

impl Watch {
    /// How much likelier than on the average the hazard is to strike in a month (0 for
    /// January) of the weather given; `ago` answers for so many months before it, 0 being
    /// the month itself. For a river, the chance itself.
    pub(super) fn strength(&self, kind: Kind, month: usize, ago: &dyn Fn(u32) -> MonthWeather, rules: &Rules) -> f64 {
        let mut store = Store::default();
        let mut seen = Seen::default();
        for back in (0..12u32).rev() {
            if (month + 12 - back as usize) % 12 == self.bare_from as usize {
                store.snow = 0.0;
            }
            seen = store.pass(ago(back), rules);
        }
        let expected = self.expected.0[month] as f64;
        match self.river {
            Some((over, spread)) => {
                let wet = river_wetness(seen.soaked, expected);
                below((wet.ln() - over.0[month] as f64) / spread as f64)
            }
            None if expected > 0.0 => trigger(kind, &seen, self.usual as f64, rules) / expected,
            None => 0.0,
        }
    }
}

/// A month's flow over that month's mean flow, from the water that fell and melted. Part
/// of a river comes from the ground whatever the month.
pub(super) fn river_wetness(soaked: f64, expected: f64) -> f64 {
    (soaked + 20.0) / (expected + 20.0)
}

/// Years of made-up weather a place is judged by.
const YEARS: usize = 384;
/// Kinds of year, from dry to wet, that a river is judged by.
const WET: usize = 12;

/// What a place's weather can be expected to do in each month.
#[derive(Clone, Debug)]
pub(super) struct Place {
    pub spot: Spot,
    pub bare_from: u8,
    pub usual: f64,
    pub yearly: f64,
    pub mean_temperature: f64,
    pub warmest: f64,
    /// Average triggers by kind and month.
    triggers: [[f32; 12]; Kind::ALL.len()],
    /// Average water in the ground in each month.
    pub soaked: ByMonth,
    /// The logarithm of the month's flow over its average, from dry years to wet, each
    /// standing for as many years; and how much those years differ, as a variance.
    pub wetness: [[(f32, f32); 12]; WET],
}

/// Made-up weather drawn from normals: rain spread as a lognormal and warmth as a normal,
/// every month for itself, both with the normals as their means.
fn spread(normals: &Normals, rules: &Rules) -> [(f64, f64, f64, f64); 12] {
    let yearly = normals.yearly_precipitation().max(10.0);
    let share = rules.rain_spread[0] + rules.rain_spread[1] / yearly.sqrt();
    let sigma = (1.0 + share * share).ln().sqrt();
    let warmest = normals.temperature.iter().copied().fold(f64::MIN, f64::max);
    std::array::from_fn(|m| {
        let t = normals.temperature[m];
        (normals.precipitation[m], sigma, t, rules.warmth_spread[0] + rules.warmth_spread[1] * (warmest - t))
    })
}

impl Place {
    pub fn of(spot: Spot, normals: &Normals, rules: &Rules) -> Place {
        let warmest = (0..12).max_by(|a, b| normals.temperature[*a].total_cmp(&normals.temperature[*b])).unwrap_or(6);
        let bare_from = ((warmest + 1) % 12) as u8;
        let months = spread(normals, rules);
        // Each month sees every part of its spread once, in an order of its own, so that
        // few years give good averages.
        let mut rng = Rng::new(0x5EA5_0000);
        static PARTS: OnceLock<Vec<f64>> = OnceLock::new();
        let z = PARTS.get_or_init(|| (0..YEARS).map(|i| at_share((i as f64 + 0.5) / YEARS as f64)).collect());
        let mut order = |_| {
            let mut order = z.clone();
            for i in (1..YEARS).rev() {
                order.swap(i, rng.below(i + 1));
            }
            order
        };
        let wet: [Vec<f64>; 12] = std::array::from_fn(&mut order);
        let warm: [Vec<f64>; 12] = std::array::from_fn(&mut order);

        let mut store = Store::default();
        let mut seen = vec![[Seen::default(); 12]; YEARS];
        // The first year is reckoned twice, to begin with a winter behind it.
        for year in std::iter::once(0).chain(0..YEARS) {
            for m in 0..12 {
                let (rain, sigma, t, dt) = months[m];
                if m == bare_from as usize {
                    store.snow = 0.0;
                }
                let weather = MonthWeather {
                    precipitation: rain * (sigma * wet[m][year] - sigma * sigma / 2.0).exp(),
                    temperature: t + dt * warm[m][year],
                };
                seen[year][m] = store.pass(weather, rules);
            }
        }

        let mean = |f: &dyn Fn(&Seen) -> f64| -> [f32; 12] {
            std::array::from_fn(|m| (seen.iter().map(|y| f(&y[m])).sum::<f64>() / YEARS as f64) as f32)
        };
        let usual = mean(&|s| s.water).iter().sum::<f32>() as f64 / 12.0;
        let soaked = mean(&|s| s.soaked);
        let mut wetness = [[(0.0f32, 0.0f32); 12]; WET];
        for m in 0..12 {
            let mut years: Vec<f64> = seen.iter().map(|y| river_wetness(y[m].soaked, soaked[m] as f64).ln()).collect();
            years.sort_by(f64::total_cmp);
            for (kind, years) in wetness.iter_mut().zip(years.chunks(YEARS / WET)) {
                let mean = years.iter().sum::<f64>() / years.len() as f64;
                let variance = years.iter().map(|y| (y - mean).powi(2)).sum::<f64>() / years.len() as f64;
                kind[m] = (mean as f32, variance as f32);
            }
        }
        Place {
            spot,
            bare_from,
            usual,
            yearly: normals.yearly_precipitation(),
            mean_temperature: normals.mean_temperature(),
            warmest: normals.temperature[warmest],
            triggers: Kind::ALL.map(|kind| mean(&|s| trigger(kind, s, usual, rules))),
            wetness,
            soaked: ByMonth(soaked),
        }
    }

    /// The average trigger of a kind in each month.
    pub fn trigger(&self, kind: Kind) -> ByMonth {
        ByMonth(self.triggers[kind as usize])
    }

    /// Summed over a year.
    pub fn yearly_trigger(&self, kind: Kind) -> f64 {
        self.triggers[kind as usize].iter().map(|t| *t as f64).sum()
    }

    pub fn watch(&self, kind: Kind) -> Watch {
        Watch {
            spot: self.spot,
            bare_from: self.bare_from,
            usual: self.usual as f32,
            expected: self.trigger(kind),
            river: None,
        }
    }

    /// Nothing in a wet climate to 1 in a desert.
    pub fn dryness(&self) -> f64 {
        1.0 - ramp(self.yearly, 150.0, 700.0)
    }
}

/// A month of made-up weather with the spread the assessment assumes: for tests, and for
/// running the hazards without a climate.
impl MonthWeather {
    pub fn draw(normals: &Normals, month: u32, rules: &Rules, rng: &mut Rng) -> MonthWeather {
        let (rain, sigma, t, dt) = spread(normals, rules)[(month.clamp(1, 12) - 1) as usize];
        let mut z = || at_share(rng.unit().clamp(1e-9, 1.0 - 1e-9));
        MonthWeather { precipitation: rain * (sigma * z() - sigma * sigma / 2.0).exp(), temperature: t + dt * z() }
    }
}

/// The share of a normal spread that lies below so many deviations (Abramowitz and Stegun
/// 26.2.17).
pub(super) fn below(z: f64) -> f64 {
    let t = 1.0 / (1.0 + 0.231_641_9 * z.abs());
    let tail = (-z * z / 2.0).exp() / std::f64::consts::TAU.sqrt()
        * t
        * (0.319_381_530 + t * (-0.356_563_782 + t * (1.781_477_937 + t * (-1.821_255_978 + t * 1.330_274_429))));
    if z >= 0.0 { 1.0 - tail } else { tail }
}

/// How many deviations a share of a normal spread lies below.
fn at_share(share: f64) -> f64 {
    let (mut low, mut high) = (-7.0, 7.0);
    for _ in 0..50 {
        let middle = (low + high) / 2.0;
        if below(middle) < share { low = middle } else { high = middle }
    }
    (low + high) / 2.0
}
