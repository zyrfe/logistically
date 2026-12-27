//! The game's icon in the Dock. A packaged game has it from its bundle; one run straight
//! from `cargo run` has no bundle, and is given it here. Made by `tools/icon/make_icon.swift`.
use bevy::prelude::*;

pub struct IconPlugin;

impl Plugin for IconPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(target_os = "macos")]
        app.add_systems(Startup, put_in_dock);
        #[cfg(not(target_os = "macos"))]
        let _ = app;
    }
}

#[cfg(target_os = "macos")]
fn put_in_dock(_main_thread: bevy::ecs::system::NonSendMarker) {
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::{NSBundle, NSString};
    let Some(main_thread) = MainThreadMarker::new() else { return };
    if NSBundle::mainBundle().bundleIdentifier().is_some() {
        return;
    }
    let path = logistically_assets::assets_dir().join("icon.icns");
    let Some(icon) = NSImage::initWithContentsOfFile(NSImage::alloc(), &NSString::from_str(&path.to_string_lossy())) else {
        warn!("No icon at {}", path.display());
        return;
    };
    // SAFETY: it is given an image, and not the nothing that it may not take.
    unsafe { NSApplication::sharedApplication(main_thread).setApplicationIconImage(Some(&icon)) };
}
