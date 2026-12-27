//! The water of a country's rivers and lakes, as it is drawn: the meshes that
//! `terrain_view.rs` lays with each patch of ground.
//!
//! The simulation cuts rivers and lakes into the ground ([`Watercourses`]), so near by the
//! water has only to be a sheet at its own level, and the banks stand out of it. Far off a
//! patch's vertices lie farther apart than a river is wide and miss its bed. There the ground
//! is brought down to the water along the river ([`Laid::reaches`]), and a river narrower than
//! can be seen is drawn a little wider and as much fainter, until it is too faint to draw.
//!
//! Each patch has just the water that lies on it, cut off at its edges, so that water is shown
//! and hidden with the ground it lies on, at the same detail.
use bevy::{
    asset::RenderAssetUsages,
    camera::primitives::Aabb,
    math::DVec2,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use logistically_land::{
    WORLD_HALF, Watercourses,
    watercourses::{Lake, LakeWater, River, RiverMouth, WaterKind},
};
use logistically_sim::{Country, WaterMonths};
use std::sync::Arc;

/// Stretches of a river are looked up so many together, by squares this wide, in metres.
const TOGETHER: usize = 16;
const SQUARE: f64 = 8_192.0;
/// The narrowest a river is drawn, as a share of the space between the vertices of the ground
/// it lies on: where the ground is fine, and where it is so coarse (metres between vertices)
/// that it is only seen from high up.
const NARROWEST: (f32, f32) = (0.2, 0.7);
const COARSE: (f32, f32) = (64.0, 256.0);
/// A river less than this share of the narrowest is not drawn, and it is at full strength for
/// its width from the second.
const FAINTEST: (f32, f32) = (0.08, 0.2);
/// The power of a river's share of the narrowest that its strength goes by: under a half, so
/// that the great rivers still show from where the whole country is in view.
const PALES: f32 = 0.25;
/// The land cuts no river narrower than this, in metres.
const LEAST_CUT: f32 = 6.0;
/// A river's water gives way to the sea over this many of its widths.
const INTO_SEA: f64 = 3.0;
/// How far under the water coarse ground is brought, in metres and for each metre between its
/// vertices.
const UNDER: (f32, f32) = (0.3, 0.004);
/// The least height over the sea, in metres, that ground beside a river is brought down to.
const OVER_SEA: f32 = 0.05;
/// The banks of a wide river are drawn as they are cut where the ground's vertices are no
/// farther apart than this, in metres.
const BANKS_SHOW: f32 = 2.0;
/// Lake shores are followed to within this share of the space between vertices.
const SHORE: f64 = 0.4;

/// A dry river less wide than this, in metres, is not worth showing in a script.
const SEEN_DRY: f32 = 7.0;

/// Something to do with water that a script can go to look at.
#[derive(Clone, Copy, Debug)]
pub enum Sight {
    Lake,
    Mouth,
    Dry,
}

impl Sight {
    pub fn named(name: &str) -> Option<Sight> {
        Some(match name {
            "lake" => Sight::Lake,
            "mouth" => Sight::Mouth,
            "dry" => Sight::Dry,
            _ => return None,
        })
    }
}

/// Some stretches of a river, one after another.
struct Run {
    river: u32,
    first: u32,
    last: u32,
    low: DVec2,
    high: DVec2,
    widest: f32,
}

/// The rivers and lakes of a country, made ready to be drawn.
pub struct Waterways {
    cut: Arc<Watercourses>,
    months: WaterMonths,
    runs: Vec<Run>,
    /// The runs that come into each square, row by row.
    squares: Vec<Vec<u32>>,
    side: i32,
}

/// A stretch of river as it is drawn on a patch.
#[derive(Clone, Copy, Debug)]
pub struct Reach {
    pub from: DVec2,
    pub to: DVec2,
    /// The height of the water at each end.
    pub surface: (f32, f32),
    /// Half its width as it is drawn, at each end.
    pub half: (f32, f32),
}

impl Reach {
    /// The height that ground at a place must not be above for the water to show, if the
    /// place is near enough to matter where vertices are `spacing` apart.
    pub fn lowers(&self, at: DVec2, spacing: f32) -> Option<f32> {
        let run = self.to - self.from;
        let length = run.length().max(1e-6);
        let t = ((at - self.from).dot(run) / (length * length)).clamp(0.0, 1.0);
        let off = (at - (self.from + run * t)).length() as f32;
        // Any cell of the ground that the water touches has all its corners this near.
        if off > self.half.0.lerp(self.half.1, t as f32) + spacing * std::f32::consts::SQRT_2 {
            return None;
        }
        let falls = ((self.surface.0 - self.surface.1) / length as f32).clamp(0.0, 0.2);
        let water = self.surface.0.lerp(self.surface.1, t as f32);
        let under = water - UNDER.0 - spacing * (UNDER.1 + falls * std::f32::consts::SQRT_2);
        // Beside a river's mouth the land stays above the sea, or the sea would show there in
        // the shape of the ground's cells.
        let beside = off > self.half.0.lerp(self.half.1, t as f32);
        Some(if beside { under.max(logistically_core::SEA_LEVEL + OVER_SEA) } else { under })
    }

    /// The height of the water at the nearest place on it, if that is no farther from its
    /// edge than this.
    pub fn beside(&self, at: DVec2, away: f32) -> Option<f32> {
        let run = self.to - self.from;
        let t = ((at - self.from).dot(run) / run.length_squared().max(1e-6)).clamp(0.0, 1.0);
        let off = (at - (self.from + run * t)).length() as f32;
        let t = t as f32;
        (off <= self.half.0.lerp(self.half.1, t) + away).then(|| self.surface.0.lerp(self.surface.1, t))
    }

    /// Whether the ground's own vertices are too far apart to show its bed, or its banks
    /// other than as teeth.
    pub fn is_missed(&self, spacing: f32) -> bool {
        spacing > BANKS_SHOW || spacing > self.half.0.min(self.half.1)
    }
}

/// The water on a patch of ground.
#[derive(Default)]
pub struct Laid {
    pub reaches: Vec<Reach>,
    /// Whether any of a lake lies on it.
    pub lakes: bool,
    pub sheet: Option<(Mesh, Aabb)>,
}

/// A corner of the sheet. What the shader makes of it is told in `shaders/water.wesl`.
#[derive(Clone, Copy)]
struct Corner {
    /// Metres from the patch's own corner, and the height above the sea.
    at: Vec3,
    /// How far across the river, -1 to 1, and metres down it.
    river: Vec2,
    /// How much of the ground it hides, 0 to 1, and half its width.
    strength: f32,
    half: f32,
    /// The way it flows; straight up for a lake.
    flow: Vec3,
}

impl Corner {
    fn mix(&self, other: &Corner, t: f32) -> Corner {
        Corner {
            at: self.at.lerp(other.at, t),
            river: self.river.lerp(other.river, t),
            strength: self.strength.lerp(other.strength, t),
            half: self.half.lerp(other.half, t),
            flow: self.flow.lerp(other.flow, t),
        }
    }
}

/// The months a piece of water is there, a bit for each, and whether its bed is to be drawn
/// in the others: where it only fades out over the bed of another piece it is not.
#[derive(Clone, Copy)]
struct Months {
    wet: u16,
    dries: bool,
}

#[derive(Default)]
struct Sheet {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    rivers: Vec<[f32; 2]>,
    kinds: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Sheet {
    /// Adds a level or nearly level piece, all of one stretch, with what is outside a square
    /// of this size cut off.
    fn add(&mut self, corners: &[Corner], size: f32, months: Months) {
        let mut kept = corners.to_vec();
        for (axis, far) in [(0, false), (0, true), (2, false), (2, true)] {
            let inside = |c: &Corner| if far { size - c.at[axis] } else { c.at[axis] };
            let mut next = Vec::with_capacity(kept.len() + 1);
            for (i, a) in kept.iter().enumerate() {
                let b = &kept[(i + 1) % kept.len()];
                let (in_a, in_b) = (inside(a), inside(b));
                if in_a >= 0.0 {
                    next.push(*a);
                }
                if (in_a >= 0.0) != (in_b >= 0.0) {
                    next.push(a.mix(b, in_a / (in_a - in_b)));
                }
            }
            kept = next;
            if kept.len() < 3 {
                return;
            }
        }
        let first = self.positions.len() as u32;
        for corner in &kept {
            self.positions.push(corner.at.to_array());
            self.normals.push(corner.flow.normalize_or(Vec3::Y).to_array());
            self.rivers.push(corner.river.to_array());
            let dries = if months.dries { 1.0 } else { 0.0 };
            self.kinds.push([corner.strength, f32::from(months.wet), corner.half, dries]);
        }
        for k in 1..kept.len() as u32 - 1 {
            self.indices.extend([first, first + k, first + k + 1]);
        }
    }

    fn mesh(self) -> Option<(Mesh, Aabb)> {
        let points = || self.positions.iter().map(|p| Vec3::from_array(*p));
        let bounds = Aabb::enclosing(points())?;
        let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.rivers)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.kinds)
            .with_inserted_indices(Indices::U32(self.indices));
        Some((mesh, bounds))
    }
}

