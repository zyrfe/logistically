//! The forest: what grows where under different skies, what people make of it, and what it
//! costs to get a line through.
use glam::DVec2;
use logistically_core::{Conditions, GameTime, Normals, Sky, Steady};
use logistically_land::{
    Biome, Changed, Cover, Forest, Kind, Opening, REGION, SQUARE, Segment, SettledGrid, SizeClass, Species, Square,
    Stage, StandState, Terrain, Thing, TreeStage, Want, WORLD_HALF, Watercourses, Work, World, cover::woods, region_of,
    square_middle, square_of, squares_near,
    watercourses::{RiverMouth, SurveyedPoint, SurveyedRiver},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Instant,
};

const SEED: u32 = 1870;

/// A climate the same all over the map but for height: the coldest month and the warmest at
/// sea level, and millimetres of water a year, falling evenly.
#[derive(Clone, Copy)]
struct Plain {
    coldest: f64,
    warmest: f64,
    water: f64,
}

/// Home, as the game's climate has it.
const HUMID: Plain = Plain { coldest: -3.7, warmest: 24.1, water: 930.0 };
/// Northern Quebec.
const BOREAL: Plain = Plain { coldest: -20.0, warmest: 15.5, water: 750.0 };
/// Louisiana.
const WARM_WET: Plain = Plain { coldest: 10.0, warmest: 28.0, water: 1500.0 };
/// Nebraska and drier.
const DRY: Plain = Plain { coldest: -5.0, warmest: 25.0, water: 330.0 };
/// The hills of southern California.
const DRY_MILD: Plain = Plain { coldest: 9.0, warmest: 23.0, water: 350.0 };
/// The redwood coast.
const VERY_WET_MILD: Plain = Plain { coldest: 7.0, warmest: 16.0, water: 2100.0 };
const ALL: [(&str, Plain); 6] = [
    ("humid", HUMID),
    ("boreal", BOREAL),
    ("warm wet", WARM_WET),
    ("dry", DRY),
    ("dry mild", DRY_MILD),
    ("very wet mild", VERY_WET_MILD),
];

impl Plain {
    fn months(&self, elevation: f64) -> Normals {
        let fall = 6.0 * elevation / 1000.0;
        Normals {
            temperature: std::array::from_fn(|month| {
                let winter = (std::f64::consts::TAU * month as f64 / 12.0).cos();
                0.5 * (self.coldest + self.warmest) + 0.5 * (self.coldest - self.warmest) * winter - fall
            }),
            precipitation: [self.water / 12.0 * (1.0 + 0.4 * elevation.min(2500.0) / 1000.0); 12],
        }
    }
}

impl Sky for Plain {
    fn conditions(&self, time: GameTime, x: f64, z: f64, elevation: f64) -> Conditions {
        Steady::default().conditions(time, x, z, elevation)
    }
    fn normals(&self, _x: f64, _z: f64, elevation: f64) -> Normals {
        self.months(elevation)
    }
}

/// Dry in the west and wet in the east, cold in the north and warm in the south.
struct Country;

impl Sky for Country {
    fn conditions(&self, time: GameTime, x: f64, z: f64, elevation: f64) -> Conditions {
        Steady::default().conditions(time, x, z, elevation)
    }
    fn normals(&self, x: f64, z: f64, elevation: f64) -> Normals {
        let (east, south) = (x / 524_288.0, z / 524_288.0);
        Plain { coldest: -5.0 + 13.0 * south, warmest: 21.0 + 6.0 * south, water: 850.0 + 700.0 * east }.months(elevation)
    }
}

fn forest(sky: &dyn Sky) -> Arc<Forest> {
    Arc::new(Forest::new(SEED, sky))
}

fn land(sky: &dyn Sky) -> (Terrain, Cover) {
    (Terrain::open(SEED), Cover::new(SEED).with_forest(forest(sky)))
}

/// Squares spread over the middle of the map whose middles stand between two heights.
fn squares(terrain: &Terrain, heights: (f32, f32), most: usize) -> Vec<Square> {
    let all = (0..40_000).map(|i| ((i % 200 - 100) * 17, (i / 200 - 100) * 17));
    let fit: Vec<Square> = all
        .filter(|square| {
            let at = square_middle(*square);
            let height = terrain.untouched_height_at(at.x, at.y);
            height > heights.0 && height < heights.1
        })
        .collect();
    let stride = (fit.len() / most).max(1);
    fit.into_iter().step_by(stride).take(most).collect()
}

fn steepness(terrain: &Terrain, at: DVec2) -> f32 {
    let rise = |step: DVec2| {
        let (a, b) = (at + step, at - step);
        (terrain.untouched_height_at(a.x, a.y) - terrain.untouched_height_at(b.x, b.y)) / 40.0
    };
    let slope = rise(DVec2::new(20.0, 0.0)).hypot(rise(DVec2::new(0.0, 20.0)));
    1.0 - 1.0 / (1.0 + slope * slope).sqrt()
}

