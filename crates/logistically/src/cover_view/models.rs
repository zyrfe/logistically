//! Which model each thing on the land is drawn as, and how it sits on the ground.
use crate::{
    origin::{Pose, spot},
    planting::{Baked, SHADES, Stock, chance, ground_up, leaning, shade_of},
};
use bevy::{
    math::DVec2,
    platform::collections::HashMap,
    prelude::*,
};
use logistically_assets::ModelLibrary;
use logistically_land::{
    CELL, SampleRect, Square, TILE, Terrain,
    cover::{Form, Kind, RockStage, SizeClass, Species, Stage, Thing, TreeStage},
    squares::SQUARE,
};
use std::{
    f32::consts::TAU,
    hash::{Hash, Hasher},
};

use super::simple::{Simple, Simples};

/// How far each thing is let into the ground, in metres for a thing of size 1. The models
/// of rocks already run on below their origins.
const TREE_SUNK: f32 = 0.10;
const ROCK_SUNK: f32 = 0.04;
/// How far a rock leans with the ground, from 0 (upright) to 1 (square with it).
const ROCK_LEAN: f32 = 0.7;
const OUTCROP_LEAN: f32 = 0.35;
/// Metres through the trunk, at breast height, of the tree that `stump_large` was made for:
/// the stumps of trees thicker than a metre are that one made larger to suit.
const STUMP_TRUNK: f32 = 0.95;
/// Stumps and felled trees within a cell this many metres across make a group, and a
/// group of at least `GROUP` has this chance of a pile of logs or brush beside it.
const PILE_CELL: f64 = 40.0;
const GROUP: usize = 5;
const PILE_CHANCE: f32 = 0.6;
const PILES: [&str; 2] = ["log_pile", "brush_pile"];
const STUMPS: [&str; 2] = ["stump", "stump_large"];

