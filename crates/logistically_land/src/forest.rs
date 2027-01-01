//! The forest as nature left it: what grows where, how tall, how thick and how much timber,
//! from the climate and the lie of the ground.
//!
//! A [`Forest`] reads the sky's normals once, on a coarse grid over the whole land at a few
//! heights, and answers from that ever after; it keeps nothing of the sky. What it answers
//! for a place is a [`Stand`]. Land with water enough is under forest unless something
//! opens it: marsh in the hollows, bare rock, an old burn. Where water runs short the
//! forest opens into savanna and then grass, with scrub on the hills and timber only along
//! the rivers.
//!
//! No place is wholly of one kind. A stand is a mixture of [`Biome`]s whose shares shift
//! slowly from place to place, and trees are drawn from each by its share, so one kind of
//! country fades into the next. [`crate::woodland`] has what people have done to it since.
use crate::{cover::Species, geology::Site, noise, squares::smoothstep, terrain::WORLD_HALF};
use logistically_core::Sky;

/// Metres between the places where the sky is asked for its normals.
const CLIMATE_STEP: f64 = 16_384.0;
/// Places along one side of the land.
const CLIMATE_SIDE: usize = (2.0 * WORLD_HALF / CLIMATE_STEP) as usize + 1;
/// The heights it is asked about, in metres. Between them the answer is taken as even, and
/// above the last as going on in the same way.
const LEVELS: [f32; 3] = [0.0, 1000.0, 2500.0];
/// Millimetres of water a year that growing things can use for each degree of
/// biotemperature: Holdridge's figure.
const WATER_PER_DEGREE: f32 = 58.93;

/// A kind of country, by what grows there.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Biome {
    /// Maple, beech, birch, hemlock and white pine.
    Northern,
    /// Spruce and fir.
    Boreal,
    /// Boggy hollows in the spruce, with a few stunted trees.
    Muskeg,
    /// Wet hollows in the northern forest: sedge, alder and drowned trees.
    Marsh,
    /// Tall pine, with live oak and palmetto.
    Southern,
    /// Cypress standing in wet bottoms.
    CypressSwamp,
    /// Redwood and Douglas fir.
    TallConifer,
    /// Grass under scattered oaks.
    Savanna,
    Prairie,
    /// Timber along the water in dry country.
    Riverside,
    /// Dense brush and scrub oak on dry hills with mild winters.
    Chaparral,
    /// Juniper on dry hills with cold winters.
    Juniper,
    /// Scattered brush where hardly any rain falls.
    Desert,
    /// Too cold in summer for trees.
    Alpine,
}

impl Biome {
    pub const COUNT: usize = 14;
    pub const ALL: [Biome; Biome::COUNT] = [
        Biome::Northern,
        Biome::Boreal,
        Biome::Muskeg,
        Biome::Marsh,
        Biome::Southern,
        Biome::CypressSwamp,
        Biome::TallConifer,
        Biome::Savanna,
        Biome::Prairie,
        Biome::Riverside,
        Biome::Chaparral,
        Biome::Juniper,
        Biome::Desert,
        Biome::Alpine,
    ];

    /// What a map's key calls it.
    pub fn name(self) -> &'static str {
        match self {
            Biome::Northern => "Northern mixed forest",
            Biome::Boreal => "Boreal forest",
            Biome::Muskeg => "Muskeg",
            Biome::Marsh => "Marsh and wet woods",
            Biome::Southern => "Southern pine forest",
            Biome::CypressSwamp => "Cypress swamp",
            Biome::TallConifer => "Tall conifer forest",
            Biome::Savanna => "Oak savanna",
            Biome::Prairie => "Prairie",
            Biome::Riverside => "Riverside timber",
            Biome::Chaparral => "Chaparral",
            Biome::Juniper => "Juniper scrub",
            Biome::Desert => "Desert scrub",
            Biome::Alpine => "Above the tree line",
        }
    }
}

