//! The player's tools: planning track, tipping spoil, building terminals
//! and choosing a train's route.
//!
//! T takes up the track tool: click a free end of track, or anywhere along track to
//! branch off it, then click where the line should go next. Aim at other track and the
//! new line curves in to join it. R and F raise and lower a far end in open ground.
//! Each piece is added to a construction project, which nobody works on until it is
//! started from its panel (see `projects.rs`); Backspace takes the last piece out again,
//! and putting the tool down keeps the plan. G takes up the tipping
//! tool. B takes up the terminal tool: click open track to build a terminal there. A
//! train's panel starts the route tool: click the terminals it should call at, in
//! order, then Enter. Escape or the right button puts a tool down.
use crate::{
    camera::{MainCamera, Rig},
    palette,
    sim::Sim,
    inspect::Selection,
    origin::{Origin, Pencil},
    track_view::{centreline, profile_line},
    ui::{Act, Pick},
};
use bevy::{prelude::*, window::PrimaryWindow};
use bevy::math::{DVec2, DVec3};
use logistically_core::TrainId;
use logistically_land::{Attach, EdgeId, NodeId, Problem, Project, ProjectId, Proposal, Terrain, TrackPoint, World, world::AnchorPoint};
use logistically_sim::{TerminalId, TerminalView, WaterNeed};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    #[default]
    Look,
    Track,
    Tip,
    /// Building terminals on open track.
    Terminal,
    /// Choosing the terminals a train calls at.
    Route,
}

/// A route being chosen for a train.
#[derive(Clone, PartialEq, Debug)]
pub struct Route {
    pub train: TrainId,
    pub calls: Vec<TerminalId>,
}

/// Where new track leaves from, or where it would join: a free end, or a point along
/// track that is already there.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spot {
    End(AnchorPoint),
    Along(TrackPoint),
}

impl Spot {
    pub fn position(&self) -> DVec2 {
        match self {
            Spot::End(end) => end.position,
            Spot::Along(point) => point.position,
        }
    }

    fn height(&self) -> f32 {
        match self {
            Spot::End(end) => end.height,
            Spot::Along(point) => point.height,
        }
    }

    /// Whether the track this is on is still there.
    fn exists(&self, world: &World) -> bool {
        match self {
            Spot::End(end) => world.track.node(end.anchor.node).is_some(),
            Spot::Along(point) => world.track.edge(point.edge).is_some(),
        }
    }
}

#[derive(Resource, Default)]
pub struct Tool {
    pub mode: Mode,
    /// Where the next piece of track will leave from.
    pub start: Option<Spot>,
    /// What a click would take: a start when choosing one, a place to join when aiming.
    pub hover: Option<Spot>,
    /// Metres the far end is raised above the ground there.
    pub lift: f32,
    pub proposal: Option<Proposal>,
    surveyed: Option<(DVec2, f32)>,
    /// Something to tell the player, and when to stop.
    pub note: Option<(String, f32)>,
    /// The route being chosen, while the route tool is in hand.
    pub route: Option<Route>,
    /// The terminal a click would add to the route.
    pub over: Option<TerminalId>,
    /// The project new pieces are added to; the next piece begins one if there is none.
    pub draft: Option<ProjectId>,
    /// The joint of a planned line that R and F raise and lower while nothing is being
    /// aimed.
    pub joint: Option<NodeId>,
    /// What water there is for engines where a terminal would go, and where that was asked.
    pub water: Option<(DVec2, Water)>,
}

/// The water a terminal's tank could have.
#[derive(Clone, PartialEq, Debug)]
pub enum Water {
    /// Enough all year, or short in some months, with the source in a sentence.
    Found { words: String, dry: bool },
    None,
}

impl Water {
    /// Metres a terminal must be moved before it is asked again.
    const AGAIN: f64 = 40.0;

