//! The governments above the towns: where their borders run, how each has its land laid
//! out, and what each does about railways.
//!
//! [`Provinces::found`] cuts the map into pieces, one border at a time (`carve`), the
//! heaviest in land and people first. Where people have long been settled a border follows
//! rivers and the divides between them; in new country it is ruled along a parallel or a
//! meridian. Every piece is one simple ring and neighbours share exactly the same line, so
//! a place is always in one piece and no piece is in parts. The pieces hold the sea too,
//! so islands belong to somebody; [`Provinces::borders`] draws only what is on land.
//!
//! A piece with few people is a territory, and one with next to none is not organised yet
//! and has no government. [`Provinces::organise`] gives it one when the simulation says so.
mod carve;
mod courses;
mod law;
pub(crate) mod shape;

pub use courses::{Course, Courses};
pub use law::{Compulsion, Inheritance, LandSystem, LawRules, Policies, RailwayAid, RailwayTax};

use glam::DVec2;
use logistically_core::{Ground, Rng};
use serde::{Deserialize, Serialize};

use crate::field::Field;
use crate::tenure::ProvinceId;
use crate::viability::Settlement;
use crate::waters::Waters;
use shape::Outline;

/// Every tunable number of the provinces but those of their laws, which are in
/// [`LawRules`]. All are judgement unless marked.
#[derive(Clone, PartialEq, Debug)]
pub struct Rules {
    /// Square metres of land to one government, on the average. About the size of Ohio.
    pub land: f64,
    /// The least a government may have, as a share of that.
    pub least: f64,
    /// The most governments on one map.
    pub most: usize,
    /// Share of the choice of which piece to cut next that goes by its people and not by
    /// its land: what makes old provinces smaller than new ones.
    pub people_weight: f64,
    /// People in towns for each square metre, as a multiple of the whole map's figure,
    /// above which a piece is cut along rivers and divides and not by a ruler.
    pub settled: f64,

    /// Cells along each side of the chart on which borders are found.
    pub chart: usize,
    /// Places round the edge of a piece from which a border is tried.
    pub doors: usize,
    /// Cubic metres a second at which a river is great enough to be a border.
    pub border_flow: f32,
    /// Square metres a basin must have for its divide to be one.
    pub basin: f64,
    /// What a metre of border costs along a river, along a divide, and at sea, against one
    /// over open country.
    pub river_cost: f64,
    pub divide_cost: f64,
    pub sea_cost: f64,
    /// Metres a ruled border keeps from towns, if it can.
    pub clear_of_towns: f64,

    /// People in towns for each square metre, as a multiple of the whole map's figure, at
    /// which a piece is a province; and at which it is at least a territory.
    pub province: f64,
    pub territory: f64,
    /// Years in which the first and the last province were organised, and the last
    /// territory.
    pub first_year: i32,
    pub last_province: i32,
    pub last_territory: i32,

    /// Metres of river or lake shore fit for long lots that an old province must have for
    /// each square kilometre of land to be laid out by them.
    pub fronts: f64,
    /// Cubic metres a second at which a river's banks are laid out in long lots.
    pub front_flow: f32,

    pub law: LawRules,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules {
            land: 95_000.0e6,
            least: 0.3,
            most: 24,
            people_weight: 0.5,
            settled: 0.7,
            chart: 128,
            doors: 26,
            border_flow: 30.0,
            basin: 6_000.0e6,
            river_cost: 0.3,
            divide_cost: 0.5,
            sea_cost: 0.5,
            clear_of_towns: 4_000.0,
            province: 0.8,
            territory: 0.15,
            first_year: 1788,
            last_province: 1856,
            last_territory: 1868,
            fronts: 8.0,
            front_flow: 12.0,
            law: LawRules::default(),
        }
    }
}

/// How far a government has got.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Standing {
    Province,
    Territory,
    /// Nobody governs it and nobody has surveyed it.
    Unorganised,
}

