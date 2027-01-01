//! What is always in sight: along the top the date, the clock and its speeds, the
//! company's money and the weather; under it a button for every tool, report and picture,
//! grouped by what they are for; in the corner what is being built; and along the foot what
//! the tool in hand is doing and the keys that serve it.
use crate::{
    camera::Rig,
    launcher, palette,
    places::Places,
    reports::{self, Report},
    shell::{Filling, Open, Shell},
    sheet::Tone,
    sim::{Sim, Speed},
    table::{self, Button, Stack},
    theme::{self, Art, Glyph},
    tool::{Mode, Tool, Water, describe, thousands},
    ui::{Act, Page, Pick, Tip, panel, panel_node, plain},
};
use bevy::{picking::hover::Hovered, prelude::*};
use logistically_core::Money;
use logistically_land::StructureKind;
use logistically_sim::SiteRole;
use std::cmp::Ordering;

/// Real seconds between looks at what changes slowly.
const EVERY: f32 = 0.5;

/// How wide the account of what is being built is.
const AT_WORK: f32 = 560.0;
/// How far the words of a table stand in from its edge (`table.rs`).
const LINE_IN: f32 = 8.0;

// Boxes in the bar are of a set width, or no less than one, so that nothing beside a
// figure moves when the figure does.
const DATE_WIDTH: f32 = 136.0;
const CLOCK_WIDTH: f32 = 42.0;
const CASH_LEAST: f32 = 100.0;
const MONTH_LEAST: f32 = 116.0;

/// Room over and under the words of a button of the toolbar, and under a caption.
const TOOL_DOWN: f32 = 3.0;
const UNDER_CAPTION: f32 = 3.0;
/// How large the pictogram of a button is.
const PICTOGRAM: f32 = 16.0;

/// How closely the toolbar is set.
struct Setting {
    /// Room inside a button, before what is in it and after.
    before: f32,
    after: f32,
    /// Between its pictogram, its name and its key.
    within: f32,
    /// Room inside a key at either side, and the least it is wide.
    key: (f32, f32),
    /// Between buttons of a group, and between a group and the rule after it.
    in_group: f32,
    between_groups: f32,
}

/// In words alone, and closer with pictograms, so that it still goes on one line of a
/// window of the size the interface is made for.
const IN_WORDS: Setting =
    Setting { before: 8.0, after: 8.0, within: 6.0, key: (5.0, 18.0), in_group: 4.0, between_groups: 6.0 };
const PICTURED: Setting =
    Setting { before: 3.0, after: 4.0, within: 4.0, key: (2.0, 13.0), in_group: 3.0, between_groups: 3.0 };
/// Between one line of groups and the next, where there is no room for one.
const GROUP_LINES: f32 = 6.0;

/// At the foot: between one line and the next, between the things on a line, and between
/// a key and what it does.
const FOOT_LINES: f32 = 6.0;
const FOOT_THINGS: f32 = 14.0;
const FOOT_KEY: f32 = 5.0;
/// How wide a line is, in hundredths of the panel, which is made to fit the longest: a hair
/// over the whole, or what is rounded off in a small window sends its last key to another.
const FOOT_EASE: f32 = 100.5;

/// The speeds that have a button, with the key each is on.
const SPEEDS: [(Speed, &str, &str); 9] = [
    (Speed::Paused, "Pause", "Space"),
    (Speed::Real, "1x", "1"),
    (Speed::Watch, "10x", "2"),
    (Speed::Minute, "1 min", "3"),
    (Speed::TenMinutes, "10 min", "4"),
    (Speed::Hour, "1 h", "5"),
    (Speed::Slow, "4 h", "6"),
    (Speed::Normal, "1 day", "7"),
    (Speed::Fast, "5 days", "8"),
];

/// A figure in the bar.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Figure {
    Date,
    Clock,
    Pace,
    Funds,
    Month,
    Warning,
    Weather,
}

/// Marks a button that is lit while what it stands for is so.
#[derive(Component, Clone, Copy)]
struct Lit(When);

