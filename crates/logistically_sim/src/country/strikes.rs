//! What the ground, the water and the weather do to the company's open line, and putting
//! it right.
//!
//! The open track is taken as its unbroken lines, each from one end or switch to the next
//! ([`Chain`]), and each is assessed whole, as a planned project is: a hazard's stretch
//! runs across joints, and cut at each of them it would be another hazard, with another
//! rate, than the player was told of before building. The assessment is made again
//! whenever track opens, and when a protection is finished or falls
//! to pieces. It is saved, so that a loaded game suffers what the game that was saved would
//! have, though its country is still to be founded again.
//!
//! At the turn of each month the hazards are asked what that month's real weather brings
//! ([`hazards::befalls`]). Each event waits for its hour. It then shuts the pieces of track
//! it falls on, in the same way as snow does (`weather`), until section men have put the
//! place right; or, being a drift, puts snow on the rails and leaves the rest to the snow's
//! own rules. The hours a hazard quotes are those of one party of section men at the place
//! round the clock. There is one party, and one more for so much line; the company's own
//! gangs, if they stand idle, go where there is no party and then help where there is. A
//! crossing is rebuilt by bridge builders, who need none of them. As with snow, nobody is
//! sent if no train wants the line.
//!
//! Nothing here happens in a game whose country was never surveyed.
use super::{Country, HazardsView};
use crate::finance::About;
use crate::trains::thousands;
use crate::{Money, Outcome, Refusal, Simulation};
use glam::DVec2;
use logistically_climate::Climate;
use logistically_core::{Calendar, GameTime, Rng, Span};
use logistically_economy::Category;
use logistically_land::{EdgeId, Keeping, LineWork, Structure, StructureKind, WorkKind};
use logistically_region::hazards::{
    self, Assessment, Carried, Damage, Kind, Line, MonthWeather, Protected, Protection, Spot, befalls, days_of,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// A stretch of a piece of track, in metres from its A end.
pub(crate) type Reach = (EdgeId, f64, f64);

/// Follows a switch put into a piece `at` metres along it.
pub(crate) fn split_reaches(reaches: &mut Vec<Reach>, edge: EdgeId, at: f64, second: EdgeId) {
    let mut out = Vec::with_capacity(reaches.len() + 1);
    for &(e, from, to) in reaches.iter() {
        if e != edge || to <= at {
            out.push((e, from, to));
        } else if from >= at {
            out.push((second, from - at, to - at));
        } else {
            out.push((e, from, at));
            out.push((second, 0.0, to - at));
        }
    }
    *reaches = out;
}

/// A piece of track in a line, and where it lies along the points the line was assessed by.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Piece {
    edge: EdgeId,
    starts: f64,
    ends: f64,
    length: f64,
    /// Whether the line runs from its A end to its B end.
    forward: bool,
}

/// An unbroken line of open track, with what threatens it.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Chain {
    pieces: Vec<Piece>,
    found: Assessment,
}

impl Chain {
    /// The stretches of track between two distances along the line.
    fn reaches(&self, from: f64, to: f64) -> Vec<Reach> {
        let on = self.pieces.iter().filter(|p| p.ends > from && p.starts < to && p.ends > p.starts);
        on.map(|p| {
            let there = |along: f64| {
                let s = ((along - p.starts) / (p.ends - p.starts)).clamp(0.0, 1.0) * p.length;
                if p.forward { s } else { p.length - s }
            };
            let (a, b) = (there(from), there(to));
            (p.edge, a.min(b), a.max(b))
        })
        .collect()
    }

    fn follow_split(&mut self, edge: EdgeId, at: f64, second: EdgeId) {
        let Some(i) = self.pieces.iter().position(|p| p.edge == edge) else { return };
        let whole = self.pieces[i];
        let share = at / whole.length.max(1e-9);
        let share = if whole.forward { share } else { 1.0 - share };
        let cut = whole.starts + (whole.ends - whole.starts) * share;
        let (mut before, mut after) = (Piece { ends: cut, ..whole }, Piece { starts: cut, ..whole });
        let (first, rest) = if whole.forward { (&mut before, &mut after) } else { (&mut after, &mut before) };
        first.length = at;
        (rest.edge, rest.length) = (second, whole.length - at);
        self.pieces.splice(i..=i, [before, after]);
    }
}

/// An event on its way.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Coming {
    time: GameTime,
    /// Kept off by a protection, this one.
    held: Option<Protection>,
    kind: Kind,
    /// Its place in [`Strikes::record`].
    stretch: usize,
    at: DVec2,
    /// The track it falls on, and the whole stretch that the hazard bears on.
    reaches: Vec<Reach>,
    whole: Vec<Reach>,
    damage: Damage,
}

/// Track shut by a strike, until it has been put right.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Closure {
    kind: Kind,
    stretch: usize,
    event: usize,
    at: DVec2,
    reaches: Vec<Reach>,
    since: GameTime,
    /// Hours of one party's work still to do.
    left: f64,
    damage: Damage,
    /// Rails, bank and bridge, to be paid for when the work is begun.
    materials: Money,
    begun: bool,
    cost: Money,
}

/// What a kind of hazard has done on one stretch of the line.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Record {
    kind: Kind,
    at: DVec2,
    since: GameTime,
    /// Strikes that were to be expected so far by the advice, with the protections there
    /// were and with none.
    advised: f64,
    unguarded: f64,
    struck: u32,
    held: u32,
    hours: f64,
    cost: Money,
}

