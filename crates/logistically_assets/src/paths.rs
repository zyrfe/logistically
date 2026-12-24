//! Finding the assets folder, which lives at the workspace root rather than beside the
//! game crate.

use bevy::{asset::AssetPlugin, log::warn};
use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};

/// Environment variable that names the assets folder, overriding the search.
pub const ASSETS_ENV: &str = "LOGISTICALLY_ASSETS";

/// The manifest's path inside the assets folder.
pub const MANIFEST_PATH: &str = "models/manifest.ron";

/// Looks for the assets folder: `$LOGISTICALLY_ASSETS` if set, otherwise the first `assets`
/// folder holding `models/manifest.ron` found walking up from the executable, from
/// `$CARGO_MANIFEST_DIR` (set by `cargo run`), from this crate's source folder, and from
/// the working directory. Inside a macOS app bundle, `Contents/Resources/assets` is
/// also tried. Returns `None` if nothing is found.
pub fn find_assets_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(ASSETS_ENV) {
        let dir = PathBuf::from(dir);
        if !dir.join(MANIFEST_PATH).is_file() {
            warn!(
                "{ASSETS_ENV} is {} but it has no {MANIFEST_PATH}; every model will be a stand-in",
                dir.display()
            );
        }
        return Some(tidy(&dir));
    }
    let mut starts: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        starts.extend(exe.parent().map(Path::to_path_buf));
    }
    if let Some(dir) = std::env::var_os("CARGO_MANIFEST_DIR") {
        starts.push(PathBuf::from(dir));
    }
    starts.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")));
    if let Ok(cwd) = std::env::current_dir() {
        starts.push(cwd);
    }
    for start in starts {
        for dir in start.ancestors() {
            for candidate in [dir.join("assets"), dir.join("Resources").join("assets")] {
                if candidate.join(MANIFEST_PATH).is_file() {
                    return Some(tidy(&candidate));
                }
            }
        }
    }
    None
}

/// The assets folder, found once and remembered. Falls back to `assets` (Bevy's own
/// default, relative to the executable) with a warning if the search finds nothing.
pub fn assets_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        find_assets_dir().unwrap_or_else(|| {
            warn!(
                "No assets folder with {MANIFEST_PATH} found; set {ASSETS_ENV}. \
                 Every model will be a stand-in."
            );
            PathBuf::from("assets")
        })
    })
}

/// Bevy's `AssetPlugin`, pointed at [`assets_dir`]. Use it in place of the default:
/// `DefaultPlugins.set(logistically_assets::asset_plugin())`.
///
/// Changed files are watched and reloaded when this crate's `hot_reload` feature is on.
pub fn asset_plugin() -> AssetPlugin {
    AssetPlugin {
        file_path: assets_dir().to_string_lossy().into_owned(),
        ..Default::default()
    }
}

/// An absolute path without `..`. Symlinks are resolved on Unix so the file watcher
/// reports paths under the same root; on Windows `canonicalize` would produce `\\?\`
/// paths, so only make it absolute there.
fn tidy(path: &Path) -> PathBuf {
    #[cfg(not(windows))]
    if let Ok(p) = path.canonicalize() {
        return p;
    }
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_workspace_assets() {
        let dir = find_assets_dir().expect("assets folder");
        assert!(dir.join(MANIFEST_PATH).is_file());
        assert!(dir.ends_with("assets"));
    }
}
