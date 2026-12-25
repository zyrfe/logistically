//! What stands in the way of a line, and what becomes of it.
//!
//! When a line is surveyed the trees and rocks near it are listed with what the work will
//! do to each. Whatever stands where the ground is dug, filled or levelled is taken out
//! altogether, however far out the slopes of a cutting reach. Within
//! [`Rules::right_of_way`] of the centreline the other trees are felled and hauled off,
//! under a trestle too, and their stumps left; other rocks are left alone. Over a tunnel
//! nothing is touched. The work then goes down the list as it comes to each thing.
use crate::{
    cover::{Cover, Patch, Thing, Work},
    earthworks::{self, Existing},
    linework::LineWork,
    rules::Rules,
    alignment::{Beyond, Segment},
    structure::{Structure, StructureKind},
    terrain::{CELL, Terrain},
    track::{EdgeId, End},
    world::World,
};
use glam::DVec2;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Stages done to a thing: felled or drilled, hauled off or blasted, and taken out.
pub(crate) const BROKEN: u8 = 1;
pub(crate) const HAULED: u8 = 2;
pub(crate) const GONE: u8 = 3;

/// One tree or rock that the work will do something to.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
struct Obstacle {
    thing: Thing,
    /// Metres along the alignment. Beyond an end it is an infinity, so that no stretch
    /// takes it in.
    s: f64,
    /// Whether the ground it stands on will be worked.
    dug: bool,
}

impl Obstacle {
    fn last_stage(&self) -> u8 {
        if self.dug { GONE } else { HAULED }
    }
}

/// The trees and rocks in the way of an alignment. Copies share the list.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Clearing {
    /// In order along the alignment that was surveyed.
    obstacles: Arc<[Obstacle]>,
    /// The part of it that this is of.
    from: f64,
    to: f64,
    /// Whether each end is one of the whole's, with whatever stands beyond it.
    ends: [bool; 2],
}

impl Clearing {
    pub(crate) fn survey(
        cover: &Cover,
        terrain: &Terrain,
        segment: &Segment,
        rules: &Rules,
        keep: &[Existing],
        structures: &[Structure],
        works: &[LineWork],
    ) -> Clearing {
        let formation = &rules.formation;
        let reach = f64::from(formation.max_reach);
        let mut ground = terrain.sampler();
        let mut worked =
            |thing: &Thing| thing.stands_on(|p| earthworks::works(&mut ground, segment, formation, keep, structures, works, p));
        let mut obstacles = Vec::new();
        for thing in cover.along(terrain, segment, (0.0, segment.length), reach) {
            let (s, _) = segment.project(thing.at);
            let tunnel = structures.iter().any(|st| st.kind == StructureKind::Tunnel && st.covers(s, segment.length));
            let in_way = thing.is_tree() && !tunnel && segment.point(s).distance(thing.at) <= rules.right_of_way;
            let dug = worked(&thing);
            if dug || in_way {
                obstacles.push(Obstacle { thing, s, dug });
            }
        }
        for (end, s, beyond) in [(0.0, f64::NEG_INFINITY, Beyond::Start), (segment.length, f64::INFINITY, Beyond::End)] {
            for thing in cover.within(terrain, &round(segment, end, reach)) {
                if segment.project(thing.at).1 == beyond && worked(&thing) {
                    obstacles.push(Obstacle { thing, s, dug: true });
                }
            }
        }
        obstacles.sort_by(|a, b| a.s.total_cmp(&b.s));
        Clearing { obstacles: obstacles.into(), from: 0.0, to: segment.length, ends: [true; 2] }
    }

    /// The list for a part of the alignment.
    pub(crate) fn slice(&self, from: f64, to: f64) -> Clearing {
        let whole = self.to - self.from;
        Clearing {
            obstacles: self.obstacles.clone(),
            from: self.from + from,
            to: self.from + to,
            ends: [self.ends[0] && from <= 1e-6, self.ends[1] && to >= whole - 1e-6],
        }
    }

    /// What stands along a stretch.
    fn between(&self, (a, b): (f64, f64)) -> &[Obstacle] {
        let (a, b) = ((a + self.from).max(self.from), (b + self.from).min(self.to));
        let first = self.obstacles.partition_point(|o| o.s < a);
        let last = self.obstacles.partition_point(|o| o.s <= b).max(first);
        &self.obstacles[first..last]
    }

    /// What stands on the slope beyond an end.
    fn beyond(&self, end: End) -> &[Obstacle] {
        match end {
            End::A if self.ends[0] => &self.obstacles[..self.obstacles.partition_point(|o| o.s == f64::NEG_INFINITY)],
            End::B if self.ends[1] => &self.obstacles[self.obstacles.partition_point(|o| o.s < f64::INFINITY)..],
            _ => &[],
        }
    }