/// Something that struck the line, or was kept off it.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct StrikeEvent {
    pub time: GameTime,
    pub kind: Kind,
    pub at: DVec2,
    /// The protection that kept it off, if one did.
    pub held: Option<Protection>,
    pub metres: f64,
    /// Hours it shut the line and what that cost, once the line was open again there. A
    /// drift has neither: it is counted with the snow.
    pub hours: f64,
    pub cost: Money,
    pub over: bool,
}

/// A protection being built beside open track.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Guarding {
    kind: Protection,
    reaches: Vec<Reach>,
    at: DVec2,
    until: GameTime,
}

/// The months and the days of this month at one place, so that the sky is asked once.
#[derive(Default)]
struct Watched {
    months: BTreeMap<i64, MonthWeather>,
    days: Option<(i64, Vec<MonthWeather>)>,
}

type SpotKey = [u64; 3];

fn key(spot: Spot) -> SpotKey {
    [spot.x, spot.z, spot.elevation].map(f64::to_bits)
}

/// Everything about hazards on the open line.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Strikes {
    chains: Vec<Chain>,
    /// The line is not as it was when it was assessed.
    stale: bool,
    due: Vec<Coming>,
    closures: Vec<Closure>,
    record: Vec<Record>,
    events: Vec<StrikeEvent>,
    guarding: Vec<Guarding>,
    /// Asked of the climate again after loading.
    #[serde(skip)]
    sky: BTreeMap<SpotKey, Watched>,
}

impl Strikes {
    pub fn line_changed(&mut self) {
        self.stale = true;
    }

    pub fn any_shut(&self) -> bool {
        !self.closures.is_empty()
    }

    /// A switch was put into open line. The line lies where it did, so what threatens it is
    /// the same: it is looked over again when the branch opens.
    pub fn follow_split(&mut self, edge: EdgeId, at: f64, second: EdgeId) {
        self.chains.iter_mut().for_each(|c| c.follow_split(edge, at, second));
        for coming in &mut self.due {
            split_reaches(&mut coming.reaches, edge, at, second);
            split_reaches(&mut coming.whole, edge, at, second);
        }
        let closures = self.closures.iter_mut().map(|c| &mut c.reaches);
        closures.chain(self.guarding.iter_mut().map(|g| &mut g.reaches)).for_each(|r| split_reaches(r, edge, at, second));
    }
}

/// How bad the line's hazards have been on one stretch.
#[derive(Clone, PartialEq, Debug)]
pub struct HazardRecordLine {
    pub kind: Kind,
    /// "avalanches", "floods".
    pub name: &'static str,
    pub at: DVec2,
    /// "2.4 km from Thornhurst".
    pub place: String,
    /// Metres of line it bears on, and strikes a year now to be expected; nothing if the
    /// line no longer lies there or no longer has it.
    pub metres: f64,
    pub a_year: f64,
    /// Since when it has been counted, and how many strikes the advice would have had by
    /// now, with the protections there were and with none.
    pub since: GameTime,
    pub advised: f64,
    pub unguarded: f64,
    pub struck: u32,
    pub held: u32,
    pub hours: f64,
    pub cost: Money,
    /// The protections there now.
    pub guards: Vec<Protection>,
}

/// The line's hazard record.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct HazardRecordView {
    /// By stretch and kind, the costliest first. Its place here is not its number: that is
    /// `number`, for [`Simulation::guards_for`].
    pub stretches: Vec<(usize, HazardRecordLine)>,
    /// Everything that struck or was held, oldest first.
    pub events: Vec<StrikeEvent>,
    pub struck: u32,
    pub held: u32,
    pub hours: f64,
    pub cost: Money,
}

/// Why track is shut or slowed, snow and wet rails apart.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ClosureCause {
    Struck(Kind),
    /// A structure is being renewed there.
    Renewing(Keeping),
    /// A structure there is worn out.
    WornOut(Keeping),
}

/// Track shut, or slowed, for a map or a line diagram. Snow is told of by
/// [`Simulation::line_weather`].
#[derive(Clone, PartialEq, Debug)]
pub struct ClosureView {
    pub cause: ClosureCause,
    pub at: DVec2,
    /// The pieces of track, with metres from the A end of each. Trains are kept off the
    /// whole of each piece.
    pub reaches: Vec<(EdgeId, f64, f64)>,
    pub since: Option<GameTime>,
    /// When it should be open again, as things stand. None if nobody is at work on it.
    pub until: Option<GameTime>,
    /// Metres a second allowed, if it is only slowed.
    pub limit: Option<f64>,
    pub cost: Money,
    pub words: String,
}

/// Something that could be built beside the open line against a hazard.
#[derive(Clone, PartialEq, Debug)]
pub struct GuardOffer {
    pub protection: Protection,
    pub name: &'static str,
    /// The share of strikes it stops.
    pub removes: f64,
    pub metres: f64,
    pub cost: Money,
    /// Days one party takes to build it, between trains.
    pub days: f64,
}

