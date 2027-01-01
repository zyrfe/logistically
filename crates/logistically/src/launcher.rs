//! The title screen, over a landscape that goes on by itself behind it, and the menu Esc
//! opens in a game: new game, continue, load, save, and leaving.
//!
//! Every page is described as data by [`page_of`] and built from that description only
//! when it changes ([`show`]), so what is on a page can be read in one place and a button
//! never goes away under the pointer. Buttons carry an [`Ask`], carried out by [`act`].
//! Making a country and reading a saved game are done on a thread of their own
//! ([`Errand`]), its towns and roads and all, which takes a minute; the page says how far it
//! has got, and when it is ready [`arrive`] puts it in place of the world there is.
//!
//! While a page is open the game behind it hears no key and no click: [`hear`] takes them
//! first and leaves none. Esc opens the menu when the game has no other use for it. A
//! panel that wants Esc for itself, to close, takes it in `Update` with
//! `keys.clear_just_pressed(KeyCode::Escape)`, and the menu then stays shut.
use crate::{
    Launch,
    camera::{self, MainCamera, Rig},
    country::{self, Country},
    founding::{self, Drawn, Founding, Groundworks, Laid, Waiting},
    map::surveying::{self, Outing, Party},
    map::portrait::{self, Portrait},
    origin::Pose,
    palette, saves,
    saves::{Listed, View},
    sim::{self, Sim, Speed},
    theme,
    tool::{Mode, Tool, thousands},
    ui::{Act, Knob, Press, Veiled, plain},
};
use bevy::{
    asset::RenderAssetUsages,
    input::{
        ButtonState,
        keyboard::KeyboardInput,
        mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll},
    },
    picking::hover::Hovered,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    text::{FontWeight, LetterSpacing},
};
use logistically_sim::{Grain, Simulation};
use std::{
    collections::VecDeque,
    hash::{DefaultHasher, Hash, Hasher},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::TryRecvError,
    },
    thread::JoinHandle,
    time::{Instant, SystemTime},
};

/// The year every game starts in.
pub const START_YEAR: i32 = 1870;
/// Seconds the player has to stay at a seed before its towns are looked for.
const STOPPED_AT: f32 = 0.6;
/// Days of track-laying behind the title screen, so that there is something to look at.
pub const BACKDROP_DAYS: i64 = 40;
/// The clock behind the title screen: quick enough that something is seen to move.
const BACKDROP_SPEED: Speed = Speed::Watch;
/// The title screen's camera: metres from what it looks at, degrees above the horizon,
/// degrees it turns in a second, and how far to the left of the company's yard it looks,
/// give or take how much and how fast.
const BACKDROP_VIEW: (f32, f32) = (430.0, 15.0);
const BACKDROP_TURN: f32 = 0.7;
const ASIDE: f32 = 190.0;
const WANDER: f32 = 40.0;
const WANDER_RATE: f32 = 0.05;
/// Saved games on one page of the list.
const PER_PAGE: usize = 6;
/// Maps kept ready to show again.
const COUNTRIES: usize = 12;

/// Something asked for on the title screen or the menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ask {
    NewGame,
    Continue,
    Saves,
    Quit,
    Back,
    /// Go this many seeds on, or back.
    Seed(i32),
    AnySeed,
    Start,
    /// Load or delete the saved game at this place in the list.
    Load(usize),
    Delete(usize),
    YesDelete(usize),
    /// Turn the list of saved games by a page, on or back.
    Turn(bool),
    /// Open the menu in a game, as Esc does: for a button in the game's own bar.
    Menu,
    Resume,
    Save,
    SaveAs,
    /// Save under the name typed, or over the game that has it already.
    SaveNamed,
    Replace,
    ToTitle,
    SaveAndLeave,
    LeaveAnyway,
    /// Think better of whatever was being asked.
    No,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Title,
    NewGame,
    Saves,
    /// The menu in a game.
    Menu,
    /// Typing a name to save under.
    Name,
}

/// Where the player means to go from a game.
#[derive(Clone, PartialEq, Debug)]
enum Leaving {
    Title,
    Quit,
    Load(PathBuf),
}

/// What the player has been asked and not yet answered.
#[derive(Clone, PartialEq, Debug)]
enum Asking {
    Delete(usize),
    Replace,
    Leave(Leaving),
}

#[derive(Clone, PartialEq, Debug)]
enum Fetch {
    /// Another landscape for behind the title screen.
    Backdrop,
    /// A new game in the country of a seed.
    Making(u32),
    Loading(PathBuf),
}

/// A world ready to be put in place.
struct Fetched {
    game: Simulation,
    /// How the camera stood when it was saved.
    view: Option<View>,
    /// Its country for a map, if it came with one.
    drawn: Option<Drawn>,
}

/// A world being made or read on a thread of its own.
struct Errand {
    fetch: Fetch,
    job: JoinHandle<Result<Fetched, String>>,
    /// How far its country has got. The work stops when this is dropped.
    watch: Waiting,
    began: Instant,
}

/// Something a script asks for by name.
pub enum Order {
    Save(String),
    Load(String),
}

#[derive(Resource)]
pub struct Launcher {
    /// The page that is open; none while playing.
    page: Option<Page>,
    /// Whether the world is only the title screen's backdrop.
    at_title: bool,
    backdrop: u32,
    /// How finely the country of a new game is looked at.
    grain: Grain,
    seed: u32,
    /// The seed as it is being typed.
    typed: Option<String>,
    name: String,
    /// The player's own file this game was last saved to or loaded from.
    file: Option<PathBuf>,
    saves: Vec<Listed>,
    /// The first saved game shown.
    from: usize,
    asking: Option<Asking>,
    /// What to do once the game has been saved under the name being typed.
    then: Option<Leaving>,
    /// What came of the last thing asked, and whether it is bad news.
    said: Option<(String, bool)>,
    errand: Option<Errand>,
    countries: VecDeque<Shown>,
    survey: Option<(u32, JoinHandle<(Country, Party)>)>,
    /// The rivers, towns and provinces of the seed on show, being found or found: the game
    /// is given it if it is begun with that seed.
    groundwork: Option<Groundworks<Portrait>>,
    /// The seed on show, and since when.
    since: (u32, Instant),
    /// A script waits until the seed on show has its towns.
    awaits_towns: bool,
    focus: Option<Ask>,
    /// What can be chosen on the page, in order.
    choices: Vec<Ask>,
    /// The game as it was when last saved or begun: see [`state_of`].
    kept: Arc<AtomicU64>,
    /// The month last seen, for the autosave at its turn.
    month: Option<(i32, u32)>,
    folder: PathBuf,
    autosaves: bool,
    told_autosave_failed: bool,
    orders: VecDeque<Order>,
    /// Whether the game had no use for Esc at the start of the frame.
    idle: bool,
}

/// A country to choose, as far as it has been looked at.
struct Shown {
    country: Country,
    picture: Handle<Image>,
    towns: Towns,
    /// The surveyors seen at work on the picture until its towns are found.
    party: Arc<Party>,
}

/// Its rivers, towns and provinces.
enum Towns {
    /// Not found yet.
    None,
    /// In the picture, with the names to write on it and what there is to say.
    Found { names: Vec<(Rect, String, bool)>, facts: Vec<String>, has_home: bool },
    /// They could not be found.
    Failed,
}

impl Shown {
    fn is_whole(&self) -> bool {
        !matches!(self.towns, Towns::None)
    }
}

impl Launcher {
    fn new(launch: &Launch) -> Launcher {
        let folder = match &launch.saves {
            Some(folder) => folder.clone(),
            // A scripted run keeps its hands off the player's own games.
            None if launch.scripted() => {
                std::env::temp_dir().join(format!("logistically-run-{}", std::process::id())).join("saves")
            }
            None => saves::usual_folder(),
        };
        Launcher {
            page: None,
            at_title: false,
            backdrop: launch.seed,
            grain: launch.country.unwrap_or(Grain::Full),
            seed: launch.seed,
            typed: None,
            name: String::new(),
            file: None,
            saves: Vec::new(),
            from: 0,
            asking: None,
            then: None,
            said: None,
            errand: None,
            countries: VecDeque::new(),
            survey: None,
            groundwork: None,
            since: (launch.seed, Instant::now()),
            awaits_towns: false,
            focus: None,
            choices: Vec::new(),
            kept: Arc::default(),
            month: None,
            folder,
            autosaves: launch.saves.is_some() || !launch.scripted(),
            told_autosave_failed: false,
            orders: VecDeque::new(),
            idle: false,
        }
    }

    /// Whether something was asked for that has not come yet, so that a script waits.
    pub fn is_busy(&self) -> bool {
        self.errand.is_some() || !self.orders.is_empty() || (self.page == Some(Page::NewGame) && self.country().is_none_or(|shown| self.awaits_towns && !shown.is_whole()))
    }

    /// Whether the world is only the title screen's backdrop.
    pub fn at_title(&self) -> bool {
        self.at_title
    }

    /// Takes an order from a script, as if the player had typed the name.
    pub fn order(&mut self, order: Order) {
        self.orders.push_back(order);
    }

    /// Has a script wait until the seed on show has its rivers, towns and provinces.
    pub fn await_towns(&mut self) {
        self.awaits_towns = true;
    }

    fn country(&self) -> Option<&Shown> {
        self.countries.iter().find(|shown| shown.country.seed == self.seed)
    }

    fn open(&mut self, page: Page) {
        self.page = Some(page);
        self.asking = None;
        self.said = None;
        self.typed = None;
        self.focus = None;
        self.from = 0;
        if matches!(page, Page::Title | Page::Saves) {
            self.saves = saves::list(&self.folder);
        }
    }

    fn say(&mut self, words: impl Into<String>) {
        self.said = Some((words.into(), false));
    }

    fn complain(&mut self, words: impl Into<String>) {
        self.said = Some((words.into(), true));
    }

