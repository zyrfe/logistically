//! The dirt roads and trails between towns.
//!
//! [`Roads::lay`] joins the places it is given, over a grid of points a kilometre or so
//! apart (`survey`): fine enough to follow a valley or find a pass, and coarse enough that
//! a country a thousand kilometres across is a million points. The largest places are
//! joined first, then the lesser, then all of them; at each round every place spreads out
//! over the country until it meets its neighbours, so that neighbours are those who are
//! near over the ground and not on the map. The cheapest set of links that joins everything is always
//! made; another is made only where the trade between two places is worth the shorter way.
//! A road costs less where there is one already, so roads run together into trunks.
//!
//! In wild country roads go where the feet do. Before any is drawn the trade of every pair
//! of neighbours is sent over bare ground, and again over the ground that wore, so that
//! ways near each other are drawn into one and the trunks do not hang on which road
//! happened to be made first. Where land is held (`tenure`) a road keeps to the lines the
//! survey left for it, and goes round what is closed to it (`ruled`).
//!
//! The grid only finds the way. The line of a new road is then drawn free of it
//! (`course`): straight at whatever bearing where nothing is in the way, slanting off the
//! road it leaves toward where it is going, and bent to the lie of the ground. Once drawn
//! it stays, and later roads leave it, join it and cross it as they come (`web`).
//!
//! Water is judged month by month (`passage`): a ford, a ferry, or no way over. The
//! result is a graph of stretches (`network`) which answers the simulation's questions
//! (`questions`). A stretch is a wagon road, a cart track or a pack trail by the
//! traffic it carries and the ground it goes over.
mod course;
mod network;
mod passage;
mod questions;
mod ruled;
mod survey;
mod web;

pub use passage::CrossingKind;
pub use questions::{Change, Dependence, Haul, Route};

use crate::tenure::Tenure;
use crate::waters::{ByMonth, Waters};
use glam::DVec2;
use logistically_core::{Ground, TownId};
use network::{Groups, Network};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use survey::{Bridge, Country, Desk, Land, Survey};
use web::{Joint, Piece, Web, make_road};

