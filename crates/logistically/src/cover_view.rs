//! Trees and rocks: the land's own [`Cover`](logistically_land::Cover), drawn.
//!
//! The simulation says what stands where and what has been done to it; this only picks a
//! model for each thing and sets it on the ground. The land is far too big to show all
//! of it, so squares are drawn near where the camera looks, nearest first, and taken
//! away again behind it. A square is drawn afresh when the simulation says something in
//! it has changed, and when the ground under it has moved.
//!
//! Clearing for the railway is the simulation's affair: a tree in the way of planned track
//! stands until a gang fells it. Only an untouched tree or rock on worked ground, or in a
//! town or a yard, is left out here, in case the simulation has not been told of the place.
use crate::{
    camera::Rig,
    planting::{Clear, Stock, chance, ground_up, leaning},
    sim::Sim,
};
use bevy::{math::DVec2, platform::collections::HashMap, prelude::*};
use logistically_assets::ModelLibrary;
use logistically_land::{
    CELL, SampleRect, Square, Terrain,
    cover::{Form, Kind, RockStage, SizeClass, Species, Stage, Thing, TreeStage},
    square_middle, squares_near,
    squares::SQUARE,
};
use std::hash::{Hash, Hasher};

/// Squares are drawn within this distance of where the camera looks: at least `NEAR`,
/// more as the camera draws back, never more than `FAR`. All in metres.
const NEAR: f64 = 1_600.0;
const FAR: f64 = 2_800.0;
/// With the camera farther off than this, trees are too small to see and none stand.
const OUT_OF_SIGHT: f32 = 7_000.0;
/// Squares newly drawn in one frame, and squares drawn afresh.
const AT_ONCE: usize = 3;
const AFRESH_AT_ONCE: usize = 4;
/// Squares looked over in one frame for ground that has moved under them. The whole view
/// is gone round in a few seconds.
const LOOKED_OVER: usize = 4;
/// How far each thing is let into the ground, in metres for a thing of size 1. The models
/// of rocks already run on below their origins.
const TREE_SUNK: f32 = 0.10;
const ROCK_SUNK: f32 = 0.04;
/// How far a rock leans with the ground, from 0 (upright) to 1 (square with it).
const ROCK_LEAN: f32 = 0.7;
const OUTCROP_LEAN: f32 = 0.35;
/// Stumps and felled trees within a cell this many metres across make a group, and a
/// group of at least `GROUP` has this chance of a pile of logs or brush beside it.
const PILE_CELL: f64 = 40.0;
const GROUP: usize = 5;
const PILE_CHANCE: f32 = 0.6;

struct Drawn {
    entities: Vec<Entity>,
    /// What the square looked like when it was drawn: see [`signature`].
    signature: u64,
}

#[derive(Resource, Default)]
struct CoverView {
    squares: HashMap<Square, Drawn>,
    /// Squares to draw afresh, soonest first.
    stale: Vec<Square>,
    /// Squares still to be looked over on this round.
    round: Vec<Square>,
}

pub struct CoverViewPlugin;

impl Plugin for CoverViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CoverView>()
            .add_systems(Startup, ask)
            .add_systems(crate::sim::Replaced, forget)
            .add_systems(Update, (note_changes, look_over, draw).chain().after(crate::sim::tick));
    }
}

fn species_key(species: Species) -> &'static str {
    match species {
        Species::Conifer => "tree_conifer",
        Species::TallConifer => "tree_conifer_tall",
        Species::Pine => "tree_pine",
        Species::Birch => "tree_birch",
        Species::Broadleaf => "tree_broadleaf",
        Species::SmallBroadleaf => "tree_broadleaf_small",
        Species::WideBroadleaf => "tree_broadleaf_wide",
        Species::Snag => "tree_snag",
        Species::SaplingConifer => "tree_sapling_conifer",
        Species::SaplingBroadleaf => "tree_sapling_broadleaf",
    }
}

