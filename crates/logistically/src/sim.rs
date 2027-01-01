//! The simulation, held as a resource, and the clock that drives it.
//!
//! A new game or a loaded one replaces the simulation while the program runs, by
//! [`replace`]. Whatever is kept from the old world (entities drawn for it, ids, caches,
//! the time of the next look at it) must be let go of then. The one signal for that is the
//! schedule [`Replaced`]: `app.add_systems(sim::Replaced, forget)`. It runs once, between
//! frames, with the new world already in place, so no system of a frame ever sees the new
//! world with something left of the old one. What cannot be reached from a system of its
//! own (a `Local`) can compare [`Sim::generation`] instead.
use crate::{
    Launch,
    ground::SnowAfar,
    launcher::{BACKDROP_DAYS, START_YEAR},
};
use bevy::ecs::schedule::ScheduleLabel;
use bevy::prelude::*;
use bevy::math::DVec2;
use logistically_core::{GameTime, Span};
use logistically_land::{World as Land, alignment::direction};
use logistically_sim::Simulation;
use std::{
    sync::Arc,
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// The most game hours simulated in one frame, so a slow frame cannot snowball.
const MOST_HOURS_PER_FRAME: f64 = 12.0;
/// The clock is run forward in slices of this many game seconds, and the time spent is
/// looked at after each.
const SLICE: f64 = 600.0;
/// The most real time one frame may spend running the simulation. When the speed asked
/// for needs more, the clock runs as fast as this allows and the HUD says how fast.
const BUDGET: Duration = Duration::from_millis(24);

/// How fast the one clock runs. A game second is a real second at [`Speed::Real`]; the
/// rest are the same clock run faster, and nothing else about the game changes with it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Speed {
    Paused,
    /// A second a second.
    Real,
    /// Ten times real time: a train is easy to follow from the trackside.
    Watch,
    /// A minute a second: a run between two stations takes a few seconds.
    Minute,
    /// Ten minutes a second: a working day in about a minute.
    TenMinutes,
    /// An hour a second.
    Hour,
    /// Four hours a second.
    Slow,
    /// A day a second.
    Normal,
    /// Five days a second.
    Fast,
}

impl Speed {
    /// Every running speed, slowest first: the keys 1 to 8.
    pub const LADDER: [Speed; 8] = [
        Speed::Real,
        Speed::Watch,
        Speed::Minute,
        Speed::TenMinutes,
        Speed::Hour,
        Speed::Slow,
        Speed::Normal,
        Speed::Fast,
    ];

    /// Game seconds per real second.
    pub fn rate(self) -> f64 {
        match self {
            Speed::Paused => 0.0,
            Speed::Real => 1.0,
            Speed::Watch => 10.0,
            Speed::Minute => 60.0,
            Speed::TenMinutes => 600.0,
            Speed::Hour => 3600.0,
            Speed::Slow => 4.0 * 3600.0,
            Speed::Normal => 86_400.0,
            Speed::Fast => 5.0 * 86_400.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Speed::Paused => "paused",
            Speed::Real => "real time",
            Speed::Watch => "10 seconds/s",
            Speed::Minute => "1 minute/s",
            Speed::TenMinutes => "10 minutes/s",
            Speed::Hour => "1 hour/s",
            Speed::Slow => "4 hours/s",
            Speed::Normal => "1 day/s",
            Speed::Fast => "5 days/s",
        }
    }

    /// The name `--speed` takes.
    pub fn named(name: &str) -> Option<Speed> {
        Some(match name {
            "paused" => Speed::Paused,
            "real" => Speed::Real,
            "watch" => Speed::Watch,
            "minute" => Speed::Minute,
            "ten-minutes" => Speed::TenMinutes,
            "hour" => Speed::Hour,
            "slow" => Speed::Slow,
            "normal" => Speed::Normal,
            "fast" => Speed::Fast,
            _ => return None,
        })
    }

    /// Whether the clock runs slowly enough for the minutes to be worth showing.
    pub fn shows_minutes(self) -> bool {
        self.rate() <= Speed::Hour.rate()
    }

    /// The next speed up or down the ladder; a paused clock starts from real time.
    fn stepped(self, faster: bool) -> Speed {
        let Some(at) = Speed::LADDER.iter().position(|s| *s == self) else {
            return Speed::Real;
        };
        let to = if faster { (at + 1).min(Speed::LADDER.len() - 1) } else { at.saturating_sub(1) };
        Speed::LADDER[to]
    }
}

/// A length of game time a second, in the largest unit that reads well.
pub fn pace(rate: f64) -> String {
    if rate >= 86_400.0 {
        format!("{:.1} days/s", rate / 86_400.0)
    } else if rate >= 3600.0 {
        format!("{:.1} hours/s", rate / 3600.0)
    } else if rate >= 60.0 {
        format!("{:.0} minutes/s", rate / 60.0)
    } else {
        format!("{rate:.0} seconds/s")
    }
}

