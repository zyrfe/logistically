//! Construction projects: track planned first, then priced, given to gangs, and started.
//!
//! A [`Project`] is a set of pieces of planned track. [`World::plan_proposal`] adds a
//! survey to one. The pieces are in the track graph at once, so more can be surveyed from
//! their ends, but nobody works on them. While it is only planned, or has a time set to
//! start, pieces can be taken out ([`World::remove_piece`]) and the height of the line
//! changed where they meet ([`World::set_height`]), which trades cut against fill.
//!
//! [`World::estimate`] says what it would take. It works the project through on a
//! [`World::sketch`], after whatever else is on order, by the same rules that will build
//! it; so the fill it finds must be brought in is what will be brought in, if nothing
//! changes. What building then takes is counted in the same terms: see
//! [`World::project_tally`].
//!
//! Started, by [`World::start_project`] or by the clock ([`World::schedule_project`]), its
//! pieces go to the front of its gangs' queues, nearest open track first. Only the gangs
//! assigned to it work on them. With no gangs in the rules, free crews take them like any
//! other order.
use crate::{
    alignment::Segment,
    choices::open_ends,
    earthworks::Survey,
    gangs::{Forecast, Gang, GangId, WorkPattern},
    structure::{self, Structure, StructureKind},
    tally::Tally,
    track::{EdgeId, EdgeState, End, NodeId, TrackGraph},
    world::{Built, Entry, JobStatus, Problem, Proposal, World},
};
use logistically_core::{GameTime, Money, Sky, Span, Steady};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, sync::Arc};

/// Shorter than any stretch or height that matters, in metres.
const EPS: f64 = 1e-6;

/// How many times [`crate::Rules::estimate_days`] a project priced by itself is worked for
/// before it is given up as never finishing.
const PATIENCE: i64 = 5;

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub struct ProjectId(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ProjectState {
    /// Only planned.
    Draft,
    /// To be started at this time. It can still be changed like a draft.
    Scheduled(GameTime),
    UnderWay,
    /// Every piece is open.
    Finished,
}

/// Something that happened to a project: see [`World::take_project_news`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ProjectNews {
    Started(ProjectId),
    Finished(ProjectId),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    id: ProjectId,
    name: String,
    pieces: Vec<EdgeId>,
    state: ProjectState,
    gangs: Vec<GangId>,
    pattern: Option<WorkPattern>,
    started: Option<GameTime>,
    finished: Option<GameTime>,
    estimated: Option<Arc<Estimate>>,
    /// Its own spoil that is still on hand, in cubic metres, and all there was when it
    /// started.
    pub(crate) spoil: f64,
    spoil_before: f64,
}

impl Project {
    pub fn id(&self) -> ProjectId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Its pieces of track, in the order they were planned; the parts of a piece that has
    /// been split are together.
    pub fn pieces(&self) -> &[EdgeId] {
        &self.pieces
    }

    pub fn state(&self) -> ProjectState {
        self.state
    }

    /// Whether it has not been started, so that its pieces can still be changed.
    pub fn is_open_to_change(&self) -> bool {
        matches!(self.state, ProjectState::Draft | ProjectState::Scheduled(_))
    }

    /// The gangs assigned to it.
    pub fn gangs(&self) -> &[GangId] {
        &self.gangs
    }

    /// The hours worked on it, if not the company's.
    pub fn pattern(&self) -> Option<WorkPattern> {
        self.pattern
    }

    pub fn started(&self) -> Option<GameTime> {
        self.started
    }

    pub fn finished(&self) -> Option<GameTime> {
        self.finished
    }

    /// What it was expected to take when it was started.
    pub fn estimated(&self) -> Option<&Estimate> {
        self.estimated.as_deref()
    }
}

/// What planning a proposal did.
#[derive(Clone, PartialEq, Debug)]
pub struct Planned {
    /// The project the pieces are in.
    pub project: ProjectId,
    pub built: Built,
}

/// Why a plan cannot be changed as asked. Nothing has changed.
#[derive(Clone, PartialEq, Debug)]
pub enum Refusal {
    /// It is not part of a project that is only planned; or, for the height of a node, not
    /// all the track there is, or there is none.
    NotPlanned,
    /// This other track hangs from it and would be left joined to nothing.
    HeldUp(Vec<EdgeId>),
    /// The track beside it could not be built that way.
    Problems(Vec<Problem>),
}

