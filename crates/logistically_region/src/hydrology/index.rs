//! A coarse grid of which shores and stretches of river lie where, and the answers it
//! gives.
use super::drainage::NONE;
use super::shores::{Shores, Standing};
use super::{Body, Hydrology, Lake, LakeId, LakeKind, Near, RiverId, Rules, Watercourse};
use crate::field::Field;
use crate::waters::{ByMonth, Crossing, Source, WaterKind, Waters};
use glam::DVec2;

/// Survey cells across one square of the index.
const SPAN: f64 = 4.0;
/// Survey cells between the places looked at to find how deep a lake is along a line.
const SOUNDING: f64 = 0.5;
/// A river met at a slant is wider along the line than straight across it, up to this many
/// times.
const SLANT: f64 = 3.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Owner {
    River(RiverId),
    /// A sea or lake, by its number among the standing waters.
    Standing(u32),
}

/// A straight piece of a shore or a river's centre line.
#[derive(Clone, Copy, Debug)]
struct Piece {
    a: DVec2,
    b: DVec2,
    owner: Owner,
    /// Metres down the river at `a`.
    along: f64,
    /// Half the river's width in its wettest month, if it is wide enough to count as open
    /// water; else nothing.
    half_width: f64,
}

impl Piece {
    /// The nearest point on it to a place, and how far along it from 0 to 1.
    fn nearest(&self, at: DVec2) -> (DVec2, f64) {
        let run = self.b - self.a;
        let t = ((at - self.a).dot(run) / run.length_squared().max(1e-12)).clamp(0.0, 1.0);
        (self.a + run * t, t)
    }
}

/// Whether the line from `p` to `q` crosses the side from `a` to `b`. The place where two
/// sides meet counts for one of them.
fn crosses(p: DVec2, q: DVec2, a: DVec2, b: DVec2) -> bool {
    let beside = |from: DVec2, to: DVec2, at: DVec2| (to - from).perp_dot(at - from) >= 0.0;
    beside(p, q, a) != beside(p, q, b) && beside(a, b, p) != beside(a, b, q)
}

#[derive(Clone, Debug)]
pub(super) struct Index {
    pieces: Vec<Piece>,
    /// Square `i` holds the pieces `held[starts[i]..starts[i + 1]]`.
    starts: Vec<u32>,
    held: Vec<u32>,
    half: f64,
    square: f64,
    side: usize,
    shores: Shores,
    widest: f64,
    /// Which standing waters go by the line of their shore and not by the survey's cells.
    by_shore: Vec<bool>,
    /// The squares whose [middles](Index::middle) those cover, sorted, with which does.
    inside: Vec<(u32, u32)>,
}

impl Index {
    pub fn of(heights: &Field<f32>, mut shores: Shores, rivers: &[Watercourse], lakes: &[Lake], rules: &Rules) -> Index {
        let mut pieces: Vec<Piece> = Vec::new();
        for ([a, b], sea) in std::mem::take(&mut shores.coast) {
            pieces.push(Piece { a, b, owner: Owner::Standing(sea), along: 0.0, half_width: 0.0 });
        }
        let seas = shores.bodies.len() - lakes.len();
        for (i, rings) in std::mem::take(&mut shores.rings).into_iter().enumerate() {
            if lakes[i].kind == LakeKind::Pan {
                continue;
            }
            for ring in rings {
                for k in 0..ring.len() {
                    let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                    pieces.push(Piece { a, b, owner: Owner::Standing((seas + i) as u32), along: 0.0, half_width: 0.0 });
                }
            }
        }
        let half = heights.half();
        let side = ((2.0 * half / (heights.cell() * SPAN)).ceil() as usize).max(1);
        let mut index = Index {
            pieces,
            starts: Vec::new(),
            held: Vec::new(),
            half,
            square: 2.0 * half / side as f64,
            side,
            by_shore: vec![false; shores.bodies.len()],
            shores,
            widest: 0.0,
            inside: Vec::new(),
        };
        index.set_rivers(rivers, rules);
        index
    }