fn smoothstep(range: (f32, f32), x: f32) -> f32 {
    let t = ((x - range.0) / (range.1 - range.0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The narrowest a river is drawn where the ground's vertices are so far apart, in metres.
fn narrowest(spacing: f32) -> f32 {
    spacing * NARROWEST.0.lerp(NARROWEST.1, smoothstep(COARSE, spacing))
}

impl Waterways {
    /// None in a bare game, whose ground has no rivers in it.
    pub fn of(country: &Country) -> Option<Waterways> {
        let cut = country.watercourses()?.clone();
        Some(Waterways::new(cut, country.water_months()))
    }

    fn new(cut: Arc<Watercourses>, months: WaterMonths) -> Waterways {
        let side = (2.0 * WORLD_HALF / SQUARE).ceil() as i32;
        let mut runs = Vec::new();
        let mut squares = vec![Vec::new(); (side * side) as usize];
        for (n, river) in cut.rivers().iter().enumerate() {
            let ends = river.points.len().saturating_sub(1);
            for first in (0..ends).step_by(TOGETHER) {
                let last = (first + TOGETHER).min(ends);
                let points = &river.points[first..=last];
                let widest = points.iter().map(|p| p.width).fold(LEAST_CUT, f32::max);
                let aside = DVec2::splat(f64::from(widest));
                let low = points.iter().fold(DVec2::INFINITY, |low, p| low.min(p.at)) - aside;
                let high = points.iter().fold(DVec2::NEG_INFINITY, |high, p| high.max(p.at)) + aside;
                for square in squares_in(side, low, high) {
                    squares[square].push(runs.len() as u32);
                }
                runs.push(Run { river: n as u32, first: first as u32, last: last as u32, low, high, widest });
            }
        }
        Waterways { cut, months, runs, squares, side }
    }

    /// The water on a square of ground whose vertices are `spacing` apart.
    pub fn lay(&self, corner: DVec2, size: f32, spacing: f32) -> Laid {
        let mut sheet = Sheet::default();
        let mut reaches = Vec::new();
        let thin = narrowest(spacing);
        // The ground is shaped, and lit, a vertex beyond the patch's edge.
        let aside = DVec2::splat(f64::from(2.5 * spacing + thin));
        let (low, high) = (corner - aside, corner + f64::from(size) + aside);
        let mut near: Vec<u32> = squares_in(self.side, low, high).flat_map(|s| self.squares[s].iter().copied()).collect();
        near.sort_unstable();
        near.dedup();
        for run in near.into_iter().map(|n| &self.runs[n as usize]) {
            if run.widest >= FAINTEST.0 * thin && run.low.cmple(high).all() && run.high.cmpge(low).all() {
                self.lay_run(run, (low, high), corner, size, spacing, &mut reaches, &mut sheet);
            }
        }
        let rivers = sheet.indices.len();
        for (n, lake) in self.cut.lakes().iter().enumerate() {
            if lake.water != LakeWater::Pan {
                lay_lake(lake, self.months.lakes.get(n).copied().unwrap_or(u16::MAX), corner, size, spacing, &mut sheet);
            }
        }
        Laid { reaches, lakes: sheet.indices.len() > rivers, sheet: sheet.mesh() }
    }

    /// The level of the lake over a place, if one is.
    pub fn lake_over(&self, at: DVec2) -> Option<f32> {
        let water = self.cut.water_at(at.x, at.y, f32::NEG_INFINITY)?;
        matches!(water.kind, WaterKind::Lake(_)).then_some(water.surface)
    }

    /// The nth nearest of something to see, for a script.
    pub fn nearest(&self, what: Sight, to: DVec2, month: usize, nth: usize) -> Option<DVec2> {
        let nearer = |a: &DVec2, b: &DVec2| a.distance_squared(to).total_cmp(&b.distance_squared(to));
        let mut found: Vec<DVec2> = match what {
            Sight::Lake => {
                let lakes = self.cut.lakes().iter().filter(|lake| lake.water != LakeWater::Pan);
                lakes.filter_map(|lake| lake.shore.first()?.iter().copied().min_by(nearer)).collect()
            }
            Sight::Mouth => {
                let rivers = self.cut.rivers().iter().filter(|river| matches!(river.mouth, RiverMouth::Sea));
                rivers.filter_map(|river| river.points.last().map(|p| p.at)).collect()
            }
            Sight::Dry => {
                let rivers = self.cut.rivers().iter().zip(&self.months.rivers);
                let dry = |(river, months): (&River, &Vec<u16>)| {
                    let points = river.points.iter().zip(months);
                    let dry = points.filter(|(p, months)| p.width >= SEEN_DRY && *months >> month & 1 == 0);
                    dry.map(|(p, _)| p.at).min_by(nearer)
                };
                rivers.filter_map(dry).collect()
            }
        };
        found.sort_by(nearer);
        found.get(nth).copied()
    }

    fn lay_run(
        &self,
        run: &Run,
        (low, high): (DVec2, DVec2),
        corner: DVec2,
        size: f32,
        spacing: f32,
        reaches: &mut Vec<Reach>,
        sheet: &mut Sheet,
    ) {
        let river = &self.cut.rivers()[run.river as usize];
        let (first, last) = (run.first as usize, run.last as usize);
        let thin = narrowest(spacing);
        // Bends too small to see from here are passed over, the same ones on every patch.
        let every = ((f64::from(spacing) / 200.0) as usize).next_power_of_two().clamp(1, TOGETHER);
        let mut a = first;
        while a < last {
            let b = (a + every).min(last);
            let (from, to) = (&river.points[a], &river.points[b]);
            let widths = (from.width.max(LEAST_CUT), to.width.max(LEAST_CUT));
            let half = (widths.0.max(thin) / 2.0, widths.1.max(thin) / 2.0);
            let reach = Reach { from: from.at, to: to.at, surface: (from.surface, to.surface), half };
            let beyond = DVec2::splat(f64::from(half.0.max(half.1)));
            let met = (from.at.min(to.at) - beyond).cmple(high).all() && (from.at.max(to.at) + beyond).cmpge(low).all();
            if met && widths.0.max(widths.1) >= FAINTEST.0 * thin {
                reaches.push(reach);
                let months = |i: usize| self.months.rivers.get(run.river as usize).and_then(|m| m.get(i)).copied().unwrap_or(u16::MAX);
                let ends = [(a, widths.0, half.0), (b, widths.1, half.1)].map(|(i, width, half)| {
                    let flow = flow_at(river, i, every);
                    let point = &river.points[i];
                    let share = width / thin;
                    let strength = share.min(1.0).powf(PALES) * smoothstep(FAINTEST, share) * into_sea(river, i);
                    let middle = (point.at - corner).as_vec2();
                    [-1.0f32, 1.0].map(|side| {
                        let at = middle + flow.perp() * side * half;
                        Corner {
                            at: Vec3::new(at.x, point.surface, at.y),
                            river: Vec2::new(side, point.along as f32),
                            strength,
                            half,
                            flow: Vec3::new(flow.x, 0.0, flow.y),
                        }
                    })
                });
                let corners = [ends[0][0], ends[0][1], ends[1][1], ends[1][0]];
                // In a month when it is dry at one end, the water gives out on the way there.
                let (above, below) = (months(a), months(b));
                sheet.add(&corners, size, Months { wet: above & below, dries: true });
                for (wet, dry_end) in [(above & !below, 2..4), (below & !above, 0..2)] {
                    if wet != 0 {
                        let mut fading = corners;
                        fading[dry_end].iter_mut().for_each(|corner| corner.strength = 0.0);
                        sheet.add(&fading, size, Months { wet, dries: false });
                    }
                }
            }
            a = b;
        }
    }
}

/// The way a river runs at one of its points, by the points either side.
fn flow_at(river: &River, i: usize, every: usize) -> Vec2 {
    let points = &river.points;
    let (before, after) = (i.saturating_sub(every), (i + every).min(points.len() - 1));
    (points[after].at - points[before].at).as_vec2().normalize_or(Vec2::X)
}

/// How much is left of a river's own water as it comes to the sea.
fn into_sea(river: &River, i: usize) -> f32 {
    let (point, end) = (&river.points[i], &river.points[river.points.len() - 1]);
    match river.mouth {
        RiverMouth::Sea => ((end.along - point.along) / (INTO_SEA * f64::from(end.width.max(1.0)))).min(1.0) as f32,
        _ => 1.0,
    }
}

fn squares_in(side: i32, low: DVec2, high: DVec2) -> impl Iterator<Item = usize> {
    let index = move |v: f64| (((v + WORLD_HALF) / SQUARE).floor() as i32).clamp(0, side - 1);
    let (left, right) = (index(low.x), index(high.x));
    (index(low.y)..=index(high.y)).flat_map(move |z| (left..=right).map(move |x| (z * side + x) as usize))
}

/// Lays the part of a lake that is on a patch: level strips between the heights, as seen on a
/// map, at which its shore turns or comes in at the patch's sides.
fn lay_lake(lake: &Lake, months: u16, corner: DVec2, size: f32, spacing: f32, sheet: &mut Sheet) {
    let size_of = f64::from(size);
    let outer = lake.shore.first().map_or(&[][..], |ring| ring);
    let low = outer.iter().fold(DVec2::INFINITY, |low, p| low.min(*p)) - corner;
    let high = outer.iter().fold(DVec2::NEG_INFINITY, |high, p| high.max(*p)) - corner;
    // One smaller than a cell of the ground does not show.
    if low.cmpgt(DVec2::splat(size_of)).any() || high.cmplt(DVec2::ZERO).any() || (high - low).max_element() < f64::from(spacing) {
        return;
    }
    let mut sides: Vec<(DVec2, DVec2)> = Vec::new();
    let mut turns = vec![low.y.max(0.0), high.y.min(size_of)];
    for ring in &lake.shore {
        let ring = eased(ring, SHORE * f64::from(spacing));
        for (i, a) in ring.iter().enumerate() {
            let (a, b) = (*a - corner, ring[(i + 1) % ring.len()] - corner);
            let (a, b) = if a.y <= b.y { (a, b) } else { (b, a) };
            if b.y <= 0.0 || a.y >= size_of || a.y == b.y {
                continue;
            }
            sides.push((a, b));
            turns.extend([a.y, b.y]);
            for edge in [0.0, size_of] {
                if (a.x < edge) != (b.x < edge) {
                    turns.push(a.y + (edge - a.x) / (b.x - a.x) * (b.y - a.y));
                }
            }
        }
    }
    turns.retain(|y| (0.0..=size_of).contains(y));
    turns.sort_by(f64::total_cmp);
    turns.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
    sides.sort_by(|a, b| a.0.y.total_cmp(&b.0.y));
    let mut begun = 0;
    let mut open: Vec<(DVec2, DVec2)> = Vec::new();
    for pair in turns.windows(2) {
        let (top, foot) = (pair[0], pair[1]);
        let middle = (top + foot) / 2.0;
        while begun < sides.len() && sides[begun].0.y < middle {
            open.push(sides[begun]);
            begun += 1;
        }
        open.retain(|(_, b)| b.y > middle);
        let meets = |(a, b): &(DVec2, DVec2), y: f64| a.x + (y - a.y) / (b.y - a.y) * (b.x - a.x);
        open.sort_by(|a, b| meets(a, middle).total_cmp(&meets(b, middle)));
        for shores in open.chunks_exact(2) {
            let at = |side: usize, y: f64| Corner {
                at: Vec3::new(meets(&shores[side], y).clamp(0.0, size_of) as f32, lake.level, y as f32),
                river: Vec2::ZERO,
                strength: 1.0,
                half: 0.0,
                flow: Vec3::Y,
            };
            let corners = [at(0, top), at(0, foot), at(1, foot), at(1, top)];
            if corners[2].at.x - corners[1].at.x > 0.0 || corners[3].at.x - corners[0].at.x > 0.0 {
                sheet.add(&corners, size, Months { wet: months, dries: true });
            }
        }
    }
}

/// A ring with the points left out that are nearer than this to the last one kept.
fn eased(ring: &[DVec2], least: f64) -> Vec<DVec2> {
    let mut kept: Vec<DVec2> = Vec::with_capacity(ring.len());
    for at in ring {
        if kept.last().is_none_or(|last| last.distance(*at) >= least) {
            kept.push(*at);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use logistically_land::watercourses::{SurveyedLake, SurveyedPoint, SurveyedRiver};

    /// A lake two kilometres across with an island in it, and a river past it.
    fn waters() -> Waterways {
        let point = |x: f64, bank: f32| SurveyedPoint { at: DVec2::new(x, 5_000.0), bank, width: 40.0, depth: 2.0, usual: 1.0 };
        let river = SurveyedRiver {
            points: (0..20).map(|i| point(f64::from(i) * 1_000.0 - 9_500.0, 300.0 - i as f32)).collect(),
            from: None,
            mouth: RiverMouth::Nowhere,
            seasonal: false,
        };
        let ring = |half: f64| [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, z)| DVec2::new(x, z) * half).to_vec();
        let lake = SurveyedLake { level: 300.0, water: LakeWater::Fresh, shore: vec![ring(1_000.0), ring(300.0)] };
        let cut = Watercourses::fit(7, WORLD_HALF, &[river], &[lake]);
        Waterways::new(Arc::new(cut), WaterMonths::default())
    }

    fn covered(laid: &Laid) -> f64 {
        let Some((mesh, _)) = &laid.sheet else { return 0.0 };
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(at)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else {
            panic!("the sheet has places")
        };
        let Some(Indices::U32(corners)) = mesh.indices() else { panic!("and triangles") };
        let at = |i: u32| Vec3::from_array(at[i as usize]).as_dvec3();
        corners.chunks(3).map(|t| (at(t[1]) - at(t[0])).cross(at(t[2]) - at(t[0])).length() / 2.0).sum()
    }

    #[test]
    fn patches_share_out_a_lake_with_nothing_missing_and_nothing_twice() {
        let waters = waters();
        let corner = DVec2::splat(-2_000.0);
        let whole = covered(&waters.lay(corner, 4_000.0, 4.0));
        let ring = |ring: &Vec<DVec2>| {
            ring.iter().enumerate().map(|(i, a)| a.perp_dot(ring[(i + 1) % ring.len()])).sum::<f64>().abs() / 2.0
        };
        let shore = &waters.cut.lakes()[0].shore;
        let true_area = ring(&shore[0]) - shore[1..].iter().map(ring).sum::<f64>();
        assert!((whole / true_area - 1.0).abs() < 0.01, "{whole} for {true_area}");
        let parts: f64 = (0..16)
            .map(|i| covered(&waters.lay(corner + DVec2::new(f64::from(i % 4), f64::from(i / 4)) * 1_000.0, 1_000.0, 4.0)))
            .sum();
        assert!((parts / whole - 1.0).abs() < 1e-3, "{parts} for {whole}");
    }

    #[test]
    fn coarse_ground_is_brought_under_a_river_and_a_faint_one_is_left_out() {
        let waters = waters();
        let middle = waters.cut.rivers()[0].points[waters.cut.rivers()[0].points.len() / 2];
        let corner = middle.at - DVec2::splat(1_024.0);
        let laid = waters.lay(corner, 2_048.0, 32.0);
        assert!(laid.sheet.is_some());
        let lowest = laid.reaches.iter().filter_map(|r| r.lowers(middle.at, 32.0)).fold(f32::INFINITY, f32::min);
        assert!(lowest < middle.surface && lowest > middle.surface - 5.0, "{lowest} under {}", middle.surface);
        assert!(laid.reaches.iter().all(|r| r.lowers(middle.at + DVec2::Y * 3_000.0, 32.0).is_none()));
        let far = waters.lay(DVec2::splat(-65_536.0), 131_072.0, 2_048.0);
        assert!(far.reaches.is_empty(), "40 m of water does not show from a thousand kilometres");
    }
}
