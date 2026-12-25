//! What a planned line would take, laid out for whoever has to decide on it: the works
//! along it stretch by stretch, the other ways of building each and what they would cost to
//! build and to keep, the time it needs, and what its shape costs the trains.
//!
//! [`World::appraise`] stands on [`World::estimate`]: it is the same working-through of the
//! project by the rules that will build it, so the money and the man-hours are the same.
//! Each other way of building is worked through too, the whole project again each time, and
//! the difference is the difference between the two estimates.
//!
//! **Time** is counted in experienced crew-days: the work of a hundred experienced men in
//! one ten-hour day with the hand tools of 1870 ([`crate::Practice::crew_day`]). An hour of
//! a man's work so counted is an hour a gang with basic tools then spends. Better outfits
//! and later years get more of it done in a day ([`crate::Practice::as_worked`]).
//!
//! **Money over the years** is a plain sum unless [`Terms::interest`] is given: then what is
//! paid at the end of each year is worth so much less now. Building is paid at the start.
//!
//! **Keeping it.** [`Kept`] is one thing that costs something to keep. For the track that is
//! open, [`World::keeping`] lists them, [`World::renewals_due`] those worn out, and
//! [`World::renew`] makes one new. Nothing here is charged to the company: that is for
//! whoever runs the simulation.
use crate::{
    choices::{Build, Site, SiteKind},
    gangs::{GangId, ManHours},
    linework::{Category, LineWork, WorkKind},
    practice::{Bill, Upkeep},
    project::{Estimate, ProjectId, Warning},
    structure::{self, Design, StructureKind},
    tally::Tally,
    track::{Edge, EdgeId, TrackGraph},
    world::{Entry, Proposal, World},
};
use logistically_core::{GameTime, Money, Sky};
use serde::{Deserialize, Serialize};

const EPS: f64 = 1e-6;
const DAYS_A_YEAR: f64 = 365.25;

/// Metres to a strip where the lie of a line is read, and the shortest stretch told apart.
const STRIP: f64 = 10.0;
const SHORTEST: f64 = 30.0;
/// Below this many metres a bank or cutting counts as level ground.
const LEVEL: f64 = 1.0;

/// What an appraisal is to suppose.
#[derive(Clone, PartialEq, Debug)]
pub struct Terms {
    /// The years to add up costs over.
    pub years: Vec<u32>,
    /// Interest a year, as a share. None is a plain sum.
    pub interest: f64,
    /// Trains each way a day, for what the shape of the line costs them.
    pub trains_a_day: f64,
    /// Dollars a year to keep a kilometre of track itself. The simulation charges $35 a
    /// month.
    pub track_a_km: f64,
    /// Whether to work through the other ways of building each site. It takes as long as
    /// one estimate, and a survey, for each.
    pub alternatives: bool,
}

impl Default for Terms {
    fn default() -> Self {
        Self { years: vec![10, 30], interest: 0.0, trains_a_day: 2.0, track_a_km: 420.0, alternatives: true }
    }
}

impl Terms {
    /// What a dollar paid at the end of a year is worth at the start of the first.
    fn worth(&self, year: f64) -> f64 {
        (1.0 + self.interest).powf(-year)
    }
}

/// What a stretch of line rests on, or something on it that has to be kept.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Keeping {
    Level,
    Bank,
    Cutting,
    Bridge(Design),
    Tunnel,
    Work(WorkKind),
}

impl Keeping {
    pub fn name(self) -> &'static str {
        match self {
            Keeping::Level => "Level ground",
            Keeping::Bank => "Embankment",
            Keeping::Cutting => "Cutting",
            Keeping::Bridge(design) => design.name(),
            Keeping::Tunnel => "Tunnel",
            Keeping::Work(kind) => kind.name(),
        }
    }

    pub fn category(self) -> Category {
        match self {
            Keeping::Level | Keeping::Bank | Keeping::Cutting => Category::Earth,
            Keeping::Bridge(_) | Keeping::Tunnel => Category::Structures,
            Keeping::Work(kind) => kind.category(),
        }
    }
}

/// One thing that costs something to keep.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Kept {
    pub edge: EdgeId,
    /// Metres from the A end of the piece.
    pub from: f64,
    pub to: f64,
    pub what: Keeping,
    /// What it cost to build, at list prices, and what it costs a year.
    pub first_cost: Money,
    pub a_year: Money,
    /// What a new bank costs a year besides, for so many years, until it has settled.
    pub settling: Money,
    pub settles: f64,
    /// Years it lasts, none if it need never be renewed, and what renewing it costs.
    pub lasts: f64,
    pub renewal: Money,
    /// When it was built or last renewed; none if it is only planned, or was there from
    /// the start.
    pub since: Option<GameTime>,
}

impl Kept {
    /// What it costs a year at a time: more while a bank settles.
    pub fn a_year_at(&self, now: GameTime) -> Money {
        match self.since {
            Some(since) if (now - since).as_days() < self.settles * DAYS_A_YEAR => self.a_year + self.settling,
            _ => self.a_year,
        }
    }

