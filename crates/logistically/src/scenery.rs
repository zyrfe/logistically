//! Things standing beside the line, drawn with the Blender-made models: the depot and
//! water tower where the company starts, a camp and a gang at each railhead, a buffer stop
//! at each end of finished track and a switch stand at each switch.
use crate::{
    Launch,
    lineside::{is_worked, wooded},
    sim::Sim,
};
use bevy::{math::DVec2, platform::collections::HashMap, prelude::*};
use logistically_assets::ModelLibrary;
use logistically_land::{Edge, EdgeId, EdgeState, End, NodeId, World, alignment::direction};

/// Metres from the centreline to things that stand clear of the formation.
const DEPOT_SETBACK: f64 = 13.0;
const TOWER_SETBACK: f64 = 9.0;
const STAND_SETBACK: f64 = 3.2;
/// Top of rail above the formation, in metres.
const RAIL_TOP: f32 = 0.42;
/// The ground a camp takes, along the line and away from it, and how far it keeps from
/// anything that will be dug or filled.
const CAMP_LENGTH: f64 = 40.0;
const CAMP_DEPTH: f64 = 24.0;
const CAMP_CLEAR: f64 = 6.0;
/// A camp by a cutting deeper than this has a powder magazine, this far off.
const POWDER_FOR_CUT: f32 = 6.0;
const POWDER_AWAY: f64 = 48.0;
/// A camp is moved up once the railhead has got this far beyond where it was pitched, and
/// the gang and its tools each time it has gone this far.
const CAMP_MOVES: f64 = 350.0;
const GANG_MOVES: f64 = 10.0;
/// The gang stands only where the ground is within this of the formation, in metres.
const GANG_STEP: f32 = 0.6;
/// Seconds between looks at the track for railheads, ends and switches.
const EVERY: f32 = 0.5;

/// What stands at a node of the track.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Furniture {
    BufferStop,
    SwitchStand,
}

#[derive(Resource, Default)]
struct Furnished {
    nodes: HashMap<NodeId, (Furniture, Entity)>,
    next: f32,
}

#[derive(Resource, Default)]
struct Camps {
    pitched: HashMap<EdgeId, Camp>,
    next: f32,
}

/// What stands for one railhead, and how far it had got when each part was set out.
#[derive(Default)]
struct Camp {
    tents: Vec<Entity>,
    camp_at: Option<f64>,
    gang: Vec<Entity>,
    gang_at: Option<f64>,
}

pub struct SceneryPlugin;

impl Plugin for SceneryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Camps>()
            .init_resource::<Furnished>()
            .add_systems(Startup, place_depot)
            .add_systems(crate::sim::Replaced, (forget, place_depot).chain())
            .add_systems(Update, (move_camps, furnish).after(crate::sim::tick));
    }
}

/// Where a model stands, on the ground at a plan point, with its front facing a plan
/// direction.
fn standing(world: &World, at: DVec2, facing: DVec2) -> Transform {
    let ground = world.terrain.height_at(at.x, at.y);
    Transform::from_xyz(at.x as f32, ground, at.y as f32).looking_to(
        Vec3::new(facing.x as f32, 0.0, facing.y as f32),
        Vec3::Y,
    )
}

/// Part of the depot where the company starts, which stands for as long as its world does.
#[derive(Component)]
struct Yard;

/// The world has been replaced: its depot, camps, buffer stops and switch stands go.
fn forget(
    mut commands: Commands,
    yard: Query<Entity, With<Yard>>,
    mut camps: ResMut<Camps>,
    mut furnished: ResMut<Furnished>,
) {
    let camps = std::mem::take(&mut *camps).pitched.into_values().flat_map(|camp| [camp.tents, camp.gang].concat());
    let furniture = std::mem::take(&mut *furnished).nodes.into_values().map(|(_, entity)| entity);
    for entity in yard.iter().chain(camps).chain(furniture) {
        commands.entity(entity).despawn();
    }
}