/// Every tunable number of the roads. Those marked *source* rest on a published figure;
/// the rest are judgement.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Rules {
    // The grid.
    /// Metres between the points a road is found over. Judgement: a valley or a pass that
    /// a road would seek out is seldom narrower.
    pub cell: f64,
    /// Metres each side over which the lie of the ground at a point is measured.
    pub rough_span: f64,

    // Going.
    /// Kilometres an hour, loaded, on level ground, written as metres an hour, on a wagon
    /// road. Judgement: a team walks at two and a half miles an hour.
    pub road_pace: f64,
    /// The same on a cart track: two miles an hour. Judgement.
    pub track_pace: f64,
    /// The same for a pack string on a trail. Judgement, below *source*: a mule with
    /// 250 lb goes 20 to 25 miles a day, and 10 to 15 in rough country (H. W. Daly, Manual
    /// of Pack Transportation).
    pub trail_pace: f64,
    /// Hours a team works in a day. Judgement: with `road_pace` it makes 20 miles.
    pub hours_a_day: f64,
    /// Hours added for each metre climbed. Worked out: 1.7 tonnes of wagon and load lifted
    /// a metre is 17 kJ, and two horses give about 1 kW.
    pub climb_hours: f64,
    /// Tonnes a two-horse team hauls on a wagon road. Judgement: a little over a short ton.
    pub road_load: f64,
    /// Tonnes on a cart track. Judgement.
    pub track_load: f64,
    /// Tonnes a string of six mules and its packer carries, counted as one team. *Source*
    /// for the 250 lb a mule: Daly, as above; the size of the string is judgement.
    pub trail_load: f64,
    /// Hours for the empty way home for each hour out. Judgement. With the figures above
    /// and a team and driver at about 35 cents an hour it gives 23 cents a ton-mile on a
    /// wagon road and 38 on a cart track. *Source*: 25 cents was the United States Office of Road Inquiry's
    /// average, 1896, as the newspapers reported it.
    pub empty_return: f64,
    /// How much a rough lie of the ground slows the going: at a slope of one in ten,
    /// a tenth of this is added.
    pub rough_drag: f64,
    /// Metres above the sea below which flat ground is taken for marsh.
    pub marsh_height: f64,
    /// Rise over run below which low ground is flat enough to be marsh.
    pub marsh_slope: f64,
    /// Times slower the going is in marsh.
    pub marsh_drag: f64,
    /// Rise over run a loaded wagon keeps to over a distance; steeper ground is climbed by
    /// winding. Judgement: turnpikes aimed at one in twenty, and hill roads were worse.
    pub wagon_grade: f64,
    /// The same for a pack trail.
    pub trail_grade: f64,
    /// Times its straight length a road may wind to climb; beyond that there is no road.
    pub most_winding: f64,
    /// Lie of the ground, rise over run, on which no wagon road can be cut.
    pub wagon_slope: f64,

    // Choosing.
    /// Times worse than its hours a trail counts for when a road is chosen, as it carries
    /// so much less.
    pub trail_worse: f64,
    /// What a road already made counts for against new ground. Lower draws roads together.
    pub reuse: f64,
    /// The least the rest of a way is guessed to count for, against new ground straight
    /// ahead on the level, while it is being found. At `reuse` the way found is the best
    /// there is; higher is quicker and may miss a roundabout way by old roads.
    pub hope: f64,
    /// Metres across the patches of better and worse going that the survey does not show.
    pub patch: f64,
    /// Part added to the price of the going in a patch of middling ground; twice this in
    /// the worst. It counts in choosing a way and not in the time it takes.
    pub patchy: f64,
    /// Part added to the price of a step far from the straight line, to settle ties.
    pub stray: f64,
    /// The larger places as parts of all of them, joined first, one round for each.
    pub ranks: [f64; 2],
    /// Wagons a day between two places for the product of their people over the square of
    /// the hours between them. Judgement: towns of 5,000 a day apart send 20.
    pub pull: f64,
    /// Hours below which nearness brings no more trade.
    pub nearest_trade: f64,
    /// Hours beyond which nobody trades by road.
    pub furthest_trade: f64,
    /// Wagons a day below which trade between a pair is not counted.
    pub least_trade: f64,
    /// Wagons a day that make a second road worth its length when it halves the way.
    pub worth: f64,
    /// Times the direct way the way round must be before a second road is thought of.
    pub least_detour: f64,
    /// Times the direct way at which neighbours make a road of their own, however little
    /// they trade.
    pub most_detour: f64,
    /// The same as `least_detour` for ways over a new bridge, which is there to be used.
    pub bridge_detour: f64,

    /// What new ground counts for when roads are being led to a new bridge, against new
    /// ground elsewhere: hardly more than a road, as the bridge is there and is wanted.
    pub approach: f64,

    // Water.
    /// Metres of width up to which a stream may be a brook that nobody notices.
    pub brook_width: f64,
    /// Metres of depth up to which it may be one.
    pub brook_depth: f64,
    /// Metres deep a wagon can be driven through. Judgement: the bed of a wagon stands
    /// about 0.8 m off the ground.
    pub ford_depth: f64,
    /// Metres wide a ford can be.
    pub ford_width: f64,
    /// Metres a second in which a team keeps its feet.
    pub ford_speed: f64,
    /// Months of the year a ford must be open for nobody to keep a ferry there.
    pub ford_months: usize,
    /// Hours to ford.
    pub ford_hours: f64,
    /// Hours to cross the ice, by a ford or a ferry that is frozen. Judgement.
    pub ice_hours: f64,
    /// Metres of water a loaded flatboat needs.
    pub ferry_depth: f64,
    /// Metres wide a ferry can work. Judgement; no wider than a leap over one grid point.
    pub ferry_width: f64,
    /// Metres a second a ferry can work in.
    pub ferry_speed: f64,
    /// Hours to wait for, load and leave a ferry.
    pub ferry_hours: f64,
    /// Hours more for each metre of width.
    pub ferry_hours_a_metre: f64,
    /// The toll for a wagon and team, as hours of the team's work. Judgement: 50 to 75
    /// cents.
    pub ferry_toll_hours: f64,
    /// Hours to cross a bridge.
    pub bridge_hours: f64,
    /// Hours a crossing that was always shut would count for when a road is chosen; one
    /// shut for a month counts a twelfth.
    pub shut_hours: f64,

    // Classes.
    /// Wagons a day that wear and keep a wagon road.
    pub wagon_traffic: f64,
    /// Wagons a day that keep a cart track open. Below it there is only a trail.
    pub cart_traffic: f64,

    // Crossing settlements.
    /// Wagons a day over a ford or ferry that would keep a settlement.
    pub settlement_traffic: f64,
    /// Metres from any other place at which one is wanted.
    pub settlement_apart: f64,

    // Drawing.
    /// Times at most that a line is gone over to better its corners and junctions.
    pub pulls: usize,
    /// Metres between the points at which a road may bend to the ground. It may move
    /// aside by sixths of this.
    pub wander_step: f64,
    /// How many of those sixths, to each side.
    pub wander_sides: usize,
    /// Every how many of them the height of the ground is looked at; between, it is taken
    /// to run evenly. Looking is most of the work of bending a road.
    pub wander_look: usize,
    /// Rise over run that makes a piece of road count for twice its length when it is
    /// being bent.
    pub wander_grade: f64,
    /// Metres across the soft places a road bends round on level ground.
    pub wander_patch: f64,
    /// Part added to the length of a piece of road on middling ground when it is being
    /// bent; twice this on the softest.
    pub wander_patchy: f64,
    /// Radians a road may turn at one point without being rounded off.
    pub round_turn: f64,

    // Wear.
    /// Times trade is sent over the country before any road is drawn, each time over
    /// ground worn by the last.
    pub wear_rounds: usize,
    /// Wagons a day over a cell that bring it half way from new ground to a road.
    pub wear: f32,
    /// Part of the wear of one round that is left in the next.
    pub wear_kept: f32,

    // Land that is held.
    /// How much worse it is to cut across ruled land that is all taken than to go by its
    /// lines, as a part of the hours. It goes by the square of the share taken. Judgement:
    /// a diagonal gives way to the lines when a little under half is taken.
    pub trespass: f64,
    /// Part added to the hours where land is all taken in holdings of any shape.
    pub bounds_drag: f64,
    /// Metres across such holdings, which a road bends round.
    pub bounds: f64,
    /// Part added to the length of a piece of road that goes through a middling holding
    /// rather than round it, when it is being bent; twice this for the worst.
    pub bounds_bend: f64,
    /// Hours a corner counts for where a road goes by the lines of a survey.
    pub corner_hours: f64,
    /// Part added to the hours of a road by the lines when it strays furthest from the way
    /// it would have gone in the wild.
    pub ruled_stray: f64,
    /// What the road along the front of a row of long lots counts for against any other of
    /// their lines: it is the first made and the best kept.
    pub front: f64,
    /// Rounds of joining, from the largest places down, whose roads are older than any
    /// claim and keep to no lines. Judgement: the trails between the chief towns came
    /// first, and stay as slanting roads through the squares, as they do round Chicago.
    pub old_rounds: usize,

    // Changes.
    /// Places looked at on each side of a new bridge, or round a new place.
    pub neighbours: usize,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules {
            cell: 1024.0,
            rough_span: 100.0,
            road_pace: 4000.0,
            track_pace: 3200.0,
            trail_pace: 3000.0,
            hours_a_day: 8.0,
            climb_hours: 0.0047,
            road_load: 1.0,
            track_load: 0.75,
            trail_load: 0.68,
            empty_return: 0.8,
            rough_drag: 4.0,
            marsh_height: 3.0,
            marsh_slope: 0.004,
            marsh_drag: 1.5,
            wagon_grade: 0.08,
            trail_grade: 0.2,
            most_winding: 2.5,
            wagon_slope: 0.4,
            trail_worse: 1.6,
            reuse: 0.6,
            hope: 1.0,
            patch: 9_000.0,
            patchy: 0.06,
            stray: 0.1,
            ranks: [0.05, 0.25],
            pull: 5e-5,
            nearest_trade: 1.5,
            furthest_trade: 120.0,
            least_trade: 0.001,
            worth: 0.1,
            least_detour: 1.3,
            most_detour: 4.0,
            bridge_detour: 1.03,
            approach: 0.65,
            brook_width: 15.0,
            brook_depth: 0.3,
            ford_depth: 0.75,
            ford_width: 600.0,
            ford_speed: 1.5,
            ford_months: 8,
            ford_hours: 0.25,
            ice_hours: 0.1,
            ferry_depth: 0.5,
            ferry_width: 1000.0,
            ferry_speed: 2.0,
            ferry_hours: 1.0,
            ferry_hours_a_metre: 0.001,
            ferry_toll_hours: 1.75,
            bridge_hours: 0.05,
            shut_hours: 24.0,
            wagon_traffic: 5.0,
            cart_traffic: 0.25,
            settlement_traffic: 5.0,
            settlement_apart: 8000.0,
            pulls: 6,
            wander_step: 300.0,
            wander_sides: 9,
            wander_look: 3,
            wander_grade: 0.04,
            wander_patch: 1_500.0,
            wander_patchy: 0.35,
            round_turn: 0.2,
            wear_rounds: 2,
            wear: 3.0,
            wear_kept: 0.5,
            trespass: 2.0,
            bounds_drag: 0.15,
            bounds: 1_100.0,
            bounds_bend: 0.9,
            corner_hours: 0.15,
            ruled_stray: 0.3,
            front: 0.75,
            old_rounds: 1,
            neighbours: 8,
        }
    }
}

