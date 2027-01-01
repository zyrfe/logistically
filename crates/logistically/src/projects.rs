//! Construction projects as the player meets them: what is planned, what it would take,
//! who is to do it and when, and how it goes once it is started. The track tool adds
//! pieces to a project (see `tool.rs`); its panel, and the company's construction page,
//! are here. Every number shown is the land's own estimate or count; this only puts it
//! into words and passes on what the player decides.
use crate::{
    inspect::Selection,
    origin::spot,
    palette,
    sheet::{self, Block, Entry, Sheet, Tone, Words},
    sim::Sim,
    table::{Button, Column},
    theme,
    tool::{Cursor, Mode, Tool, describe as problem_words, thousands},
    ui::{Act, Deed, Page, Pick, panel, panel_node},
    ways::{self, Around, Dealing, Ways},
};
use bevy::{
    math::{DVec2, DVec3},
    platform::collections::HashMap,
    prelude::*,
};
use logistically_core::{GameTime, Money, Span, TimeOfDay, Weekday, Weekdays};
use logistically_land::{
    Build, Costs, EdgeId, EdgeState, Estimate, Gang, GangId, GangStatus, Job, JobStatus, Labour, NodeId, OutfitId,
    PieceEstimate, Problem, Project, ProjectId, ProjectState, Refusal, StructureKind, Tally, Warning, WorkKind, WorkPattern, World,
};
use logistically_sim::{LandRight, SiteRole};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    time::Instant,
};

/// How wide the panel is, in points, and seconds between fresh looks at what it shows.
const WIDTH: f32 = 490.0;
const EVERY: f32 = 0.1;
/// Seconds between fresh estimates while the clock runs, and how many times as long as
/// the last one took to wait at the least. A change to the plan is priced at once.
const PRICE_EVERY: f32 = 1.0;
const PRICE_REST: f32 = 25.0;
/// How far one press moves a joint, in metres; and for a key held down, seconds before
/// it repeats and between repeats.
const RAISE: f32 = 0.5;
const HOLD_FIRST: f32 = 0.4;
const HOLD_NEXT: f32 = 0.12;
/// Points between the parts of the panel, and kept at the end of a line of its lists for
/// the buttons there: to remove a piece, assign a gang, open a project, and equip a gang or
/// disband it.
const APART: f32 = 9.0;
const REMOVE_ROOM: f32 = 82.0;
const ASSIGN_ROOM: f32 = 96.0;
const OPEN_ROOM: f32 = 110.0;
const EQUIP_ROOM: f32 = 190.0;
/// Lines of a list shown at once: pieces, gangs and projects.
const ROWS: [usize; 3] = [7, 4, 5];
/// Projects given a line of their own on the HUD.
const HUD_ROWS: usize = 4;
/// Volumes under this, in cubic metres, are not worth telling of.
const TRIFLE: f64 = 1.0;
/// Fill to be brought in is boxed once it is this many cubic metres and this share of all
/// the fill; less is told of quietly.
const BOXED_LEAST: f64 = 100.0;
const BOXED: f64 = 0.01;
/// A click takes a joint or a planned line this near it, as a share of how far off the
/// camera is, and at least so many metres.
const PICK_SHARE: f32 = 0.02;
const PICK_LEAST: f32 = 12.0;

/// What the dates in an estimate suppose. Estimates are made by the simulation under the
/// climate's usual sky (`Simulation::estimate_project`), which knows the frost and snow of
/// past winters and nothing of the storms to come, and under which it never rains.
const SUPPOSED: &str = "in the usual weather for the season, rain not counted";

/// The parts of a project's panel.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    /// The pieces it is made of, and the joints between them.
    #[default]
    Pieces,
    /// What it would take, or has taken beside what was expected.
    Figures,
    /// Who works on it and when.
    Crews,
    /// The other ways it could be built, and what each means to build and keep.
    Ways,
    /// The land it has still to have, once it is ordered. A plan has that among its ways.
    Land,
}

/// The lists that are shown a few lines at a time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum List {
    Pieces,
    Gangs,
    Projects,
}

/// Something asked for on a project's panel or the construction page.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ask {
    Show(Tab),
    /// Turn a list to begin at this line.
    Turn(List, usize),
    /// Take up the track tool to add to a project, or to begin another.
    Extend(ProjectId),
    New,
    Remove(EdgeId),
    /// Pick a joint to raise and lower, or let go of it.
    Joint(Option<NodeId>),
    /// Move the joint picked by this many steps, up or down.
    Raise(i32),
    /// Weigh the ways of building a site, by its place in the appraisal, and go there; or
    /// put them away.
    Site(Option<usize>),
    /// Build a site of a piece this way, or leave it to be built the cheapest.
    Choose(EdgeId, usize, Build),
    Unchoose(EdgeId, usize),
    /// Pick a stretch to guard, by its place in the appraisal, and go there.
    Stretch(Option<usize>),
    /// Turn the list of stretches to begin at this one.
    Stretches(usize),
    /// Guard metres of a piece with this, or take it away.
    Protect(EdgeId, WorkKind, f64, f64),
    Unprotect(EdgeId, WorkKind, f64, f64),
    /// Turn to a part of the tab that weighs the ways.
    Section(ways::Section),
    /// Look at an owner along the line, by the number of the lot, or away.
    Owner(Option<u64>),
    /// List every owner, or only the awkward and the dear.
    Owners(bool),
    /// Ask every owner along a project's line who has not been asked.
    Deal(ProjectId),
    /// Ask one of them for one of the rights they offer.
    AskOwner(ProjectId, u64, LandRight),
    /// Have the strip over a lot taken by law.
    TakeByLaw(ProjectId, u64),
    /// Give up a dealing, by its number.
    Withdraw(u32),
    /// Ask a province for its charter.
    Charter(u32),
    /// Look at a hazard, by its place in the list.
    Threat(Option<usize>),
    /// Build one of the remedies of a hazard, or take it out of the plan again.
    Cure(usize, usize, bool),
    /// Have the country founded: see `founding.rs`, which reads this for itself.
    Survey,
    /// Assign a gang to a project, or take it off.
    Assign(ProjectId, GangId, bool),
    Hours(ProjectId, WorkPattern),
    /// Hire a contract gang, for a project if one is given.
    Hire(Option<ProjectId>),
    Start(ProjectId),
    /// Have it start by itself at a time, or not.
    Schedule(ProjectId, Option<GameTime>),
    /// Show the tools a gang could have, or put them away.
    Equip(Option<GangId>),
    /// Open the company's construction page.
    All,
    Close,
}

/// What the panel is showing, and the latest estimate.
#[derive(Resource, Default)]
pub struct Desk {
    tab: Tab,
    /// Where each list begins: pieces, gangs, projects.
    turned: [usize; 3],
    equipping: Option<GangId>,
    estimate: Option<Estimate>,
    /// What the estimate was made of, by its plan and by the clock, and when, in real
    /// time, it may be made again though the plan is the same.
    plan: u64,
    made: GameTime,
    again: f32,
    /// The share of its fill that each planned piece has to have brought in.
    brought: HashMap<EdgeId, f32>,
    /// The state each project was last seen in.
    seen: HashMap<ProjectId, ProjectState>,
    /// The ways of building it, for the tab that weighs them.
    ways: Ways,
    /// How the dealings for its land stand.
    land: Dealing,
    /// Where the camera is wanted because of what was last pressed.
    look: Option<DVec2>,
}

impl Desk {
    /// The share of a planned piece's fill that has to be brought in, by the last
    /// estimate made of it.
    pub fn brought(&self, edge: EdgeId) -> f32 {
        self.brought.get(&edge).copied().unwrap_or(0.0)
    }

    /// Where the camera should go, east and south, asked once.
    pub fn take_look(&mut self) -> Option<DVec2> {
        self.look.take()
    }

    /// The tab shown of a project: a plan and one under way have not quite the same.
    fn tab_of(&self, project: &Project) -> Tab {
        match (self.tab, project.is_open_to_change()) {
            (Tab::Land, true) => Tab::Ways,
            (Tab::Ways, false) => Tab::Figures,
            (Tab::Land, false) if project.finished().is_some() => Tab::Figures,
            (tab, _) => tab,
        }
    }

    fn from(&mut self, list: List) -> &mut usize {
        &mut self.turned[list as usize]
    }
}

#[derive(Component)]
struct ProjectPanel;

/// The three parts of it. Only the middle one scrolls, so that what the project is and
/// what can be done about it are in sight however much there is to say.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum ProjectSheet {
    Head,
    Body,
    Foot,
}

/// What each of them holds.
#[derive(Default)]
struct Sheets {
    head: Vec<Block>,
    body: Vec<Block>,
    foot: Vec<Block>,
}

pub struct ProjectsPlugin;

impl Plugin for ProjectsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Desk>()
            .add_systems(Startup, spawn)
            .add_systems(crate::sim::Replaced, |mut desk: ResMut<Desk>| *desk = Desk::default())
            .add_systems(Update, (joint_keys, watch, reckon, show, mark_land).chain().after(crate::sim::tick));
    }
}

fn spawn(mut commands: Commands, shell: Res<crate::shell::Shell>) {
    let outer = commands
        .spawn((
            Name::new("Project panel"),
            ProjectPanel,
            ChildOf(shell.right),
            panel_node(Node {
                max_height: percent(100),
                row_gap: px(APART),
                flex_shrink: 1.0,
                display: Display::None,
                ..sheet::column()
            }),
            panel(),
        ))
        .id();
    commands.spawn((ProjectSheet::Head, Sheet::default(), sheet::column(), ChildOf(outer)));
    let inside = crate::shell::scrolling(&mut commands, outer);
    commands.spawn((ProjectSheet::Body, Sheet::default(), sheet::column(), ChildOf(inside)));
    commands.spawn((
        ProjectSheet::Foot,
        Sheet::default(),
        Node { border: UiRect::top(px(theme::EDGE)), padding: UiRect::top(px(APART)), ..sheet::column() },
        BorderColor::all(palette::EDGE),
        ChildOf(outer),
    ));
}

