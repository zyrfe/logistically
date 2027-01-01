//! Drawing the ground.
//!
//! The world is far too big to draw at full detail, so it is drawn as a quadtree of
//! square patches. Every patch has the same number of vertices; a patch far from the
//! camera simply covers more land. Patches are built when the camera first needs them,
//! rebuilt when the ground under them is dug or filled, and dropped when long unused. The
//! water that lies on a patch is laid with it (`water.rs`) and hangs from it.
//!
//! Building a patch takes from 10 to 50 ms, which is several frames. Once a world is
//! there, patches are built on threads of their own from a copy of the land as it stood
//! ([`Builders`]), and a coarser patch stands in until they come: no frame waits for one.
use crate::{
    Launch,
    camera::MainCamera,
    founding::Founding,
    ground::{self, GroundMaterial, SeaMaterial, WaterMaterial, Weights, land},
    origin::{Pose, spot},
    sim::Sim,
    palette,
    water::{Laid, Waterways},
};
use bevy::{
    asset::RenderAssetUsages,
    camera::primitives::Aabb,
    light::NotShadowCaster,
    math::{DVec2, DVec3},
    mesh::{Indices, PrimitiveTopology, VertexAttributeValues},
    platform::collections::{HashMap, HashSet},
    prelude::*,
};
use std::{
    sync::{Arc, Condvar, Mutex, PoisonError, mpsc},
    thread::JoinHandle,
    time::Instant,
};
use logistically_land::{CELL, Changed, Mark, REGION, Region, SampleRect, TILE, Terrain, WORLD_HALF, Woodland, noise};

/// Cells along one side of a patch.
const SIDE: i32 = 64;
/// The level of the single patch that covers the whole world.
const TOP: u8 = 13;
/// The first sample of the world on each axis.
const ORIGIN: i32 = -(SIDE << TOP) / 2;
/// A patch is split into four when the camera is nearer than this many times its size.
const SPLIT: f32 = 2.2;
/// From high up the whole country is in view, with neither haze nor near ground to draw:
/// patches are split farther off, growing to this between these heights in metres. The
/// colours are true at any spacing, so this is for the relief and the great rivers alone:
/// more shows no more of them, and wants more patches at once than are kept.
const SPLIT_HIGH: f32 = 6.0;
const HIGH: (f32, f32) = (30_000.0, 250_000.0);
/// Haze hides detail as well as distance: a patch lost in it is split only when this part
/// as near. Between where haze begins and where nothing shows through it, the part falls
/// with this power of the way there: under one, it falls soonest where haze begins.
const SPLIT_IN_HAZE: f32 = 0.2;
const HAZE_POWER: f32 = 0.5;
/// Patches kept in memory, shown or not.
const KEEP: usize = 900;
/// Threads that build patches once the game is running: all the machine has but this many,
/// which are left to the game and the engine, and never fewer or more than these.
const THREADS_SPARED: usize = 3;
const BUILDERS: (usize, usize) = (2, 8);
/// Patches the builders have made that are put in place in one frame.
const PLACED_AT_ONCE: usize = 6;
/// Milliseconds a frame may spend on the ground of a world just put in place of another,
/// until all that is in view is there.
const SURVEY_MS: f32 = 12.0;
/// Patches at this level or finer are rebuilt as soon as the ground changes; coarser
/// ones wait, since a cutting is invisible from that far away.
const PROMPT_LEVEL: u8 = 3;
const PATIENCE: f32 = 2.5;
/// Seconds between looks at whether the forest has changed. Loggers at a high speed of the
/// clock cut some every few frames, and all the patches of a region are built again for it.
const WOODS_EVERY: f32 = 1.0;
/// Where vertices are farther apart than this, in metres, the dryness of the ground is
/// averaged from this many places each way round each.
const BLUR_FROM: f32 = 600.0;
const BLUR: i32 = 3;
/// Vertices farther apart than this, in metres, miss the steeper slopes between them. The
/// ground is stood up again to look as steep as with vertices as near together as this, so
/// that patches of different levels are lit alike.
const LIT_AS: f32 = 512.0;
/// Seen from a hundred kilometres off or more, grass runs from lush lowland to dry upland: by
/// this much for height, between these heights, and by this much from one part of the
/// country to another. The shader brings it in by distance.
const DRY_UPLAND: (f32, f32, f32) = (0.5, 80.0, 700.0);
const DRY_REGION: (f32, f64) = (0.35, 110_000.0);
/// Patches with vertices nearer together than this, in metres, are never seen from there.
const AFAR_FROM: f32 = 128.0;
/// The sea is cut finely round the camera, so that positions on it stay exact enough to
/// draw ripples by, and ever more coarsely away from it: the size of the cells beside the
/// camera in metres, how much larger each is than the last, and how many lie on each side.
/// They must reach across the whole world from either edge of it.
const SEA_CELL: f32 = 2_048.0;
const SEA_GROWTH: f32 = 1.23;
const SEA_CELLS: i32 = 24;

