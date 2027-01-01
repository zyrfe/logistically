//! The "Ways to build" tab of a project's panel: what a planned line would cost to build
//! and to keep, the other ways each bank, cutting and crossing on it could be built, side
//! by side, what could be added to guard it, whose land it takes and what threatens it. All
//! of it is the simulation's one answer (`Simulation::inquire_project`), put into words here
//! and, for the lots and the hazard looked at, drawn on the ground. The land and the hazards
//! are in `ways/country.rs`, and the dealings with owners and provinces in
//! `ways/dealing.rs`.
//!
//! An appraisal takes an estimate for every way of building every site, so it is made on
//! another thread when the tab is opened or the plan changes. While one is being made the
//! last is still shown, without the buttons that would act on it.
use crate::{
    projects::{Ask, ask, day, metres, plural, refused_words},
    sheet::{self, Block, Entry, Tone, Words},
    sim::Sim,
    table::{Button, Column},
    tool::thousands,
};
use bevy::{math::DVec2, prelude::*};
use logistically_core::{GameTime, Money, Span};
use logistically_land::{
    Appraisal, CannotChoose, Category, Danger, EdgeId, Keeping, Offer, Project, ProjectId, SiteKind, Stretch, Terms,
    Upkeep, Way, Weighed, World,
};
use logistically_sim::{CountryView, ProjectAnswer};
use std::{thread::JoinHandle, time::Instant};

mod country;
mod dealing;

pub use country::{Marks, unsurveyed};
pub use dealing::{Dealing, dealing_leads, dealt_words, order, stop_words};

/// How stale the dates in an appraisal may grow by the clock before it is made again, and
/// the least real seconds between two of the same plan.
const FRESH: Span = Span::days(7);
const REST: f32 = 5.0;
/// Stretches of the line shown at once.
const STRETCHES: usize = 6;
/// Points kept at the end of a line for its buttons: to open it, to choose a way, and to add
/// something to the plan.
const OPEN_ROOM: f32 = 78.0;
const CHOOSE_ROOM: f32 = 66.0;
const ADD_ROOM: f32 = 84.0;
/// Dollars and tonnes under this are not worth a line.
const LEAST: Money = Money(50);

type Work = JoinHandle<(Option<ProjectAnswer>, f32, f32)>;

/// One being made: for which plan, and at what time by the clock.
struct Making {
    project: ProjectId,
    plan: u64,
    at: GameTime,
    work: Work,
}

/// The last one made.
struct Made {
    project: ProjectId,
    plan: u64,
    at: GameTime,
    /// None if it could not be worked out.
    said: Option<ProjectAnswer>,
}

/// A site as the player picked it: its place in the land's list may move as the plan is
/// changed, so it is found again by what it is and where along the line.
#[derive(Clone, Copy)]
struct Picked {
    kind: SiteKind,
    starts: f64,
}

/// The parts of the tab under its summary.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Section {
    /// What is built, how, and what it costs.
    #[default]
    Works,
    /// Whose land it takes.
    Land,
    Hazards,
}

/// What is known of the country round the plan apart from the answer.
pub struct Around<'a> {
    pub country: Option<&'a CountryView>,
    /// What the surveyors are doing, while the country is being founded.
    pub founding: Option<String>,
}

/// What the tab is showing.
#[derive(Default)]
pub struct Ways {
    section: Section,
    /// The owner and the hazard looked at.
    owner: Option<u64>,
    threat: Option<country::Struck>,
    /// Goes up whenever what is drawn on the ground may have changed.
    changes: u64,
    making: Option<Making>,
    made: Option<Made>,
    again: f32,
    site: Option<Picked>,
    /// The stretch to be guarded, by its middle, in metres from the start of the project.
    stretch: Option<f64>,
    from: usize,
    /// What could be built along that stretch: for which plan and stretch it was asked.
    offers: Option<(u64, EdgeId, f64, Vec<Offer>)>,
}