/// Something the player should know before starting a project.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Warning {
    /// No gang is assigned to it; or, with no gangs in the rules, the company has no crews.
    /// It is priced as if one gang of the usual size with basic tools were.
    NoGang,
    /// Nothing leads to it from open track but track that has not been ordered.
    NoAccess,
    /// The company has this much less than it is expected to cost from now on.
    ShortOfFunds(Money),
    /// Spoil on hand would come to `most`, past [`crate::Rules::spoil_limit`]: digging will
    /// stop unless some is tipped.
    TooMuchSpoil { most: f64 },
    /// It would not be finished within [`crate::Rules::estimate_days`].
    TooLong,
}

/// Where a project's fill comes from and its spoil goes, in solid cubic metres.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct MassBalance {
    pub cut_earth: f64,
    pub cut_rock: f64,
    /// Rock bored out of its tunnels.
    pub bored: f64,
    pub fill: f64,
    /// The fill met by the project's own spoil, dug before it was wanted; by other spoil on
    /// hand; and by neither, so that it must be brought in, and what that costs on top of
    /// placing it.
    pub fill_own: f64,
    pub fill_on_hand: f64,
    pub brought_in: f64,
    pub brought_in_cost: Money,
    /// The project's own spoil that it has no use for.
    pub left_over: f64,
    /// All the spoil on hand when it starts, and the most there would be at any time from
    /// then on if none were tipped.
    pub on_hand_before: f64,
    pub most_on_hand: f64,
    /// Whether that is more than [`crate::Rules::spoil_limit`].
    pub must_tip: bool,
}

/// A stretch of a piece where fill must be brought in: metres from the A end, and cubic
/// metres.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Brought {
    pub from: f64,
    pub to: f64,
    pub volume: f64,
}

/// Where an edge had fill brought in, stretches that touch made one.
fn brought_in(log: &[Entry], edge: EdgeId) -> Vec<Brought> {
    /// Less than this many cubic metres in a step of the work is not worth marking.
    const LEAST: f64 = 0.5;
    let mut found: Vec<Brought> = log
        .iter()
        .filter(|e| e.edge == edge && e.took.fill_brought > LEAST)
        .filter_map(|e| e.stretch.map(|(from, to)| Brought { from, to, volume: e.took.fill_brought }))
        .collect();
    found.sort_by(|a, b| a.from.total_cmp(&b.from));
    let mut joined: Vec<Brought> = Vec::new();
    for next in found {
        match joined.last_mut() {
            Some(last) if next.from <= last.to + EPS => {
                (last.to, last.volume) = (last.to.max(next.to), last.volume + next.volume);
            }
            _ => joined.push(next),
        }
    }
    joined
}

/// What one piece of a project would take.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct PieceEstimate {
    pub edge: EdgeId,
    pub length: f64,
    /// Its deepest cut and highest fill among the rest.
    pub survey: Survey,
    pub structures: Vec<Structure>,
    pub tally: Tally,
    /// Where along it fill must be brought in, from its A end.
    pub brought: Vec<Brought>,
    /// None where [`Estimate::finishes`] is.
    pub starts: Option<GameTime>,
    pub finishes: Option<GameTime>,
}

/// What a gang assigned to a project has to do besides.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct OtherWork {
    pub gang: GangId,
    /// The job it is on and those in its queue, in order. It does these until the
    /// project starts, and then what is left of them after it.
    pub jobs: Vec<EdgeId>,
}

/// What a project would take, and when it would be done: from [`World::estimate`].
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Estimate {
    pub project: ProjectId,
    pub made: GameTime,
    /// Metres of track.
    pub length: f64,
    pub pieces: Vec<PieceEstimate>,
    /// All the pieces together: earth, clearing, supplies, man-hours by task and costs.
    pub total: Tally,
    pub balance: MassBalance,
    /// When ground would be broken and the last piece opened. None if that cannot be told:
    /// the warnings say why. The amounts then suppose it is worked by itself in fair
    /// weather.
    pub starts: Option<GameTime>,
    pub finishes: Option<GameTime>,
    pub other_work: Vec<OtherWork>,
    pub warnings: Vec<Warning>,
}

impl Estimate {
    pub fn cost(&self) -> Money {
        self.total.costs.total()
    }
}