fn trees(cover: &Cover, terrain: &Terrain, squares: &[Square]) -> Vec<Thing> {
    squares.iter().flat_map(|s| cover.things_in(terrain, *s)).filter(Thing::is_tree).collect()
}

fn species(thing: &Thing) -> Species {
    match thing.kind {
        Kind::Tree(species) => species,
        Kind::Rock(_) => panic!("a rock"),
    }
}

const HECTARES: f64 = SQUARE * SQUARE / 1e4;

/// Stems of real trees and cubic metres of timber, to the hectare.
fn density(cover: &Cover, terrain: &Terrain, squares: &[Square]) -> (f64, f64) {
    let trees = trees(cover, terrain, squares);
    let over = 1.0 / (squares.len() as f64 * HECTARES);
    let stems = trees.iter().filter(|tree| !species(tree).is_brush()).count() as f64;
    (stems * over, trees.iter().map(Thing::timber).sum::<f64>() * over)
}

/// The share of dry land in a stretch of country that is under forest, and the share of that
/// forest in its largest unbroken piece, by looking every `step` metres.
fn wooded(cover: &Cover, terrain: &Terrain, middle: DVec2, step: f64) -> (f64, f64) {
    const SIDE: i32 = 160;
    let mut under = BTreeSet::new();
    let mut dry = 0;
    for x in 0..SIDE {
        for z in 0..SIDE {
            let at = middle + DVec2::new(f64::from(x - SIDE / 2), f64::from(z - SIDE / 2)) * step;
            let height = terrain.untouched_height_at(at.x, at.y);
            if height < 2.0 {
                continue;
            }
            dry += 1;
            if cover.woodland().stand_at(at.x, at.y, height, steepness(terrain, at)).canopy > 0.5 {
                under.insert((x, z));
            }
        }
    }
    let (all, mut largest) = (under.len(), 0);
    while let Some(first) = under.pop_first() {
        let (mut edge, mut size) = (vec![first], 0);
        while let Some((x, z)) = edge.pop() {
            size += 1;
            edge.extend([(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)].into_iter().filter(|p| under.remove(p)));
        }
        largest = largest.max(size);
    }
    (all as f64 / f64::from(dry), largest as f64 / all.max(1) as f64)
}

#[test]
fn humid_lowland_is_unbroken_forest_and_dry_land_is_not() {
    let terrain = Terrain::open(SEED);
    let middle = square_middle(squares(&terrain, (40.0, 300.0), 40)[20]);
    for (name, sky) in ALL {
        let cover = Cover::new(SEED).with_forest(forest(&sky));
        let (share, whole) = wooded(&cover, &terrain, middle, 150.0);
        println!("{name}: {share:.2} of the land under canopy, {whole:.2} of that in one piece");
    }
    let (share, whole) = wooded(&land(&HUMID).1, &terrain, middle, 150.0);
    assert!(share > 0.80 && share < 0.99, "{share}");
    assert!(whole > 0.90, "{whole}");
    assert!(wooded(&land(&DRY).1, &terrain, middle, 150.0).0 < 0.10);
    // The old woods are a speckle.
    assert!(wooded(&Cover::new(SEED), &terrain, middle, 150.0).0 < 0.45);
}

#[test]
fn the_tree_line_goes_by_the_warmth_of_summer() {
    let canopy = |sky: Plain, height: f32| {
        let forest = forest(&sky);
        let of = |i: i32| forest.stand_on(f64::from(i) * 5113.0, f64::from(i % 7) * 9001.0, height, 0.01).canopy;
        (-50..50).map(of).sum::<f32>() / 100.0
    };
    // Six degrees colder with each kilometre: ten degrees comes at 2,080 m and at 920.
    for sky in [HUMID, BOREAL] {
        let line = ((sky.warmest - 10.0) / 6.0 * 1000.0) as f32;
        assert!(canopy(sky, line - 500.0) > 0.7, "{}", canopy(sky, line - 500.0));
        let at = canopy(sky, line);
        assert!(at > 0.15 && at < 0.75, "{at} at {line} m");
        assert!(canopy(sky, line + 500.0) < 0.02);
    }
    // Trees are stunted before they give out.
    let forest = forest(&HUMID);
    let stature = |height| forest.stand_on(1000.0, 2000.0, height, 0.01).stature;
    assert!(stature(2200.0) < 0.6 * stature(1200.0));
}

