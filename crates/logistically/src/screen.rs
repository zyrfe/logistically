//! The game fills the screen, and opens on the screen it was last played on.
//!
//! The window is made first and fills a screen a moment later, because the engine does not
//! know what screens there are until its window exists. The screen is remembered in a
//! small file beside the saved games. A scripted run, or one with a size of its own
//! (`--windowed`, `--size`), stays in a window and remembers nothing.
use crate::{Launch, saves};
use bevy::{
    prelude::*,
    window::{Monitor, MonitorSelection, OnMonitor, PrimaryMonitor, PrimaryWindow, WindowMode},
};
use std::{path::PathBuf, time::Duration};

const FILE: &str = "screen.txt";
/// How long filling the screen may take before it is asked for again. macOS refuses while
/// it is busy with another window's full screen, as when the game is started from one.
const PATIENCE: Duration = Duration::from_millis(2500);
/// How many times it is asked for before the game settles for a window.
const TRIES: u32 = 4;

pub struct ScreenPlugin;

impl Plugin for ScreenPlugin {
    fn build(&self, app: &mut App) {
        let launch = app.world().resource::<Launch>();
        if !launch.full_screen() {
            return;
        }
        let file = match &launch.saves {
            Some(folder) => folder.join(FILE),
            None => {
                let saves = saves::usual_folder();
                saves.parent().unwrap_or(&saves).join(FILE)
            }
        };
        app.insert_resource(Screen { file, on: None, stage: Stage::Choose })
            .add_systems(Update, (fill, remember).chain());
    }
}

#[derive(Resource)]
struct Screen {
    file: PathBuf,
    /// The screen the game is on, as far as has been seen.
    on: Option<Entity>,
    stage: Stage,
}

enum Stage {
    Choose,
    /// Filling a screen was asked for at this time, and how often so far.
    Asked { at: Duration, tries: u32 },
    /// Put back to a window for a frame, so that asking again is a change.
    Again { tries: u32 },
    Settled,
}

/// What is remembered of a screen. Two of the same make have the same name, so where it
/// stands among the others counts too.
#[derive(Clone, PartialEq, Debug)]
struct Known {
    name: String,
    at: IVec2,
    size: UVec2,
}

impl Known {
    fn of(monitor: &Monitor) -> Known {
        // The file holds a line, so the name must.
        let name = monitor.name.as_deref().unwrap_or("").replace(['\n', '\r'], " ");
        Known { name: name.trim().to_owned(), at: monitor.physical_position, size: monitor.physical_size() }
    }

    fn written(&self) -> String {
        format!("{} {} {} {} {}\n", self.at.x, self.at.y, self.size.x, self.size.y, self.name)
    }

