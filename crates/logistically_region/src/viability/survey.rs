//! The survey of the whole country: its layers, and why a place is good or poor.
use glam::DVec2;
use logistically_core::{Ground, Sky, SEA_LEVEL};
use serde::{Deserialize, Serialize};

use super::farming::FarmYear;
use super::rules::Rules;
use crate::field::Field;
use crate::waters::{WaterKind, Waters};

/// One of the things that make a place fit to live in, each from 0 to 1.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Layer {
    /// Fresh water within reach through the driest months.
    Water,
    /// Land that feeds people: ploughed, watered by ditch, or grazed.
    Land,
    /// Ground to build on: not steep, not under water, not a flood bed.
    Building,
    /// Ways of getting about before the railway: harbours, rivers, crossings, passes.
    Ways,
    /// A climate that people will bear.
    Climate,
}

impl Layer {
    pub const ALL: [Layer; 5] = [Layer::Water, Layer::Land, Layer::Building, Layer::Ways, Layer::Climate];

    pub fn name(self) -> &'static str {
        match self {
            Layer::Water => "Water",
            Layer::Land => "Land",
            Layer::Building => "Building ground",
            Layer::Ways => "Ways",
            Layer::Climate => "Climate",
        }
    }
}

/// The layers at one place.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Layers {
    pub water: f32,
    pub land: f32,
    pub building: f32,
    pub ways: f32,
    pub climate: f32,
}

impl Layers {
    pub fn get(&self, layer: Layer) -> f32 {
        match layer {
            Layer::Water => self.water,
            Layer::Land => self.land,
            Layer::Building => self.building,
            Layer::Ways => self.ways,
            Layer::Climate => self.climate,
        }
    }
}

/// A reason for a place to be easy to get to before the railway.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Way {
    Harbour,
    OpenCoast,
    LakeShore,
    /// A river large enough for boats.
    BoatRiver,
    RiverMouth,
    /// Where two rivers meet.
    Confluence,
    /// Where a river worth the name can be forded, or is narrow.
    Crossing,
    Pass,
    /// Where a river leaves the hills.
    ValleyMouth,
}

impl Way {
    pub const ALL: [Way; 9] = [
        Way::Harbour,
        Way::OpenCoast,
        Way::LakeShore,
        Way::BoatRiver,
        Way::RiverMouth,
        Way::Confluence,
        Way::Crossing,
        Way::Pass,
        Way::ValleyMouth,
    ];

    pub fn words(self) -> &'static str {
        match self {
            Way::Harbour => "Sheltered coast",
            Way::OpenCoast => "Open coast",
            Way::LakeShore => "Lake shore",
            Way::BoatRiver => "River large enough for boats",
            Way::RiverMouth => "River mouth",
            Way::Confluence => "Meeting of two rivers",
            Way::Crossing => "Good place to cross the river",
            Way::Pass => "Pass through the hills",
            Way::ValleyMouth => "Mouth of a valley",
        }
    }
}

/// Something the survey cannot know of that draws people to a place: a mine, a railway
/// junction, a fort. Its people are supplied from outside, so it needs neither water nor
/// land of its own, only ground to build on.
#[derive(Clone, PartialEq, Debug)]
pub struct Attraction {
    pub at: DVec2,
    /// How strongly it draws, 0 to 1.
    pub pull: f64,
    /// Metres to where the pull is gone.
    pub radius: f64,
    /// What to say of it: "Coal mine at Elk Fork".
    pub words: String,
}

impl Attraction {
    /// Its pull at a point: full where it stands and nothing at its radius.
    pub fn pull_at(&self, at: DVec2) -> f64 {
        let t = 1.0 - (self.at.distance(at) / self.radius.max(1.0)).min(1.0);
        self.pull.clamp(0.0, 1.0) * t * t * (3.0 - 2.0 * t)
    }
}

/// The nearest dependable fresh water to a place, or failing that the best there is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Fresh {
    kind: WaterKind,
    distance: f32,
    dry_months: u8,
}

