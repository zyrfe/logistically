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
    map::portrait::{self, Portrait},
    origin::Pose,
    palette, saves,
    saves::{Listed, View},
    sim::{self, Sim, Speed},
    tool::{Mode, Tool, thousands},
    ui::{Act, Press, Veiled, plain},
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
    survey: Option<(u32, JoinHandle<Country>)>,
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
            .add_systems(Update, (act, survey, show, mark).chain().after(sim::tick))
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
        let country = job.join().unwrap_or_else(|_| Country {
            seed,
            facts: vec!["Its map could not be drawn.".into()],
            pixels: vec![40; country::SIDE * country::SIDE * 4].into(),
        });
        let picture = images.add(image(country::SIDE, country.pixels.to_vec()));
        launcher.countries.push_back(Shown { country, picture, towns: Towns::None });
        if launcher.countries.len() > COUNTRIES {
            launcher.countries.pop_front();
        }
    }
    if launcher.survey.is_none() {
        let seed = launcher.seed;
        let wanted = [seed, seed.wrapping_add(1), seed.wrapping_sub(1)];
        let missing = wanted.into_iter().find(|seed| launcher.countries.iter().all(|shown| shown.country.seed != *seed));
        launcher.survey = missing.map(|seed| (seed, std::thread::spawn(move || country::look_at(seed))));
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
    Text { words: String, size: f32, colour: Color },
    /// A button, or one that cannot be pressed now if it has nothing to ask.
    Button { label: String, ask: Option<Ask>, width: Option<f32> },
    /// What is being typed, in a box.
    Field { words: String, width: f32 },
    Row(Vec<Item>),
    /// Things at the two ends of a line, with a ruled ground.
    Entry(Vec<Item>, Vec<Item>),
    Column { items: Vec<Item>, width: Option<f32>, gap: f32 },
    /// A picture of a country, with names on it.
    Map { picture: Option<Handle<Image>>, names: Vec<(Rect, String, bool)> },
}

/// A whole page.
#[derive(Clone, PartialEq, Debug, Default)]
struct Sketch {
    /// The game's name over the page, and what goes in the corner.
    title: bool,
    corner: String,
    width: f32,
    items: Vec<Item>,
    /// What Enter presses at first.
    first: Option<Ask>,
}

const BIG: f32 = 22.0;
const BODY: f32 = 15.0;
const SMALL: f32 = 13.0;
/// How wide the buttons of a menu are, and the picture of a map.
const MENU_BUTTON: f32 = 280.0;
const MAP: f32 = 420.0;

fn text(words: impl AsRef<str>, size: f32, colour: Color) -> Item {
    Item::Text { words: plain(words.as_ref()), size, colour }
}

fn button(label: &str, ask: Ask) -> Item {
    Item::Button { label: label.into(), ask: Some(ask), width: None }
}

fn wide(label: &str, ask: Option<Ask>) -> Item {
    Item::Button { label: label.into(), ask, width: Some(MENU_BUTTON) }
}

/// The line that says what came of the last thing asked, if anything did.
fn said(launcher: &Launcher) -> Option<Item> {
    let (words, bad) = launcher.said.as_ref()?;
    Some(text(words, SMALL, if *bad { palette::WARN } else { palette::LEVEL }))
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
    let company = if header.company.is_empty() { String::new() } else { format!("{}   ", header.company) };
    format!(
        "{company}{} {month} {}   {}   {:.1} km of track   {} train{}",
        header.day,
        header.year,
        header.funds,
        header.track_km,
        thousands(header.trains as f64),
        if header.trains == 1 { "" } else { "s" },
    )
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
        text(words, BODY, palette::WARN),
        Item::Row(vec![
            button("Save first", Ask::SaveAndLeave),
            button("Leave without saving", Ask::LeaveAnyway),
            button("Stay", Ask::No),
        ]),
    ])
}

