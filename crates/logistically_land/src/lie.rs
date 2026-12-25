//! How a planned line lies in the ground, a short piece at a time, and what the ground is at
//! a point: what whoever reckons the hazards along a line has to know of it.
use crate::{
    cover::Cover,
    project::ProjectId,
    squares::{SQUARE, squares_near},
    structure::StructureKind,
    terrain::Terrain,
    track::EdgeId,
    world::World,
};
use glam::DVec2;
use serde::{Deserialize, Serialize};

/// Metres between the places where the ground is looked at along a section.
const LOOK_EVERY: f64 = 5.0;
/// Under less soil than this, in metres, the rock shows through it. Judgement.
const BARE_SOIL: f32 = 0.1;
/// Trees within so many metres of a point stand there. Judgement: about the spread of two
/// grown crowns.
const TREES_WITHIN: f64 = 12.0;

/// A short piece of a line.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Section {
    pub edge: EdgeId,
    /// Metres from the A end of its edge, and from the start of the project.
    pub from: f64,
    pub to: f64,
    pub starts: f64,
    pub ends: f64,
    /// The points at its two ends.
    pub start: DVec2,
    pub end: DVec2,
    /// The height of the formation at its two ends, in metres above the sea.
    pub levels: (f32, f32),
    /// The most that the ground stands above the formation at either edge of it, which is
    /// the depth of the cutting on its deeper side; and the most that the formation stands
    /// above the ground. In metres; both may be there on a hillside. The ground is as it is
    /// now, so on graded ground both are nothing.
    pub cutting: f32,
    pub bank: f32,
    /// Whether most of what is dug there is rock.
    pub rock: bool,
    /// Whether the middle of it is carried on a bridge or lies in a tunnel.
    pub on: Option<StructureKind>,
}

/// What the ground is at a point.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Earth {
    /// Metres of earth over the bedrock, from the untouched ground.
    pub soil_depth: f32,
    /// Whether bare rock shows at the surface, by nature or because the ground was dug.
    pub bare_rock: bool,
    /// Whether trees stand there that have not been felled.
    pub trees: bool,
}

impl Cover {
    /// The soil, the rock and the trees at a point.
    pub fn earth_at(&self, terrain: &Terrain, x: f64, z: f64) -> Earth {
        let geology = self.geology();
        let (at, soil_depth) = (DVec2::new(x, z), geology.soil_depth(terrain, x, z));
        // Where the ground has been built up or dug, only what was dug to rock is bare.
        let touched = (terrain.height_at(x, z) - terrain.untouched_height_at(x, z)).abs() > 0.01;
        let bare_rock = geology.shows_rock(terrain, x, z) || (!touched && soil_depth < BARE_SOIL);
        let trees = squares_near(at, TREES_WITHIN + SQUARE).into_iter().any(|square| {
            self.things_in(terrain, square).iter().any(|thing| {
                thing.is_tree() && thing.stage.is_untouched() && thing.at.distance(at) <= TREES_WITHIN
            })
        });
        Earth { soil_depth, bare_rock, trees }
    }
}

impl World {
    /// The line of a project parted into sections of equal length on each piece, none
    /// longer than `longest` metres, in the order it was planned. Empty if there is no such
    /// project.
    pub fn sections(&self, project: ProjectId, longest: f64) -> Vec<Section> {
        let mut out = Vec::new();
        let mut start = 0.0;
        let half = f64::from(self.rules.formation.half_width);
        for &id in self.project(project).map_or(&[][..], |p| p.pieces()) {
            let Some(edge) = self.track.edge(id) else { continue };
            let (segment, length) = (&edge.segment, edge.segment.length);
            let count = (length / longest.max(1.0)).ceil().max(1.0) as usize;
            let at = |i: usize| length * i as f64 / count as f64;
            for i in 0..count {
                let (from, to) = (at(i), at(i + 1));
                let (mut cutting, mut bank) = (0.0f32, 0.0f32);
                let looks = ((to - from) / LOOK_EVERY).ceil().max(1.0) as usize;
                for look in 0..=looks {
                    let s = from + (to - from) * look as f64 / looks as f64;
                    let across = DVec2::from_angle(std::f64::consts::FRAC_PI_2)
                        .rotate(crate::alignment::direction(segment.heading_at(s)));
                    for side in [-half, half] {
                        let p = segment.point(s) + across * side;
                        let above = self.terrain.height_at(p.x, p.y) - segment.height_at(s);
                        cutting = cutting.max(above);
                        bank = bank.max(-above);
                    }
                }
                let dug = edge.profile.between(from, to);
                out.push(Section {
                    edge: id,
                    from,
                    to,
                    starts: start + from,
                    ends: start + to,
                    start: segment.point(from),
                    end: segment.point(to),
                    levels: (segment.height_at(from), segment.height_at(to)),
                    cutting,
                    bank,
                    rock: dug.rock > dug.earth,
                    on: edge.structure_at(0.5 * (from + to)).map(|st| st.kind),
                });
            }
            start += length;
        }
        out
    }
}
