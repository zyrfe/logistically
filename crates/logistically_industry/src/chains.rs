//! Readable printouts of the data, for design review: the full upstream tree of a
//! commodity, and a summary of the whole set.
//!
//! In the tree each commodity is followed by the recipes that make it, and each recipe
//! by what it needs. A commodity already expanded higher up is marked "see above";
//! recycled commodities (scrap) are not expanded, since every route leads back to them.
use std::collections::HashSet;
use std::fmt::Write;

use logistically_core::{Catalog, CommodityId, Unit};

use crate::data::{FinalUse, IndustryData, Recipe};

fn unit_short(unit: Unit) -> &'static str {
    match unit {
        Unit::Tonne => "t",
        Unit::CubicMetre => "m3",
        Unit::Head => "head",
        Unit::Piece => "pc",
        Unit::Passenger => "pax",
    }
}

/// `1.08`, `0.0003`, `12`: short but exact enough to read.
fn num(x: f64) -> String {
    if x == x.round() && x.abs() < 1e9 {
        format!("{x:.0}")
    } else {
        let s = format!("{x:.4}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn uses(list: &[FinalUse]) -> String {
    list.iter()
        .map(|u| format!("{u:?}"))
        .collect::<Vec<_>>()
        .join(", ")
}

struct Tree<'a> {
    data: &'a IndustryData,
    catalog: &'a Catalog,
    as_of: Option<i32>,
    seen: HashSet<CommodityId>,
    out: String,
}

impl Tree<'_> {
    fn key(&self, c: CommodityId) -> &str {
        &self.catalog.get(c).key
    }

    fn in_time(&self, year: Option<i32>) -> bool {
        match (year, self.as_of) {
            (None, _) => false,
            (Some(_), None) => true,
            (Some(y), Some(limit)) => y <= limit,
        }
    }

    fn amounts(&self, list: &[(CommodityId, f64)]) -> String {
        list.iter()
            .map(|(c, q)| format!("{} {}", num(*q), self.key(*c)))
            .collect::<Vec<_>>()
            .join(" + ")
    }

    fn recipe_line(&self, r: &Recipe) -> String {
        let mut places = Vec::new();
        for (kind, tier) in self.data.works_running(r.id) {
            let k = &self.data.works[kind.index()];
            let year = k.tiers[tier].year.max(r.year);
            if self.as_of.is_some_and(|limit| year > limit) {
                continue;
            }
            match places
                .iter_mut()
                .find(|(name, _): &&mut (String, i32)| *name == k.name)
            {
                Some((_, y)) => *y = (*y).min(year),
                None => places.push((k.name.clone(), year)),
            }
        }
        let at = places
            .iter()
            .map(|(name, year)| format!("{name} {year}+"))
            .collect::<Vec<_>>()
            .join(", ");
        let mut needs = Vec::new();
        if let Some((d, draws)) = r.extracts {
            let kind = &self.data.deposits[d.index()];
            needs.push(format!("{} {} from {}", num(draws), kind.unit, kind.name));
        }
        if !r.inputs.is_empty() {
            needs.push(self.amounts(&r.inputs));
        }
        for (o, q) in &r.on_site {
            let item = &self.data.on_site[o.index()];
            needs.push(format!("{} {} {} (on site)", num(*q), item.unit, item.key));
        }
        format!(
            "{} [{}] at {}: {} => {}",
            r.name,
            r.key,
            at,
            needs.join(" + "),
            self.amounts(&r.outputs)
        )
    }

    fn commodity_label(&self, c: CommodityId) -> String {
        let def = self.catalog.get(c);
        let mut label = format!(
            "{} ({}, {}, {:?})",
            def.key,
            def.name,
            unit_short(def.unit),
            def.handling
        );
        if let Some(good) = self.data.good(c)
            && !good.final_use.is_empty()
        {
            let _ = write!(label, " -> {}", uses(&good.final_use));
        }
        label
    }

    /// Writes the recipes that make `c`, indented under `prefix`.
    fn expand(&mut self, c: CommodityId, prefix: &str) {
        if self.data.good(c).is_some_and(|g| g.recycled) {
            let makers = self.data.producers(c).count();
            let _ = writeln!(
                self.out,
                "{prefix}└─ (recycled: a by-product of {makers} recipes; not expanded)"
            );
            return;
        }
        if !self.seen.insert(c) {
            let _ = writeln!(self.out, "{prefix}└─ (see above)");
            return;
        }
        let recipes: Vec<&Recipe> = self
            .data
            .producers(c)
            .filter(|r| self.in_time(self.data.first_run_year(r.id)))
            .collect();
        if recipes.is_empty() {
            let _ = writeln!(self.out, "{prefix}└─ (nothing makes this yet)");
            return;
        }
        for (i, r) in recipes.iter().enumerate() {
            let last = i + 1 == recipes.len();
            let _ = writeln!(
                self.out,
                "{prefix}{}{}",
                if last { "└─ " } else { "├─ " },
                self.recipe_line(r)
            );
            let inner = format!("{prefix}{}", if last { "   " } else { "│  " });
            self.expand_needs(r, &inner);
        }
    }

    /// Writes each cargo input of a recipe followed by its own makers. Tier supplies
    /// (pit props, motor fuel, explosives) go on one line and are not expanded: they
    /// are consumables of the works, and expanding them buries the main chain.
    fn expand_needs(&mut self, r: &Recipe, prefix: &str) {
        let mut supplies: Vec<(CommodityId, f64, i32)> = Vec::new();
        for (kind, tier) in self.data.works_running(r.id) {
            let t = &self.data.works[kind.index()].tiers[tier];
            let year = t.year.max(r.year);
            if self.as_of.is_some_and(|limit| year > limit) {
                continue;
            }
            for (c, q) in &t.supplies {
                match supplies.iter_mut().find(|(s, _, _)| s == c) {
                    Some((_, _, y)) => *y = (*y).min(year),
                    None => supplies.push((*c, *q, year)),
                }
            }
        }
        let count = r.inputs.len() + usize::from(!supplies.is_empty());
        if !supplies.is_empty() {
            let list = supplies
                .iter()
                .map(|(c, q, y)| format!("{} {} from {y}", num(*q), self.key(*c)))
                .collect::<Vec<_>>()
                .join(", ");
            let branch = if count == 1 { "└─ " } else { "├─ " };
            let _ = writeln!(
                self.out,
                "{prefix}{branch}tier supplies per work unit: {list}"
            );
        }
        let start = count - r.inputs.len();
        for (i, (c, q)) in r.inputs.iter().enumerate() {
            let last = start + i + 1 == count;
            let branch = if last { "└─ " } else { "├─ " };
            let key = self.catalog.get(*c).key.clone();
            // Repeats and recycled inputs get one line; everything else is expanded.
            if self.data.good(*c).is_some_and(|g| g.recycled) {
                let makers = self.data.producers(*c).count();
                let _ = writeln!(
                    self.out,
                    "{prefix}{branch}{} {key} (recycled: by-product of {makers} recipes)",
                    num(*q)
                );
                continue;
            }
            if self.seen.contains(c) {
                let _ = writeln!(self.out, "{prefix}{branch}{} {key} (see above)", num(*q));
                continue;
            }
            let label = format!("{} {}", num(*q), self.commodity_label(*c));
            let _ = writeln!(self.out, "{prefix}{branch}{label}");
            let inner = format!("{prefix}{}", if last { "   " } else { "│  " });
            self.expand(*c, &inner);
        }
    }
}

