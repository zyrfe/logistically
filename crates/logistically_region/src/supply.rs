//! Water as a resource: what each river, lake and well can give in each month, who draws
//! on it, and what each of them gets.
//!
//! [`Supply`] keeps the draws and shares the water out between them. It does not know who
//! asks: a town, a works and a water tank beside the line are all a [`Draw`]. It gives
//! distances, lifts and power, never prices.
//!
//! How it is shared:
//!
//! - **Upstream takes first.** A draw takes its water out of the river, and what it does
//!   not put back is missing from every place below, through tributaries and lakes to the
//!   sea. Law and money do not come into it.
//! - **At one place, by [`Priority`].** Draws within [`Rules::same_place`] of each other on
//!   a river, all those on one lake, and all the wells in one square of the survey, share
//!   what is there: people first, then locomotives, then works. Within one priority each
//!   gets the same share of what it wants.
//! - **A river gives only part of its flow**, so a dry month gives nothing. **A lake**
//!   gives the same every month, as far as it holds enough to carry the wet months over
//!   to the dry. **A well** gives the same every month, from the rain that sinks around
//!   it. **Salt water** gives nothing.
//!
//! Wells do not make the rivers near them any smaller.
use crate::hydrology::{Body, Hydrology, LakeId, LakeKind, Mouth, Rise, RiverId};
use crate::waters::ByMonth;
use glam::DVec2;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Cubic metres a day in one cubic metre a second.
pub const DAILY: f32 = 86_400.0;
const DAYS_IN_YEAR: f32 = 365.25;

/// Every tunable figure of the supply. All are judgement unless marked.
#[derive(Clone, PartialEq, Debug)]
pub struct Rules {
    /// Share of the flow reaching a place on a river that may be taken there.
    pub river_share: f32,
    /// Share of what leaves a lake in a year that may be taken from it instead.
    pub lake_share: f32,
    /// Metres a lake may be drawn down to carry it through a dry season.
    pub drawdown: f64,
    /// Share of the water that sinks into the ground that wells can bring up again.
    pub well_share: f32,
    /// Square metres of ground that one place's wells gather from.
    pub well_ground: f64,
    /// Metres down to the water in a well where a great deal of rain sinks in, and where
    /// hardly any does.
    pub well_depth: (f32, f32),
    /// Millimetres a year sinking in at which wells are about half as deep as the deepest.
    pub well_plenty: f32,
    /// Draws within this many metres of each other along a river are at one place.
    pub same_place: f64,
    /// Metres of head lost to friction for each metre of pipe. Four in a thousand is an
    /// ordinary design figure for a water main.
    pub friction: f64,
    /// Share of a pumping engine's work that lifts water: engine, pump and slip.
    pub pump_efficiency: f64,
    /// When sources that meet the need alike are compared, a metre of lift counts as much
    /// as this many metres of distance.
    pub lift_worth: f64,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules {
            river_share: 0.3,
            lake_share: 0.5,
            drawdown: 1.0,
            well_share: 0.5,
            well_ground: 3.0e6,
            well_depth: (5.0, 60.0),
            well_plenty: 40.0,
            same_place: 500.0,
            friction: 0.004,
            pump_efficiency: 0.6,
            lift_worth: 100.0,
        }
    }
}

impl Rules {
    /// Cubic metres a day that one place's wells give all year, where so many millimetres
    /// a year sink into the ground ([`Hydrology::recharge`]).
    pub fn well_yield(&self, recharge: f32) -> f32 {
        recharge / 1000.0 * self.well_ground as f32 * self.well_share / DAYS_IN_YEAR
    }
}