    /// The best to be had at a place. None on bare land, where water is not counted.
    fn at(sim: &Sim, at: DVec2) -> Option<Water> {
        // Nothing is known of it until the country is there.
        if !sim.is_in_country() || sim.country().is_none() {
            return None;
        }
        let sources = sim.water_sources(at, WaterNeed::Tank);
        let Some(best) = sources.first() else { return Some(Water::None) };
        let least = sim.rules.water.tank_least * sim.rules.water.short_from;
        let dry = best.short.iter().any(|short| f64::from(*short) > least);
        Some(Water::Found { words: format!("{} Pump and pipe {} a month.", best.words, best.a_month), dry })
    }

    pub fn words(&self) -> String {
        match self {
            Water::Found { words, dry: false } => format!("Water for engines: {words}"),
            Water::Found { words, dry: true } => format!("WATER RUNS SHORT: {words} Engines will wait here for their tenders to fill."),
            Water::None => "NO WATER within reach: engines could not fill their tenders here.".into(),
        }
    }
}

impl Tool {
    /// Tells the player something for a few seconds.
    pub fn say(&mut self, text: impl Into<String>, now: f32) {
        self.note = Some((crate::ui::plain(&text.into()), now + 6.0));
    }

    /// Takes up a tool, or puts it down if it is the one in hand.
    pub fn take(&mut self, mode: Mode) {
        self.mode = if self.mode == mode { Mode::Look } else { mode };
        self.start = None;
        if self.mode != Mode::Route {
            self.route = None;
        }
    }
}

/// The terminal nearest a point on the ground, within `reach` metres.
fn terminal_near(terminals: &[TerminalView], target: DVec2, reach: f64) -> Option<&TerminalView> {
    terminals
        .iter()
        .map(|t| (t.at.distance(target), t))
        .filter(|(d, _)| *d <= reach)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, t)| t)
}

/// The free end or the point on track nearest to `target` within `snap` metres. A free
/// end wins over the track beside it, so the end of a line can always be picked.
fn spot_near(world: &World, target: DVec2, snap: f64) -> Option<Spot> {
    let end = world
        .anchors()
        .into_iter()
        .map(|a| ((a.position - target).length(), a))
        .filter(|(d, _)| *d < snap)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, a)| Spot::End(a));
    end.or_else(|| world.track_near(target, snap).map(Spot::Along))
}

/// Takes the piece planned last out of a project, and the project away with its last
/// piece. The next piece then leaves from where that one did.
fn take_back(tool: &mut Tool, world: &mut World) -> String {
    let Some(id) = tool.draft else {
        return "Nothing is planned to take back.".into();
    };
    let planned: Vec<EdgeId> =
        world.jobs.iter().rev().filter(|job| job.project() == Some(id)).map(|job| job.edge).collect();
    for edge in planned {
        let from = world.track.edge(edge).map(|e| e.a);
        if world.remove_piece(edge).is_err() {
            continue;
        }
        tool.surveyed = None;
        tool.proposal = None;
        tool.start = world.anchors().into_iter().find(|a| Some(a.anchor.node) == from).map(Spot::End);
        if world.project(id).is_some_and(|p| p.pieces().is_empty()) && world.discard_project(id).is_ok() {
            tool.draft = None;
            return "That was the last piece: nothing is planned now.".into();
        }
        return "The last piece is taken out of the plan.".into();
    }
    "Nothing in this plan can be taken back: other track hangs from it.".into()
}

/// Track nearer than this to where a piece starts is not offered as somewhere to join,
/// in metres.
const JOIN_CLEAR: f64 = 40.0;

/// Where the cursor meets the ground, on the map.
#[derive(Resource, Default)]
pub struct Cursor {
    pub ground: Option<DVec3>,
}

pub struct ToolPlugin;

impl Plugin for ToolPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Tool>()
            .init_resource::<Cursor>()
            .add_systems(crate::sim::Replaced, |mut tool: ResMut<Tool>, mut cursor: ResMut<Cursor>| {
                *tool = Tool::default();
                *cursor = Cursor::default();
            })
            .add_systems(Update, (find_ground, use_tool, draw).chain().after(crate::sim::tick));
    }
}