fn page_of(page: Page, launcher: &Launcher, sim: &Sim, now: SystemTime) -> Sketch {
    let mut items = Vec::new();
    let mut sketch = Sketch { title: launcher.at_title, width: 360.0, ..default() };
    if launcher.at_title {
        sketch.corner = format!("Version {}   Map seed {}", env!("CARGO_PKG_VERSION"), sim.land.terrain.seed());
    }
    if let Some(words) = waiting(launcher) {
        sketch.width = 470.0;
        let stage = launcher.errand.as_ref().and_then(|errand| errand.watch.progress());
        items.extend([
            text(words, BIG, palette::PAPER),
            text(stage.unwrap_or_else(|| " ".into()), BODY, palette::PAPER),
            text("A country takes about a minute: its rivers, its towns, who owns the land, and the roads between them", SMALL, palette::QUIET),
            button("Cancel", Ask::Back),
        ]);
        return Sketch { items, first: Some(Ask::Back), ..sketch };
    }
    match page {
        Page::Title => {
            let newest = launcher.newest();
            items.extend([
                wide("New Game", Some(Ask::NewGame)),
                wide("Continue", newest.map(|_| Ask::Continue)),
                match newest {
                    Some(save) => {
                        let on = save.header.as_ref().map(|h| format!(", {} {}", MONTHS[(h.month.clamp(1, 12) - 1) as usize], h.year));
                        text(format!("{}{}", save.name, on.unwrap_or_default()), SMALL, palette::QUIET)
                    }
                    None if launcher.saves.is_empty() => text("There is no saved game yet", SMALL, palette::QUIET),
                    None => text("No saved game can be loaded", SMALL, palette::QUIET),
                },
                wide("Load Saved Game", Some(Ask::Saves)),
                wide("Quit", Some(Ask::Quit)),
            ]);
            items.extend(said(launcher));
            sketch.first = Some(if newest.is_some() { Ask::Continue } else { Ask::NewGame });
        }
        Page::NewGame => {
            sketch.width = 940.0;
            let homeless = matches!(launcher.country().map(|shown| &shown.towns), Some(Towns::Found { has_home: false, .. }));
            sketch.first = Some(if homeless { Ask::Seed(1) } else { Ask::Start });
            new_game(launcher, sim, homeless, &mut items);
        }
        Page::Saves => {
            sketch.width = 880.0;
            sketch.first = Some(Ask::Back);
            list(launcher, now, &mut items, &mut sketch.first);
        }
        Page::Menu => {
            let header = sim.save_header();
            let seed = sim.land.terrain.seed();
            items.extend([
                text(country::name_of(seed), BIG, palette::PAPER),
                text(header_words(&header), SMALL, palette::QUIET),
            ]);
            sketch.width = 470.0;
            if let Some(question) = leaving(launcher) {
                items.extend(question);
                sketch.first = Some(Ask::SaveAndLeave);
            } else {
                let own = match &launcher.file {
                    Some(path) => format!("Save goes to {}", saves::name_of(path)),
                    None => "Not saved under a name yet".into(),
                };
                items.extend([
                    wide("Back to the Game", Some(Ask::Resume)),
                    wide("Save", Some(Ask::Save)),
                    text(own, SMALL, palette::QUIET),
                    wide("Save As", Some(Ask::SaveAs)),
                    wide("Load Saved Game", Some(Ask::Saves)),
                    wide("Title Screen", Some(Ask::ToTitle)),
                    wide("Quit", Some(Ask::Quit)),
                ]);
                items.extend(said(launcher));
                sketch.first = Some(Ask::Resume);
            }
        }
        Page::Name => {
            sketch.width = 470.0;
            items.extend([
                text("Save this game as", BIG, palette::PAPER),
                Item::Field { words: format!("{}_", launcher.name), width: 400.0 },
            ]);
            if launcher.asking == Some(Asking::Replace) {
                items.extend([
                    text("There is a saved game of that name already. Write over it?", BODY, palette::WARN),
                    Item::Row(vec![button("Yes, write over it", Ask::Replace), button("No", Ask::No)]),
                ]);
                sketch.first = Some(Ask::No);
            } else {
                items.extend(said(launcher));
                items.push(Item::Row(vec![button("Save it", Ask::SaveNamed), button("Back", Ask::Back)]));
                sketch.first = Some(Ask::SaveNamed);
            }
        }
    }
    sketch.items = items;
    sketch
}

