//! What people do to the forest of a country, and what is left of it.
//!
//! The forest itself is the land crate's: what nature grew, what is kept open, and which
//! blocks were cut and when. This module tells it what the rest of the simulation knows:
//!
//! - **Farms.** The holdings say what share of each cell has been taken up and how long it
//!   has been worked. Forest takes a family many years to clear and prairie none, so the
//!   share that is open follows from the two and from what grew there ([`Country::fields`]).
//! - **Towns and works** stand in ground kept open, as wide as what stands there. A town
//!   takes more as it grows, and every household burns wood, cut from the nearest trees.
//! - **Logging camps** fell what stands about them, the nearest first. The forest is the
//!   truth and the camp's deposit is its mirror: see [`Simulation::sync_camps`].
//! - **The railway** fells its right of way, and hews sleepers out of what it fells.
//!
//! An account is kept of who cut what in each year. That, what each town and camp has cut,
//! and the ground each town has taken are saved; the openings are worked out again from
//! them and from the country when a game is loaded.
//!
//! Only a game played in a country has any of this. A bare game has its old scattered woods
//! and deposits of a size drawn by lot, whatever is laid over it.
use super::Country;
use crate::map::SiteKind;
use crate::rules::{LOGGING, WoodsRules};
use crate::Simulation;
use glam::DVec2;
use logistically_core::{Money, SiteId, TownId};
use logistically_industry::{Deposit, DepositKind};
use logistically_land::{
    BLOCK, Biome, EdgeId, Opening, SettledGrid, StandState, Standing, StructureKind, Terrain, Want, World,
};
use logistically_towns::Town;
use logistically_towns::tuning::HOUSEHOLD_SIZE;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

/// The deposit that logging camps work, by its key in the industry data.
const FOREST: &str = "forest";
/// Metres between the places looked at along a line, and round a town or a camp.
const ALONG: f64 = 20.0;
const ABOUT: f64 = 250.0;
const SQUARE_METRES: f64 = 10_000.0;

/// Some forest: that stands, or that was cut.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Felling {
    /// Hectares of wooded ground.
    pub hectares: f64,
    /// Cubic metres of standing timber.
    pub timber: f64,
}

impl Felling {
    fn add(&mut self, other: Felling) {
        self.hectares += other.hectares;
        self.timber += other.timber;
    }

    /// What is left when some of it is gone.
    fn less(self, other: Felling) -> Felling {
        Felling { hectares: (self.hectares - other.hectares).max(0.0), timber: (self.timber - other.timber).max(0.0) }
    }
}

impl From<logistically_land::Cut> for Felling {
    fn from(cut: logistically_land::Cut) -> Self {
        Felling { hectares: cut.hectares, timber: cut.timber }
    }
}

/// Who cuts forest.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Feller {
    Logging,
    /// The simulated towns: the ground they grow over, and wood to burn and build with.
    Towns,
    /// Settlers clearing fields, over the whole country.
    Farms,
    Railway,
}

impl Feller {
    pub const ALL: [Feller; 4] = [Feller::Logging, Feller::Towns, Feller::Farms, Feller::Railway];

    pub fn name(self) -> &'static str {
        match self {
            Feller::Logging => "Logging camps",
            Feller::Towns => "Towns",
            Feller::Farms => "Farms",
            Feller::Railway => "The railway",
        }
    }
}

/// What has been cut for one town or camp.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
struct Account {
    /// The year `in_year` is of.
    year: i32,
    in_year: Felling,
    ever: Felling,
}

impl Account {
    fn add(&mut self, year: i32, cut: Felling) {
        if self.year != year {
            (self.year, self.in_year) = (year, Felling::default());
        }
        self.in_year.add(cut);
        self.ever.add(cut);
    }

    fn in_year(&self, year: i32) -> Felling {
        if self.year == year { self.in_year } else { Felling::default() }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
struct TownWoods {
    /// The households its open ground is enough for. It never falls.
    households: f64,
    /// Cubic metres of wood wanted and not yet cut. Below nothing if more was cut than
    /// wanted, for forest is cut a block at a time.
    owed: f64,
    cut: Account,
}

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
struct CampWoods {
    /// Cubic metres drawn and not yet felled; below nothing, felled and not yet drawn.
    owed: f64,
    /// What the railway has felled within its reach, which the forest at large still counts.
    railway: f64,
    cut: Account,
}

/// What people have done to the forest, as it is saved.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Woods {
    towns: BTreeMap<TownId, TownWoods>,
    /// By the site of the works, or of the one hoped for.
    camps: BTreeMap<SiteId, CampWoods>,
    /// What each of [`Feller::ALL`] cut in each year.
    years: BTreeMap<i32, [Felling; Feller::ALL.len()]>,
    /// What the sleepers hewn along the line are worth that have not gone into track yet.
    sleepers: Money,
}

impl Woods {
    fn note(&mut self, year: i32, who: Feller, cut: Felling) {
        if cut != Felling::default() {
            self.years.entry(year).or_default()[who as usize].add(cut);
        }
    }
}

/// What nature grew in a cell of the holdings, as far as clearing it goes.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Wild {
    canopy: f32,
    /// Cubic metres to the hectare.
    timber: f32,
    /// The years it takes to clear about two thirds of a farm, and the share that ever is.
    years: f32,
    most: f32,
}

/// One less the upward part of the normal of ground with this rise over run.
fn steepness(slope: f32) -> f32 {
    1.0 - 1.0 / (1.0 + slope * slope).sqrt()
}

