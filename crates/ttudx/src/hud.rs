//! The overlay: the company's state at the top left, and what the tool in hand is
//! doing along the bottom.
use crate::{
    palette,
    sim::Sim,
    tool::{Mode, Tool, describe, thousands},
};
use bevy::prelude::*;
use crate::trains::Line;
use ttudx_land::{EdgeState, JobStatus};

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

fn status(sim: Res<Sim>, line: Res<Line>, mut text: Single<&mut Text, With<Status>>) {
    let world = &sim.world;
    let date = world.calendar.date(world.now);
    let company = &world.company;
    let (planned, building, open) = world.track.lengths();
    let mut out = format!(
        "{} {} {}  {:02}:00    {}\n\
         Funds {}    Crews {} of {} at work\n\
         Track  {:.2} km open   {:.2} km building   {:.2} km on order\n\
         Earth  cut {} m3   fill {} m3   borrowed {} m3\n\
         Spoil on hand {} m3 (digging stops at {})",
        date.day,
        date.month_name(),
        date.year,
        date.hour,
        sim.speed.label(),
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
    for (number, job) in world.jobs.iter().enumerate().take(6) {
        let Some(edge) = world.track.edge(job.edge) else {
            continue;
        };
        let length = edge.segment.length;
        let state = match (job.status, edge.state) {
            (JobStatus::Working, EdgeState::Building { progress, .. }) => {
                format!("railhead at {progress:.0} of {length:.0} m")
            }
            (JobStatus::Working, _) => "starting".into(),
            (JobStatus::NoAccess, _) => format!("{length:.0} m, waiting for track to reach it"),
            (JobStatus::NoCrew, _) => format!("{length:.0} m, waiting for a crew"),
            (JobStatus::SpoilFull, _) => "STOPPED: too much spoil on hand, tip some (G)".into(),
            (JobStatus::NoFunds, _) => "STOPPED: no money".into(),
        };
        out += &format!("\nOrder {}: {state}", number + 1);
    }
    if world.jobs.len() > 6 {
        out += &format!("\n... and {} more on order", world.jobs.len() - 6);
    }
    if let Some(train) = line.summary() {
        out += &format!("\n{train}");
    }
    if ***text != out {
        ***text = out;
    }
}

fn hints(sim: Res<Sim>, tool: Res<Tool>, mut text: Single<&mut Text, With<Hints>>) {
    let rules = &sim.world.rules;
    let mut out = match (tool.mode, tool.anchor) {
        (Mode::Look, _) => {
            "T lay track   G tip spoil   Space pause   1 2 3 4 speed   WASD move   Q E turn   wheel zoom   middle-drag tilt".to_string()
        }
        (Mode::Tip, _) => format!(
            "TIPPING: click to tip up to {} m3 of spoil in a heap.   Esc done",
            thousands(rules.tip_load)
        ),
        (Mode::Track, None) => {
            "TRACK: click a ringed free end to continue from it.   Esc done".to_string()
        }
        (Mode::Track, Some(_)) => {
            let mut line = match &tool.proposal {
                None => "No curve from here reaches that point.".to_string(),
                Some(p) => {
                    let s = &p.segment;
                    let curve = match s.radius() {
                        Some(radius) => format!("{radius:.0} m radius"),
                        None => "straight".into(),
                    };
                    let mut line = format!(
                        "{:.0} m   {curve}   grade {:+.2}%   cut {} m3 (to {:.1} m deep)   fill {} m3 (to {:.1} m high)   about {} and {:.0} crew-days",
                        s.length,
                        s.grade() * 100.0,
                        thousands(p.survey.volumes.cut),
                        p.survey.max_cut,
                        thousands(p.survey.volumes.fill),
                        p.survey.max_fill,
                        p.cost,
                        p.crew_days.ceil(),
                    );
                    for problem in &p.problems {
                        line += &format!("\nCANNOT BUILD: {}", describe(problem, rules));
                    }
                    line
                }
            };
            line += &format!(
                "\nClick to order it.   R F raise/lower the far end ({:+.1} m)   Backspace withdraw last order   Esc let go",
                tool.lift
            );
            line
        }
    };
    if let Some((note, _)) = &tool.note {
        out = format!("{note}\n{out}");
    }
    if ***text != out {
        ***text = out;
    }
}