    fn unsaved(&self, game: &Simulation) -> bool {
        !self.at_title && state_of(game) != self.kept.load(Ordering::Relaxed)
    }

    /// Starts fetching a world. What was being fetched before is no longer wanted.
    fn fetch(&mut self, fetch: Fetch) {
        let what = fetch.clone();
        let (backdrop, grain) = (self.backdrop, self.grain);
        // What was found for the picture of a seed is what its game begins from.
        let laid = match &fetch {
            Fetch::Making(seed) => self.groundwork.take_if(|g| g.seed == *seed && g.grain == grain),
            _ => None,
        };
        let (watch, laid) = match laid.map(Groundworks::handed_over) {
            Some(Laid { watch, work }) => (watch, Some(work)),
            None => (Waiting::default(), None),
        };
        let told = watch.told();
        let job = std::thread::spawn(move || match what {
            Fetch::Backdrop => Ok(Fetched { game: sim::backdrop(backdrop), view: None, drawn: None }),
            Fetch::Making(seed) => {
                let (game, drawn) = founding::make(seed, START_YEAR, grain, laid, &told)?;
                Ok(Fetched { game, view: None, drawn: Some(drawn) })
            }
            Fetch::Loading(path) => {
                let (mut game, view) = saves::read(&path).map_err(|why| why.to_string())?;
                let drawn = founding::bring_back(&mut game, &told)?;
                Ok(Fetched { game, view, drawn })
            }
        });
        self.said = None;
        self.asking = None;
        self.errand = Some(Errand { fetch, job, watch, began: Instant::now() });
    }

    /// Goes where the player means to, whatever becomes of the game.
    fn go(&mut self, to: Leaving, sim: &mut Sim, exits: &mut MessageWriter<AppExit>) {
        match to {
            Leaving::Title => {
                self.at_title = true;
                sim.last_wish = None;
                self.file = None;
                self.open(Page::Title);
                self.fetch(Fetch::Backdrop);
            }
            Leaving::Quit => {
                exits.write(AppExit::Success);
            }
            Leaving::Load(path) => self.fetch(Fetch::Loading(path)),
        }
    }

    /// Goes there at once if there is nothing to lose by it, and asks first if there is.
    fn leave(&mut self, to: Leaving, sim: &mut Sim, exits: &mut MessageWriter<AppExit>) {
        if self.unsaved(sim) {
            self.said = None;
            self.focus = None;
            self.asking = Some(Asking::Leave(to));
        } else {
            self.go(to, sim, exits);
        }
    }

    /// Saves to a file of the player's own, and says what came of it.
    fn save_to(&mut self, path: PathBuf, sim: &Sim, rig: &Rig) -> bool {
        match saves::write(&path, sim, Some(view_of(rig))) {
            Ok(done) => {
                let took = format!("{:.0} ms", done.took.as_secs_f64() * 1000.0);
                info!("Saved {} in {took}, {}", path.display(), saves::size_words(done.bytes));
                self.say(format!("Saved as {}.", saves::name_of(&path)));
                self.kept.store(state_of(sim), Ordering::Relaxed);
                self.file = Some(path);
                true
            }
            Err(why) => {
                warn!("Not saved to {}: {why}", path.display());
                self.complain(format!("Not saved. {why}"));
                false
            }
        }
    }

    /// Begins typing a name to save under, with one put forward.
    fn ask_name(&mut self, seed: u32) {
        self.open(Page::Name);
        self.name = match &self.file {
            Some(path) => saves::name_of(path),
            None => {
                let country = country::name_of(seed);
                let mut names = std::iter::once(country.clone()).chain((2..).map(|n| format!("{country} {n}")));
                names.find(|name| !saves::path_of(&self.folder, name).exists()).unwrap_or(country)
            }
        };
    }

    fn save_named(&mut self, over: bool, sim: &mut Sim, rig: &Rig, exits: &mut MessageWriter<AppExit>) {
        let Some(name) = saves::tidy_name(&self.name) else {
            self.complain("That cannot be the name of a saved game.");
            return;
        };
        let path = saves::path_of(&self.folder, &name);
        if !over && path.exists() && self.file.as_ref() != Some(&path) {
            self.asking = Some(Asking::Replace);
            self.focus = None;
            return;
        }
        self.asking = None;
        if self.save_to(path, sim, rig) {
            let said = self.said.take();
            match self.then.take() {
                Some(to) => self.go(to, sim, exits),
                None => {
                    self.open(Page::Menu);
                    self.said = said;
                }
            }
        }
    }

    /// The newest saved game that can be loaded.
    fn newest(&self) -> Option<&Listed> {
        self.saves.iter().find(|save| save.header.is_ok())
    }

    /// Writes an autosave if the game has moved on since it was last kept.
    fn autosave(&mut self, sim: &Sim, rig: &Rig) -> Result<(), String> {
        if !self.autosaves || self.at_title {
            return Ok(());
        }
        let done = saves::autosave(&self.folder, sim, Some(view_of(rig))).map_err(|why| why.to_string())?;
        info!("Autosaved in {:.0} ms, {}", done.took.as_secs_f64() * 1000.0, saves::size_words(done.bytes));
        Ok(())
    }
}

/// A number that changes when the game does: with time, and with anything ordered while
/// the clock stands.
fn state_of(game: &Simulation) -> u64 {
    let mut hash = DefaultHasher::new();
    game.seconds().to_bits().hash(&mut hash);
    game.log().len().hash(&mut hash);
    let land = &game.land;
    land.company.funds.hash(&mut hash);
    for (id, edge) in land.track.edges() {
        (id, edge.segment.h0.to_bits(), edge.segment.h1.to_bits()).hash(&mut hash);
    }
    land.jobs.len().hash(&mut hash);
    for project in &land.projects {
        format!("{:?} {:?} {:?} {:?}", project.id(), project.state(), project.gangs(), project.pattern()).hash(&mut hash);
    }
    for service in game.services() {
        (service.train.0, service.runs).hash(&mut hash);
    }
    game.terminals().len().hash(&mut hash);
    hash.finish()
}

fn view_of(rig: &Rig) -> View {
    View { focus: rig.focus.as_vec3().to_array(), distance: rig.distance, yaw: rig.yaw, pitch: rig.pitch }
}

pub struct LauncherPlugin;

impl Plugin for LauncherPlugin {
    fn build(&self, app: &mut App) {
        let launch = app.world().resource::<Launch>();
        let mut launcher = Launcher::new(launch);
        if launch.menu || launch.country.is_some() {
            launcher.at_title = true;
            launcher.open(Page::Title);
        }
        if !launch.menu && launch.country.is_some() {
            // Straight into a game, as soon as there is a country to play it in.
            launcher.fetch(Fetch::Making(launch.seed));
        }
        app.insert_resource(launcher)
            .add_systems(Startup, (spawn, begin))
            .add_systems(First, arrive)
            .add_systems(PreUpdate, hear.after(crate::script::Played))
            .add_systems(Update, (act, survey, show, surveying::work, mark).chain().after(sim::tick))
            .add_systems(Update, turn_of_month.after(sim::tick))
            .add_systems(Update, (veil, drift))
            .add_systems(PostUpdate, open_on_escape)
            .add_systems(Last, on_exit);
    }
}

/// Everything the launcher draws hangs from this.
#[derive(Component)]
struct Root;

fn spawn(mut commands: Commands) {
    commands.spawn((
        Name::new("Launcher"),
        Root,
        GlobalZIndex(100),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            display: Display::None,
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        },
        BackgroundColor(Color::NONE),
    ));
}

/// Takes up the world the program started with.
fn begin(mut launcher: ResMut<Launcher>, mut sim: ResMut<Sim>) {
    if launcher.at_title {
        sim.speed = BACKDROP_SPEED;
    } else {
        take_up(&mut launcher, &mut sim);
    }
}

/// Notes a game that has just begun, or been loaded, as having nothing to lose.
fn take_up(launcher: &mut Launcher, sim: &mut Sim) {
    launcher.at_title = false;
    launcher.page = None;
    launcher.asking = None;
    launcher.then = None;
    launcher.kept.store(state_of(sim), Ordering::Relaxed);
    let date = sim.calendar().date(sim.now());
    launcher.month = Some((date.year, date.month));
    if launcher.autosaves {
        let (folder, kept) = (launcher.folder.clone(), launcher.kept.clone());
        sim.last_wish = Some(Box::new(move |game| {
            if state_of(game) != kept.load(Ordering::Relaxed) {
                let _ = saves::autosave(&folder, game, None);
            }
        }));
    }
}

/// Puts a world that has been fetched in place of the one there is.
fn arrive(world: &mut World) {
    let mut launcher = world.resource_mut::<Launcher>();
    if !launcher.errand.as_ref().is_some_and(|errand| errand.job.is_finished()) {
        return;
    }
    let Some(Errand { fetch, job, began, watch: _watch }) = launcher.errand.take() else { return };
    let Fetched { game, view, drawn } = match job.join().unwrap_or_else(|_| Err("Something went wrong inside the game.".into())) {
        Ok(fetched) => fetched,
        Err(why) => {
            warn!("{fetch:?}: {why}");
            launcher.complain(why);
            return;
        }
    };
    let fetched = began.elapsed();
    let asked = world.resource::<Launch>().speed;
    let speed = match &fetch {
        Fetch::Backdrop => BACKDROP_SPEED,
        Fetch::Making(_) => asked.unwrap_or(Speed::Slow),
        // The player looks round first, and starts the clock.
        Fetch::Loading(_) => asked.unwrap_or(Speed::Paused),
    };
    let began = Instant::now();
    sim::replace(world, game, speed);
    if let Some(drawn) = drawn {
        world.resource_mut::<Founding>().show(drawn);
    }
    settle(world, view);
    info!(
        "{fetch:?}: ready in {:.0} ms, put in place in {:.0} ms",
        fetched.as_secs_f64() * 1000.0,
        began.elapsed().as_secs_f64() * 1000.0
    );
    if fetch == Fetch::Backdrop {
        return;
    }
    world.resource_scope(|world, mut launcher: Mut<Launcher>| {
        take_up(&mut launcher, &mut world.resource_mut::<Sim>());
        launcher.file = None;
        if let Fetch::Loading(path) = &fetch {
            let own = path.parent() == Some(launcher.folder.as_path());
            launcher.file = own.then(|| path.clone());
            let now = world.resource::<Time>().elapsed_secs();
            let start = if speed == Speed::Paused { " Space starts the clock." } else { "" };
            world.resource_mut::<Tool>().say(format!("{} is loaded.{start}", saves::name_of(path)), now);
        } else {
            let home = world.resource::<Sim>().home();
            let of = home.province.map_or(String::new(), |province| format!(", in the {province}"));
            let now = world.resource::<Time>().elapsed_secs();
            let words = format!("The company begins at {}{of}. The country round it is on the map (M).", home.name);
            world.resource_mut::<Tool>().say(words, now);
        }
    });
}

