//! The company's reports: its money, and lists of everything it runs, serves and builds.
//! One is open at a time, in the room on the left, each on its own key. A report is a
//! function of the simulation and of how the player has it set out ([`Desk`]) to a list of
//! [`Part`]s; nothing it shows is kept here.
//!
//! To add one, give [`Report`] another name and [`page`] the function that makes it.
mod charters;
mod forest;
mod line;
mod lists;
mod money;
mod news;
pub mod water;

pub use lists::at_work;
pub use lists::held_by;
pub use line::{Order, order};
pub use news::{go_to, tone};

use crate::{
    inspect::Selection,
    served::Served,
    shell::{Filling, Open, Shell, scrolling},
    sim::Sim,
    sheet::{Tone, Words},
    table::{self, Button, Cell, Column, Line, Part, Sorted, Stack, Wide},
    ui::{Act, panel, panel_node},
};
use bevy::{platform::collections::HashMap, prelude::*};
use logistically_sim::{NewsKind, Reckoning, WaterUser};

/// Real seconds between looks at the simulation while a report is open.
const EVERY: f32 = 1.0;
/// The widest any report gets, in points: past this a line is long to follow across.
const WIDEST: f32 = 1180.0;
/// Points of a report's width that its edges, its padding and its scroll bar take.
const ROUND: f32 = 44.0;
/// Lines of a list shown at first, and how many more each time more are asked for.
const LINES: usize = 40;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Report {
    Money,
    Trains,
    Stations,
    Industry,
    Towns,
    Building,
    Contracts,
    News,
    Keys,
}

impl Report {
    pub const ALL: [Report; 9] = [
        Report::Money,
        Report::Trains,
        Report::Stations,
        Report::Industry,
        Report::Towns,
        Report::Building,
        Report::Contracts,
        Report::News,
        Report::Keys,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Report::Money => "Money",
            Report::Trains => "Trains",
            Report::Stations => "Stations",
            Report::Industry => "Industry",
            Report::Towns => "Towns",
            Report::Building => "Building",
            Report::Contracts => "Contracts",
            Report::News => "News",
            Report::Keys => "Keys",
        }
    }

    /// The key that opens it, and how it is written.
    pub fn key(self) -> (KeyCode, &'static str) {
        match self {
            Report::Money => (KeyCode::KeyO, "O"),
            Report::Trains => (KeyCode::KeyX, "X"),
            Report::Stations => (KeyCode::KeyH, "H"),
            Report::Industry => (KeyCode::KeyI, "I"),
            Report::Towns => (KeyCode::KeyP, "P"),
            Report::Building => (KeyCode::KeyU, "U"),
            Report::Contracts => (KeyCode::KeyK, "K"),
            Report::News => (KeyCode::KeyN, "N"),
            Report::Keys => (KeyCode::Slash, "?"),
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Report::Money => "Income, balance sheet, cash flow, what each train and route earns, charters and land",
            Report::Trains => "Every train: where it is, what it does and what it earns",
            Report::Stations => "Every station: what waits there and how often a train calls; and who draws water, and from where",
            Report::Industry => "Every business: what it makes, and what holds it back; and what has been cut from the forest, and by whom",
            Report::Towns => "Every town: its people, its growth and what it lacks",
            Report::Building => "Construction projects and gangs, the upkeep of structures, and what has struck the line",
            Report::Contracts => "Terms waiting for an answer, aid on offer, and contracts signed",
            Report::News => "Everything that has happened",
            Report::Keys => "What every key does",
        }
    }

    /// How wide it gets, in points: as wide as its fullest page has use for, and the same
    /// for every page, so that the buttons for them stay where they are.
    fn wide(self, sim: &Sim) -> f32 {
        match self {
            Report::Money => money::wide(sim),
            Report::Trains => 920.0,
            Report::Stations => 1040.0,
            Report::Industry => WIDEST,
            Report::Towns => 1000.0,
            Report::Building | Report::Contracts => 940.0,
            Report::News => 860.0,
            Report::Keys => 980.0,
        }
        .min(WIDEST)
    }

    /// The pages it has, if more than one.
    fn tabs(self) -> &'static [&'static str] {
        match self {
            Report::Money => &["Overview", "Income statement", "Balance sheet", "Cash flow", "By train", "By route", "Charters and land"],
            Report::Stations => &["Stations", "Water"],
            Report::Industry => &["Industry", "Forest"],
            Report::Building => &["Projects and gangs", "Structures", "Hazards"],
            _ => &[],
        }
    }
}

