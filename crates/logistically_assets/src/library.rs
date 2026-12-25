//! The model library: models spawned by key, with stand-ins for anything missing.

use crate::{
    manifest::{Manifest, ModelEntry, Size},
    paths::{MANIFEST_PATH, assets_dir},
};
use bevy::{
    gltf::Gltf,
    platform::collections::{HashMap, HashSet},
    prelude::*,
    world_serialization::WorldInstanceReady,
};
use std::path::{Path, PathBuf};

/// Loads the manifest into a [`ModelLibrary`] and turns every [`Model`] entity into the
/// model's scene, or into a stand-in box if the model cannot be had.
///
/// Add it after `DefaultPlugins` (configured with [`crate::asset_plugin`]).
#[derive(Default)]
pub struct ModelsPlugin {
    /// Overrides where the manifest and models are read from (default: [`assets_dir`]).
    pub assets_dir: Option<PathBuf>,
}

impl Plugin for ModelsPlugin {
    fn build(&self, app: &mut App) {
        let dir = self
            .assets_dir
            .clone()
            .unwrap_or_else(|| assets_dir().to_path_buf());
        app.insert_resource(ModelLibrary::load(&dir))
            .init_resource::<crate::scatter::Parts>()
            .add_systems(Update, (requeue_reloaded, resolve_models, crate::scatter::collect_parts).chain())
            .add_observer(mark_ready);
    }
}

/// Put this on an entity (or use [`ModelLibrary::spawn`]) to show a model there. The
/// model's scene, or its stand-in, is spawned as children of the entity.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
#[require(Transform, Visibility)]
pub struct Model {
    pub key: String,
}

impl Model {
    pub fn new(key: impl Into<String>) -> Self {
        Self { key: key.into() }
    }
}

/// Where a [`Model`] entity is in being resolved. Added by the plugin.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelStatus {
    /// The `.glb` is loading.
    Loading,
    /// Loaded; the scene is being spawned.
    Spawning,
    /// The model's scene is in place.
    Ready,
    /// The model could not be had; a plain box stands in for it.
    StandIn,
}

impl ModelStatus {
    /// Ready or standing in: nothing more will happen unless the file changes.
    pub fn is_settled(self) -> bool {
        matches!(self, Self::Ready | Self::StandIn)
    }
}

/// Marks the stand-in box child of a [`Model`] entity.
#[derive(Component, Debug)]
pub struct StandIn;

/// Every model the game knows by key, read from `assets/models/manifest.ron`.
#[derive(Resource, Debug)]
pub struct ModelLibrary {
    dir: PathBuf,
    manifest: Manifest,
    manifest_error: Option<String>,
    handles: HashMap<String, Handle<Gltf>>,
    stand_ins: HashMap<String, (Handle<Mesh>, Handle<StandardMaterial>)>,
    warned: HashSet<String>,
}

/// Colour of a stand-in for a model whose file is missing or broken.
pub const MISSING_COLOUR: Color = Color::srgb(0.85, 0.2, 0.75);
/// Colour of a stand-in for a key the manifest does not know.
pub const UNKNOWN_COLOUR: Color = Color::srgb(0.95, 0.5, 0.1);

impl ModelLibrary {
    /// Reads the manifest from an assets folder. A missing or broken manifest is logged
    /// and leaves the library empty, so every model becomes a stand-in.
    pub fn load(assets_dir: &Path) -> Self {
        let path = assets_dir.join(MANIFEST_PATH);
        let (manifest, manifest_error) = match Manifest::load(&path) {
            Ok(m) => {
                info!("Model manifest: {} models from {}", m.models.len(), path.display());
                (m, None)
            }
            Err(e) => {
                error!("{} ({}); every model will be a stand-in", e, path.display());
                (Manifest::default(), Some(e.to_string()))
            }
        };
        Self {
            dir: assets_dir.to_path_buf(),
            manifest,
            manifest_error,
            handles: HashMap::default(),
            stand_ins: HashMap::default(),
            warned: HashSet::default(),
        }
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// Why the manifest could not be read, if it could not.
    pub fn manifest_error(&self) -> Option<&str> {
        self.manifest_error.as_deref()
    }

    pub fn assets_dir(&self) -> &Path {
        &self.dir
    }

    pub fn entry(&self, key: &str) -> Option<&ModelEntry> {
        self.manifest.get(key)
    }

    /// Every key in the manifest, in order.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.manifest.models.keys().map(String::as_str)
    }

    /// The model's measured size, or [`Size::UNKNOWN`] for a key not in the manifest.
    pub fn size(&self, key: &str) -> Size {
        self.entry(key).map_or(Size::UNKNOWN, |e| e.size)
    }

    /// Spawns a model where `place` puts it (a `Transform`, or whatever the game works one
    /// out from) and returns its entity. The scene (or stand-in) arrives as children once
    /// loaded; the entity can be moved at once.
    pub fn spawn(&self, commands: &mut Commands, key: &str, place: impl Bundle) -> Entity {
        commands
            .spawn((Name::new(format!("model {key}")), Model::new(key), place))
            .id()
    }

