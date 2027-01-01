//! What drawing trees and rocks and drawing the small stuff round them have in common:
//! the models, made ready to be drawn by the ten thousand, and where nothing may stand.
//!
//! A scenery model is several meshes, one for each of its flat colours. Drawn as they
//! are, a wood would be three or four entities a tree. [`Stock`] melts each model into
//! one mesh with its colours painted on the vertices, all sharing one material, so a
//! tree is one entity and every copy goes to the graphics card together. The same step
//! makes a few shades of each, so that no two neighbours need match.
use crate::{camera::Rig, sim::Sim};
use bevy::{
    asset::RenderAssetUsages,
    camera::primitives::{Aabb, MeshAabb},
    math::DVec2,
    mesh::Indices,
    platform::collections::{HashMap, HashSet},
    prelude::*,
    render::render_resource::PrimitiveTopology,
};
use logistically_assets::{MISSING_COLOUR, ModelLibrary, Part, Parts};
use logistically_land::{CELL, Square, Terrain, square_of};
use std::sync::Arc;

/// Grass and bushes stand no nearer than this to the middle of track, in metres. Trees
/// and rocks have no such rule here: the simulation clears the way for a line, stage by
/// stage as the gangs come to it, and until they do a tree stands where track is planned.
const LOW_CLEAR_OF_TRACK: f64 = 8.0;
/// Side of the cells that record where things may not stand, in metres.
const CLEAR_CELL: f64 = 4.0;
/// Track further than this from where the camera looks is not looked at, and the ground
/// is gone over again once the camera has moved a good part of the way there. Metres.
pub const CLEAR_WITHIN: f64 = 4_500.0;
const CLEAR_AGAIN_AFTER: f64 = 1_200.0;
/// Seconds between looks for new track, plots and yards.
const LOOK_EVERY: f32 = 1.0;
/// What the shades of a model multiply its colours by: as made, sunburnt, cool, dark.
pub const SHADES: [[f32; 3]; 4] = [[1.0, 1.0, 1.0], [1.12, 1.04, 0.86], [0.86, 0.98, 0.96], [0.80, 0.84, 0.80]];
/// How dark the foot of a model is painted beside its top, as if the light had to find
/// its way down through the leaves.
const FOOT_LIGHT: f32 = 0.62;
/// How far leaves have their light evened out toward the sky's. Leaves let light through;
/// lit as if they were stone, the side of a bush away from the sun is black.
const LEAF_GLOW: f32 = 0.35;

/// How the names of models end that are only ever melted into the woods far off
/// (`cover_view.rs`), and never drawn by themselves.
const FAR: &str = "_far";

/// One copy of a model, ready to spawn.
#[derive(Clone)]
pub struct Baked {
    pub mesh: Handle<Mesh>,
    /// Given with the mesh so that the engine need not measure every copy.
    pub aabb: Aabb,
}

/// The shape of a model before it becomes a mesh for the graphics card, so that several
/// can be put together into one.
#[derive(Clone, Default)]
pub struct Shape {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub colours: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
}

impl Shape {
    /// Adds a copy of another shape, moved, its colours multiplied by `tint`.
    pub fn add(&mut self, other: &Shape, place: Transform, tint: [f32; 3]) {
        let first = self.positions.len() as u32;
        self.positions.extend(other.positions.iter().map(|p| place.transform_point(*p)));
        self.normals.extend(other.normals.iter().map(|n| (place.rotation * *n).normalize_or(Vec3::Y)));
        self.colours.extend(
            other.colours.iter().map(|c| [c[0] * tint[0], c[1] * tint[1], c[2] * tint[2], c[3]]),
        );
        self.indices.extend(other.indices.iter().map(|i| i + first));
    }

    /// Paints it darker toward the ground.
    fn darken_foot(&mut self) {
        let top = self.positions.iter().fold(0.1f32, |top, p| top.max(p.y));
        for (p, c) in self.positions.iter().zip(&mut self.colours) {
            let light = FOOT_LIGHT + (1.0 - FOOT_LIGHT) * (p.y / (0.7 * top)).clamp(0.0, 1.0);
            for channel in &mut c[..3] {
                *channel *= light;
            }
        }
    }