/// Everything the survey keeps of one cell.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Cell {
    /// The best place in the cell for a town.
    pub site: DVec2,
    /// Whether the whole cell is under water.
    pub drowned: bool,
    pub layers: Layers,
    pub ways: [f32; Way::ALL.len()],
    pub irrigated: bool,
    pub pasture: f32,
    fresh: Option<Fresh>,
    wells: f32,
    growing_months: u8,
    warm_months: u8,
    rain: f32,
    slope: f32,
    flood: f32,
    height: f32,
    coldest: f32,
    warmest: f32,
    /// People to the square kilometre, and the most the water could keep in one town.
    density: f32,
    water_people: f32,
}

/// What can be said of a place in words, for a tooltip.
#[derive(Clone, PartialEq, Debug)]
pub struct Explanation {
    pub layers: Layers,
    /// How well a town could live there, 0 to 1.
    pub viability: f32,
    /// About how many people could live in a town there before the railway.
    pub people: f32,
    /// One line for each thing worth saying, the weightiest first.
    pub words: Vec<String>,
}

/// How well a town could live at every place on the map.
#[derive(Clone, Debug)]
pub struct Viability {
    pub(crate) cells: Field<Cell>,
    /// The two answers with nothing drawn from outside.
    plain: Field<(f32, f32)>,
    combined: Field<f32>,
    people: Field<f32>,
    attractions: Vec<Attraction>,
    attraction_people: f64,
}

/// What the ground is like at a point: its height, and its slope by two short steps.
fn ground_at(ground: &dyn Ground, at: DVec2, span: f64) -> (f64, f64) {
    let h = f64::from(ground.height(at.x, at.y));
    let dx = f64::from(ground.height(at.x + span, at.y)) - h;
    let dz = f64::from(ground.height(at.x, at.y + span)) - h;
    (h, dx.hypot(dz) / span)
}

/// Either or both: 1 when any is 1, and more with two than with one.
fn either(values: impl IntoIterator<Item = f64>) -> f64 {
    1.0 - values.into_iter().fold(1.0, |left, v| left * (1.0 - v.clamp(0.0, 1.0)))
}

/// Heights in the eight directions two cells off, less the height here. Off the map
/// counts as level.
fn round_about(low: &Field<f32>, ix: usize, iz: usize) -> [f64; 8] {
    const ROUND: [(i64, i64); 8] = [(0, -2), (2, -2), (2, 0), (2, 2), (0, 2), (-2, 2), (-2, 0), (-2, -2)];
    let here = *low.get(ix, iz);
    ROUND.map(|(dx, dz)| {
        let (x, z) = (ix as i64 + dx, iz as i64 + dz);
        let on = |i: i64| i >= 0 && (i as usize) < low.side();
        if on(x) && on(z) { f64::from(*low.get(x as usize, z as usize) - here) } else { 0.0 }
    })
}

/// How high the ground climbs to both sides of the easiest way through, if the ground
/// falls or runs level before and behind: what makes a pass.
fn pass_climb(round: &[f64; 8]) -> f64 {
    (0..4)
        .map(|k| {
            let through = round[k].max(round[k + 4]);
            let sides = round[(k + 2) % 8].min(round[(k + 6) % 8]);
            // The way through must drop on both sides, or it is only a valley.
            if through < -0.15 * sides { sides } else { 0.0 }
        })
        .fold(0.0, f64::max)
}

/// Every value replaced by the mean of those round it, weighted by a bell curve `spread`
/// metres wide. Off the map is taken to be like what is on it.
fn blurred(field: &Field<f32>, spread: f64) -> Field<f32> {
    let side = field.side();
    let reach = ((3.0 * spread / field.cell()).ceil() as usize).max(1);
    let weight: Vec<f64> = (0..=reach).map(|k| (-0.5 * (k as f64 * field.cell() / spread).powi(2)).exp()).collect();
    let pass = |from: &[f32], step: usize, start: &dyn Fn(usize) -> usize| {
        let mut to = vec![0.0f32; from.len()];
        for line in 0..side {
            for i in 0..side {
                let (low, high) = (i.saturating_sub(reach), (i + reach).min(side - 1));
                let (mut sum, mut all) = (0.0, 0.0);
                for j in low..=high {
                    let w = weight[i.abs_diff(j)];
                    sum += w * f64::from(from[start(line) + j * step]);
                    all += w;
                }
                to[start(line) + i * step] = (sum / all) as f32;
            }
        }
        to
    };
    let rows = pass(field.cells(), 1, &|line| line * side);
    let both = pass(&rows, side, &|line| line);
    let mut out = field.clone();
    out.cells_mut().copy_from_slice(&both);
    out
}