impl Rules {
    /// Metres an hour on level ground on a road of this class.
    pub fn pace(&self, class: RoadClass) -> f64 {
        match class {
            RoadClass::WagonRoad => self.road_pace,
            RoadClass::CartTrack => self.track_pace,
            RoadClass::PackTrail => self.trail_pace,
        }
    }

    /// Tonnes one team moves on a road of this class.
    pub fn load(&self, class: RoadClass) -> f64 {
        match class {
            RoadClass::WagonRoad => self.road_load,
            RoadClass::CartTrack => self.track_load,
            RoadClass::PackTrail => self.trail_load,
        }
    }

    /// Wagons a day two places send each other when they are this many hours apart.
    pub fn trade(&self, people: f64, others: f64, hours: f64) -> f64 {
        let hours = hours.max(self.nearest_trade);
        self.pull * people * others / (hours * hours)
    }
}

/// A settlement, as much as the roads need to know of it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    pub id: TownId,
    pub at: DVec2,
    pub people: f64,
}

/// How good a road is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum RoadClass {
    /// Animals in single file: over ground too steep for wheels, or hardly used.
    PackTrail,
    /// Two ruts.
    CartTrack,
    /// Wide enough for wagons to pass, and kept up.
    WagonRoad,
}

impl RoadClass {
    /// Metres wide, for drawing. Judgement.
    pub fn width(self) -> f64 {
        match self {
            RoadClass::PackTrail => 1.5,
            RoadClass::CartTrack => 3.0,
            RoadClass::WagonRoad => 6.0,
        }
    }
}

/// A ford, a ferry or a bridge. It keeps its id for as long as a road goes over it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub struct CrossingId(pub u32);

/// Somewhere a road passes over water.
#[derive(Clone, PartialEq, Debug)]
pub struct CrossingPlace {
    pub id: CrossingId,
    pub at: DVec2,
    pub kind: CrossingKind,
    /// Months, January first, in which nothing can cross.
    pub shut: [bool; 12],
    /// Hours to cross in the months that are open, the wait included.
    pub hours: [f32; 12],
    pub width: ByMonth,
    pub depth: ByMonth,
    /// Dry ground on the road to each side.
    pub banks: [DVec2; 2],
    /// Which of [`Roads::stretches`] passes over it.
    pub stretch: u32,
    /// Wagons a day.
    pub traffic: f64,
    /// Months in which a toll is taken.
    toll: [bool; 12],
}

