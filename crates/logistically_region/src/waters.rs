//! The questions the rest of the country asks of its water, and the answers. The
//! hydrology answers them from the ground and the climate; towns and roads only ask.
use glam::DVec2;
use serde::{Deserialize, Serialize};

/// A figure for each month of the year, January first.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct ByMonth(pub [f32; 12]);

impl ByMonth {
    pub const ZERO: ByMonth = ByMonth([0.0; 12]);

    /// The same figure every month.
    pub const fn steady(value: f32) -> ByMonth {
        ByMonth([value; 12])
    }

    pub fn mean(&self) -> f32 {
        self.0.iter().sum::<f32>() / 12.0
    }

    pub fn least(&self) -> f32 {
        self.0.iter().copied().fold(f32::INFINITY, f32::min)
    }

    pub fn most(&self) -> f32 {
        self.0.iter().copied().fold(f32::NEG_INFINITY, f32::max)
    }

    /// Months in which the figure is at or below a level: with the level at nothing, the
    /// months a seasonal river is dry.
    pub fn months_at_most(&self, level: f32) -> usize {
        self.0.iter().filter(|v| **v <= level).count()
    }

    /// The figure for a month, 1 for January to 12 for December.
    pub fn month(&self, month: u32) -> f32 {
        self.0[(month.clamp(1, 12) - 1) as usize]
    }
}

/// What kind of water it is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum WaterKind {
    /// Running water, from a brook to a great river. It may run dry for part of the year.
    River,
    /// Standing fresh water.
    Lake,
    /// Salt water: no use for drinking or for boilers, and no road crosses it.
    Sea,
    /// Salt water inland, with no way to the sea: no use to drink, no harbour, and no road
    /// crosses it.
    SaltLake,
}

/// Somewhere water can be drawn from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Source {
    pub kind: WaterKind,
    /// The nearest point of it.
    pub at: DVec2,
    /// Metres from where the question was asked to that point.
    pub distance: f64,
    /// Cubic metres a second that pass that point (a river) or leave by the outlet (a
    /// lake) in each month. Nothing for the sea or a salt lake.
    pub flow: ByMonth,
}

impl Source {
    /// Whether it can be drunk and put in a boiler.
    pub fn fresh(&self) -> bool {
        !matches!(self.kind, WaterKind::Sea | WaterKind::SaltLake)
    }
}

/// Water that lies across a straight line from one place to another.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Crossing {
    pub kind: WaterKind,
    /// Where the line meets the middle of it.
    pub at: DVec2,
    /// Metres along the line from its start to that point.
    pub along: f64,
    /// Metres of water to be crossed on the line, month by month.
    pub width: ByMonth,
    /// Metres deep at the deepest on the line, month by month. Nothing where a river is
    /// dry.
    pub depth: ByMonth,
    /// Cubic metres a second passing, month by month.
    pub flow: ByMonth,
}

/// The country's water, as much as towns and roads need to know of it. Plan coordinates
/// are metres, `x` east and `y` of the vector south.
pub trait Waters {
    /// Water within `reach` metres of a place, nearest first: at most one answer for each
    /// river, lake or sea.
    fn sources(&self, at: DVec2, reach: f64) -> Vec<Source>;

    /// What lies across the straight line from one place to another, in the order it is
    /// met.
    fn crossings(&self, from: DVec2, to: DVec2) -> Vec<Crossing>;

    /// Whether a place is under open water (a lake, the sea, or the bed of a river wide
    /// enough to matter at this grain) in its wettest month.
    fn is_water(&self, at: DVec2) -> bool;

    /// Metres deep in each month at the shallowest place near a crossing: the riffle where
    /// a ford would be. The crossing's own depth, unless whoever answers knows better.
    fn ford_depth(&self, crossing: &Crossing) -> ByMonth {
        crossing.depth
    }

    /// The months, January first, in which fresh water at a place is frozen hard enough
    /// for a loaded wagon to cross. Never, unless whoever answers knows.
    fn ice(&self, _at: DVec2) -> [bool; 12] {
        [false; 12]
    }

    /// Cubic metres a second that the wells of one place can give in each month, from the
    /// rain that sinks into the ground there. Nothing, unless whoever answers knows.
    fn ground_water(&self, _at: DVec2) -> ByMonth {
        ByMonth::ZERO
    }
}

/// A country with no water at all: for tests, and for asking the other questions before
/// the hydrology is there to answer.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Dry;

impl Waters for Dry {
    fn sources(&self, _at: DVec2, _reach: f64) -> Vec<Source> {
        Vec::new()
    }

    fn crossings(&self, _from: DVec2, _to: DVec2) -> Vec<Crossing> {
        Vec::new()
    }

    fn is_water(&self, _at: DVec2) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seasonal_river_is_dry_for_some_months() {
        let mut flow = ByMonth::steady(4.0);
        flow.0[6] = 0.0;
        flow.0[7] = 0.0;
        assert_eq!(flow.months_at_most(0.0), 2);
        assert_eq!(flow.least(), 0.0);
        assert_eq!(flow.month(1), 4.0);
        assert_eq!(flow.month(8), 0.0);
    }
}
