//! Gangs of men: how many there are, the hours they work, what the weather does to them,
//! which job each one works, and a forecast of when it will all be done.
//!
//! This is how construction is worked when [`crate::Rules::labour`] is set. A gang is a
//! number of men. What it gets done in an hour is their man-hours over the man-hours the
//! work takes (see [`Labour`]), and it works only while a shift is on, by daylight unless
//! it has lamps, and as the weather allows. Inside a tunnel there is neither daylight nor
//! weather, so boring goes on whenever a shift is on.
//!
//! **Who works where.** A gang works down its own queue of jobs: the first in it that it
//! can work. A gang that roams, as a new one does, takes other orders when it has none of
//! its own it can work: the oldest with no gang on it, and when every order has a gang,
//! the oldest with room for another.
//!
//! **On a job** the gangs grade different stretches at once, as long as each has
//! [`Labour::ground_per_man`] for its men. The rails go down only from the railhead. The
//! first gang on the job (its lead) lays track wherever graded ground is ready and grades
//! when it is not; the others grade until there is no ground left for them and then help
//! at the railhead, up to [`Labour::railhead_men`].
//!
//! **Ahead of the rails** gangs may grade planned track that open track does not reach
//! yet, up to [`Labour::grade_ahead`] along the line. No rail is laid there until it does.
//!
//! **Clearing** runs ahead of the digging. Trees are felled and rocks drilled up to
//! [`Labour::clear_ahead`] before the grading face; nearer than [`Labour::haul_ahead`] the
//! trunks are hauled off and the rocks blasted; and where the ground is dug or filled
//! everything is taken out as it is worked. Each stage is work of its own, owed when it
//! is done. Rock in a cutting is drilled, blasted and mucked out, which takes several
//! times as long as earth.
//!
//! **Whose gangs.** Gangs that come with the company's crews are its own. One hired is a
//! contract gang, paid [`Labour::contract_premium`] over them. Any gang can be given a
//! better [`crate::rules::Outfit`] of tools. The pieces of a project (see
//! [`crate::project`]) are worked only by the gangs assigned to it.
//!
//! **Money.** Contract prices already hold an ordinary day's wages, so only pay beyond
//! that is charged on top: see [`Labour`].
use crate::{
    clearing::{BROKEN, HAULED},
    cover::{ClearingRules, Work},
    earthworks::{Caps, Volumes},
    geology::Dug,
    linework::Category,
    practice::Bill,
    project::{ProjectId, ProjectState},
    rules::{Labour, OutfitId},
    structure::{Structure, StructureKind},
    terrain::TileHasher,
    track::{EdgeId, EdgeState, End, NodeId},
    world::{Company, Event, Job, JobStatus, Piece, Proposal, World, along, laying},
};
use logistically_core::{Calendar, Conditions, GameTime, Money, Sky, Span, TimeOfDay, Weekdays};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, hash::BuildHasherDefault};

/// Metres too short to matter.
const EPS: f64 = 1e-6;

/// The hours that are worked: which days, from when, for how long, and in how many
/// shifts. Shifts follow one another without a gap, each worked by a fresh turn of as
/// many men, and a shift belongs to the day it starts on.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct WorkPattern {
    /// When the first shift starts.
    pub start: TimeOfDay,
    /// How long each shift lasts. Shifts that would come to more than a day are cut short.
    pub shift: Span,
    /// Shifts a day, 1 to 3. The second and third are paid a premium.
    pub shifts: u32,
    pub days: Weekdays,
    /// Whether the men work on by lamplight when the sun is down, slower and at a
    /// premium. Without lamps the dark part of a shift is lost.
    pub lamps: bool,
}

impl WorkPattern {
    /// Ten hours from seven, six days a week, by daylight: the usual working week.
    pub const DAY_SHIFT: WorkPattern = WorkPattern {
        start: TimeOfDay::hm(7, 0),
        shift: Span::hours(10),
        shifts: 1,
        days: Weekdays::SIX_DAYS,
        lamps: false,
    };

    /// Two shifts of ten hours from five in the morning, with lamps, six days a week.
    pub const TWO_SHIFTS: WorkPattern = WorkPattern {
        start: TimeOfDay::hm(5, 0),
        shifts: 2,
        lamps: true,
        ..WorkPattern::DAY_SHIFT
    };

    /// Three shifts of eight hours, with lamps, six days a week.
    pub const ROUND_THE_CLOCK: WorkPattern = WorkPattern {
        start: TimeOfDay::hm(6, 0),
        shift: Span::hours(8),
        shifts: 3,
        lamps: true,
        ..WorkPattern::DAY_SHIFT
    };

    fn shift_count(&self) -> u32 {
        self.shifts.clamp(1, 3)
    }

    /// The parts of shifts that fall in the hour from `from`: which shift, start and end.
    fn on(&self, calendar: &Calendar, from: GameTime) -> impl Iterator<Item = (usize, GameTime, GameTime)> + use<> {
        let (pattern, calendar) = (*self, *calendar);
        let count = i64::from(pattern.shift_count());
        let length = pattern.shift.0.clamp(0, Span::DAY.0 / count);
        let today = calendar.midnight(from);
        let until = from + Span::HOUR;
        [today + Span::days(-1), today]
            .into_iter()
            .filter(move |day| pattern.days.contains(calendar.weekday(*day)))
            .flat_map(move |day| {
                (0..count).filter_map(move |k| {
                    let start = day + Span(i64::from(pattern.start.0) + k * length);
                    let (a, b) = (start.max(from), (start + Span(length)).min(until));
                    (b > a).then_some((k as usize, a, b))
                })
            })
    }

    /// Whether any shift is on in the hour from `from`.
    pub fn is_on(&self, calendar: &Calendar, from: GameTime) -> bool {
        self.on(calendar, from).next().is_some()
    }

    /// Hours of shift in a week, one turn of men after another.
    pub fn hours_a_week(&self) -> f64 {
        let day = (self.shift.as_hours() * f64::from(self.shift_count())).min(24.0);
        day * f64::from(self.days.count())
    }
}

impl Default for WorkPattern {
    fn default() -> Self {
        WorkPattern::DAY_SHIFT
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub struct GangId(pub u32);

/// What a gang did in the last hour.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum GangStatus {
    /// It has no job.
    NoWork,
    /// Clearing, digging, filling or boring.
    Grading(EdgeId),
    /// At the railhead: laying track, or raising a trestle to lay it on.
    Laying(EdgeId),
    /// It has a job, and stands idle for this reason.
    Idle(JobStatus),
}

impl GangStatus {
    pub fn working(self) -> bool {
        matches!(self, GangStatus::Grading(_) | GangStatus::Laying(_))
    }
}

/// Work of one sort, as the weather and the light see it.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
enum Task {
    /// Clearing and earthwork.
    Earth,
    /// Boring a tunnel.
    Bore,
    /// Track, turnouts and trestles.
    Lay,
    /// What is done above ground in frost: felling and hauling off, and cutting rock.
    Winter,
}

impl Task {
    const ALL: [Task; 4] = [Task::Earth, Task::Bore, Task::Lay, Task::Winter];
}

/// A gang of men.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Gang {
    pub id: GangId,
    name: String,
    /// Whether it works for a contractor and not for the company itself.
    contract: bool,
    outfit: OutfitId,
    /// Men at work on each shift.
    men: u32,
    /// The jobs it is to work, in order.
    queue: Vec<EdgeId>,
    roams: bool,
    status: GangStatus,
    /// The job it is on.
    at: Option<EdgeId>,
    /// Where it is grading, in metres from the edge's A end.
    face: Option<f64>,
    /// Man-hours still owed for work already counted as done, by [`Task`]. A gang works
    /// off what the hour allows before it starts anything new.
    owed: [f64; 4],
    /// The job that work was on.
    owed_on: Option<EdgeId>,
    /// Whether it has worked today, and whether it has stood idle in working hours.
    worked: bool,
    missed: bool,
}

impl Gang {
    pub(crate) fn new(id: GangId, men: u32) -> Self {
        Self {
            id,
            name: format!("No. {} gang", id.0),
            contract: false,
            outfit: OutfitId::BASIC,
            owed_on: None,
            men,
            queue: Vec::new(),
            roams: true,
            status: GangStatus::NoWork,
            at: None,
            face: None,
            owed: [0.0; 4],
            worked: false,
            missed: false,
        }
    }

    pub fn men(&self) -> u32 {
        self.men
    }

    /// "No. 1 gang", unless it has been given another name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether it is a contract gang, hired for the work, and not one of the company's own.
    pub fn is_contract(&self) -> bool {
        self.contract
    }

    /// The tools it has, one of [`Labour::outfits`].
    pub fn outfit(&self) -> OutfitId {
        self.outfit
    }

    /// The jobs it has been given, in the order it will take them. A job leaves the queue
    /// when its track opens.
    pub fn queue(&self) -> &[EdgeId] {
        &self.queue
    }

    /// Whether it takes other orders when it can work none in its queue.
    pub fn roams(&self) -> bool {
        self.roams
    }

    /// What it did in the last hour, or why it did nothing.
    pub fn status(&self) -> GangStatus {
        self.status
    }

    /// The job it is on, at work or not.
    pub fn at(&self) -> Option<EdgeId> {
        self.at
    }
}