/// How much water things need, for about 1870 to 1905.
///
/// "Found" marks a figure checked against a published one; the others are judgement from
/// general knowledge of the period and were not looked up.
#[derive(Clone, PartialEq, Debug)]
pub struct Needs {
    /// Litres a head a day in a town that carries its water from pumps and carts.
    /// Judgement.
    pub town_carried: f32,
    /// Litres a head a day in a town with mains, trades and fires included. Judgement,
    /// for a small town. Found for cities: Lawrence, Massachusetts used 80 US gallons
    /// (300 l) in 1890 and 43 (160 l) in 1909 once most taps were metered; Cleveland 172
    /// (650 l) in 1901 with few meters.
    pub town_mains: f32,
    /// Litres a kilometre for a light engine of the 1870s. Judgement.
    pub light_engine: f32,
    /// Litres a kilometre for a goods engine of about 1900. Found, but only as recollection
    /// by railwaymen: 100 to 150 US gallons a mile, 235 to 350 l/km.
    pub goods_engine: f32,
    /// Litres for each horsepower-hour of a steam engine that throws its steam away.
    /// Judgement: about 30 lb of steam.
    pub engine_hour: f32,
    /// Litres for a cubic metre of sawn timber, boiler feed only. Judgement.
    pub sawn_timber: f32,
    /// Litres for each litre of beer, cooling and washing included. Judgement.
    pub beer: f32,
    /// Litres for a tonne of paper, pulping included. Found for later mills: up to 82,000
    /// US gallons a short ton (340,000 l a tonne) for kraft paper (USGS). Taken lower for
    /// plainer paper.
    pub paper: f32,
    /// Litres for a tonne of ore washed over jigs and tables. Found: 15 to 20 tons of water
    /// a ton of ore for coarse concentrating, in an engineer's rules of about 1899 as
    /// reported at second hand; taken lower as mills used water twice.
    pub ore: f32,
}

impl Default for Needs {
    fn default() -> Needs {
        Needs {
            town_carried: 25.0,
            town_mains: 200.0,
            light_engine: 120.0,
            goods_engine: 280.0,
            engine_hour: 14.0,
            sawn_timber: 400.0,
            beer: 10.0,
            paper: 200_000.0,
            ore: 10_000.0,
        }
    }
}

impl Needs {
    /// Cubic metres a day for a town of so many people.
    pub fn town(&self, people: f32, mains: bool) -> f32 {
        people * if mains { self.town_mains } else { self.town_carried } / 1000.0
    }
}

/// Who is served first where several draw at one place. The first is served first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum Priority {
    People,
    Locomotives,
    Works,
}

/// Where water is drawn from.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Origin {
    /// So many metres down a river.
    River { id: RiverId, along: f64 },
    Lake(LakeId),
    /// A well at a place, in metres east and south.
    Well { x: f64, z: f64 },
}

/// A standing demand on one source.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Draw {
    pub from: Origin,
    pub priority: Priority,
    /// Cubic metres a day wanted in each month.
    pub want: ByMonth,
    /// Share of what is taken that runs back to the river just below, from 0 to 1. A
    /// boiler returns nothing, a paper mill nearly all. Counts for rivers and lakes.
    pub returned: f32,
}

/// Names a draw for as long as it stands. Never used again after it is withdrawn.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub struct DrawId(pub u64);

/// The draws, as they should be saved. What each gets is worked out again from them.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Draws {
    next: u64,
    standing: BTreeMap<DrawId, Draw>,
}

/// What it takes to bring water from a source to a place.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Carriage {
    /// Metres of pipe or cart road, in a straight line.
    pub distance: f64,
    /// Metres the place stands above the water; negative if it stands below.
    pub lift: f64,
    /// Metres of head a pump has to give: the lift and the friction of the pipe. Nothing
    /// if the water runs there by itself.
    pub head: f64,
}

impl Carriage {
    fn new(distance: f64, lift: f64, rules: &Rules) -> Carriage {
        Carriage { distance, lift, head: (lift + distance * rules.friction).max(0.0) }
    }

    /// Whether the water runs there by itself.
    pub fn by_gravity(&self) -> bool {
        self.head <= 0.0
    }

    /// Kilowatts of engine to bring so many cubic metres a day, pumping day and night.
    pub fn power(&self, daily: f32, rules: &Rules) -> f64 {
        daily as f64 / DAILY as f64 * 9.81 * self.head / rules.pump_efficiency
    }
}

/// A source that could serve a place.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Choice {
    pub from: Origin,
    /// Where the water would be drawn.
    pub at: DVec2,
    pub carriage: Carriage,
    /// Cubic metres a day it could still give in each month, after the draws that stand.
    pub spare: ByMonth,
    /// Cubic metres a day by which that falls short of the need in each month.
    pub shortfall: ByMonth,
}

/// Water missing from a river from some place down, cubic metres a second by month.
type Missing = [f32; 12];