/// The land crate's name for a protection.
fn work_kind(protection: Protection) -> WorkKind {
    match protection {
        Protection::SnowShed => WorkKind::SnowShed,
        Protection::Gallery => WorkKind::RockGallery,
        Protection::DeflectingWall => WorkKind::DeflectingWall,
        Protection::RockCatch => WorkKind::RockCatch,
        Protection::RetainingWall => WorkKind::RetainingWall,
        Protection::Drains => WorkKind::Drain,
        Protection::Riprap => WorkKind::Riprap,
        Protection::LargerWaterway => WorkKind::LargerWaterway,
        Protection::SnowFence => WorkKind::SnowFence,
        Protection::MattressAndDrains => WorkKind::Mattress,
    }
}

/// What came, as the log begins with it.
fn what_came(kind: Kind) -> &'static str {
    match kind {
        Kind::Avalanche => "An avalanche",
        Kind::Slide => "A slide of earth",
        Kind::Rockfall => "A fall of rock",
        Kind::CuttingSlip => "A slip in the cutting",
        Kind::CuttingRockfall => "A fall of rock in the cutting",
        Kind::Flood => "A flood",
        Kind::Scour => "A flood under the bridge",
        Kind::Washout => "A washout",
        Kind::Drift => "A snowdrift",
        Kind::SoftGround => "The sinking of the bank",
    }
}

fn in_mid_sentence(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map_or(String::new(), |first| first.to_lowercase().chain(letters).collect())
}

/// "an hour", "31 hours", "4 days".
pub(crate) fn time_words(hours: f64) -> String {
    match hours.round() as i64 {
        ..=1 => "an hour".into(),
        h @ 2..=47 => format!("{h} hours"),
        h => format!("{} days", (h + 12) / 24),
    }
}

impl Country {
    /// Everything that threatens a line whose works are known.
    fn assessed(&self, line: &Line) -> Assessment {
        let mut found = self.assessment_of(line);
        // Only the advice draws these, and they are the bulk of it.
        for hazard in &mut found.hazards {
            hazard.origin.outline = Vec::new();
            hazard.origin.path = Vec::new();
        }
        found
    }
}

/// Looking over the line, and what the months bring.
impl Simulation {
    /// The open track as unbroken lines, each a list of pieces and whether it runs along
    /// them from A to B. A line begins from its oldest piece, so that one that grows keeps
    /// its direction.
    fn open_lines(&self) -> Vec<Vec<(EdgeId, bool)>> {
        let track = &self.land.track;
        let open = |edges: &[EdgeId]| -> Vec<EdgeId> {
            edges.iter().copied().filter(|e| track.edge(*e).is_some_and(|e| e.is_open())).collect()
        };
        let mut seen = BTreeSet::new();
        let mut lines = Vec::new();
        for (id, edge) in track.edges().filter(|(_, e)| e.is_open()) {
            if !seen.insert(id) {
                continue;
            }
            let mut walk = |mut from: EdgeId, mut node| {
                let mut on = Vec::new();
                while let Some(joint) = track.node(node) {
                    let (ahead, behind) = (open(&joint.forward), open(&joint.back));
                    let next = match (&ahead[..], &behind[..]) {
                        ([a], [b]) if *a == from => *b,
                        ([a], [b]) if *b == from => *a,
                        _ => break,
                    };
                    let Some(e) = track.edge(next).filter(|_| seen.insert(next)) else { break };
                    let forward = e.a == node;
                    on.push((next, forward));
                    (from, node) = (next, if forward { e.b } else { e.a });
                }
                on
            };
            let after = walk(id, edge.b);
            let before = walk(id, edge.a);
            let mut line: Vec<(EdgeId, bool)> = before.into_iter().rev().map(|(e, forward)| (e, !forward)).collect();
            line.push((id, true));
            line.extend(after);
            lines.push(line);
        }
        lines
    }

    /// A line of open track as the hazards want it: how it lies in the ground as it was
    /// before it was dug, with the structures and the sound protections on it.
    fn as_surveyed(&self, line: &[(EdgeId, bool)]) -> (Vec<Piece>, Line) {
        let r = &self.rules.strikes;
        let half = f64::from(self.land.rules.formation.half_width);
        let (mut pieces, mut points, mut out) = (Vec::new(), Vec::new(), Line::default());
        let mut along = 0.0;
        for &(id, forward) in line {
            let Some(edge) = self.land.track.edge(id) else { continue };
            let (segment, length) = (&edge.segment, edge.segment.length);
            let count = (length / r.section).ceil().max(1.0) as usize;
            let there = |k: usize| {
                let s = length * k as f64 / count as f64;
                if forward { s } else { length - s }
            };
            let starts = along;
            if points.is_empty() {
                points.push(segment.point(there(0)));
            }
            for k in 0..count {
                let (a, b) = (there(k), there(k + 1));
                let end = segment.point(b);
                let to = along + points.last().map_or(0.0, |p: &DVec2| p.distance(end));
                let looks = ((b - a).abs() / r.look).ceil().max(1.0) as usize;
                let mut cut = 0.0f32;
                for look in 0..=looks {
                    let s = a + (b - a) * look as f64 / looks as f64;
                    let aside = DVec2::from_angle(segment.heading_at(s)).perp() * half;
                    for p in [segment.point(s) + aside, segment.point(s) - aside] {
                        cut = cut.max(self.land.terrain.untouched_height_at(p.x, p.y) - segment.height_at(s));
                    }
                }
                let dug = edge.profile.between(a.min(b), a.max(b));
                out.sections.push(hazards::Section {
                    from: along,
                    to,
                    level: [segment.height_at(a), segment.height_at(b)],
                    cut,
                    // Where the land knows of no digging, the survey asks the ground.
                    rock: (dug.cut() > 0.0).then_some(dug.rock > dug.earth),
                    carried: edge.structure_at(0.5 * (a + b)).map(|st| match st.kind {
                        StructureKind::Trestle => Carried::Bridge,
                        StructureKind::Tunnel => Carried::Tunnel,
                    }),
                });
                points.push(end);
                along = to;
            }
            let scale = (along - starts) / length;
            for work in edge.works.iter().filter(|w| !self.upkeep.is_spent(id, w)) {
                let Some(kind) = Protection::ALL.into_iter().find(|p| work_kind(*p) == work.kind) else { continue };
                let (a, b) = if forward { (work.from, work.to) } else { (length - work.to, length - work.from) };
                out.protections.push(Protected { kind, from: starts + a * scale, to: starts + b * scale });
            }
            pieces.push(Piece { edge: id, starts, ends: along, length, forward });
        }
        out.points = points.iter().map(|p| p.to_array()).collect();
        (pieces, out)
    }