/// One kind of tree in a biome.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Grower {
    pub species: Species,
    /// Its share of the biome's trees. The shares of a biome need not add up to one.
    pub share: f32,
    /// The least and greatest size of a grown one.
    pub size: (f32, f32),
}

/// What grows in one biome.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BiomeRules {
    /// The share of the ground under the crowns of its trees.
    pub canopy: f32,
    pub trees: &'static [Grower],
    /// The share of its trees that are saplings.
    pub saplings: f32,
    /// What grows among and under the trees, and the share of the places for it, two to each
    /// hundred square metres, where it does.
    pub under: Species,
    pub undergrowth: f32,
}

/// Every tunable number of the natural forest. Pairs are the values between which a thing
/// goes from not at all to wholly. All are judgements, set against where such forests stand
/// in North America, but for what is said of a source.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ForestRules {
    /// What grows in each biome, in the order of [`Biome::ALL`].
    pub biomes: [BiomeRules; Biome::COUNT],
    /// Water in a year over what could be used in it (Holdridge's ratio, upside down):
    /// where savanna gives way to closed forest, where grass gives way to savanna, and
    /// where desert gives way to grass.
    pub forest_water: (f32, f32),
    pub savanna_water: (f32, f32),
    pub grass_water: (f32, f32),
    /// Mean of the warmest month, in degrees, between which trees come in: the tree line.
    pub tree_line: (f32, f32),
    /// Between these trees go from stunted to their full size; and the size of a stunted one.
    pub full_growth: (f32, f32),
    pub stunted: f32,
    /// Boreal forest gives way to the northern as the warmest month rises through these and
    /// is not met where the coldest is above the second pair.
    pub boreal_summer: (f32, f32),
    pub boreal_winter: (f32, f32),
    /// Southern forest comes in as the coldest month rises through the first and the warmest
    /// through the second. Loblolly pine and bald cypress reach Delaware, at about 0 C, and
    /// the map ends not far south of that: this is as cold as they can be let stand, so that
    /// its south has a forest of its own.
    pub southern_winter: (f32, f32),
    pub southern_summer: (f32, f32),
    /// Tall conifers come in as the year's water, in millimetres, rises through the first,
    /// where the coldest month is not below the second nor the warmest above the third.
    pub tall_water: (f32, f32),
    pub tall_winter: (f32, f32),
    pub tall_cool: (f32, f32),
    /// They stand on slopes from the first (rise over run), and on any ground where the
    /// coldest month is above the second.
    pub tall_slope: (f32, f32),
    pub tall_mild: (f32, f32),
    /// Scrub on dry hills is chaparral rather than juniper as the coldest month rises
    /// through these.
    pub mild_scrub: (f32, f32),
    /// Rise over run at which dry ground comes to count as hills; and the share of the dry
    /// flats, and of savanna on the hills, that is scrub too.
    pub hills: (f32, f32),
    pub scrub_on_flats: f32,
    pub scrub_in_savanna: f32,
    /// Ground this many metres below what lies 100 m round it is wet, unless it is steeper
    /// than the second.
    pub hollow: (f32, f32),
    pub hollow_slope: (f32, f32),
    /// Level ground (rise over run) is wet in patches about so many metres across, where the
    /// noise is between these.
    pub flat_slope: (f32, f32),
    pub flat_scale: f64,
    pub flat_wet: (f32, f32),
    /// How far from a river's edge, in metres, the ground is damp: wholly within the first
    /// and not at all beyond the second. And how wet that makes it in humid country.
    pub river: (f32, f32),
    pub river_flats: f32,
    /// Rise over run between which trees lose their hold, and metres of soil between which
    /// they find one.
    pub too_steep: (f32, f32),
    pub enough_soil: (f32, f32),
    /// Old burns and blowdowns: metres across, the noise between which one begins and is
    /// open, how much of the canopy is left and the share of its trees that are saplings.
    pub gap_scale: f64,
    pub gap_at: (f32, f32),
    pub gap_canopy: f32,
    pub gap_saplings: f32,
    /// How far noise shifts the climate to ragged the borders between biomes: degrees, and a
    /// share of the water; and over how many metres.
    pub warmth_noise: f32,
    pub water_noise: f32,
    pub border_scale: f64,
    /// The share of candidates, one to a hundred square metres, that grow a tree under full
    /// canopy; and how much fewer in the thin places of a wood, and how many metres across
    /// those are.
    pub thickest: f32,
    pub thinner: f32,
    pub clump_scale: f64,
    /// How far clumps push the edge of a wood in and out, as a share of its canopy.
    pub ragged: f32,
    /// The share of trees that are of the same kind as those round about, and over how many
    /// metres.
    pub alike: f32,
    pub alike_scale: f64,
    /// The soil supposed, in metres, where nobody says.
    pub usual_soil: f32,
}