/// The man-hours a piece of construction takes, by day and in fair weather.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct ManHours {
    /// Trees, rocks lying on the ground, brush, and trimming the formation.
    pub clearing: f64,
    /// Digging earth and placing fill.
    pub earth: f64,
    /// Rock in cuttings.
    pub rock: f64,
    pub tunnels: f64,
    pub track: f64,
    /// Timber framed and raised: trestles, culverts and sheds.
    pub trestles: f64,
    /// Stone and concrete.
    pub masonry: f64,
    /// Iron and steel.
    pub iron: f64,
    pub turnouts: f64,
}

impl ManHours {
    pub fn total(&self) -> f64 {
        self.clearing
            + self.earth
            + self.rock
            + self.tunnels
            + self.track
            + self.trestles
            + self.masonry
            + self.iron
            + self.turnouts
    }

    pub fn scaled(&self, by: f64) -> ManHours {
        ManHours {
            clearing: self.clearing * by,
            earth: self.earth * by,
            rock: self.rock * by,
            tunnels: self.tunnels * by,
            track: self.track * by,
            trestles: self.trestles * by,
            masonry: self.masonry * by,
            iron: self.iron * by,
            turnouts: self.turnouts * by,
        }
    }

    pub fn add(&mut self, other: &ManHours) {
        self.clearing += other.clearing;
        self.earth += other.earth;
        self.rock += other.rock;
        self.tunnels += other.tunnels;
        self.track += other.track;
        self.trestles += other.trestles;
        self.masonry += other.masonry;
        self.iron += other.iron;
        self.turnouts += other.turnouts;
    }
}

/// What a survey comes to in man-hours, with basic tools. [`World::grade`] and
/// [`World::lay`] must take the same.
pub(crate) fn man_hours(
    labour: &Labour,
    clearing_rules: &ClearingRules,
    fill: f64,
    dug: Dug,
    clearing: &Work,
    pieces: &[Piece],
    turnouts: u32,
) -> ManHours {
    let mut hours = ManHours {
        clearing: clearing.toil(clearing_rules).man_hours,
        earth: (dug.earth + fill) * labour.earth_man_hours,
        rock: Work::in_rock(dug.rock).toil(clearing_rules).man_hours,
        turnouts: f64::from(turnouts) * labour.turnout_man_hours,
        ..ManHours::default()
    };
    for piece in pieces {
        let length = piece.segment.length;
        hours.track += length * labour.track_man_hours;
        hours.clearing += length * labour.clearing_man_hours;
        for st in &piece.structures {
            let work = st.length() * labour.structure_man_hours(st);
            match st.kind {
                StructureKind::Trestle => hours.trestles += work,
                StructureKind::Tunnel => {
                    hours.tunnels += work;
                    hours.clearing -= st.length() * labour.clearing_man_hours;
                }
            }
        }
    }
    hours
}

/// A gang's time on one job, in a forecast.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Stint {
    pub gang: GangId,
    pub edge: EdgeId,
    /// From the start of its first hour of work there to the end of its last.
    pub from: GameTime,
    pub to: GameTime,
}

/// Working hours in which a job stood idle for one reason.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct HeldUp {
    pub why: JobStatus,
    pub hours: f64,
}

/// What is expected of one job.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct JobForecast {
    pub edge: EdgeId,
    /// When ground is first broken, or was. None if not before the forecast ends.
    pub starts: Option<GameTime>,
    /// When its track opens. None if not before the forecast ends.
    pub finishes: Option<GameTime>,
    /// What it is waiting for now, or None if it was worked in the last hour.
    pub waiting_on: Option<JobStatus>,
    /// The job whose track has to open before rails can reach this one, if there is one.
    pub behind: Option<EdgeId>,
    /// What is expected to hold it up, not counting nights and rest days.
    pub held_up: Vec<HeldUp>,
}

/// How the work is expected to go, from [`World::forecast`].
#[derive(Clone, PartialEq, Debug)]
pub struct Forecast {
    pub made: GameTime,
    /// Every job, in the order they were ordered.
    pub jobs: Vec<JobForecast>,
    /// Who works where and when, in order of starting: a chart of the work.
    pub stints: Vec<Stint>,
    /// When the last job opens. None if any is unfinished when the forecast ends.
    pub finishes: Option<GameTime>,
    /// What the work is expected to cost from now on, up to the end of the forecast.
    pub cost: Money,
}

impl Forecast {
    pub fn job(&self, edge: EdgeId) -> Option<&JobForecast> {
        self.jobs.iter().find(|j| j.edge == edge)
    }
}

/// How work of one sort goes in one hour of the clock, for each man.
#[derive(Clone, Copy, Default)]
struct Rate {
    /// Man-hours of work got done, as against a fair day's.
    output: f64,
    /// Hours' wages paid for it, premiums included.
    pay: f64,
}

/// The hour ahead of a gang: how each sort of work goes, or what stops it.
struct Hour {
    earth: Result<Rate, JobStatus>,
    bore: Result<Rate, JobStatus>,
    lay: Result<Rate, JobStatus>,
    /// As `earth`, but for what frost does not stop.
    winter: Result<Rate, JobStatus>,
}

impl Hour {
    fn new(labour: &Labour, pattern: &WorkPattern, calendar: &Calendar, from: GameTime, sky: &Conditions) -> Hour {
        let midnight = calendar.midnight(from);
        let clock = |t: GameTime| (t - midnight).as_hours();
        let (mut surface, mut under) = (Rate::default(), Rate::default());
        for (shift, a, b) in pattern.on(calendar, from) {
            let premium = [0.0, labour.second_shift_premium, labour.third_shift_premium][shift];
            let (a, b) = (clock(a), clock(b));
            let light = (b.min(sky.sunset) - a.max(sky.sunrise)).clamp(0.0, b - a);
            let dark = b - a - light;
            surface.output += light;
            surface.pay += light * (1.0 + premium);
            if pattern.lamps {
                surface.output += dark * labour.lamp_output;
                surface.pay += dark * (1.0 + premium + labour.lamp_premium);
            }
            under.output += b - a;
            under.pay += (b - a) * (1.0 + premium);
        }
        let paced = |pace: f64| {
            if surface.output <= EPS {
                Err(JobStatus::Dark)
            } else if pace <= EPS {
                Err(JobStatus::SnowedIn)
            } else {
                Ok(Rate { output: surface.output * pace, pay: surface.pay })
            }
        };
        // Falling snow does not wet the ground; its depth is what tells.
        let fall = if sky.snowing() { 0.0 } else { sky.precipitation };
        let rain = |worst: f64| {
            let t = (fall - labour.rain_slows) / (labour.rain_worst - labour.rain_slows).max(EPS);
            1.0 - (1.0 - worst) * t.clamp(0.0, 1.0)
        };
        let snow = |stops: f64| {
            1.0 - ((sky.snow_depth - labour.snow_slows) / (stops - labour.snow_slows).max(EPS)).clamp(0.0, 1.0)
        };
        let frost = if sky.frozen { labour.track_on_frost } else { 1.0 };
        let winter = paced(rain(labour.earth_in_rain) * snow(labour.snow_stops_earth));
        Hour {
            earth: if sky.frozen { winter.and(Err(JobStatus::Frozen)) } else { winter },
            winter,
            bore: Ok(under),
            lay: paced(rain(labour.track_in_rain) * snow(labour.snow_stops_track) * frost),
        }
    }

    fn rate(&self, task: Task) -> Result<Rate, JobStatus> {
        match task {
            Task::Earth => self.earth,
            Task::Bore => self.bore,
            Task::Lay => self.lay,
            Task::Winter => self.winter,
        }
    }
}

/// How far along the line each node lies from open track, and the job it is reached
/// through. Nodes that no chain of jobs reaches are left out.
pub(crate) type Reach = HashMap<NodeId, (f64, Option<EdgeId>), BuildHasherDefault<TileHasher>>;

/// Adds a stretch to a list of stretches kept in order and apart.
fn add_span(spans: &mut Vec<(f64, f64)>, new: (f64, f64)) {
    if new.1 - new.0 <= 0.0 {
        return;
    }
    let mut joined = new;
    spans.retain(|&(a, b)| {
        let touches = a <= joined.1 + EPS && b >= joined.0 - EPS;
        if touches {
            joined = (joined.0.min(a), joined.1.max(b));
        }
        !touches
    });
    let at = spans.partition_point(|s| s.0 < joined.0);
    spans.insert(at, joined);
}

/// The stretches of an edge not yet graded, measured from `end`, nearest first.
fn gaps(spans: &[(f64, f64)], length: f64, end: End) -> Vec<(f64, f64)> {
    let mut found = Vec::new();
    let mut from = 0.0;
    for &(a, b) in spans.iter().chain([&(length, length)]) {
        if a > from + EPS {
            found.push(along(end, length, from, a));
        }
        from = f64::max(from, b);
    }
    if end == End::B {
        found.reverse();
    }
    found
}

/// Metres from `end` to the first ground on a job that is closed to the gangs.
fn closed_from(job: &Job, length: f64, end: End) -> f64 {
    let first = if end == End::A { job.closed.first() } else { job.closed.last() };
    first.map_or(length, |s| along(end, length, s.0, s.1).0)
}