/// What stands at a place now; None in water.
fn standing_at(land: &World, at: DVec2) -> Option<Standing> {
    let ground = &land.terrain;
    let height = ground.untouched_height_at(at.x, at.y);
    if height <= logistically_core::SEA_LEVEL || ground.water_over(at.x, at.y, height).is_some() {
        return None;
    }
    Some(land.cover.woodland().stand_at(at.x, at.y, height, steepness(slope_at(ground, at))))
}

/// Rise over run of the ground as nature left it.
fn slope_at(ground: &Terrain, at: DVec2) -> f32 {
    const APART: f64 = 20.0;
    let h = |x: f64, z: f64| ground.untouched_height_at(at.x + x, at.y + z);
    let run = 2.0 * APART as f32;
    ((h(APART, 0.0) - h(-APART, 0.0)) / run).hypot((h(0.0, APART) - h(0.0, -APART)) / run)
}

/// The forest within so many metres of a place, by looking every `step` metres.
fn forest_about(land: &World, around: DVec2, radius: f64, step: f64) -> Felling {
    let wooded = land.cover.rules().regrowth.wooded;
    let n = (radius / step).ceil() as i32;
    let each = step * step / SQUARE_METRES;
    let mut found = Felling::default();
    for offset in (-n..=n).flat_map(|z| (-n..=n).map(move |x| DVec2::new(f64::from(x), f64::from(z)) * step)) {
        if offset.length() > radius {
            continue;
        }
        if let Some(stand) = standing_at(land, around + offset).filter(|s| s.canopy >= wooded) {
            found.add(Felling { hectares: each, timber: each * f64::from(stand.timber) });
        }
    }
    found
}

impl Country {
    /// What nature grew in each cell of the holdings that can be farmed, in their order.
    /// Nothing where there is no forest.
    pub(super) fn look_at_the_wild(&self) -> Vec<Wild> {
        let woodland = self.cover.woodland();
        if woodland.forest().is_none() {
            return Vec::new();
        }
        let rules = &self.rules.woods;
        let tilth = self.holdings.tilth();
        let look = |n: usize| {
            if tilth.cells[n].most <= 0.0 {
                return Wild::default();
            }
            let at = tilth.centre(n);
            let height = self.ground.untouched_height_at(at.x, at.y);
            let stand = woodland.natural_on(at.x, at.y, height, steepness(slope_at(&self.ground, at)));
            let mixed = |of: &dyn Fn(Biome) -> f64| Biome::ALL.iter().zip(stand.mix).map(|(b, share)| of(*b) * f64::from(share)).sum::<f64>() as f32;
            Wild {
                canopy: stand.canopy,
                timber: stand.timber,
                years: mixed(&|b| rules.clearing(b).0),
                most: mixed(&|b| rules.clearing(b).1),
            }
        };
        (0..tilth.cells.len()).map(look).collect()
    }

    /// The share of each cell of the holdings that is cleared, on the first day of the
    /// country's year. It rises in steps, so that only cells that have changed enough to see
    /// are changed at all.
    pub(super) fn cleared(&self) -> Vec<f32> {
        let step = self.rules.woods.cleared_step;
        let tilth = self.holdings.tilth();
        let share = |(tilled, wild): (&logistically_region::holdings::Tilled, &Wild)| {
            let years = f64::from(tilled.years);
            let done = if wild.years > 0.0 { 1.0 - (-years / f64::from(wild.years)).exp() } else { 1.0 };
            let share = f64::from(tilled.taken) * f64::from(wild.most) * done;
            ((share / step).round() * step) as f32
        };
        tilth.cells.iter().zip(&self.wild).map(share).collect()
    }

    /// That as the land wants it.
    fn fields(&self, cleared: Vec<f32>) -> Option<SettledGrid> {
        let tilth = self.holdings.tilth();
        SettledGrid::new(DVec2::splat(-tilth.half), tilth.cell, tilth.side, cleared)
    }

    /// What farms have cut as the share cleared went from one to another.
    fn cut_by_farms(&self, before: &[f32], after: &[f32], wooded: f32) -> Felling {
        let cell = self.holdings.tilth().cell;
        let each = cell * cell / SQUARE_METRES;
        let mut cut = Felling::default();
        for ((was, is), wild) in before.iter().zip(after).zip(&self.wild) {
            let hectares = f64::from(is - was) * each;
            if hectares > 0.0 && wild.canopy >= wooded {
                cut.add(Felling { hectares, timber: hectares * f64::from(wild.timber) });
            }
        }
        cut
    }
}

/// Metres to the edge of the ground so many households keep open.
fn town_radius(r: &WoodsRules, households: f64) -> f64 {
    ((r.town_hectares.0 + r.town_hectares.1 * households) * SQUARE_METRES / PI).sqrt()
}

fn middle_of(town: &Town) -> DVec2 {
    DVec2::new(town.centre().x, town.centre().z)
}

/// Farms, towns and works.
impl Simulation {
    /// Whether the forest here is one that people cut into: see this module.
    fn has_forest(&self) -> bool {
        self.is_in_country() && self.country.is_some()
    }

    fn year_now(&self) -> i32 {
        self.calendar().date(self.now()).year
    }

    fn note_cut(&mut self, who: Feller, cut: Felling) {
        let year = self.year_now();
        self.woods.note(year, who, cut);
    }