    /// Turns its normals toward the sky. Blades of grass lit by which way each one faces
    /// glitter; lit like the ground they stand on, they belong to it.
    pub fn face_up(&mut self, share: f32) {
        for n in &mut self.normals {
            *n = n.lerp(Vec3::Y, share).normalize_or(Vec3::Y);
        }
    }

    pub fn bake(self, meshes: &mut Assets<Mesh>) -> Option<Baked> {
        let (mesh, aabb) = self.into_mesh(RenderAssetUsages::default())?;
        Some(Baked { mesh: meshes.add(mesh), aabb })
    }

    /// The mesh of it, and how much room it takes. Nothing, if there is nothing in it.
    pub fn into_mesh(self, kept: RenderAssetUsages) -> Option<(Mesh, Aabb)> {
        if self.positions.is_empty() {
            return None;
        }
        let mesh = Mesh::new(PrimitiveTopology::TriangleList, kept)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colours)
            .with_inserted_indices(Indices::U32(self.indices));
        let aabb = mesh.get_aabb()?;
        Some((mesh, aabb))
    }
}

/// Every scenery model the game has, by key.
#[derive(Resource, Default)]
pub struct Stock {
    /// Models asked for and not yet either ready or known to be missing.
    awaited: Vec<String>,
    shapes: HashMap<String, Shape>,
    shades: HashMap<String, Vec<Baked>>,
    pub material: Handle<StandardMaterial>,
    /// For growth whose light has been evened out with [`Shape::face_up`]: both sides of a
    /// blade are lit alike, where `material` would light the back from below.
    pub soft: Handle<StandardMaterial>,
}

impl Stock {
    /// Asks for models. Those the manifest does not have are simply never there.
    pub fn want(&mut self, keys: impl IntoIterator<Item = String>) {
        self.awaited.extend(keys);
    }

    /// Whether everything asked for has either arrived or been given up.
    pub fn is_settled(&self) -> bool {
        self.awaited.is_empty()
    }

    pub fn has(&self, key: &str) -> bool {
        self.shapes.contains_key(key)
    }

    pub fn shape(&self, key: &str) -> Option<&Shape> {
        self.shapes.get(key)
    }

    /// A model in all its shades. A model only ever seen from far off has none: see [`FAR`].
    pub fn shades(&self, key: &str) -> Option<&[Baked]> {
        self.shades.get(key).map(Vec::as_slice)
    }
}

/// Which of so many shades a number from 0 to 1 picks. The first is the commonest.
pub fn shade_of(pick: f32, shades: usize) -> usize {
    ((pick * (shades as f32 + 1.0)) as usize).saturating_sub(1).min(shades.saturating_sub(1))
}

/// Ground nothing is drawn standing on: plots and yards, and for the small stuff along
/// track as well.
#[derive(Resource, Default)]
pub struct Clear {
    /// Shared with the threads that work out what stands in a wood.
    tall: Yards,
    low: HashSet<(i32, i32)>,
    /// What it was worked out for: how much track, how many plots and sites, and where
    /// the camera was looking.
    made_for: Option<(usize, usize, usize, DVec2)>,
    /// What there is of `tall` in each square of ground: a number that changes with it.
    looks: HashMap<Square, u64>,
    /// Goes up by one each time it is worked out.
    pub version: u32,
    next_look: f32,
}

/// The plots, yards and streets where no untouched tree or rock is drawn, for anybody to
/// look up in.
#[derive(Clone, Default)]
pub struct Yards(Arc<HashSet<(i32, i32)>>);

impl Yards {
    /// Whether an untouched tree or rock reaching `radius` metres round it may be drawn
    /// at a point.
    pub fn may_stand(&self, terrain: &Terrain, at: DVec2, radius: f64) -> bool {
        round(at, radius).all(|p| !self.0.contains(&clear_cell(p)) && !is_worked(terrain, p))
    }
}

