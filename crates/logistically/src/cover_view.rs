//! Trees and rocks: the land's own [`Cover`](logistically_land::Cover), drawn.
//!
//! The simulation says what stands where and what has been done to it; this only picks a
//! model for each thing and sets it on the ground. There may be a hundred trees to the
//! hectare as far as the eye reaches, so how they are drawn goes by how far off they are
//! ([`PLAN`]):
//!
//! - close by, each tree, rock, stump and pile is its own model and casts its own shadow;
//! - beyond that a square of ground is one mesh, melted together from the simplest models
//!   the game has of each (`simple.rs`);
//! - farther off the pieces grow larger and are made of specks, and of only a share of the
//!   trees, each drawn wider to cover for those left out;
//! - and past the last of them, which fade out and take on its colour as they go, the ground
//!   itself is the colour of forest (`ground/land.rs`).
//!
//! Every piece is worked out on another thread from a copy of the land (`builders.rs`), the
//! coarsest first, and a coarse piece stands until all the finer ones that take its place
//! are there: nothing is ever missing for want of time, and no frame waits. What a frame
//! does put in place or take away is counted, so that a leap from one height to another is
//! made over several frames. A piece is worked out afresh when the simulation says something
//! in it has changed, and when the ground under it has moved.
//!
//! Clearing for the railway is the simulation's affair: a tree in the way of planned track
//! stands until a gang fells it. Only an untouched tree or rock on worked ground, or in a
//! town or a yard, is left out here, in case the simulation has not been told of the place.
use crate::{
    Launch,
    camera::{MainCamera, Rig},
    origin::{Pose, spot},
    pace::Pace,
    planting::{CLEAR_WITHIN, Clear, Stock},
    sim::Sim,
};
use bevy::{
    camera::visibility::VisibilityRange,
    light::NotShadowCaster,
    math::{DVec2, DVec3},
    platform::collections::{HashMap, HashSet},
    prelude::*,
};
use builders::{Builders, Copied, Made, Piece};
use logistically_assets::ModelLibrary;
use logistically_land::{Square, cover::Changed, region_of, square_middle};
use models::{Patterns, ground_look};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

pub mod biomes;
mod builders;
mod models;
mod simple;

/// How the pieces of one size are drawn.
struct Size {
    /// A piece nearer the eye than this, in metres, gives way to those of the next size down.
    within: f32,
    /// The share of the trees that are drawn, and how much wider each is drawn than it is.
    share: f32,
    wider: f32,
    /// How far they are let into the ground, in metres: far off, the ground is drawn from
    /// fewer heights and may lie lower than it does.
    sunk: f32,
    /// How far their colours go over to those the ground has for its forest from far off,
    /// from 0 to 1, so that the last of the trees and the ground beyond them are of one shade.
    blended: f32,
    shadows: bool,
}

/// The sizes of piece, by [`Piece::size`]: 240 m of models, then 240 m, 480 m, 960 m and
/// 1,920 m to a mesh.
const PLAN: [Size; Piece::LARGEST as usize + 1] = [
    Size { within: 0.0, share: 1.0, wider: 1.0, sunk: 0.0, blended: 0.0, shadows: true },
    Size { within: 500.0, share: 1.0, wider: 1.0, sunk: 0.0, blended: 0.0, shadows: true },
    Size { within: 1_500.0, share: 0.55, wider: 1.3, sunk: 0.3, blended: 0.35, shadows: true },
    Size { within: 3_200.0, share: 0.20, wider: 2.0, sunk: 0.8, blended: 0.65, shadows: false },
    Size { within: 6_000.0, share: 0.07, wider: 3.0, sunk: 1.5, blended: 0.85, shadows: false },
];
/// Nothing is drawn farther from the eye than this, in metres.
const REACH: f32 = 12_500.0;
/// The largest pieces fade out between these distances from the eye to their middles, in
/// metres, until only the ground's own colour is left.
const FADE: std::ops::Range<f32> = 6_500.0..13_000.0;
/// What has once been drawn finer stays so until it is this much farther off than it had to
/// be, so that nothing flits to and fro as the camera creeps.
const LINGER: f32 = 1.12;
/// Meshes put in place in one frame, and vertices in them; and models set up or taken away
/// in one frame. The last of each may go over.
const MESHES_AT_ONCE: usize = 4;
const VERTICES_AT_ONCE: usize = 120_000;
const MODELS_AT_ONCE: usize = 900;
/// Pieces are kept once worked out, shown or not, until they come to this many vertices of
/// 24 bytes. Then those unused for longest are let go, so many a frame.
const KEPT: usize = 8_000_000;
const DROPPED_AT_ONCE: usize = 3;
/// Seconds from one copy of the land to the next while it is being changed.
const COPY_EVERY: f32 = 0.25;
/// Seconds that pieces of each size wait to be worked out again after a change. A tree
/// felled is hardly seen from far off, and a large piece is a good deal of work.
const PATIENCE: [f32; Piece::LARGEST as usize + 1] = [0.0, 0.0, 1.0, 4.0, 8.0];
/// Squares looked over in one frame for ground that has moved under them. The whole view
/// is gone round in a second or two.
const LOOKED_OVER: usize = 16;
/// Changes remembered for the sake of pieces being built when they came.
const CHANGES_KEPT: usize = 4_096;
/// The longest a frame of a scripted run waits for what it is to show.
const SCRIPT_WAITS: Duration = Duration::from_millis(500);

