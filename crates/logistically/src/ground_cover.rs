//! The small things that cover the ground: grass, ferns, flowers, bushes, reeds, dead
//! wood and stones.
//!
//! None of it matters to the game, so the simulation does not know of it; it is here so
//! that there is something to see close up. What lies where is worked out from the place
//! alone, so it is the same each time it is come back to. It is set out as a modeller
//! would dress a layout: not evenly, but where each thing belongs. Bushes and ferns
//! crowd the edges of woods, dead wood lies inside them, flowers come in drifts of one
//! colour, reeds stand in the shallows, scrub on dry ground, stones under steep slopes and
//! round the boulders they came off.
//!
//! Grass is drawn a patch at a time, not a tuft at a time: a [`Mix`] is a handful of
//! models put together into one, in a few versions, and each copy is laid square with the
//! ground. There is no drawing it all, so each kind has a distance from the eye beyond
//! which it is left out, and grass thins out by thirds before it stops.
use crate::{
    camera::MainCamera,
    origin::{Pose, spot},
    planting::{Baked, Clear, Shape, Stock, chance, ground_up, leaning},
    sim::Sim,
};
use bevy::{light::NotShadowCaster, math::DVec2, platform::collections::{HashMap, HashSet}, prelude::*};
use logistically_land::{
    Biome, CELL, Changed, Square, Standing, World,
    cover::{Form, Kind, Thing, TreeStage, Stage},
    noise, region_of,
    squares::SQUARE,
};
use std::f32::consts::TAU;

/// Ground is dressed a cell at a time, this many cells to a side of one of the land's
/// squares: cells of 40 m.
const CELLS: i32 = 6;
const CELL_SIDE: f64 = SQUARE / CELLS as f64;
/// A patch of grass or the like is tried on a grid of this many each way in a cell: every
/// 3.3 m. Each is moved about by up to this share of the distance between them.
const TRIES: i32 = 12;
const JITTER: f32 = 0.95;
/// How far from the eye each layer is drawn, in metres. The first three hold a third each
/// of the grass, flowers, ferns and small stones; the last holds what is big enough to
/// see from further off.
const REACH: [f64; LAYERS] = [110.0, 180.0, 270.0, 480.0];
const LAYERS: usize = 4;
const BIG: usize = 3;
/// A cell is taken away once it is this much further off than its layer is drawn.
const SLACK: f64 = 45.0;
/// Cells dressed in one frame, over all layers; how many of those may be cells that
/// nothing has been worked out for yet; and cells looked over for things that now stand
/// in the way.
const AT_ONCE: usize = 10;
const NEW_AT_ONCE: usize = 4;
const LOOKED_OVER: usize = 12;
/// Versions made of each mix.
const VERSIONS: u32 = 4;
/// How far patches of grass have their light evened out toward the sky's.
const SOFTEN: f32 = 0.75;
/// Lit like that it is paler than the ground it stands on, so it is darkened by this; ferns
/// more, being flat to the light and fond of shade.
const SOFT_LIGHT: f32 = 0.86;
const FERN_LIGHT: f32 = 0.70;

/// Shares of the tries that grow each thing where it grows best. See [`grows`].
mod share {
    /// Meadow grass inside a patch of it and between patches.
    pub const GRASS_PATCH: f32 = 0.62;
    pub const GRASS_BETWEEN: f32 = 0.10;
    /// Flowers in the heart of a drift.
    pub const DRIFT: f32 = 0.60;
    /// Bushes at the edge of a wood, in the open, and dry scrub on dry ground.
    pub const EDGE_BUSHES: f32 = 0.12;
    pub const OPEN_BUSHES: f32 = 0.007;
    pub const SCRUB: f32 = 0.05;
    /// Ferns under trees, in their patches and between, and dead wood.
    pub const FERNS: f32 = 0.50;
    pub const FERNS_BETWEEN: f32 = 0.08;
    pub const DEAD_WOOD: f32 = 0.020;
    /// Reeds and shingle along the shore.
    pub const REEDS: f32 = 0.75;
    pub const SHINGLE: f32 = 0.45;
    /// Stones on and under steep ground, and beds of scree.
    pub const STONES: f32 = 0.22;
    pub const SCREE: f32 = 0.06;
}
/// Metres above the sea between which the shore's own things lie, and below which
/// nothing does.
const SHORE: (f32, f32) = (0.15, 1.9);
/// Rise over run at which ground counts as steep, and at which only stones lie on it.
const STEEP: f32 = 0.42;
const TOO_STEEP: f32 = 0.75;
/// Metres up a slope that is looked for steep ground stones could have come down from.
const UPHILL: f64 = 26.0;
/// Heights in metres over which lush growth gives way to scrub and stones.
const HIGH: (f32, f32) = (260.0, 520.0);
/// Nothing green grows above this, in metres: the snow comes down to about here.
const BARE: f32 = 640.0;

