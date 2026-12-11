//! Drawing the line: ballast, sleepers and rails for track that exists, and marks for
//! what is only planned.
use crate::{palette, sim::Sim};
use bevy::{
    asset::RenderAssetUsages,
    camera::primitives::Aabb,
    mesh::{Indices, PrimitiveTopology},
    platform::collections::HashMap,
    prelude::*,
};
use ttudx_land::{EdgeId, EdgeState, End, Segment};

/// Standard gauge, between the inside faces of the rails.
const GAUGE: f32 = 1.435;
const RAIL_WIDTH: f32 = 0.07;
const BALLAST_TOP: f32 = 0.45;
/// Height of the running surface above the formation.
pub const RAIL_TOP: f32 = BALLAST_TOP + 0.07 + 0.15;
const SLEEPER_SPACING: f64 = 0.8;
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
            .add_systems(Update, (redraw, mark_plans).after(crate::sim::tick));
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

fn redraw(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut view: ResMut<TrackView>,
    sim: Res<Sim>,
) {
    let view = &mut *view;
    let track = &sim.world.track;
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

/// Marks the parts of the line that are ordered but not built, and each railhead.
fn mark_plans(mut gizmos: Gizmos, sim: Res<Sim>) {
    for (_, edge) in sim.world.track.edges() {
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
