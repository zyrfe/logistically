//! The industry tables as the game uses them, after loading: recipes, works kinds with
//! their tiers, deposit kinds, made-on-site items, and what this subsystem knows about
//! each commodity beyond the shared [`Catalog`](logistically_core::Catalog) entry.
//!
//! Everything here is resolved: keys have become ids, dollars have become [`Money`].
//! Build it with [`crate::load`].
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use logistically_core::{CommodityId, Money};

use crate::tuning;

macro_rules! local_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
        pub struct $name(pub u16);

        impl $name {
            pub fn index(self) -> usize {
                self.0 as usize
            }
        }
    };
}

local_id!(
    /// A recipe in [`IndustryData::recipes`].
    RecipeId
);
local_id!(
    /// A kind of works in [`IndustryData::works`].
    WorksKindId
);
local_id!(
    /// A kind of deposit in [`IndustryData::deposits`].
    DepositKindId
);
local_id!(
    /// An input made inside the works that uses it, in [`IndustryData::on_site`].
    OnSiteId
);

/// Who ends up consuming a commodity outside the recipe tables. A commodity with no
/// final use must be an input to something, or validation calls it an orphan.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum FinalUse {
    /// Building and running the railway: rails, sleepers, fuel, rolling stock.
    Railway,
    /// Households and town businesses.
    Town,
    /// Building works, bridges, roads and buildings of any kind.
    Construction,
    /// Sold out of the modelled region.
    Export,
    /// Burned in power stations.
    Power,
    /// Shipyards, ships' bunkers and stores, shipping lines.
    Shipping,
}

/// What the industry data says about a commodity, beyond its catalog entry.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Good {
    pub id: CommodityId,
    /// The data file (without extension) it was defined in, which names its chain.
    pub chain: String,
    pub final_use: Vec<FinalUse>,
    /// Part of a declared recycling loop: it may be both an ancestor and a descendant
    /// of the same recipe (scrap into steel, steel into scrap).
    pub recycled: bool,
    pub note: String,
}

/// An input made inside the works that consumes it (oxygen at a steelworks). It is
/// shown in recipes so the chain reads true, but it is not cargo, has no stock and is
/// not in the catalog.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct OnSiteItem {
    pub id: OnSiteId,
    pub key: String,
    pub name: String,
    /// Free text: "t", "MWh".
    pub unit: String,
    pub note: String,
    pub chain: String,
}

/// One process: inputs to outputs, per run.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Recipe {
    pub id: RecipeId,
    pub key: String,
    pub name: String,
    /// The year the process became practical.
    pub year: i32,
    /// Work units one run takes. A tier's capacity is work units per day.
    pub work: f64,
    /// Cargo consumed per run.
    pub inputs: Vec<(CommodityId, f64)>,
    /// Made-on-site inputs per run; shown, never stocked.
    pub on_site: Vec<(OnSiteId, f64)>,
    /// Cargo produced per run. The first is the main product.
    pub outputs: Vec<(CommodityId, f64)>,
    /// For extraction: the kind of deposit worked, and how much of it one run uses up.
    pub extracts: Option<(DepositKindId, f64)>,
    pub note: String,
    pub chain: String,
}

impl Recipe {
    pub fn main_output(&self) -> CommodityId {
        self.outputs[0].0
    }

    pub fn input_amount(&self, commodity: CommodityId) -> f64 {
        self.inputs
            .iter()
            .filter(|(c, _)| *c == commodity)
            .map(|(_, q)| q)
            .sum()
    }

    pub fn output_amount(&self, commodity: CommodityId) -> f64 {
        self.outputs
            .iter()
            .filter(|(c, _)| *c == commodity)
            .map(|(_, q)| q)
            .sum()
    }
}

/// Money and materials, for building or upgrading.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Cost {
    pub money: Money,
    pub materials: Vec<(CommodityId, f64)>,
}

/// One level of a works kind.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Tier {
    pub name: String,
    /// The first year this tier can be built or upgraded to.
    pub year: i32,
    pub recipes: Vec<RecipeId>,
    /// Work units per day at full staffing.
    pub capacity: f64,
    pub workers: u32,
    /// Cost of building this tier new.
    pub cost: Cost,
    /// Cost of upgrading to this tier from the one before, when the data names it;
    /// otherwise [`tuning::UPGRADE_FRACTION`] of `cost`.
    pub upgrade_cost: Option<Cost>,
    /// Consumables burned per work unit whichever recipe runs: pit props, motor fuel,
    /// explosives, fertiliser.
    pub supplies: Vec<(CommodityId, f64)>,
}

/// A kind of works, with its tiers in upgrade order.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct WorksKind {
    pub id: WorksKindId,
    pub key: String,
    pub name: String,
    pub note: String,
    pub tiers: Vec<Tier>,
    pub chain: String,
}

impl WorksKind {
    /// What it costs to build tier `tier` new. `None` if there is no such tier.
    pub fn build_cost(&self, tier: usize) -> Option<&Cost> {
        self.tiers.get(tier).map(|t| &t.cost)
    }