fn place_depot(mut commands: Commands, sim: Res<Sim>, models: Res<ModelLibrary>, launch: Res<Launch>) {
    let world = &sim.land;
    // The starting track is the first edge; its middle is home.
    let Some((_, edge)) = world.track.edges().next() else {
        return;
    };
    let along = direction(edge.segment.heading);
    let left = DVec2::new(-along.y, along.x);
    let mut put = |key: &str, pose: Transform| {
        let entity = models.spawn(&mut commands, key, pose);
        commands.entity(entity).insert(Yard);
    };
    // Both face the track.
    put("depot", standing(world, world.home + left * DEPOT_SETBACK, -left));
    put("water_tower", standing(world, world.home + along * 70.0 - left * TOWER_SETBACK, left));
    if !launch.has("lineside") {
        return;
    }
    // The yard on the street side of the depot, and a lamp at each end of its platform.
    for (key, ahead, aside, facing) in [
        ("hitching_rail", -5.0, 21.0, left),
        ("water_trough", 0.5, 21.0, left),
        ("wagon_team", 7.0, 23.5, along),
        ("street_lamp", -11.0, 9.0, -left),
        ("street_lamp", 11.0, 9.0, -left),
        ("street_lamp", 0.0, 24.5, left),
    ] {
        put(key, standing(world, world.home + along * ahead + left * aside, facing));
    }
}

/// Keeps a camp beside each railhead, shifted now and then as the work moves on, and a
/// gang with its tools where the rails are being laid. Both go when the edge opens.
fn move_camps(
    mut commands: Commands,
    time: Res<Time>,
    launch: Res<Launch>,
    mut camps: ResMut<Camps>,
    sim: Res<Sim>,
    models: Res<ModelLibrary>,
) {
    let now = time.elapsed_secs();
    if now < camps.next {
        return;
    }
    camps.next = now + EVERY;
    let world = &sim.land;
    camps.pitched.retain(|id, camp| {
        let working = world
            .track
            .edge(*id)
            .is_some_and(|e| matches!(e.state, EdgeState::Building { .. }));
        if !working {
            strike(&mut commands, &mut camp.tents);
            strike(&mut commands, &mut camp.gang);
        }
        working
    });
    let whole = launch.has("lineside");
    for (id, edge) in world.track.edges() {
        let EdgeState::Building { from, progress } = edge.state else {
            continue;
        };
        let camp = camps.pitched.entry(id).or_default();
        if camp.camp_at.is_none_or(|at| (progress - at).abs() > CAMP_MOVES) {
            strike(&mut commands, &mut camp.tents);
            camp.camp_at = Some(progress);
        }
        if camp.gang_at.is_none_or(|at| (progress - at).abs() >= GANG_MOVES) {
            strike(&mut commands, &mut camp.gang);
            camp.gang_at = Some(progress);
        }
        let head = Railhead { edge, from, progress };
        if camp.tents.is_empty() {
            let mut stand = |key: &str, pose: Transform| {
                // A model not made yet would show as a plain box.
                if models.manifest().get(key).is_some() {
                    camp.tents.push(models.spawn(&mut commands, key, pose));
                }
            };
            pitch(&sim, &head, whole, &mut stand);
        }
        if camp.gang.is_empty() && whole {
            let mut stand = |key: &str, pose: Transform| {
                if models.manifest().get(key).is_some() {
                    camp.gang.push(models.spawn(&mut commands, key, pose));
                }
            };
            set_to_work(world, &head, &mut stand);
        }
    }
}

fn strike(commands: &mut Commands, things: &mut Vec<Entity>) {
    for thing in things.drain(..) {
        commands.entity(thing).despawn();
    }
}

/// Where the rails have got to on an edge.
struct Railhead<'a> {
    edge: &'a Edge,
    from: End,
    progress: f64,
}

impl Railhead<'_> {
    /// The place so many metres ahead of the railhead (or, less than zero, behind it),
    /// as a distance along the edge, if that is on the edge.
    fn ahead(&self, metres: f64) -> Option<f64> {
        let length = self.edge.segment.length;
        let s = match self.from {
            End::A => self.progress + metres,
            End::B => length - self.progress - metres,
        };
        (0.0..=length).contains(&s).then_some(s)
    }

    /// The way the work is going at a place, and the way to its right.
    fn ways(&self, s: f64) -> (DVec2, DVec2) {
        let along = direction(self.edge.segment.heading_at(s)) * if self.from == End::A { 1.0 } else { -1.0 };
        (along, DVec2::new(-along.y, along.x))
    }
}