#[test]
fn forests_stand_in_order_of_height_and_timber() {
    let mut found = BTreeMap::new();
    for (name, sky) in ALL {
        let (terrain, cover) = land(&sky);
        let some = squares(&terrain, (20.0, 350.0), 60);
        let (stems, timber) = density(&cover, &terrain, &some);
        let mut heights: Vec<f32> =
            trees(&cover, &terrain, &some).iter().map(|tree| species(tree).height() * tree.size).collect();
        heights.sort_by(f32::total_cmp);
        let tall = heights[heights.len() * 95 / 100];
        // What the stands say of the same ground.
        let said: f64 = some.iter().map(|s| cover.timber_within(&terrain, square_middle(*s), 0.5 * SQUARE)).sum::<f64>()
            / (some.len() as f64 * std::f64::consts::PI / 4.0 * HECTARES);
        println!("{name}: {stems:.0} stems, {timber:.0} m3 a hectare ({said:.0} by the stands), one in twenty over {tall:.0} m");
        if timber > 40.0 {
            assert!((said / timber - 1.0).abs() < 0.25, "{name}: {said} by the stands and {timber} by the trees");
        }
        found.insert(name, (stems, timber, tall));
    }
    let of = |name: &str| found[name];
    for name in ["humid", "boreal", "warm wet", "very wet mild"] {
        let stems = of(name).0;
        assert!(stems > 65.0 && stems < 125.0, "{name}: {stems} stems a hectare");
    }
    let timber = |name: &str| of(name).1;
    assert!(timber("very wet mild") > 3.0 * timber("warm wet"));
    assert!(timber("warm wet") > timber("boreal") && timber("humid") > 1.5 * timber("boreal"));
    assert!(timber("boreal") > 4.0 * timber("dry"));
    assert!(of("very wet mild").2 > 1.3 * of("warm wet").2 && of("humid").2 > of("boreal").2);
    assert!(of("dry mild").2 < 0.4 * of("humid").2);
}

#[test]
fn each_kind_of_tree_is_met_where_it_belongs() {
    let mut counts: BTreeMap<&str, BTreeMap<String, usize>> = BTreeMap::new();
    for (name, sky) in ALL {
        let (terrain, cover) = land(&sky);
        let kinds = counts.entry(name).or_default();
        for tree in trees(&cover, &terrain, &squares(&terrain, (2.0, 900.0), 400)) {
            *kinds.entry(format!("{:?}", species(&tree))).or_default() += 1;
        }
        println!("{name}: {kinds:?}");
    }
    for (kind, home, foreign) in [
        (Species::Spruce, "boreal", "warm wet"),
        (Species::GiantConifer, "very wet mild", "humid"),
        (Species::Cypress, "warm wet", "humid"),
        (Species::TallPine, "warm wet", "humid"),
        (Species::LiveOak, "warm wet", "boreal"),
        (Species::Palmetto, "warm wet", "dry mild"),
        (Species::ScrubOak, "dry mild", "humid"),
        (Species::Brush, "dry mild", "humid"),
        (Species::Juniper, "dry", "warm wet"),
    ] {
        let of = |name: &str| counts[name].get(&format!("{kind:?}")).copied().unwrap_or(0);
        assert!(of(home) >= 50, "{kind:?}: {} in the {home}", of(home));
        assert!(of(foreign) * 20 < of(home), "{kind:?}: {} in the {foreign}", of(foreign));
    }
}

#[test]
fn a_country_has_every_kind_of_land_and_no_sharp_borders() {
    let forest = forest(&Country);
    let mut met = BTreeSet::new();
    for x in -60..60 {
        for z in -60..60 {
            let at = |dx: f64| (f64::from(x) * 8500.0 + dx, f64::from(z) * 8500.0);
            for (height, steepness) in [(80.0, 0.0), (400.0, 0.02), (1200.0, 0.02), (2600.0, 0.02)] {
                let stand = forest.stand_on(at(0.0).0, at(0.0).1, height, steepness);
                met.insert(stand.biome);
                assert!((stand.mix.iter().sum::<f32>() - 1.0).abs() < 1e-4, "{:?}", stand.mix);
                assert!((0.0..=1.0).contains(&stand.canopy) && stand.timber >= 0.0);
                // On sloping ground, where no marsh comes and goes.
                if steepness > 0.0 {
                    let next = forest.stand_on(at(60.0).0, at(60.0).1, height, steepness);
                    for (a, b) in stand.mix.iter().zip(next.mix) {
                        assert!((a - b).abs() < 0.12, "{:?} beside {:?}", stand.mix, next.mix);
                    }
                }
            }
        }
    }
    println!("{met:?}");
    // Water in hollows and by rivers is not told of here.
    for biome in Biome::ALL.into_iter().filter(|biome| *biome != Biome::Riverside) {
        assert!(met.contains(&biome), "no {}", biome.name());
    }
}

