//! The questions the rest of the country asks about who holds the land and how it was laid
//! out, and the answers. The provinces and their surveys answer them; roads only ask.
//!
//! In wild country nobody has drawn a line and a road goes where it will. Once land is
//! surveyed and taken up, a public way keeps to the lines the survey left for it and goes
//! round what is held, whether or not anything stands in its path.
use glam::DVec2;
use serde::{Deserialize, Serialize};

/// One of the governments above the towns: a province, a state or a territory.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub struct ProvinceId(pub u32);

/// How a stretch of country has been laid out for holding.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Survey {
    /// Nobody has surveyed it.
    Open,
    /// Long lots: narrow strips running back from a front, which is a river bank or a
    /// road, in rows one behind another (the rangs of Quebec).
    LongLots(Lines),
    /// Square sections on a ruled grid (the townships and ranges of the Midwest).
    Sections(Lines),
    /// Holdings of any shape, bounded by streams, ridges and marked trees (metes and
    /// bounds). There are no ruled lines; ways run along the bounds of holdings.
    Irregular,
}

/// The ruled lines of a survey near a place, along which public ways are left: two
/// families of parallel lines at right angles.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Lines {
    /// A point where a line of each family crosses.
    pub origin: DVec2,
    /// The direction of the first family, radians, as `DVec2::to_angle` gives it. For
    /// long lots this is along the front; for sections it is the survey's base line.
    pub bearing: f64,
    /// Metres between one line of the first family and the next: the depth of a row of
    /// long lots, or the side of a section.
    pub between: f64,
    /// Metres between one line of the second family (those at right angles to `bearing`)
    /// and the next: for long lots the gap between the cross roads that join the rows,
    /// for sections the side again.
    pub between_cross: f64,
}

impl Survey {
    /// The ruled lines ways must keep to, if this survey has any.
    pub fn lines(&self) -> Option<Lines> {
        match self {
            Survey::LongLots(lines) | Survey::Sections(lines) => Some(*lines),
            Survey::Open | Survey::Irregular => None,
        }
    }
}

/// Who holds the land and how it is laid out, as much as a road needs to know. Plan
/// coordinates are metres, `x` east and `y` of the vector south.
pub trait Tenure {
    /// How the land at a place is laid out. A survey's lines may differ from place to
    /// place (each river has its own long lots; each district its own grid).
    fn survey(&self, at: DVec2) -> Survey;

    /// The share of the land round a place that has been taken up, 0 to 1. Where little
    /// is taken a traveller still cuts across; where most is, a way keeps to the survey's
    /// lines, or goes round the holdings where there are no lines.
    fn taken(&self, at: DVec2) -> f32;

    /// Whether the straight step from one place to another crosses a holding that admits
    /// no public way at all (a reserve, a closed estate), which a road must go round.
    fn bars(&self, _from: DVec2, _to: DVec2) -> bool {
        false
    }

    /// The province a place lies in, if any government claims it.
    fn province(&self, _at: DVec2) -> Option<ProvinceId> {
        None
    }
}

/// Country nobody has surveyed or taken: for tests, and for asking the other questions
/// before the provinces are there to answer.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Unsurveyed;

impl Tenure for Unsurveyed {
    fn survey(&self, _at: DVec2) -> Survey {
        Survey::Open
    }

    fn taken(&self, _at: DVec2) -> f32 {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ruled_surveys_have_lines() {
        let lines = Lines { origin: DVec2::ZERO, bearing: 0.3, between: 1750.0, between_cross: 5000.0 };
        assert_eq!(Survey::LongLots(lines).lines(), Some(lines));
        assert_eq!(Survey::Sections(lines).lines(), Some(lines));
        assert_eq!(Survey::Open.lines(), None);
        assert_eq!(Survey::Irregular.lines(), None);
        assert_eq!(Unsurveyed.survey(DVec2::ZERO), Survey::Open);
        assert_eq!(Unsurveyed.taken(DVec2::ZERO), 0.0);
    }
}
