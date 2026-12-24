//! The simulation, held as a resource, and the clock that drives it.
use crate::Launch;
use bevy::prelude::*;
use bevy::math::DVec2;
use logistically_core::{GameTime, Span};
use logistically_land::{World, alignment::direction};
use logistically_sim::Simulation;

/// The most game hours simulated in one frame, so a slow frame cannot snowball.
const MOST_HOURS_PER_FRAME: f64 = 12.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Speed {
    Paused,
    /// Slow enough to watch a train run.
    Watch,
    Slow,
    Normal,
    Fast,
}

impl Speed {
    /// Game hours per real second.
    fn hours_per_second(self) -> f64 {
        match self {
            Speed::Paused => 0.0,
            Speed::Watch => 10.0 / 3600.0,
            Speed::Slow => 4.0,
            Speed::Normal => 24.0,
            Speed::Fast => 120.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Speed::Paused => "paused",
            Speed::Watch => "10 seconds/s",
            Speed::Slow => "4 hours/s",
            Speed::Normal => "1 day/s",
            Speed::Fast => "5 days/s",
        }
    }
}

/// The simulation and the speed it is run at. Reads as the [`Simulation`] it holds.
#[derive(Resource)]
pub struct Sim {
    game: Simulation,
    pub speed: Speed,
    resume: Speed,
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
        let mut world = World::new(launch.seed, 1870);
        if launch.demo {
            demo(&mut world, launch.days);
        }
        let speed = launch.speed.unwrap_or(Speed::Slow);
        app.insert_resource(Sim {
            game: Simulation::on(world, launch.seed),
            speed,
            resume: if speed == Speed::Paused { Speed::Slow } else { speed },
        })
        .add_systems(Update, (speed_keys, tick).chain());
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
    for (key, speed) in [
        (KeyCode::Digit1, Speed::Watch),
        (KeyCode::Digit2, Speed::Slow),
        (KeyCode::Digit3, Speed::Normal),
        (KeyCode::Digit4, Speed::Fast),
    ] {
        if keys.just_pressed(key) {
            sim.speed = speed;
        }
    }
}

pub fn tick(time: Res<Time>, mut sim: ResMut<Sim>) {
    let hours = (sim.speed.hours_per_second() * f64::from(time.delta_secs()))
        .min(MOST_HOURS_PER_FRAME);
    if hours <= 0.0 {
        return;
    }
    let until = sim.seconds() + hours * 3600.0;
    sim.advance(until);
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