fn form_key(form: Form) -> &'static str {
    match form {
        Form::Boulder => "rock",
        Form::LargeBoulder => "rock_large",
        Form::Slab => "rock_slab",
        Form::Outcrop => "rock_outcrop",
    }
}

/// The models that will do for a thing as it is, best first. If the game has none of
/// them the thing is not drawn.
fn models_for(thing: &Thing) -> Vec<String> {
    match (thing.kind, thing.stage) {
        (Kind::Tree(species), Stage::Tree(TreeStage::Standing)) => {
            let like: &[&str] = match species {
                Species::Conifer | Species::TallConifer | Species::Pine | Species::SaplingConifer => {
                    &["tree_conifer", "tree_conifer_tall"]
                }
                // A dead trunk is nothing like a tree in leaf.
                Species::Snag => &[],
                _ => &["tree_broadleaf", "tree_broadleaf_small"],
            };
            std::iter::once(species_key(species)).chain(like.iter().copied()).map(str::to_owned).collect()
        }
        (Kind::Tree(species), stage) => {
            let stumps = match thing.size_class() {
                Some(SizeClass::Large) => ["stump_large", "stump"],
                _ => ["stump", "stump_large"],
            };
            let felled = (stage == Stage::FELLED).then(|| format!("{}_felled", species_key(species)));
            felled.into_iter().chain(stumps.map(str::to_owned)).collect()
        }
        (Kind::Rock(form), stage) => {
            let whole = form_key(form);
            match stage {
                Stage::Rock(RockStage::Drilled) => vec![format!("{whole}_drilled"), whole.to_owned()],
                // A rock blown up must not be seen standing there whole.
                Stage::Rock(RockStage::Blasted) => vec![format!("{whole}_blasted")],
                _ => vec![whole.to_owned(), "rock".to_owned()],
            }
        }
    }
}

fn ask(mut stock: ResMut<Stock>) {
    let trees = Species::ALL.iter().flat_map(|s| [species_key(*s).to_owned(), format!("{}_felled", species_key(*s))]);
    let rocks = Form::ALL
        .iter()
        .flat_map(|f| ["", "_drilled", "_blasted"].map(|state| format!("{}{state}", form_key(*f))));
    let left = ["stump", "stump_large", "log_pile", "brush_pile"].map(str::to_owned);
    stock.want(trees.chain(rocks).chain(left));
}

/// Whether a thing is drawn at all: one that has been worked on always is.
fn shows(thing: &Thing, terrain: &Terrain, clear: &Clear) -> bool {
    !thing.stage.is_untouched() || clear.tall_may_stand(terrain, thing.at, thing.radius() * 0.8)
}

/// Whether the railway has ever dug or filled anywhere in a square.
fn is_worked(terrain: &Terrain, square: Square) -> bool {
    let cell = f64::from(CELL);
    let first = |n: i32| (f64::from(n) * SQUARE / cell).floor() as i32;
    let across = (SQUARE / cell).ceil() as i32;
    let min = (first(square.0), first(square.1));
    !terrain.stored_in(SampleRect { min, max: (min.0 + across, min.1 + across) }).is_empty()
}

/// A number that stays the same for as long as what is drawn in a square would: which
/// things show, and the height of the ground under each where it may have been moved.
fn signature(things: &[Thing], terrain: &Terrain, square: Square, clear: &Clear) -> u64 {
    let mut hasher = std::hash::DefaultHasher::new();
    let worked = is_worked(terrain, square);
    for thing in things {
        let shows = shows(thing, terrain, clear);
        shows.hash(&mut hasher);
        if worked && shows {
            terrain.height_at(thing.at.x, thing.at.y).to_bits().hash(&mut hasher);
        }
    }
    hasher.finish()
}

