//! Drawing the ground.
//!
//! The world is far too big to draw at full detail, so it is drawn as a quadtree of
//! square patches. Every patch has the same number of vertices; a patch far from the
//! camera simply covers more land. Patches are built when the camera first needs them,
//! rebuilt when the ground under them is dug or filled, and dropped when long unused.
use crate::{
    camera::MainCamera,
    ground::{self, GroundMaterial, SeaMaterial, Weights},
    sim::Sim,
};
use bevy::{
    asset::RenderAssetUsages,
    camera::primitives::Aabb,
    light::NotShadowCaster,
    mesh::{Indices, PrimitiveTopology},
    platform::collections::{HashMap, HashSet},
    prelude::*,
};
use std::time::Instant;
use logistically_land::{CELL, Mark, SampleRect, TILE, Terrain, WORLD_HALF, noise};

/// Cells along one side of a patch.
const SIDE: i32 = 64;
/// The level of the single patch that covers the whole world.
const TOP: u8 = 13;
/// The first sample of the world on each axis.
const ORIGIN: i32 = -(SIDE << TOP) / 2;
/// A patch is split into four when the camera is nearer than this many times its size.
const SPLIT: f32 = 2.2;
/// From high up the whole country is in view, with neither haze nor near ground to draw:
/// patches are split farther off, growing to this between these heights in metres.
const SPLIT_HIGH: f32 = 5.0;
const HIGH: (f32, f32) = (30_000.0, 250_000.0);
/// Patches kept in memory, shown or not.
const KEEP: usize = 900;
/// Milliseconds a frame may spend building and rebuilding patches.
const BUDGET_MS: f32 = 5.0;
/// New patches built in one frame once the game is running, each on its own thread.
const AT_ONCE: usize = 6;
/// Patches at this level or finer are rebuilt as soon as the ground changes; coarser
/// ones wait, since a cutting is invisible from that far away.
const PROMPT_LEVEL: u8 = 3;
const PATIENCE: f32 = 2.5;
/// Where vertices are farther apart than this, in metres, the woods and the dryness of
/// the ground are averaged from this many places each way round each.
const BLUR_FROM: f32 = 600.0;
const BLUR: i32 = 4;
/// Cuts across the sea's plane on each axis.
const SEA_CUTS: u32 = 255;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Key {
    level: u8,
    x: i32,
    z: i32,
}

impl Key {
    const ROOT: Key = Key {
        level: TOP,
        x: 0,
        z: 0,
    };

    /// Samples between neighbouring vertices.
    fn stride(self) -> i32 {
        1 << self.level
    }

    /// Samples along one side.
    fn span(self) -> i32 {
        SIDE << self.level
    }

    fn first(self) -> (i32, i32) {
        (ORIGIN + self.x * self.span(), ORIGIN + self.z * self.span())
    }

    fn origin(self) -> Vec3 {
        let (ix, iz) = self.first();
        Vec3::new(ix as f32 * CELL, 0.0, iz as f32 * CELL)
    }

    fn size(self) -> f32 {
        self.span() as f32 * CELL
    }

    fn children(self) -> [Key; 4] {
        let (level, x, z) = (self.level - 1, self.x * 2, self.z * 2);
        [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dz)| Key {
            level,
            x: x + dx,
            z: z + dz,
        })
    }

    /// The samples this patch reads, including the ring beyond its edge that its
    /// normals depend on.
    fn rect(self) -> SampleRect {
        let (ix, iz) = self.first();
        let (stride, span) = (self.stride(), self.span());
        SampleRect {
            min: (ix - stride, iz - stride),
            max: (ix + span + stride, iz + span + stride),
        }
    }
}

struct Patch {
    entity: Entity,
    /// The frame it was last shown in.
    seen: u32,
    /// When the ground under it changed, if it has not been rebuilt since.
    stale: Option<f32>,
}

#[derive(Resource)]
struct TerrainView {
    patches: HashMap<Key, Patch>,
    shown: HashSet<Key>,
    material: Handle<GroundMaterial>,
    frame: u32,
}

pub struct TerrainViewPlugin;

impl Plugin for TerrainViewPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup)
            .add_systems(crate::sim::Replaced, forget)
            .add_systems(Update, update.after(crate::sim::tick));
    }
}