/// Whether what is selected is shown on this panel and not on the inspector's.
pub fn has_panel(selection: &Selection) -> bool {
    matches!(selection.pick, Some(Pick::Project(_))) || selection.page == Page::Construction
}

/// The project whose panel is open.
fn open_project<'a>(sim: &'a Sim, selection: &Selection) -> Option<&'a Project> {
    match selection.pick {
        Some(Pick::Project(id)) => sim.land.project(id),
        _ => None,
    }
}

/// R and F move the joint that is picked, unless they are wanted for aiming.
fn joint_keys(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    tool: Res<Tool>,
    mut next: Local<f32>,
    mut acts: MessageWriter<Act>,
) {
    if tool.joint.is_none() || tool.start.is_some() {
        return;
    }
    let now = time.elapsed_secs();
    for (key, step) in [(KeyCode::KeyR, 1), (KeyCode::KeyF, -1)] {
        let first = keys.just_pressed(key);
        if first || (keys.pressed(key) && now >= *next) {
            *next = now + if first { HOLD_FIRST } else { HOLD_NEXT };
            acts.write(Act::Project(Ask::Raise(step)));
        }
    }
}

/// Tells the player when a project starts or finishes, by comparing each with how it was
/// last seen, and closes the panel of one that is no more.
fn watch(time: Res<Time>, sim: Res<Sim>, mut desk: ResMut<Desk>, mut selection: ResMut<Selection>, mut tool: ResMut<Tool>) {
    let land = &sim.land;
    let mut news = Vec::new();
    for project in &land.projects {
        let state = project.state();
        let was = desk.seen.insert(project.id(), state);
        if was.is_none_or(|was| was == state) {
            continue;
        }
        match state {
            ProjectState::UnderWay => news.push(format!("Work has started on {}.", project.name())),
            ProjectState::Finished => {
                let cost = land.project_tally(project.id()).map_or(Money::ZERO, |t| t.costs.total());
                news.push(match project.estimated() {
                    Some(said) => format!("{} is finished: {cost}, against {} expected.", project.name(), said.cost()),
                    None => format!("{} is finished: {cost}.", project.name()),
                });
            }
            ProjectState::Draft | ProjectState::Scheduled(_) => {}
        }
    }
    if !news.is_empty() {
        tool.say(news.join(" "), time.elapsed_secs());
    }
    if let Some(Pick::Project(id)) = selection.pick
        && land.project(id).is_none()
    {
        *selection = Selection::default();
    }
    if tool.joint.is_some_and(|node| !open_joints(&sim, &selection).contains(&node)) {
        tool.joint = None;
    }
}

/// A number that changes when a plan does, or who is to carry it out.
fn plan_of(land: &World, project: &Project) -> u64 {
    let mut hash = DefaultHasher::new();
    project.id().hash(&mut hash);
    for id in project.pieces() {
        id.hash(&mut hash);
        if let Some(edge) = land.track.edge(*id) {
            (edge.segment.h0.to_bits(), edge.segment.h1.to_bits(), edge.segment.length.to_bits()).hash(&mut hash);
            for site in &edge.sites {
                (site.from.to_bits(), site.to.to_bits(), site.build, site.picked).hash(&mut hash);
            }
            for work in &edge.works {
                (work.kind, work.from.to_bits(), work.to.to_bits(), work.asked).hash(&mut hash);
            }
        }
    }
    for gang in project.gangs().iter().filter_map(|id| land.gang(*id)) {
        (gang.id, gang.men(), gang.outfit()).hash(&mut hash);
    }
    format!("{:?} {:?} {}", project.pattern(), project.state(), land.rules.labour.is_some()).hash(&mut hash);
    hash.finish()
}

/// Keeps the estimate for the project whose panel is open.
fn reckon(time: Res<Time>, sim: Res<Sim>, selection: Res<Selection>, mut desk: ResMut<Desk>) {
    let Some(project) = open_project(&sim, &selection) else { return };
    let now = time.elapsed_secs();
    let plan = plan_of(&sim.land, project);
    if project.state() != ProjectState::Finished {
        desk.land.look(now, &sim, project.id(), plan);
    }
    if desk.tab_of(project) == Tab::Ways && sim.land.rules.labour.is_some() {
        desk.ways.reckon(now, &sim, project, plan);
    }
    let same = desk.plan == plan && desk.estimate.is_some();
    if same && (now < desk.again || desk.made == sim.land.now || project.state() == ProjectState::Finished) {
        return;
    }
    let began = Instant::now();
    let estimate = sim.estimate_project(project.id());
    desk.again = now + PRICE_EVERY.max(began.elapsed().as_secs_f32() * PRICE_REST);
    desk.plan = plan;
    desk.made = sim.land.now;
    for piece in estimate.iter().flat_map(|e| &e.pieces) {
        let share = if piece.tally.fill > TRIFLE { piece.tally.fill_brought / piece.tally.fill } else { 0.0 };
        desk.brought.insert(piece.edge, share as f32);
    }
    desk.estimate = estimate;
}

fn show(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<Sim>,
    desk: Res<Desk>,
    selection: Res<Selection>,
    tool: Res<Tool>,
    founding: Res<crate::founding::Founding>,
    mut node: Single<&mut Node, (With<ProjectPanel>, Without<ProjectSheet>)>,
    mut parts: Query<(Entity, &ProjectSheet, &mut Sheet, &mut Node)>,
    mut next: Local<f32>,
) {
    let now = time.elapsed_secs();
    if !(selection.is_changed() || now >= *next) {
        return;
    }
    *next = now + EVERY;
    let sheets = match open_project(&sim, &selection) {
        Some(project) => {
            let around = Around { country: founding.drawn().map(|drawn| &*drawn.view), founding: founding.words() };
            Some(project_sheet(&sim, &desk, &selection, &tool, project, &around))
        },
        None if selection.page == Page::Construction => Some(construction_sheet(&sim, &desk, &selection)),
        None => None,
    };
    let display = if sheets.is_some() { Display::Flex } else { Display::None };
    if node.display != display {
        node.display = display;
        node.width = px(WIDTH);
    }
    // Emptied when it is hidden, so that no button is left behind.
    let mut sheets = sheets.unwrap_or_default();
    for (entity, part, mut held, mut node) in &mut parts {
        let blocks = std::mem::take(match part {
            ProjectSheet::Head => &mut sheets.head,
            ProjectSheet::Body => &mut sheets.body,
            ProjectSheet::Foot => &mut sheets.foot,
        });
        // A foot with nothing in it has no rule over it either.
        let display = if blocks.is_empty() { Display::None } else { Display::Flex };
        if node.display != display {
            node.display = display;
        }
        sheet::fill(&mut commands, entity, &mut held, blocks);
    }
}

/// Draws the lots a plan crosses, and the hazard looked at, on the ground while the tab
/// that tells of them is open.
fn mark_land(mut pencil: crate::origin::Pencil, sim: Res<Sim>, desk: Res<Desk>, selection: Res<Selection>, mut marks: Local<ways::Marks>) {
    if open_project(&sim, &selection).is_some_and(|p| desk.tab_of(p) == Tab::Ways) {
        marks.draw(&mut pencil, &sim.land, &desk.ways);
    }
}