/// A mesh of a piece of country, or the knowledge that nothing stands there.
struct Drawn {
    entity: Option<Entity>,
    ground: f32,
    vertices: usize,
    /// The frame it was last of use in.
    seen: u32,
    looks: Vec<(Square, u64)>,
    age: Age,
}

/// The models standing in a square, by their marks: see [`models::Placed`].
struct Standing {
    models: HashMap<u64, Entity>,
    looks: Vec<(Square, u64)>,
    age: Age,
}

/// Whether something is still as the land is.
#[derive(Clone, Copy, Default)]
struct Age {
    /// When the land under it changed, if it has not been worked out again since.
    stale: Option<f32>,
    /// The first copy of the land to have that change.
    changed: u64,
}

impl Age {
    fn note(&mut self, now: f32, first: u64) {
        self.stale.get_or_insert(now);
        self.changed = first;
    }
}

#[derive(Resource, Default)]
struct CoverView {
    builders: Builders,
    patterns: Option<Arc<Patterns>>,
    pieces: HashMap<Piece, Drawn>,
    vertices: usize,
    near: HashMap<Square, Standing>,
    /// Squares whose models have been worked out and wait to be set up.
    waiting: HashMap<Square, Made>,
    /// The meshes to be seen now.
    shown: HashSet<Piece>,
    /// Pieces drawn as smaller ones, and the largest within reach.
    split: HashSet<Piece>,
    within: HashSet<Piece>,
    frame: u32,
    /// The land as last copied; whether it has changed since; and when it was copied.
    land: Option<Copied>,
    changed: bool,
    copied: f32,
    /// Counts the copies, and the worlds.
    stamp: u64,
    world: u32,
    /// The squares lately changed, with the first copy of the land to have each change; and
    /// the first copy that has all the changes no longer in the list.
    changes: Vec<(u64, Square)>,
    outdone: u64,
    /// The yards as they were when last looked at.
    yards: (u32, HashMap<Square, u64>),
    /// Squares still to be looked over on this round.
    round: Vec<Square>,
}

pub struct CoverViewPlugin;

impl Plugin for CoverViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CoverView>()
            .add_systems(Startup, |mut stock: ResMut<Stock>| stock.want(models::wanted()))
            .add_systems(crate::sim::Replaced, forget)
            .add_systems(Update, (note_changes, look_over, draw).chain().after(crate::sim::tick));
    }
}

impl CoverView {
    /// Takes note that something in a square is no longer as it was drawn.
    fn touch(&mut self, square: Square, now: f32) {
        // Whatever copy is made next is the first to have it.
        let first = self.stamp + 1;
        for size in 1..=Piece::LARGEST {
            if let Some(drawn) = self.pieces.get_mut(&Piece::of(size, square)) {
                drawn.age.note(now, first);
            }
        }
        if let Some(standing) = self.near.get_mut(&square) {
            standing.age.note(now, first);
        }
        self.changes.push((first, square));
        self.changed = true;
    }

    /// Whether something in a piece has changed since the copy of the land it was built from.
    fn is_outdone(&self, made: &Made, sim: &Sim) -> bool {
        let cover = &sim.land.cover;
        made.stamp < self.outdone
            || self.changes.iter().any(|(first, square)| *first > made.stamp && made.piece.holds(*square))
            || (cover.revision() != made.revision
                && match cover.changed_since(made.revision) {
                    Changed::Everywhere => true,
                    Changed::Regions(regions) => made.piece.squares().any(|square| regions.contains(&region_of(square))),
                })
    }