const fn tree(species: Species, share: f32, low: f32, high: f32) -> Grower {
    Grower { species, share, size: (low, high) }
}

const NORTHERN: &[Grower] = &[
    tree(Species::Broadleaf, 0.36, 0.9, 1.8),
    tree(Species::WideBroadleaf, 0.06, 1.0, 1.5),
    tree(Species::SmallBroadleaf, 0.10, 0.8, 1.3),
    tree(Species::Birch, 0.13, 1.0, 1.7),
    tree(Species::Conifer, 0.18, 0.9, 1.7),
    tree(Species::TallConifer, 0.10, 1.0, 1.7),
    tree(Species::Pine, 0.04, 0.9, 1.5),
    tree(Species::Snag, 0.03, 0.9, 1.6),
];
const BOREAL: &[Grower] = &[
    tree(Species::Spruce, 0.66, 0.65, 1.15),
    tree(Species::Conifer, 0.16, 0.7, 1.15),
    tree(Species::Birch, 0.12, 0.8, 1.2),
    tree(Species::Pine, 0.03, 0.7, 1.0),
    tree(Species::Snag, 0.03, 0.7, 1.2),
];
const MUSKEG: &[Grower] = &[tree(Species::Spruce, 0.88, 0.2, 0.55), tree(Species::Snag, 0.12, 0.4, 0.8)];
const MARSH: &[Grower] = &[
    tree(Species::SmallBroadleaf, 0.40, 0.6, 1.1),
    tree(Species::Birch, 0.20, 0.7, 1.1),
    tree(Species::Conifer, 0.18, 0.6, 1.1),
    tree(Species::Snag, 0.22, 0.7, 1.3),
];
const SOUTHERN: &[Grower] = &[
    tree(Species::TallPine, 0.62, 0.7, 1.15),
    tree(Species::LiveOak, 0.09, 0.7, 1.2),
    tree(Species::Broadleaf, 0.14, 0.8, 1.6),
    tree(Species::SmallBroadleaf, 0.10, 0.8, 1.2),
    tree(Species::Palmetto, 0.03, 0.6, 1.1),
    tree(Species::Snag, 0.02, 0.9, 1.5),
];
const CYPRESS_SWAMP: &[Grower] = &[
    tree(Species::Cypress, 0.70, 0.6, 1.2),
    tree(Species::SmallBroadleaf, 0.12, 0.8, 1.2),
    tree(Species::Palmetto, 0.13, 0.6, 1.1),
    tree(Species::Snag, 0.05, 0.9, 1.6),
];
const TALL_CONIFER: &[Grower] = &[
    tree(Species::GiantConifer, 0.17, 0.55, 1.2),
    tree(Species::GiantConifer, 0.18, 0.35, 0.6),
    tree(Species::TallConifer, 0.42, 1.1, 1.8),
    tree(Species::Conifer, 0.14, 0.8, 1.4),
    tree(Species::Broadleaf, 0.06, 0.8, 1.4),
    tree(Species::Snag, 0.03, 1.2, 2.0),
];
const SAVANNA: &[Grower] = &[
    tree(Species::WideBroadleaf, 0.55, 0.8, 1.2),
    tree(Species::Broadleaf, 0.20, 0.7, 1.1),
    tree(Species::SmallBroadleaf, 0.15, 0.7, 1.1),
    tree(Species::ScrubOak, 0.10, 0.8, 1.3),
];
const PRAIRIE: &[Grower] =
    &[tree(Species::WideBroadleaf, 0.4, 0.7, 1.1), tree(Species::SmallBroadleaf, 0.6, 0.6, 1.0)];
