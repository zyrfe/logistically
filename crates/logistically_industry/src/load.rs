//! Reading the industry data files: the embedded default set, or every `*.ron` in a
//! directory so a designer can edit them without recompiling.
//!
//! Each file may hold any of `commodities`, `on_site`, `deposits`, `recipes` and
//! `works`; references between files are resolved after all of them are read, so a
//! chain can use a commodity defined in another file. Loading fills the shared
//! [`Catalog`] and returns the [`IndustryData`] tables. It checks what can be checked
//! entry by entry (unknown keys, duplicates, impossible numbers) and names the file and
//! entry in every error; whole-graph checks are in [`crate::validate`].
use std::{collections::HashMap, fmt, fs, path::Path};

use serde::Deserialize;
use logistically_core::{Catalog, CommodityId, Handling, Money, Unit};

use crate::data::{
    Cost, DepositKind, DepositKindId, FinalUse, Good, IndustryData, OnSiteId, OnSiteItem, Recipe,
    RecipeId, Tier, WorksKind, WorksKindId,
};

/// The data set shipped with the game, compiled in.
pub const DEFAULT_FILES: &[(&str, &str)] = &[
    ("coal.ron", include_str!("../data/coal.ron")),
    ("iron_steel.ron", include_str!("../data/iron_steel.ron")),
    ("stone.ron", include_str!("../data/stone.ron")),
    ("timber.ron", include_str!("../data/timber.ron")),
    ("food.ron", include_str!("../data/food.ron")),
    ("oil.ron", include_str!("../data/oil.ron")),
    ("copper_tin.ron", include_str!("../data/copper_tin.ron")),
    ("chemicals.ron", include_str!("../data/chemicals.ron")),
    ("textiles.ron", include_str!("../data/textiles.ron")),
    ("goods.ron", include_str!("../data/goods.ron")),
    ("railway.ron", include_str!("../data/railway.ron")),
];

/// A problem reading the data, naming where it is.
#[derive(Clone, PartialEq, Debug)]
pub struct LoadError {
    /// File name, or a directory when the directory itself could not be read.
    pub file: String,
    /// "recipe `smelt_pig_iron`", "works `colliery` tier 2"; `None` for whole-file errors.
    pub entry: Option<String>,
    pub message: String,
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.entry {
            Some(entry) => write!(f, "{}: {}: {}", self.file, entry, self.message),
            None => write!(f, "{}: {}", self.file, self.message),
        }
    }
}

impl std::error::Error for LoadError {}

/// Loads the embedded default data set into `catalog`.
pub fn load_default(catalog: &mut Catalog) -> Result<IndustryData, LoadError> {
    load_sources(DEFAULT_FILES, catalog)
}

/// Loads every `*.ron` file in `dir`, in file-name order.
pub fn load_dir(dir: &Path, catalog: &mut Catalog) -> Result<IndustryData, LoadError> {
    let dir_error = |message: String| LoadError {
        file: dir.display().to_string(),
        entry: None,
        message,
    };
    let mut paths: Vec<_> = fs::read_dir(dir)
        .map_err(|e| dir_error(e.to_string()))?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "ron"))
        .collect();
    paths.sort();
    if paths.is_empty() {
        return Err(dir_error("no .ron files".into()));
    }
    let mut texts = Vec::new();
    for path in &paths {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let text = fs::read_to_string(path).map_err(|e| LoadError {
            file: name.clone(),
            entry: None,
            message: e.to_string(),
        })?;
        texts.push((name, text));
    }
    let borrowed: Vec<(&str, &str)> = texts
        .iter()
        .map(|(n, t)| (n.as_str(), t.as_str()))
        .collect();
    load_sources(&borrowed, catalog)
}

/// Loads data from `(file name, text)` pairs. On error the catalog is left unchanged.
pub fn load_sources(
    files: &[(&str, &str)],
    catalog: &mut Catalog,
) -> Result<IndustryData, LoadError> {
    let options =
        ron::Options::default().with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME);
    let mut parsed = Vec::new();
    for (name, text) in files {
        let file: FileDef = options.from_str(text).map_err(|e| LoadError {
            file: name.to_string(),
            entry: None,
            message: e.to_string(),
        })?;
        parsed.push((*name, file));
    }
    let mut work = catalog.clone();
    let data = Resolver::default().resolve(&parsed, &mut work)?;
    *catalog = work;
    Ok(data)
}