/// Banks of rivers and shores of lakes are drawn where vertices are no farther apart than
/// this, to this far from the water, both in metres, and up to this height above it. The
/// height must match `FAR_FROM_WATER` in `shaders/ground.wesl`.
const BANKS_TO: f32 = 2.0;
const BANK: f32 = 8.0;
const FAR_FROM_WATER: f32 = 3.0;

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

    /// Its north-west corner, on the map.
    fn origin(self) -> DVec2 {
        let (ix, iz) = self.first();
        DVec2::new(f64::from(ix), f64::from(iz)) * f64::from(CELL)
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
    /// About how high its ground lies, never under the sea.
    ground: f32,
    /// The frame it was last shown in.
    seen: u32,
    /// When the ground under it changed, if it has not been rebuilt since.
    stale: Option<f32>,
    /// Which copy of the land was the first to have that change: see [`TerrainView::stamp`].
    changed: u64,
}

/// The land as it stood when it last changed: its ground and what grows on it.
struct Country {
    terrain: Terrain,
    woods: Woodland,
}

/// What the builders are given to work from: the land as it stood, the water on it, and
/// the patches wanted, the one wanted most last.
#[derive(Default)]
struct Orders {
    land: Option<Arc<Country>>,
    waters: Option<Arc<Waterways>>,
    /// Which copy of the land this is, and of which world.
    stamp: u64,
    world: u32,
    wanted: Vec<Key>,
    /// Patches being built, or built and not yet collected.
    taken: HashSet<Key>,
}

/// A patch as a builder made it.
struct Made {
    key: Key,
    stamp: u64,
    world: u32,
    built: Built,
}

/// The threads that build patches while the game goes on.
struct Builders {
    orders: Arc<(Mutex<Orders>, Condvar)>,
    made: Mutex<mpsc::Receiver<Made>>,
}

impl Builders {
    fn new() -> Builders {
        let orders: Arc<(Mutex<Orders>, Condvar)> = Arc::default();
        let (send, made) = mpsc::channel();
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
        for n in 0..threads.saturating_sub(THREADS_SPARED).clamp(BUILDERS.0, BUILDERS.1) {
            let (orders, send) = (orders.clone(), send.clone());
            let work = move || {
                loop {
                    let (key, land, waters, stamp, world) = {
                        let (orders, woken) = &*orders;
                        let mut orders = orders.lock().unwrap_or_else(PoisonError::into_inner);
                        loop {
                            if let (Some(land), Some(key)) = (orders.land.clone(), orders.wanted.pop()) {
                                orders.taken.insert(key);
                                break (key, land, orders.waters.clone(), orders.stamp, orders.world);
                            }
                            orders = woken.wait(orders).unwrap_or_else(PoisonError::into_inner);
                        }
                    };
                    let built = build(&land, waters.as_deref(), key);
                    if send.send(Made { key, stamp, world, built }).is_err() {
                        return;
                    }
                }
            };
            if let Err(why) = std::thread::Builder::new().name(format!("Ground {n}")).spawn(work) {
                warn!("No thread to build the ground on: {why}");
            }
        }
        Builders { orders, made: Mutex::new(made) }
    }

    fn orders(&self) -> std::sync::MutexGuard<'_, Orders> {
        self.orders.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Resource)]
struct TerrainView {
    patches: HashMap<Key, Patch>,
    shown: HashSet<Key>,
    material: Handle<GroundMaterial>,
    water: Handle<WaterMaterial>,
    frame: u32,
    laying: Laying,
    builders: Builders,
    /// The land as it stood when it last changed, for the builders, and the number of that
    /// copy: it goes up by one with each.
    land: Option<Arc<Country>>,
    stamp: u64,
    /// The forest's own count of its changes when it was last looked at, and when that was.
    woods: (u64, f32),
    /// Which world this is the ground of, counted here.
    world: u32,
    /// The ground lately changed, each change with the first copy of the land to have it:
    /// a patch built from an older copy is stale as soon as it comes.
    changes: Vec<(u64, SampleRect)>,
}

/// Changes to the ground remembered for patches still being built.
const CHANGES_KEPT: usize = 256;

/// How the ground of a world comes to be there.
enum Laying {
    /// All of it before the first frame is drawn: nobody is looking yet.
    AtOnce,
    /// The shape of the country is being worked out, which takes a second or so and is done
    /// once for each seed.
    Surveying(JoinHandle<()>),
    /// So much a frame, the coarsest first.
    Spread { since: Instant, frames: u32 },
    /// What was in view has been built, and more is as the camera moves.
    Laid,
}