fn clear_cell(at: DVec2) -> (i32, i32) {
    ((at.x / CLEAR_CELL).floor() as i32, (at.y / CLEAR_CELL).floor() as i32)
}

/// Whether the railway has dug or filled the ground at a point.
fn is_worked(terrain: &Terrain, at: DVec2) -> bool {
    let cell = f64::from(CELL);
    terrain.is_disturbed((at.x / cell).round() as i32, (at.y / cell).round() as i32)
}

impl Clear {
    /// Where no tree or rock is drawn.
    pub fn yards(&self) -> &Yards {
        &self.tall
    }

    /// Where the camera looked when it was worked out.
    pub fn middle(&self) -> DVec2 {
        self.made_for.map_or(DVec2::ZERO, |(.., middle)| middle)
    }

    /// The squares of ground with any yards in them, each with a number that changes when
    /// they do. Only those near where the camera looks are known: see [`CLEAR_WITHIN`].
    pub fn looks(&self) -> &HashMap<Square, u64> {
        &self.looks
    }

    /// Whether grass, bushes or stones reaching `radius` metres round them may be drawn at a
    /// point. They are not drawn in the bed of a river either.
    pub fn low_may_stand(&self, terrain: &Terrain, at: DVec2, radius: f64) -> bool {
        round(at, radius).all(|p| !self.low.contains(&clear_cell(p)) && !is_worked(terrain, p) && terrain.water_at(p.x, p.y).is_none())
    }
}

/// A point, and four round it if it stands for something with any breadth.
fn round(at: DVec2, radius: f64) -> impl Iterator<Item = DVec2> {
    let sides = [DVec2::ZERO, DVec2::X, DVec2::NEG_X, DVec2::Y, DVec2::NEG_Y];
    sides.into_iter().take(if radius > 0.5 { 5 } else { 1 }).map(move |side| at + side * radius)
}

/// A number from 0 to 1 that depends only on what it is given.
pub fn chance(a: i32, b: i32, salt: u32) -> f32 {
    let mut h = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA77) ^ salt.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// Which way is up from the ground at a point, measured over `span` metres each way.
pub fn ground_up(terrain: &Terrain, at: DVec2, span: f64) -> Vec3 {
    let h = |dx: f64, dz: f64| terrain.height_at(at.x + dx, at.y + dz);
    let run = 2.0 * span as f32;
    Vec3::new(h(-span, 0.0) - h(span, 0.0), run, h(0.0, -span) - h(0.0, span)).normalize_or(Vec3::Y)
}

/// Turned by `yaw` about the vertical, then leaned `share` of the way from upright to
/// square with the ground.
pub fn leaning(up: Vec3, share: f32, yaw: f32) -> Quat {
    let axis = Vec3::Y.lerp(up, share).normalize_or(Vec3::Y);
    Quat::from_rotation_arc(Vec3::Y, axis) * Quat::from_rotation_y(yaw)
}

pub struct PlantingPlugin;

impl Plugin for PlantingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Stock>()
            .init_resource::<Clear>()
            .add_systems(Startup, lay_in)
            .add_systems(crate::sim::Replaced, |mut clear: ResMut<Clear>| *clear = Clear::default())
            .add_systems(Update, (gather, keep_clear.after(crate::sim::tick)));
    }
}

fn lay_in(mut stock: ResMut<Stock>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let matt = StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.95,
        reflectance: 0.2,
        double_sided: true,
        cull_mode: None,
        ..default()
    };
    stock.soft = materials.add(StandardMaterial { double_sided: false, ..matt.clone() });
    stock.material = materials.add(matt);
}