fn new_game(launcher: &Launcher, sim: &Sim, homeless: bool, items: &mut Vec<Item>) {
    let ready = launcher.country();
    let seed = launcher.typed.as_ref().map_or_else(|| launcher.seed.to_string(), |typed| format!("{typed}_"));
    let (month, day) = sim.rules.opening_day;
    let opening = format!("The game begins on {day} {} {START_YEAR}", MONTHS[(month.clamp(1, 12) - 1) as usize]);
    let mut column = vec![
        text(country::name_of(launcher.seed), 28.0, palette::PAPER),
        text("Map seed", SMALL, palette::QUIET),
        Item::Row(vec![
            button("Previous", Ask::Seed(-1)),
            Item::Field { words: seed, width: 130.0 },
            button("Next", Ask::Seed(1)),
            button("Random", Ask::AnySeed),
        ]),
        text("Type a number, or press the left and right arrows", SMALL, palette::QUIET),
    ];
    match ready {
        Some(shown) => {
            column.extend(shown.country.facts.iter().map(|fact| text(fact, BODY, palette::PAPER)));
            match &shown.towns {
                Towns::Found { facts, .. } => column.extend(facts.iter().map(|fact| text(fact, BODY, palette::PAPER))),
                Towns::Failed => column.push(text("Its towns could not be found.", BODY, palette::QUIET)),
                Towns::None => {
                    // Room is kept for what is to come, so that the buttons stay where they are.
                    let stage = launcher.groundwork.as_ref().and_then(Groundworks::words);
                    column.push(text(stage.unwrap_or_else(|| "Its towns are to be found...".into()), BODY, palette::QUIET));
                    column.extend((1..portrait::FACTS).map(|_| text(" ", BODY, palette::QUIET)));
                }
            }
        }
        None => column.push(text("Surveying the country...", BODY, palette::QUIET)),
    }
    // Choices to come (how hard, how much money, where to begin) go here, above the date.
    column.push(text(opening, BODY, palette::PAPER));
    column.extend(said(launcher));
    let start = Item::Button { label: "Start the Game".into(), ask: (!homeless).then_some(Ask::Start), width: None };
    column.push(Item::Row(vec![start, button("Back", Ask::Back)]));
    items.push(Item::Row(vec![
        Item::Map {
            picture: ready.map(|shown| shown.picture.clone()),
            names: match ready.map(|shown| &shown.towns) {
                Some(Towns::Found { names, .. }) => names.clone(),
                _ => Vec::new(),
            },
        },
        Item::Column { items: column, width: Some(460.0), gap: 11.0 },
    ]));
}

fn list(launcher: &Launcher, now: SystemTime, items: &mut Vec<Item>, first: &mut Option<Ask>) {
    items.push(text("Saved games", BIG, palette::PAPER));
    if launcher.saves.is_empty() {
        items.push(text("There are none yet. In a game, Esc opens the menu to save it.", BODY, palette::QUIET));
    }
    let shown = launcher.saves.iter().enumerate().skip(launcher.from).take(PER_PAGE);
    for (i, save) in shown {
        let (what, colour) = match &save.header {
            Ok(header) => (header_words(header), palette::QUIET),
            Err(why) => (why.clone(), palette::WARN),
        };
        let words = vec![
            text(format!("{}   {}", save.name, saves::ago(save.when, now)), BODY, palette::PAPER),
            text(what, SMALL, colour),
        ];
        let choices = if launcher.asking == Some(Asking::Delete(i)) {
            *first = Some(Ask::No);
            vec![text("Delete?", BODY, palette::WARN), button("Yes", Ask::YesDelete(i)), button("No", Ask::No)]
        } else {
            let load = save.header.is_ok().then(|| button("Load", Ask::Load(i)));
            if load.is_some() && *first == Some(Ask::Back) {
                *first = Some(Ask::Load(i));
            }
            load.into_iter().chain([button("Delete", Ask::Delete(i))]).collect()
        };
        items.push(Item::Entry(words, choices));
    }
    if let Some(question) = leaving(launcher) {
        items.extend(question);
        *first = Some(Ask::SaveAndLeave);
        return;
    }
    items.extend(said(launcher));
    let mut foot = vec![button("Back", Ask::Back)];
    if launcher.from > 0 {
        foot.push(button("Newer", Ask::Turn(false)));
    }
    if launcher.from + PER_PAGE < launcher.saves.len() {
        foot.push(button("Older", Ask::Turn(true)));
    }
    if launcher.saves.len() > PER_PAGE {
        let last = (launcher.from + PER_PAGE).min(launcher.saves.len());
        foot.push(text(format!("{} to {last} of {}", launcher.from + 1, launcher.saves.len()), SMALL, palette::QUIET));
    }
    items.push(Item::Row(foot));
}

