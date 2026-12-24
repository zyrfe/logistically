//! Trees, where the ground is coloured as woods.
//!
//! The land is far too big to plant all at once, so trees stand only near where the
//! camera looks, a square of ground at a time, and are taken away again behind it. Where
//! each tree stands is worked out from its place alone, so the same wood is there every
//! time it is come back to. No tree stands on the railway's formation, on worked
//! ground, or on a town's plots or a works' yard.
use crate::{camera::Rig, sim::Sim, terrain_view::woods};
use bevy::{
    math::DVec2,
    platform::collections::{HashMap, HashSet},
    prelude::*,
};
use logistically_assets::Parts;
use logistically_core::Ground;
use logistically_land::{CELL, World};

/// Side of a square of ground planted at once, in metres.
const SQUARE: f64 = 240.0;
/// Trees are tried on a grid this far apart within a square, each moved about at random.
const SPACING: f64 = 20.0;
/// Trees stand within this distance of where the camera looks: at least `NEAR`, more as
/// the camera draws back, never more than `FAR`. All in metres.
const NEAR: f64 = 1_300.0;
const FAR: f64 = 2_800.0;
/// With the camera farther off than this, trees are too small to see and none stand.
const OUT_OF_SIGHT: f32 = 7_000.0;
/// Squares planted in one frame.
const AT_ONCE: usize = 3;
/// Seconds between looks for trees that are now in the way.
const PRUNE_EVERY: f32 = 1.0;
/// Trees stand no nearer than this to the middle of track, in metres.
const CLEAR_OF_TRACK: f64 = 13.0;
/// Side of the cells that record where trees may not stand, in metres.
const CLEAR_CELL: f64 = 8.0;
/// The share of woodland candidates that grow a tree where the wood is thickest.
const THICKEST: f32 = 0.85;

const KINDS: [&str; 4] = ["tree_conifer", "tree_conifer_tall", "tree_broadleaf", "tree_broadleaf_small"];

struct Tree {
    at: DVec2,
    parts: Vec<Entity>,
}

#[derive(Resource, Default)]
struct Woods {
    squares: HashMap<(i32, i32), Vec<Tree>>,
    /// Cells of ground kept clear for track, towns and works.
    clear: HashSet<(i32, i32)>,
    /// What the clear ground was worked out for: how much track, how many plots and sites.
    clear_for: (usize, usize, usize),
    next_prune: f32,
    next_clear: f32,
}

pub struct WoodsPlugin;

impl Plugin for WoodsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Woods>().add_systems(Update, (keep_clear, grow, prune).chain().after(crate::sim::tick));
    }
}

fn cell_of(at: DVec2) -> (i32, i32) {
    ((at.x / CLEAR_CELL).floor() as i32, (at.y / CLEAR_CELL).floor() as i32)
}

/// A number from 0 to 1 that depends only on what it is given.
fn chance(a: i32, b: i32, salt: u32) -> f32 {
    let mut h = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA77) ^ salt.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// Works out afresh where trees may not stand, when track, plots or sites have changed.
fn keep_clear(time: Res<Time>, sim: Res<Sim>, mut woods: ResMut<Woods>) {
    let now = time.elapsed_secs();
    if now < woods.next_clear {
        return;
    }
    woods.next_clear = now + PRUNE_EVERY;
    let world = &sim.land;
    let edges = world.track.edges().count();
    let towns = sim.towns.towns().map(|town| sim.towns.plots_of(town.id).count()).sum();
    let sites = sim.sites().len();
    if woods.clear_for == (edges, towns, sites) && !woods.clear.is_empty() {
        return;
    }
    woods.clear_for = (edges, towns, sites);
    woods.clear.clear();
    let mut block = |centre: DVec2, along: DVec2, half_along: f64, half_across: f64| {
        let across = DVec2::new(-along.y, along.x);
        let steps = |half: f64| (half / (CLEAR_CELL * 0.5)).ceil() as i32;
        for i in -steps(half_along)..=steps(half_along) {
            for j in -steps(half_across)..=steps(half_across) {
                let at = centre + along * (f64::from(i) * CLEAR_CELL * 0.5) + across * (f64::from(j) * CLEAR_CELL * 0.5);
                woods.clear.insert(cell_of(at));
            }
        }
    };
    for (_, edge) in world.track.edges() {
        let segment = &edge.segment;
        for s in segment.stations(0.0, segment.length, CLEAR_CELL * 0.5) {
            block(segment.point(s), DVec2::from_angle(segment.heading_at(s)), CLEAR_CELL * 0.5, CLEAR_OF_TRACK);
        }
    }
    for site in sim.sites() {
        block(site.at, DVec2::from_angle(site.heading), site.half_size.x + 15.0, site.half_size.y + 15.0);
    }
    for town in sim.towns() {
        for plot in &town.plots {
            // Room for the street in front as well.
            block(plot.centre, plot.facing, plot.depth / 2.0 + 12.0, plot.frontage / 2.0 + 2.0);
        }
    }
}

/// Whether a tree may stand at a point.
fn may_stand(world: &World, clear: &HashSet<(i32, i32)>, at: DVec2) -> bool {
    let cell = f64::from(CELL);
    !clear.contains(&cell_of(at))
        && !world.terrain.is_disturbed((at.x / cell).round() as i32, (at.y / cell).round() as i32)
}