#[test]
fn the_same_seed_and_sky_give_the_same_trees_in_any_order() {
    let (mut terrain, a) = land(&Country);
    let (_, b) = land(&Country);
    let near = squares_near(DVec2::new(3000.0, -2000.0), 900.0);
    let first: Vec<Vec<Thing>> = near.iter().map(|s| a.things_in(&terrain, *s)).collect();
    for ix in 1300..1700 {
        terrain.set_sample(ix, -1000, 900.0);
    }
    let mut second: Vec<Vec<Thing>> = near.iter().rev().map(|s| b.things_in(&terrain, *s)).collect();
    second.reverse();
    assert_eq!(first, second);
    for things in &first {
        assert!(things.windows(2).all(|w| w[0].id < w[1].id));
        for thing in things {
            assert_eq!(a.get(&terrain, thing.id), Some(*thing));
            assert_eq!(thing.id.is_tree(), thing.is_tree());
            assert_eq!(square_of(thing.at), thing.id.square);
        }
    }
}

#[test]
fn a_forest_set_or_taken_away_leaves_no_old_trees() {
    let terrain = Terrain::new(SEED);
    let mut cover = Cover::new(SEED);
    let near = squares_near(DVec2::ZERO, 700.0);
    let all = |cover: &Cover| near.iter().flat_map(|s| cover.things_in(&terrain, *s)).collect::<Vec<Thing>>();
    let before = all(&cover);
    let seen = cover.revision();
    cover.set_forest(Some(forest(&HUMID)));
    assert_eq!(cover.changed_since(seen), Changed::Everywhere);
    let changed = cover.take_changes();
    assert!(near.iter().all(|square| changed.contains(square)));
    let with = all(&cover);
    assert!(with.len() > 2 * before.len());
    cover.set_forest(Some(forest(&DRY)));
    assert!(all(&cover).len() < with.len() / 3);
    // The rocks are the same throughout, and with no forest every tree is as before.
    cover.set_forest(None);
    assert_eq!(all(&cover), before);
    let rocks = |things: &[Thing]| things.iter().filter(|t| !t.is_tree()).copied().collect::<Vec<Thing>>();
    assert_eq!(rocks(&with), rocks(&before));
}

/// The trees and rocks of the old scattered woods, hashed one by one before there was any
/// other forest. Bare games and the scripted plays are played among them.
#[test]
fn with_no_forest_every_tree_is_where_it_was() {
    for (seed, open, was) in [
        (1870, false, 0x356E_1675_CE56_FF39u64),
        (7, false, 0xDF0F_8991_7A32_09BD),
        (1870, true, 0xA5B6_F5DE_C6FC_33E7),
    ] {
        let (terrain, cover) = (if open { Terrain::open(seed) } else { Terrain::new(seed) }, Cover::new(seed));
        let (mut hash, mut count) = (0xCBF2_9CE4_8422_2325u64, 0);
        let mut mix = |n: u64| hash = (hash ^ n).wrapping_mul(0x0100_0000_01B3);
        for square in (0..900).map(|i| ((i % 30 - 15) * 9, (i / 30 - 15) * 9)) {
            for thing in cover.things_in(&terrain, square) {
                count += 1;
                mix(u64::from(thing.id.slot));
                mix(thing.at.x.to_bits() ^ thing.at.y.to_bits().rotate_left(1));
                mix(u64::from(thing.size.to_bits()) << 32 | u64::from(thing.turn.to_bits()));
                for byte in format!("{:?}", thing.kind).bytes() {
                    mix(u64::from(byte));
                }
            }
        }
        println!("seed {seed}: {count} things, {hash:#018X}");
        assert!(was == hash, "seed {seed}: {hash:#018X}");
    }
}

#[test]
fn with_no_forest_a_stand_is_told_by_the_old_woods() {
    let (terrain, cover) = (Terrain::new(SEED), Cover::new(SEED));
    let mut thick = Vec::new();
    for square in squares(&terrain, (10.0, 300.0), 3000) {
        let at = square_middle(square);
        let height = terrain.untouched_height_at(at.x, at.y);
        let stand = cover.woodland().stand_at(at.x, at.y, height, 0.01);
        assert_eq!(stand.canopy, woods(at.x, at.y, height, 0.01));
        assert_eq!(stand.state, StandState::Wild);
        let whole = (0..25).all(|i| {
            let p = at + DVec2::new(f64::from(i % 5 - 2), f64::from(i / 5 - 2)) * 55.0;
            woods(p.x, p.y, terrain.untouched_height_at(p.x, p.y), steepness(&terrain, p)) > 0.97
        });
        if whole {
            thick.push(square);
        }
    }
    assert!(thick.len() > 30, "{}", thick.len());
    let (stems, timber) = density(&cover, &terrain, &thick);
    let said = f64::from(cover.rules().growth.timber);
    println!("the old woods: {stems:.0} stems and {timber:.1} m3 a hectare, said to be {said}");
    assert!((timber / said - 1.0).abs() < 0.15);
}

