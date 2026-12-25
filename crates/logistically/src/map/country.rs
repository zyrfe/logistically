//! The layers of the map that show the country round the company's own district, once it
//! has been founded (see `founding.rs`): water, the land and who holds it, the provinces,
//! the roads and the settlements. Each takes what is worth showing at the distance the map
//! is seen from and leaves the rest out.
use super::{Frame, INK, Layer, REACH, Scene};
use crate::{diagram::Canvas, founding::Drawn, tool::thousands};
use bevy::{math::DVec2, prelude::*};
use logistically_sim::{
    CountryView, HolderKind, LakeKind, LotLandView, RoadClass, RoadCrossingKind, SettledLandView, SettlementRank,
    SettlementView, Simulation,
};
use std::sync::Arc;

const WATER: [f32; 3] = [0.16, 0.36, 0.58];
const SALT: [f32; 3] = [0.72, 0.76, 0.78];
const COAST: [f32; 3] = [0.10, 0.24, 0.42];
const BORDER: [f32; 3] = [0.52, 0.10, 0.42];
const ROAD: [f32; 3] = [0.40, 0.22, 0.08];
const TRAIL: [f32; 3] = [0.50, 0.34, 0.16];
const FORD: [f32; 3] = [0.75, 0.90, 1.0];
const FERRY: [f32; 3] = [1.0, 0.78, 0.35];
const BRIDGE: [f32; 3] = [0.92, 0.92, 0.92];
const SETTLEMENT: [f32; 3] = [0.98, 0.94, 0.82];
const TAKEN: [f32; 3] = [0.93, 0.72, 0.30];

/// Metres across the map within which each thing is worth showing.
const LOTS: f64 = 26_000.0;
const HAMLETS: f64 = 110_000.0;
const VILLAGES: f64 = 330_000.0;
const TOWNS: f64 = 1_300_000.0;
const TRAILS: f64 = 130_000.0;
const TRACKS: f64 = 420_000.0;
const CROSSINGS: f64 = 90_000.0;
/// Cubic metres a second at the mouth of the least river shown, for each 100 km across.
const LEAST_FLOW: f64 = 1.6;
/// How much of the land's colour is the settlers', where it is all taken up.
const SETTLED: f32 = 0.55;
/// More land than is shown is asked for, so that the map can be moved a little.
const SPARE: f64 = 1.12;

/// A rectangle of the country.
#[derive(Clone, Copy)]
struct Span(DVec2, DVec2);

impl Span {
    fn of(points: &[DVec2]) -> Span {
        points.iter().fold(Span(DVec2::INFINITY, DVec2::NEG_INFINITY), |s, p| Span(s.0.min(*p), s.1.max(*p)))
    }

    fn meets(&self, other: &Span) -> bool {
        self.0.cmple(other.1).all() && self.1.cmpge(other.0).all()
    }
}

/// The country made ready for painting.
pub struct Chart {
    pub view: Arc<CountryView>,
    /// None if it is not known yet.
    settled: Option<Arc<SettledLandView>>,
    rivers: Vec<Span>,
    lakes: Vec<Span>,
    coasts: Vec<Span>,
    borders: Vec<Span>,
    roads: Vec<Span>,
}

impl Chart {
    pub fn of(drawn: &Drawn) -> Chart {
        Chart { settled: Some(drawn.settled.clone()), ..Chart::of_view(drawn.view.clone()) }
    }

    /// A country of which the owners are not known.
    pub fn of_view(view: Arc<CountryView>) -> Chart {
        let v = &view;
        Chart {
            rivers: v.rivers.iter().map(|r| Span::of(&r.points)).collect(),
            lakes: v.lakes.iter().map(|l| Span::of(l.shores.first().map_or(&[], |s| s))).collect(),
            coasts: v.coasts.iter().map(|c| Span::of(&c.line)).collect(),
            borders: v.borders.iter().map(|b| Span::of(&b.line)).collect(),
            roads: v.roads.iter().map(|r| Span::of(&r.line)).collect(),
            settled: None,
            view,
        }
    }

    pub fn is_of(&self, drawn: &Drawn) -> bool {
        Arc::ptr_eq(&self.view, &drawn.view) && self.settled.as_ref().is_some_and(|s| Arc::ptr_eq(s, &drawn.settled))
    }
}

/// The lots round where the map is, kept while they will do.
pub struct Lots {
    span: Span,
    generation: u32,
    year: i32,
    pub lots: Vec<LotLandView>,
}