/// Turns models into [`Shape`]s and shaded copies as they load.
fn gather(
    mut commands: Commands,
    library: Res<ModelLibrary>,
    mut parts: ResMut<Parts>,
    mut stock: ResMut<Stock>,
    mut meshes: ResMut<Assets<Mesh>>,
    materials: Res<Assets<StandardMaterial>>,
) {
    if stock.awaited.is_empty() {
        return;
    }
    let mut awaited = std::mem::take(&mut stock.awaited);
    awaited.retain(|key| {
        // A model that is not there would come back as a coloured box: never ask.
        let there = library.entry(key).is_some_and(|entry| library.assets_dir().join(&entry.file).is_file());
        if !there || stock.has(key) {
            return false;
        }
        let Some(pieces) = parts.of(&mut commands, key) else {
            return true;
        };
        let Some(mut shape) = melt(pieces, &meshes, &materials) else {
            warn!("Model {key:?} cannot be scattered; something else stands in for it");
            return false;
        };
        shape.darken_foot();
        if ["tree_", "bush", "fern"].iter().any(|leafy| key.starts_with(leafy)) {
            shape.face_up(LEAF_GLOW);
        }
        let alone = !key.ends_with(FAR);
        let shades = SHADES
            .iter()
            .filter(|_| alone)
            .filter_map(|tint| {
                let mut tinted = Shape::default();
                tinted.add(&shape, Transform::IDENTITY, *tint);
                tinted.bake(&mut meshes)
            })
            .collect();
        if alone {
            stock.shades.insert(key.clone(), shades);
        }
        stock.shapes.insert(key.clone(), shape);
        false
    });
    stock.awaited = awaited;
}

/// Puts the parts of a model together, painting each vertex the colour of its material.
/// None if any of it cannot be had, or it is only the box that stands in for a file that
/// would not load.
fn melt(pieces: &[Part], meshes: &Assets<Mesh>, materials: &Assets<StandardMaterial>) -> Option<Shape> {
    let mut whole = Shape::default();
    for piece in pieces {
        let mesh = meshes.get(&piece.mesh)?;
        let colour = materials.get(&piece.material)?.base_color;
        if colour == MISSING_COLOUR {
            return None;
        }
        let vectors = |attribute| Some(mesh.attribute(attribute)?.as_float3()?.iter().copied().map(Vec3::from).collect());
        let positions: Vec<Vec3> = vectors(Mesh::ATTRIBUTE_POSITION)?;
        let normals: Vec<Vec3> = vectors(Mesh::ATTRIBUTE_NORMAL)?;
        let indices = match mesh.indices() {
            Some(indices) => indices.iter().map(|i| i as u32).collect(),
            None => (0..positions.len() as u32).collect(),
        };
        let colours = vec![colour.to_linear().to_f32_array(); positions.len()];
        whole.add(&Shape { positions, normals, colours, indices }, piece.offset, [1.0; 3]);
    }
    (!whole.positions.is_empty()).then_some(whole)
}