/// The stretches that gangs coming from `end` cannot or need not work on: those done, and
/// everything from the first closed ground on, since there is no way to it but over that.
fn done_or_closed(done: &[(f64, f64)], job: &Job, length: f64, end: End) -> Vec<(f64, f64)> {
    let mut spans = done.to_vec();
    add_span(&mut spans, along(end, length, closed_from(job, length, end), length));
    spans
}

/// Metres graded without a break from `end`.
fn graded_from(spans: &[(f64, f64)], length: f64, end: End) -> f64 {
    gaps(spans, length, end).first().map_or(length, |g| g.0)
}

/// The stretches of an edge that are graded, from its A end, however they are recorded.
fn graded_spans(job: &Job, state: EdgeState, length: f64) -> Vec<(f64, f64)> {
    let mut spans = job.spans.clone();
    if let EdgeState::Building { from, progress } = state {
        add_span(&mut spans, along(from, length, 0.0, progress.max(job.graded).min(length)));
    }
    spans
}

/// Metres of a stretch that lie on the ground, not on a bridge or in a tunnel.
fn on_ground(structures: &[Structure], (a, b): (f64, f64)) -> f64 {
    (b - a - structures.iter().map(|st| st.overlap(a, b).max(0.0)).sum::<f64>()).max(0.0)
}

/// Orders to gangs, and what can be asked about them.
impl World {
    /// Sets construction to be worked by gangs, by the clock and in the weather, from now
    /// on, with a gang of the usual size for each of the company's crews. The same as
    /// setting [`crate::Rules::labour`], but the gangs are there to be given orders at
    /// once. Work in hand carries on from where it is.
    pub fn work_by_gangs(&mut self) {
        let labour = self.rules.labour.get_or_insert_with(Labour::default).clone();
        self.muster(&labour);
    }

    pub fn gangs(&self) -> &[Gang] {
        &self.company.gangs
    }

    /// Says which stretches of a job no gang may clear, grade, bore or lay track on, in
    /// metres from the A end of its edge, in place of any said before; none opens it all.
    /// Gangs work up to the first of them and go no further, and once that is done the job's
    /// status is [`JobStatus::NoRight`]. Ground graded already may still have its rails.
    /// False if there is no such job. Bare crews take no notice.
    pub fn set_closed(&mut self, edge: EdgeId, stretches: Vec<(f64, f64)>) -> bool {
        let Some(length) = self.track.edge(edge).map(|e| e.segment.length) else { return false };
        let Some(job) = self.jobs.iter_mut().find(|j| j.edge == edge) else { return false };
        job.closed.clear();
        for (from, to) in stretches {
            add_span(&mut job.closed, (from.max(0.0), to.min(length)));
        }
        true
    }

    pub fn gang(&self, id: GangId) -> Option<&Gang> {
        self.company.gangs.iter().find(|g| g.id == id)
    }

    fn gang_mut(&mut self, id: GangId) -> Option<&mut Gang> {
        self.company.gangs.iter_mut().find(|g| g.id == id)
    }

    /// The gangs now on a job, at work or idle; the first is the lead.
    pub fn gangs_on(&self, edge: EdgeId) -> Vec<GangId> {
        self.company.gangs.iter().filter(|g| g.at == Some(edge)).map(|g| g.id).collect()
    }

    /// Hires a contract gang, which roams until told otherwise and has basic tools, and pays
    /// [`Labour::hire_cost`] for each man. The number of men is kept within the limits in [`Labour`]. None if work
    /// is not done by gangs, or the company has not the money in hand to take them on.
    pub fn hire_gang(&mut self, men: u32) -> Option<GangId> {
        let labour = self.rules.labour.clone()?;
        self.muster(&labour);
        let men = men.clamp(labour.min_gang_men, labour.max_gang_men);
        let cost = Money::dollars(f64::from(men) * labour.hire_cost);
        if cost > self.company.funds {
            return None;
        }
        let id = self.next_gang();
        self.company.gangs.push(Gang { contract: true, ..Gang::new(id, men) });
        self.company.crews += 1;
        self.company.funds -= cost;
        Some(id)
    }

    /// Buys an outfit for a gang, in place of the one it has, which is worth nothing after.
    /// Returns what was paid: nothing if it has that outfit already or it is the basic
    /// one. None if there is no such gang or outfit, or the company has not the money in hand.
    pub fn outfit_gang(&mut self, id: GangId, outfit: OutfitId) -> Option<Money> {
        let price = Money::dollars(self.rules.labour.as_ref()?.outfit(outfit)?.price);
        let funds = self.company.funds;
        let gang = self.gang_mut(id)?;
        if gang.outfit == outfit {
            return Some(Money::ZERO);
        }
        if price > funds {
            return None;
        }
        gang.outfit = outfit;
        self.company.funds -= price;
        Some(price)
    }

    /// Gives a gang a name of its own. False if there is no such gang.
    pub fn name_gang(&mut self, id: GangId, name: impl Into<String>) -> bool {
        let Some(gang) = self.gang_mut(id) else { return false };
        gang.name = name.into();
        true
    }

    /// Pays a gang off. What it was part-way through is left for others.
    pub fn disband_gang(&mut self, id: GangId) -> bool {
        let Some(index) = self.company.gangs.iter().position(|g| g.id == id) else {
            return false;
        };
        self.company.gangs.remove(index);
        self.company.crews = self.company.crews.saturating_sub(1);
        self.forget_lost_gangs();
        true
    }

    /// Changes how many men a gang has, within the limits in [`Labour`]; men added cost
    /// [`Labour::hire_cost`] each. Returns how many it now has.
    pub fn set_gang_men(&mut self, id: GangId, men: u32) -> Option<u32> {
        let labour = self.rules.labour.clone()?;
        let men = men.clamp(labour.min_gang_men, labour.max_gang_men);
        let gang = self.gang_mut(id)?;
        let added = men.saturating_sub(gang.men);
        gang.men = men;
        self.company.funds -= Money::dollars(f64::from(added) * labour.hire_cost);
        Some(men)
    }

    /// Whether a gang may be sent to a job: there is one, it has been ordered, and it is not
    /// part of a project the gang is not assigned to.
    pub(crate) fn may_work(&self, id: GangId, edge: EdgeId) -> bool {
        self.jobs.iter().find(|j| j.edge == edge).is_some_and(|job| {
            !job.held && job.project.is_none_or(|p| self.project(p).is_some_and(|p| p.gangs().contains(&id)))
        })
    }

    /// Gives a gang its jobs, in the order it is to work them, in place of any it had.
    /// Edges with no job are left out, and so are pieces of projects that have not started
    /// or that it is not assigned to. False if there is no such gang.
    pub fn set_gang_queue(&mut self, id: GangId, edges: &[EdgeId]) -> bool {
        let mut queue: Vec<EdgeId> = Vec::new();
        for &edge in edges {
            if !queue.contains(&edge) && self.may_work(id, edge) {
                queue.push(edge);
            }
        }
        let Some(gang) = self.gang_mut(id) else { return false };
        gang.queue = queue;
        true
    }

    /// Puts a gang on a job, ahead of the rest of its queue; it goes there in the next
    /// hour if there is anything it can do. False if there is no such gang or job, or it
    /// may not work there: see [`World::set_gang_queue`].
    pub fn put_gang_on(&mut self, id: GangId, edge: EdgeId) -> bool {
        if !self.may_work(id, edge) {
            return false;
        }
        let Some(gang) = self.gang_mut(id) else { return false };
        gang.queue.retain(|e| *e != edge);
        gang.queue.insert(0, edge);
        true
    }

    /// Takes a job out of a gang's queue, and the gang off it if it is there. If the gang
    /// roams it may come back by itself: see [`World::set_gang_roams`]. False if there is
    /// no such gang.
    pub fn take_gang_off(&mut self, id: GangId, edge: EdgeId) -> bool {
        let Some(gang) = self.gang_mut(id) else { return false };
        gang.queue.retain(|e| *e != edge);
        if gang.at == Some(edge) {
            gang.at = None;
            gang.face = None;
            gang.status = GangStatus::NoWork;
        }
        true
    }

    /// Whether a gang takes any order it can work when it can work none in its queue. One
    /// that does not works its queue and nothing else.
    pub fn set_gang_roams(&mut self, id: GangId, roams: bool) -> bool {
        let Some(gang) = self.gang_mut(id) else { return false };
        gang.roams = roams;
        true
    }

    /// Sets the hours worked on one job, or puts it back on those of its project or the
    /// company (`company.pattern`). False if no job is building that edge.
    pub fn set_job_pattern(&mut self, edge: EdgeId, pattern: Option<WorkPattern>) -> bool {
        let Some(job) = self.jobs.iter_mut().find(|j| j.edge == edge) else { return false };
        job.pattern = pattern;
        true
    }

    /// The hours worked on a job: its own, or its project's, or the company's.
    pub fn pattern_for(&self, edge: EdgeId) -> WorkPattern {
        self.jobs.iter().find(|j| j.edge == edge).map_or(self.company.pattern, |job| self.hours_of(job))
    }

    fn hours_of(&self, job: &Job) -> WorkPattern {
        let of_project = || self.project(job.project?)?.pattern();
        job.pattern.or_else(of_project).unwrap_or(self.company.pattern)
    }