    /// Whether it is worn out.
    pub fn is_due(&self, now: GameTime) -> bool {
        self.lasts > 0.0 && self.since.is_some_and(|since| (now - since).as_days() >= self.lasts * DAYS_A_YEAR)
    }

    /// Dollars for keeping it from new over some years, and for renewing it.
    fn over(&self, years: u32, terms: &Terms) -> (f64, f64) {
        let kept = (1..=years)
            .map(|y| {
                let early = if f64::from(y) <= self.settles { self.settling.as_dollars() } else { 0.0 };
                (self.a_year.as_dollars() + early) * terms.worth(f64::from(y))
            })
            .sum();
        let mut renewed = 0.0;
        if self.lasts > 0.0 {
            let mut at = self.lasts;
            // One that falls due at the very end is left to whoever has the line next.
            while at < f64::from(years) - EPS {
                renewed += self.renewal.as_dollars() * terms.worth(at);
                at += self.lasts;
            }
        }
        (kept, renewed)
    }

    fn share_in(&self, (a, b): (f64, f64)) -> f64 {
        ((b.min(self.to) - a.max(self.from)) / (self.to - self.from).max(EPS)).clamp(0.0, 1.0)
    }
}

/// One stretch of the line, all resting on the same thing.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Stretch {
    pub edge: EdgeId,
    /// Metres from the A end of the piece, and from the start of the project.
    pub from: f64,
    pub to: f64,
    pub starts: f64,
    pub ends: f64,
    pub rests_on: Keeping,
    /// The most it stands above the ground or lies below it, in metres.
    pub height: f32,
    /// Everything it takes that can be laid to a place: quantities, supplies, man-hours and
    /// costs. Extra pay and board cannot: see [`Appraisal::extra_pay`].
    pub takes: Tally,
    /// What is built along it.
    pub works: Vec<LineWork>,
    /// Dollars a year to keep it, once settled, without the track itself.
    pub upkeep: Money,
}

/// One way of building a site, with all it would mean.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Way {
    pub build: Build,
    pub name: String,
    pub chosen: bool,
    /// Dollars to build it: for the way chosen what the estimate spends there, track aside;
    /// for another, that and the difference it makes to the whole estimate.
    pub cost: Money,
    /// How much more the whole project would cost built this way than as it is.
    pub difference: Money,
    /// Dollars a year to keep it once settled; and every so many years, so much to renew it.
    pub a_year: Money,
    pub renewals: Vec<(f64, Money)>,
    /// Building, keeping and renewing it over each number of years in [`Terms::years`].
    pub totals: Vec<Money>,
    /// How many more crew-days, and days until the line opens, it takes than as it is.
    pub crew_days: f64,
    pub days: Option<f64>,
}

/// A site with the ways it could be built side by side.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Weighed {
    pub edge: EdgeId,
    /// Its place in [`crate::Edge::sites`], to give to [`World::choose`].
    pub site: usize,
    pub kind: SiteKind,
    pub name: String,
    /// Metres from the start of the project to its start, its whole length over every piece
    /// it is on, and its greatest height or depth.
    pub starts: f64,
    pub length: f64,
    pub height: f32,
    /// Cheapest to build first.
    pub ways: Vec<Way>,
    /// What cannot be built there, and why.
    pub refused: Vec<(String, String)>,
    /// Why it is to be built as it is.
    pub why: String,
}

/// What a sum of costs comes to over some years.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct OverYears {
    pub years: u32,
    pub building: Money,
    /// Keeping the works and the track.
    pub upkeep: Money,
    pub renewals: Money,
    /// What its length, curves and climbs cost the trains: see [`Shape`].
    pub trains: Money,
}

impl OverYears {
    pub fn total(&self) -> Money {
        self.building + self.upkeep + self.renewals + self.trains
    }
}

/// The shape of a line, as Wellington has it: what it costs to work whatever it cost to
/// build.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Shape {
    /// Metres.
    pub length: f64,
    /// Degrees turned through, all curves together, and the tightest radius in metres.
    pub curvature: f64,
    pub tightest: Option<f64>,
    /// Metres climbed and descended from start to end.
    pub rise: f64,
    pub fall: f64,
    /// The steepest climb met going out and coming back, as rise over run, with what the
    /// curve on it adds. It sets how heavy a train one engine can bring over the line.
    pub ruling_out: f64,
    pub ruling_back: f64,
    /// Dollars a year for one train each way a day.
    pub a_daily_train: f64,
}

/// The one piece of work that takes longest however many men there are.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Critical {
    pub what: String,
    pub edge: EdgeId,
    /// Metres from the start of the project.
    pub starts: f64,
    /// Working days it takes with as many men on it as there are and as can stand there; and
    /// working days that all the rest takes the same men.
    pub days: f64,
    pub rest: f64,
}

impl Critical {
    /// Whether it sets the opening day: more men elsewhere would not bring it forward.
    pub fn sets_the_date(&self) -> bool {
        self.days > self.rest
    }
}