impl Ways {
    /// Keeps an appraisal of a planned project, while the tab is open.
    pub fn reckon(&mut self, now: f32, sim: &Sim, project: &Project, plan: u64) {
        let plan = with_country(sim, plan);
        if self.making.as_ref().is_some_and(|m| m.work.is_finished())
            && let Some(making) = self.making.take()
        {
            let (said, copied, took) = making.work.join().unwrap_or_default();
            let sites = said.as_ref().map_or(0, |a| a.appraisal.sites.len());
            let ways: usize = said.iter().flat_map(|a| &a.appraisal.sites).map(|s| s.ways.len()).sum();
            let lines = || said.iter().flat_map(|a| &a.lines);
            info!(
                "appraised {} with {}, {} and {} in {took:.3} s, after {copied:.4} s to copy the plan",
                plural(sites, "site"),
                plural(ways, "way"),
                plural(lines().map(|l| l.land.claims.len()).sum(), "owner"),
                plural(lines().map(|l| l.hazards.hazards.len()).sum(), "hazard"),
            );
            self.changes += 1;
            self.made = Some(Made { project: making.project, plan: making.plan, at: making.at, said });
            self.again = now + REST;
        }
        let id = project.id();
        if self.made.as_ref().is_some_and(|m| m.project != id) {
            *self = Ways { making: self.making.take(), section: self.section, changes: self.changes + 1, ..default() };
        }
        let asked_for = self.making.is_some();
        let stale = match &self.made {
            Some(made) if made.plan == plan => now >= self.again && sim.land.now - made.at > FRESH,
            _ => true,
        };
        if stale && !asked_for {
            let began = Instant::now();
            let work = sim.inquire_project(id, &Terms::default());
            let copied = began.elapsed().as_secs_f32();
            let work = std::thread::spawn(move || {
                let began = Instant::now();
                let said = work();
                (said, copied, began.elapsed().as_secs_f32())
            });
            self.making = Some(Making { project: id, plan, at: sim.land.now, work });
        }
        self.price(sim, plan);
    }

    /// Asks what could guard the stretch that is picked, if it has not been asked.
    fn price(&mut self, sim: &Sim, plan: u64) {
        let Some(made) = self.made.as_ref().filter(|m| m.plan == plan) else { return };
        let Some(stretch) = made.said.as_ref().and_then(|a| self.guarded(&a.appraisal)) else { return };
        let same = |o: &(u64, EdgeId, f64, Vec<Offer>)| o.0 == plan && o.1 == stretch.edge && o.2 == stretch.from;
        if !self.offers.as_ref().is_some_and(same) {
            let offers = sim.land.protections(stretch.edge, stretch.from, stretch.to);
            self.offers = Some((plan, stretch.edge, stretch.from, offers));
        }
    }

    fn answer(&self) -> Option<&ProjectAnswer> {
        self.made.as_ref()?.said.as_ref()
    }

    fn appraisal(&self) -> Option<&Appraisal> {
        Some(&self.answer()?.appraisal)
    }

    pub fn section(&self) -> Section {
        self.section
    }

    pub fn show_section(&mut self, section: Section) {
        self.section = section;
        self.changes += 1;
    }

    /// The site that is open, by its place in the appraisal.
    fn open(&self, a: &Appraisal) -> Option<usize> {
        let picked = self.site?;
        let away = |s: &Weighed| (s.starts - picked.starts).abs();
        let sites = a.sites.iter().enumerate().filter(|(_, s)| s.kind == picked.kind);
        sites.min_by(|x, y| away(x.1).total_cmp(&away(y.1))).map(|(i, _)| i)
    }

