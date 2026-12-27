//! Founding a game's country: its rivers, towns, provinces, owners and roads. It takes the
//! better part of a minute, so it is done on a thread of its own.
//!
//! A game played in a country cannot stand without it. The launcher makes one, or reads one
//! from a file, together with its country ([`make`], [`bring_back`]), and puts it in place
//! of the world there is only when both are ready: the player waits at the launcher's page,
//! which says how far it has got, and is never in a world that has not all of its ground.
//! For a new game the first half is done already, or under way, for the picture the player
//! chose it by ([`Groundworks`]), and the game goes on from there.
//!
//! A bare game, which scripts and tests play, has no country. One can be laid over it when a
//! script or its player asks ([`Founding::ask`]), in the background while the game goes on.
//!
//! What a map draws of the country is worked out along with it and kept here.
use crate::{Launch, launcher::Launcher, sim::Sim, tool::Tool, ui::Act, water::Waterways};
use bevy::prelude::*;
use logistically_land::ProjectState;
use logistically_sim::{Commission, Country, CountryView, FoundingStage, Grain, Groundwork, SettledLandView, Simulation};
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
    /// Its rivers and lakes as they are drawn on the ground. None if they are not cut into it.
    pub waterways: Option<Arc<Waterways>>,
    /// The year the settled land stood so.
    year: i32,
}

impl Drawn {
    fn of(country: &Country) -> Drawn {
        let view = Arc::new(country.view());
        let settled = Arc::new(country.settled_land(SETTLED));
        Drawn { view, settled, waterways: Waterways::of(country).map(Arc::new), year: country.year() }
    }
}

/// What a thread and those who wait for it both hold.
#[derive(Default)]
pub struct Watch {
    /// How many stages have begun.
    begun: AtomicUsize,
    unwanted: AtomicBool,
}

impl Watch {
    fn begun(&self, stage: FoundingStage) {
        if self.unwanted.load(Ordering::Relaxed) {
            // The world it was for is gone. This ends the thread without complaint.
            std::panic::resume_unwind(Box::new("not wanted"));
        }
        self.begun.store(FoundingStage::ALL.iter().position(|s| *s == stage).map_or(0, |at| at + 1), Ordering::Relaxed);
    }

    fn words(&self) -> Option<String> {
        let at = self.begun.load(Ordering::Relaxed).checked_sub(1)?;
        Some(format!("{}...", FoundingStage::ALL.get(at)?.words()))
    }
}

/// Held by the one who waits. The thread stops at its next stage when this is dropped.
#[derive(Default)]
pub struct Waiting(Arc<Watch>);

impl Waiting {
    /// The stage it is at, once one has begun: "Wearing in the roads...".
    pub fn words(&self) -> Option<String> {
        self.0.words()
    }

    /// The same with how far that is: "Wearing in the roads... (6 of 6)".
    pub fn progress(&self) -> Option<String> {
        let begun = self.0.begun.load(Ordering::Relaxed);
        Some(format!("{} ({begun} of {})", self.words()?, FoundingStage::ALL.len()))
    }

    /// For the thread that is waited for.
    pub fn told(&self) -> Arc<Watch> {
        self.0.clone()
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        self.0.unwanted.store(true, Ordering::Relaxed);
    }
}

/// The rivers, settlements and provinces of a seed, found before the game is begun, along
/// with something made of them.
pub struct Groundworks<T> {
    pub seed: u32,
    pub grain: Grain,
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
    pub fn begin(seed: u32, year: i32, grain: Grain, make: impl FnOnce(&Groundwork) -> T + Send + 'static) -> Option<Self> {
        if AT_WORK.load(Ordering::Relaxed) >= MOST_AT_WORK {
            return None;
        }
        let watch = Waiting::default();
        let (told, (send, made)) = (watch.told(), mpsc::channel());
        AT_WORK.fetch_add(1, Ordering::Relaxed);
        let guard = AtWork;
        let work = std::thread::Builder::new().name("laying the groundwork".into()).spawn(move || {
            let _guard = guard;
            let ground = Commission::of(seed, year, grain).groundwork(&mut |stage| told.begun(stage));
            let _ = send.send(make(&ground));
            ground
        });
        Some(Groundworks { seed, grain, watch, work: work.ok()?, made: Mutex::new(made), began: Instant::now() })
    }

