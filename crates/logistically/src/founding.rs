//! Founding the country round the company's district: its rivers, towns, provinces, owners
//! and roads. It takes the better part of a minute, so it goes on in the background while
//! the game is played, and the simulation is given it when it is done
//! (`Simulation::commission_country` and `adopt_country`). A new game and a loaded one have
//! it begun for them; a scripted run only when it asks, so that plays take the time they
//! always did.
//!
//! For a new game the first half is done already, or under way, for the picture the player
//! chose it by ([`Groundworks`]): the game goes on from there.
//!
//! What a map draws of the country is worked out along with it and kept here.
use crate::{Launch, launcher::Launcher, sim::Sim, tool::Tool, ui::Act};
use bevy::prelude::*;
use logistically_land::ProjectState;
use logistically_sim::{Country, CountryView, FoundingStage, Grain, Groundwork, SettledLandView, prepare_country};
use std::{
    sync::{
        Arc, Mutex, mpsc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::JoinHandle,
    time::Instant,
};

/// Metres across a cell of the settled land, for a map of the whole country.
const SETTLED: f64 = 4_096.0;

/// The country as a map wants it.
#[derive(Clone)]
pub struct Drawn {
    pub view: Arc<CountryView>,
    pub settled: Arc<SettledLandView>,
    /// The year the settled land stood so.
    year: i32,
}

impl Drawn {
    fn of(country: &Country) -> Drawn {
        let (view, settled) = (Arc::new(country.view()), Arc::new(country.settled_land(SETTLED)));
        Drawn { view, settled, year: country.year() }
    }
}

/// What a thread and those who wait for it both hold.
#[derive(Default)]
struct Watch {
    /// The stage it is at, by its place in the order they come.
    stage: AtomicUsize,
    unwanted: AtomicBool,
}

impl Watch {
    fn begun(&self, stage: FoundingStage) {
        if self.unwanted.load(Ordering::Relaxed) {
            // The world it was for is gone. This ends the thread without complaint.
            std::panic::resume_unwind(Box::new("not wanted"));
        }
        self.stage.store(FoundingStage::ALL.iter().position(|s| *s == stage).unwrap_or(0), Ordering::Relaxed);
    }

    fn words(&self) -> Option<String> {
        Some(format!("{}...", FoundingStage::ALL.get(self.stage.load(Ordering::Relaxed))?.words()))
    }
}

/// Held by the one who waits. The thread stops at its next stage when this is dropped.
struct Waiting(Arc<Watch>);

impl Drop for Waiting {
    fn drop(&mut self) {
        self.0.unwanted.store(true, Ordering::Relaxed);
    }
}

/// The rivers, settlements and provinces of a seed, found before the game is begun, along
/// with something made of them.
pub struct Groundworks<T> {
    pub seed: u32,
    watch: Waiting,
    work: JoinHandle<Groundwork>,
    made: Mutex<mpsc::Receiver<T>>,
    pub began: Instant,
}

/// Threads at work on groundwork, those nobody waits for any longer among them.
static AT_WORK: AtomicUsize = AtomicUsize::new(0);
/// It cannot be stopped in the middle of a stage, so one that is no longer wanted may still
/// be going when the next begins. There are never more than this.
const MOST_AT_WORK: usize = 2;

struct AtWork;

impl Drop for AtWork {
    fn drop(&mut self) {
        AT_WORK.fetch_sub(1, Ordering::Relaxed);
    }
}

impl<T: Send + 'static> Groundworks<T> {
    /// Begins on a seed, unless there is too much going on already.
    pub fn begin(seed: u32, year: i32, make: impl FnOnce(CountryView) -> T + Send + 'static) -> Option<Self> {
        if AT_WORK.load(Ordering::Relaxed) >= MOST_AT_WORK {
            return None;
        }
        let watch = Arc::new(Watch::default());
        let (told, (send, made)) = (watch.clone(), mpsc::channel());
        AT_WORK.fetch_add(1, Ordering::Relaxed);
        let guard = AtWork;
        let work = std::thread::Builder::new().name("laying the groundwork".into()).spawn(move || {
            let _guard = guard;
            let ground = prepare_country(seed, year, &mut |stage| told.begun(stage));
            let _ = send.send(make(ground.view()));
            ground
        });
        Some(Groundworks { seed, watch: Waiting(watch), work: work.ok()?, made: Mutex::new(made), began: Instant::now() })
    }

    /// What was made of it, once, when it is there. An error if it never will be.
    pub fn made(&self) -> Result<T, mpsc::TryRecvError> {
        self.made.lock().map_err(|_| mpsc::TryRecvError::Disconnected)?.try_recv()
    }

    pub fn words(&self) -> Option<String> {
        self.watch.0.words()
    }

    /// What a game needs of it.
    pub fn handed_over(self) -> Laid {
        Laid { seed: self.seed, watch: self.watch, work: self.work }
    }
}

/// Groundwork for the game's own country, done or under way.
pub struct Laid {
    seed: u32,
    watch: Waiting,
    work: JoinHandle<Groundwork>,
}

struct Job {
    watch: Waiting,
    /// Taken when it is done.
    work: Option<JoinHandle<(Country, Drawn)>>,
    began: Instant,
}

#[derive(Resource, Default)]
pub struct Founding {
    asked: Option<Grain>,
    laid: Option<Laid>,
    job: Option<Job>,
    /// It came to nothing in this world, and is not begun again unasked.
    failed: bool,
    drawn: Option<Drawn>,
}