/// Hears from the simulation which squares have changed.
fn note_changes(mut sim: ResMut<Sim>, mut view: ResMut<CoverView>) {
    for square in sim.land.cover.take_changes() {
        if view.squares.contains_key(&square) && !view.stale.contains(&square) {
            view.stale.push(square);
        }
    }
}

/// Goes round the squares a few at a time, looking for ground that has moved and for
/// things that are now in the way.
fn look_over(sim: Res<Sim>, clear: Res<Clear>, mut view: ResMut<CoverView>) {
    let view = &mut *view;
    if view.round.is_empty() {
        view.round.extend(view.squares.keys());
    }
    let (land, terrain) = (&sim.land, &sim.land.terrain);
    for _ in 0..LOOKED_OVER {
        let Some(square) = view.round.pop() else {
            return;
        };
        let Some(drawn) = view.squares.get(&square) else {
            continue;
        };
        let now = signature(&land.cover.things_in(terrain, square), terrain, square, &clear);
        if now != drawn.signature && !view.stale.contains(&square) {
            view.stale.push(square);
        }
    }
}

/// The world has been replaced: its trees and rocks go.
fn forget(mut commands: Commands, mut view: ResMut<CoverView>) {
    for entity in std::mem::take(&mut *view).squares.into_values().flat_map(|drawn| drawn.entities) {
        commands.entity(entity).despawn();
    }
}

fn draw(
    mut commands: Commands,
    sim: Res<Sim>,
    rig: Res<Rig>,
    clear: Res<Clear>,
    stock: Res<Stock>,
    library: Res<ModelLibrary>,
    mut view: ResMut<CoverView>,
    mut told: Local<bool>,
) {
    // Wait for every model, so that nothing is drawn as the wrong thing and left so.
    if !stock.is_settled() || clear.version == 0 {
        return;
    }
    let view = &mut *view;
    let focus = DVec2::new(f64::from(rig.focus.x), f64::from(rig.focus.z));
    let reach = if rig.distance > OUT_OF_SIGHT { 0.0 } else { (f64::from(rig.distance) * 2.0).clamp(NEAR, FAR) };

    // Take away squares well out of reach.
    view.squares.retain(|square, drawn| {
        let keep = reach > 0.0 && square_middle(*square).distance(focus) <= reach + SQUARE * 2.0;
        if !keep {
            for entity in drawn.entities.drain(..) {
                commands.entity(entity).despawn();
            }
        }
        keep
    });
    if reach <= 0.0 {
        view.stale.clear();
        return;
    }

    // Squares that have changed first, then the nearest that are missing.
    let afresh = view.stale.len().min(AFRESH_AT_ONCE);
    let mut now: Vec<Square> = view.stale.drain(..afresh).filter(|s| view.squares.contains_key(s)).collect();
    now.extend(squares_near(focus, reach).into_iter().filter(|s| !view.squares.contains_key(s)).take(AT_ONCE));
    if now.is_empty() && !*told {
        *told = true;
        let things: usize = view.squares.values().map(|drawn| drawn.entities.len()).sum();
        info!("Trees and rocks: {things} in {} squares", view.squares.len());
    }
    let (land, terrain) = (&sim.land, &sim.land.terrain);
    for square in now {
        if let Some(old) = view.squares.remove(&square) {
            for entity in old.entities {
                commands.entity(entity).despawn();
            }
        }
        let things = land.cover.things_in(terrain, square);
        let signature = signature(&things, terrain, square, &clear);
        let mut entities = Vec::with_capacity(things.len());
        let mut put = |key: &str, shade: f32, pose: Transform| {
            if let Some(model) = stock.shade(key, shade) {
                let look = (Mesh3d(model.mesh.clone()), MeshMaterial3d(stock.material.clone()), model.aabb);
                entities.push(commands.spawn((look, pose)).id());
            }
        };
        for thing in things.iter().filter(|thing| shows(thing, terrain, &clear)) {
            if let Some(key) = models_for(thing).into_iter().find(|key| stock.has(key)) {
                let own = thing_number(thing);
                put(&key, chance(own.0, own.1, 20), pose(thing, terrain, library.size(&key).length));
            }
        }
        for (key, pose) in piles(&things, terrain) {
            put(key, 0.0, pose);
        }
        view.squares.insert(square, Drawn { entities, signature });
    }
}