/// What a stretch of border follows.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum BorderKind {
    /// The middle of a river, by its place in [`Courses::rivers`].
    River(u32),
    /// The height of land between two basins.
    Watershed,
    /// A straight line drawn on a map.
    Ruled,
}

/// A stretch of border between two pieces of the map, on land.
#[derive(Clone, PartialEq, Debug)]
pub struct Border {
    /// Those on the left and on the right of the line, looking along it with `x` east and
    /// `y` south: the left is toward `(y, -x)` of the way it runs.
    pub between: [ProvinceId; 2],
    pub kind: BorderKind,
    pub line: Vec<DVec2>,
}

/// A piece of the map and its government, if it has one.
#[derive(Clone, PartialEq, Debug)]
pub struct Province {
    pub id: ProvinceId,
    pub name: String,
    pub standing: Standing,
    /// The seat of government, by its place in the list of settlements given. None for
    /// country that is not organised.
    pub capital: Option<usize>,
    pub capital_at: Option<DVec2>,
    /// The year it was organised.
    pub organised: Option<i32>,
    /// How its land is, or will be, laid out.
    pub system: LandSystem,
    pub policies: Policies,
    /// Square metres of land.
    pub land: f64,
    /// People in its settlements.
    pub people: f64,
    /// Its settlements, by their places in the list given, the largest first.
    pub settlements: Vec<usize>,
    pub neighbours: Vec<ProvinceId>,
}

/// A government given to country that had none.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Organised {
    pub id: ProvinceId,
    pub year: i32,
    /// Where its capital stands, metres east and south.
    pub capital: [f64; 2],
}

pub(super) struct Town {
    at: DVec2,
    people: f64,
}

/// Every piece of the map.
#[derive(Clone, Debug)]
pub struct Provinces {
    provinces: Vec<Province>,
    outlines: Vec<Outline>,
    borders: Vec<Border>,
    /// The piece each cell lies wholly in, or [`MIXED`].
    quick: Field<u8>,
    front_flow: f32,
}

const MIXED: u8 = u8::MAX;

const NAME_STARTS: &[&str] = &[
    "Ash", "Bram", "Cal", "Dun", "Elm", "Fen", "Glen", "Hart", "Iver", "Kes", "Lark", "Marl", "Nor", "Oak", "Pell", "Quill",
    "Rook", "Sedge", "Thorn", "Wil", "Yew", "Brack", "Hollin",
];
const NAME_ENDS: &[&str] = &["land", "shire", "mark", "more", "reach", "vale", "wold", "mere"];