/// Carries out what was asked, and says what came of it if that needs saying.
pub fn act(ask: Ask, desk: &mut Desk, selection: &mut Selection, tool: &mut Tool, sim: &mut Sim) -> Option<String> {
    match ask {
        Ask::Show(tab) => desk.tab = tab,
        Ask::Turn(list, at) => *desk.from(list) = at,
        Ask::Extend(id) => {
            take_track(tool);
            tool.draft = Some(id);
        }
        Ask::New => {
            take_track(tool);
            tool.draft = None;
            *selection = Selection::default();
            return Some("Click where the new line starts.".into());
        }
        Ask::Remove(edge) => return remove(sim, tool, edge),
        Ask::Joint(node) => {
            tool.joint = node;
            // R and F are for the joint now.
            tool.start = None;
        }
        Ask::Raise(steps) => {
            let node = tool.joint?;
            let height = sim.land.track.node(node)?.height + RAISE * steps as f32;
            if let Err(why) = sim.land.set_height(node, height) {
                return Some(refusal_words(&sim.land, &why));
            }
        }
        Ask::Site(site) => desk.look = desk.ways.pick_site(&sim.land, site),
        Ask::Stretch(stretch) => desk.look = desk.ways.pick_stretch(&sim.land, stretch),
        Ask::Stretches(from) => desk.ways.turn(from),
        Ask::Section(section) => {
            desk.tab = Tab::Ways;
            desk.ways.show_section(section);
        }
        Ask::Owner(lot) => {
            desk.look = desk.ways.pick_owner(lot);
            desk.land.open = lot;
        }
        Ask::Owners(all) => desk.land.all = all,
        Ask::Deal(_) | Ask::AskOwner(..) | Ask::TakeByLaw(..) | Ask::Withdraw(_) | Ask::Charter(_) => {
            desk.land.stale();
            return ways::order(ask, sim);
        }
        Ask::Threat(threat) => desk.look = desk.ways.pick_threat(threat),
        Ask::Cure(threat, cure, build) => return desk.ways.cure(&mut sim.land, threat, cure, build),
        Ask::Survey => return Some("Surveyors are sent out over the country. The game goes on meanwhile.".into()),
        Ask::Choose(..) | Ask::Unchoose(..) | Ask::Protect(..) | Ask::Unprotect(..) => {
            let land = &mut sim.land;
            let done = match ask {
                Ask::Choose(edge, site, build) => land.choose(edge, site, build),
                Ask::Unchoose(edge, site) => land.unchoose(edge, site),
                Ask::Protect(edge, kind, from, to) => land.protect(edge, kind, from, to),
                Ask::Unprotect(edge, kind, from, to) => land.unprotect(edge, kind, from, to),
                _ => Ok(()),
            };
            if let Err(why) = done {
                return Some(ways::cannot(&sim.land, &why));
            }
        }
        Ask::Assign(id, gang, on) => {
            let mut gangs = sim.land.project(id)?.gangs().to_vec();
            gangs.retain(|g| *g != gang);
            if on {
                gangs.push(gang);
            }
            sim.land.assign_gangs(id, &gangs);
        }
        Ask::Hours(id, pattern) => {
            sim.land.set_project_pattern(id, Some(pattern));
        }
        Ask::Hire(project) => {
            let labour = sim.land.rules.labour.as_ref()?;
            let (men, cost) = (labour.gang_men, Money::dollars(f64::from(labour.gang_men) * labour.hire_cost));
            let Some(gang) = sim.land.hire_gang(men) else {
                return Some(format!("A gang of {men} costs {cost} to take on, and the company has not got it."));
            };
            let name = sim.land.gang(gang)?.name().to_string();
            if let Some(id) = project {
                act(Ask::Assign(id, gang, true), desk, selection, tool, sim);
                return Some(format!("{name}, {men} men, is hired and assigned to this project."));
            }
            return Some(format!("{name}, {men} men, is hired."));
        }
        Ask::Start(id) => {
            if let Some(why) = unstaffed(&sim.land, id) {
                desk.tab = Tab::Crews;
                return Some(why);
            }
            if !sim.start_project(id) {
                return Some("There is nothing in it to start.".into());
            }
            under_orders(desk, tool);
            if desk.land.view(id).is_some_and(|land| land.stops_at.is_some()) {
                desk.tab = Tab::Land;
            }
        }
        Ask::Schedule(id, at) => {
            if at.is_some()
                && let Some(why) = unstaffed(&sim.land, id)
            {
                desk.tab = Tab::Crews;
                return Some(why);
            }
            sim.land.schedule_project(id, at);
            return Some(match at {
                Some(at) => format!("It will start by itself on {}.", day(sim, at)),
                None => "It will wait until you start it.".into(),
            });
        }
        Ask::Equip(gang) => desk.equipping = gang,
        Ask::All => {
            let depot = sim.sites().into_iter().find(|site| site.role == SiteRole::Depot)?;
            *selection = Selection { pick: Some(Pick::Site(depot.id)), page: Page::Construction, ..default() };
        }
        Ask::Close => {
            if tool.mode == Mode::Track {
                tool.take(Mode::Look);
            }
            tool.joint = None;
            *selection = Selection::default();
        }
    }
    None
}

/// Carries out something the player was asked twice about.
pub fn carry_out(deed: Deed, desk: &mut Desk, sim: &mut Sim) -> String {
    let land = &mut sim.land;
    let named = |land: &World, id: GangId| land.gang(id).map_or("The gang".to_string(), |g| g.name().to_string());
    match deed {
        Deed::DiscardProject(id) => match land.discard_project(id) {
            Ok(()) => "The plan is discarded.".into(),
            Err(why) => refusal_words(land, &why),
        },
        Deed::DisbandGang(id) => {
            let name = named(land, id);
            if land.disband_gang(id) { format!("{name} is paid off.") } else { "There is no such gang.".into() }
        }
        Deed::BuyOutfit(id, outfit) => match land.outfit_gang(id, outfit) {
            Some(paid) => {
                desk.equipping = None;
                format!("{} has its new outfit: {paid}.", named(land, id))
            }
            None => "The company has not the money in hand for that outfit.".into(),
        },
        Deed::BuyBusiness(_) | Deed::CompanyTown(..) => String::new(),
    }
}

fn take_track(tool: &mut Tool) {
    if tool.mode != Mode::Track {
        tool.take(Mode::Track);
    }
    tool.start = None;
    tool.joint = None;
}

/// Puts the planning things away once a project is started.
fn under_orders(desk: &mut Desk, tool: &mut Tool) {
    if tool.mode == Mode::Track {
        tool.take(Mode::Look);
    }
    tool.draft = None;
    tool.joint = None;
    desk.tab = Tab::Figures;
}

/// Why nobody would come if a project were started, where work is done by gangs.
fn unstaffed(land: &World, id: ProjectId) -> Option<String> {
    let nobody = land.rules.labour.is_some() && land.project(id)?.gangs().is_empty();
    nobody.then(|| "Nobody is assigned to it yet: choose a gang first.".into())
}

fn remove(sim: &mut Sim, tool: &mut Tool, edge: EdgeId) -> Option<String> {
    let id = sim.land.project_of(edge)?;
    if let Err(why) = sim.land.remove_piece(edge) {
        return Some(refusal_words(&sim.land, &why));
    }
    tool.start = None;
    if sim.land.project(id)?.pieces().is_empty() && sim.land.discard_project(id).is_ok() {
        return Some("That was the only piece: the plan is put away.".into());
    }
    None
}

fn refusal_words(land: &World, why: &Refusal) -> String {
    match why {
        Refusal::NotPlanned => "That is fixed: it is not part of a plan, or work on it has been ordered.".into(),
        Refusal::HeldUp(edges) => {
            let what: Vec<String> = edges.iter().take(3).map(|e| piece_name(land, *e)).collect();
            let more = if edges.len() > 3 { format!(" and {} more", edges.len() - 3) } else { String::new() };
            format!("It must stay while other track hangs from it: {}{more}. Take that out first.", what.join(", "))
        }
        Refusal::Problems(problems) => refused_words(land, problems),
    }
}

/// What would be wrong with a line that was refused.
pub fn refused_words(land: &World, problems: &[Problem]) -> String {
    let what: Vec<String> = problems.iter().map(|p| problem_words(p, &land.rules)).collect();
    format!("It cannot go there: {}.", what.join("; "))
}

/// "piece 2 of Project 1".
fn piece_name(land: &World, edge: EdgeId) -> String {
    let Some(project) = land.project_of(edge).and_then(|id| land.project(id)) else {
        return "track on order".into();
    };
    let number = project.pieces().iter().position(|e| *e == edge).map_or(0, |i| i + 1);
    format!("piece {number} of {}", project.name())
}

/// The places where the height of a plan can be changed, in order along it, each called
/// by the pieces that meet there: "1-2", or "end of 3".
pub fn joints(land: &World, id: ProjectId) -> Vec<(NodeId, String)> {
    let Some(project) = land.project(id) else { return Vec::new() };
    let mut found: Vec<(NodeId, Vec<usize>)> = Vec::new();
    for (i, edge) in project.pieces().iter().enumerate() {
        let Some(edge) = land.track.edge(*edge) else { continue };
        for node in [edge.a, edge.b] {
            match found.iter_mut().find(|(n, _)| *n == node) {
                Some((_, pieces)) => pieces.push(i + 1),
                None => found.push((node, vec![i + 1])),
            }
        }
    }
    found.retain(|(node, _)| land.can_set_height(*node));
    found
        .into_iter()
        .map(|(node, pieces)| {
            let name = match pieces[..] {
                [only] => format!("end of {only}"),
                _ => pieces.iter().map(usize::to_string).collect::<Vec<_>>().join("-"),
            };
            (node, name)
        })
        .collect()
}

/// The joints of the project whose panel is open.
pub fn open_joints(sim: &Sim, selection: &Selection) -> Vec<NodeId> {
    open_project(sim, selection).map_or_else(Vec::new, |p| joints(&sim.land, p.id()).into_iter().map(|j| j.0).collect())
}

/// What a click on the ground takes where nothing else is: a joint of the plan whose
/// panel is open, or a project by its track.
pub fn under(sim: &Sim, selection: &Selection, cursor: &Cursor, distance: f32) -> Option<Act> {
    let ground = cursor.ground?;
    let at = ground.xz();
    let reach = f64::from((distance * PICK_SHARE).max(PICK_LEAST));
    let land = &sim.land;
    let joint = open_joints(sim, selection)
        .into_iter()
        .filter_map(|node| Some((land.track.node(node)?.position.distance(at), node)))
        .filter(|(away, _)| *away <= reach)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, node)) = joint {
        return Some(Act::Project(Ask::Joint(Some(node))));
    }
    let edge = land.track_near(at, reach)?.edge;
    let id = land.project_of(edge).filter(|_| !land.track.edge(edge).is_some_and(|e| e.is_open()))?;
    Some(Act::Select(Pick::Project(id)))
}

/// Where the project whose panel is open lies: the joint picked, or its middle piece.
pub fn place(sim: &Sim, selection: &Selection, tool: &Tool) -> Option<DVec3> {
    let project = open_project(sim, selection)?;
    let track = &sim.land.track;
    if let Some(node) = tool.joint.and_then(|node| track.node(node)) {
        return Some(spot(node.position, node.height));
    }
    let segment = track.edge(*project.pieces().get(project.pieces().len() / 2)?)?.segment;
    Some(spot(segment.point(0.0), segment.height_at(0.0)))
}

/// Starts every project that has not been, with every gang if none was assigned: for
/// setting a scene from a script.
pub fn start_all(sim: &mut Sim) {
    let waiting: Vec<ProjectId> = sim.land.projects.iter().filter(|p| p.is_open_to_change()).map(Project::id).collect();
    for id in waiting {
        if unstaffed(&sim.land, id).is_some() {
            let gangs: Vec<GangId> = sim.land.gangs().iter().map(|g| g.id).collect();
            sim.land.assign_gangs(id, &gangs);
        }
        sim.start_project(id);
    }
}

// ---- Words ----