/// Wooded ground well away from the sea.
fn camp(terrain: &Terrain) -> DVec2 {
    let deep = |at: &DVec2| squares_near(*at, 3000.0).iter().all(|s| {
        let p = square_middle(*s);
        terrain.untouched_height_at(p.x, p.y) > 10.0
    });
    squares(terrain, (40.0, 300.0), 200).into_iter().map(square_middle).find(deep).unwrap() + DVec2::new(17.0, -31.0)
}

#[test]
fn felling_takes_the_nearest_timber_and_no_more_than_was_there() {
    let (terrain, mut cover) = land(&HUMID);
    cover.set_year(1870);
    let at = camp(&terrain);
    let near = squares_near(at, 2500.0);
    let before = trees(&cover, &terrain, &near);
    cover.take_changes();
    let (within, wide) = (cover.timber_within(&terrain, at, 1500.0), cover.timber_within(&terrain, at, 2500.0));
    let seen = cover.revision();
    let cut = cover.fell(&terrain, at, 2500.0, Want::Timber(20_000.0), 1870, false);
    println!("{within:.0} m3 within 1,500 m; cut {:.0} m3 from {:.1} ha", cut.timber, cut.hectares);
    assert!(cut.timber >= 20_000.0 && cut.timber < 20_400.0);
    assert!((cover.timber_within(&terrain, at, 2500.0) - (wide - cut.timber)).abs() < 1e-3);

    // Stumps in a round piece about the camp, everything beyond as it was.
    let after = trees(&cover, &terrain, &near);
    let away = |tree: &&Thing| tree.at.distance(at);
    let stumps: Vec<&Thing> = after.iter().filter(|tree| tree.stage == Stage::STUMP).collect();
    let furthest = stumps.iter().map(away).fold(0.0, f64::max);
    let nearest = after.iter().filter(|t| t.timber() > 0.0).map(|t| away(&t)).fold(f64::INFINITY, f64::min);
    let round = (cut.hectares * 1e4 / std::f64::consts::PI).sqrt();
    println!("stumps out to {furthest:.0} m, timber from {nearest:.0} m; a circle would be {round:.0} m");
    // Bog and thin ground among it is passed over, so a little is left near by.
    assert!(furthest < 1.25 * round + 85.0);
    let far = |things: &[Thing]| things.iter().filter(|t| t.at.distance(at) > furthest + 90.0).copied().collect::<Vec<_>>();
    assert_eq!(far(&before), far(&after));
    let gone: f64 = before.iter().map(Thing::timber).sum::<f64>() - after.iter().map(Thing::timber).sum::<f64>();
    assert!((gone / cut.timber - 1.0).abs() < 0.2, "{gone} m3 of trees gone for {} cut", cut.timber);

    // The logs name just the ground that was cut.
    let changed = cover.take_changes();
    let cut_in: BTreeSet<Square> = stumps.iter().map(|tree| tree.id.square).collect();
    assert!(cut_in.iter().all(|square| changed.contains(square)) && changed.len() <= cut_in.len() + 3);
    let Changed::Regions(regions) = cover.changed_since(seen) else { panic!("everywhere") };
    assert!(!regions.is_empty() && regions.len() <= 4);
    assert!(changed.iter().all(|square| regions.contains(&region_of(*square))));
    assert_eq!(cover.changed_since(cover.revision()), Changed::Regions(Vec::new()));

    // All there is and not a stick more.
    let rest = cover.timber_within(&terrain, at, 1500.0);
    let cut = cover.fell(&terrain, at, 1500.0, Want::Timber(1e9), 1870, false);
    assert!((cut.timber - rest).abs() < 1e-3 * rest);
    assert_eq!(cover.timber_within(&terrain, at, 1500.0), 0.0);
    assert_eq!(cover.fell(&terrain, at, 1500.0, Want::Timber(50.0), 1870, false).timber, 0.0);
}

