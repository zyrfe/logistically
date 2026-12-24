//! Whole-data-set checks: does every chain hold together?
//!
//! Loading catches bad entries one at a time. These checks look across the whole set:
//! every input is made by something (or made on site), every commodity is both made
//! and used (unless it is a final good), there are no loops except through declared
//! recycling, every recipe is run by some works tier, tier years only go forward, and
//! every tier can be supplied in the year it appears. The shipped data must pass them
//! all; a test enforces it.
use std::{collections::HashMap, fmt};

use logistically_core::{Catalog, CommodityId};

use crate::data::IndustryData;

/// One thing wrong with the data, described with keys a designer can search for.
#[derive(Clone, PartialEq, Debug)]
pub enum Problem {
    /// A recipe input, tier supply or building material that nothing makes.
    Unsupplied { user: String, commodity: String },
    /// A commodity no recipe makes.
    NeverMade { commodity: String },
    /// A commodity nothing uses and that is not marked as a final good.
    Orphan { commodity: String },
    /// A made-on-site item no recipe uses.
    UnusedOnSite { item: String },
    /// Commodities that make each other without going through a recycled commodity.
    Cycle { path: Vec<String> },
    /// A recipe no works tier runs.
    RecipeNotRun { recipe: String },
    /// A deposit kind no recipe works.
    DepositNeverWorked { deposit: String },
    /// A tier dated before the tier it upgrades from.
    TierYearsGoBackwards { works: String, tier: usize },
    /// A tier that runs a recipe from before the recipe was invented.
    TierBeforeRecipe {
        works: String,
        tier: usize,
        recipe: String,
    },
    /// A tier needs something (input, supply or material) that cannot yet be had in
    /// the tier's year. `available` is the first year it can be, if ever.
    NotYetAvailable {
        works: String,
        tier: usize,
        commodity: String,
        available: Option<i32>,
    },
    /// A works kind mixing extraction and processing recipes.
    MixedExtraction { works: String },
    /// A tier whose recipes would feed each other inside the works.
    LoopInsideTier {
        works: String,
        tier: usize,
        commodity: String,
    },
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Problem::Unsupplied { user, commodity } => {
                write!(f, "{user} needs `{commodity}`, which nothing makes")
            }
            Problem::NeverMade { commodity } => write!(f, "nothing makes `{commodity}`"),
            Problem::Orphan { commodity } => {
                write!(f, "nothing uses `{commodity}` and it is not a final good")
            }
            Problem::UnusedOnSite { item } => write!(f, "on-site item `{item}` is never used"),
            Problem::Cycle { path } => write!(f, "cycle: {}", path.join(" -> ")),
            Problem::RecipeNotRun { recipe } => write!(f, "no works runs recipe `{recipe}`"),
            Problem::DepositNeverWorked { deposit } => {
                write!(f, "no recipe works deposit `{deposit}`")
            }
            Problem::TierYearsGoBackwards { works, tier } => {
                write!(
                    f,
                    "works `{works}` tier {} is dated before the tier below it",
                    tier + 1
                )
            }
            Problem::TierBeforeRecipe {
                works,
                tier,
                recipe,
            } => write!(
                f,
                "works `{works}` tier {} is dated before its recipe `{recipe}`",
                tier + 1
            ),
            Problem::NotYetAvailable {
                works,
                tier,
                commodity,
                available,
            } => match available {
                Some(year) => write!(
                    f,
                    "works `{works}` tier {} needs `{commodity}`, not available until {year}",
                    tier + 1
                ),
                None => write!(
                    f,
                    "works `{works}` tier {} needs `{commodity}`, which can never be had",
                    tier + 1
                ),
            },
            Problem::MixedExtraction { works } => {
                write!(f, "works `{works}` mixes extraction and processing recipes")
            }
            Problem::LoopInsideTier {
                works,
                tier,
                commodity,
            } => write!(
                f,
                "works `{works}` tier {} both makes and uses `{commodity}`",
                tier + 1
            ),
        }
    }
}