/// "Mon 3 Jan", with the year when it is not this one.
pub fn day(sim: &Sim, at: GameTime) -> String {
    let (date, today) = (sim.calendar().date(at), sim.calendar().date(sim.now()));
    let year = if date.year == today.year { String::new() } else { format!(" {}", date.year) };
    format!("{} {} {}{year}", date.weekday.name(), date.day, date.month_name())
}

pub fn plural(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

pub fn metres(length: f64) -> String {
    format!("{} m", thousands(length))
}

/// Why a job is or is not being worked, in a few words. Capitals are for what the player
/// has to put right.
fn status_words(status: JobStatus) -> String {
    match status {
        JobStatus::Working => "at work".into(),
        JobStatus::NoAccess => "waiting for track to reach it".into(),
        JobStatus::NoCrew => "waiting for men".into(),
        JobStatus::SpoilFull => "STOPPED: too much spoil on hand, tip some (G)".into(),
        JobStatus::NoFunds => "STOPPED: no money".into(),
        JobStatus::NoMaterials(material) => {
            format!("STOPPED: out of {} at the railhead", format!("{material:?}").to_lowercase())
        }
        JobStatus::OffShift => "off shift".into(),
        JobStatus::RestDay => "day of rest".into(),
        JobStatus::Dark => "stopped by the dark".into(),
        JobStatus::Frozen => "stopped: ground frozen".into(),
        JobStatus::SnowedIn => "stopped by deep snow".into(),
        JobStatus::Crowded => "no room for another gang".into(),
        JobStatus::NotOrdered => "planned, not started".into(),
        JobStatus::NoRight => "STOPPED: the land ahead is not the company's".into(),
    }
}

/// The same, with who is waited for where it is the land that is wanting.
fn stopped_words(sim: &Sim, status: JobStatus, edge: EdgeId) -> String {
    match (status == JobStatus::NoRight).then(|| sim.awaited(edge)).flatten() {
        // An owner's name keeps its capital.
        Some(why) if why.starts_with("Waiting") => format!("STOPPED: w{}", &why[1..]),
        Some(why) => format!("STOPPED: {why}"),
        None => status_words(status),
    }
}

/// How much a status says about a set of jobs, most first.
fn weight(status: JobStatus) -> u32 {
    match status {
        JobStatus::SpoilFull | JobStatus::NoFunds | JobStatus::NoMaterials(_) => 0,
        JobStatus::Working => 1,
        // It stops one piece, and the gangs may be busy on others.
        JobStatus::NoRight => 2,
        JobStatus::Frozen | JobStatus::SnowedIn => 3,
        JobStatus::Dark | JobStatus::OffShift | JobStatus::RestDay => 4,
        JobStatus::NoCrew | JobStatus::Crowded => 5,
        JobStatus::NoAccess | JobStatus::NotOrdered => 6,
    }
}

/// How some jobs are getting on, as one: "at work, railhead at 320 of 900 m".
fn doing(sim: &Sim, jobs: &[&Job]) -> String {
    let land = &sim.land;
    let Some(telling) = jobs.iter().min_by_key(|job| weight(job.status)) else {
        return "nothing left to do".into();
    };
    let railhead = jobs.iter().find_map(|job| {
        let edge = land.track.edge(job.edge)?;
        match edge.state {
            EdgeState::Building { progress, .. } => {
                Some(format!(", railhead at {progress:.0} of {:.0} m", edge.segment.length))
            }
            _ => None,
        }
    });
    format!("{}{}", stopped_words(sim, telling.status, telling.edge), railhead.unwrap_or_default())
}

/// The HUD's account of construction: a line for each project that is not finished, and
/// one for all the track ordered outside any.
pub fn order_lines(sim: &Sim) -> Vec<String> {
    let land = &sim.land;
    let mut projects: Vec<&Project> =
        land.projects.iter().filter(|p| p.state() != ProjectState::Finished && !p.pieces().is_empty()).collect();
    projects.sort_by_key(|p| state_order(p.state()));
    let mut lines: Vec<String> = Vec::new();
    let loose: Vec<&Job> = land.jobs.iter().filter(|job| job.project().is_none()).collect();
    if !loose.is_empty() {
        lines.push(format!("Track on order, {}: {}", plural(loose.len(), "piece"), doing(sim, &loose)));
    }
    for project in projects.iter().take(HUD_ROWS) {
        lines.push(format!("{}: {}", project.name(), progress_words(sim, project)));
    }
    if projects.len() > HUD_ROWS {
        lines.push(format!("... and {} (C, Construction)", plural(projects.len() - HUD_ROWS, "more project")));
    }
    lines
}

/// Under way first, then those with a date, plans, and what is done.
pub fn state_order(state: ProjectState) -> (u32, GameTime) {
    match state {
        ProjectState::UnderWay => (0, GameTime(0)),
        ProjectState::Scheduled(at) => (1, at),
        ProjectState::Draft => (2, GameTime(0)),
        ProjectState::Finished => (3, GameTime(0)),
    }
}

pub fn length_of(land: &World, project: &Project) -> f64 {
    project.pieces().iter().filter_map(|e| land.track.edge(*e)).map(|e| e.segment.length).sum()
}

fn pieces_open(land: &World, project: &Project) -> usize {
    project.pieces().iter().filter(|e| land.track.edge(**e).is_some_and(|e| e.is_open())).count()
}

/// Where a project stands, on one line.
pub fn progress_words(sim: &Sim, project: &Project) -> String {
    let land = &sim.land;
    let size = format!("{}, {}", plural(project.pieces().len(), "piece"), metres(length_of(land, project)));
    match project.state() {
        ProjectState::Draft => format!("planned, {size}"),
        ProjectState::Scheduled(at) => format!("starts {}, {size}", day(sim, at)),
        ProjectState::Finished => match project.finished() {
            Some(at) => format!("finished {}, {size}", day(sim, at)),
            None => format!("finished, {size}"),
        },
        ProjectState::UnderWay => {
            let jobs: Vec<&Job> = land.jobs.iter().filter(|j| j.project() == Some(project.id())).collect();
            let doing = if unstaffed(land, project.id()).is_some() {
                "NOBODY ASSIGNED TO IT".to_string()
            } else {
                doing(sim, &jobs)
            };
            format!("{} of {} open, {doing}", pieces_open(land, project), project.pieces().len())
        }
    }
}

pub fn gang_doing(sim: &Sim, gang: &Gang) -> String {
    let land = &sim.land;
    match gang.status() {
        GangStatus::NoWork => "no work".into(),
        GangStatus::Grading(edge) => format!("clearing and grading {}", piece_name(land, edge)),
        GangStatus::Laying(edge) => format!("laying track on {}", piece_name(land, edge)),
        GangStatus::Idle(why) => match gang.at() {
            Some(edge) => format!("{}, on {}", stopped_words(sim, why, edge), piece_name(land, edge)),
            None => status_words(why),
        },
    }
}

/// "in-house, 40 men, basic tools".
pub fn gang_words(labour: &Labour, gang: &Gang) -> String {
    format!(
        "{}, {} men, {}",
        if gang.is_contract() { "contract" } else { "in-house" },
        gang.men(),
        match labour.outfit(gang.outfit()) {
            Some(outfit) if gang.outfit() != OutfitId::BASIC => outfit.name.to_lowercase(),
            _ => "basic tools".to_string(),
        }
    )
}

/// "No. 1", from "No. 1 gang": for buttons.
fn short(gang: &Gang) -> &str {
    gang.name().strip_suffix(" gang").unwrap_or(gang.name())
}

fn percent_words(share: f64) -> String {
    format!("{:.0}%", share * 100.0)
}

fn weekdays_words(days: Weekdays) -> String {
    if days == Weekdays::SIX_DAYS {
        return "Mon to Sat".into();
    }
    if days == Weekdays::EVERY_DAY {
        return "every day".into();
    }
    days.days().map(Weekday::name).collect::<Vec<_>>().join(", ")
}

/// The hours a pattern keeps, and what they cost beyond ordinary pay.
fn pattern_words(labour: &Labour, pattern: &WorkPattern) -> String {
    let hours = pattern.shift.as_hours();
    let mut out = match pattern.shifts {
        0 | 1 => format!("{hours:.0} hours from {}, {}", pattern.start, weekdays_words(pattern.days)),
        n => format!("{n} shifts of {hours:.0} hours from {}, {}", pattern.start, weekdays_words(pattern.days)),
    };
    out += if pattern.lamps { ", by lamplight when the sun is down." } else { ", by daylight. No extra pay." };
    if pattern.shifts > 1 {
        out += &format!(" The second shift is paid {} more", percent_words(labour.second_shift_premium));
        if pattern.shifts > 2 {
            out += &format!(", the third {}", percent_words(labour.third_shift_premium));
        }
        out += ".";
    }
    if pattern.lamps {
        out += &format!(
            " Lamplight costs {} more and gets {} as much done.",
            percent_words(labour.lamp_premium),
            percent_words(labour.lamp_output)
        );
    }
    out
}

fn warning_words(sim: &Sim, warning: &Warning) -> String {
    let rules = &sim.land.rules;
    match warning {
        Warning::NoGang => match &rules.labour {
            Some(labour) => format!(
                "NOBODY IS ASSIGNED (see Crews). The figures suppose one gang of {} men with basic tools in fair weather.",
                labour.gang_men
            ),
            None => "THE COMPANY HAS NO CREWS to build it.".into(),
        },
        Warning::NoAccess => "CANNOT BE REACHED: only track that has not been ordered leads to it.".into(),
        Warning::ShortOfFunds(by) => format!("SHORT OF MONEY: {by} more is needed than the company has."),
        Warning::TooMuchSpoil { most } => format!(
            "TOO MUCH SPOIL: {} m³ on hand at the most, and digging stops at {}. Tip some (G) as it goes.",
            thousands(*most),
            thousands(rules.spoil_limit)
        ),
        Warning::TooLong => {
            format!("IT WOULD NOT BE DONE within the {} days looked ahead.", thousands(rules.estimate_days as f64))
        }
    }
}

/// What the banks of a plan need brought in, boxed if it is anything, and what becomes of
/// the spoil.
fn fill_blocks(estimate: &Estimate, spoil_limit: f64) -> Vec<Block> {
    let m = &estimate.balance;
    let own = m.fill_own + m.fill_on_hand;
    let mut out = Vec::new();
    if m.brought_in >= BOXED_LEAST.max(m.fill * BOXED) {
        let supplied = if m.left_over >= TRIFLE {
            // It has spoil, but not in time: without this the two figures seem at odds.
            format!(
                "Spoil on hand or dug by the time the banks are raised supplies only {} of the {} m³ they need; the rest of the cut comes too late",
                thousands(own),
                thousands(m.fill)
            )
        } else if own < TRIFLE {
            format!("Neither its cuttings nor the spoil on hand supply any of the {} m³ the banks need", thousands(m.fill))
        } else {
            format!(
                "The cuttings and the spoil on hand supply only {} of the {} m³ the banks need",
                thousands(own),
                thousands(m.fill)
            )
        };
        out.push(Block::Alarm(
            format!("FILL TO BRING IN  {} m³  {}", thousands(m.brought_in), m.brought_in_cost),
            format!("{supplied}. Striped in this colour on the map."),
        ));
    } else if m.brought_in >= TRIFLE {
        let words = format!(
            "Fill to bring in: {} m³, {}, of the {} m³ the banks need.",
            thousands(m.brought_in),
            m.brought_in_cost,
            thousands(m.fill)
        );
        out.push(Block::quiet(words));
    } else if m.fill >= TRIFLE {
        let from = if m.fill_on_hand >= TRIFLE { "its cuttings and the spoil on hand" } else { "its own cuttings" };
        let words = format!("No fill to bring in: {from} supply the {} m³ needed.", thousands(m.fill));
        out.push(Block::quiet(words));
    } else {
        out.push(Block::quiet("No fill to bring in: it has no banks to speak of."));
    }
    // The warning says it when there is too much.
    if m.left_over >= TRIFLE && !m.must_tip {
        let words = format!(
            "Spoil left over: {} m³. No more than {} m³ on hand at once, inside the limit of {}: none need be tipped.",
            thousands(m.left_over),
            thousands(m.most_on_hand),
            thousands(spoil_limit)
        );
        out.push(Block::quiet(words));
    }
    out
}

/// Dollars by what they are for.
fn headings(costs: &Costs) -> [(&'static str, Money); 11] {
    [
        ("Clearing", costs.clearing),
        ("Digging earth, placing fill", costs.earth),
        ("Digging rock", costs.rock),
        ("Fill brought in", costs.fill_brought),
        ("Track", costs.track),
        ("Bridges, culverts and tunnels", costs.structures),
        ("Walls, benching and drains", costs.shoring),
        ("Protection against hazards", costs.protection),
        ("Turnouts", costs.turnouts),
        ("Extra pay: shifts, weather", costs.premiums),
        ("Board for idle men", costs.board),
    ]
}

/// The lines of a ledger that have anything in them.
fn counted<'a>(rows: &[(&'a str, f64, &str)]) -> Vec<(&'a str, Words)> {
    let some = rows.iter().filter(|row| row.1 >= 0.5);
    some.map(|(label, n, unit)| (*label, Words::new(format!("{}{unit}", thousands(*n))))).collect()
}