    /// The stretch that is picked.
    fn guarded<'a>(&self, a: &'a Appraisal) -> Option<&'a Stretch> {
        let at = self.stretch?;
        a.stretches.iter().find(|s| s.starts <= at && at < s.ends)
    }

    /// Opens a site, or shuts the one that is. Gives the place to look at.
    pub fn pick_site(&mut self, land: &World, site: Option<usize>) -> Option<DVec2> {
        self.site = None;
        let weighed = self.appraisal()?.sites.get(site?)?;
        let picked = Picked { kind: weighed.kind, starts: weighed.starts };
        let edge = land.track.edge(weighed.edge)?;
        let at = edge.sites.get(weighed.site).map(|s| edge.segment.point(0.5 * (s.from + s.to)));
        self.site = Some(picked);
        at
    }

    /// Picks a stretch to guard, or lets go of it. Gives the place to look at.
    pub fn pick_stretch(&mut self, land: &World, stretch: Option<usize>) -> Option<DVec2> {
        self.stretch = None;
        let stretch = self.appraisal()?.stretches.get(stretch?)?;
        let middle = 0.5 * (stretch.starts + stretch.ends);
        let at = land.track.edge(stretch.edge).map(|e| e.segment.point(0.5 * (stretch.from + stretch.to)));
        self.stretch = Some(middle);
        at
    }

    pub fn turn(&mut self, from: usize) {
        self.from = from;
    }

    /// Everything on the tab.
    pub fn tab(&self, sim: &Sim, project: &Project, plan: u64, dealing: &Dealing, around: &Around) -> Vec<Block> {
        let plan = with_country(sim, plan);
        if sim.land.rules.labour.is_none() {
            return vec![Block::quiet("Ways of building are weighed only where the work is done by gangs.")];
        }
        let made = self.made.as_ref().filter(|m| m.project == project.id());
        let Some(made) = made else { return vec![working()] };
        let fresh = made.plan == plan;
        let Some(answer) = &made.said else {
            return vec![if fresh { Block::warn("This plan could not be worked out.") } else { working() }];
        };
        let a = &answer.appraisal;
        let mut out = summary(sim, a);
        if !fresh {
            out.push(working());
        }
        let part = |label: String, section: Section| ask(label, Ask::Section(section)).chosen(self.section == section);
        let (owners, threats) = country::counts(answer);
        out.push(Block::choices(vec![
            part("Works".into(), Section::Works),
            part(if answer.lines.is_empty() { "Land".into() } else { format!("Land: {}", plural(owners, "owner")) }, Section::Land),
            part(if answer.lines.is_empty() { "Hazards".into() } else { format!("Hazards: {threats}") }, Section::Hazards),
        ]));
        match self.section {
            Section::Works => {
                out.extend(self.sites(a, fresh));
                out.extend(over_years(a));
                out.extend(costs(a));
                out.extend(self.guards(sim, a, fresh));
                if !a.warnings.is_empty() {
                    out.push(Block::head("Worth knowing"));
                    out.extend(a.warnings.iter().map(Block::warn));
                }
            }
            _ if sim.country().is_none() => out.extend(country::unsurveyed(around)),
            _ if answer.lines.is_empty() => out.push(working()),
            Section::Land => out.extend(self.land(sim, project.id(), dealing, answer, around)),
            Section::Hazards => out.extend(self.hazards(sim, answer, fresh)),
        }
        out.push(Block::quiet(BASIS));
        out
    }

    fn sites(&self, a: &Appraisal, fresh: bool) -> Vec<Block> {
        let mut out = vec![Block::head("Banks, cuttings and crossings")];
        if a.sites.is_empty() {
            out.push(Block::quiet("The line keeps to the ground: nothing on it could be built another way."));
        }
        let open = self.open(a);
        let lines = a.sites.iter().enumerate().map(|(i, site)| {
            let shown = open == Some(i);
            let button = ask(format!("{} {}", if shown { "Shut" } else { "Weigh" }, i + 1), Ask::Site((!shown).then_some(i)));
            let entry = Entry::new(vec![site_words(site)]).buttons(offered(fresh, button.chosen(shown)));
            (entry, if shown { ways_of(site, fresh) } else { Vec::new() })
        });
        out.extend(sheet::list(vec![Column::rest("", 10)], OPEN_ROOM, lines.collect()));
        out
    }

    fn guards(&self, sim: &Sim, a: &Appraisal, fresh: bool) -> Vec<Block> {
        let mut out = vec![Block::head("Guarding the line"), Block::quiet("Pick a stretch to see what could be built along it.")];
        let picked = self.guarded(a);
        let from = self.from.min(a.stretches.len().saturating_sub(1) / STRETCHES * STRETCHES);
        let to = (from + STRETCHES).min(a.stretches.len());
        let mut under = picked.map(|stretch| self.guards_of(sim, stretch, fresh));
        let mut lines = Vec::new();
        for (i, stretch) in a.stretches.iter().enumerate().take(to).skip(from) {
            let shown = picked == Some(stretch);
            let label = if shown { "Leave" } else { "Guard" };
            let button = ask(format!("{label} {}", i + 1), Ask::Stretch((!shown).then_some(i)));
            let entry = stretch_entry(stretch).buttons(offered(fresh, button.chosen(shown)));
            lines.push((entry, if shown { under.take().unwrap_or_default() } else { Vec::new() }));
        }
        let columns = vec![Column::figure("From", 7), Column::figure("To", 8), Column::rest("Along", 10)];
        out.extend(sheet::list(columns, OPEN_ROOM, lines));
        let mut turn = Vec::new();
        if from > 0 {
            turn.push(ask("Earlier stretches", Ask::Stretches(from.saturating_sub(STRETCHES))));
        }
        if to < a.stretches.len() {
            turn.push(ask(format!("{} further on", a.stretches.len() - to), Ask::Stretches(to)));
        }
        if !turn.is_empty() {
            out.push(Block::buttons(turn));
        }
        // The one picked is on another page of the list.
        out.extend(under.map(Block::Inset));
        out
    }

    /// What could be built to guard a stretch.
    fn guards_of(&self, sim: &Sim, stretch: &Stretch, fresh: bool) -> Vec<Block> {
        let mut out = vec![
            Block::head(format!("From {} to {}", metres(stretch.starts), metres(stretch.ends))),
            Block::quiet(rests_on(stretch)),
        ];
        let offers = match &self.offers {
            Some((_, edge, at, offers)) if *edge == stretch.edge && *at == stretch.from => offers.as_slice(),
            _ => &[],
        };
        let lines = offers.iter().map(|offer| {
            let there = stretch.works.iter().find(|w| w.asked && w.kind == offer.kind);
            let upkeep = sim.land.rules.practice.upkeep_of_work(offer.kind);
            let (label, act) = match there {
                Some(w) => ("Take away", Ask::Unprotect(stretch.edge, offer.kind, w.from, w.to)),
                None => ("Add it", Ask::Protect(stretch.edge, offer.kind, stretch.from, stretch.to)),
            };
            let mut words = Words::new(offer.kind.name());
            if there.is_some() {
                words = words.then("  in the plan", Tone::Good);
            }
            words = words.then(format!("\n{}", offer_words(offer, &upkeep)), Tone::Plain);
            let against: Vec<&str> = offer.kind.good_against().iter().map(|d| danger_words(*d)).collect();
            if !against.is_empty() {
                words = words.then(format!("\nAgainst {}", against.join(", ")), Tone::Quiet);
            }
            (Entry::new(vec![words]).buttons(offered(fresh, ask(label, act))), Vec::new())
        });
        out.extend(sheet::list(vec![Column::rest("", 10)], ADD_ROOM, lines.collect()));
        out
    }
}