/// Things set out together, as one model.
struct Mix {
    name: &'static str,
    /// The models in it and how many of each.
    of: &'static [(&'static str, u32)],
    /// How far out from its middle they are set, in metres.
    radius: f32,
    /// Whether it is soft growth, lit like the ground under it.
    soft: bool,
}

const fn mix(name: &'static str, of: &'static [(&'static str, u32)], radius: f32, soft: bool) -> Mix {
    Mix { name, of, radius, soft }
}

const MIXES: [Mix; 19] = [
    mix("grass", &[("grass_tuft", 8)], 2.3, true),
    mix("long grass", &[("grass_tall", 3), ("grass_tuft", 5)], 2.0, true),
    mix("yellow", &[("flowers_yellow", 5), ("grass_tuft", 2)], 2.2, true),
    mix("white", &[("flowers_white", 5), ("grass_tuft", 2)], 2.2, true),
    mix("purple", &[("flowers_purple", 5), ("grass_tuft", 2)], 2.2, true),
    mix("ferns", &[("fern", 6)], 1.9, true),
    mix("undergrowth", &[("fern", 3), ("grass_tuft", 3), ("bush_small", 1)], 2.0, true),
    mix("reeds", &[("reeds", 8), ("grass_tall", 2)], 2.1, true),
    mix("shingle", &[("pebbles", 4), ("rock_small", 1)], 2.2, false),
    mix("stones", &[("rock_small", 4), ("pebbles", 1), ("grass_tuft", 2)], 1.8, false),
    mix("bush", &[("bush", 1)], 0.0, false),
    mix("thicket", &[("bush", 1), ("bush_small", 3), ("grass_tall", 2)], 2.0, false),
    mix("small bushes", &[("bush_small", 3), ("grass_tuft", 3)], 1.5, false),
    mix("flowering bush", &[("bush_flowering", 1), ("bush_small", 1)], 1.3, false),
    mix("scrub", &[("bush_dry", 2), ("grass_tuft", 3)], 1.7, false),
    mix("fallen log", &[("fallen_log", 1)], 0.0, false),
    mix("deadfall", &[("deadfall", 1)], 0.0, false),
    mix("scree", &[("scree", 1), ("rock_small", 3)], 2.2, false),
    mix("dry grass", &[("grass_tuft", 6), ("grass_tall", 1)], 2.2, true),
];

/// The mixes made ready to draw, each in a few versions.
#[derive(Resource, Default)]
struct Mixes(HashMap<&'static str, Vec<Baked>>);

/// Where something lies, which mix it is, and two numbers that are its own.
type Lying = (DVec2, &'static str, (i32, i32));

struct Dressing {
    at: DVec2,
    entity: Entity,
}

#[derive(Resource, Default)]
struct GroundCover {
    layers: [HashMap<Square, Vec<Dressing>>; LAYERS],
    /// What lies in each cell, by layer, worked out once for all of them.
    plans: HashMap<Square, [Vec<Lying>; LAYERS]>,
    /// Cells where the forest has changed since they were worked out, and its count of its
    /// changes when that was last looked at.
    stale: Vec<Square>,
    revision: u64,
    /// Cells still to be looked over on this round.
    round: Vec<(usize, Square)>,
}

pub struct GroundCoverPlugin;

impl Plugin for GroundCoverPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Mixes>()
            .init_resource::<GroundCover>()
            .add_systems(Startup, |mut stock: ResMut<Stock>| {
                stock.want(MIXES.iter().flat_map(|mix| mix.of).map(|(key, _)| (*key).to_owned()));
            })
            .add_systems(crate::sim::Replaced, forget)
            .add_systems(Update, (put_together, prune, relay, dress).chain().after(crate::sim::tick));
    }
}

/// The world has been replaced: what grew on it goes.
fn forget(mut commands: Commands, mut cover: ResMut<GroundCover>) {
    let layers = std::mem::take(&mut *cover).layers;
    for dressing in layers.into_iter().flat_map(HashMap::into_values).flatten() {
        commands.entity(dressing.entity).despawn();
    }
}

/// Makes the mixes out of whichever of their models there are, once all have loaded.
fn put_together(stock: Res<Stock>, mut mixes: ResMut<Mixes>, mut meshes: ResMut<Assets<Mesh>>, mut done: Local<bool>) {
    if *done || !stock.is_settled() {
        return;
    }
    *done = true;
    for (m, mix) in MIXES.iter().enumerate() {
        let made: Vec<Baked> =
            (0..VERSIONS).filter_map(|version| arrange(mix, m as i32, version, &stock).bake(&mut meshes)).collect();
        if !made.is_empty() {
            mixes.0.insert(mix.name, made);
        }
    }
}

fn arrange(mix: &Mix, number: i32, version: u32, stock: &Stock) -> Shape {
    let mut whole = Shape::default();
    let mut n = 0;
    for (key, count) in mix.of {
        for _ in 0..*count {
            n += 1;
            let draw = |salt: u32| chance(number * 64 + n, version as i32, 40 + salt);
            let Some(shape) = stock.shape(key) else {
                continue;
            };
            // The first of a kind of one stands in the middle, facing the mix's own front;
            // the rest go round it.
            let main = *count == 1 && n == 1;
            let out = if main { 0.0 } else { mix.radius * (0.25 + 0.75 * draw(1)).sqrt() };
            let turn = draw(2) * TAU;
            let light = (0.84 + 0.32 * draw(5))
                * match (*key, mix.soft) {
                    ("fern", _) => FERN_LIGHT,
                    (_, true) => SOFT_LIGHT,
                    _ => 1.0,
                };
            // Some of it browner, some of it bluer.
            let warm = 0.10 * (draw(6) - 0.5);
            whole.add(
                shape,
                Transform::from_xyz(out * turn.cos(), 0.0, out * turn.sin())
                    .with_rotation(Quat::from_rotation_y(if main { 0.0 } else { draw(3) * TAU }))
                    .with_scale(Vec3::splat(0.75 + 0.6 * draw(4))),
                [light * (1.0 + warm), light, light * (1.0 - warm)],
            );
        }
    }
    if mix.soft {
        whole.face_up(SOFTEN);
    }
    whole
}

/// What the ground is like at a point.
#[derive(Clone, Copy, Debug)]
struct Spot {
    at: DVec2,
    height: f32,
    slope: f32,
    /// How steep it is a little way up the hill.
    above: f32,
    /// How thickly wooded, 0 to 1.
    wood: f32,
    /// Lush (0) to dry (1), by the same noise the ground is coloured by, or drier where the
    /// forest says so.
    dry: f32,
    /// How far its trees are spruce and fir, 0 to 1: little grows in the dark under those.
    needles: f32,
    /// How far it is desert, 0 to 1.
    barren: f32,
}

/// How dry each kind of dry country is for what covers the ground, 0 to 1. A half and a
/// little more is where grass begins to turn and scrub to come in.
const DRY: [(Biome, f32); 5] = [
    (Biome::Savanna, 0.72),
    (Biome::Prairie, 0.58),
    (Biome::Chaparral, 0.80),
    (Biome::Juniper, 0.80),
    (Biome::Desert, 0.95),
];
/// The share of ferns and bushes that spruce and fir leave no light for, and of everything
/// that the desert does without.
const NO_LIGHT: f32 = 0.65;
const NO_WATER: f32 = 0.70;

impl Spot {
    fn read(world: &World, at: DVec2) -> Spot {
        // The nearest sample of the ground will do to choose by, and is much the
        // cheapest thing to ask for.
        let near = |at: DVec2| ((at.x / f64::from(CELL)).round() as i32, (at.y / f64::from(CELL)).round() as i32);
        let rise = |(ix, iz): (i32, i32)| {
            let h = |dx: i32, dz: i32| world.terrain.sample(ix + dx, iz + dz);
            Vec2::new(h(2, 0) - h(-2, 0), h(0, 2) - h(0, -2)) / (4.0 * CELL)
        };
        let here = near(at);
        let height = world.terrain.sample(here.0, here.1);
        let up_hill = rise(here);
        let slope = up_hill.length();
        let steepness = 1.0 - 1.0 / (1.0 + slope * slope).sqrt();
        let woodland = world.cover.woodland();
        let Standing { canopy, natural, .. } = woodland.stand_at(at.x, at.y, height, steepness);
        // The old scattered woods are of no particular country.
        let share = |biome: Biome| if woodland.forest().is_some() { natural.mix[biome as usize] } else { 0.0 };
        let (dry_share, dry_sum) = DRY.iter().fold((0.0, 0.0), |(n, sum), (biome, dry)| (n + share(*biome), sum + share(*biome) * dry));
        let above = if slope > 0.06 { rise(near(at + up_hill.normalize().as_dvec2() * UPHILL)).length() } else { 0.0 };
        Spot {
            at,
            height,
            slope,
            above,
            wood: canopy,
            dry: (noise::fbm(at.x / 1300.0, at.y / 1300.0, 3, 99) * 0.5 + 0.5) * (1.0 - dry_share) + dry_sum,
            needles: share(Biome::Boreal),
            barren: share(Biome::Desert),
        }
    }
}

fn smoothstep(low: f32, high: f32, x: f32) -> f32 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// What covers the ground at a spot, if anything does. `roll` and `pick` are the spot's own
/// numbers from 0 to 1: the first says whether, the second which.
fn grows(spot: &Spot, roll: f32, pick: f32) -> Option<&'static str> {
    let Spot { at, height, slope, wood, needles, barren, .. } = *spot;
    let pattern = |scale: f64, seed: u32| noise::perlin(at.x / scale, at.y / scale, seed);
    // Each thing in turn takes its share of the roll.
    let mut left = roll;
    let mut takes = |share: f32| {
        left -= share;
        left < 0.0
    };
    if height < SHORE.0 {
        return None;
    }
    if height < SHORE.1 {
        if slope < 0.16 && takes(share::REEDS * smoothstep(0.0, 0.25, pattern(48.0, 201))) {
            return Some("reeds");
        }
        return takes(share::SHINGLE).then_some(if pick < 0.75 { "shingle" } else { "stones" });
    }
    let steep = smoothstep(STEEP * 0.6, STEEP, slope);
    let below = smoothstep(STEEP * 0.7, STEEP * 1.2, spot.above) * (1.0 - steep);
    let high = smoothstep(HIGH.0, HIGH.1, height);
    // Stones lie in runs down a slope, not all over it.
    let run = smoothstep(-0.05, 0.35, pattern(30.0, 202));
    if takes(share::SCREE * run * below.max(steep * 0.6)) {
        return Some("scree");
    }
    if takes(share::STONES * (run * steep.max(below)).max(0.25 * high)) {
        return Some("stones");
    }
    if height > BARE || slope > TOO_STEEP {
        return None;
    }
    // How much earth there is for things to grow in.
    let soil = (1.0 - 0.8 * steep) * (1.0 - NO_WATER * barren);
    // How much light there is for them under the trees.
    let light = 1.0 - NO_LIGHT * needles * wood;
    let edge = 4.0 * wood * (1.0 - wood);
    let lumps = pattern(26.0, 203);
    let arid = smoothstep(0.50, 0.68, spot.dry).max(high);

    let clump = smoothstep(-0.1, 0.3, lumps);
    if takes(soil * light * (1.0 - 0.7 * high) * (share::EDGE_BUSHES * edge * clump + share::OPEN_BUSHES)) {
        return Some(match pick {
            p if p < 0.30 => "thicket",
            p if p < 0.62 => "small bushes",
            p if p < 0.82 => "bush",
            _ => "flowering bush",
        });
    }
    if takes(share::SCRUB * arid * (1.0 - wood) * clump) {
        return Some("scrub");
    }
    if takes(share::DEAD_WOOD * wood) {
        return Some(if pick < 0.55 { "fallen log" } else { "deadfall" });
    }
    let shade = smoothstep(0.15, 0.55, wood);
    let ferny = smoothstep(0.0, 0.3, pattern(34.0, 204));
    if takes(soil * light * shade * (1.0 - high) * (share::FERNS * ferny + share::FERNS_BETWEEN)) {
        return Some(if pick < 0.6 { "ferns" } else { "undergrowth" });
    }
    let open = 1.0 - 0.85 * shade;
    // One colour to a drift: which one changes only over a few hundred metres.
    let drift = smoothstep(0.22, 0.42, pattern(42.0, 205)) * (1.0 - high) * (1.0 - arid);
    if takes(share::DRIFT * drift * open * soil) {
        return Some(match pattern(190.0, 206) {
            c if c < -0.12 => "purple",
            c if c < 0.14 => "yellow",
            _ => "white",
        });
    }
    let patch = smoothstep(-0.12, 0.25, pattern(20.0, 207) + 0.4 * pattern(75.0, 208));
    if takes(soil * open * (1.0 - 0.5 * high) * (share::GRASS_BETWEEN + share::GRASS_PATCH * patch)) {
        return Some(match (arid > 0.5, pick < 0.12 + 0.4 * edge) {
            (true, _) => "dry grass",
            (false, true) => "long grass",
            (false, false) => "grass",
        });
    }
    None
}

/// Whether a mix is big enough to be seen from further off than grass is.
fn is_big(name: &str) -> bool {
    matches!(
        name,
        "bush" | "thicket" | "small bushes" | "flowering bush" | "scrub" | "fallen log" | "deadfall" | "scree" | "reeds"
    )
}

/// What gathers round a tree in the open or a rock: where, and which mix.
fn round_about(thing: &Thing, world: &World) -> Vec<(DVec2, &'static str)> {
    let (gx, gz) = (thing.id.square.0 * 997 + i32::from(thing.id.slot), thing.id.square.1);
    let draw = |salt: u32| chance(gx, gz, 60 + salt);
    let beside = |salt: u32, out: f64| thing.at + DVec2::from_angle(f64::from(draw(salt) * TAU)) * out;
    let mut found = Vec::new();
    if !thing.stage.is_untouched() {
        return found;
    }
    match (thing.kind, thing.stage) {
        (Kind::Tree(species), Stage::Tree(TreeStage::Standing)) if !species.is_sapling() => {
            let height = world.terrain.height_at(thing.at.x, thing.at.y);
            // Long grass the scythe and the sheep do not reach, and seedling bushes.
            if world.cover.woodland().stand_at(thing.at.x, thing.at.y, height, 0.0).canopy < 0.35 {
                found.push((beside(1, 0.8), if draw(2) < 0.7 { "long grass" } else { "undergrowth" }));
                if draw(3) < 0.35 {
                    found.push((beside(4, 2.4), "small bushes"));
                }
            }
        }
        (Kind::Rock(form), _) => {
            let edge = thing.radius();
            found.push((beside(1, edge + 0.5), "stones"));
            found.push((beside(2, edge + 0.7), "long grass"));
            if matches!(form, Form::LargeBoulder | Form::Outcrop) {
                found.push((beside(3, edge + 0.6), "small bushes"));
                found.push((beside(4, edge + 1.0), "stones"));
            }
            if form == Form::Outcrop {
                // What has come off its face lies below it.
                let face = DVec2::new(thing.turn.sin().into(), (-thing.turn.cos()).into());
                found.push((thing.at + face * (edge * 0.6 + 2.5), "scree"));
            }
        }
        _ => {}
    }
    found
}

/// What lies in a cell, by layer.
fn lay_out(world: &World, cell: Square) -> [Vec<Lying>; LAYERS] {
    let spacing = CELL_SIDE / f64::from(TRIES);
    let mut found: [Vec<Lying>; LAYERS] = default();
    let mut put = |at: DVec2, own: (i32, i32), name: &'static str| {
        let layer = if is_big(name) { BIG } else { (chance(own.0, own.1, 54) * BIG as f32) as usize };
        found[layer].push((at, name, own));
    };
    for i in 0..TRIES {
        for j in 0..TRIES {
            let own = (cell.0 * TRIES + i, cell.1 * TRIES + j);
            let place = |g: i32, salt: u32| (f64::from(g) + 0.5 + f64::from(JITTER * (chance(own.0, own.1, salt) - 0.5))) * spacing;
            let at = DVec2::new(place(own.0, 50), place(own.1, 51));
            if let Some(name) = grows(&Spot::read(world, at), chance(own.0, own.1, 52), chance(own.0, own.1, 53)) {
                put(at, own, name);
            }
        }
    }
    let square = (cell.0.div_euclid(CELLS), cell.1.div_euclid(CELLS));
    for thing in world.cover.things_in(&world.terrain, square) {
        if (thing.at / CELL_SIDE).floor() != DVec2::new(cell.0.into(), cell.1.into()) {
            continue;
        }
        for (n, (at, name)) in round_about(&thing, world).into_iter().enumerate() {
            put(at, ((at.x * 8.0) as i32, (at.y * 8.0) as i32 + n as i32), name);
        }
    }
    found
}