/// Finds ground for a camp near the railhead, clear of everything that is to be dug, and
/// pitches it: two rows of tents facing each other across a lane with the fire in it,
/// the wagons and stores at the end nearest the line.
fn pitch(sim: &Sim, head: &Railhead, whole: bool, stand: &mut dyn FnMut(&str, Transform)) {
    let world = &sim.land;
    let formation = world.rules.formation;
    let segment = &head.edge.segment;
    let mut taken: Vec<(DVec2, f64)> = sim
        .sites()
        .iter()
        .filter(|site| site.state != "Prospect")
        .map(|site| (site.at, site.half_size.length()))
        .collect();
    for town in sim.towns() {
        let built = town.plots.iter().filter(|plot| plot.building.is_some());
        taken.extend(built.map(|plot| (plot.centre, plot.depth.max(plot.frontage) / 2.0)));
    }
    // The work reaches out farther the deeper it goes.
    let reach_at = |s: f64, side: DVec2| {
        let level = segment.height_at(s);
        let middle = segment.point(s);
        let depth = |out: f64| {
            let at = middle + side * out;
            world.terrain.height_at(at.x, at.y) - level
        };
        let most = [0.0, 12.0, 24.0].into_iter().map(depth).fold(0.0f32, |most, d| {
            most.max(if d > 0.0 { d * formation.cut_run } else { -d * formation.fill_run })
        });
        f64::from(formation.half_width + most)
    };
    let mut best: Option<(f64, DVec2, DVec2, DVec2)> = None;
    for back in [-30.0, 20.0, -80.0, 80.0, -140.0, 150.0, -220.0, 240.0] {
        let Some(s) = head.ahead(back) else { continue };
        let (along, right) = head.ways(s);
        for side in [right, -right] {
            let near = [-30.0, 0.0, 30.0]
                .into_iter()
                .map(|off| reach_at((s + off).clamp(0.0, segment.length), side))
                .fold(0.0, f64::max);
            for more in [0.0, 12.0, 28.0] {
                let out = near + CAMP_CLEAR + CAMP_DEPTH / 2.0 + more;
                let at = segment.point(s) + side * out;
                let mut range = (f32::INFINITY, f32::NEG_INFINITY);
                let (mut trees, mut spoilt) = (0.0f32, false);
                for u in [-1.0, -0.5, 0.0, 0.5, 1.0] {
                    for v in [-1.0, 0.0, 1.0] {
                        let p = at + along * u * CAMP_LENGTH / 2.0 + side * v * CAMP_DEPTH / 2.0;
                        let ground = world.terrain.height_at(p.x, p.y);
                        range = (range.0.min(ground), range.1.max(ground));
                        trees = trees.max(wooded(&world.terrain, p));
                        spoilt |= is_worked(&world.terrain, p)
                            || world.track_near(p, 16.0).is_some()
                            || taken.iter().any(|(centre, radius)| centre.distance(p) < radius + 4.0);
                    }
                }
                if spoilt || range.0 < 1.0 {
                    continue;
                }
                let score = f64::from(range.1 - range.0) + f64::from(trees) * 6.0 + back.abs() / 40.0 + out / 25.0;
                if best.is_none_or(|(least, ..)| score < least) {
                    best = Some((score, at, along, side));
                }
            }
        }
    }
    let Some((_, at, along, side)) = best else {
        return;
    };
    let mut put = |key: &str, u: f64, v: f64, facing: DVec2| {
        stand(key, standing(world, at + along * u + side * v, facing));
    };
    // `u` runs along the line and `v` away from it.
    put("crew_tent", 0.0, 8.5, -side);
    if !whole {
        return;
    }
    put("crew_tent", -9.0, 8.5, -side);
    put("crew_tent", 9.0, 8.5, -side);
    put("crew_tent", -4.5, -4.5, side);
    put("crew_tent", 4.5, -4.5, side);
    put("campfire", 0.5, 2.0, side);
    put("worker_standing", 2.0, 3.2, DVec2::new(-along.x, -along.y));
    put("worker_standing", -1.2, 1.0, along);
    put("wagon_team", 16.0, 4.0, along);
    put("water_trough", 15.0, -1.0, side);
    put("hitching_rail", 15.0, 9.0, -side);
    put("timber_stack", -16.5, -5.0, along);
    put("tool_pile", -14.0, 1.5, side);
    put("wheelbarrow", -15.0, 4.5, along);
    put("log_pile", -9.5, -5.5, along);
    // Powder is kept well away from the fires, and only where there is rock to blast.
    let magazine = at - along * POWDER_AWAY + side * 6.0;
    let level = (world.terrain.height_at(magazine.x, magazine.y) - world.terrain.height_at(at.x, at.y)).abs() < 5.0;
    if head.edge.survey.max_cut > POWDER_FOR_CUT
        && level
        && !is_worked(&world.terrain, magazine)
        && world.track_near(magazine, 30.0).is_none()
        && taken.iter().all(|(centre, radius)| centre.distance(magazine) > radius + 20.0)
    {
        put("powder_magazine", -POWDER_AWAY, 6.0, along);
    }
}