/// What the figures suppose, once, at the end.
const BASIS: &str = "At list prices, with no interest. A crew-day is 100 experienced men for ten hours with the tools of 1870.";

fn working() -> Block {
    Block::text(Words::toned("Working it out...", Tone::Good))
}

/// A button, unless what it would act on is out of date.
fn offered(fresh: bool, button: Button) -> Vec<Button> {
    if fresh { vec![button] } else { Vec::new() }
}

/// A plan's number with what else its answer hangs on: whether the country is there to be
/// asked, and who had the land this year.
fn with_country(sim: &Sim, plan: u64) -> u64 {
    plan.wrapping_add(sim.country().map_or(0, |country| 1 + country.year() as u64))
}

fn summary(sim: &Sim, a: &Appraisal) -> Vec<Block> {
    let opens = match a.estimate.finishes {
        Some(at) => day(sim, at),
        None => "no telling when".into(),
    };
    let gangs = if a.estimate.starts.is_some() { ", with the gangs assigned" } else { "" };
    let figures = vec![
        ("To build", Words::new(a.estimate.cost().to_string())),
        ("To keep, a year", Words::new(a.upkeep_a_year().to_string())),
        ("Crew-days of work", Words::new(thousands(a.crew_days.ceil()))),
    ];
    let mut facts = vec![
        ("Opens", Words::new(opens).then(gangs, Tone::Quiet)),
    ];
    // What holds the work up, if one thing does.
    if let Some(c) = &a.critical {
        let job = format!("{}, at {}, {:.0} working days", c.what, metres(c.starts), c.days.ceil());
        let (sets, tone) = if c.sets_the_date() {
            ("\nIt sets the opening day.", Tone::Warn)
        } else {
            ("\nIt does not hold up the rest.", Tone::Quiet)
        };
        facts.push(("Longest job", Words::new(job).then(sets, tone)));
    }
    vec![Block::figures(figures), Block::facts(facts)]
}

