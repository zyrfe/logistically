//! The towns: where they are, how large, and why they are there.
//!
//! Every cell of the survey has its own luck, drawn from the seed and the cell alone. The
//! cells are taken in the order of the people each could keep times its luck. Each in turn
//! becomes a town if it is far enough from those already there, at a size cut down by the
//! trade its larger neighbours take. So a few large places come first, well apart, and
//! smaller ones fill the country between them. A luck of its own for each cell also means
//! that a new mine or junction changes the towns near it and not those across the map.
use glam::DVec2;
use logistically_core::Rng;
use serde::{Deserialize, Serialize};

use super::rules::Rules;
use super::survey::{Cell, Viability, Way};
use crate::field::Field;

/// What size of place it is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum Rank {
    Hamlet,
    Village,
    MarketTown,
    City,
}

impl Rank {
    pub fn of(people: f64, rules: &Rules) -> Rank {
        if people >= rules.city {
            Rank::City
        } else if people >= rules.market_town {
            Rank::MarketTown
        } else if people >= rules.village {
            Rank::Village
        } else {
            Rank::Hamlet
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Rank::Hamlet => "Hamlet",
            Rank::Village => "Village",
            Rank::MarketTown => "Market town",
            Rank::City => "City",
        }
    }
}

/// A place where people live.
#[derive(Clone, PartialEq, Debug)]
pub struct Settlement {
    pub at: DVec2,
    pub people: f64,
    pub rank: Rank,
    /// Why it is there, the chief reason first: "Sheltered coast", "Good ploughland".
    pub reasons: Vec<String>,
}

/// A place somebody has cause to start a town later on: a ferry landing, a new station.
#[derive(Clone, PartialEq, Debug)]
pub struct Proposal {
    pub at: DVec2,
    /// How much it draws beyond what the country itself would keep there, 0 to 1. At 1 it
    /// keeps `Rules::attraction_people`.
    pub pull: f64,
    /// What to say of it: "Ferry over the river".
    pub words: String,
}

/// A stream of numbers that belongs to one cell and one seed.
fn luck_of(seed: u64, ix: u64, iz: u64) -> Rng {
    Rng::new(Rng::new(seed).next_u64()).fork(ix << 32 | iz)
}

/// The luck of a place's size, about 1: the logarithm is spread as a bell curve, cut off
/// at two and a half deviations.
fn size_luck(rng: &mut Rng, rules: &Rules) -> f64 {
    let bell = (-2.0 * (1.0 - rng.unit()).ln()).sqrt() * (std::f64::consts::TAU * rng.unit()).cos();
    (rules.luck * bell.clamp(-2.5, 2.5)).exp()
}

/// What is left of a place's trade beside a town of this many people this far off.
fn left_by(people: f64, distance: f64, rules: &Rules) -> f64 {
    let reach = rules.shadow * (people / 1000.0).powf(rules.shadow_growth);
    (1.0 - (-distance / reach).exp()).powf(rules.shadow_weight)
}

/// Shadows are not followed past this many of their reaches: under 3 in 100 is taken.
const SHADOW_ENDS: f64 = 4.0;

fn reasons(viability: &Viability, cell: &Cell, at: DVec2) -> Vec<String> {
    let mut weighed: Vec<(f64, String)> = viability
        .attractions()
        .iter()
        .map(|a| (2.0 * a.pull_at(at), a.words.clone()))
        .filter(|(weight, _)| *weight > 0.1)
        .collect();
    for (way, worth) in Way::ALL.iter().zip(cell.ways) {
        if worth > 0.1 {
            weighed.push((f64::from(worth), way.words().into()));
        }
    }
    let land = f64::from(cell.layers.land);
    if cell.irrigated && land > 0.2 {
        weighed.push((0.6 * land, "Land watered by ditch".into()));
    } else if land > 0.3 {
        weighed.push((0.6 * land, if land > 0.6 { "Good ploughland" } else { "Fair ploughland" }.into()));
    } else if cell.pasture > 0.3 {
        weighed.push((0.1, "Grazing".into()));
    }
    if cell.well_watered() {
        weighed.push((0.15, "Water that never fails".into()));
    }
    if weighed.is_empty() {
        weighed.push((0.0, cell.water_words()));
    }
    weighed.sort_by(|a, b| b.0.total_cmp(&a.0));
    weighed.into_iter().map(|(_, words)| words).collect()
}