impl Provinces {
    /// Divides the map from `-half` to `half` metres on both axes. The same seed and
    /// country always give the same provinces.
    pub fn found(
        seed: u64,
        ground: &(dyn Ground + Sync),
        waters: &dyn Waters,
        courses: &Courses,
        settlements: &[Settlement],
        half: f64,
        rules: &Rules,
    ) -> Provinces {
        let mut rng = Rng::new(seed ^ 0x0070_726F_7669_6E63);
        let towns: Vec<Town> = settlements.iter().map(|s| Town { at: s.at, people: s.people }).collect();
        let chart = carve::Chart::new(ground, waters, courses, &towns, half, rules);
        let square = vec![DVec2::new(-half, -half), DVec2::new(half, -half), DVec2::new(half, half), DVec2::new(-half, half)];
        let (land, people) = chart.measure(&square);
        let count = ((land / rules.land).round() as usize).clamp(1, rules.most.clamp(1, MIXED as usize));
        let least = rules.least * rules.land;
        let density = people / land.max(1.0);

        let mut pieces = vec![(square, land, people, true)];
        let mut cuts: Vec<carve::Cut> = Vec::new();
        while pieces.len() < count {
            let weight = |p: &(Vec<DVec2>, f64, f64, bool)| (1.0 - rules.people_weight) * p.1 / land + rules.people_weight * p.2 / people.max(1.0);
            let Some(next) = (0..pieces.len())
                .filter(|i| pieces[*i].3 && pieces[*i].1 >= 2.0 * least)
                .max_by(|a, b| weight(&pieces[*a]).total_cmp(&weight(&pieces[*b])))
            else {
                break;
            };
            let (ring, piece_land, piece_people, _) = &pieces[next];
            // The larger the piece, the more evenly it should be cut.
            let share = least.max(0.2 * piece_land);
            let settled = piece_people / piece_land >= rules.settled * density;
            let found = settled.then(|| chart.natural(ring, share)).flatten().or_else(|| chart.ruled(ring, share, &mut rng));
            let Some((cut, sides)) = found else {
                pieces[next].3 = false;
                continue;
            };
            // The ends of a new border become corners of whatever they lie on.
            for end in [cut[0].0, cut[cut.len() - 1].0] {
                for piece in &mut pieces {
                    put_corner(&mut piece.0, end);
                }
                for old in &mut cuts {
                    if let Some(k) = (1..old.len()).find(|k| on_edge(old[*k - 1].0, old[*k].0, end)) {
                        let kind = old[k].1;
                        old.insert(k, (end, kind));
                    }
                }
            }
            let measured = sides.map(|side| {
                let (land, people) = chart.measure(&side);
                (side, land, people, true)
            });
            let [one, two] = measured;
            pieces[next] = one;
            pieces.push(two);
            cuts.push(cut);
        }

        let outlines: Vec<Outline> = pieces.into_iter().map(|p| Outline::new(p.0)).collect();
        let mut provinces = Provinces { provinces: Vec::new(), quick: quick(&outlines, half), outlines, borders: Vec::new(), front_flow: rules.front_flow };
        provinces.draw_borders(ground, &cuts);
        provinces.describe(&chart, courses, settlements, density, rules, &mut rng);
        provinces
    }

    /// Gathers the cuts into stretches between the same two pieces.
    fn draw_borders(&mut self, ground: &dyn Ground, cuts: &[carve::Cut]) {
        for cut in cuts {
            let mut last: Option<Border> = None;
            for pair in cut.windows(2) {
                let ((a, _), (b, kind)) = (pair[0], pair[1]);
                // Long edges are looked at a piece at a time, to leave out what is at sea.
                let steps = (a.distance(b) / 4_000.0).ceil().max(1.0);
                for k in 0..steps as usize {
                    let (p, q) = (a.lerp(b, k as f64 / steps), a.lerp(b, (k + 1) as f64 / steps));
                    let middle = p.lerp(q, 0.5);
                    if p.distance(q) < 1e-3 {
                        continue;
                    }
                    let left = -(q - p).perp().normalize() * p.distance(q).min(1.0) * 0.1;
                    let dry = !ground.is_water(middle.x, middle.y);
                    let between = [middle + left, middle - left].map(|at| self.piece_at(at));
                    let (Some(one), Some(two)) = (between[0], between[1]) else { continue };
                    let between = [one, two].map(|i| ProvinceId(i as u32));
                    let goes_on = last.as_ref().is_some_and(|l| l.kind == kind && l.between == between && l.line.last() == Some(&p));
                    if (!dry || !goes_on) && let Some(done) = last.take() {
                        self.borders.push(done);
                    }
                    if dry {
                        last.get_or_insert_with(|| Border { between, kind, line: vec![p] }).line.push(q);
                    }
                }
            }
            self.borders.extend(last);
        }
        // Straight runs need only their ends.
        for border in self.borders.iter_mut().filter(|b| b.kind == BorderKind::Ruled) {
            let line = std::mem::take(&mut border.line);
            for (k, at) in line.iter().enumerate() {
                let bends = k == 0 || k + 1 == line.len() || (line[k] - line[k - 1]).normalize().dot((line[k + 1] - line[k]).normalize()) < 1.0 - 1e-9;
                if bends {
                    border.line.push(*at);
                }
            }
        }
    }