/// Sums in columns, one line of them.
fn sums(first: impl Into<String>, rest: impl IntoIterator<Item = String>) -> Entry {
    Entry::new(std::iter::once(first.into()).chain(rest).map(Words::new).collect())
}

/// What it comes to in the long run.
fn over_years(a: &Appraisal) -> Vec<Block> {
    let columns = vec![
        Column::rest("", 7),
        Column::figure("Building", 9),
        Column::figure("Upkeep", 9),
        Column::figure("Renewals", 8),
        Column::figure("Trains", 8),
        Column::figure("In all", 9),
    ];
    let lines = a.over_years.iter().map(|o| {
        sums(format!("{} years", o.years), [o.building, o.upkeep, o.renewals, o.trains, o.total()].map(|sum| sum.to_string()))
    });
    vec![
        Block::head("Over the years"),
        Block::table(columns, lines.collect()),
        Block::quiet("Trains: what its length, curves and climbs cost two trains a day each way."),
    ]
}

/// The same words with a capital.
pub fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or(String::new(), |c| c.to_uppercase().chain(letters).collect())
}

/// What each kind of work costs to build and to keep.
fn costs(a: &Appraisal) -> Vec<Block> {
    let line = |label: &str, build: Money, keep: Money| {
        let keep_words = if keep >= LEAST { keep.to_string() } else { "–".into() };
        (build >= LEAST || keep >= LEAST).then(|| sums(label, [build.to_string(), keep_words]))
    };
    let mut lines = Vec::new();
    for category in Category::ALL {
        let of = |list: &[(Category, Money)]| list.iter().find(|c| c.0 == category).map_or(Money::ZERO, |c| c.1);
        lines.extend(line(category.name(), of(&a.costs), of(&a.upkeep)));
    }
    lines.extend(line("Extra pay, and board for idle men", a.extra_pay, Money::ZERO));
    lines.extend(line("In all", a.estimate.cost(), a.upkeep_a_year()).map(Entry::total));
    let columns = vec![Column::rest("", 10), Column::figure("To build", 11), Column::figure("A year", 9)];
    let mut out = vec![Block::head("Cost by kind"), Block::table(columns, lines)];
    if a.supplies >= LEAST {
        out.push(Block::quiet(format!("Not in it: {} of rail, sleepers, timber, stone and iron, which come by train.", a.supplies)));
    }
    out
}