#[test]
fn cut_forest_comes_back_with_the_years_unless_it_is_kept_open() {
    let (terrain, mut cover) = land(&HUMID);
    cover.set_year(1870);
    let at = camp(&terrain);
    let other = at + DVec2::new(1800.0, 0.0);
    let whole = cover.timber_within(&terrain, at, 200.0);
    cover.fell(&terrain, at, 400.0, Want::Timber(1e9), 1870, false);
    let ground = cover.fell(&terrain, other, 400.0, Want::Hectares(20.0), 1870, true);
    assert!((ground.hectares - 20.0).abs() < 0.4, "{ground:?}");
    let look = |cover: &Cover, at: DVec2| {
        let near: Vec<Thing> = trees(cover, &terrain, &squares_near(at, 400.0));
        let near: Vec<&Thing> = near.iter().filter(|tree| tree.at.distance(at) < 180.0).collect();
        let count = |test: &dyn Fn(&Thing) -> bool| near.iter().filter(|tree| test(tree)).count();
        (
            count(&|t| t.stage == Stage::STUMP),
            count(&|t| t.stage.is_untouched() && species(t).is_sapling()),
            count(&|t| t.timber() > 0.0),
        )
    };
    let state = |cover: &Cover, at: DVec2| {
        cover.woodland().stand_at(at.x, at.y, terrain.untouched_height_at(at.x, at.y), 0.01).state
    };
    let (stumps, _, standing) = look(&cover, at);
    assert!(stumps > 400 && standing == 0, "{stumps} stumps and {standing} standing");
    assert_eq!(state(&cover, at), StandState::Stumps { cut: 1870 });
    cover.take_changes();
    // A year on nothing looks different.
    cover.set_year(1871);
    assert!(cover.take_changes().is_empty());

    cover.set_year(1882);
    assert!(cover.take_changes().contains(&square_of(at)));
    let (stumps, saplings, standing) = look(&cover, at);
    assert!(stumps == 0 && saplings > 400 && standing == 0);
    assert_eq!(state(&cover, at), StandState::Saplings { cut: 1870 });
    assert_eq!(cover.timber_within(&terrain, at, 200.0), 0.0);

    let mut last = 0.0;
    for year in [1920, 1945, 1970] {
        cover.set_year(year);
        let timber = cover.timber_within(&terrain, at, 200.0);
        println!("{year}: {:.2} of its timber", timber / whole);
        assert!(timber > last);
        last = timber;
        assert_eq!(state(&cover, at), StandState::SecondGrowth { cut: 1870 });
    }
    assert!((last / whole - 1.0).abs() < 0.01);
    // The town's ground lost even its stumps.
    assert_eq!(look(&cover, other), (0, 0, 0));
    assert_eq!(state(&cover, other), StandState::Open);
}

#[test]
fn a_line_through_cut_forest_has_only_stumps_to_grub() {
    let (terrain, mut cover) = land(&HUMID);
    let at = camp(&terrain);
    let segment = Segment::straight(at - DVec2::new(150.0, 0.0), at + DVec2::new(150.0, 0.0));
    let whole = (0.0, segment.length);
    let before = cover.along(&terrain, &segment, whole, 13.0);
    cover.fell(&terrain, at, 500.0, Want::Timber(1e9), 1870, false);
    let work = cover.advance_along(&terrain, &segment, whole, 13.0, Stage::TREE_GONE);
    assert_eq!((work.trees(), work.haul.iter().sum::<u32>()), (0, 0));
    let timber = before.iter().filter(|t| t.timber() > 0.0).count() as u32;
    assert_eq!(work.stumps(), timber);
    // What the railway has grubbed out does not come back with the forest beside it.
    cover.set_year(1910);
    assert!(cover.along(&terrain, &segment, whole, 13.0).iter().all(|t| t.timber() == 0.0 || !t.stage.is_untouched()
        || !before.iter().any(|b| b.id == t.id && b.timber() > 0.0)));
}

#[test]
fn openings_clear_what_they_cover_and_a_new_list_marks_only_what_moved() {
    let (terrain, mut cover) = land(&HUMID);
    let at = camp(&terrain);
    let near = squares_near(at, 2600.0);
    let before = trees(&cover, &terrain, &near);
    cover.take_changes();
    let town = Opening { middle: at, radius: 900.0, cleared: 1.0 };
    let far = Opening { middle: at + DVec2::new(60_000.0, 0.0), radius: 3000.0, cleared: 0.7 };
    cover.set_openings(vec![town, far]);
    let after = trees(&cover, &terrain, &near);
    let count = |things: &[Thing], from: f64, to: f64| {
        things.iter().filter(|t| t.at.distance(at) >= from && t.at.distance(at) < to).count()
    };
    let left = count(&after, 0.0, 650.0) as f64 / count(&before, 0.0, 650.0) as f64;
    assert!(left > 0.003 && left < 0.05, "{left}");
    let edge = count(&after, 850.0, 950.0) as f64 / count(&before, 850.0, 950.0) as f64;
    assert!(edge > 0.15 && edge < 0.85, "{edge}");
    assert_eq!(count(&after, 1350.0, 2400.0), count(&before, 1350.0, 2400.0));
    assert!(cover.timber_within(&terrain, at, 600.0) < 0.05 * 113.0 * 100.0);
    let changed = cover.take_changes();
    assert!(changed.contains(&square_of(at)));
    assert!(changed.iter().all(|s| square_middle(*s).distance(at) < 1350.0 + SQUARE));

    // The same again changes nothing, and one that grows changes its own ground.
    let seen = cover.revision();
    cover.set_openings(vec![town, far]);
    assert!(cover.take_changes().is_empty());
    assert_eq!(cover.changed_since(seen), Changed::Regions(Vec::new()));
    cover.set_openings(vec![town, Opening { radius: 3300.0, ..far }]);
    assert!(cover.take_changes().is_empty());
    let Changed::Regions(regions) = cover.changed_since(seen) else { panic!("everywhere") };
    let middle = |r: &(i32, i32)| DVec2::new(f64::from(r.0) + 0.5, f64::from(r.1) + 0.5) * REGION;
    assert!(!regions.is_empty() && regions.iter().all(|r| middle(r).distance(far.middle) < 5000.0 + REGION));
}