fn cell_middle(cell: Square) -> DVec2 {
    (DVec2::new(cell.0.into(), cell.1.into()) + 0.5) * CELL_SIDE
}

fn dress(
    mut commands: Commands,
    sim: Res<Sim>,
    clear: Res<Clear>,
    stock: Res<Stock>,
    mixes: Res<Mixes>,
    camera: Single<&Pose, With<MainCamera>>,
    mut cover: ResMut<GroundCover>,
    mut told: Local<bool>,
) {
    let _timed = crate::pace::Timed::new("ground cover");
    if mixes.0.is_empty() || clear.version == 0 {
        return;
    }
    let world = &sim.land;
    let terrain = &world.terrain;
    let under = camera.at.xz();
    let up = (camera.at.y - f64::from(terrain.height_at(under.x, under.y).max(0.0))).max(0.0);
    let ahead = camera.turn * Vec3::NEG_Z;
    let ahead = DVec2::new(f64::from(ahead.x), f64::from(ahead.z)).normalize_or_zero();

    // The nearest cells missing from each layer, those in front of the camera first.
    let mut missing: Vec<(f64, usize, Square)> = Vec::new();
    let GroundCover { layers, plans, .. } = &mut *cover;
    for (layer, cells) in layers.iter_mut().enumerate() {
        // From high up, a cell's distance is mostly the height.
        let reach = (REACH[layer].powi(2) - up * up).max(0.0).sqrt();
        cells.retain(|cell, dressings| {
            let keep = reach > 0.0 && cell_middle(*cell).distance(under) <= reach + SLACK;
            if !keep {
                for dressing in dressings.drain(..) {
                    commands.entity(dressing.entity).despawn();
                }
            }
            keep
        });
        let span = (reach / CELL_SIDE).ceil() as i32;
        let home = (under / CELL_SIDE).floor();
        for i in -span..=span {
            for j in -span..=span {
                let cell = (home.x as i32 + i, home.y as i32 + j);
                let offset = cell_middle(cell) - under;
                let away = offset.length();
                if away <= reach && !cells.contains_key(&cell) {
                    let behind = if offset.dot(ahead) < -CELL_SIDE { 2.0 } else { 1.0 };
                    missing.push((away * behind, layer, cell));
                }
            }
        }
    }
    if missing.is_empty() && !*told {
        *told = true;
        let count = |cells: &HashMap<Square, Vec<Dressing>>| cells.values().map(Vec::len).sum::<usize>();
        info!("Ground cover: {:?} by layer, nearest first", layers.each_ref().map(count));
    }
    plans.retain(|cell, _| cell_middle(*cell).distance(under) <= REACH[BIG] + SLACK);
    let first = missing.len().min(AT_ONCE);
    if missing.len() > first {
        missing.select_nth_unstable_by(first, |a, b| a.0.total_cmp(&b.0));
    }
    let mut new = 0;
    for &(_, layer, cell) in &missing[..first] {
        if !plans.contains_key(&cell) {
            if new == NEW_AT_ONCE {
                continue;
            }
            new += 1;
            plans.insert(cell, lay_out(world, cell));
        }
        let mut dressings = Vec::new();
        for &(at, name, own) in &plans[&cell][layer] {
            let Some(versions) = mixes.0.get(name) else {
                continue;
            };
            let mix = MIXES.iter().find(|mix| mix.name == name);
            if !clear.low_may_stand(terrain, at, mix.map_or(0.0, |mix| f64::from(mix.radius))) {
                continue;
            }
            let model = &versions[(chance(own.0, own.1, 55) * versions.len() as f32) as usize % versions.len()];
            let up = ground_up(terrain, at, 1.5);
            // Scree fans out down the hill; nothing else has a front.
            let yaw = if name == "scree" { (-up.x).atan2(-up.z) } else { chance(own.0, own.1, 56) * TAU };
            let pose = Pose::at(spot(at, terrain.height_at(at.x, at.y) - 0.03))
                .turned(leaning(up, 1.0, yaw))
                .scaled(Vec3::splat(0.8 + 0.45 * chance(own.0, own.1, 57)));
            let material = if mix.is_some_and(|mix| mix.soft) { &stock.soft } else { &stock.material };
            let look = (Mesh3d(model.mesh.clone()), MeshMaterial3d(material.clone()), model.aabb);
            dressings.push(Dressing { at, entity: commands.spawn((look, pose, NotShadowCaster)).id() });
        }
        layers[layer].insert(cell, dressings);
    }
}

