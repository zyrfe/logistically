//! Screenshots: F2 at any time, or `--shot PATH` to take one and quit.
use crate::{Launch, camera::Offscreen};
use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
};
use std::path::PathBuf;

/// Frames to wait before an automatic screenshot, so the ground has been built and the
/// first few frames' hitches are over; and how long after it to quit, so the file is
/// written.
const SETTLE: u32 = 90;
const LINGER: u32 = 45;
/// Seconds a `--shot` run is given to shut down by itself once it has asked to.
const STUCK: u64 = 5;

pub struct ShotPlugin;

impl Plugin for ShotPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (on_key, on_launch));
    }
}

fn save(commands: &mut Commands, path: PathBuf, offscreen: Option<&Offscreen>) {
    if let Some(folder) = path.parent().filter(|p| !p.as_os_str().is_empty())
        && let Err(err) = std::fs::create_dir_all(folder)
    {
        warn!("Could not make {}: {err}", folder.display());
        return;
    }
    info!("Screenshot: {}", path.display());
    let shot = match offscreen {
        Some(picture) => Screenshot::image(picture.0.clone()),
        None => Screenshot::primary_window(),
    };
    commands.spawn(shot).observe(save_to_disk(path));
}

fn on_key(
    keys: Res<ButtonInput<KeyCode>>,
    mut commands: Commands,
    offscreen: Option<Res<Offscreen>>,
    mut count: Local<u32>,
) {
    if keys.just_pressed(KeyCode::F2) {
        *count += 1;
        save(&mut commands, format!("shots/logistically-{:03}.png", *count).into(), offscreen.as_deref());
    }
}

fn on_launch(
    launch: Res<Launch>,
    mut commands: Commands,
    offscreen: Option<Res<Offscreen>>,
    mut frame: Local<u32>,
    mut exits: MessageWriter<AppExit>,
) {
    let Some(path) = &launch.shot else {
        return;
    };
    *frame += 1;
    let settle = SETTLE.max(crate::script::length(&launch) + 10);
    if *frame == settle {
        save(&mut commands, path.clone(), offscreen.as_deref());
    }
    if *frame == settle + LINGER {
        exits.write(AppExit::Success);
        // Now and then the engine never finishes shutting down after a run with a
        // hidden window. The picture is on disk by now, so a run that has not gone
        // within a few seconds is ended outright rather than left to hang its caller.
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(STUCK));
            std::process::exit(0);
        });
    }
}