/// Runs once each time the world is replaced by another: see the top of this file.
#[derive(ScheduleLabel, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Replaced;

/// The simulation and the speed it is run at. Reads as the [`Simulation`] it holds.
#[derive(Resource)]
pub struct Sim {
    game: Simulation,
    generation: u32,
    /// The clock stands still while this is set, whatever its speed: a menu is open.
    pub held: bool,
    pub speed: Speed,
    resume: Speed,
    /// Game seconds a real second the clock has lately kept up, smoothed.
    kept: f64,
    /// Carried out on the game when the program lets go of it. Quitting from the menu
    /// bar on macOS ends the program with no word to any system, and this is the only
    /// thing that still happens.
    pub last_wish: Option<LastWish>,
}

pub type LastWish = Box<dyn FnOnce(&Simulation) + Send + Sync>;

impl Drop for Sim {
    fn drop(&mut self) {
        if let Some(wish) = self.last_wish.take()
            && !std::thread::panicking()
        {
            wish(&self.game);
        }
    }
}

impl Sim {
    pub fn new(game: Simulation, speed: Speed) -> Sim {
        Sim { game, generation: 0, held: false, speed, resume: resuming(speed), kept: 0.0, last_wish: None }
    }

    /// The pace the clock is really keeping, when the machine cannot run the simulation
    /// as fast as the speed asks; nothing when it is keeping up.
    pub fn falling_behind(&self) -> Option<f64> {
        let asked = self.speed.rate();
        (asked > 0.0 && self.kept > 0.0 && self.kept < 0.85 * asked).then_some(self.kept)
    }

    /// Runs the clock at a speed. Pausing keeps the speed to go back to, and pausing a
    /// paused clock goes back to it.
    pub fn run_at(&mut self, speed: Speed) {
        if speed != Speed::Paused {
            self.speed = speed;
        } else if self.speed == Speed::Paused {
            self.speed = self.resume;
        } else {
            self.resume = self.speed;
            self.speed = Speed::Paused;
        }
    }

    /// Goes up by one each time the world is replaced.
    pub fn generation(&self) -> u32 {
        self.generation
    }
}

/// The speed Space goes back to from a clock that began at `speed`.
fn resuming(speed: Speed) -> Speed {
    if speed == Speed::Paused { Speed::Slow } else { speed }
}

/// Puts another world in place of the one there is, and has every view and panel let go
/// of what it held of the old one.
pub fn replace(world: &mut World, game: Simulation, speed: Speed) {
    let mut sim = world.resource_mut::<Sim>();
    sim.game = game;
    sim.speed = speed;
    sim.resume = resuming(speed);
    sim.kept = 0.0;
    sim.held = false;
    sim.last_wish = None;
    sim.generation += 1;
    // What was asked of the old world, by its ids, means nothing in the new one.
    world.resource_mut::<Messages<crate::ui::Act>>().clear();
    let old = drawn(world);
    world.run_schedule(Replaced);
    left_over(world, old);
}

/// Everything drawn in the world, with what it is called.
fn drawn(world: &mut World) -> Vec<(Entity, String)> {
    use logistically_assets::Model;
    type Drawn = (Without<ChildOf>, Or<(With<Model>, With<Mesh3d>)>);
    let mut drawn = world.query_filtered::<(Entity, Option<&Name>), Drawn>();
    // The sea is every world's, and these patterns are only for reading models from.
    let fixture = |name: &str| name == "Sea" || name.starts_with("parts of ") || name.starts_with("pattern ");
    drawn
        .iter(world)
        .map(|(entity, name)| (entity, name.map_or("something with no name", |name| name.as_str()).to_owned()))
        .filter(|(_, name)| !fixture(name))
        .collect()
}

/// Complains of anything still drawn that was drawn for the old world, so that a view
/// that keeps things and does not listen for [`Replaced`] is found out the first time.
fn left_over(world: &mut World, old: Vec<(Entity, String)>) {
    let all = old.len();
    let mut left: Vec<String> =
        old.into_iter().filter(|(entity, _)| world.get_entity(*entity).is_ok()).map(|(_, name)| name).collect();
    if left.is_empty() {
        info!("World {}: all {all} things drawn for the last one are gone", world.resource::<Sim>().generation);
        return;
    }
    let count = left.len();
    left.sort();
    left.dedup();
    left.truncate(8);
    warn!("{count} things drawn for the last world are still there: {}", left.join(", "));
}

impl std::ops::Deref for Sim {
    type Target = Simulation;

    fn deref(&self) -> &Simulation {
        &self.game
    }
}

impl std::ops::DerefMut for Sim {
    fn deref_mut(&mut self) -> &mut Simulation {
        &mut self.game
    }
}