    /// Puts these rivers in the place of those it holds, if any. The shores stay.
    pub fn set_rivers(&mut self, rivers: &[Watercourse], rules: &Rules) {
        self.pieces.retain(|p| matches!(p.owner, Owner::Standing(_)));
        self.widest = 0.0;
        for river in rivers {
            for pair in river.points.windows(2) {
                let width = pair[0].width * rules.bank_full.recip().powf(rules.width_at_station);
                let half_width = if width >= rules.wide_river { width as f64 / 2.0 } else { 0.0 };
                self.widest = self.widest.max(half_width);
                self.pieces.push(Piece { a: pair[0].at, b: pair[1].at, owner: Owner::River(river.id), along: pair[0].along, half_width });
            }
        }
        self.sort_pieces();
    }

    /// Gives some of the lakes the shores and levels they have now. From then on those lie
    /// where their shores do, whatever the survey's cells say.
    pub fn set_lakes(&mut self, lakes: &[Lake], moved: &[bool]) {
        let seas = self.shores.bodies.len() - lakes.len();
        let is_moved = |body: u32| (body as usize).checked_sub(seas).is_some_and(|lake| moved[lake]);
        self.pieces.retain(|p| !matches!(p.owner, Owner::Standing(body) if is_moved(body)));
        for body in &mut self.shores.body_of {
            if *body != NONE && is_moved(*body) {
                *body = NONE;
            }
        }
        for (lake, _) in lakes.iter().zip(moved).filter(|(_, moved)| **moved) {
            let body = (seas + lake.id.0 as usize) as u32;
            self.shores.bodies[body as usize].1 = lake.level;
            self.by_shore[body as usize] = lake.kind != LakeKind::Pan;
            self.inside.retain(|i| i.1 != body);
            if lake.kind == LakeKind::Pan {
                continue;
            }
            let sides = || lake.shore.iter().flat_map(|ring| (0..ring.len()).map(|k| (ring[k], ring[(k + 1) % ring.len()])));
            self.pieces.extend(sides().map(|(a, b)| Piece { a, b, owner: Owner::Standing(body), along: 0.0, half_width: 0.0 }));
            let low = sides().fold(DVec2::INFINITY, |low, side| low.min(side.0));
            let high = sides().fold(DVec2::NEG_INFINITY, |high, side| high.max(side.0));
            let mut inside = Vec::new();
            self.squares(low, high, |square| {
                let at = self.middle(square);
                let out = DVec2::new(high.x + self.square, at.y);
                if sides().filter(|(a, b)| crosses(at, out, *a, *b)).count() % 2 == 1 {
                    inside.push((square as u32, body));
                }
            });
            self.inside.extend(inside);
        }
        self.inside.sort_unstable();
        self.sort_pieces();
    }

    /// A place near the middle of a square, but on no line that anything is likely to run
    /// along.
    fn middle(&self, square: usize) -> DVec2 {
        let corner = DVec2::new((square % self.side) as f64, (square / self.side) as f64);
        (corner + DVec2::new(0.500_31, 0.499_73)) * self.square - self.half
    }

    /// Lists for each square the pieces that come into it.
    fn sort_pieces(&mut self) {
        let mut entries: Vec<(u32, u32)> = Vec::new();
        for (i, piece) in self.pieces.iter().enumerate() {
            self.squares(piece.a.min(piece.b), piece.a.max(piece.b), |square| entries.push((square as u32, i as u32)));
        }
        entries.sort_unstable();
        self.starts = vec![0; self.side * self.side + 1];
        for (square, _) in &entries {
            self.starts[*square as usize + 1] += 1;
        }
        for i in 0..self.side * self.side {
            self.starts[i + 1] += self.starts[i];
        }
        self.held = entries.into_iter().map(|(_, piece)| piece).collect();
    }

    fn row(&self, v: f64) -> usize {
        (((v + self.half) / self.square).floor().max(0.0) as usize).min(self.side - 1)
    }

