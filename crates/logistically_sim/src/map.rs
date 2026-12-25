//! Laying out a new game: the home town round the starting track, a few other small
//! towns, and the prospects (businesses that would start if they had transport, each
//! on its deposit or beside the town that would feed it).
//!
//! Everything is drawn from the simulation's seeded random numbers, so a seed always
//! gives the same map.
use crate::rules::ProspectKind;
use crate::{PLAYER, Simulation, TerminalId};
use glam::DVec2;
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;
use logistically_core::{Ground, Money, SiteId, TownId};
use logistically_economy::{BusinessSpec, Need};
use logistically_industry::Deposit;
use logistically_land::Patch;
use logistically_towns::{Origin, P2, PlatPlan, PlotId, Tenure, TownSite};

/// What stands at a site.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum SiteKind {
    /// A town's market, where it buys and sells, at its station square.
    Market(TownId),
    /// A business's works, built or only hoped for. Index into the ventures.
    Works(usize),
    Terminal(TerminalId),
    /// The railway's depot and offices at home, where its own staff work.
    Depot,
}

/// A place on the map that something happens at.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Site {
    pub name: String,
    pub at: DVec2,
    /// Half its length along `heading` and half its width across, in metres.
    pub half: DVec2,
    pub heading: f64,
    pub kind: SiteKind,
}

/// Most attempts made to find dry, fairly level ground for something.
const TRIES: usize = 40;
/// Steepest ground a town or works is put on.
const MAX_SLOPE: f32 = 0.12;

pub(crate) const NAME_STARTS: &[&str] = &[
    "Ash", "Bram", "Cal", "Dun", "Elm", "Fen", "Glen", "Hart", "Iver", "Kes", "Lark", "Marl",
    "Nor", "Oak", "Pell", "Quarr", "Rook", "Sedge", "Thorn", "Wil", "Yew", "Brack", "Cold",
    "Hollin",
];
pub(crate) const NAME_ENDS: &[&str] = &[
    "ford", "ton", "wick", "field", "by", "dale", "stead", "water", "bridge", "well", "hurst",
    "ley", "combe", "moor", "gate", "holm",
];

impl Simulation {
    pub(crate) fn add_site(&mut self, name: String, at: DVec2, half: DVec2, heading: f64, kind: SiteKind) -> SiteId {
        self.land.cover.reserve(Patch { middle: at, heading, half: half + DVec2::splat(self.rules.yard_margin) });
        self.sites.push(Site { name, at, half, heading, kind });
        SiteId(self.sites.len() as u32 - 1)
    }

    /// Keeps trees and boulders off every town plot surveyed since the last call. Plots
    /// are numbered in the order they are surveyed, whichever town they are in.
    pub(crate) fn keep_plots_clear(&mut self) {
        let (behind, beside) = self.rules.plot_margin;
        while let Some(plot) = self.towns.plot(PlotId(self.plots_reserved)) {
            let f = plot.footprint;
            self.land.cover.reserve(Patch {
                middle: DVec2::new(f.centre.x, f.centre.z),
                heading: f.facing.z.atan2(f.facing.x),
                half: DVec2::new(f.depth / 2.0 + behind, f.frontage / 2.0 + beside),
            });
            self.plots_reserved += 1;
        }
    }

    /// A place name not used yet.
    pub(crate) fn place_name(&mut self) -> String {
        for _ in 0..200 {
            let a = NAME_STARTS[self.rng.below(NAME_STARTS.len())];
            let b = NAME_ENDS[self.rng.below(NAME_ENDS.len())];
            let name = format!("{a}{b}");
            if !self.sites.iter().any(|s| s.name.starts_with(&name)) {
                return name;
            }
        }
        format!("Place {}", self.sites.len())
    }

    /// Whether a point is dry and level enough to build on.
    pub(crate) fn buildable(&self, at: DVec2) -> bool {
        let ground = &self.land.terrain;
        let edge = logistically_land::WORLD_HALF * 0.95;
        at.x.abs() < edge
            && at.y.abs() < edge
            && !ground.is_water(at.x, at.y)
            && ground.slope(at.x, at.y, 20.0) <= MAX_SLOPE
            && !self.country_keeps(at)
    }

