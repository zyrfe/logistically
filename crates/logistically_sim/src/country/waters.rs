//! The surveyed rivers and lakes handed to the land crate, which knows nothing of the
//! survey, to be cut into its ground; and the country's water as it lies there, for the
//! questions asked on the spot.
//!
//! The survey sees the ground every kilometre or two, and a river cut into the fine ground
//! runs in a valley that the survey could not see: up to a couple of kilometres from the
//! surveyed line. The country is founded on the survey, and so are its towns, borders,
//! holdings and roads. What is built is built on the cut ground.
use super::{Country, Groundwork};
use crate::{Outcome, Refusal, Simulation};
use glam::DVec2;
use logistically_core::Ground;
use logistically_land::watercourses::{LakeWater, RiverMouth, RiverPoint, SurveyedLake, SurveyedPoint, SurveyedRiver};
use logistically_land::{Terrain, Watercourses};
use logistically_region::hydrology::{Body, CoursePoint, Hydrology, LakeKind, Mouth, Rise};
use logistically_region::{ByMonth, Crossing, Source, WaterKind, Waters, hazards};
use std::sync::Arc;

/// Metres from a river's centre line within which a place given as on it is taken to be.
const ON_IT: f64 = 100.0;
/// A river met at a slant is wider along the line than straight across it, up to this many
/// times, as the survey has it.
const SLANT: f64 = 3.0;

/// The country's water as it lies in the ground a game is played on: its rivers where they
/// are cut, with the survey's flows. On a bare game's land, which has none cut, it is the
/// survey's alone.
pub(super) struct Water<'a> {
    pub survey: &'a Hydrology,
    pub ground: &'a Terrain,
}

impl Water<'_> {
    fn cut(&self) -> Option<&Watercourses> {
        self.ground.watercourses().map(Arc::as_ref)
    }

    /// Whether a place is in water or within `margin` metres of it.
    pub fn wet(&self, at: DVec2, margin: f64) -> bool {
        let Some(cut) = self.cut() else {
            return self.survey.is_water(at) || !self.survey.near(at, margin).is_empty();
        };
        let river = |(_, p): (usize, RiverPoint)| p.at.distance(at) <= margin + 0.5 * f64::from(p.width);
        self.is_water(at)
            || cut.rivers_near(at, margin + WIDEST).into_iter().any(river)
            || self.survey.near(at, margin).iter().any(|near| !matches!(near.body, Body::River { .. }))
    }

    /// The top of the banks of the river at a point of its course.
    pub fn bank(&self, at: DVec2) -> Option<f32> {
        match self.cut() {
            Some(cut) => cut.nearest_river(at, ON_IT).map(|(_, p)| p.bank),
            None => hazards::banks(self.survey)(at),
        }
    }

    /// The survey's figures for a river at a place on its cut course.
    fn surveyed(&self, river: usize, point: &RiverPoint) -> CoursePoint {
        self.survey.rivers()[river].at(point.surveyed)
    }
}

/// Half the width of the widest river there could be, in metres.
const WIDEST: f64 = 600.0;

impl Waters for Water<'_> {
    fn sources(&self, at: DVec2, reach: f64) -> Vec<Source> {
        let Some(cut) = self.cut() else { return self.survey.sources(at, reach) };
        let mut all = self.survey.sources(at, reach);
        all.retain(|s| s.kind != WaterKind::River);
        all.extend(cut.rivers_near(at, reach).into_iter().map(|(river, p)| Source {
            kind: WaterKind::River,
            at: p.at,
            distance: p.at.distance(at),
            flow: self.surveyed(river, &p).flow,
        }));
        all.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        all
    }

    fn crossings(&self, from: DVec2, to: DVec2) -> Vec<Crossing> {
        let Some(cut) = self.cut() else { return self.survey.crossings(from, to) };
        let mut all = self.survey.crossings(from, to);
        all.retain(|c| c.kind != WaterKind::River);
        all.extend(cut.crossings(from, to).into_iter().map(|met| {
            let point = self.surveyed(met.river, &met.point);
            let (width, depth) = self.survey.width_and_depth(&point);
            let wider = 1.0 / met.square.max(1.0 / SLANT) as f32;
            Crossing {
                kind: WaterKind::River,
                at: met.point.at,
                along: met.along,
                width: ByMonth(width.0.map(|w| w * wider)),
                depth,
                flow: point.flow,
            }
        }));
        all.sort_by(|a, b| a.along.total_cmp(&b.along));
        all
    }

    fn is_water(&self, at: DVec2) -> bool {
        match self.cut() {
            Some(_) => self.ground.is_water(at.x, at.y),
            None => self.survey.is_water(at),
        }
    }

    fn ford_depth(&self, crossing: &Crossing) -> ByMonth {
        self.survey.ford_depth(crossing)
    }

    fn ice(&self, at: DVec2) -> [bool; 12] {
        self.survey.ice(at)
    }

    fn ground_water(&self, at: DVec2) -> ByMonth {
        self.survey.ground_water(at)
    }
}

