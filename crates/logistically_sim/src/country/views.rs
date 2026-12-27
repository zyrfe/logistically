//! The country as plain data for a map. Positions are metres, `x` east and `y` south.
use super::{Country, CountryPlace, Grain, Groundwork, words};
use crate::rules::CountryRules;
use glam::DVec2;
use logistically_core::{Ground, TownId};
use logistically_land::{Terrain, WORLD_HALF};
use logistically_region::hydrology::{LakeKind, Watercourse};
use logistically_region::provinces::Standing;
use logistically_region::roads::CrossingKind;
use logistically_region::viability::Rank;
use logistically_region::{Hydrology, Provinces, RoadClass, Roads, provinces};
use std::collections::BTreeMap;

/// Everything in the country that a map shows whole. The land and its owners are asked for
/// apart: [`Country::settled_land`] from far off and [`Country::lots_within`] from near.
/// The rivers and borders are drawn with fewer points than they have, each within
/// [`CountryRules::map_line_off`] of its place: [`Country::rivers_within`] has them all.
#[derive(Clone, PartialEq, Debug)]
pub struct CountryView {
    pub grain: Grain,
    /// Whether the whole country is here. If not, it is the view of a
    /// [`Groundwork`]: the roads and their crossings are not known yet, and both are empty.
    pub whole: bool,
    /// The map runs from minus this to this on both axes.
    pub half: f64,
    pub year: i32,
    /// The greatest first.
    pub rivers: Vec<RiverView>,
    pub lakes: Vec<LakeView>,
    pub coasts: Vec<CoastView>,
    /// The country's settlements, the largest first, and after them the towns of a bare game
    /// it was laid over.
    pub settlements: Vec<SettlementView>,
    pub roads: Vec<RoadView>,
    pub crossings: Vec<RoadCrossingView>,
    pub provinces: Vec<ProvinceView>,
    pub borders: Vec<BorderView>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct RiverView {
    /// From its source to its mouth.
    pub points: Vec<DVec2>,
    /// Metres between the banks at each point.
    pub widths: Vec<f32>,
    /// Cubic metres a second at its mouth, the mean of the year.
    pub flow: f32,
    /// Whether half of its course or more is dry for a month or longer.
    pub seasonal: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct LakeView {
    pub kind: LakeKind,
    /// "Lake", "Salt lake" and so on.
    pub what: &'static str,
    /// The outer shore and then any islands, each a closed ring.
    pub shores: Vec<Vec<DVec2>>,
    /// Square metres.
    pub area: f64,
}

/// A piece of the sea's shore.
#[derive(Clone, PartialEq, Debug)]
pub struct CoastView {
    pub line: Vec<DVec2>,
    /// Whether the last point joins the first. A coast that leaves the map is open.
    pub closed: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct SettlementView {
    pub id: TownId,
    pub name: String,
    pub at: DVec2,
    pub people: f64,
    pub rank: Rank,
    /// Why it is there, the chief reason first.
    pub reasons: Vec<String>,
    /// Whether it is a simulated town, by the same id. Only [`Simulation::country_view`]
    /// can say so of a game played in the country, and it changes as the railway spreads.
    ///
    /// [`Simulation::country_view`]: crate::Simulation::country_view
    pub own: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct RoadView {
    pub class: RoadClass,
    pub line: Vec<DVec2>,
    /// Metres a wagon travels.
    pub length: f64,
    pub wagons_a_day: f64,
}

/// Where a road goes over water.
#[derive(Clone, PartialEq, Debug)]
pub struct RoadCrossingView {
    pub at: DVec2,
    pub kind: CrossingKind,
    /// The months, January first, in which nothing can cross.
    pub shut: [bool; 12],
    pub wagons_a_day: f64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct ProvinceView {
    pub id: u32,
    pub name: String,
    pub standing: Standing,
    /// "Province of Ashland", "Ashland Territory".
    pub title: String,
    /// Its name and where it is.
    pub capital: Option<(String, DVec2)>,
    pub organised: Option<i32>,
    /// A closed ring, which takes in the sea off its coast.
    pub outline: Vec<DVec2>,
    pub land_system: &'static str,
    /// What it does about land and railways, a sentence each. Nothing for country that is
    /// not organised.
    pub policies: Vec<String>,
    /// Square kilometres of land.
    pub land: f64,
    /// People in its settlements.
    pub people: f64,
}

/// A stretch of border on land.
#[derive(Clone, PartialEq, Debug)]
pub struct BorderView {
    /// The ids of the provinces either side.
    pub between: [u32; 2],
    pub line: Vec<DVec2>,
    /// "a river", "a height of land", "a ruled line".
    pub follows: &'static str,
}

/// How far the land has been surveyed and taken up, for a map seen from far off. Square
/// cells, row by row from the north-west corner.
#[derive(Clone, PartialEq, Debug)]
pub struct SettledLandView {
    pub half: f64,
    /// Metres across a cell, and cells along a side.
    pub cell: f64,
    pub side: usize,
    pub surveyed: Vec<bool>,
    /// The share taken up, 0 to 1.
    pub taken: Vec<f32>,
}

/// What a map can be drawn from, of a country founded whole or in part.
struct Known<'a> {
    grain: Grain,
    year: i32,
    ground: &'a Terrain,
    waters: &'a Hydrology,
    places: &'a [CountryPlace],
    governments: &'a Provinces,
    roads: Option<&'a Roads>,
}

impl Known<'_> {
    fn view(&self) -> CountryView {
        let off = CountryRules::default().map_line_off;
        let rivers = self.waters.rivers().iter().map(|r| {
            let line: Vec<DVec2> = r.points.iter().map(|p| p.at).collect();
            river_view(r, &thinned(&line, off))
        });
        let lakes = self.waters.lakes().iter().map(|l| LakeView {
            kind: l.kind,
            what: match l.kind {
                LakeKind::Fresh => "Lake",
                LakeKind::Salt => "Salt lake",
                LakeKind::Seasonal => "Seasonal lake",
                LakeKind::Pan => "Salt pan",
            },
            shores: l.shore.clone(),
            area: l.area,
        });
        let settlements = self.places.iter().map(|p| SettlementView {
            id: p.id,
            name: p.name.clone(),
            at: p.settlement.at,
            people: p.settlement.people,
            rank: p.settlement.rank,
            reasons: p.settlement.reasons.clone(),
            own: p.home,
        });
        let roads = self.roads.into_iter().flat_map(Roads::stretches).map(|s| RoadView {
            class: s.class,
            line: s.line.clone(),
            length: s.length,
            wagons_a_day: s.traffic,
        });
        let crossings = self.roads.into_iter().flat_map(Roads::crossings).map(|c| RoadCrossingView {
            at: c.at,
            kind: c.kind,
            shut: c.shut,
            wagons_a_day: c.traffic,
        });
        let governments = self.governments;
        let provinces = governments.all().iter().map(|p| ProvinceView {
            id: p.id.0,
            name: p.name.clone(),
            standing: p.standing,
            title: words::title(p),
            capital: p.capital.map(|i| (self.places[i].name.clone(), self.places[i].settlement.at)),
            organised: p.organised,
            outline: {
                let ring = governments.outline(p.id);
                thinned(ring, off).into_iter().map(|i| ring[i]).collect()
            },
            land_system: p.system.name(),
            policies: if p.standing == Standing::Unorganised { Vec::new() } else { words::policies(&p.policies, &CountryRules::default()) },
            land: p.land * 1e-6,
            people: p.people,
        });
        let borders = governments.borders().iter().flat_map(|b| {
            let follows = match b.kind {
                provinces::BorderKind::River(_) => "a river",
                provinces::BorderKind::Watershed => "a height of land",
                provinces::BorderKind::Ruled => "a ruled line",
            };
            let dry = ashore(self.ground, &b.line).into_iter();
            dry.map(move |line| {
                let line = thinned(&line, off).into_iter().map(|i| line[i]).collect();
                BorderView { between: b.between.map(|p| p.0), line, follows }
            })
        });
        CountryView {
            grain: self.grain,
            whole: self.roads.is_some(),
            half: WORLD_HALF,
            year: self.year,
            rivers: rivers.collect(),
            lakes: lakes.collect(),
            coasts: joined(self.waters.coast()),
            settlements: settlements.collect(),
            roads: roads.collect(),
            crossings: crossings.collect(),
            provinces: provinces.collect(),
            borders: borders.collect(),
        }
    }
}

/// Which points of a line to keep for it to pass within `off` metres of all the others. The
/// two ends are kept always.
fn thinned(line: &[DVec2], off: f64) -> Vec<usize> {
    let mut keep = vec![false; line.len()];
    let Some(last) = line.len().checked_sub(1) else { return Vec::new() };
    (keep[0], keep[last]) = (true, true);
    // A ring has its ends together: it is parted at the point farthest from them.
    let mut spans = vec![(0, last)];
    while let Some((a, b)) = spans.pop() {
        let run = line[b] - line[a];
        let away = |p: DVec2| {
            let t = ((p - line[a]).dot(run) / run.length_squared().max(1e-9)).clamp(0.0, 1.0);
            p.distance(line[a] + run * t)
        };
        let far = (a + 1..b).map(|i| (away(line[i]), i)).max_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((_, i)) = far.filter(|f| f.0 > off) {
            keep[i] = true;
            spans.extend([(a, i), (i, b)]);
        }
    }
    (0..line.len()).filter(|i| keep[*i]).collect()
}

/// When there is water in the rivers and lakes: a bit for each month, January the lowest.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct WaterMonths {
    /// For each river, each of its points.
    pub rivers: Vec<Vec<u16>>,
    pub lakes: Vec<u16>,
}

/// A river drawn through some of its points.
fn river_view(river: &Watercourse, through: &[usize]) -> RiverView {
    RiverView {
        points: through.iter().map(|i| river.points[*i].at).collect(),
        widths: through.iter().map(|i| river.points[*i].width).collect(),
        flow: river.points.last().map_or(0.0, |p| p.flow.mean()),
        seasonal: river.seasonal(),
    }
}

impl Groundwork {
    /// The country for a map, without its roads: see [`CountryView::whole`].
    pub fn view(&self) -> CountryView {
        let Groundwork { grain, year, ground, waters, places, provinces: governments, .. } = self;
        Known { grain: *grain, year: *year, ground, waters, places, governments, roads: None }.view()
    }
}

impl Country {
    /// The whole country for a map. Built afresh: keep it, as only [`Country::settled_land`]
    /// changes from year to year.
    pub fn view(&self) -> CountryView {
        let Country { grain, ground, waters, places, holdings, roads, .. } = self;
        let governments = holdings.provinces();
        Known { grain: *grain, year: self.year(), ground, waters, places, governments, roads: Some(roads) }.view()
    }

    /// The rivers in a rectangle with every point they have, for a map seen from near: the
    /// stretches of each that come into it, with the point before and the point after.
    pub fn rivers_within(&self, low: DVec2, high: DVec2) -> Vec<RiverView> {
        let mut found = Vec::new();
        for river in self.waters.rivers() {
            let points = &river.points;
            let meets = |i: usize| {
                let (a, b) = (points[i].at, points[i + 1].at);
                a.min(b).cmple(high).all() && a.max(b).cmpge(low).all()
            };
            let mut i = 0;
            while i + 1 < points.len() {
                let from = i;
                while i + 1 < points.len() && meets(i) {
                    i += 1;
                }
                if i > from {
                    found.push(river_view(river, &(from..=i).collect::<Vec<_>>()));
                }
                i += 1;
            }
        }
        found
    }

    /// The months in which there is water at each point of each river and in each lake, as
    /// they are cut into the ground ([`Country::watercourses`]): nothing if none are.
    pub fn water_months(&self) -> WaterMonths {
        let Some(cut) = self.cut.watercourses() else { return WaterMonths::default() };
        let bits = |by: logistically_region::ByMonth| (0..12).filter(|m| by.0[*m] > 0.0).fold(0u16, |bits, m| bits | 1 << m);
        let rivers = cut.rivers().iter().zip(self.waters.rivers());
        WaterMonths {
            rivers: rivers.map(|(cut, river)| cut.points.iter().map(|p| bits(river.at(p.along).flow)).collect()).collect(),
            lakes: self.waters.lakes().iter().map(|lake| bits(lake.depth)).collect(),
        }
    }

    /// How far the land is surveyed and taken up, looked at in the middle of squares about
    /// `cell` metres across. Nothing finer than the holdings' own 2 km is to be seen.
    pub fn settled_land(&self, cell: f64) -> SettledLandView {
        let side = ((2.0 * WORLD_HALF / cell.max(1_000.0)).round() as usize).max(1);
        let cell = 2.0 * WORLD_HALF / side as f64;
        let (mut surveyed, mut taken) = (Vec::with_capacity(side * side), Vec::with_capacity(side * side));
        for i in 0..side * side {
            let at = DVec2::new((i % side) as f64 + 0.5, (i / side) as f64 + 0.5) * cell - WORLD_HALF;
            let coarse = self.holdings.coarse(at);
            surveyed.push(coarse.is_some_and(|c| c.surveyed.is_some()));
            taken.push(coarse.map_or(0.0, |c| c.taken));
        }
        SettledLandView { half: WORLD_HALF, cell, side, surveyed, taken }
    }
}

/// Metres between the places where a border is looked at for the sea.
const SHORE_LOOK: f64 = 250.0;

/// The parts of a line that are not over the sea. The governments leave the sea out of
/// their borders only 4 km at a time, which would show at the shore.
fn ashore(ground: &dyn Ground, line: &[DVec2]) -> Vec<Vec<DVec2>> {
    let mut parts: Vec<Vec<DVec2>> = Vec::new();
    let mut part: Vec<DVec2> = Vec::new();
    for leg in line.windows(2) {
        let steps = (leg[0].distance(leg[1]) / SHORE_LOOK).ceil().max(1.0) as usize;
        let at = |k: usize| leg[0].lerp(leg[1], k as f64 / steps as f64);
        for k in 0..steps {
            let (from, to) = (at(k), at(k + 1));
            let middle = from.lerp(to, 0.5);
            if ground.is_water(middle.x, middle.y) {
                parts.extend(Some(std::mem::take(&mut part)).filter(|p| p.len() > 1));
                continue;
            }
            if part.is_empty() {
                part.push(from);
            } else if k > 0 {
                // Straight on: only the ends are needed.
                part.pop();
            }
            part.push(to);
        }
    }
    parts.extend(Some(part).filter(|p| p.len() > 1));
    parts
}

/// A place where pieces of line may meet: ends that are the same may differ in the last bit.
type Corner = (i64, i64);

fn corner(p: DVec2) -> Corner {
    ((p.x * 8.0).round() as i64, (p.y * 8.0).round() as i64)
}

/// Joins pieces of line that meet end to end into as few lines as will go.
fn joined(pieces: impl Iterator<Item = [DVec2; 2]>) -> Vec<CoastView> {
    let pieces: Vec<[DVec2; 2]> = pieces.filter(|p| corner(p[0]) != corner(p[1])).collect();
    let mut at: BTreeMap<Corner, Vec<usize>> = BTreeMap::new();
    for (i, piece) in pieces.iter().enumerate() {
        for end in piece {
            at.entry(corner(*end)).or_default().push(i);
        }
    }
    let mut used = vec![false; pieces.len()];
    let mut lines = Vec::new();
    // Lines with ends first, and then what is left goes round.
    let ends = (0..pieces.len()).flat_map(|i| pieces[i].map(|end| (i, end))).filter(|(_, end)| at[&corner(*end)].len() == 1);
    for (first, from) in ends.chain((0..pieces.len()).map(|i| (i, pieces[i][0]))) {
        if used[first] {
            continue;
        }
        let mut line = vec![from];
        let mut next = Some(first);
        while let Some(i) = next {
            used[i] = true;
            let last = corner(line[line.len() - 1]);
            let end = if corner(pieces[i][0]) == last { pieces[i][1] } else { pieces[i][0] };
            line.push(end);
            next = at[&corner(end)].iter().copied().find(|i| !used[*i]);
        }
        let closed = line.len() > 3 && corner(line[0]) == corner(line[line.len() - 1]);
        if closed {
            line.pop();
        }
        lines.push(CoastView { line, closed });
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sea from 1 km to 3 km east.
    struct Strait;

    impl Ground for Strait {
        fn height(&self, x: f64, _z: f64) -> f32 {
            if (1_000.0..3_000.0).contains(&x) { -5.0 } else { 5.0 }
        }
    }

    #[test]
    fn a_border_stops_at_the_shore() {
        let p = |x: f64, y: f64| DVec2::new(x, y);
        let line = [p(-2_000.0, 500.0), p(0.0, 0.0), p(4_000.0, 0.0), p(4_000.0, 1_000.0)];
        let parts = ashore(&Strait, &line);
        assert_eq!(parts, [vec![line[0], line[1], p(1_000.0, 0.0)], vec![p(3_000.0, 0.0), line[2], line[3]]]);
    }

    #[test]
    fn pieces_of_shore_are_joined_into_lines_and_rings() {
        let p = |x: f64, y: f64| DVec2::new(x, y);
        let pieces = [
            // An island, its pieces in no order and either way round.
            [p(0.0, 0.0), p(1.0, 0.0)],
            [p(1.0, 1.0), p(1.0, 0.0)],
            [p(0.0, 1.0), p(0.0, 0.0)],
            [p(1.0, 1.0), p(0.0, 1.0)],
            // A coast that runs off the map.
            [p(6.0, 0.0), p(7.0, 0.0)],
            [p(5.0, 0.0), p(6.0, 0.0)],
            [p(8.0, 0.0), p(7.0, 0.0)],
        ];
        let lines = joined(pieces.into_iter());
        assert_eq!(lines.len(), 2);
        assert!(!lines[0].closed && lines[0].line.len() == 4);
        assert!(lines[1].closed && lines[1].line.len() == 4);
    }
}