/// Asks the ground, the sky and the water about one cell at a time.
struct Surveyor<'a> {
    ground: &'a dyn Ground,
    sky: &'a dyn Sky,
    waters: &'a dyn Waters,
    rules: &'a Rules,
}

impl Surveyor<'_> {
    /// The lie of a cell from five points in it: the middle, and the middle of each
    /// quarter. Height and slope, and whether it is under water.
    fn samples(&self, centre: DVec2, cell: f64) -> [(DVec2, f64, f64, bool); 5] {
        let q = 0.25 * cell;
        [(0.0, 0.0), (-q, -q), (q, -q), (-q, q), (q, q)].map(|(x, z)| {
            let at = centre + DVec2::new(x, z);
            let (h, slope) = ground_at(self.ground, at, self.rules.slope_span);
            (at, h, slope, h <= f64::from(SEA_LEVEL) || self.waters.is_water(at))
        })
    }

    /// Whether salt water is the sea and not a salt lake up in the country: whether the
    /// ground at its shore, or a little way out, is below sea level.
    fn open_sea(&self, from: DVec2, shore: DVec2) -> bool {
        let out = (shore - from).normalize_or_zero();
        [0.0, 500.0, 1500.0, 3000.0].iter().any(|step| {
            let at = shore + out * *step;
            self.ground.height(at.x, at.y) <= SEA_LEVEL
        })
    }

    /// The share of the ways the wind can come from in which land stands before a point on
    /// the shore, near enough to break the sea.
    fn shelter(&self, shore: DVec2) -> f64 {
        const WAYS: usize = 16;
        let closed = (0..WAYS).filter(|&k| {
            let toward = DVec2::from_angle(std::f64::consts::TAU * k as f64 / WAYS as f64);
            self.rules.shelter_rings.iter().any(|ring| {
                let at = shore + toward * *ring;
                self.ground.height(at.x, at.y) > SEA_LEVEL
            })
        });
        closed.count() as f64 / WAYS as f64
    }

    fn cell(&self, centre: DVec2, cell: f64, samples: &[(DVec2, f64, f64, bool); 5], round: &[f64; 8]) -> Cell {
        let r = self.rules;
        let dry: Vec<_> = samples.iter().filter(|s| !s.3).collect();
        let land_share = dry.len() as f64 / samples.len() as f64;
        let mean = |of: &dyn Fn(&(DVec2, f64, f64, bool)) -> f64| {
            if dry.is_empty() { 0.0 } else { dry.iter().map(|s| of(s)).sum::<f64>() / dry.len() as f64 }
        };
        let height = mean(&|s| s.1);
        let mut out = Cell {
            site: centre,
            drowned: true,
            layers: Layers::default(),
            ways: [0.0; Way::ALL.len()],
            irrigated: false,
            pasture: 0.0,
            fresh: None,
            wells: 0.0,
            growing_months: 0,
            warm_months: 0,
            rain: 0.0,
            slope: 0.0,
            flood: 0.0,
            height: height as f32,
            coldest: 0.0,
            warmest: 0.0,
            density: 0.0,
            water_people: 0.0,
        };
        if dry.is_empty() {
            return out;
        }
        out.drowned = false;
        let mut sources = self.waters.sources(centre, r.water_reach);
        // A salt lake is answered as sea, but nobody drinks it or ships from it.
        sources.retain(|s| s.kind != WaterKind::Sea || self.open_sea(centre, s.at));
        let width = |flow: f64| r.river_width * flow.max(0.0).sqrt();

        // The best site: level, dry, out of the flood, and near the water. The banks of
        // whatever is near are tried as well as the five points.
        let mut sites: Vec<(DVec2, f64, f64)> = dry.iter().map(|s| (s.0, s.1, s.2)).collect();
        for source in sources.iter().take(3) {
            let away = (centre - source.at).normalize_or(DVec2::X);
            let bank = if source.kind == WaterKind::River { 0.5 * width(f64::from(source.flow.most())) } else { 0.0 };
            let at = source.at + away * (bank + r.set_back);
            if (at - centre).abs().max_element() < 0.5 * cell && !self.waters.is_water(at) {
                let (h, slope) = ground_at(self.ground, at, r.slope_span);
                if h > f64::from(SEA_LEVEL) {
                    sites.push((at, h, slope));
                }
            }
        }
        let river_levels: Vec<_> = sources
            .iter()
            .filter(|s| s.kind == WaterKind::River && s.distance < 2.0 * cell)
            .map(|s| (s.at, f64::from(self.ground.height(s.at.x, s.at.y)), width(f64::from(s.flow.most()))))
            .collect();
        let flood_at = |at: DVec2, h: f64| {
            river_levels
                .iter()
                .filter(|(river, _, wide)| river.distance(at) < (0.5 + r.flood_widths) * wide)
                .map(|(_, level, _)| 1.0 - r.flood_rise.of(h - level))
                .fold(0.0, f64::max)
        };
        let mut best = f64::NEG_INFINITY;
        for &(at, h, slope) in &sites {
            let flood = flood_at(at, h);
            let building = r.building_slope.of(slope) * (1.0 - flood);
            let near = sources.iter().map(|s| s.at.distance(at)).fold(r.water_reach, f64::min);
            let score = building - 0.3 * near / cell;
            if score > best {
                best = score;
                out.site = at;
                out.slope = slope as f32;
                out.flood = flood as f32;
                out.layers.building = building as f32;
            }
        }
        let site = out.site;

        // Climate and farming.
        let normals = self.sky.normals(site.x, site.y, height);
        let farm = FarmYear::of(&normals, r);
        let coldest = normals.temperature.iter().copied().fold(f64::INFINITY, f64::min);
        let warmest = normals.temperature.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let rain = normals.yearly_precipitation();
        out.coldest = coldest as f32;
        out.warmest = warmest as f32;
        out.rain = rain as f32;
        out.growing_months = farm.growing_months.round() as u8;
        out.warm_months = farm.warm_months.round() as u8;

        // Water to drink: each source by its driest months and its distance, and wells.
        let wells = r.wells_worth * r.wells.of(farm.aridity);
        out.wells = wells as f32;
        let mut water = wells;
        let mut best_source = 0.0;
        let mut water_people = r.wells_people * r.wells.of(farm.aridity);
        for source in sources.iter().filter(|s| s.fresh()) {
            // A lake with no outlet still has water in it.
            let lake = source.kind == WaterKind::Lake;
            let dry_months = if lake { 0 } else { source.flow.months_at_most(r.dry_flow as f32) };
            let distance = source.at.distance(site);
            let steady = if dry_months == 0 { 1.0 } else { r.seasonal_worth * (1.0 - dry_months as f64 / 12.0) };
            let worth = steady * r.water_distance.of(distance);
            water = water.max(worth);
            if worth > best_source {
                best_source = worth;
                out.fresh = Some(Fresh { kind: source.kind, distance: distance as f32, dry_months: dry_months as u8 });
            }
            // A dry bed still gives something to those who dig, or store the wet months.
            let flow = if lake {
                f64::from(source.flow.mean()).max(1.0)
            } else if dry_months == 0 {
                f64::from(source.flow.least())
            } else {
                0.02 * f64::from(source.flow.mean())
            };
            water_people += worth * flow * 86_400.0 / r.water_per_person;
        }
        out.water_people = water_people as f32;
        out.layers.water = water as f32;

        // Land that feeds people.
        let plough_slope = mean(&|s| r.plough_slope.of(s.2));
        let by_rain = r.season.of(farm.growing_months) * r.moisture.of(farm.moisture);
        let mut by_ditch: f64 = 0.0;
        for source in sources.iter().filter(|s| s.fresh()) {
            // What flows, or leaves a lake, in the driest of the months that crops want water.
            let flow = (0..12)
                .filter(|&m| normals.temperature[m] > r.growing_temperature)
                .map(|m| f64::from(source.flow.0[m]))
                .fold(f64::INFINITY, f64::min);
            if !flow.is_finite() {
                continue;
            }
            let level = f64::from(self.ground.height(source.at.x, source.at.y));
            let share = (flow * r.ditch_duty / (cell * cell * 1e-6)).min(1.0);
            by_ditch = by_ditch.max(
                share * r.ditch_distance.of(source.at.distance(centre)) * r.ditch_lift.of((height - level).max(0.0)),
            );
        }
        by_ditch *= r.ditch_worth * r.season.of(farm.warm_months);
        out.irrigated = by_ditch > by_rain;
        let plough = by_rain.max(by_ditch) * plough_slope * land_share;
        let pasture = r.pasture_rain.of(rain)
            * r.pasture_months.of(farm.warm_months)
            * mean(&|s| r.pasture_slope.of(s.2))
            * land_share;
        out.pasture = pasture as f32;
        out.layers.land = (plough + (1.0 - plough) * r.pasture_worth * pasture) as f32;

        // A climate people will bear.
        let climate = r.cold.of(coldest)
            * r.summer.of(warmest)
            * r.altitude.of(height)
            * (1.0 - r.heat_loss * r.heat.of(warmest) * (1.0 - water));
        out.layers.climate = climate as f32;
        out.density = ((plough * r.ploughland_people + (1.0 - plough) * pasture * r.pasture_people)
            * climate
            * r.water_gate.of(water)) as f32;

        // Ways of getting about.
        let near = |kind: WaterKind| {
            sources.iter().filter(move |s| s.kind == kind && s.at.distance(site) < r.shore_reach)
        };
        let mut way = |way: Way, worth: f64| {
            let held = &mut out.ways[way as usize];
            *held = held.max(worth as f32);
        };
        let river = near(WaterKind::River).max_by(|a, b| a.flow.mean().total_cmp(&b.flow.mean()));
        if let Some(sea) = near(WaterKind::Sea).next() {
            let sheltered = r.shelter.of(self.shelter(sea.at));
            way(Way::Harbour, r.harbour_worth * sheltered);
            way(Way::OpenCoast, r.open_coast_worth);
            if let Some(river) = river {
                way(Way::RiverMouth, r.river_mouth_worth * r.crossing_flow.of(f64::from(river.flow.mean())));
            }
        }
        if near(WaterKind::Lake).next().is_some() {
            way(Way::LakeShore, r.lake_worth);
        }
        if let Some(river) = river {
            let flow = f64::from(river.flow.mean());
            let large = r.crossing_flow.of(flow);
            way(Way::BoatRiver, r.boats_worth * r.boats.of(flow));
            let second = near(WaterKind::River)
                .filter(|s| !std::ptr::eq(*s, river))
                .map(|s| f64::from(s.flow.mean()))
                .fold(0.0, f64::max);
            way(Way::Confluence, r.confluence_worth * r.crossing_flow.of(second));
            if large > 0.0 {
                // Straight over the river from the site, and as far again on the other side.
                let over = (river.at - site).normalize_or(DVec2::X);
                let far = river.at + over * (2.0 * width(f64::from(river.flow.most())) + r.set_back);
                let met = self.waters.crossings(site, far);
                if let Some(met) = met.iter().find(|c| c.kind == WaterKind::River) {
                    let narrow = r.narrows.of(f64::from(met.width.mean()) / width(flow).max(1.0));
                    let ford = if f64::from(met.depth.least()) <= r.ford_depth { 0.8 } else { 0.0 };
                    way(Way::Crossing, r.crossing_worth * large * narrow.max(ford));
                }
            }
            let climbs = round.iter().filter(|h| **h > r.pass_climb.0).count();
            let opens = round.iter().filter(|h| **h < 0.25 * r.pass_climb.0).count();
            if climbs >= 2 && opens >= 3 {
                let climb = round.iter().copied().fold(0.0, f64::max);
                way(Way::ValleyMouth, r.valley_mouth_worth * r.pass_climb.of(climb));
            }
        }
        way(Way::Pass, r.pass_worth * r.pass_climb.of(pass_climb(round)));
        out.layers.ways = either(out.ways.iter().map(|w| f64::from(*w))) as f32;
        out
    }
}