fn find_ground(
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform), With<MainCamera>>,
    sim: Res<Sim>,
    scripted: Res<crate::script::ScriptedPointer>,
    origin: Res<Origin>,
    mut cursor: ResMut<Cursor>,
) {
    // A scripted pointer, for checking the tool without a mouse.
    if let Some(at) = scripted.0 {
        let height = sim.land.terrain.height_at(at.x, at.y);
        cursor.ground = Some(crate::origin::spot(at, height));
        return;
    }
    let (camera, pose) = *camera;
    cursor.ground = window
        .cursor_position()
        .and_then(|at| camera.viewport_to_world(pose, at).ok())
        .and_then(|ray| ground_under(&sim.land.terrain, origin.place(ray.origin), ray.direction.as_dvec3()));
}

/// Higher than any ground, in metres: a ray from above is followed only from here down.
const OVER_ALL: f64 = 5_000.0;
/// The farthest along a ray the ground is looked for: across the whole map, from as high
/// as the camera goes.
const RAY_REACH: f64 = 4.0e6;
/// No stride along a ray is shorter than this, in metres, nor than this share of how far
/// off it is, which is less than a pixel.
const LEAST_STRIDE: (f64, f64) = (1.0, 0.000_3);

/// Where a ray from `eye` first meets the ground.
fn ground_under(terrain: &Terrain, eye: DVec3, way: DVec3) -> Option<DVec3> {
    let way = way.normalize_or_zero();
    // Nothing is met before the ray is down among the hills.
    let first = if eye.y <= OVER_ALL {
        0.0
    } else if way.y < 0.0 {
        (eye.y - OVER_ALL) / -way.y
    } else {
        return None;
    };
    let above = |along: f64| {
        let at = eye + way * along;
        at.y - f64::from(terrain.height_at(at.x, at.z))
    };
    let mut before = first;
    let mut clearance = above(before);
    if clearance < 0.0 {
        return None;
    }
    while before < RAY_REACH {
        // Stride by the clearance, but never so far that a ridge is stepped over.
        let least = LEAST_STRIDE.0.max(before * LEAST_STRIDE.1);
        let after = before + (clearance * 0.4).clamp(least, 4.0 + before * 0.02);
        clearance = above(after);
        if clearance < 0.0 {
            let (mut low, mut high) = (before, after);
            for _ in 0..20 {
                let middle = 0.5 * (low + high);
                if above(middle) < 0.0 { high = middle } else { low = middle }
            }
            return Some(eye + way * (0.5 * (low + high)));
        }
        before = after;
    }
    None
}