/// Works out afresh where things may not stand, when track, plots or sites have changed
/// or the camera has gone somewhere else.
fn keep_clear(time: Res<Time>, sim: Res<Sim>, rig: Res<Rig>, mut clear: ResMut<Clear>) {
    let _timed = crate::pace::Timed::new("keeping clear");
    let now = time.elapsed_secs();
    if now < clear.next_look {
        return;
    }
    clear.next_look = now + LOOK_EVERY;
    let world = &sim.land;
    let focus = rig.plan();
    let edges = world.track.edges().count();
    let plots = sim.towns.towns().map(|town| sim.towns.plots_of(town.id).count()).sum();
    let sites = sim.sites();
    if let Some((e, p, s, at)) = clear.made_for
        && (e, p, s) == (edges, plots, sites.len())
        && at.distance(focus) < CLEAR_AGAIN_AFTER
    {
        return;
    }
    clear.made_for = Some((edges, plots, sites.len(), focus));
    clear.version += 1;
    clear.low.clear();
    let mut yards = HashSet::default();
    let near = |at: DVec2, room: f64| at.distance(focus) < CLEAR_WITHIN + room;
    let step = CLEAR_CELL * 0.5;
    let block = |cells: &mut HashSet<(i32, i32)>, centre: DVec2, along: DVec2, half_along: f64, half_across: f64| {
        let across = along.perp();
        let steps = |half: f64| (half / step).ceil() as i32;
        for i in -steps(half_along)..=steps(half_along) {
            for j in -steps(half_across)..=steps(half_across) {
                cells.insert(clear_cell(centre + along * (f64::from(i) * step) + across * (f64::from(j) * step)));
            }
        }
    };
    let (tall, low) = (&mut yards, &mut clear.low);
    for (_, edge) in world.track.edges() {
        let segment = &edge.segment;
        if !near(segment.point(0.0), segment.length) {
            continue;
        }
        for s in segment.stations(0.0, segment.length, CLEAR_CELL * 0.75) {
            let (at, along) = (segment.point(s), DVec2::from_angle(segment.heading_at(s)));
            if near(at, 0.0) {
                block(low, at, along, 0.0, LOW_CLEAR_OF_TRACK);
            }
        }
    }
    for site in sites.iter().filter(|site| near(site.at, 500.0)) {
        for (cells, margin) in [(&mut *tall, 15.0), (&mut *low, 4.0)] {
            block(cells, site.at, DVec2::from_angle(site.heading), site.half_size.x + margin, site.half_size.y + margin);
        }
    }
    for town in sim.towns() {
        for plot in town.plots.iter().filter(|plot| near(plot.centre, 500.0)) {
            for (cells, margin) in [(&mut *tall, 2.0), (&mut *low, 0.0)] {
                // Room for the street in front as well.
                block(cells, plot.centre, plot.facing, plot.depth / 2.0 + 12.0, plot.frontage / 2.0 + margin);
            }
        }
    }
    clear.looks.clear();
    for cell in &yards {
        let middle = (DVec2::new(cell.0.into(), cell.1.into()) + 0.5) * CLEAR_CELL;
        // Added up, so that the order they come in does not matter.
        let own = (cell.0 as u64) << 32 | u64::from(cell.1 as u32);
        let own = (own ^ own >> 29).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let look = clear.looks.entry(square_of(middle)).or_default();
        *look = look.wrapping_add(own ^ own >> 32);
    }
    clear.tall = Yards(Arc::new(yards));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shape_added_twice_keeps_both_copies_apart() {
        let one = Shape {
            positions: vec![Vec3::ZERO, Vec3::X, Vec3::Y],
            normals: vec![Vec3::Z; 3],
            colours: vec![[0.5, 0.5, 0.5, 1.0]; 3],
            indices: vec![0, 1, 2],
        };
        let mut both = Shape::default();
        both.add(&one, Transform::IDENTITY, [1.0; 3]);
        both.add(&one, Transform::from_xyz(5.0, 0.0, 0.0), [2.0, 1.0, 1.0]);
        assert_eq!(both.indices, [0, 1, 2, 3, 4, 5]);
        assert_eq!(both.positions[4], Vec3::new(6.0, 0.0, 0.0));
        assert_eq!(both.colours[3], [1.0, 0.5, 0.5, 1.0]);
    }

    #[test]
    fn leaning_wholly_stands_square_with_the_ground() {
        let up = Vec3::new(0.3, 1.0, -0.2).normalize();
        assert!((leaning(up, 1.0, 1.3) * Vec3::Y).abs_diff_eq(up, 1e-5));
        assert!((leaning(up, 0.0, 1.3) * Vec3::Y).abs_diff_eq(Vec3::Y, 1e-5));
    }

    #[test]
    fn worked_ground_and_yards_are_kept_clear() {
        let mut terrain = Terrain::new(1870);
        let mut clear = Clear::default();
        let at = DVec2::new(100.0, 40.0);
        assert!(clear.yards().may_stand(&terrain, at, 2.0));
        terrain.set_sample(51, 20, 3.0);
        assert!(!clear.yards().may_stand(&terrain, at, 2.0), "a rock may not overhang a cutting");
        assert!(clear.low_may_stand(&terrain, at, 0.0));
        clear.low.insert(clear_cell(at));
        assert!(!clear.low_may_stand(&terrain, at, 0.0));
    }
}