    fn describe(&mut self, chart: &carve::Chart, courses: &Courses, settlements: &[Settlement], density: f64, rules: &Rules, rng: &mut Rng) {
        let n = self.outlines.len();
        let mut held: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (i, town) in settlements.iter().enumerate() {
            if let Some(piece) = self.piece_at(town.at) {
                held[piece].push(i);
            }
        }
        for towns in &mut held {
            towns.sort_by(|a, b| settlements[*b].people.total_cmp(&settlements[*a].people).then(a.cmp(b)));
        }
        let measures: Vec<(f64, f64)> = self.outlines.iter().map(|o| chart.measure(&o.ring)).collect();
        let people: Vec<f64> = held.iter().map(|towns| towns.iter().map(|i| settlements[*i].people).sum()).collect();
        let thick = |i: usize| people[i] / measures[i].0.max(1.0) / density.max(1e-30);
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|a, b| thick(*b).total_cmp(&thick(*a)).then(a.cmp(b)));
        let standing: Vec<Standing> = (0..n)
            .map(|i| {
                if held[i].is_empty() || (thick(i) < rules.territory && i != order[0]) {
                    Standing::Unorganised
                } else if thick(i) >= rules.province || i == order[0] {
                    Standing::Province
                } else {
                    Standing::Territory
                }
            })
            .collect();

        // Metres of front for each square kilometre.
        let mut fronts = vec![0.0; n];
        for river in &courses.rivers {
            for k in 1..river.points.len() {
                if river.flow[k] >= rules.front_flow
                    && let Some(i) = self.piece_at(river.points[k])
                {
                    fronts[i] += 2.0 * river.points[k].distance(river.points[k - 1]);
                }
            }
        }
        for shore in &courses.shores {
            for (a, b) in shape::edges(shore) {
                if let Some(i) = self.piece_at(a) {
                    fronts[i] += a.distance(b);
                }
            }
        }