const RIVERSIDE: &[Grower] = &[
    tree(Species::Broadleaf, 0.50, 0.9, 1.6),
    tree(Species::SmallBroadleaf, 0.35, 0.8, 1.3),
    tree(Species::WideBroadleaf, 0.10, 0.9, 1.3),
    tree(Species::Snag, 0.05, 0.8, 1.4),
];
const CHAPARRAL: &[Grower] = &[tree(Species::Brush, 0.60, 0.7, 1.3), tree(Species::ScrubOak, 0.40, 0.6, 1.2)];
const JUNIPER: &[Grower] = &[tree(Species::Juniper, 0.85, 0.6, 1.25), tree(Species::Brush, 0.15, 0.4, 0.8)];
const DESERT: &[Grower] = &[tree(Species::Brush, 1.0, 0.3, 0.7)];
const ALPINE: &[Grower] = &[tree(Species::Brush, 1.0, 0.2, 0.4)];

impl Default for ForestRules {
    fn default() -> Self {
        let of = |canopy, trees, saplings, under, undergrowth| BiomeRules { canopy, trees, saplings, under, undergrowth };
        let (brush, palmetto) = (Species::Brush, Species::Palmetto);
        let (soft, broad) = (Species::SaplingConifer, Species::SaplingBroadleaf);
        Self {
            biomes: [
                of(0.97, NORTHERN, 0.06, broad, 0.04),
                of(1.0, BOREAL, 0.08, soft, 0.10),
                of(0.22, MUSKEG, 0.10, soft, 0.02),
                of(0.35, MARSH, 0.20, broad, 0.05),
                of(0.88, SOUTHERN, 0.05, palmetto, 0.10),
                of(0.85, CYPRESS_SWAMP, 0.02, palmetto, 0.14),
                of(1.0, TALL_CONIFER, 0.05, soft, 0.06),
                of(0.20, SAVANNA, 0.04, brush, 0.02),
                of(0.006, PRAIRIE, 0.10, brush, 0.002),
                of(0.75, RIVERSIDE, 0.12, broad, 0.10),
                of(0.80, CHAPARRAL, 0.0, brush, 0.70),
                of(0.38, JUNIPER, 0.0, brush, 0.12),
                of(0.04, DESERT, 0.0, brush, 0.04),
                of(0.0, ALPINE, 0.0, brush, 0.0),
            ],
            forest_water: (0.75, 1.10),
            savanna_water: (0.45, 0.80),
            grass_water: (0.15, 0.35),
            tree_line: (9.0, 11.0),
            full_growth: (10.0, 15.5),
            stunted: 0.3,
            boreal_summer: (17.5, 22.5),
            boreal_winter: (-5.0, -1.0),
            southern_winter: (-2.5, 1.0),
            southern_summer: (20.0, 23.0),
            tall_water: (1200.0, 1600.0),
            tall_winter: (-12.0, -7.0),
            tall_slope: (0.04, 0.14),
            tall_mild: (-3.0, 1.0),
            tall_cool: (24.0, 27.5),
            mild_scrub: (-4.0, -1.0),
            hills: (0.03, 0.12),
            scrub_on_flats: 0.12,
            scrub_in_savanna: 0.45,
            hollow: (1.5, 5.0),
            hollow_slope: (0.05, 0.14),
            flat_slope: (0.015, 0.05),
            flat_scale: 2100.0,
            flat_wet: (0.22, 0.45),
            river: (60.0, 260.0),
            river_flats: 0.5,
            too_steep: (0.75, 1.30),
            enough_soil: (0.03, 0.20),
            gap_scale: 5200.0,
            gap_at: (0.42, 0.50),
            gap_canopy: 0.18,
            gap_saplings: 0.75,
            warmth_noise: 1.6,
            water_noise: 0.16,
            border_scale: 9000.0,
            thickest: 0.96,
            thinner: 0.45,
            clump_scale: 85.0,
            ragged: 0.35,
            alike: 0.35,
            alike_scale: 95.0,
            usual_soil: 2.0,
        }
    }
}