/// Points the camera at a world that has just been put in place.
fn settle(world: &mut World, view: Option<View>) {
    let opening = match view {
        Some(View { focus, distance, yaw, pitch }) => {
            Rig { focus: Vec3::from_array(focus).as_dvec3(), distance, yaw, pitch }
        }
        None => camera::opening(world.resource::<Sim>(), world.resource::<Launch>()),
    };
    let mut rig = world.resource_mut::<Rig>();
    *rig = opening;
    // The ground is built for where the camera is before the camera is next moved.
    let pose = rig.pose();
    let mut cameras = world.query_filtered::<&mut Pose, With<MainCamera>>();
    for mut camera in cameras.iter_mut(world) {
        *camera = pose;
    }
}

/// Takes every key and click while a page is open, before the game can.
fn hear(
    mut launcher: ResMut<Launcher>,
    mut sim: ResMut<Sim>,
    tool: Res<Tool>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut motion: ResMut<AccumulatedMouseMotion>,
    mut scroll: ResMut<AccumulatedMouseScroll>,
    mut typing: MessageReader<KeyboardInput>,
    mut acts: MessageWriter<Act>,
) {
    let holding = launcher.page.is_some() && !launcher.at_title;
    if sim.held != holding {
        sim.held = holding;
    }
    let Some(page) = launcher.page else {
        typing.clear();
        launcher.idle = tool.mode == Mode::Look && tool.start.is_none() && tool.joint.is_none();
        return;
    };
    launcher.idle = false;
    let mut send = |ask: Ask| {
        acts.write(Act::Launcher(ask));
    };

    // Words first, so that Enter in the same breath takes them all in.
    let (mut letters, mut rubbed) = (String::new(), 0);
    for key in typing.read().filter(|key| key.state == ButtonState::Pressed) {
        if key.key_code == KeyCode::Backspace {
            rubbed += 1;
        } else if let Some(text) = &key.text {
            letters.push_str(text);
        }
    }
    if keys.just_pressed(KeyCode::Backspace) {
        rubbed = rubbed.max(1);
    }
    if launcher.errand.as_ref().is_none_or(|errand| errand.fetch == Fetch::Backdrop) {
        match page {
            Page::NewGame => launcher.type_seed(&letters, rubbed),
            Page::Name if launcher.asking.is_none() => launcher.type_name(&letters, rubbed),
            _ => {}
        }
    }

    let step = |forward: bool, launcher: &mut Launcher| {
        let choices = &launcher.choices;
        if choices.is_empty() {
            return;
        }
        let at = launcher.focus.and_then(|focus| choices.iter().position(|c| *c == focus));
        let to = match (at, forward) {
            (Some(at), true) => (at + 1) % choices.len(),
            (Some(at), false) => (at + choices.len() - 1) % choices.len(),
            (None, _) => 0,
        };
        launcher.focus = Some(choices[to]);
    };
    if keys.just_pressed(KeyCode::ArrowDown) || keys.just_pressed(KeyCode::Tab) {
        step(true, &mut launcher);
    }
    if keys.just_pressed(KeyCode::ArrowUp) {
        step(false, &mut launcher);
    }
    for (key, forward) in [(KeyCode::ArrowLeft, false), (KeyCode::ArrowRight, true)] {
        if keys.just_pressed(key) {
            if page == Page::NewGame {
                send(Ask::Seed(if forward { 1 } else { -1 }));
            } else {
                step(forward, &mut launcher);
            }
        }
    }
    if page == Page::Saves && scroll.delta.y != 0.0 {
        send(Ask::Turn(scroll.delta.y < 0.0));
    }
    if (keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter))
        && let Some(focus) = launcher.focus
        && launcher.choices.contains(&focus)
    {
        send(focus);
    }
    if keys.just_pressed(KeyCode::Escape) {
        send(if launcher.asking.is_some() { Ask::No } else { Ask::Back });
    }

    // The game is left nothing, but for the key that takes a picture.
    let picture = keys.just_pressed(KeyCode::F2);
    keys.reset_all();
    if picture {
        keys.press(KeyCode::F2);
    }
    buttons.reset_all();
    motion.delta = Vec2::ZERO;
    scroll.delta = Vec2::ZERO;
}

impl Launcher {
    fn type_seed(&mut self, letters: &str, rubbed: usize) {
        let digits: String = letters.chars().filter(char::is_ascii_digit).collect();
        if digits.is_empty() && rubbed == 0 {
            return;
        }
        // The first digit typed begins another number; the first rubbed out is this one's.
        let mut text = match self.typed.take() {
            Some(text) => text,
            None if rubbed > 0 => self.seed.to_string(),
            None => String::new(),
        };
        for _ in 0..rubbed {
            text.pop();
        }
        for digit in digits.chars() {
            let longer = format!("{text}{digit}");
            // As far as a seed goes and no further.
            if longer.parse::<u32>().is_ok() {
                text = longer;
            }
        }
        if let Ok(seed) = text.parse() {
            self.seed = seed;
        }
        self.typed = Some(text);
    }

    fn type_name(&mut self, letters: &str, rubbed: usize) {
        for _ in 0..rubbed {
            self.name.pop();
        }
        for letter in letters.chars().filter(|c| saves::may_name(*c)) {
            if self.name.chars().count() < saves::LONGEST_NAME {
                self.name.push(letter);
            }
        }
    }
}

/// Opens the menu if nothing in the game took the key.
fn open_on_escape(keys: Res<ButtonInput<KeyCode>>, mut launcher: ResMut<Launcher>) {
    if launcher.page.is_none() && launcher.idle && keys.just_pressed(KeyCode::Escape) {
        launcher.open(Page::Menu);
    }
}

fn act(
    mut acts: MessageReader<Act>,
    mut launcher: ResMut<Launcher>,
    mut sim: ResMut<Sim>,
    rig: Res<Rig>,
    mut exits: MessageWriter<AppExit>,
) {
    let launcher = &mut *launcher;
    let sim = &mut *sim;
    for act in acts.read() {
        let Act::Launcher(ask) = *act else { continue };
        let home = if launcher.at_title { Page::Title } else { Page::Menu };
        match ask {
            Ask::NewGame => launcher.open(Page::NewGame),
            Ask::Continue => {
                if let Some(path) = launcher.newest().map(|save| save.path.clone()) {
                    launcher.fetch(Fetch::Loading(path));
                }
            }
            Ask::Saves => launcher.open(Page::Saves),
            Ask::Quit if launcher.at_title => launcher.go(Leaving::Quit, sim, &mut exits),
            Ask::Quit => launcher.leave(Leaving::Quit, sim, &mut exits),
            Ask::Back => {
                let waiting = launcher.errand.as_ref().is_some_and(|errand| errand.fetch != Fetch::Backdrop);
                match launcher.page {
                    // The first press only stops what is being fetched.
                    _ if waiting => launcher.errand = None,
                    Some(Page::Menu) => launcher.page = None,
                    Some(Page::Title) | None => {}
                    Some(_) => {
                        launcher.then = None;
                        launcher.open(home);
                    }
                }
            }
            Ask::Seed(by) => {
                launcher.seed = launcher.seed.wrapping_add_signed(by);
                launcher.typed = None;
            }
            Ask::AnySeed => {
                launcher.seed = any_seed(launcher.seed);
                launcher.typed = None;
            }
            Ask::Start => launcher.fetch(Fetch::Making(launcher.seed)),
            Ask::Load(i) => {
                if let Some(path) = launcher.saves.get(i).map(|save| save.path.clone()) {
                    launcher.leave(Leaving::Load(path), sim, &mut exits);
                }
            }
            Ask::Delete(i) => {
                launcher.asking = Some(Asking::Delete(i));
                launcher.focus = None;
            }
            Ask::YesDelete(i) => {
                launcher.asking = None;
                if let Some(save) = launcher.saves.get(i).cloned() {
                    match std::fs::remove_file(&save.path) {
                        Ok(()) => launcher.say(format!("{} is deleted.", save.name)),
                        Err(why) => launcher.complain(format!("{} could not be deleted: {why}.", save.name)),
                    }
                    if launcher.file.as_ref() == Some(&save.path) {
                        // The game being played has no copy any more.
                        launcher.file = None;
                        launcher.kept.store(0, Ordering::Relaxed);
                    }
                    launcher.saves = saves::list(&launcher.folder);
                    launcher.from = launcher.from.min(launcher.saves.len().saturating_sub(1) / PER_PAGE * PER_PAGE);
                }
            }
            Ask::Turn(on) => {
                let to = if on { launcher.from + PER_PAGE } else { launcher.from.saturating_sub(PER_PAGE) };
                if to < launcher.saves.len() {
                    launcher.from = to;
                    launcher.asking = None;
                }
            }
            Ask::Menu => {
                if launcher.page.is_none() {
                    launcher.open(Page::Menu);
                }
            }
            Ask::Resume => launcher.page = None,
            Ask::Save => match launcher.file.clone() {
                Some(path) => {
                    launcher.save_to(path, sim, &rig);
                }
                None => launcher.ask_name(sim.land.terrain.seed()),
            },
            Ask::SaveAs => launcher.ask_name(sim.land.terrain.seed()),
            Ask::SaveNamed => launcher.save_named(false, sim, &rig, &mut exits),
            Ask::Replace => launcher.save_named(true, sim, &rig, &mut exits),
            Ask::ToTitle => launcher.leave(Leaving::Title, sim, &mut exits),
            Ask::SaveAndLeave => {
                if let Some(Asking::Leave(to)) = launcher.asking.take() {
                    match launcher.file.clone() {
                        Some(path) => {
                            if launcher.save_to(path, sim, &rig) {
                                launcher.go(to, sim, &mut exits);
                            }
                        }
                        None => {
                            launcher.ask_name(sim.land.terrain.seed());
                            launcher.then = Some(to);
                        }
                    }
                }
            }
            Ask::LeaveAnyway => {
                if let Some(Asking::Leave(to)) = launcher.asking.take() {
                    launcher.go(to, sim, &mut exits);
                }
            }
            Ask::No => {
                launcher.asking = None;
                launcher.focus = None;
            }
        }
    }
    while let Some(order) = launcher.orders.pop_front() {
        match order {
            Order::Save(name) if !launcher.at_title => match saves::tidy_name(&name) {
                Some(name) => {
                    launcher.save_to(saves::path_of(&launcher.folder, &name), sim, &rig);
                }
                None => warn!("--do: {name:?} cannot be the name of a saved game"),
            },
            Order::Save(_) => warn!("--do: there is no game to save on the title screen"),
            Order::Load(name) => {
                launcher.saves = saves::list(&launcher.folder);
                let found = launcher.saves.iter().find(|save| save.name.to_lowercase().starts_with(&name.to_lowercase()));
                match found.map(|save| save.path.clone()) {
                    Some(path) => launcher.fetch(Fetch::Loading(path)),
                    None => warn!("--do: no saved game begins {name:?} in {}", launcher.folder.display()),
                }
            }
        }
    }
}