/// The draws on a country's water and what each is getting.
#[derive(Clone, Debug, Default)]
pub struct Supply {
    rules: Rules,
    draws: Draws,
    given: BTreeMap<DrawId, ByMonth>,
    /// For each river with something missing, how much from each place down.
    missing: BTreeMap<RiverId, Vec<(f64, Missing)>>,
    /// Cubic metres a day taken from each lake, by month.
    from_lakes: BTreeMap<LakeId, [f32; 12]>,
    /// The share of a lake's inflow that is gone before it gets there, from 0 to 1.
    lake_loss: BTreeMap<LakeId, f32>,
    /// Cubic metres a day taken from the wells in each square of the survey.
    from_wells: BTreeMap<(usize, usize), [f32; 12]>,
}

/// Shares what a place has between those who draw there, for one month.
fn share_out(have: f32, draws: &[(DrawId, Draw)], month: usize, given: &mut BTreeMap<DrawId, ByMonth>) -> f32 {
    let mut left = have.max(0.0);
    for priority in [Priority::People, Priority::Locomotives, Priority::Works] {
        let wants = |d: &Draw| if d.priority == priority { d.want.0[month].max(0.0) } else { 0.0 };
        let wanted: f32 = draws.iter().map(|(_, d)| wants(d)).sum();
        if wanted <= 0.0 {
            continue;
        }
        let share = (left / wanted).min(1.0);
        for (id, draw) in draws.iter().filter(|(_, d)| d.priority == priority) {
            given.entry(*id).or_default().0[month] = wants(draw) * share;
        }
        left = (left - wanted).max(0.0);
    }
    have.max(0.0) - left
}

impl Supply {
    pub fn new(rules: Rules) -> Supply {
        Supply { rules, ..Supply::default() }
    }

    /// Takes up draws that were saved. Call [`Supply::settle`] next.
    pub fn with_draws(rules: Rules, draws: Draws) -> Supply {
        Supply { rules, draws, ..Supply::default() }
    }

    pub fn rules(&self) -> &Rules {
        &self.rules
    }

    /// What has to be saved.
    pub fn draws(&self) -> &Draws {
        &self.draws
    }

    /// Adds a draw. It gets nothing until the next [`Supply::settle`].
    pub fn draw(&mut self, draw: Draw) -> DrawId {
        let id = DrawId(self.draws.next);
        self.draws.next += 1;
        self.draws.standing.insert(id, draw);
        id
    }

    /// Changes what a draw wants. False if there is no such draw.
    pub fn change(&mut self, id: DrawId, want: ByMonth) -> bool {
        self.draws.standing.get_mut(&id).map(|d| d.want = want).is_some()
    }

    /// Ends a draw, giving back what it was.
    pub fn withdraw(&mut self, id: DrawId) -> Option<Draw> {
        self.given.remove(&id);
        self.draws.standing.remove(&id)
    }

    pub fn get(&self, id: DrawId) -> Option<&Draw> {
        self.draws.standing.get(&id)
    }

    /// Cubic metres a day a draw gets in each month, as last settled.
    pub fn given(&self, id: DrawId) -> ByMonth {
        self.given.get(&id).copied().unwrap_or_default()
    }

    /// Cubic metres a day by which that falls short of what it wants.
    pub fn shortfall(&self, id: DrawId) -> ByMonth {
        self.get(id).map_or(ByMonth::ZERO, |d| short(&d.want, &self.given(id)))
    }