/// Planning.
impl World {
    pub fn project(&self, id: ProjectId) -> Option<&Project> {
        self.projects.iter().find(|p| p.id == id)
    }

    fn project_mut(&mut self, id: ProjectId) -> Option<&mut Project> {
        self.projects.iter_mut().find(|p| p.id == id)
    }

    /// The project an edge is part of, whatever state it is in.
    pub fn project_of(&self, edge: EdgeId) -> Option<ProjectId> {
        self.projects.iter().find(|p| p.pieces.contains(&edge)).map(|p| p.id)
    }

    /// Metres of track on order but not begun, under construction, and open: as
    /// [`TrackGraph::lengths`](crate::TrackGraph::lengths), but leaving out the pieces of
    /// projects that have not been started, which nobody has ordered yet.
    pub fn lengths_ordered(&self) -> (f64, f64, f64) {
        let (mut planned, building, open) = self.track.lengths();
        for job in self.jobs.iter().filter(|j| !j.is_ordered()) {
            if let Some(edge) = self.track.edge(job.edge).filter(|e| e.state == EdgeState::Planned) {
                planned -= edge.segment.length;
            }
        }
        (planned.max(0.0), building, open)
    }

    /// Starts a new project with nothing in it, called "Project 1" and so on.
    pub fn new_project(&mut self) -> ProjectId {
        self.last_project += 1;
        let id = ProjectId(self.last_project);
        self.projects.push(Project {
            id,
            name: format!("Project {}", id.0),
            pieces: Vec::new(),
            state: ProjectState::Draft,
            gangs: Vec::new(),
            pattern: None,
            started: None,
            finished: None,
            estimated: None,
            spoil: 0.0,
            spoil_before: 0.0,
        });
        id
    }

    /// Adds a proposal to a project that has not started, or to a new one if none is
    /// given, without ordering it built. Its edges are planned as
    /// [`World::commit_proposal`] would plan them. None, changing nothing, for the same
    /// reasons as there or if the project cannot be added to.
    pub fn plan_proposal(&mut self, project: Option<ProjectId>, proposal: &Proposal) -> Option<Planned> {
        let planned = self.plan_only(project, proposal)?;
        self.survey_closely(&planned.built.edges);
        Some(planned)
    }

    /// The same, leaving the pieces as the proposal has them.
    pub(crate) fn plan_only(&mut self, project: Option<ProjectId>, proposal: &Proposal) -> Option<Planned> {
        if let Some(id) = project
            && !self.project(id)?.is_open_to_change()
        {
            return None;
        }
        let id = project.unwrap_or(ProjectId(self.last_project + 1));
        let built = self.lay_out(proposal, Some(id))?;
        if project.is_none() {
            self.new_project();
        }
        self.project_mut(id)?.pieces.extend(&built.edges);
        Some(Planned { project: id, built })
    }

    /// Measures planned edges afresh, more closely than a proposal is; where gangs are to
    /// build them, having settled how each valley, ridge and stream on them is carried.
    /// Returns every piece that may have changed.
    fn survey_closely(&mut self, edges: &[EdgeId]) -> Vec<EdgeId> {
        if self.rules.labour.is_some() {
            let mut track = self.track.clone();
            let changed = self.engineer(&mut track, edges);
            self.track = track;
            return changed;
        }
        let keep = self.formation_to_keep(None);
        for &id in edges {
            let Some(edge) = self.track.edge(id) else { continue };
            let caps = open_ends(&self.track, edge);
            let step = self.rules.plan_survey_step;
            let (survey, profile) = self.measure(&edge.segment, caps, &keep, &edge.structures, &edge.works, step);
            if let Some(edge) = self.track.edge_mut(id) {
                (edge.survey, edge.profile) = (survey, profile);
            }
        }
        edges.to_vec()
    }

    /// False if there is no such project.
    pub fn rename_project(&mut self, id: ProjectId, name: impl Into<String>) -> bool {
        let Some(project) = self.project_mut(id) else { return false };
        project.name = name.into();
        true
    }

    fn is_held(&self, edge: EdgeId) -> bool {
        self.jobs.iter().any(|j| j.edge == edge && j.held)
    }