fn span_of(frame: Frame, size: Vec2) -> Span {
    Span(frame.to_ground(Vec2::ZERO, size), frame.to_ground(size, size))
}

/// Has the lots for a frame asked for, unless what is held will do or the map is too far
/// off for lots.
pub fn keep_lots(held: &mut Option<Lots>, sim: &Simulation, generation: u32, frame: Frame, size: Vec2) {
    let Some(country) = sim.country().filter(|_| frame.across <= LOTS) else {
        *held = None;
        return;
    };
    let shown = span_of(frame, size);
    let will_do = |l: &Lots| {
        l.generation == generation
            && l.year == country.year()
            && l.span.0.cmple(shown.0).all()
            && l.span.1.cmpge(shown.1).all()
    };
    if held.as_ref().is_some_and(will_do) {
        return;
    }
    let spare = (shown.1 - shown.0) * (SPARE - 1.0) / 2.0;
    let wide = Span(shown.0 - spare, shown.1 + spare);
    *held = [wide, shown].into_iter().find_map(|span| {
        let lots = sim.lots_within(span.0, span.1)?;
        Some(Lots { span, generation, year: country.year(), lots })
    });
}

fn line(scene: &Scene, points: &[DVec2]) -> Vec<Vec2> {
    points.iter().map(|p| scene.place(*p)).collect()
}

/// Fills rings, a ring inside another being a hole in it.
fn fill(canvas: &mut Canvas, rings: &[Vec<Vec2>], colour: [f32; 3], strength: f32) {
    let colour = colour.map(|c| c * 255.0);
    let (low, high) = rings.iter().flatten().fold((f32::INFINITY, f32::NEG_INFINITY), |s, p| (s.0.min(p.y), s.1.max(p.y)));
    let within = |v: f32, most: usize| v.clamp(0.0, most as f32) as usize;
    let mut met: Vec<f32> = Vec::new();
    for y in within(low.floor(), canvas.height)..within(high.ceil(), canvas.height) {
        let at = y as f32 + 0.5;
        met.clear();
        for ring in rings {
            for (i, a) in ring.iter().enumerate() {
                let b = ring[(i + 1) % ring.len()];
                if (a.y <= at) != (b.y <= at) {
                    met.push(a.x + (at - a.y) / (b.y - a.y) * (b.x - a.x));
                }
            }
        }
        met.sort_by(f32::total_cmp);
        for pair in met.chunks_exact(2) {
            for x in within(pair[0].round(), canvas.width)..within(pair[1].round(), canvas.width) {
                canvas.blend(x, y, colour, strength);
            }
        }
    }
}

/// How far the land has been taken up, seen from too far off for lots.
pub fn paint_settled(scene: &Scene, canvas: &mut Canvas) {
    let Some(chart) = scene.chart.filter(|_| scene.frame.across > LOTS) else { return };
    let Some(land) = &chart.settled else { return };
    let share = |col: i64, row: i64| {
        let (col, row) = (col.clamp(0, land.side as i64 - 1) as usize, row.clamp(0, land.side as i64 - 1) as usize);
        land.taken[row * land.side + col]
    };
    for y in 0..canvas.height {
        for x in 0..canvas.width {
            let at = scene.frame.to_ground(Vec2::new(x as f32 + 0.5, y as f32 + 0.5), scene.size);
            if at.abs().max_element() >= land.half {
                continue;
            }
            // Between the middles of the four cells round it.
            let cell = (at + land.half) / land.cell - 0.5;
            let (col, row) = (cell.x.floor(), cell.y.floor());
            let (u, v) = ((cell.x - col) as f32, (cell.y - row) as f32);
            let (col, row) = (col as i64, row as i64);
            let taken = share(col, row).lerp(share(col + 1, row), u).lerp(share(col, row + 1).lerp(share(col + 1, row + 1), u), v);
            if taken > 0.01 {
                canvas.blend(x, y, TAKEN.map(|c| c * 255.0), taken * SETTLED);
            }
        }
    }
}

fn holder_colour(holder: HolderKind) -> [f32; 3] {
    match holder {
        HolderKind::Public => [0.45, 0.62, 0.42],
        HolderKind::Person => [0.93, 0.78, 0.45],
        HolderKind::Estate => [0.62, 0.58, 0.55],
        HolderKind::Bank => [0.45, 0.65, 0.78],
        HolderKind::LandCompany => [0.80, 0.42, 0.32],
        HolderKind::Reserve => [0.55, 0.40, 0.65],
        HolderKind::Ours => [1.0, 0.92, 0.10],
        HolderKind::Party => [0.90, 0.60, 0.70],
    }
}