#[test]
fn half_settled_country_is_half_cleared() {
    let (terrain, mut cover) = land(&HUMID);
    let at = camp(&terrain);
    let near = squares_near(at, 2500.0);
    let timber = |cover: &Cover| trees(cover, &terrain, &near).iter().map(Thing::timber).sum::<f64>();
    let before = timber(&cover);
    let shares = |mine: f32| {
        let mut shares = vec![0.5; 512 * 512];
        let cell = |v: f64| ((v + 524_288.0) / 2048.0) as usize;
        shares[cell(at.y) * 512 + cell(at.x)] = mine;
        SettledGrid::new(DVec2::splat(-524_288.0), 2048.0, 512, shares)
    };
    let start = Instant::now();
    cover.set_settled(shares(0.5));
    println!("a whole country settled in {:.1} ms", start.elapsed().as_secs_f64() * 1e3);
    let left = timber(&cover) / before;
    assert!(left > 0.33 && left < 0.67, "{left}");
    cover.take_changes();
    let start = Instant::now();
    cover.set_settled(shares(0.8));
    println!("one cell moved in {:.1} ms", start.elapsed().as_secs_f64() * 1e3);
    let changed = cover.take_changes();
    assert!(changed.len() > 10 && changed.len() < near.len());
    assert!(changed.iter().all(|s| (square_middle(*s) - at).abs().max_element() < 3072.0 + SQUARE));
    let about = cover.woodland().stand_about(at.x, at.y, 100.0, 0.01, 2000.0);
    assert!(about.canopy < about.natural.canopy * 0.7);
}

#[test]
fn a_game_can_begin_in_a_forest() {
    let terrain = Terrain::open(SEED);
    let home = camp(&terrain);
    let cover = Cover::new(SEED).with_forest(forest(&HUMID));
    let world = World::beginning_with(terrain, cover, home, 0.4, 1870);
    assert!(world.cover.forest().is_some());
    let segment = world.track.edges().next().unwrap().1.segment;
    let whole = (0.0, segment.length);
    let along = |half| world.cover.along(&world.terrain, &segment, whole, half);
    assert!(along(4.0).iter().all(|t| !t.is_tree()));
    let margin: Vec<Thing> = along(13.0).into_iter().filter(Thing::is_tree).collect();
    assert!(!margin.is_empty() && margin.iter().all(|t| t.stage == Stage::Tree(TreeStage::Stump)));
    assert!(along(80.0).iter().any(|t| t.is_tree() && t.stage.is_untouched()));
}

#[test]
fn wilderness_costs_work() {
    let toil = |cover: &Cover, terrain: &Terrain| {
        let (mut hours, mut count, mut classes) = (0.0, 0.0, [0u32; SizeClass::COUNT]);
        for square in squares(terrain, (20.0, 350.0), 60) {
            let at = square_middle(square);
            let segment = Segment::straight(at - DVec2::new(500.0, 0.0), at + DVec2::new(500.0, 0.0));
            let things = cover.along(terrain, &segment, (0.0, segment.length), 15.0);
            let work = Work::to_bring(&things, Stage::TREE_GONE);
            hours += work.toil(&cover.rules().clearing).man_hours;
            count += 1.0;
            for (sum, n) in classes.iter_mut().zip(work.fell) {
                *sum += n;
            }
        }
        println!("  trees by class: {classes:?}");
        hours / count
    };
    let terrain = Terrain::open(SEED);
    let old = toil(&Cover::new(SEED), &terrain);
    println!("the old woods: {old:.0} man-hours a kilometre of 30 m right of way");
    let of = |sky: Plain| toil(&Cover::new(SEED).with_forest(forest(&sky)), &terrain);
    let hours: BTreeMap<&str, f64> = ALL.into_iter().map(|(name, sky)| (name, of(sky))).collect();
    println!("{hours:.0?}");
    assert!(hours["humid"] > 3.0 * old);
    assert!(hours["very wet mild"] > 3.0 * hours["humid"]);
    assert!(hours["humid"] > hours["boreal"] && hours["boreal"] > 2.0 * hours["dry mild"]);
}