    /// Takes a piece out of a project that has not started. Refused if other track would be
    /// left joined to nothing. A split made in track it left or met stays.
    pub fn remove_piece(&mut self, edge: EdgeId) -> Result<(), Refusal> {
        if !self.is_held(edge) {
            return Err(Refusal::NotPlanned);
        }
        self.remove_pieces(&[edge])
    }

    /// Does away with a project that has not started and all its pieces. Refused if other
    /// track hangs from it.
    pub fn discard_project(&mut self, id: ProjectId) -> Result<(), Refusal> {
        let project = self.project(id).filter(|p| p.is_open_to_change()).ok_or(Refusal::NotPlanned)?;
        let pieces = project.pieces.clone();
        self.remove_pieces(&pieces)?;
        self.projects.retain(|p| p.id != id);
        Ok(())
    }

    fn remove_pieces(&mut self, edges: &[EdgeId]) -> Result<(), Refusal> {
        let before = self.joined(&[]);
        let after = self.joined(edges);
        let left: Vec<EdgeId> = self
            .track
            .edges()
            .map(|(id, _)| id)
            .filter(|id| before.contains(id) && !after.contains(id) && !edges.contains(id))
            .collect();
        if !left.is_empty() {
            return Err(Refusal::HeldUp(left));
        }
        for &id in edges.iter().rev() {
            let Some(index) = self.jobs.iter().position(|j| j.edge == id) else { continue };
            let Some((a, b)) = self.track.edge(id).map(|e| (e.a, e.b)) else { continue };
            // A switch goes with the track that was laid to it second. If that stays and
            // this goes, there is no switch.
            for node in [a, b] {
                let beside = self.track.node(node).and_then(|n| {
                    let side = [&n.forward, &n.back].into_iter().find(|side| side.contains(&id))?;
                    side.iter().copied().find(|e| *e != id)
                });
                if let Some(other) = beside
                    && let Some(job) = self.jobs.iter_mut().skip(index + 1).find(|j| j.edge == other && j.held)
                {
                    job.turnouts = job.turnouts.saturating_sub(1);
                }
            }
            if !self.track.remove_planned(id) {
                continue;
            }
            self.track.remove_bare_node(a);
            let job = self.jobs.remove(index);
            if !job.stock.is_empty() {
                self.surplus.push((a, job.stock));
            }
            self.release(id);
            self.forget_piece(id);
        }
        Ok(())
    }

    /// The edges that a chain of track, open or not, joins to open track, if some were not
    /// there.
    fn joined(&self, without: &[EdgeId]) -> HashSet<EdgeId> {
        let mut found: HashSet<EdgeId> = HashSet::new();
        let mut next: Vec<EdgeId> = self.track.edges().filter(|(_, e)| e.is_open()).map(|(id, _)| id).collect();
        while let Some(id) = next.pop() {
            if without.contains(&id) || !found.insert(id) {
                continue;
            }
            let Some(edge) = self.track.edge(id) else { continue };
            for node in [edge.a, edge.b].into_iter().filter_map(|n| self.track.node(n)) {
                next.extend(node.forward.iter().chain(&node.back));
            }
        }
        found
    }

    /// Whether the height of the line at a node can be changed: all the track there is part
    /// of projects that have not started.
    pub fn can_set_height(&self, node: NodeId) -> bool {
        self.track.node(node).is_some_and(|n| {
            n.edge_count() > 0 && n.forward.iter().chain(&n.back).all(|e| self.is_held(*e))
        })
    }

    /// Moves the line up or down at a node, in metres above the sea, and surveys the pieces
    /// on either side of it afresh. Refused, with everything that is wrong, if either could
    /// not be built so.
    pub fn set_height(&mut self, node: NodeId, height: f32) -> Result<(), Refusal> {
        if !self.can_set_height(node) {
            return Err(Refusal::NotPlanned);
        }
        let Some(at) = self.track.node(node) else { return Err(Refusal::NotPlanned) };
        let mut edges: Vec<EdgeId> = at.forward.iter().chain(&at.back).copied().collect();
        edges.dedup();
        let keep = self.formation_to_keep(None);
        let before = self.track.clone();
        for &id in &edges {
            let Some(edge) = self.track.edge(id) else { continue };
            let level = |end: End, now: f32| if edge.node(end) == node { height } else { now };
            let segment = Segment { h0: level(End::A, edge.segment.h0), h1: level(End::B, edge.segment.h1), ..edge.segment };
            let piece = self.survey_piece(segment, open_ends(&self.track, edge), &keep);
            if let Some(edge) = self.track.edge_mut(id) {
                edge.segment = piece.segment;
                edge.survey = piece.survey;
                edge.structures = piece.structures;
                edge.profile = piece.profile;
                edge.clearing = piece.clearing;
            }
        }
        if let Some(n) = self.track.node_mut(node) {
            n.height = height;
        }
        let mut problems = Vec::new();
        if self.track.node(node).is_some_and(|n| height < self.least_height(n.position)) {
            problems.push(Problem::UnderWater);
        }
        for id in self.survey_closely(&edges) {
            for problem in self.profile_problems(id) {
                if !problems.contains(&problem) {
                    problems.push(problem);
                }
            }
        }
        if problems.is_empty() {
            return Ok(());
        }
        self.track = before;
        Err(Refusal::Problems(problems))
    }