/// A seed nobody chose, short enough to tell a friend.
fn any_seed(last: u32) -> u32 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    let mut rng = logistically_core::Rng::new(since.as_nanos() as u64 ^ u64::from(last));
    1 + rng.below(999_999) as u32
}

/// Keeps a map ready for the seed on show, and then for the ones either side of it.
fn survey(mut launcher: ResMut<Launcher>, mut images: ResMut<Assets<Image>>) {
    if launcher.page != Some(Page::NewGame) {
        launcher.groundwork = None;
        launcher.awaits_towns = false;
        return;
    }
    if launcher.errand.as_ref().is_some_and(|errand| errand.fetch != Fetch::Backdrop) {
        // A game is on its way, and every thread there is has work on it.
        return;
    }
    lay_groundwork(&mut launcher, &mut images);
    if launcher.survey.as_ref().is_some_and(|(_, job)| job.is_finished())
        && let Some((seed, job)) = launcher.survey.take()
    {
        // A map that cannot be drawn is still a seed that can be passed over.
        let (country, party) = job.join().unwrap_or_else(|_| {
            let country = Country {
                seed,
                facts: vec!["Its map could not be drawn.".into()],
                pixels: vec![40; country::SIDE * country::SIDE * 4].into(),
                heights: Arc::default(),
            };
            (country, Party::idle())
        });
        let picture = images.add(image(country::SIDE, country.pixels.to_vec()));
        launcher.countries.push_back(Shown { country, picture, towns: Towns::None, party: party.into() });
        if launcher.countries.len() > COUNTRIES {
            launcher.countries.pop_front();
        }
    }
    if launcher.survey.is_none() {
        let seed = launcher.seed;
        let wanted = [seed, seed.wrapping_add(1), seed.wrapping_sub(1)];
        let missing = wanted.into_iter().find(|seed| launcher.countries.iter().all(|shown| shown.country.seed != *seed));
        launcher.survey = missing.map(|seed| {
            // The surveyors to be seen on its picture are worked out along with it.
            let look = move || {
                let country = country::look_at(seed);
                let party = Party::of(&country.heights, &country.pixels, MAP);
                (country, party)
            };
            (seed, std::thread::spawn(look))
        });
    }
}