/// Puts towns on the whole map: the same ones every time for the same seed and country.
pub fn settle(seed: u64, viability: &Viability, rules: &Rules) -> Vec<Settlement> {
    let (good, keeps) = (viability.combined(), viability.people());
    let side = good.side();
    let mut wanted: Vec<(f64, usize, usize)> = Vec::new();
    for iz in 0..side {
        for ix in 0..side {
            let mut rng = luck_of(seed, ix as u64, iz as u64);
            let chance = rules.settled_share * rules.settling.of(f64::from(*good.get(ix, iz)));
            let people = f64::from(*keeps.get(ix, iz)) * size_luck(&mut rng, rules);
            if rng.chance(chance) && people >= rules.fewest_people {
                wanted.push((people, ix, iz));
            }
        }
    }
    wanted.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.2, a.1).cmp(&(b.2, b.1))));

    // For each cell, what the towns so far leave of its trade, and how near the nearest is.
    let mut left: Field<(f32, f32)> = Field::new(good.half(), good.cell(), (1.0, f32::INFINITY));
    let mut towns = Vec::new();
    for (people, ix, iz) in wanted {
        let (share, nearest) = *left.get(ix, iz);
        let here = f64::from(*good.get(ix, iz));
        let spacing = (rules.spacing / here.max(1e-3)).min(rules.widest_spacing);
        let people = people * f64::from(share);
        if f64::from(nearest) < spacing || people < rules.fewest_people {
            continue;
        }
        let cell = viability.cells.get(ix, iz);
        let at = cell.site;
        let reach = SHADOW_ENDS * rules.shadow * (people / 1000.0).powf(rules.shadow_growth);
        let cells = (reach.max(rules.widest_spacing) / good.cell()).ceil() as usize + 1;
        for jz in iz.saturating_sub(cells)..=(iz + cells).min(side - 1) {
            for jx in ix.saturating_sub(cells)..=(ix + cells).min(side - 1) {
                let distance = viability.cells.get(jx, jz).site.distance(at);
                let (share, nearest) = left.get_mut(jx, jz);
                if distance < reach {
                    *share *= left_by(people, distance, rules) as f32;
                }
                *nearest = nearest.min(distance as f32);
            }
        }
        towns.push(Settlement { at, people, rank: Rank::of(people, rules), reasons: reasons(viability, cell, at) });
    }
    towns.sort_by(|a, b| b.people.total_cmp(&a.people));
    towns
}

/// The towns within a distance of a point: exactly those that [`settle`] puts there. The
/// whole map is settled to find them, since a town's size depends on its neighbours and
/// theirs on their own; keep the answer of [`settle`] where many regions will be asked for.
pub fn settle_within(
    seed: u64,
    viability: &Viability,
    rules: &Rules,
    around: DVec2,
    distance: f64,
) -> Vec<Settlement> {
    let mut towns = settle(seed, viability, rules);
    towns.retain(|t| t.at.distance(around) <= distance);
    towns
}

/// Starts towns later on, among those already there, and gives only the new ones. A
/// proposal comes to nothing if it is off the map, in open water, or too near a town, old
/// or new, or if the place would keep too few people. The proposals are taken in order and
/// each town stands exactly where it was proposed.
pub fn settle_more(
    seed: u64,
    existing: &[Settlement],
    proposals: &[Proposal],
    viability: &Viability,
    rules: &Rules,
) -> Vec<Settlement> {
    let mut new: Vec<Settlement> = Vec::new();
    for proposal in proposals {
        let at = proposal.at;
        let Some(cell) = viability.cells.at(at).filter(|c| !c.drowned) else { continue };
        let there = || existing.iter().chain(&new);
        if there().any(|t| t.at.distance(at) < rules.later_spacing) {
            continue;
        }
        let share: f64 = there().map(|t| left_by(t.people, t.at.distance(at), rules)).product();
        let mut rng = luck_of(seed, (at.x.round() as i64 as u64) & 0xFFFF_FFFF, (at.y.round() as i64 as u64) & 0xFFFF_FFFF);
        let country = f64::from(*viability.people().at(at).unwrap_or(&0.0));
        // What the proposal itself draws is not trade that the neighbours can take.
        let drawn = proposal.pull.clamp(0.0, 1.0) * rules.attraction_people;
        let people = (country * share + drawn) * size_luck(&mut rng, rules);
        if people < rules.fewest_people {
            continue;
        }
        let mut why = vec![proposal.words.clone()];
        why.extend(reasons(viability, cell, at));
        new.push(Settlement { at, people, rank: Rank::of(people, rules), reasons: why });
    }
    new
}