    /// What is wrong with the height of a planned edge where it is, by the rules that a
    /// proposal is held to.
    pub(crate) fn profile_problems(&self, id: EdgeId) -> Vec<Problem> {
        let rules = &self.rules;
        let Some(edge) = self.track.edge(id) else { return Vec::new() };
        let mut problems = Vec::new();
        let grade = edge.segment.grade();
        if grade.abs() > rules.max_grade + EPS {
            problems.push(Problem::TooSteep { grade });
        }
        if edge.survey.max_cut > rules.max_cut {
            problems.push(Problem::CutTooDeep { depth: edge.survey.max_cut });
        }
        if edge.survey.max_fill > rules.max_fill {
            problems.push(Problem::FillTooHigh { height: edge.survey.max_fill });
        }
        if self.crosses_water(&edge.segment, &edge.structures) {
            problems.push(Problem::UnderWater);
        }
        for st in &edge.structures {
            let mut length = st.length();
            if st.from <= EPS {
                length += self.carried_on(edge.a, st.kind, Some(id), 0);
            }
            if st.to >= edge.segment.length - EPS {
                length += self.carried_on(edge.b, st.kind, Some(id), 0);
            }
            match st.kind {
                StructureKind::Trestle => {
                    let limit = rules.bridge_limit(st.design, self.calendar.date(self.now).year);
                    if limit.is_none_or(|l| st.height > l.height) {
                        problems.push(Problem::TrestleTooHigh { height: st.height });
                    }
                    if limit.is_none_or(|l| length > l.length) {
                        problems.push(Problem::TrestleTooLong { length });
                    }
                }
                StructureKind::Tunnel if length > rules.max_tunnel_length => {
                    problems.push(Problem::TunnelTooLong { length });
                }
                StructureKind::Tunnel => {}
            }
        }
        for (node, s) in [(edge.a, 0.0), (edge.b, edge.segment.length)] {
            let switch = self.track.node(node).is_some_and(|n| n.forward.len() > 1 || n.back.len() > 1);
            if switch && structure::near(&edge.structures, s, rules.min_split) {
                problems.push(Problem::OnStructure);
            }
        }
        problems
    }

    /// Carries a split into the project the edge is part of.
    pub(crate) fn split_piece(&mut self, edge: EdgeId, second: EdgeId) {
        for project in &mut self.projects {
            if let Some(i) = project.pieces.iter().position(|e| *e == edge) {
                project.pieces.insert(i + 1, second);
            }
        }
    }

    /// Takes an edge that is no more out of whatever project it was in.
    pub(crate) fn forget_piece(&mut self, edge: EdgeId) {
        for project in &mut self.projects {
            project.pieces.retain(|e| *e != edge);
        }
    }
}

/// Giving projects to gangs, and starting them.
impl World {
    /// Assigns gangs to a project in place of any it had. If it is under way they go to
    /// it, and those no longer assigned leave it. False if there is no such project or
    /// gang.
    pub fn assign_gangs(&mut self, id: ProjectId, gangs: &[GangId]) -> bool {
        if gangs.iter().any(|g| self.gang(*g).is_none()) {
            return false;
        }
        let mut wanted: Vec<GangId> = Vec::new();
        for &gang in gangs {
            if !wanted.contains(&gang) {
                wanted.push(gang);
            }
        }
        let Some(project) = self.project_mut(id) else { return false };
        let under_way = project.state == ProjectState::UnderWay;
        let had = std::mem::replace(&mut project.gangs, wanted.clone());
        let pieces = project.pieces.clone();
        if under_way {
            for gang in had.iter().filter(|g| !wanted.contains(g)) {
                for &edge in &pieces {
                    self.take_gang_off(*gang, edge);
                }
            }
            let new: Vec<GangId> = wanted.into_iter().filter(|g| !had.contains(g)).collect();
            self.queue_project(id, &new);
        }
        true
    }