pub struct SimPlugin;

impl Plugin for SimPlugin {
    fn build(&self, app: &mut App) {
        let launch = app.world().resource::<Launch>().clone();
        let game = if launch.menu || launch.country.is_some() {
            backdrop(launch.seed)
        } else {
            let mut land = Simulation::opening_land(launch.seed, START_YEAR);
            if launch.demo {
                demo(&mut land, launch.days);
            }
            Simulation::on(land, launch.seed)
        };
        let speed = launch.speed.unwrap_or(Speed::Slow);
        app.insert_resource(Sim::new(game, speed))
        .init_schedule(Replaced)
        .add_systems(Replaced, |mut line: ResMut<crate::ground::SnowLine>| line.0 = None)
        .add_systems(Update, ((speed_keys, tick).chain(), (snow_line, snow_afar).chain().after(tick)));
    }
}

fn speed_keys(keys: Res<ButtonInput<KeyCode>>, mut sim: ResMut<Sim>) {
    if keys.just_pressed(KeyCode::Space) {
        if sim.speed == Speed::Paused {
            sim.speed = sim.resume;
        } else {
            sim.resume = sim.speed;
            sim.speed = Speed::Paused;
        }
    }
    let digits = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
    ];
    for (key, speed) in digits.into_iter().zip(Speed::LADDER) {
        if keys.just_pressed(key) {
            sim.speed = speed;
        }
    }
    for (key, faster) in [(KeyCode::Minus, false), (KeyCode::Equal, true)] {
        if keys.just_pressed(key) {
            sim.speed = sim.speed.stepped(faster);
        }
    }
}

pub fn tick(time: Res<Time>, mut sim: ResMut<Sim>) {
    let _timed = crate::pace::Timed::new("simulation");
    let real = f64::from(time.delta_secs());
    let asked = (sim.speed.rate() * real).min(MOST_HOURS_PER_FRAME * 3600.0);
    if asked <= 0.0 || real <= 0.0 || sim.held {
        sim.kept = 0.0;
        return;
    }
    // Slices, so that a speed the machine cannot keep slows the clock and not the frames.
    let began = Instant::now();
    let mut run = 0.0;
    while run < asked {
        let slice = (asked - run).min(SLICE);
        let until = sim.seconds() + slice;
        sim.advance(until);
        run += slice;
        if began.elapsed() > BUDGET {
            break;
        }
    }
    let kept = run / real;
    sim.kept = if sim.kept > 0.0 { sim.kept + (kept - sim.kept) * 0.1 } else { kept };
}

/// How often the ground is told where the snow lies, in real seconds. The line moves
/// with the weather, which is slow beside a frame.
const SNOW_EVERY: f32 = 0.5;
/// From this far off, in metres, a view takes in country with a snow line of its own.
const SNOW_AFAR_FROM: f32 = 8_000.0;
/// How far the game's clock goes before the snow lines of the whole map are worked out again.
const SNOW_AFAR_EVERY: Span = Span::hours(6);

type SnowTold = dyn Fn(GameTime, DVec2) -> Option<f64> + Send + Sync;

/// The working out of the snow lines for the whole map, which takes some seconds the first
/// time in a year and is done on threads of its own with a copy of the climate.
#[derive(Default)]
struct SnowSurvey {
    /// What tells the snow line at a time and place, by the number of the world.
    climate: Option<(u32, Arc<SnowTold>)>,
    /// When the lines there are were true.
    known: Option<GameTime>,
    work: Option<(GameTime, JoinHandle<Vec<Option<f32>>>)>,
}

fn snow_lines(climate: &SnowTold, at: GameTime) -> Vec<Option<f32>> {
    // Half the machine: the game is being played meanwhile, and with every thread taken
    // its frames came late for as long as this went on.
    let threads = (std::thread::available_parallelism().map_or(4, |n| n.get()) / 2).max(1);
    let mut lines = vec![None; SnowAfar::COUNT];
    let share = SnowAfar::COUNT.div_ceil(threads);
    std::thread::scope(|scope| {
        for (n, lines) in lines.chunks_mut(share).enumerate() {
            scope.spawn(move || {
                for (i, line) in lines.iter_mut().enumerate() {
                    *line = climate(at, SnowAfar::place(n * share + i)).map(|height| height as f32);
                }
            });
        }
    });
    lines
}