/// Checks the whole data set. An empty list means it holds together.
pub fn validate(data: &IndustryData, catalog: &Catalog) -> Vec<Problem> {
    let key = |c: CommodityId| catalog.get(c).key.clone();
    let mut problems = Vec::new();

    let made = |c: CommodityId| data.producers(c).next().is_some();

    // Inputs, supplies and materials must be made by something.
    for recipe in &data.recipes {
        for (c, _) in &recipe.inputs {
            if !made(*c) {
                problems.push(Problem::Unsupplied {
                    user: format!("recipe `{}`", recipe.key),
                    commodity: key(*c),
                });
            }
        }
    }
    for kind in &data.works {
        for (i, tier) in kind.tiers.iter().enumerate() {
            for (c, _) in tier.supplies.iter().chain(&tier.cost.materials) {
                if !made(*c) {
                    problems.push(Problem::Unsupplied {
                        user: format!("works `{}` tier {}", kind.key, i + 1),
                        commodity: key(*c),
                    });
                }
            }
        }
    }

    // Every commodity made, and used or final.
    let mut used: Vec<CommodityId> = Vec::new();
    for recipe in &data.recipes {
        used.extend(recipe.inputs.iter().map(|(c, _)| *c));
    }
    for kind in &data.works {
        for tier in &kind.tiers {
            used.extend(tier.supplies.iter().map(|(c, _)| *c));
            used.extend(tier.cost.materials.iter().map(|(c, _)| *c));
            if let Some(up) = &tier.upgrade_cost {
                used.extend(up.materials.iter().map(|(c, _)| *c));
            }
        }
    }
    for good in data.goods.values() {
        if !made(good.id) {
            problems.push(Problem::NeverMade {
                commodity: key(good.id),
            });
        }
        if !used.contains(&good.id) && good.final_use.is_empty() {
            problems.push(Problem::Orphan {
                commodity: key(good.id),
            });
        }
    }
    for item in &data.on_site {
        if !data
            .recipes
            .iter()
            .any(|r| r.on_site.iter().any(|(o, _)| *o == item.id))
        {
            problems.push(Problem::UnusedOnSite {
                item: item.key.clone(),
            });
        }
    }

    // Recipes run, deposits worked.
    for recipe in &data.recipes {
        if data.works_running(recipe.id).is_empty() {
            problems.push(Problem::RecipeNotRun {
                recipe: recipe.key.clone(),
            });
        }
    }
    for deposit in &data.deposits {
        if !data
            .recipes
            .iter()
            .any(|r| r.extracts.is_some_and(|(d, _)| d == deposit.id))
        {
            problems.push(Problem::DepositNeverWorked {
                deposit: deposit.key.clone(),
            });
        }
    }

    // Works structure.
    for kind in &data.works {
        let recipes = kind.all_recipes();
        let extracting = recipes
            .iter()
            .filter(|r| data.recipes[r.index()].extracts.is_some())
            .count();
        if extracting > 0 && extracting < recipes.len() {
            problems.push(Problem::MixedExtraction {
                works: kind.key.clone(),
            });
        }
        for (i, tier) in kind.tiers.iter().enumerate() {
            if i > 0 && tier.year < kind.tiers[i - 1].year {
                problems.push(Problem::TierYearsGoBackwards {
                    works: kind.key.clone(),
                    tier: i,
                });
            }
            let mut ins: Vec<CommodityId> = tier.supplies.iter().map(|(c, _)| *c).collect();
            let mut outs: Vec<CommodityId> = Vec::new();
            for r in &tier.recipes {
                let recipe = &data.recipes[r.index()];
                if recipe.year > tier.year {
                    problems.push(Problem::TierBeforeRecipe {
                        works: kind.key.clone(),
                        tier: i,
                        recipe: recipe.key.clone(),
                    });
                }
                ins.extend(recipe.inputs.iter().map(|(c, _)| *c));
                outs.extend(recipe.outputs.iter().map(|(c, _)| *c));
            }
            let mut looped: Vec<CommodityId> =
                outs.into_iter().filter(|c| ins.contains(c)).collect();
            looped.dedup();
            for c in looped {
                problems.push(Problem::LoopInsideTier {
                    works: kind.key.clone(),
                    tier: i,
                    commodity: key(c),
                });
            }
        }
    }

    // Can every tier be supplied in its own year?
    let available = availability(data);
    for kind in &data.works {
        for (i, tier) in kind.tiers.iter().enumerate() {
            let mut needs: Vec<CommodityId> = tier
                .supplies
                .iter()
                .chain(&tier.cost.materials)
                .map(|(c, _)| *c)
                .collect();
            for r in &tier.recipes {
                needs.extend(data.recipes[r.index()].inputs.iter().map(|(c, _)| *c));
            }
            needs.sort();
            needs.dedup();
            for c in needs {
                let year = available.get(&c).copied();
                if year.is_none_or(|y| y > tier.year) {
                    problems.push(Problem::NotYetAvailable {
                        works: kind.key.clone(),
                        tier: i,
                        commodity: key(c),
                        available: year,
                    });
                }
            }
        }
    }

    problems.extend(cycles(data, catalog));
    problems
}