pub fn paint_lots(scene: &Scene, canvas: &mut Canvas) {
    let lots = scene.lots;
    let rings: Vec<Vec<Vec2>> = lots.iter().map(|lot| line(scene, &lot.outline)).collect();
    for (lot, ring) in lots.iter().zip(&rings) {
        fill(canvas, std::slice::from_ref(ring), holder_colour(lot.holder), 0.5);
    }
    for ring in rings {
        let closed: Vec<Vec2> = ring.iter().chain(ring.first()).copied().collect();
        canvas.path(&closed, 0.8 * scene.scale, INK, None);
    }
}

pub fn paint_water(scene: &Scene, canvas: &mut Canvas) {
    let Some(chart) = scene.chart else { return };
    let shown = span_of(scene.frame, scene.size);
    let grain = scene.frame.grain(scene.size);
    for (lake, span) in chart.view.lakes.iter().zip(&chart.lakes) {
        // One smaller than a dot is no lake on this map.
        if !span.meets(&shown) || lake.area.sqrt() < grain * 2.0 {
            continue;
        }
        let shores: Vec<Vec<Vec2>> = lake.shores.iter().map(|shore| line(scene, shore)).collect();
        let (colour, strength) = match lake.kind {
            LakeKind::Fresh | LakeKind::Salt => (WATER, 1.0),
            LakeKind::Seasonal => (WATER, 0.5),
            LakeKind::Pan => (SALT, 0.8),
        };
        fill(canvas, &shores, colour, strength);
    }
    for (coast, span) in chart.view.coasts.iter().zip(&chart.coasts) {
        if span.meets(&shown) {
            let mut points = line(scene, &coast.line);
            if coast.closed {
                points.extend(points.first().copied());
            }
            canvas.path(&points, scene.scale, COAST, None);
        }
    }
    let least = (scene.frame.across / 100_000.0 * LEAST_FLOW) as f32;
    // The least first, so that the great ones are painted over what runs into them.
    for (river, span) in chart.view.rivers.iter().zip(&chart.rivers).rev() {
        if river.flow < least || !span.meets(&shown) {
            continue;
        }
        let mouth = river.widths.last().copied().unwrap_or(1.0).max(0.1);
        let thick = 0.7 + 0.55 * river.flow.max(0.0).ln_1p() / std::f32::consts::LN_10;
        let points = line(scene, &river.points);
        // Its width changes slowly: a few points at a time are painted alike.
        const ALIKE: usize = 6;
        let mut first = 0;
        while first + 1 < points.len() {
            let last = (first + ALIKE).min(points.len() - 1);
            let wide = river.widths[first..=last].iter().sum::<f32>() / (last - first + 1) as f32;
            let drawn = (thick * (wide / mouth).sqrt().clamp(0.35, 1.0) * scene.scale).max(wide / grain as f32);
            canvas.path(&points[first..=last], drawn, WATER, river.seasonal.then_some((5.0, 3.5)));
            first = last;
        }
    }
}

pub fn paint_borders(scene: &Scene, canvas: &mut Canvas) {
    let Some(chart) = scene.chart else { return };
    let shown = span_of(scene.frame, scene.size);
    for (border, span) in chart.view.borders.iter().zip(&chart.borders) {
        if span.meets(&shown) {
            canvas.path(&line(scene, &border.line), 2.0 * scene.scale, BORDER, Some((9.0, 4.0)));
        }
    }
}