    /// Opens all the ground that people keep open: on the first day, and again when a game
    /// has been loaded, for it is not saved.
    pub(crate) fn open_settled_land(&mut self) {
        if !self.has_forest() {
            return;
        }
        self.land.cover.set_year(self.year_now());
        let fields = self.country().and_then(|c| c.fields(c.cleared()));
        self.land.cover.set_settled(fields);
        self.open_ground();
    }

    /// Opens the ground of every town, works and terminal there is. It goes only by what is
    /// saved, so that a loaded game has the same; it must be called whenever one is added or
    /// a town's ground is widened.
    pub(crate) fn open_ground(&mut self) {
        if !self.has_forest() {
            return;
        }
        let r = &self.rules.country.woods;
        let mut discs = Vec::new();
        let town = |middle, households| Opening { middle, radius: town_radius(r, households), cleared: r.town_cleared };
        for town_now in self.towns.towns() {
            let fresh = TownWoods { households: self.roofs(town_now), ..TownWoods::default() };
            let known = self.woods.towns.entry(town_now.id).or_insert(fresh);
            discs.push(town(middle_of(town_now), known.households));
        }
        // The rest of the country's settlements, as they were founded.
        let places = self.country.iter().flat_map(|c| &c.places);
        for place in places.filter(|p| self.towns.town(p.id).is_none()) {
            discs.push(town(place.settlement.at, place.settlement.people / HOUSEHOLD_SIZE));
        }
        for venture in self.ventures.iter().filter(|v| v.works.is_some()) {
            let middle = self.sites[venture.site.index()].at;
            discs.push(Opening { middle, radius: r.works_radius, cleared: 1.0 });
        }
        for station in &self.stations {
            discs.push(Opening { middle: station.at, radius: r.terminal_radius, cleared: 1.0 });
        }
        if self.land.cover.openings() != discs {
            self.land.cover.set_openings(discs);
        }
    }

    /// The households a town has or, if its houses were built ahead of them, has room for.
    fn roofs(&self, town: &Town) -> f64 {
        if town.housed_for().is_none() {
            return town.households;
        }
        let homes = self.towns.plots_of(town.id).filter_map(|p| p.building).map(|b| b.kind.households()).sum::<f64>();
        town.households.max(homes)
    }

    /// How cold the winter is at a place, from 0 where nobody heats a house to 1.
    fn cold(&self, at: DVec2) -> f64 {
        let (mild, hard) = self.rules.country.woods.winter;
        let Some(forest) = self.land.cover.forest() else { return 0.0 };
        let coldest = forest.growing(at.x, at.y, self.land.terrain.untouched_height_at(at.x, at.y)).coldest;
        ((mild - f64::from(coldest)) / (mild - hard)).clamp(0.0, 1.0)
    }

    /// The towns' month: those that have grown take more ground, and all of them cut wood.
    pub(crate) fn woods_new_month(&mut self) {
        if !self.has_forest() {
            return;
        }
        let r = self.rules.country.woods.clone();
        let towns: Vec<(TownId, DVec2, f64)> =
            self.towns.towns().filter(|t| !t.abandoned).map(|t| (t.id, middle_of(t), self.roofs(t))).collect();

        let mut widened = Vec::new();
        for &(id, at, households) in &towns {
            let Some(known) = self.woods.towns.get_mut(&id) else { continue };
            if households < known.households * (1.0 + r.town_step) + 1.0 {
                continue;
            }
            // Looked at as far as the ragged edge can reach.
            let radius = 1.5 * town_radius(&r, households);
            known.owed += r.wood_to_build * (households - known.households);
            known.households = households;
            widened.push((id, at, radius, forest_about(&self.land, at, radius, BLOCK)));
        }
        if !widened.is_empty() {
            self.open_ground();
        }
        for (id, at, radius, before) in widened {
            let cut = before.less(forest_about(&self.land, at, radius, BLOCK));
            self.cut_for_town(id, cut);
        }

        let year = self.year_now();
        for (id, at, households) in towns {
            let a_year = r.wood_to_burn.0 + r.wood_to_burn.1 * self.cold(at);
            let Some(known) = self.woods.towns.get_mut(&id) else { continue };
            known.owed += households * a_year / 12.0;
            if known.owed <= 0.0 {
                continue;
            }
            let cut = self.land.cover.fell(&self.land.terrain, at, r.town_reach, Want::Timber(known.owed), year, false);
            // What cannot be had within reach is bought from further off, or gone without.
            known.owed = (known.owed - cut.timber).min(0.0);
            self.cut_for_town(id, cut.into());
        }
        self.sync_camps();
    }

    fn cut_for_town(&mut self, town: TownId, cut: Felling) {
        let year = self.year_now();
        if let Some(known) = self.woods.towns.get_mut(&town) {
            known.cut.add(year, cut);
        }
        self.woods.note(year, Feller::Towns, cut);
    }

    /// Tells the forest of a new year, and opens what the farms have cleared over the last.
    /// `before` is what was cleared a year ago.
    pub(super) fn woods_new_year(&mut self, year: i32, before: &[f32]) {
        self.land.cover.set_year(year);
        let Some(country) = self.country.as_deref() else { return };
        let after = country.cleared();
        if after != before {
            let cut = country.cut_by_farms(before, &after, self.land.cover.rules().regrowth.wooded);
            let fields = country.fields(after);
            self.woods.note(year - 1, Feller::Farms, cut);
            self.land.cover.set_settled(fields);
        }
        self.sync_camps();
    }
}