#[derive(Clone, Copy, PartialEq)]
enum When {
    Speed(Speed),
    Tool(Mode),
    Plots,
    Company,
    Open(Filling),
    Never,
}

/// The panel of what is being built, and the part of it that changes.
#[derive(Component)]
struct AtWork;

#[derive(Component)]
struct AtWorkLines;

/// The column at the foot that the hints stand in, and what it says now.
#[derive(Component, Default)]
struct Hints(Vec<Hint>);

/// A line at the foot, of things side by side.
type Hint = Vec<Piece>;

#[derive(Clone, PartialEq, Debug)]
enum Piece {
    /// The tool in hand, or a structure the proposal needs.
    Caption(&'static str),
    Words(String, Tone),
    /// What is measured, and what it comes to.
    Figure(&'static str, String),
    /// Keys, or things done with the mouse, and what they do.
    Keys(&'static [&'static str], String),
    /// Parts what a click does from what the keys do.
    Rule,
}

impl Piece {
    fn words(words: impl Into<String>) -> Piece {
        Piece::Words(words.into(), Tone::Plain)
    }

    fn keys(keys: &'static [&'static str], does: impl Into<String>) -> Piece {
        Piece::Keys(keys, does.into())
    }
}

/// What was just said, over the hints.
#[derive(Component)]
struct Said;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn)
            .add_systems(Update, (figures, lights, at_work, hints, company).after(crate::sim::tick));
    }
}

fn spawn(mut commands: Commands, shell: Res<Shell>, art: Res<Art>) {
    status_bar(&mut commands, shell.bar);
    toolbar(&mut commands, shell.tools, &art);

    commands
        .spawn((
            AtWork,
            ChildOf(shell.left),
            panel_node(Node { display: Display::None, max_width: px(AT_WORK), ..table::column() }),
            panel(),
        ))
        .with_children(|at_work| {
            at_work
                .spawn(Node { width: percent(100), column_gap: px(10), align_items: AlignItems::Center, ..default() })
                .with_children(|head| {
                    head.spawn(theme::caption("At work"));
                    head.spawn(theme::hairline());
                });
            // Lines of a table stand in from its edges: out again, to stand under the caption.
            let lines = Node { width: auto(), margin: UiRect::horizontal(px(-LINE_IN)), ..table::column() };
            at_work.spawn((AtWorkLines, Stack::default(), lines));
        });
    commands.spawn((
        ChildOf(shell.foot),
        panel_node(Node { flex_direction: FlexDirection::Column, row_gap: px(FOOT_LINES), ..default() }),
        panel(),
        children![
            (
                Said,
                Text::new(""),
                theme::strong(palette::BODY),
                TextColor(Tone::Heading.colour()),
                Node { display: Display::None, ..default() },
            ),
            (Hints::default(), Node { flex_direction: FlexDirection::Column, row_gap: px(FOOT_LINES), ..default() }),
        ],
    ));
}

