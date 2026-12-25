//! Drawing the line: ballast, sleepers and rails for track that exists, and marks for
//! what is only planned.
use crate::{camera::Rig, inspect::Selection, palette, projects::Desk, sim::Sim, tool::Tool, ui::Pick};
use bevy::{
    asset::RenderAssetUsages,
    camera::primitives::Aabb,
    mesh::{Indices, PrimitiveTopology},
    platform::collections::HashMap,
    prelude::*,
};
use logistically_land::{EdgeId, EdgeState, End, Segment, Structure, StructureKind, World};

/// Standard gauge, between the inside faces of the rails.
const GAUGE: f32 = 1.435;
const RAIL_WIDTH: f32 = 0.07;
const BALLAST_TOP: f32 = 0.20;
const SLEEPER_SPACING: f64 = 0.8;
/// Metres between the points at which a planned line is measured against the ground.
const PLAN_STEP: f64 = 12.0;
/// Of every this many points on a bank, a share is marked as fill to be brought in.
const STRIPE: usize = 10;
/// How far from the centreline the dashed lines beside a plan run: at least so many
/// metres, and more the farther off the camera is, so that they can be told apart. Their
/// dashes grow likewise.
const GUIDE: f64 = 8.0;
const GUIDE_FAR: f64 = 0.007;
const DASH: f64 = 14.0;
const DASH_FAR: f64 = 0.02;
/// An edge under construction is redrawn each time its railhead has moved this far.
const REDRAW_EVERY: f64 = 5.0;

struct Drawn {
    entity: Entity,
    built: (f64, f64),
}

#[derive(Resource)]
struct TrackView {
    edges: HashMap<EdgeId, Drawn>,
    material: Handle<StandardMaterial>,
}

pub struct TrackViewPlugin;

impl Plugin for TrackViewPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup)
            .add_systems(crate::sim::Replaced, forget)
            .add_systems(Update, (redraw, mark_plans, mark_drafts).after(crate::sim::tick));
    }
}

fn setup(
    mut commands: Commands,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut gizmos: ResMut<GizmoConfigStore>,
) {
    let material = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.85,
        cull_mode: None,
        ..default()
    });
    commands.insert_resource(TrackView {
        edges: HashMap::default(),
        material,
    });
    // Plans and survey lines are drawn over the ground, even where they run beneath it.
    let (config, _) = gizmos.config_mut::<DefaultGizmoConfigGroup>();
    config.line.width = 3.0;
    config.depth_bias = -1.0;
}

/// The world has been replaced: its track goes.
fn forget(mut commands: Commands, mut view: ResMut<TrackView>) {
    for (_, drawn) in view.edges.drain() {
        commands.entity(drawn.entity).despawn();
    }
}

fn redraw(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut view: ResMut<TrackView>,
    sim: Res<Sim>,
) {
    let view = &mut *view;
    let track = &sim.land.track;
    view.edges.retain(|id, drawn| {
        let keep = track.edge(*id).is_some_and(|e| e.built().is_some());
        if !keep {
            commands.entity(drawn.entity).despawn();
        }
        keep
    });
    for (id, edge) in track.edges() {
        let Some(built) = edge.built() else {
            continue;
        };
        let length = built.1 - built.0;
        if let Some(drawn) = view.edges.get(&id) {
            let was = drawn.built.1 - drawn.built.0;
            let finished = edge.is_open() && was < edge.segment.length;
            if !finished && length - was < REDRAW_EVERY {
                continue;
            }
        }
        let (mesh, bounds) = build(&edge.segment, built.0, built.1);
        let mesh = Mesh3d(meshes.add(mesh));
        match view.edges.get_mut(&id) {
            Some(drawn) => {
                commands.entity(drawn.entity).insert((mesh, bounds));
                drawn.built = built;
            }
            None => {
                let start = edge.segment.start;
                let entity = commands
                    .spawn((
                        mesh,
                        MeshMaterial3d(view.material.clone()),
                        Transform::from_xyz(start.x as f32, 0.0, start.y as f32),
                        bounds,
                    ))
                    .id();
                view.edges.insert(id, Drawn { entity, built });
            }
        }
    }
}

