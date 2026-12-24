//! Things standing beside the line, drawn with the Blender-made models: the depot and
//! water tower where the company starts, a crew's tent at each railhead, a buffer stop
//! at each end of finished track and a switch stand at each switch.
use crate::sim::Sim;
use bevy::{math::DVec2, platform::collections::HashMap, prelude::*};
use logistically_assets::ModelLibrary;
use logistically_land::{EdgeId, EdgeState, End, NodeId, World, alignment::direction};

/// Metres from the centreline to things that stand clear of the formation.
const DEPOT_SETBACK: f64 = 13.0;
const TOWER_SETBACK: f64 = 9.0;
const TENT_SETBACK: f64 = 14.0;
const STAND_SETBACK: f64 = 3.2;
/// Top of rail above the formation, in metres.
const RAIL_TOP: f32 = 0.42;
/// Seconds between looks at the track for ends and switches.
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
    tents: HashMap<EdgeId, Entity>,
}

pub struct SceneryPlugin;

impl Plugin for SceneryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Camps>()
            .init_resource::<Furnished>()
            .add_systems(Startup, place_depot)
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

fn place_depot(mut commands: Commands, sim: Res<Sim>, models: Res<ModelLibrary>) {
    let world = &sim.land;
    // The starting track is the first edge; its middle is home.
    let Some((_, edge)) = world.track.edges().next() else {
        return;
    };
    let along = direction(edge.segment.heading);
    let left = DVec2::new(-along.y, along.x);
    // Both face the track.
    models.spawn(
        &mut commands,
        "depot",
        standing(world, world.home + left * DEPOT_SETBACK, -left),
    );
    models.spawn(
        &mut commands,
        "water_tower",
        standing(world, world.home + along * 70.0 - left * TOWER_SETBACK, left),
    );
}

/// Keeps a tent beside each railhead, and strikes it when the edge opens.
fn move_camps(
    mut commands: Commands,
    mut camps: ResMut<Camps>,
    sim: Res<Sim>,
    models: Res<ModelLibrary>,
    mut transforms: Query<&mut Transform>,
) {
    let world = &sim.land;
    camps.tents.retain(|id, tent| {
        let working = world
            .track
            .edge(*id)
            .is_some_and(|e| matches!(e.state, EdgeState::Building { .. }));
        if !working {
            commands.entity(*tent).despawn();
        }
        working
    });
    for (id, edge) in world.track.edges() {
        let EdgeState::Building { from, progress } = edge.state else {
            continue;
        };
        let face = match from {
            End::A => progress,
            End::B => edge.segment.length - progress,
        };
        let along = direction(edge.segment.heading_at(face));
        let left = DVec2::new(-along.y, along.x);
        let pose = standing(world, edge.segment.point(face) + left * TENT_SETBACK, -left);
        match camps.tents.get(&id) {
            Some(tent) => {
                if let Ok(mut transform) = transforms.get_mut(*tent) {
                    *transform = pose;
                }
            }
            None => {
                let tent = models.spawn(&mut commands, "crew_tent", pose);
                camps.tents.insert(id, tent);
            }
        }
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