fn image(side: usize, pixels: Vec<u8>) -> Image {
    Image::new(
        Extent3d { width: side as u32, height: side as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Has the rivers, towns and provinces of the seed on show found, once the player has
/// stopped at it, and puts them in its picture.
fn lay_groundwork(launcher: &mut Launcher, images: &mut Assets<Image>) {
    let seed = launcher.seed;
    if launcher.since.0 != seed {
        launcher.since = (seed, Instant::now());
    }
    if launcher.groundwork.as_ref().is_some_and(|g| g.seed != seed) {
        launcher.groundwork = None;
    }
    let Some(shown) = launcher.countries.iter_mut().find(|shown| shown.country.seed == seed) else { return };
    if shown.is_whole() {
        return;
    }
    let Some(groundwork) = &launcher.groundwork else {
        if launcher.since.1.elapsed().as_secs_f32() >= STOPPED_AT {
            let relief = shown.country.pixels.clone();
            launcher.groundwork = Groundworks::begin(seed, START_YEAR, launcher.grain, move |ground| {
                portrait::paint(ground.view(), &relief, ground.home().as_ref(), MAP)
            });
        }
        return;
    };
    match groundwork.made() {
        Ok(portrait) => {
            info!("The towns of seed {seed} were found in {:.1} s", groundwork.began.elapsed().as_secs_f32());
            shown.picture = images.add(image(portrait.side, portrait.pixels));
            shown.towns = Towns::Found { names: portrait.names, facts: portrait.facts, has_home: portrait.has_home };
        }
        Err(TryRecvError::Empty) => {}
        Err(TryRecvError::Disconnected) => {
            warn!("The towns of seed {seed} could not be found");
            shown.towns = Towns::Failed;
            launcher.groundwork = None;
        }
    }
}

// ---- What a page holds ----------------------------------------------------------------

/// A piece of a page.
#[derive(Clone, PartialEq, Debug)]
enum Item {
    Text { words: String, face: Face, size: f32, colour: Color, justify: Justify },
    /// What a group of things is, with a hairline after it.
    Caption(String),
    /// The rule under the name of a page, and the one between two groups.
    DoubleRule,
    Hairline,
    /// A button, or one that cannot be pressed now if it has nothing to ask. A note goes
    /// under its label.
    Button { label: String, note: Option<String>, ask: Option<Ask>, cut: Cut },
    /// What can be typed, sunk into the page, as wide as said or as there is room for.
    Field { words: String, caret: bool, width: Option<f32> },
    /// Figures side by side, each under its caption.
    Ledger(Vec<(&'static str, String)>),
    Row(Vec<Item>),
    /// A row as wide as the page, shared out among what is in it.
    Share(Vec<Item>),
    /// Settings of one thing, joined together.
    Bed(Vec<Item>),
    /// Things at the two ends of a line.
    Ends(Vec<Item>, Vec<Item>),
    /// The same on a ground of its own, lit while Enter would load it.
    Entry { words: Vec<Item>, choices: Vec<Item>, load: Ask },
    /// Things under one another from the left, at least so tall.
    Column { items: Vec<Item>, gap: f32, least: f32 },
    /// Takes up the height left over in a column, so that what follows is at its foot.
    Spring,
    /// A picture of a country, with names on it, or with surveyors at work on it.
    Map { picture: Option<Handle<Image>>, names: Vec<(Rect, String, bool)>, party: Option<Outing> },
}

/// What a line of words is set in: see `theme.rs`.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Face {
    Words,
    Strong,
    Display,
    Aside,
}

/// How a button is cut.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Cut {
    /// To its words.
    Fit,
    /// To its share of the row it is in.
    Share,
    /// As wide as there is room for, with large words: the lines of a menu.
    Menu,
}

/// A whole page.
#[derive(Clone, PartialEq, Debug, Default)]
struct Sketch {
    /// The game's name over the page, and what goes in the corner.
    masthead: Option<Masthead>,
    corner: String,
    width: f32,
    items: Vec<Item>,
    /// What Enter presses at first. It is the button the page leads with.
    first: Option<Ask>,
}

/// The game's name is large on the title screen, and makes way for the pages behind it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Masthead {
    Full,
    Small,
}

// Sizes of type larger than a panel's own: the game's name, large and small, and what is
// said under it; the name of a page, and of a country to choose; the lines of a menu; and
// how far a country has got.
const MASTHEAD: f32 = 84.0;
const MASTHEAD_SMALL: f32 = 44.0;
const TAGLINE: f32 = 22.0;
/// How wide the emblem over the name is on the title screen.
const EMBLEM: f32 = 300.0;
const HEADING: f32 = 24.0;
const COUNTRY: f32 = 30.0;
const MENU_LINE: f32 = 17.0;
const STAGE: f32 = 17.0;

/// Room between the letters of the game's name, as a share of their height.
const MASTHEAD_SPACING: f32 = 0.05;

// How wide the pages are: a menu, a question, a list, and a new game's sheet.
const MENU_PAGE: f32 = 360.0;
const DIALOG_PAGE: f32 = 440.0;
const LIST_PAGE: f32 = 860.0;
const SHEET_PAGE: f32 = 980.0;
/// Room inside a page's edge, between its two lines, and between one thing and the next.
const PAGE_PAD: f32 = 22.0;
const PAGE_INSET: f32 = 4.0;
const PAGE_GAP: f32 = 10.0;
/// How wide the picture of a map is.
const MAP: f32 = 420.0;
/// How tall what is said beside it is: room for every fact, the longest on two lines, so
/// that the buttons at its foot stay where they are as the facts come in.
const SHEET_COLUMN: f32 = 470.0;
/// How tall a saved game's line is, and the room between two.
const ENTRY: f32 = 56.0;
const ENTRY_GAP: f32 = 6.0;
/// How wide the box for a seed is: the longest there is, and the caret.
const SEED_FIELD: f32 = 118.0;

fn set(face: Face, words: impl AsRef<str>, size: f32, colour: Color) -> Item {
    Item::Text { words: plain(words.as_ref()), face, size, colour, justify: Justify::Left }
}

fn text(words: impl AsRef<str>, size: f32, colour: Color) -> Item {
    set(Face::Words, words, size, colour)
}

/// Words in the middle of a page, however many lines they take.
fn centred(face: Face, words: impl AsRef<str>, size: f32, colour: Color) -> Item {
    Item::Text { words: plain(words.as_ref()), face, size, colour, justify: Justify::Center }
}

/// The name of a page, ruled off.
fn heading(words: impl AsRef<str>) -> [Item; 2] {
    [centred(Face::Display, words, HEADING, palette::BRASS_LIT), Item::DoubleRule]
}

fn cut(label: &str, ask: Option<Ask>, cut: Cut) -> Item {
    Item::Button { label: label.into(), note: None, ask, cut }
}

fn button(label: &str, ask: Ask) -> Item {
    cut(label, Some(ask), Cut::Fit)
}

fn shared(label: &str, ask: Ask) -> Item {
    cut(label, Some(ask), Cut::Share)
}

fn wide(label: &str, ask: Ask) -> Item {
    cut(label, Some(ask), Cut::Menu)
}

/// The line that says what came of the last thing asked, if anything did.
fn said(launcher: &Launcher) -> Option<Item> {
    let (words, bad) = launcher.said.as_ref()?;
    Some(centred(Face::Words, words, palette::SMALL, if *bad { palette::WARN } else { palette::GOOD }))
}

/// What is said while a world is being fetched.
fn waiting(launcher: &Launcher) -> Option<String> {
    match &launcher.errand.as_ref()?.fetch {
        Fetch::Backdrop => None,
        Fetch::Making(seed) => Some(format!("Laying out {}...", country::name_of(*seed))),
        Fetch::Loading(path) => Some(format!("Loading {}...", saves::name_of(path))),
    }
}

/// What a saved game's head tells, on one line.
fn header_words(header: &logistically_sim::SaveHeader) -> String {
    let month = MONTHS[(header.month.clamp(1, 12) - 1) as usize];
    let company = if header.company.is_empty() { String::new() } else { format!("{}  ·  ", header.company) };
    format!(
        "{company}{} {month} {}  ·  {}  ·  {:.1} km of track  ·  {} train{}",
        header.day,
        header.year,
        header.funds,
        header.track_km,
        thousands(header.trains as f64),
        if header.trains == 1 { "" } else { "s" },
    )
}

/// The same of the game being played, under captions.
fn ledger(header: &logistically_sim::SaveHeader) -> Item {
    let month = MONTHS[(header.month.clamp(1, 12) - 1) as usize];
    Item::Ledger(vec![
        ("Date", format!("{} {month} {}", header.day, header.year)),
        ("Cash", header.funds.to_string()),
        ("Track", format!("{:.1} km", header.track_km)),
        ("Trains", thousands(header.trains as f64)),
    ])
}

const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December",
];

/// The question about unsaved play, on whichever page it was raised.
fn leaving(launcher: &Launcher) -> Option<[Item; 2]> {
    let Some(Asking::Leave(to)) = &launcher.asking else {
        return None;
    };
    let what = match to {
        Leaving::Title => "going back to the title screen",
        Leaving::Quit => "quitting",
        Leaving::Load(_) => "loading another game",
    };
    let words = format!("This game has gone on since it was last saved. Save it before {what}?");
    Some([
        centred(Face::Words, words, palette::BODY, palette::WARN),
        Item::Row(vec![
            button("Save first", Ask::SaveAndLeave),
            button("Leave without saving", Ask::LeaveAnyway),
            button("Stay", Ask::No),
        ]),
    ])
}

fn page_of(page: Page, launcher: &Launcher, sim: &Sim, now: SystemTime) -> Sketch {
    let mut items = Vec::new();
    let mut sketch = Sketch { width: DIALOG_PAGE, ..default() };
    if launcher.at_title {
        sketch.masthead = Some(if page == Page::Title { Masthead::Full } else { Masthead::Small });
        sketch.corner = format!("Version {}  ·  Map seed {}", env!("CARGO_PKG_VERSION"), sim.land.terrain.seed());
    }
    if let Some(words) = waiting(launcher) {
        let stage = launcher.errand.as_ref().and_then(|errand| errand.watch.progress());
        let note = "A country takes about a minute: its rivers, its towns, who owns the land, and the roads between them.";
        items.extend([
            centred(Face::Display, words, HEADING, palette::BRASS_LIT),
            Item::Hairline,
            // The line is kept for the stage before there is one.
            centred(Face::Aside, stage.unwrap_or_else(|| " ".into()), STAGE, palette::PAPER),
            centred(Face::Words, note, palette::SMALL, palette::QUIET),
            Item::Hairline,
            button("Cancel", Ask::Back),
        ]);
        return Sketch { items, first: Some(Ask::Back), ..sketch };
    }
    match page {
        Page::Title => {
            sketch.width = MENU_PAGE;
            let newest = launcher.newest();
            let note = newest.map(|save| {
                let on = save.header.as_ref().map(|h| format!(", {} {}", MONTHS[(h.month.clamp(1, 12) - 1) as usize], h.year));
                plain(&format!("{}{}", save.name, on.unwrap_or_default()))
            });
            let why = match newest {
                Some(_) => None,
                None if launcher.saves.is_empty() => Some("There is no saved game yet"),
                None => Some("No saved game can be loaded"),
            };
            items.push(Item::Button { label: "Continue".into(), note, ask: newest.map(|_| Ask::Continue), cut: Cut::Menu });
            items.extend(why.map(|why| centred(Face::Words, why, palette::SMALL, palette::QUIET)));
            items.extend([
                wide("New Game", Ask::NewGame),
                Item::Hairline,
                wide("Load Saved Game", Ask::Saves),
                Item::Hairline,
                wide("Quit", Ask::Quit),
            ]);
            items.extend(said(launcher));
            sketch.first = Some(if newest.is_some() { Ask::Continue } else { Ask::NewGame });
        }
        Page::NewGame => {
            sketch.width = SHEET_PAGE;
            let homeless = matches!(launcher.country().map(|shown| &shown.towns), Some(Towns::Found { has_home: false, .. }));
            sketch.first = Some(if homeless { Ask::Seed(1) } else { Ask::Start });
            new_game(launcher, sim, homeless, &mut items);
        }
        Page::Saves => {
            sketch.width = LIST_PAGE;
            sketch.first = Some(Ask::Back);
            list(launcher, now, &mut items, &mut sketch.first);
        }
        Page::Menu => {
            let header = sim.save_header();
            let seed = sim.land.terrain.seed();
            items.extend(heading(country::name_of(seed)));
            if !header.company.is_empty() {
                items.push(centred(Face::Aside, &header.company, palette::BODY, palette::QUIET));
            }
            items.extend([ledger(&header), Item::Hairline]);
            if let Some(question) = leaving(launcher) {
                items.extend(question);
                sketch.first = Some(Ask::SaveAndLeave);
            } else {
                let own = match &launcher.file {
                    Some(path) => format!("Save goes to {}", saves::name_of(path)),
                    None => "Not saved under a name yet".into(),
                };
                items.extend([
                    wide("Back to the Game", Ask::Resume),
                    Item::Share(vec![wide("Save", Ask::Save), wide("Save As", Ask::SaveAs)]),
                    // What came of saving is said where it was asked for, in place of
                    // where it would go, so that nothing under it moves.
                    said(launcher).unwrap_or_else(|| centred(Face::Words, own, palette::SMALL, palette::QUIET)),
                    Item::Hairline,
                    wide("Load Saved Game", Ask::Saves),
                    Item::Hairline,
                    Item::Share(vec![shared("Title Screen", Ask::ToTitle), shared("Quit", Ask::Quit)]),
                ]);
                sketch.first = Some(Ask::Resume);
            }
        }
        Page::Name => {
            let asked = launcher.asking == Some(Asking::Replace);
            items.extend(heading("Save this game as"));
            items.push(Item::Field { words: launcher.name.clone(), caret: !asked, width: None });
            if asked {
                let words = "There is a saved game of that name already. Write over it?";
                items.extend([
                    centred(Face::Words, words, palette::BODY, palette::WARN),
                    Item::Row(vec![button("Yes, write over it", Ask::Replace), button("No", Ask::No)]),
                ]);
                sketch.first = Some(Ask::No);
            } else {
                items.extend(said(launcher));
                items.push(Item::Share(vec![wide("Save it", Ask::SaveNamed), button("Back", Ask::Back)]));
                sketch.first = Some(Ask::SaveNamed);
            }
        }
    }
    sketch.items = items;
    sketch
}

fn new_game(launcher: &Launcher, sim: &Sim, homeless: bool, items: &mut Vec<Item>) {
    let ready = launcher.country();
    let seed = launcher.typed.clone().unwrap_or_else(|| launcher.seed.to_string());
    let (month, day) = sim.rules.opening_day;
    let opening = format!("The game begins on {day} {} {START_YEAR}", MONTHS[(month.clamp(1, 12) - 1) as usize]);
    let fact = |words: &String| text(words, palette::BODY, palette::PAPER);
    let to_come = |words: &str| text(words, palette::BODY, palette::QUIET);
    let mut facts = Vec::new();
    match ready {
        Some(shown) => {
            facts.extend(shown.country.facts.iter().map(fact));
            match &shown.towns {
                Towns::Found { facts: more, .. } => facts.extend(more.iter().map(fact)),
                Towns::Failed => facts.push(to_come("Its towns could not be found.")),
                Towns::None => {
                    // Room is kept for what is to come, so that the buttons stay where they are.
                    let stage = match &launcher.groundwork {
                        Some(groundwork) => groundwork.words(),
                        // It would have begun by now, were others not still at work for
                        // seeds that were passed over.
                        None => (launcher.since.1.elapsed().as_secs_f32() >= STOPPED_AT)
                            .then(|| "Waiting on the survey of the last country...".into()),
                    };
                    facts.push(to_come(&stage.unwrap_or_else(|| "Its towns are to be found...".into())));
                    facts.extend((1..portrait::FACTS).map(|_| to_come(" ")));
                }
            }
        }
        None => facts.push(to_come("Surveying the country...")),
    }
    let mut column = vec![
        set(Face::Display, country::name_of(launcher.seed), COUNTRY, palette::BRASS_LIT),
        Item::DoubleRule,
        Item::Caption("Map seed".into()),
        Item::Row(vec![
            Item::Bed(vec![
                button("Previous", Ask::Seed(-1)),
                Item::Field { words: seed, caret: launcher.typed.is_some(), width: Some(SEED_FIELD) },
                button("Next", Ask::Seed(1)),
            ]),
            button("Random", Ask::AnySeed),
        ]),
        text("Type a number, or press the left and right arrows", palette::SMALL, palette::QUIET),
        Item::Caption("The country".into()),
        Item::Column { items: facts, gap: 3.0, least: 0.0 },
        // Choices to come (how hard, how much money, where to begin) go here, above the date.
        Item::Spring,
        Item::Hairline,
        text(opening, palette::BODY, palette::QUIET),
    ];
    column.extend(said(launcher));
    let start = cut("Start the Game", (!homeless).then_some(Ask::Start), Cut::Menu);
    column.push(Item::Share(vec![start, button("Back", Ask::Back)]));
    items.push(Item::Share(vec![
        Item::Map {
            picture: ready.map(|shown| shown.picture.clone()),
            names: match ready.map(|shown| &shown.towns) {
                Some(Towns::Found { names, .. }) => names.clone(),
                _ => Vec::new(),
            },
            // Something to watch until its towns are found.
            party: ready
                .filter(|shown| matches!(shown.towns, Towns::None) && shown.party.has_work())
                .map(|shown| Outing { party: shown.party.clone(), since: launcher.since.1 }),
        },
        Item::Column { items: column, gap: 8.0, least: SHEET_COLUMN },
    ]));
}

fn list(launcher: &Launcher, now: SystemTime, items: &mut Vec<Item>, first: &mut Option<Ask>) {
    items.extend(heading("Saved games"));
    if launcher.saves.is_empty() {
        items.extend([
            centred(Face::Aside, "There are none yet", STAGE, palette::PAPER),
            centred(Face::Words, "In a game, Esc opens the menu to save it.", palette::BODY, palette::QUIET),
        ]);
    }
    let mut entries = Vec::new();
    let shown = launcher.saves.iter().enumerate().skip(launcher.from).take(PER_PAGE);
    for (i, save) in shown {
        let (what, colour) = match &save.header {
            Ok(header) => (header_words(header), palette::QUIET),
            Err(why) => (why.clone(), palette::WARN),
        };
        let words = vec![
            Item::Row(vec![
                set(Face::Strong, &save.name, palette::BODY, palette::PAPER),
                text(saves::ago(save.when, now), palette::SMALL, palette::QUIET),
            ]),
            text(what, palette::SMALL, colour),
        ];
        let choices = if launcher.asking == Some(Asking::Delete(i)) {
            *first = Some(Ask::No);
            vec![text("Delete?", palette::BODY, palette::WARN),button("Yes", Ask::YesDelete(i)), button("No", Ask::No)]
        } else {
            let load = save.header.is_ok().then(|| button("Load", Ask::Load(i)));
            if load.is_some() && *first == Some(Ask::Back) {
                *first = Some(Ask::Load(i));
            }
            load.into_iter().chain([button("Delete", Ask::Delete(i))]).collect()
        };
        entries.push(Item::Entry { words, choices, load: Ask::Load(i) });
    }
    let paged = launcher.saves.len() > PER_PAGE;
    if !entries.is_empty() {
        // The last page is as tall as the others, so that the foot stays where it is.
        let least = if paged { PER_PAGE as f32 * (ENTRY + ENTRY_GAP) - ENTRY_GAP } else { 0.0 };
        items.push(Item::Column { items: entries, gap: ENTRY_GAP, least });
    }
    if let Some(question) = leaving(launcher) {
        items.extend(question);
        *first = Some(Ask::SaveAndLeave);
        return;
    }
    items.extend(said(launcher));
    let mut paging = Vec::new();
    if paged {
        let last = (launcher.from + PER_PAGE).min(launcher.saves.len());
        let place = format!("{} to {last} of {}", launcher.from + 1, launcher.saves.len());
        paging.extend([
            text(place, palette::SMALL, palette::QUIET),
            cut("Newer", (launcher.from > 0).then_some(Ask::Turn(false)), Cut::Fit),
            cut("Older", (last < launcher.saves.len()).then_some(Ask::Turn(true)), Cut::Fit),
        ]);
    }
    items.extend([Item::Hairline, Item::Ends(vec![button("Back", Ask::Back)], paging)]);
}

// ---- Drawing it -----------------------------------------------------------------------

/// A button that the arrows can come to.
#[derive(Component, Clone, Copy)]
struct Choice(Ask);

/// A saved game's line, lit while Enter would do this to it.
#[derive(Component, Clone, Copy)]
struct Line(Ask);

/// Builds the page when what it should hold has changed.
fn show(
    mut commands: Commands,
    mut launcher: ResMut<Launcher>,
    sim: Res<Sim>,
    art: Res<theme::Art>,
    root: Single<(Entity, &mut Node, &mut BackgroundColor), With<Root>>,
    mut drawn: Local<Option<Sketch>>,
) {
    let wanted = launcher.page.map(|page| page_of(page, &launcher, &sim, SystemTime::now()));
    if *drawn == wanted {
        return;
    }
    let (root, mut node, mut back) = root.into_inner();
    commands.entity(root).despawn_children();
    node.display = if wanted.is_some() { Display::Flex } else { Display::None };
    back.0 = if launcher.at_title { Color::NONE } else { Color::srgba(0.0, 0.0, 0.0, 0.6) };
    let mut choices = Vec::new();
    if let Some(sketch) = &wanted {
        build(&mut commands, root, sketch, &art, &mut choices);
        if launcher.focus.is_none_or(|focus| !choices.contains(&focus)) {
            launcher.focus = sketch.first.filter(|first| choices.contains(first)).or(choices.first().copied());
        }
    }
    launcher.choices = choices;
    *drawn = wanted;
}

fn build(commands: &mut Commands, root: Entity, sketch: &Sketch, art: &theme::Art, choices: &mut Vec<Ask>) {
    if let Some(size) = sketch.masthead {
        masthead(commands, root, size, art);
        commands.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(16),
                bottom: px(16),
                padding: UiRect::axes(px(8), px(2)),
                border_radius: BorderRadius::all(px(theme::CORNER)),
                ..default()
            },
            BackgroundColor(palette::LABEL.with_alpha(0.5)),
            children![(Text::new(&sketch.corner), theme::words(palette::TINY), TextColor(palette::QUIET))],
            ChildOf(root),
        ));
    }
    // Over a game the names of places would show through it, behind its own words.
    let shade = if sketch.masthead.is_some() { 0.97 } else { 1.0 };
    let edge = theme::panel_node(Node { width: px(sketch.width), flex_shrink: 0.0, ..default() });
    let edge = Node { padding: UiRect::all(px(PAGE_INSET)), ..edge };
    let edge = commands.spawn((edge, theme::panel(), ChildOf(root))).insert(BackgroundColor(palette::SOLID.with_alpha(shade))).id();
    // A second line inside the edge, as on a share certificate.
    let page = Node {
        width: percent(100),
        padding: UiRect::all(px(PAGE_PAD)),
        border: UiRect::all(px(theme::EDGE)),
        border_radius: BorderRadius::all(px(theme::CORNER)),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        row_gap: px(PAGE_GAP),
        ..default()
    };
    let page = commands.spawn((page, BorderColor::all(palette::BRASS.with_alpha(0.55)), ChildOf(edge))).id();
    // Going back is never what a page leads with, though Enter may do it.
    let lead = sketch.first.filter(|first| *first != Ask::Back);
    for item in &sketch.items {
        put(commands, page, item, lead, choices);
    }
}