/// A ring on the ground, drawn as a line.
pub fn ring(gizmos: &mut Gizmos, centre: Vec3, radius: f32, colour: Color) {
    let points = (0..=24).map(|i| {
        let angle = std::f32::consts::TAU * i as f32 / 24.0;
        centre + Vec3::new(angle.cos() * radius, 0.0, angle.sin() * radius)
    });
    gizmos.linestrip(points, colour);
}

/// Points along the centreline of a stretch of a segment, a little above formation.
pub fn centreline(segment: &Segment, from: f64, to: f64) -> impl Iterator<Item = Vec3> + '_ {
    segment.stations(from, to, 20.0).into_iter().map(|s| {
        let p = segment.point(s);
        Vec3::new(p.x as f32, segment.height_at(s) + 0.8, p.y as f32)
    })
}

/// A surveyed line, coloured by whether it cuts, fills, runs on the level or is carried
/// on a trestle or through a tunnel, with a post from the ground to the formation every so
/// often. `brought` is the share of its fill that has to be brought in: that share of
/// each bank is striped in a colour of its own.
pub fn profile_line(gizmos: &mut Gizmos, world: &World, segment: &Segment, structures: &[Structure], brought: f32) {
    let striped = if brought > 0.0 { ((brought * STRIPE as f32).round() as usize).max(1) } else { 0 };
    let mut on_bank = 0;
    let mut coloured = Vec::new();
    for (i, s) in segment.stations(0.0, segment.length, PLAN_STEP).into_iter().enumerate() {
        let p = segment.point(s);
        let level = segment.height_at(s);
        let ground = world.terrain.height_at(p.x, p.y);
        let over = ground - level;
        let on = structures.iter().find(|st| st.from <= s && s <= st.to).map(|st| st.kind);
        let colour = if on == Some(StructureKind::Trestle) {
            palette::TRESTLE
        } else if on == Some(StructureKind::Tunnel) {
            palette::TUNNEL
        } else if over > 0.75 {
            palette::CUT
        } else if over < -0.75 {
            on_bank += 1;
            if (on_bank - 1) % STRIPE < striped { palette::BROUGHT } else { palette::FILL }
        } else {
            palette::LEVEL
        };
        let at = Vec3::new(p.x as f32, level + 0.8, p.y as f32);
        coloured.push((at, colour));
        if i % 4 == 0 && over.abs() > 0.75 && on != Some(StructureKind::Tunnel) {
            gizmos.line(at, at.with_y(ground), colour.with_alpha(0.6));
        }
    }
    gizmos.linestrip_gradient(coloured);
}