/// Logging camps.
impl Simulation {
    /// Whether there is timber enough within a camp's reach of a place, and no other camp to
    /// share it with.
    pub(crate) fn timber_for_a_camp(&self, at: DVec2) -> bool {
        let r = &self.rules.country.woods;
        let camps = self.ventures.iter().filter(|v| v.kind.works == LOGGING.works);
        camps.into_iter().all(|v| self.site_at(v.site).distance(at) >= r.camps_apart)
            && self.land.cover.timber_within(&self.land.terrain, at, r.camp_reach) >= r.camp_timber
    }

    /// The deposit a new works would have at a place: in a country, the forest that stands
    /// there if it is forest that is wanted. Otherwise it is drawn by lot.
    pub(crate) fn deposit_at(&mut self, kind: &DepositKind, at: DVec2) -> Deposit {
        if self.has_forest() && kind.key == FOREST {
            let r = &self.rules.country.woods;
            let timber = self.land.cover.timber_within(&self.land.terrain, at, r.camp_reach);
            let about = forest_about(&self.land, at, r.camp_reach, ABOUT);
            let each = about.timber / about.hectares.max(1.0);
            let grade = (each / r.usual_timber).powf(r.grade_by_timber).clamp(r.grade.0, r.grade.1);
            if let Ok(deposit) = Deposit::measured(kind, timber, grade) {
                return deposit;
            }
        }
        Deposit::generate(kind, &mut self.rng)
    }

    /// Whether a venture works a forest that stands, or would.
    fn is_camp(&self, v: usize) -> bool {
        let venture = &self.ventures[v];
        let deposit = venture.works.as_ref().map_or(venture.deposit.as_ref(), |w| w.deposit());
        deposit.and_then(|d| self.industry.deposit_kind(d.kind)).is_some_and(|k| k.key == FOREST)
    }

    fn camps(&self) -> Vec<usize> {
        if !self.has_forest() {
            return Vec::new();
        }
        (0..self.ventures.len()).filter(|v| self.is_camp(*v)).collect()
    }

    /// Fells what a camp has drawn on its deposit, the nearest first.
    pub(crate) fn fell_for_camp(&mut self, v: usize, drawn: f64) {
        if drawn <= 0.0 || !self.has_forest() || !self.is_camp(v) {
            return;
        }
        let (site, year) = (self.ventures[v].site, self.year_now());
        let (at, reach) = (self.site_at(site), self.rules.country.woods.camp_reach);
        let camp = self.woods.camps.entry(site).or_default();
        camp.owed += drawn;
        if camp.owed <= 0.0 {
            return;
        }
        let cut = self.land.cover.fell(&self.land.terrain, at, reach, Want::Timber(camp.owed), year, false);
        camp.owed -= cut.timber;
        camp.cut.add(year, cut.into());
        self.woods.note(year, Feller::Logging, cut.into());
    }

    /// Sets what is left in the deposit of every camp to the timber that stands within its
    /// reach, with what it has felled and not yet drawn, and less what is gone from there
    /// without the forest at large knowing of it. Between one call and the next a deposit
    /// goes down by what is drawn, which is what is felled; this brings in what has grown
    /// back and what others have cut. The deposit itself does not grow.
    pub(crate) fn sync_camps(&mut self) {
        let reach = self.rules.country.woods.camp_reach;
        for v in self.camps() {
            let at = self.site_at(self.ventures[v].site);
            let stands = self.land.cover.timber_within(&self.land.terrain, at, reach);
            let camp = self.woods.camps.entry(self.ventures[v].site).or_default();
            // Once all that stood is gone, so is what the railway took of it.
            if stands <= 0.0 {
                (camp.railway, camp.owed) = (0.0, camp.owed.min(0.0));
            }
            let left = stands - camp.owed - camp.railway;
            let venture = &mut self.ventures[v];
            match &mut venture.works {
                Some(works) => works.measure_deposit(left),
                None => venture.deposit.iter_mut().for_each(|d| d.measure(left)),
            }
        }
    }
}

/// Forest in the way of a line.
struct Strip {
    felled: Felling,
    /// Metres of line.
    length: f64,
}

impl Strip {
    /// The sleepers that could be hewn from it for the line itself, and what that saves.
    fn sleepers(&self, r: &WoodsRules, land: &logistically_land::Rules) -> (f64, Money) {
        let sleepers = (self.felled.timber * r.hewn_share / r.sleeper_timber).min(self.length * land.sleepers_per_metre).floor();
        (sleepers, Money::dollars(sleepers * (land.sleeper_price - r.sleeper_hewing).max(0.0)))
    }
}

/// The railway.
impl Simulation {
    /// Counts what was felled for a piece of track that has just opened, and keeps the
    /// sleepers hewn from it for the company. Answers with words for the log, if there were any.
    pub(crate) fn railway_felled(&mut self, edge: EdgeId) -> Option<String> {
        if !self.has_forest() {
            return None;
        }
        let strip = self.strip_of(edge)?;
        let middle = {
            let segment = &self.land.track.edge(edge)?.segment;
            segment.point(segment.length / 2.0)
        };
        self.note_cut(Feller::Railway, strip.felled);
        let reach = self.rules.country.woods.camp_reach;
        for v in self.camps() {
            let site = self.ventures[v].site;
            if self.site_at(site).distance(middle) <= reach {
                self.woods.camps.entry(site).or_default().railway += strip.felled.timber;
            }
        }
        self.sync_camps();
        let (sleepers, worth) = strip.sleepers(&self.rules.country.woods, &self.land.rules);
        if worth <= Money::ZERO {
            return None;
        }
        self.woods.sleepers += worth;
        Some(format!("{sleepers:.0} sleepers were hewn from the trees in its way, which saves {worth} on track."))
    }