/// The sheet over the half-made country while the ground is being laid.
#[derive(Component)]
struct SurveyNote;

/// The sea, and the point its cells are laid round.
#[derive(Component)]
struct SeaPlane(DVec2);

pub struct TerrainViewPlugin;

impl Plugin for TerrainViewPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup)
            .add_systems(crate::sim::Replaced, forget)
            .add_systems(Update, (update.after(crate::sim::tick), move_sea));
    }
}

/// The world has been replaced: its ground goes, and the next updates build the new. A run
/// that plays a script has it all at once, so that its pictures show all of it.
fn forget(mut commands: Commands, mut view: ResMut<TerrainView>, sim: Res<Sim>, launch: Res<Launch>) {
    view.laying = if launch.scripted() {
        Laying::AtOnce
    } else {
        let country = sim.land.terrain.untouched();
        let corner = -WORLD_HALF;
        Laying::Surveying(std::thread::spawn(move || {
            country.height_at(corner, corner);
        }))
    };
    for (_, patch) in view.patches.drain() {
        commands.entity(patch.entity).despawn();
    }
    view.shown.clear();
    // What the builders are at is for the old world: nothing more is asked of them until
    // there is a copy of the new one, and what they send for the old is thrown away.
    view.world += 1;
    view.land = None;
    view.changes.clear();
    let mut orders = view.builders.orders();
    (orders.land, orders.waters, orders.world) = (None, None, view.world);
    orders.wanted.clear();
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut grounds: ResMut<Assets<GroundMaterial>>,
    mut seas: ResMut<Assets<SeaMaterial>>,
    mut waters: ResMut<Assets<WaterMaterial>>,
) {
    let material = grounds.add(ground::ground_material());
    commands.insert_resource(TerrainView {
        patches: HashMap::default(),
        shown: HashSet::default(),
        material,
        water: waters.add(ground::water_material()),
        frame: 0,
        laying: Laying::AtOnce,
        builders: Builders::new(),
        land: None,
        stamp: 0,
        woods: (0, 0.0),
        world: 0,
        changes: Vec::new(),
    });
    commands
        .spawn((
            SurveyNote,
            Visibility::Hidden,
            // Over the captions in the world, under every panel and the title screen.
            GlobalZIndex(9),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(palette::SOLID),
        ))
        .with_child(Text::new("Surveying..."));
    let (mesh, bounds) = sea(DVec2::ZERO);
    commands.spawn((
        Name::new("Sea"),
        SeaPlane(DVec2::ZERO),
        Mesh3d(meshes.add(mesh)),
        bounds,
        MeshMaterial3d(seas.add(ground::sea_material())),
        Pose::at(spot(DVec2::ZERO, logistically_core::SEA_LEVEL)),
        NotShadowCaster,
    ));
}

/// Where the sea is cut along one axis, for a camera at `middle`, measured from there.
fn sea_lines(middle: f64) -> Vec<f32> {
    let (first, last) = ((-WORLD_HALF - middle) as f32, (WORLD_HALF - middle) as f32);
    let away = |k: i32| SEA_CELL * (SEA_GROWTH.powi(k) - 1.0) / (SEA_GROWTH - 1.0);
    (-SEA_CELLS..=SEA_CELLS)
        .map(|k| (away(k.abs()) * k.signum() as f32).clamp(first, last))
        .collect()
}

/// The sea's plane, cut finest round `middle` and measured from it.
fn sea(middle: DVec2) -> (Mesh, Aabb) {
    let (across, down) = (sea_lines(middle.x), sea_lines(middle.y));
    let n = across.len();
    let positions: Vec<[f32; 3]> = down.iter().flat_map(|z| across.iter().map(|x| [*x, 0.0, *z])).collect();
    let mut indices: Vec<u16> = Vec::with_capacity((n - 1) * (n - 1) * 6);
    for j in 0..n - 1 {
        for i in 0..n - 1 {
            let a = (j * n + i) as u16;
            let (b, c, d) = (a + 1, a + n as u16, a + n as u16 + 1);
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    let bounds = Aabb::from_min_max(Vec3::new(across[0], 0.0, down[0]), Vec3::new(across[n - 1], 0.0, down[n - 1]));
    let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; positions.len()])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 0.0]; positions.len()])
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_indices(Indices::U16(indices));
    (mesh, bounds)
}