    /// The man-hours a proposal would take, by day, in fair weather and with basic tools,
    /// whether or not work is done by gangs. Divide by men times hours a day for days of
    /// work.
    pub fn man_hours(&self, proposal: &Proposal) -> ManHours {
        let usual = Labour::default();
        let labour = self.rules.labour.as_ref().unwrap_or(&usual);
        man_hours(
            labour,
            &self.cover.rules().clearing,
            proposal.survey.volumes.fill,
            proposal.dug,
            &proposal.clearing,
            &proposal.pieces,
            proposal.turnouts,
        )
    }

    /// A light copy of the company, its track and its jobs, on which work moves the earth
    /// the survey expects and never touches the ground. Orders can be given to it to see
    /// how they would go (`sketch.hire_gang(..)`, `sketch.put_gang_on(..)`, then
    /// `sketch.forecast(..)`) and the world it was made from never knows. It supposes
    /// that money, supplies and somewhere to tip spoil are found when they are needed.
    /// Its terrain is the untouched land, so do not survey new track on it.
    pub fn sketch(&self) -> World {
        let c = &self.company;
        World {
            terrain: self.terrain.untouched(),
            cover: self.cover.clone(),
            track: self.track.clone(),
            company: Company {
                funds: c.funds,
                crews: c.crews,
                spoil: c.spoil,
                cut: c.cut,
                fill: c.fill,
                borrowed: c.borrowed,
                tipped: c.tipped,
                rock: c.rock,
                bored: c.bored,
                used: c.used,
                gangs: c.gangs.clone(),
                pattern: c.pattern,
            },
            rules: self.rules.clone(),
            calendar: self.calendar,
            now: self.now,
            jobs: self.jobs.clone(),
            events: Vec::new(),
            home: self.home,
            surplus: Vec::new(),
            projects: self.projects.clone(),
            last_project: self.last_project,
            project_news: Vec::new(),
            slopes: self.slopes.clone(),
            most_spoil: c.spoil,
            sketch: true,
            log: None,
        }
    }

    /// When each job is expected to start and open, and who will work on it, if nobody's
    /// orders change: found by working a [`World::sketch`] forward until everything is
    /// open, or until `until`. The sky is asked about the days to come, so a sky that
    /// knows its future weather gives a forecast that does too; [`logistically_core::Steady`]
    /// gives one for fair weather. Changes nothing.
    ///
    /// Projects that have only been planned are left out; those with a time set to start
    /// are taken to start then. Ground closed to the gangs ([`World::set_closed`]) is taken
    /// to stay closed: jobs on it have no end, and are held up by [`JobStatus::NoRight`].
    /// See [`World::forecast_with`].
    pub fn forecast(&self, until: GameTime, sky: &dyn Sky) -> Forecast {
        self.forecast_with(&[], until, sky)
    }

    /// As [`World::forecast`], as if these projects were started now, those with a time
    /// set to start aside.
    pub fn forecast_with(&self, planned: &[ProjectId], until: GameTime, sky: &dyn Sky) -> Forecast {
        let mut sketch = self.sketch();
        for &id in planned {
            if self.project(id).is_some_and(|p| p.state() == ProjectState::Draft) {
                sketch.release_project(id);
            }
        }
        sketch.run_forecast(until, sky, None)
    }

    /// Works a sketch forward and says how it went, stopping early once project `only` is
    /// finished, if one is given.
    pub(crate) fn run_forecast(&mut self, until: GameTime, sky: &dyn Sky, only: Option<ProjectId>) -> Forecast {
        let sketch = self;
        let (made, funds) = (sketch.now, sketch.company.funds);
        let waits = |sketch: &World, project: Option<ProjectId>| {
            project.and_then(|p| sketch.project(p)).is_some_and(|p| p.state() == ProjectState::Draft)
        };
        let planned: Vec<EdgeId> =
            sketch.jobs.iter().filter(|j| j.held && waits(sketch, j.project)).map(|j| j.edge).collect();
        sketch.jobs.retain(|j| !planned.contains(&j.edge));
        let reach = sketch.reach();
        let mut jobs: Vec<JobForecast> = sketch
            .jobs
            .iter()
            .map(|job| JobForecast {
                edge: job.edge,
                starts: job.began,
                finishes: None,
                waiting_on: (job.status != JobStatus::Working).then_some(job.status),
                behind: sketch.nearest_end(job.edge, &reach).and_then(|(_, _, through)| through),
                held_up: Vec::new(),
            })
            .collect();
        let mut stints: Vec<Stint> = Vec::new();
        // The last stint of each gang.
        let mut latest: HashMap<GangId, usize> = HashMap::new();
        let done = |sketch: &World| match only {
            Some(id) => sketch.project(id).is_none_or(|p| p.state() == ProjectState::Finished),
            None => sketch.jobs.is_empty(),
        };
        while !done(sketch) && sketch.now + Span::HOUR <= until {
            let from = sketch.now;
            sketch.step(sky);
            for event in std::mem::take(&mut sketch.events) {
                let (Event::Started(edge) | Event::Opened(edge)) = event else { continue };
                let Some(job) = jobs.iter_mut().find(|j| j.edge == edge) else { continue };
                match event {
                    Event::Started(_) => job.starts = Some(sketch.now),
                    _ => job.finishes = Some(sketch.now),
                }
            }
            for gang in &sketch.company.gangs {
                let (GangStatus::Grading(edge) | GangStatus::Laying(edge)) = gang.status else { continue };
                match latest.get(&gang.id) {
                    Some(&i) if stints[i].edge == edge => stints[i].to = sketch.now,
                    _ => {
                        latest.insert(gang.id, stints.len());
                        stints.push(Stint { gang: gang.id, edge, from, to: sketch.now });
                    }
                }
            }
            for job in &sketch.jobs {
                if matches!(job.status, JobStatus::Working | JobStatus::NotOrdered)
                    || (sketch.rules.labour.is_some() && !sketch.hours_of(job).is_on(&sketch.calendar, from))
                {
                    continue;
                }
                let Some(expected) = jobs.iter_mut().find(|j| j.edge == job.edge) else { continue };
                match expected.held_up.iter_mut().find(|h| h.why == job.status) {
                    Some(held) => held.hours += 1.0,
                    None => expected.held_up.push(HeldUp { why: job.status, hours: 1.0 }),
                }
            }
            // With nothing left but closed ground and what lies beyond it, no more can happen.
            let shut = |j: &Job| matches!(j.status, JobStatus::NoRight | JobStatus::NoAccess);
            if sketch.jobs.iter().any(|j| j.status == JobStatus::NoRight)
                && sketch.jobs.iter().all(shut)
                && sketch.company.gangs.iter().all(|g| g.at.is_none())
            {
                break;
            }
        }
        let all = jobs.iter().all(|j| j.finishes.is_some());
        Forecast {
            made,
            finishes: if all { jobs.iter().filter_map(|j| j.finishes).max() } else { None },
            jobs,
            stints,
            cost: funds - sketch.company.funds,
        }
    }
}

/// How the gangs work.
impl World {
    pub(crate) fn next_gang(&self) -> GangId {
        GangId(self.company.gangs.iter().map(|g| g.id.0 + 1).max().unwrap_or(1))
    }

    /// Keeps as many gangs as the company has crews, for whoever changes only the number.
    fn muster(&mut self, labour: &Labour) {
        while (self.company.gangs.len() as u32) < self.company.crews {
            let id = self.next_gang();
            self.company.gangs.push(Gang::new(id, labour.gang_men));
        }
        if self.company.gangs.len() > self.company.crews as usize {
            self.company.gangs.truncate(self.company.crews as usize);
            self.forget_lost_gangs();
        }
    }

    /// Forgets a job that is no more.
    pub(crate) fn release(&mut self, edge: EdgeId) {
        for gang in &mut self.company.gangs {
            gang.queue.retain(|e| *e != edge);
            if gang.at == Some(edge) {
                gang.at = None;
                gang.face = None;
            }
        }
    }

    /// Shares out what gangs had done and been told about an edge that has been split
    /// `at` metres along its `length`. The job stays with `working`; gangs told to work
    /// the edge work that part and then the other.
    pub(crate) fn share_gangs(
        &mut self,
        first: EdgeId,
        second: EdgeId,
        working: EdgeId,
        spans: &[(f64, f64)],
        (at, length): (f64, f64),
    ) {
        for (edge, from, to) in [(first, 0.0, at), (second, at, length)] {
            let Some(job) = self.jobs.iter_mut().find(|j| j.edge == edge) else { continue };
            job.spans.clear();
            // Looked over again, there is nothing left standing where it was cleared.
            job.cleared.clear();
            job.sounded.clear();
            for &(a, b) in spans {
                add_span(&mut job.spans, (a.max(from) - from, b.min(to) - from));
            }
            // Ground broken ahead of the rails counts as begun on either part.
            if !job.spans.is_empty()
                && let Some(e) = self.track.edge_mut(edge)
                && e.state == EdgeState::Planned
            {
                e.state = EdgeState::Building { from: End::A, progress: 0.0 };
                job.graded = 0.0;
                job.has_crew = true;
                job.began = Some(self.now);
            }
        }
        let other = if working == first { second } else { first };
        let other_left = self.jobs.iter().any(|j| j.edge == other);
        for gang in &mut self.company.gangs {
            if let Some(i) = gang.queue.iter().position(|e| *e == first) {
                gang.queue[i] = working;
                if other_left {
                    gang.queue.insert(i + 1, other);
                }
            }
            if gang.at == Some(first) {
                gang.at = Some(working);
                gang.face = None;
            }
        }
    }