/// Something asked of the report that is open.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ask {
    Tab(usize),
    /// Sort by a column, or the other way if it is sorted by that already.
    Sort(usize),
    Reckon(Reckoning),
    /// Show news of one kind, or of all.
    Only(Option<NewsKind>),
    /// Show only what the railway serves, or everything.
    Served(bool),
    More,
    /// Show a structure of the line, and go to where it is.
    Structure(Structure),
    /// Show a stretch of the hazard record by its number, and go there.
    Stretch(usize, (f32, f32)),
    /// Show the year of one who draws water, and go there.
    Water(WaterUser, (f32, f32)),
    /// Ask whether an order is meant, or take the question back.
    Weigh(Option<Order>),
    Give(Order),
    /// Have everything renewed as it falls due, or not.
    RenewAsDue(bool),
}

/// Names a structure to the simulation, and says where it is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Structure {
    pub edge: logistically_land::EdgeId,
    pub what: logistically_land::Keeping,
    pub from: f64,
    pub at: (f32, f32),
}

/// Where the camera goes when this is asked, if anywhere.
pub fn place_of(ask: Ask) -> Option<bevy::math::DVec2> {
    match ask {
        Ask::Structure(Structure { at: (east, south), .. }) | Ask::Stretch(_, (east, south)) | Ask::Water(_, (east, south)) => {
            Some(bevy::math::DVec2::new(f64::from(east), f64::from(south)))
        }
        _ => None,
    }
}

/// How the player has the reports set out.
#[derive(Resource)]
struct Desk {
    /// The page each report was last turned to.
    tabs: HashMap<Report, usize>,
    /// The column each page is sorted by, and whether downward, where the player chose.
    sorts: HashMap<(Report, usize), (usize, bool)>,
    /// What the page open now was sorted by when last drawn.
    sorted: Option<(usize, bool)>,
    reckoning: Reckoning,
    only: Option<NewsKind>,
    served: bool,
    lines: usize,
    structure: Option<Structure>,
    stretch: Option<usize>,
    water: Option<WaterUser>,
    /// An order the player has been asked about.
    weighing: Option<Order>,
}

impl Default for Desk {
    fn default() -> Desk {
        Desk {
            tabs: HashMap::default(),
            sorts: HashMap::default(),
            sorted: None,
            reckoning: Reckoning::Month,
            only: None,
            served: false,
            lines: LINES,
            structure: None,
            stretch: None,
            water: None,
            weighing: None,
        }
    }
}

impl Desk {
    fn tab(&self, report: Report) -> usize {
        self.tabs.get(&report).copied().unwrap_or(0)
    }
}

/// What a page is made from.
struct View<'a> {
    sim: &'a Sim,
    served: &'a Served,
    desk: &'a Desk,
    selection: &'a Selection,
    report: Report,
    tab: usize,
    /// Points across that there are for it.
    wide: f32,
}

#[derive(Component)]
struct Panel;

#[derive(Component)]
struct Head;

#[derive(Component)]
struct Body;

pub struct ReportsPlugin;

impl Plugin for ReportsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Desk>()
            .init_resource::<Served>()
            .add_systems(Startup, spawn)
            .add_systems(crate::sim::Replaced, |mut desk: ResMut<Desk>| *desk = Desk::default())
            .add_systems(Update, (act, show).chain().after(crate::sim::tick));
    }
}

fn spawn(mut commands: Commands, shell: Res<Shell>) {
    let panel = commands
        .spawn((
            Name::new("Report"),
            Panel,
            ChildOf(shell.left),
            panel_node(Node {
                width: percent(100),
                max_width: px(WIDEST),
                min_height: px(0),
                flex_shrink: 1.0,
                flex_direction: FlexDirection::Column,
                row_gap: px(10),
                display: Display::None,
                ..default()
            }),
            panel(),
        ))
        .id();
    commands.spawn((Head, Stack::default(), table::column(), ChildOf(panel)));
    let inside = scrolling(&mut commands, panel);
    commands.spawn((Body, Stack::default(), table::column(), ChildOf(inside)));
}

fn act(mut acts: MessageReader<Act>, open: Res<Open>, mut desk: ResMut<Desk>, mut scrolled: Query<&mut ScrollPosition>, body: Single<&ChildOf, With<Body>>) {
    let report = match open.0 {
        Some(Filling::Report(report)) => Some(report),
        _ => None,
    };
    let mut anew = open.is_changed();
    for act in acts.read() {
        let (Act::Report(ask), Some(report)) = (act, report) else { continue };
        let tab = desk.tab(report);
        match *ask {
            Ask::Tab(tab) => {
                desk.tabs.insert(report, tab);
                anew = true;
            }
            Ask::Sort(by) => {
                let down = match desk.sorted {
                    Some((same, down)) if same == by => !down,
                    _ => true,
                };
                desk.sorts.insert((report, tab), (by, down));
            }
            Ask::Reckon(by) => desk.reckoning = by,
            Ask::Only(kind) => {
                desk.only = kind;
                anew = true;
            }
            Ask::Served(served) => {
                desk.served = served;
                anew = true;
            }
            Ask::More => desk.lines += LINES,
            Ask::Structure(structure) => (desk.structure, desk.weighing) = (Some(structure), None),
            Ask::Stretch(number, _) => (desk.stretch, desk.weighing) = (Some(number), None),
            Ask::Water(user, _) => desk.water = Some(user),
            Ask::Weigh(order) => desk.weighing = order,
            // Carried out with the other orders; the report only looks again.
            Ask::Give(_) | Ask::RenewAsDue(_) => desk.weighing = None,
        }
    }
    if anew {
        desk.lines = LINES;
        // Another page is read from its top.
        if let Ok(mut at) = scrolled.get_mut(body.parent()) {
            at.y = 0.0;
        }
    }
}

