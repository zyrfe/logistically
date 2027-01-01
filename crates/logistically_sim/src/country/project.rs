//! A planned project looked at whole: what the land crate says of building it, whose land
//! it takes and what threatens it, in one answer; and what the country tells the land
//! crate of the water across a piece of track.
use super::{Country, HazardsView, LineLandView, LineWoodsView, RemedyView};
use crate::Simulation;
use glam::DVec2;
use logistically_core::{Money, SEA_LEVEL};
use logistically_land::{
    self as land, Appraisal, EdgeId, Planned, ProjectId, Proposal, Section, Segment, StructureKind, Terms, WorkKind, World,
};
use logistically_region::hazards::{self, Carried, Kind, Line, Protected, Protection};
use logistically_region::hydrology::{Body, Hydrology};
use logistically_region::{WaterKind, Waters};

/// Metres along the longest section a project is looked at in.
const SECTION: f64 = 50.0;
/// Metres between the end of one piece and the start of the next, above which they are not
/// one line.
const APART: f64 = 1.0;

/// Everything asked about a planned project at once.
#[derive(Clone, PartialEq, Debug)]
pub struct ProjectAnswer {
    /// What it is to build and keep, as the land crate has it.
    pub appraisal: Appraisal,
    /// The unbroken lines it is made of, in the order they were planned: one, unless it has
    /// a branch or a loop, or a piece planned toward the last instead of on from it. None
    /// without a country.
    pub lines: Vec<ProjectLine>,
}

/// An unbroken line of a project.
#[derive(Clone, PartialEq, Debug)]
pub struct ProjectLine {
    /// Metres from the start of the project, as the land crate's sections count them, to
    /// the start of this line.
    pub starts: f64,
    /// Its points, no more than 50 m apart. Distances in the two views are along these.
    pub points: Vec<DVec2>,
    pub land: LineLandView,
    pub hazards: HazardsView,
    /// What grows on the strip to be cleared. The labour and money for clearing it are in
    /// [`ProjectAnswer::appraisal`]; ground in tunnels is counted here though it is not cleared.
    pub woods: LineWoodsView,
    /// What would lessen each of the hazards, in the order of [`HazardsView::hazards`], with
    /// the land crate's price for what can be built.
    pub remedies: Vec<Vec<RemedyView>>,
}

/// The land crate's name for a protection.
fn work_kind(protection: Protection) -> WorkKind {
    match protection {
        Protection::SnowShed => WorkKind::SnowShed,
        Protection::Gallery => WorkKind::RockGallery,
        Protection::DeflectingWall => WorkKind::DeflectingWall,
        Protection::RockCatch => WorkKind::RockCatch,
        Protection::RetainingWall => WorkKind::RetainingWall,
        Protection::Drains => WorkKind::Drain,
        Protection::Riprap => WorkKind::Riprap,
        Protection::LargerWaterway => WorkKind::LargerWaterway,
        Protection::SnowFence => WorkKind::SnowFence,
        Protection::MattressAndDrains => WorkKind::Mattress,
    }
}

/// Sections that follow on from each other. The hazards measure along the chords of the
/// line and the land crate along its curves, so each section is kept with both.
#[derive(Default)]
struct Run {
    points: Vec<DVec2>,
    /// Each section, and where it begins and ends along the points.
    sections: Vec<(Section, f64, f64)>,
}

impl Run {
    fn all(sections: Vec<Section>) -> Vec<Run> {
        let mut runs: Vec<Run> = Vec::new();
        for section in sections {
            let follows = |run: &Run| run.points.last().is_some_and(|p| p.distance(section.start) <= APART);
            if !runs.last().is_some_and(follows) {
                runs.push(Run { points: vec![section.start], ..Run::default() });
            }
            let run = runs.last_mut().expect("just put there");
            let from = run.sections.last().map_or(0.0, |s| s.2);
            let to = from + run.points.last().expect("it has a start").distance(section.end);
            run.points.push(section.end);
            run.sections.push((section, from, to));
        }
        runs
    }