/// The world has been replaced: its ground goes, and the next update builds the new.
fn forget(mut commands: Commands, mut view: ResMut<TerrainView>) {
    for (_, patch) in view.patches.drain() {
        commands.entity(patch.entity).despawn();
    }
    view.shown.clear();
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut grounds: ResMut<Assets<GroundMaterial>>,
    mut seas: ResMut<Assets<SeaMaterial>>,
) {
    let material = grounds.add(ground::ground_material());
    commands.insert_resource(TerrainView {
        patches: HashMap::default(),
        shown: HashSet::default(),
        material,
        frame: 0,
    });
    let width = 2.0 * WORLD_HALF as f32;
    commands.spawn((
        Name::new("Sea"),
        // Cut up, so that positions on it stay exact enough to draw ripples by.
        Mesh3d(meshes.add(Plane3d::default().mesh().size(width, width).subdivisions(SEA_CUTS))),
        MeshMaterial3d(seas.add(ground::sea_material())),
        Transform::from_xyz(0.0, logistically_core::SEA_LEVEL, 0.0),
        NotShadowCaster,
    ));
}

/// Walks the quadtree from `key` down, deciding what to show and what is missing.
fn select(
    key: Key,
    eye: Vec3,
    split: f32,
    terrain: &Terrain,
    patches: &HashMap<Key, Patch>,
    show: &mut Vec<Key>,
    used: &mut Vec<Key>,
    want: &mut Vec<(f32, Key)>,
) {
    let (origin, size) = (key.origin(), key.size());
    let near = Vec3::new(
        eye.x.clamp(origin.x, origin.x + size),
        0.0,
        eye.z.clamp(origin.z, origin.z + size),
    );
    let ground = terrain.height_at(f64::from(near.x), f64::from(near.z)).max(0.0);
    let distance = (near.with_y(ground) - eye).length();
    let ready = |k: &Key| patches.contains_key(k);

    if key.level > 0 && distance < size * split {
        let kids = key.children();
        for kid in kids.iter().filter(|k| !ready(k)) {
            want.push((distance, *kid));
        }
        if kids.iter().all(ready) || !ready(&key) {
            // Either the finer patches are all there, or there is nothing coarser to
            // fall back on: show what exists and leave holes until the rest is built.
            // The patch itself is still needed, though hidden: without it there would
            // be nothing to fall back on the moment one of the four is missing.
            used.push(key);
            for kid in kids.into_iter().filter(|k| ready(k)) {
                select(kid, eye, split, terrain, patches, show, used, want);
            }
            return;
        }
        show.push(key);
        return;
    }
    if ready(&key) {
        show.push(key);
        return;
    }
    want.push((distance, key));
    if key.level > 0 {
        for kid in key.children().into_iter().filter(|k| ready(k)) {
            select(kid, eye, split, terrain, patches, show, used, want);
        }
    }
}