    /// The age of a piece just built in place of one that was `was` old.
    fn age_of(&self, made: &Made, was: Option<Age>, sim: &Sim, now: f32) -> Age {
        match was {
            Some(age) if age.stale.is_some() && age.changed > made.stamp => age,
            _ if self.is_outdone(made, sim) => {
                // The last copy has it, unless there is a change that no copy has yet.
                Age { stale: Some(now), changed: self.stamp + u64::from(self.changed) }
            }
            _ => Age::default(),
        }
    }
}

/// Hears from the simulation, and from whoever keeps the yards, which squares have changed.
fn note_changes(time: Res<Time>, mut sim: ResMut<Sim>, clear: Option<Res<Clear>>, mut view: ResMut<CoverView>, mut seen: Local<u64>) {
    let _timed = crate::pace::Timed::new("trees changed");
    let (view, now) = (&mut *view, time.elapsed_secs());
    // Looked at first: to ask for the changes is to count the simulation as changed.
    let revision = sim.land.cover.revision();
    if std::mem::replace(&mut *seen, revision) != revision {
        view.changed = true;
    }
    for square in sim.land.cover.take_changes() {
        view.touch(square, now);
    }
    if let Some(clear) = clear.filter(|clear| clear.version != view.yards.0) {
        let old = std::mem::replace(&mut view.yards, (clear.version, clear.looks().clone())).1;
        // Yards come into the reckoning and go out of it at its edge, as the camera moves.
        let middle = clear.middle();
        let near = |square: &Square| square_middle(*square).distance(middle) < CLEAR_WITHIN - 500.0;
        let other = |square: &Square| old.get(square) != clear.looks().get(square);
        let squares: HashSet<Square> = old.keys().chain(clear.looks().keys()).copied().collect();
        for square in squares.into_iter().filter(|square| near(square) && other(square)) {
            view.touch(square, now);
        }
        view.changed = true;
    }
    if view.changes.len() > CHANGES_KEPT {
        view.outdone = view.stamp + 1;
        view.changes.clear();
    }
}

/// Goes round the squares a few at a time, looking for ground that has moved.
fn look_over(time: Res<Time>, sim: Res<Sim>, mut view: ResMut<CoverView>) {
    let _timed = crate::pace::Timed::new("trees looked over");
    let (view, now) = (&mut *view, time.elapsed_secs());
    if view.round.is_empty() {
        view.round.extend(view.near.keys());
        view.round.extend(view.shown.iter().filter(|piece| piece.size <= 2).flat_map(|piece| piece.squares()));
    }
    for _ in 0..LOOKED_OVER {
        let Some(square) = view.round.pop() else {
            return;
        };
        let look = ground_look(&sim.land.terrain, square);
        let differs = |looks: &[(Square, u64)], age: &Age| {
            let known = looks.iter().find(|(known, _)| *known == square).map_or(0, |(_, look)| *look);
            age.stale.is_none() && known != look
        };
        let near = view.near.get(&square).is_some_and(|standing| differs(&standing.looks, &standing.age));
        let far = (1..=2).any(|size| {
            view.pieces.get(&Piece::of(size, square)).is_some_and(|drawn| differs(&drawn.looks, &drawn.age))
        });
        if near || far {
            view.touch(square, now);
        }
    }
}

/// The world has been replaced: its trees and rocks go.
fn forget(mut commands: Commands, mut view: ResMut<CoverView>) {
    let old = std::mem::take(&mut *view);
    let models = old.near.into_values().flat_map(|standing| standing.models.into_values());
    for entity in old.pieces.into_values().filter_map(|drawn| drawn.entity).chain(models) {
        commands.entity(entity).despawn();
    }
    // The threads go on, but what they are at is thrown away when it comes.
    old.builders.order(None, std::iter::empty());
    *view = CoverView { builders: old.builders, patterns: old.patterns, stamp: old.stamp, world: old.world + 1, ..default() };
}

/// What is to be seen from where the eye is.
#[derive(Default)]
struct Picked {
    /// The pieces to show, with how far off each is.
    show: Vec<(Piece, f32)>,
    /// Every piece there is that is of any use, shown or not.
    used: Vec<Piece>,
    split: HashSet<Piece>,
    /// The pieces missing, with how badly each is wanted, least first: how far off it is, in
    /// its own breadths, so that the nearest and the largest come first.
    want: Vec<(f32, Piece)>,
}

