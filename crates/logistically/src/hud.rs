//! What is always in sight: along the top the date, the clock and its speeds, the
//! company's money and the weather; under it a button for every tool, report and picture;
//! in the corner what is being built; and along the foot what the tool in hand is doing.
use crate::{
    camera::Rig,
    launcher,
    palette,
    places::Places,
    reports::{self, Report},
    shell::{Filling, Open, Shell},
    sheet::Tone,
    sim::{Sim, Speed},
    table::{self, Button, Stack},
    tool::{Mode, Tool, describe, thousands},
    ui::{Act, Pick, Tip, panel, panel_node, plain},
};
use bevy::{picking::hover::Hovered, prelude::*};
use logistically_core::Money;
use logistically_land::StructureKind;
use logistically_sim::SiteRole;

/// Real seconds between looks at what changes slowly.
const EVERY: f32 = 0.5;
/// How wide the account of what is being built is.
const AT_WORK: f32 = 560.0;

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
    Clock,
    Pace,
    Funds,
    Warning,
    Weather,
}

/// Marks a button that is outlined while what it stands for is so.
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

#[derive(Component)]
struct AtWork;

#[derive(Component)]
struct Hints;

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

fn spawn(mut commands: Commands, shell: Res<Shell>) {
    let figure = |commands: &mut Commands, figure: Figure, tip: &str| {
        commands.spawn((
            ChildOf(shell.bar),
            Hovered::default(),
            Tip(tip.into()),
            Node { margin: UiRect::right(px(10)), flex_shrink: 0.0, ..default() },
            children![(
                figure,
                Text::new(""),
                TextFont::from_font_size(palette::BODY),
                TextColor(palette::PAPER),
                TextLayout::no_wrap(),
                Pickable::IGNORE,
            )],
        ));
    };
    figure(&mut commands, Figure::Clock, "The date and the time of day");
    for (speed, label, key) in SPEEDS {
        let tip = match speed {
            Speed::Paused => format!("Stop the clock, or set it going again: {key}"),
            Speed::Real => format!("A second a second: key {key}"),
            Speed::Watch => format!("Ten times real time: key {key}"),
            _ => format!("{label} of the game every second: key {key}"),
        };
        let made = table::spawn_button(&mut commands, shell.bar, &Button::new(label, Act::Speed(speed)).tip(tip));
        commands.entity(made).insert(Lit(When::Speed(speed)));
    }
    figure(&mut commands, Figure::Pace, "How fast the clock really runs, when the machine cannot keep the speed asked for");
    // The rest stands at the right.
    commands.spawn((Node { flex_grow: 1.0, ..default() }, ChildOf(shell.bar)));
    figure(&mut commands, Figure::Warning, "What the company's creditors think of it");
    figure(&mut commands, Figure::Funds, "Cash in hand, and what trade has brought in this month less what it cost");
    figure(&mut commands, Figure::Weather, "The weather where the camera is");
    for (by, label, tip) in [(-1, "A-", "Make everything on the screen smaller"), (1, "A+", "Make everything on the screen larger")] {
        table::spawn_button(&mut commands, shell.bar, &Button::new(label, Act::Resize(by)).tip(tip));
    }

    let mut tool = |label: &str, key: &str, act: Act, when: When, tip: &str| {
        let button = Button::new(label, act).tip(format!("{tip}: key {key}"));
        let made = table::spawn_button(&mut commands, shell.tools, &button);
        commands.spawn((
            Text::new(key),
            TextFont::from_font_size(palette::TINY),
            TextColor(palette::QUIET),
            Node { margin: UiRect::left(px(5)), ..default() },
            Pickable::IGNORE,
            ChildOf(made),
        ));
        commands.entity(made).insert(Lit(when));
    };
    for (label, key, mode, tip) in [
        ("Track", "T", Mode::Track, "Plan a line"),
        ("Terminal", "B", Mode::Terminal, "Build a station on open track"),
        ("Tip", "G", Mode::Tip, "Tip spoil dug from cuttings"),
    ] {
        tool(label, key, Act::Take(mode), When::Tool(mode), tip);
    }
    tool("Lots", "L", Act::Plots, When::Plots, "Show the plots of land in towns");
    tool("Company", "C", Act::Page(crate::ui::Page::Main), When::Company, "The company's card: rolling stock, loans and land");
    for report in Report::ALL.into_iter().filter(|r| *r != Report::Keys) {
        let filling = Filling::Report(report);
        tool(report.name(), report.key().1, Act::Open(filling), When::Open(filling), report.tip());
    }
    tool("Diagram", "V", Act::Open(Filling::Diagram), When::Open(Filling::Diagram), "Trains on the line by the hour");
    tool("Map", "M", Act::Open(Filling::Map), When::Open(Filling::Map), "The whole country, or the line");
    let keys = Filling::Report(Report::Keys);
    tool("Keys", "?", Act::Open(keys), When::Open(keys), Report::Keys.tip());
    // The menu covers the bar, so its button is never seen lit.
    tool("Menu", "Esc", Act::Launcher(launcher::Ask::Menu), When::Never, "Save, load, begin again or leave");

    commands.spawn((
        AtWork,
        Stack::default(),
        ChildOf(shell.left),
        panel_node(Node { display: Display::None, max_width: px(AT_WORK), padding: UiRect::all(px(4)), ..table::column() }),
        panel(),
    ));
    commands.spawn((
        ChildOf(shell.foot),
        panel_node(Node { flex_direction: FlexDirection::Column, row_gap: px(4), padding: UiRect::axes(px(12), px(7)), ..default() }),
        BackgroundColor(palette::SOLID),
        children![
            (
                Said,
                Text::new(""),
                TextFont::from_font_size(palette::BODY),
                TextColor(Tone::Heading.colour()),
                Node { display: Display::None, ..default() },
            ),
            (Hints, Text::new(""), TextFont::from_font_size(palette::SMALL), TextColor(palette::PAPER)),
        ],
    ));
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
    mut tips: Query<&mut Tip>,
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
        *slow = Some((now, format!("{:.0} C{sky}", weather.temperature.round() + 0.0), plain(&weather.words), sim.statement_this_month().trading_profit));
    }
    let Some((_, weather, weather_tip, month)) = &*slow else { return };
    for (figure, mut text, mut colour, parent) in &mut texts {
        let mut warn = false;
        let words = match figure {
            Figure::Clock => {
                let date = sim.calendar().date(sim.now());
                // The clock reads to the minute while it runs slowly enough to follow,
                // and to the hour beyond that.
                let clock = if sim.speed.shows_minutes() || sim.speed == Speed::Paused {
                    date.time_of_day().to_string()
                } else {
                    format!("{:02}:00", date.hour)
                };
                // Set to a width, so that the buttons after it stand still.
                format!("{} {:>2} {} {} {clock}", date.weekday.name(), date.day, date.month_name(), date.year)
            }
            Figure::Pace => sim.falling_behind().map_or(String::new(), |kept| {
                warn = true;
                format!("keeping {}", crate::sim::pace(kept))
            }),
            Figure::Funds => {
                let funds = sim.land.company.funds;
                warn = funds < Money::ZERO;
                let sign = if *month > Money::ZERO { "+" } else { "" };
                format!("{funds}   {sign}{month} this month")
            }
            Figure::Warning => {
                warn = true;
                match crate::inspect::standing_words(&sim.standing()) {
                    Some(words) => {
                        if let Ok(mut tip) = tips.get_mut(parent.parent())
                            && tip.0 != words
                        {
                            tip.0 = words.clone();
                        }
                        // As far as the first word that is not in capitals: the rest is the tip.
                        if words.starts_with("OVER") { "OVERDRAWN".into() } else { "IN RECEIVERSHIP".into() }
                    }
                    None => String::new(),
                }
            }
            Figure::Weather => {
                if let Ok(mut tip) = tips.get_mut(parent.parent()) {
                    let words = format!("The weather where the camera is: {weather_tip}");
                    if tip.0 != words {
                        tip.0 = words;
                    }
                }
                weather.clone()
            }
        };
        if text.0 != words {
            text.0 = words;
        }
        let ink = if warn { palette::WARN } else { palette::PAPER };
        if colour.0 != ink {
            colour.0 = ink;
        }
    }
}