fn update(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut view: ResMut<TerrainView>,
    mut sim: ResMut<Sim>,
    time: Res<Time>,
    camera: Single<&Transform, With<MainCamera>>,
) {
    let view = &mut *view;
    let now = time.elapsed_secs();
    view.frame += 1;
    let started = Instant::now();
    let spent = || started.elapsed().as_secs_f32() * 1000.0;

    // Ground that was dug or filled since last frame.
    for change in sim.land.terrain.take_changes() {
        for (key, patch) in view.patches.iter_mut() {
            if patch.stale.is_none() && key.rect().overlaps(&change) {
                patch.stale = Some(now);
            }
        }
    }
    let terrain = &sim.land.terrain;
    let eye = camera.translation;
    let split = SPLIT + (SPLIT_HIGH - SPLIT) * smoothstep(HIGH.0, HIGH.1, eye.y);

    // The first frame builds everything it needs before showing anything; after that,
    // building is rationed.
    let first = view.patches.is_empty();
    let mut show = Vec::new();
    let mut used = Vec::new();
    loop {
        show.clear();
        used.clear();
        let mut want = Vec::new();
        select(Key::ROOT, eye, split, terrain, &view.patches, &mut show, &mut used, &mut want);
        if want.is_empty() {
            break;
        }
        want.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut keys: Vec<Key> = want.into_iter().map(|(_, key)| key).collect();
        keys.retain(|key| !view.patches.contains_key(key));
        if !first {
            keys.truncate(AT_ONCE);
        }
        for (key, (mesh, bounds)) in keys.iter().zip(build_many(terrain, &keys)) {
            let entity = commands
                .spawn((
                    Mesh3d(meshes.add(mesh)),
                    MeshMaterial3d(view.material.clone()),
                    Transform::from_translation(key.origin()),
                    bounds,
                    Visibility::Hidden,
                    // The ground takes shadows but casts none: its skirts and coarse
                    // far patches would throw shadows that are not there.
                    NotShadowCaster,
                ))
                .id();
            view.patches.insert(
                *key,
                Patch {
                    entity,
                    seen: view.frame,
                    stale: None,
                },
            );
        }
        if !first {
            break;
        }
    }
    if first {
        info!("Ground: {} patches built in {:.0} ms", view.patches.len(), spent());
    }

    // Show and hide.
    let showing: HashSet<Key> = show.iter().copied().collect();
    for key in &showing {
        if let Some(patch) = view.patches.get_mut(key) {
            patch.seen = view.frame;
            if !view.shown.contains(key) {
                commands.entity(patch.entity).insert(Visibility::Visible);
            }
        }
    }
    for key in view.shown.difference(&showing) {
        if let Some(patch) = view.patches.get(key) {
            commands.entity(patch.entity).insert(Visibility::Hidden);
        }
    }
    view.shown = showing;
    for key in &used {
        if let Some(patch) = view.patches.get_mut(key) {
            patch.seen = view.frame;
        }
    }

    // Rebuild what changed and is on show: finest first. A hidden patch stays stale
    // until it is shown again; dropping it instead would leave its parent with a
    // missing quarter, and the parent would be drawn in place of all four.
    let mut stale: Vec<Key> = view
        .patches
        .iter()
        .filter(|(_, p)| p.stale.is_some())
        .map(|(k, _)| *k)
        .collect();
    stale.sort_by_key(|k| k.level);
    for key in stale {
        let patch = &view.patches[&key];
        if !view.shown.contains(&key) {
            continue;
        }
        let waited = now - patch.stale.unwrap_or(now);
        if key.level > PROMPT_LEVEL && waited < PATIENCE {
            continue;
        }
        if spent() > BUDGET_MS {
            break;
        }
        let (mesh, bounds) = build(terrain, key);
        commands
            .entity(patch.entity)
            .insert((Mesh3d(meshes.add(mesh)), bounds));
        if let Some(patch) = view.patches.get_mut(&key) {
            patch.stale = None;
        }
    }

    // Forget the patches unused for longest.
    if view.patches.len() > KEEP {
        let mut idle: Vec<(u32, Key)> = view
            .patches
            .iter()
            .filter(|(_, p)| p.seen != view.frame)
            .map(|(k, p)| (p.seen, *k))
            .collect();
        idle.sort_by_key(|(seen, _)| *seen);
        let excess = view.patches.len() - KEEP;
        for (_, key) in idle.into_iter().take(excess) {
            if let Some(patch) = view.patches.remove(&key) {
                commands.entity(patch.entity).despawn();
            }
        }
    }
}

/// Builds several patches at the same time, on as many threads as the machine has.
fn build_many(terrain: &Terrain, keys: &[Key]) -> Vec<(Mesh, Aabb)> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let share = keys.len().div_ceil(threads).max(1);
    let mut built: Vec<Option<(Mesh, Aabb)>> = keys.iter().map(|_| None).collect();
    std::thread::scope(|scope| {
        for (keys, built) in keys.chunks(share).zip(built.chunks_mut(share)) {
            scope.spawn(move || {
                for (key, slot) in keys.iter().zip(built) {
                    *slot = Some(build(terrain, *key));
                }
            });
        }
    });
    built.into_iter().flatten().collect()
}