    fn read(text: &str) -> Option<Known> {
        let mut parts = text.trim_end().splitn(5, ' ');
        let at = IVec2::new(parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
        let size = UVec2::new(parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
        Some(Known { name: parts.next().unwrap_or("").to_owned(), at, size })
    }

    /// How like another screen this is; nothing if it is not the same one. The name says
    /// most, then the place; without a name, both the place and the size must agree.
    fn likeness(&self, other: &Known) -> Option<u32> {
        let named = !self.name.is_empty() && self.name == other.name;
        let (placed, sized) = (self.at == other.at, self.size == other.size);
        (named || (placed && sized)).then_some(u32::from(named) * 4 + u32::from(placed) * 2 + u32::from(sized))
    }
}

/// The screen remembered, if it is here.
fn find<T>(wanted: &Known, screens: impl Iterator<Item = (T, Known)>) -> Option<T> {
    screens
        .filter_map(|(screen, known)| Some((wanted.likeness(&known)?, screen)))
        .max_by_key(|(likeness, _)| *likeness)
        .map(|(_, screen)| screen)
}

/// Fills the remembered screen, or the main one, and sees that it came to pass.
fn fill(
    time: Res<Time<Real>>,
    mut screen: ResMut<Screen>,
    mut window: Single<&mut Window, With<PrimaryWindow>>,
    monitors: Query<(Entity, &Monitor, Has<PrimaryMonitor>)>,
) {
    let whole = |on: Option<Entity>| {
        on.and_then(|on| monitors.get(on).ok())
            // A screen with a notch leaves a strip above the window, so only the width tells.
            .is_some_and(|(_, monitor, _)| monitor.physical_width == window.physical_width())
    };
    let tries = match screen.stage {
        Stage::Settled => return,
        Stage::Choose => {
            if monitors.is_empty() {
                return;
            }
            let wanted = std::fs::read_to_string(&screen.file).ok().and_then(|text| Known::read(&text));
            screen.on = wanted
                .and_then(|wanted| find(&wanted, monitors.iter().map(|(entity, monitor, _)| (entity, Known::of(monitor)))))
                .or_else(|| monitors.iter().max_by_key(|(.., main)| *main).map(|(entity, ..)| entity));
            1
        }
        Stage::Asked { .. } if whole(screen.on) => {
            screen.stage = Stage::Settled;
            return;
        }
        Stage::Asked { at, .. } if time.elapsed() < at + PATIENCE => return,
        Stage::Asked { tries, .. } => {
            window.mode = WindowMode::Windowed;
            screen.stage = if tries < TRIES {
                Stage::Again { tries }
            } else {
                warn!("The game could not fill the screen, and stays in a window");
                Stage::Settled
            };
            return;
        }
        Stage::Again { tries } => tries + 1,
    };
    window.mode = WindowMode::BorderlessFullscreen(screen.on.map_or(MonitorSelection::Primary, MonitorSelection::Entity));
    screen.stage = Stage::Asked { at: time.elapsed(), tries };
}

/// Writes down the screen the game is on whenever the player takes it to another. A game
/// put on another screen because its own is gone goes back when that returns.
fn remember(
    mut screen: ResMut<Screen>,
    window: Single<&OnMonitor, (With<PrimaryWindow>, Changed<OnMonitor>)>,
    monitors: Query<&Monitor>,
) {
    // Until the screen is filled the window is wherever the system first put it.
    if !matches!(screen.stage, Stage::Settled) {
        return;
    }
    let now = window.0;
    let gone = screen.on.is_some_and(|before| !monitors.contains(before));
    if screen.on.replace(now) == Some(now) || gone {
        return;
    }
    if let Ok(monitor) = monitors.get(now)
        && let Err(why) = saves::put(&screen.file, Known::of(monitor).written().as_bytes())
    {
        warn!("The screen the game is on was not remembered: {why}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(name: &str, x: i32, width: u32) -> Known {
        Known { name: name.into(), at: IVec2::new(x, 0), size: UVec2::new(width, 2160) }
    }

    fn found(wanted: &Known, screens: &[Known]) -> Option<usize> {
        find(wanted, screens.iter().cloned().enumerate())
    }

    #[test]
    fn a_screen_is_read_as_it_was_written() {
        for screen in [known("Monitor #3024", -3840, 3840), known("", 0, 2560)] {
            assert_eq!(Known::read(&screen.written()), Some(screen));
        }
        assert_eq!(Known::read(""), None);
        assert_eq!(Known::read("0 0 wide"), None);
    }

    #[test]
    fn twins_are_told_apart_by_where_they_stand() {
        let twins = [known("U32", 0, 3840), known("U32", 3840, 3840)];
        assert_eq!(found(&twins[0], &twins), Some(0));
        assert_eq!(found(&twins[1], &twins), Some(1));
    }

    #[test]
    fn a_screen_is_known_by_its_name_when_moved_and_by_its_place_without_one() {
        let screens = [known("Laptop", 0, 3024), known("U32", -3840, 3840)];
        assert_eq!(found(&known("U32", 3024, 3840), &screens), Some(1));
        assert_eq!(found(&known("", 0, 3024), &screens), Some(0));
        assert_eq!(found(&known("Projector", 3024, 1920), &screens), None);
    }

    /// A game with two screens like each other, the first the main one.
    fn game(file: PathBuf) -> (App, Entity, [Entity; 2]) {
        let mut app = App::new();
        app.init_resource::<Time<Real>>()
            .insert_resource(Screen { file, on: None, stage: Stage::Choose })
            .add_systems(Update, (fill, remember).chain());
        let monitor = |x| Monitor {
            name: Some("U32".into()),
            physical_height: 2160,
            physical_width: 3840,
            physical_position: IVec2::new(x, 0),
            refresh_rate_millihertz: None,
            scale_factor: 1.0,
            video_modes: Vec::new(),
        };
        let screens = [
            app.world_mut().spawn((monitor(0), PrimaryMonitor)).id(),
            app.world_mut().spawn(monitor(3840)).id(),
        ];
        let window = app.world_mut().spawn((Window::default(), PrimaryWindow, OnMonitor(screens[0]))).id();
        (app, window, screens)
    }

    fn mode(app: &App, window: Entity) -> WindowMode {
        app.world().get::<Window>(window).unwrap().mode
    }

    fn filled(app: &mut App, window: Entity) {
        app.world_mut().get_mut::<Window>(window).unwrap().resolution.set_physical_resolution(3840, 2160);
        app.update();
    }

    #[test]
    fn the_game_goes_back_to_the_screen_it_was_moved_to() {
        let folder = std::env::temp_dir().join(format!("logistically-screen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let file = folder.join(FILE);
        let (mut app, window, screens) = game(file.clone());
        app.update();
        assert_eq!(mode(&app, window), WindowMode::BorderlessFullscreen(MonitorSelection::Entity(screens[0])));
        filled(&mut app, window);
        assert!(!file.exists(), "nothing to remember until the player moves it");
        app.world_mut().entity_mut(window).insert(OnMonitor(screens[1]));
        app.update();
        assert!(file.exists());

        let (mut app, window, screens) = game(file);
        app.update();
        assert_eq!(mode(&app, window), WindowMode::BorderlessFullscreen(MonitorSelection::Entity(screens[1])));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_refusal_is_asked_again_and_at_last_accepted() {
        let (mut app, window, _) = game(PathBuf::from("nowhere-at-all"));
        app.update();
        let mut asked = 1;
        for _ in 0..20 {
            app.world_mut().resource_mut::<Time<Real>>().advance_by(PATIENCE);
            let before = mode(&app, window);
            app.update();
            asked += u32::from(before == WindowMode::Windowed && mode(&app, window) != before);
        }
        assert_eq!(asked, TRIES);
        assert_eq!(mode(&app, window), WindowMode::Windowed);
    }
}