/// Keeps the finely cut part of the sea round the camera.
fn move_sea(
    mut meshes: ResMut<Assets<Mesh>>,
    camera: Single<&Pose, (With<MainCamera>, Without<SeaPlane>)>,
    plane: Single<(&mut SeaPlane, &mut Mesh3d, &mut Aabb, &mut Pose)>,
) {
    let _timed = crate::pace::Timed::new("sea");
    let (mut laid, mut mesh, mut bounds, mut pose) = plane.into_inner();
    let cell = f64::from(SEA_CELL);
    let middle = (camera.at.xz() / cell).round() * cell;
    if laid.0 != middle {
        laid.0 = middle;
        let (cut, reach) = sea(middle);
        (mesh.0, *bounds) = (meshes.add(cut), reach);
        pose.at = spot(middle, logistically_core::SEA_LEVEL);
    }
}

/// How finely the ground is drawn, seen from where the camera is.
#[derive(Clone, Copy)]
struct Detail {
    split: f32,
    /// Where the haze begins and where nothing shows through it, metres from the eye.
    haze: (f32, f32),
}

impl Detail {
    fn new(height: f32, fog: &FogFalloff) -> Detail {
        let haze = match fog {
            FogFalloff::Linear { start, end } => (*start, *end),
            _ => (f32::MAX, f32::INFINITY),
        };
        Detail { split: SPLIT + (SPLIT_HIGH - SPLIT) * smoothstep(HIGH.0, HIGH.1, height), haze }
    }

    /// How many times its size away a patch at this distance is still split.
    fn split_at(self, distance: f32) -> f32 {
        let hidden = if distance <= self.haze.0 {
            0.0
        } else {
            ((distance - self.haze.0) / (self.haze.1 - self.haze.0)).min(1.0)
        };
        self.split * (1.0 - (1.0 - SPLIT_IN_HAZE) * hidden.powf(HAZE_POWER))
    }
}

/// Walks the quadtree from `key` down, deciding what to show and what is missing. What is
/// missing comes with how badly it is wanted, least first: how far off it is, in its own
/// sizes, so that the coarsest and the nearest come first. `above` is how high the ground
/// lies in the patch this is part of, for want of a better figure while it is missing.
/// This runs for hundreds of patches every frame: it must not read the land itself.
fn select(
    key: Key,
    above: f32,
    eye: DVec3,
    detail: Detail,
    patches: &HashMap<Key, Patch>,
    show: &mut Vec<Key>,
    used: &mut Vec<Key>,
    want: &mut Vec<(f32, Key)>,
) {
    let (origin, size) = (key.origin(), key.size());
    let ground = patches.get(&key).map_or(above, |patch| patch.ground);
    let near = eye.xz().clamp(origin, origin + f64::from(size));
    let distance = (spot(near, ground) - eye).length() as f32;
    if !patches.contains_key(&key) {
        want.push((distance / size, key));
        return;
    }
    if key.level > 0 && distance < size * detail.split_at(distance) {
        // The patch itself is still needed, though hidden: without it there would be
        // nothing to fall back on the moment one of the four is missing.
        used.push(key);
        let (shown, wanted) = (show.len(), want.len());
        for kid in key.children() {
            select(kid, ground, eye, detail, patches, show, used, want);
        }
        // Until all four are there, it stands in for them and all that is under them.
        if want[wanted..].iter().any(|(_, k)| k.level + 1 == key.level) {
            show.truncate(shown);
            show.push(key);
        }
        return;
    }
    show.push(key);
}

