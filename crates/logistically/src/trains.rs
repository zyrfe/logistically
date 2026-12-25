//! Trains on screen: a model for every vehicle, where the simulation says it is.
use crate::sim::Sim;
use bevy::{platform::collections::HashMap, prelude::*};
use logistically_assets::ModelLibrary;
use logistically_core::VehicleId;

/// The model standing in for each vehicle.
#[derive(Resource, Default)]
struct Drawn {
    models: HashMap<VehicleId, Entity>,
}

pub struct TrainsPlugin;

impl Plugin for TrainsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Drawn>()
            .add_systems(crate::sim::Replaced, forget)
            .add_systems(Update, draw.after(crate::sim::tick));
    }
}

/// The world has been replaced: its vehicles go.
fn forget(mut commands: Commands, mut drawn: ResMut<Drawn>) {
    for (_, model) in drawn.models.drain() {
        commands.entity(model).despawn();
    }
}

fn draw(
    mut commands: Commands,
    mut drawn: ResMut<Drawn>,
    sim: Res<Sim>,
    models: Res<ModelLibrary>,
    mut transforms: Query<&mut Transform>,
) {
    let vehicles = sim.line.vehicles(&sim.land);
    let present: HashMap<VehicleId, ()> = vehicles.iter().map(|(v, ..)| (*v, ())).collect();
    drawn.models.retain(|vehicle, model| {
        let keep = present.contains_key(vehicle);
        if !keep {
            commands.entity(*model).despawn();
        }
        keep
    });
    for (vehicle, position, front) in vehicles {
        let pose = Transform::from_translation(position).looking_to(front, Vec3::Y);
        match drawn.models.get(&vehicle) {
            Some(model) => {
                if let Ok(mut transform) = transforms.get_mut(*model) {
                    *transform = pose;
                }
            }
            None => {
                let Some(kind) = sim.line.railway.vehicle(vehicle).and_then(|v| sim.line.railway.kind(v.kind)) else {
                    continue;
                };
                let model = models.spawn(&mut commands, &kind.key, pose);
                drawn.models.insert(vehicle, model);
            }
        }
    }
}