fn use_tool(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    cursor: Res<Cursor>,
    on_ui: Res<crate::ui::PointerOnUi>,
    rig: Res<Rig>,
    mut sim: ResMut<Sim>,
    mut tool: ResMut<Tool>,
    selection: Res<Selection>,
    mut acts: MessageWriter<Act>,
) {
    let tool = &mut *tool;
    let now = time.elapsed_secs();
    if tool.note.as_ref().is_some_and(|(_, until)| now > *until) {
        tool.note = None;
    }
    let say = |tool: &mut Tool, text: String| tool.note = Some((text, now + 6.0));

    for (key, mode) in [(KeyCode::KeyT, Mode::Track), (KeyCode::KeyG, Mode::Tip), (KeyCode::KeyB, Mode::Terminal)] {
        if keys.just_pressed(key) {
            tool.take(mode);
            if tool.mode == Mode::Track {
                // The plan being looked at is the one to carry on with.
                if let Some(Pick::Project(id)) = selection.pick {
                    tool.draft = Some(id);
                }
                tool.draft = tool.draft.filter(|id| sim.land.project(*id).is_some_and(Project::is_open_to_change));
                acts.write_batch(tool.draft.map(|id| Act::Select(Pick::Project(id))));
            }
        }
    }
    if keys.just_pressed(KeyCode::Escape) || buttons.just_pressed(MouseButton::Right) {
        if tool.start.is_some() {
            tool.start = None;
        } else if tool.joint.is_some() {
            tool.joint = None;
        } else {
            tool.take(Mode::Look);
        }
    }
    if tool.mode == Mode::Route {
        if keys.just_pressed(KeyCode::Enter) {
            acts.write(Act::RouteDone);
        }
        if keys.just_pressed(KeyCode::Backspace) {
            acts.write(Act::RouteUndo);
        }
    }
    let mut laid = false;
    let world = &mut sim.land;
    if tool.draft.is_some_and(|id| !world.project(id).is_some_and(Project::is_open_to_change)) {
        tool.draft = None;
    }
    if keys.just_pressed(KeyCode::Backspace) && tool.mode == Mode::Track {
        let said = take_back(tool, world);
        say(tool, said);
    }
    if tool.joint.is_some_and(|node| !world.can_set_height(node)) {
        tool.joint = None;
    }
    // The track a start is on can vanish under us when a piece is taken out.
    if tool.start.is_some_and(|start| !start.exists(world)) {
        tool.start = None;
    }
    if tool.start.is_none() {
        tool.proposal = None;
        tool.surveyed = None;
        tool.lift = 0.0;
    }
    tool.hover = None;
    tool.over = None;
    let Some(ground) = cursor.ground else {
        return;
    };
    let target = ground.xz();
    let click = buttons.just_pressed(MouseButton::Left) && !on_ui.0;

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
        Mode::Track => {
            let snap = f64::from((rig.distance * 0.04).max(15.0));
            match tool.start {
                None => {
                    tool.hover = spot_near(world, target, snap);
                    if let (true, Some(spot)) = (click, tool.hover) {
                        tool.start = Some(spot);
                        tool.joint = None;
                    }
                }
                Some(start) => {
                    // Aimed at other track, the new line joins it; anywhere else it ends
                    // in open ground. Track right beside the start is not somewhere to
                    // join: the pointer has only just left it.
                    // Joining takes a closer aim than picking a start, or a line laid
                    // beside other track would keep leaping onto it.
                    let reach = (snap * 0.3).max(6.0);
                    let join = spot_near(world, target, reach)
                        .filter(|spot| (spot.position() - start.position()).length() > JOIN_CLEAR.max(reach * 2.0));
                    tool.hover = join;
                    let from = match start {
                        Spot::End(end) => Attach::Node(end.anchor),
                        Spot::Along(point) => point.leaving_towards(join.map_or(target, |j| j.position())),
                    };
                    if join.is_none() {
                        let pace = if keys.pressed(KeyCode::ShiftLeft) { 12.0 } else { 3.0 };
                        if keys.pressed(KeyCode::KeyR) {
                            tool.lift += pace * time.delta_secs();
                        }
                        if keys.pressed(KeyCode::KeyF) {
                            tool.lift -= pace * time.delta_secs();
                        }
                    }
                    let aim = join.map_or(target, |j| j.position());
                    let moved = tool
                        .surveyed
                        .is_none_or(|(at, lift)| (at - aim).length() > 0.25 || lift != tool.lift);
                    if moved {
                        tool.proposal = match join {
                            Some(Spot::End(end)) => world.propose_join(from, Attach::Node(end.anchor)),
                            Some(Spot::Along(point)) => {
                                world.propose_join(from, point.arriving_from(start.position()))
                            }
                            None => world.propose_from(from, target, tool.lift),
                        };
                        tool.surveyed = Some((aim, tool.lift));
                    }
                    if click {
                        match &tool.proposal {
                            Some(proposal) if proposal.problems.is_empty() => {
                                if let Some(planned) = sim.plan_proposal(tool.draft, proposal) {
                                    laid = true;
                                    let built = planned.built;
                                    tool.draft = Some(planned.project);
                                    acts.write(Act::Select(Pick::Project(planned.project)));
                                    // Carry on from the new free end; a line that joined
                                    // other track has none, so choose a start again.
                                    tool.start = built.end.and_then(|end| {
                                        sim.land.anchors().into_iter().find(|a| a.anchor == end).map(Spot::End)
                                    });
                                    tool.lift = 0.0;
                                    tool.surveyed = None;
                                    tool.proposal = None;
                                    if built.end.is_none() {
                                        say(tool, "Joined. Pick where the next piece starts.".into());
                                    }
                                } else {
                                    say(tool, "The track there has changed; aim again.".into());
                                    tool.surveyed = None;
                                }
                            }
                            Some(proposal) => {
                                let why = describe(&proposal.problems[0], &world.rules);
                                say(tool, format!("Cannot build that: {why}."));
                            }
                            None if join.is_some() => {
                                say(tool, "No curve from here meets that track in line with it.".into());
                            }
                            None => say(tool, "No curve from here reaches that point.".into()),
                        }
                    }
                }
            }
        }
        Mode::Terminal => {
            let reach = sim.rules.terminal_snap;
            tool.hover = sim.land.track_near(target, reach).map(Spot::Along);
            if let Some(at) = tool.hover.map(|spot| spot.position())
                && tool.water.as_ref().is_none_or(|(asked, _)| asked.distance(at) > Water::AGAIN)
            {
                tool.water = Water::at(&sim, at).map(|water| (at, water));
            }
            if click {
                match sim.build_terminal(target) {
                    Ok(id) => {
                        let name = sim.terminal_view(id).map_or_else(String::new, |t| t.name);
                        let water = match tool.water.take() {
                            Some((_, Water::None)) => " It has no water for engines.",
                            Some((_, Water::Found { dry: true, .. })) => " Its water runs short for part of the year.",
                            _ => "",
                        };
                        say(tool, format!("{name} terminal is open.{water}"));
                    }
                    Err(why) => say(tool, why.0),
                }
            }
        }
        Mode::Route => {
            let reach = f64::from((rig.distance * 0.06).max(250.0));
            let terminals = sim.terminals();
            tool.over = terminal_near(&terminals, target, reach).map(|t| t.id);
            if click {
                let last = tool.route.as_ref().and_then(|route| route.calls.last().copied());
                match tool.over {
                    Some(id) if last == Some(id) => {
                        say(tool, "It is already there; pick where it goes next.".into());
                    }
                    Some(id) => {
                        if let Some(route) = tool.route.as_mut() {
                            route.calls.push(id);
                        }
                    }
                    None => say(tool, "Click on a terminal.".into()),
                }
            }
        }
    }
    // A switch put into open line splits it; the railway follows at once, so nothing
    // drawn or pointed at is a step behind.
    if laid {
        sim.take_up_track();
    }
}