/// The ground at a place, as far as trees care.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Footing {
    /// Metres above the sea.
    pub height: f32,
    /// Rise over run.
    pub slope: f32,
    /// How far it lies below the ground 100 m round it, in metres; negative on a rise.
    pub hollow: f32,
    /// Metres of earth over the rock.
    pub soil: f32,
    /// Metres to the edge of the nearest river; infinite where none is near.
    pub river: f32,
}

impl From<&Site> for Footing {
    fn from(site: &Site) -> Self {
        Footing { height: site.height, slope: site.slope(), hollow: site.hollow, soil: site.soil, river: f32::INFINITY }
    }
}

/// What grows at a place.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stand {
    /// The share of the ground under the crowns of trees, 0 to 1.
    pub canopy: f32,
    /// How tall its grown trees are, in metres. The tallest stand half as high again.
    pub stature: f32,
    /// Cubic metres of trunk to the hectare.
    pub timber: f32,
    /// The kind of country it mostly is.
    pub biome: Biome,
    /// The share of each biome in it, in the order of [`Biome::ALL`]. They add up to one.
    pub mix: [f32; Biome::COUNT],
    /// The size of trees here against their usual size.
    pub vigour: f32,
    /// How far this is an old burn or blowdown, 0 to 1.
    pub gap: f32,
}

/// The climate of a place, as far as trees care.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Growing {
    /// Mean of the warmest month and the coldest, in degrees.
    pub warmest: f32,
    pub coldest: f32,
    /// Millimetres of water in a year.
    pub water: f32,
    /// Mean over the year with every month counted as at least 0 and at most 30 degrees:
    /// Holdridge's biotemperature.
    pub warmth: f32,
}

impl Growing {
    fn mixed(self, other: Growing, t: f32) -> Growing {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Growing {
            warmest: mix(self.warmest, other.warmest),
            coldest: mix(self.coldest, other.coldest),
            water: mix(self.water, other.water),
            warmth: mix(self.warmth, other.warmth),
        }
    }

    /// Water over what growing things could use.
    pub fn moisture(&self) -> f32 {
        self.water.max(0.0) / (WATER_PER_DEGREE * self.warmth.max(1.0))
    }
}

/// What the trees of a biome come to, worked out from its rules once.
#[derive(Clone, Copy, Debug, Default)]
struct Yield {
    shares: f32,
    /// Cubic metres of trunk in the average tree, saplings counted.
    timber: f32,
    /// Metres, by how much of the timber each kind holds.
    stature: f32,
}

/// The natural forest of one land.
#[derive(Clone, Debug)]
pub struct Forest {
    seed: u32,
    rules: ForestRules,
    /// Row by row from the north-west corner, each place at every one of [`LEVELS`].
    climate: Box<[[Growing; LEVELS.len()]]>,
    yields: [Yield; Biome::COUNT],
}

impl Forest {
    /// The forest of the land made from `seed` under a sky. The sky is asked for its normals
    /// some 13,000 times and then let go.
    pub fn new(seed: u32, sky: &dyn Sky) -> Self {
        Self::with_rules(seed, sky, ForestRules::default())
    }

