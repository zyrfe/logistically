//! How high a river rises and how often.
//!
//! The hydrology gives twelve monthly means and no bad years. The extreme is got from them
//! so. A month's peak is its mean flow, times how wet that month is this year against its
//! usual (known from the weather), times a lognormal spread for what a month's total does
//! not tell. The size of a bank-full flood is then found, not given: it is the flow that is
//! passed twice in three years, since that is how often rivers fill the banks they have
//! made. Rarer floods follow from the same spread.
use super::season::{below, Place};
use super::Rules;
use crate::waters::ByMonth;

/// Points of the table of rates, and the logarithm of the greatest flood in it over a
/// bank-full one.
const TABLE: usize = 25;
const GREATEST: f64 = 3.5;

#[derive(Clone, Debug)]
pub(super) struct Floods {
    /// The logarithm of a bank-full peak over each month's own flow.
    over: ByMonth,
    spread: f32,
    /// Bank-full flow over the wettest month's.
    pub bank_full: f64,
    /// Times a year each month passes a flood of so many times bank-full.
    table: Vec<ByMonth>,
}

/// The year's shape of a river, coarse enough that neighbouring points of it agree: each
/// month's flow as a share of the greatest, in fortieths. A dry month keeps one, for a
/// flood can come down a dry bed.
pub(super) fn shape(flow: &ByMonth) -> [u8; 12] {
    let most = flow.most().max(1e-9);
    flow.0.map(|f| ((f / most * 40.0).round() as u8).max(1))
}

/// The same in tenths, so that a whole country has few of them.
pub(super) fn rough_shape(flow: &ByMonth) -> [u8; 12] {
    shape(flow).map(|s| (s.div_ceil(4) * 4).min(40))
}

impl Floods {
    pub fn of(shape: [u8; 12], place: &Place, rules: &Rules) -> Floods {
        let spread = rules.flood_spread[0] + (rules.flood_spread[1] - rules.flood_spread[0]) * place.dryness();
        // Times a year each month passes a peak, given as a logarithm over the greatest
        // month's flow.
        let passed = |level: f64| {
            let mut months = [0.0f64; 12];
            for year in &place.wetness {
                for m in 0..12 {
                    let over = level - (shape[m] as f64 / 40.0).ln();
                    let (wet, variance) = year[m];
                    months[m] += below((wet as f64 - over) / (spread * spread + variance as f64).sqrt());
                }
            }
            ByMonth(months.map(|m| (m / place.wetness.len() as f64) as f32))
        };
        let (mut low, mut high) = (-5.0, 5.0);
        for _ in 0..24 {
            let middle = (low + high) / 2.0;
            if passed(middle).mean() as f64 * 12.0 > rules.bank_full { low = middle } else { high = middle }
        }
        let full = (low + high) / 2.0;
        Floods {
            over: ByMonth(shape.map(|s| (full - (s as f64 / 40.0).ln()) as f32)),
            spread: spread as f32,
            bank_full: full.exp(),
            table: (0..TABLE).map(|i| passed(full + GREATEST * i as f64 / (TABLE - 1) as f64)).collect(),
        }
    }

    /// Times a year a flood of `times` bank-full is passed in each month.
    pub fn rate(&self, times: f64) -> ByMonth {
        let place = times.max(1.0).ln() / GREATEST * (TABLE - 1) as f64;
        if place >= (TABLE - 1) as f64 {
            return ByMonth::ZERO;
        }
        let (i, t) = (place as usize, place.fract() as f32);
        ByMonth(std::array::from_fn(|m| self.table[i].0[m] * (1.0 - t) + self.table[i + 1].0[m] * t))
    }

    /// The same as a chance each month can be asked for in its own weather.
    pub fn watch(&self, times: f64) -> (ByMonth, f32) {
        let more = times.max(1.0).ln() as f32;
        (ByMonth(self.over.0.map(|o| o + more)), self.spread)
    }

    /// Metres of water in the channel when it is full, from the wettest month's mean flow.
    pub fn full_depth(&self, wettest: f64, rules: &Rules) -> f64 {
        rules.depth * (wettest * self.bank_full * rules.peak).powf(rules.stage)
    }

    /// The flood, as a multiple of bank-full, that stands so high above the banks. Below
    /// them it is still 1: water that fills the banks drowns what lies lower.
    pub fn reaching(&self, above: f64, full_depth: f64, rules: &Rules) -> f64 {
        (1.0 + above.max(0.0) / full_depth.max(0.1)).powf(1.0 / rules.stage)
    }
}
