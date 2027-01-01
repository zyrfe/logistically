//! Logistically: the game. Draws the simulation in `logistically_land` and takes the player's orders.
//!
//! With nothing asked for on the command line the game opens at its title screen; asking
//! for a world, a script or a picture goes straight into a game.
//!
//! Command line:
//!   --seed N          the world to generate (default 1870)
//!   --country GRAIN   play in a country, at the game's own grain (full) or a coarse one that
//!                     is founded sooner (preview), and is another country. A game with
//!                     somebody at it always has one; a scripted run or a demo is played on
//!                     bare land unless this is given, and then waits for it
//!   --menu            begin at the title screen whatever else is asked for, with this
//!                     seed behind it and first on offer for a new game
//!   --saves DIR       keep saved games in this folder and not the player's own. A
//!                     scripted run without it saves to a folder of its own that nobody
//!                     looks in, and does not save by itself
//!   --size W,H        the size of the window, or of the picture (default 1600,900); keeps
//!                     the game in a window
//!   --windowed        stay in a window. Without this the game fills the screen it was last
//!                     played on, unless a script plays it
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
mod chart;
mod country;
mod cover_view;
mod diagram;
mod format;
mod founding;
mod ground;
mod ground_cover;
mod hud;
mod icon;
mod inspect;
mod launcher;
mod lineside;
mod map;
mod palette;
mod places;
mod notices;
mod origin;
mod pace;
mod planting;
mod projects;
mod reports;
mod saves;
mod screen;
mod scenery;
mod script;
mod sheet;
mod served;
mod shell;
mod shot;
mod signals;
mod sim;
mod steady;
mod structures;
mod table;
mod theme;
mod terrain_view;
mod timetable;
mod tool;
mod track_view;
mod trains;
mod ui;
mod water;
mod ways;

use bevy::prelude::*;

/// The size the game's window opens at if none is asked for, in points.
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
    /// Whether to begin at the title screen.
    pub menu: bool,
    /// The grain of the country a new game is played in; none for one on bare land.
    pub country: Option<logistically_sim::Grain>,
    /// Where saved games are kept, if not in the player's own folder.
    pub saves: Option<std::path::PathBuf>,
    /// The size of the window, in points.
    pub size: (u32, u32),
    /// Whether to stay in a window and not fill the screen.
    pub windowed: bool,
}

impl Launch {
    pub fn has(&self, part: &str) -> bool {
        !self.without.iter().any(|name| name == part)
    }

    /// Whether the run is played, or watched, by a script.
    pub fn scripted(&self) -> bool {
        self.shot.is_some() || !self.acts.is_empty()
    }