    /// Takes the sleepers hewn so far off what track has cost since the land crate's spending
    /// was last squared with the ledger, which must be done next.
    pub(crate) fn lay_hewn_sleepers(&mut self) {
        let spent = self.land_funds - self.land.company.funds;
        let laid = self.woods.sleepers.min(spent.max(Money::ZERO));
        self.woods.sleepers -= laid;
        self.land.company.funds += laid;
    }

    fn strip_of(&self, id: EdgeId) -> Option<Strip> {
        let edge = self.land.track.edge(id)?;
        let (length, half) = (edge.segment.length, self.land.rules.right_of_way);
        // Beside track that is there already the trees are gone.
        let others: Vec<_> = self.land.track.edges().filter(|(other, e)| *other != id && e.is_open()).map(|(_, e)| e.segment).collect();
        let steps = (length / ALONG).ceil().max(1.0) as usize;
        let step = length / steps as f64;
        let mut felled = Felling::default();
        for s in (0..steps).map(|i| (i as f64 + 0.5) * step) {
            let at = edge.segment.point(s);
            let bored = edge.structures.iter().any(|st| st.kind == StructureKind::Tunnel && st.covers(s, length));
            let beside = || others.iter().any(|o| o.point(o.project(at).0.clamp(0.0, o.length)).distance(at) < half);
            if bored || beside() {
                continue;
            }
            if let Some(stand) = standing_at(&self.land, at).filter(|s| s.canopy >= self.land.cover.rules().regrowth.wooded) {
                let hectares = 2.0 * half * step / SQUARE_METRES;
                felled.add(Felling { hectares, timber: hectares * f64::from(stand.timber) });
            }
        }
        Some(Strip { felled, length })
    }
}

/// What grows on some ground, by what it is to clear.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Growth {
    /// Forest nobody has cut, with big trees or many.
    HeavyTimber,
    LightTimber,
    /// Saplings and young trees where forest was cut.
    SecondGrowth,
    /// Stumps.
    CutOver,
    /// Brush and small trees not worth cutting for timber.
    Scrub,
    /// Fields, streets, grass, marsh or bare ground.
    Open,
}

impl Growth {
    pub const ALL: [Growth; 6] =
        [Growth::HeavyTimber, Growth::LightTimber, Growth::SecondGrowth, Growth::CutOver, Growth::Scrub, Growth::Open];

    pub fn name(self) -> &'static str {
        match self {
            Growth::HeavyTimber => "Heavy timber",
            Growth::LightTimber => "Light timber",
            Growth::SecondGrowth => "Second growth",
            Growth::CutOver => "Stumps",
            Growth::Scrub => "Scrub",
            Growth::Open => "Open ground",
        }
    }

    fn of(stand: &Standing, r: &WoodsRules, wooded: f32) -> Growth {
        match stand.state {
            StandState::Open => Growth::Open,
            StandState::Stumps { .. } => Growth::CutOver,
            StandState::Saplings { .. } | StandState::SecondGrowth { .. } => Growth::SecondGrowth,
            StandState::Wild if stand.timber >= r.heavy_timber => Growth::HeavyTimber,
            StandState::Wild if stand.timber >= r.light_timber => Growth::LightTimber,
            StandState::Wild if stand.canopy >= wooded => Growth::Scrub,
            StandState::Wild => Growth::Open,
        }
    }
}

/// A stretch of a line through one kind of country.
#[derive(Clone, PartialEq, Debug)]
pub struct WoodsStretchView {
    /// Metres along the line.
    pub from: f64,
    pub to: f64,
    pub growth: Growth,
    pub biome: Biome,
}

/// How much of one kind of country a line crosses.
#[derive(Clone, PartialEq, Debug)]
pub struct WoodsKindView {
    pub growth: Growth,
    /// What nature grew there. [`Biome::name`] has its name.
    pub biome: Biome,
    pub hectares: f64,
    /// Cubic metres standing on them.
    pub timber: f64,
}

impl WoodsKindView {
    /// "Heavy timber, northern mixed forest".
    pub fn name(&self) -> String {
        format!("{}, {}", self.growth.name(), self.biome.name().to_lowercase())
    }
}

/// The country a line crosses, by what must be cleared from it.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct LineWoodsView {
    /// From end to end, water left out.
    pub stretches: Vec<WoodsStretchView>,
    /// The hardest to clear first, and of each the most first.
    pub kinds: Vec<WoodsKindView>,
    /// All the forest there is to fell.
    pub forest: Felling,
    /// Sleepers that could be hewn from it, no more than the line needs, and what they save
    /// the company on whatever track it builds next as each piece opens. No estimate of the
    /// land crate's counts it.
    pub sleepers: f64,
    pub sleepers_worth: Money,
}

/// A town or a logging camp, and the forest within its reach.
#[derive(Clone, PartialEq, Debug)]
pub struct WoodsPlaceView {
    /// The works, or the town's market.
    pub site: SiteId,
    /// None for a camp.
    pub town: Option<TownId>,
    pub name: String,
    pub at: DVec2,
    /// Metres from there that wood is fetched.
    pub reach: f64,
    /// What stands within that now, in round figures.
    pub standing: Felling,
    pub cut_this_year: Felling,
    pub cut_ever: Felling,
}