/// The game's name between brass rules, and on the title screen the emblem over it and
/// what it is about under it. Without the emblem's picture the name stands alone.
fn masthead(commands: &mut Commands, root: Entity, size: Masthead, art: &theme::Art) {
    let (height, below) = match size {
        Masthead::Full => (MASTHEAD, 26.0),
        Masthead::Small => (MASTHEAD_SMALL, 14.0),
    };
    let rule = |node: Node| {
        // Dark along its foot, or it would be lost against a pale sky.
        let shadow = BoxShadow::new(Color::srgba(0.0, 0.0, 0.0, 0.55), px(0), px(1), px(0), px(4));
        (Node { height: px(2), ..node }, BackgroundColor(palette::BRASS), shadow, Pickable::IGNORE)
    };
    let column = Node {
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        row_gap: px(height * 0.06),
        margin: UiRect::bottom(px(below)),
        flex_shrink: 0.0,
        ..default()
    };
    let column = commands.spawn((column, Pickable::IGNORE, ChildOf(root))).id();
    if let Some(emblem) = art.emblem(EMBLEM).filter(|_| size == Masthead::Full) {
        commands.spawn((emblem, ChildOf(column)));
    }
    commands.spawn((rule(Node { width: percent(100), ..default() }), ChildOf(column)));
    let spacing = height * MASTHEAD_SPACING;
    // Room is left after the last letter as after the others, and as much goes before the first.
    let name = Node { padding: UiRect::left(px(spacing)), ..default() };
    let name = commands.spawn((name, Pickable::IGNORE, ChildOf(column))).id();
    let set = |colour: Color| {
        let letters = (Text::new("LOGISTICALLY"), theme::poster(height), LetterSpacing::Px(spacing));
        (letters, TextColor(colour), TextLayout::no_wrap(), Pickable::IGNORE)
    };
    soften(height * 0.05, |at, colour| {
        let node = Node { position_type: PositionType::Absolute, left: px(spacing + at.x), top: px(at.y), ..default() };
        commands.spawn((set(colour), node, ChildOf(name)));
    });
    commands.spawn((set(palette::PAPER), ChildOf(name)));
    if size == Masthead::Small {
        commands.spawn((rule(Node { width: percent(100), ..default() }), ChildOf(column)));
        return;
    }
    let foot = Node { width: percent(100), column_gap: px(16), align_items: AlignItems::Center, ..default() };
    let foot = commands.spawn((foot, Pickable::IGNORE, ChildOf(column))).id();
    let side = Node { flex_grow: 1.0, flex_basis: px(0), ..default() };
    commands.spawn((rule(side.clone()), ChildOf(foot)));
    let tagline = commands.spawn((Node::default(), Pickable::IGNORE, ChildOf(foot))).id();
    let set = |colour: Color| {
        let words = (Text::new("A railway company, and the country it opens up"), theme::aside(TAGLINE));
        (words, TextColor(colour), TextLayout::no_wrap(), Pickable::IGNORE)
    };
    soften(1.5, |at, colour| {
        let node = Node { position_type: PositionType::Absolute, left: px(at.x), top: px(at.y), ..default() };
        commands.spawn((set(colour), node, ChildOf(tagline)));
    });
    commands.spawn((set(palette::PAPER), ChildOf(tagline)));
    commands.spawn((rule(side), ChildOf(foot)));
}