        let count = |s: Standing| standing.iter().filter(|x| **x == s).count();
        let (provinces, territories) = (count(Standing::Province), count(Standing::Territory));
        let (mut nth, mut nth_territory, mut first_fronts, mut others) = (0, 0, 0, 0);
        let mut drawn: Vec<Option<Province>> = vec![None; n];
        let mut names: Vec<String> = Vec::new();
        for &i in &order {
            // One stream for each, so that a change to one does not change the rest.
            let mut rng = rng.fork(i as u64);
            let part = |k: usize, of: usize| if of > 1 { k as f64 / (of - 1) as f64 } else { 0.0 };
            let (organised, age) = match standing[i] {
                Standing::Province => {
                    let t = part(nth, provinces);
                    nth += 1;
                    let year = rules.first_year as f64 + t * (rules.last_province - rules.first_year) as f64 + if t > 0.0 && t < 1.0 { rng.range(-4.0, 4.0) } else { 0.0 };
                    (Some(year.round() as i32), 0.6 * t)
                }
                Standing::Territory => {
                    let t = part(nth_territory, territories);
                    nth_territory += 1;
                    let year = rules.last_territory as f64 - 10.0 * (1.0 - t) - rng.range(0.0, 2.0);
                    (Some(year.round() as i32), 0.7 + 0.3 * t)
                }
                Standing::Unorganised => (None, 1.0),
            };
            let fronted = fronts[i] / (measures[i].0 * 1e-6).max(1.0) >= rules.fronts;
            let system = if standing[i] != Standing::Province || age > 0.45 {
                LandSystem::Sections
            } else if fronted && first_fronts <= others {
                first_fronts += 1;
                // The first has them for its whole country, the next only on the rivers.
                if first_fronts % 2 == 1 { LandSystem::LongLotsThenSections } else { LandSystem::LongLots }
            } else {
                others += 1;
                if others % 2 == 1 { LandSystem::Irregular } else { LandSystem::Sections }
            };
            let name = loop {
                let name = format!("{}{}", NAME_STARTS[rng.below(NAME_STARTS.len())], NAME_ENDS[rng.below(NAME_ENDS.len())]);
                if !names.iter().any(|other| other[..3] == name[..3]) || names.len() >= NAME_STARTS.len() / 2 {
                    break name;
                }
            };
            names.push(name.clone());
            let governed = standing[i] != Standing::Unorganised;
            let capital = if governed { held[i].first().copied() } else { None };
            let mut neighbours: Vec<ProvinceId> = self
                .borders
                .iter()
                .filter_map(|b| {
                    let at = b.between.iter().position(|p| p.0 == i as u32)?;
                    Some(b.between[1 - at])
                })
                .collect();
            neighbours.sort();
            neighbours.dedup();
            neighbours.retain(|p| p.0 != i as u32);
            drawn[i] = Some(Province {
                id: ProvinceId(i as u32),
                name,
                standing: standing[i],
                capital,
                capital_at: capital.map(|c| settlements[c].at),
                organised,
                system,
                policies: Policies::drawn(system, age, &mut rng, &rules.law),
                land: measures[i].0,
                people: people[i],
                settlements: std::mem::take(&mut held[i]),
                neighbours,
            });
        }
        self.provinces = drawn.into_iter().flatten().collect();
    }

    /// Every piece of the map by its id, those nobody governs yet among them.
    pub fn all(&self) -> &[Province] {
        &self.provinces
    }

    pub fn get(&self, id: ProvinceId) -> Option<&Province> {
        self.provinces.get(id.0 as usize)
    }

    /// The piece of the map a place lies in, governed or not; `None` off the map.
    pub fn piece_at(&self, at: DVec2) -> Option<usize> {
        let quick = *self.quick.at(at)?;
        if quick != MIXED {
            return Some(quick as usize);
        }
        self.outlines.iter().position(|o| o.contains(at)).or_else(|| {
            // On the very edge of the map, or of the arithmetic.
            let away = |o: &Outline| shape::edges(&o.ring).map(|(a, b)| shape::nearest_on(a, b, at).0.distance(at)).fold(f64::INFINITY, f64::min);
            (0..self.outlines.len()).min_by(|a, b| away(&self.outlines[*a]).total_cmp(&away(&self.outlines[*b])))
        })
    }

    /// The government of a place: none in unorganised country or off the map.
    pub fn at(&self, at: DVec2) -> Option<&Province> {
        self.piece_at(at).map(|i| &self.provinces[i]).filter(|p| p.standing != Standing::Unorganised)
    }

    /// The whole outline of a piece as a closed ring, the last point joining the first. It
    /// takes in the sea off its coast.
    pub fn outline(&self, id: ProvinceId) -> &[DVec2] {
        &self.outlines[id.0 as usize].ring
    }

    pub(crate) fn shape(&self, piece: usize) -> &Outline {
        &self.outlines[piece]
    }

    /// Whether no border passes through the cell of the quick look-up that a place is in.
    pub(crate) fn clear_of_borders(&self, low: DVec2, high: DVec2) -> bool {
        let of = |at: DVec2| self.quick.at(at).copied().unwrap_or(MIXED);
        let first = of(low);
        high.x - low.x < self.quick.cell()
            && high.y - low.y < self.quick.cell()
            && first != MIXED
            && [DVec2::new(high.x, low.y), high, DVec2::new(low.x, high.y)].iter().all(|p| of(*p) == first)
    }

    /// The borders on land, each a stretch between the same two pieces that follows one
    /// kind of thing. The coast is where they stop.
    pub fn borders(&self) -> &[Border] {
        &self.borders
    }

    /// The borders of one piece with its neighbours.
    pub fn borders_of(&self, id: ProvinceId) -> impl Iterator<Item = &Border> {
        self.borders.iter().filter(move |b| b.between.contains(&id))
    }

    /// Metres of a line that lie in each piece it passes through, in the order met.
    pub fn along(&self, line: &[DVec2]) -> Vec<(ProvinceId, f64)> {
        let mut out: Vec<(ProvinceId, f64)> = Vec::new();
        for pair in line.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let mut met = vec![0.0, 1.0];
            for outline in &self.outlines {
                for run in outline.runs_in(a.min(b), a.max(b)) {
                    met.extend(run.windows(2).filter_map(|p| shape::crossing(a, b, p[0], p[1])).map(|(t, _)| t));
                }
            }
            met.sort_by(f64::total_cmp);
            for cut in met.windows(2) {
                let length = (cut[1] - cut[0]) * a.distance(b);
                let Some(i) = self.piece_at(a.lerp(b, (cut[0] + cut[1]) / 2.0)).filter(|_| length > 0.0) else { continue };
                match out.last_mut() {
                    Some(last) if last.0.0 as usize == i => last.1 += length,
                    _ => out.push((ProvinceId(i as u32), length)),
                }
            }
        }
        out
    }

    /// Cubic metres a second at which a river's banks are laid out in long lots.
    pub fn front_flow(&self) -> f32 {
        self.front_flow
    }

    /// Gives a government to country that had none. Does nothing to one that has.
    pub fn organise(&mut self, act: Organised) {
        if let Some(p) = self.provinces.get_mut(act.id.0 as usize).filter(|p| p.standing == Standing::Unorganised) {
            p.standing = Standing::Territory;
            p.organised = Some(act.year);
            p.capital_at = Some(DVec2::from_array(act.capital));
        }
    }

    /// Changes how a province lays out its land. Only for before anything is surveyed: the
    /// lots of [`crate::Holdings`] are worked out from it.
    pub fn set_system(&mut self, id: ProvinceId, system: LandSystem) {
        if let Some(p) = self.provinces.get_mut(id.0 as usize) {
            p.system = system;
        }
    }

    /// Changes what a government does. The simulation keeps what it has changed.
    pub fn set_policies(&mut self, id: ProvinceId, policies: Policies) {
        if let Some(p) = self.provinces.get_mut(id.0 as usize) {
            p.policies = policies;
        }
    }
}