    /// What a stretch of a job's edge is expected to move when nothing is known of how it
    /// lies along it: its even share of what the survey expects of the ground still to be
    /// graded.
    pub(crate) fn even_share(&self, index: usize, window: (f64, f64)) -> Volumes {
        let job = &self.jobs[index];
        let Some(edge) = self.track.edge(job.edge) else { return Volumes::default() };
        let length = edge.segment.length;
        let left: f64 = gaps(&graded_spans(job, edge.state, length), length, End::A)
            .into_iter()
            .map(|gap| on_ground(&edge.structures, gap))
            .sum();
        let share = if left > EPS { (on_ground(&edge.structures, window) / left).min(1.0) } else { 0.0 };
        Volumes {
            cut: (edge.survey.volumes.cut - edge.moved.cut).max(0.0) * share,
            fill: (edge.survey.volumes.fill - edge.moved.fill).max(0.0) * share,
        }
    }

    /// Track that has only been planned leads nowhere.
    pub(crate) fn reach(&self) -> Reach {
        let mut reach = Reach::default();
        let edges: Vec<(EdgeId, NodeId, NodeId, f64)> = self
            .jobs
            .iter()
            .filter(|j| !j.held)
            .filter_map(|j| {
                // Nobody gets over closed ground to what lies beyond it.
                let far = |length: f64| if j.closed.is_empty() { length } else { f64::INFINITY };
                self.track.edge(j.edge).map(|e| (j.edge, e.a, e.b, far(e.segment.length)))
            })
            .collect();
        for &(_, a, b, _) in &edges {
            for node in [a, b] {
                if self.track.is_reached(node) {
                    reach.insert(node, (0.0, None));
                }
            }
        }
        // Orders mostly run on from one another, so one or two rounds settle it.
        loop {
            let mut changed = false;
            for &(edge, a, b, length) in &edges {
                for (from, to) in [(a, b), (b, a)] {
                    let Some(&(d, _)) = reach.get(&from) else { continue };
                    if reach.get(&to).is_none_or(|&(known, _)| d + length < known - EPS) {
                        reach.insert(to, (d + length, Some(edge)));
                        changed = true;
                    }
                }
            }
            if !changed {
                return reach;
            }
        }
    }

    /// The end of a job's edge that rails will come to first, how far it is from open
    /// track, and the job they come through.
    pub(crate) fn nearest_end(&self, edge: EdgeId, reach: &Reach) -> Option<(End, f64, Option<EdgeId>)> {
        let e = self.track.edge(edge)?;
        // Rails already laid settle it.
        if let EdgeState::Building { from, progress } = e.state
            && progress > 0.0
        {
            return Some((from, 0.0, None));
        }
        let at = |end: End| reach.get(&e.node(end)).map(|&(d, through)| (end, d, through));
        match (at(End::A), at(End::B)) {
            (Some(a), Some(b)) => Some(if a.1 <= b.1 { a } else { b }),
            (a, b) => a.or(b),
        }
    }

    /// Whether a gang is the first on a job.
    fn leads(&self, g: usize, edge: EdgeId) -> bool {
        !self.company.gangs[..g].iter().any(|o| o.at == Some(edge))
    }

    /// Whether there is room at the railhead for a gang, with the gangs already there:
    /// the lead, and those with no ground of their own to grade.
    fn railhead_room(&self, labour: &Labour, g: usize, edge: EdgeId) -> bool {
        let gangs = &self.company.gangs;
        let there: u32 = gangs[..g]
            .iter()
            .enumerate()
            .filter(|(i, o)| o.at == Some(edge) && (o.face.is_none() || self.leads(*i, edge)))
            .map(|(_, o)| o.men)
            .sum();
        there == 0 || there + gangs[g].men <= labour.railhead_men
    }

    /// Finds a gang somewhere to grade on a job, in metres from the edge's A end: the
    /// nearest ground to the railhead that nobody is working up to; otherwise the middle
    /// of the longest stretch another gang has before it, if there is room there for
    /// both; otherwise the far heading of a tunnel being driven from one end.
    fn find_face(&self, labour: &Labour, g: usize, index: usize, end: End) -> Option<f64> {
        let id = self.jobs[index].edge;
        let edge = self.track.edge(id)?;
        let length = edge.segment.length;
        let flip = |s: f64| along(end, length, s, s).0;
        let job = &self.jobs[index];
        let gaps = gaps(&done_or_closed(&job.spans, job, length, end), length, end);
        let mut faces: Vec<f64> = self
            .company
            .gangs
            .iter()
            .enumerate()
            .filter(|(i, o)| *i != g && o.at == Some(id))
            .filter_map(|(_, o)| o.face.map(flip))
            .collect();
        faces.sort_by(f64::total_cmp);

        if let Some(gap) = gaps.iter().find(|gap| !faces.iter().any(|f| (f - gap.0).abs() <= EPS)) {
            return Some(flip(gap.0));
        }
        let tunnels = tunnels(&edge.structures, length, end);
        let ground = 2.0 * f64::from(self.company.gangs[g].men) * labour.ground_per_man;
        let mut best: Option<(f64, f64)> = None;
        for &(from, to) in &gaps {
            let inside: Vec<f64> = faces.iter().copied().filter(|f| *f >= from - EPS && *f < to - EPS).collect();
            for (i, &a) in inside.iter().enumerate() {
                let b = inside.get(i + 1).copied().unwrap_or(to);
                let mut middle = 0.5 * (a + b);
                // There is no way into the middle of a tunnel but through its ends.
                if let Some(t) = tunnels.iter().find(|t| middle > t.0 && middle < t.1) {
                    middle = t.1;
                }
                if b - a >= ground && b - middle >= 0.5 * ground && best.is_none_or(|(l, _)| b - a > l) {
                    best = Some((b - a, middle));
                }
            }
        }
        if let Some((_, middle)) = best {
            return Some(flip(middle));
        }
        let heading = faces.iter().copied().find(|f| {
            tunnels.iter().any(|t| *f >= t.0 - EPS && *f < t.1 - EPS)
                && faces.iter().filter(|o| (*o - f).abs() <= EPS).count() < labour.headings
        })?;
        Some(flip(heading))
    }

    /// Whether a gang could do anything on a job, weather and hours aside; and if so where
    /// it would grade. Otherwise, why not.
    fn room(&self, labour: &Labour, g: usize, edge: EdgeId, reach: &Reach) -> Result<Option<f64>, JobStatus> {
        let index = self.jobs.iter().position(|j| j.edge == edge).ok_or(JobStatus::NoAccess)?;
        if !self.may_work(self.company.gangs[g].id, edge) {
            return Err(JobStatus::NotOrdered);
        }
        let (end, distance, _) = self.nearest_end(edge, reach).ok_or(JobStatus::NoAccess)?;
        if distance > labour.grade_ahead {
            return Err(JobStatus::NoAccess);
        }
        if self.shut_out(index, end) {
            return Err(JobStatus::NoRight);
        }
        let face = self.find_face(labour, g, index, end);
        if face.is_some() || (distance <= 0.0 && self.railhead_room(labour, g, edge)) {
            return Ok(face);
        }
        Err(if distance > 0.0 && !self.to_grade(index) { JobStatus::NoAccess } else { JobStatus::Crowded })
    }

    /// Whether closed ground is all that is left of a job, for gangs coming from `end`.
    fn shut_out(&self, index: usize, end: End) -> bool {
        let job = &self.jobs[index];
        let Some(edge) = self.track.edge(job.edge).filter(|_| !job.closed.is_empty()) else { return false };
        let length = edge.segment.length;
        let progress = if let EdgeState::Building { progress, .. } = edge.state { progress } else { 0.0 };
        let graded = graded_from(&job.spans, length, end);
        let turnouts = job.turnouts > 0 && closed_from(job, length, end) > EPS;
        graded < length - EPS
            && graded <= progress + EPS
            && !turnouts
            && gaps(&done_or_closed(&job.spans, job, length, end), length, end).is_empty()
    }

    /// Whether any of a job's ground is still to be graded.
    fn to_grade(&self, index: usize) -> bool {
        let job = &self.jobs[index];
        self.track.edge(job.edge).is_some_and(|e| !gaps(&job.spans, e.segment.length, End::A).is_empty())
    }

    /// Whether frost has left a job with nothing to do: all that can be cleared or blasted
    /// has been, rails cannot go on, and no tunnel is still to be bored.
    fn frozen_out(&self, edge: EdgeId, from: GameTime, sky: &dyn Sky) -> bool {
        let Some(job) = self.jobs.iter().find(|j| j.edge == edge && !j.cleared.is_empty()) else { return false };
        let Some(e) = self.track.edge(edge) else { return false };
        let length = e.segment.length;
        let bores = tunnels(&e.structures, length, End::A);
        let end = if let EdgeState::Building { from, .. } = e.state { from } else { End::A };
        let left = |seen: &[(f64, f64)]| {
            let mut seen = done_or_closed(seen, job, length, end);
            job.spans.iter().chain(&bores).for_each(|s| add_span(&mut seen, *s));
            !gaps(&seen, length, End::A).is_empty()
        };
        let rails = match e.state {
            EdgeState::Building { from, progress } => graded_from(&job.spans, length, from) > progress + EPS,
            _ => false,
        };
        let boring = gaps(&done_or_closed(&job.spans, job, length, end), length, End::A)
            .iter()
            .any(|gap| bores.iter().any(|b| b.0.max(gap.0) < b.1.min(gap.1) - EPS));
        if rails || boring || left(&job.cleared) || left(&job.sounded) {
            return false;
        }
        let middle = e.segment.point(0.5 * length);
        let height = f64::from(e.segment.height_at(0.5 * length));
        sky.conditions(from + Span::minutes(30), middle.x, middle.y, height).frozen
    }