/// Lays the soft shadow under words that stand over the open country. The engine's own
/// shadow has a hard edge, so this is many faint copies of the words, a little apart.
fn soften(reach: f32, mut lay: impl FnMut(Vec2, Color)) {
    for (out, faint) in [(1.0, 0.07), (0.5, 0.12)] {
        for turn in 0..8 {
            let round = Vec2::from_angle(std::f32::consts::TAU * turn as f32 / 8.0);
            lay((round * out + Vec2::Y * 0.5) * reach, Color::srgba(0.0, 0.0, 0.0, faint));
        }
    }
}

fn put(commands: &mut Commands, into: Entity, item: &Item, lead: Option<Ask>, choices: &mut Vec<Ask>) {
    let mut fill = |commands: &mut Commands, node: Entity, items: &[Item]| {
        items.iter().for_each(|item| put(commands, node, item, lead, choices));
    };
    // Groups and their rules take the whole width there is.
    let across = Node { width: percent(100), align_items: AlignItems::Center, ..default() };
    match item {
        Item::Text { words, face, size, colour, justify } => {
            let font = match face {
                Face::Words => theme::words(*size),
                Face::Strong => theme::strong(*size),
                Face::Display => theme::display(*size),
                Face::Aside => theme::aside(*size),
            };
            commands.spawn((Text::new(words), font, TextColor(*colour), TextLayout::justify(*justify), ChildOf(into)));
        }
        Item::Caption(words) => {
            let line = commands.spawn((Node { column_gap: px(10), margin: UiRect::top(px(6)), ..across }, ChildOf(into))).id();
            commands.spawn((theme::caption(words), ChildOf(line)));
            commands.spawn((theme::hairline(), ChildOf(line)));
        }
        Item::DoubleRule => {
            commands.spawn((theme::double_rule(), ChildOf(into)));
        }
        Item::Hairline => {
            let line = Node { margin: UiRect::vertical(px(4)), ..across };
            commands.spawn((line, ChildOf(into), children![theme::hairline()]));
        }
        Item::Button { label, note, ask, cut } => {
            let (width, down, font) = match cut {
                Cut::Fit => (auto(), 5.0, theme::words(palette::BODY)),
                Cut::Share => (percent(100), 5.0, theme::words(palette::BODY)),
                Cut::Menu => (percent(100), 8.0, theme::display(MENU_LINE)),
            };
            let node = Node {
                width,
                flex_direction: FlexDirection::Column,
                // One as wide as its row gives way to those beside it.
                flex_shrink: if *cut == Cut::Fit { 0.0 } else { 1.0 },
                ..theme::button_node(14.0, down)
            };
            let knob = Knob { lead: ask.is_some() && *ask == lead, chosen: false };
            // Dark words on brass look thinner than pale ones on green, so they are cut heavier.
            let font = if knob.lead { font.with_font_weight(FontWeight::BOLD) } else { font };
            let ink = TextColor(knob.ink(ask.is_none()));
            let mut button = commands.spawn((node, knob.dress(ask.is_none()), ChildOf(into)));
            if let Some(ask) = ask {
                choices.push(*ask);
                button.insert((Outline::new(px(2), px(2), Color::NONE), Press(Act::Launcher(*ask)), Choice(*ask)));
            }
            // The label comes first: a script finds the button by it.
            button.with_child((Text::new(label), font, ink, TextLayout::no_wrap(), Pickable::IGNORE));
            if let Some(note) = note {
                button.with_child((Text::new(note), theme::words(palette::SMALL), ink, TextLayout::no_wrap(), Pickable::IGNORE));
            }
        }
        Item::Field { words, caret, width } => {
            let node = Node {
                width: width.map_or(percent(100), px),
                min_height: px(palette::BODY * 2.0),
                padding: UiRect::axes(px(10), px(4)),
                border: UiRect::all(px(theme::EDGE)),
                border_radius: BorderRadius::all(px(theme::CORNER)),
                align_items: AlignItems::Center,
                column_gap: px(1),
                overflow: Overflow::clip(),
                flex_shrink: 0.0,
                ..default()
            };
            let field = commands.spawn((node, BackgroundColor(palette::WELL), BorderColor::all(palette::EDGE), ChildOf(into))).id();
            let words = (Text::new(words), theme::strong(palette::BODY), TextColor(palette::PAPER), TextLayout::no_wrap());
            commands.spawn((words, ChildOf(field)));
            if *caret {
                let node = Node { width: px(2), height: px(palette::BODY * 1.2), flex_shrink: 0.0, ..default() };
                commands.spawn((node, BackgroundColor(palette::BRASS_LIT), ChildOf(field)));
            }
        }
        Item::Ledger(figures) => {
            let line = Node { justify_content: JustifyContent::SpaceBetween, ..across };
            let line = commands.spawn((line, ChildOf(into))).id();
            for (name, figure) in figures {
                let node = Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, ..default() };
                let figure = (Text::new(figure), theme::strong(palette::BODY), TextColor(palette::PAPER), TextLayout::no_wrap());
                commands.spawn((node, ChildOf(line), children![theme::caption(name), figure]));
            }
        }
        Item::Row(items) => {
            let row = Node { column_gap: px(10), align_items: AlignItems::Center, ..default() };
            let row = commands.spawn((row, ChildOf(into))).id();
            fill(commands, row, items);
        }
        Item::Share(items) => {
            let row = Node { column_gap: px(10), align_items: AlignItems::Stretch, ..across };
            let row = commands.spawn((row, ChildOf(into))).id();
            fill(commands, row, items);
        }
        Item::Bed(items) => {
            let bed = commands.spawn((theme::bed(), ChildOf(into))).id();
            fill(commands, bed, items);
        }
        Item::Ends(left, right) => {
            let line = Node { justify_content: JustifyContent::SpaceBetween, ..across };
            let line = commands.spawn((line, ChildOf(into))).id();
            for items in [left, right] {
                let end = Node { column_gap: px(10), align_items: AlignItems::Center, ..default() };
                let end = commands.spawn((end, ChildOf(line))).id();
                fill(commands, end, items);
            }
        }
        Item::Entry { words, choices, load } => {
            let line = Node {
                min_height: px(ENTRY),
                padding: UiRect::axes(px(12), px(6)),
                column_gap: px(16),
                justify_content: JustifyContent::SpaceBetween,
                border: UiRect::all(px(theme::EDGE)),
                border_radius: BorderRadius::all(px(theme::CORNER)),
                ..across
            };
            let line = commands
                .spawn((line, BackgroundColor(palette::WELL), BorderColor::all(palette::RULE), Line(*load), ChildOf(into)))
                .id();
            let left = Node { flex_direction: FlexDirection::Column, flex_shrink: 1.0, row_gap: px(2), ..default() };
            let left = commands.spawn((left, ChildOf(line))).id();
            let right = Node { column_gap: px(8), align_items: AlignItems::Center, flex_shrink: 0.0, ..default() };
            let right = commands.spawn((right, ChildOf(line))).id();
            fill(commands, left, words);
            fill(commands, right, choices);
        }
        Item::Column { items, gap, least } => {
            let node = Node {
                width: percent(100),
                min_width: px(0),
                min_height: px(*least),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FlexStart,
                row_gap: px(*gap),
                ..default()
            };
            let column = commands.spawn((node, ChildOf(into))).id();
            fill(commands, column, items);
        }
        Item::Spring => {
            commands.spawn((Node { flex_grow: 1.0, ..default() }, ChildOf(into)));
        }
        Item::Map { picture, names, party } => {
            // Framed, with a mount between the picture and the brass.
            let frame = Node {
                padding: UiRect::all(px(4)),
                border: UiRect::all(px(theme::EDGE)),
                margin: UiRect::right(px(14)),
                align_self: AlignSelf::Center,
                flex_shrink: 0.0,
                ..default()
            };
            let frame = commands.spawn((frame, BackgroundColor(palette::WELL), BorderColor::all(palette::BRASS), ChildOf(into))).id();
            let node = Node { width: px(MAP), height: px(MAP), flex_shrink: 0.0, ..default() };
            let mut map = commands.spawn((node, BackgroundColor(Color::srgb(0.13, 0.17, 0.20)), ChildOf(frame)));
            if let Some(picture) = picture {
                map.insert(ImageNode::new(picture.clone()));
                if let Some(party) = party {
                    map.insert(surveying::AtWork::new(party.clone()));
                }
            }
            let map = map.id();
            for (spot, name, province) in names {
                let colour = if *province { palette::DRAFT } else { palette::PAPER };
                crate::map::write_name(commands, map, *spot, name.clone(), colour);
            }
        }
    }
}