    /// The first buildable point found near `aim`, searching outward.
    pub(crate) fn ground_near(&mut self, aim: DVec2, spread: f64) -> Option<DVec2> {
        if self.buildable(aim) {
            return Some(aim);
        }
        for i in 0..TRIES {
            let r = spread * (i + 1) as f64 / TRIES as f64;
            let a = self.rng.range(0.0, TAU);
            let p = aim + DVec2::new(a.cos(), a.sin()) * r;
            if self.buildable(p) {
                return Some(p);
            }
        }
        None
    }

    /// A buildable point at a distance in a range from `from`, in any direction, that
    /// passes `ok`.
    pub(crate) fn ground_around(&mut self, from: DVec2, range: (f64, f64), ok: impl Fn(&Self, DVec2) -> bool) -> Option<DVec2> {
        for _ in 0..TRIES * 4 {
            let a = self.rng.range(0.0, TAU);
            let r = self.rng.range(range.0, range.1);
            let p = from + DVec2::new(a.cos(), a.sin()) * r;
            if self.buildable(p) && ok(self, p) {
                return Some(p);
            }
        }
        None
    }

    pub(crate) fn town_centres(&self) -> Vec<DVec2> {
        self.towns.towns().map(|t| DVec2::new(t.centre().x, t.centre().z)).collect()
    }

    /// Lays out the map round the land's starting track.
    pub(crate) fn lay_out_map(&mut self) {
        let start = self.land.track.edges().next().map(|(_, e)| e.segment);
        let (home, heading) = match start {
            Some(s) => (self.land.home, s.heading_at(s.length / 2.0)),
            None => (self.land.home, 0.0),
        };
        let ahead = DVec2::new(heading.cos(), heading.sin());
        let side = DVec2::new(-ahead.y, ahead.x);

        // Home, where the company starts, and its depot.
        let home_households = self.rules.home_households;
        let name = self.place_name();
        let home_town = self
            .found_town(&name, home, heading, home_households)
            .expect("the starting track is on level, dry ground");
        self.home_town = home_town;
        self.depot = self.add_site(format!("{name} depot"), home + side * 40.0, DVec2::new(30.0, 15.0), heading, SiteKind::Depot);
        let _ = self.towns.set_on_line(home_town, true);
        let home_market = self.market_of(home_town);

        // The first prospect, along the line ahead, and the village that would work it.
        let direction = if self.rng.chance(0.5) { 1.0 } else { -1.0 };
        let (near, far) = self.rules.first_prospect_distance;
        let distance = self.rng.range(near, far);
        let aside = self.rules.first_prospect_aside * if self.rng.chance(0.5) { 1.0 } else { -1.0 };
        let aim = home + ahead * direction * distance + side * aside;
        let first = self.rules.first_prospect;
        let mut first_site = None;
        if let Some(at) = self.ground_near(aim, 600.0) {
            let (near, far) = self.rules.village_distance;
            let towns = self.town_centres();
            let village = self.ground_around(at, (near, far), |_, p| towns.iter().all(|t| t.distance(p) > near));
            if let Some(v) = village {
                let name = self.place_name();
                let households = self.rules.village_households;
                let heading = (at - v).to_angle();
                if let Some(town) = self.found_town(&name, v, heading, households) {
                    let _ = self.towns.set_on_line(town, false);
                }
            }
            first_site = Some(self.add_prospect(first, at, heading, home_market, None));
        }

        // A second town off the other end of the starting track: a market further on.
        let (near, far) = self.rules.second_town_distance;
        let distance = self.rng.range(near, far);
        let aim = home - ahead * direction * distance;
        let mut second_market = None;
        if let Some(at) = self.ground_near(aim, 1_000.0) {
            let name = self.place_name();
            let households = self.rng.range(self.rules.town_households.0, self.rules.town_households.1);
            if let Some(town) = self.found_town(&name, at, heading, households) {
                let _ = self.towns.set_on_line(town, false);
                second_market = Some(self.market_of(town));
            }
        }

        // A works at home that would use what the first prospect ships.
        let kind = self.rules.home_prospect;
        let (near, far) = self.rules.home_prospect_distance;
        let aim = home + side * self.rng.range(near, far) * if self.rng.chance(0.5) { 1.0 } else { -1.0 };
        if let (Some(at), Some(market)) = (self.ground_near(aim, 200.0), second_market) {
            let source = first_site.map(|v| self.ventures[v].site);
            self.add_prospect(kind, at, heading, market, source);
        }

        // Other towns, spread out.
        for _ in 0..self.rules.other_towns {
            let spacing = self.rules.town_spacing;
            let towns = self.town_centres();
            let range = self.rules.town_distance;
            let Some(at) = self.ground_around(home, range, |_, p| towns.iter().all(|t| t.distance(p) >= spacing)) else {
                continue;
            };
            let name = self.place_name();
            let households = self.rng.range(self.rules.town_households.0, self.rules.town_households.1);
            let heading = (home - at).to_angle();
            if let Some(town) = self.found_town(&name, at, heading, households) {
                let _ = self.towns.set_on_line(town, false);
            }
        }

        // A deposit far from any town: it can only be worked with a company town.
        let towns = self.town_centres();
        let remote = self.rules.remote_distance;
        let kind = self.rules.remote_prospect;
        if let Some(at) = self.ground_around(home, self.rules.remote_from_home, |_, p| {
            towns.iter().all(|t| t.distance(p) >= remote)
        }) {
            self.add_prospect(kind, at, (home - at).to_angle(), home_market, None);
        }

        // A few more, each selling in the nearest town.
        for i in 0..self.rules.scattered_prospects {
            let kinds = self.rules.scattered_kinds;
            if kinds.is_empty() {
                break;
            }
            let kind = kinds[i % kinds.len()];
            let sites: Vec<DVec2> = self.sites.iter().map(|s| s.at).collect();
            let range = self.rules.scattered_distance;
            let Some(at) = self.ground_around(home, range, |_, p| sites.iter().all(|s| s.distance(p) > 2_000.0)) else {
                continue;
            };
            let market = self.nearest_market(at).unwrap_or(home_market);
            let heading = (self.site_at(market) - at).to_angle();
            self.add_prospect(kind, at, heading, market, None);
        }

        // Founding and settling are the map's starting state, not news.
        self.towns.take_events();
        let _ = self.economy.take_events();
    }