fn site_words(site: &Weighed) -> Words {
    let chosen = site.ways.iter().find(|w| w.chosen);
    let size = match site.kind {
        SiteKind::Stream => format!("bank {:.0} m high", site.height),
        SiteKind::Ridge | SiteKind::WeakCutting => format!("{} long, {:.0} m deep", metres(site.length), site.height),
        _ => format!("{} long, {:.0} m high", metres(site.length), site.height),
    };
    let others = match site.ways.iter().filter(|w| !w.chosen).count() {
        0 => "no other way".to_string(),
        n => plural(n, "other way"),
    };
    let words = Words::new(format!("{} at {}, {size}", site.name, metres(site.starts)));
    match chosen {
        Some(way) => words.then(format!("\n{}, {}; {others}", way.name, way.cost), Tone::Quiet),
        None => words.then(format!("\n{others}"), Tone::Quiet),
    }
}

/// The rival ways of building a site, with what cannot be done and why.
fn ways_of(site: &Weighed, fresh: bool) -> Vec<Block> {
    let columns = vec![
        Column::figure("To build", 9),
        Column::figure("A year", 7),
        Column::figure("10 years", 9),
        Column::figure("30 years", 9),
        Column::figure("Opens", 8),
    ];
    let lines = site.ways.iter().map(|way| {
        let mut name = Words::new(way.name.clone());
        if way.chosen {
            name = name.then("  chosen", Tone::Good);
        }
        let total = |i: usize| way.totals.get(i).map_or(String::new(), Money::to_string);
        let figures = sums(way.cost.to_string(), [way.a_year.to_string(), total(0), total(1), sooner_or_later(way)]);
        let choose = ask("Choose", Ask::Choose(site.edge, site.site, way.build));
        (figures.over(name).buttons(if way.chosen { Vec::new() } else { offered(fresh, choose) }), Vec::new())
    });
    let mut out = sheet::list(columns, CHOOSE_ROOM, lines.collect());
    if !site.refused.is_empty() {
        let lines: Vec<String> = site.refused.iter().map(|(name, why)| format!("{name}: {why}")).collect();
        out.push(Block::quiet(lines.join("\n")));
    }
    out.push(Block::row(
        Words::toned(why_chosen(site), Tone::Quiet),
        if site.why == BY_COMPANY { offered(fresh, ask("Leave to the engineer", Ask::Unchoose(site.edge, site.site))) } else { Vec::new() },
    ));
    out
}

/// Why the way chosen was, by its name: the line stands under the last of the ways, and
/// would be read as being about that one.
fn why_chosen(site: &Weighed) -> String {
    match site.ways.iter().find(|way| way.chosen) {
        Some(way) if site.why != BY_COMPANY => {
            let mut why = site.why.chars();
            let first = why.next().map(|c| c.to_ascii_lowercase());
            format!("{}: {}{}", way.name, first.into_iter().collect::<String>(), why.as_str())
        },
        _ => site.why.clone(),
    }
}

/// How the land's appraisal says that the player chose a way.
const BY_COMPANY: &str = "Chosen by the company.";

/// How the opening day would move: "+40 d", "-3 d", "same".
fn sooner_or_later(way: &Way) -> String {
    if way.chosen {
        return "–".into();
    }
    match way.days.map(f64::round) {
        None => "never".into(),
        Some(0.0) => "same day".into(),
        Some(days) => format!("{days:+.0} d"),
    }
}

fn rests_on(stretch: &Stretch) -> String {
    match stretch.rests_on {
        Keeping::Level => "Level ground".into(),
        kind => format!("{}, {:.0} m", kind.name(), stretch.height),
    }
}

