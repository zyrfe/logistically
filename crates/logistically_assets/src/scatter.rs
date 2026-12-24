//! Many copies of a model, cheaply.
//!
//! A [`crate::Model`] entity carries a whole scene: right for a locomotive, wasteful for
//! each of ten thousand trees. [`Parts`] gives the meshes and materials a model is made
//! of, with where each sits relative to the model's origin, so the game can spawn one
//! small entity for each and let the renderer draw every copy of a mesh in one batch.
use crate::library::{Model, ModelStatus};
use bevy::{
    platform::collections::{HashMap, HashSet},
    prelude::*,
};

/// Frames a model is given, once its scene is in place, for its meshes to turn up.
const PATIENCE: u32 = 120;

/// One mesh of a model.
#[derive(Clone, Debug)]
pub struct Part {
    pub mesh: Handle<Mesh>,
    pub material: Handle<StandardMaterial>,
    /// Where the mesh sits relative to the model's origin.
    pub offset: Transform,
}

/// The parts of models, by key, as they become known.
#[derive(Resource, Default)]
pub struct Parts {
    ready: HashMap<String, Vec<Part>>,
    asked: HashSet<String>,
}

impl Parts {
    /// The parts of a model, once it has loaded. The first call for a key starts it
    /// loading; until then, and for a few frames after, this is `None`. A model that
    /// is missing gives the one box that stands in for it.
    pub fn of(&mut self, commands: &mut Commands, key: &str) -> Option<&[Part]> {
        if !self.ready.contains_key(key) && self.asked.insert(key.to_owned()) {
            commands.spawn((
                Name::new(format!("parts of {key}")),
                Template { key: key.to_owned(), waited: 0 },
                Model::new(key),
                Visibility::Hidden,
            ));
        }
        self.get(key)
    }

    /// The parts of a model already asked for with [`Parts::of`], if they are known yet.
    pub fn get(&self, key: &str) -> Option<&[Part]> {
        self.ready.get(key).map(Vec::as_slice)
    }
}

/// A hidden copy of a model, kept only until its parts have been read off it.
#[derive(Component)]
pub(crate) struct Template {
    key: String,
    waited: u32,
}

pub(crate) fn collect_parts(
    mut commands: Commands,
    mut parts: ResMut<Parts>,
    mut templates: Query<(Entity, &mut Template, &ModelStatus, &GlobalTransform)>,
    children: Query<&Children>,
    meshes: Query<(&Mesh3d, &MeshMaterial3d<StandardMaterial>, &GlobalTransform)>,
) {
    for (entity, mut template, status, root) in &mut templates {
        if !status.is_settled() {
            continue;
        }
        // Give the scene a frame for its transforms to be worked out.
        template.waited += 1;
        if template.waited < 2 {
            continue;
        }
        let found: Vec<Part> = children
            .iter_descendants(entity)
            .filter_map(|child| meshes.get(child).ok())
            .map(|(mesh, material, place)| Part {
                mesh: mesh.0.clone(),
                material: material.0.clone(),
                offset: place.reparented_to(root),
            })
            .collect();
        if found.is_empty() && template.waited < PATIENCE {
            continue;
        }
        if found.is_empty() {
            warn!("Model {:?} has no meshes to scatter", template.key);
        }
        parts.ready.insert(template.key.clone(), found);
        commands.entity(entity).despawn();
    }
}