    /// Settles which job a gang is on.
    fn place(&mut self, labour: &Labour, g: usize, reach: &Reach, from: GameTime, sky: &dyn Sky) {
        let gang = &self.company.gangs[g];
        let now_at = gang.at;
        let room = |edge: EdgeId| self.room(labour, g, edge, reach).is_ok();
        // Work that waits for the thaw is passed over for work that does not.
        let waits: Vec<EdgeId> =
            self.jobs.iter().map(|j| j.edge).filter(|e| self.frozen_out(*e, from, sky)).collect();
        let theirs = |edge: EdgeId| gang.roams || gang.queue.contains(&edge);
        let other = !waits.is_empty() && self.jobs.iter().any(|j| theirs(j.edge) && !waits.contains(&j.edge) && room(j.edge));
        let can = |edge: EdgeId| room(edge) && !(other && waits.contains(&edge));
        let alone =
            |edge: EdgeId| !self.company.gangs.iter().enumerate().any(|(i, o)| i != g && o.at == Some(edge));
        let mut pick = gang.queue.iter().copied().find(|e| can(*e));
        if pick.is_none() && gang.roams {
            let here = now_at.filter(|e| can(*e));
            let orders = || self.jobs.iter().map(|j| j.edge);
            pick = here
                .filter(|e| alone(*e))
                .or_else(|| orders().find(|e| alone(*e) && can(*e)))
                .or(here)
                .or_else(|| orders().find(|e| can(*e)));
        }
        if pick == now_at && pick.is_some() {
            return;
        }
        // Where it would start, or what keeps it from the first job it was given.
        let face = pick.and_then(|e| self.room(labour, g, e, reach).ok().flatten());
        let waiting = gang.queue.first().and_then(|&e| self.room(labour, g, e, reach).err());
        let gang = &mut self.company.gangs[g];
        gang.at = pick;
        gang.face = face;
        if pick.is_none() {
            gang.status = waiting.map_or(GangStatus::NoWork, GangStatus::Idle);
        }
    }

    /// One hour of construction worked by gangs, ending now.
    pub(crate) fn gang_hour(&mut self, sky: &dyn Sky) {
        let Some(labour) = self.rules.labour.clone() else { return };
        let from = GameTime(self.now.0 - Span::HOUR.0);
        self.muster(&labour);
        if self.calendar.midnight(from) == from {
            self.pay_board(&labour);
        }
        // In a sketch nobody looks at the hours when nothing can happen.
        if self.sketch
            && !self.company.pattern.is_on(&self.calendar, from)
            && !self.jobs.iter().any(|j| !j.held && self.hours_of(j).is_on(&self.calendar, from))
        {
            for gang in &mut self.company.gangs {
                gang.status = GangStatus::Idle(JobStatus::OffShift);
            }
            return;
        }
        self.take_over(&labour);

        let reach = self.reach();
        for g in 0..self.company.gangs.len() {
            self.place(&labour, g, &reach, from, sky);
        }
        for g in 0..self.company.gangs.len() {
            self.gang_work(&labour, g, from, sky);
        }
        for index in 0..self.jobs.len() {
            self.report(&labour, index, &reach);
        }

        self.pass_on_leftovers();
        let open = |id: EdgeId| self.track.edge(id).is_some_and(|e| e.is_open());
        let done: Vec<EdgeId> = self.jobs.iter().map(|j| j.edge).filter(|e| open(*e)).collect();
        self.jobs.retain(|job| !done.contains(&job.edge));
        for edge in done {
            self.release(edge);
        }
    }

    /// Sets a job's status from what the gangs on it did, or from why it has none.
    fn report(&mut self, labour: &Labour, index: usize, reach: &Reach) {
        let id = self.jobs[index].edge;
        if self.jobs[index].held {
            self.jobs[index].status = JobStatus::NotOrdered;
            return;
        }
        let there = || self.company.gangs.iter().filter(|o| o.at == Some(id)).map(|o| o.status);
        let idle = there().find_map(|s| match s {
            GangStatus::Idle(why) => Some(why),
            _ => None,
        });
        let status = if there().any(GangStatus::working) {
            self.jobs[index].wants.map_or(JobStatus::Working, JobStatus::NoMaterials)
        } else if let Some(why) = idle {
            why
        } else if self.nearest_end(id, reach).is_some_and(|(end, d, _)| d <= labour.grade_ahead && self.shut_out(index, end)) {
            JobStatus::NoRight
        } else {
            let distance = self.nearest_end(id, reach).map_or(f64::INFINITY, |(_, d, _)| d);
            if distance <= 0.0 || (distance <= labour.grade_ahead && self.to_grade(index)) {
                JobStatus::NoCrew
            } else {
                JobStatus::NoAccess
            }
        };
        let begun = self.track.edge(id).and_then(|e| match e.state {
            EdgeState::Building { from, .. } => Some((from, e.segment.length)),
            _ => None,
        });
        let job = &mut self.jobs[index];
        job.status = status;
        if let Some((from, length)) = begun {
            job.has_crew = true;
            job.graded = graded_from(&job.spans, length, from);
        }
    }

    /// Feeds the gangs that lost yesterday altogether.
    fn pay_board(&mut self, labour: &Labour) {
        let shifts = self.company.pattern.shift_count();
        for g in 0..self.company.gangs.len() {
            let gang = &mut self.company.gangs[g];
            let fed = gang.missed && !gang.worked;
            (gang.missed, gang.worked) = (false, false);
            if fed {
                let cost = Money::dollars(f64::from(gang.men * shifts) * labour.board);
                let id = gang.id;
                self.company.funds -= cost;
                if let Some(edge) = self.piece_waiting_for(id) {
                    self.note(edge, None, |tally| tally.costs.board += cost);
                }
            }
        }
    }

    /// Takes over work that a bare crew left part-way.
    fn take_over(&mut self, labour: &Labour) {
        for job in &mut self.jobs {
            let Some(edge) = self.track.edge(job.edge) else { continue };
            if job.spans.is_empty() {
                job.spans = graded_spans(job, edge.state, edge.segment.length);
            }
            if job.owed_hours > 0.0
                && let Some(gang) = self.company.gangs.iter_mut().find(|g| g.owed == [0.0; 4])
            {
                gang.owed[Task::Earth as usize] = std::mem::take(&mut job.owed_hours) * f64::from(labour.gang_men);
            }
        }
    }

    /// One gang's hour.
    fn gang_work(&mut self, labour: &Labour, g: usize, from: GameTime, sky: &dyn Sky) {
        let Some(id) = self.company.gangs[g].at else {
            // Waiting for a job, or for a way to one.
            if self.company.pattern.is_on(&self.calendar, from) {
                self.company.gangs[g].missed = true;
            }
            return;
        };
        let pattern = self.pattern_for(id);
        if !pattern.is_on(&self.calendar, from) {
            let today = pattern.days.contains(self.calendar.weekday(from));
            self.company.gangs[g].status =
                GangStatus::Idle(if today { JobStatus::OffShift } else { JobStatus::RestDay });
            return;
        }
        let Some(edge) = self.track.edge(id) else { return };
        let at = match (self.company.gangs[g].face, edge.state) {
            (Some(face), _) => face,
            (None, EdgeState::Building { from, progress }) => along(from, edge.segment.length, progress, progress).0,
            _ => 0.0,
        };
        let place = edge.segment.point(at);
        let height = f64::from(edge.segment.height_at(at));
        let weather = sky.conditions(from + Span::minutes(30), place.x, place.y, height);
        let hour = Hour::new(labour, &pattern, &self.calendar, from, &weather);

        // The share of the hour still to be used, and what came of the rest.
        let mut left = 1.0;
        let (mut graded, mut laid, mut why) = (false, false, None);
        while left > EPS {
            let owed = self.company.gangs[g].owed;
            let task = Task::ALL.into_iter().find(|t| owed[*t as usize] > 0.0 && hour.rate(*t).is_ok());
            if let Some(task) = task {
                self.spend(labour, g, task, &hour, &mut left);
                if task == Task::Lay { laid = true } else { graded = true }
                continue;
            }
            if self.track.edge(id).is_none_or(|e| e.is_open()) {
                break;
            }
            if self.broke() {
                why = Some(JobStatus::NoFunds);
                break;
            }
            // The lead sees to the rails first, the rest to the ground.
            let lead = self.leads(g, id);
            let first = if lead { self.lay(labour, g, id, &hour) } else { self.grade(labour, g, id, &hour) };
            let Err(first) = first else { continue };
            let second = if lead { self.grade(labour, g, id, &hour) } else { self.lay(labour, g, id, &hour) };
            let Err(second) = second else { continue };
            // That there is nowhere to do a thing says less than what stops it.
            let vague = |s: JobStatus| matches!(s, JobStatus::NoAccess | JobStatus::Crowded);
            why = Some(if vague(first) && !vague(second) { second } else { first });
            break;
        }
        let gang = &mut self.company.gangs[g];
        gang.status = match (laid, graded) {
            (true, _) => GangStatus::Laying(id),
            (_, true) => GangStatus::Grading(id),
            _ => GangStatus::Idle(why.unwrap_or(JobStatus::Crowded)),
        };
        gang.worked |= laid || graded;
        gang.missed |= !(laid || graded);
    }