/// How wide a column of sums is, in letters.
const SUM: usize = 11;

/// Names and sums, the last of them what the others come to.
fn sums(rows: Vec<(&str, Money)>) -> Block {
    let last = rows.len().saturating_sub(1);
    let entries = rows.into_iter().enumerate().map(|(i, (label, sum))| {
        let entry = Entry::new(vec![Words::new(label), Words::new(sum.to_string())]);
        if i == last { entry.total() } else { entry }
    });
    Block::table(vec![Column::rest("", 10), Column::figure("", SUM)], entries.collect())
}

fn trees(counts: &[u32]) -> f64 {
    f64::from(counts.iter().sum::<u32>())
}

/// Everything an estimate counts, for a plan: the money first.
fn figures(estimate: &Estimate) -> Vec<Block> {
    let (t, m, h) = (&estimate.total, &estimate.balance, &estimate.total.hours);
    let mut rows: Vec<(&str, Money)> = headings(&t.costs).into_iter().filter(|(_, sum)| *sum != Money::ZERO).collect();
    rows.push(("In all", estimate.cost()));
    let mut out = vec![Block::head("Cost"), sums(rows), Block::head("Earthwork")];
    let mut earth = counted(&[
        ("Earth to cut", m.cut_earth, " m³"),
        ("Rock to cut", m.cut_rock, " m³"),
        ("Bored from tunnels", m.bored, " m³"),
    ]);
    if earth.is_empty() {
        earth.push(("To cut", Words::new("none")));
    }
    earth.push(("Fill to place", Words::new(format!("{} m³", thousands(m.fill)))));
    if m.fill >= TRIFLE {
        earth.extend(counted(&[
            ("    from its own cuttings", m.fill_own, " m³"),
            ("    from spoil on hand", m.fill_on_hand, " m³"),
            ("    brought in", m.brought_in, " m³"),
        ]));
    }
    out.push(Block::facts(earth));

    let whole = |n: f64, unit: &str| Words::new(format!("{}{unit}", thousands(n)));
    let drill = &t.clearing.drill;
    out.push(Block::head("Clearing"));
    out.push(Block::facts(vec![
        ("Trees to fell", whole(trees(&t.clearing.fell), "")),
        ("Stumps to grub", whole(trees(&t.clearing.grub), "")),
        ("Loose rocks to drill and blast", Words::new(format!("{} ({} m³)", drill.count, thousands(drill.volume)))),
    ]));
    out.push(Block::head("Supplies"));
    let mut supplies = vec![
        ("Powder", whole(t.powder, " kg")),
        ("Rail", whole(t.materials.rail, " t")),
        ("Sleepers", whole(t.materials.sleepers, "")),
    ];
    let structures = counted(&[
        ("Timber for structures", t.materials.timber, " m³"),
        ("Stone for structures", t.materials.stone, " m³"),
        ("Iron for structures", t.materials.iron, " t"),
    ]);
    if structures.is_empty() {
        supplies.push(("For structures", Words::new("none")));
    }
    supplies.extend(structures);
    out.push(Block::facts(supplies));

    if h.total() > 0.0 {
        out.push(Block::head("Man-hours"));
        let mut hours = counted(&[
            ("Clearing", h.clearing, ""),
            ("Earth", h.earth, ""),
            ("Rock", h.rock, ""),
            ("Tunnels", h.tunnels, ""),
            ("Track", h.track, ""),
            ("Timberwork", h.trestles, ""),
            ("Masonry", h.masonry, ""),
            ("Ironwork", h.iron, ""),
            ("Turnouts", h.turnouts, ""),
        ]);
        hours.push(("In all", whole(h.total(), "")));
        out.push(Block::facts(hours));
    }
    out
}

/// What a project has taken beside what it was expected to.
fn compared(said: Option<&Estimate>, took: &Tally, done: bool) -> Vec<Block> {
    let empty = Tally::default();
    let expected = said.map_or(&empty, |e| &e.total);
    let columns = |what: &str| {
        vec![Column::rest(what, 10), Column::figure("Expected", SUM), Column::figure(if done { "Taken" } else { "So far" }, SUM)]
    };
    let line = |label: &str, a: String, b: String| Entry::new(vec![Words::new(label), Words::new(a), Words::new(b)]);
    let mut costs: Vec<Entry> = headings(&expected.costs)
        .into_iter()
        .zip(headings(&took.costs))
        .filter(|((_, a), (_, b))| *a != Money::ZERO || *b != Money::ZERO)
        .map(|((label, a), (_, b))| line(label, a.to_string(), b.to_string()))
        .collect();
    costs.push(line("In all", expected.costs.total().to_string(), took.costs.total().to_string()).total());
    let mut work = Vec::new();
    for (label, of) in [
        ("Earth cut, m³", (|t| t.earth) as fn(&Tally) -> f64),
        ("Rock cut, m³", |t| t.rock),
        ("Bored, m³", |t| t.bored),
        ("Fill, m³", |t| t.fill),
        ("    of it brought in", |t| t.fill_brought),
        ("Trees felled", |t| trees(&t.clearing.fell)),
        ("Powder, kg", |t| t.powder),
        ("Man-hours", |t| t.hours.total()),
    ] {
        if of(expected) >= 0.5 || of(took) >= 0.5 {
            work.push(line(label, thousands(of(expected)), thousands(of(took))));
        }
    }
    let mut out = vec![Block::head("Cost"), Block::table(columns(""), costs)];
    if !work.is_empty() {
        out.extend([Block::head("Work"), Block::table(columns(""), work)]);
    }
    out
}

// ---- The panel ----

/// The lines of a list that fit, and buttons to see the others if there are any.
fn window<T>(items: &[T], from: usize, list: List) -> (std::ops::Range<usize>, Vec<Button>) {
    let rows = ROWS[list as usize];
    let from = from.min(items.len().saturating_sub(1) / rows * rows);
    let to = (from + rows).min(items.len());
    let mut turn = Vec::new();
    if from > 0 {
        turn.push(Button::new("Earlier ones", Act::Project(Ask::Turn(list, from.saturating_sub(rows)))));
    }
    if to < items.len() {
        turn.push(Button::new(format!("{} more", items.len() - to), Act::Project(Ask::Turn(list, to))));
    }
    (from..to, turn)
}

pub fn ask(label: impl Into<String>, ask: Ask) -> Button {
    Button::new(label, Act::Project(ask))
}