/// Outlines the buttons of what is in use.
fn lights(
    sim: Res<Sim>,
    tool: Res<Tool>,
    open: Res<Open>,
    places: Option<Res<Places>>,
    selection: Res<crate::inspect::Selection>,
    mut buttons: Query<(&Lit, &crate::ui::Press, &mut Outline)>,
) {
    for (Lit(when), press, mut outline) in &mut buttons {
        let on = match when {
            When::Speed(speed) => sim.speed == *speed,
            When::Tool(mode) => tool.mode == *mode,
            When::Plots => places.as_ref().is_some_and(|places| places.show_plots),
            When::Company => matches!((press.0, selection.pick), (Act::Select(a), Some(b)) if a == b),
            When::Open(filling) => open.0 == Some(*filling),
            When::Never => false,
        };
        let colour = if on { palette::LEVEL } else { Color::NONE };
        if outline.color != colour {
            outline.color = colour;
        }
    }
}

/// What is being built, while no report is open over it.
fn at_work(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<Sim>,
    open: Res<Open>,
    panel: Single<(Entity, &mut Node, &mut Stack), With<AtWork>>,
    mut next: Local<f32>,
) {
    let now = time.elapsed_secs();
    if !(open.is_changed() || now >= *next) {
        return;
    }
    *next = now + EVERY;
    let (entity, mut node, mut held) = panel.into_inner();
    let parts = if open.0.is_none() { reports::at_work(&sim) } else { Vec::new() };
    let display = if parts.is_empty() { Display::None } else { Display::Flex };
    if node.display != display {
        node.display = display;
    }
    table::fill(&mut commands, entity, &mut held, parts);
}

