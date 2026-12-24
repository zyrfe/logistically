//! Loads Blender-made models by name, with stand-ins for any that are missing.
//!
//! The models are `.glb` files exported from `.blend` sources by the scripts in
//! `tools/blender/`, listed with their measured sizes in `assets/models/manifest.ron`.
//! Conventions (units, origin, facing, attachment-point names) are in
//! `tools/blender/README.md`. In short: metres; a model's front faces Bevy's forward
//! (-Z), so `Transform::looking_to(direction, Vec3::Y)` points it along `direction`;
//! vehicles have their origin on the track centreline at top of rail.
//!
//! ```ignore
//! App::new()
//!     .add_plugins(DefaultPlugins.set(logistically_assets::asset_plugin()))
//!     .add_plugins(logistically_assets::ModelsPlugin::default())
//!     .add_systems(Startup, |mut commands: Commands, models: Res<ModelLibrary>| {
//!         models.spawn(&mut commands, "boxcar", Transform::from_xyz(0.0, 0.0, 0.0));
//!     });
//! ```

mod library;
mod manifest;
mod paths;
mod scatter;

pub use library::{
    MISSING_COLOUR, Model, ModelLibrary, ModelStatus, ModelsPlugin, StandIn, UNKNOWN_COLOUR,
};
pub use manifest::{Manifest, ManifestError, ModelClass, ModelEntry, Size, VehicleSpec};
pub use scatter::{Part, Parts};
pub use paths::{ASSETS_ENV, MANIFEST_PATH, asset_plugin, assets_dir, find_assets_dir};