    /// Sets the hours worked on a project, or puts it back on the company's. False if there
    /// is no such project.
    pub fn set_project_pattern(&mut self, id: ProjectId, pattern: Option<WorkPattern>) -> bool {
        let Some(project) = self.project_mut(id) else { return false };
        project.pattern = pattern;
        true
    }

    /// Sets a time for a project to start by itself, or with none puts it back to being
    /// only planned. A time already past means the next hour worked. False if there is no
    /// such project or it has started.
    pub fn schedule_project(&mut self, id: ProjectId, at: Option<GameTime>) -> bool {
        let Some(project) = self.project_mut(id).filter(|p| p.is_open_to_change()) else { return false };
        project.state = at.map_or(ProjectState::Draft, ProjectState::Scheduled);
        true
    }

    /// Starts a project now: orders its pieces, ahead of everything else its gangs have to
    /// do, and keeps the estimate made at this moment under `sky` to compare with. False if
    /// there is no such project, it has started already, it has nothing in it, or work is
    /// done by gangs and none is assigned to it: a project nobody is on would only sit there
    /// (the estimate says so with [`Warning::NoGang`]).
    pub fn start_project(&mut self, id: ProjectId, sky: &dyn Sky) -> bool {
        let by_gangs = self.rules.labour.is_some();
        let ready = |p: &Project| p.is_open_to_change() && !p.pieces.is_empty() && !(by_gangs && p.gangs.is_empty());
        if !self.project(id).is_some_and(ready) {
            return false;
        }
        let estimate = self.estimate(id, sky).map(Arc::new);
        self.release_project(id);
        if let Some(project) = self.project_mut(id) {
            project.estimated = estimate;
        }
        true
    }

    /// Orders a project's pieces.
    pub(crate) fn release_project(&mut self, id: ProjectId) {
        for job in self.jobs.iter_mut().filter(|j| j.project == Some(id) && j.held) {
            job.held = false;
            job.status = JobStatus::NoAccess;
        }
        let (now, spoil) = (self.now, self.company.spoil);
        let Some(project) = self.project_mut(id) else { return };
        project.state = ProjectState::UnderWay;
        project.started = Some(now);
        project.spoil_before = spoil;
        let gangs = project.gangs.clone();
        self.most_spoil = spoil;
        self.queue_project(id, &gangs);
        self.project_news.push(ProjectNews::Started(id));
    }

    /// Puts what is left of a project at the front of some gangs' queues, the pieces open
    /// track will come to first in front.
    fn queue_project(&mut self, id: ProjectId, gangs: &[GangId]) {
        let reach = self.reach();
        let mut order: Vec<(f64, EdgeId)> = self
            .jobs
            .iter()
            .filter(|j| j.project == Some(id))
            .map(|j| (self.nearest_end(j.edge, &reach).map_or(f64::INFINITY, |(_, d, _)| d), j.edge))
            .collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        for &gang in gangs {
            for (_, edge) in order.iter().rev() {
                self.put_gang_on(gang, *edge);
            }
        }
    }

    /// Starts the projects whose time has come by the start of the hour now ending.
    pub(crate) fn start_scheduled(&mut self, sky: &dyn Sky) {
        let (from, to) = (GameTime(self.now.0 - Span::HOUR.0), self.now);
        let due = |p: &Project| matches!(p.state, ProjectState::Scheduled(at) if at <= from);
        let ids: Vec<ProjectId> = self.projects.iter().filter(|p| due(p)).map(|p| p.id).collect();
        if ids.is_empty() {
            return;
        }
        self.now = from;
        for id in ids {
            if self.sketch {
                self.release_project(id);
            } else {
                self.start_project(id, sky);
            }
        }
        self.now = to;
    }