/// Works out again, one cell a frame, what grows where forest has been felled or has come back.
/// What lay there goes only if it is no longer the same, and is soon laid anew.
fn relay(mut commands: Commands, sim: Res<Sim>, mut cover: ResMut<GroundCover>) {
    let _timed = crate::pace::Timed::new("ground cover laid anew");
    let GroundCover { layers, plans, stale, revision, .. } = &mut *cover;
    let woods = &sim.land.cover;
    if *revision != woods.revision() {
        let changed = woods.changed_since(*revision);
        *revision = woods.revision();
        let square = |cell: &Square| (cell.0.div_euclid(CELLS), cell.1.div_euclid(CELLS));
        let cells = plans.keys().filter(|cell| match &changed {
            Changed::Everywhere => true,
            Changed::Regions(regions) => regions.contains(&region_of(square(cell))),
        });
        *stale = cells.chain(stale.iter()).copied().collect::<HashSet<Square>>().into_iter().collect();
    }
    let Some(cell) = stale.pop().filter(|cell| plans.contains_key(cell)) else {
        return;
    };
    let plan = lay_out(&sim.land, cell);
    if plans.get(&cell) != Some(&plan) {
        for dressing in layers.iter_mut().filter_map(|cells| cells.remove(&cell)).flatten() {
            commands.entity(dressing.entity).despawn();
        }
        plans.insert(cell, plan);
    }
}