fn draw(mut pencil: Pencil, sim: Res<Sim>, tool: Res<Tool>, cursor: Res<Cursor>, rig: Res<Rig>) {
    let world = &sim.land;
    let mark = (rig.distance * 0.012).clamp(4.0, 400.0);
    let at = |position: DVec2, height: f32| crate::origin::spot(position, height + 1.0);
    match tool.mode {
        Mode::Look => {}
        Mode::Tip => {
            if let Some(ground) = cursor.ground {
                pencil.ring(ground + DVec3::Y, mark * 2.0, palette::RAILHEAD);
            }
        }
        Mode::Terminal => {
            // Where it would go, and how far its carts reach.
            if let Some(spot) = tool.hover {
                let centre = at(spot.position(), spot.height());
                pencil.ring(centre, mark, palette::LEVEL);
                pencil.ring(centre, sim.rules.terminal_length as f32 / 2.0, palette::LEVEL);
                pencil.ring(centre, sim.rules.serve_reach as f32, palette::REACH);
            }
        }
        Mode::Route => {
            let Some(route) = &tool.route else {
                return;
            };
            let place = |id: TerminalId| {
                sim.terminal_view(id).map(|t| {
                    crate::origin::spot(t.at, world.terrain.height_at(t.at.x, t.at.y) + 3.0)
                })
            };
            let calls: Vec<DVec3> = route.calls.iter().filter_map(|id| place(*id)).collect();
            for at in &calls {
                pencil.ring(*at, mark * 1.5, palette::PLAN);
            }
            pencil.strip(calls.iter().map(|at| *at + DVec3::Y * f64::from(mark)), palette::PLAN);
            if let Some(at) = tool.over.and_then(place) {
                pencil.ring(at, mark * 2.0, palette::LEVEL);
            }
        }
        Mode::Track => {
            if tool.start.is_none() {
                for point in world.anchors() {
                    pencil.ring(at(point.position, point.height), mark, palette::FREE_END);
                }
            }
            // What a click would take: a start, or a place to join.
            if let Some(spot) = tool.hover {
                let centre = at(spot.position(), spot.height());
                pencil.ring(centre, mark, palette::LEVEL);
                pencil.ring(centre, mark * 1.5, palette::LEVEL);
            }
            if let Some(start) = tool.start {
                pencil.ring(at(start.position(), start.height()), mark, palette::PLAN);
            }
            let Some(proposal) = &tool.proposal else {
                return;
            };
            for piece in &proposal.pieces {
                let segment = &piece.segment;
                if !proposal.problems.is_empty() {
                    pencil.strip(centreline(segment, 0.0, segment.length), palette::WRONG);
                    continue;
                }
                profile_line(&mut pencil, world, segment, &piece.structures, 0.0);
            }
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

pub fn describe(problem: &Problem, rules: &logistically_land::Rules) -> String {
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
            "the cutting would be {depth:.0} m deep (at most {:.0} m)",
            rules.max_cut
        ),
        Problem::FillTooHigh { height } => format!(
            "the embankment would be {height:.0} m high (at most {:.0} m)",
            rules.max_fill
        ),
        Problem::UnderWater => "it runs through water, or too little above it for a trestle".into(),
        Problem::TrestleTooHigh { height } => format!(
            "the trestle would stand {height:.0} m high (at most {:.0} m)",
            rules.max_trestle_height
        ),
        Problem::TrestleTooLong { length } => format!(
            "the trestle would be {length:.0} m long (at most {:.0} m)",
            rules.max_trestle_length
        ),
        Problem::TunnelTooLong { length } => format!(
            "the tunnel would be {length:.0} m long (at most {:.0} m)",
            rules.max_tunnel_length
        ),
        Problem::OnStructure => "a switch cannot go on a trestle or in a tunnel".into(),
        Problem::OffTheMap => "it runs off the map".into(),
        Problem::SideFull => "a switch there already has both its roads".into(),
        Problem::NoSeparation => "it never draws clear of the track it leaves or meets".into(),
        Problem::Crosses => {
            "it crosses or crowds other track without joining it (aim at that track to join)".into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_finds_the_ground_from_any_height_and_anywhere() {
        let terrain = Terrain::new(1870);
        let way = DVec3::new(0.3, -0.8, 0.5).normalize();
        for at in [DVec2::ZERO, DVec2::new(300_000.0, -200_000.0), DVec2::new(-500_000.0, 500_000.0)] {
            let foot = crate::origin::spot(at, terrain.height_at(at.x, at.y));
            for off in [40.0, 5_000.0, 90_000.0, 1_600_000.0] {
                let met = ground_under(&terrain, foot - way * off, way).expect("there is ground there");
                // A hill in the way may hide it, but only if it is close by.
                assert!(met.distance(foot) < 40.0 + (off * 0.05).min(4_000.0), "{off} m off: {} m out", met.distance(foot));
                let over = met.y - f64::from(terrain.height_at(met.x, met.z));
                assert!(over.abs() < 0.5, "{off} m off: {over} m over the ground");
            }
        }
        assert_eq!(ground_under(&terrain, DVec3::new(0.0, 9_000.0, 0.0), DVec3::Y), None);
    }

    #[test]
    fn water_that_fails_is_warned_of_and_bare_land_has_none_to_tell_of() {
        let found = |dry| Water::Found { words: "A river 1.2 km off, 14 m below; short in Aug. Pump and pipe $30 a month.".into(), dry };
        assert!(found(false).words().starts_with("Water for engines: A river"));
        assert!(found(true).words().starts_with("WATER RUNS SHORT: A river"));
        assert!(Water::None.words().starts_with("NO WATER"));
        let sim = Sim::new(logistically_sim::Simulation::new(7, 1870), crate::sim::Speed::Paused);
        assert_eq!(Water::at(&sim, sim.land.home), None);
    }

    #[test]
    fn numbers_get_separators() {
        assert_eq!(thousands(0.4), "0");
        assert_eq!(thousands(999.0), "999");
        assert_eq!(thousands(12_400.2), "12,400");
        assert_eq!(thousands(-1_234_567.0), "-1,234,567");
    }
}