/// The full upstream tree of `commodity`: every recipe that makes it, what each needs,
/// and so on back to the deposits. With `as_of`, only what can run by that year.
pub fn upstream_tree(
    data: &IndustryData,
    catalog: &Catalog,
    commodity: CommodityId,
    as_of: Option<i32>,
) -> Option<String> {
    if commodity.index() >= catalog.len() {
        return None;
    }
    let mut tree = Tree {
        data,
        catalog,
        as_of,
        seen: HashSet::new(),
        out: String::new(),
    };
    let label = tree.commodity_label(commodity);
    match as_of {
        Some(year) => {
            let _ = writeln!(tree.out, "{label}, as of {year}");
        }
        None => {
            let _ = writeln!(tree.out, "{label}");
        }
    }
    tree.expand(commodity, "");
    Some(tree.out)
}

/// [`upstream_tree`] by commodity key.
pub fn upstream_tree_by_key(
    data: &IndustryData,
    catalog: &Catalog,
    key: &str,
    as_of: Option<i32>,
) -> Option<String> {
    upstream_tree(data, catalog, catalog.id(key)?, as_of)
}

/// A summary of the whole data set, chain by chain: commodities, deposits, works with
/// their tiers, then final uses, made-on-site items and recycling.
pub fn summary(data: &IndustryData, catalog: &Catalog) -> String {
    let mut out = String::new();
    let tiers: usize = data.works.iter().map(|w| w.tiers.len()).sum();
    let finals = data
        .goods
        .values()
        .filter(|g| !g.final_use.is_empty())
        .count();
    let _ = writeln!(
        out,
        "Industry data: {} commodities ({} with a final use), {} made-on-site items, {} recipes, \
         {} works kinds with {} tiers, {} deposit kinds.",
        data.goods.len(),
        finals,
        data.on_site.len(),
        data.recipes.len(),
        data.works.len(),
        tiers,
        data.deposits.len()
    );
    for chain in &data.chains {
        let goods: Vec<_> = data.goods.values().filter(|g| &g.chain == chain).collect();
        let recipes = data.recipes.iter().filter(|r| &r.chain == chain).count();
        let works: Vec<_> = data.works.iter().filter(|w| &w.chain == chain).collect();
        let _ = writeln!(
            out,
            "\n== {chain}: {} commodities, {recipes} recipes, {} works kinds ==",
            goods.len(),
            works.len()
        );
        for g in goods {
            let def = catalog.get(g.id);
            let mut line = format!(
                "  {} ({}, {}, {:?})",
                def.key,
                def.name,
                unit_short(def.unit),
                def.handling
            );
            if !g.final_use.is_empty() {
                let _ = write!(line, " -> {}", uses(&g.final_use));
            }
            if g.recycled {
                line.push_str(" [recycled]");
            }
            let _ = writeln!(out, "{line}");
        }
        for d in data.deposits.iter().filter(|d| &d.chain == chain) {
            let _ = writeln!(
                out,
                "  deposit {}: {} {}..{} {}, grade {}..{}{}{}",
                d.key,
                d.name,
                num(d.size.0),
                num(d.size.1),
                d.unit,
                num(d.grade.0),
                num(d.grade.1),
                if d.inexhaustible {
                    ", inexhaustible"
                } else {
                    ""
                },
                if d.regrowth > 0.0 {
                    format!(", regrows {}%/yr", num(d.regrowth * 100.0))
                } else {
                    String::new()
                }
            );
        }
        for item in data.on_site.iter().filter(|o| &o.chain == chain) {
            let _ = writeln!(
                out,
                "  made on site: {} ({}): {}",
                item.key, item.name, item.note
            );
        }
        for w in works {
            let _ = writeln!(out, "  works {} ({}):", w.key, w.name);
            for t in &w.tiers {
                let recipes: Vec<&str> = t
                    .recipes
                    .iter()
                    .map(|r| data.recipes[r.index()].key.as_str())
                    .collect();
                let _ = writeln!(
                    out,
                    "    {} {}: {}/day, {} workers, {}; runs {}",
                    t.year,
                    t.name,
                    num(t.capacity),
                    t.workers,
                    t.cost.money,
                    recipes.join(", ")
                );
            }
        }
    }

    let _ = writeln!(out, "\n== Final uses ==");
    for use_ in [
        FinalUse::Railway,
        FinalUse::Town,
        FinalUse::Construction,
        FinalUse::Export,
        FinalUse::Power,
        FinalUse::Shipping,
    ] {
        let keys: Vec<&str> = data
            .goods
            .values()
            .filter(|g| g.final_use.contains(&use_))
            .map(|g| catalog.get(g.id).key.as_str())
            .collect();
        let _ = writeln!(out, "  {use_:?}: {}", keys.join(", "));
    }
    let _ = writeln!(out, "\n== Made on site ==");
    for item in &data.on_site {
        let users: Vec<&str> = data
            .recipes
            .iter()
            .filter(|r| r.on_site.iter().any(|(o, _)| *o == item.id))
            .map(|r| r.key.as_str())
            .collect();
        let _ = writeln!(out, "  {}: used by {}", item.key, users.join(", "));
    }
    let _ = writeln!(out, "\n== Recycling ==");
    for g in data.goods.values().filter(|g| g.recycled) {
        let _ = writeln!(
            out,
            "  {}: made by {} recipes, used by {}",
            catalog.get(g.id).key,
            data.producers(g.id).count(),
            data.consumers(g.id)
                .map(|r| r.key.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load::load_default;

    fn shipped() -> (IndustryData, Catalog) {
        let mut catalog = Catalog::new();
        let data = load_default(&mut catalog).unwrap();
        (data, catalog)
    }

    #[test]
    fn the_steel_rail_tree_reaches_back_to_ore_coal_and_limestone() {
        let (data, catalog) = shipped();
        let tree = upstream_tree_by_key(&data, &catalog, "steel_rail", None).unwrap();
        for step in [
            "steel_bloom",
            "steel_ingot",
            "pig_iron",
            "iron_ore",
            "coke",
            "coking_coal",
            "limestone",
            "oxygen (on site)",
        ] {
            assert!(tree.contains(step), "missing {step}:\n{tree}");
        }
    }

    #[test]
    fn a_tree_as_of_an_early_year_leaves_out_later_technology() {
        let (data, catalog) = shipped();
        let tree = upstream_tree_by_key(&data, &catalog, "steel_rail", Some(1870)).unwrap();
        assert!(tree.contains("bessemer_steel"));
        assert!(!tree.contains("basic_oxygen_steel"));
        let none = upstream_tree_by_key(&data, &catalog, "container", Some(1900)).unwrap();
        assert!(none.contains("nothing makes this yet"));
    }

    #[test]
    fn an_unknown_key_gives_no_tree() {
        let (data, catalog) = shipped();
        assert!(upstream_tree_by_key(&data, &catalog, "unobtainium", None).is_none());
    }

    #[test]
    fn the_summary_names_every_chain() {
        let (data, catalog) = shipped();
        let text = summary(&data, &catalog);
        for chain in &data.chains {
            assert!(text.contains(&format!("== {chain}:")), "{chain}");
        }
    }
}