/// The gang where the rails are being laid, with their rails and sleepers behind them
/// and the diggers in front. Nothing stands but on formation that is level already.
fn set_to_work(world: &World, head: &Railhead, stand: &mut dyn FnMut(&str, Transform)) {
    // What, how far ahead of the last rail, how far to the right, and which way it faces:
    // ahead, back, or to the right.
    const PLACES: [(&str, f64, f64, (f64, f64)); 12] = [
        ("rail_stack", -14.0, 4.0, (1.0, 0.0)),
        ("sleeper_stack", -7.0, -4.0, (1.0, 0.0)),
        ("sleeper_stack", -11.0, -4.0, (1.0, 0.0)),
        ("tool_pile", -3.0, 3.9, (0.0, -1.0)),
        ("worker_pick", 2.0, 1.4, (0.0, -1.0)),
        ("worker_shovel", 3.2, -1.5, (0.0, 1.0)),
        ("worker_standing", 0.5, 3.2, (0.0, -1.0)),
        ("worker_shovel", 5.0, 1.8, (1.0, 0.0)),
        ("worker_pick", 6.5, -0.6, (1.0, 0.0)),
        ("wheelbarrow", 4.5, -3.4, (-1.0, 0.0)),
        ("dump_cart", 11.0, 0.6, (1.0, 0.0)),
        ("spoil_heap", 9.0, 3.6, (1.0, 0.0)),
    ];
    for (key, ahead, right, (fore, aside)) in PLACES {
        let Some(s) = head.ahead(ahead) else { continue };
        let (along, across) = head.ways(s);
        let at = head.edge.segment.point(s) + across * right;
        let ground = world.terrain.height_at(at.x, at.y);
        if (ground - head.edge.segment.height_at(s)).abs() > GANG_STEP || !head.edge.on_ground(s) {
            continue;
        }
        stand(key, standing(world, at, along * fore + across * aside));
    }
}

/// Keeps a buffer stop at each end of finished track and a stand at each switch.
fn furnish(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<Sim>,
    models: Res<ModelLibrary>,
    mut furnished: ResMut<Furnished>,
) {
    let now = time.elapsed_secs();
    if now < furnished.next {
        return;
    }
    furnished.next = now + EVERY;
    let world = &sim.land;
    let open = |edges: &[EdgeId]| edges.iter().all(|id| world.track.edge(*id).is_some_and(|edge| edge.is_open()));
    let mut wanted: HashMap<NodeId, (Furniture, Transform)> = HashMap::default();
    for (id, node) in world.track.nodes() {
        let along = direction(node.heading);
        let left = DVec2::new(-along.y, along.x);
        let at = |plan: DVec2, lift: f32| Vec3::new(plan.x as f32, node.height + lift, plan.y as f32);
        let facing = |plan: DVec2| Vec3::new(plan.x as f32, 0.0, plan.y as f32);
        match (node.forward.len(), node.back.len()) {
            // The end of the line: the stop faces the train that comes up to it.
            (1, 0) if open(&node.forward) => {
                let pose = Transform::from_translation(at(node.position, RAIL_TOP)).looking_to(facing(along), Vec3::Y);
                wanted.insert(id, (Furniture::BufferStop, pose));
            }
            (0, 1) if open(&node.back) => {
                let pose = Transform::from_translation(at(node.position, RAIL_TOP)).looking_to(facing(-along), Vec3::Y);
                wanted.insert(id, (Furniture::BufferStop, pose));
            }
            (forward, back) if (forward > 1 || back > 1) && open(&node.forward) && open(&node.back) => {
                let pose = Transform::from_translation(at(node.position + left * STAND_SETBACK, 0.0))
                    .looking_to(facing(-left), Vec3::Y);
                wanted.insert(id, (Furniture::SwitchStand, pose));
            }
            _ => {}
        }
    }
    furnished.nodes.retain(|id, (kind, entity)| {
        let keep = wanted.get(id).is_some_and(|(want, _)| want == kind);
        if !keep {
            commands.entity(*entity).despawn();
        }
        keep
    });
    for (id, (kind, pose)) in wanted {
        if furnished.nodes.contains_key(&id) {
            continue;
        }
        let model = match kind {
            Furniture::BufferStop => "buffer_stop",
            Furniture::SwitchStand => "switch_stand",
        };
        furnished.nodes.insert(id, (kind, models.spawn(&mut commands, model, pose)));
    }
}
