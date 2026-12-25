//! Logistically: the game. Draws the simulation in `logistically_land` and takes the player's orders.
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
//!   --at line:A:S     look A metres along the starting track from its middle, S to its left
//!   --speed NAME      start paused, or at real, watch, minute, ten-minutes, hour, slow,
//!                     normal or fast speed (a second, ten seconds, a minute, ten minutes,
//!                     an hour, four hours, a day or five days of game time a second)
//!   --do STEP,STEP    play the game from here: see `script.rs` for the steps
//!   --fps             log the frame rate every second
//!   --without A,B     leave parts of the game out, to find what is slow: woods (trees, rocks
//!                     and everything else scattered on the land), groundcover (only the
//!                     grass, bushes and other small things among them), places,
//!                     shadows, lineside (telegraph, posts, culverts, fences, stakes and
//!                     all but one tent of each construction camp)
//!   --preview A,S     hold the track tool on the last free end, aimed A metres ahead
//!                     and S metres to the side, as if the cursor were there
mod camera;
mod cover_view;
mod diagram;
mod directory;
mod ground;
mod ground_cover;
mod hud;
mod inspect;
mod lineside;
mod palette;
mod places;
mod planting;
mod projects;
mod scenery;
mod script;
mod sheet;
mod shot;
mod signals;
mod sim;
mod structures;
mod terrain_view;
mod timetable;
mod tool;
mod track_view;
mod trains;
mod ui;

use bevy::prelude::*;

/// The size the game's window opens at, in points.
pub const WINDOW: (u32, u32) = (1600, 900);

/// What the command line asked for.
#[derive(Resource, Clone, Debug)]
pub struct Launch {
    pub seed: u32,
    pub demo: bool,
    pub days: i64,
    pub shot: Option<std::path::PathBuf>,
    pub view: Option<(f32, f32, f32)>,
    pub at: Option<LookAt>,
    pub speed: Option<sim::Speed>,
    /// Acts to carry out once the game has started, as if the player had asked.
    pub acts: Vec<String>,
    /// Whether to log the frame rate.
    pub fps: bool,
    /// Parts of the game left out, by name.
    pub without: Vec<String>,
    /// Whether to open a window to watch even when only a screenshot was asked for.
    pub show: bool,
}

impl Launch {
    pub fn has(&self, part: &str) -> bool {
        !self.without.iter().any(|name| name == part)
    }

    /// A run that only takes a screenshot and quits has nobody watching it: it keeps
    /// its window off the screen and does not take the keyboard from whatever has it.
    pub fn hidden(&self) -> bool {
        self.shot.is_some() && !self.show
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LookAt {
    /// Metres east and south of where the company starts.
    Offset(f32, f32),
    Railhead,
    End,
    /// Follow the company's first train.
    Train,
    /// Metres along the starting track from its middle, and to its left.
    Line(f32, f32),
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Launch, String> {
    let usage = "usage: logistically [--seed N] [--demo] [--days N] [--shot PATH] [--view DIST,YAW,PITCH] [--at X,Z|railhead|end|train|line:A:S] [--preview AHEAD,ASIDE] [--speed paused|real|watch|minute|ten-minutes|hour|slow|normal|fast] [--do ACT,ACT...] [--play FILE] [--fps] [--without woods|groundcover|places|shadows|lineside,...] [--show]";
    let mut launch = Launch {
        seed: 1870,
        demo: false,
        days: 30,
        shot: None,
        view: None,
        at: None,
        speed: None,
        acts: Vec::new(),
        fps: false,
        without: Vec::new(),
        show: false,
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
            "--fps" => launch.fps = true,
            "--show" => launch.show = true,
            "--without" => launch.without.extend(value("--without")?.split(',').map(str::to_owned)),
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
                } else if let Some(rest) = text.strip_prefix("line:") {
                    let parts: Vec<f32> = rest.split(':').filter_map(|p| p.parse().ok()).collect();
                    let [ahead, aside] = parts[..] else {
                        return Err(format!("--at line takes line:AHEAD:ASIDE\n{usage}"));
                    };
                    LookAt::Line(ahead, aside)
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
                launch.acts.extend(["key:T".into(), "point:0:0".into(), "click".into(), format!("point:{ahead}:{aside}")]);
            }
            "--speed" => {
                let name = value("--speed")?;
                launch.speed = Some(sim::Speed::named(&name).ok_or_else(|| {
                    format!("--speed takes paused, real, watch, minute, ten-minutes, hour, slow, normal or fast\n{usage}")
                })?);
            }
            "--do" => launch.acts.extend(steps_of(&value("--do")?)),
            "--play" => {
                let path = value("--play")?;
                let text = std::fs::read_to_string(&path).map_err(|why| format!("--play {path}: {why}"))?;
                launch.acts.extend(steps_of(&text));
            }
            "-h" | "--help" => return Err(usage.to_string()),
            other => return Err(format!("unknown argument {other:?}\n{usage}")),
        }
    }
    Ok(launch)
}

/// The steps of a script: separated by commas or line ends, with lines that begin `#`
/// left out, so a long one can be kept in a file and explained there.
fn steps_of(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .flat_map(|line| line.split(','))
        .map(str::trim)
        .filter(|step| !step.is_empty())
        .map(str::to_owned)
        .collect()
}

/// macOS slows a program nobody can see to a crawl. A run whose window is hidden still
/// has work to finish, so it says so; elsewhere there is nothing to do.
#[cfg(target_os = "macos")]
fn stay_awake() {
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
    let working = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        &NSString::from_str("Playing a scripted run with its window hidden"),
    );
    // It holds for as long as this is kept, which is until the program ends.
    std::mem::forget(working);
}

