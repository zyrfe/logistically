//! The lines of the water: what borders follow and long lots front on.
use glam::DVec2;

use super::shape;
use crate::hydrology::{Hydrology, LakeKind, Mouth};

/// The centre line of a river, source first.
#[derive(Clone, PartialEq, Debug)]
pub struct Course {
    pub points: Vec<DVec2>,
    /// Cubic metres a second at each point, the mean of the year.
    pub flow: Vec<f32>,
    /// Metres between the banks at each point.
    pub width: Vec<f32>,
    /// The course it runs into, by its place in [`Courses::rivers`]. Its last point is then
    /// on that course.
    pub joins: Option<usize>,
}

impl Course {
    /// A river of the same flow and width all the way, for a country made up by hand.
    pub fn even(points: Vec<DVec2>, flow: f32, width: f32) -> Course {
        let n = points.len();
        Course { points, flow: vec![flow; n], width: vec![width; n], joins: None }
    }
}

/// Every river, and the shores of the fresh lakes. [`crate::waters::Waters`] answers about
/// places; this holds the lines themselves, which its answers do not give.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Courses {
    /// The greatest first: where two rivers meet, the earlier one's banks are divided first.
    pub rivers: Vec<Course>,
    /// The outer shores of lakes as closed rings.
    pub shores: Vec<Vec<DVec2>>,
}

impl Courses {
    pub fn of(water: &Hydrology) -> Courses {
        let rivers = water
            .rivers()
            .iter()
            .map(|river| Course {
                points: river.points.iter().map(|p| p.at).collect(),
                flow: river.points.iter().map(|p| p.flow.mean()).collect(),
                width: river.points.iter().map(|p| p.width).collect(),
                joins: match river.mouth {
                    Mouth::River { id, .. } => Some(id.0 as usize),
                    _ => None,
                },
            })
            .collect();
        let shores = water
            .lakes()
            .iter()
            .filter(|l| l.kind == LakeKind::Fresh)
            .filter_map(|l| l.shore.iter().max_by(|a, b| shape::area(a).total_cmp(&shape::area(b))).cloned())
            .collect();
        Courses { rivers, shores }
    }
}