/// A planned line appraised: from [`World::appraise`].
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Appraisal {
    pub estimate: Estimate,
    pub stretches: Vec<Stretch>,
    pub sites: Vec<Weighed>,
    /// The estimate's cost by what it is for, in the order of [`Category::ALL`]. With
    /// `extra_pay` they come to [`Estimate::cost`].
    pub costs: Vec<(Category, Money)>,
    /// Premiums for shifts, weather and contractors, and board for idle men.
    pub extra_pay: Money,
    /// Where supplies come by train, what those it uses are worth at list prices. Not in the
    /// estimate.
    pub supplies: Money,
    /// What tipping the spoil that there is no room for would cost. Not in the estimate.
    pub tipping: Money,
    /// Dollars a year to keep it once settled, by what for; the track under `Track`.
    pub upkeep: Vec<(Category, Money)>,
    pub over_years: Vec<OverYears>,
    /// Man-hours by trade, with the hand tools of 1870, and in experienced crew-days.
    pub work: ManHours,
    pub crew_days: f64,
    pub critical: Option<Critical>,
    pub shape: Shape,
    pub warnings: Vec<String>,
}

impl Appraisal {
    pub fn upkeep_a_year(&self) -> Money {
        self.upkeep.iter().map(|(_, sum)| *sum).fold(Money::ZERO, |a, b| a + b)
    }

    /// Crew-days by trade, leaving out what there is none of.
    pub fn crew_days_by_trade(&self) -> Vec<(&'static str, f64)> {
        let day = if self.crew_days > 0.0 { self.work.total() / self.crew_days } else { 1.0 };
        let w = &self.work;
        [
            ("Clearing", w.clearing),
            ("Earth", w.earth),
            ("Rock", w.rock),
            ("Tunnelling", w.tunnels),
            ("Masonry", w.masonry),
            ("Timber", w.trestles),
            ("Iron", w.iron),
            ("Track", w.track + w.turnouts),
        ]
        .into_iter()
        .filter(|(_, hours)| *hours > 0.0)
        .map(|(name, hours)| (name, hours / day))
        .collect()
    }
}

/// The costs in a tally by category, extra pay aside.
pub fn by_category(tally: &Tally) -> [(Category, Money); 7] {
    let c = &tally.costs;
    Category::ALL.map(|category| {
        let sum = match category {
            Category::Clearing => c.clearing,
            Category::Earth => c.earth + c.fill_brought,
            Category::Rock => c.rock,
            Category::Structures => c.structures + c.turnouts,
            Category::Shoring => c.shoring,
            Category::Track => c.track,
            Category::Protection => c.protection,
        };
        (category, sum)
    })
}

/// A part of a tally. What is counted in whole things stays whole, with the first part.
fn part(took: &Tally, share: f64, first: bool) -> Tally {
    if share >= 1.0 - EPS {
        return *took;
    }
    let mut out = took.scaled(share);
    if !first {
        out.turnouts = 0;
        out.clearing = Default::default();
    }
    out
}

/// What a piece rests on along it, in runs from its A end, with the most it stands above or
/// below the ground.
fn runs(edge: &Edge) -> Vec<(f64, f64, Keeping, f32)> {
    let length = edge.segment.length;
    let mut marks: Vec<(f64, f64, Keeping, f32)> = Vec::new();
    let mut at = 0.0;
    let ground = |marks: &mut Vec<(f64, f64, Keeping, f32)>, from: f64, to: f64| {
        let begun = marks.len();
        let count = ((to - from) / STRIP).ceil().max(1.0) as usize;
        let step = (to - from) / count as f64;
        for i in 0..count {
            let (a, b) = (from + i as f64 * step, from + (i + 1) as f64 * step);
            let strip = edge.profile.between(a, b);
            // The height that a bank or cutting of so much to the metre has.
            let height = |volume: f64, run: f64| ((25.0 + run * volume / step).sqrt() - 5.0) / run;
            let (cut, fill) = (height(strip.cut(), 1.5), height(strip.fill, 2.0));
            let (what, high) = if cut.max(fill) < LEVEL {
                (Keeping::Level, cut.max(fill))
            } else if cut > fill {
                (Keeping::Cutting, cut)
            } else {
                (Keeping::Bank, fill)
            };
            match marks.last_mut().filter(|_| i > 0) {
                Some(last) if last.2 == what => (last.1, last.3) = (b, last.3.max(high as f32)),
                // A short run before this one is not worth telling apart.
                Some(last) if last.1 - last.0 < SHORTEST => {
                    let high = last.3.max(high as f32);
                    *last = (last.0, b, what, high);
                }
                _ => marks.push((a, b, what, high as f32)),
            }
        }
        if marks.len() > begun + 1 && marks.last().is_some_and(|m| m.1 - m.0 < SHORTEST) {
            let short = marks.pop().expect("there are two");
            let last = marks.last_mut().expect("there are two");
            (last.1, last.3) = (short.1, last.3.max(short.3));
        }
    };
    for st in &edge.structures {
        if st.from > at + EPS {
            ground(&mut marks, at, st.from);
        }
        let what = match st.kind {
            StructureKind::Tunnel => Keeping::Tunnel,
            StructureKind::Trestle => Keeping::Bridge(st.design),
        };
        marks.push((st.from, st.to, what, st.height));
        at = st.to;
    }
    if length > at + EPS {
        ground(&mut marks, at, length);
    }
    marks
}