fn grow(
    mut commands: Commands,
    sim: Res<Sim>,
    rig: Res<Rig>,
    mut parts: ResMut<Parts>,
    mut woods: ResMut<Woods>,
) {
    // Every kind of tree must have loaded before any is planted.
    let mut loaded = true;
    for kind in KINDS {
        loaded &= parts.of(&mut commands, kind).is_some();
    }
    if !loaded {
        return;
    }
    let world = &sim.land;
    let focus = DVec2::new(f64::from(rig.focus.x), f64::from(rig.focus.z));
    let reach = if rig.distance > OUT_OF_SIGHT { 0.0 } else { (f64::from(rig.distance) * 2.0).clamp(NEAR, FAR) };
    let middle = |key: (i32, i32)| DVec2::new((f64::from(key.0) + 0.5) * SQUARE, (f64::from(key.1) + 0.5) * SQUARE);

    // Take away squares well out of reach.
    woods.squares.retain(|key, trees| {
        let keep = middle(*key).distance(focus) <= reach + SQUARE * 2.0 && reach > 0.0;
        if !keep {
            for tree in trees.drain(..) {
                for part in tree.parts {
                    commands.entity(part).despawn();
                }
            }
        }
        keep
    });
    if reach <= 0.0 {
        return;
    }

    // Plant the nearest few that are missing.
    let span = (reach / SQUARE).ceil() as i32;
    let home = ((focus.x / SQUARE).floor() as i32, (focus.y / SQUARE).floor() as i32);
    let mut missing: Vec<(f64, (i32, i32))> = Vec::new();
    for i in -span..=span {
        for j in -span..=span {
            let key = (home.0 + i, home.1 + j);
            let away = middle(key).distance(focus);
            if away <= reach && !woods.squares.contains_key(&key) {
                missing.push((away, key));
            }
        }
    }
    missing.sort_by(|a, b| a.0.total_cmp(&b.0));
    let across = (SQUARE / SPACING) as i32;
    for (_, key) in missing.into_iter().take(AT_ONCE) {
        let mut trees = Vec::new();
        for i in 0..across {
            for j in 0..across {
                // Each candidate's own numbers, the same every time.
                let (gx, gz) = (key.0 * across + i, key.1 * across + j);
                let at = DVec2::new(
                    (f64::from(gx) + f64::from(chance(gx, gz, 1))) * SPACING,
                    (f64::from(gz) + f64::from(chance(gx, gz, 2))) * SPACING,
                );
                let height = world.terrain.height_at(at.x, at.y);
                let slope = world.terrain.slope(at.x, at.y, 6.0);
                let steepness = 1.0 - 1.0 / (1.0 + slope * slope).sqrt();
                let thick = woods_at(at, height, steepness);
                if height < 1.5 || chance(gx, gz, 3) > thick * THICKEST || !may_stand(world, &woods.clear, at) {
                    continue;
                }
                // Conifers take over as the ground rises.
                let conifers = 0.15 + 0.75 * ((height - 120.0) / 260.0).clamp(0.0, 1.0);
                let kind = match (chance(gx, gz, 4) < conifers, chance(gx, gz, 5) < 0.3) {
                    (true, false) => KINDS[0],
                    (true, true) => KINDS[1],
                    (false, false) => KINDS[2],
                    (false, true) => KINDS[3],
                };
                let Some(pieces) = parts.get(kind) else {
                    continue;
                };
                let pose = Transform::from_xyz(at.x as f32, height - 0.15, at.y as f32)
                    .with_rotation(Quat::from_rotation_y(chance(gx, gz, 6) * std::f32::consts::TAU))
                    .with_scale(Vec3::splat(0.75 + 0.55 * chance(gx, gz, 7)));
                let spawned = pieces
                    .iter()
                    .map(|piece| {
                        commands
                            .spawn((
                                Mesh3d(piece.mesh.clone()),
                                MeshMaterial3d(piece.material.clone()),
                                pose.mul_transform(piece.offset),
                            ))
                            .id()
                    })
                    .collect();
                trees.push(Tree { at, parts: spawned });
            }
        }
        woods.squares.insert(key, trees);
    }
}

/// How thickly wooded the ground is at a point, 0 to 1: the same rule the ground is
/// coloured by.
fn woods_at(at: DVec2, height: f32, steepness: f32) -> f32 {
    woods(at.x, at.y, height, steepness)
}

/// Fells trees that have come to stand in the way of track or on worked ground.
fn prune(mut commands: Commands, time: Res<Time>, sim: Res<Sim>, mut woods: ResMut<Woods>) {
    let now = time.elapsed_secs();
    if now < woods.next_prune {
        return;
    }
    woods.next_prune = now + PRUNE_EVERY;
    let Woods { squares, clear, .. } = &mut *woods;
    for trees in squares.values_mut() {
        trees.retain(|tree| {
            let keep = may_stand(&sim.land, clear, tree.at);
            if !keep {
                for part in &tree.parts {
                    commands.entity(*part).despawn();
                }
            }
            keep
        });
    }
}