/// Prints what the queries cost. The bounds are loose, so that a busy machine passes.
#[test]
fn a_long_survey_through_dense_forest_is_quick() {
    let ms = |start: Instant| start.elapsed().as_secs_f64() * 1e3;
    let start = Instant::now();
    let (terrain, cover) = land(&HUMID);
    println!("the forest made in {:.1} ms", ms(start));
    let at = camp(&terrain);
    let near = squares_near(at, 2400.0);
    let start = Instant::now();
    let count: usize = near.iter().map(|s| cover.things_in(&terrain, *s).len()).sum();
    let each = ms(start) / near.len() as f64;
    println!("a square grown in {each:.2} ms, with {} things", count / near.len());
    assert!(each < 40.0);

    // Whichever way has the least water on it.
    let way = |i: i32| {
        let out = DVec2::from_angle(f64::from(i));
        Segment::straight(at + out * 5000.0, at + out * 15_000.0)
    };
    let dry = |line: &Segment| {
        let points = (0..100).map(|i| line.point(f64::from(i) * 100.0));
        points.filter(|p| terrain.untouched_height_at(p.x, p.y) > 3.0).count()
    };
    let segment = (0..6).map(way).max_by_key(dry).unwrap();
    let ask = || {
        let start = Instant::now();
        let things = cover.along(&terrain, &segment, (0.0, segment.length), 15.0);
        (ms(start), things.len())
    };
    let (cold, count) = ask();
    let warm = (0..20).map(|_| ask().0).fold(f64::INFINITY, f64::min);
    println!("10 km: {count} things; {cold:.1} ms the first time, {warm:.2} ms after");
    assert!(cold < 2500.0 && warm < 50.0);

    let woodland = cover.woodland().clone();
    let start = Instant::now();
    let mut sum = 0.0;
    for i in 0..200_000 {
        let (x, z) = (f64::from(i % 500) * 1900.0 - 475_000.0, f64::from(i / 500) * 1900.0 - 380_000.0);
        sum += woodland.stand_at(x, z, 120.0, 0.004).canopy;
    }
    println!("a stand in {:.3} microseconds ({sum:.0})", ms(start) * 1e3 / 200_000.0);
    let start = Instant::now();
    let timber = cover.timber_within(&terrain, at, 5000.0);
    let cold = ms(start);
    let start = Instant::now();
    assert_eq!(cover.timber_within(&terrain, at, 5000.0), timber);
    println!("{timber:.0} m3 within 5 km in {cold:.1} ms, and {:.2} ms after", ms(start));
}

#[test]
fn in_dry_country_timber_stands_along_the_rivers_and_never_in_them() {
    let open = Terrain::open(SEED);
    let from = camp(&open);
    let points = (0..=40).map(|i| {
        let at = from + DVec2::new(f64::from(i) * 250.0, 0.0);
        let bank = open.untouched_height_at(at.x, at.y);
        SurveyedPoint { at, bank, width: 80.0, depth: 4.0, usual: 2.0 }
    });
    let river = SurveyedRiver { points: points.collect(), from: None, mouth: RiverMouth::Nowhere, seasonal: false };
    let waters = Arc::new(Watercourses::fit(SEED, WORLD_HALF, &[river], &[]));
    let terrain = Terrain::carved(waters.clone());
    let cover = Cover::new(SEED).with_forest(forest(&DRY));
    // Trees near the river and well away from it, and the ground looked at for each.
    let (mut near, mut far) = ((0.0, 0.0), (0.0, 0.0));
    for square in squares_near(from + DVec2::new(5000.0, 0.0), 5000.0) {
        let middle = square_middle(square);
        let away = waters.nearest_river(middle, 3000.0).map_or(3000.0, |(_, river)| river.at.distance(middle));
        let sum = if away < 150.0 {
            &mut near
        } else if away > 1000.0 {
            &mut far
        } else {
            continue;
        };
        sum.1 += HECTARES;
        for tree in trees(&cover, &terrain, &[square]) {
            assert!(terrain.water_at(tree.at.x, tree.at.y).is_none(), "{tree:?} in the water");
            sum.0 += tree.timber();
        }
    }
    let (near, far) = (near.0 / near.1, far.0 / far.1);
    println!("{near:.0} m3 a hectare by the river and {far:.0} away from it");
    assert!(near > 25.0 && near > 4.0 * far);
}