    /// The stretches of pieces that lie between two distances along the points, in metres
    /// from the A end of each.
    fn on_pieces(&self, from: f64, to: f64) -> Vec<(EdgeId, f64, f64)> {
        let mut out: Vec<(EdgeId, f64, f64)> = Vec::new();
        for (section, start, end) in &self.sections {
            if *end <= from || *start >= to || end <= start {
                continue;
            }
            let there = |at: f64| section.from + (section.to - section.from) * ((at - start) / (end - start)).clamp(0.0, 1.0);
            match out.last_mut() {
                Some(last) if last.0 == section.edge => last.2 = there(to),
                _ => out.push((section.edge, there(from), there(to))),
            }
        }
        out
    }

    /// The stretch along the points of what lies between two distances on a piece.
    fn on_points(&self, edge: EdgeId, from: f64, to: f64) -> Option<(f64, f64)> {
        let mut found: Option<(f64, f64)> = None;
        for (section, start, end) in self.sections.iter().filter(|s| s.0.edge == edge) {
            if section.to <= from || section.from >= to {
                continue;
            }
            let there = |at: f64| start + (end - start) * ((at - section.from) / (section.to - section.from)).clamp(0.0, 1.0);
            found = Some((found.map_or(there(from), |f| f.0), there(to)));
        }
        found
    }

    /// The line as the hazards want it, with the protections already planned on it.
    fn line(&self, world: &World) -> Line {
        let sections = self.sections.iter().map(|(s, from, to)| hazards::Section {
            from: *from,
            to: *to,
            level: [s.levels.0, s.levels.1],
            cut: s.cutting,
            rock: Some(s.rock),
            carried: s.on.map(|kind| match kind {
                StructureKind::Trestle => Carried::Bridge,
                StructureKind::Tunnel => Carried::Tunnel,
            }),
        });
        let mut pieces: Vec<EdgeId> = self.sections.iter().map(|s| s.0.edge).collect();
        pieces.dedup();
        let mut protections = Vec::new();
        for id in pieces {
            for work in world.track.edge(id).map_or(&[][..], |e| &e.works) {
                let kind = Protection::ALL.into_iter().find(|p| work_kind(*p) == work.kind);
                if let (Some(kind), Some((from, to))) = (kind, self.on_points(id, work.from, work.to)) {
                    protections.push(Protected { kind, from, to });
                }
            }
        }
        Line { sections: sections.collect(), protections, ..Line::along(&self.points) }
    }

    /// What the land crate would build a protection for between two distances along the
    /// points. None if there is nothing for it to do there.
    fn price(&self, world: &World, protection: Protection, from: f64, to: f64) -> Option<Money> {
        let kind = work_kind(protection);
        self.on_pieces(from, to)
            .into_iter()
            .filter_map(|(edge, a, b)| world.protections(edge, a, b).into_iter().find(|o| o.kind == kind))
            .map(|offer| offer.cost)
            .reduce(|a, b| a + b)
    }
}

/// The surveyed water across a piece of track on ground that has no rivers cut into it, in
/// metres from its A end, as chords of the piece meet it.
fn water_across(waters: &Hydrology, world: &World, piece: &Segment) -> Vec<land::Crossing> {
    let legs = (piece.length / SECTION).ceil().max(1.0) as usize;
    let step = piece.length / legs as f64;
    let mut out = Vec::new();
    for i in 0..legs {
        let (from, to) = (piece.point(step * i as f64), piece.point(step * (i + 1) as f64));
        for water in waters.crossings(from, to) {
            let ground = world.terrain.untouched_height_at(water.at.x, water.at.y);
            let depth = water.depth.mean();
            // The usual level, and the level with the banks full.
            let (level, full) = level(waters, water.kind, water.at, depth).unwrap_or((ground, ground));
            // The levels are those of the coarse survey: water is never put above the ground
            // it is met on.
            let surface = level.min(ground);
            out.push(land::Crossing {
                at: step * i as f64 + water.along * step / from.distance(to).max(1e-9),
                width: f64::from(water.width.mean()),
                depth,
                surface,
                flood_rise: (full - level).max(0.0),
            });
        }
    }
    out
}