/// Keeping what is built.
impl World {
    /// Everything on a piece that costs something to keep, the track itself aside.
    pub(crate) fn kept_on(&self, track: &TrackGraph, id: EdgeId) -> Vec<Kept> {
        let Some(edge) = track.edge(id) else { return Vec::new() };
        let (rules, p) = (&self.rules, &self.rules.practice);
        let usual;
        let labour = match &rules.labour {
            Some(labour) => labour,
            None => {
                usual = crate::rules::Labour::default();
                &usual
            }
        };
        let thing = |(from, to): (f64, f64), what: Keeping, bill: &Bill, upkeep: Upkeep, since: Option<GameTime>| Kept {
            edge: id,
            from,
            to,
            what,
            first_cost: Money::dollars(bill.dollars),
            a_year: Money::dollars(bill.dollars * upkeep.a_year),
            settling: Money::ZERO,
            settles: 0.0,
            lasts: upkeep.lasts,
            renewal: Money::dollars(bill.dollars * upkeep.renewal),
            since,
        };
        let mut kept = Vec::new();
        for (from, to, what, height) in runs(edge) {
            let strip = edge.profile.between(from, to);
            let length = to - from;
            let (dollars, a_year, settling) = match what {
                Keeping::Bank => {
                    let price = rules.earth_cost + rules.borrow_cost;
                    let a_year = length * p.keep_bank.at(f64::from(height));
                    (strip.fill * price, a_year, strip.fill * p.settling * price)
                }
                Keeping::Cutting => {
                    let works = |kind: WorkKind| {
                        edge.works.iter().filter(|w| w.kind == kind).map(|w| w.share(from, to) * w.length()).sum::<f64>()
                    };
                    // Ground that is wet slips more unless it is held, laid back or drained.
                    let country = edge.country.iter().flat_map(|c| &c.wet);
                    let wet: f64 = country.map(|w| (w.1.min(to) - w.0.max(from)).max(0.0)).sum();
                    let held = works(WorkKind::RetainingWall) + works(WorkKind::FlatterSlopes);
                    let drained = works(WorkKind::Drain);
                    let bad = (wet - held).max(0.0);
                    let dry = bad.min(drained);
                    let rate = p.slips + ((bad - dry) * p.slips_weak + dry * p.slips_drained) / length;
                    let a_year = length * p.keep_ditches + strip.cut() * rate * rules.earth_cost;
                    (strip.cut() * rules.earth_cost, a_year, 0.0)
                }
                _ => continue,
            };
            let bill = Bill { dollars, ..Bill::default() };
            kept.push(Kept {
                a_year: Money::dollars(a_year),
                settling: Money::dollars(settling),
                settles: if settling > 0.0 { p.settles } else { 0.0 },
                ..thing((from, to), what, &bill, Upkeep::default(), edge.opened)
            });
        }
        for st in &edge.structures {
            let bill = structure::whole_bill(rules, labour, st, edge.segment.length);
            let (what, upkeep) = match st.kind {
                StructureKind::Tunnel => (Keeping::Tunnel, p.keep_tunnel),
                StructureKind::Trestle => (Keeping::Bridge(st.design), p.upkeep_of(st.design)),
            };
            kept.push(thing((st.from, st.to), what, &bill, upkeep, st.renewed.or(st.built)));
        }
        for work in &edge.works {
            let upkeep = p.upkeep_of_work(work.kind);
            if upkeep != Upkeep::default() {
                let bill = rules.work_bill(labour, work);
                kept.push(thing((work.from, work.to), Keeping::Work(work.kind), &bill, upkeep, work.renewed.or(work.built)));
            }
        }
        kept
    }

    /// Everything on open track that costs something to keep, the track itself aside: to
    /// be charged for by whoever runs the simulation, at [`Kept::a_year_at`].
    pub fn keeping(&self) -> Vec<Kept> {
        let open: Vec<EdgeId> = self.track.edges().filter(|(_, e)| e.is_open()).map(|(id, _)| id).collect();
        open.into_iter().flat_map(|id| self.kept_on(&self.track, id)).collect()
    }

    /// What is worn out and should be renewed.
    pub fn renewals_due(&self) -> Vec<Kept> {
        self.keeping().into_iter().filter(|k| k.is_due(self.now)).collect()
    }

    /// Renews something, as if in no time, and returns what that costs, which is not taken
    /// from the company's funds. None if it is not there.
    pub fn renew(&mut self, kept: &Kept) -> Option<Money> {
        let now = self.now;
        let edge = self.track.edge_mut(kept.edge)?;
        let here = |from: f64, to: f64| (from - kept.from).abs() < 1e-3 && (to - kept.to).abs() < 1e-3;
        let renewed = match kept.what {
            Keeping::Bridge(_) | Keeping::Tunnel => {
                &mut edge.structures.iter_mut().find(|st| here(st.from, st.to))?.renewed
            }
            Keeping::Work(kind) => &mut edge.works.iter_mut().find(|w| w.kind == kind && here(w.from, w.to))?.renewed,
            _ => return None,
        };
        *renewed = Some(now);
        Some(kept.renewal)
    }
}