    /// Works off what a gang owes with what is left of its hour, and pays it for any time
    /// beyond what the contract prices hold.
    fn spend(&mut self, labour: &Labour, g: usize, task: Task, hour: &Hour, left: &mut f64) {
        let Ok(rate) = hour.rate(task) else { return };
        let gang = &mut self.company.gangs[g];
        let men = f64::from(match task {
            Task::Bore => gang.men.min(labour.heading_men),
            Task::Lay => gang.men.min(labour.railhead_men),
            Task::Earth | Task::Winter => gang.men,
        });
        let most = men * rate.output;
        let owed = &mut gang.owed[task as usize];
        let work = owed.min(most * *left);
        let share = work / most;
        *left -= share;
        *owed = if *owed - work <= EPS { 0.0 } else { *owed - work };
        let paid = share * men * rate.pay;
        let contractor = if gang.contract { paid * labour.contract_premium } else { 0.0 };
        let cost = Money::dollars((paid - work + contractor) * labour.wage);
        let edge = gang.owed_on;
        self.company.funds -= cost;
        if let Some(edge) = edge {
            self.note(edge, None, |tally| tally.costs.premiums += cost);
        }
    }

    /// Breaks ground on a job, or finds rails coming to it from another end than was
    /// expected.
    fn begin(&mut self, index: usize, end: End) {
        let id = self.jobs[index].edge;
        let Some(edge) = self.track.edge_mut(id) else { return };
        match edge.state {
            EdgeState::Building { progress, .. } if progress > 0.0 => return,
            _ => edge.state = EdgeState::Building { from: end, progress: 0.0 },
        }
        if self.jobs[index].began.is_none() {
            self.jobs[index].began = Some(self.now);
            self.events.push(Event::Started(id));
        }
    }

    /// Lays a stride of track from the railhead over graded ground, raising any trestle
    /// on the way. The gang then owes the man-hours for it.
    fn lay(&mut self, labour: &Labour, g: usize, id: EdgeId, hour: &Hour) -> Result<(), JobStatus> {
        let index = self.jobs.iter().position(|j| j.edge == id).ok_or(JobStatus::NoAccess)?;
        let edge = self.track.edge(id).ok_or(JobStatus::NoAccess)?;
        let (from, progress) = match edge.state {
            EdgeState::Building { from, progress } if progress > 0.0 => (from, progress),
            _ => (self.track.reached_end(id).ok_or(JobStatus::NoAccess)?, 0.0),
        };
        if !self.railhead_room(labour, g, id) {
            return Err(JobStatus::Crowded);
        }
        let length = edge.segment.length;
        let turnouts = self.jobs[index].turnouts;
        let year = self.calendar.date(self.now).year;
        let graded = graded_from(&self.jobs[index].spans, length, from);
        if turnouts > 0 && closed_from(&self.jobs[index], length, from) <= EPS {
            return Err(JobStatus::NoRight);
        }
        if turnouts == 0 && graded <= progress + EPS {
            return Err(JobStatus::NoAccess);
        }
        hour.lay?;
        if turnouts > 0 {
            // Switches and crossings are laid first, and paid for when a gang arrives.
            self.begin(index, from);
            self.jobs[index].turnouts = 0;
            let cost = Money::dollars(f64::from(turnouts) * self.rules.turnout_cost);
            self.company.funds -= cost;
            let gang = &mut self.company.gangs[g];
            let work = ManHours { turnouts: f64::from(turnouts) * labour.turnout_man_hours, ..ManHours::default() };
            let hours = self.rules.practice.as_worked(&work, &labour.equipment(gang.outfit), year);
            gang.owed[Task::Lay as usize] += hours.total();
            gang.owed_on = Some(id);
            let at = along(from, length, 0.0, 1.0);
            self.note(id, Some(at), |tally| {
                tally.turnouts += turnouts;
                tally.hours.add(&hours);
                tally.work.add(&work);
                tally.costs.turnouts += cost;
            });
            return Ok(());
        }
        let lay_to = (progress + self.rules.stride).min(graded);
        let stretch = along(from, length, progress, lay_to);
        let laid = laying(&self.rules, &edge.structures, &edge.works, stretch);
        let needs = laid.materials;
        let supplied = self.rules.supply_materials && !self.sketch;
        let job = &mut self.jobs[index];
        if supplied && let Some(wants) = needs.first_short(&job.stock) {
            job.wants = Some(wants);
            if !job.stalled {
                job.stalled = true;
                self.events.push(Event::Stalled { edge: id, wants });
            }
            return Err(JobStatus::NoMaterials(wants));
        }
        job.wants = None;
        if std::mem::take(&mut job.stalled) {
            self.events.push(Event::Resumed(id));
        }
        if supplied {
            job.stock.take(needs);
        }
        job.used.add(needs);
        self.company.used.add(needs);
        self.begin(index, from);
        let step = lay_to - progress;
        let track_dollars = step * self.rules.track_cost_here();
        self.company.funds -= Money::dollars(track_dollars + laid.dollars());
        let gang = &mut self.company.gangs[g];
        let mut work = laid.work;
        work.track += step * labour.track_man_hours;
        let hours = self.rules.practice.as_worked(&work, &labour.equipment(gang.outfit), year);
        gang.owed[Task::Lay as usize] += hours.total();
        gang.owed_on = Some(id);
        self.note(id, Some(stretch), |tally| {
            tally.materials.add(needs);
            tally.hours.add(&hours);
            tally.work.add(&work);
            tally.costs.track += Money::dollars(track_dollars);
            tally.costs.structures += Money::dollars(laid.bridges);
            tally.costs.protection += Money::dollars(laid.guards);
        });
        if lay_to >= length - EPS {
            self.open_edge(id);
        } else if let Some(edge) = self.track.edge_mut(id) {
            edge.state = EdgeState::Building { from, progress: lay_to };
        }
        Ok(())
    }

    /// Grades a stride of ground where a gang is, or bores a step of tunnel. The gang then
    /// owes the man-hours for it.
    fn grade(&mut self, labour: &Labour, g: usize, id: EdgeId, hour: &Hour) -> Result<(), JobStatus> {
        let index = self.jobs.iter().position(|j| j.edge == id).ok_or(JobStatus::NoAccess)?;
        let end = self.nearest_end(id, &self.reach()).ok_or(JobStatus::NoAccess)?.0;
        let edge = self.track.edge(id).ok_or(JobStatus::NoAccess)?;
        let length = edge.segment.length;
        let flip = |s: f64| along(end, length, s, s).0;
        let job = &self.jobs[index];
        let ungraded = gaps(&done_or_closed(&job.spans, job, length, end), length, end);
        if ungraded.is_empty() {
            let shut = !job.closed.is_empty() && self.to_grade(index);
            self.company.gangs[g].face = None;
            return Err(if shut { JobStatus::NoRight } else { JobStatus::NoAccess });
        }
        // Where it was, if there is still ground before it; otherwise somewhere new.
        let gap_at = |s: f64| ungraded.iter().copied().find(|gap| s >= gap.0 - EPS && s < gap.1 - EPS);
        let here = self.company.gangs[g].face.map(flip);
        let (face, gap) = match here.and_then(|s| Some((s, gap_at(s)?))) {
            Some(found) => found,
            None => {
                self.company.gangs[g].face = None;
                let face = self.find_face(labour, g, index, end).ok_or(JobStatus::Crowded)?;
                self.company.gangs[g].face = Some(face);
                (flip(face), gap_at(flip(face)).ok_or(JobStatus::Crowded)?)
            }
        };

        let tunnels = tunnels(&edge.structures, length, end);
        let inside = tunnels.iter().find(|t| face >= t.0 - EPS && face < t.1 - EPS);
        let task = if inside.is_some() { Task::Bore } else { Task::Earth };
        if task == Task::Earth && matches!(hour.earth, Err(JobStatus::Frozen)) {
            return self.winter(labour, g, index, end, face);
        }
        hour.rate(task)?;
        if self.spoil_full() {
            return Err(JobStatus::SpoilFull);
        }
        let mut to = gap.1.min(match inside {
            Some(t) => t.1.min(face + labour.tunnel_stride),
            None => face + self.rules.stride,
        });
        // No further than the next tunnel mouth, or the ground another gang is on.
        let others = self.company.gangs.iter().enumerate().filter(|(i, o)| *i != g && o.at == Some(id));
        for mark in tunnels.iter().map(|t| t.0).chain(others.filter_map(|(_, o)| o.face.map(flip))) {
            if mark > face + EPS {
                to = to.min(mark);
            }
        }

        self.grade_step(labour, g, index, end, (face, to, gap.1), task);
        self.company.gangs[g].face = Some(flip(to));
        Ok(())
    }