pub fn paint_roads(scene: &Scene, canvas: &mut Canvas) {
    let Some(chart) = scene.chart else { return };
    let shown = span_of(scene.frame, scene.size);
    let across = scene.frame.across;
    for class in [RoadClass::PackTrail, RoadClass::CartTrack, RoadClass::WagonRoad] {
        let (wide, colour, dashes) = match class {
            RoadClass::PackTrail if across <= TRAILS => (1.0, TRAIL, Some((2.5, 3.0))),
            RoadClass::CartTrack if across <= TRACKS => (1.1, TRAIL, None),
            RoadClass::WagonRoad => (if across > TRACKS { 0.9 } else { 1.8 }, ROAD, None),
            _ => continue,
        };
        for (road, span) in chart.view.roads.iter().zip(&chart.roads) {
            if road.class == class && span.meets(&shown) {
                canvas.path(&line(scene, &road.line), wide * scene.scale, colour, dashes);
            }
        }
    }
    if across > CROSSINGS || scene.small {
        return;
    }
    for crossing in &chart.view.crossings {
        let colour = match crossing.kind {
            RoadCrossingKind::Ford => FORD,
            RoadCrossingKind::Ferry => FERRY,
            RoadCrossingKind::Bridge => BRIDGE,
        };
        let at = scene.place(crossing.at);
        scene.square(canvas, at, 7.0, INK);
        scene.square(canvas, at, 5.0, colour);
    }
}

/// Whether a settlement is worth a dot on a map this far across.
fn is_shown(rank: SettlementRank, across: f64) -> bool {
    match rank {
        SettlementRank::City => true,
        SettlementRank::MarketTown => across <= TOWNS,
        SettlementRank::Village => across <= VILLAGES,
        SettlementRank::Hamlet => across <= HAMLETS,
    }
}

/// Points across its dot: by its rank, for the country's towns are far larger than the
/// company's.
fn dot_size(place: &SettlementView, across: f64) -> f32 {
    let size = match place.rank {
        SettlementRank::City => 10.0,
        SettlementRank::MarketTown => 7.0,
        SettlementRank::Village => 5.0,
        SettlementRank::Hamlet => 3.5,
    };
    if across > VILLAGES && place.rank != SettlementRank::City { size * 0.6 } else { size }
}

pub fn paint_settlements(scene: &Scene, canvas: &mut Canvas) {
    let Some(chart) = scene.chart else { return };
    let across = scene.frame.across;
    let share = if scene.small { 0.7 } else { 1.0 };
    for place in chart.view.settlements.iter().rev().filter(|p| !p.own && is_shown(p.rank, across)) {
        let at = scene.place(place.at);
        let size = dot_size(place, across) * share;
        scene.dot(canvas, at, size + 2.0, INK);
        scene.dot(canvas, at, size, SETTLEMENT);
    }
}

/// A name to be written on the map.
pub struct Label {
    /// The greater is written first, and takes the room.
    pub weight: f64,
    pub at: DVec2,
    /// Points from the middle to where the name begins; a province's is written across it.
    pub beside: Option<f32>,
    pub words: String,
}

/// The names of the country's places and provinces that a map this far across has a use
/// for.
pub fn labels(scene: &Scene, hidden: &[Layer]) -> Vec<Label> {
    let Some(chart) = scene.chart else { return Vec::new() };
    let across = scene.frame.across;
    let mut out = Vec::new();
    if !hidden.contains(&Layer::Settlements) {
        // Fewer are named than dotted: there is no room for the rest.
        let named = |p: &&SettlementView| !p.own && is_shown(p.rank, across * 1.6);
        out.extend(chart.view.settlements.iter().filter(named).map(|p| Label {
            weight: p.people,
            at: p.at,
            beside: Some(dot_size(p, across) / 2.0 + 4.0),
            words: p.name.clone(),
        }));
    }
    if !hidden.contains(&Layer::Provinces) && across > HAMLETS {
        out.extend(chart.view.provinces.iter().map(|p| Label {
            weight: f64::MAX,
            at: middle(&p.outline),
            beside: None,
            words: p.name.to_uppercase(),
        }));
    }
    out
}

/// The middle of a ring by its area.
pub fn middle(ring: &[DVec2]) -> DVec2 {
    let origin = ring.first().copied().unwrap_or_default();
    let (mut sum, mut area) = (DVec2::ZERO, 0.0);
    for (i, a) in ring.iter().enumerate() {
        let (a, b) = (*a - origin, ring[(i + 1) % ring.len()] - origin);
        let twice = a.perp_dot(b);
        sum += (a + b) * twice;
        area += twice;
    }
    if area.abs() < 1e-6 { origin } else { origin + sum / (3.0 * area) }
}

fn holds(ring: &[DVec2], at: DVec2) -> bool {
    let mut inside = false;
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        if (a.y <= at.y) != (b.y <= at.y) && at.x < a.x + (at.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            inside = !inside;
        }
    }
    inside
}