/// Whether a point lies on an edge, clear of its ends.
fn on_edge(a: DVec2, b: DVec2, at: DVec2) -> bool {
    let (near, _) = shape::nearest_on(a, b, at);
    near.distance_squared(at) < 1e-6 && a.distance_squared(at) > 1e-6 && b.distance_squared(at) > 1e-6
}

fn put_corner(ring: &mut Vec<DVec2>, at: DVec2) {
    if ring.iter().any(|p| p.distance_squared(at) <= 1e-6) {
        return;
    }
    if let Some(k) = (0..ring.len()).find(|k| on_edge(ring[*k], ring[(k + 1) % ring.len()], at)) {
        ring.insert(k + 1, at);
    }
}

/// Which piece each cell of a grid is wholly in.
fn quick(outlines: &[Outline], half: f64) -> Field<u8> {
    let mut quick = Field::from_fn(half, 2.0 * half / 256.0, |at| outlines.iter().position(|o| o.contains(at)).map_or(MIXED, |i| i as u8));
    let cell = quick.cell();
    let last = quick.side() - 1;
    let index = |v: f64| (((v + half) / cell).floor().max(0.0) as usize).min(last);
    for (a, b) in outlines.iter().flat_map(|o| shape::edges(&o.ring)) {
        let steps = (a.distance(b) / (0.5 * cell)).ceil().max(1.0);
        for k in 0..steps as usize {
            let (p, q) = (a.lerp(b, k as f64 / steps), a.lerp(b, (k + 1) as f64 / steps));
            let (low, high) = (p.min(q) - 1.0, p.max(q) + 1.0);
            for z in index(low.y)..=index(high.y) {
                for x in index(low.x)..=index(high.x) {
                    *quick.get_mut(x, z) = MIXED;
                }
            }
        }
    }
    quick
}