/// The stages of a project, and the one it is at.
fn course(land: &World, project: &Project) -> Block {
    let by_gangs = land.rules.labour.is_some();
    let stages = if by_gangs { vec!["Planned", "Gang assigned", "Under way", "Finished"] } else { vec!["Planned", "Under way", "Finished"] };
    let at = match project.state() {
        ProjectState::Draft | ProjectState::Scheduled(_) => usize::from(by_gangs && !project.gangs().is_empty()),
        ProjectState::UnderWay => stages.len() - 2,
        ProjectState::Finished => stages.len() - 1,
    };
    Block::Course(stages, at)
}

fn project_sheet(sim: &Sim, desk: &Desk, selection: &Selection, tool: &Tool, project: &Project, around: &Around) -> Sheets {
    let land = &sim.land;
    let estimate = desk.estimate.as_ref().filter(|e| e.project == project.id());
    let open = project.is_open_to_change();
    let shown = desk.tab_of(project);
    let dealings = desk.land.view(project.id()).filter(|_| project.finished().is_none());
    let away = vec![Button::new("Go there", Act::Visit), ask("All projects", Ask::All), ask("Close", Ask::Close)];
    let head = vec![Block::title(project.name(), away), course(land, project)];

    let size = format!("{} in {}", metres(length_of(land, project)), plural(project.pieces().len(), "piece"));
    let standing = match (project.state(), project.finished()) {
        // The course over it says so already.
        (ProjectState::Draft, _) => None,
        (ProjectState::Scheduled(at), _) => Some(Words::toned(format!("Starts by itself {}", day(sim, at)), Tone::Good)),
        (_, Some(at)) => Some(Words::toned(format!("Finished {}", day(sim, at)), Tone::Good)),
        _ => {
            let since = project.started().map_or(String::new(), |at| format!(" since {}", day(sim, at)));
            Some(Words::toned(format!("Under way{since}"), Tone::Good))
        }
    };
    let mut facts: Ledger = standing.into_iter().map(|words| ("Standing", words)).collect();
    facts.push(("Line", Words::new(size)));
    let mut large = Vec::new();
    let mut said = Vec::new();
    if !open {
        facts.push(("Pieces open", Words::new(format!("{} of {}", pieces_open(land, project), project.pieces().len()))));
        let wants_land = dealings.is_some_and(|land| land.stops_at.is_some());
        said = progress_summary(sim, project, estimate, wants_land, &mut large, &mut facts);
    } else if let Some(estimate) = estimate {
        said = match shown {
            // The appraisal says the rest in its own words.
            Tab::Ways if desk.ways.section() == ways::Section::Works => fill_blocks(estimate, land.rules.spoil_limit),
            Tab::Ways => Vec::new(),
            _ => plan_summary(sim, estimate, &mut large, &mut facts),
        };
    }
    let mut body = Vec::new();
    if !large.is_empty() {
        body.push(Block::figures(large));
    }
    body.push(Block::facts(facts));
    body.extend(said);

    let tab = |label: &str, tab: Tab| ask(label, Ask::Show(tab)).chosen(shown == tab);
    let mut tabs = vec![
        tab("Pieces", Tab::Pieces),
        tab(if open { "Estimate" } else { "Against the estimate" }, Tab::Figures),
        tab("Crews", Tab::Crews),
    ];
    if open {
        tabs.push(tab("Ways to build", Tab::Ways));
    } else if dealings.is_some() {
        tabs.push(tab("Land", Tab::Land));
    }
    // Said on every tab but the one that says more of it.
    let on_land = shown == Tab::Land || (shown == Tab::Ways && desk.ways.section() == ways::Section::Land);
    if let Some(stop) = dealings.and_then(ways::stop_words).filter(|_| !on_land) {
        let to = if open { Ask::Section(ways::Section::Land) } else { Ask::Show(Tab::Land) };
        body.push(Block::row(Words::toned(stop, Tone::Warn), vec![ask("See the land", to)]));
    }
    body.push(Block::choices(tabs));
    match shown {
        Tab::Ways => body.extend(desk.ways.tab(sim, project, plan_of(land, project), &desk.land, around)),
        Tab::Land => match desk.land.blocks(sim, project.id(), None, |_| Vec::new()) {
            Some((standing, owners)) => body.extend(standing.into_iter().chain(owners)),
            None => body.extend(ways::unsurveyed(around)),
        },
        Tab::Pieces => body.extend(pieces_tab(sim, desk, tool, project, estimate)),
        Tab::Figures if open => body.extend(estimate.iter().flat_map(|e| figures(e))),
        Tab::Figures => {
            let took = land.project_tally(project.id()).unwrap_or_default();
            body.extend(compared(project.estimated(), &took, project.finished().is_some()));
        }
        Tab::Crews => body.extend(crews_tab(sim, desk, project, estimate)),
    }

    // Said beside the button that would set them waiting.
    let mut foot: Vec<Block> = dealings.filter(|_| open).and_then(|land| land.board_words()).map(Block::warn).into_iter().collect();
    // One button leads. Where the land is dealt for, dealing for it does, if it is wanted.
    let taken = on_land && dealings.is_some_and(ways::dealing_leads);
    foot.extend(closing(sim, selection, project, shown, taken));
    Sheets { head, body, foot }
}