    /// Shares the water out afresh. Call it after draws are added, changed or withdrawn,
    /// before asking what anyone gets: once after several changes will do.
    pub fn settle(&mut self, water: &Hydrology) {
        self.given.clear();
        self.missing.clear();
        self.from_lakes.clear();
        self.lake_loss.clear();
        self.from_wells.clear();

        let mut on_river: BTreeMap<RiverId, Vec<(f64, DrawId, Draw)>> = BTreeMap::new();
        let mut on_lake: BTreeMap<LakeId, Vec<(DrawId, Draw)>> = BTreeMap::new();
        let mut on_well: BTreeMap<(usize, usize), Vec<(DrawId, Draw)>> = BTreeMap::new();
        for (id, draw) in &self.draws.standing {
            self.given.insert(*id, ByMonth::ZERO);
            match draw.from {
                Origin::River { id: river, along } => on_river.entry(river).or_default().push((along, *id, *draw)),
                Origin::Lake(lake) => on_lake.entry(lake).or_default().push((*id, *draw)),
                Origin::Well { x, z } => {
                    if let Some(cell) = water.recharge().cell_at(DVec2::new(x, z)) {
                        on_well.entry(cell).or_default().push((*id, *draw));
                    }
                }
            }
        }

        for (cell, draws) in on_well {
            let have = self.well_gives(water, cell);
            let taken = self.from_wells.entry(cell).or_default();
            for m in 0..12 {
                taken[m] = share_out(have, &draws, m, &mut self.given);
            }
        }

        // Only what lies below a draw is touched, the furthest upstream first.
        let mut joining: BTreeMap<RiverId, Vec<(f64, Missing)>> = BTreeMap::new();
        let mut into_lake: BTreeMap<LakeId, Missing> = BTreeMap::new();
        for node in below(water, on_river.keys().copied(), on_lake.keys().copied()) {
            match node {
                Node::River(id) => {
                    let Some(river) = water.river(id) else { continue };
                    let mut draws = on_river.remove(&id).unwrap_or_default();
                    draws.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                    let mut joins = joining.remove(&id).unwrap_or_default();
                    joins.sort_by(|a, b| a.0.total_cmp(&b.0));
                    let mut joins = joins.into_iter().peekable();
                    let mut gone: Missing = [0.0; 12];
                    let mut steps: Vec<(f64, Missing)> = Vec::new();
                    let mut k = 0;
                    while k < draws.len() || joins.peek().is_some() {
                        let next = draws.get(k).map_or(f64::INFINITY, |d| d.0);
                        if let Some((along, more)) = joins.next_if(|j| j.0 <= next) {
                            (0..12).for_each(|m| gone[m] += more[m]);
                            steps.push((along, gone));
                            continue;
                        }
                        let along = next;
                        let here: Vec<(DrawId, Draw)> =
                            draws[k..].iter().take_while(|d| d.0 - along <= self.rules.same_place).map(|d| (d.1, d.2)).collect();
                        k += here.len();
                        let flow = river.at(along).flow;
                        for m in 0..12 {
                            // A river that has lost water on its way has lost some of what
                            // was missing too.
                            gone[m] = gone[m].min(flow.0[m]);
                            let have = (flow.0[m] - gone[m]) * self.rules.river_share * DAILY;
                            share_out(have, &here, m, &mut self.given);
                            gone[m] += kept(&here, m, &self.given) / DAILY;
                        }
                        steps.push((along, gone));
                    }
                    let end = river.at(river.length()).flow;
                    (0..12).for_each(|m| gone[m] = gone[m].min(end.0[m]));
                    self.missing.insert(id, steps);
                    match river.mouth {
                        Mouth::River { id, along } => joining.entry(id).or_default().push((along, gone)),
                        Mouth::Lake(id) => {
                            let into = into_lake.entry(id).or_default();
                            (0..12).for_each(|m| into[m] += gone[m]);
                        }
                        _ => {}
                    }
                }
                Node::Lake(id) => {
                    let Some(lake) = water.lake(id) else { continue };
                    let leaves = lake.outflow.mean();
                    let lost = into_lake.get(&id).map_or(0.0, |m| ByMonth(*m).mean());
                    let loss = if leaves > 0.0 { (lost / leaves).min(1.0) } else { 0.0 };
                    self.lake_loss.insert(id, loss);
                    let have = self.lake_gives(water, id);
                    let draws = on_lake.remove(&id).unwrap_or_default();
                    let mut taken = [0.0; 12];
                    let mut used = 0.0;
                    for m in 0..12 {
                        taken[m] = share_out(have, &draws, m, &mut self.given);
                        used += kept(&draws, m, &self.given) / DAILY / 12.0;
                    }
                    self.from_lakes.insert(id, taken);
                    // The lake evens out what is taken over the year as it does its inflow.
                    if let Some(outlet) = lake.outlet.filter(|_| leaves > 0.0) {
                        let share = ((lost + used) / leaves).min(1.0);
                        joining.entry(outlet).or_default().push((0.0, lake.outflow.0.map(|q| q * share)));
                    }
                }
            }
        }
    }