    /// Assesses the open line again if it has changed and there is a country to assess it
    /// in, and has what is left of the month bring what it brings to the line as it now is.
    /// The strikes that come do not change with that, only whether they are held.
    pub(crate) fn look_over_line(&mut self) {
        if !self.strikes.stale {
            return;
        }
        let Some(country) = self.country.as_deref() else { return };
        let chains = self
            .open_lines()
            .iter()
            .map(|line| {
                let (pieces, line) = self.as_surveyed(line);
                Chain { pieces, found: country.assessed(&line) }
            })
            .collect();
        self.strikes.chains = chains;
        self.strikes.stale = false;
        self.strikes.due.clear();
        // What came up to the last full hour has come.
        let (month, after) = (self.calendar().month_start(self.now()), GameTime(self.next_hour.0 - Span::HOUR.0));
        self.draw_strikes(month, after, false);
    }

    /// Settles what a month's real weather brings to the line after a time in it.
    fn draw_strikes(&mut self, month: GameTime, after: GameTime, counted: bool) {
        if self.strikes.chains.iter().all(|c| c.found.hazards.is_empty()) {
            return;
        }
        let calendar = self.calendar();
        let date = calendar.date(month);
        let rules = hazards::Rules::default();
        let seed = Rng::new(u64::from(self.land.terrain.seed())).fork(0x57_121C_E5).next_u64();
        let mut months = [month; 12];
        for ago in 1..12 {
            months[ago] = calendar.month_start(GameTime(months[ago - 1].0 - 1));
        }
        let Strikes { chains, sky, due, record, .. } = &mut self.strikes;
        watch(sky, chains, &self.climate, &calendar, &months);

        let same = self.rules.strikes.same_place;
        for chain in chains.iter() {
            let found = &chain.found;
            let numbers: Vec<usize> = found.hazards.iter().map(|h| number_of(record, h.kind, h.at.into(), month, same)).collect();
            if counted {
                let m = (date.month - 1) as usize;
                for (hazard, number) in found.hazards.iter().zip(&numbers) {
                    record[*number].advised += f64::from(hazard.months.0[m]);
                    record[*number].unguarded += f64::from(hazard.bare.0[m]);
                }
            }
            let weather = |spot: Spot, ago: u32| sky[&key(spot)].months[&months[ago as usize].0];
            let befallen = befalls(found, date.year, date.month, &weather, seed, &rules);
            let length = (calendar.next_month_start(month).0 - month.0) as f64;
            for (mut event, held) in
                befallen.struck.into_iter().map(|e| (e, false)).chain(befallen.held.into_iter().map(|e| (e, true)))
            {
                let hazard = &found.hazards[event.hazard];
                if let Some((_, days)) = &sky[&key(hazard.watch.spot)].days {
                    event.on_its_day(days);
                }
                let time = GameTime(month.0 + (event.when * length) as i64);
                if time <= after {
                    continue;
                }
                let along = event.along;
                let guard = found
                    .protections
                    .iter()
                    .filter(|p| held && p.from <= along && along < p.to)
                    .max_by(|a, b| rules.removes(a.kind, event.kind).total_cmp(&rules.removes(b.kind, event.kind)));
                let half = 0.5 * event.damage.metres.max(1.0);
                due.push(Coming {
                    time,
                    held: guard.map(|p| p.kind),
                    kind: event.kind,
                    stretch: numbers[event.hazard],
                    at: place_along(&self.land, chain, along).unwrap_or(DVec2::from(hazard.at)),
                    reaches: chain.reaches((along - half).max(0.0), (along + half).min(found.length)),
                    whole: chain.reaches(hazard.from, hazard.to),
                    damage: event.damage,
                });
            }
        }
        due.sort_by_key(|c| c.time);
    }

    /// A new month begins.
    pub(crate) fn strikes_new_month(&mut self, month: GameTime) {
        self.look_over_line();
        // Everything of the old month has come by now; what was drawn for the new one, if
        // the line was looked over just now, is the same as what is drawn here.
        self.strikes.due.clear();
        self.draw_strikes(month, month, true);
    }