impl Founding {
    /// Asks for the country, unless there is one or it is on its way.
    pub fn ask(&mut self, grain: Grain) {
        self.asked = Some(grain);
    }

    /// Takes groundwork done for the game that has just begun, for when the country is
    /// founded.
    pub fn take_up(&mut self, laid: Laid) {
        self.laid = Some(laid);
    }

    /// Whether the country is on its way.
    pub fn is_busy(&self) -> bool {
        self.asked.is_some() || self.job.is_some()
    }

    /// What is going on, for as long as it is: "Wearing in the roads...".
    pub fn words(&self) -> Option<String> {
        self.job.as_ref()?.watch.0.words()
    }

    /// The country for a map, once there is one.
    pub fn drawn(&self) -> Option<&Drawn> {
        self.drawn.as_ref()
    }
}

pub struct FoundingPlugin;

impl Plugin for FoundingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Founding>()
            .add_systems(crate::sim::Replaced, |mut founding: ResMut<Founding>| *founding = Founding::default())
            .add_systems(Update, found.after(crate::sim::tick));
    }
}

fn found(
    time: Res<Time>,
    launch: Res<Launch>,
    launcher: Res<Launcher>,
    mut acts: MessageReader<Act>,
    mut founding: ResMut<Founding>,
    mut sim: ResMut<Sim>,
    mut tool: ResMut<Tool>,
) {
    if acts.read().any(|act| matches!(act, Act::Project(crate::projects::Ask::Survey))) {
        founding.ask(Grain::Full);
    }
    if let Some(country) = sim.country() {
        founding.asked = None;
        match &mut founding.drawn {
            None => founding.drawn = Some(Drawn::of(country)),
            Some(drawn) if drawn.year != country.year() => {
                drawn.settled = Arc::new(country.settled_land(SETTLED));
                drawn.year = country.year();
            }
            Some(_) => {}
        }
        return;
    }
    if founding.job.is_none() {
        let unasked = !launch.scripted() && !launcher.at_title() && !founding.failed;
        let Some(grain) = founding.asked.take().or(unasked.then_some(Grain::Full)) else { return };
        let laid = founding.laid.take();
        founding.job = begin(&sim, grain, laid);
        founding.failed = founding.job.is_none();
        return;
    }
    if !founding.job.as_ref().is_some_and(|job| job.work.as_ref().is_some_and(JoinHandle::is_finished)) {
        return;
    }
    let Some(mut job) = founding.job.take() else { return };
    let Some(Ok((country, drawn))) = job.work.take().map(JoinHandle::join) else {
        warn!("The country could not be founded");
        founding.failed = true;
        return;
    };
    let took = job.began.elapsed().as_secs_f32();
    let stages: Vec<String> = country.timings().iter().map(|(stage, s)| format!("{} {s:.1} s", stage.words())).collect();
    let begins = Instant::now();
    match sim.adopt_country(country) {
        Ok(()) => {
            let taken_in = begins.elapsed().as_secs_f32();
            info!("The country was founded in {took:.1} s and taken in in {taken_in:.3} s: {}", stages.join(", "));
            founding.drawn = Some(drawn);
            let mut news = "The country is surveyed: its rivers, roads, towns and owners are on the map (M).".to_string();
            // Work ordered before there were owners to ask stops at their land.
            let land = &sim.land;
            let ordered = land.projects.iter().filter(|p| p.state() == ProjectState::UnderWay);
            let stopped = ordered.filter(|p| sim.project_land(p.id()).is_some_and(|l| l.stops_at.is_some())).map(|p| p.name());
            let stopped: Vec<&str> = stopped.collect();
            if !stopped.is_empty() {
                news += &format!(" {} must have the right to its land to go on: open it, then Land.", stopped.join(", "));
            }
            tool.say(news, time.elapsed_secs());
        }
        Err(why) => {
            warn!("The country was not taken in: {}", why.0);
            founding.failed = true;
        }
    }
}

fn begin(sim: &Sim, grain: Grain, laid: Option<Laid>) -> Option<Job> {
    // A game saved with its country has a record to go by, and the groundwork has not; and
    // groundwork is laid on open ground, which a bare game does not stand on.
    let fits = |laid: &Laid| sim.is_in_country() && grain == Grain::Full && laid.seed == sim.land.terrain.seed() && !sim.country_is_due();
    if let Some(Laid { watch, work, .. }) = laid.filter(fits) {
        let told = watch.0.clone();
        return job(watch, move || {
            let ground = work.join().unwrap_or_else(|why| std::panic::resume_unwind(why));
            ground.finish(&mut |stage| told.begun(stage))
        });
    }
    // The launcher still begins bare games, which can only have a country laid over them.
    let commission = sim.commission_country().unwrap_or_else(|_| sim.commission_overlay(grain));
    let watch = Arc::new(Watch::default());
    let told = watch.clone();
    job(Waiting(watch), move || commission.found(&mut |stage| told.begun(stage)))
}

fn job(watch: Waiting, found: impl FnOnce() -> Country + Send + 'static) -> Option<Job> {
    let work = std::thread::Builder::new().name("founding the country".into()).spawn(move || {
        let country = found();
        let drawn = Drawn::of(&country);
        (country, drawn)
    });
    match work {
        Ok(work) => Some(Job { watch, work: Some(work), began: Instant::now() }),
        Err(why) => {
            warn!("No thread to found the country on: {why}");
            None
        }
    }
}