/// Rings the button Enter would press, and lights the saved game it would load. The
/// pointer moves it as the arrows do.
fn mark(
    mut launcher: ResMut<Launcher>,
    pointed: Query<(&Hovered, &Choice), Changed<Hovered>>,
    mut buttons: Query<(&Choice, &mut Outline)>,
    mut lines: Query<(&Line, &mut BackgroundColor)>,
) {
    for (hovered, Choice(ask)) in &pointed {
        if hovered.get() {
            launcher.focus = Some(*ask);
        }
    }
    for (Choice(ask), mut outline) in &mut buttons {
        let colour = if launcher.focus == Some(*ask) { palette::BRASS_LIT } else { Color::NONE };
        if outline.color != colour {
            outline.color = colour;
        }
    }
    for (Line(ask), mut ground) in &mut lines {
        let colour = if launcher.focus == Some(*ask) { palette::CHOSEN } else { palette::WELL };
        if ground.0 != colour {
            ground.0 = colour;
        }
    }
}

// ---- Behind the title -----------------------------------------------------------------

/// A panel hidden for as long as the title screen is up, and how it was before.
#[derive(Component)]
struct Hushed(Visibility);

/// Hides everything of the game's interface while the world is only a backdrop: every
/// panel whoever made it, captions, and lines drawn over the ground.
fn veil(
    mut commands: Commands,
    launcher: Res<Launcher>,
    mut veiled: ResMut<Veiled>,
    mut gizmos: ResMut<GizmoConfigStore>,
    mut panels: Query<
        (Entity, &mut Visibility, Option<&Hushed>),
        (With<Node>, Without<ChildOf>, Without<Root>, Without<crate::ui::Pin>),
    >,
) {
    let title = launcher.at_title;
    if veiled.0 != title {
        veiled.0 = title;
        gizmos.config_mut::<DefaultGizmoConfigGroup>().0.enabled = !title;
    }
    for (panel, mut visibility, hushed) in &mut panels {
        match (title, hushed) {
            (true, None) => {
                commands.entity(panel).insert(Hushed(*visibility));
                *visibility = Visibility::Hidden;
            }
            (false, Some(Hushed(was))) => {
                *visibility = *was;
                commands.entity(panel).remove::<Hushed>();
            }
            _ => {}
        }
    }
}

/// Carries the camera slowly round the country behind the title screen.
fn drift(time: Res<Time>, launcher: Res<Launcher>, sim: Res<Sim>, mut rig: ResMut<Rig>) {
    if !launcher.at_title {
        return;
    }
    let now = time.elapsed_secs();
    let home = sim.land.home;
    rig.yaw = (35.0 + now * BACKDROP_TURN).to_radians();
    // The company's yard stays to the right of the menu, nearer and farther by turns.
    let left = Quat::from_rotation_y(rig.yaw) * Vec3::NEG_X;
    let aside = ASIDE + (now * WANDER_RATE).sin() * WANDER;
    rig.focus.x = home.x + f64::from(left.x * aside);
    rig.focus.z = home.y + f64::from(left.z * aside);
    rig.distance = BACKDROP_VIEW.0;
    rig.pitch = BACKDROP_VIEW.1.to_radians();
}

// ---- Autosaves ------------------------------------------------------------------------

/// Saves the game by itself at the turn of each month.
fn turn_of_month(time: Res<Time>, mut launcher: ResMut<Launcher>, sim: Res<Sim>, rig: Res<Rig>, mut tool: ResMut<Tool>) {
    if launcher.at_title {
        return;
    }
    let date = sim.calendar().date(sim.now());
    let month = Some((date.year, date.month));
    if launcher.month == month {
        return;
    }
    launcher.month = month;
    if let Err(why) = launcher.autosave(&sim, &rig) {
        warn!("Autosave: {why}");
        // Once is enough to be told it is not working.
        if !std::mem::replace(&mut launcher.told_autosave_failed, true) {
            tool.say(format!("The game could not save itself at the turn of the month. {why}"), time.elapsed_secs());
        }
    }
}

/// Saves the game by itself on quitting, if it has gone on since it was last saved.
fn on_exit(mut exits: MessageReader<AppExit>, mut launcher: ResMut<Launcher>, mut sim: ResMut<Sim>, rig: Option<Res<Rig>>) {
    if exits.read().next().is_none() {
        return;
    }
    sim.last_wish = None;
    if let Some(rig) = rig
        && launcher.unsaved(&sim)
        && let Err(why) = launcher.autosave(&sim, &rig)
    {
        warn!("Autosave on quitting: {why}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn launcher() -> Launcher {
        let launch = crate::parse_args(["--menu", "--saves", "nowhere-at-all"].into_iter().map(str::to_owned)).unwrap();
        let mut launcher = Launcher::new(&launch);
        launcher.at_title = true;
        launcher.open(Page::Title);
        launcher
    }

    fn listed(name: &str, header: Result<logistically_sim::SaveHeader, String>) -> Listed {
        Listed { name: name.into(), path: PathBuf::from(name), when: SystemTime::UNIX_EPOCH, header }
    }

    /// Every button on a page that can be pressed, and the words that are not buttons.
    fn read(items: &[Item], asks: &mut Vec<Ask>, words: &mut String) {
        for item in items {
            match item {
                Item::Text { words: text, .. } | Item::Field { words: text, .. } => *words += &format!("{text}\n"),
                Item::Button { ask, note, .. } => {
                    asks.extend(ask);
                    *words += &format!("{}\n", note.as_deref().unwrap_or_default());
                }
                Item::Row(items) | Item::Share(items) | Item::Bed(items) | Item::Column { items, .. } => read(items, asks, words),
                Item::Ends(left, right) | Item::Entry { words: left, choices: right, .. } => {
                    read(left, asks, words);
                    read(right, asks, words);
                }
                Item::Caption(text) => *words += &format!("{text}\n"),
                Item::Ledger(figures) => figures.iter().for_each(|(name, figure)| *words += &format!("{name} {figure}\n")),
                Item::DoubleRule | Item::Hairline | Item::Spring | Item::Map { .. } => {}
            }
        }
    }

    fn page(page: Page, launcher: &Launcher, sim: &Sim) -> (Vec<Ask>, String) {
        let sketch = page_of(page, launcher, sim, SystemTime::UNIX_EPOCH + Duration::from_secs(7200));
        let (mut asks, mut words) = (Vec::new(), String::new());
        read(&sketch.items, &mut asks, &mut words);
        assert!(sketch.first.is_none_or(|first| asks.contains(&first)), "Enter presses something that is there");
        (asks, words)
    }

    #[test]
    fn a_seed_can_be_typed_and_rubbed_out() {
        let mut launcher = launcher();
        launcher.seed = 1870;
        launcher.type_seed("4x2", 0);
        assert_eq!((launcher.seed, launcher.typed.as_deref()), (42, Some("42")), "typing begins another number");
        launcher.type_seed("", 1);
        assert_eq!(launcher.seed, 4);
        launcher.type_seed("294967295", 0);
        assert_eq!(launcher.seed, u32::MAX);
        launcher.type_seed("9", 0);
        assert_eq!(launcher.seed, u32::MAX, "no further than a seed goes");
    }

    #[test]
    fn continue_waits_for_a_game_that_can_be_loaded() {
        let sim = Sim::new(Simulation::new(1870, START_YEAR), Speed::Paused);
        let mut launcher = launcher();
        let (asks, words) = page(Page::Title, &launcher, &sim);
        assert!(!asks.contains(&Ask::Continue) && words.contains("There is no saved game yet"));
        launcher.saves = vec![listed("Broken", Err("It is damaged.".into())), listed("Whole", Ok(sim.save_header()))];
        let (asks, words) = page(Page::Title, &launcher, &sim);
        assert!(asks.contains(&Ask::Continue) && words.contains("Whole"));
        let (asks, words) = page(Page::Saves, &launcher, &sim);
        assert!(asks.contains(&Ask::Load(1)) && !asks.contains(&Ask::Load(0)) && asks.contains(&Ask::Delete(0)));
        assert!(words.contains("It is damaged.") && words.contains("2 hours ago"));
    }

    #[test]
    fn unsaved_play_is_noticed_though_the_clock_stands() {
        let mut sim = Sim::new(Simulation::new(1870, START_YEAR), Speed::Paused);
        let mut launcher = launcher();
        launcher.autosaves = false;
        take_up(&mut launcher, &mut sim);
        assert!(!launcher.unsaved(&sim));
        let from = sim.land.anchors()[0];
        let target = from.position + bevy::math::DVec2::from_angle(from.heading) * 400.0;
        let proposal = sim.land.propose(from.anchor, target, 0.0).unwrap();
        assert!(sim.land.plan_proposal(None, &proposal).is_some());
        assert!(launcher.unsaved(&sim));
        launcher.asking = Some(Asking::Leave(Leaving::Quit));
        let (asks, _) = page(Page::Menu, &launcher, &sim);
        assert_eq!(asks, [Ask::SaveAndLeave, Ask::LeaveAnyway, Ask::No]);
    }

    #[test]
    fn a_game_let_go_of_without_warning_has_its_last_wish() {
        let told = Arc::new(AtomicU64::new(0));
        let mut sim = Sim::new(Simulation::new(1870, START_YEAR), Speed::Paused);
        let heard = told.clone();
        sim.last_wish = Some(Box::new(move |game| heard.store(state_of(game), Ordering::Relaxed)));
        let state = state_of(&sim);
        drop(sim);
        assert_eq!(told.load(Ordering::Relaxed), state);
    }
}