fn level(waters: &Hydrology, kind: WaterKind, at: DVec2, depth: f32) -> Option<(f32, f32)> {
    match kind {
        WaterKind::River => {
            let (id, along) = waters.nearest_river(at, waters.heights().cell())?;
            let point = waters.river(id)?.at(along);
            Some((point.bed + depth, point.bank))
        }
        WaterKind::Sea => Some((SEA_LEVEL, SEA_LEVEL)),
        WaterKind::Lake | WaterKind::SaltLake => {
            waters.near(at, waters.heights().cell()).into_iter().find_map(|near| match near.body {
                Body::Lake(id) => waters.lake(id).map(|lake| (lake.level, lake.level)),
                _ => None,
            })
        }
    }
}

impl Country {
    /// The water and the wet ground along a planned piece, for [`World::set_country`].
    fn along_piece(&self, world: &World, id: EdgeId) -> Option<land::Country> {
        let edge = world.track.edge(id)?;
        let length = edge.segment.length;
        // Rivers cut into the ground are found there by the land itself.
        let cut = world.terrain.watercourses().is_some();
        let across = |piece: &Segment| if cut { Vec::new() } else { water_across(&self.waters, world, piece) };
        let mut crossings = across(&edge.segment);
        // Water beyond a joint that reaches over it is told to this piece too.
        for (joint, node) in [(0.0, edge.a), (length, edge.b)] {
            let Some(node) = world.track.node(node).map(|n| (n, node)) else { continue };
            for other in node.0.forward.iter().chain(&node.0.back).filter(|other| **other != id) {
                let Some(next) = world.track.edge(*other) else { continue };
                for water in across(&next.segment) {
                    let beyond = if next.a == node.1 { water.at } else { next.segment.length - water.at };
                    if beyond < 0.5 * water.width {
                        let at = if joint == 0.0 { -beyond } else { length + beyond };
                        crossings.push(land::Crossing { at, ..water });
                    }
                }
            }
        }
        crossings.sort_by(|a, b| a.at.total_cmp(&b.at));

        let legs = (length / SECTION).ceil().max(1.0) as usize;
        let points: Vec<DVec2> = (0..=legs).map(|i| edge.segment.point(length * i as f64 / legs as f64)).collect();
        let found = self.hazards_on(&Line::along(&points));
        let scale = length / found.length.max(1e-9);
        let soft = found.hazards.iter().filter(|h| h.kind == Kind::SoftGround);
        Some(land::Country { crossings, wet: soft.map(|h| (h.from * scale, h.to * scale)).collect() })
    }
}

impl Simulation {
    /// What the country knows of the ground along a piece of track that the land does not, to
    /// be given to [`World::set_country`] when it is planned: [`Simulation::plan_proposal`]
    /// does both. None without a country.
    ///
    /// In a game in a country that is the wet ground, for the rivers are cut into the land,
    /// which finds them. With a country laid over a bare game, it is the surveyed rivers too.
    /// Either way the land goes on guessing small streams from the hollows.
    pub fn country_for(&self, edge: EdgeId) -> Option<land::Country> {
        self.country()?.along_piece(&self.land, edge)
    }

    /// Plans track: [`World::plan_proposal`], with the new pieces told what the country knows
    /// of the ground under them. None for the same reasons as there, or while the game
    /// [waits for its country](Simulation::waits_for_country).
    pub fn plan_proposal(&mut self, project: Option<ProjectId>, proposal: &Proposal) -> Option<Planned> {
        if self.waits_for_country() {
            return None;
        }
        let planned = self.land.plan_proposal(project, proposal)?;
        for edge in &planned.built.edges {
            if let Some(country) = self.country_for(*edge) {
                // Refused if it would leave the piece in the way of something: it then
                // stands as it was planned.
                let _ = self.land.set_country(*edge, Some(country));
            }
        }
        Some(planned)
    }