// ---- Drawing it -----------------------------------------------------------------------

/// A button that the arrows can come to.
#[derive(Component, Clone, Copy)]
struct Choice(Ask);

/// Builds the page when what it should hold has changed.
fn show(
    mut commands: Commands,
    mut launcher: ResMut<Launcher>,
    sim: Res<Sim>,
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
    back.0 = if launcher.at_title { Color::NONE } else { Color::srgba(0.0, 0.0, 0.0, 0.45) };
    let mut choices = Vec::new();
    if let Some(sketch) = &wanted {
        build(&mut commands, root, sketch, &mut choices);
        if launcher.focus.is_none_or(|focus| !choices.contains(&focus)) {
            launcher.focus = sketch.first.filter(|first| choices.contains(first)).or(choices.first().copied());
        }
    }
    launcher.choices = choices;
    *drawn = wanted;
}

fn build(commands: &mut Commands, root: Entity, sketch: &Sketch, choices: &mut Vec<Ask>) {
    if sketch.title {
        // Over the open sky, or whatever is there: a shadow keeps it apart.
        let shadow = TextShadow { offset: Vec2::splat(3.0), color: Color::srgba(0.0, 0.0, 0.0, 0.65) };
        commands.spawn((
            Text::new("LOGISTICALLY"),
            TextFont::from_font_size(68.0),
            TextColor(palette::PAPER),
            TextLayout::no_wrap(),
            shadow,
            Pickable::IGNORE,
            ChildOf(root),
        ));
        commands.spawn((
            Text::new("A railway company, and the country it opens up"),
            TextFont::from_font_size(18.0),
            TextColor(palette::PAPER),
            TextLayout::no_wrap(),
            TextShadow { offset: Vec2::splat(1.5), ..shadow },
            Node { margin: UiRect::bottom(px(22)), ..default() },
            Pickable::IGNORE,
            ChildOf(root),
        ));
        commands.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(16),
                bottom: px(16),
                padding: UiRect::axes(px(10), px(4)),
                border_radius: BorderRadius::all(px(4)),
                ..default()
            },
            BackgroundColor(palette::LABEL),
            children![(Text::new(&sketch.corner), TextFont::from_font_size(SMALL), TextColor(palette::PAPER))],
            ChildOf(root),
        ));
    }
    // Over a game the names of places would show through it, behind its own words.
    let shade = if sketch.title { 0.88 } else { 0.98 };
    let panel = commands
        .spawn((
            Node {
                width: px(sketch.width),
                padding: UiRect::all(px(22)),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(10),
                border_radius: BorderRadius::all(px(6)),
                ..default()
            },
            BackgroundColor(palette::SHADE.with_alpha(shade)),
            ChildOf(root),
        ))
        .id();
    for item in &sketch.items {
        put(commands, panel, item, choices);
    }
}