/// The money and the time in one figure for the site, whichever way it is built.
struct Worked {
    estimate: Estimate,
    log: Vec<Entry>,
}

/// Appraising.
impl World {
    /// Appraises a project as it stands: everything [`World::estimate`] says, laid out along
    /// the line and by what it is for, with what it costs to keep, the other ways of
    /// building each site, and what is wrong or worth knowing. None if there is no such
    /// project. Changes nothing, and asked twice says the same.
    pub fn appraise(&self, id: ProjectId, sky: &dyn Sky, terms: &Terms) -> Option<Appraisal> {
        self.appraise_plan(self, id, sky, terms)
    }

    /// A copy to appraise a project on while this world goes on, as on another thread: a
    /// [`World::sketch`] with the ground round the project as it is now.
    pub fn copy_to_appraise(&self, id: ProjectId) -> World {
        /// Metres between the points the ground is copied round, and tiles round each.
        const STEP: f64 = 60.0;
        const TILES: i32 = 2;
        let pieces = self.project(id).map_or(&[][..], |p| p.pieces());
        let points = pieces.iter().filter_map(|e| self.track.edge(*e)).flat_map(|edge| {
            let steps = (edge.segment.length / STEP).ceil() as usize;
            (0..=steps).map(|i| edge.segment.point(edge.segment.length.min(i as f64 * STEP)))
        });
        let terrain = self.terrain.copy_near(points, TILES);
        World { terrain, ..self.sketch() }
    }

    /// Appraises a proposal without planning it, as if it were added to a project, or to a
    /// new one that these gangs were assigned to. None if it cannot be planned.
    pub fn appraise_proposal(
        &self,
        project: Option<ProjectId>,
        proposal: &Proposal,
        gangs: &[GangId],
        sky: &dyn Sky,
        terms: &Terms,
    ) -> Option<Appraisal> {
        let mut plan = self.sketch();
        let planned = plan.plan_only(project, proposal)?;
        if self.rules.labour.is_some() {
            self.engineer(&mut plan.track, &planned.built.edges);
        }
        if project.is_none() {
            plan.assign_gangs(planned.project, gangs);
        }
        self.appraise_plan(&plan, planned.project, sky, terms)
    }

    /// Weighs the ways of building one site of a project: `site` is its place in
    /// [`crate::Edge::sites`].
    pub fn weigh(&self, id: ProjectId, edge: EdgeId, site: usize, sky: &dyn Sky, terms: &Terms) -> Option<Weighed> {
        let (estimate, log) = self.work_through(id, sky, None)?;
        self.weigh_plan(self, id, edge, site, sky, terms, &Worked { estimate, log })
    }