/// A crossing on the line of a stretch.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Mark {
    pub crossing: CrossingId,
    /// Index of the point of the line that is the crossing.
    pub point: u32,
}

/// A road between two junctions or places, of one class from end to end.
#[derive(Clone, PartialEq, Debug)]
pub struct Stretch {
    /// The junctions it joins.
    pub ends: [u32; 2],
    pub class: RoadClass,
    /// Wagons a day.
    pub traffic: f64,
    /// Metres a wagon travels, the winding of a steep road included, which the line does
    /// not show.
    pub length: f64,
    /// Metres climbed from the first end to the second, and from the second to the first.
    pub climb: [f64; 2],
    /// Its line on the map, a point every few hundred metres where it bends.
    pub line: Vec<DVec2>,
    pub crossings: Vec<Mark>,
    /// Too steep somewhere for wheels.
    hard: bool,
    /// Metres of level even road that would take as long, climbing apart.
    going: f64,
    /// Hours spent at crossings by month; infinite when one is shut.
    over: [f32; 12],
    /// Tolls by month, in hours.
    toll: [f32; 12],
    /// The pieces of the web it is made of.
    pieces: Vec<u32>,
}

/// Somewhere a settlement would spring up to serve a crossing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ProposedPlace {
    /// Dry ground on the road beside the crossing.
    pub at: DVec2,
    pub reason: Reason,
    pub crossing: CrossingId,
    /// Wagons a day that pass.
    pub traffic: f64,
}

/// Why a settlement is proposed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reason {
    /// Wagons wait for the boat.
    Ferry,
    /// Wagons gather at a ford, which is shut for this many months of the year.
    Ford { months_shut: u32 },
}

/// The roads as a saved game keeps them.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Record {
    /// Each place: its id, where it is, its people, and the grid point it has, if any,
    /// with whether the point was moved to it.
    places: Vec<(TownId, [f64; 2], f64, Option<(u32, bool)>)>,
    /// Each bridge: where, over which step, over which of the waters there, and its id.
    bridges: Vec<([f64; 2], u32, u32, CrossingId)>,
    /// Where lines meet or end, and the index of the place there.
    joints: Vec<([f64; 2], Option<u32>)>,
    pieces: Vec<PieceRecord>,
    crossings: Vec<CrossingRecord>,
    next_crossing: u32,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
struct PieceRecord {
    ends: [u32; 2],
    line: Vec<[f64; 2]>,
    marks: Vec<Mark>,
    hard: bool,
    length: f64,
    going: f64,
    climb: [f64; 2],
    cost: f64,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
struct CrossingRecord {
    id: CrossingId,
    at: [f64; 2],
    kind: CrossingKind,
    shut: [bool; 12],
    hours: [f32; 12],
    toll: [bool; 12],
    width: ByMonth,
    depth: ByMonth,
    banks: [[f64; 2]; 2],
}

#[derive(Clone, Copy, Debug)]
struct Seat {
    place: Place,
    /// Its grid point, and whether the point was moved to it. `None` if it stands where no
    /// road can start.
    cell: Option<(u32, bool)>,
}

/// The roads of the country.
#[derive(Clone)]
pub struct Roads {
    rules: Rules,
    survey: Survey,
    seats: Vec<Seat>,
    web: Web,
    net: Network,
    /// The junction each place has, by index of place.
    node_of: Vec<Option<u32>>,
    /// Indices of places by id.
    index: BTreeMap<TownId, usize>,
    revision: u32,
}

impl Roads {
    /// Joins the places by road. The same places, ground, water and
    /// holdings always give the same roads.
    /// The country is asked about from several threads at once, which makes no difference
    /// to the answer.
    pub fn lay(
        places: &[Place],
        ground: &(dyn Ground + Sync),
        waters: &(dyn Waters + Sync),
        tenure: &(dyn Tenure + Sync),
        half: f64,
        rules: &Rules,
    ) -> Roads {
        let mut roads = Roads::bare(half, rules);
        for place in places {
            roads.seat(*place, ground, waters, tenure);
        }
        roads.survey.fill(Country { ground, waters, tenure }, rules);
        let mut land = Land { survey: &mut roads.survey, ground, waters, tenure, before_claims: false, fresh: 1.0, rules };
        let mut ranked: Vec<usize> = (0..roads.seats.len()).filter(|&i| roads.seats[i].cell.is_some()).collect();
        ranked.sort_by(|&a, &b| roads.seats[b].place.people.total_cmp(&roads.seats[a].place.people).then(a.cmp(&b)));
        let mut desk = Desk::default();
        let mut joined = Groups::new(roads.seats.len());
        let mut links: Vec<Vec<(u32, f64)>> = vec![Vec::new(); roads.seats.len()];
        wear_ways(&mut land, &mut desk, &roads.seats, &ranked);
        land.survey.price_all(rules);
        let mut before = 0;
        for (round, part) in rules.ranks.into_iter().chain([1.0]).enumerate() {
            let count = if part >= 1.0 { ranked.len() } else { (ranked.len() as f64 * part).ceil() as usize };
            // A round for one place, or for hardly more than the last, is not worth its time.
            if count < 2 || (part < 1.0 && before > 0 && count < before + 3) {
                continue;
            }
            before = count;
            land.before_claims = round < rules.old_rounds && part < 1.0;
            join_neighbours(
                &mut land,
                &mut desk,
                &mut roads.web,
                &roads.seats,
                &ranked[..count],
                &mut joined,
                &mut links,
            );
        }
        land.survey.rest();
        roads.settle(ground, waters, tenure);
        roads
    }