struct Eye {
    at: DVec3,
    /// Which way it looks, in plan.
    ahead: DVec2,
}

impl Eye {
    fn wants(&self, piece: Piece, distance: f32) -> f32 {
        let away = piece.middle() - self.at.xz();
        let behind = away.dot(self.ahead) < -piece.across();
        distance / piece.across() as f32 * if behind { 2.0 } else { 1.0 }
    }
}

/// Decides what to show of a piece and what is missing. Answers whether there is anything to
/// show for it. `above` is how high the ground lies in the piece this is part of. It runs
/// for some hundreds of pieces every frame and must not read the land.
fn pick(piece: Piece, above: f32, eye: &Eye, view: &CoverView, picked: &mut Picked) -> bool {
    let there = view.pieces.get(&piece);
    let ground = there.map_or(above, |drawn| drawn.ground);
    let distance = piece.distance(eye.at, ground);
    if there.is_none() {
        picked.want.push((eye.wants(piece, distance), piece));
        return false;
    }
    picked.used.push(piece);
    let linger = if view.split.contains(&piece) { LINGER } else { 1.0 };
    if piece.size > 1 && distance < PLAN[usize::from(piece.size)].within * linger {
        picked.split.insert(piece);
        let so_far = picked.show.len();
        let mut all = true;
        for quarter in piece.quarters() {
            all &= pick(quarter, ground, eye, view, picked);
        }
        if all {
            return true;
        }
        picked.show.truncate(so_far);
    }
    picked.show.push((piece, distance));
    true
}

fn draw(
    mut commands: Commands,
    (time, launch, pace): (Res<Time>, Res<Launch>, Res<Pace>),
    sim: Res<Sim>,
    (rig, camera): (Res<Rig>, Single<&Pose, With<MainCamera>>),
    clear: Res<Clear>,
    (stock, library): (Res<Stock>, Res<ModelLibrary>),
    mut meshes: ResMut<Assets<Mesh>>,
    mut view: ResMut<CoverView>,
    mut told: Local<bool>,
) {
    let _timed = crate::pace::Timed::new("trees");
    // Wait for every model, so that nothing is drawn as the wrong thing and left so.
    if !stock.is_settled() || clear.version == 0 {
        return;
    }
    let (view, now, began) = (&mut *view, time.elapsed_secs(), Instant::now());
    let patterns = view.patterns.get_or_insert_with(|| Arc::new(Patterns::new(&stock, &library))).clone();
    // A run that plays a script waits for its trees, so that its pictures are always the
    // same, unless it is the frames themselves that are being timed.
    let waits = launch.scripted() && !pace.is_timing();
    view.frame += 1;

    if view.land.is_none() || (view.changed && (waits || now - view.copied >= COPY_EVERY)) {
        let _timed = crate::pace::Timed::new("land copied for the trees");
        view.stamp += 1;
        (view.changed, view.copied) = (false, now);
        view.land = Some(Copied {
            terrain: Arc::new(sim.land.terrain.snapshot()),
            cover: Arc::new(sim.land.cover.snapshot()),
            yards: clear.yards().clone(),
            patterns,
            stamp: view.stamp,
            world: view.world,
        });
    }

    let ahead = camera.turn * Vec3::NEG_Z;
    let eye = Eye { at: camera.at, ahead: DVec2::new(ahead.x.into(), ahead.z.into()).normalize_or_zero() };
    let mut next = view.builders.collect(Duration::ZERO);
    let (mut placed, mut vertices) = (0, 0);
    let (picked, near) = loop {
        // What has been built since last frame. The graphics card has to take each mesh in,
        // which is not free, so only so many are put in place and the rest wait their turn.
        while let Some(made) = next.take() {
            if made.world == view.world {
                placed += usize::from(made.built.mesh.is_some());
                vertices += made.built.vertices;
                take_in(&mut commands, &mut meshes, &stock, view, &sim, made, now);
            }
            if waits || (placed < MESHES_AT_ONCE && vertices < VERTICES_AT_ONCE) {
                next = view.builders.collect(Duration::ZERO);
            }
        }
        let picked = pick_all(&eye, rig.focus.y as f32, view);
        let near: Vec<(Square, f32)> = picked
            .show
            .iter()
            .filter(|(piece, distance)| {
                let linger = if view.near.contains_key(&(piece.x, piece.z)) { LINGER } else { 1.0 };
                piece.size == 1 && *distance < PLAN[1].within * linger
            })
            .map(|(piece, distance)| ((piece.x, piece.z), *distance))
            .collect();
        let missing = order(view, &eye, &picked, &near, now);
        if !waits || missing == 0 || began.elapsed() > SCRIPT_WAITS {
            break (picked, near);
        }
        next = view.builders.collect(Duration::from_millis(50));
    };

    let most = if waits { usize::MAX } else { MODELS_AT_ONCE };
    set_up(&mut commands, &stock, view, &sim, &near, (most, now));

    // Show and hide. A mesh gives way to the models in its square once they are there.
    let showing: HashSet<Piece> = picked
        .show
        .iter()
        .map(|(piece, _)| *piece)
        .filter(|piece| piece.size > 1 || !view.near.contains_key(&(piece.x, piece.z)))
        .collect();
    let entity = |piece: &Piece| view.pieces.get(piece).and_then(|drawn| drawn.entity);
    for entity in showing.difference(&view.shown).filter_map(entity) {
        commands.entity(entity).insert(Visibility::Visible);
    }
    for entity in view.shown.difference(&showing).filter_map(entity) {
        commands.entity(entity).insert(Visibility::Hidden);
    }
    view.shown = showing;
    for piece in &picked.used {
        if let Some(drawn) = view.pieces.get_mut(piece) {
            drawn.seen = view.frame;
        }
    }
    let models: usize = view.near.values().map(|standing| standing.models.len()).sum();
    crate::pace::count("trees and rocks as models", models);
    crate::pace::count("meshes of woods shown", view.shown.len());
    crate::pace::count("meshes of woods wanted", picked.want.len());
    if picked.want.is_empty() && !*told && !picked.show.is_empty() && view.waiting.is_empty() {
        *told = true;
        info!(
            "Trees and rocks: {models} models in {} squares, and {} meshes of {} vertices beyond",
            view.near.len(),
            view.shown.len(),
            view.shown.iter().filter_map(|piece| view.pieces.get(piece)).map(|drawn| drawn.vertices).sum::<usize>(),
        );
    }
    view.split = picked.split;
    let within = |piece: &Piece| piece.size == Piece::LARGEST;
    view.within = picked.used.into_iter().filter(within).collect();
    let_go(&mut commands, view);
}

