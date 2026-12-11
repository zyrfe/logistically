//! The player's tools: surveying and ordering track, and tipping spoil.
//!
//! T takes up the track tool: click a free end of track, then click where the line
//! should go next. R and F raise and lower the far end. Backspace withdraws the last
//! order if work has not begun. G takes up the tipping tool. Escape or the right
//! button puts a tool down.
use crate::{
    Launch,
    camera::{MainCamera, Rig},
    palette,
    sim::Sim,
    track_view::{centreline, ring},
};
use bevy::{prelude::*, window::PrimaryWindow};
use bevy::math::DVec2;
use ttudx_land::{Anchor, Problem, Proposal, world::AnchorPoint};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    #[default]
    Look,
    Track,
    Tip,
}

#[derive(Resource, Default)]
pub struct Tool {
    pub mode: Mode,
    /// The free end the next segment will leave from.
    pub anchor: Option<Anchor>,
    /// The free end under the cursor, when choosing one.
    pub hover: Option<AnchorPoint>,
    /// Metres the far end is raised above the ground there.
    pub lift: f32,
    pub proposal: Option<Proposal>,
    surveyed: Option<(DVec2, f32)>,
    /// Something to tell the player, and when to stop.
    pub note: Option<(String, f32)>,
}

/// Where the cursor meets the ground.
#[derive(Resource, Default)]
pub struct Cursor {
    pub ground: Option<Vec3>,
}

pub struct ToolPlugin;

impl Plugin for ToolPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Tool>()
            .init_resource::<Cursor>()
            .add_systems(Update, (find_ground, use_tool, draw).chain().after(crate::sim::tick));
    }
}

fn find_ground(
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform), With<MainCamera>>,
    sim: Res<Sim>,
    launch: Res<Launch>,
    mut tool: ResMut<Tool>,
    mut cursor: ResMut<Cursor>,
) {
    // A scripted aim, for checking the tool without a mouse.
    if let Some((ahead, aside)) = launch.preview {
        let world = &sim.world;
        if tool.mode != Mode::Track {
            tool.mode = Mode::Track;
            tool.anchor = world.anchors().last().map(|a| a.anchor);
        }
        let from = world.anchors().into_iter().find(|a| Some(a.anchor) == tool.anchor);
        if let Some(from) = from {
            let forward = DVec2::new(from.heading.cos(), from.heading.sin());
            let left = DVec2::new(-forward.y, forward.x);
            let at = from.position + forward * f64::from(ahead) + left * f64::from(aside);
            let height = world.terrain.height_at(at.x, at.y);
            cursor.ground = Some(Vec3::new(at.x as f32, height, at.y as f32));
            return;
        }
    }
    let (camera, pose) = *camera;
    cursor.ground = window
        .cursor_position()
        .and_then(|at| camera.viewport_to_world(pose, at).ok())
        .and_then(|ray| {
            sim.world
                .terrain
                .raycast(ray.origin, *ray.direction, 80_000.0)
        });
}

fn use_tool(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    cursor: Res<Cursor>,
    rig: Res<Rig>,
    mut sim: ResMut<Sim>,
    mut tool: ResMut<Tool>,
) {
    let tool = &mut *tool;
    let now = time.elapsed_secs();
    let world = &mut sim.world;
    if tool.note.as_ref().is_some_and(|(_, until)| now > *until) {
        tool.note = None;
    }
    let say = |tool: &mut Tool, text: String| tool.note = Some((text, now + 4.0));

    if keys.just_pressed(KeyCode::KeyT) {
        tool.mode = if tool.mode == Mode::Track { Mode::Look } else { Mode::Track };
        tool.anchor = None;
    }
    if keys.just_pressed(KeyCode::KeyG) {
        tool.mode = if tool.mode == Mode::Tip { Mode::Look } else { Mode::Tip };
        tool.anchor = None;
    }
    if keys.just_pressed(KeyCode::Escape) || buttons.just_pressed(MouseButton::Right) {
        if tool.anchor.is_some() {
            tool.anchor = None;
        } else {
            tool.mode = Mode::Look;
        }
    }
    if keys.just_pressed(KeyCode::Backspace) {
        match world.cancel_last() {
            Some(_) => say(tool, "Order withdrawn.".into()),
            None => say(tool, "Nothing to withdraw: work has begun, or nothing is on order.".into()),
        }
        tool.surveyed = None;
    }
    // An anchor can vanish under us when an order is withdrawn.
    if tool.anchor.is_some_and(|a| world.track.node(a.node).is_none()) {
        tool.anchor = None;
    }
    if tool.anchor.is_none() {
        tool.proposal = None;
        tool.surveyed = None;
        tool.lift = 0.0;
    }
    tool.hover = None;
    let Some(ground) = cursor.ground else {
        return;
    };
    let target = DVec2::new(f64::from(ground.x), f64::from(ground.z));
    let click = buttons.just_pressed(MouseButton::Left);

    match tool.mode {
        Mode::Look => {}
        Mode::Tip => {
            if click {
                let placed = world.tip_spoil(target);
                if placed > 0.0 {
                    say(tool, format!("Tipped {} m3 of spoil.", thousands(placed)));
                } else {
                    say(tool, "No spoil on hand to tip here.".into());
                }
            }
        }
        Mode::Track => match tool.anchor {
            None => {
                let snap = f64::from((rig.distance * 0.04).max(15.0));
                tool.hover = world
                    .anchors()
                    .into_iter()
                    .map(|a| ((a.position - target).length(), a))
                    .filter(|(d, _)| *d < snap)
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, a)| a);
                if let (true, Some(point)) = (click, tool.hover) {
                    tool.anchor = Some(point.anchor);
                }
            }
            Some(anchor) => {
                let pace = if keys.pressed(KeyCode::ShiftLeft) { 12.0 } else { 3.0 };
                if keys.pressed(KeyCode::KeyR) {
                    tool.lift += pace * time.delta_secs();
                }
                if keys.pressed(KeyCode::KeyF) {
                    tool.lift -= pace * time.delta_secs();
                }
                let moved = tool
                    .surveyed
                    .is_none_or(|(at, lift)| (at - target).length() > 0.25 || lift != tool.lift);
                if moved {
                    tool.proposal = world.propose(anchor, target, tool.lift);
                    tool.surveyed = Some((target, tool.lift));
                }
                if click {
                    match &tool.proposal {
                        Some(proposal) if proposal.problems.is_empty() => {
                            if let Some((_, next)) = world.commit(anchor, proposal) {
                                tool.anchor = Some(next);
                                tool.lift = 0.0;
                                tool.surveyed = None;
                                tool.proposal = None;
                            }
                        }
                        Some(proposal) => {
                            let why = describe(&proposal.problems[0], &world.rules);
                            say(tool, format!("Cannot build that: {why}."));
                        }
                        None => say(tool, "No curve from here reaches that point.".into()),
                    }
                }
            }
        },
    }
}