    /// `plan` is this world, or a sketch of it with more planned; the ground is this one's.
    fn appraise_plan(&self, plan: &World, id: ProjectId, sky: &dyn Sky, terms: &Terms) -> Option<Appraisal> {
        let (estimate, log) = plan.work_through(id, sky, None)?;
        let worked = Worked { estimate, log };
        let pieces: Vec<EdgeId> = worked.estimate.pieces.iter().map(|p| p.edge).collect();
        let kept: Vec<Kept> = pieces.iter().flat_map(|e| plan.kept_on(&plan.track, *e)).collect();
        let estimate = &worked.estimate;
        let total = &estimate.total;

        let mut sites = Vec::new();
        if terms.alternatives {
            for (edge, site) in plan.sites(id) {
                sites.extend(self.weigh_plan(plan, id, edge, site, sky, terms, &worked));
            }
        }

        let km = estimate.length / 1000.0;
        let track_a_year = km * terms.track_a_km;
        let upkeep = Category::ALL
            .map(|category| {
                let mut sum: Money =
                    kept.iter().filter(|k| k.what.category() == category).fold(Money::ZERO, |a, k| a + k.a_year);
                if category == Category::Track {
                    sum += Money::dollars(track_a_year);
                }
                (category, sum)
            })
            .into_iter()
            .collect();
        let shape = plan.shape_of(&pieces);
        let over_years = terms
            .years
            .iter()
            .map(|&years| {
                let (mut keeping, mut renewing) = (0.0, 0.0);
                for k in &kept {
                    let (a, b) = k.over(years, terms);
                    keeping += a;
                    renewing += b;
                }
                let each: f64 = (1..=years).map(|y| terms.worth(f64::from(y))).sum();
                OverYears {
                    years,
                    building: estimate.cost(),
                    upkeep: Money::dollars(keeping + track_a_year * each),
                    renewals: Money::dollars(renewing),
                    trains: Money::dollars(shape.a_daily_train * terms.trains_a_day * each),
                }
            })
            .collect();

        let rules = &plan.rules;
        let m = &total.materials;
        let supplies = if rules.supply_materials {
            let p = &rules.practice;
            m.rail * rules.rail_price
                + m.sleepers * rules.sleeper_price
                + m.timber * rules.timber_price
                + m.stone * p.ashlar.price
                + m.iron * p.wrought.price
        } else {
            0.0
        };
        let over = (estimate.balance.most_on_hand - rules.spoil_limit).max(0.0);
        let critical = plan.critical(id, &pieces, total);
        let warnings = plan.words(&worked, &pieces, &sites, critical.as_ref(), over);
        Some(Appraisal {
            stretches: plan.stretches(&pieces, &worked.log, &kept),
            costs: by_category(total).to_vec(),
            extra_pay: total.costs.premiums + total.costs.board,
            supplies: Money::dollars(supplies),
            tipping: Money::dollars(over * rules.tip_cost),
            upkeep,
            over_years,
            work: total.work,
            crew_days: total.work.total() / rules.practice.crew_day(),
            critical,
            shape,
            warnings,
            sites,
            estimate: worked.estimate,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn weigh_plan(
        &self,
        plan: &World,
        id: ProjectId,
        edge: EdgeId,
        at: usize,
        sky: &dyn Sky,
        terms: &Terms,
        now: &Worked,
    ) -> Option<Weighed> {
        let site = plan.track.edge(edge)?.sites.get(at)?.clone();
        let run = self.run_of_sites(&plan.track, edge, at);
        let extents: Vec<(EdgeId, f64, f64)> = run
            .iter()
            .filter_map(|&(e, s)| plan.track.edge(e)?.sites.get(s).map(|site| (e, site.from, site.to)))
            .collect();
        // What it costs to keep whatever is there; for a stream only what carries it, since
        // the bank over it is there either way.
        let keeping = |track: &TrackGraph, site: &Site| -> Vec<(Kept, f64)> {
            extents
                .iter()
                .flat_map(|&(e, from, to)| self.kept_on(track, e).into_iter().map(move |k| (k, k.share_in((from, to)))))
                .filter(|(k, share)| *share > 0.0 && (site.kind != SiteKind::Stream || matches!(k.what, Keeping::Work(_))))
                .collect()
        };
        let here = keeping(&plan.track, &site);
        let cost = if site.kind == SiteKind::Stream {
            here.iter().map(|(k, share)| k.first_cost.as_dollars() * share).sum()
        } else {
            extents.iter().map(|&(e, from, to)| spent(&now.log, e, (from, to))).sum::<f64>()
        };
        let day = plan.rules.practice.crew_day();
        let mut ways = Vec::new();
        let mut refused: Vec<(String, String)> =
            site.refused.iter().map(|(build, why)| (site.name_of(*build), why.words())).collect();
        for &build in &site.options {
            let chosen = build == site.build;
            let (kept, difference, more, days) = if chosen {
                (here.clone(), Money::ZERO, 0.0, Some(0.0))
            } else {
                let Ok((track, _)) = self.with_choice_on(plan.track.clone(), edge, at, build) else { continue };
                let (other, _) = plan.work_through(id, sky, Some(&track))?;
                let over = |e: &Estimate| {
                    e.balance.most_on_hand > plan.rules.spoil_limit && now.estimate.balance.must_tip != e.balance.must_tip
                };
                if over(&other) {
                    refused.push((site.name_of(build), "possible, but digging would stop for want of room for spoil".into()));
                }
                let days = other.finishes.zip(now.estimate.finishes).map(|(a, b)| (a - b).as_days());
                let more = (other.total.work.total() - now.estimate.total.work.total()) / day;
                (keeping(&track, &site), other.cost() - now.estimate.cost(), more, days)
            };
            let cost = Money::dollars(cost) + difference;
            let totals = terms
                .years
                .iter()
                .map(|&years| {
                    let sums = kept.iter().map(|(k, share)| {
                        let (a, b) = k.over(years, terms);
                        (a + b) * share
                    });
                    cost + Money::dollars(sums.sum())
                })
                .collect();
            let mut renewals: Vec<(f64, Money)> = Vec::new();
            for (k, share) in kept.iter().filter(|(k, _)| k.lasts > 0.0) {
                let sum = Money::dollars(k.renewal.as_dollars() * share);
                match renewals.iter_mut().find(|r| r.0 == k.lasts) {
                    Some(r) => r.1 += sum,
                    None => renewals.push((k.lasts, sum)),
                }
            }
            ways.push(Way {
                build,
                name: site.name_of(build),
                chosen,
                cost,
                difference,
                a_year: Money::dollars(kept.iter().map(|(k, share)| k.a_year.as_dollars() * share).sum()),
                renewals,
                totals,
                crew_days: more,
                days,
            });
        }
        ways.sort_by(|a, b| a.difference.cmp(&b.difference));
        let why = if site.picked {
            "Chosen by the company.".to_string()
        } else if site.options.len() < 2 {
            "Nothing else is possible.".to_string()
        } else {
            match ways.first() {
                Some(best) if !best.chosen && best.difference < Money::ZERO => format!(
                    "Reckoned the cheapest to build if all fill must be dug beside the line; worked through, {} comes to {} less.",
                    best.name.to_lowercase(),
                    -best.difference
                ),
                _ => "The cheapest to build.".to_string(),
            }
        };
        Some(Weighed {
            edge,
            site: at,
            kind: site.kind,
            name: site.name().to_string(),
            starts: plan.chainage(id, edge) + site.from,
            length: extents.iter().map(|(_, a, b)| b - a).sum(),
            height: run
                .iter()
                .filter_map(|&(e, s)| plan.track.edge(e)?.sites.get(s).map(|site| site.height))
                .fold(0.0, f32::max),
            ways,
            refused,
            why,
        })
    }

    /// Metres from the start of a project to the A end of one of its pieces, going by the
    /// order they were planned in.
    fn chainage(&self, id: ProjectId, edge: EdgeId) -> f64 {
        let pieces = self.project(id).map_or(&[][..], |p| p.pieces());
        pieces.iter().take_while(|e| **e != edge).filter_map(|e| self.track.edge(*e)).map(|e| e.segment.length).sum()
    }

    /// The line parted by what it rests on, with what each part takes.
    fn stretches(&self, pieces: &[EdgeId], log: &[Entry], kept: &[Kept]) -> Vec<Stretch> {
        let mut out: Vec<Stretch> = Vec::new();
        let mut start = 0.0;
        for &id in pieces {
            let Some(edge) = self.track.edge(id) else { continue };
            let begun = out.len();
            for (from, to, rests_on, height) in runs(edge) {
                let upkeep = kept.iter().filter(|k| k.edge == id).map(|k| k.a_year.as_dollars() * k.share_in((from, to)));
                out.push(Stretch {
                    edge: id,
                    from,
                    to,
                    starts: start + from,
                    ends: start + to,
                    rests_on,
                    height,
                    takes: Tally::default(),
                    works: edge.works.iter().filter(|w| w.share(from, to) > 0.0).copied().collect(),
                    upkeep: Money::dollars(upkeep.sum()),
                });
            }
            for entry in log.iter().filter(|e| e.edge == id) {
                let Some((a, b)) = entry.stretch else { continue };
                let mut first = true;
                for stretch in &mut out[begun..] {
                    let share = (b.min(stretch.to) - a.max(stretch.from)) / (b - a).max(EPS);
                    if share > EPS {
                        stretch.takes.add(&part(&entry.took, share, first));
                        first = false;
                    }
                }
            }
            start += edge.segment.length;
        }
        out
    }

    /// What the shape of some pieces, in order, costs trains.
    fn shape_of(&self, pieces: &[EdgeId]) -> Shape {
        let p = &self.rules.practice;
        let mut shape = Shape::default();
        // Metres of rise and fall by the grade they are on.
        let mut climbs: Vec<(f64, f64)> = Vec::new();
        for edge in pieces.iter().filter_map(|e| self.track.edge(*e)) {
            let s = &edge.segment;
            shape.length += s.length;
            shape.curvature += s.sweep().to_degrees();
            shape.tightest = match (shape.tightest, s.radius()) {
                (Some(a), Some(b)) => Some(f64::min(a, b)),
                (a, b) => a.or(b),
            };
            let climb = f64::from(s.h1 - s.h0);
            shape.rise += climb.max(0.0);
            shape.fall += (-climb).max(0.0);
            // Degrees of curve go by a chord of a hundred feet.
            let curve = s.radius().map_or(0.0, |r| 1_746.4 / r) * p.curve_grade;
            shape.ruling_out = shape.ruling_out.max(s.grade() + curve);
            shape.ruling_back = shape.ruling_back.max(curve - s.grade());
            climbs.push((s.grade().abs(), climb.abs()));
        }
        let steepest = climbs.iter().map(|c| c.0).fold(0.0, f64::max);
        let rising: f64 = climbs
            .iter()
            .map(|&(grade, climb)| {
                let class = p.rise_classes.iter().filter(|g| grade > **g).count();
                let class = if class == 2 && grade >= steepest - 1e-4 { 3 } else { class };
                // A rise is priced with its fall: a climb alone is half of one.
                0.5 * climb * p.train_rise[class]
            })
            .sum();
        shape.a_daily_train = shape.length / 1000.0 * p.train_km + shape.curvature * p.train_degree + rising;
        shape
    }

    /// The bridge or tunnel that takes longest, with the men the project has.
    fn critical(&self, id: ProjectId, pieces: &[EdgeId], total: &Tally) -> Option<Critical> {
        let labour = self.rules.labour.as_ref()?;
        let project = self.project(id)?;
        let gangs: Vec<_> = project.gangs().iter().filter_map(|g| self.gang(*g)).collect();
        let men = f64::from(gangs.iter().map(|g| g.men()).sum::<u32>().max(labour.gang_men.min(labour.max_gang_men)));
        let gear = labour.equipment(gangs.first().map_or(Default::default(), |g| g.outfit()));
        let hours = project.pattern().unwrap_or(self.company.pattern);
        let hours = (hours.hours_a_week() / f64::from(hours.days.count().max(1))).max(1.0);
        let year = self.calendar.date(self.now).year;
        let as_worked = |work: &ManHours| self.rules.practice.as_worked(work, &gear, year).total();
        let whole = total.hours.total();
        let mut start = 0.0;
        let mut worst: Option<Critical> = None;
        for &id in pieces {
            let Some(edge) = self.track.edge(id) else { continue };
            for st in &edge.structures {
                let work = as_worked(&structure::whole_bill(&self.rules, labour, st, edge.segment.length).work);
                let (room, what) = match st.kind {
                    StructureKind::Tunnel => {
                        let faces = 2 * (u32::from(st.shafts) + 1);
                        (faces * labour.heading_men, "tunnel")
                    }
                    StructureKind::Trestle => (labour.railhead_men, st.design.name()),
                };
                let days = work / men.min(f64::from(room)) / hours;
                if worst.as_ref().is_none_or(|w| days > w.days) {
                    worst = Some(Critical {
                        what: format!("The {:.0} m {}", st.length(), what.to_lowercase()),
                        edge: id,
                        starts: start + st.from,
                        days,
                        rest: (whole - work).max(0.0) / men / hours,
                    });
                }
            }
            start += edge.segment.length;
        }
        worst
    }

    /// Everything wrong with a plan or worth knowing about it, in words.
    fn words(
        &self,
        worked: &Worked,
        pieces: &[EdgeId],
        sites: &[Weighed],
        critical: Option<&Critical>,
        over: f64,
    ) -> Vec<String> {
        let (rules, p) = (&self.rules, &self.rules.practice);
        let estimate = &worked.estimate;
        let mut out: Vec<String> = estimate
            .warnings
            .iter()
            .map(|warning| match warning {
                Warning::NoGang => "Nobody is assigned to it: it is priced for one gang with basic tools in fair weather.".into(),
                Warning::NoAccess => "Nothing leads to it but track that has not been ordered.".into(),
                Warning::ShortOfFunds(by) => format!("The company has {by} less than it costs."),
                Warning::TooMuchSpoil { .. } => format!(
                    "{over:.0} m3 of spoil must be tipped on the way or digging stops: {} more, not in the cost.",
                    Money::dollars(over * rules.tip_cost)
                ),
                Warning::TooLong => format!("It would not be finished within {} days.", rules.estimate_days),
            })
            .collect();
        let mut start = 0.0;
        for edge in pieces.iter().filter_map(|e| self.track.edge(*e)) {
            let length = edge.segment.length;
            for c in edge.country.iter().flat_map(|c| &c.crossings).filter(|c| c.at >= 0.0 && c.at <= length) {
                let level = edge.segment.height_at(c.at);
                let (at, clear) = (start + c.at, f64::from(level - c.surface - c.flood_rise));
                if level <= c.surface {
                    out.push(format!("At {at:.0} m the line lies below the water it crosses."));
                } else if clear < p.flood_clearance {
                    out.push(format!(
                        "At {at:.0} m the line stands {clear:.1} m clear of the flood; {:.1} m is wanted. Raise it.",
                        p.flood_clearance
                    ));
                }
            }
            for st in edge.structures.iter().filter(|st| st.kind == StructureKind::Tunnel && st.soft > 0.2) {
                out.push(format!(
                    "The tunnel at {:.0} m is {:.0}% in earth, which must be timbered and lined as it is driven.",
                    start + st.from,
                    st.soft * 100.0
                ));
            }
            for site in &edge.sites {
                let at = start + site.from;
                match (site.kind, site.build) {
                    (SiteKind::WeakCutting, build) => out.push(format!(
                        "The cutting at {at:.0} m would not stand at the usual slope, with {:.0} m of earth in its face: {} needed.",
                        site.height,
                        site.name_of(build).to_lowercase()
                    )),
                    (SiteKind::SideBank, build) => out.push(format!(
                        "The bank at {at:.0} m would slide on the hillside it stands on: {} needed.",
                        site.name_of(build).to_lowercase()
                    )),
                    _ => {}
                }
            }
            start += length;
        }
        for site in sites {
            let best = site.ways.first().filter(|w| !w.chosen && w.difference < Money::ZERO);
            if let (Some(best), Some(now)) = (best, site.ways.iter().find(|w| w.chosen)) {
                out.push(format!(
                    "{} at {:.0} m: {} would cost {} less to build than {}.",
                    site.name,
                    site.starts,
                    best.name.to_lowercase(),
                    -best.difference,
                    now.name.to_lowercase()
                ));
            }
        }
        if let Some(c) = critical.filter(|c| c.sets_the_date()) {
            out.push(format!(
                "{} at {:.0} m sets the opening day: {:.0} working days, and more men elsewhere would not help.",
                c.what, c.starts, c.days
            ));
        }
        out
    }
}

/// Dollars spent on a stretch of an edge, track and turnouts aside.
fn spent(log: &[Entry], edge: EdgeId, (from, to): (f64, f64)) -> f64 {
    log.iter()
        .filter(|e| e.edge == edge)
        .filter_map(|e| {
            let (a, b) = e.stretch?;
            let share = ((b.min(to) - a.max(from)) / (b - a).max(EPS)).max(0.0);
            let c = &e.took.costs;
            Some((c.total() - c.track - c.turnouts).as_dollars() * share)
        })
        .sum()
}