/// Everything within reach, a largest piece at a time. `level` is how high ground not looked at
/// yet is taken to lie.
fn pick_all(eye: &Eye, level: f32, view: &CoverView) -> Picked {
    let mut picked = Picked::default();
    let across = Piece { size: Piece::LARGEST, x: 0, z: 0 }.across();
    let reach = f64::from(REACH * LINGER);
    let index = |v: f64| (v / across).floor() as i32;
    // From high enough up there is nothing within reach at all.
    let height = (eye.at.y - 4_500.0).max(0.0);
    if height > reach {
        return picked;
    }
    for x in index(eye.at.x - reach)..=index(eye.at.x + reach) {
        for z in index(eye.at.z - reach)..=index(eye.at.z + reach) {
            let piece = Piece { size: Piece::LARGEST, x, z };
            let ground = view.pieces.get(&piece).map_or(level, |drawn| drawn.ground);
            let linger = if view.within.contains(&piece) { LINGER } else { 1.0 };
            if piece.distance(eye.at, ground) < REACH * linger {
                pick(piece, level, eye, view, &mut picked);
            }
        }
    }
    picked
}

/// Tells the threads what to do next, the most wanted first: models close by, then what is
/// missing, then what has changed. Answers with how much of it must be there for the view
/// to be whole.
fn order(view: &CoverView, eye: &Eye, picked: &Picked, near: &[(Square, f32)], now: f32) -> usize {
    let mut want = picked.want.clone();
    for (square, distance) in near {
        let piece = Piece { size: 0, x: square.0, z: square.1 };
        let stale = view.near.get(square).is_none_or(|standing| standing.age.stale.is_some());
        if stale && !view.waiting.contains_key(square) {
            want.push((0.5 * eye.wants(piece, *distance), piece));
        }
    }
    for (piece, distance) in &picked.show {
        let stale = view.pieces.get(piece).and_then(|drawn| drawn.age.stale);
        if stale.is_some_and(|since| now - since >= PATIENCE[usize::from(piece.size)]) {
            want.push((eye.wants(*piece, *distance), *piece));
        }
    }
    want.sort_by(|a, b| a.0.total_cmp(&b.0));
    view.builders.order(view.land.clone(), want.iter().map(|(_, piece)| *piece));
    want.len()
}