    /// The hour's doings: work on what is shut, protections finished, and what comes now.
    pub(crate) fn run_strikes(&mut self, now: GameTime) {
        self.mend(now);
        self.finish_guards(now);
        let coming = self.strikes.due.iter().take_while(|c| c.time <= now).count();
        let mut come: Vec<Coming> = self.strikes.due.drain(..coming).collect();
        while !come.is_empty() {
            // What came of the same kind in the same hour is told of together.
            let (kind, held) = (come[0].kind, come[0].held);
            let (these, rest) = come.into_iter().partition(|c: &Coming| c.kind == kind && c.held == held);
            come = rest;
            match held {
                Some(guard) => self.held_off(now, guard, these),
                None => self.struck(now, kind, these),
            }
        }
    }

    fn held_off(&mut self, now: GameTime, guard: Protection, these: Vec<Coming>) {
        for c in &these {
            self.strikes.record[c.stretch].held += 1;
            let event = StrikeEvent {
                time: now, kind: c.kind, at: c.at, held: Some(guard), metres: c.damage.metres, hours: 0.0, cost: Money::ZERO, over: true,
            };
            self.strikes.events.push(event);
        }
        let (what, place) = (in_mid_sentence(what_came(these[0].kind)), self.beside(these[0].at));
        let more = if these.len() > 1 { format!(", and at {} more places", these.len() - 1) } else { String::new() };
        self.note(format!("The {} {place} held off {what}{more}.", work_kind(guard).name().to_lowercase()));
    }

    fn struck(&mut self, now: GameTime, kind: Kind, these: Vec<Coming>) {
        let worst = (0..these.len()).max_by(|a, b| these[*a].damage.hours.total_cmp(&these[*b].damage.hours)).unwrap_or(0);
        let first_time = self.strikes.record[these[worst].stretch].struck == 0;
        let place = self.beside(these[worst].at);
        let (mut cost, mut metres) = (Money::ZERO, 0.0);
        for c in &these {
            let drift = c.kind == Kind::Drift;
            self.strikes.record[c.stretch].struck += 1;
            metres += c.damage.metres;
            let event = StrikeEvent {
                time: now, kind, at: c.at, held: None, metres: c.damage.metres, hours: 0.0, cost: Money::ZERO, over: drift,
            };
            self.strikes.events.push(event);
            if drift {
                for &(edge, from, to) in &c.reaches {
                    if let Some(edge) = self.line.rail_edge(edge) {
                        self.weather.drift_on_to(edge, c.damage.snow, to - from);
                    }
                }
                continue;
            }
            let materials = self.price_of(c);
            cost += materials;
            self.strikes.closures.push(Closure {
                kind,
                stretch: c.stretch,
                event: self.strikes.events.len() - 1,
                at: c.at,
                reaches: c.reaches.clone(),
                since: now,
                left: c.damage.hours,
                damage: c.damage,
                materials,
                begun: false,
                cost: Money::ZERO,
            });
        }
        let where_ = match these.len() {
            1 => place,
            n => format!("in {n} places, the worst {place}"),
        };
        let c = &these[worst];
        let d = &c.damage;
        let mut text = if kind == Kind::Drift {
            format!("Snow has drifted {:.1} m deep over {} m of the line {where_}.", d.snow, thousands(metres))
        } else {
            let mut to_do = vec![format!("{} m of track to put right", thousands(metres))];
            let clear: f64 = these.iter().map(|c| c.damage.clear).sum();
            let fill: f64 = these.iter().map(|c| c.damage.fill).sum();
            for (volume, what) in [(clear, "m3 to clear away"), (fill, "m3 of bank to make good")] {
                if volume > 0.0 {
                    to_do.push(format!("{} {what}", thousands(volume)));
                }
            }
            if d.bridge {
                to_do.push("the crossing to rebuild".into());
            }
            let sent = if self.trains_want_the_line() {
                let hours = these.iter().map(|c| c.damage.hours).fold(0.0, f64::max);
                format!("It should be open again in {}, for {cost} besides the men's pay.", time_words(hours))
            } else {
                "No train needs it, so nobody is sent.".to_string()
            };
            format!("{} has shut the line {where_}: {}. {sent}", what_came(kind), to_do.join(", "))
        };
        if first_time {
            text += &self.what_would_have(kind, &c.whole);
        }
        self.note(text);
    }

    /// What would have stopped a strike, in a sentence with a space before it.
    fn what_would_have(&self, kind: Kind, whole: &[Reach]) -> String {
        let r = &self.rules.strikes;
        let offers = self.guards_along(kind, whole);
        let sure = offers.iter().filter(|o| o.removes >= r.enough).min_by_key(|o| o.cost);
        if let Some(best) = sure.or_else(|| offers.iter().max_by(|a, b| a.removes.total_cmp(&b.removes))) {
            return format!(
                " {} along {:.0} m of line there, for {}, would stop {:.0}% of these.",
                best.name, best.metres, best.cost, best.removes * 100.0
            );
        }
        let rules = hazards::Rules::default();
        let best = Protection::ALL.into_iter().max_by(|a, b| rules.removes(*a, kind).total_cmp(&rules.removes(*b, kind)));
        match best.filter(|p| !work_kind(*p).fits_open_track() && rules.removes(*p, kind) >= r.worth) {
            Some(p) => format!(
                " {} would have stopped {:.0}% of these, but must be built with the line; now it could only be moved.",
                work_kind(p).name(),
                rules.removes(p, kind) * 100.0
            ),
            None => " Only moving or raising the line there would stop these.".into(),
        }
    }