/// Two numbers that are a thing's alone.
fn thing_number(thing: &Thing) -> (i32, i32) {
    let (square, slot) = (thing.id.square, i32::from(thing.id.slot));
    (square.0 * 4096 + slot, square.1 * 4096 + slot)
}

/// How a thing sits on the ground as the ground is now. `length` is its model's.
fn pose(thing: &Thing, terrain: &Terrain, length: f32) -> Transform {
    let (at, size) = (thing.at, thing.size);
    let height = |p: DVec2| terrain.height_at(p.x, p.y);
    let foot = |y: f32| Vec3::new(at.x as f32, y, at.y as f32);
    let yaw = -thing.turn;
    let (rotation, sunk) = match (thing.kind, thing.stage) {
        (Kind::Tree(_), Stage::FELLED) => {
            // Lies from its stump along its own front, up or down with the ground, over
            // whatever stands proud between.
            let flat = Quat::from_rotation_y(yaw) * Vec3::NEG_Z;
            let along = DVec2::new(f64::from(flat.x), f64::from(flat.z));
            let reach = f64::from((length * size).max(1.0));
            let base = height(at);
            let rise = [0.5, 0.75, 1.0]
                .map(|share| (height(at + along * reach * share) - base) / (reach * share) as f32)
                .into_iter()
                .fold(f32::MIN, f32::max);
            (Transform::default().looking_to(flat + Vec3::Y * rise, Vec3::Y).rotation, 0.05)
        }
        // Trees grow straight up whatever the ground does; so do their stumps.
        (Kind::Tree(_), _) => (Quat::from_rotation_y(yaw), TREE_SUNK),
        (Kind::Rock(form), stage) => {
            let span = f64::from(form.across() * size) * 0.5;
            let up = ground_up(terrain, at, span.max(1.0));
            // Rubble lies as the ground does; a whole rock rises out of it.
            let lean = match (stage, form) {
                (Stage::Rock(RockStage::Blasted), _) => 1.0,
                (_, Form::Outcrop) => OUTCROP_LEAN,
                _ => ROCK_LEAN,
            };
            // What of the slope it does not lean with leaves its downhill side in the air.
            let slope = Vec2::new(up.x, up.z).length() / up.y.max(0.2);
            let hanging = (1.0 - lean) * slope * span as f32 * 0.6;
            (leaning(up, lean, yaw), if stage == Stage::BLASTED { 0.0 } else { ROCK_SUNK + hanging / size })
        }
    };
    Transform { translation: foot(height(at) - sunk * size), rotation, scale: Vec3::splat(size) }
}