/// Keeps the snow lines for country far off, while the view is one that shows it. Until
/// they are known for a world the whole of it has the one where the camera looks. A run
/// that plays a script waits for them, so that its pictures are always the same.
fn snow_afar(
    sim: Res<Sim>,
    launch: Res<Launch>,
    rig: Res<crate::camera::Rig>,
    line: Res<crate::ground::SnowLine>,
    open: Res<crate::shell::Open>,
    pace: Res<crate::pace::Pace>,
    mut afar: ResMut<SnowAfar>,
    mut survey: Local<SnowSurvey>,
) {
    let survey = &mut *survey;
    if survey.climate.as_ref().is_none_or(|(world, _)| *world != sim.generation) {
        let sky = sim.climate().clone();
        let told: Arc<SnowTold> = Arc::new(move |at, place| sky.snow_line(at, place.x, place.y));
        *survey = SnowSurvey { climate: Some((sim.generation, told)), ..default() };
    }
    if survey.known.is_none() {
        (0..SnowAfar::COUNT).for_each(|i| SnowAfar::note(afar.reborrow(), i, line.0));
    }
    let now = sim.now();
    if survey.work.is_none()
        && (rig.distance > SNOW_AFAR_FROM || open.0 == Some(crate::shell::Filling::Map))
        && survey.known.is_none_or(|known| now - known >= SNOW_AFAR_EVERY)
        && let Some((_, climate)) = &survey.climate
    {
        let climate = climate.clone();
        survey.work = Some((now, std::thread::spawn(move || snow_lines(&*climate, now))));
    }
    let waits = launch.scripted() && !pace.is_timing();
    if let Some((at, work)) = survey.work.take_if(|(_, work)| waits || work.is_finished()) {
        survey.known = Some(at);
        for (i, line) in work.join().unwrap_or_default().into_iter().enumerate() {
            SnowAfar::note(afar.reborrow(), i, line);
        }
    }
}

/// The working out of the snow line where the camera looks. In country the climate has not
/// been asked about this winter it reckons the winter through first, which can take a
/// good part of a second: it is done on a thread of its own, with a copy of the climate,
/// and the ground keeps the line it had until the answer comes.
#[derive(Default)]
struct SnowNear {
    since: f32,
    climate: Option<(u32, Arc<SnowTold>)>,
    work: Option<JoinHandle<Option<f64>>>,
}

/// Tells the ground the height above which snow lies where the camera is looking, from
/// the simulation's climate. A run that plays a script waits for it, so that its pictures
/// are always the same.
fn snow_line(
    time: Res<Time>,
    sim: Res<Sim>,
    launch: Res<Launch>,
    pace: Res<crate::pace::Pace>,
    rig: Res<crate::camera::Rig>,
    mut line: ResMut<crate::ground::SnowLine>,
    mut near: Local<SnowNear>,
) {
    let near = &mut *near;
    let mut tell = |lies: Option<f64>| {
        let lies = lies.map(|height| height as f32);
        if line.0 != lies {
            line.0 = lies;
        }
    };
    let fresh = near.climate.as_ref().is_none_or(|(world, _)| *world != sim.generation);
    if fresh {
        // An answer on its way is about the world before this one.
        near.work = None;
        let sky = sim.climate().clone();
        near.climate = Some((sim.generation, Arc::new(move |at, place: DVec2| sky.snow_line(at, place.x, place.y))));
    }
    if let Some(work) = near.work.take_if(|work| work.is_finished()) {
        tell(work.join().ok().flatten());
    }
    near.since += time.delta_secs();
    if (!fresh && near.since < SNOW_EVERY) || near.work.is_some() {
        return;
    }
    near.since = 0.0;
    let (now, at) = (sim.now(), rig.plan());
    if launch.scripted() && !pace.is_timing() {
        tell(sim.climate().snow_line(now, at.x, at.y));
    } else if let Some((_, climate)) = &near.climate {
        let climate = climate.clone();
        near.work = Some(std::thread::spawn(move || climate(now, at)));
    }
}

/// The world behind the title screen: a company that has made a start.
pub fn backdrop(seed: u32) -> Simulation {
    let mut land = Simulation::opening_land(seed, START_YEAR);
    demo(&mut land, BACKDROP_DAYS);
    Simulation::on(land, seed)
}

/// Orders a winding few kilometres from one end of the starting track, then runs the
/// clock, so there is something to look at without touching the mouse.
fn demo(world: &mut Land, days: i64) {
    let Some(start) = world.anchors().first().copied() else {
        return;
    };
    let mut anchor = start.anchor;
    for (ahead, aside) in [(700.0, 0.0), (650.0, 220.0), (800.0, -150.0), (700.0, -320.0), (900.0, 100.0)] {
        let Some(point) = world.anchors().into_iter().find(|a| a.anchor == anchor) else {
            break;
        };
        let forward = direction(point.heading);
        let left = DVec2::new(-forward.y, forward.x);
        let target = point.position + forward * ahead + left * aside;
        let Some(proposal) = world.propose(anchor, target, 0.0) else {
            break;
        };
        match world.commit(anchor, &proposal) {
            Some((_, next)) => anchor = next,
            None => {
                eprintln!("demo: segment refused: {:?}", proposal.problems);
                break;
            }
        }
    }
    world.advance(GameTime(0) + Span::days(days));
}