fn stretch_entry(stretch: &Stretch) -> Entry {
    let mut along = Words::new(rests_on(stretch));
    let works: Vec<&str> = stretch.works.iter().filter(|w| w.asked).map(|w| w.kind.name()).collect();
    if !works.is_empty() {
        along = along.then(format!("\n{}", works.join(", ")), Tone::Good);
    }
    Entry::new(vec![Words::new(metres(stretch.starts)), Words::new(metres(stretch.ends)), along])
}

/// "$1,240, $37 a year, renewed every 12 years for $600".
fn offer_words(offer: &Offer, upkeep: &Upkeep) -> String {
    let mut out = format!("{} to build, {} a year", offer.cost, offer.cost.scaled(upkeep.a_year));
    if upkeep.lasts > 0.0 {
        out += &format!(", {} every {:.0} years", offer.cost.scaled(upkeep.renewal), upkeep.lasts);
    }
    out
}

fn danger_words(danger: Danger) -> &'static str {
    match danger {
        Danger::Avalanche => "avalanches",
        Danger::Slide => "landslides",
        Danger::Rockfall => "rockfall",
        Danger::CuttingSlip => "slips in the cutting",
        Danger::CuttingRockfall => "rock off the cutting",
        Danger::Flood => "floods",
        Danger::Scour => "scour",
        Danger::Washout => "washouts",
        Danger::Drift => "drifting snow",
        Danger::SoftGround => "soft ground",
    }
}

/// Why a choice was not taken up.
pub fn cannot(land: &World, why: &CannotChoose) -> String {
    match why {
        CannotChoose::NotPlanned => "That is fixed: it is not part of a plan, or work on it has been ordered.".into(),
        CannotChoose::NoSuchPlace => "There is nothing of the kind there now.".into(),
        CannotChoose::Impossible(Some(why)) => format!("It cannot be built that way: {}.", why.words()),
        CannotChoose::Impossible(None) => "It cannot be built that way there.".into(),
        CannotChoose::Problems(problems) => refused_words(land, problems),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use logistically_land::Build;

    fn way(chosen: bool, days: Option<f64>) -> Way {
        Way {
            build: Build::Ground,
            name: "Embankment".into(),
            chosen,
            cost: Money::dollars(1_028_833.0),
            difference: Money::ZERO,
            a_year: Money::dollars(12_027.0),
            renewals: Vec::new(),
            totals: vec![Money::dollars(1_031_258.0), Money::dollars(1_031_807.0)],
            crew_days: 0.0,
            days,
        }
    }

    #[test]
    fn a_way_says_how_it_moves_the_opening_day() {
        assert_eq!(sooner_or_later(&way(true, Some(0.0))), "–");
        assert_eq!(sooner_or_later(&way(false, Some(39.6))), "+40 d");
        assert_eq!(sooner_or_later(&way(false, Some(-3.0))), "-3 d");
        assert_eq!(sooner_or_later(&way(false, Some(-0.2))), "same day");
        assert_eq!(sooner_or_later(&way(false, None)), "never");
    }

    #[test]
    fn a_site_lists_its_rivals_with_a_button_for_each_but_the_one_chosen() {
        let site = Weighed {
            edge: EdgeId(1),
            site: 0,
            kind: SiteKind::Valley,
            name: "Valley".into(),
            starts: 1513.0,
            length: 204.0,
            height: 10.0,
            ways: vec![way(true, Some(0.0)), way(false, Some(12.0))],
            refused: vec![("Steel bridge".into(), "not to be had before 1885".into())],
            why: "The cheapest to build.".into(),
        };
        let buttons = |fresh: bool| sheet::buttons_in(&ways_of(&site, fresh));
        assert_eq!(buttons(true), 1);
        // Nothing can be pressed on an appraisal that the plan has left behind.
        assert_eq!(buttons(false), 0);
        assert_eq!(site_words(&site).text(), "Valley at 1,513 m, 204 m long, 10 m high\nEmbankment, $1,028,833; 1 other way");
    }
}