fn hints(
    founding: Res<crate::founding::Founding>,
    sim: Res<Sim>,
    tool: Res<Tool>,
    places: Option<Res<Places>>,
    mut hints: Single<&mut Text, (With<Hints>, Without<Said>)>,
    said: Single<(&mut Text, &mut Node), (With<Said>, Without<Hints>)>,
) {
    let rules = &sim.land.rules;
    let mut out = match (tool.mode, tool.start) {
        (Mode::Look, _) => {
            "Click a train, a place or its name to see it.   WASD move   Q E turn   wheel zoom   middle-drag tilt   Space pause   ? every key".to_string()
        }
        (Mode::Terminal, _) => {
            let water = tool.hover.and(tool.water.as_ref()).map_or(String::new(), |(_, water)| format!("\n{}", water.words()));
            format!(
                "TERMINAL: click open track to build a terminal there for {}. It serves towns and works inside the wide ring.   Esc done{water}",
                Money::dollars(sim.rules.terminal_cost)
            )
        }
        (Mode::Route, _) => {
            let names: Vec<String> = tool
                .route
                .iter()
                .flat_map(|route| &route.calls)
                .filter_map(|id| sim.terminal_view(*id))
                .map(|t| t.name)
                .collect();
            format!(
                "ROUTE: {}\nClick each terminal the train should call at, in order.   Enter set it   Backspace take one back   Esc cancel",
                if names.is_empty() { "no stops yet".to_string() } else { names.join(" - ") }
            )
        }
        (Mode::Tip, _) => format!("TIPPING: click to tip up to {} m3 of spoil in a heap.   Esc done", thousands(rules.tip_load)),
        (Mode::Track, None) => {
            "PLAN TRACK: click a ringed free end to continue from it, or anywhere on track to branch off it.   Backspace take back the last piece   Esc done"
                .to_string()
        }
        (Mode::Track, Some(_)) => {
            let mut line = match &tool.proposal {
                None => "No curve from here reaches that point.".to_string(),
                Some(p) => proposal_words(p, rules),
            };
            line += &format!(
                "\nClick to add it to the plan.   R F raise/lower the far end ({:+.1} m)   Backspace take back the last piece   Esc let go",
                tool.lift
            );
            line
        }
    };
    if let Some(plot) = places.as_ref().and_then(|places| places.plot_note()) {
        out = format!("{plot}\n{out}");
    }
    if let Some(stage) = founding.words() {
        out = format!("The country is being surveyed. {stage}\n{out}");
    }
    let out = plain(&out);
    if ***hints != out {
        ***hints = out;
    }
    let (mut said, mut node) = said.into_inner();
    let note = tool.note.as_ref().map_or("", |(note, _)| note.as_str());
    if **said != note {
        **said = note.to_string();
        node.display = if note.is_empty() { Display::None } else { Display::Flex };
    }
}

/// What the piece of track being aimed is like, and why it cannot be built if it cannot.
fn proposal_words(p: &logistically_land::Proposal, rules: &logistically_land::Rules) -> String {
    let length: f64 = p.pieces.iter().map(|piece| piece.segment.length).sum();
    let tightest = p.pieces.iter().filter_map(|piece| piece.segment.radius()).min_by(f64::total_cmp);
    let curve = match tightest {
        Some(radius) => format!("{radius:.0} m radius"),
        None => "straight".into(),
    };
    let steepest =
        p.pieces.iter().map(|piece| piece.segment.grade()).max_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(0.0);
    let mut line = format!(
        "{length:.0} m   {curve}   grade {:+.2}%   cut {} m3 (to {:.1} m deep)   fill {} m3 (to {:.1} m high)   about {} and {:.0} crew-days",
        steepest * 100.0,
        thousands(p.survey.volumes.cut),
        p.survey.max_cut,
        thousands(p.survey.volumes.fill),
        p.survey.max_fill,
        p.cost,
        p.crew_days.ceil(),
    );
    match (p.to.is_some(), p.turnouts) {
        (true, n) => line += &format!("   joins track, {n} turnout{}", if n == 1 { "" } else { "s" }),
        (false, 0) => {}
        (false, _) => line += "   1 turnout",
    }
    for quote in &p.structures {
        let st = &quote.structure;
        line += &match st.kind {
            StructureKind::Trestle => format!(
                "\nTRESTLE {:.0} m long, up to {:.0} m high{}: {} and {:.0} crew-days of the above, {:.0} m3 of timber",
                st.length(),
                st.height,
                if st.water { ", over water" } else { "" },
                quote.cost,
                quote.crew_days.ceil(),
                quote.timber,
            ),
            StructureKind::Tunnel => format!(
                "\nTUNNEL {:.0} m long, up to {:.0} m under ground: {} and {:.0} crew-days of the above, {} m3 of spoil",
                st.length(),
                st.height,
                quote.cost,
                quote.crew_days.ceil(),
                thousands(quote.bore),
            ),
        };
    }
    for problem in &p.problems {
        line += &format!("\nCANNOT BUILD: {}", describe(problem, rules));
    }
    line
}