    pub fn with_rules(seed: u32, sky: &dyn Sky, rules: ForestRules) -> Self {
        let place = |i: usize| i as f64 * CLIMATE_STEP - WORLD_HALF;
        let climate = (0..CLIMATE_SIDE * CLIMATE_SIDE)
            .map(|n| {
                LEVELS.map(|level| {
                    let normals = sky.normals(place(n % CLIMATE_SIDE), place(n / CLIMATE_SIDE), f64::from(level));
                    let months = normals.temperature;
                    Growing {
                        warmest: months.iter().copied().fold(f64::MIN, f64::max) as f32,
                        coldest: months.iter().copied().fold(f64::MAX, f64::min) as f32,
                        water: normals.yearly_precipitation() as f32,
                        warmth: (months.iter().map(|t| t.clamp(0.0, 30.0)).sum::<f64>() / 12.0) as f32,
                    }
                })
            })
            .collect();
        let yields = rules.biomes.map(|biome| {
            let mut sum = Yield::default();
            let mut height = 0.0;
            for grower in biome.trees {
                let (low, high) = grower.size;
                // The mean of the cube of a size drawn evenly between the two.
                let cube = 0.25 * (low + high) * (low * low + high * high);
                let timber = grower.share * grower.species.timber(1.0) as f32 * cube;
                // Where there is no timber the scrub's own height tells.
                let weight = timber + 1e-4 * grower.share;
                sum.shares += grower.share;
                sum.timber += timber;
                sum.stature += weight * grower.species.height() * 0.5 * (low + high);
                height += weight;
            }
            sum.timber *= (1.0 - biome.saplings) / sum.shares;
            sum.stature /= height;
            sum
        });
        Self { seed, rules, climate, yields }
    }

    pub fn seed(&self) -> u32 {
        self.seed
    }

    pub fn rules(&self) -> &ForestRules {
        &self.rules
    }

    /// The climate at a place and height, between the points where the sky was asked.
    pub fn growing(&self, x: f64, z: f64, height: f32) -> Growing {
        let along = |v: f64| {
            let v = ((v + WORLD_HALF) / CLIMATE_STEP).clamp(0.0, (CLIMATE_SIDE - 1) as f64);
            let i = (v as usize).min(CLIMATE_SIDE - 2);
            (i, (v - i as f64) as f32)
        };
        let ((ix, tx), (iz, tz)) = (along(x), along(z));
        let height = height.max(0.0);
        let low = usize::from(height > LEVELS[1]);
        let up = (height - LEVELS[low]) / (LEVELS[low + 1] - LEVELS[low]);
        let at = |ix: usize, iz: usize| {
            let levels = &self.climate[iz * CLIMATE_SIDE + ix];
            levels[low].mixed(levels[low + 1], up)
        };
        let row = |iz: usize| at(ix, iz).mixed(at(ix + 1, iz), tx);
        row(iz).mixed(row(iz + 1), tz)
    }

    /// What nature grows at a place, for a caller who knows only how high the ground is and
    /// its `steepness`, one less the upward part of its normal. Without the lie of the ground
    /// round it, wet hollows and the timber along small streams are missed.
    pub fn stand_on(&self, x: f64, z: f64, height: f32, steepness: f32) -> Stand {
        let up = (1.0 - steepness).clamp(0.05, 1.0);
        let slope = (1.0 / (up * up) - 1.0).max(0.0).sqrt();
        let soil = self.rules.usual_soil;
        self.stand(x, z, &Footing { height, slope, hollow: 0.0, soil, river: f32::INFINITY })
    }