    fn bare(half: f64, rules: &Rules) -> Roads {
        Roads {
            rules: rules.clone(),
            survey: Survey::new(half, rules),
            seats: Vec::new(),
            web: Web::default(),
            net: Network::default(),
            node_of: Vec::new(),
            index: BTreeMap::new(),
            revision: 0,
        }
    }

    /// Finds a place its grid point: the one of its own cell, or of a cell beside it when
    /// that is taken, moved to where the place is. A place that stands in water has the
    /// nearest dry point.
    fn seat(&mut self, place: Place, ground: &dyn Ground, waters: &dyn Waters, tenure: &dyn Tenure) -> usize {
        let taken: Vec<u32> = self.seats.iter().filter_map(|s| s.cell.map(|c| c.0)).collect();
        let survey = &mut self.survey;
        let mut land = Land { survey, ground, waters, tenure, before_claims: false, fresh: 1.0, rules: &self.rules };
        let mut cell = None;
        if let Some(home) = land.survey.cell_at(place.at) {
            let afloat = waters.is_water(place.at) || ground.height(place.at.x, place.at.y) < logistically_core::SEA_LEVEL;
            for near in land.survey.around(home, place.at, if afloat { 3 } else { 1 }) {
                if taken.contains(&near) || (afloat && land.is_wet(near)) {
                    continue;
                }
                if !afloat {
                    land.survey.sit(near, Some(place.at));
                }
                cell = Some((near, !afloat));
                break;
            }
        }
        self.web.joint_of.push(None);
        if let Some((cell, _)) = cell {
            let at = land.survey.at(cell);
            self.web.seat(&mut land, self.seats.len() as u32, at);
        }
        self.seats.push(Seat { place, cell });
        self.index.insert(place.id, self.seats.len() - 1);
        self.seats.len() - 1
    }

    /// Counts the traffic, gives up the roads nobody uses, and counts it again.
    fn settle(&mut self, ground: &dyn Ground, waters: &dyn Waters, tenure: &dyn Tenure) {
        self.graph();
        let survey = &mut self.survey;
        let mut land = Land { survey, ground, waters, tenure, before_claims: false, fresh: 1.0, rules: &self.rules };
        for road in self.net.idle() {
            for &piece in &self.net.stretches[road as usize].pieces {
                self.web.remove(&mut land, piece);
            }
        }
        self.web.heal(&mut land);
        self.web.close_up();
        self.mark_roads(ground, waters, tenure);
        self.graph();
        self.revision += 1;
    }

    /// Tells the survey afresh where every road runs.
    fn mark_roads(&mut self, ground: &dyn Ground, waters: &dyn Waters, tenure: &dyn Tenure) {
        self.survey.clear_roads();
        let survey = &mut self.survey;
        let mut land = Land { survey, ground, waters, tenure, before_claims: false, fresh: 1.0, rules: &self.rules };
        for id in 0..self.web.pieces.len() as u32 {
            if self.web.pieces[id as usize].is_some() {
                self.web.mark_steps(&mut land, id);
            }
        }
    }

    fn people(&self) -> Vec<f64> {
        self.seats.iter().map(|s| s.place.people).collect()
    }

    /// Makes the graph from the web and counts its traffic.
    fn graph(&mut self) {
        self.net = network::build(&self.web, &self.rules);
        self.node_of = vec![None; self.seats.len()];
        for (n, node) in self.net.nodes.iter().enumerate() {
            if let Some(place) = node.place {
                self.node_of[place as usize] = Some(n as u32);
            }
        }
        self.net.count_traffic(&self.people(), &self.rules);
    }

    /// Founds a place and joins it to the roads. The roads there are stay as they
    /// lie, but for any the new ones leave idle, which are given up. False, and nothing done, if there is a place with this id already.
    pub fn add_place(&mut self, place: Place, ground: &dyn Ground, waters: &dyn Waters, tenure: &dyn Tenure) -> bool {
        if self.index.contains_key(&place.id) {
            return false;
        }
        self.survey.ask_again();
        let new = self.seat(place, ground, waters, tenure);
        if let Some((cell, _)) = self.seats[new].cell {
            let mut desk = Desk::default();
            let survey = &mut self.survey;
            let mut land = Land { survey, ground, waters, tenure, before_claims: false, fresh: 1.0, rules: &self.rules };
            // A place beside a road has a spur to it before anything else.
            let at = land.survey.at(cell);
            if self.web.spot_of(new as u32).is_none()
                && let Some(spot) = self.web.nearest(at, BESIDE)
                && !course::blocked(&land, at, spot.at)
            {
                self.web.connect(&mut land, &course::End::Fixed(at), &[], &course::End::Fixed(spot.at));
            }
            let near = nearest(&mut land, &mut desk, &self.seats, cell, new);
            let mut ways: Vec<Wanted> =
                near.into_iter().map(|(price, i)| Wanted { price, a: new as u32, b: i }).collect();
            // The nearest is always joined; the rest where it is worth while.
            ways.sort_by(|a, b| a.price.total_cmp(&b.price).then(a.b.cmp(&b.b)));
            join_wanted(&mut land, &mut desk, &mut self.web, &self.seats, &ways, worth_while);
        }
        self.settle(ground, waters, tenure);
        true
    }

