//! The simulation, held as a resource, and the clock that drives it.
use crate::Launch;
use bevy::prelude::*;
use bevy::math::DVec2;
use logistically_core::{GameTime, Span};
use logistically_land::{World, alignment::direction};
use logistically_sim::Simulation;
use std::time::{Duration, Instant};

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

/// The simulation and the speed it is run at. Reads as the [`Simulation`] it holds.
#[derive(Resource)]
pub struct Sim {
    game: Simulation,
    pub speed: Speed,
    resume: Speed,
    /// Game seconds a real second the clock has lately kept up, smoothed.
    kept: f64,
}

impl Sim {
    /// The pace the clock is really keeping, when the machine cannot run the simulation
    /// as fast as the speed asks; nothing when it is keeping up.
    pub fn falling_behind(&self) -> Option<f64> {
        let asked = self.speed.rate();
        (asked > 0.0 && self.kept > 0.0 && self.kept < 0.85 * asked).then_some(self.kept)
    }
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
        // The land as the simulation opens it: its calendar begins in spring, not at New Year.
        let mut world = Simulation::opening_land(launch.seed, 1870);
        if launch.demo {
            demo(&mut world, launch.days);
        }
        let speed = launch.speed.unwrap_or(Speed::Slow);
        app.insert_resource(Sim {
            game: Simulation::on(world, launch.seed),
            speed,
            resume: if speed == Speed::Paused { Speed::Slow } else { speed },
            kept: 0.0,
        })
        .add_systems(Update, ((speed_keys, tick).chain(), snow_line.after(tick)));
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
    let real = f64::from(time.delta_secs());
    let asked = (sim.speed.rate() * real).min(MOST_HOURS_PER_FRAME * 3600.0);
    if asked <= 0.0 || real <= 0.0 {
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

/// Tells the ground the height above which snow lies where the camera is looking, from
/// the simulation's climate.
fn snow_line(
    time: Res<Time>,
    sim: Res<Sim>,
    rig: Res<crate::camera::Rig>,
    mut line: ResMut<crate::ground::SnowLine>,
    mut since: Local<f32>,
    mut told: Local<bool>,
) {
    *since += time.delta_secs();
    if *told && *since < SNOW_EVERY {
        return;
    }
    *since = 0.0;
    *told = true;
    let lies = sim
        .climate()
        .snow_line(sim.now(), f64::from(rig.focus.x), f64::from(rig.focus.z))
        .map(|height| height as f32);
    if line.0 != lies {
        line.0 = lies;
    }
}

/// Orders a winding few kilometres from one end of the starting track, then runs the
/// clock, so there is something to look at without touching the mouse.
fn demo(world: &mut World, days: i64) {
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
