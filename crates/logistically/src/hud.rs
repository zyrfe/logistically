//! The overlay: the company's state at the top left, and what the tool in hand is
//! doing along the bottom.
use crate::{
    palette,
    places::Places,
    sim::Sim,
    tool::{Mode, Tool, describe, thousands},
};
use bevy::prelude::*;
use logistically_land::StructureKind;

/// Lines of news kept on screen, and the most letters shown of each.
const NEWS: usize = 4;
const NEWS_WIDTH: usize = 84;

/// A line cut to a width at the end of a word, with dots to show there was more.
fn shortened(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    let cut: String = text.chars().take(width).collect();
    let end = cut.rfind(' ').unwrap_or(cut.len());
    format!("{}...", &cut[..end])
}

#[derive(Component)]
struct Status;

#[derive(Component)]
struct Hints;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn)
            .add_systems(Update, (status, hints).after(crate::sim::tick));
    }
}

fn spawn(mut commands: Commands) {
    let panel = |extra: Node| {
        (
            Node {
                position_type: PositionType::Absolute,
                padding: UiRect::axes(px(14), px(10)),
                border_radius: BorderRadius::all(px(6)),
                ..extra
            },
            BackgroundColor(palette::SHADE),
        )
    };
    commands.spawn((
        Name::new("HUD"),
        // Above the captions pinned to the world.
        GlobalZIndex(10),
        Node {
            width: percent(100),
            height: percent(100),
            position_type: PositionType::Absolute,
            ..default()
        },
        Pickable::IGNORE,
        children![
            (
                panel(Node {
                    left: px(16),
                    top: px(16),
                    ..default()
                }),
                children![(
                    Status,
                    Text::new(""),
                    TextFont::from_font_size(15.0),
                    TextColor(palette::PAPER),
                )],
            ),
            (
                panel(Node {
                    left: px(16),
                    bottom: px(16),
                    max_width: percent(90),
                    ..default()
                }),
                children![(
                    Hints,
                    Text::new(""),
                    TextFont::from_font_size(14.0),
                    TextColor(palette::PAPER),
                )],
            ),
        ],
    ));
}

fn status(sim: Res<Sim>, mut text: Single<&mut Text, With<Status>>) {
    let world = &sim.land;
    let date = sim.calendar().date(sim.now());
    let company = &world.company;
    let (planned, building, open) = world.lengths_ordered();
    // The clock reads to the minute while it runs slowly enough to follow, and to the
    // hour beyond that.
    let clock = if sim.speed.shows_minutes() || sim.speed == crate::sim::Speed::Paused {
        date.time_of_day().to_string()
    } else {
        format!("{:02}:00", date.hour)
    };
    let pace = match sim.falling_behind() {
        Some(kept) => format!("{} asked, keeping {}", sim.speed.label(), crate::sim::pace(kept)),
        None => sim.speed.label().to_string(),
    };
    let mut out = format!(
        "{} {} {} {}  {}    {}\n\
         Funds {}    Crews {} of {} at work\n\
         Track  {:.2} km open   {:.2} km building   {:.2} km on order\n\
         Earth  cut {} m3   fill {} m3   borrowed {} m3\n\
         Spoil on hand {} m3 (digging stops at {})",
        date.weekday.name(),
        date.day,
        date.month_name(),
        date.year,
        clock,
        pace,
        company.funds,
        world.crews_working(),
        company.crews,
        open / 1000.0,
        building / 1000.0,
        planned / 1000.0,
        thousands(company.cut),
        thousands(company.fill),
        thousands(company.borrowed),
        thousands(company.spoil),
        thousands(world.rules.spoil_limit),
    );
    if let Some(words) = crate::inspect::standing_words(&sim.standing()) {
        out += &format!("\n{words}");
    }
    for line in crate::projects::order_lines(&sim) {
        out += &format!("\n{line}");
    }
    if let Some(train) = sim.line.summary() {
        out += &format!("\n{train}");
    }
    // The latest news, newest last.
    let news = sim.log();
    for line in &news[news.len().saturating_sub(NEWS)..] {
        out += &format!("\n{}  {}", sim.calendar().date(line.time), shortened(&line.text, NEWS_WIDTH));
    }
    let out = crate::ui::plain(&out);
    if ***text != out {
        ***text = out;
    }
}

fn hints(sim: Res<Sim>, tool: Res<Tool>, places: Option<Res<Places>>, mut text: Single<&mut Text, With<Hints>>) {
    let rules = &sim.land.rules;
    let mut out = match (tool.mode, tool.start) {
        (Mode::Look, _) => {
            "Click a train, a place or its name to see it.   C the company   P list of places   V line diagram   T plan track   B build a terminal   G tip spoil   L plots of land\nSpace pause   1 to 8 speed, - and = slower and faster   WASD move   Q E turn   wheel zoom   middle-drag tilt".to_string()
        }
        (Mode::Terminal, _) => format!(
            "TERMINAL: click open track to build a terminal there for {}. It serves towns and works inside the wide ring.   Esc done",
            logistically_core::Money::dollars(sim.rules.terminal_cost)
        ),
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
        (Mode::Tip, _) => format!(
            "TIPPING: click to tip up to {} m3 of spoil in a heap.   Esc done",
            thousands(rules.tip_load)
        ),
        (Mode::Track, None) => {
            "PLAN TRACK: click a ringed free end to continue from it, or anywhere on track to branch off it.   Backspace take back the last piece   Esc done"
                .to_string()
        }
        (Mode::Track, Some(_)) => {
            let mut line = match &tool.proposal {
                None => "No curve from here reaches that point.".to_string(),
                Some(p) => {
                    let length: f64 = p.pieces.iter().map(|piece| piece.segment.length).sum();
                    let tightest = p
                        .pieces
                        .iter()
                        .filter_map(|piece| piece.segment.radius())
                        .min_by(f64::total_cmp);
                    let curve = match tightest {
                        Some(radius) => format!("{radius:.0} m radius"),
                        None => "straight".into(),
                    };
                    let steepest = p
                        .pieces
                        .iter()
                        .map(|piece| piece.segment.grade())
                        .max_by(|a, b| a.abs().total_cmp(&b.abs()))
                        .unwrap_or(0.0);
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
    if let Some((note, _)) = &tool.note {
        out = format!("{note}\n{out}");
    }
    if ***text != out {
        ***text = out;
    }
}