/// Names, and what each comes to.
type Ledger = Vec<(&'static str, Words)>;

/// What always stands at the top for a plan: what it comes to in large figures, its dates in
/// the ledger, and under them its fill and what is wrong.
fn plan_summary(sim: &Sim, estimate: &Estimate, large: &mut Ledger, facts: &mut Ledger) -> Vec<Block> {
    let short = estimate.warnings.iter().any(|w| matches!(w, Warning::ShortOfFunds(_)));
    large.push(("Cost", Words::toned(estimate.cost().to_string(), if short { Tone::Warn } else { Tone::Plain })));
    large.push(("In hand", Words::new(sim.land.company.funds.to_string())));
    let mut out = fill_blocks(estimate, sim.land.rules.spoil_limit);
    if let (Some(starts), Some(finishes)) = (estimate.starts, estimate.finishes) {
        large.push(("Takes", Words::new(plural((finishes - starts).as_days().ceil() as usize, "day"))));
        facts.push(("Ground broken", Words::new(day(sim, starts))));
        facts.push(("Open", Words::new(day(sim, finishes))));
        out.push(Block::quiet(format!("The dates are for work {SUPPOSED}.")));
    }
    out.extend(estimate.warnings.iter().map(|warning| Block::warn(warning_words(sim, warning))));
    out
}

/// The same for one that is started. `wants_land` while some of the ground is not the
/// company's, when no date can be put to it.
fn progress_summary(
    sim: &Sim,
    project: &Project,
    estimate: Option<&Estimate>,
    wants_land: bool,
    large: &mut Ledger,
    facts: &mut Ledger,
) -> Vec<Block> {
    let land = &sim.land;
    let said = project.estimated();
    let expected = said.and_then(|e| e.finishes);
    let done = project.finished().is_some();
    if !done {
        let jobs: Vec<&Job> = land.jobs.iter().filter(|j| j.project() == Some(project.id())).collect();
        let doing = doing(sim, &jobs);
        let tone = if doing.starts_with("STOPPED") { Tone::Warn } else { Tone::Plain };
        facts.push(("Now", Words::toned(ways::capital(&doing), tone)));
    }
    if let (Some(took), Some(said)) = (land.project_tally(project.id()), said) {
        large.push((if done { "Cost" } else { "Cost so far" }, Words::new(took.costs.total().to_string())));
        large.push(("Expected cost", Words::new(said.cost().to_string())));
    }
    if done {
        facts.extend(expected.map(|at| ("Expected to be done", Words::toned(day(sim, at), Tone::Quiet))));
        return Vec::new();
    }
    if wants_land {
        return vec![Block::quiet("When it will be done cannot be told until the land is had.")];
    }
    let when = |at: Option<GameTime>| at.map_or("cannot be told".to_string(), |at| day(sim, at));
    facts.push(("Done by", Words::new(when(estimate.and_then(|e| e.finishes)))));
    facts.push(("Expected at the start", Words::toned(when(expected), Tone::Quiet)));
    let mut out = vec![Block::quiet(format!("The dates are for work {SUPPOSED}."))];
    out.extend(estimate.iter().flat_map(|e| &e.warnings).map(|warning| Block::warn(warning_words(sim, warning))));
    out
}

/// What stands on a piece: "trestle 60 m, tunnel 200 m".
fn structure_words(piece: &PieceEstimate) -> String {
    let lengths = [(StructureKind::Trestle, "trestle"), (StructureKind::Tunnel, "tunnel")].map(|(kind, word)| {
        let length: f64 = piece.structures.iter().filter(|st| st.kind == kind).map(|st| st.length()).sum();
        (length > 0.0).then(|| format!("{word} {length:.0} m"))
    });
    lengths.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

fn pieces_tab(sim: &Sim, desk: &Desk, tool: &Tool, project: &Project, estimate: Option<&Estimate>) -> Vec<Block> {
    let land = &sim.land;
    let Some(estimate) = estimate else { return Vec::new() };
    let open = project.is_open_to_change();
    let mut out = vec![Block::head("Pieces of the line")];
    let (shown, turn) = window(&estimate.pieces, desk.turned[List::Pieces as usize], List::Pieces);
    let mut lines = Vec::new();
    for i in shown {
        let piece = &estimate.pieces[i];
        let mut last = Words::new(structure_words(piece));
        if !open {
            let state = match land.track.edge(piece.edge).map(|e| e.state) {
                Some(EdgeState::Open) => "open".to_string(),
                Some(EdgeState::Building { progress, .. }) => format!("{progress:.0} m laid"),
                _ => land.jobs.iter().find(|j| j.edge == piece.edge).map_or(String::new(), |j| stopped_words(sim, j.status, j.edge)),
            };
            let apart = if last.0[0].0.is_empty() || state.is_empty() { "" } else { "; " };
            last = last.then(format!("{apart}{state}"), Tone::Quiet);
        }
        let entry = Entry::new(vec![
            Words::toned((i + 1).to_string(), Tone::Quiet),
            Words::new(metres(piece.length)),
            Words::new(format!("{:.1}", piece.survey.max_cut.max(0.0))),
            Words::new(format!("{:.1}", piece.survey.max_fill.max(0.0))),
            last,
        ]);
        let remove = open.then(|| ask(format!("Remove {}", i + 1), Ask::Remove(piece.edge)));
        lines.push((entry.buttons(remove.into_iter().collect()), Vec::new()));
    }
    let columns = vec![
        Column::figure("", 2),
        Column::figure("Length", 7),
        Column::figure("Cut, m", 6),
        Column::figure("Fill, m", 6),
        Column::rest("", 6),
    ];
    out.extend(sheet::list(columns, if open { REMOVE_ROOM } else { 0.0 }, lines));
    if !turn.is_empty() {
        out.push(Block::buttons(turn));
    }
    let adding = tool.mode == Mode::Track && tool.draft == Some(project.id());
    let add = (open && !adding).then(|| ask("Add track (T)", Ask::Extend(project.id())));
    out.push(Block::row(
        Words::toned("Cuttings at their deepest and banks at their highest.", Tone::Quiet),
        add.into_iter().collect(),
    ));
    if !open {
        return out;
    }
    let joints = joints(land, project.id());
    if joints.is_empty() {
        return out;
    }
    out.push(Block::head("Joints"));
    out.push(Block::quiet("Lower one to cut more and fill less; raise it for the reverse."));
    // The one picked is always among those shown.
    let (shown, turn) = window(&joints, desk.turned[List::Pieces as usize], List::Pieces);
    let picks: Vec<Button> = joints
        .iter()
        .enumerate()
        .filter(|(i, (node, _))| shown.contains(i) || tool.joint == Some(*node))
        .map(|(_, (node, name))| {
            let chosen = tool.joint == Some(*node);
            ask(joint_label(name), Ask::Joint((!chosen).then_some(*node))).chosen(chosen)
        })
        .collect();
    out.push(Block::choices(picks));
    let picked = tool.joint.and_then(|node| Some((land.track.node(node)?, joints.iter().find(|j| j.0 == node)?)));
    if let Some((node, (_, name))) = picked {
        let over = node.height - land.terrain.height_at(node.position.x, node.position.y);
        let stands = if over.abs() < 0.05 {
            "level with the ground".to_string()
        } else {
            format!("{:.1} m {} the ground", over.abs(), if over > 0.0 { "above" } else { "below" })
        };
        out.push(Block::row(
            Words::new(format!("{}: {stands}", joint_label(name))),
            vec![ask(format!("Raise {RAISE} m (R)"), Ask::Raise(1)), ask(format!("Lower {RAISE} m (F)"), Ask::Raise(-1))],
        ));
    }
    // The list of pieces has buttons of its own to turn both, if it is long enough.
    if !turn.is_empty() && estimate.pieces.len() <= ROWS[List::Pieces as usize] {
        out.push(Block::buttons(turn));
    }
    out
}

/// "Joint 1-2", "End of 3".
fn joint_label(name: &str) -> String {
    match name.strip_prefix("end") {
        Some(rest) => format!("End{rest}"),
        None => format!("Joint {name}"),
    }
}

/// A gang, what it has and what it is about.
fn gang_entry(sim: &Sim, labour: &Labour, gang: &Gang, tone: Tone) -> Entry {
    Entry::new(vec![
        Words::toned(gang.name(), tone)
            .then(format!(": {}", gang_words(labour, gang)), Tone::Plain)
            .then(format!("\nNow: {}", gang_doing(sim, gang)), Tone::Quiet),
    ])
}

fn crews_tab(sim: &Sim, desk: &Desk, project: &Project, estimate: Option<&Estimate>) -> Vec<Block> {
    let land = &sim.land;
    let Some(labour) = &land.rules.labour else {
        return vec![
            Block::head("Crews"),
            Block::text(Words::new(format!(
                "The company has {}, {} at work now. Free crews take the work by themselves once it is started, one to a piece, and work day and night in any weather.",
                plural(land.company.crews as usize, "crew"),
                land.crews_working()
            ))),
        ];
    };
    let id = project.id();
    let done = project.finished().is_some();
    let mut out = vec![Block::head("Gangs")];
    let gangs = land.gangs();
    let (shown, turn) = window(gangs, desk.turned[List::Gangs as usize], List::Gangs);
    let listed = &gangs[shown];
    // While nobody is assigned, one who has nothing to do is what the panel leads with.
    let first = listed.iter().find(|g| g.status() == GangStatus::NoWork).or(listed.first());
    let first = first.filter(|_| project.gangs().is_empty()).map(|g| g.id);
    let lines = listed.iter().map(|gang| {
        let on = project.gangs().contains(&gang.id);
        let label = format!("{} {}", if on { "Take off" } else { "Assign" }, short(gang));
        let button = Button { lead: first == Some(gang.id), ..ask(label, Ask::Assign(id, gang.id, !on)).chosen(on) };
        let entry = gang_entry(sim, labour, gang, if on { Tone::Good } else { Tone::Plain });
        (entry.buttons(if done { Vec::new() } else { vec![button] }), Vec::new())
    });
    out.extend(sheet::list(vec![Column::rest("", 10)], if done { 0.0 } else { ASSIGN_ROOM }, lines.collect()));
    if !turn.is_empty() {
        out.push(Block::buttons(turn));
    }
    if done {
        return out;
    }
    for other in estimate.iter().flat_map(|e| &e.other_work).filter(|o| !o.jobs.is_empty()) {
        let Some(gang) = land.gang(other.gang) else { continue };
        let first = other.jobs.first().map_or(String::new(), |e| piece_name(land, *e));
        let more = if other.jobs.len() > 1 { format!(" and {} more", other.jobs.len() - 1) } else { String::new() };
        out.push(Block::warn(format!(
            "{} also has {first}{more} to do: it works on that until this starts, and goes back to it after.",
            gang.name()
        )));
    }
    out.push(hire_row(labour, Some(id), gangs.is_empty()));
    let pattern = project.pattern().unwrap_or(land.company.pattern);
    out.push(Block::head("Hours"));
    out.push(Block::choices(
        [
            ("Day shift", WorkPattern::DAY_SHIFT),
            ("Two shifts", WorkPattern::TWO_SHIFTS),
            ("Round the clock", WorkPattern::ROUND_THE_CLOCK),
        ]
        .into_iter()
        .map(|(label, hours)| ask(label, Ask::Hours(id, hours)).chosen(hours == pattern))
        .collect(),
    ));
    out.push(Block::text(Words::new(pattern_words(labour, &pattern))));
    out
}

fn hire_row(labour: &Labour, project: Option<ProjectId>, lead: bool) -> Block {
    let price = Money::dollars(f64::from(labour.gang_men) * labour.hire_cost);
    Block::row(
        Words::toned(
            format!(
                "A contract gang of {}: {price} to bring it here, and {} on its wages",
                labour.gang_men,
                percent_words(labour.contract_premium)
            ),
            Tone::Quiet,
        ),
        vec![Button { lead, ..ask("Hire a gang", Ask::Hire(project)) }],
    )
}

/// The buttons at the foot: starting it, putting a date to it, doing away with it. The next
/// thing to do leads, unless something above has `taken` that place.
fn closing(sim: &Sim, selection: &Selection, project: &Project, shown: Tab, taken: bool) -> Vec<Block> {
    let id = project.id();
    let nobody = unstaffed(&sim.land, id).filter(|_| project.finished().is_none());
    // On the tab where one is chosen, the choice itself leads.
    let assign = (nobody.is_some() && shown != Tab::Crews)
        .then(|| Button { lead: !taken, ..ask("Assign a gang", Ask::Show(Tab::Crews)) });
    if !project.is_open_to_change() {
        return assign.into_iter().map(|button| Block::buttons(vec![button])).collect();
    }
    let discard = Deed::DiscardProject(id);
    if selection.asking == Some(discard) {
        let words = format!("Discard the whole plan, {} of it?", plural(project.pieces().len(), "piece"));
        return sure(words, "Yes, discard it", discard).into();
    }
    let mut start: Vec<Button> = assign.into_iter().collect();
    let now = Button { lead: nobody.is_none() && !taken, ..ask("Start work now", Ask::Start(id)) };
    let staffed = nobody.is_none();
    start.push(now.only_if(staffed, nobody.unwrap_or_default()));
    match project.state() {
        ProjectState::Scheduled(_) => start.push(ask("Take back the date", Ask::Schedule(id, None))),
        // A date can be put to it once there is somebody to keep it.
        _ if !staffed => {}
        _ => start.extend(dates(sim).into_iter().map(|at| ask(format!("Start {}", day(sim, at)), Ask::Schedule(id, Some(at))))),
    }
    vec![Block::Ends(start, vec![Button::new("Discard", Act::Ask(discard))])]
}

/// Asks whether the player means something dear.
fn sure(words: String, yes: &str, deed: Deed) -> [Block; 2] {
    [Block::warn(words), Block::buttons(vec![Button::new(yes, Act::Do(deed)), Button::new("No", Act::Unask)])]
}

/// The dates offered to start on: next Monday and the first of next month.
fn dates(sim: &Sim) -> Vec<GameTime> {
    let (calendar, now) = (sim.calendar(), sim.now());
    let monday = calendar.next_on(now + Span::SECOND, Weekdays::of(&[Weekday::Monday]), TimeOfDay::MIDNIGHT);
    let first = calendar.next_month_start(now);
    let mut out: Vec<GameTime> = monday.into_iter().chain([first]).collect();
    out.sort();
    out.dedup();
    out
}

/// The company's construction page: every project, and the gangs.
fn construction_sheet(sim: &Sim, desk: &Desk, selection: &Selection) -> Sheets {
    let land = &sim.land;
    let head = vec![Block::title("Construction", vec![Button::new("Back", Act::Page(Page::Main)), ask("Close", Ask::Close)])];
    let mut out = vec![Block::head("Projects")];
    let mut projects: Vec<&Project> = land.projects.iter().collect();
    projects.sort_by_key(|p| (state_order(p.state()), std::cmp::Reverse(p.finished())));
    if projects.is_empty() {
        out.push(Block::quiet("Nothing is planned. T takes up the track tool."));
    }
    let (shown, turn) = window(&projects, desk.turned[List::Projects as usize], List::Projects);
    let lines = projects[shown].iter().map(|project| {
        let words = Words::new(project.name()).then(format!("\n{}", progress_words(sim, project)), Tone::Quiet);
        let open = Button::new(format!("Open {}", project.name()), Act::Select(Pick::Project(project.id())));
        (Entry::new(vec![words]).buttons(vec![open]), Vec::new())
    });
    out.extend(sheet::list(vec![Column::rest("", 10)], OPEN_ROOM, lines.collect()));
    if !turn.is_empty() {
        out.push(Block::buttons(turn));
    }
    let loose: Vec<&Job> = land.jobs.iter().filter(|job| job.project().is_none()).collect();
    if !loose.is_empty() {
        let words = format!("Ordered outside any project, {}: {}", plural(loose.len(), "piece"), doing(sim, &loose));
        out.push(Block::text(Words::new(words)));
    }

    match &land.rules.labour {
        None => {
            out.push(Block::head("Crews"));
            out.push(Block::text(Words::new(format!(
                "{}, {} at work. Free crews take whatever is started.",
                plural(land.company.crews as usize, "crew"),
                land.crews_working()
            ))));
        }
        Some(labour) => out.extend(gangs_part(sim, desk, selection, labour)),
    }
    Sheets { head, body: out, foot: vec![Block::buttons(vec![ask("Plan a new line", Ask::New).lead()])] }
}

fn gangs_part(sim: &Sim, desk: &Desk, selection: &Selection, labour: &Labour) -> Vec<Block> {
    let land = &sim.land;
    let mut out = vec![Block::head("Gangs")];
    let gangs = land.gangs();
    let (shown, turn) = window(gangs, desk.turned[List::Gangs as usize], List::Gangs);
    // Choosing tools for one gang takes the room the others had.
    let equipped = desk.equipping.filter(|id| land.gang(*id).is_some());
    let listed: Vec<&Gang> = match equipped {
        Some(id) => gangs.iter().filter(|g| g.id == id).collect(),
        None => gangs[shown].iter().collect(),
    };
    let lines = listed.into_iter().map(|gang| {
        let equipping = equipped == Some(gang.id);
        let label = if equipping { "Done with" } else { "Equip" };
        let entry = gang_entry(sim, labour, gang, Tone::Plain).buttons(vec![
            ask(format!("{label} {}", short(gang)), Ask::Equip((!equipping).then_some(gang.id))).chosen(equipping),
            Button::new(format!("Disband {}", short(gang)), Act::Ask(Deed::DisbandGang(gang.id))),
        ]);
        // What is asked about a gang is asked under it.
        let under = match selection.asking {
            Some(deed @ Deed::DisbandGang(id)) if id == gang.id => {
                let words = format!("Pay off {}? What it is part-way through is left for others.", gang.name());
                sure(words, "Yes, pay it off", deed).into()
            }
            Some(deed @ Deed::BuyOutfit(id, outfit)) if id == gang.id => labour.outfit(outfit).map_or(Vec::new(), |outfit| {
                let words = format!(
                    "Buy {} for {} at {}, of {} in hand? The tools it has now are worth nothing after.",
                    outfit.name.to_lowercase(),
                    gang.name(),
                    Money::dollars(outfit.price),
                    land.company.funds
                );
                sure(words, "Yes, buy it", deed).into()
            }),
            _ if equipping => outfits(labour, gang),
            _ => Vec::new(),
        };
        (entry, under)
    });
    out.extend(sheet::list(vec![Column::rest("", 10)], EQUIP_ROOM, lines.collect()));
    if !turn.is_empty() && equipped.is_none() {
        out.push(Block::buttons(turn));
    }
    out.push(hire_row(labour, None, false));
    out
}

/// The tools a gang could have, each with the button that buys it.
fn outfits(labour: &Labour, gang: &Gang) -> Vec<Block> {
    let mut out = vec![Block::head(format!("Tools for {}", gang.name()))];
    let lines = labour.outfits.iter().enumerate().filter(|(_, outfit)| outfit.price > 0.0).map(|(i, outfit)| {
        let id = OutfitId(i);
        let words = Words::new(format!("{}, {}", outfit.name, Money::dollars(outfit.price)))
            .then(format!("\n{}", outfit.description), Tone::Quiet);
        let entry = if id == gang.outfit() {
            Entry::new(vec![words.then("\nIt has these.", Tone::Good)])
        } else {
            let buy = Button::new(format!("Buy {}", outfit.name.to_lowercase()), Act::Ask(Deed::BuyOutfit(gang.id, id)));
            Entry::new(vec![words]).buttons(vec![buy])
        };
        (entry, Vec::new())
    });
    out.extend(sheet::list(vec![Column::rest("", 10)], OPEN_ROOM, lines.collect()));
    out
}

/// Every project and gang, for the script's `notes`.
pub fn notes(sim: &Sim) -> Vec<String> {
    let land = &sim.land;
    let mut out = Vec::new();
    for project in &land.projects {
        let took = land.project_tally(project.id()).unwrap_or_default();
        let said = project.estimated().map_or("no estimate kept".to_string(), |e| format!("{} expected", e.cost()));
        let gangs: Vec<&str> = project.gangs().iter().filter_map(|g| land.gang(*g)).map(Gang::name).collect();
        out.push(format!(
            "{}: {}; {} so far, {said}; assigned: {}; hours {:?}",
            project.name(),
            progress_words(sim, project),
            took.costs.total(),
            if gangs.is_empty() { "nobody".to_string() } else { gangs.join(", ") },
            project.pattern().map(|p| p.shifts)
        ));
    }
    if let Some(labour) = &land.rules.labour {
        out.extend(land.gangs().iter().map(|g| format!("{}: {}; {}", g.name(), gang_words(labour, g), gang_doing(sim, g))));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::Part;
    use logistically_land::{MassBalance, alignment::direction};

    fn estimate(balance: MassBalance) -> Estimate {
        Estimate {
            project: ProjectId(1),
            made: GameTime(0),
            length: 0.0,
            pieces: Vec::new(),
            total: Tally::default(),
            balance,
            starts: None,
            finishes: None,
            other_work: Vec::new(),
            warnings: Vec::new(),
        }
    }

    #[test]
    fn fill_to_bring_in_is_boxed_and_fill_at_hand_is_not() {
        let short = MassBalance {
            fill: 20_500.0,
            fill_own: 8_000.0,
            fill_on_hand: 100.0,
            brought_in: 12_400.0,
            brought_in_cost: Money::dollars(2_480.0),
            ..default()
        };
        let blocks = fill_blocks(&estimate(short), 40_000.0);
        let Block::Alarm(head, rest) = &blocks[0] else { panic!("{blocks:?}") };
        assert_eq!(head, "FILL TO BRING IN  12,400 m³  $2,480");
        assert!(rest.contains("only 8,100 of the 20,500 m³"), "{rest}");
        let enough = MassBalance { fill: 500.0, fill_own: 500.0, ..default() };
        let blocks = fill_blocks(&estimate(enough), 40_000.0);
        assert!(matches!(&blocks[0], Block::Part(Part::Small(words)) if words.text().starts_with("No fill to bring in")));
    }

    #[test]
    fn long_lists_are_shown_a_page_at_a_time() {
        let rows = ROWS[List::Pieces as usize];
        let items = vec![0; rows * 2 + 1];
        assert_eq!(window(&items[..rows], 0, List::Pieces), (0..rows, Vec::new()));
        let (shown, turn) = window(&items, rows, List::Pieces);
        assert_eq!((shown, turn.len()), (rows..rows * 2, 2));
        // A list that has grown shorter than where it was turned to.
        assert_eq!(window(&items[..3], rows * 2, List::Pieces).0, 0..3);
        assert_eq!(window(&items[..0], 0, List::Pieces).0, 0..0);
    }

    #[test]
    fn joints_are_named_by_the_pieces_that_meet_there() {
        let mut land = World::new(1870, 1870);
        let mut project = None;
        for _ in 0..2 {
            let end = *land.anchors().last().unwrap();
            let target = end.position + direction(end.heading) * 700.0;
            let clean = [0.0f32, 4.0, -4.0, 8.0, -8.0, 12.0, -12.0]
                .into_iter()
                .filter_map(|lift| land.propose(end.anchor, target, lift))
                .find(|p| p.problems.is_empty());
            project = Some(land.plan_proposal(project, &clean.unwrap()).unwrap().project);
        }
        let names: Vec<String> = joints(&land, project.unwrap()).into_iter().map(|j| j.1).collect();
        assert_eq!(names, ["1-2", "end of 2"]);
    }

    #[test]
    fn premiums_are_told_only_where_they_are_paid() {
        let labour = Labour::default();
        assert!(pattern_words(&labour, &WorkPattern::DAY_SHIFT).ends_with("No extra pay."));
        let nights = pattern_words(&labour, &WorkPattern::ROUND_THE_CLOCK);
        assert!(nights.contains("3 shifts of 8 hours from 06:00") && nights.contains("the third 20%"), "{nights}");
    }
}