    /// What was made of it, once, when it is there. An error if it never will be.
    pub fn made(&self) -> Result<T, mpsc::TryRecvError> {
        self.made.lock().map_err(|_| mpsc::TryRecvError::Disconnected)?.try_recv()
    }

    pub fn words(&self) -> Option<String> {
        self.watch.words()
    }

    /// What a game needs of it.
    pub fn handed_over(self) -> Laid {
        Laid { watch: self.watch, work: self.work }
    }
}

/// Groundwork for a game's own country, done or under way.
pub struct Laid {
    /// Held by whoever waits for the game, or the work stops.
    pub watch: Waiting,
    pub work: JoinHandle<Groundwork>,
}

/// Makes a new game in the country of a seed, from groundwork if any has been laid for it.
/// It takes a minute: not for the thread that draws.
pub fn make(
    seed: u32,
    year: i32,
    grain: Grain,
    laid: Option<JoinHandle<Groundwork>>,
    told: &Watch,
) -> Result<(Simulation, Drawn), String> {
    let mut begun = |stage| told.begun(stage);
    let ground = match laid {
        Some(work) => work.join().map_err(|_| "The country could not be laid out.")?,
        None => Commission::of(seed, year, grain).groundwork(&mut begun),
    };
    let sim = Simulation::in_country(ground, &mut begun).map_err(|why| why.0)?;
    let country = sim.country().ok_or("The country could not be founded.")?;
    report(country);
    let drawn = Drawn::of(country);
    Ok((sim, drawn))
}

/// Founds the country of a game that was read from a file, if it is played in one. It takes
/// as long as making one.
pub fn bring_back(sim: &mut Simulation, told: &Watch) -> Result<Option<Drawn>, String> {
    if !sim.waits_for_country() {
        return Ok(None);
    }
    let country = sim.commission_country().map_err(|why| why.0)?.found(&mut |stage| told.begun(stage));
    report(&country);
    let drawn = Drawn::of(&country);
    sim.adopt_country(country).map_err(|why| why.0)?;
    Ok(Some(drawn))
}

fn report(country: &Country) {
    let stages: Vec<String> = country.timings().iter().map(|(stage, s)| format!("{} {s:.1} s", stage.words())).collect();
    info!("The country of seed {} was founded: {}", country.seed(), stages.join(", "));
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

    /// Takes in what a map draws of the country that the game just put in place came with.
    pub fn show(&mut self, drawn: Drawn) {
        self.drawn = Some(drawn);
    }

    /// Whether the country is on its way.
    pub fn is_busy(&self) -> bool {
        self.asked.is_some() || self.job.is_some()
    }

    /// What is going on, for as long as it is: "Wearing in the roads...".
    pub fn words(&self) -> Option<String> {
        self.job.as_ref()?.watch.words()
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
        // A bare game saved with a country laid over it has it again.
        let unasked = sim.country_is_due() && !launch.scripted() && !launcher.at_title() && !founding.failed;
        let Some(grain) = founding.asked.take().or(unasked.then_some(Grain::Full)) else { return };
        founding.job = begin(&sim, grain);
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
    report(&country);
    let begins = Instant::now();
    match sim.adopt_country(country) {
        Ok(()) => {
            let taken_in = begins.elapsed().as_secs_f32();
            info!("The country was founded in {took:.1} s and taken in in {taken_in:.3} s");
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

fn begin(sim: &Sim, grain: Grain) -> Option<Job> {
    let commission = sim.commission_country().unwrap_or_else(|_| sim.commission_overlay(grain));
    let watch = Waiting::default();
    let told = watch.told();
    job(watch, move || commission.found(&mut |stage| told.begun(stage)))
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