impl Groundwork {
    /// The rivers and lakes as they are cut into the ground of a game in this country. None
    /// of a country laid over a bare game, whose ground is not cut.
    pub fn watercourses(&self) -> Option<&Arc<Watercourses>> {
        self.cut.watercourses()
    }

    pub(super) fn water(&self) -> Water<'_> {
        Water { survey: &self.waters, ground: &self.cut }
    }
}

impl Country {
    /// The rivers and lakes as they are cut into the ground of a game in this country. None
    /// of a country laid over a bare game, whose ground is not cut.
    pub fn watercourses(&self) -> Option<&Arc<Watercourses>> {
        self.cut.watercourses()
    }

    pub(super) fn water(&self) -> Water<'_> {
        Water { survey: &self.waters, ground: &self.cut }
    }
}

impl Simulation {
    /// Cuts the rivers into a loaded game's ground from the first half of its country's
    /// founding, so that the ground can be drawn while the rest is founded. The clock stays
    /// held until [`Simulation::adopt_country`], which does this too if it has not been done.
    pub fn cut_rivers(&mut self, groundwork: &Groundwork) -> Outcome<()> {
        let Some(rivers) = groundwork.watercourses().filter(|w| w.seed() == self.land.terrain.seed()) else {
            return Err(Refusal::new("Those are the rivers of another game."));
        };
        if self.land.terrain.set_watercourses(rivers.clone()) {
            Ok(())
        } else {
            Err(Refusal::new("This game's ground has its rivers already, or never has any."))
        }
    }
}

/// A survey's rivers and lakes as plain data, each in its place: a river's id is its place
/// in the first list, a lake's in the second.
pub fn surveyed_water(waters: &Hydrology) -> (Vec<SurveyedRiver>, Vec<SurveyedLake>) {
    let rivers = waters.rivers().iter().map(|river| {
        let points = river.points.iter().map(|point| {
            // As it stands in the months when it runs at all.
            let depths = waters.width_and_depth(point).1.0;
            let wet = depths.iter().filter(|d| **d > 0.0).count().max(1);
            SurveyedPoint {
                at: point.at,
                bank: point.bank,
                width: point.width,
                depth: point.depth,
                usual: (depths.iter().sum::<f32>() / wet as f32).min(point.depth),
            }
        });
        SurveyedRiver {
            points: points.collect(),
            from: if let Rise::Lake(lake) = river.rise { Some(lake.0 as usize) } else { None },
            mouth: match river.mouth {
                Mouth::Sea => RiverMouth::Sea,
                Mouth::River { id, .. } => RiverMouth::River(id.0 as usize),
                Mouth::Lake(lake) => RiverMouth::Lake(lake.0 as usize),
                Mouth::MapEdge | Mouth::Lost => RiverMouth::Nowhere,
            },
            seasonal: river.seasonal(),
        }
    });
    let lakes = waters.lakes().iter().map(|lake| SurveyedLake {
        level: lake.level,
        water: match lake.kind {
            LakeKind::Fresh => LakeWater::Fresh,
            LakeKind::Salt => LakeWater::Salt,
            LakeKind::Seasonal => LakeWater::Seasonal,
            LakeKind::Pan => LakeWater::Pan,
        },
        shore: lake.shore.clone(),
    });
    (rivers.collect(), lakes.collect())
}