/// Piles of logs and brush beside groups of trees that have been cut, worked out from the
/// trees so that they are the same each time.
fn piles(things: &[Thing], terrain: &Terrain) -> Vec<(&'static str, Transform)> {
    let mut groups: HashMap<(i32, i32), Vec<&Thing>> = HashMap::default();
    for thing in things.iter().filter(|t| t.is_tree() && !t.stage.is_untouched()) {
        let cell = (thing.at / PILE_CELL).floor();
        groups.entry((cell.x as i32, cell.y as i32)).or_default().push(thing);
    }
    let mut found = Vec::new();
    for (cell, cut) in groups {
        if cut.len() < GROUP || chance(cell.0, cell.1, 21) > PILE_CHANCE {
            continue;
        }
        // The clearest of a few places near the middle of them.
        let middle = cut.iter().map(|t| t.at).sum::<DVec2>() / cut.len() as f64;
        let room = |at: DVec2| things.iter().map(|t| t.at.distance(at) - t.radius()).fold(f64::MAX, f64::min);
        let best = (0..8)
            .map(|i| middle + DVec2::from_angle(f64::from(i) * 0.785) * f64::from(3.0 + 6.0 * chance(cell.0, cell.1, 30 + i)))
            .max_by(|a, b| room(*a).total_cmp(&room(*b)));
        let Some(at) = best.filter(|at| room(*at) > 2.2) else {
            continue;
        };
        let key = if chance(cell.0, cell.1, 22) < 0.5 { "log_pile" } else { "brush_pile" };
        let up = ground_up(terrain, at, 2.0);
        found.push((
            key,
            Transform::from_xyz(at.x as f32, terrain.height_at(at.x, at.y) - 0.05, at.y as f32)
                .with_rotation(leaning(up, 1.0, chance(cell.0, cell.1, 23) * std::f32::consts::TAU)),
        ));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use logistically_land::{Cover, ThingId};

    fn thing(kind: Kind, stage: Stage) -> Thing {
        Thing { id: ThingId { square: (0, 0), slot: 0 }, kind, at: DVec2::new(400.0, 900.0), size: 1.0, turn: 0.7, stage }
    }

    #[test]
    fn each_stage_asks_for_its_own_model_first() {
        let oak = Kind::Tree(Species::WideBroadleaf);
        let first = |kind, stage| models_for(&thing(kind, stage)).remove(0);
        assert_eq!(first(oak, Stage::Tree(TreeStage::Standing)), "tree_broadleaf_wide");
        assert_eq!(first(oak, Stage::FELLED), "tree_broadleaf_wide_felled");
        assert_eq!(first(oak, Stage::STUMP), "stump_large");
        assert_eq!(first(Kind::Tree(Species::Birch), Stage::STUMP), "stump");
        assert_eq!(first(Kind::Rock(Form::Slab), Stage::DRILLED), "rock_slab_drilled");
        assert_eq!(models_for(&thing(Kind::Rock(Form::Slab), Stage::BLASTED)), ["rock_slab_blasted"]);
    }

    #[test]
    fn a_felled_tree_lies_along_its_front_on_the_ground() {
        let terrain = Terrain::new(1870);
        let tree = thing(Kind::Tree(Species::Conifer), Stage::FELLED);
        let pose = pose(&tree, &terrain, 13.0);
        let tip = pose.transform_point(Vec3::new(0.0, 0.0, -13.0));
        let ground = terrain.height_at(f64::from(tip.x), f64::from(tip.z));
        assert!(tip.y > ground - 0.6 && tip.y < ground + 3.0, "the top is {} over the ground", tip.y - ground);
        // Turned from east toward south, the front (north before turning) goes toward east.
        assert!(tip.x > 400.0 && tip.z < 900.0);
    }

    #[test]
    fn a_square_looks_different_once_the_ground_moves_under_a_stump() {
        let mut terrain = Terrain::new(1870);
        let mut cover = Cover::new(1870);
        let clear = Clear::default();
        let square = (-40..40)
            .flat_map(|x| (-40..40).map(move |z| (x, z)))
            .find(|s| cover.things_in(&terrain, *s).iter().filter(|t| t.is_tree()).count() > 50)
            .expect("there is a wood somewhere");
        let tree = *cover.things_in(&terrain, square).iter().find(|t| t.is_tree()).unwrap();
        cover.advance(&terrain, tree.id, Stage::STUMP);
        let look = |terrain: &Terrain| signature(&cover.things_in(terrain, square), terrain, square, &clear);
        let before = look(&terrain);
        assert_eq!(before, look(&terrain));
        let (ix, iz) = ((tree.at.x / 2.0).floor() as i32, (tree.at.y / 2.0).floor() as i32);
        let height = terrain.sample(ix, iz);
        terrain.set_sample(ix, iz, height - 2.0);
        assert_ne!(before, look(&terrain));
    }
}