    /// Every square that touches a box.
    fn squares(&self, low: DVec2, high: DVec2, mut each: impl FnMut(usize)) {
        for z in self.row(low.y)..=self.row(high.y) {
            for x in self.row(low.x)..=self.row(high.x) {
                each(z * self.side + x);
            }
        }
    }

    fn pieces_in(&self, square: usize) -> impl Iterator<Item = (u32, &Piece)> {
        self.held[self.starts[square] as usize..self.starts[square + 1] as usize].iter().map(|i| (*i, &self.pieces[*i as usize]))
    }

    pub fn coast(&self) -> impl Iterator<Item = [DVec2; 2]> + '_ {
        self.pieces
            .iter()
            .filter(|p| matches!(p.owner, Owner::Standing(b) if matches!(self.shores.bodies[b as usize].0, Standing::Sea(_))))
            .map(|p| [p.a, p.b])
    }

    fn standing(&self, body: u32) -> Body {
        match self.shores.bodies[body as usize].0 {
            Standing::Sea(_) => Body::Sea,
            Standing::Lake(id) => Body::Lake(id),
        }
    }

    pub fn near(&self, water: &Hydrology, at: DVec2, reach: f64) -> Vec<Near> {
        let mut best: Vec<(Owner, f64, DVec2, f64)> = Vec::new();
        self.squares(at - reach, at + reach, |square| {
            for (_, piece) in self.pieces_in(square) {
                let (point, t) = piece.nearest(at);
                let away = point.distance_squared(at);
                if away > reach * reach {
                    continue;
                }
                let along = piece.along + t * piece.a.distance(piece.b);
                match best.iter_mut().find(|b| b.0 == piece.owner) {
                    // Of two as near, the one further up, whichever square came first.
                    Some(b) if (away, along) < (b.1, b.3) => *b = (piece.owner, away, point, along),
                    Some(_) => {}
                    None => best.push((piece.owner, away, point, along)),
                }
            }
        });
        if let Some((body, _)) = self.water_over(water, at) {
            best.retain(|b| b.0 != Owner::Standing(body));
            best.push((Owner::Standing(body), 0.0, at, 0.0));
        }
        let order = |owner: &Owner| match owner {
            Owner::Standing(b) => (0, *b),
            Owner::River(id) => (1, id.0),
        };
        best.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| order(&a.0).cmp(&order(&b.0))));
        best.into_iter()
            .map(|(owner, away, at, along)| Near {
                body: match owner {
                    Owner::River(id) => Body::River { id, along },
                    Owner::Standing(body) => self.standing(body),
                },
                at,
                distance: away.sqrt(),
            })
            .collect()
    }

    /// The standing water over a place, leaving out pans, and its depth in its highest
    /// month.
    fn water_over(&self, water: &Hydrology, at: DVec2) -> Option<(u32, f32)> {
        let by_cells = self.shores.body_at(&water.heights, at).filter(|(body, _)| match self.shores.bodies[*body as usize].0 {
            Standing::Sea(_) => true,
            Standing::Lake(id) => water.lakes[id.0 as usize].kind != LakeKind::Pan,
        });
        by_cells.or_else(|| {
            let body = self.within_shore(at)?;
            let ground = water.heights.sample(at)?;
            Some((body, (self.shores.bodies[body as usize].1 - ground).max(0.0)))
        })
    }

    /// The standing water that goes by its shore and has a place within it.
    fn within_shore(&self, at: DVec2) -> Option<u32> {
        if !self.by_shore.contains(&true) || at.abs().max_element() > self.half {
            return None;
        }
        let square = self.row(at.y) * self.side + self.row(at.x);
        // From the middle of the square to the place, every shore passed is a step in or out.
        let first = self.inside.partition_point(|i| (i.0 as usize) < square);
        let mut within: Vec<u32> = self.inside[first..].iter().take_while(|i| i.0 as usize == square).map(|i| i.1).collect();
        let middle = self.middle(square);
        for (_, piece) in self.pieces_in(square) {
            if let Owner::Standing(body) = piece.owner
                && self.by_shore[body as usize]
                && crosses(middle, at, piece.a, piece.b)
            {
                match within.iter().position(|b| *b == body) {
                    Some(n) => drop(within.swap_remove(n)),
                    None => within.push(body),
                }
            }
        }
        within.into_iter().min()
    }

    /// The pieces in the squares a line passes through, each once.
    fn along_line(&self, from: DVec2, to: DVec2) -> Vec<u32> {
        let mut found = Vec::new();
        let (low, high) = if from.x <= to.x { (from, to) } else { (to, from) };
        for x in self.row(low.x)..=self.row(high.x) {
            // How much of the line is over this column of squares.
            let edge = |x: usize| -self.half + x as f64 * self.square;
            let height = |at: f64| {
                let t = if high.x > low.x { ((at - low.x) / (high.x - low.x)).clamp(0.0, 1.0) } else { 0.0 };
                low.y + (high.y - low.y) * t
            };
            let (a, b) = if high.x - low.x < 1e-6 { (low.y, high.y) } else { (height(edge(x)), height(edge(x + 1))) };
            for z in self.row(a.min(b) - 1.0)..=self.row(a.max(b) + 1.0) {
                found.extend(self.pieces_in(z * self.side + x).map(|(i, _)| i));
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    fn crossings(&self, water: &Hydrology, from: DVec2, to: DVec2) -> Vec<Crossing> {
        let run = to - from;
        let length = run.length();
        if length <= 0.0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut shores = vec![0.0, 1.0];
        for i in self.along_line(from, to) {
            let piece = &self.pieces[i as usize];
            let (side_a, side_b) = (run.perp_dot(piece.a - from), run.perp_dot(piece.b - from));
            if (side_a >= 0.0) == (side_b >= 0.0) {
                continue;
            }
            let u = side_a / (side_a - side_b);
            let at = piece.a.lerp(piece.b, u);
            // Judged by which side of the piece each end lies on, which comes out the same for
            // every line with that end: how far along it is met is rounded, and a river just
            // where one line ends and the next begins was missed by both, or met by both.
            let beside = |end: DVec2| (piece.b - piece.a).perp_dot(end - piece.a) >= 0.0;
            if beside(from) == beside(to) {
                continue;
            }
            let t = ((at - from).dot(run) / (length * length)).clamp(0.0, 1.0);
            match piece.owner {
                Owner::Standing(_) => shores.push(t),
                Owner::River(id) => {
                    let step = piece.a.distance(piece.b);
                    let point = water.rivers[id.0 as usize].at(piece.along + u * step);
                    let (width, depth) = water.width_and_depth(&point);
                    let across = (run.perp_dot(piece.b - piece.a) / (length * step)).abs().max(1.0 / SLANT);
                    out.push(Crossing {
                        kind: WaterKind::River,
                        at,
                        along: t * length,
                        width: ByMonth(width.0.map(|w| w / across as f32)),
                        depth,
                        flow: point.flow,
                    });
                }
            }
        }

        // Between one shore and the next the line is over one water, or none.
        shores.sort_by(f64::total_cmp);
        let mut spans: Vec<(u32, f64, f64)> = Vec::new();
        for pair in shores.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if b - a <= 0.0 {
                continue;
            }
            let Some((body, _)) = self.water_over(water, from + run * ((a + b) / 2.0)) else { continue };
            match spans.last_mut() {
                Some(last) if last.0 == body && last.2 == a => last.2 = b,
                _ => spans.push((body, a, b)),
            }
        }
        for (body, a, b) in spans {
            let looks = (((b - a) * length / (water.heights.cell() * SOUNDING)).ceil() as usize).max(1);
            let deepest = (0..looks)
                .filter_map(|k| self.water_over(water, from + run * (a + (b - a) * (k as f64 + 0.5) / looks as f64)))
                .filter(|(b, _)| *b == body)
                .fold(0.0, |most: f32, (_, depth)| most.max(depth));
            let width = ((b - a) * length) as f32;
            let shelf = (0.5 * width * water.rules.lake_shelf).min(water.rules.lake_shelf_depth);
            let deepest = if self.by_shore[body as usize] { deepest.max(shelf) } else { deepest };
            let (kind, depth, flow) = match self.shores.bodies[body as usize].0 {
                Standing::Sea(_) => (WaterKind::Sea, ByMonth::steady(deepest), ByMonth::ZERO),
                Standing::Lake(id) => {
                    let lake = &water.lakes[id.0 as usize];
                    let most = lake.depth.most();
                    let depth = ByMonth(lake.depth.0.map(|d| if d > 0.0 { (deepest - (most - d)).max(0.0) } else { 0.0 }));
                    (lake.water().unwrap_or(WaterKind::Lake), depth, lake.outflow)
                }
            };
            out.push(Crossing {
                kind,
                at: from + run * ((a + b) / 2.0),
                along: (a + b) / 2.0 * length,
                width: ByMonth(depth.0.map(|d| if d > 0.0 { width } else { 0.0 })),
                depth,
                flow,
            });
        }
        out.sort_by(|a, b| a.along.total_cmp(&b.along));
        out
    }
}

/// How the general answers are given:
///
/// - A lake that dries up for part of the year is not a source, but it is a crossing in
///   the months it holds water.
/// - A pan is neither.
/// - Where one line ends on a river and another starts there, just one of the two meets it,
///   so that a road tried in steps meets each river once.
impl Waters for Hydrology {
    fn sources(&self, at: DVec2, reach: f64) -> Vec<Source> {
        let lake = |id: LakeId| &self.lakes[id.0 as usize];
        self.near(at, reach)
            .into_iter()
            .filter_map(|near| {
                let (kind, flow) = match near.body {
                    Body::River { id, along } => (WaterKind::River, self.rivers[id.0 as usize].at(along).flow),
                    Body::Lake(id) if lake(id).kind == LakeKind::Seasonal => return None,
                    Body::Lake(id) => (lake(id).water()?, lake(id).outflow),
                    Body::Sea => (WaterKind::Sea, ByMonth::ZERO),
                };
                Some(Source { kind, at: near.at, distance: near.distance, flow })
            })
            .collect()
    }

    /// A lake has no ford: its depth is given as it is.
    fn ford_depth(&self, crossing: &Crossing) -> ByMonth {
        if crossing.kind != WaterKind::River {
            return crossing.depth;
        }
        let full = (crossing.flow.most() * self.rules.bank_full).max(1e-6);
        ByMonth(std::array::from_fn(|m| {
            let stage = (crossing.flow.0[m] / full).clamp(0.0, 1.0);
            crossing.depth.0[m] * (self.rules.riffle + (1.0 - self.rules.riffle) * stage)
        }))
    }

    fn ice(&self, at: DVec2) -> [bool; 12] {
        let months = self.ice.at(at).copied().unwrap_or(0);
        std::array::from_fn(|m| months >> m & 1 == 1)
    }

    /// With the shares and ground of [`crate::supply::Rules::default`]. Takes no account of
    /// what is drawn already; [`crate::supply::Supply::spare`] does.
    fn ground_water(&self, at: DVec2) -> ByMonth {
        let daily = crate::supply::Rules::default().well_yield(self.recharge.at(at).copied().unwrap_or(0.0));
        ByMonth::steady(daily / crate::supply::DAILY)
    }

    fn crossings(&self, from: DVec2, to: DVec2) -> Vec<Crossing> {
        self.index.crossings(self, from, to)
    }

    fn is_water(&self, at: DVec2) -> bool {
        if self.index.water_over(self, at).is_some() {
            return true;
        }
        let mut wet = false;
        let reach = self.index.widest;
        if reach > 0.0 {
            self.index.squares(at - reach, at + reach, |square| {
                wet = wet || self.index.pieces_in(square).any(|(_, p)| p.half_width > 0.0 && p.nearest(at).0.distance(at) <= p.half_width);
            });
        }
        wet
    }
}
