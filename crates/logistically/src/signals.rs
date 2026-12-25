//! Signals beside the track: a semaphore for each one the railway has, standing to the
//! driver's right and facing the trains it governs, its arm level for danger and
//! dropped for clear.
use crate::sim::Sim;
use bevy::{platform::collections::HashMap, prelude::*};
use logistically_assets::ModelLibrary;
use logistically_rail::Aspect;

/// Seconds between looks at what the signals show.
const EVERY: f32 = 0.2;
/// Metres from the centreline to the mast, and from top of rail down to its foot.
const ASIDE: f32 = 2.4;
const RAIL_TOP: f32 = 0.42;
/// How far the arm drops from level when the line ahead is clear, in degrees.
const CLEAR_DROP: f32 = 60.0;
/// What the model calls the part that turns.
const ARM: &str = "arm";

/// A signal's place, to the decimetre, and the way it faces: enough to tell it from any
/// other.
type Place = (IVec3, IVec2);

#[derive(Component)]
struct Semaphore {
    aspect: Aspect,
    /// The arm, once the model has arrived, and what it was last set to show.
    arm: Option<Entity>,
    shown: Option<Aspect>,
}

#[derive(Resource, Default)]
struct Posts {
    standing: HashMap<Place, Entity>,
    next: f32,
}

pub struct SignalsPlugin;

impl Plugin for SignalsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Posts>()
            .add_systems(crate::sim::Replaced, forget)
            .add_systems(Update, (keep, set_arms).chain().after(crate::sim::tick));
    }
}

/// The world has been replaced: its signals go.
fn forget(mut commands: Commands, mut posts: ResMut<Posts>) {
    for (_, entity) in std::mem::take(&mut *posts).standing {
        commands.entity(entity).despawn();
    }
}

/// Stands a semaphore at each signal, takes away those that are gone and notes what
/// each shows.
fn keep(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<Sim>,
    models: Res<ModelLibrary>,
    mut posts: ResMut<Posts>,
    mut semaphores: Query<&mut Semaphore>,
) {
    let now = time.elapsed_secs();
    if now < posts.next {
        return;
    }
    posts.next = now + EVERY;
    let mut wanted: HashMap<Place, (Transform, Aspect)> = HashMap::default();
    for signal in sim.line.signals(&sim.land) {
        let ahead = signal.facing.normalize_or_zero();
        if ahead == Vec3::ZERO {
            continue;
        }
        let right = Vec3::new(-ahead.z, 0.0, ahead.x);
        let foot = signal.position + right * ASIDE - Vec3::Y * RAIL_TOP;
        // Its face is turned to the train coming up to it.
        let pose = Transform::from_translation(foot).looking_to(-ahead, Vec3::Y);
        let place = ((signal.position * 10.0).round().as_ivec3(), (ahead.xz() * 10.0).round().as_ivec2());
        wanted.insert(place, (pose, signal.aspect));
    }
    posts.standing.retain(|place, entity| {
        let keep = wanted.contains_key(place);
        if !keep {
            commands.entity(*entity).despawn();
        }
        keep
    });
    for (place, (pose, aspect)) in wanted {
        match posts.standing.get(&place) {
            Some(entity) => {
                if let Ok(mut semaphore) = semaphores.get_mut(*entity)
                    && semaphore.aspect != aspect
                {
                    semaphore.aspect = aspect;
                }
            }
            None => {
                let entity = models.spawn(&mut commands, "semaphore_signal", pose);
                commands.entity(entity).insert(Semaphore { aspect, arm: None, shown: None });
                posts.standing.insert(place, entity);
            }
        }
    }
}

/// Turns each arm to what its signal shows. A model that has not arrived, or has no
/// arm, is left as it is and looked at again.
fn set_arms(
    mut semaphores: Query<(Entity, &mut Semaphore)>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut transforms: Query<&mut Transform>,
) {
    for (entity, mut semaphore) in &mut semaphores {
        if semaphore.shown == Some(semaphore.aspect) {
            continue;
        }
        if semaphore.arm.is_none() {
            semaphore.arm = children
                .iter_descendants(entity)
                .find(|part| names.get(*part).is_ok_and(|name| name.as_str() == ARM));
        }
        let Some(mut arm) = semaphore.arm.and_then(|arm| transforms.get_mut(arm).ok()) else {
            continue;
        };
        let drop = match semaphore.aspect {
            Aspect::Danger => 0.0,
            Aspect::Clear => CLEAR_DROP,
        };
        // The arm turns about the axis that points out of the signal's face.
        arm.rotation = Quat::from_rotation_z(-drop.to_radians());
        semaphore.shown = Some(semaphore.aspect);
    }
}