    /// The one thing to ask of a planned project: what it takes to build and keep, whose
    /// land it needs, what threatens it and what would lessen that. None if there is no such
    /// project; without a country, the appraisal alone.
    pub fn appraise_project(&self, project: ProjectId, terms: &Terms) -> Option<ProjectAnswer> {
        self.inquire_project(project, terms)()
    }

    /// The same, to be worked out wherever suits, as on another thread while the game goes
    /// on: what is given back has its own copy of the plan. It takes an estimate for every
    /// way of building every site, and the slopes are read the first time in a
    /// neighbourhood. Do not keep it unasked: the country cannot change until it is done.
    ///
    /// The dates suppose the usual weather for the season, as [`Simulation::estimate_project`]
    /// does, for nobody knows the storms to come.
    pub fn inquire_project(
        &self,
        project: ProjectId,
        terms: &Terms,
    ) -> impl FnOnce() -> Option<ProjectAnswer> + Send + use<> {
        let (terms, climate) = (terms.clone(), self.climate.clone());
        let land = self.land.copy_to_appraise(project);
        // Owners are named from the simulation, so they are asked about here, and the woods
        // with them. It is quick.
        let asked = self.country.clone().map(|country| {
            let runs = Run::all(self.land.sections(project, SECTION)).into_iter();
            let runs: Vec<_> = runs.filter_map(|run| self.land_along(&run.points, None).map(|land| (self.woods_along(&run.points, None), run, land))).collect();
            (country, runs)
        });
        move || {
            let appraisal = land.appraise(project, &climate.usual(), &terms)?;
            let mut lines = Vec::new();
            let Some((country, runs)) = asked else { return Some(ProjectAnswer { appraisal, lines }) };
            for (woods, run, owners) in runs {
                let line = run.line(&land);
                let hazards = country.hazards_on(&line);
                let remedies = (0..hazards.hazards.len()).map(|i| {
                    let mut remedies = country.remedies_on(&line, i);
                    for remedy in &mut remedies {
                        let Some((kind, from, to)) = remedy.builds else { continue };
                        remedy.price = run.price(&land, kind, from, to);
                        if remedy.price.is_some() {
                            let pieces = run.on_pieces(from, to).into_iter();
                            remedy.guards = pieces.map(|(edge, a, b)| (edge, work_kind(kind), a, b)).collect();
                        }
                    }
                    remedies
                });
                let remedies = remedies.collect();
                lines.push(ProjectLine { starts: run.sections[0].0.starts, points: run.points, land: owners, hazards, woods, remedies });
            }
            Some(ProjectAnswer { appraisal, lines })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Grain;

    #[test]
    fn a_piece_across_a_river_is_told_of_it() {
        let country = crate::Simulation::new(1870, 1870).commission_overlay(Grain::Preview).found(&mut |_| {});
        let world = World::new(1870, 1870);
        let (mut met, mut off) = (0, Vec::new());
        for river in country.waters.rivers().iter().filter(|r| r.length() > 40_000.0).take(200) {
            let middle = river.at(0.5 * river.length());
            let down = (river.at(0.5 * river.length() + 200.0).at - middle.at).normalize_or(DVec2::X);
            let piece = Segment::straight(middle.at - down.perp() * 300.0, middle.at + down.perp() * 300.0);
            let told = water_across(&country.waters, &world, &piece);
            let Some(water) = told.iter().min_by(|a, b| (a.at - 300.0).abs().total_cmp(&(b.at - 300.0).abs())) else { continue };
            assert!((water.at - 300.0).abs() < 60.0, "{water:?}");
            assert!(water.width >= 0.0 && water.depth >= 0.0 && water.flood_rise >= 0.0, "{water:?}");
            let ground = world.terrain.untouched_height_at(middle.at.x, middle.at.y);
            assert!(water.surface <= ground + 5.0, "{water:?} under ground at {ground}");
            met += 1;
            off.push(ground - (middle.bed + water.depth));
        }
        off.sort_by(f32::total_cmp);
        eprintln!("{met} rivers met; ground over their level, least, median, most: {} {} {}", off[0], off[met / 2], off[met - 1]);
        assert!(met > 100);
    }
}