    /// Cubic metres a second passing a place on a river in each month, after what has been
    /// taken there and above it.
    pub fn flow_left(&self, water: &Hydrology, id: RiverId, along: f64) -> ByMonth {
        let Some(river) = water.river(id) else { return ByMonth::ZERO };
        let mut flow = river.at(along).flow;
        if let Some(steps) = self.missing.get(&id) {
            let k = steps.partition_point(|s| s.0 <= along);
            if k > 0 {
                (0..12).for_each(|m| flow.0[m] = (flow.0[m] - steps[k - 1].1[m]).max(0.0));
            }
        }
        flow
    }

    /// Cubic metres a day a source could still give a newcomer in each month. On a river
    /// the newcomer comes after those already at the same place, and may leave less for
    /// those below.
    pub fn spare(&self, water: &Hydrology, from: Origin) -> ByMonth {
        match from {
            Origin::River { id, along } => {
                ByMonth(self.flow_left(water, id, along).0.map(|q| q * self.rules.river_share * DAILY))
            }
            Origin::Lake(id) => {
                let have = self.lake_gives(water, id);
                let taken = self.from_lakes.get(&id).copied().unwrap_or_default();
                ByMonth(taken.map(|t| (have - t).max(0.0)))
            }
            Origin::Well { x, z } => {
                let Some(cell) = water.recharge().cell_at(DVec2::new(x, z)) else { return ByMonth::ZERO };
                let have = self.well_gives(water, cell);
                let taken = self.from_wells.get(&cell).copied().unwrap_or_default();
                ByMonth(taken.map(|t| (have - t).max(0.0)))
            }
        }
    }

    /// Cubic metres a day the wells of one square of the survey can give all year.
    fn well_gives(&self, water: &Hydrology, cell: (usize, usize)) -> f32 {
        self.rules.well_yield(*water.recharge().get(cell.0, cell.1))
    }

    /// Metres down to the water in a well at a place.
    pub fn well_depth(&self, water: &Hydrology, at: DVec2) -> f32 {
        let sinks = water.recharge().at(at).copied().unwrap_or(0.0);
        let (shallow, deep) = self.rules.well_depth;
        shallow + (deep - shallow) * self.rules.well_plenty / (self.rules.well_plenty + sinks)
    }

    /// Cubic metres a day a lake can give all year: the most that its allowed share of the
    /// outflow, with what it may be drawn down, can keep up through every month.
    fn lake_gives(&self, water: &Hydrology, id: LakeId) -> f32 {
        let Some(lake) = water.lake(id).filter(|l| l.kind == LakeKind::Fresh) else { return 0.0 };
        let left = 1.0 - self.lake_loss.get(&id).copied().unwrap_or(0.0);
        let comes = lake.outflow.0.map(|q| q * self.rules.lake_share * left * DAILY);
        let stock = (lake.area * self.rules.drawdown) as f32;
        let month = DAYS_IN_YEAR / 12.0;
        // The driest run of months, however long, sets the limit.
        let mut most = comes.iter().sum::<f32>() / 12.0;
        for start in 0..12 {
            let mut sum = 0.0;
            for length in 1..12 {
                sum += comes[(start + length - 1) % 12];
                most = most.min((sum + stock / month) / length as f32);
            }
        }
        most
    }

    /// The sources within `reach` metres that would best serve a place needing so many
    /// cubic metres a day in each month, best first, and at most `most` of them. One that
    /// falls less short over the year comes first; between those that do as well, the one
    /// that takes less to bring. A well on the spot is always tried. Salt water and lakes
    /// that dry up are left out.
    pub fn best_sources(&self, water: &Hydrology, place: DVec2, need: &ByMonth, reach: f64, most: usize) -> Vec<Choice> {
        let Some(stands) = water.heights().sample(place) else { return Vec::new() };
        let near = water.near(place, reach).into_iter().filter_map(|near| {
            let (from, level) = match near.body {
                Body::River { id, along } => (Origin::River { id, along }, water.river(id)?.at(along).bed),
                Body::Lake(id) => (Origin::Lake(id), water.lake(id).filter(|l| l.kind == LakeKind::Fresh)?.level),
                Body::Sea => return None,
            };
            Some((from, near.at, Carriage::new(near.distance, (stands - level) as f64, &self.rules)))
        });
        let depth = self.well_depth(water, place);
        let well = (Origin::Well { x: place.x, z: place.y }, place, Carriage::new(0.0, depth as f64, &self.rules));
        let mut choices: Vec<Choice> = near
            .chain([well])
            .map(|(from, at, carriage)| {
                let spare = self.spare(water, from);
                Choice { from, at, carriage, spare, shortfall: short(need, &spare) }
            })
            .filter(|c| c.spare.most() > 0.0)
            .collect();
        // To the nearest thousandth of the need, so that a trace of difference in the
        // shortfall does not send the pipe to the far side of the country.
        let grain = (need.mean() / 1000.0).max(1e-6);
        let lacking = |c: &Choice| (c.shortfall.mean() / grain).round() as i64;
        let effort = |c: &Choice| c.carriage.distance + c.carriage.head * self.rules.lift_worth;
        choices.sort_by(|a, b| lacking(a).cmp(&lacking(b)).then(effort(a).total_cmp(&effort(b))));
        choices.truncate(most);
        choices
    }
}