fn update(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut view: ResMut<TerrainView>,
    mut sim: ResMut<Sim>,
    founding: Res<Founding>,
    time: Res<Time>,
    camera: Single<(&Pose, &DistanceFog), With<MainCamera>>,
    mut note: Single<&mut Visibility, With<SurveyNote>>,
) {
    let _timed = crate::pace::Timed::new("ground");
    let view = &mut *view;
    let sheet = match view.laying {
        Laying::Surveying(_) | Laying::Spread { .. } => Visibility::Inherited,
        Laying::AtOnce | Laying::Laid => Visibility::Hidden,
    };
    note.set_if_neq(sheet);
    if let Laying::Surveying(work) = &view.laying {
        if !work.is_finished() {
            return;
        }
        view.laying = Laying::Spread { since: Instant::now(), frames: 0 };
    }
    let now = time.elapsed_secs();
    view.frame += 1;
    let started = Instant::now();
    let spent = || started.elapsed().as_secs_f32() * 1000.0;

    // Ground that was dug or filled since last frame, and forest that was cut or grew.
    let mut changes = sim.land.terrain.take_changes();
    let revision = sim.land.cover.revision();
    if view.land.is_none() {
        view.woods = (revision, now);
    } else if revision != view.woods.0 && now - view.woods.1 >= WOODS_EVERY {
        match sim.land.cover.changed_since(view.woods.0) {
            Changed::Everywhere => changes.push(Key::ROOT.rect()),
            Changed::Regions(regions) => changes.extend(regions.into_iter().map(samples_of)),
        }
        view.woods = (revision, now);
    }
    if !changes.is_empty() || view.land.is_none() {
        view.stamp += 1;
        view.land = Some(Arc::new(Country { terrain: sim.land.terrain.snapshot(), woods: sim.land.cover.woodland().clone() }));
    }
    for change in changes {
        for (key, patch) in view.patches.iter_mut() {
            if key.rect().overlaps(&change) {
                patch.stale.get_or_insert(now);
                patch.changed = view.stamp;
            }
        }
        view.changes.push((view.stamp, change));
    }
    let forgotten = view.changes.len().saturating_sub(CHANGES_KEPT);
    view.changes.drain(..forgotten);
    let land = view.land.clone().expect("a copy was just taken");
    let waters = founding.drawn().and_then(|drawn| drawn.waterways.clone());
    let (camera, fog) = *camera;
    let eye = camera.at;
    let detail = Detail::new(eye.y as f32, &fog.falloff);
    let place = |commands: &mut Commands, meshes: &mut Assets<Mesh>, view: &mut TerrainView, key: Key, built: Built, stale: Option<f32>| {
        let Built { mesh, bounds, ground, water } = built;
        let entity = commands
            .spawn((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(view.material.clone()),
                Pose::at(spot(key.origin(), 0.0)),
                bounds,
                Visibility::Hidden,
                // The ground takes shadows but casts none: its skirts and coarse
                // far patches would throw shadows that are not there.
                NotShadowCaster,
            ))
            .id();
        if let Some((mesh, bounds)) = water {
            commands.spawn((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(view.water.clone()),
                Transform::IDENTITY,
                bounds,
                NotShadowCaster,
                ChildOf(entity),
            ));
        }
        view.patches.insert(key, Patch { entity, ground, seen: view.frame, stale, changed: view.stamp });
    };

    // What the builders have made since last frame.
    // Each is a mesh for the graphics card to take in, which is not free either: so many a
    // frame, and the rest wait their turn.
    let made: Vec<Made> = {
        let made = view.builders.made.lock().unwrap_or_else(PoisonError::into_inner);
        std::iter::from_fn(|| made.try_recv().ok()).take(PLACED_AT_ONCE).collect()
    };
    if !made.is_empty() {
        let mut orders = view.builders.orders();
        for made in &made {
            orders.taken.remove(&made.key);
        }
    }
    for Made { key, stamp, world, built } in made {
        if world != view.world {
            continue;
        }
        match view.patches.get_mut(&key) {
            // One that was there and has been built again.
            Some(patch) => {
                commands.entity(patch.entity).insert((Mesh3d(meshes.add(built.mesh)), built.bounds));
                patch.ground = built.ground;
                if patch.changed <= stamp {
                    patch.stale = None;
                }
            }
            None => {
                let outdone = view.changes.iter().any(|(first, change)| *first > stamp && key.rect().overlaps(change));
                place(&mut commands, &mut meshes, view, key, built, outdone.then_some(now));
            }
        }
    }

    // A world just put in place is laid in this frame's own time, on every thread, until
    // all that is in view is there. After that nothing is built here.
    let (budget, batch) = match &mut view.laying {
        Laying::AtOnce => (f32::INFINITY, usize::MAX),
        Laying::Spread { frames, .. } => {
            *frames += 1;
            (SURVEY_MS, std::thread::available_parallelism().map_or(4, |n| n.get()))
        }
        _ => (0.0, 0),
    };
    let mut all_there = false;
    let mut show = Vec::new();
    let mut used = Vec::new();
    let mut want = Vec::new();
    loop {
        show.clear();
        used.clear();
        want.clear();
        select(Key::ROOT, 0.0, eye, detail, &view.patches, &mut show, &mut used, &mut want);
        if want.is_empty() {
            all_there = true;
            break;
        }
        want.sort_by(|a, b| a.0.total_cmp(&b.0));
        if batch == 0 {
            break;
        }
        let keys: Vec<Key> = want.iter().map(|(_, key)| *key).take(batch).collect();
        for (key, built) in keys.iter().zip(build_many(&land, waters.as_deref(), &keys)) {
            place(&mut commands, &mut meshes, view, *key, built, None);
        }
        if spent() > budget {
            break;
        }
    }
    if all_there {
        match view.laying {
            Laying::AtOnce => info!("Ground: {} patches built in {:.0} ms", view.patches.len(), spent()),
            Laying::Spread { since, frames } => {
                let took = since.elapsed().as_millis();
                info!("Ground: {} patches built over {frames} frames, {took} ms", view.patches.len());
            }
            _ => {}
        }
        view.laying = Laying::Laid;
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
    crate::pace::count("patches shown", showing.len());
    crate::pace::count("patches kept", view.patches.len());
    view.shown = showing;
    for key in &used {
        if let Some(patch) = view.patches.get_mut(key) {
            patch.seen = view.frame;
        }
    }

    // What the builders are to do next, the most wanted first: ground that changed close
    // by, then what is missing, the coarsest and nearest first, then ground that changed
    // far off, once it has waited. A hidden patch stays stale until it is shown again;
    // dropping it instead would leave its parent with a missing quarter, and the parent
    // would be drawn in place of all four.
    let mut stale: Vec<Key> =
        view.patches.iter().filter(|(key, patch)| patch.stale.is_some() && view.shown.contains(*key)).map(|(key, _)| *key).collect();
    stale.sort_by_key(|key| key.level);
    let waited = |key: &Key| now - view.patches[key].stale.unwrap_or(now) >= PATIENCE;
    let prompt = stale.iter().filter(|key| key.level <= PROMPT_LEVEL);
    let patient = stale.iter().filter(|key| key.level > PROMPT_LEVEL && waited(key));
    let order: Vec<Key> = prompt.chain(want.iter().map(|(_, key)| key)).chain(patient).copied().collect();
    {
        let mut orders = view.builders.orders();
        orders.wanted = order.into_iter().rev().filter(|key| !orders.taken.contains(key)).collect();
        (orders.land, orders.waters) = (view.land.clone(), waters);
        (orders.stamp, orders.world) = (view.stamp, view.world);
        crate::pace::count("patches wanted", orders.wanted.len() + orders.taken.len());
    }
    view.builders.orders.1.notify_all();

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

struct Built {
    mesh: Mesh,
    bounds: Aabb,
    /// About how high its ground lies.
    ground: f32,
    /// The water on it, if any.
    water: Option<(Mesh, Aabb)>,
}

/// Builds several patches at the same time, on as many threads as the machine has.
fn build_many(land: &Country, waters: Option<&Waterways>, keys: &[Key]) -> Vec<Built> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let share = keys.len().div_ceil(threads).max(1);
    let mut built: Vec<Option<Built>> = keys.iter().map(|_| None).collect();
    std::thread::scope(|scope| {
        for (keys, built) in keys.chunks(share).zip(built.chunks_mut(share)) {
            scope.spawn(move || {
                for (key, slot) in keys.iter().zip(built) {
                    *slot = Some(build(land, waters, *key));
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

/// The samples of the ground in one of the forest's regions.
fn samples_of(region: Region) -> SampleRect {
    let across = (REGION / f64::from(CELL)) as i32;
    let first = (region.0 * across, region.1 * across);
    SampleRect { min: first, max: (first.0 + across, first.1 + across) }
}

/// What kind of ground lies at a point, for the shader to draw. Where vertices are too
/// far apart to follow the grass, each stands for the whole of the ground round it.
fn weights(x: f64, z: f64, spacing: f32, height: f32, worked: Worked) -> [f32; 4] {
    let across = if spacing > BLUR_FROM { BLUR } else { 1 };
    let mut dry = 0.0;
    for j in 0..across {
        for i in 0..across {
            let off = |k: i32| (f64::from(2 * k + 1) / f64::from(2 * across) - 0.5) * f64::from(spacing);
            let (x, z) = if across > 1 { (x + off(i), z + off(j)) } else { (x, z) };
            dry += noise::fbm(x / 1300.0, z / 1300.0, 3, 99) * 0.5 + 0.5;
        }
    }
    dry /= (across * across) as f32;
    // No finer patch is seen from so far off.
    let afar = if spacing >= AFAR_FROM {
        let upland = DRY_UPLAND.0 * (smoothstep(DRY_UPLAND.1, DRY_UPLAND.2, height) - 0.35);
        upland + DRY_REGION.0 * noise::fbm(x / DRY_REGION.1, z / DRY_REGION.1, 3, 77)
    } else {
        0.0
    };
    Weights { dry, dry_afar: dry + afar, dug: worked == Worked::Dug, filled: worked == Worked::Filled }.packed()
}

/// What the railway has done to the ground at a vertex.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Worked {
    No,
    Dug,
    Filled,
}

/// How far each vertex of a patch and of the ring round it stands above the river or lake it
/// is beside, in metres, for the shader to draw a bank by: [`FAR_FROM_WATER`] for one beside
/// none. Nothing for a patch without water, or too coarse to show its banks.
fn shored(laid: &Laid, waters: Option<&Waterways>, heights: &[f32], ring: usize, origin: DVec2, spacing: f32) -> Option<Vec<f32>> {
    let waters = waters.filter(|_| spacing <= BANKS_TO && laid.sheet.is_some())?;
    let step = f64::from(spacing);
    let mut over = vec![FAR_FROM_WATER; ring * ring];
    let mut set = |v: usize, surface: f32| over[v] = over[v].min((heights[v] - surface).clamp(-FAR_FROM_WATER, FAR_FROM_WATER));
    let place = |at: DVec2| (at - origin) / step + 1.0;
    let end = DVec2::splat(ring as f64 - 1.0);
    let vertex = |i: i32, j: i32| origin + DVec2::new(f64::from(i - 1), f64::from(j - 1)) * step;
    for reach in &laid.reaches {
        let aside = f64::from(reach.half.0.max(reach.half.1) + BANK + spacing);
        let low = place(reach.from.min(reach.to) - aside).ceil().max(DVec2::ZERO);
        let high = place(reach.from.max(reach.to) + aside).floor().min(end);
        for j in low.y as i32..=high.y as i32 {
            for i in low.x as i32..=high.x as i32 {
                if let Some(surface) = reach.beside(vertex(i, j), BANK + spacing) {
                    set(j as usize * ring + i as usize, surface);
                }
            }
        }
    }
    if laid.lakes {
        let across = ring as i32;
        let round = (BANK / spacing).ceil() as i32;
        let levels: Vec<Option<f32>> = (0..across * across).map(|v| waters.lake_over(vertex(v % across, v / across))).collect();
        for j in 0..across {
            for i in 0..across {
                // The shore is where the lake's edge is within reach.
                let near = || {
                    let rows = (j - round).max(0)..=(j + round).min(across - 1);
                    rows.flat_map(|z| ((i - round).max(0)..=(i + round).min(across - 1)).map(move |x| (z * across + x) as usize))
                };
                let v = (j * across + i) as usize;
                if let Some(level) = levels[v].or_else(|| near().find_map(|v| levels[v])) {
                    set(v, level);
                }
            }
        }
    }
    Some(over)
}

/// Builds one patch: a grid of vertices with a skirt hanging from its edge to hide the
/// cracks where it meets a neighbour of a different level.
fn build(land: &Country, waters: Option<&Waterways>, key: Key) -> Built {
    let Country { terrain, woods } = land;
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
    // Nor would it show a river's bed: the ground is brought down to just under the water
    // that is drawn, wherever a cell of it has any.
    let laid = waters.map(|waters| waters.lay(origin, key.size(), spacing)).unwrap_or_default();
    let step = f64::from(spacing);
    for reach in laid.reaches.iter().filter(|reach| reach.is_missed(spacing)) {
        let aside = f64::from(reach.half.0.max(reach.half.1)) + 1.5 * step;
        // As places in the ring, whose first is a vertex outside the patch.
        let place = |at: DVec2| (at - origin) / step + 1.0;
        let low = place(reach.from.min(reach.to) - aside).ceil().max(DVec2::ZERO);
        let high = place(reach.from.max(reach.to) + aside).floor().min(DVec2::splat(ring as f64 - 1.0));
        for j in low.y as i32..=high.y as i32 {
            for i in low.x as i32..=high.x as i32 {
                let v = j as usize * ring + i as usize;
                let at = origin + DVec2::new(f64::from(i - 1), f64::from(j - 1)) * step;
                if worked[v] == Worked::No
                    && let Some(under) = reach.lowers(at, spacing)
                {
                    heights[v] = heights[v].min(under);
                }
            }
        }
    }
    let over = shored(&laid, waters, &heights, ring, origin, spacing);
    let at = |i: usize, j: usize| heights[(j + 1) * ring + i + 1];
    let skirt = key.size() * 0.02 + 4.0;
    let stood_up = if spacing > LIT_AS { land::slope_seen(LIT_AS) / land::slope_seen(spacing) } else { 1.0 };

    let lakes = waters.filter(|_| laid.lakes);
    let count = n * n + 4 * n;
    let mut positions = Vec::with_capacity(count);
    let mut normals = Vec::with_capacity(count);
    let mut kinds = Vec::with_capacity(count);
    let mut stands: [Vec<[u8; 4]>; 4] = std::array::from_fn(|_| Vec::with_capacity(count));
    let mut banks = Vec::with_capacity(if over.is_some() { count } else { 0 });
    let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
    for j in 0..n {
        for i in 0..n {
            let height = at(i, j);
            let west = heights[(j + 1) * ring + i];
            let east = heights[(j + 1) * ring + i + 2];
            let north = heights[j * ring + i + 1];
            let south = heights[(j + 2) * ring + i + 1];
            let rise = Vec3::new(west - east, 2.0 * spacing, north - south);
            let normal = (rise * Vec3::new(stood_up, 1.0, stood_up)).normalize();
            let (x, z) = (i as f32 * spacing, j as f32 * spacing);
            let worked = worked[(j + 1) * ring + i + 1];
            positions.push([x, height, z]);
            normals.push(normal.to_array());
            let (east, south) = (origin.x + f64::from(x), origin.y + f64::from(z));
            kinds.push(weights(east, south, spacing, height, worked));
            // Nothing grows on the bed of a lake, whose water can be seen through.
            let drowned = lakes.and_then(|waters| waters.lake_over(DVec2::new(east, south))).is_some_and(|level| level > height);
            let look = match drowned {
                true => land::Land::bed(),
                false => land::look(woods, east, south, height, 1.0 - rise.normalize().y, spacing),
            };
            for (all, one) in stands.iter_mut().zip(look.packed()) {
                all.push(one);
            }
            banks.extend(over.as_ref().map(|over| [over[(j + 1) * ring + i + 1], 0.0]));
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
            for all in &mut stands {
                all.push(all[source]);
            }
            banks.extend(banks.get(source).copied());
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
    let [crowns, open, stand, winter] = stands.map(VertexAttributeValues::Unorm8x4);
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, kinds)
    .with_inserted_attribute(ground::CROWNS, crowns)
    .with_inserted_attribute(ground::OPEN, open)
    .with_inserted_attribute(ground::STAND, stand)
    .with_inserted_attribute(ground::WINTER, winter)
    .with_inserted_indices(Indices::U16(indices));
    if over.is_some() {
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, banks);
    }
    Built { mesh, bounds, ground: ((low + high) / 2.0).max(0.0), water: laid.sheet }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_root_patch_covers_the_world() {
        let root = Key::ROOT;
        assert_eq!(root.origin().x, -WORLD_HALF);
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
        let far = kids[3].origin() + f64::from(kids[3].size());
        assert_eq!(far, parent.origin() + f64::from(parent.size()));
    }

    #[test]
    fn haze_and_height_set_the_detail() {
        let fog = FogFalloff::Linear { start: 7_800.0, end: 71_200.0 };
        let low = Detail::new(800.0, &fog);
        assert_eq!(low.split_at(5_000.0), SPLIT);
        assert!((low.split_at(400_000.0) - SPLIT * SPLIT_IN_HAZE).abs() < 1e-5);
        assert!(Detail::new(1_000_000.0, &fog).split_at(0.0) > SPLIT);
    }

    #[test]
    fn the_sea_reaches_every_edge_from_anywhere() {
        for middle in [-WORLD_HALF, -300_032.0, 0.0, WORLD_HALF] {
            let lines = sea_lines(middle);
            let ends = [lines[0], lines[lines.len() - 1]].map(|line| middle + f64::from(line));
            assert_eq!(ends, [-WORLD_HALF, WORLD_HALF]);
            assert!(lines.is_sorted());
        }
    }

    /// How long a patch takes to build, and how much of it goes on what stands there.
    #[test]
    #[ignore = "a measurement; founds a country"]
    fn how_long_a_patch_takes() {
        use logistically_land::Cover;
        use logistically_sim::{Commission, Grain};
        let ground = Commission::of(1870, 1870, Grain::Preview).groundwork(&mut |_| ());
        for (name, cover) in [("bare", Cover::new(1870)), ("country", Cover::new(1870).with_forest(ground.forest()))] {
            let land = Country { terrain: Terrain::open(1870), woods: cover.woodland().clone() };
            for level in 0..=12 {
                let middle = (1 << (TOP - level)) / 2;
                let key = Key { level, x: middle, z: middle };
                // The least of several, since the machine may have other work.
                let least = |work: &dyn Fn()| {
                    let took = (0..15).map(|_| {
                        let began = Instant::now();
                        work();
                        began.elapsed().as_secs_f64() * 1_000.0
                    });
                    took.fold(f64::INFINITY, f64::min)
                };
                let whole = least(&|| drop(build(&land, None, key)));
                let spacing = key.stride() as f32 * CELL;
                let looks = least(&|| {
                    for n in 0..65 * 65 {
                        let at = key.origin() + DVec2::new(f64::from(n % 65), f64::from(n / 65)) * f64::from(spacing);
                        std::hint::black_box(land::look(&land.woods, at.x, at.y, 100.0, 0.01, spacing).packed());
                    }
                });
                println!("{name}, level {level}, {spacing} m: {whole:.2} ms, {looks:.2} on what stands there");
            }
        }
    }
}