/// The date, the clock and its speeds; and at the right the money and the weather.
fn status_bar(commands: &mut Commands, bar: Entity) {
    let figure = |commands: &mut Commands, figure: Figure, face: TextFont, node: Node, tip: &str| {
        commands
            .spawn((
                ChildOf(bar),
                Hovered::default(),
                Tip(tip.into()),
                Node { flex_shrink: 0.0, ..node },
                children![(
                    figure,
                    Text::new(""),
                    face,
                    TextColor(palette::PAPER),
                    TextLayout::no_wrap(),
                    Pickable::IGNORE,
                )],
            ))
            .id()
    };
    let set = |width: f32| Node { width: px(width), ..default() };
    // The cash ends, and the month's result begins, where the two meet.
    let at_least = |width: f32, justify_content: JustifyContent| Node { min_width: px(width), justify_content, ..default() };
    figure(commands, Figure::Date, theme::display(palette::BODY), set(DATE_WIDTH), "The date");
    figure(commands, Figure::Clock, theme::words(palette::BODY), set(CLOCK_WIDTH), "The time of day");
    commands.spawn((theme::divider(), ChildOf(bar)));
    let speeds = bed(commands, bar);
    for (speed, label, key) in SPEEDS {
        let tip = match speed {
            Speed::Paused => format!("Stop the clock, or set it going again: {key}"),
            Speed::Real => format!("A second a second: key {key}"),
            Speed::Watch => format!("Ten times real time: key {key}"),
            _ => format!("{label} of the game every second: key {key}"),
        };
        let made = table::spawn_button(commands, speeds, &Button::new(label, Act::Speed(speed)).tip(tip));
        commands.entity(made).insert(Lit(When::Speed(speed)));
    }
    figure(
        commands,
        Figure::Pace,
        theme::words(palette::SMALL),
        Node { margin: UiRect::left(px(4)), ..default() },
        "How fast the clock really runs, when the machine cannot keep the speed asked for",
    );
    // The rest stands at the right.
    commands.spawn((Node { flex_grow: 1.0, ..default() }, ChildOf(bar)));
    // A tag, so that it is seen by somebody who is not looking for it.
    let tag = Node {
        padding: UiRect::axes(px(8), px(2)),
        border: UiRect::all(px(theme::EDGE)),
        border_radius: BorderRadius::all(px(theme::CORNER)),
        display: Display::None,
        ..default()
    };
    let tag = figure(commands, Figure::Warning, theme::strong(palette::TINY), tag, "What the company's creditors think of it");
    commands.entity(tag).insert(BorderColor::all(palette::WARN));
    figure(commands, Figure::Funds, theme::display(palette::TITLE), at_least(CASH_LEAST, JustifyContent::FlexEnd), "Cash in hand");
    figure(
        commands,
        Figure::Month,
        theme::words(palette::SMALL),
        at_least(MONTH_LEAST, JustifyContent::FlexStart),
        "What trade has brought in this month less what it cost",
    );
    commands.spawn((theme::divider(), ChildOf(bar)));
    figure(commands, Figure::Weather, theme::words(palette::SMALL), Node::default(), "The weather where the camera is");
    commands.spawn((theme::divider(), ChildOf(bar)));
    let sizes = bed(commands, bar);
    for (by, label, tip) in [(-1, "A-", "Make everything on the screen smaller"), (1, "A+", "Make everything on the screen larger")] {
        table::spawn_button(commands, sizes, &Button::new(label, Act::Resize(by)).tip(tip));
    }
}

/// A bed in the bar, whose buttons stay on one line: what is rounded off their widths in a
/// small window would send the last of them to another.
fn bed(commands: &mut Commands, bar: Entity) -> Entity {
    let mut bed = commands.spawn((theme::bed(), ChildOf(bar)));
    bed.entry::<Node>().and_modify(|mut node| {
        node.flex_wrap = FlexWrap::NoWrap;
        node.flex_shrink = 0.0;
    });
    bed.id()
}