impl Viability {
    /// Goes over the whole map, from `-half` to `half` metres on both axes.
    pub fn survey(ground: &dyn Ground, sky: &dyn Sky, waters: &dyn Waters, half: f64, rules: &Rules) -> Viability {
        let surveyor = Surveyor { ground, sky, waters, rules };
        let grid = Field::new(half, rules.cell, ());
        let cell = grid.cell();
        let samples = Field::from_fn(half, rules.cell, |at| surveyor.samples(at, cell));
        let mut low = Field::new(half, rules.cell, 0.0f32);
        for (low, samples) in low.cells_mut().iter_mut().zip(samples.cells()) {
            *low = samples.iter().map(|s| s.1).fold(f64::INFINITY, f64::min) as f32;
        }
        let cells = Field::from_fn(half, rules.cell, |at| {
            let (ix, iz) = low.cell_at(at).expect("a cell's middle is on the map");
            surveyor.cell(at, cell, samples.get(ix, iz), &round_about(&low, ix, iz))
        });

        // The people of the country round each place: near by, and as far as its ways reach.
        let mut density = low;
        for (density, cell) in density.cells_mut().iter_mut().zip(cells.cells()) {
            *density = cell.density;
        }
        let round = |spread: f64| (blurred(&density, spread), std::f64::consts::TAU * spread * spread * 1e-6);
        let (market, market_area) = round(rules.market_reach);
        let (trade, trade_area) = round(rules.trade_reach);

        let mut plain = Field::new(half, rules.cell, (0.0f32, 0.0f32));
        for (i, out) in plain.cells_mut().iter_mut().enumerate() {
            let c = &cells.cells()[i];
            let l = &c.layers;
            let gate = rules.water_gate.of(f64::from(l.water))
                * f64::from(l.climate)
                * rules.building_gate.of(f64::from(l.building));
            let good = rules.water_weight * f64::from(l.water)
                + rules.land_weight * f64::from(l.land)
                + rules.ways_weight * f64::from(l.ways);
            let ways = f64::from(l.ways);
            let country = rules.town_share
                * (f64::from(market.cells()[i]) * market_area
                    + ways * rules.trade_share * f64::from(trade.cells()[i]) * trade_area);
            let sea = rules.sea_people * f64::from(c.ways[Way::Harbour as usize]);
            let people = (gate * (country + sea)).min(f64::from(c.water_people));
            *out = ((gate * good) as f32, people as f32);
        }
        let mut viability = Viability {
            combined: Field::new(half, rules.cell, 0.0),
            people: Field::new(half, rules.cell, 0.0),
            cells,
            plain,
            attractions: Vec::new(),
            attraction_people: rules.attraction_people,
        };
        viability.set_attractions(&[]);
        viability
    }