/// Puts a piece in place as it was built, hidden until it is picked. One of models waits to
/// be set up.
fn take_in(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    stock: &Stock,
    view: &mut CoverView,
    sim: &Sim,
    made: Made,
    now: f32,
) {
    let piece = made.piece;
    if piece.size == 0 {
        view.waiting.insert((piece.x, piece.z), made);
        return;
    }
    let old = view.pieces.remove(&piece);
    let age = view.age_of(&made, old.as_ref().map(|drawn| drawn.age), sim, now);
    let seen = old.as_ref().map_or(view.frame, |drawn| drawn.seen);
    if let Some(old) = old {
        view.vertices -= old.vertices;
        if let Some(entity) = old.entity {
            commands.entity(entity).despawn();
        }
    }
    let shown = view.shown.contains(&piece);
    let entity = made.built.mesh.map(|(mesh, bounds)| {
        let mut entity = commands.spawn((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(stock.soft.clone()),
            Pose::at(spot(piece.middle(), 0.0)),
            bounds,
            if shown { Visibility::Visible } else { Visibility::Hidden },
        ));
        if !PLAN[usize::from(piece.size)].shadows {
            entity.insert(NotShadowCaster);
        }
        if piece.size == Piece::LARGEST {
            entity.insert(VisibilityRange { start_margin: 0.0..0.0, end_margin: FADE, use_aabb: false });
        }
        entity.id()
    });
    view.vertices += made.built.vertices;
    let (ground, vertices, looks) = (made.built.ground, made.built.vertices, made.built.looks);
    view.pieces.insert(piece, Drawn { entity, ground, vertices, seen, looks, age });
}

/// Sets up the models in the squares close by that have been worked out, the nearest first,
/// and takes away those in squares no longer close by: no more in all than about so many.
/// Where a square is there already only what differs is changed.
fn set_up(commands: &mut Commands, stock: &Stock, view: &mut CoverView, sim: &Sim, near: &[(Square, f32)], (most, now): (usize, f32)) {
    let wanted: HashSet<Square> = near.iter().map(|(square, _)| *square).collect();
    view.waiting.retain(|square, _| wanted.contains(square));
    let mut done = 0;
    let mut ready: Vec<&(Square, f32)> = near.iter().filter(|(square, _)| view.waiting.contains_key(square)).collect();
    ready.sort_by(|a, b| a.1.total_cmp(&b.1));
    for (square, _) in ready {
        if done >= most {
            break;
        }
        let Some(made) = view.waiting.remove(square) else { continue };
        let (mut old, was) = match view.near.remove(square) {
            Some(standing) => (standing.models, Some(standing.age)),
            None => (HashMap::default(), None),
        };
        let age = view.age_of(&made, was, sim, now);
        let mut models = HashMap::with_capacity_and_hasher(made.built.placed.len(), default());
        for placed in made.built.placed {
            let entity = old.remove(&placed.mark).unwrap_or_else(|| {
                done += 1;
                let look = (Mesh3d(placed.model.mesh), MeshMaterial3d(stock.material.clone()), placed.model.aabb);
                commands.spawn((look, placed.pose)).id()
            });
            models.insert(placed.mark, entity);
        }
        done += old.len();
        for entity in old.into_values() {
            commands.entity(entity).despawn();
        }
        view.near.insert(*square, Standing { models, looks: made.built.looks, age });
    }
    let gone: Vec<Square> = view.near.keys().filter(|square| !wanted.contains(*square)).copied().collect();
    for square in gone {
        if done >= most {
            break;
        }
        let Some(standing) = view.near.remove(&square) else { continue };
        done += standing.models.len();
        for entity in standing.models.into_values() {
            commands.entity(entity).despawn();
        }
    }
}

/// Lets go of the pieces unused for longest, once there are too many.
fn let_go(commands: &mut Commands, view: &mut CoverView) {
    if view.vertices <= KEPT {
        return;
    }
    let mut idle: Vec<(u32, Piece)> =
        view.pieces.iter().filter(|(_, drawn)| drawn.seen != view.frame).map(|(piece, drawn)| (drawn.seen, *piece)).collect();
    idle.sort_unstable_by_key(|(seen, _)| *seen);
    for (_, piece) in idle.into_iter().take(DROPPED_AT_ONCE) {
        if let Some(drawn) = view.pieces.remove(&piece) {
            view.vertices -= drawn.vertices;
            if let Some(entity) = drawn.entity {
                commands.entity(entity).despawn();
            }
        }
    }
}