fn show(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<Sim>,
    open: Res<Open>,
    mut desk: ResMut<Desk>,
    selection: Res<Selection>,
    served: Res<Served>,
    shell: Res<Shell>,
    room: Query<&ComputedNode>,
    mut panel: Single<&mut Node, With<Panel>>,
    mut head: Single<(Entity, &mut Stack), (With<Head>, Without<Body>)>,
    mut body: Single<(Entity, &mut Stack), (With<Body>, Without<Head>)>,
    mut next: Local<f32>,
) {
    let now = time.elapsed_secs();
    let Some(Filling::Report(report)) = open.0 else {
        if panel.display != Display::None {
            panel.display = Display::None;
            // Emptied when it is hidden, so that no button is left behind.
            table::fill(&mut commands, head.0, &mut head.1, Vec::new());
            table::fill(&mut commands, body.0, &mut body.1, Vec::new());
        }
        return;
    };
    if !(open.is_changed() || desk.is_changed() || selection.is_changed() || now >= *next) {
        return;
    }
    *next = now + EVERY;
    panel.display = Display::Flex;
    let wide = room.get(shell.left).map_or(WIDEST, |node| node.size.x * node.inverse_scale_factor).min(report.wide(&sim));
    panel.max_width = px(report.wide(&sim));
    let tab = desk.tab(report);
    let view = View { sim: &sim, served: &served, desk: &desk, selection: &selection, report, tab, wide: wide - ROUND };
    let (parts, sorted) = page(&view);
    let mut buttons: Vec<Button> = report
        .tabs()
        .iter()
        .enumerate()
        .map(|(i, name)| Button::new(*name, Act::Report(Ask::Tab(i))).chosen(i == tab))
        .collect();
    buttons.push(Button::new("Close", Act::Open(Filling::Report(report))).tip(format!("{} or Esc", report.key().1)));
    let heading = vec![Part::Title(report.name().into(), buttons)];
    table::fill(&mut commands, head.0, &mut head.1, heading);
    table::fill(&mut commands, body.0, &mut body.1, parts);
    // Said without waking everything that looks for a change.
    desk.bypass_change_detection().sorted = sorted;
}

type Made = (Vec<Part>, Option<(usize, bool)>);

fn page(view: &View) -> Made {
    match (view.report, view.tab) {
        (Report::Money, 1) => (money::income(view), None),
        (Report::Money, 2) => (money::balance(view), None),
        (Report::Money, 3) => (money::cash(view), None),
        (Report::Money, 4) => money::by_train(view),
        (Report::Money, 5) => money::by_route(view),
        (Report::Money, 6) => (charters::page(view), None),
        (Report::Money, _) => (money::overview(view), None),
        (Report::Trains, _) => lists::trains(view),
        (Report::Stations, 1) => water::page(view),
        (Report::Stations, _) => lists::stations(view),
        (Report::Industry, 1) => forest::page(view),
        (Report::Industry, _) => lists::industry(view),
        (Report::Towns, _) => lists::towns(view),
        (Report::Building, 1) => line::structures(view),
        (Report::Building, 2) => line::hazards(view),
        (Report::Building, _) => (lists::building(view), None),
        (Report::Contracts, _) => (lists::contracts(view), None),
        (Report::News, _) => (news::history(view), None),
        (Report::Keys, _) => (news::keys(), None),
    }
}

/// What a line of a list is sorted by in one column.
#[derive(Clone, PartialEq, PartialOrd, Debug)]
enum Key {
    /// Nothing known: last whichever way it is sorted.
    None,
    Number(f64),
    Word(String),
}

/// A list the player can sort: each line with a key for every column.
struct List {
    columns: Vec<Column>,
    rows: Vec<(Vec<Key>, Line)>,
    /// The column and direction it is sorted by until the player says otherwise.
    usual: (usize, bool),
}