/// What a group of draws took in a month and did not put back, cubic metres a day.
fn kept(draws: &[(DrawId, Draw)], month: usize, given: &BTreeMap<DrawId, ByMonth>) -> f32 {
    draws.iter().map(|(id, d)| given.get(id).map_or(0.0, |g| g.0[month]) * (1.0 - d.returned.clamp(0.0, 1.0))).sum()
}

fn short(want: &ByMonth, get: &ByMonth) -> ByMonth {
    ByMonth(std::array::from_fn(|m| (want.0[m] - get.0[m]).max(0.0)))
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Node {
    River(RiverId),
    Lake(LakeId),
}

/// The rivers and lakes that are drawn on and everything they run into, each before what
/// lies below it.
fn below(water: &Hydrology, rivers: impl Iterator<Item = RiverId>, lakes: impl Iterator<Item = LakeId>) -> Vec<Node> {
    let next = |node: Node| match node {
        Node::River(id) => match water.river(id)?.mouth {
            Mouth::River { id, .. } => Some(Node::River(id)),
            Mouth::Lake(id) => Some(Node::Lake(id)),
            _ => None,
        },
        Node::Lake(id) => water.lake(id)?.outlet.map(Node::River),
    };
    // How many of the found nodes run into each.
    let mut into: BTreeMap<Node, usize> = BTreeMap::new();
    for start in rivers.map(Node::River).chain(lakes.map(Node::Lake)) {
        let mut at = start;
        if into.contains_key(&at) {
            continue;
        }
        into.insert(at, 0);
        while let Some(to) = next(at) {
            let seen = into.contains_key(&to);
            *into.entry(to).or_insert(0) += 1;
            if seen {
                break;
            }
            at = to;
        }
    }
    let mut ready: Vec<Node> = into.iter().filter(|(_, n)| **n == 0).map(|(node, _)| *node).collect();
    let mut out = Vec::with_capacity(into.len());
    while let Some(node) = ready.pop() {
        out.push(node);
        if let Some(to) = next(node)
            && let Some(waiting) = into.get_mut(&to)
        {
            *waiting -= 1;
            if *waiting == 0 {
                ready.push(to);
            }
        }
    }
    out
}

impl Hydrology {
    /// Every river that a place's water passes down, with how far down each it enters,
    /// from the place itself to the end: what a draw there is felt by.
    pub fn downstream(&self, from: Origin) -> Vec<(RiverId, f64)> {
        let mut out = Vec::new();
        let mut at = match from {
            Origin::River { id, along } => Some((id, along)),
            Origin::Lake(id) => self.lake(id).and_then(|l| l.outlet).map(|r| (r, 0.0)),
            Origin::Well { .. } => None,
        };
        while let Some((id, along)) = at {
            out.push((id, along));
            at = match self.river(id).map(|r| r.mouth) {
                Some(Mouth::River { id, along }) => Some((id, along)),
                Some(Mouth::Lake(lake)) => self.lake(lake).and_then(|l| l.outlet).map(|r| (r, 0.0)),
                _ => None,
            };
        }
        out
    }

    /// The river or lake a river comes out of, if it does.
    pub fn risen_from(&self, id: RiverId) -> Option<LakeId> {
        match self.river(id)?.rise {
            Rise::Lake(lake) => Some(lake),
            Rise::Springs => None,
        }
    }
}