#[cfg(not(target_os = "macos"))]
fn stay_awake() {}

fn main() -> AppExit {
    let launch = match parse_args(std::env::args().skip(1)) {
        Ok(launch) => launch,
        Err(message) => {
            eprintln!("{message}");
            return AppExit::error();
        }
    };
    let fps = launch.fps;
    let hidden = launch.hidden();
    if hidden {
        stay_awake();
    }
    let (woods, places) = (launch.has("woods"), launch.has("places"));
    let lineside = launch.has("lineside");
    let ground_cover = launch.has("groundcover");
    let mut app = App::new();
    app.add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Logistically".into(),
                        resolution: WINDOW.into(),
                        visible: !hidden,
                        focused: !hidden,
                        ..default()
                    }),
                    ..default()
                })
                .set(logistically_assets::asset_plugin()),
        )
        .insert_resource(launch)
        .add_plugins((
            logistically_assets::ModelsPlugin::default(),
            ui::UiPlugin,
            sim::SimPlugin,
            script::ScriptPlugin,
            camera::CameraPlugin,
            (ground::GroundPlugin, terrain_view::TerrainViewPlugin),
            track_view::TrackViewPlugin,
            tool::ToolPlugin,
            hud::HudPlugin,
            scenery::SceneryPlugin,
            structures::StructuresPlugin,
            trains::TrainsPlugin,
            inspect::InspectPlugin,
            directory::DirectoryPlugin,
            shot::ShotPlugin,
        ))
        .add_plugins(signals::SignalsPlugin)
        .add_plugins(timetable::TimetablePlugin)
        .add_plugins(diagram::DiagramPlugin)
        .add_plugins(projects::ProjectsPlugin);
    if hidden {
        // An unfocused window is otherwise updated only now and then.
        app.insert_resource(bevy::winit::WinitSettings {
            focused_mode: bevy::winit::UpdateMode::Continuous,
            unfocused_mode: bevy::winit::UpdateMode::Continuous,
        });
    }
    if places {
        app.add_plugins(places::PlacesPlugin);
    }
    if woods {
        app.add_plugins((planting::PlantingPlugin, cover_view::CoverViewPlugin));
        if ground_cover {
            app.add_plugins(ground_cover::GroundCoverPlugin);
        }
    }
    if lineside {
        app.add_plugins(lineside::LinesidePlugin);
    }
    if fps {
        app.add_plugins((
            bevy::diagnostic::FrameTimeDiagnosticsPlugin::default(),
            bevy::diagnostic::LogDiagnosticsPlugin::default(),
        ));
    }
    app.run()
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
        assert!(args(&["--shot", "a.png"]).unwrap().hidden());
        assert!(!args(&["--shot", "a.png", "--show"]).unwrap().hidden());
        assert!(!args(&["--demo"]).unwrap().hidden());
    }

    #[test]
    fn a_script_in_a_file_reads_as_one_on_the_command_line() {
        let text = "# Open the company panel.\nkey:c, wait:10\n\n  # And borrow.\npress:Borrowing,\npress:Borrow all\n";
        assert_eq!(steps_of(text), ["key:c", "wait:10", "press:Borrowing", "press:Borrow all"]);
        assert_eq!(steps_of("key:c,wait:10"), ["key:c", "wait:10"]);
        assert!(args(&["--play", "no/such/file"]).is_err());
    }
}
