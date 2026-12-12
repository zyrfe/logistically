//! The model manifest, `assets/models/manifest.ron`, written by the Blender exporter.

use bevy::math::Vec3;
use serde::Deserialize;
use std::{collections::BTreeMap, fmt, path::Path};

/// Every model the game knows by name. Generated; see `tools/blender/README.md`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Manifest {
    pub models: BTreeMap<String, ModelEntry>,
}

/// One model: where its file is, how big it is, and where it came from.
#[derive(Debug, Clone, Deserialize)]
pub struct ModelEntry {
    /// Path of the `.glb`, relative to the assets folder.
    pub file: String,
    /// Path of the `.blend` source, relative to the assets folder.
    #[serde(default)]
    pub source: String,
    pub class: ModelClass,
    pub size: Size,
    /// Present for rolling stock.
    #[serde(default)]
    pub vehicle: Option<VehicleSpec>,
    /// Triangles at full detail, as measured by the exporter.
    #[serde(default)]
    pub triangles: u32,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub licence: String,
}

/// What kind of thing a model is; sets its triangle budget and origin rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
pub enum ModelClass {
    Locomotive,
    Tender,
    FreightCar,
    PassengerCar,
    Building,
    Structure,
    Prop,
}

impl ModelClass {
    /// Rolling stock: origin at top of rail on the centreline, midway between couplers.
    pub fn is_vehicle(self) -> bool {
        matches!(
            self,
            Self::Locomotive | Self::Tender | Self::FreightCar | Self::PassengerCar
        )
    }
}

/// Measured extents in metres. `length` runs along the model's front axis (Bevy Z),
/// `width` across it (Bevy X), `height` up from the origin (Bevy Y).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Size {
    pub length: f32,
    pub width: f32,
    pub height: f32,
}

impl Size {
    /// The size used for a stand-in when a key is not in the manifest at all.
    pub const UNKNOWN: Size = Size {
        length: 2.0,
        width: 2.0,
        height: 2.0,
    };

    /// As a Bevy extent: (width, height, length).
    pub fn extent(self) -> Vec3 {
        Vec3::new(self.width, self.height, self.length)
    }
}

/// Rolling-stock dimensions, measured from the `pivot_*` and `coupler_*` empties.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct VehicleSpec {
    /// Distance between the front and rear pivots (truck centres).
    pub pivot_spacing: f32,
    /// Length over the coupler faces.
    pub coupler_length: f32,
}

/// Why the manifest could not be read.
#[derive(Debug)]
pub enum ManifestError {
    Io(std::io::Error),
    Parse(ron::error::SpannedError),
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "cannot read the manifest: {e}"),
            Self::Parse(e) => write!(f, "cannot parse the manifest: {e}"),
        }
    }
}

impl std::error::Error for ManifestError {}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        ron::from_str(text).map_err(ManifestError::Parse)
    }

    pub fn load(path: &Path) -> Result<Self, ManifestError> {
        let text = std::fs::read_to_string(path).map_err(ManifestError::Io)?;
        Self::parse(&text)
    }

    pub fn get(&self, key: &str) -> Option<&ModelEntry> {
        self.models.get(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn assets() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets")
    }

    #[test]
    fn checked_in_manifest_parses_and_its_files_exist() {
        let manifest = Manifest::load(&assets().join(crate::MANIFEST_PATH)).unwrap();
        assert!(!manifest.models.is_empty());
        for (key, entry) in &manifest.models {
            assert!(assets().join(&entry.file).is_file(), "{key}: no {}", entry.file);
            assert!(entry.size.length > 0.0 && entry.size.width > 0.0 && entry.size.height > 0.0);
            assert_eq!(entry.class.is_vehicle(), entry.vehicle.is_some(), "{key}");
        }
    }

    #[test]
    fn vehicles_are_plausibly_sized() {
        let manifest = Manifest::load(&assets().join(crate::MANIFEST_PATH)).unwrap();
        for (key, entry) in manifest.models.iter().filter(|(_, e)| e.class.is_vehicle()) {
            let v = entry.vehicle.unwrap();
            assert!(v.pivot_spacing < v.coupler_length, "{key}");
            assert!((entry.size.length - v.coupler_length).abs() < 0.5, "{key}");
            // Loading gauge of the period: about 3.2 m wide, 4.6 m above rail.
            assert!(entry.size.width <= 3.25 && entry.size.height <= 4.7, "{key}");
        }
    }

    #[test]
    fn tileable_models_are_exactly_one_tile_long() {
        // Platforms, docks, conveyors, trestle decks, walls and fences are laid end to end
        // at their manifest length, so that length must be the tile pitch with nothing
        // sticking out past the ends.
        let manifest = Manifest::load(&assets().join(crate::MANIFEST_PATH)).unwrap();
        for (key, pitch) in [
            ("platform", 20.0),
            ("loading_dock", 20.0),
            ("conveyor_segment", 10.0),
            ("trestle_deck", 10.0),
            ("retaining_wall", 10.0),
            ("fence_segment", 10.0),
        ] {
            if let Some(entry) = manifest.get(key) {
                assert!((entry.size.length - pitch).abs() < 0.002, "{key}: {}", entry.size.length);
            }
        }
    }

    #[test]
    fn parses_a_minimal_entry() {
        let text = r#"(models: { "x": (file: "models/x.glb", class: Prop,
            size: (length: 1.0, width: 2.0, height: 3.0), vehicle: None) })"#;
        let m = Manifest::parse(text).unwrap();
        assert_eq!(m.get("x").unwrap().size.extent(), Vec3::new(2.0, 3.0, 1.0));
    }
}