    /// Closes the projects whose last piece has opened.
    pub(crate) fn finish_projects(&mut self) {
        let track = &self.track;
        for project in self.projects.iter_mut().filter(|p| p.state == ProjectState::UnderWay) {
            if project.pieces.iter().all(|e| track.edge(*e).is_none_or(|e| e.is_open())) {
                project.state = ProjectState::Finished;
                project.finished = Some(self.now);
                self.project_news.push(ProjectNews::Finished(project.id));
            }
        }
    }

    /// The projects started and finished since the last call, in order.
    pub fn take_project_news(&mut self) -> Vec<ProjectNews> {
        std::mem::take(&mut self.project_news)
    }

    /// What building a project has taken so far; when it is finished, all it took. To be
    /// compared with the `total` of [`Project::estimated`]. None if there is no such
    /// project.
    pub fn project_tally(&self, id: ProjectId) -> Option<Tally> {
        let mut total = Tally::default();
        for edge in self.project(id)?.pieces.iter().filter_map(|e| self.track.edge(*e)) {
            total.add(&edge.tally);
        }
        Some(total)
    }

    /// The piece of a project under way that a gang assigned to it would go to next, to
    /// charge its board to.
    pub(crate) fn piece_waiting_for(&self, gang: GangId) -> Option<EdgeId> {
        let project = self.projects.iter().find(|p| p.state == ProjectState::UnderWay && p.gangs.contains(&gang))?;
        project.pieces.iter().copied().find(|e| self.track.edge(*e).is_some_and(|e| !e.is_open()))
    }

    /// Takes gangs that are no more off every project.
    pub(crate) fn forget_lost_gangs(&mut self) {
        let gangs = &self.company.gangs;
        for project in &mut self.projects {
            project.gangs.retain(|id| gangs.iter().any(|g| g.id == *id));
        }
    }
}

/// Estimating.
impl World {
    /// What a project would take and when it would be done, if it were started now, or
    /// when it is set to start, with the gangs assigned to it and the hours set for it. The
    /// sky is asked about the days to come, as for [`World::forecast`]. For one under way
    /// the amounts are what it has taken already and what is still to come. None if there is
    /// no such project. Changes nothing.
    pub fn estimate(&self, id: ProjectId, sky: &dyn Sky) -> Option<Estimate> {
        self.work_through(id, sky, None).map(|(estimate, _)| estimate)
    }