    /// The whole of the clearing, as things stood when it was surveyed, with the slope
    /// beyond an end if it finishes in open ground.
    pub(crate) fn work(&self, open: [bool; 2]) -> Work {
        let mut work = Work::default();
        let mut count = |obstacles: &[Obstacle]| {
            for o in obstacles {
                work.note_thing(&o.thing, o.thing.stage.step(), o.last_stage().max(o.thing.stage.step()));
            }
        };
        count(self.between((0.0, self.to - self.from)));
        for (end, open) in [End::A, End::B].into_iter().zip(open) {
            if open {
                count(self.beyond(end));
            }
        }
        work
    }
}

/// The ground within `reach` of a point along an alignment, in a square.
fn round(segment: &Segment, s: f64, reach: f64) -> Patch {
    Patch { middle: segment.point(s), heading: segment.heading_at(s), half: DVec2::splat(reach) }
}

/// Takes out everything in a set that stands on worked ground.
fn take_out(cover: &mut Cover, terrain: &Terrain, things: &[Thing], work: &mut Work) {
    let cell = f64::from(CELL);
    let mut ground = terrain.sampler();
    for thing in things {
        if thing.stands_on(|p| ground.is_disturbed((p.x / cell).round() as i32, (p.y / cell).round() as i32)) {
            cover.bring(thing, GONE, work);
        }
    }
}

/// Takes out whatever stands where the ground has been worked for a stretch of an
/// alignment, and beyond either end that the stretch comes to.
fn take_out_along(cover: &mut Cover, terrain: &Terrain, segment: &Segment, stretch: (f64, f64), reach: f64) -> Work {
    let mut work = Work::default();
    let things = cover.along(terrain, segment, stretch, reach);
    take_out(cover, terrain, &things, &mut work);
    for (at_end, s) in [(stretch.0 <= 1e-6, 0.0), (stretch.1 >= segment.length - 1e-6, segment.length)] {
        if at_end {
            let things = cover.within(terrain, &round(segment, s, reach));
            take_out(cover, terrain, &things, &mut work);
        }
    }
    work
}

/// Clears the way of track that is there from the start.
pub(crate) fn clear_built(cover: &mut Cover, terrain: &Terrain, segment: &Segment, rules: &Rules) {
    let whole = (0.0, segment.length);
    take_out_along(cover, terrain, segment, whole, f64::from(rules.formation.max_reach));
    cover.advance_along(terrain, segment, whole, rules.right_of_way, crate::cover::Stage::STUMP);
}

/// Clears what a heap of spoil has buried.
pub(crate) fn bury(cover: &mut Cover, terrain: &Terrain, at: DVec2, reach: f64) {
    let things = cover.within(terrain, &Patch { middle: at, heading: 0.0, half: DVec2::splat(reach) });
    take_out(cover, terrain, &things, &mut Work::default());
}

impl World {
    /// Brings what stands along a stretch of an edge, in metres from its A end, as far
    /// as `stage`, or as far as it is to go if that is less.
    pub(crate) fn clear_to(&mut self, id: EdgeId, stretch: (f64, f64), stage: u8) -> Work {
        let mut work = Work::default();
        if let Some(edge) = self.track.edge(id) {
            for o in edge.clearing.between(stretch) {
                self.cover.bring(&o.thing, stage.min(o.last_stage()), &mut work);
            }
        }
        work
    }

    /// Takes out what stands on ground just worked on an edge, `slopes` saying which
    /// ends have a slope beyond them. A sketch goes by what the survey said; otherwise the
    /// ground itself tells, but a rock already drilled is mucked out even if the digging
    /// has stopped just short of it.
    pub(crate) fn clear_worked(&mut self, id: EdgeId, window: (f64, f64), slopes: [bool; 2]) -> Work {
        let Some(edge) = self.track.edge(id) else { return Work::default() };
        if !self.sketch {
            let reach = f64::from(self.rules.formation.max_reach);
            let mut work = take_out_along(&mut self.cover, &self.terrain, &edge.segment, window, reach);
            for o in edge.clearing.between(window).iter().filter(|o| o.dug && !o.thing.is_tree()) {
                if !self.cover.stage_of(o.thing.id).is_untouched() {
                    self.cover.bring(&o.thing, GONE, &mut work);
                }
            }
            return work;
        }
        let mut work = Work::default();
        let mut gone = |obstacles: &[Obstacle]| {
            for o in obstacles.iter().filter(|o| o.dug) {
                self.cover.bring(&o.thing, GONE, &mut work);
            }
        };
        gone(edge.clearing.between(window));
        for (end, reached, slope) in [
            (End::A, window.0 <= 1e-6, slopes[0]),
            (End::B, window.1 >= edge.segment.length - 1e-6, slopes[1]),
        ] {
            if reached && slope {
                gone(edge.clearing.beyond(end));
            }
        }
        work
    }
}