    /// What nature grows at a place. Whether it is under water is for the caller to know.
    pub fn stand(&self, x: f64, z: f64, ground: &Footing) -> Stand {
        let r = &self.rules;
        let step = |(low, high): (f32, f32), v: f32| smoothstep(low, high, v);
        let noise = |scale: f64, octaves: u32, salt: u32| noise::fbm(x / scale, z / scale, octaves, self.seed ^ salt);

        let climate = self.growing(x, z, ground.height);
        let shift = r.warmth_noise * noise(r.border_scale, 2, 0xF001);
        let (warmest, coldest) = (climate.warmest + shift, climate.coldest + shift);
        let wetter = 1.0 + r.water_noise * noise(r.border_scale, 2, 0xF002);
        let (water, moisture) = (climate.water * wetter, climate.moisture() * wetter);

        // How wet underfoot.
        let near_river = 1.0 - step(r.river, ground.river);
        let flat = 1.0 - step(r.flat_slope, ground.slope);
        let mut wet = step(r.hollow, ground.hollow) * (1.0 - step(r.hollow_slope, ground.slope));
        let mut damp = near_river.max(wet);
        if flat > 0.0 {
            wet = wet.max(flat * step(r.flat_wet, noise(r.flat_scale, 2, 0xF003)));
            wet = wet.max(flat * near_river * r.river_flats);
        }
        damp *= 1.0 - step(r.hills, ground.slope);

        // Closed forest, savanna, and open country.
        let forest = step(r.forest_water, moisture);
        let savanna = (1.0 - forest) * step(r.savanna_water, moisture);
        let open = 1.0 - forest - savanna;

        let mut mix = [0.0; Biome::COUNT];
        let mut add = |biome: Biome, share: f32| mix[biome as usize] += share;
        let treed = step(r.tree_line, warmest);
        add(Biome::Alpine, 1.0 - treed);

        let where_tall = step(r.tall_slope, ground.slope).max(step(r.tall_mild, coldest));
        let cool = 1.0 - step(r.tall_cool, warmest);
        let tall = step(r.tall_water, water) * step(r.tall_winter, coldest) * cool * where_tall;
        let boreal = (1.0 - tall) * (1.0 - step(r.boreal_summer, warmest)) * (1.0 - step(r.boreal_winter, coldest));
        let southern =
            (1.0 - tall - boreal) * step(r.southern_winter, coldest) * step(r.southern_summer, warmest);
        let northern = 1.0 - tall - boreal - southern;
        let forest = forest * treed;
        add(Biome::TallConifer, forest * tall);
        add(Biome::Boreal, forest * boreal * (1.0 - wet));
        add(Biome::Muskeg, forest * boreal * wet);
        add(Biome::Southern, forest * southern * (1.0 - wet));
        add(Biome::CypressSwamp, forest * southern * wet);
        add(Biome::Northern, forest * northern * (1.0 - wet));
        add(Biome::Marsh, forest * northern * wet);

        let (savanna, open) = (savanna * treed, open * treed);
        add(Biome::Riverside, (savanna + open) * damp);
        let (savanna, open) = (savanna * (1.0 - damp), open * (1.0 - damp));
        let hills = step(r.hills, ground.slope);
        let grass = step(r.grass_water, moisture);
        let scrub = savanna * r.scrub_in_savanna * hills + open * grass * hills.max(r.scrub_on_flats);
        let chaparral = step(r.mild_scrub, coldest);
        add(Biome::Chaparral, scrub * chaparral);
        add(Biome::Juniper, scrub * (1.0 - chaparral));
        add(Biome::Savanna, savanna * (1.0 - r.scrub_in_savanna * hills));
        add(Biome::Prairie, open * grass * (1.0 - hills.max(r.scrub_on_flats)));
        add(Biome::Desert, open * (1.0 - grass));

        let vigour = r.stunted + (1.0 - r.stunted) * step(r.full_growth, warmest);
        let gap = if forest > 0.0 { forest * step(r.gap_at, noise(r.gap_scale, 3, 0xF004)) } else { 0.0 };
        let hold = (1.0 - step(r.too_steep, ground.slope))
            * step(r.enough_soil, ground.soil)
            * (1.0 - (1.0 - r.gap_canopy) * gap);

        let (mut canopy, mut timber, mut stature) = (0.0, 0.0, 0.0);
        let mut biome = Biome::Alpine;
        for kind in Biome::ALL {
            let share = mix[kind as usize];
            if share > mix[biome as usize] {
                biome = kind;
            }
            let under = share * r.biomes[kind as usize].canopy;
            let of = &self.yields[kind as usize];
            canopy += under;
            timber += under * of.timber;
            stature += under * of.stature;
        }
        let stature = if canopy > 0.0 { vigour * stature / canopy } else { 0.0 };
        // A hundred candidates to the hectare.
        let old = 1.0 - r.gap_saplings * gap;
        let timber = timber * hold * vigour.powi(3) * old * 100.0 * self.usual_thickness();
        Stand { canopy: canopy * hold, stature, timber, biome, mix, vigour, gap }
    }