/// Goes round the cells a few at a time, taking away what now lies on track, worked
/// ground, plots or yards.
fn prune(mut commands: Commands, sim: Res<Sim>, clear: Res<Clear>, mut cover: ResMut<GroundCover>) {
    let _timed = crate::pace::Timed::new("ground cover pruned");
    let GroundCover { layers, round, .. } = &mut *cover;
    if round.is_empty() {
        round.extend(layers.iter().enumerate().flat_map(|(layer, cells)| cells.keys().map(move |cell| (layer, *cell))));
    }
    for _ in 0..LOOKED_OVER {
        let Some((layer, cell)) = round.pop() else {
            return;
        };
        if let Some(dressings) = layers[layer].get_mut(&cell) {
            dressings.retain(|dressing| {
                let keep = clear.low_may_stand(&sim.land.terrain, dressing.at, 1.5);
                if !keep {
                    commands.entity(dressing.entity).despawn();
                }
                keep
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot(height: f32, slope: f32, wood: f32) -> Spot {
        Spot { at: DVec2::ZERO, height, slope, above: 0.0, wood, dry: 0.3, needles: 0.0, barren: 0.0 }
    }

    /// Everything that grows somewhere in a spread of places like one.
    fn all(like: Spot) -> Vec<&'static str> {
        (0..4000)
            .filter_map(|i| {
                let at = DVec2::new(f64::from(i % 63) * 17.3, f64::from(i / 63) * 13.7);
                grows(&Spot { at, ..like }, chance(i, 1, 1), chance(i, 1, 2))
            })
            .collect()
    }

    #[test]
    fn each_kind_of_ground_has_its_own_cover() {
        assert!(all(spot(-0.5, 0.0, 0.0)).is_empty(), "nothing lies in the sea");
        let shore = all(spot(0.8, 0.05, 0.0));
        assert!(shore.contains(&"reeds") && shore.contains(&"shingle") && !shore.contains(&"grass"));
        let meadow = all(spot(60.0, 0.05, 0.0));
        assert!(meadow.contains(&"grass") && meadow.contains(&"yellow") && !meadow.contains(&"deadfall"));
        assert!(!meadow.contains(&"scree") && !meadow.contains(&"reeds"));
        let wood = all(spot(60.0, 0.05, 1.0));
        assert!(wood.contains(&"ferns") && wood.contains(&"fallen log"));
        assert!(wood.iter().filter(|n| **n == "grass").count() * 4 < meadow.iter().filter(|n| **n == "grass").count());
        let cliff = all(spot(60.0, 0.9, 0.0));
        assert!(cliff.contains(&"scree") && cliff.iter().all(|n| matches!(*n, "scree" | "stones")));
        let edge = all(spot(60.0, 0.05, 0.5));
        let bushes = |of: &[&str]| of.iter().filter(|n| n.contains("bush") || **n == "thicket").count();
        assert!(bushes(&edge) > 3 * bushes(&meadow));
    }

    #[test]
    fn little_grows_under_spruce_and_scrub_grows_where_it_is_dry() {
        let count = |like: Spot, names: &[&str]| all(like).iter().filter(|n| names.contains(n)).count();
        let wood = spot(60.0, 0.05, 0.8);
        let ferns = ["ferns", "undergrowth"];
        assert!(count(Spot { needles: 1.0, ..wood }, &ferns) * 3 < count(wood, &ferns) * 2);
        let savanna = Spot { dry: 0.72, ..spot(60.0, 0.05, 0.2) };
        assert!(count(savanna, &["dry grass"]) > 100 && count(savanna, &["grass"]) == 0 && count(savanna, &["scrub"]) > 0);
        assert!(all(Spot { barren: 1.0, ..savanna }).len() * 2 < all(savanna).len());
    }

    #[test]
    fn a_cell_is_the_same_every_time_and_each_thing_is_in_one_layer() {
        let world = World::new(1870, 1870);
        let cell = ((world.home.x / CELL_SIDE) as i32, (world.home.y / CELL_SIDE) as i32 - 12);
        let layers = lay_out(&world, cell);
        assert_eq!(layers, lay_out(&world, cell));
        assert!(layers.iter().map(Vec::len).sum::<usize>() > 5, "the ground near home is bare");
        assert!(layers[BIG].iter().all(|(_, name, _)| is_big(name)));
        assert!(layers[..BIG].iter().flatten().all(|(_, name, _)| !is_big(name)));
    }

    #[test]
    fn every_mix_that_grows_is_one_that_is_made() {
        for like in [spot(0.8, 0.0, 0.0), spot(60.0, 0.1, 0.5), spot(500.0, 0.5, 0.0), spot(700.0, 0.2, 0.0)] {
            for name in all(like) {
                assert!(MIXES.iter().any(|mix| mix.name == name), "{name}");
            }
        }
    }
}
