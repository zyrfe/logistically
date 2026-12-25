//! What stands along the line: the telegraph and its wires, kilometre posts, culverts,
//! fences through towns, level crossings with their whistle posts, section houses, and
//! survey stakes where track is planned.
//!
//! None of it is known to the simulation. It is worked out from the track, the ground
//! and the towns, one edge of the track at a time, only for edges near where the camera
//! looks, and worked out again when any of those change. Everything is placed by a rule
//! that depends only on the state of the line, so an edge left and come back to looks
//! the same, and an edge split by a new switch keeps nearly everything where it was.
use crate::{Launch, camera::Rig, sim::Sim, terrain_view::woods};
use bevy::{
    asset::RenderAssetUsages,
    camera::{primitives::Aabb, visibility::VisibilityRange},
    light::NotShadowCaster,
    math::DVec2,
    mesh::PrimitiveTopology,
    platform::collections::{HashMap, HashSet},
    prelude::*,
};
use logistically_assets::{Model, ModelLibrary, ModelStatus, Parts};
use logistically_core::Ground;
use logistically_land::{
    CELL, EdgeId, EdgeState, End, NodeId, Segment, Structure, StructureKind, Terrain, World, alignment::direction,
    alignment::Beyond,
};
use logistically_sim::{SiteRole, Simulation};
use std::hash::{DefaultHasher, Hash, Hasher};

/// Every number that sets how the lineside looks. Distances are in metres.
mod tuning {
    /// Edges are dressed within this distance of where the camera looks: at least
    /// `NEAR`, more as the camera draws back, never more than `FAR`.
    pub const NEAR: f64 = 1_300.0;
    pub const FAR: f64 = 2_600.0;
    /// With the camera farther off than this, nothing here is big enough to see.
    pub const OUT_OF_SIGHT: f32 = 4_000.0;
    /// Seconds between looks at whether the line has changed.
    pub const LOOK_EVERY: f32 = 1.0;
    /// Edges dressed in one frame.
    pub const AT_ONCE: usize = 2;
    /// Top of rail above the formation.
    pub const RAIL_TOP: f32 = 0.42;

    /// Between telegraph poles, and from the centreline to them: on the edge of the
    /// formation, which is five metres wide each side, so in a cutting or on a bank they
    /// stand level with the track.
    pub const POLE_SPACING: f64 = 50.0;
    pub const POLE_ASIDE: f64 = 4.1;
    /// A pole may be moved this far along the line, or this far out, to miss something.
    pub const POLE_SHIFTS: [f64; 7] = [0.0, 5.0, -5.0, 10.0, -10.0, 16.0, -16.0];
    pub const POLE_FARTHEST_OUT: f64 = 14.0;
    /// A pole stands no nearer than this to the middle of any track, and with its foot
    /// no farther above or below the formation than this.
    pub const POLE_CLEAR: f64 = 3.7;
    pub const POLE_STEP: f32 = 1.0;
    /// Where poles are carried on a trestle: out from the centreline, and the foot below
    /// the formation. Two timbers reach out from the deck to hold each.
    pub const TRESTLE_ASIDE: f64 = 2.15;
    pub const TRESTLE_DROP: f32 = 0.8;
    /// Track this close beside a more important line has no telegraph of its own.
    pub const SHARES_POLES: f64 = 25.0;
    /// Poles stop this far short of a tunnel's mouth.
    pub const TUNNEL_CLEAR: f64 = 10.0;
    /// No wire is strung farther than this.
    pub const LONGEST_SPAN: f64 = 125.0;
    /// How far a wire hangs in the middle of a 50 m span, and the most it ever hangs.
    pub const SAG: f32 = 0.75;
    pub const MOST_SAG: f32 = 2.2;
    pub const WIRE_PIECES: usize = 8;
    /// Wires are a hair's breadth on screen, so beyond this from the camera they would
    /// be drawn far thicker than they are, and are left out.
    pub const WIRES_TO: f32 = 650.0;
    /// Spans to a mesh.
    pub const SPANS_TO_A_MESH: usize = 6;

    /// Between distance posts, and from the centreline to them, on the side away from
    /// the telegraph.
    pub const POST_EVERY: f64 = 1_000.0;
    pub const POST_ASIDE: f64 = 3.3;
    /// Whistle posts stand this far before a level crossing.
    pub const WHISTLE_BEFORE: f64 = 400.0;

    /// The least height of bank over a dip that is given a culvert, and how far each way
    /// the dip must be the lowest ground, and rise by how much.
    pub const CULVERT_FILL: f32 = 2.0;
    pub const CULVERT_REACH: f64 = 40.0;
    pub const CULVERT_RISE: f32 = 0.4;
    /// A bank at least this long with no dip under it has one culvert, at its lowest.
    pub const CULVERT_LONG_BANK: f64 = 100.0;
    /// The culvert model's height, the share of the bank's height it is made, and the
    /// limits of the scale that gives.
    pub const CULVERT_HEIGHT: f32 = 3.85;
    pub const CULVERT_SHARE: f32 = 0.55;
    pub const CULVERT_SCALE: (f32, f32) = (0.38, 0.8);
    /// How far up the bank its face stands, as a share of its own height.
    pub const CULVERT_BEDDED: f32 = 0.16;
    /// Culverts stand this clear of trestles and tunnels.
    pub const CULVERT_CLEAR: f64 = 25.0;

    /// Length of a fence panel, and from the centreline to the fence: just inside the
    /// lots, which start nine metres out.
    pub const FENCE_TILE: f64 = 10.0;
    pub const FENCE_ASIDE: f64 = 7.8;
    /// A side is fenced where a town's lot lies this near the track on that side and
    /// something is built within the second distance.
    pub const FENCE_LOT: f64 = 35.0;
    pub const FENCE_BUILT: f64 = 95.0;
    /// Fences keep this far from other track, are left out where they would stand this
    /// far above or below the track, and are not put up in runs of fewer panels.
    pub const FENCE_CLEAR: f64 = 5.0;
    pub const FENCE_STEP: f32 = 3.0;
    pub const FENCE_RUN: usize = 3;

    /// Half a town street, from its middle to the lots.
    pub const HALF_STREET: f64 = 12.0;
    /// A street crosses the line where something is built on it this near on both sides.
    pub const CROSSING_BUILT: f64 = 160.0;
    /// The most the ground beside a crossing may stand above or below the formation.
    pub const CROSSING_STEP: f32 = 0.7;
    /// Crossings keep this far from a terminal's middle and from switches.
    pub const CROSSING_CLEAR: f64 = 45.0;

    /// Section houses stand this often along the line, the first half this far out.
    pub const SECTION_EVERY: f64 = 8_000.0;
    pub const SECTION_ASIDE: f64 = 17.0;
    /// How far along the line a level place for one is looked for.
    pub const SECTION_SEARCH: f64 = 700.0;
    pub const SECTION_STEP: f32 = 1.8;
    pub const SECTION_FLAT: f32 = 0.9;

    /// Between survey stakes on planned track.
    pub const STAKE_EVERY: f64 = 30.0;
}
use tuning::*;

/// Models that may not have been made yet: used only once the manifest has them.
const STAKE: &str = "survey_stake";
const POLE: &str = "telegraph_pole";

pub struct LinesidePlugin;

impl Plugin for LinesidePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup)
            .add_systems(crate::sim::Replaced, forget)
            .add_systems(Update, (find_insulators, look, dress).chain().after(crate::sim::tick));
    }
}

#[derive(Resource)]
struct Lineside {
    /// The land as it was before anyone dug, for finding the dips under banks.
    untouched: Terrain,
    survey: Survey,
    /// Poles by edge, as worked out for the present survey.
    poles: HashMap<EdgeId, Vec<Pole>>,
    dressed: HashMap<EdgeId, Dressed>,
    /// Where wires rest on a pole, relative to its foot, once the model has loaded.
    insulators: Option<Vec<Vec3>>,
    wire: Handle<StandardMaterial>,
    timber: Handle<StandardMaterial>,
    next: f32,
}

struct Dressed {
    /// What the edge was dressed for.
    stamp: (u64, i64),
    outfit: Outfit,
    entities: Vec<Entity>,
}

