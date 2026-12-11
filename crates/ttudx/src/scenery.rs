//! Things standing beside the line, drawn with the Blender-made models: the depot and
//! water tower where the company starts, and a crew's tent at each railhead.
use crate::sim::Sim;
use bevy::{math::DVec2, platform::collections::HashMap, prelude::*};
use ttudx_assets::ModelLibrary;
use ttudx_land::{EdgeId, EdgeState, End, World, alignment::direction};

/// Metres from the centreline to things that stand clear of the formation.
const DEPOT_SETBACK: f64 = 13.0;
const TOWER_SETBACK: f64 = 9.0;
const TENT_SETBACK: f64 = 14.0;

#[derive(Resource, Default)]
struct Camps {
    tents: HashMap<EdgeId, Entity>,
}

pub struct SceneryPlugin;

impl Plugin for SceneryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Camps>()
            .add_systems(Startup, place_depot)
            .add_systems(Update, move_camps.after(crate::sim::tick));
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
    let world = &sim.world;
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
    let world = &sim.world;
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