/// Marks track that is only planned: its profile, a dashed line down each side that track
/// on order does not have, and the joints of the plan whose panel is open.
fn mark_drafts(
    mut gizmos: Gizmos,
    sim: Res<Sim>,
    desk: Res<Desk>,
    selection: Res<Selection>,
    tool: Res<Tool>,
    rig: Res<Rig>,
) {
    let world = &sim.land;
    let far = f64::from(rig.distance);
    let (aside, dash) = (GUIDE.max(far * GUIDE_FAR), DASH.max(far * DASH_FAR));
    for job in world.jobs.iter().filter(|job| !job.is_ordered()) {
        let Some(edge) = world.track.edge(job.edge) else { continue };
        let segment = &edge.segment;
        profile_line(&mut gizmos, world, segment, &edge.structures, desk.brought(job.edge));
        let open = selection.pick.is_some_and(|pick| job.project().is_some_and(|id| pick == Pick::Project(id)));
        let colour = palette::DRAFT.with_alpha(if open { 1.0 } else { 0.5 });
        let beside = |s: f64, side: f64| {
            let (p, heading) = (segment.point(s), segment.heading_at(s));
            Vec3::new(
                (p.x - heading.sin() * aside * side) as f32,
                segment.height_at(s) + 0.8,
                (p.y + heading.cos() * aside * side) as f32,
            )
        };
        let mut s = 0.0;
        while s < segment.length {
            let to = (s + dash).min(segment.length);
            for side in [-1.0, 1.0] {
                gizmos.line(beside(s, side), beside(to, side), colour);
            }
            s += dash * 2.0;
        }
    }
    let Some(Pick::Project(id)) = selection.pick else { return };
    let size = (rig.distance * 0.01).clamp(5.0, 400.0);
    for (node, _) in crate::projects::joints(world, id) {
        let Some(at) = world.track.node(node) else { continue };
        let centre = Vec3::new(at.position.x as f32, at.height + 1.0, at.position.y as f32);
        if tool.joint == Some(node) {
            ring(&mut gizmos, centre, size * 1.2, palette::SELECTED);
            ring(&mut gizmos, centre, size * 1.6, palette::SELECTED);
            gizmos.line(centre, centre + Vec3::Y * size * 5.0, palette::SELECTED);
        } else {
            ring(&mut gizmos, centre, size, palette::DRAFT);
        }
    }
}

/// Marks the parts of the line that are ordered but not built, and each railhead.
fn mark_plans(mut gizmos: Gizmos, sim: Res<Sim>) {
    let planned: Vec<EdgeId> = sim.land.jobs.iter().filter(|job| !job.is_ordered()).map(|job| job.edge).collect();
    for (id, edge) in sim.land.track.edges() {
        if planned.contains(&id) {
            continue;
        }
        let length = edge.segment.length;
        let unbuilt = match edge.state {
            EdgeState::Open => continue,
            EdgeState::Planned => (0.0, length),
            EdgeState::Building { from: End::A, progress } => (progress, length),
            EdgeState::Building { from: End::B, progress } => (0.0, length - progress),
        };
        gizmos.linestrip(centreline(&edge.segment, unbuilt.0, unbuilt.1), palette::PLAN);
        if let EdgeState::Building { from, .. } = edge.state {
            let face = if from == End::A { unbuilt.0 } else { unbuilt.1 };
            let p = edge.segment.point(face);
            let at = Vec3::new(p.x as f32, edge.segment.height_at(face) + 1.0, p.y as f32);
            ring(&mut gizmos, at, 9.0, palette::RAILHEAD);
            ring(&mut gizmos, at, 5.0, palette::RAILHEAD);
        }
    }
}

/// Collects the triangles of one edge's track.
#[derive(Default)]
struct Builder {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colours: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

/// A cross-section of the track at one place along it.
#[derive(Clone, Copy)]
struct Frame {
    /// The centreline at formation level, relative to the mesh's origin.
    centre: Vec3,
    /// Along the track, and across it.
    along: Vec3,
    across: Vec3,
}

impl Frame {
    fn at(&self, across: f32, up: f32) -> Vec3 {
        self.centre + self.across * across + Vec3::Y * up
    }
}

impl Builder {
    fn vertex(&mut self, position: Vec3, normal: Vec3, colour: [f32; 3]) -> u32 {
        self.positions.push(position.to_array());
        self.normals.push(normal.to_array());
        self.colours.push(palette::linear(colour));
        self.positions.len() as u32 - 1
    }

    fn quad(&mut self, corners: [Vec3; 4], normal: Vec3, colour: [f32; 3]) {
        let [a, b, c, d] = corners.map(|p| self.vertex(p, normal, colour));
        self.indices.extend_from_slice(&[a, b, c, a, c, d]);
    }