    fn warn_once(&mut self, key: &str, message: impl FnOnce() -> String) {
        if self.warned.insert(key.to_owned()) {
            warn!("{}", message());
        }
    }
}

/// Spawn the scene or a stand-in for every model that does not have one yet.
fn resolve_models(
    mut commands: Commands,
    mut library: ResMut<ModelLibrary>,
    asset_server: Res<AssetServer>,
    gltfs: Res<Assets<Gltf>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    models: Query<(Entity, &Model, Option<&ModelStatus>)>,
) {
    for (entity, model, status) in &models {
        let key = model.key.as_str();
        match status {
            None => {
                let Some(entry) = library.entry(key) else {
                    library.warn_once(key, || {
                        format!("Model {key:?} is not in the manifest; showing a stand-in")
                    });
                    stand_in(&mut commands, &mut library, &mut meshes, &mut materials, entity, key);
                    continue;
                };
                let file = entry.file.clone();
                if !library.dir.join(&file).is_file() {
                    library.warn_once(key, || {
                        format!("Model {key:?}: {file} is missing; showing a stand-in")
                    });
                    stand_in(&mut commands, &mut library, &mut meshes, &mut materials, entity, key);
                    continue;
                }
                library
                    .handles
                    .entry(key.to_owned())
                    .or_insert_with(|| asset_server.load(file));
                commands.entity(entity).insert(ModelStatus::Loading);
            }
            Some(ModelStatus::Loading) => {
                let Some(handle) = library.handles.get(key).cloned() else {
                    commands.entity(entity).remove::<ModelStatus>();
                    continue;
                };
                match asset_server.load_state(&handle) {
                    bevy::asset::LoadState::Loaded => {
                        let scene = gltfs
                            .get(&handle)
                            .and_then(|g| g.default_scene.clone().or_else(|| g.scenes.first().cloned()));
                        if let Some(scene) = scene {
                            commands
                                .entity(entity)
                                .insert((WorldAssetRoot(scene), ModelStatus::Spawning));
                        } else {
                            library.warn_once(key, || {
                                format!("Model {key:?}: the file has no scene; showing a stand-in")
                            });
                            stand_in(&mut commands, &mut library, &mut meshes, &mut materials, entity, key);
                        }
                    }
                    bevy::asset::LoadState::Failed(err) => {
                        library.warn_once(key, || {
                            format!("Model {key:?} failed to load ({err}); showing a stand-in")
                        });
                        stand_in(&mut commands, &mut library, &mut meshes, &mut materials, entity, key);
                    }
                    _ => {}
                }
            }
            Some(_) => {}
        }
    }
}

fn stand_in(
    commands: &mut Commands,
    library: &mut ModelLibrary,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    entity: Entity,
    key: &str,
) {
    let size = library.size(key);
    let known = library.entry(key).is_some();
    let (mesh, material) = library
        .stand_ins
        .entry(key.to_owned())
        .or_insert_with(|| {
            let e = size.extent();
            let colour = if known { MISSING_COLOUR } else { UNKNOWN_COLOUR };
            (
                meshes.add(Cuboid::new(e.x, e.y, e.z)),
                materials.add(StandardMaterial {
                    base_color: colour,
                    perceptual_roughness: 0.9,
                    ..default()
                }),
            )
        })
        .clone();
    commands
        .entity(entity)
        .insert(ModelStatus::StandIn)
        .with_child((
            Name::new(format!("stand-in {key}")),
            StandIn,
            Mesh3d(mesh),
            MeshMaterial3d(material),
            Transform::from_xyz(0.0, size.height / 2.0, 0.0),
        ));
}

fn mark_ready(ready: On<WorldInstanceReady>, mut statuses: Query<&mut ModelStatus>) {
    if let Ok(mut status) = statuses.get_mut(ready.entity) {
        *status = ModelStatus::Ready;
    }
}

/// When a model file that had failed is loaded again (fixed and re-exported while the
/// game runs with `hot_reload`), drop its stand-ins so the model is resolved afresh.
/// Changes to models that loaded fine are handled by Bevy, which respawns the scene.
fn requeue_reloaded(
    mut commands: Commands,
    mut events: MessageReader<AssetEvent<Gltf>>,
    mut library: ResMut<ModelLibrary>,
    models: Query<(Entity, &Model, &ModelStatus, Option<&Children>)>,
    stand_ins: Query<(), With<StandIn>>,
) {
    for event in events.read() {
        let (AssetEvent::LoadedWithDependencies { id } | AssetEvent::Modified { id }) = event else {
            continue;
        };
        let Some(key) = library
            .handles
            .iter()
            .find(|(_, h)| h.id() == *id)
            .map(|(k, _)| k.clone())
        else {
            continue;
        };
        for (entity, model, status, children) in &models {
            if model.key != key || *status != ModelStatus::StandIn {
                continue;
            }
            for child in children.into_iter().flatten() {
                if stand_ins.contains(*child) {
                    commands.entity(*child).despawn();
                }
            }
            commands.entity(entity).insert(ModelStatus::Loading);
            library.warned.remove(&key);
            info!("Model {key:?} reloaded; replacing its stand-in");
        }
    }
}