/// What lies under a point of the map, in a line: a settlement, a ford, a lot or the
/// province.
pub fn under(chart: &Chart, lots: &[LotLandView], frame: Frame, size: Vec2, scale: f32, at: Vec2) -> Option<String> {
    let reach = f64::from(REACH * scale) * frame.grain(size);
    let ground = frame.to_ground(at, size);
    let view = &chart.view;
    let nearest = |found: &mut dyn Iterator<Item = (f64, String)>| {
        found.filter(|(away, _)| *away < reach).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, words)| words)
    };
    let province = view.provinces.iter().find(|p| holds(&p.outline, ground));
    let title = province.map_or("", |p| p.title.as_str());
    let place = nearest(&mut view.settlements.iter().filter(|p| is_shown(p.rank, frame.across)).map(|p| {
        let rank = match p.rank {
            SettlementRank::City => "city",
            SettlementRank::MarketTown => "market town",
            SettlementRank::Village => "village",
            SettlementRank::Hamlet => "hamlet",
        };
        let why = p.reasons.first().map_or(String::new(), |why| format!(" {why}."));
        (p.at.distance(ground), format!("{}, {rank}, {} people. {title}.{why}", p.name, thousands(p.people)))
    }));
    let crossing = || {
        let shown = view.crossings.iter().filter(|_| frame.across <= CROSSINGS);
        nearest(&mut shown.map(|c| {
            let kind = match c.kind {
                RoadCrossingKind::Ford => "Ford",
                RoadCrossingKind::Ferry => "Ferry",
                RoadCrossingKind::Bridge => "Bridge",
            };
            let shut = match c.shut.iter().filter(|shut| **shut).count() {
                0 => "open all year".to_string(),
                1 => "shut for one month of the year".to_string(),
                n => format!("shut for {n} months of the year"),
            };
            (c.at.distance(ground), format!("{kind}: {:.0} wagons a day, {shut}.", c.wagons_a_day))
        }))
    };
    let lot = || {
        let lot = lots.iter().find(|lot| holds(&lot.outline, ground))?;
        let who = if lot.who.is_empty() { String::new() } else { format!(" {}.", lot.who) };
        Some(format!("{}: {}.{who} {} {title}.", lot.holding, lot.owner, lot.came_by))
    };
    place.or_else(crossing).or_else(lot).or_else(|| {
        let p = province?;
        let capital = p.capital.as_ref().map_or(String::new(), |(name, _)| format!(", capital {name}"));
        Some(format!("{title}: {} people{capital}. {}.", thousands(p.people), p.land_system))
    })
}

/// What the colours mean, for the layers that show at this distance.
pub fn key(across: f64) -> &'static str {
    if across <= LOTS {
        "Lots: tan a settler's, green public land, red a land company's, blue a bank's, grey an estate's, purple a reserve, yellow ours."
    } else {
        "Amber land is taken up. Brown lines are roads, thin ones tracks; blue squares fords, orange ferries; dashed rivers run dry for part of the year."
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(low: f64, high: f64) -> Vec<DVec2> {
        [(low, low), (high, low), (high, high), (low, high)].map(DVec2::from).to_vec()
    }

    #[test]
    fn a_lake_is_filled_and_its_island_is_not() {
        let mut canvas = Canvas::new(40, 40, [0.0; 3]);
        let ring = |low, high| square(low, high).iter().map(|p| p.as_vec2()).collect::<Vec<_>>();
        fill(&mut canvas, &[ring(-10.0, 30.0), ring(10.0, 20.0)], [1.0; 3], 1.0);
        let lit = |x: usize, y: usize| canvas.pixels[(y * 40 + x) * 4] > 127;
        assert!(lit(5, 5) && lit(0, 0) && lit(25, 15));
        assert!(!lit(15, 15) && !lit(35, 15) && !lit(5, 35));
    }

    #[test]
    fn a_point_is_found_in_its_ring_and_the_ring_has_a_middle() {
        let ring = square(1_000.0, 3_000.0);
        assert!(holds(&ring, DVec2::splat(1_500.0)) && !holds(&ring, DVec2::splat(500.0)));
        assert!(middle(&ring).distance(DVec2::splat(2_000.0)) < 1e-6);
    }

    #[test]
    fn the_nearer_the_map_the_more_is_shown() {
        assert!(is_shown(SettlementRank::City, 2e6) && !is_shown(SettlementRank::Village, 2e6));
        assert!(is_shown(SettlementRank::Hamlet, 50_000.0));
    }
}