    /// Rails, bank and crossing: what putting a strike right takes besides the section
    /// men's hours. The struck part of a bridge is rebuilt, and all of a culvert.
    fn price_of(&self, c: &Coming) -> Money {
        let (r, land, d) = (&self.rules.strikes, &self.land.rules, &c.damage);
        let mut dollars = d.metres * land.track_cost_here() * r.track_share + d.fill * land.borrow_cost;
        if d.bridge {
            let metres = d.metres.max(r.least_bridge);
            dollars += match self.crossing_at(&c.reaches) {
                Some(kept) => kept.first_cost.as_dollars() * (metres / (kept.to - kept.from)).min(1.0),
                // The land has nothing there: it was not told of the water. What is lost is
                // then taken for the least that would have carried the line.
                None if c.kind == Kind::Scour => {
                    let st = Structure { height: r.plain_height, ..Structure::new(StructureKind::Trestle, (0.0, metres), true) };
                    land.structure_rates(&st).dollars * metres
                }
                None => {
                    let culvert = LineWork {
                        kind: WorkKind::TimberCulvert,
                        from: 0.0,
                        to: r.plain_culvert,
                        height: r.plain_height,
                        width: r.plain_culvert as f32,
                        run: 0.0,
                        asked: false,
                        built: None,
                        renewed: None,
                    };
                    land.work_bill(&land.labour.clone().unwrap_or_default(), &culvert).dollars
                }
            };
        }
        Money::dollars(dollars)
    }

    /// The bridge or culvert at or close by a strike.
    fn crossing_at(&self, reaches: &[Reach]) -> Option<logistically_land::Kept> {
        let near = self.rules.strikes.crossing_within;
        let carries = |what: Keeping| {
            matches!(what, Keeping::Bridge(_) | Keeping::Work(WorkKind::TimberCulvert | WorkKind::StoneCulvert))
        };
        let gap = |k: &logistically_land::Kept| {
            let on = reaches.iter().filter(|r| r.0 == k.edge);
            on.map(|r| (r.1 - k.to).max(k.from - r.2).max(0.0)).fold(f64::INFINITY, f64::min)
        };
        let all = self.land.keeping().into_iter().filter(|k| carries(k.what));
        all.map(|k| (gap(&k), k)).filter(|(gap, _)| *gap <= near).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, k)| k)
    }

    /// An hour's work by section men and idle gangs on what is shut, nearest home first, as
    /// they dig out snow.
    fn mend(&mut self, now: GameTime) {
        if self.strikes.closures.is_empty() || self.finance.receivership.is_some() || !self.trains_want_the_line() {
            return;
        }
        let r = self.rules.strikes.clone();
        let wage = self.rules.snow_shoveller_wage;
        let home = self.land.home;
        let mut closures = std::mem::take(&mut self.strikes.closures);
        let mut order: Vec<usize> = (0..closures.len()).filter(|i| !closures[*i].damage.bridge).collect();
        order.sort_by(|a, b| closures[*a].at.distance(home).total_cmp(&closures[*b].at.distance(home)));
        // How many times faster than one party each place is worked.
        let mut pace = vec![0.0; closures.len()];
        let parties = 1 + (self.open_track_km() / r.party_every_km) as usize;
        order.iter().take(parties).for_each(|i| pace[*i] = 1.0);
        let idle = self.land.gangs().iter().filter(|g| g.at().is_none() && g.queue().is_empty());
        for men in idle.map(|g| f64::from(g.men())) {
            let open = order.iter().find(|i| pace[**i] == 0.0).or_else(|| order.iter().find(|i| pace[**i] < r.most_pace));
            let Some(i) = open else { break };
            pace[*i] = (pace[*i] + men / r.party_men).min(r.most_pace);
        }
        for (i, c) in closures.iter_mut().enumerate() {
            let pace = if c.damage.bridge { 1.0 } else { pace[i] };
            if pace <= 0.0 {
                continue;
            }
            let mut cost = Money::ZERO;
            if !std::mem::replace(&mut c.begun, true) {
                cost += c.materials;
            }
            if !c.damage.bridge {
                cost += Money::dollars(pace.min(c.left) * r.party_men * wage);
            }
            c.left -= pace;
            c.cost += cost;
            self.charge_for(cost, Category::Maintenance, About::Line);
        }
        let (done, left): (Vec<Closure>, Vec<Closure>) = closures.into_iter().partition(|c| c.left <= 1e-9);
        self.strikes.closures = left;
        for c in done {
            let hours = (now - c.since).0 as f64 / 3600.0;
            let record = &mut self.strikes.record[c.stretch];
            record.hours += hours;
            record.cost += c.cost;
            let event = &mut self.strikes.events[c.event];
            (event.hours, event.cost, event.over) = (hours, c.cost, true);
            // Rebuilt from end to end, it is new.
            if c.damage.bridge
                && let Some(kept) = self.crossing_at(&c.reaches)
                && kept.to - kept.from <= c.damage.metres.max(r.least_bridge)
            {
                self.land.renew(&kept);
            }
            let still = if self.strikes.closures.is_empty() { "" } else { " It is still shut elsewhere." };
            self.note(format!(
                "The line is clear again {}, {} after {}: it cost {}.{still}",
                self.beside(c.at),
                time_words(hours),
                in_mid_sentence(what_came(c.kind)),
                c.cost
            ));
        }
    }

    /// The pieces of track shut by strikes.
    pub(crate) fn struck_track(&self) -> impl Iterator<Item = EdgeId> + '_ {
        self.strikes.closures.iter().flat_map(|c| c.reaches.iter().map(|r| r.0))
    }
}