    /// Puts in place the things the survey could not know of, instead of any given
    /// before. Cheap: the country is not surveyed again.
    pub fn set_attractions(&mut self, attractions: &[Attraction]) {
        self.attractions = attractions.to_vec();
        for (i, (plain, cell)) in self.plain.cells().iter().zip(self.cells.cells()).enumerate() {
            let (mut left, mut people) = (1.0 - f64::from(plain.0), f64::from(plain.1));
            if !cell.drowned {
                let building = f64::from(cell.layers.building);
                for a in &self.attractions {
                    let pull = a.pull_at(cell.site) * building;
                    left *= 1.0 - pull;
                    people += pull * self.attraction_people;
                }
            }
            self.combined.cells_mut()[i] = (1.0 - left) as f32;
            self.people.cells_mut()[i] = people as f32;
        }
    }

    pub fn attractions(&self) -> &[Attraction] {
        &self.attractions
    }

    /// How well a town could live in each cell, 0 to 1.
    pub fn combined(&self) -> &Field<f32> {
        &self.combined
    }

    /// About how many people could live in a town in each cell before the railway, were it
    /// the chief place of its country.
    pub fn people(&self) -> &Field<f32> {
        &self.people
    }

    /// One layer by itself, to draw over the map.
    pub fn layer(&self, layer: Layer) -> Field<f32> {
        let mut out = self.combined.clone();
        for (out, cell) in out.cells_mut().iter_mut().zip(self.cells.cells()) {
            *out = cell.layers.get(layer);
        }
        out
    }