fn put(commands: &mut Commands, into: Entity, item: &Item, choices: &mut Vec<Ask>) {
    match item {
        Item::Text { words, size, colour } => {
            commands.spawn((Text::new(words), TextFont::from_font_size(*size), TextColor(*colour), ChildOf(into)));
        }
        Item::Button { label, ask, width } => {
            let node = Node {
                width: width.map_or(auto(), px),
                padding: UiRect::axes(px(14), px(if width.is_some() { 9 } else { 6 })),
                justify_content: JustifyContent::Center,
                border_radius: BorderRadius::all(px(4)),
                flex_shrink: 0.0,
                ..default()
            };
            let words = |colour: Color| {
                let size = if width.is_some() { 17.0 } else { BODY };
                (Text::new(label), TextFont::from_font_size(size), TextColor(colour), TextLayout::no_wrap(), Pickable::IGNORE)
            };
            match ask {
                Some(ask) => {
                    choices.push(*ask);
                    commands.spawn((
                        node,
                        BackgroundColor(palette::BUTTON),
                        Outline::new(px(2), px(0), Color::NONE),
                        Hovered::default(),
                        Press(Act::Launcher(*ask)),
                        Choice(*ask),
                        ChildOf(into),
                        children![words(palette::PAPER)],
                    ));
                }
                None => {
                    let faint = palette::BUTTON.with_alpha(0.35);
                    commands.spawn((node, BackgroundColor(faint), ChildOf(into), children![words(palette::QUIET.with_alpha(0.55))]));
                }
            }
        }
        Item::Field { words, width } => {
            commands.spawn((
                Node {
                    width: px(*width),
                    padding: UiRect::axes(px(10), px(6)),
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(px(3)),
                    overflow: Overflow::clip(),
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.5)),
                BorderColor::all(palette::QUIET),
                ChildOf(into),
                children![(Text::new(words), TextFont::from_font_size(BODY), TextColor(palette::PAPER), TextLayout::no_wrap())],
            ));
        }
        Item::Row(items) => {
            let row = commands
                .spawn((Node { column_gap: px(10), align_items: AlignItems::Center, ..default() }, ChildOf(into)))
                .id();
            items.iter().for_each(|item| put(commands, row, item, choices));
        }
        Item::Entry(words, buttons) => {
            let line = commands
                .spawn((
                    Node {
                        width: percent(100),
                        padding: UiRect::axes(px(12), px(6)),
                        column_gap: px(16),
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        border_radius: BorderRadius::all(px(4)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.05)),
                    ChildOf(into),
                ))
                .id();
            let left = Node { flex_direction: FlexDirection::Column, flex_shrink: 1.0, row_gap: px(2), ..default() };
            let left = commands.spawn((left, ChildOf(line))).id();
            let right = Node { column_gap: px(8), align_items: AlignItems::Center, flex_shrink: 0.0, ..default() };
            let right = commands.spawn((right, ChildOf(line))).id();
            words.iter().for_each(|item| put(commands, left, item, choices));
            buttons.iter().for_each(|item| put(commands, right, item, choices));
        }
        Item::Column { items, width, gap } => {
            let node = Node {
                width: width.map_or(auto(), px),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FlexStart,
                row_gap: px(*gap),
                margin: UiRect::left(px(12)),
                ..default()
            };
            let column = commands.spawn((node, ChildOf(into))).id();
            items.iter().for_each(|item| put(commands, column, item, choices));
        }
        Item::Map { picture, names } => {
            let node = Node { width: px(MAP), height: px(MAP), flex_shrink: 0.0, ..default() };
            let mut map = commands.spawn((node, BackgroundColor(Color::srgb(0.13, 0.17, 0.20)), ChildOf(into)));
            if let Some(picture) = picture {
                map.insert(ImageNode::new(picture.clone()));
            }
            let map = map.id();
            for (spot, name, province) in names {
                let colour = if *province { palette::DRAFT } else { palette::PAPER };
                crate::map::write_name(commands, map, *spot, name.clone(), colour);
            }
        }
    }
}

/// Rings the button Enter would press. The pointer moves it as the arrows do.
fn mark(
    mut launcher: ResMut<Launcher>,
    pointed: Query<(&Hovered, &Choice), Changed<Hovered>>,
    mut buttons: Query<(&Choice, &mut Outline)>,
) {
    for (hovered, Choice(ask)) in &pointed {
        if hovered.get() {
            launcher.focus = Some(*ask);
        }
    }
    for (Choice(ask), mut outline) in &mut buttons {
        let colour = if launcher.focus == Some(*ask) { palette::PLAN } else { Color::NONE };
        if outline.color != colour {
            outline.color = colour;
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
                Item::Button { ask, .. } => asks.extend(ask),
                Item::Row(items) | Item::Column { items, .. } => read(items, asks, words),
                Item::Entry(left, right) => {
                    read(left, asks, words);
                    read(right, asks, words);
                }
                Item::Map { .. } => {}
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