/// Where a point along a line is.
fn place_along(land: &logistically_land::World, chain: &Chain, along: f64) -> Option<DVec2> {
    let &(edge, from, _) = chain.reaches(along, along + 1e-6).first()?;
    Some(land.track.edge(edge)?.segment.point(from))
}

/// The number of the record of a kind of hazard at a place, begun if there is none.
fn number_of(record: &mut Vec<Record>, kind: Kind, at: DVec2, now: GameTime, same: f64) -> usize {
    let near = record.iter().enumerate().filter(|(_, r)| r.kind == kind && r.at.distance(at) <= same);
    if let Some((i, _)) = near.min_by(|a, b| a.1.at.distance(at).total_cmp(&b.1.at.distance(at))) {
        return i;
    }
    let (since, cost) = (now, Money::ZERO);
    record.push(Record { kind, at, since, advised: 0.0, unguarded: 0.0, struck: 0, held: 0, hours: 0.0, cost });
    record.len() - 1
}

/// Sees that the weather of these months is known wherever the hazards ask for it, and that
/// of each day of the first.
fn watch(sky: &mut BTreeMap<SpotKey, Watched>, chains: &[Chain], climate: &Climate, calendar: &Calendar, months: &[GameTime; 12]) {
    let spots: BTreeMap<SpotKey, Spot> =
        chains.iter().flat_map(|c| &c.found.hazards).map(|h| (key(h.watch.spot), h.watch.spot)).collect();
    sky.retain(|k, _| spots.contains_key(k));
    // A month at a time over all the places, as the climate keeps what it last worked out.
    for (ago, &month) in months.iter().enumerate().rev() {
        for (k, &spot) in &spots {
            let seen = sky.entry(*k).or_default();
            seen.months.retain(|start, _| *start >= months[11].0);
            if ago == 0 && seen.days.as_ref().is_none_or(|(start, _)| *start != month.0) {
                let days = days_of(climate, calendar, month, spot);
                seen.months.insert(month.0, MonthWeather::of(&days));
                seen.days = Some((month.0, days));
            }
            seen.months.entry(month.0).or_insert_with(|| MonthWeather::of(&days_of(climate, calendar, month, spot)));
        }
    }
}

/// Guarding a line that is open.
impl Simulation {
    /// What could be built along some open track against a kind of hazard, that is worth
    /// building.
    fn guards_along(&self, kind: Kind, whole: &[Reach]) -> Vec<GuardOffer> {
        let r = &self.rules.strikes;
        let rules = hazards::Rules::default();
        let mut out = Vec::new();
        for protection in Protection::ALL {
            let removes = rules.removes(protection, kind);
            if removes < r.worth {
                continue;
            }
            let works: Vec<_> = self.guard_works(protection, whole);
            if works.is_empty() {
                continue;
            }
            let hours: f64 = works.iter().map(|(_, o)| o.bill.work.total()).sum();
            out.push(GuardOffer {
                protection,
                name: work_kind(protection).name(),
                removes,
                metres: works.iter().map(|(reach, _)| reach.2 - reach.1).sum(),
                cost: works.iter().map(|(_, o)| o.cost).sum(),
                days: (hours / (r.party_men * r.guard_hours)).max(1.0),
            });
        }
        out
    }

    fn guard_works(&self, protection: Protection, whole: &[Reach]) -> Vec<(Reach, logistically_land::Offer)> {
        let kind = work_kind(protection);
        let mut out = Vec::new();
        for &(edge, from, to) in whole {
            // Not where there is one already.
            let mut there: Vec<(f64, f64)> = self.land.track.edge(edge).map_or(Vec::new(), |e| {
                e.works.iter().filter(|w| w.kind == kind).map(|w| (w.from, w.to)).collect()
            });
            there.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut at = from;
            for (a, b) in there.into_iter().chain([(to, to)]) {
                let end = a.min(to);
                if end - at >= 1.0
                    && let Some(offer) = self.land.protections(edge, at, end).into_iter().find(|o| o.kind == kind)
                {
                    out.push(((edge, at, end), offer));
                }
                at = at.max(b);
            }
        }
        out
    }

    /// The track that a stretch in the hazard record now bears on.
    fn stretch_now(&self, number: usize) -> Option<(&Record, Vec<Reach>)> {
        let record = self.strikes.record.get(number)?;
        let (chain, hazard) = self.hazard_of(record)?;
        Some((record, chain.reaches(hazard.from, hazard.to)))
    }

    fn hazard_of(&self, record: &Record) -> Option<(&Chain, &hazards::Hazard)> {
        let all = self.strikes.chains.iter().flat_map(|c| c.found.hazards.iter().map(move |h| (c, h)));
        let off = |h: &hazards::Hazard| DVec2::from(h.at).distance(record.at);
        all.filter(|(_, h)| h.kind == record.kind && off(h) <= self.rules.strikes.same_place)
            .min_by(|a, b| off(a.1).total_cmp(&off(b.1)))
    }

