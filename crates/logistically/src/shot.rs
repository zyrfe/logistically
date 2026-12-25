//! Screenshots: F2 at any time, or `--shot PATH` to take one and quit. A script can take
//! more on the way, with its step `shot:NAME`.
use crate::{Launch, camera::Offscreen};
use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

/// Frames to wait before an automatic screenshot, so the ground has been built and the
/// first few frames' hitches are over; and how many more to run once the file is seen on
/// disk, so it is whole.
const SETTLE: u32 = 90;
const LINGER: u32 = 10;
/// Seconds to wait for the picture to reach the disk before giving it up. On a busy
/// machine saving can take far longer than any fixed count of frames.
const SAVING: u64 = 60;
/// Seconds a `--shot` run is given to shut down by itself once it has asked to.
const STUCK: u64 = 5;

pub struct ShotPlugin;

impl Plugin for ShotPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Asked>().add_systems(Update, (on_key, on_script, on_launch));
    }
}

/// Pictures a script has asked for, by name.
#[derive(Resource, Default)]
pub struct Asked(pub Vec<String>);

/// Takes the pictures a script asks for, beside the one the run ends with.
fn on_script(mut asked: ResMut<Asked>, launch: Res<Launch>, mut commands: Commands, offscreen: Option<Res<Offscreen>>) {
    if asked.0.is_empty() {
        return;
    }
    let folder = launch.shot.as_ref().and_then(|path| path.parent()).unwrap_or(std::path::Path::new("shots"));
    for name in asked.0.drain(..) {
        save(&mut commands, folder.join(format!("{name}.png")), offscreen.as_deref());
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

/// How far a `--shot` run has got.
#[derive(Default)]
enum Stage {
    #[default]
    Settling,
    /// The picture has been asked for; it is not on disk yet.
    Saving(Instant),
    /// The picture is on disk; the run ends at this frame.
    Leaving(u32),
    Left,
}

fn on_launch(
    launch: Res<Launch>,
    mut commands: Commands,
    offscreen: Option<Res<Offscreen>>,
    mut frame: Local<u32>,
    mut stage: Local<Stage>,
    mut exits: MessageWriter<AppExit>,
    script: Res<crate::script::Script>,
) {
    let Some(path) = &launch.shot else {
        return;
    };
    *frame += 1;
    match *stage {
        Stage::Settling => {
            // A script can take longer than its steps say: it waits for worlds being made.
            if *frame >= SETTLE.max(crate::script::length(&launch) + 10) && script.done_for() >= 10 {
                // An older picture of the same name would be taken for the new one.
                let _ = std::fs::remove_file(path);
                save(&mut commands, path.clone(), offscreen.as_deref());
                *stage = Stage::Saving(Instant::now());
            }
        }
        Stage::Saving(since) => {
            let written = std::fs::metadata(path).is_ok_and(|file| file.len() > 0);
            if written {
                *stage = Stage::Leaving(*frame + LINGER);
            } else if since.elapsed() > Duration::from_secs(SAVING) {
                error!("The screenshot was not written to {} in {SAVING} s", path.display());
                *stage = Stage::Leaving(*frame);
            }
        }
        Stage::Leaving(at) => {
            if *frame >= at {
                *stage = Stage::Left;
                exits.write(AppExit::Success);
                // Now and then the engine never finishes shutting down after a run with a
                // hidden window. The picture is on disk by now, so a run that has not gone
                // within a few seconds is ended outright rather than left to hang its
                // caller.
                std::thread::spawn(|| {
                    std::thread::sleep(Duration::from_secs(STUCK));
                    std::process::exit(0);
                });
            }
        }
        Stage::Left => {}
    }
}