    /// The layers of the cell a point lies in.
    pub fn layers_at(&self, at: DVec2) -> Option<Layers> {
        self.cells.at(at).map(|c| c.layers)
    }

    /// The best place for a town in the cell a point lies in.
    pub fn site_near(&self, at: DVec2) -> Option<DVec2> {
        self.cells.at(at).map(|c| c.site)
    }

    /// People living in the whole country before the railway, in and out of towns.
    pub fn country_people(&self) -> f64 {
        let area = (self.cells.cell() * 1e-3).powi(2);
        self.cells.cells().iter().map(|c| f64::from(c.density) * area).sum()
    }

    /// Why a place is good or poor; `None` off the map.
    pub fn explain(&self, at: DVec2) -> Option<Explanation> {
        let (ix, iz) = self.cells.cell_at(at)?;
        let c = self.cells.get(ix, iz);
        let mut words: Vec<String> = Vec::new();
        for a in self.attractions.iter().filter(|a| a.pull_at(c.site) > 0.05) {
            words.push(a.words.clone());
        }
        if c.drowned {
            words.push("Under water".into());
        } else {
            words.push(c.water_words());
            words.push(c.land_words());
            for (way, worth) in Way::ALL.iter().zip(c.ways) {
                // An open coast goes without saying where there is a harbour.
                let harbour = *way == Way::OpenCoast && c.ways[Way::Harbour as usize] > 0.2;
                if worth > 0.1 && !harbour {
                    words.push(way.words().into());
                }
            }
            words.extend(c.hardships());
        }
        Some(Explanation {
            layers: c.layers,
            viability: *self.combined.get(ix, iz),
            people: *self.people.get(ix, iz),
            words,
        })
    }
}