    /// What could be built now against the hazard of a stretch in
    /// [`Simulation::hazard_record`], by its number there.
    pub fn guards_for(&self, stretch: usize) -> Vec<GuardOffer> {
        self.stretch_now(stretch).map_or(Vec::new(), |(record, whole)| self.guards_along(record.kind, &whole))
    }

    /// Builds one of those along the whole stretch. It is paid for at once, is built by hired
    /// men between trains, and guards the line from the day it is finished.
    pub fn guard_stretch(&mut self, stretch: usize, protection: Protection) -> Outcome<Money> {
        self.refuse_if_bankrupt()?;
        let gone = || Refusal::new("The line no longer has that hazard there.");
        let (record, whole) = self.stretch_now(stretch).ok_or_else(gone)?;
        let at = record.at;
        let name = work_kind(protection).name();
        if self.strikes.guarding.iter().any(|g| g.kind == protection && g.at.distance(at) < 1.0) {
            return Err(Refusal::new(format!("{name}: already being built there.")));
        }
        let offer = self.guards_along(record.kind, &whole).into_iter().find(|o| o.protection == protection);
        let offer = offer.ok_or_else(|| Refusal::new(format!("{name}: there is no use or no room for it there now.")))?;
        self.can_pay(offer.cost)?;
        let reaches = self.guard_works(protection, &whole).into_iter().map(|(reach, _)| reach).collect();
        self.charge_for(offer.cost, Category::Capital, About::Line);
        let until = self.now() + Span((offer.days * 86_400.0) as i64);
        self.strikes.guarding.push(Guarding { kind: protection, reaches, at, until });
        self.note(format!(
            "{name} ordered along {:.0} m of line {}, for {}; to be finished on {}.",
            offer.metres, self.beside(at), offer.cost, self.calendar().date(until)
        ));
        Ok(offer.cost)
    }

    fn finish_guards(&mut self, now: GameTime) {
        if !self.strikes.guarding.iter().any(|g| g.until <= now) {
            return;
        }
        let (done, left) = std::mem::take(&mut self.strikes.guarding).into_iter().partition(|g: &Guarding| g.until <= now);
        self.strikes.guarding = left;
        for guard in done {
            let kind = work_kind(guard.kind);
            let failed = guard.reaches.iter().filter(|r| self.land.protect_open(r.0, kind, r.1, r.2).is_err()).count();
            let place = self.beside(guard.at);
            self.note(match failed {
                0 => format!("{} finished {place}: the line is guarded there.", kind.name()),
                _ => format!("{} {place} could not all be built: the line there has changed.", kind.name()),
            });
        }
        self.strikes.stale = true;
        self.look_over_line();
    }
}

/// Asking about it.
impl Simulation {
    /// What threatens each unbroken line of the open track, as it was last looked over.
    /// Distances are from the start of each. Without a country it is empty.
    pub fn open_line_hazards(&self) -> Vec<HazardsView> {
        self.strikes.chains.iter().map(|c| super::hazards::view_of(&c.found)).collect()
    }

    /// Everything the hazards have done to the open line, by stretch and kind.
    pub fn hazard_record(&self) -> HazardRecordView {
        let mut out = HazardRecordView { events: self.strikes.events.clone(), ..HazardRecordView::default() };
        for (number, r) in self.strikes.record.iter().enumerate() {
            let now = self.hazard_of(r);
            let guards = now.map_or(Vec::new(), |(chain, h)| {
                let on = chain.found.protections.iter().filter(|p| p.from < h.to && p.to > h.from);
                on.map(|p| p.kind).collect::<BTreeSet<_>>().into_iter().collect()
            });
            out.struck += r.struck;
            out.held += r.held;
            out.hours += r.hours;
            out.cost += r.cost;
            let line = HazardRecordLine {
                kind: r.kind,
                name: r.kind.name(),
                at: r.at,
                place: self.beside(r.at),
                metres: now.map_or(0.0, |(_, h)| h.length()),
                a_year: now.map_or(0.0, |(_, h)| h.rate()),
                since: r.since,
                advised: r.advised,
                unguarded: r.unguarded,
                struck: r.struck,
                held: r.held,
                hours: r.hours,
                cost: r.cost,
                guards,
            };
            out.stretches.push((number, line));
        }
        out.stretches.sort_by(|a, b| b.1.cost.cmp(&a.1.cost).then(b.1.a_year.total_cmp(&a.1.a_year)).then(a.0.cmp(&b.0)));
        out
    }

    /// Track shut or slowed by strikes and by worn or half-renewed structures.
    pub fn closures(&self) -> Vec<ClosureView> {
        let wanted = self.trains_want_the_line();
        let struck = self.strikes.closures.iter().map(|c| {
            let hours = c.left.max(0.0);
            let words = if wanted {
                format!("{} {}: about {} more", what_came(c.kind), self.beside(c.at), time_words(hours))
            } else {
                format!("{} {}: no train needs the line, so nobody is at work", what_came(c.kind), self.beside(c.at))
            };
            ClosureView {
                cause: ClosureCause::Struck(c.kind),
                at: c.at,
                reaches: c.reaches.clone(),
                since: Some(c.since),
                until: wanted.then(|| self.now() + Span((hours * 3600.0) as i64)),
                limit: None,
                cost: c.cost,
                words,
            }
        });
        struck.chain(self.worn_track()).collect()
    }
}
