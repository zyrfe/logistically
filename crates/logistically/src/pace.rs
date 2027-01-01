//! How evenly the frames come: the script's step `zoom:D:FRAMES` draws the camera in or out
//! to D metres over that many frames, as a hand on the wheel would, and logs how long the
//! frames took meanwhile and what the slowest of them were spent on.
//!
//! A system that may take long says so with [`spent`], under its own name; whatever of a
//! frame nobody owned up to is the engine's, or something nobody thought to time.
use crate::camera::Rig;
use bevy::prelude::*;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

/// Frames slower than this, in milliseconds, are told of one by one, and no more than
/// this many of them, the slowest first.
const SLOW_MS: f32 = 20.0;
const TOLD: usize = 12;
/// Frames the view is left to settle after the camera has stopped, still timed.
const AFTER: u32 = 90;

/// What this frame has been spent on so far, by whoever owned up to it.
static SPENT: Mutex<Vec<(&'static str, f32)>> = Mutex::new(Vec::new());
/// How many there are of whatever was counted, as last told.
static NOTED: Mutex<Vec<(&'static str, usize)>> = Mutex::new(Vec::new());

/// Notes that a system took this long this frame.
pub fn spent(name: &'static str, time: Duration) {
    let ms = time.as_secs_f32() * 1000.0;
    if ms < 0.05 {
        return;
    }
    let mut spent = SPENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    match spent.iter_mut().find(|(known, _)| *known == name) {
        Some((_, total)) => *total += ms,
        None => spent.push((name, ms)),
    }
}

/// Notes how many of something there are this frame: shown beside what the frame was spent on.
pub fn count(name: &'static str, many: usize) {
    let mut noted = NOTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    match noted.iter_mut().find(|(known, _)| *known == name) {
        Some((_, n)) => *n = many,
        None => noted.push((name, many)),
    }
}

/// Times whatever is done between making it and letting it go.
pub struct Timed(&'static str, Instant);

impl Timed {
    pub fn new(name: &'static str) -> Timed {
        Timed(name, Instant::now())
    }
}

impl Drop for Timed {
    fn drop(&mut self) {
        spent(self.0, self.1.elapsed());
    }
}

struct Frame {
    ms: f32,
    distance: f32,
    spent: Vec<(&'static str, f32)>,
    noted: Vec<(&'static str, usize)>,
}

/// A zoom being played and timed.
#[derive(Resource, Default)]
pub struct Pace {
    /// Where the camera's distance started and where it is going, and the frames it takes.
    from: f32,
    to: f32,
    frames: u32,
    /// Frames played so far, the settling after included.
    played: u32,
    running: bool,
    last: Option<Instant>,
    record: Vec<Frame>,
}

impl Pace {
    /// Whether frames are being timed. Whatever a scripted run would otherwise wait for, so
    /// that its pictures are always the same, it must not wait for now: the frames are to
    /// come as they would with somebody playing.
    pub fn is_timing(&self) -> bool {
        self.running
    }

    /// Begins a zoom to `to` metres over `frames` frames. Answers how many frames it will
    /// be busy for.
    pub fn begin(&mut self, from: f32, to: f32, frames: u32) -> u32 {
        *self = Pace { from, to, frames: frames.max(1), running: true, ..default() };
        self.frames + AFTER
    }
}

pub struct PacePlugin;

impl Plugin for PacePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Pace>()
            .add_systems(First, time)
            .add_systems(PreUpdate, zoom.after(crate::script::Played).before(crate::origin::Followed));
    }
}

fn zoom(pace: Res<Pace>, mut rig: ResMut<Rig>) {
    if !pace.running || pace.played > pace.frames {
        return;
    }
    let share = pace.played as f32 / pace.frames as f32;
    rig.distance = pace.from * (pace.to / pace.from).powf(share);
}

/// Closes the frame that has just been drawn and opens the next.
fn time(mut pace: ResMut<Pace>, rig: Res<Rig>) {
    let spent = std::mem::take(&mut *SPENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    if !pace.running {
        return;
    }
    let now = Instant::now();
    if let Some(last) = pace.last.replace(now) {
        let ms = (now - last).as_secs_f32() * 1000.0;
        let noted = NOTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        pace.record.push(Frame { ms, distance: rig.distance, spent, noted });
        pace.played += 1;
    }
    if pace.played >= pace.frames + AFTER {
        pace.running = false;
        report(&pace);
    }
}

fn report(pace: &Pace) {
    let mut times: Vec<f32> = pace.record.iter().map(|frame| frame.ms).collect();
    times.sort_by(f32::total_cmp);
    let at = |share: f32| times[((times.len() - 1) as f32 * share) as usize];
    let total: f32 = times.iter().sum();
    let over = |ms: f32| times.iter().filter(|t| **t > ms).count();
    info!(
        "Pace: {:.0} m to {:.0} m over {} frames and {AFTER} more: {:.1} ms a frame on average, {:.1} in the middle, {:.1} at 95%, {:.1} at 99%, {:.1} at worst; {} over 20 ms, {} over 33, {} over 50",
        pace.from,
        pace.to,
        pace.frames,
        total / times.len() as f32,
        at(0.5),
        at(0.95),
        at(0.99),
        at(1.0),
        over(20.0),
        over(33.0),
        over(50.0),
    );
    // What all the frames together were spent on.
    let mut sums: Vec<(&'static str, f32, f32)> = Vec::new();
    for frame in &pace.record {
        for (name, ms) in &frame.spent {
            match sums.iter_mut().find(|(known, ..)| known == name) {
                Some((_, sum, worst)) => (*sum, *worst) = (*sum + ms, worst.max(*ms)),
                None => sums.push((name, *ms, *ms)),
            }
        }
    }
    sums.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (name, sum, worst) in sums {
        info!("Pace:   {name}: {sum:.0} ms in all, {worst:.1} ms at worst");
    }
    let mut slow: Vec<(usize, &Frame)> = pace.record.iter().enumerate().filter(|(_, frame)| frame.ms > SLOW_MS).collect();
    slow.sort_by(|a, b| b.1.ms.total_cmp(&a.1.ms));
    for (number, frame) in slow.into_iter().take(TOLD) {
        let mut on: Vec<String> = frame.spent.iter().map(|(name, ms)| format!("{name} {ms:.1}")).collect();
        let known: f32 = frame.spent.iter().map(|(_, ms)| ms).sum();
        on.push(format!("the rest {:.1}", frame.ms - known));
        on.extend(frame.noted.iter().map(|(name, many)| format!("{many} {name}")));
        info!("Pace:   frame {number} at {:.0} m took {:.1} ms: {}", frame.distance, frame.ms, on.join(", "));
    }
}