    /// What can be done on a job in frost, a step at a time: first everything that stands in
    /// the way is felled and hauled off or blasted, then cuttings that are mostly rock are
    /// drilled and dug. Stumps stay in the ground, and earth, and whatever is built as earth
    /// is dug: culverts, walls and drains. The gang keeps its place at the face, and begins
    /// from there.
    fn winter(&mut self, labour: &Labour, g: usize, index: usize, end: End, face: f64) -> Result<(), JobStatus> {
        let id = self.jobs[index].edge;
        let edge = self.track.edge(id).ok_or(JobStatus::NoAccess)?;
        let (length, profile) = (edge.segment.length, edge.profile.clone());
        let bores = tunnels(&edge.structures, length, End::A);
        let next = |job: &Job, seen: &[(f64, f64)]| {
            let mut seen = done_or_closed(seen, job, length, end);
            job.spans.iter().chain(&bores).for_each(|s| add_span(&mut seen, *s));
            let left = gaps(&seen, length, end);
            let ahead = left.iter().find(|gap| gap.1 > face + EPS).map(|gap| (gap.0.max(face), gap.1));
            ahead.or(left.first().copied())
        };
        while let Some((a, b)) = next(&self.jobs[index], &self.jobs[index].cleared) {
            let window = along(end, length, a, b.min(a + self.rules.stride));
            add_span(&mut self.jobs[index].cleared, window);
            let cleared = self.clear_to(id, window, HAULED);
            if cleared == Work::default() {
                continue;
            }
            self.begin(index, end);
            let rules = self.cover.rules().clearing;
            let gear = labour.equipment(self.company.gangs[g].outfit);
            let toil = cleared.toil_with(&rules, &gear);
            let work = ManHours { clearing: cleared.toil(&rules).man_hours, ..ManHours::default() };
            let partly = ManHours { clearing: toil.man_hours, ..ManHours::default() };
            let hours = self.rules.practice.as_worked(&partly, &gear, self.calendar.date(self.now).year);
            let cost = Money::dollars(labour.clearing_cost(&toil));
            self.company.funds -= cost;
            self.note(id, Some(window), |tally| {
                tally.clearing.add(&cleared);
                tally.powder += toil.powder;
                tally.hours.add(&hours);
                tally.work.add(&work);
                tally.costs.clearing += cost;
            });
            let gang = &mut self.company.gangs[g];
            gang.owed[Task::Winter as usize] += hours.total();
            gang.owed_on = Some(id);
            return Ok(());
        }
        while let Some((a, b)) = next(&self.jobs[index], &self.jobs[index].sounded) {
            if self.spoil_full() {
                return Err(JobStatus::SpoilFull);
            }
            let mut to = b.min(a + self.rules.stride);
            for other in self.company.gangs.iter().enumerate().filter(|(i, o)| *i != g && o.at == Some(id)) {
                if let Some(mark) = other.1.face.map(|s| along(end, length, s, s).0).filter(|m| *m > a + EPS) {
                    to = to.min(mark);
                }
            }
            let window = along(end, length, a, to);
            add_span(&mut self.jobs[index].sounded, window);
            let due = profile.between(window.0, window.1);
            let earth = due.earth + due.fill;
            if due.rock > EPS && earth <= labour.earth_in_frost * (earth + due.rock) {
                self.grade_step(labour, g, index, end, (a, to, to), Task::Winter);
                return Ok(());
            }
        }
        Err(JobStatus::Frozen)
    }

    /// Clears and digs from `face` to `to`, measured from `end`, with ungraded ground as far
    /// as `limit`, or bores there, and has the gang owe the man-hours for it.
    fn grade_step(
        &mut self,
        labour: &Labour,
        g: usize,
        index: usize,
        end: End,
        (face, to, limit): (f64, f64, f64),
        task: Task,
    ) {
        let id = self.jobs[index].edge;
        let Some(edge) = self.track.edge(id) else { return };
        let (length, node_a, node_b) = (edge.segment.length, edge.a, edge.b);
        let tunnels = tunnels(&edge.structures, length, end);
        self.begin(index, end);
        let window = along(end, length, face, to);
        let gear = labour.equipment(self.company.gangs[g].outfit);
        let clearing = self.cover.rules().clearing;

        // Trees and rocks ahead of the face are seen to first, no further than the next
        // tunnel or ground already graded. Over a tunnel nothing is touched.
        let mut cleared = Work::default();
        if task != Task::Bore {
            let limit = tunnels.iter().map(|t| t.0).filter(|t| *t > face + EPS).fold(limit, f64::min);
            for (ahead, stage) in [(labour.clear_ahead, BROKEN), (labour.haul_ahead, HAULED)] {
                let far = (face + ahead).max(to).min(limit);
                cleared.add(&self.clear_to(id, along(end, length, face, far), stage));
            }
        }
        // An end gets a slope of its own only where there is no track or graded ground.
        let caps = Caps { start: !self.worked_at(node_a, id), end: !self.worked_at(node_b, id) };
        let digging = self.dig(index, (0.0, length), window, caps);
        if task != Task::Bore {
            cleared.add(&self.clear_worked(id, window, digging.slopes));
        }

        // What the step takes, in man-hours and dollars: everything done to the ground
        // before rails can go on it is added up here, and must agree with `man_hours`.
        let step = to - face;
        let clearing_toil = cleared.toil_with(&clearing, &gear);
        let rock_toil = Work::in_rock(digging.rock).toil_with(&clearing, &gear);
        let mut work = ManHours {
            clearing: cleared.toil(&clearing).man_hours,
            earth: (digging.moved.total() - digging.rock) * labour.earth_man_hours,
            rock: Work::in_rock(digging.rock).toil(&clearing).man_hours,
            ..ManHours::default()
        };
        match task {
            Task::Bore => work.add(&digging.bore_work),
            _ => work.clearing += step * labour.clearing_man_hours,
        }
        // Culverts, walls and drains go in as the ground is dug. What they are made of is
        // found beside the line and carted there, and never waits for a train.
        let along_it = self.track.edge(id).map(|e| self.rules.works_in(labour, &e.works, window, false));
        let mut built = Bill::default();
        let (mut culverts, mut shoring, mut guards) = (0.0, 0.0, 0.0);
        for (kind, bill) in along_it.unwrap_or_default() {
            built.add(&bill);
            *match kind.category() {
                Category::Protection => &mut guards,
                Category::Shoring => &mut shoring,
                _ => &mut culverts,
            } += bill.dollars;
        }
        work.add(&built.work);
        self.company.used.add(built.materials);
        // An outfit does not help alike with every tree and rock: those are reckoned one by
        // one, and only the rest goes by trade.
        let by_hand = work.clearing - cleared.toil(&clearing).man_hours;
        let partly = ManHours { clearing: by_hand + clearing_toil.man_hours, rock: rock_toil.man_hours, ..work };
        let year = self.calendar.date(self.now).year;
        let hours = self.rules.practice.as_worked(&partly, &gear, year);
        let clearing_dollars = labour.clearing_cost(&clearing_toil);
        let rock_dollars = labour.rock_extra(digging.rock, &rock_toil);
        // The price of a tunnel takes in its powder.
        let bored = if task == Task::Bore { self.rules.bore_area * step } else { 0.0 };
        let bore_powder = Work::in_rock(bored).toil(&clearing).powder;
        self.company.funds -= Money::dollars(digging.dollars + clearing_dollars + rock_dollars + built.dollars);
        self.note(id, Some(window), |tally| {
            tally.clearing.add(&cleared);
            tally.powder += clearing_toil.powder + rock_toil.powder + bore_powder;
            tally.hours.add(&hours);
            tally.work.add(&work);
            tally.materials.add(built.materials);
            tally.costs.structures += Money::dollars(culverts);
            tally.costs.shoring += Money::dollars(shoring);
            tally.costs.protection += Money::dollars(guards);
            tally.costs.clearing += Money::dollars(clearing_dollars);
            tally.costs.rock += Money::dollars(rock_dollars);
        });

        add_span(&mut self.jobs[index].spans, window);
        let gang = &mut self.company.gangs[g];
        gang.owed[task as usize] += hours.total();
        gang.owed_on = Some(id);
    }

    /// Whether open track, or ground graded for other track, comes to a node.
    fn worked_at(&self, node: NodeId, except: EdgeId) -> bool {
        self.track.is_reached(node)
            || self.jobs.iter().filter(|j| j.edge != except).any(|job| {
                self.track.edge(job.edge).is_some_and(|e| {
                    (e.a == node && job.spans.first().is_some_and(|s| s.0 <= EPS))
                        || (e.b == node && job.spans.last().is_some_and(|s| s.1 >= e.segment.length - EPS))
                })
            })
    }
}

/// Where the tunnels on an edge are, measured from one of its ends. Shafts part a tunnel
/// into several, since men can get in to work there.
fn tunnels(structures: &[Structure], length: f64, end: End) -> Vec<(f64, f64)> {
    let mut bores = Vec::new();
    for st in structures.iter().filter(|st| st.kind == StructureKind::Tunnel) {
        let mut from = st.from;
        for to in st.shafts_at().chain([st.to]) {
            bores.push(along(end, length, from, to));
            from = to;
        }
    }
    bores
}