/// A hidden pole, kept only until the places its wires rest have been read off it.
#[derive(Component)]
struct PolePattern;

fn setup(
    mut commands: Commands,
    launch: Res<Launch>,
    models: Res<ModelLibrary>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let wire = materials.add(StandardMaterial {
        base_color: Color::srgba(0.10, 0.09, 0.08, 0.6),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    let timber = materials.add(StandardMaterial {
        base_color: Color::srgb(0.34, 0.26, 0.19),
        perceptual_roughness: 0.95,
        ..default()
    });
    commands.insert_resource(Lineside {
        untouched: Terrain::new(launch.seed),
        survey: Survey::default(),
        poles: HashMap::default(),
        dressed: HashMap::default(),
        insulators: None,
        wire,
        timber,
        next: 0.0,
    });
    let pattern = models.spawn(&mut commands, POLE, Transform::default());
    commands.entity(pattern).insert((PolePattern, Visibility::Hidden, Name::new(format!("pattern {POLE}"))));
}

/// The world has been replaced: its telegraph, posts and fences go. What was read off the
/// pole model is as true of the next world.
fn forget(mut commands: Commands, sim: Res<Sim>, mut lineside: ResMut<Lineside>) {
    for (_, dressed) in lineside.dressed.drain() {
        for entity in dressed.entities {
            commands.entity(entity).despawn();
        }
    }
    lineside.untouched = Terrain::new(sim.land.terrain.seed());
    lineside.survey = Survey::default();
    lineside.poles.clear();
    lineside.next = 0.0;
}

/// Reads where the wires rest off the pole model, by the names of its `wire_N` points.
fn find_insulators(
    mut commands: Commands,
    mut lineside: ResMut<Lineside>,
    patterns: Query<(Entity, &ModelStatus, &GlobalTransform), (With<PolePattern>, With<Model>)>,
    children: Query<&Children>,
    named: Query<(&Name, &GlobalTransform)>,
    mut waited: Local<u32>,
) {
    let Ok((entity, status, root)) = patterns.single() else {
        return;
    };
    if !status.is_settled() {
        return;
    }
    // The scene's transforms are worked out a frame after it is in place.
    *waited += 1;
    if *waited < 3 {
        return;
    }
    let mut found: Vec<(String, Vec3)> = children
        .iter_descendants(entity)
        .filter_map(|child| named.get(child).ok())
        .filter(|(name, _)| name.starts_with("wire_"))
        .map(|(name, place)| (name.to_string(), place.reparented_to(root).translation))
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    if found.is_empty() {
        warn!("The {POLE} model has no wire points: the telegraph has no wires");
    }
    lineside.insulators = Some(found.into_iter().map(|(_, at)| at).collect());
    commands.entity(entity).despawn();
}

/// Surveys the line afresh when the track, the towns or the works have changed.
fn look(time: Res<Time>, sim: Res<Sim>, mut lineside: ResMut<Lineside>) {
    let now = time.elapsed_secs();
    if now < lineside.next {
        return;
    }
    lineside.next = now + LOOK_EVERY;
    let stamp = stamp_of(&sim);
    if stamp == lineside.survey.stamp {
        return;
    }
    lineside.survey = Survey::of(&sim, stamp);
    lineside.poles.clear();
}

/// A number that changes when anything the lineside is worked out from does, save how
/// far each railhead has got.
fn stamp_of(sim: &Simulation) -> u64 {
    let mut hash = DefaultHasher::new();
    for (id, edge) in sim.land.track.edges() {
        let state = match edge.state {
            EdgeState::Planned => 0u8,
            EdgeState::Building { .. } => 1,
            EdgeState::Open => 2,
        };
        (id, state, edge.segment.length.to_bits()).hash(&mut hash);
    }
    for site in sim.sites() {
        (site.at.x.to_bits(), site.at.y.to_bits(), site.state == "Prospect").hash(&mut hash);
    }
    for town in sim.towns.towns() {
        let built = sim.towns.plots_of(town.id).filter(|plot| plot.building.is_some()).count();
        (town.plots.len(), built).hash(&mut hash);
    }
    for signal in sim.line.signals(&sim.land) {
        signal.position.to_array().map(f32::to_bits).hash(&mut hash);
    }
    hash.finish().max(1)
}

/// A rectangle on the ground that is taken.
#[derive(Clone, Copy, Debug)]
struct Taken {
    centre: DVec2,
    along: DVec2,
    half: DVec2,
}

impl Taken {
    /// Metres from a point to the rectangle; zero inside it.
    fn distance(&self, at: DVec2) -> f64 {
        let away = at - self.centre;
        let across = DVec2::new(-self.along.y, self.along.x);
        let out = DVec2::new(away.dot(self.along).abs(), away.dot(across).abs()) - self.half;
        out.max(DVec2::ZERO).length()
    }
}

/// One edge of the track, and where it comes in the line as a whole.
struct Stretch {
    id: EdgeId,
    segment: Segment,
    structures: Vec<Structure>,
    open: bool,
    /// 1 if it runs from A to B the way the line runs through home, otherwise -1. Taking
    /// this from edge to edge keeps the telegraph on one side of the whole line.
    onward: f64,
    /// Metres from home, along the line, at its A and B ends.
    from_home: (f64, f64),
    /// The place along it nearest home, on the edge that home is on.
    home_at: Option<f64>,
    /// The edge that leads home from it, and that edge's end where they meet.
    parent: Option<(EdgeId, End)>,
    /// How the line it belongs to ranks: the one that goes on farthest comes first.
    rank: (f64, f64, u32),
    low: DVec2,
    high: DVec2,
}

/// A place beside the line.
#[derive(Clone, Copy)]
struct Spot {
    /// On the centreline.
    middle: DVec2,
    /// The way the line runs, and to one side of it: the side the depot is on at home.
    along: DVec2,
    side: DVec2,
    formation: f32,
}

impl Stretch {
    fn spot(&self, s: f64) -> Spot {
        let along = direction(self.segment.heading_at(s)) * self.onward;
        Spot {
            middle: self.segment.point(s),
            along,
            side: DVec2::new(-along.y, along.x),
            formation: self.segment.height_at(s),
        }
    }

    fn metres_from_home(&self, s: f64) -> f64 {
        match self.home_at {
            Some(home) => (s - home).abs(),
            None => (self.from_home.0 + s).min(self.from_home.1 + self.segment.length - s),
        }
    }

    /// The places along it that are a given distance from home.
    fn at_distance(&self, metres: f64) -> impl Iterator<Item = f64> {
        let length = self.segment.length;
        let candidates = match self.home_at {
            Some(home) => [home + metres, home - metres],
            None => [metres - self.from_home.0, length - (metres - self.from_home.1)],
        };
        let twice = (candidates[0] - candidates[1]).abs() < 0.01;
        candidates
            .into_iter()
            .take(if twice { 1 } else { 2 })
            .filter(move |s| (0.0..length).contains(s) && (self.metres_from_home(*s) - metres).abs() < 0.01)
    }

    fn structure_near(&self, s: f64, margin: f64) -> Option<StructureKind> {
        self.structures.iter().find(|st| s > st.from - margin && s < st.to + margin).map(|st| st.kind)
    }

    fn tunnel_between(&self, a: f64, b: f64) -> bool {
        self.structures
            .iter()
            .any(|st| st.kind == StructureKind::Tunnel && st.overlap(a.min(b), a.max(b)) > 0.0)
    }

    /// Metres from a point to the nearest place on it.
    fn distance(&self, at: DVec2) -> f64 {
        self.segment.point(self.segment.project(at).0).distance(at)
    }

    /// Metres from a point to the box round it.
    fn box_distance(&self, at: DVec2) -> f64 {
        (self.low - at).max(at - self.high).max(DVec2::ZERO).length()
    }
}

/// A place where a street crosses the line, or a post stands for one.
#[derive(Clone, Copy, Debug)]
struct OnLine {
    edge: EdgeId,
    s: f64,
    /// For a post, which side of the line it stands on.
    side: f64,
}

/// A town lot, as fences and crossings see it.
struct Lot {
    ground: Taken,
    facing: DVec2,
    built: bool,
    town: usize,
}

/// The whole line, with the ground beside it that is taken.
#[derive(Default)]
struct Survey {
    stamp: u64,
    stretches: Vec<Stretch>,
    index: HashMap<EdgeId, usize>,
    taken: Vec<Taken>,
    lots: Vec<Lot>,
    crossings: Vec<OnLine>,
    whistles: Vec<OnLine>,
}

impl Survey {
    fn of(sim: &Simulation, stamp: u64) -> Survey {
        let mut survey = Survey::line(&sim.land);
        survey.stamp = stamp;
        survey.take_ground(sim);
        survey.cross_streets(&sim.land);
        survey
    }

    fn stretch(&self, id: EdgeId) -> Option<&Stretch> {
        self.index.get(&id).map(|i| &self.stretches[*i])
    }

    /// Works out how the edges of the track make a line: how far each is from home, which
    /// way it runs, and which line matters most where several run together.
    fn line(world: &World) -> Survey {
        let track = &world.track;
        let mut survey = Survey::default();
        let mut home: Option<(f64, usize, f64)> = None;
        for (id, edge) in track.edges() {
            let segment = edge.segment;
            let (mut low, mut high) = (DVec2::INFINITY, DVec2::NEG_INFINITY);
            for s in segment.stations(0.0, segment.length, 25.0) {
                let at = segment.point(s);
                low = low.min(at);
                high = high.max(at);
            }
            let i = survey.stretches.len();
            if edge.is_open() {
                let s = segment.project(world.home).0;
                let away = segment.point(s).distance(world.home);
                if home.is_none_or(|(nearest, ..)| away < nearest - 0.01) {
                    home = Some((away, i, s));
                }
            }
            survey.index.insert(id, i);
            survey.stretches.push(Stretch {
                id,
                segment,
                structures: edge.structures.clone(),
                open: edge.is_open(),
                onward: 1.0,
                from_home: (f64::INFINITY, f64::INFINITY),
                home_at: None,
                parent: None,
                rank: (0.0, 0.0, id.0),
                low,
                high,
            });
        }
        let Some((_, root, home_at)) = home else {
            return survey;
        };

        // Outward from home over open track, nearest nodes first. For each node: how far,
        // the edge it was reached by, and whether its heading runs with the line.
        struct Reached {
            metres: f64,
            by: usize,
            with: f64,
        }
        let ends = |i: usize| {
            let edge = track.edge(survey.stretches[i].id).expect("surveyed from the track");
            [(edge.a, End::A), (edge.b, End::B)]
        };
        let runs = |i: usize, node: NodeId, end: End| {
            let segment = &survey.stretches[i].segment;
            let s = if end == End::A { 0.0 } else { segment.length };
            let heading = track.node(node).map_or(0.0, |n| n.heading);
            (segment.heading_at(s) - heading).cos().signum()
        };
        let mut settled: HashMap<NodeId, Reached> = HashMap::default();
        let mut waiting: Vec<(NodeId, Reached)> = Vec::new();
        let mut onward: Vec<Option<f64>> = vec![None; survey.stretches.len()];
        onward[root] = Some(1.0);
        for (node, end) in ends(root) {
            let length = survey.stretches[root].segment.length;
            let metres = if end == End::A { home_at } else { length - home_at };
            waiting.push((node, Reached { metres, by: root, with: runs(root, node, end) }));
        }
        while let Some(next) =
            (0..waiting.len()).min_by(|a, b| waiting[*a].1.metres.total_cmp(&waiting[*b].1.metres))
        {
            let (node, reached) = waiting.swap_remove(next);
            if settled.contains_key(&node) {
                continue;
            }
            let around = track.node(node).map(|n| [n.forward.clone(), n.back.clone()].concat()).unwrap_or_default();
            for id in around {
                let Some(&i) = survey.index.get(&id) else { continue };
                if !survey.stretches[i].open || onward[i].is_some() {
                    continue;
                }
                let [a, b] = ends(i);
                let (here, there) = if a.0 == node { (a, b) } else { (b, a) };
                let sign = reached.with * runs(i, node, here.1);
                onward[i] = Some(sign);
                let metres = reached.metres + survey.stretches[i].segment.length;
                waiting.push((there.0, Reached { metres, by: i, with: sign * runs(i, there.0, there.1) }));
            }
            settled.insert(node, reached);
        }

        let mut placed = Vec::new();
        for i in 0..survey.stretches.len() {
            if !survey.stretches[i].open {
                continue;
            }
            let [a, b] = ends(i);
            let metres = |node: NodeId| settled.get(&node).map_or(f64::INFINITY, |r| r.metres);
            let from_home = (metres(a.0), metres(b.0));
            let near = if from_home.0 <= from_home.1 { a.0 } else { b.0 };
            let parent = settled.get(&near).filter(|_| i != root).map(|r| r.by).filter(|by| *by != i).map(|by| {
                let end = if ends(by)[0].0 == near { End::A } else { End::B };
                (survey.stretches[by].id, end)
            });
            placed.push((i, from_home, parent));
        }
        for (i, from_home, parent) in placed {
            let stretch = &mut survey.stretches[i];
            stretch.onward = onward[i].unwrap_or(1.0);
            stretch.from_home = from_home;
            stretch.home_at = (i == root).then_some(home_at);
            stretch.parent = parent;
            stretch.rank = (-from_home.0.max(from_home.1), from_home.0.min(from_home.1), stretch.id.0);
        }
        // An edge goes on as far as the farthest of those beyond it.
        let mut order: Vec<usize> = (0..survey.stretches.len()).filter(|i| survey.stretches[*i].open).collect();
        order.sort_by(|a, b| survey.stretches[*b].rank.1.total_cmp(&survey.stretches[*a].rank.1));
        for i in order {
            let reach = survey.stretches[i].rank.0;
            if let Some(p) = survey.stretches[i].parent.and_then(|(id, _)| survey.index.get(&id).copied()) {
                let rank = &mut survey.stretches[p].rank;
                rank.0 = rank.0.min(reach);
            }
        }
        survey
    }

    /// Notes the ground beside the line that something else stands on.
    fn take_ground(&mut self, sim: &Simulation) {
        let world = &sim.land;
        let mut take = |centre: DVec2, along: DVec2, half: DVec2| self.taken.push(Taken { centre, along, half });
        if let Some((_, edge)) = world.track.edges().next() {
            // The depot and the water tower, where `scenery` puts them.
            let along = direction(edge.segment.heading);
            let side = DVec2::new(-along.y, along.x);
            take(world.home + side * 13.0, along, DVec2::new(10.0, 5.5));
            take(world.home + along * 70.0 - side * 9.0, along, DVec2::new(4.2, 5.2));
        }
        for site in sim.sites() {
            let along = DVec2::from_angle(site.heading);
            let across = DVec2::new(-along.y, along.x);
            match site.role {
                // Platforms on either side, and the shed behind on either side.
                SiteRole::Terminal(_) => {
                    take(site.at, along, DVec2::new(32.0, 6.3));
                    for side in [-1.0, 1.0] {
                        take(site.at + across * side * 17.7, along, DVec2::new(11.0, 6.5));
                    }
                }
                SiteRole::Works if site.state != "Prospect" => take(site.at, along, site.half_size),
                _ => {}
            }
        }
        for signal in sim.line.signals(world) {
            let at = DVec2::new(f64::from(signal.position.x), f64::from(signal.position.z));
            let along = DVec2::new(f64::from(signal.facing.x), f64::from(signal.facing.z));
            let right = DVec2::new(-along.y, along.x);
            take(at + right * 2.4, along, DVec2::new(0.8, 1.1));
        }
        for (_, node) in world.track.nodes() {
            if node.forward.len() > 1 || node.back.len() > 1 {
                let along = direction(node.heading);
                take(node.position + DVec2::new(-along.y, along.x) * 3.2, along, DVec2::new(1.2, 1.2));
            }
        }
        for (i, town) in sim.towns().into_iter().enumerate() {
            for plot in &town.plots {
                let ground = Taken {
                    centre: plot.centre,
                    along: plot.facing,
                    half: DVec2::new(plot.depth / 2.0, plot.frontage / 2.0),
                };
                self.lots.push(Lot { ground, facing: plot.facing, built: plot.building.is_some(), town: i });
                // The depot's own lot takes in the track; the depot itself is noted above.
                if plot.building.as_deref().is_some_and(|kind| kind != "Depot") {
                    self.taken.push(ground);
                }
            }
        }
    }

    /// Finds where a town's streets cross the line: streets that run square to the track
    /// with something built on them on both sides of it.
    fn cross_streets(&mut self, world: &World) {
        let mut found: Vec<(OnLine, DVec2)> = Vec::new();
        for lot in self.lots.iter().filter(|lot| lot.built) {
            // The middle of the street the lot fronts.
            let street = lot.ground.centre + lot.facing * (lot.ground.half.x + HALF_STREET);
            let Some(on) = world.track_near(street, CROSSING_BUILT) else { continue };
            let Some(stretch) = self.stretch(on.edge).filter(|s| s.open) else { continue };
            let along = direction(on.heading);
            if lot.facing.dot(along).abs() < 0.97 {
                continue;
            }
            let hand = (street - on.position).perp_dot(along).signum();
            let across = self.lots.iter().filter(|other| other.built && other.town == lot.town).any(|other| {
                let there = other.ground.centre + other.facing * (other.ground.half.x + HALF_STREET);
                let away = there - on.position;
                other.facing.dot(along).abs() > 0.97
                    && away.dot(along).abs() < 3.0
                    && away.length() < CROSSING_BUILT
                    && away.perp_dot(along).signum() != hand
            });
            let s = stretch.segment.project(on.position).0;
            let spot = stretch.spot(s);
            let level = [-7.0, 7.0].into_iter().all(|out| {
                let at = spot.middle + spot.side * out;
                (world.terrain.height_at(at.x, at.y) - spot.formation).abs() < CROSSING_STEP
            });
            let free = self.taken.iter().all(|taken| taken.distance(spot.middle) > 6.0)
                && world.track.nodes().all(|(_, n)| n.edge_count() < 3 || n.position.distance(spot.middle) > CROSSING_CLEAR)
                && stretch.structure_near(s, CROSSING_CLEAR).is_none()
                && self.beside(stretch, spot.middle, SHARES_POLES).is_none();
            let new = found.iter().all(|(_, at)| at.distance(spot.middle) > 20.0);
            if across && level && free && new {
                found.push((OnLine { edge: on.edge, s, side: 0.0 }, spot.middle));
            }
        }
        for (crossing, _) in &found {
            for way in [1.0, -1.0] {
                if let Some(post) = self.walk(world, *crossing, way, WHISTLE_BEFORE) {
                    self.whistles.push(post);
                }
            }
        }
        self.crossings = found.into_iter().map(|(crossing, _)| crossing).collect();
    }

    /// The place some way along the line from another, keeping to the line that goes on
    /// farthest at each switch. The post there stands to the right of a train that is
    /// coming back towards where the walk began.
    fn walk(&self, world: &World, from: OnLine, way: f64, metres: f64) -> Option<OnLine> {
        let mut stretch = self.stretch(from.edge)?;
        let (mut s, mut left, mut way) = (from.s, metres, way);
        for _ in 0..64 {
            let room = if way > 0.0 { stretch.segment.length - s } else { s };
            if room >= left {
                let s = s + way * left;
                // The train runs against `way`; its right is this side of the line.
                return Some(OnLine { edge: stretch.id, s, side: -way * stretch.onward });
            }
            left -= room;
            let edge = world.track.edge(stretch.id)?;
            let at = if way > 0.0 { edge.b } else { edge.a };
            let node = world.track.node(at)?;
            let on = if node.forward.contains(&stretch.id) { &node.back } else { &node.forward };
            let next = on
                .iter()
                .filter_map(|id| self.stretch(*id))
                .filter(|next| next.open)
                .min_by(|a, b| a.rank.partial_cmp(&b.rank).unwrap_or(std::cmp::Ordering::Equal))?;
            let from_a = world.track.edge(next.id)?.a == at;
            (s, way) = if from_a { (0.0, 1.0) } else { (next.segment.length, -1.0) };
            stretch = next;
        }
        None
    }

    /// A line that matters more than this one running beside it at a point.
    fn beside(&self, stretch: &Stretch, at: DVec2, within: f64) -> Option<&Stretch> {
        self.stretches.iter().find(|other| {
            other.open
                && other.id != stretch.id
                && other.rank.partial_cmp(&stretch.rank) == Some(std::cmp::Ordering::Less)
                && other.box_distance(at) < within
                && {
                    let (s, beyond) = other.segment.project(at);
                    beyond == Beyond::Within
                        && s > 1.0
                        && s < other.segment.length - 1.0
                        && other.segment.point(s).distance(at) < within
                }
        })
    }

    /// Whether a point is this clear of the middle of every track and of everything that
    /// stands beside the line.
    fn is_clear(&self, at: DVec2, of_track: f64, of_things: f64) -> bool {
        self.stretches.iter().all(|s| s.box_distance(at) >= of_track || s.distance(at) >= of_track)
            && self.taken.iter().all(|taken| taken.distance(at) >= of_things)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Pole {
    /// Metres along its edge.
    s: f64,
    pose: Transform,
    /// Held out from a trestle's deck, rather than standing on the ground.
    held: bool,
}

/// Something to stand somewhere.
#[derive(Clone, PartialEq, Debug)]
struct Thing {
    model: &'static str,
    pose: Transform,
}

/// Everything beside one edge.
#[derive(Clone, PartialEq, Debug, Default)]
struct Outfit {
    things: Vec<Thing>,
    /// Pairs of poles with wires between them.
    spans: Vec<(Transform, Transform)>,
    /// Poles held out from a trestle, with the way from each to the middle of the track.
    held: Vec<(Transform, Vec3)>,
}

fn flat(way: DVec2) -> Vec3 {
    Vec3::new(way.x as f32, 0.0, way.y as f32)
}

/// Something upright at a plan point, its front facing a plan direction.
fn upright(at: DVec2, height: f32, facing: DVec2) -> Transform {
    Transform::from_xyz(at.x as f32, height, at.y as f32).looking_to(flat(facing), Vec3::Y)
}

/// Where the telegraph's poles stand along an edge, in order from its A end.
fn poles_along(survey: &Survey, world: &World, stretch: &Stretch) -> Vec<Pole> {
    let length = stretch.segment.length;
    let count = (length / POLE_SPACING).round().max(1.0);
    let step = length / count;
    let mut poles: Vec<Pole> = Vec::new();
    for i in 0..count as usize {
        let wanted = (i as f64 + 0.5) * step;
        let pole = POLE_SHIFTS.into_iter().filter(|shift| shift.abs() < step / 2.0).find_map(|shift| {
            let s = wanted + shift;
            let spot = stretch.spot(s);
            if survey.beside(stretch, spot.middle, SHARES_POLES).is_some() {
                return None;
            }
            // The crossarm lies across the track.
            if stretch.structure_near(s, 0.0) == Some(StructureKind::Trestle) {
                let at = spot.middle - spot.side * TRESTLE_ASIDE;
                let pose = upright(at, spot.formation - TRESTLE_DROP, spot.along);
                return survey.is_clear(at, TRESTLE_ASIDE - 0.1, 0.0).then_some(Pole { s, pose, held: true });
            }
            if stretch.structure_near(s, TUNNEL_CLEAR) == Some(StructureKind::Tunnel) {
                return None;
            }
            let outs = (0..).map(|k| POLE_ASIDE + f64::from(k)).take_while(|out| *out <= POLE_FARTHEST_OUT);
            for out in outs {
                let at = spot.middle - spot.side * out;
                let ground = world.terrain.height_at(at.x, at.y);
                if (ground - spot.formation).abs() <= POLE_STEP && survey.is_clear(at, POLE_CLEAR, 1.0) {
                    return Some(Pole { s, pose: upright(at, ground, spot.along), held: false });
                }
            }
            None
        });
        poles.extend(pole);
    }
    poles
}

/// Everything beside an open edge but the telegraph.
fn furnish_open(survey: &Survey, world: &World, untouched: &Terrain, stretch: &Stretch, things: &mut Vec<Thing>) {
    distance_posts(survey, world, stretch, things);
    culverts(world, untouched, stretch, things);
    fences(survey, world, stretch, things);
    section_houses(survey, world, stretch, things);
    for crossing in survey.crossings.iter().filter(|c| c.edge == stretch.id) {
        let spot = stretch.spot(crossing.s);
        let pose = upright(spot.middle, spot.formation + RAIL_TOP, spot.along);
        things.push(Thing { model: "level_crossing", pose });
    }
    for post in survey.whistles.iter().filter(|p| p.edge == stretch.id) {
        things.extend(post_at(survey, world, stretch, post.s, post.side));
    }
}

/// A post on the edge of the formation, on one side of the line, if there is room.
fn post_at(survey: &Survey, world: &World, stretch: &Stretch, s: f64, side: f64) -> Option<Thing> {
    if stretch.structure_near(s, 2.0).is_some() {
        return None;
    }
    let spot = stretch.spot(s);
    let at = spot.middle + spot.side * side * POST_ASIDE;
    let ground = world.terrain.height_at(at.x, at.y);
    let stands = (ground - spot.formation).abs() < POLE_STEP && survey.is_clear(at, POST_ASIDE - 0.4, 0.3);
    stands.then(|| Thing { model: "milepost", pose: upright(at, ground, spot.along) })
}

/// A post at each whole kilometre from home, on the side away from the telegraph.
fn distance_posts(survey: &Survey, world: &World, stretch: &Stretch, things: &mut Vec<Thing>) {
    let far = stretch.from_home.0.max(stretch.from_home.1);
    if !far.is_finite() {
        return;
    }
    let last = (far / POST_EVERY).floor() as u32;
    let first = ((far - stretch.segment.length) / POST_EVERY).floor().max(1.0) as u32;
    for k in first..=last {
        for s in stretch.at_distance(f64::from(k) * POST_EVERY) {
            if survey.beside(stretch, stretch.segment.point(s), SHARES_POLES).is_none() {
                things.extend(post_at(survey, world, stretch, s, 1.0));
            }
        }
    }
}

/// A culvert mouth at the foot of the bank on each side, wherever a bank crosses the
/// bottom of a dip, and at the lowest ground under a long bank that crosses none.
fn culverts(world: &World, untouched: &Terrain, stretch: &Stretch, things: &mut Vec<Thing>) {
    const STEP: f64 = 4.0;
    let segment = &stretch.segment;
    // Past its ends the edge is taken to run straight on, so a dip where two edges meet
    // is found by whichever of them it lies on.
    let natural = |s: f64| {
        let within = s.clamp(0.0, segment.length);
        let at = segment.point(within) + direction(segment.heading_at(within)) * (s - within);
        untouched.height_at(at.x, at.y)
    };
    let reach = (CULVERT_REACH / STEP) as usize;
    let count = (segment.length / STEP).floor() as usize;
    let profile: Vec<f32> = (0..=count + 2 * reach).map(|i| natural((i as f64 - reach as f64) * STEP)).collect();
    let banked = |i: usize| {
        let s = i as f64 * STEP;
        let here = profile[i + reach];
        segment.height_at(s) - here >= CULVERT_FILL && here > 0.5 && stretch.structure_near(s, CULVERT_CLEAR).is_none()
    };
    let is_dip = |i: usize| {
        let here = profile[i + reach];
        let (before, after) = (&profile[i..i + reach], &profile[i + reach + 1..=i + 2 * reach]);
        let highest = |side: &[f32]| side.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        before.iter().all(|h| *h > here)
            && after.iter().all(|h| *h >= here)
            && highest(before) > here + CULVERT_RISE
            && highest(after) > here + CULVERT_RISE
    };
    // Bank by bank: at every dip under it or, if it is a long one across a plain slope,
    // where the ground is lowest and water would gather against it.
    let mut places: Vec<usize> = Vec::new();
    let mut i = 0;
    while i <= count {
        if !banked(i) {
            i += 1;
            continue;
        }
        let first = i;
        while i <= count && banked(i) {
            i += 1;
        }
        let dips: Vec<usize> = (first..i).filter(|k| is_dip(*k)).collect();
        if dips.is_empty() && (i - first) as f64 * STEP >= CULVERT_LONG_BANK {
            let inset = (CULVERT_REACH / 2.0 / STEP) as usize;
            places.extend((first + inset..i - inset).min_by(|a, b| profile[a + reach].total_cmp(&profile[b + reach])));
        }
        places.extend(dips);
    }
    for i in places {
        let s = i as f64 * STEP;
        let spot = stretch.spot(s);
        for side in [-1.0, 1.0] {
            let out = spot.side * side;
            let ground = |away: f64| {
                let at = spot.middle + out * away;
                (world.terrain.height_at(at.x, at.y), untouched.height_at(at.x, at.y))
            };
            // The foot of the bank is where the ground is again as it always was.
            let Some(foot) = (12..140).map(|k| f64::from(k) * 0.5).find(|away| {
                let (now, was) = ground(*away);
                now - was < 0.1
            }) else {
                continue;
            };
            let bed = ground(foot).1;
            let bank = spot.formation - bed;
            if bank < CULVERT_FILL * 0.75 {
                continue;
            }
            let scale = (bank * CULVERT_SHARE / CULVERT_HEIGHT).clamp(CULVERT_SCALE.0, CULVERT_SCALE.1);
            let bedded = CULVERT_HEIGHT * scale * CULVERT_BEDDED;
            // Back from the foot to where the bank has risen that far.
            let face = (0..60)
                .map(|k| foot - f64::from(k) * 0.25)
                .find(|away| *away <= 5.5 || ground(*away).0 - bed >= bedded)
                .unwrap_or(foot);
            let at = spot.middle + out * face;
            let pose = upright(at, bed + bedded * 0.6, out).with_scale(Vec3::splat(scale));
            things.push(Thing { model: "culvert", pose });
        }
    }
}

/// Fence between the line and a town's lots, on each side that has them.
fn fences(survey: &Survey, world: &World, stretch: &Stretch, things: &mut Vec<Thing>) {
    let lots: Vec<&Lot> = survey
        .lots
        .iter()
        .filter(|lot| stretch.box_distance(lot.ground.centre) < FENCE_BUILT + 40.0)
        .collect();
    if lots.is_empty() {
        return;
    }
    let length = stretch.segment.length;
    let count = (length / FENCE_TILE).round() as usize;
    if count == 0 {
        return;
    }
    let tile = length / count as f64;
    for side in [-1.0, 1.0] {
        let mut run: Vec<Thing> = Vec::new();
        for i in 0..=count {
            let panel = (i < count).then(|| {
                let (from, to) = (i as f64 * tile, (i + 1) as f64 * tile);
                let middle = (from + to) / 2.0;
                let spot = stretch.spot(middle);
                let out = spot.side * side;
                let beside = |lot: &&&Lot, within: f64| {
                    (lot.ground.centre - spot.middle).dot(out) > 0.0 && lot.ground.distance(spot.middle) < within
                };
                if !lots.iter().any(|lot| beside(&lot, FENCE_LOT))
                    || !lots.iter().any(|lot| lot.built && beside(&lot, FENCE_BUILT))
                    || [from, middle, to].into_iter().any(|s| stretch.structure_near(s, 0.0).is_some())
                    || survey.crossings.iter().any(|c| c.edge == stretch.id && (c.s - middle).abs() < tile / 2.0 + 3.5)
                {
                    return None;
                }
                let mut ends = [Vec3::ZERO; 2];
                for (end, s) in ends.iter_mut().zip([from, to]) {
                    let spot = stretch.spot(s);
                    let at = spot.middle + spot.side * side * FENCE_ASIDE;
                    let ground = world.terrain.height_at(at.x, at.y);
                    if (ground - spot.formation).abs() > FENCE_STEP || !survey.is_clear(at, FENCE_CLEAR, 0.3) {
                        return None;
                    }
                    *end = Vec3::new(at.x as f32, ground, at.y as f32);
                }
                let [a, b] = ends;
                let pose = Transform::from_translation((a + b) / 2.0)
                    .looking_to(b - a, Vec3::Y)
                    .with_scale(Vec3::new(1.0, 1.0, a.distance(b) / FENCE_TILE as f32));
                Some(Thing { model: "fence_segment", pose })
            });
            match panel.flatten() {
                Some(panel) => run.push(panel),
                None => {
                    if run.len() >= FENCE_RUN {
                        things.append(&mut run);
                    }
                    run.clear();
                }
            }
        }
    }
}

/// A section house every few kilometres, for the men who look after the track: a
/// cottage facing the line on a level place clear of the woods, with its well.
fn section_houses(survey: &Survey, world: &World, stretch: &Stretch, things: &mut Vec<Thing>) {
    let far = stretch.from_home.0.max(stretch.from_home.1);
    if !far.is_finite() {
        return;
    }
    let last = (far / SECTION_EVERY).ceil() as u32;
    for k in 0..=last {
        for wanted in stretch.at_distance((f64::from(k) + 0.5) * SECTION_EVERY) {
            let steps = (SECTION_SEARCH / 25.0) as i32;
            let mut places: Vec<(i32, f64)> = (-steps..=steps).flat_map(|i| [(i, 1.0), (i, -1.0)]).collect();
            places.sort_by_key(|(i, side)| (i.abs(), *i < 0, *side < 0.0));
            let found = places.into_iter().find_map(|(i, side)| {
                let s = wanted + f64::from(i) * 25.0;
                if !(20.0..stretch.segment.length - 20.0).contains(&s) || stretch.structure_near(s, 30.0).is_some() {
                    return None;
                }
                let spot = stretch.spot(s);
                let out = spot.side * side;
                let at = spot.middle + out * SECTION_ASIDE;
                let mut range = (f32::INFINITY, f32::NEG_INFINITY);
                for (u, v) in [(0.0, 0.0), (-6.0, -4.0), (-6.0, 4.0), (6.0, -4.0), (6.0, 4.0), (11.0, 3.0)] {
                    let corner = at + spot.along * u + out * v;
                    let ground = world.terrain.height_at(corner.x, corner.y);
                    range = (range.0.min(ground), range.1.max(ground));
                }
                let level = range.1 - range.0 < SECTION_FLAT
                    && range.0 > 2.0
                    && (range.0 - spot.formation).abs() < SECTION_STEP
                    && (range.1 - spot.formation).abs() < SECTION_STEP;
                let clear = level && wooded(&world.terrain, at) < 0.1 && survey.is_clear(at, SECTION_ASIDE - 3.0, 12.0);
                clear.then_some((spot, out, at))
            });
            let Some((spot, out, at)) = found else { continue };
            let mut stand = |model: &'static str, at: DVec2, facing: DVec2| {
                let pose = upright(at, world.terrain.height_at(at.x, at.y), facing);
                things.push(Thing { model, pose });
            };
            stand("workers_cottage", at, -out);
            stand("well", at + spot.along * 9.0 + out * 2.0, -out);
            stand("water_trough", at + spot.along * 8.5 - out * 2.5, -out);
        }
    }
}

/// How thickly wooded the ground is at a point, 0 to 1.
pub fn wooded(terrain: &Terrain, at: DVec2) -> f32 {
    let slope = terrain.slope(at.x, at.y, 6.0);
    woods(at.x, at.y, terrain.height_at(at.x, at.y), 1.0 - 1.0 / (1.0 + slope * slope).sqrt())
}

/// The stretch of an edge that is still only a line of stakes: not reached by the rails
/// nor by the digging ahead of them.
fn unbroken(world: &World, id: EdgeId) -> Option<impl Fn(f64) -> bool> {
    let edge = world.track.edge(id)?;
    let length = edge.segment.length;
    let job = world.jobs.iter().find(|job| job.edge == id);
    let graded = job.map_or(0.0, |job| job.graded());
    let spans = job.map(|job| job.graded_stretches().to_vec()).unwrap_or_default();
    // The digging leaves a sloping face some way ahead of it.
    let ahead = 15.0;
    let (low, high) = match edge.state {
        EdgeState::Open => return None,
        EdgeState::Planned => (0.0, length),
        EdgeState::Building { from: End::A, progress } => (progress.max(graded) + ahead, length),
        EdgeState::Building { from: End::B, progress } => (0.0, length - progress.max(graded) - ahead),
    };
    Some(move |s: f64| s >= low && s <= high && spans.iter().all(|(a, b)| s < a - ahead || s > b + ahead))
}

/// Stakes down the middle of track that is planned but not dug.
fn stakes(world: &World, stretch: &Stretch) -> Vec<Thing> {
    let Some(unbroken) = unbroken(world, stretch.id) else {
        return Vec::new();
    };
    let count = (stretch.segment.length / STAKE_EVERY).round().max(1.0) as usize;
    let step = stretch.segment.length / count as f64;
    (0..count)
        .map(|i| (i as f64 + 0.5) * step)
        .filter(|s| unbroken(*s))
        .filter_map(|s| {
            let spot = stretch.spot(s);
            let ground = world.terrain.height_at(spot.middle.x, spot.middle.y);
            (ground > 0.3).then(|| Thing { model: STAKE, pose: upright(spot.middle, ground, spot.along) })
        })
        .collect()
}

/// How many of an edge's stakes stand, as a number that changes when the work moves on.
fn progress_of(world: &World, stretch: &Stretch) -> i64 {
    if stretch.open {
        return -1;
    }
    let Some(unbroken) = unbroken(world, stretch.id) else {
        return -1;
    };
    let count = (stretch.segment.length / STAKE_EVERY).round().max(1.0) as usize;
    let step = stretch.segment.length / count as f64;
    (0..count).filter(|i| unbroken((*i as f64 + 0.5) * step)).count() as i64
}

/// Keeps the edges near where the camera looks dressed for the line as it stands.
fn dress(
    mut commands: Commands,
    sim: Res<Sim>,
    rig: Res<Rig>,
    models: Res<ModelLibrary>,
    mut parts: ResMut<Parts>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut lineside: ResMut<Lineside>,
) {
    let lineside = &mut *lineside;
    if lineside.survey.stamp == 0 || lineside.insulators.is_none() {
        return;
    }
    let world = &sim.land;
    let focus = DVec2::new(f64::from(rig.focus.x), f64::from(rig.focus.z));
    let reach = if rig.distance > OUT_OF_SIGHT { -1.0 } else { (f64::from(rig.distance) * 2.0).clamp(NEAR, FAR) };

    // Undress edges that have gone, or are well behind the camera.
    let survey = &lineside.survey;
    lineside.dressed.retain(|id, dressed| {
        let keep = reach > 0.0
            && survey.stretch(*id).is_some_and(|stretch| stretch.box_distance(focus) <= reach + 300.0);
        if !keep {
            for entity in dressed.entities.drain(..) {
                commands.entity(entity).despawn();
            }
        }
        keep
    });
    if reach < 0.0 {
        return;
    }

    let has_stakes = models.manifest().get(STAKE).is_some();
    let mut wanted: Vec<(f64, &Stretch, (u64, i64))> = survey
        .stretches
        .iter()
        .filter(|stretch| stretch.open || has_stakes)
        .map(|stretch| (stretch.box_distance(focus), stretch))
        .filter(|(away, _)| *away <= reach)
        .map(|(away, stretch)| (away, stretch, (survey.stamp, progress_of(world, stretch))))
        .filter(|(_, stretch, stamp)| lineside.dressed.get(&stretch.id).is_none_or(|d| d.stamp != *stamp))
        .collect();
    wanted.sort_by(|a, b| a.0.total_cmp(&b.0));

    for (_, stretch, stamp) in wanted.into_iter().take(AT_ONCE) {
        let mut outfit = Outfit::default();
        if stretch.open {
            telegraph(survey, world, &mut lineside.poles, stretch, &mut outfit);
            furnish_open(survey, world, &lineside.untouched, stretch, &mut outfit.things);
        } else {
            outfit.things = stakes(world, stretch);
        }
        if let Some(dressed) = lineside.dressed.get_mut(&stretch.id)
            && dressed.outfit == outfit
        {
            dressed.stamp = stamp;
            continue;
        }
        // Every model it needs must have loaded, or it would come out in pieces.
        let kinds: HashSet<&str> = outfit.things.iter().map(|thing| thing.model).collect();
        let mut loaded = true;
        for kind in kinds {
            loaded &= parts.of(&mut commands, kind).is_some();
        }
        if !loaded {
            continue;
        }
        if let Some(old) = lineside.dressed.remove(&stretch.id) {
            for entity in old.entities {
                commands.entity(entity).despawn();
            }
        }
        let mut entities = Vec::new();
        for thing in &outfit.things {
            for part in parts.get(thing.model).unwrap_or_default() {
                entities.push(
                    commands
                        .spawn((
                            Mesh3d(part.mesh.clone()),
                            MeshMaterial3d(part.material.clone()),
                            thing.pose.mul_transform(part.offset),
                        ))
                        .id(),
                );
            }
        }
        let insulators = lineside.insulators.as_deref().unwrap_or_default();
        for spans in outfit.spans.chunks(SPANS_TO_A_MESH).filter(|_| !insulators.is_empty()) {
            let origin = spans[0].0.translation;
            let (mesh, bounds) = wires(spans, insulators, origin);
            entities.push(
                commands
                    .spawn((
                        Mesh3d(meshes.add(mesh)),
                        MeshMaterial3d(lineside.wire.clone()),
                        Transform::from_translation(origin),
                        bounds,
                        NotShadowCaster,
                        VisibilityRange { use_aabb: true, ..VisibilityRange::abrupt(0.0, WIRES_TO) },
                    ))
                    .id(),
            );
        }
        if let Some((first, _)) = outfit.held.first() {
            let origin = first.translation;
            let (mesh, bounds) = brackets(&outfit.held, origin);
            entities.push(
                commands
                    .spawn((
                        Mesh3d(meshes.add(mesh)),
                        MeshMaterial3d(lineside.timber.clone()),
                        Transform::from_translation(origin),
                        bounds,
                    ))
                    .id(),
            );
        }
        lineside.dressed.insert(stretch.id, Dressed { stamp, outfit, entities });
    }
}

/// The poles along an edge, and the spans of wire between them and back to the line it
/// carries on from.
fn telegraph(
    survey: &Survey,
    world: &World,
    known: &mut HashMap<EdgeId, Vec<Pole>>,
    stretch: &Stretch,
    outfit: &mut Outfit,
) {
    let mut poles_of = |stretch: &Stretch| {
        known.entry(stretch.id).or_insert_with(|| poles_along(survey, world, stretch)).clone()
    };
    let poles = poles_of(stretch);
    let mut span = |a: &Pole, b: &Pole| {
        // Always strung the way the line runs, so each wire keeps to its own insulator.
        outfit.spans.push((a.pose, b.pose));
    };
    let near_enough = |a: &Pole, b: &Pole| f64::from(a.pose.translation.distance(b.pose.translation)) < LONGEST_SPAN;
    for pair in poles.windows(2) {
        if near_enough(&pair[0], &pair[1]) && !stretch.tunnel_between(pair[0].s, pair[1].s) {
            span(&pair[0], &pair[1]);
        }
    }

    // Back towards home, over any edge too short to have a pole of its own.
    let length = stretch.segment.length;
    let near_is_a = stretch.from_home.0 <= stretch.from_home.1;
    let first = if near_is_a { poles.first() } else { poles.last() };
    if let Some(first) = first
        && !stretch.tunnel_between(if near_is_a { 0.0 } else { length }, first.s)
    {
        let mut at = stretch;
        for _ in 0..6 {
            let Some((parent, end)) = at.parent.and_then(|(id, end)| Some((survey.stretch(id)?, end))) else {
                break;
            };
            let theirs = poles_of(parent);
            let met = if end == End::A { theirs.first() } else { theirs.last() };
            let meeting = if end == End::A { 0.0 } else { parent.segment.length };
            if let Some(last) = met {
                if near_enough(first, last) && !parent.tunnel_between(meeting, last.s) {
                    span(last, first);
                }
                break;
            }
            if parent.tunnel_between(0.0, parent.segment.length) {
                break;
            }
            at = parent;
        }
    }

    for pole in &poles {
        outfit.things.push(Thing { model: POLE, pose: pole.pose });
        if pole.held {
            // To the middle of the track from a pole that faces along the line.
            outfit.held.push((pole.pose, inward(stretch, pole.s)));
        }
    }
}

/// From a pole held out from a trestle towards the middle of the track.
fn inward(stretch: &Stretch, s: f64) -> Vec3 {
    flat(stretch.spot(s).side)
}

/// A mesh bounded by its points, which are relative to where it is drawn.
fn bounds_of(points: &[[f32; 3]]) -> Aabb {
    let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    for p in points {
        low = low.min(Vec3::from_array(*p));
        high = high.max(Vec3::from_array(*p));
    }
    Aabb::from_min_max(low, high)
}

/// Wires hanging between pairs of poles, as one mesh of lines.
fn wires(spans: &[(Transform, Transform)], insulators: &[Vec3], origin: Vec3) -> (Mesh, Aabb) {
    let mut points: Vec<[f32; 3]> = Vec::with_capacity(spans.len() * insulators.len() * WIRE_PIECES * 2);
    for (from, to) in spans {
        for rest in insulators {
            let (a, b) = (from.transform_point(*rest) - origin, to.transform_point(*rest) - origin);
            let sag = (SAG * (a.distance(b) / POLE_SPACING as f32).powi(2)).min(MOST_SAG);
            let at = |i: usize| {
                let t = i as f32 / WIRE_PIECES as f32;
                (a.lerp(b, t) - Vec3::Y * sag * 4.0 * t * (1.0 - t)).to_array()
            };
            for i in 0..WIRE_PIECES {
                points.extend([at(i), at(i + 1)]);
            }
        }
    }
    let bounds = bounds_of(&points);
    let normals = vec![[0.0, 1.0, 0.0]; points.len()];
    let mesh = Mesh::new(PrimitiveTopology::LineList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, points)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    (mesh, bounds)
}

/// Two timbers from under the deck out to each pole held beside a trestle.
fn brackets(held: &[(Transform, Vec3)], origin: Vec3) -> (Mesh, Aabb) {
    const HALF: f32 = 0.09;
    let (mut points, mut normals) = (Vec::new(), Vec::new());
    for (pose, inward) in held {
        let along = Vec3::new(-inward.z, 0.0, inward.x);
        let foot = pose.translation - origin;
        for up in [TRESTLE_DROP + 0.02, 0.15] {
            let middle = foot + Vec3::Y * up + *inward * 0.6;
            let axes = [*inward * 0.8, Vec3::Y * HALF, along * HALF];
            for (i, sign) in [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0), (2, 1.0), (2, -1.0)] {
                let out = axes[i] * sign;
                let (u, v) = (axes[(i + 1) % 3], axes[(i + 2) % 3]);
                let normal = out.normalize();
                let mut corners = [middle + out - u - v, middle + out + u - v, middle + out + u + v, middle + out - u + v];
                // Wound to face outwards.
                if (corners[1] - corners[0]).cross(corners[2] - corners[0]).dot(normal) < 0.0 {
                    corners.reverse();
                }
                for k in [0, 1, 2, 0, 2, 3] {
                    points.push(corners[k].to_array());
                    normals.push(normal.to_array());
                }
            }
        }
    }
    let bounds = bounds_of(&points);
    let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, points)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    (mesh, bounds)
}

/// Whether a cell of ground has been dug, filled or tipped on.
pub fn is_worked(terrain: &Terrain, at: DVec2) -> bool {
    let cell = f64::from(CELL);
    terrain.is_disturbed((at.x / cell).round() as i32, (at.y / cell).round() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use logistically_core::{GameTime, Span};

    /// A line a few kilometres long out of one end of the starting track, all open.
    fn built() -> World {
        let mut world = World::new(1870, 1870);
        let mut anchor = world.anchors()[0].anchor;
        for (ahead, aside) in [(700.0, 0.0), (650.0, 220.0), (800.0, -150.0), (700.0, -320.0)] {
            let point = world.anchors().into_iter().find(|a| a.anchor == anchor).unwrap();
            let forward = direction(point.heading);
            let target = point.position + forward * ahead + DVec2::new(-forward.y, forward.x) * aside;
            let proposal = world.propose(anchor, target, 0.0).unwrap();
            let Some((_, next)) = world.commit(anchor, &proposal) else { panic!("{:?}", proposal.problems) };
            anchor = next;
        }
        for day in 1..400 {
            world.advance(GameTime(0) + Span::days(day));
            world.company.spoil = 0.0;
            if world.track.edges().all(|(_, e)| e.is_open()) {
                return world;
            }
        }
        panic!("the line was not finished");
    }

    fn all_poles(survey: &Survey, world: &World) -> Vec<Pole> {
        survey.stretches.iter().filter(|s| s.open).flat_map(|s| poles_along(survey, world, s)).collect()
    }

    #[test]
    fn poles_stand_clear_of_every_track_and_on_the_ground() {
        let world = built();
        let survey = Survey::line(&world);
        let poles = all_poles(&survey, &world);
        assert!(poles.len() > 30, "{}", poles.len());
        for pole in poles.iter().filter(|p| !p.held) {
            let at = DVec2::new(f64::from(pole.pose.translation.x), f64::from(pole.pose.translation.z));
            for stretch in &survey.stretches {
                assert!(stretch.distance(at) > POLE_CLEAR - 0.1);
            }
            assert!((world.terrain.height_at(at.x, at.y) - pole.pose.translation.y).abs() < 0.1);
        }
    }

    #[test]
    fn the_telegraph_keeps_to_one_side_and_posts_measure_from_home() {
        let world = built();
        let survey = Survey::line(&world);
        for stretch in &survey.stretches {
            if let Some((id, end)) = stretch.parent {
                let parent = survey.stretch(id).unwrap();
                let there = if end == End::A { 0.0 } else { parent.segment.length };
                let here = if stretch.from_home.0 <= stretch.from_home.1 { 0.0 } else { stretch.segment.length };
                assert!(stretch.spot(here).along.dot(parent.spot(there).along) > 0.99);
                assert!((stretch.metres_from_home(here) - parent.metres_from_home(there)).abs() < 1e-6);
            }
        }
        let mut posts = Vec::new();
        for stretch in &survey.stretches {
            distance_posts(&survey, &world, stretch, &mut posts);
        }
        assert!(!posts.is_empty());
    }

    #[test]
    fn splitting_an_edge_changes_neither_its_side_nor_its_distances() {
        let mut world = built();
        let before = Survey::line(&world);
        let (id, at, spot, metres) = {
            let stretch = before.stretches.iter().max_by(|a, b| a.segment.length.total_cmp(&b.segment.length)).unwrap();
            let s = (1..20)
                .map(|k| f64::from(k) * stretch.segment.length / 20.0)
                .find(|s| stretch.structure_near(*s, 30.0).is_none())
                .unwrap();
            (stretch.id, s, stretch.spot(s + 20.0), stretch.metres_from_home(s + 20.0))
        };
        let (_, second, _) = world.split_edge(id, at).unwrap();
        let after = Survey::line(&world);
        let stretch = after.stretch(second).unwrap();
        assert!(stretch.spot(20.0).side.distance(spot.side) < 1e-6);
        assert!((stretch.metres_from_home(20.0) - metres).abs() < 1e-6);
    }

    #[test]
    fn planned_track_is_staked_and_has_no_telegraph() {
        let mut world = built();
        let end = world.anchors().last().copied().unwrap();
        let target = end.position + direction(end.heading) * 300.0;
        let proposal = world.propose(end.anchor, target, 0.0);
        let Some((id, _)) = proposal.and_then(|p| world.commit(end.anchor, &p)) else {
            return;
        };
        let survey = Survey::line(&world);
        let stretch = survey.stretch(id).unwrap();
        assert!(!stretch.open);
        assert!(stakes(&world, stretch).len() >= 5);
    }

    #[test]
    fn wires_meet_the_insulators_and_hang_between() {
        let a = Transform::from_xyz(0.0, 10.0, 0.0);
        let b = Transform::from_xyz(0.0, 12.0, -50.0);
        let rest = Vec3::new(0.3, 6.18, -0.16);
        let (_, bounds) = wires(&[(a, b)], &[rest], Vec3::ZERO);
        let (low, high) = (bounds.min(), bounds.max());
        assert!((high.y - 18.18).abs() < 1e-3);
        assert!(low.y < 16.18 && low.y > 15.3);
        assert!((low.z + 50.16).abs() < 1e-3 && (high.z + 0.16).abs() < 1e-3);
    }

    #[test]
    fn the_telegraph_stops_at_a_tunnel_and_is_carried_over_a_trestle() {
        // Down into the ground and up again, then up on a bank and over.
        for (lifts, kind) in
            [([-22.0, -32.0, -32.0, -10.0], StructureKind::Tunnel), ([20.0, 20.0, 0.0, 0.0], StructureKind::Trestle)]
        {
            let mut world = World::new(1870, 1870);
            world.company.funds = logistically_core::Money::dollars(1e9);
            // Bore wherever it is at all deep: the ground near home is gentle.
            world.rules.tunnel_below = 7.0;
            let mut anchor = world.anchors()[0].anchor;
            for lift in lifts {
                let point = world.anchors().into_iter().find(|a| a.anchor == anchor).unwrap();
                let target = point.position + direction(point.heading) * 800.0;
                let proposal = world.propose(anchor, target, lift).unwrap();
                let Some((_, next)) = world.commit(anchor, &proposal) else { break };
                anchor = next;
            }
            for day in 1..3000 {
                world.advance(GameTime(0) + Span::days(day));
                world.company.spoil = 0.0;
                if world.track.edges().all(|(_, e)| e.is_open()) {
                    break;
                }
            }
            let survey = Survey::line(&world);
            let mut known = HashMap::default();
            let (mut met, mut spans, mut held) = (0, 0, 0);
            for stretch in survey.stretches.iter().filter(|s| s.open) {
                met += stretch.structures.iter().filter(|st| st.kind == kind).count();
                for pole in poles_along(&survey, &world, stretch) {
                    assert_ne!(stretch.structure_near(pole.s, 0.0), Some(StructureKind::Tunnel));
                    held += usize::from(pole.held);
                }
                let mut outfit = Outfit::default();
                telegraph(&survey, &world, &mut known, stretch, &mut outfit);
                spans += outfit.spans.len();
                for (a, b) in &outfit.spans {
                    let middle = (a.translation + b.translation) / 2.0;
                    let at = DVec2::new(f64::from(middle.x), f64::from(middle.z));
                    let under = world.terrain.height_at(at.x, at.y) - middle.y;
                    assert!(under < 1.5, "a wire runs {under} m below ground");
                }
            }
            assert!(met > 0, "no {kind:?} was built");
            let (all, open) = (world.track.edges().count(), survey.stretches.iter().filter(|s| s.open).count());
            assert_eq!(open, all, "{kind:?}: the line is not all built");
            // All of the line but its tunnels, give or take a span at each mouth and end.
            let bored = |s: &Stretch| {
                let tunnels = s.structures.iter().filter(|st| st.kind == StructureKind::Tunnel);
                tunnels.map(|st| st.to - st.from).sum::<f64>()
            };
            let wired: f64 = survey.stretches.iter().map(|s| s.segment.length - bored(s)).sum();
            let short = wired / POLE_SPACING - spans as f64;
            assert!(short < 3.0 + 2.0 * met as f64, "{kind:?}: {spans} spans on {wired} m, {met} structures");
            assert_eq!(held > 0, kind == StructureKind::Trestle);
        }
    }
}