pub fn species_key(species: Species) -> &'static str {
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
        Species::Spruce => "tree_spruce",
        Species::GiantConifer => "tree_conifer_giant",
        Species::Cypress => "tree_cypress",
        Species::TallPine => "tree_pine_tall",
        Species::LiveOak => "tree_oak_live",
        Species::ScrubOak => "tree_oak_scrub",
        Species::Brush => "tree_brush",
        Species::Palmetto => "tree_palmetto",
        Species::Juniper => "tree_juniper",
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
                // A dead trunk is nothing like a tree in leaf.
                Species::Snag => &[],
                // Nor is a tall tree like scrub.
                s if s.is_brush() => &["bush", "bush_small"],
                Species::Juniper => &["tree_sapling_conifer"],
                s if s.is_conifer() => &["tree_conifer", "tree_conifer_tall"],
                _ => &["tree_broadleaf", "tree_broadleaf_small"],
            };
            std::iter::once(species_key(species)).chain(like.iter().copied()).map(str::to_owned).collect()
        }
        (Kind::Tree(species), stage) => {
            let stumps = match thing.size_class() {
                Some(SizeClass::Large | SizeClass::Great | SizeClass::Giant) => ["stump_large", "stump"],
                _ => STUMPS,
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

/// Every model trees and rocks are drawn with, near and far.
pub fn wanted() -> impl Iterator<Item = String> {
    let trees = Species::ALL.iter().flat_map(|s| ["", "_felled", "_far"].map(|state| format!("{}{state}", species_key(*s))));
    trees.chain(solid())
}

/// Those that are not trees, standing or lying.
fn solid() -> impl Iterator<Item = String> {
    let rocks =
        Form::ALL.iter().flat_map(|f| ["", "_drilled", "_blasted"].map(|state| format!("{}{state}", form_key(*f))));
    rocks.chain(STUMPS.into_iter().chain(PILES).map(str::to_owned))
}

/// The models as they turned out, for the builders to work from: which there are, and what
/// each is drawn as from far off.
pub struct Patterns {
    /// In its shades, with the length of the model.
    near: HashMap<String, (Vec<Baked>, f32)>,
    simple: Simples,
}

/// One thing to draw close by: a number that is only ever its own and changes with how it
/// is drawn, what it is, and where.
pub struct Placed {
    pub mark: u64,
    pub model: Baked,
    pub pose: Pose,
}

impl Patterns {
    /// Of all the models, once they have arrived or been given up.
    pub fn new(stock: &Stock, library: &ModelLibrary) -> Patterns {
        let near = wanted()
            .filter_map(|key| Some((stock.shades(&key)?.to_vec(), library.size(&key).length, key)))
            .map(|(shades, length, key)| (key, (shades, length)))
            .collect();
        Patterns { near, simple: Simples::new(stock, solid()) }
    }

    fn key_for(&self, thing: &Thing) -> Option<String> {
        models_for(thing).into_iter().find(|key| self.near.contains_key(key))
    }

    /// Everything to be drawn in a square close by, by its models.
    pub fn near(&self, things: &[Thing], terrain: &Terrain) -> Vec<Placed> {
        let mut found = Vec::with_capacity(things.len());
        let mut put = |key: &str, shade: f32, pose: Pose| {
            if let Some((shades, _)) = self.near.get(key).filter(|(shades, _)| !shades.is_empty()) {
                let shade = shade_of(shade, shades.len());
                let mut mark = std::hash::DefaultHasher::new();
                (key, shade).hash(&mut mark);
                pose.at.to_array().map(f64::to_bits).hash(&mut mark);
                (pose.turn.to_array().map(f32::to_bits), pose.scale.x.to_bits()).hash(&mut mark);
                found.push(Placed { mark: mark.finish(), model: shades[shade].clone(), pose });
            }
        };
        for thing in things {
            if let Some(key) = self.key_for(thing) {
                put(&key, own_shade(thing), pose(thing, terrain, self.near[&key].1));
            }
        }
        for (key, pose) in piles(things, terrain) {
            put(key, 0.0, pose);
        }
        found
    }

    /// The same things as they are seen from some way off: the shape of each, where it goes
    /// and what its colours are multiplied by.
    pub fn simple<'a>(&'a self, things: &'a [Thing], terrain: &'a Terrain) -> impl Iterator<Item = (&'a Simple, Pose, [f32; 3])> {
        let own = things.iter().filter_map(|thing| {
            let shade = self.tint(thing);
            let Kind::Tree(species) = thing.kind else {
                let key = self.key_for(thing)?;
                return Some((self.simple.solid(&key)?, pose(thing, terrain, 1.0), shade));
            };
            match thing.stage {
                Stage::Tree(TreeStage::Standing) => Some((self.simple.tree(species), pose(thing, terrain, 1.0), shade)),
                Stage::FELLED => {
                    let tree = self.simple.tree(species);
                    let mut lying = pose(thing, terrain, species.height());
                    // The tree that stood, laid down along the way it fell.
                    lying.turn *= Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
                    lying.at.y += f64::from(0.25 * species.crown() * thing.size);
                    lying.scale *= Vec3::new(0.8, 1.0, 0.6);
                    Some((tree, lying, shade))
                }
                _ => Some((self.simple.solid(&self.key_for(thing)?)?, pose(thing, terrain, 1.0), shade)),
            }
        });
        let piles = piles(things, terrain).into_iter().filter_map(|(key, pose)| Some((self.simple.solid(key)?, pose, [1.0; 3])));
        own.chain(piles)
    }

    /// What a thing's colours are multiplied by, so that it is of the same shade near and far.
    pub fn tint(&self, thing: &Thing) -> [f32; 3] {
        SHADES[shade_of(own_shade(thing), SHADES.len())]
    }

    pub fn tree(&self, species: Species) -> &Simple {
        self.simple.tree(species)
    }

    pub fn rock(&self, thing: &Thing) -> Option<&Simple> {
        self.simple.solid(&self.key_for(thing)?)
    }
}

/// Two numbers that are a thing's alone.
fn thing_number(thing: &Thing) -> (i32, i32) {
    let (square, slot) = (thing.id.square, i32::from(thing.id.slot));
    (square.0 * 4096 + slot, square.1 * 4096 + slot)
}

/// A number from 0 to 1 that is always the same for a thing: one use of it to a salt.
pub fn own_chance(thing: &Thing, salt: u32) -> f32 {
    let own = thing_number(thing);
    chance(own.0, own.1, salt)
}

fn own_shade(thing: &Thing) -> f32 {
    own_chance(thing, 20)
}

/// A look at all the worked ground in a square: a number that changes when any of it is moved.
/// Nought where nothing was ever dug or filled.
pub fn ground_look(terrain: &Terrain, square: Square) -> u64 {
    let cell = f64::from(CELL);
    let first = |n: i32| (f64::from(n) * SQUARE / cell).floor() as i32;
    let across = (SQUARE / cell).ceil() as i32;
    let min = (first(square.0), first(square.1));
    let max = (min.0 + across, min.1 + across);
    let mut tiles = terrain.stored_in(SampleRect { min, max });
    tiles.sort_unstable_by_key(|tile| tile.first);
    let mut look = 0u64;
    for tile in tiles {
        let within = |low: i32, high: i32, first: i32| ((low - first).clamp(0, TILE), (high + 1 - first).clamp(0, TILE));
        let (across, down) = (within(min.0, max.0, tile.first.0), within(min.1, max.1, tile.first.1));
        for z in down.0..down.1 {
            let row = |x: i32| (z * TILE + x) as usize;
            for i in row(across.0)..row(across.1) {
                if tile.marks[i] != 0 {
                    let here = u64::from(tile.heights[i].to_bits()) | (i as u64) << 32;
                    look = (look ^ here).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(23);
                }
            }
        }
    }
    look
}

/// How a thing sits on the ground as the ground is now. `length` is its model's.
fn pose(thing: &Thing, terrain: &Terrain, length: f32) -> Pose {
    let (at, mut size) = (thing.at, thing.size);
    let height = |p: DVec2| terrain.height_at(p.x, p.y);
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
        (Kind::Tree(species), stage) => {
            if stage == Stage::STUMP && matches!(thing.size_class(), Some(SizeClass::Great | SizeClass::Giant)) {
                size *= species.trunk() / STUMP_TRUNK;
            }
            (Quat::from_rotation_y(yaw), TREE_SUNK)
        }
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
    Pose { at: spot(at, height(at) - sunk * size), turn: rotation, scale: Vec3::splat(size) }
}

/// Piles of logs and brush beside groups of trees that have been cut, worked out from the
/// trees so that they are the same each time.
fn piles(things: &[Thing], terrain: &Terrain) -> Vec<(&'static str, Pose)> {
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
        let key = PILES[usize::from(chance(cell.0, cell.1, 22) >= 0.5)];
        let up = ground_up(terrain, at, 2.0);
        found.push((
            key,
            Pose::at(spot(at, terrain.height_at(at.x, at.y) - 0.05))
                .turned(leaning(up, 1.0, chance(cell.0, cell.1, 23) * TAU)),
        ));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use logistically_land::ThingId;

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
        assert_eq!(first(Kind::Tree(Species::GiantConifer), Stage::STUMP), "stump_large");
        assert_eq!(first(Kind::Tree(Species::Birch), Stage::STUMP), "stump");
        assert_eq!(first(Kind::Rock(Form::Slab), Stage::DRILLED), "rock_slab_drilled");
        assert_eq!(models_for(&thing(Kind::Rock(Form::Slab), Stage::BLASTED)), ["rock_slab_blasted"]);
    }

    #[test]
    fn the_stump_of_a_giant_is_as_wide_as_its_trunk() {
        let terrain = Terrain::new(1870);
        let scale = |species| pose(&thing(Kind::Tree(species), Stage::STUMP), &terrain, 1.0).scale.x;
        assert_eq!(scale(Species::WideBroadleaf), 1.0);
        assert!((scale(Species::GiantConifer) * STUMP_TRUNK - Species::GiantConifer.trunk()).abs() < 1e-4);
    }

    #[test]
    fn a_felled_tree_lies_along_its_front_on_the_ground() {
        let terrain = Terrain::new(1870);
        let tree = thing(Kind::Tree(Species::Conifer), Stage::FELLED);
        let pose = pose(&tree, &terrain, 13.0);
        let tip = pose.point(Vec3::new(0.0, 0.0, -13.0));
        let ground = f64::from(terrain.height_at(tip.x, tip.z));
        assert!(tip.y > ground - 0.6 && tip.y < ground + 3.0, "the top is {} over the ground", tip.y - ground);
        // Turned from east toward south, the front (north before turning) goes toward east.
        assert!(tip.x > 400.0 && tip.z < 900.0);
    }

    #[test]
    fn a_square_looks_different_once_its_ground_moves() {
        let mut terrain = Terrain::new(1870);
        let square = (3, -2);
        assert_eq!(ground_look(&terrain, square), 0);
        let at = (3 * 120 + 40, -2 * 120 + 7);
        terrain.set_sample(at.0, at.1, 12.0);
        let once = ground_look(&terrain, square);
        assert_ne!(once, 0);
        assert_eq!(ground_look(&terrain, (5, -2)), 0, "the ground two squares off has not moved");
        terrain.set_sample(at.0, at.1, 11.0);
        assert_ne!(ground_look(&terrain, square), once);
    }
}