fn smoothstep(low: f32, high: f32, x: f32) -> f32 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How thickly wooded the ground is at a point, 0 to 1: woods lie in broad patches, thin
/// out with height and keep off steep ground. `steepness` is one less the upward part
/// of the ground's normal. Trees are planted by the same rule the ground is coloured by.
pub fn woods(x: f64, z: f64, height: f32, steepness: f32) -> f32 {
    smoothstep(0.08, 0.3, noise::fbm(x / 2600.0, z / 2600.0, 3, 55))
        * (1.0 - smoothstep(350.0, 600.0, height))
        * (1.0 - smoothstep(0.05, 0.15, steepness))
}

/// What kind of ground lies at a point, for the shader to draw. Where vertices are too
/// far apart to follow the woods, each stands for the whole of the ground round it.
fn weights(x: f32, z: f32, spacing: f32, height: f32, steepness: f32, worked: Worked) -> [f32; 4] {
    let (x, z) = (f64::from(x), f64::from(z));
    let across = if spacing > BLUR_FROM { BLUR } else { 1 };
    let (mut wooded, mut dry) = (0.0, 0.0);
    for j in 0..across {
        for i in 0..across {
            let off = |k: i32| (f64::from(2 * k + 1) / f64::from(2 * across) - 0.5) * f64::from(spacing);
            let (x, z) = if across > 1 { (x + off(i), z + off(j)) } else { (x, z) };
            wooded += woods(x, z, height, steepness);
            dry += noise::fbm(x / 1300.0, z / 1300.0, 3, 99) * 0.5 + 0.5;
        }
    }
    let share = 1.0 / (across * across) as f32;
    Weights {
        woods: wooded * share,
        dry: dry * share,
        dug: worked == Worked::Dug,
        filled: worked == Worked::Filled,
    }
    .packed()
}

/// What the railway has done to the ground at a vertex.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Worked {
    No,
    Dug,
    Filled,
}