    /// A ribbon running the length of the track between two points of its cross-section.
    fn ribbon(
        &mut self,
        frames: &[Frame],
        from: (f32, f32),
        to: (f32, f32),
        normal: (f32, f32),
        colour: [f32; 3],
    ) {
        let mut last = None;
        for frame in frames {
            let n = (frame.across * normal.0 + Vec3::Y * normal.1).normalize();
            let a = self.vertex(frame.at(from.0, from.1), n, colour);
            let b = self.vertex(frame.at(to.0, to.1), n, colour);
            if let Some((pa, pb)) = last {
                self.indices.extend_from_slice(&[pa, pb, a, a, pb, b]);
            }
            last = Some((a, b));
        }
    }
}

fn frame(segment: &Segment, s: f64) -> Frame {
    let p = segment.point(s) - segment.start;
    let heading = segment.heading_at(s);
    let along = Vec3::new(heading.cos() as f32, segment.grade() as f32, heading.sin() as f32)
        .normalize();
    let across = Vec3::new(-(heading.sin() as f32), 0.0, heading.cos() as f32);
    Frame {
        centre: Vec3::new(p.x as f32, segment.height_at(s), p.y as f32),
        along,
        across,
    }
}

/// The track for the stretch of `segment` between two distances along it, relative to
/// the segment's start.
fn build(segment: &Segment, from: f64, to: f64) -> (Mesh, Aabb) {
    let mut b = Builder::default();
    let frames: Vec<Frame> = segment
        .stations(from, to, 6.0)
        .into_iter()
        .map(|s| frame(segment, s))
        .collect();

    // Ballast: two shoulders and a flat top.
    let (foot, crown) = (2.7, 1.55);
    b.ribbon(&frames, (-foot, 0.02), (-crown, BALLAST_TOP), (-0.4, 1.0), palette::BALLAST);
    b.ribbon(&frames, (-crown, BALLAST_TOP), (crown, BALLAST_TOP), (0.0, 1.0), palette::BALLAST);
    b.ribbon(&frames, (crown, BALLAST_TOP), (foot, 0.02), (0.4, 1.0), palette::BALLAST);

    // Sleepers, bedded in the ballast.
    let (half_long, half_wide, top) = (1.3, 0.11, BALLAST_TOP + 0.07);
    let count = ((to - from) / SLEEPER_SPACING).floor() as usize;
    for i in 0..=count {
        let f = frame(segment, from + SLEEPER_SPACING * (i as f64 + 0.5).min((to - from) / SLEEPER_SPACING));
        let corner = |across: f32, along: f32, up: f32| f.at(across, up) + f.along * along;
        b.quad(
            [
                corner(-half_long, -half_wide, top),
                corner(half_long, -half_wide, top),
                corner(half_long, half_wide, top),
                corner(-half_long, half_wide, top),
            ],
            Vec3::Y,
            palette::SLEEPER,
        );
        for side in [-1.0, 1.0] {
            b.quad(
                [
                    corner(-half_long, side * half_wide, top),
                    corner(half_long, side * half_wide, top),
                    corner(half_long, side * half_wide, BALLAST_TOP),
                    corner(-half_long, side * half_wide, BALLAST_TOP),
                ],
                f.along * side,
                palette::SLEEPER,
            );
        }
    }

    // Rails.
    let (foot, head) = (top, top + 0.15);
    for side in [-1.0, 1.0] {
        let inner = side * GAUGE / 2.0;
        let outer = inner + side * RAIL_WIDTH;
        b.ribbon(&frames, (inner, head), (outer, head), (0.0, 1.0), palette::RAIL_TOP);
        b.ribbon(&frames, (inner, foot), (inner, head), (-side, 0.0), palette::RAIL);
        b.ribbon(&frames, (outer, foot), (outer, head), (side, 0.0), palette::RAIL);
    }

    let (mut low, mut high) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    for p in &b.positions {
        low = low.min(Vec3::from_array(*p));
        high = high.max(Vec3::from_array(*p));
    }
    let bounds = Aabb::from_min_max(low, high);
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, b.positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, b.normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, b.colours)
    .with_inserted_indices(Indices::U32(b.indices));
    (mesh, bounds)
}