/// What one year took from the forest.
#[derive(Clone, PartialEq, Debug)]
pub struct WoodsYearView {
    pub year: i32,
    /// In the order of [`Feller::ALL`]. What farms clear is counted when the year is out.
    pub by: Vec<(Feller, Felling)>,
}

/// The state of the forest, for a report.
#[derive(Clone, PartialEq, Debug)]
pub struct WoodsView {
    pub year: i32,
    /// The camps, then the towns, each in the order they came.
    pub places: Vec<WoodsPlaceView>,
    /// Every year in which something was cut, the first first, and all of them together.
    pub years: Vec<WoodsYearView>,
    pub ever: Vec<(Feller, Felling)>,
}

/// Asking about it.
impl Simulation {
    /// What grows along a line, over a strip of the width given or the one the railway
    /// clears. The points should follow the line closely. It answers in a bare game too, of
    /// its scattered woods, which yield no sleepers.
    pub fn woods_along(&self, line: &[DVec2], width: Option<f64>) -> LineWoodsView {
        let r = &self.rules.country.woods;
        let width = width.unwrap_or(2.0 * self.land.rules.right_of_way);
        let wooded = self.land.cover.rules().regrowth.wooded;
        let mut view = LineWoodsView::default();
        let mut kinds: BTreeMap<(Growth, Biome), Felling> = BTreeMap::new();
        let mut gone = 0.0;
        for leg in line.windows(2) {
            let length = leg[0].distance(leg[1]);
            let steps = (length / ALONG).ceil() as usize;
            for i in 0..steps {
                let step = length / steps as f64;
                let from = gone + step * i as f64;
                let at = leg[0].lerp(leg[1], (i as f64 + 0.5) / steps as f64);
                let Some(stand) = standing_at(&self.land, at) else { continue };
                let (growth, biome) = (Growth::of(&stand, r, wooded), stand.natural.biome);
                let hectares = step * width / SQUARE_METRES;
                let here = Felling { hectares, timber: hectares * f64::from(stand.timber) };
                kinds.entry((growth, biome)).or_default().add(here);
                if stand.canopy >= wooded {
                    view.forest.add(here);
                }
                match view.stretches.last_mut() {
                    Some(last) if (last.growth, last.biome) == (growth, biome) && from - last.to < 0.01 => last.to = from + step,
                    _ => view.stretches.push(WoodsStretchView { from, to: from + step, growth, biome }),
                }
            }
            gone += length;
        }
        let kind = |((growth, biome), f): ((Growth, Biome), Felling)| WoodsKindView { growth, biome, hectares: f.hectares, timber: f.timber };
        view.kinds = kinds.into_iter().map(kind).collect();
        view.kinds.sort_by(|a, b| a.growth.cmp(&b.growth).then(b.hectares.total_cmp(&a.hectares)));
        if self.has_forest() {
            (view.sleepers, view.sleepers_worth) = Strip { felled: view.forest, length: gone }.sleepers(r, &self.land.rules);
        }
        view
    }