/// Builds one patch: a grid of vertices with a skirt hanging from its edge to hide the
/// cracks where it meets a neighbour of a different level.
fn build(terrain: &Terrain, key: Key) -> (Mesh, Aabb) {
    let (first_x, first_z) = key.first();
    let stride = key.stride();
    let spacing = stride as f32 * CELL;
    let origin = key.origin();
    let n = (SIDE + 1) as usize;
    // Heights with one extra ring, for the normals at the edge.
    let ring = n + 2;
    let mut heights = Vec::with_capacity(ring * ring);
    let mut reader = terrain.sampler();
    for j in 0..ring as i32 {
        for i in 0..ring as i32 {
            heights.push(reader.height(first_x + (i - 1) * stride, first_z + (j - 1) * stride));
        }
    }
    // A coarse patch steps over most samples, so it would miss a cutting or an
    // embankment narrower than its spacing and bury or strand the track. Wherever worked
    // ground lies within one spacing of a vertex, the vertex takes its height from that
    // ground instead: the lowest dug sample, so a cutting is never drawn too shallow, or
    // failing that the highest filled one, less the most the track could fall across
    // the gap.
    let mut worked = vec![Worked::No; ring * ring];
    if stride == 1 {
        for tile in terrain.stored_in(key.rect()) {
            for (at, mark) in tile.marks.iter().enumerate() {
                let ix = tile.first.0 + at as i32 % TILE - (first_x - 1);
                let iz = tile.first.1 + at as i32 / TILE - (first_z - 1);
                if (0..ring as i32).contains(&ix) && (0..ring as i32).contains(&iz) {
                    worked[iz as usize * ring + ix as usize] = match *mark {
                        m if m == Mark::Lowered as u8 => Worked::Dug,
                        m if m == Mark::Raised as u8 => Worked::Filled,
                        _ => Worked::No,
                    };
                }
            }
        }
    } else {
        let mut dug = vec![f32::INFINITY; ring * ring];
        let mut filled = vec![f32::NEG_INFINITY; ring * ring];
        for tile in terrain.stored_in(key.rect()) {
            for (at, mark) in tile.marks.iter().enumerate() {
                if *mark == Mark::Untouched as u8 {
                    continue;
                }
                let ix = tile.first.0 + at as i32 % TILE - (first_x - stride);
                let iz = tile.first.1 + at as i32 / TILE - (first_z - stride);
                let height = tile.heights[at];
                // The vertices either side of this sample on each axis.
                for j in [iz.div_euclid(stride), iz.div_euclid(stride) + 1] {
                    for i in [ix.div_euclid(stride), ix.div_euclid(stride) + 1] {
                        if i < 0 || j < 0 || i >= ring as i32 || j >= ring as i32 {
                            continue;
                        }
                        let v = j as usize * ring + i as usize;
                        if *mark == Mark::Lowered as u8 {
                            dug[v] = dug[v].min(height);
                        } else {
                            filled[v] = filled[v].max(height);
                        }
                    }
                }
            }
        }
        let slack = 0.035 * 2.0 * spacing;
        for v in 0..ring * ring {
            if dug[v].is_finite() {
                heights[v] = dug[v];
                worked[v] = Worked::Dug;
            } else if filled[v].is_finite() {
                heights[v] = heights[v].max(filled[v] - slack);
                worked[v] = Worked::Filled;
            }
        }
    }
    let at = |i: usize, j: usize| heights[(j + 1) * ring + i + 1];
    let skirt = key.size() * 0.02 + 4.0;

    let count = n * n + 4 * n;
    let mut positions = Vec::with_capacity(count);
    let mut normals = Vec::with_capacity(count);
    let mut kinds = Vec::with_capacity(count);
    let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
    for j in 0..n {
        for i in 0..n {
            let height = at(i, j);
            let west = heights[(j + 1) * ring + i];
            let east = heights[(j + 1) * ring + i + 2];
            let north = heights[j * ring + i + 1];
            let south = heights[(j + 2) * ring + i + 1];
            let normal = Vec3::new(west - east, 2.0 * spacing, north - south).normalize();
            let (x, z) = (i as f32 * spacing, j as f32 * spacing);
            let worked = worked[(j + 1) * ring + i + 1];
            positions.push([x, height, z]);
            normals.push(normal.to_array());
            // A depth of snow for each vertex, if the climate ever gives one, would be
            // looked up here and carried in an attribute of its own (see `SnowLine`).
            kinds.push(weights(origin.x + x, origin.z + z, spacing, height, 1.0 - normal.y, worked));
            low = low.min(height);
            high = high.max(height);
        }
    }
    let mut indices: Vec<u16> = Vec::with_capacity((SIDE * SIDE * 6 + SIDE * 24) as usize);
    for j in 0..n - 1 {
        for i in 0..n - 1 {
            let a = (j * n + i) as u16;
            let (b, c, d) = (a + 1, a + n as u16, a + n as u16 + 1);
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    // The skirt: each edge vertex again, lower down, joined to the edge above it.
    let edges: [Box<dyn Fn(usize) -> usize>; 4] = [
        Box::new(|k| k),
        Box::new(move |k| (n - 1) * n + k),
        Box::new(move |k| k * n),
        Box::new(move |k| k * n + n - 1),
    ];
    for edge in &edges {
        let base = positions.len() as u16;
        for k in 0..n {
            let source = edge(k);
            let [x, y, z] = positions[source];
            positions.push([x, y - skirt, z]);
            normals.push(normals[source]);
            kinds.push(kinds[source]);
        }
        for k in 0..n - 1 {
            let (top, next) = (edge(k) as u16, edge(k + 1) as u16);
            let (under, under_next) = (base + k as u16, base + k as u16 + 1);
            indices.extend_from_slice(&[top, under, next, next, under, under_next]);
        }
    }

    let size = key.size();
    let bounds = Aabb::from_min_max(
        Vec3::new(0.0, low - skirt, 0.0),
        Vec3::new(size, high, size),
    );
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, kinds)
    .with_inserted_indices(Indices::U16(indices));
    (mesh, bounds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_root_patch_covers_the_world() {
        let root = Key::ROOT;
        assert_eq!(root.origin().x, -(WORLD_HALF as f32));
        assert_eq!(root.size(), 2.0 * WORLD_HALF as f32);
    }

    #[test]
    fn children_tile_their_parent() {
        let parent = Key {
            level: 4,
            x: 3,
            z: 5,
        };
        let kids = parent.children();
        assert_eq!(kids[0].origin(), parent.origin());
        assert_eq!(kids[0].size() * 2.0, parent.size());
        let far = kids[3].origin() + Vec3::new(kids[3].size(), 0.0, kids[3].size());
        assert_eq!(far, parent.origin() + Vec3::new(parent.size(), 0.0, parent.size()));
    }
}