fn months(n: u8) -> String {
    const NAMES: [&str; 13] =
        ["no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    format!("{} month{}", NAMES[usize::from(n.min(12))], if n == 1 { "" } else { "s" })
}

impl Cell {
    pub(crate) fn water_words(&self) -> String {
        let source = self.fresh.map(|f| {
            let what = match (f.kind, f.dry_months) {
                (WaterKind::Lake, _) => "Fresh lake water".to_string(),
                (_, 0) => "River that never runs dry".to_string(),
                (_, n) => format!("River that is dry {} of the year", months(n)),
            };
            let far = if f.distance < 1000.0 { "close by".into() } else { format!("{:.0} km off", f.distance / 1000.0) };
            (f, format!("{what}, {far}"))
        });
        match source {
            Some((f, words)) if f.dry_months == 0 && f.distance < 8000.0 => words,
            _ if self.wells > 0.25 => "Wells and brooks the year round".into(),
            Some((_, words)) => words,
            None if self.wells > 0.05 => "Poor wells and no river".into(),
            None => "No dependable water within reach".into(),
        }
    }

    fn land_words(&self) -> String {
        let l = self.layers.land;
        if self.irrigated && l > 0.2 {
            format!("Land watered by ditch, {} warm", months(self.warm_months))
        } else if l > 0.6 {
            format!("Good ploughland, {} of growing", months(self.growing_months))
        } else if l > 0.3 {
            format!("Fair ploughland, {} of growing", months(self.growing_months))
        } else if self.pasture > 0.3 {
            "Grazing, but little to plough".into()
        } else if self.rain < 250.0 {
            format!("Too dry to farm, {:.0} mm of rain a year", self.rain)
        } else if self.warm_months < 4 {
            format!("Too cold to farm, {} of growing", months(self.growing_months))
        } else {
            "Little land fit to farm".into()
        }
    }

    fn hardships(&self) -> Vec<String> {
        let mut words = Vec::new();
        if self.flood > 0.5 {
            words.push("Floods when the river is high".into());
        } else if self.layers.building < 0.4 {
            words.push(format!("Steep ground, {:.0} in 100", self.slope * 100.0));
        }
        if self.height > 2500.0 {
            words.push(format!("High and thin air, {:.0} m up", self.height));
        }
        if self.coldest < -20.0 {
            words.push(format!("Bitter winters, {:.0} C in the coldest month", self.coldest));
        } else if self.warmest < 9.0 {
            words.push("No summer to speak of".into());
        }
        if self.warmest > 29.0 {
            words.push(format!("Fierce heat, {:.0} C in the warmest month", self.warmest));
        }
        words
    }

    /// Whether the water is good enough to name as a reason to live here.
    pub(crate) fn well_watered(&self) -> bool {
        self.fresh.is_some_and(|f| f.dry_months == 0 && f.distance < 3000.0)
    }
}