    /// Plats a town round a station point and settles its first households.
    fn found_town(&mut self, name: &str, at: DVec2, heading: f64, households: f64) -> Option<TownId> {
        self.found_town_as(None, name, at, heading, households)
    }

    /// The same for one of the country's settlements, which keeps its number.
    pub(crate) fn found_town_as(&mut self, id: Option<TownId>, name: &str, at: DVec2, heading: f64, households: f64) -> Option<TownId> {
        let townsite_company = self.new_party();
        let residents = self.new_party();
        let plan = [PlatPlan::TTown, PlatPlan::Orthogonal, PlatPlan::Symmetric][self.rng.below(3)];
        let site = TownSite {
            name: name.to_string(),
            station: P2::new(at.x, at.y),
            track_heading: heading,
            plan,
            townsite_company,
            railway: PLAYER,
            residents,
            tenure: Tenure::PublicDomain,
        };
        let now = self.now();
        let ground = &self.land.terrain;
        let town = match id {
            Some(id) => self.towns.found_town_as(id, &site, ground, now),
            None => self.towns.found_town(&site, ground, now),
        };
        let town = town.ok()?;
        let people = (households * logistically_towns::tuning::HOUSEHOLD_SIZE).round() as u32;
        let _ = self.towns.arrive(town, Origin::OffMap, people);
        let market = self.add_site(name.to_string(), at, DVec2::new(40.0, 25.0), heading, SiteKind::Market(town));
        let jobs = households * self.rules.hinterland_jobs_per_household;
        self.people.hinterland.push(crate::people::Hinterland {
            site: market,
            town,
            openings: [
                (jobs * (1.0 - logistically_towns::tuning::DEFAULT_SKILLED_SHARE)).round() as u32,
                (jobs * logistically_towns::tuning::DEFAULT_SKILLED_SHARE).round() as u32,
            ],
        });
        Some(town)
    }