// ---------------------------------------------------------------------------------
// File shapes.

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct FileDef {
    #[serde(default)]
    commodities: Vec<CommodityDef>,
    #[serde(default)]
    on_site: Vec<OnSiteDef>,
    #[serde(default)]
    deposits: Vec<DepositDef>,
    #[serde(default)]
    recipes: Vec<RecipeDef>,
    #[serde(default)]
    works: Vec<WorksDef>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CommodityDef {
    key: String,
    name: String,
    unit: Unit,
    handling: Handling,
    tonnes: f64,
    cubic_metres: f64,
    #[serde(default)]
    final_use: Vec<FinalUse>,
    #[serde(default)]
    recycled: bool,
    #[serde(default)]
    note: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OnSiteDef {
    key: String,
    name: String,
    unit: String,
    #[serde(default)]
    note: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DepositDef {
    key: String,
    name: String,
    unit: String,
    size: (f64, f64),
    grade: (f64, f64),
    #[serde(default)]
    regrowth: f64,
    #[serde(default)]
    inexhaustible: bool,
    #[serde(default)]
    note: String,
}

fn one() -> f64 {
    1.0
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecipeDef {
    key: String,
    name: String,
    year: i32,
    #[serde(default = "one")]
    work: f64,
    #[serde(default)]
    extracts: Option<String>,
    #[serde(default = "one")]
    draws: f64,
    #[serde(default)]
    inputs: Vec<(String, f64)>,
    outputs: Vec<(String, f64)>,
    #[serde(default)]
    note: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorksDef {
    key: String,
    name: String,
    #[serde(default)]
    note: String,
    tiers: Vec<TierDef>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TierDef {
    name: String,
    year: i32,
    recipes: Vec<String>,
    capacity: f64,
    workers: u32,
    /// Dollars.
    cost: f64,
    #[serde(default)]
    materials: Vec<(String, f64)>,
    /// Dollars; with `upgrade_materials`, overrides the default upgrade cost.
    #[serde(default)]
    upgrade_cost: Option<f64>,
    #[serde(default)]
    upgrade_materials: Vec<(String, f64)>,
    #[serde(default)]
    supplies: Vec<(String, f64)>,
}

// ---------------------------------------------------------------------------------
// Resolution.

#[derive(Default)]
struct Resolver {
    commodities: HashMap<String, CommodityId>,
    on_site: HashMap<String, OnSiteId>,
    deposits: HashMap<String, DepositKindId>,
    recipes: HashMap<String, RecipeId>,
    works: HashMap<String, WorksKindId>,
}

fn chain_name(file: &str) -> String {
    file.strip_suffix(".ron").unwrap_or(file).to_string()
}

fn error(file: &str, entry: String, message: impl Into<String>) -> LoadError {
    LoadError {
        file: file.to_string(),
        entry: Some(entry),
        message: message.into(),
    }
}

fn positive(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

impl Resolver {
    fn resolve(
        mut self,
        files: &[(&str, FileDef)],
        catalog: &mut Catalog,
    ) -> Result<IndustryData, LoadError> {
        let mut data = IndustryData {
            chains: files.iter().map(|(f, _)| chain_name(f)).collect(),
            ..IndustryData::default()
        };

        // Names first, so every file can refer to every other.
        for (file, def) in files {
            for c in &def.commodities {
                let entry = format!("commodity `{}`", c.key);
                self.check_new_name(file, &entry, &c.key)?;
                if !positive(c.tonnes) || !c.cubic_metres.is_finite() || c.cubic_metres < 0.0 {
                    return Err(error(
                        file,
                        entry,
                        "tonnes must be positive and cubic metres not negative",
                    ));
                }
                let id = catalog.add(
                    &c.key,
                    &c.name,
                    c.unit,
                    c.handling,
                    c.tonnes,
                    c.cubic_metres,
                );
                self.commodities.insert(c.key.clone(), id);
                data.goods.insert(
                    id,
                    Good {
                        id,
                        chain: chain_name(file),
                        final_use: c.final_use.clone(),
                        recycled: c.recycled,
                        note: c.note.clone(),
                    },
                );
            }
            for o in &def.on_site {
                let entry = format!("on-site item `{}`", o.key);
                self.check_new_name(file, &entry, &o.key)?;
                let id = OnSiteId(data.on_site.len() as u16);
                self.on_site.insert(o.key.clone(), id);
                data.on_site.push(OnSiteItem {
                    id,
                    key: o.key.clone(),
                    name: o.name.clone(),
                    unit: o.unit.clone(),
                    note: o.note.clone(),
                    chain: chain_name(file),
                });
            }
            for d in &def.deposits {
                let entry = format!("deposit `{}`", d.key);
                if self.deposits.contains_key(&d.key) {
                    return Err(error(file, entry, "defined twice"));
                }
                let (lo, hi) = d.size;
                let (glo, ghi) = d.grade;
                if !positive(lo) || !positive(hi) || lo > hi {
                    return Err(error(
                        file,
                        entry,
                        "size must be a positive (low, high) range",
                    ));
                }
                if !positive(glo) || !positive(ghi) || glo > ghi {
                    return Err(error(
                        file,
                        entry,
                        "grade must be a positive (low, high) range",
                    ));
                }
                if !d.regrowth.is_finite() || d.regrowth < 0.0 {
                    return Err(error(file, entry, "regrowth must not be negative"));
                }
                let id = DepositKindId(data.deposits.len() as u16);
                self.deposits.insert(d.key.clone(), id);
                data.deposits.push(DepositKind {
                    id,
                    key: d.key.clone(),
                    name: d.name.clone(),
                    unit: d.unit.clone(),
                    size: d.size,
                    grade: d.grade,
                    regrowth: d.regrowth,
                    inexhaustible: d.inexhaustible,
                    note: d.note.clone(),
                    chain: chain_name(file),
                });
            }
            for r in &def.recipes {
                if self.recipes.contains_key(&r.key) {
                    return Err(error(file, format!("recipe `{}`", r.key), "defined twice"));
                }
                self.recipes
                    .insert(r.key.clone(), RecipeId((self.recipes.len()) as u16));
            }
            for w in &def.works {
                if self.works.contains_key(&w.key) {
                    return Err(error(file, format!("works `{}`", w.key), "defined twice"));
                }
                self.works
                    .insert(w.key.clone(), WorksKindId(self.works.len() as u16));
            }
        }

        // Then the entries that refer to names.
        for (file, def) in files {
            for r in &def.recipes {
                data.recipes.push(self.recipe(file, r)?);
            }
        }
        for (file, def) in files {
            for w in &def.works {
                let kind = self.works_kind(file, w)?;
                data.works.push(kind);
            }
        }
        Ok(data)
    }

    fn check_new_name(&self, file: &str, entry: &str, key: &str) -> Result<(), LoadError> {
        if self.commodities.contains_key(key) || self.on_site.contains_key(key) {
            return Err(error(
                file,
                entry.to_string(),
                "key is already used by a commodity or on-site item",
            ));
        }
        if key.is_empty()
            || !key
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        {
            return Err(error(file, entry.to_string(), "keys are lower_snake_case"));
        }
        Ok(())
    }

    fn cargo_list(
        &self,
        file: &str,
        entry: &str,
        what: &str,
        list: &[(String, f64)],
    ) -> Result<Vec<(CommodityId, f64)>, LoadError> {
        let mut out: Vec<(CommodityId, f64)> = Vec::new();
        for (key, amount) in list {
            let Some(&id) = self.commodities.get(key) else {
                let hint = if self.on_site.contains_key(key) {
                    " (it is made on site, which is only allowed among recipe inputs)"
                } else {
                    ""
                };
                return Err(error(
                    file,
                    entry.to_string(),
                    format!("{what}: unknown commodity `{key}`{hint}"),
                ));
            };
            if !positive(*amount) {
                return Err(error(
                    file,
                    entry.to_string(),
                    format!("{what}: amount of `{key}` must be positive"),
                ));
            }
            if out.iter().any(|(c, _)| *c == id) {
                return Err(error(
                    file,
                    entry.to_string(),
                    format!("{what}: `{key}` listed twice"),
                ));
            }
            out.push((id, *amount));
        }
        Ok(out)
    }

    fn recipe(&self, file: &str, r: &RecipeDef) -> Result<Recipe, LoadError> {
        let entry = format!("recipe `{}`", r.key);
        if !positive(r.work) {
            return Err(error(file, entry, "work must be positive"));
        }
        let mut inputs = Vec::new();
        let mut on_site = Vec::new();
        for (key, amount) in &r.inputs {
            if !positive(*amount) {
                return Err(error(
                    file,
                    entry,
                    format!("inputs: amount of `{key}` must be positive"),
                ));
            }
            if let Some(&id) = self.commodities.get(key) {
                if inputs.iter().any(|(c, _)| *c == id) {
                    return Err(error(file, entry, format!("inputs: `{key}` listed twice")));
                }
                inputs.push((id, *amount));
            } else if let Some(&id) = self.on_site.get(key) {
                if on_site.iter().any(|(c, _)| *c == id) {
                    return Err(error(file, entry, format!("inputs: `{key}` listed twice")));
                }
                on_site.push((id, *amount));
            } else {
                return Err(error(
                    file,
                    entry,
                    format!("inputs: unknown commodity `{key}`"),
                ));
            }
        }
        let outputs = self.cargo_list(file, &entry, "outputs", &r.outputs)?;
        if outputs.is_empty() {
            return Err(error(file, entry, "a recipe must make something"));
        }
        if let Some((c, _)) = outputs
            .iter()
            .find(|(c, _)| inputs.iter().any(|(i, _)| i == c))
        {
            let key = self.key_of(*c);
            return Err(error(
                file,
                entry,
                format!("`{key}` is both an input and an output"),
            ));
        }
        let extracts = match &r.extracts {
            None => None,
            Some(key) => {
                let Some(&id) = self.deposits.get(key) else {
                    return Err(error(
                        file,
                        entry,
                        format!("extracts: unknown deposit `{key}`"),
                    ));
                };
                if !positive(r.draws) {
                    return Err(error(file, entry, "draws must be positive"));
                }
                Some((id, r.draws))
            }
        };
        Ok(Recipe {
            id: self.recipes[&r.key],
            key: r.key.clone(),
            name: r.name.clone(),
            year: r.year,
            work: r.work,
            inputs,
            on_site,
            outputs,
            extracts,
            note: r.note.clone(),
            chain: chain_name(file),
        })
    }

    fn key_of(&self, id: CommodityId) -> &str {
        self.commodities
            .iter()
            .find(|(_, v)| **v == id)
            .map_or("?", |(k, _)| k.as_str())
    }

    fn works_kind(&self, file: &str, w: &WorksDef) -> Result<WorksKind, LoadError> {
        if w.tiers.is_empty() {
            return Err(error(
                file,
                format!("works `{}`", w.key),
                "needs at least one tier",
            ));
        }
        let mut tiers = Vec::new();
        for (i, t) in w.tiers.iter().enumerate() {
            let entry = format!("works `{}` tier {} ({})", w.key, i + 1, t.name);
            if t.recipes.is_empty() {
                return Err(error(file, entry, "a tier must run at least one recipe"));
            }
            let mut recipes = Vec::new();
            for key in &t.recipes {
                let Some(&id) = self.recipes.get(key) else {
                    return Err(error(file, entry, format!("unknown recipe `{key}`")));
                };
                if recipes.contains(&id) {
                    return Err(error(file, entry, format!("recipe `{key}` listed twice")));
                }
                recipes.push(id);
            }
            if !positive(t.capacity) {
                return Err(error(file, entry, "capacity must be positive"));
            }
            if !t.cost.is_finite() || t.cost < 0.0 {
                return Err(error(file, entry, "cost must not be negative"));
            }
            let materials = self.cargo_list(file, &entry, "materials", &t.materials)?;
            let supplies = self.cargo_list(file, &entry, "supplies", &t.supplies)?;
            let upgrade_materials =
                self.cargo_list(file, &entry, "upgrade_materials", &t.upgrade_materials)?;
            let upgrade_cost = match t.upgrade_cost {
                Some(dollars) if !dollars.is_finite() || dollars < 0.0 => {
                    return Err(error(file, entry, "upgrade_cost must not be negative"));
                }
                Some(dollars) => Some(Cost {
                    money: Money::dollars(dollars),
                    materials: upgrade_materials,
                }),
                None if !upgrade_materials.is_empty() => {
                    return Err(error(file, entry, "upgrade_materials needs upgrade_cost"));
                }
                None => None,
            };
            tiers.push(Tier {
                name: t.name.clone(),
                year: t.year,
                recipes,
                capacity: t.capacity,
                workers: t.workers,
                cost: Cost {
                    money: Money::dollars(t.cost),
                    materials,
                },
                upgrade_cost,
                supplies,
            });
        }
        Ok(WorksKind {
            id: self.works[&w.key],
            key: w.key.clone(),
            name: w.name.clone(),
            note: w.note.clone(),
            tiers,
            chain: chain_name(file),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(text: &str) -> Result<IndustryData, LoadError> {
        load_sources(&[("test.ron", text)], &mut Catalog::new())
    }

    #[test]
    fn the_default_data_loads_into_the_catalog() {
        let mut catalog = Catalog::new();
        let data = load_default(&mut catalog).expect("default data loads");
        assert!(catalog.id("steel_rail").is_some());
        assert!(catalog.id("container").is_some());
        // Made-on-site items are not cargo.
        assert!(catalog.id("oxygen").is_none());
        assert!(data.recipe_by_key("basic_oxygen_steel").is_some());
        assert_eq!(data.goods.len(), catalog.len());
    }

    #[test]
    fn the_embedded_list_matches_the_data_directory() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("data");
        let mut on_disk: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".ron"))
            .collect();
        on_disk.sort();
        let mut embedded: Vec<String> = DEFAULT_FILES.iter().map(|(n, _)| n.to_string()).collect();
        embedded.sort();
        assert_eq!(on_disk, embedded);
    }

    #[test]
    fn loading_from_the_directory_matches_the_embedded_set() {
        let mut a = Catalog::new();
        let mut b = Catalog::new();
        let embedded = load_default(&mut a).unwrap();
        let from_dir =
            load_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("data"), &mut b).unwrap();
        assert_eq!(a.len(), b.len());
        assert_eq!(embedded.recipes.len(), from_dir.recipes.len());
        assert_eq!(embedded.works.len(), from_dir.works.len());
    }

    #[test]
    fn an_unknown_commodity_names_the_file_and_the_recipe() {
        let err = load(
            r#"(
                commodities: [(key: "ore", name: "Ore", unit: Tonne, handling: DryBulk, tonnes: 1, cubic_metres: 1)],
                recipes: [(key: "smelt", name: "Smelt", year: 1850, inputs: [("ore", 1)], outputs: [("iron", 1)])],
            )"#,
        )
        .unwrap_err();
        assert_eq!(err.file, "test.ron");
        assert_eq!(err.entry.as_deref(), Some("recipe `smelt`"));
        assert!(err.message.contains("`iron`"), "{err}");
    }

    #[test]
    fn a_syntax_error_names_the_file_and_position() {
        let err = load("(commodities: [ (key: \"x\" ]").unwrap_err();
        assert_eq!(err.file, "test.ron");
        assert!(err.message.contains("1:"), "{err}");
    }

    #[test]
    fn a_misspelt_field_is_refused() {
        let err = load(r#"(recipies: [])"#).unwrap_err();
        assert!(err.message.contains("recipies"), "{err}");
    }

    #[test]
    fn duplicate_keys_across_files_are_refused() {
        let text = r#"(commodities: [(key: "ore", name: "Ore", unit: Tonne, handling: DryBulk, tonnes: 1, cubic_metres: 1)])"#;
        let err =
            load_sources(&[("a.ron", text), ("b.ron", text)], &mut Catalog::new()).unwrap_err();
        assert_eq!(err.file, "b.ron");
        assert_eq!(err.entry.as_deref(), Some("commodity `ore`"));
    }

    #[test]
    fn a_failed_load_leaves_the_catalog_alone() {
        let mut catalog = Catalog::new();
        let bad = r#"(
            commodities: [(key: "ore", name: "Ore", unit: Tonne, handling: DryBulk, tonnes: 1, cubic_metres: 1)],
            works: [(key: "w", name: "W", tiers: [(name: "T", year: 1850, recipes: ["nope"], capacity: 1, workers: 1, cost: 0)])],
        )"#;
        assert!(load_sources(&[("bad.ron", bad)], &mut catalog).is_err());
        assert!(catalog.is_empty());
    }

    #[test]
    fn negative_amounts_are_refused() {
        let err = load(
            r#"(
                commodities: [(key: "ore", name: "Ore", unit: Tonne, handling: DryBulk, tonnes: 1, cubic_metres: 1)],
                deposits: [(key: "lode", name: "Lode", unit: "t", size: (1, 2), grade: (1, 1))],
                recipes: [(key: "dig", name: "Dig", year: 1850, extracts: "lode", outputs: [("ore", -1)])],
            )"#,
        )
        .unwrap_err();
        assert!(err.message.contains("positive"), "{err}");
    }
}