    /// The forest within reach of every town and camp, and who has cut what. None in a bare
    /// game, or until the country is there. It takes some tenths of a second: ask when a
    /// report opens, not every frame.
    pub fn woods_view(&self) -> Option<WoodsView> {
        if !self.has_forest() {
            return None;
        }
        let (r, year) = (&self.rules.country.woods, self.year_now());
        let place = |site: SiteId, town, at, reach, cut: Account| WoodsPlaceView {
            site,
            town,
            name: self.site(site).name.clone(),
            at,
            reach,
            standing: forest_about(&self.land, at, reach, ABOUT),
            cut_this_year: cut.in_year(year),
            cut_ever: cut.ever,
        };
        let camps = self.camps().into_iter().map(|v| {
            let site = self.ventures[v].site;
            place(site, None, self.site_at(site), r.camp_reach, self.woods.camps.get(&site).map_or_else(Account::default, |c| c.cut))
        });
        let mut told = BTreeSet::new();
        let markets = self.sites.iter().enumerate().filter_map(|(i, s)| match s.kind {
            SiteKind::Market(town) if told.insert(town) => Some((SiteId(i as u32), town)),
            _ => None,
        });
        let towns = markets.filter_map(|(site, id)| {
            let town = self.towns.town(id).filter(|t| !t.abandoned)?;
            let cut = self.woods.towns.get(&id).map_or_else(Account::default, |t| t.cut);
            Some(place(site, Some(id), middle_of(town), r.town_reach, cut))
        });
        let places = camps.chain(towns).collect();
        let by = |cut: &[Felling; Feller::ALL.len()]| Feller::ALL.into_iter().zip(*cut).collect::<Vec<_>>();
        let mut ever = [Felling::default(); Feller::ALL.len()];
        for year in self.woods.years.values() {
            ever.iter_mut().zip(year).for_each(|(sum, cut)| sum.add(*cut));
        }
        let years = self.woods.years.iter().map(|(year, cut)| WoodsYearView { year: *year, by: by(cut) }).collect();
        Some(WoodsView { year, places, years, ever: by(&ever) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Commission, Grain};
    use logistically_core::Span;

    fn game() -> Simulation {
        Simulation::in_country(Commission::of(1870, 1870, Grain::Preview).groundwork(&mut |_| {}), &mut |_| {}).unwrap()
    }

    fn loaded(sim: &Simulation) -> Simulation {
        let mut file = Vec::new();
        sim.save(&mut file).unwrap();
        let mut again = Simulation::load(&mut &file[..]).unwrap();
        again.survey_country(&mut |_| {}).unwrap();
        again
    }

    fn stands_within(sim: &Simulation, at: DVec2, reach: f64) -> f64 {
        sim.land.cover.timber_within(&sim.land.terrain, at, reach)
    }

    fn left_in(sim: &Simulation, v: usize) -> f64 {
        let venture = &sim.ventures[v];
        venture.works.as_ref().map_or(venture.deposit.as_ref(), |w| w.deposit()).and_then(|d| d.remaining()).unwrap()
    }

    /// Runs a camp's works for so many days with all its hands, carrying off what it makes.
    /// Gives the timber it drew.
    fn work(sim: &mut Simulation, v: usize, days: i64) -> f64 {
        let start = sim.ventures[v].works.as_ref().unwrap().clock();
        let mut drawn = 0.0;
        for day in 1..=days {
            let works = sim.ventures[v].works.as_mut().unwrap();
            let report = works.advance(start + Span::days(day), 1.0, &mut sim.stocks).unwrap();
            for (_, stock) in works.outputs() {
                let made = sim.stocks.get(stock).quantity;
                sim.stocks.take(stock, made);
            }
            sim.fell_for_camp(v, report.drawn);
            drawn += report.drawn;
        }
        drawn
    }

    #[test]
    fn people_open_the_land_they_settle_and_camps_stand_in_timber() {
        let sim = game();
        let cover = &sim.land.cover;
        assert_eq!(cover.year(), 1870);

        // Towns and the terminals' like are open; the wild is not.
        let open_at = |at: DVec2| cover.woodland().share_open(at.x, at.y);
        for town in sim.towns.towns() {
            assert!(open_at(middle_of(town)) > 0.9, "{}: {}", town.name, open_at(middle_of(town)));
        }
        let country = sim.country().unwrap();
        let (tilth, cleared) = (country.holdings.tilth(), country.cleared());
        let (mut fields, mut wild) = (0, 0);
        for (n, tilled) in tilth.cells.iter().enumerate().filter(|(_, t)| t.most > 0.0) {
            assert!(cleared[n] <= tilled.taken + 0.011, "{} cleared of {tilled:?}", cleared[n]);
            if tilled.taken == 0.0 {
                assert_eq!(cleared[n], 0.0);
                wild += 1;
            } else if cleared[n] > 0.0 {
                fields += 1;
            }
        }
        assert!(fields > 20 && wild > 1_000, "{fields} with fields, {wild} wild");

        // Every camp has its timber, and its deposit is what stands.
        let r = &sim.rules.country.woods;
        let camps = sim.camps();
        assert!(!camps.is_empty());
        for v in camps {
            let stands = stands_within(&sim, sim.site_at(sim.ventures[v].site), r.camp_reach);
            assert!(stands >= r.camp_timber, "{stands}");
            assert!((left_in(&sim, v) - stands).abs() < 1.0, "{} of {stands}", left_in(&sim, v));
        }
        // Where nothing worth felling grows, nobody would put one.
        let open = (0..tilth.cells.len()).filter(|n| tilth.cells[*n].most > 0.0 && country.wild[*n].timber < 1.0).map(|n| tilth.centre(n));
        let treeless: Vec<DVec2> = open.filter(|at| stands_within(&sim, *at, r.camp_reach) <= 0.0).take(3).collect();
        assert!(!treeless.is_empty() && treeless.iter().all(|at| !sim.timber_for_a_camp(*at)));

        // A line is described from end to end, and the report knows every camp.
        let home = sim.land.home;
        let line = [home, home + DVec2::new(6_000.0, 2_000.0)];
        let woods = sim.woods_along(&line, None);
        let area: f64 = woods.kinds.iter().map(|k| k.hectares).sum();
        let along: f64 = woods.stretches.iter().map(|s| s.to - s.from).sum();
        assert!((area - along * 2.0 * sim.land.rules.right_of_way / SQUARE_METRES).abs() < 0.01, "{area} of {along} m");
        assert!(woods.kinds.iter().all(|k| k.hectares > 0.0 && !k.name().is_empty()));
        let view = sim.woods_view().unwrap();
        assert_eq!(view.places.iter().filter(|p| p.town.is_none()).count(), sim.camps().len());
        assert!(view.years.is_empty(), "nothing has been cut yet: {:?}", view.years);
    }

    #[test]
    fn logging_fells_what_is_drawn_the_nearest_first_until_nothing_is_left() {
        let mut sim = game();
        let v = sim.camps()[0];
        let at = sim.site_at(sim.ventures[v].site);
        let reach = sim.rules.country.woods.camp_reach;
        let now = sim.now();
        sim.build_works(v, now);
        assert!(sim.ventures[v].works.is_some());
        let before = stands_within(&sim, at, reach);
        assert!((left_in(&sim, v) - before).abs() < 1.0);

        let drawn = work(&mut sim, v, 365);
        let camp = sim.woods.camps[&sim.ventures[v].site];
        assert!(drawn > 10_000.0, "{drawn}");
        // It fells a block at a time, so a little more than it has drawn.
        assert!(camp.owed <= 0.0 && camp.owed > -1_000.0, "{camp:?}");
        assert!((camp.cut.ever.timber + camp.owed - drawn).abs() < 1.0, "{camp:?} for {drawn}");
        let after = stands_within(&sim, at, reach);
        assert!((before - after - camp.cut.ever.timber).abs() < 1.0, "{before} to {after}, {camp:?}");
        assert!((left_in(&sim, v) - (before - drawn)).abs() < 1.0);
        let known = left_in(&sim, v);
        sim.sync_camps();
        assert!((left_in(&sim, v) - known).abs() < 1.0, "looking again finds no more and no less");
        assert_eq!(sim.woods.years[&1870][Feller::Logging as usize], camp.cut.ever);

        // Nearest first: round the camp it is stumps, and far off nothing is touched.
        assert!(stands_within(&sim, at, 300.0) < 1.0);
        let far = (camp.cut.ever.hectares * SQUARE_METRES / PI).sqrt();
        assert!(far < 0.6 * reach, "{far}");

        // What others cut within its reach is gone from the deposit too.
        let edge = at + DVec2::new(3_500.0, 0.0);
        let taken = sim.land.cover.fell(&sim.land.terrain, edge, 1_000.0, Want::Timber(5_000.0), 1870, false).timber;
        sim.sync_camps();
        assert!(taken > 0.0 && (known - left_in(&sim, v) - taken).abs() < 1.0);

        // Bare to the edge of its reach, it is worked out.
        sim.land.cover.fell(&sim.land.terrain, at, reach, Want::Timber(f64::MAX), 1870, false);
        sim.sync_camps();
        let lying = -sim.woods.camps[&sim.ventures[v].site].owed;
        let more = work(&mut sim, v, 30);
        assert!((more - lying).abs() < 1.0, "only what was felled and not yet drawn, {lying}: {more}");
        assert!(sim.ventures[v].works.as_ref().unwrap().deposit().unwrap().is_exhausted());

        // It has not grown back after ten years, and after sixty some of it has.
        sim.land.cover.set_year(1880);
        sim.sync_camps();
        let soon = left_in(&sim, v);
        sim.land.cover.set_year(1930);
        sim.sync_camps();
        assert!(soon < 0.1 * before && left_in(&sim, v) > soon, "{soon}, then {}", left_in(&sim, v));
    }

    #[test]
    fn a_loaded_game_has_the_same_forest_and_a_new_year_reaches_it() {
        let mut sim = game();
        let v = sim.camps()[0];
        let now = sim.now();
        sim.build_works(v, now);
        sim.fell_for_camp(v, 5_000.0);
        let grown = sim.towns.towns().next().unwrap().id;
        let known = sim.woods.towns.get_mut(&grown).unwrap();
        known.households *= 0.6;
        sim.open_ground();
        let small = sim.woods.towns[&grown].households;
        for month in 1..=11 {
            sim.woods_new_month();
            assert!(sim.woods.towns[&grown].households > small, "month {month}");
        }
        assert!(sim.woods.towns.values().all(|t| t.cut.ever.timber > 0.0 || t.owed <= 0.0));
        assert!(sim.woods.years[&1870][Feller::Towns as usize].timber > 0.0);

        let same = |a: &Simulation, b: &Simulation| {
            let (x, y) = (&a.land.cover, &b.land.cover);
            assert_eq!(x.year(), y.year());
            assert_eq!(x.openings(), y.openings());
            assert!(x.settled() == y.settled(), "the same fields");
            assert_eq!(a.woods_view(), b.woods_view());
            assert_eq!(a.digest(), b.digest());
            let at = a.site_at(a.ventures[v].site);
            assert_eq!(stands_within(a, at, 5_000.0), stands_within(b, at, 5_000.0));
        };
        let mut again = loaded(&sim);
        same(&sim, &again);

        // Both go on to the next year, and on to one some way off.
        let before = sim.land.cover.settled().cloned();
        for year in [1871, 1885] {
            sim.country_new_year(year);
            again.country_new_year(year);
            assert_eq!(sim.land.cover.year(), year);
        }
        assert!(sim.land.cover.settled().cloned() != before, "more has been cleared");
        assert!(sim.woods.years[&1884][Feller::Farms as usize].hectares > 0.0);
        assert!(sim.land.cover.settled() == again.land.cover.settled());
        assert_eq!(sim.digest(), again.digest());
    }

    #[test]
    fn a_bare_game_has_no_forest_to_account_for() {
        let mut sim = Simulation::new(1870, 1870);
        let revision = sim.land.cover.revision();
        let deposits: Vec<_> = sim.ventures.iter().map(|v| v.deposit.clone()).collect();
        sim.open_settled_land();
        sim.woods_new_month();
        sim.sync_camps();
        sim.fell_for_camp(0, 1_000.0);
        assert_eq!(sim.land.cover.revision(), revision);
        assert!(sim.land.cover.openings().is_empty() && sim.land.cover.settled().is_none() && sim.land.cover.forest().is_none());
        assert_eq!(deposits, sim.ventures.iter().map(|v| v.deposit.clone()).collect::<Vec<_>>());
        assert!(sim.woods_view().is_none() && sim.woods.years.is_empty() && sim.woods.camps.is_empty() && sim.woods.towns.is_empty());
        let home = sim.land.home;
        let along = sim.woods_along(&[home, home + DVec2::new(2_000.0, 0.0)], None);
        assert_eq!((along.sleepers, along.sleepers_worth), (0.0, Money::ZERO));
    }
}