    /// A town's market site.
    pub(crate) fn market_of(&self, town: TownId) -> SiteId {
        let i = self
            .sites
            .iter()
            .position(|s| s.kind == SiteKind::Market(town))
            .expect("every town has a market");
        SiteId(i as u32)
    }

    pub(crate) fn nearest_market(&self, at: DVec2) -> Option<SiteId> {
        self.sites
            .iter()
            .enumerate()
            .filter(|(_, s)| matches!(s.kind, SiteKind::Market(t) if self.towns.town(t).is_some_and(|t| t.housed_for().is_none())))
            .min_by(|a, b| a.1.at.distance(at).total_cmp(&b.1.at.distance(at)))
            .map(|(i, _)| SiteId(i as u32))
    }

    /// Puts a prospect on the map: its site, its deposit, and the business that would
    /// run it, with what it would ship to `market` and (for a works that uses
    /// something) take in from `source`. Returns its venture index.
    pub(crate) fn add_prospect(&mut self, kind: ProspectKind, at: DVec2, heading: f64, market: SiteId, source: Option<SiteId>) -> usize {
        let data = &self.industry;
        let works_kind = data.works_by_key(kind.works).expect("the prospect's works kind is in the data");
        let recipe = data.recipe_by_key(kind.recipe).expect("the prospect's recipe is in the data").clone();
        let year = self.calendar().date(self.now()).year;
        let tier_index = works_kind.best_tier_in(year).unwrap_or(0);
        let tier = works_kind.tiers[tier_index].clone();
        let works_id = works_kind.id;
        let deposit = recipe
            .extracts
            .and_then(|(d, _)| data.deposit_kind(d))
            .cloned()
            .map(|d| Deposit::generate(&d, &mut self.rng));

        let place = self.country_name_for(at, kind.suffix).unwrap_or_else(|| self.place_name());
        let name = format!("{place} {}", kind.suffix);
        let index = self.ventures.len();
        let (along, across) = self.rules.works_size;
        let site = self.add_site(name.clone(), at, DVec2::new(along, across) / 2.0, heading, SiteKind::Works(index));

        let runs_per_month = tier.capacity / recipe.work.max(1e-9) * self.rules.days_per_month;
        let price = |key: &str| self.rules.price(key).copied();
        let mut needs = Vec::new();
        let main = recipe.main_output();
        let main_key = self.catalog.get(main).key.clone();
        if let Some(p) = price(&main_key) {
            needs.push(Need::output(
                main,
                market,
                runs_per_month * recipe.output_amount(main),
                Money::dollars(p.market),
                Money::dollars(p.make),
            ));
        }
        if let Some(from) = source {
            for &(c, per_run) in &recipe.inputs {
                let key = self.catalog.get(c).key.clone();
                if let Some(p) = price(&key) {
                    needs.push(Need::input(
                        c,
                        from,
                        runs_per_month * per_run,
                        Money::dollars(p.market),
                        Money::dollars(p.worth_as_input),
                    ));
                }
            }
        }

        let capital = tier.cost.money;
        let fixed = self.rules.works_month_costs(tier.workers, capital);
        let working_capital = fixed.scaled(self.rules.working_capital_months);
        let capital = capital + working_capital;
        let party = self.new_party();
        let promoters = self.new_party();
        let spec = BusinessSpec {
            party,
            name: name.clone(),
            site,
            needs,
            fixed_per_month: fixed,
            capital_required: capital,
            cash: capital.scaled(kind.promoters_share),
            founder: promoters,
            operating: false,
        };
        let business = self.economy.add_business(spec).expect("a generated business is well formed");
        let _ = self.economy.set_working_capital(business, working_capital);
        self.ventures.push(crate::ventures::Venture::new(kind, works_id, tier_index, recipe.id, site, business, deposit));
        index
    }

}