/// The first year each commodity can be produced, working forward from extraction.
/// A recipe in a tier counts from the later of the tier's year, the recipe's year and
/// the years its inputs and the tier's supplies become available. Building materials
/// are not needed to run, so they do not hold production back here.
pub fn availability(data: &IndustryData) -> HashMap<CommodityId, i32> {
    let mut first: HashMap<CommodityId, i32> = HashMap::new();
    loop {
        let mut changed = false;
        for kind in &data.works {
            for tier in &kind.tiers {
                for r in &tier.recipes {
                    let recipe = &data.recipes[r.index()];
                    let mut year = tier.year.max(recipe.year);
                    let mut possible = true;
                    for (c, _) in recipe.inputs.iter().chain(&tier.supplies) {
                        match first.get(c) {
                            Some(y) => year = year.max(*y),
                            None => possible = false,
                        }
                    }
                    if !possible {
                        continue;
                    }
                    for (c, _) in &recipe.outputs {
                        let entry = first.entry(*c).or_insert(i32::MAX);
                        if year < *entry {
                            *entry = year;
                            changed = true;
                        }
                    }
                }
            }
        }
        if !changed {
            return first;
        }
    }
}

/// Loops in the input-to-output graph that do not pass through a recycled commodity.
/// Tier supplies are left out: a colliery burning explosives made with coal is an
/// economy, not a bootstrapping problem, and [`availability`] already proves every
/// tier can be reached from nothing.
fn cycles(data: &IndustryData, catalog: &Catalog) -> Vec<Problem> {
    let recycled = |c: CommodityId| data.good(c).is_some_and(|g| g.recycled);
    let mut edges: HashMap<CommodityId, Vec<CommodityId>> = HashMap::new();
    for recipe in &data.recipes {
        for (i, _) in &recipe.inputs {
            for (o, _) in &recipe.outputs {
                if !recycled(*i) && !recycled(*o) {
                    edges.entry(*i).or_default().push(*o);
                }
            }
        }
    }
    #[derive(Clone, Copy, PartialEq)]
    enum Mark {
        New,
        Open,
        Done,
    }
    let mut marks: HashMap<CommodityId, Mark> = HashMap::new();
    let mut problems = Vec::new();
    let mut nodes: Vec<CommodityId> = edges.keys().copied().collect();
    nodes.sort();
    for start in nodes {
        if marks.get(&start).copied().unwrap_or(Mark::New) != Mark::New {
            continue;
        }
        // Iterative depth-first search; `path` is the open chain.
        let mut path: Vec<(CommodityId, usize)> = vec![(start, 0)];
        marks.insert(start, Mark::Open);
        while let Some((node, next)) = path.last().copied() {
            let children = edges.get(&node).map_or(&[][..], |v| v.as_slice());
            if next < children.len() {
                if let Some(top) = path.last_mut() {
                    top.1 += 1;
                }
                let child = children[next];
                match marks.get(&child).copied().unwrap_or(Mark::New) {
                    Mark::New => {
                        marks.insert(child, Mark::Open);
                        path.push((child, 0));
                    }
                    Mark::Open => {
                        let from = path.iter().position(|(n, _)| *n == child).unwrap_or(0);
                        let mut names: Vec<String> = path[from..]
                            .iter()
                            .map(|(n, _)| catalog.get(*n).key.clone())
                            .collect();
                        names.push(catalog.get(child).key.clone());
                        problems.push(Problem::Cycle { path: names });
                    }
                    Mark::Done => {}
                }
            } else {
                marks.insert(node, Mark::Done);
                path.pop();
            }
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load::{load_default, load_sources};

    fn shipped() -> (IndustryData, Catalog) {
        let mut catalog = Catalog::new();
        let data = load_default(&mut catalog).unwrap();
        (data, catalog)
    }

    fn report(problems: &[Problem]) -> String {
        problems
            .iter()
            .map(|p| p.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn the_shipped_data_holds_together() {
        let (data, catalog) = shipped();
        let problems = validate(&data, &catalog);
        assert!(problems.is_empty(), "\n{}", report(&problems));
    }

    #[test]
    fn every_recipe_input_in_the_shipped_data_is_made_extracted_or_made_on_site() {
        let (data, _) = shipped();
        for recipe in &data.recipes {
            for (c, _) in &recipe.inputs {
                assert!(data.producers(*c).next().is_some(), "{}", recipe.key);
            }
        }
    }

    #[test]
    fn steel_needs_pig_iron_or_scrap_and_rails_come_from_blooms() {
        // Guards the shape of the chain the owner asked for, not just its consistency.
        let (data, catalog) = shipped();
        let id = |k: &str| catalog.id(k).unwrap();
        for r in data.producers(id("steel_ingot")) {
            assert!(r.input_amount(id("pig_iron")) > 0.0 || r.input_amount(id("scrap")) > 0.0);
        }
        assert!(
            data.producers(id("steel_rail"))
                .all(|r| r.input_amount(id("steel_bloom")) > 0.0)
        );
        let basic_oxygen = data.recipe_by_key("basic_oxygen_steel").unwrap();
        assert!(!basic_oxygen.on_site.is_empty(), "oxygen is made on site");
        assert!(data.producers(id("container")).all(|r| r.year >= 1950));
    }

    #[test]
    fn scrap_is_the_only_recycled_commodity_and_it_closes_a_loop() {
        let (data, catalog) = shipped();
        let recycled: Vec<&str> = data
            .goods
            .values()
            .filter(|g| g.recycled)
            .map(|g| catalog.get(g.id).key.as_str())
            .collect();
        assert_eq!(recycled, vec!["scrap"]);
        let scrap = catalog.id("scrap").unwrap();
        assert!(data.producers(scrap).count() > 5);
        assert!(data.consumers(scrap).count() > 2);
    }

    #[test]
    fn rails_can_be_had_from_the_start_and_containers_only_once_invented() {
        let (data, catalog) = shipped();
        let first = availability(&data);
        let year = |k: &str| first.get(&catalog.id(k).unwrap()).copied();
        assert_eq!(year("iron_rail"), Some(1850));
        assert!(year("steel_rail").unwrap() >= 1856);
        assert!(year("container").unwrap() >= 1956);
        assert!(year("diesel_locomotive").unwrap() >= 1913);
    }

    const BROKEN: &str = r#"(
        commodities: [
            (key: "ore", name: "Ore", unit: Tonne, handling: DryBulk, tonnes: 1, cubic_metres: 1),
            (key: "metal", name: "Metal", unit: Tonne, handling: HeavyLong, tonnes: 1, cubic_metres: 1),
            (key: "gadget", name: "Gadget", unit: Tonne, handling: BreakBulk, tonnes: 1, cubic_metres: 1),
            (key: "dross", name: "Dross", unit: Tonne, handling: DryBulk, tonnes: 1, cubic_metres: 1),
        ],
        deposits: [(key: "lode", name: "Lode", unit: "t", size: (1, 2), grade: (1, 1))],
        recipes: [
            (key: "dig", name: "Dig", year: 1850, extracts: "lode", outputs: [("ore", 1)]),
            (key: "smelt", name: "Smelt", year: 1900, inputs: [("ore", 1), ("gadget", 0.1)], outputs: [("metal", 1), ("dross", 0.1)]),
            (key: "make", name: "Make", year: 1850, inputs: [("metal", 1)], outputs: [("gadget", 1)]),
        ],
        works: [
            (key: "mine", name: "Mine", tiers: [
                (name: "Later", year: 1900, recipes: ["dig"], capacity: 1, workers: 1, cost: 0),
                (name: "Earlier", year: 1880, recipes: ["dig"], capacity: 1, workers: 1, cost: 0),
            ]),
            (key: "plant", name: "Plant", tiers: [
                (name: "Plant", year: 1850, recipes: ["smelt", "make"], capacity: 1, workers: 1, cost: 0),
            ]),
        ],
    )"#;

    #[test]
    fn broken_data_reports_every_kind_of_problem_it_has() {
        let mut catalog = Catalog::new();
        let data = load_sources(&[("broken.ron", BROKEN)], &mut catalog).unwrap();
        let problems = validate(&data, &catalog);
        let has = |pred: &dyn Fn(&Problem) -> bool| problems.iter().any(pred);
        assert!(has(
            &|p| matches!(p, Problem::Orphan { commodity } if commodity == "dross")
        ));
        assert!(has(&|p| matches!(p, Problem::Cycle { .. })));
        assert!(has(
            &|p| matches!(p, Problem::TierYearsGoBackwards { works, .. } if works == "mine")
        ));
        assert!(has(
            &|p| matches!(p, Problem::TierBeforeRecipe { recipe, .. } if recipe == "smelt")
        ));
        assert!(has(&|p| matches!(p, Problem::LoopInsideTier { .. })));
        assert!(has(&|p| matches!(p, Problem::NotYetAvailable { .. })));
    }

    #[test]
    fn an_input_nothing_makes_is_reported() {
        let text = r#"(
            commodities: [
                (key: "ore", name: "Ore", unit: Tonne, handling: DryBulk, tonnes: 1, cubic_metres: 1),
                (key: "metal", name: "Metal", unit: Tonne, handling: HeavyLong, tonnes: 1, cubic_metres: 1, final_use: [Export]),
            ],
            recipes: [(key: "smelt", name: "Smelt", year: 1850, inputs: [("ore", 1)], outputs: [("metal", 1)])],
            works: [(key: "plant", name: "Plant", tiers: [(name: "P", year: 1850, recipes: ["smelt"], capacity: 1, workers: 1, cost: 0)])],
        )"#;
        let mut catalog = Catalog::new();
        let data = load_sources(&[("t.ron", text)], &mut catalog).unwrap();
        let problems = validate(&data, &catalog);
        assert!(problems.contains(&Problem::Unsupplied {
            user: "recipe `smelt`".into(),
            commodity: "ore".into()
        }));
        assert!(problems.contains(&Problem::NeverMade {
            commodity: "ore".into()
        }));
    }
}