/// A button of the toolbar: its pictogram, its name, its key, what it does, when it is lit,
/// and its tip.
type Entry = (Glyph, &'static str, &'static str, Act, When, &'static str);

fn report(glyph: Glyph, report: Report) -> Entry {
    let filling = Filling::Report(report);
    (glyph, report.name(), report.key().1, Act::Open(filling), When::Open(filling), report.tip())
}

fn picture(glyph: Glyph, label: &'static str, key: &'static str, filling: Filling, tip: &'static str) -> Entry {
    (glyph, label, key, Act::Open(filling), When::Open(filling), tip)
}

fn tool(glyph: Glyph, label: &'static str, key: &'static str, mode: Mode, tip: &'static str) -> Entry {
    (glyph, label, key, Act::Take(mode), When::Tool(mode), tip)
}

/// Every tool, report and picture, under a caption for each kind of business.
fn toolbar(commands: &mut Commands, tools: Entity, art: &Art) {
    let pictured = art.pictogram(Glyph::Track, PICTOGRAM, palette::QUIET).is_some();
    let setting = if pictured { PICTURED } else { IN_WORDS };
    let groups: [(&str, Vec<Entry>); 4] = [
        ("Build", vec![
            tool(Glyph::Track, "Track", "T", Mode::Track, "Plan a line"),
            tool(Glyph::Station, "Terminal", "B", Mode::Terminal, "Build a station on open track"),
            tool(Glyph::Tip, "Tip", "G", Mode::Tip, "Tip spoil dug from cuttings"),
            report(Glyph::Works, Report::Building),
        ]),
        ("Trains", vec![
            report(Glyph::Engine, Report::Trains),
            report(Glyph::Platform, Report::Stations),
            picture(Glyph::Chart, "Diagram", "V", Filling::Diagram, "Trains on the line by the hour"),
        ]),
        ("Company", vec![
            (Glyph::Bank, "Company", "C", Act::Page(Page::Main), When::Company, "The company's card: rolling stock, loans and land"),
            report(Glyph::Coins, Report::Money),
            report(Glyph::Scroll, Report::Contracts),
            report(Glyph::Paper, Report::News),
        ]),
        ("Country", vec![
            report(Glyph::Factory, Report::Industry),
            report(Glyph::Town, Report::Towns),
            (Glyph::Plot, "Lots", "L", Act::Plots, When::Plots, "Show the plots of land in towns"),
            picture(Glyph::Map, "Map", "M", Filling::Map, "The whole country, or the line"),
        ]),
    ];
    // Where the window is too narrow the groups go on to a second line, whole; what is at
    // the far end stays there.
    let all = commands
        .spawn((
            Node {
                flex_grow: 1.0,
                flex_basis: px(0),
                flex_wrap: FlexWrap::Wrap,
                column_gap: px(setting.between_groups),
                row_gap: px(GROUP_LINES),
                ..default()
            },
            ChildOf(tools),
        ))
        .id();
    let last = groups.len() - 1;
    for (i, (name, entries)) in groups.into_iter().enumerate() {
        // The rule after a group goes with it, so that no line begins with one.
        let group = commands.spawn((Node { column_gap: px(setting.between_groups), ..default() }, ChildOf(all))).id();
        let column = captioned(commands, group, name);
        tool_buttons(commands, column, art, &setting, entries);
        if i < last {
            commands.spawn((theme::divider(), ChildOf(group)));
        }
    }
    // Under a caption that says nothing, to stand level with the buttons of the first line.
    let end = captioned(commands, tools, "\u{a0}");
    // The menu covers the bar, so its button is never seen lit.
    let menu = (Glyph::Cog, "Menu", "Esc", Act::Launcher(launcher::Ask::Menu), When::Never, "Save, load, begin again or leave");
    tool_buttons(commands, end, art, &setting, vec![report(Glyph::Key, Report::Keys), menu]);
}

/// A column that begins with a caption, for the buttons it names.
fn captioned(commands: &mut Commands, parent: Entity, caption: &str) -> Entity {
    let node = Node { flex_direction: FlexDirection::Column, row_gap: px(UNDER_CAPTION), flex_shrink: 0.0, ..default() };
    commands.spawn((node, ChildOf(parent), children![theme::caption(caption)])).id()
}

fn tool_buttons(commands: &mut Commands, parent: Entity, art: &Art, setting: &Setting, entries: Vec<Entry>) {
    let row =
        commands.spawn((Node { column_gap: px(setting.in_group), flex_shrink: 0.0, ..default() }, ChildOf(parent))).id();
    for (glyph, label, key, act, when, tip) in entries {
        let made = table::spawn_button(commands, row, &Button::new(label, act).tip(format!("{tip}: key {key}")));
        let node = Node {
            column_gap: px(setting.within),
            padding: UiRect::new(px(setting.before), px(setting.after), px(TOOL_DOWN), px(TOOL_DOWN)),
            ..theme::button_node(0.0, 0.0)
        };
        commands.entity(made).insert((node, Lit(when)));
        if let Some(pictogram) = art.pictogram(glyph, PICTOGRAM, palette::QUIET) {
            let pictogram = commands.spawn(pictogram).id();
            commands.entity(made).insert_children(0, &[pictogram]);
        }
        let (across, least) = setting.key;
        commands.spawn((theme::keycap(key), ChildOf(made))).entry::<Node>().and_modify(move |mut node| {
            node.padding = UiRect::horizontal(px(across));
            node.min_width = px(least);
        });
    }
}

/// The toolbar's button for the company's card selects its depot; the key does as well.
fn company(
    mut presses: Query<(&mut crate::ui::Press, &Lit)>,
    sim: Res<Sim>,
    mut known: Local<Option<u32>>,
) {
    if *known == Some(sim.generation()) {
        return;
    }
    let Some(depot) = sim.sites().into_iter().find(|site| site.role == SiteRole::Depot) else { return };
    *known = Some(sim.generation());
    for (mut press, lit) in &mut presses {
        if lit.0 == When::Company {
            press.0 = Act::Select(Pick::Site(depot.id));
        }
    }
}

fn figures(
    time: Res<Time>,
    sim: Res<Sim>,
    rig: Res<Rig>,
    mut texts: Query<(&Figure, &mut Text, &mut TextColor, &ChildOf)>,
    mut boxes: Query<(&mut Tip, &mut Node)>,
    mut slow: Local<Option<(f32, String, String, Money)>>,
) {
    let now = time.elapsed_secs();
    if slow.as_ref().is_none_or(|(at, ..)| now >= at + EVERY) {
        let weather = sim.weather_at(rig.plan());
        let sky = match () {
            () if weather.falling > 0.0 && weather.snowing => ", snowing",
            () if weather.falling > 0.0 => ", raining",
            () if weather.snow >= 1.0 => ", snow lying",
            () if weather.frozen => ", frozen ground",
            () => "",
        };
        *slow = Some((now, format!("{:.0} °C{sky}", weather.temperature.round() + 0.0), plain(&weather.words), sim.statement_this_month().trading_profit));
    }
    let Some((_, weather, weather_tip, month)) = &*slow else { return };
    for (figure, mut text, mut colour, parent) in &mut texts {
        let date = sim.calendar().date(sim.now());
        // Said while the pointer rests on it, where that changes.
        let mut told = None;
        let (words, ink) = match figure {
            Figure::Date => (format!("{} {date}", date.weekday.name()), palette::PAPER),
            // The clock reads to the minute while it runs slowly enough to follow, and to
            // the hour beyond that.
            Figure::Clock if sim.speed.shows_minutes() || sim.speed == Speed::Paused => {
                (date.time_of_day().to_string(), palette::PAPER)
            }
            Figure::Clock => (format!("{:02}:00", date.hour), palette::PAPER),
            Figure::Pace => {
                let kept = sim.falling_behind().map(|kept| format!("keeping {}", crate::sim::pace(kept)));
                (kept.unwrap_or_default(), palette::WARN)
            }
            Figure::Funds => {
                let funds = sim.land.company.funds;
                (funds.to_string(), if funds < Money::ZERO { palette::WARN } else { palette::PAPER })
            }
            Figure::Month => {
                let (sign, tone) = match month.cmp(&Money::ZERO) {
                    Ordering::Greater => ("+", Tone::Good),
                    Ordering::Less => ("", Tone::Warn),
                    Ordering::Equal => ("", Tone::Quiet),
                };
                (format!("{sign}{month} this month"), tone.colour())
            }
            Figure::Warning => {
                told = crate::inspect::standing_words(&sim.standing());
                // As far as the first word that is not in capitals: the rest is the tip.
                let short = match &told {
                    Some(words) if words.starts_with("OVER") => "OVERDRAWN",
                    Some(_) => "IN RECEIVERSHIP",
                    None => "",
                };
                (short.into(), palette::WARN)
            }
            Figure::Weather => {
                told = Some(format!("The weather where the camera is: {weather_tip}"));
                (weather.clone(), palette::PAPER)
            }
        };
        if let Ok((mut tip, mut node)) = boxes.get_mut(parent.parent()) {
            if let Some(told) = told
                && tip.0 != told
            {
                tip.0 = told;
            }
            // One with nothing to say takes no room.
            let display = if words.is_empty() { Display::None } else { Display::Flex };
            if node.display != display {
                node.display = display;
            }
        }
        if text.0 != words {
            text.0 = words;
        }
        if colour.0 != ink {
            colour.0 = ink;
        }
    }
}

/// Lights the buttons of what is in use.
fn lights(
    sim: Res<Sim>,
    tool: Res<Tool>,
    open: Res<Open>,
    places: Option<Res<Places>>,
    selection: Res<crate::inspect::Selection>,
    mut buttons: Query<(&Lit, &crate::ui::Press, &mut crate::ui::Knob)>,
) {
    for (Lit(when), press, mut knob) in &mut buttons {
        let on = match when {
            When::Speed(speed) => sim.speed == *speed,
            When::Tool(mode) => tool.mode == *mode,
            When::Plots => places.as_ref().is_some_and(|places| places.show_plots),
            When::Company => matches!((press.0, selection.pick), (Act::Select(a), Some(b)) if a == b),
            When::Open(filling) => open.0 == Some(*filling),
            When::Never => false,
        };
        if knob.chosen != on {
            knob.chosen = on;
        }
    }
}

/// What is being built, while no report is open over it.
fn at_work(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<Sim>,
    open: Res<Open>,
    mut panel: Single<&mut Node, With<AtWork>>,
    stack: Single<(Entity, &mut Stack), (Without<AtWork>, With<AtWorkLines>)>,
    mut next: Local<f32>,
) {
    let now = time.elapsed_secs();
    if !(open.is_changed() || now >= *next) {
        return;
    }
    *next = now + EVERY;
    let (entity, mut held) = stack.into_inner();
    let parts = if open.0.is_none() { reports::at_work(&sim) } else { Vec::new() };
    let display = if parts.is_empty() { Display::None } else { Display::Flex };
    if panel.display != display {
        panel.display = display;
    }
    table::fill(&mut commands, entity, &mut held, parts);
}

/// Says at the foot what the tool in hand does, and over it what was last said.
fn hints(
    mut commands: Commands,
    founding: Res<crate::founding::Founding>,
    sim: Res<Sim>,
    tool: Res<Tool>,
    places: Option<Res<Places>>,
    hints: Single<(Entity, &mut Hints)>,
    said: Single<(&mut Text, &mut Node), With<Said>>,
) {
    let mut wanted = Vec::new();
    if let Some(stage) = founding.words() {
        wanted.push(vec![Piece::Caption("Survey"), Piece::words(format!("The country is being surveyed. {stage}"))]);
    }
    if let Some(plot) = places.as_ref().and_then(|places| places.plot_note()) {
        wanted.push(vec![Piece::Caption("Lot"), Piece::words(plot)]);
    }
    wanted.extend(tool_hints(&sim, &tool));
    let (column, mut hints) = hints.into_inner();
    if hints.0 != wanted {
        commands.entity(column).despawn_children();
        for hint in &wanted {
            draw_hint(&mut commands, column, hint);
        }
        hints.0 = wanted;
    }
    let (mut said, mut node) = said.into_inner();
    let note = tool.note.as_ref().map_or("", |(note, _)| note.as_str());
    if **said != note {
        **said = note.to_string();
        node.display = if note.is_empty() { Display::None } else { Display::Flex };
    }
}

/// What the tool in hand is doing, what a click would do, and the keys that serve it.
fn tool_hints(sim: &Sim, tool: &Tool) -> Vec<Hint> {
    let rules = &sim.land.rules;
    let done = || Piece::keys(&["Esc"], "done");
    match (tool.mode, tool.start) {
        (Mode::Look, _) => vec![vec![
            Piece::words("Click a train, a place or its name to see it."),
            Piece::Rule,
            Piece::keys(&["W", "A", "S", "D"], "move"),
            Piece::keys(&["Q", "E"], "turn"),
            Piece::keys(&["Wheel"], "zoom"),
            Piece::keys(&["Middle-drag"], "tilt"),
            Piece::keys(&["Space"], "pause"),
            Piece::keys(&["?"], "every key"),
        ]],
        (Mode::Terminal, _) => {
            let mut out = vec![vec![
                Piece::Caption("Terminal"),
                Piece::words(format!(
                    "Click open track to build a terminal there for {}. It serves towns and works inside the wide ring.",
                    Money::dollars(sim.rules.terminal_cost)
                )),
                Piece::Rule,
                done(),
            ]];
            if let Some((_, water)) = tool.hover.and(tool.water.as_ref()) {
                let tone = if matches!(water, Water::Found { dry: false, .. }) { Tone::Plain } else { Tone::Warn };
                out.push(vec![Piece::Words(water.words(), tone)]);
            }
            out
        }
        (Mode::Route, _) => {
            let names: Vec<String> = tool
                .route
                .iter()
                .flat_map(|route| &route.calls)
                .filter_map(|id| sim.terminal_view(*id))
                .map(|t| t.name)
                .collect();
            let calls = if names.is_empty() {
                Piece::Words("no stops yet".into(), Tone::Quiet)
            } else {
                Piece::Words(names.join(" – "), Tone::Heading)
            };
            vec![
                vec![Piece::Caption("Route"), calls],
                vec![
                    Piece::words("Click each terminal the train should call at, in order."),
                    Piece::Rule,
                    Piece::keys(&["Enter"], "set it"),
                    Piece::keys(&["Backspace"], "take one back"),
                    Piece::keys(&["Esc"], "cancel"),
                ],
            ]
        }
        (Mode::Tip, _) => vec![vec![
            Piece::Caption("Tipping"),
            Piece::words(format!("Click to tip up to {} m³ of spoil in a heap.", thousands(rules.tip_load))),
            Piece::Rule,
            done(),
        ]],
        (Mode::Track, None) => vec![vec![
            Piece::Caption("Plan track"),
            Piece::words("Click a ringed free end to continue from it, or anywhere on track to branch off it."),
            Piece::Rule,
            Piece::keys(&["Backspace"], "take back the last piece"),
            done(),
        ]],
        (Mode::Track, Some(_)) => {
            let mut out = match &tool.proposal {
                None => vec![vec![Piece::Words("No curve from here reaches that point.".into(), Tone::Warn)]],
                Some(p) => proposal_hints(p, rules),
            };
            if let Some(first) = out.first_mut() {
                first.insert(0, Piece::Caption("Plan track"));
            }
            // A click adds it only if it can be built.
            let mut last = Vec::new();
            if tool.proposal.as_ref().is_some_and(|p| p.problems.is_empty()) {
                last.extend([Piece::words("Click to add it to the plan."), Piece::Rule]);
            }
            last.extend([
                Piece::keys(&["R", "F"], format!("raise/lower the far end ({:+.1} m)", tool.lift)),
                Piece::keys(&["Backspace"], "take back the last piece"),
                Piece::keys(&["Esc"], "let go"),
            ]);
            out.push(last);
            out
        }
    }
}

fn draw_hint(commands: &mut Commands, column: Entity, hint: &Hint) {
    let line = commands
        .spawn((
            Node {
                width: percent(FOOT_EASE),
                column_gap: px(FOOT_THINGS),
                row_gap: px(FOOT_LINES),
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                ..default()
            },
            ChildOf(column),
        ))
        .id();
    // A thing and what is said of it, kept together when the line runs on to another.
    let pair = || (Node { column_gap: px(FOOT_KEY), align_items: AlignItems::Center, flex_shrink: 0.0, ..default() }, ChildOf(line));
    let words = |words: &str, face: TextFont, tone: Tone| (Text::new(plain(words)), face, TextColor(tone.colour()));
    for piece in hint {
        match piece {
            Piece::Caption(name) => {
                commands.spawn((theme::caption(name), ChildOf(line)));
            }
            Piece::Words(said, tone) => {
                commands.spawn((words(said, tone.face(palette::SMALL), *tone), ChildOf(line)));
            }
            Piece::Figure(name, value) => {
                commands.spawn(pair()).with_children(|pair| {
                    pair.spawn(words(name, theme::words(palette::SMALL), Tone::Quiet));
                    pair.spawn(words(value, theme::strong(palette::SMALL), Tone::Plain));
                });
            }
            Piece::Keys(keys, does) => {
                commands.spawn(pair()).with_children(|pair| {
                    for key in *keys {
                        pair.spawn(theme::keycap(key));
                    }
                    pair.spawn(words(does, theme::words(palette::SMALL), Tone::Quiet));
                });
            }
            Piece::Rule => {
                commands.spawn((theme::divider(), ChildOf(line)));
            }
        }
    }
}

/// What the piece of track being aimed is like, and why it cannot be built if it cannot.
fn proposal_hints(p: &logistically_land::Proposal, rules: &logistically_land::Rules) -> Vec<Hint> {
    let length: f64 = p.pieces.iter().map(|piece| piece.segment.length).sum();
    let tightest = p.pieces.iter().filter_map(|piece| piece.segment.radius()).min_by(f64::total_cmp);
    let steepest =
        p.pieces.iter().map(|piece| piece.segment.grade()).max_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(0.0);
    let volumes = &p.survey.volumes;
    let mut figures = vec![
        Piece::Figure("Length", format!("{} m", thousands(length))),
        Piece::Figure("Curve", tightest.map_or("straight".into(), |radius| format!("{} m radius", thousands(radius)))),
        Piece::Figure("Grade", format!("{:+.2}%", steepest * 100.0)),
        Piece::Figure("Cut", format!("{} m³, to {:.1} m deep", thousands(volumes.cut), p.survey.max_cut)),
        Piece::Figure("Fill", format!("{} m³, to {:.1} m high", thousands(volumes.fill), p.survey.max_fill)),
        Piece::Figure("About", format!("{} and {} crew-days", p.cost, thousands(p.crew_days.ceil()))),
    ];
    match (p.to.is_some(), p.turnouts) {
        (true, n) => figures.push(Piece::Figure("Joins track", format!("{n} turnout{}", if n == 1 { "" } else { "s" }))),
        (false, 0) => {}
        (false, _) => figures.push(Piece::Figure("Leaves track", "1 turnout".into())),
    }
    let mut out = vec![figures];
    for quote in &p.structures {
        let st = &quote.structure;
        let (name, words) = match st.kind {
            StructureKind::Trestle => (
                "Trestle",
                format!(
                    "{} m long, up to {:.0} m high{}: {} and {} crew-days of the above, {:.0} m³ of timber",
                    thousands(st.length()),
                    st.height,
                    if st.water { ", over water" } else { "" },
                    quote.cost,
                    thousands(quote.crew_days.ceil()),
                    quote.timber,
                ),
            ),
            StructureKind::Tunnel => (
                "Tunnel",
                format!(
                    "{} m long, up to {:.0} m under ground: {} and {} crew-days of the above, {} m³ of spoil",
                    thousands(st.length()),
                    st.height,
                    quote.cost,
                    thousands(quote.crew_days.ceil()),
                    thousands(quote.bore),
                ),
            ),
        };
        out.push(vec![Piece::Caption(name), Piece::words(words)]);
    }
    out.extend(
        p.problems
            .iter()
            .map(|problem| vec![Piece::Words(format!("CANNOT BUILD: {}", describe(problem, rules)), Tone::Warn)]),
    );
    out
}