    /// Whether the game fills the screen: not when a script plays it.
    pub fn full_screen(&self) -> bool {
        !self.windowed && !self.scripted()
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
    let usage = "usage: logistically [--seed N] [--country full|preview] [--menu] [--saves DIR] [--size W,H] [--windowed] [--demo] [--days N] [--shot PATH] [--view DIST,YAW,PITCH] [--at X,Z|railhead|end|train|line:A:S] [--preview AHEAD,ASIDE] [--speed paused|real|watch|minute|ten-minutes|hour|slow|normal|fast] [--do ACT,ACT...] [--play FILE] [--fps] [--without woods|groundcover|places|shadows|lineside,...] [--show]";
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
        menu: false,
        country: None,
        saves: None,
        size: WINDOW,
        windowed: false,
    };
    // Whether anything was asked for that only means something in a game.
    let mut straight_in = false;
    while let Some(arg) = args.next() {
        let mut value = |name: &str| {
            args.next()
                .ok_or_else(|| format!("{name} needs a value\n{usage}"))
        };
        straight_in |= !["--menu", "--saves", "--size", "--windowed", "--fps", "--without", "--speed", "--show"].contains(&arg.as_str());
        match arg.as_str() {
            "--menu" => launch.menu = true,
            "--windowed" => launch.windowed = true,
            "--saves" => launch.saves = Some(value("--saves")?.into()),
            "--size" => {
                let text = value("--size")?;
                let parts: Vec<u32> = text.split(',').filter_map(|p| p.parse().ok()).collect();
                let &[width @ 640..=8192, height @ 480..=8192] = &parts[..] else {
                    return Err(format!("--size takes W,H, from 640,480 to 8192,8192\n{usage}"));
                };
                launch.size = (width, height);
                launch.windowed = true;
            }
            "--seed" => {
                launch.seed = value("--seed")?
                    .parse()
                    .map_err(|_| format!("--seed takes a whole number\n{usage}"))?;
            }
            "--country" => {
                launch.country = Some(match value("--country")?.as_str() {
                    "full" => logistically_sim::Grain::Full,
                    "preview" => logistically_sim::Grain::Preview,
                    _ => return Err(format!("--country takes full or preview\n{usage}")),
                });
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
    launch.menu |= !straight_in;
    if launch.demo && launch.country.is_some() {
        return Err(format!("--demo lays its track on bare land, not in a --country\n{usage}"));
    }
    if !launch.menu && !launch.demo && !launch.scripted() {
        launch.country.get_or_insert(logistically_sim::Grain::Full);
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
    let size = launch.size;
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
                        resolution: size.into(),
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
            (sim::SimPlugin, launcher::LauncherPlugin, founding::FoundingPlugin),
            (script::ScriptPlugin, origin::OriginPlugin),
            camera::CameraPlugin,
            (ground::GroundPlugin, terrain_view::TerrainViewPlugin),
            track_view::TrackViewPlugin,
            tool::ToolPlugin,
            hud::HudPlugin,
            scenery::SceneryPlugin,
            structures::StructuresPlugin,
            trains::TrainsPlugin,
            inspect::InspectPlugin,
            (shell::ShellPlugin, reports::ReportsPlugin, chart::ChartPlugin, map::MapPlugin, notices::NoticesPlugin),
            shot::ShotPlugin,
        ))
        .add_plugins((signals::SignalsPlugin, steady::SteadyPlugin, pace::PacePlugin))
        .add_plugins((screen::ScreenPlugin, icon::IconPlugin))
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
    fn only_a_bare_run_opens_at_the_title_screen() {
        assert!(args(&[]).unwrap().menu);
        assert!(args(&["--fps", "--size", "1280,720"]).unwrap().menu);
        for straight in [&["--seed", "4"][..], &["--demo"], &["--shot", "a.png"], &["--do", "key:c"], &["--at", "0,0"]] {
            assert!(!args(straight).unwrap().menu, "{straight:?}");
        }
        let launch = args(&["--shot", "a.png", "--menu", "--saves", "there"]).unwrap();
        assert!(launch.menu && launch.scripted());
        assert_eq!(launch.saves.as_deref(), Some(std::path::Path::new("there")));
        assert!(args(&["--size", "12"]).is_err());
    }

    #[test]
    fn the_game_fills_the_screen_unless_a_script_plays_it() {
        for full in [&[][..], &["--seed", "4"], &["--demo"], &["--menu", "--saves", "there"]] {
            assert!(args(full).unwrap().full_screen(), "{full:?}");
        }
        for not in [&["--windowed"][..], &["--size", "1280,720"], &["--shot", "a.png", "--show"], &["--do", "key:c"]] {
            assert!(!args(not).unwrap().full_screen(), "{not:?}");
        }
        assert!(args(&["--windowed"]).unwrap().menu);
    }

    #[test]
    fn a_game_with_somebody_at_it_is_played_in_a_country() {
        use logistically_sim::Grain;
        let country = |list: &[&str]| args(list).unwrap().country;
        assert_eq!(country(&["--seed", "4"]), Some(Grain::Full));
        for bare in [&["--demo"][..], &["--shot", "a.png"], &["--do", "key:c"]] {
            assert_eq!(country(bare), None, "{bare:?}");
        }
        assert_eq!(country(&["--shot", "a.png", "--country", "preview"]), Some(Grain::Preview));
        assert!(args(&["--country", "large"]).is_err() && args(&["--demo", "--country", "full"]).is_err());
    }

    #[test]
    fn a_script_in_a_file_reads_as_one_on_the_command_line() {
        let text = "# Open the company panel.\nkey:c, wait:10\n\n  # And borrow.\npress:Borrowing,\npress:Borrow all\n";
        assert_eq!(steps_of(text), ["key:c", "wait:10", "press:Borrowing", "press:Borrow all"]);
        assert_eq!(steps_of("key:c,wait:10"), ["key:c", "wait:10"]);
        assert!(args(&["--play", "no/such/file"]).is_err());
    }
}