    /// Opens a bridge over the water nearest to a point, in place of a ford or ferry if
    /// there is one within 300 m, and lets roads use it where it is
    /// worth their while; roads it leaves idle are given up. The crossing's id, whether or
    /// not a road goes over it, or `None` if there is no water there to bridge.
    pub fn add_bridge(&mut self, at: DVec2, ground: &dyn Ground, waters: &dyn Waters, tenure: &dyn Tenure) -> Option<CrossingId> {
        let (id, _) = self.bridge(at, ground, waters, tenure)?;
        self.settle(ground, waters, tenure);
        Some(id)
    }

    /// Puts the bridge there and makes the roads to it. Gives the places looked at on each
    /// side.
    fn bridge(
        &mut self,
        at: DVec2,
        ground: &dyn Ground,
        waters: &dyn Waters,
        tenure: &dyn Tenure,
    ) -> Option<(CrossingId, Vec<u32>)> {
        self.survey.ask_again();
        let survey = &mut self.survey;
        let mut land = Land { survey, ground, waters, tenure, before_claims: false, fresh: 1.0, rules: &self.rules };
        let home = land.survey.cell_at(at)?;
        let old = self.web.crossing_near(at, 300.0);
        let at = old.map_or(at, |id| self.web.crossings[&id].at);
        // The step over the water whose road would pass nearest the bridge.
        let mut best: Option<(f64, Bridge)> = None;
        let mut steps = Vec::new();
        for cell in land.survey.around(home, at, 2) {
            if land.is_wet(cell) {
                continue;
            }
            land.steps(cell, &mut steps);
            for &(step, _) in &steps {
                let (a, b) = land.survey.ends(step);
                if a != cell || land.is_wet(b) {
                    continue;
                }
                let (p, q) = (land.survey.at(a), land.survey.at(b));
                for (which, water) in waters.crossings(p, q).iter().enumerate() {
                    let off = water.at.distance(at);
                    let round = p.distance(at) + at.distance(q) + off;
                    if off <= land.survey.cell() && best.is_none_or(|(d, _)| round < d) {
                        let bridge = Bridge { at, step, which: which as u32, id: CrossingId(u32::MAX) };
                        // Another water on the same step may still bar it.
                        land.survey.bridges.push(bridge);
                        let open = land.open(step);
                        land.survey.bridges.pop();
                        if open {
                            best = Some((round, bridge));
                        }
                    }
                }
            }
        }
        let (_, mut bridge) = best?;
        bridge.id = match old {
            Some(id) => {
                self.web.bridge_over(id, &self.rules);
                id
            }
            None => self.web.take_crossing(),
        };
        land.survey.bridges.retain(|b| (b.step, b.which) != (bridge.step, bridge.which));
        land.survey.add_bridge(bridge);
        land.fresh = land.rules.approach;
        let (u, v) = land.survey.ends(bridge.step);
        let over = land.cost(bridge.step);
        let mut desk = Desk::default();
        let from_u = nearest(&mut land, &mut desk, &self.seats, u, usize::MAX);
        let from_v = nearest(&mut land, &mut desk, &self.seats, v, usize::MAX);
        let mut ways = Vec::new();
        for &(du, a) in &from_u {
            for &(dv, b) in &from_v {
                // Not a place that reaches both ends without the bridge.
                let shorter = |list: &[(f64, u32)], i: u32, d: f64| list.iter().all(|x| x.1 != i || d <= x.0);
                if a != b && shorter(&from_v, a, du) && shorter(&from_u, b, dv) {
                    ways.push(Wanted { price: du + over + dv, a, b });
                }
            }
        }
        ways.sort_by(|x, y| x.price.total_cmp(&y.price).then((x.a, x.b).cmp(&(y.a, y.b))));
        join_wanted(&mut land, &mut desk, &mut self.web, &self.seats, &ways, |rules, _, way, round| {
            round >= rules.bridge_detour * way.price
        });
        let mut near: Vec<u32> = from_u.iter().chain(&from_v).map(|n| n.1).collect();
        near.sort_unstable();
        near.dedup();
        Some((bridge.id, near))
    }

    /// Changes how many people a place has. Traffic and classes follow at the next
    /// [`Roads::recount`].
    pub fn set_people(&mut self, id: TownId, people: f64) {
        if let Some(&i) = self.index.get(&id) {
            self.seats[i].place.people = people;
        }
    }

    /// Counts the traffic again and gives each stretch the class it has earned, making and
    /// dropping no roads.
    pub fn recount(&mut self) {
        let people = self.people();
        self.net.count_traffic(&people, &self.rules);
        self.revision += 1;
    }