    /// An estimate, and what was taken where along the line; for the track as it is, or
    /// with some of its planned pieces built otherwise.
    pub(crate) fn work_through(
        &self,
        id: ProjectId,
        sky: &dyn Sky,
        track: Option<&TrackGraph>,
    ) -> Option<(Estimate, Vec<Entry>)> {
        let project = self.project(id)?;
        let fresh = || {
            let mut sketch = self.sketch();
            if let Some(track) = track {
                sketch.track = track.clone();
            }
            sketch.log = Some(Vec::new());
            // What it takes to build is reckoned as if the ground could all be worked on.
            sketch.jobs.iter_mut().for_each(|j| j.closed.clear());
            sketch
        };
        let mut warnings = Vec::new();
        let staffed = if self.rules.labour.is_some() { !project.gangs.is_empty() } else { self.company.crews > 0 };
        if !staffed {
            warnings.push(Warning::NoGang);
        }
        let mut sketch = fresh();
        if project.state == ProjectState::Draft {
            sketch.release_project(id);
        }
        let reached = sketch.leads_to(id);
        if !reached {
            warnings.push(Warning::NoAccess);
        }

        let mut told: Option<Forecast> = None;
        if staffed && reached {
            let from = match project.state {
                ProjectState::Scheduled(at) => at.max(self.now),
                _ => self.now,
            };
            let forecast = sketch.run_forecast(from + Span::days(self.rules.estimate_days), sky, Some(id));
            if sketch.project(id).is_some_and(|p| p.state == ProjectState::Finished) {
                told = Some(forecast);
            } else {
                warnings.push(Warning::TooLong);
            }
        }
        if told.is_none() {
            sketch = self.sketch_alone(id, fresh());
            let until = self.now + Span::days(self.rules.estimate_days * PATIENCE);
            sketch.run_forecast(until, &Steady::default(), Some(id));
        }

        let log = sketch.log.take().unwrap_or_default();
        let mut pieces = Vec::with_capacity(project.pieces.len());
        let mut total = Tally::default();
        let mut length = 0.0;
        for &edge in &project.pieces {
            let Some(e) = sketch.track.edge(edge) else { continue };
            let expected = told.as_ref().and_then(|f| f.job(edge));
            total.add(&e.tally);
            length += e.segment.length;
            pieces.push(PieceEstimate {
                edge,
                length: e.segment.length,
                survey: e.survey,
                structures: e.structures.clone(),
                tally: e.tally,
                brought: brought_in(&log, edge),
                starts: expected.and_then(|j| j.starts),
                finishes: expected.and_then(|j| j.finishes),
            });
        }
        let must_tip = sketch.most_spoil > self.rules.spoil_limit;
        let balance = MassBalance {
            cut_earth: total.earth,
            cut_rock: total.rock,
            bored: total.bored,
            fill: total.fill,
            fill_own: total.fill_own,
            fill_on_hand: total.fill_on_hand(),
            brought_in: total.fill_brought,
            brought_in_cost: total.costs.fill_brought,
            left_over: total.spoil_left(),
            on_hand_before: sketch.project(id).map_or(0.0, |p| p.spoil_before),
            most_on_hand: sketch.most_spoil,
            must_tip,
        };
        let spent = self.project_tally(id).map_or(Money::ZERO, |t| t.costs.total());
        let to_pay = total.costs.total() - spent;
        if to_pay > self.company.funds {
            warnings.push(Warning::ShortOfFunds(to_pay - self.company.funds));
        }
        if must_tip {
            warnings.push(Warning::TooMuchSpoil { most: sketch.most_spoil });
        }
        let other_work = project
            .gangs
            .iter()
            .filter_map(|g| self.gang(*g))
            .map(|gang| {
                let mut jobs: Vec<EdgeId> = Vec::new();
                for edge in gang.at().into_iter().chain(gang.queue().iter().copied()) {
                    if !project.pieces.contains(&edge) && !jobs.contains(&edge) {
                        jobs.push(edge);
                    }
                }
                OtherWork { gang: gang.id, jobs }
            })
            .collect();
        let estimate = Estimate {
            project: id,
            made: self.now,
            length,
            starts: told.as_ref().and(pieces.iter().filter_map(|p| p.starts).min()),
            finishes: told.as_ref().and_then(|_| sketch.project(id)?.finished),
            pieces,
            total,
            balance,
            other_work,
            warnings,
        };
        Some((estimate, log))
    }

    /// Whether every piece still to be opened is joined to open track by track that has
    /// been ordered or is its own.
    fn leads_to(&self, id: ProjectId) -> bool {
        let planned: Vec<EdgeId> =
            self.jobs.iter().filter(|j| j.held && j.project != Some(id)).map(|j| j.edge).collect();
        let joined = self.joined(&planned);
        self.project(id).is_some_and(|p| p.pieces.iter().all(|e| joined.contains(e)))
    }

    /// A sketch in which a project is all there is to do and its gangs all there are, with
    /// one gang of the usual size if it has none, and the track it leaves from is open.
    fn sketch_alone(&self, id: ProjectId, mut sketch: World) -> World {
        sketch.jobs.retain(|j| j.project == Some(id));
        let pieces = self.project(id).map(|p| p.pieces.clone()).unwrap_or_default();
        for edge in &pieces {
            let Some(ends) = self.track.edge(*edge).map(|e| [e.a, e.b]) else { continue };
            for node in ends.into_iter().filter_map(|n| self.track.node(n)) {
                for other in node.forward.iter().chain(&node.back).filter(|e| !pieces.contains(e)) {
                    if let Some(other) = sketch.track.edge_mut(*other) {
                        other.state = EdgeState::Open;
                    }
                }
            }
        }
        if let Some(labour) = self.rules.labour.clone() {
            let usual = Gang::new(sketch.next_gang(), labour.gang_men);
            let Some(project) = sketch.projects.iter_mut().find(|p| p.id == id) else { return sketch };
            if project.gangs.is_empty() {
                project.gangs.push(usual.id);
                sketch.company.gangs.push(usual);
            }
            let assigned = project.gangs.clone();
            sketch.company.gangs.retain(|g| assigned.contains(&g.id));
            sketch.company.crews = sketch.company.gangs.len() as u32;
        } else {
            sketch.company.crews = sketch.company.crews.max(1);
        }
        if self.project(id).is_some_and(Project::is_open_to_change) {
            sketch.release_project(id);
        }
        sketch
    }
}