    /// The share of candidates that grow a tree under full canopy, taken over clumps and thin
    /// places together.
    fn usual_thickness(&self) -> f32 {
        // `thin` averages a tenth over the noise it is made from. Checked by a test.
        self.rules.thickest * (1.0 - 0.10 * self.rules.thinner)
    }

    /// The share of candidates about a place that grow a tree, given its stand: clumps and
    /// thin places, and an edge that they push in and out.
    pub(crate) fn chance(&self, x: f64, z: f64, stand: &Stand) -> f32 {
        let r = &self.rules;
        let lumps = noise::perlin(x / r.clump_scale, z / r.clump_scale, self.seed ^ 0xF005);
        let edge = 4.0 * stand.canopy * (1.0 - stand.canopy);
        let canopy = (stand.canopy + r.ragged * lumps * edge * stand.canopy).clamp(0.0, 1.0);
        let thin = smoothstep(0.15, 0.55, -lumps);
        canopy * r.thickest * (1.0 - r.thinner * thin)
    }

    /// The tree that grows at a candidate's place, and its size, from three draws of 0 to 1.
    /// `like` is the same for candidates that are to be alike.
    pub(crate) fn pick(&self, stand: &Stand, like: f32, kind: f32, young: f32, size: f32) -> (Species, f32) {
        let r = &self.rules;
        // A biome by how many of the trees are its own; what is left of the draw says which
        // of its trees.
        let total: f32 = stand.mix.iter().zip(&r.biomes).map(|(share, biome)| share * biome.canopy).sum();
        let mut left = kind * total;
        let mut found = stand.biome;
        for biome in Biome::ALL {
            let share = stand.mix[biome as usize] * r.biomes[biome as usize].canopy;
            if share > 0.0 {
                found = biome;
                if left < share {
                    break;
                }
                left -= share;
            }
        }
        let biome = &r.biomes[found as usize];
        let mut left = like * self.yields[found as usize].shares;
        let mut grower = biome.trees[0];
        for tree in biome.trees {
            grower = *tree;
            if left < tree.share {
                break;
            }
            left -= tree.share;
        }
        let old = (1.0 - biome.saplings) * (1.0 - r.gap_saplings * stand.gap);
        if young >= old && grower.species.has_timber() {
            return (grower.species.sapling(), 0.7 + 0.7 * size);
        }
        let (low, high) = grower.size;
        (grower.species, (low + (high - low) * size) * stand.vigour)
    }

    /// What grows under the trees at one of the places for it, if anything does.
    pub(crate) fn under(&self, stand: &Stand, chance: f32, size: f32) -> Option<(Species, f32)> {
        let mut left = chance;
        for biome in Biome::ALL {
            let rules = &self.rules.biomes[biome as usize];
            let share = stand.mix[biome as usize] * rules.undergrowth;
            if left < share {
                return Some((rules.under, (0.45 + 0.6 * size) * stand.vigour));
            }
            left -= share;
        }
        None
    }
}

impl Stand {
    /// The share of each kind of tree in it, for those that have any. They add up to one.
    /// Saplings are not told apart.
    pub fn species(&self, rules: &ForestRules) -> Vec<(Species, f32)> {
        let of = |biome: Biome| self.mix[biome as usize] * rules.biomes[biome as usize].canopy;
        let total: f32 = Biome::ALL.into_iter().map(of).sum();
        let mut found: Vec<(Species, f32)> = Vec::new();
        for biome in Biome::ALL.into_iter().filter(|biome| of(*biome) > 0.0) {
            let trees = rules.biomes[biome as usize].trees;
            let all: f32 = trees.iter().map(|tree| tree.share).sum();
            for tree in trees {
                let share = of(biome) / total * tree.share / all;
                match found.iter_mut().find(|f| f.0 == tree.species) {
                    Some(same) => same.1 += share,
                    None => found.push((tree.species, share)),
                }
            }
        }
        found
    }
}