    /// What a saved game keeps.
    pub fn record(&self) -> Record {
        let pieces = self.web.pieces.iter().flatten().map(|p| PieceRecord {
            ends: p.ends,
            line: p.line.iter().map(|at| at.to_array()).collect(),
            marks: p.marks.clone(),
            hard: p.hard,
            length: p.length,
            going: p.going,
            climb: p.climb,
            cost: p.cost,
        });
        let crossings = self.web.crossings.values().map(|c| CrossingRecord {
            id: c.id,
            at: c.at.to_array(),
            kind: c.kind,
            shut: c.shut,
            hours: c.hours,
            toll: c.toll,
            width: c.width,
            depth: c.depth,
            banks: c.banks.map(|b| b.to_array()),
        });
        Record {
            places: self.seats.iter().map(|s| (s.place.id, s.place.at.to_array(), s.place.people, s.cell)).collect(),
            bridges: self.survey.bridges.iter().map(|b| (b.at.to_array(), b.step, b.which, b.id)).collect(),
            joints: self.web.joints.iter().map(|j| (j.at.to_array(), j.place)).collect(),
            pieces: pieces.collect(),
            crossings: crossings.collect(),
            next_crossing: self.web.next_crossing,
        }
    }

    /// The roads a record was taken from, on the same ground and water and by the same
    /// rules.
    pub fn restore(record: &Record, ground: &dyn Ground, waters: &dyn Waters, tenure: &dyn Tenure, half: f64, rules: &Rules) -> Roads {
        let mut roads = Roads::bare(half, rules);
        let at = DVec2::from_array;
        for &(id, place, people, cell) in &record.places {
            let place = Place { id, at: at(place), people };
            if let Some((cell, true)) = cell {
                roads.survey.sit(cell, Some(place.at));
            }
            roads.index.insert(id, roads.seats.len());
            roads.seats.push(Seat { place, cell });
        }
        for &(spot, step, which, id) in &record.bridges {
            roads.survey.add_bridge(Bridge { at: at(spot), step, which, id });
        }
        let web = &mut roads.web;
        web.next_crossing = record.next_crossing;
        web.joint_of = vec![None; record.places.len()];
        for (i, &(spot, place)) in record.joints.iter().enumerate() {
            web.joints.push(Joint { at: at(spot), place, pieces: Vec::new() });
            if let Some(place) = place {
                web.joint_of[place as usize] = Some(i as u32);
            }
        }
        for c in &record.crossings {
            let crossing = CrossingPlace {
                id: c.id,
                at: at(c.at),
                kind: c.kind,
                shut: c.shut,
                hours: c.hours,
                toll: c.toll,
                width: c.width,
                depth: c.depth,
                banks: c.banks.map(at),
                stretch: 0,
                traffic: 0.0,
            };
            web.crossings.insert(c.id, crossing);
        }
        for (i, p) in record.pieces.iter().enumerate() {
            web.pieces.push(Some(Piece {
                ends: p.ends,
                line: p.line.iter().map(|spot| at(*spot)).collect(),
                marks: p.marks.clone(),
                hard: p.hard,
                length: p.length,
                going: p.going,
                climb: p.climb,
                cost: p.cost,
            }));
            web.joints[p.ends[0] as usize].pieces.push(i as u32);
            if p.ends[1] != p.ends[0] {
                web.joints[p.ends[1] as usize].pieces.push(i as u32);
            }
            web.index(i as u32);
        }
        roads.mark_roads(ground, waters, tenure);
        roads.graph();
        roads.revision += 1;
        roads
    }
}

/// Metres from a road at which a new place is beside it.
const BESIDE: f64 = 150.0;

/// Two places that might be joined, by index, and the price of the way between them.
#[derive(Clone, Copy, Debug)]
struct Wanted {
    price: f64,
    a: u32,
    b: u32,
}

/// Whether a second way is worth making between places when there is one already.
fn worth_while(rules: &Rules, seats: &[Seat], way: Wanted, round: f64) -> bool {
    let trade =
        rules.trade(seats[way.a as usize].place.people, seats[way.b as usize].place.people, way.price);
    round >= rules.most_detour * way.price
        || (round >= rules.least_detour * way.price && trade * (round - way.price) >= rules.worth * way.price)
}

/// Sends the trade of neighbours over the country, before there is any road, and lets it
/// wear the ground; then again over the worn ground, where the ways of some will have been
/// drawn to the ways of others, while ground that is no longer used recovers. Every way of
/// a round is found over the same ground, so the order they are taken in does not matter.
fn wear_ways(land: &mut Land, desk: &mut Desk, seats: &[Seat], ranked: &[usize]) {
    let rules = land.rules;
    if ranked.len() < 3 || rules.wear_rounds == 0 {
        return;
    }
    let cell = |i: usize| seats[i].cell.expect("only places with a grid point are joined").0;
    land.survey.worn = vec![0.0; land.survey.size()];
    let mut other = Desk::default();
    for _ in 0..rules.wear_rounds {
        land.survey.price_all(rules);
        let sight = land.sight();
        // The chief towns among themselves, and everybody.
        let by = |desk: &mut Desk, part: f64| {
            let members = &ranked[..((ranked.len() as f64 * part).ceil() as usize).min(ranked.len())];
            if members.len() < 2 {
                return Vec::new();
            }
            let cells: Vec<u32> = members.iter().map(|&i| cell(i)).collect();
            let mut worn: Vec<(u32, f64)> = Vec::new();
            sight.spread(desk, &cells);
            for (price, a, b, step) in sight.borders(desk) {
                let people = |i: u32| seats[members[i as usize]].place.people;
                let trade = rules.trade(people(a), people(b), price);
                let (p, q) = sight.survey.ends(step);
                for end in [p, q] {
                    worn.extend(survey::traced(sight.survey, desk, end).into_iter().map(|cell| (cell, trade)));
                }
            }
            worn
        };
        let (chief, all) = std::thread::scope(|scope| {
            let chief = scope.spawn(|| by(&mut other, rules.ranks[0]));
            let all = by(desk, 1.0);
            (chief.join().expect("a search does not fail"), all)
        });
        let mut over: BTreeMap<u32, f64> = BTreeMap::new();
        for (cell, trade) in chief.into_iter().chain(all) {
            *over.entry(cell).or_insert(0.0) += trade;
        }
        land.survey.worn.iter_mut().for_each(|w| *w *= rules.wear_kept);
        for (cell, wagons) in over {
            land.survey.wear(cell, wagons as f32 * (1.0 - rules.wear_kept));
        }
    }
}

/// One round of laying: finds which of these places are neighbours over the ground, and
/// makes the links that join them all and those worth making besides.
fn join_neighbours(
    land: &mut Land,
    desk: &mut Desk,
    web: &mut Web,
    seats: &[Seat],
    members: &[usize],
    joined: &mut Groups,
    links: &mut [Vec<(u32, f64)>],
) {
    let cell = |i: usize| seats[i].cell.expect("only places with a grid point are joined").0;
    let cells: Vec<u32> = members.iter().map(|&i| cell(i)).collect();
    land.spread(desk, &cells, |_, _| false);
    let mut chosen: Vec<(f64, Wanted)> = Vec::new();
    for (price, a, b, _) in land.borders(desk) {
        let way = Wanted { price, a: members[a as usize] as u32, b: members[b as usize] as u32 };
        let needed = joined.join(way.a, way.b);
        if needed || worth_while(land.rules, seats, way, by_links(links, way)) {
            links[way.a as usize].push((way.b, price));
            links[way.b as usize].push((way.a, price));
            let trade =
                land.rules.trade(seats[way.a as usize].place.people, seats[way.b as usize].place.people, price);
            chosen.push((trade, way));
        }
    }
    // The busiest first, for the others to join.
    chosen.sort_by(|x, y| y.0.total_cmp(&x.0).then((x.1.a, x.1.b).cmp(&(y.1.a, y.1.b))));
    for (_, way) in chosen {
        make_road(web, land, desk, [way.a, way.b], [cell(way.a as usize), cell(way.b as usize)]);
    }
}

/// The price of going from one place to another by the links chosen so far, looking no
/// further than would settle whether another is worth making.
fn by_links(links: &[Vec<(u32, f64)>], way: Wanted) -> f64 {
    let mut heap = std::collections::BinaryHeap::from([survey::Next { rank: 0.0, cell: way.a }]);
    let mut best: BTreeMap<u32, f64> = BTreeMap::from([(way.a, 0.0)]);
    while let Some(survey::Next { rank, cell }) = heap.pop() {
        if cell == way.b {
            return rank;
        }
        if rank > best[&cell] || rank > way.price * FAR_ROUND {
            continue;
        }
        for &(next, price) in &links[cell as usize] {
            let total = rank + price;
            if best.get(&next).is_none_or(|b| total < *b) {
                best.insert(next, total);
                heap.push(survey::Next { rank: total, cell: next });
            }
        }
    }
    way.price * FAR_ROUND
}

/// Times the direct way at which a way round is as bad as any: only the time a search
/// takes hangs on it.
const FAR_ROUND: f64 = 20.0;

/// The places nearest a grid point over the ground, with the price of the way to each.
fn nearest(land: &mut Land, desk: &mut Desk, seats: &[Seat], from: u32, but: usize) -> Vec<(f64, u32)> {
    let sits: BTreeMap<u32, u32> =
        seats.iter().enumerate().filter_map(|(i, s)| s.cell.map(|c| (c.0, i as u32))).collect();
    let mut found = Vec::new();
    let most = land.rules.neighbours;
    land.spread(desk, &[from], |cell, price| {
        if let Some(&i) = sits.get(&cell)
            && i as usize != but
        {
            found.push((price, i));
        }
        found.len() >= most
    });
    found
}

/// Makes each of these ways in turn, if by then the roads there are do not join its two
/// places or go so far round that another is wanted.
fn join_wanted(
    land: &mut Land,
    desk: &mut Desk,
    web: &mut Web,
    seats: &[Seat],
    ways: &[Wanted],
    wanted: impl Fn(&Rules, &[Seat], Wanted, f64) -> bool,
) {
    for &way in ways {
        let cell = |i: u32| seats[i as usize].cell.expect("a place that was reached has a grid point").0;
        let reuse = land.rules.reuse;
        let round = match (web.spot_of(way.a), web.spot_of(way.b)) {
            // No further than would settle it.
            (Some(a), Some(b)) => web.apart(a, b, way.price * FAR_ROUND / reuse, |p| p.cost).map(|c| c * reuse),
            _ => None,
        };
        if round.is_none_or(|round| wanted(land.rules, seats, way, round)) {
            make_road(web, land, desk, [way.a, way.b], [cell(way.a), cell(way.b)]);
        }
    }
}