fn draw(mut gizmos: Gizmos, sim: Res<Sim>, tool: Res<Tool>, cursor: Res<Cursor>, rig: Res<Rig>) {
    let world = &sim.world;
    let mark = (rig.distance * 0.012).clamp(4.0, 400.0);
    match tool.mode {
        Mode::Look => {}
        Mode::Tip => {
            if let Some(ground) = cursor.ground {
                ring(&mut gizmos, ground + Vec3::Y, mark * 2.0, palette::RAILHEAD);
            }
        }
        Mode::Track => {
            if tool.anchor.is_none() {
                for point in world.anchors() {
                    let at = Vec3::new(
                        point.position.x as f32,
                        point.height + 1.0,
                        point.position.y as f32,
                    );
                    let chosen = tool.hover.is_some_and(|h| h.anchor == point.anchor);
                    let colour = if chosen { palette::LEVEL } else { palette::FREE_END };
                    ring(&mut gizmos, at, mark, colour);
                    if chosen {
                        ring(&mut gizmos, at, mark * 1.5, colour);
                    }
                }
            }
            let Some(proposal) = &tool.proposal else {
                return;
            };
            let segment = &proposal.segment;
            if !proposal.problems.is_empty() {
                gizmos.linestrip(centreline(segment, 0.0, segment.length), palette::WRONG);
                return;
            }
            // The line, coloured by whether it cuts, fills or runs on the level, with a
            // post from the ground to the formation every so often.
            let stations = segment.stations(0.0, segment.length, 12.0);
            let mut coloured = Vec::with_capacity(stations.len());
            for (i, s) in stations.iter().enumerate() {
                let p = segment.point(*s);
                let level = segment.height_at(*s);
                let ground = world.terrain.height_at(p.x, p.y);
                let over = ground - level;
                let colour = if over > 0.75 {
                    palette::CUT
                } else if over < -0.75 {
                    palette::FILL
                } else {
                    palette::LEVEL
                };
                let at = Vec3::new(p.x as f32, level + 0.8, p.y as f32);
                coloured.push((at, colour));
                if i % 4 == 0 && over.abs() > 0.75 {
                    gizmos.line(at, at.with_y(ground), colour.with_alpha(0.6));
                }
            }
            gizmos.linestrip_gradient(coloured);
        }
    }
}

/// A whole number with separators: `12,400`.
pub fn thousands(value: f64) -> String {
    let digits = (value.round().abs() as u64).to_string();
    let mut out = String::new();
    if value.round() < 0.0 {
        out.push('-');
    }
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn describe(problem: &Problem, rules: &ttudx_land::Rules) -> String {
    match problem {
        Problem::TooShort => format!("too short (at least {:.0} m)", rules.min_length),
        Problem::TooLong => format!("too long for one piece (at most {:.0} m)", rules.max_length),
        Problem::TooSharp { radius } => format!(
            "the curve is too sharp ({radius:.0} m radius, at least {:.0} m)",
            rules.min_radius
        ),
        Problem::TurnsBack => "the curve turns back on itself".into(),
        Problem::TooSteep { grade } => format!(
            "too steep ({:.1}%, at most {:.1}%)",
            grade * 100.0,
            rules.max_grade * 100.0
        ),
        Problem::CutTooDeep { depth } => format!(
            "the cutting would be {depth:.0} m deep (at most {:.0} m; tunnels come later)",
            rules.max_cut
        ),
        Problem::FillTooHigh { height } => format!(
            "the embankment would be {height:.0} m high (at most {:.0} m; bridges come later)",
            rules.max_fill
        ),
        Problem::UnderWater => "it crosses water (bridges come later)".into(),
        Problem::OffTheMap => "it runs off the map".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_get_separators() {
        assert_eq!(thousands(0.4), "0");
        assert_eq!(thousands(999.0), "999");
        assert_eq!(thousands(12_400.2), "12,400");
        assert_eq!(thousands(-1_234_567.0), "-1,234,567");
    }
}