    /// What it costs to upgrade from tier `tier - 1` to `tier`. `None` for the first
    /// tier or one that does not exist.
    pub fn upgrade_cost(&self, tier: usize) -> Option<Cost> {
        if tier == 0 {
            return None;
        }
        let t = self.tiers.get(tier)?;
        Some(t.upgrade_cost.clone().unwrap_or_else(|| {
            Cost {
                money: t.cost.money.scaled(tuning::UPGRADE_FRACTION),
                materials: t
                    .cost
                    .materials
                    .iter()
                    .map(|(c, q)| (*c, q * tuning::UPGRADE_FRACTION))
                    .collect(),
            }
        }))
    }

    /// The best tier that can be built in `year`, if any.
    pub fn best_tier_in(&self, year: i32) -> Option<usize> {
        self.tiers.iter().rposition(|t| t.year <= year)
    }

    /// Every recipe any tier runs, each once, in first-appearance order.
    pub fn all_recipes(&self) -> Vec<RecipeId> {
        let mut out = Vec::new();
        for tier in &self.tiers {
            for r in &tier.recipes {
                if !out.contains(r) {
                    out.push(*r);
                }
            }
        }
        out
    }
}

/// A kind of natural resource that can be found, claimed and worked.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct DepositKind {
    pub id: DepositKindId,
    pub key: String,
    pub name: String,
    /// What the size is counted in: "t of ore", "m3 of standing timber", "ha".
    pub unit: String,
    /// Range a generated deposit's size falls in.
    pub size: (f64, f64),
    /// Range a generated deposit's grade falls in. Grade multiplies output per worker.
    pub grade: (f64, f64),
    /// Fraction of its full size a cut-over deposit grows back each year (forests).
    pub regrowth: f64,
    /// Land and water: worked, never used up.
    pub inexhaustible: bool,
    pub note: String,
    pub chain: String,
}

/// The whole loaded industry data set.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct IndustryData {
    pub goods: BTreeMap<CommodityId, Good>,
    pub on_site: Vec<OnSiteItem>,
    pub recipes: Vec<Recipe>,
    pub works: Vec<WorksKind>,
    pub deposits: Vec<DepositKind>,
    /// Data file names without extension, in load order.
    pub chains: Vec<String>,
}

impl IndustryData {
    pub fn recipe(&self, id: RecipeId) -> Option<&Recipe> {
        self.recipes.get(id.index())
    }

    pub fn recipe_by_key(&self, key: &str) -> Option<&Recipe> {
        self.recipes.iter().find(|r| r.key == key)
    }

    pub fn works_kind(&self, id: WorksKindId) -> Option<&WorksKind> {
        self.works.get(id.index())
    }

    pub fn works_by_key(&self, key: &str) -> Option<&WorksKind> {
        self.works.iter().find(|w| w.key == key)
    }

    pub fn deposit_kind(&self, id: DepositKindId) -> Option<&DepositKind> {
        self.deposits.get(id.index())
    }

    pub fn deposit_by_key(&self, key: &str) -> Option<&DepositKind> {
        self.deposits.iter().find(|d| d.key == key)
    }

    pub fn on_site_item(&self, id: OnSiteId) -> Option<&OnSiteItem> {
        self.on_site.get(id.index())
    }

    /// Industry facts about a commodity; `None` for commodities some other subsystem
    /// put in the catalog (passengers, say).
    pub fn good(&self, id: CommodityId) -> Option<&Good> {
        self.goods.get(&id)
    }

    /// Recipes that output `commodity`.
    pub fn producers(&self, commodity: CommodityId) -> impl Iterator<Item = &Recipe> {
        self.recipes
            .iter()
            .filter(move |r| r.outputs.iter().any(|(c, _)| *c == commodity))
    }

    /// Recipes that take `commodity` as an input.
    pub fn consumers(&self, commodity: CommodityId) -> impl Iterator<Item = &Recipe> {
        self.recipes
            .iter()
            .filter(move |r| r.inputs.iter().any(|(c, _)| *c == commodity))
    }

    /// Works kinds, with tier indices, whose tiers run `recipe`.
    pub fn works_running(&self, recipe: RecipeId) -> Vec<(WorksKindId, usize)> {
        let mut out = Vec::new();
        for kind in &self.works {
            for (i, tier) in kind.tiers.iter().enumerate() {
                if tier.recipes.contains(&recipe) {
                    out.push((kind.id, i));
                }
            }
        }
        out
    }

    /// The earliest year any works tier can run `recipe`: the later of the recipe's own
    /// year and the earliest tier listing it. `None` if no tier runs it.
    pub fn first_run_year(&self, recipe: RecipeId) -> Option<i32> {
        let own = self.recipe(recipe)?.year;
        self.works_running(recipe)
            .iter()
            .map(|(k, t)| self.works[k.index()].tiers[*t].year.max(own))
            .min()
    }

    /// The deposit kinds a works kind can be developed on: those its extraction recipes
    /// work. Empty for processing works.
    pub fn deposits_for(&self, kind: WorksKindId) -> Vec<DepositKindId> {
        let mut out = Vec::new();
        if let Some(k) = self.works_kind(kind) {
            for r in k.all_recipes() {
                if let Some((d, _)) = self.recipes[r.index()].extracts
                    && !out.contains(&d)
                {
                    out.push(d);
                }
            }
        }
        out
    }
}
