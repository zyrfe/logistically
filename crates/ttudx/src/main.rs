//! TTUDX: the game. Draws the simulation in `ttudx_land` and takes the player's orders.
//!
//! Command line:
//!   --seed N          the world to generate (default 1870)
//!   --demo            order a few kilometres of track and run the clock forward first
//!   --days N          with --demo, how many days to run before showing anything
//!   --shot PATH       save a screenshot once the view has settled, then quit
//!   --view D,YAW,PITCH  camera distance in metres and angles in degrees
//!   --at X,Z          look at a point this many metres east and south of the start
//!   --at railhead     look at the first railhead under construction
//!   --at end          look at the last free end of track
//!   --at train        follow the company's first train
//!   --speed NAME      start paused, or at watch, slow, normal or fast speed
//!   --preview A,S     hold the track tool on the last free end, aimed A metres ahead
//!                     and S metres to the side, as if the cursor were there
mod camera;
mod hud;
mod palette;
mod scenery;
mod shot;
mod sim;
mod terrain_view;
mod tool;
mod track_view;
mod trains;

use bevy::prelude::*;

/// What the command line asked for.
#[derive(Resource, Clone, Debug)]
pub struct Launch {
    pub seed: u32,
    pub demo: bool,
    pub days: i64,
    pub shot: Option<std::path::PathBuf>,
    pub view: Option<(f32, f32, f32)>,
    pub at: Option<LookAt>,
    pub preview: Option<(f32, f32)>,
    pub speed: Option<sim::Speed>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LookAt {
    /// Metres east and south of where the company starts.
    Offset(f32, f32),
    Railhead,
    End,
    /// Follow the company's first train.
    Train,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Launch, String> {
    let usage = "usage: ttudx [--seed N] [--demo] [--days N] [--shot PATH] [--view DIST,YAW,PITCH] [--at X,Z|railhead|end|train] [--preview AHEAD,ASIDE] [--speed paused|watch|slow|normal|fast]";
    let mut launch = Launch {
        seed: 1870,
        demo: false,
        days: 30,
        shot: None,
        view: None,
        at: None,
        preview: None,
        speed: None,
    };
    while let Some(arg) = args.next() {
        let mut value = |name: &str| {
            args.next()
                .ok_or_else(|| format!("{name} needs a value\n{usage}"))
        };
        match arg.as_str() {
            "--seed" => {
                launch.seed = value("--seed")?
                    .parse()
                    .map_err(|_| format!("--seed takes a whole number\n{usage}"))?;
            }
            "--demo" => launch.demo = true,
            "--days" => {
                launch.days = value("--days")?
                    .parse()
                    .map_err(|_| format!("--days takes a whole number\n{usage}"))?;
            }
            "--shot" => launch.shot = Some(value("--shot")?.into()),
            "--view" => {
                let text = value("--view")?;
                let parts: Vec<f32> = text.split(',').filter_map(|p| p.parse().ok()).collect();
                let [distance, yaw, pitch] = parts[..] else {
                    return Err(format!("--view takes DIST,YAW,PITCH\n{usage}"));
                };
                launch.view = Some((distance, yaw, pitch));
            }
            "--at" => {
                let text = value("--at")?;
                launch.at = Some(if text == "railhead" {
                    LookAt::Railhead
                } else if text == "end" {
                    LookAt::End
                } else if text == "train" {
                    LookAt::Train
                } else {
                    let parts: Vec<f32> = text.split(',').filter_map(|p| p.parse().ok()).collect();
                    let [x, z] = parts[..] else {
                        return Err(format!("--at takes X,Z or railhead\n{usage}"));
                    };
                    LookAt::Offset(x, z)
                });
            }
            "--preview" => {
                let text = value("--preview")?;
                let parts: Vec<f32> = text.split(',').filter_map(|p| p.parse().ok()).collect();
                let [ahead, aside] = parts[..] else {
                    return Err(format!("--preview takes AHEAD,ASIDE\n{usage}"));
                };
                launch.preview = Some((ahead, aside));
            }
            "--speed" => {
                launch.speed = Some(match value("--speed")?.as_str() {
                    "paused" => sim::Speed::Paused,
                    "watch" => sim::Speed::Watch,
                    "slow" => sim::Speed::Slow,
                    "normal" => sim::Speed::Normal,
                    "fast" => sim::Speed::Fast,
                    _ => return Err(format!("--speed takes paused, watch, slow, normal or fast\n{usage}")),
                });
            }
            "-h" | "--help" => return Err(usage.to_string()),
            other => return Err(format!("unknown argument {other:?}\n{usage}")),
        }
    }
    Ok(launch)
}

fn main() -> AppExit {
    let launch = match parse_args(std::env::args().skip(1)) {
        Ok(launch) => launch,
        Err(message) => {
            eprintln!("{message}");
            return AppExit::error();
        }
    };
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "TTUDX".into(),
                        resolution: (1600, 900).into(),
                        ..default()
                    }),
                    ..default()
                })
                .set(ttudx_assets::asset_plugin()),
        )
        .insert_resource(launch)
        .add_plugins((
            ttudx_assets::ModelsPlugin::default(),
            sim::SimPlugin,
            camera::CameraPlugin,
            terrain_view::TerrainViewPlugin,
            track_view::TrackViewPlugin,
            tool::ToolPlugin,
            hud::HudPlugin,
            scenery::SceneryPlugin,
            trains::TrainsPlugin,
            shot::ShotPlugin,
        ))
        .run()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Result<Launch, String> {
        parse_args(list.iter().map(|s| s.to_string()))
    }

    #[test]
    fn arguments_are_read() {
        let launch = args(&["--seed", "42", "--demo", "--view", "900,30,40"]).unwrap();
        assert_eq!(launch.seed, 42);
        assert!(launch.demo);
        assert_eq!(launch.view, Some((900.0, 30.0, 40.0)));
        assert!(args(&["--seed"]).is_err());
        assert!(args(&["--view", "1,2"]).is_err());
        assert!(args(&["--frobnicate"]).is_err());
    }
}