impl List {
    fn new(columns: Vec<Column>, usual: (usize, bool)) -> List {
        List { columns, rows: Vec::new(), usual }
    }

    fn row(&mut self, cells: Vec<(Key, Cell)>, act: Option<Act>, picked: bool) {
        let (keys, cells) = cells.into_iter().unzip();
        let line = Line::new(cells).picked(picked);
        self.rows.push((keys, match act {
            Some(act) => line.act(act),
            None => line,
        }));
    }

    /// The table, sorted and no longer than asked, with what it is sorted by.
    fn done(mut self, view: &View) -> Made {
        let (by, down) = view.desk.sorts.get(&(view.report, view.tab)).copied().unwrap_or(self.usual);
        self.rows.sort_by(|(a, _), (b, _)| {
            let (a, b) = (&a[by], &b[by]);
            match (a == &Key::None, b == &Key::None) {
                (false, false) => {
                    let order = a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal);
                    if down { order.reverse() } else { order }
                }
                (a, b) => a.cmp(&b),
            }
        });
        let all = self.rows.len();
        let lines: Vec<Line> = self.rows.into_iter().take(view.desk.lines).map(|(_, line)| line).collect();
        let shown = lines.len();
        let sorted = Some(Sorted { by, down, ask: |column| Act::Report(Ask::Sort(column)) });
        // Room for the mark beside whichever heading it is sorted by.
        for column in &mut self.columns {
            if let Wide::Letters(n) = &mut column.wide {
                *n = (*n).max(column.head.chars().count() + 2);
            }
        }
        let mut parts = vec![Part::Table { columns: self.columns, sorted, lines }];
        parts.extend(more(shown, all));
        (parts, Some((by, down)))
    }
}

/// Something said aside, over or under a list, in the size of its letters.
fn note(words: impl Into<String>) -> Part {
    Part::Small(Words::toned(words, Tone::Quiet))
}

/// Said under a list that goes on, with a button for the rest of it.
fn more(shown: usize, all: usize) -> Vec<Part> {
    if shown >= all {
        return Vec::new();
    }
    vec![
        Part::Row(
            Words::toned(format!("{shown} of {all} shown."), Tone::Quiet),
            vec![Button::new("Show more", Act::Report(Ask::More))],
        ),
    ]
}

fn number(value: f64) -> Key {
    Key::Number(value)
}

fn word(text: &str) -> Key {
    Key::Word(text.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{sim::Speed, table::cell};
    use logistically_sim::Simulation;

    /// Every page of every report can be made of a company on its first day, when there
    /// is nothing to show, and says something all the same.
    #[test]
    fn every_page_has_something_to_say_on_the_first_day() {
        let sim = Sim::new(Simulation::new(7, 1870), Speed::Paused);
        let (desk, selection) = (Desk::default(), Selection::default());
        for report in Report::ALL {
            for tab in 0..report.tabs().len().max(1) {
                let view = View { sim: &sim, served: &Served::default(), desk: &desk, selection: &selection, report, tab, wide: 800.0 };
                let (parts, _) = page(&view);
                assert!(!parts.is_empty(), "{report:?} {tab}");
                for part in parts {
                    if let Part::Table { columns, lines, .. } = part {
                        assert!(lines.iter().all(|line| line.cells.len() == columns.len()), "{report:?} {tab}");
                    }
                }
            }
        }
    }

    #[test]
    fn no_two_reports_share_a_key() {
        for (i, a) in Report::ALL.iter().enumerate() {
            assert!(Report::ALL[..i].iter().all(|b| a.key().0 != b.key().0 && a.key().1 != b.key().1), "{a:?}");
        }
    }

    #[test]
    fn a_list_sorts_both_ways_with_the_unknown_last() {
        let sim = Sim::new(Simulation::new(7, 1870), Speed::Paused);
        let selection = Selection::default();
        let (mut desk, served) = (Desk::default(), Served::default());
        for (down, wanted) in [(true, ["3", "1", "?"]), (false, ["1", "3", "?"])] {
            desk.sorts.insert((Report::Trains, 0), (0, down));
            let view = View { sim: &sim, served: &served, desk: &desk, selection: &selection, report: Report::Trains, tab: 0, wide: 800.0 };
            let mut list = List::new(vec![Column::figure("n", 4)], (0, true));
            for (key, text) in [(Key::None, "?"), (number(1.0), "1"), (number(3.0), "3")] {
                list.row(vec![(key, cell(text))], None, false);
            }
            let (parts, _) = list.done(&view);
            let Part::Table { lines, .. } = &parts[0] else { panic!("a table comes first") };
            let order: Vec<&str> = lines.iter().map(|line| line.cells[0].text.as_str()).collect();
            assert_eq!(order, wanted);
        }
    }
}
