//! The roads as they lie on the ground: lines between nodes. Once a road is made its line
//! stays where it is; a new one may leave it, join it or cross it anywhere, and it is cut
//! in two there.
use crate::roads::course::{Course, End, Slide, Stop, blocked, draw, ease, length, point_at};
use crate::roads::passage::{CrossingKind, Passage};
use crate::roads::survey::{Desk, Land, OnRoad, Step};
use crate::roads::{CrossingId, CrossingPlace, Mark, Rules};
use glam::DVec2;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap};

/// Where lines meet, or end.
#[derive(Clone, PartialEq, Debug)]
pub struct Joint {
    pub at: DVec2,
    /// Index of the place that is here.
    pub place: Option<u32>,
    pub pieces: Vec<u32>,
}

/// A line between two joints.
#[derive(Clone, PartialEq, Debug)]
pub struct Piece {
    pub ends: [u32; 2],
    pub line: Vec<DVec2>,
    pub marks: Vec<Mark>,
    /// Too steep for wheels.
    pub hard: bool,
    /// Metres a wagon travels.
    pub length: f64,
    /// Metres of level even road that would take as long.
    pub going: f64,
    pub climb: [f64; 2],
    /// Hours it counts for when a road is chosen, with its crossings.
    pub cost: f64,
}

/// A point on a piece: which, how many metres along it, and where that is.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub piece: u32,
    pub along: f64,
    pub at: DVec2,
}

/// Metres within which two points are the same.
const TOUCH: f64 = 1.0;

#[derive(Clone, Default)]
pub struct Web {
    pub joints: Vec<Joint>,
    /// Pieces by number. A number is not used again when its piece is cut or given up.
    pub pieces: Vec<Option<Piece>>,
    pub crossings: BTreeMap<CrossingId, CrossingPlace>,
    pub next_crossing: u32,
    /// The joint of each place, by index of place.
    pub joint_of: Vec<Option<u32>>,
    /// For each square of the map, the parts of pieces that pass through it.
    squares: HashMap<(i32, i32), Vec<(u32, u32)>>,
}

/// Metres across a square of the index.
const SQUARE: f64 = 1000.0;

fn square(at: DVec2) -> (i32, i32) {
    ((at.x / SQUARE).floor() as i32, (at.y / SQUARE).floor() as i32)
}

/// The squares a segment touches, and perhaps a few beside it.
fn squares(a: DVec2, b: DVec2, wider: f64) -> impl Iterator<Item = (i32, i32)> {
    let (low, high) = (square(a.min(b) - wider), square(a.max(b) + wider));
    (low.0..=high.0).flat_map(move |x| (low.1..=high.1).map(move |z| (x, z)))
}

impl Web {
    pub fn piece(&self, id: u32) -> &Piece {
        self.pieces[id as usize].as_ref().expect("a piece that is still there")
    }

    pub fn take_crossing(&mut self) -> CrossingId {
        self.next_crossing += 1;
        CrossingId(self.next_crossing - 1)
    }

    fn joint(&mut self, at: DVec2, place: Option<u32>) -> u32 {
        self.joints.push(Joint { at, place, pieces: Vec::new() });
        self.joints.len() as u32 - 1
    }

    /// Gives a place its joint, on the road if it stands on one.
    pub fn seat(&mut self, land: &mut Land, place: u32, at: DVec2) -> u32 {
        let joint = match self.nearest(at, TOUCH) {
            Some(spot) => self.cut(land, spot),
            None => self.joint(at, None),
        };
        self.joints[joint as usize].place = Some(place);
        self.joint_of[place as usize] = Some(joint);
        joint
    }

    /// Lists a piece in the squares it passes through.
    pub fn index(&mut self, id: u32) {
        let line = &self.pieces[id as usize].as_ref().expect("a new piece").line;
        for (i, w) in line.windows(2).enumerate() {
            for s in squares(w[0], w[1], 0.0) {
                self.squares.entry(s).or_default().push((id, i as u32));
            }
        }
    }

    /// The segments of pieces near a segment, each once, in order.
    fn near(&self, a: DVec2, b: DVec2, within: f64) -> Vec<(u32, u32)> {
        let mut all: Vec<(u32, u32)> = squares(a, b, within)
            .filter_map(|s| self.squares.get(&s))
            .flatten()
            .copied()
            .filter(|(id, _)| self.pieces[*id as usize].is_some())
            .collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// The nearest point of any road.
    pub fn nearest(&self, at: DVec2, within: f64) -> Option<Spot> {
        let mut best: Option<(f64, u32, u32, DVec2)> = None;
        for (id, i) in self.near(at, at, within) {
            let line = &self.piece(id).line;
            let (a, b) = (line[i as usize], line[i as usize + 1]);
            let way = b - a;
            let t = ((at - a).dot(way) / way.length_squared().max(1e-9)).clamp(0.0, 1.0);
            let on = a + way * t;
            let off = on.distance(at);
            if off <= within && best.is_none_or(|b| off < b.0) {
                best = Some((off, id, i, on));
            }
        }
        best.map(|(_, piece, i, on)| {
            let line = &self.piece(piece).line[..=i as usize];
            Spot { piece, along: length(line) + line[line.len() - 1].distance(on), at: on }
        })
    }

    /// The joint at a point of a road, cutting the road there if there is none.
    fn cut(&mut self, land: &mut Land, spot: Spot) -> u32 {
        let piece = self.piece(spot.piece);
        let [first, last] = piece.ends;
        for end in [first, last] {
            if self.joints[end as usize].at.distance(spot.at) <= TOUCH {
                return end;
            }
        }
        let piece = piece.clone();
        self.remove(land, spot.piece);
        let joint = self.joint(spot.at, None);
        let whole = length(&piece.line);
        for (ends, from, to) in [([first, joint], 0.0, spot.along), ([joint, last], spot.along, whole)] {
            let (mut line, marks) = part(&piece.line, &piece.marks, from, to);
            line[0] = self.joints[ends[0] as usize].at;
            *line.last_mut().expect("a line has points") = self.joints[ends[1] as usize].at;
            self.lay(land, ends, line, marks, Some(piece.hard));
        }
        joint
    }

    /// The joint at a point, on whatever road passes there, or a new one.
    fn joint_at(&mut self, land: &mut Land, at: DVec2) -> u32 {
        match self.nearest(at, TOUCH) {
            Some(spot) => self.cut(land, spot),
            None => self.joint(at, None),
        }
    }

    pub fn remove(&mut self, land: &mut Land, id: u32) {
        let piece = self.pieces[id as usize].take().expect("a piece that is still there");
        for end in piece.ends {
            self.joints[end as usize].pieces.retain(|p| *p != id);
        }
        for (step, _, _) in steps(land, &piece.line) {
            land.survey.unmake(step, id);
        }
    }

    /// Adds a line between two joints, as one piece, or as several where the ground
    /// changes between fit for wheels and not.
    fn lay(&mut self, land: &mut Land, ends: [u32; 2], line: Vec<DVec2>, marks: Vec<Mark>, hard: Option<bool>) {
        let whole = length(&line);
        let mut runs: Vec<(f64, bool)> = Vec::new();
        match hard {
            Some(hard) => runs.push((whole, hard)),
            None => {
                let mut along = 0.0;
                over(land, &line, |far, _, going| {
                    along += far;
                    let hard = going.is_none_or(|g| g.hard);
                    match runs.last_mut() {
                        Some(run) if run.1 == hard => run.0 = along,
                        _ => runs.push((along, hard)),
                    }
                });
            }
        }
        let (mut from, mut start) = (0.0, ends[0]);
        let count = runs.len();
        for (n, (to, hard)) in runs.into_iter().enumerate() {
            let last = n + 1 == count;
            let (mut line, marks) = part(&line, &marks, from, if last { whole } else { to });
            let end = if last {
                ends[1]
            } else {
                let at = line[line.len() - 1];
                self.joint(at, None)
            };
            line[0] = self.joints[start as usize].at;
            *line.last_mut().expect("a line has points") = self.joints[end as usize].at;
            let piece = self.measure(land, [start, end], line, marks, hard);
            let id = self.pieces.len() as u32;
            self.pieces.push(Some(piece));
            self.joints[start as usize].pieces.push(id);
            if end != start {
                self.joints[end as usize].pieces.push(id);
            }
            self.index(id);
            self.mark_steps(land, id);
            (from, start) = (to, end);
        }
    }

    fn measure(&self, land: &mut Land, ends: [u32; 2], line: Vec<DVec2>, marks: Vec<Mark>, hard: bool) -> Piece {
        let mut piece =
            Piece { ends, line: Vec::new(), marks, hard, length: 0.0, going: 0.0, climb: [0.0; 2], cost: 0.0 };
        let most = land.rules.most_winding;
        over(land, &line, |far, (from, to), going| {
            let (winding, drag, cost) = going.map_or((most, 1.0, 0.0), |g| (g.winding, g.drag, g.cost));
            piece.length += far * winding;
            piece.going += far * winding * drag;
            piece.climb[0] += (to - from).max(0.0);
            piece.climb[1] += (from - to).max(0.0);
            piece.cost += cost;
        });
        for mark in &piece.marks {
            piece.cost += self.crossings[&mark.crossing].passage().laying_hours(land.rules);
        }
        piece.line = line;
        piece
    }

    /// Tells the survey which steps a piece runs along, so that later roads can be found
    /// by way of it. Where there is water between the road and the middle of a cell the
    /// road is out of reach of those who come by that cell.
    pub fn mark_steps(&self, land: &mut Land, id: u32) {
        let piece = self.piece(id);
        let whole = length(&piece.line).max(1.0);
        let mut reach: Option<(u32, bool)> = None;
        for (step, along, far) in steps(land, &piece.line) {
            let at = point_at(&piece.line, along);
            let (a, b) = land.survey.ends(step);
            let mut open = |cell: u32| match reach {
                Some((known, open)) if known == cell => open,
                _ => {
                    let middle = land.survey.at(cell);
                    let open = !land.is_wet(cell) && !blocked(land, middle, at);
                    reach = Some((cell, open));
                    open
                }
            };
            if open(a) && open(b) {
                let cost = (piece.cost * far / whole) as f32;
                land.survey.make(step, OnRoad { piece: id, along, cost });
            }
        }
    }

    /// The least of something it takes to go by road from one point to another, if it is
    /// no more than a limit.
    pub fn apart(&self, from: Spot, to: Spot, limit: f64, weigh: impl Fn(&Piece) -> f64) -> Option<f64> {
        let share = |spot: Spot| {
            let piece = self.piece(spot.piece);
            let whole = length(&piece.line).max(1e-9);
            (piece.ends, spot.along / whole, weigh(piece))
        };
        let ((ends, t, all), (goals, u, last)) = (share(from), share(to));
        let mut best = if from.piece == to.piece { (t - u).abs() * all } else { f64::INFINITY };
        let mut dist: HashMap<u32, f64> = HashMap::new();
        let mut heap = BinaryHeap::new();
        for (end, cost) in [(ends[0], t * all), (ends[1], (1.0 - t) * all)] {
            if dist.get(&end).is_none_or(|d| cost < *d) {
                dist.insert(end, cost);
                heap.push(crate::roads::survey::Next { rank: cost, cell: end });
            }
        }
        while let Some(crate::roads::survey::Next { rank, cell: joint }) = heap.pop() {
            if rank >= best || rank > limit {
                break;
            }
            if rank > dist[&joint] {
                continue;
            }
            if joint == goals[0] {
                best = best.min(rank + u * last);
            }
            if joint == goals[1] {
                best = best.min(rank + (1.0 - u) * last);
            }
            for &id in &self.joints[joint as usize].pieces {
                let piece = self.piece(id);
                let next = if piece.ends[0] == joint { piece.ends[1] } else { piece.ends[0] };
                let total = rank + weigh(piece);
                if dist.get(&next).is_none_or(|d| total < *d) {
                    dist.insert(next, total);
                    heap.push(crate::roads::survey::Next { rank: total, cell: next });
                }
            }
        }
        (best <= limit).then_some(best)
    }

    /// Where a place is on the roads; `None` if no road goes to it yet.
    pub fn spot_of(&self, place: u32) -> Option<Spot> {
        let joint = self.joint_of[place as usize]?;
        let at = self.joints[joint as usize].at;
        let &piece = self.joints[joint as usize].pieces.first()?;
        let there = self.piece(piece);
        let along = if there.ends[0] == joint { 0.0 } else { length(&there.line) };
        Some(Spot { piece, along, at })
    }

    /// Makes a road from one place to another along the steps found for it, using the
    /// roads there are where the steps run along them.
    pub fn make_way(&mut self, land: &mut Land, places: [u32; 2], start: u32, found: &[Step]) {
        let parts = parts(self, land, start, found);
        let fixed = |web: &Web, place: u32| {
            let joint = web.joint_of[place as usize].expect("a place on the grid has a joint");
            End::Fixed(web.joints[joint as usize].at)
        };
        // What the new pieces of road hang between: the two places, and the old roads.
        let mut from = (fixed(self, places[0]), self.spot_of(places[0]));
        let mut stops: Vec<Stop> = Vec::new();
        let mut cost = 0.0;
        for part in parts.iter().map(Some).chain([None]) {
            let (to, onward) = match part {
                Some(Part::New { stops: more, cost: hours }) => {
                    stops.extend(more);
                    cost += hours;
                    continue;
                }
                Some(Part::Old { line, first, last, rate, crossings }) => {
                    let end = |far: f64, near: f64| {
                        End::Slide(Slide { line: line.clone(), far, near, rate: *rate, crossings: crossings.clone() })
                    };
                    let spot = self.nearest(point_at(line, *first), TOUCH);
                    ((end(*last, *first), spot), Some((end(*first, *last), point_at(line, *last))))
                }
                None => ((fixed(self, places[1]), self.spot_of(places[1])), None),
            };
            // A bridge is there to be used, whatever else joins its banks.
            let bridge = stops.iter().any(|s| s.bridge.is_some());
            if bridge || !self.joined(land, from.1, to.1, cost) {
                self.connect(land, &from.0, &stops, &to.0);
            }
            stops.clear();
            cost = 0.0;
            if let Some((end, at)) = onward {
                from = (end, self.nearest(at, TOUCH));
            }
        }
        let [a, b] = places.map(|p| self.spot_of(p));
        let whole = match (a, b) {
            (Some(a), Some(b)) => self.apart(a, b, f64::MAX, |p| p.cost).is_some(),
            _ => false,
        };
        if !whole {
            // The old roads did not hang together as the grid had it. Go all the way.
            let mut stops = Vec::new();
            for part in &parts {
                match part {
                    Part::New { stops: more, .. } => stops.extend(more),
                    Part::Old { line, first, last, .. } => {
                        let count = ((last - first).abs() / 1000.0).ceil().max(1.0);
                        stops.extend((0..=count as usize).map(|n| {
                            Stop::at(point_at(line, first + (last - first) * n as f64 / count))
                        }));
                    }
                }
            }
            let ends = places.map(|p| fixed(self, p));
            self.connect(land, &ends[0], &stops, &ends[1]);
        }
    }

    /// Whether the roads there are already do between two points what a new one would.
    fn joined(&self, land: &Land, from: Option<Spot>, to: Option<Spot>, cost: f64) -> bool {
        let (Some(from), Some(to)) = (from, to) else { return false };
        if from.at.distance(to.at) <= TOUCH {
            return true;
        }
        if cost > 0.0 {
            return self.apart(from, to, cost / land.rules.reuse, |p| p.cost).is_some();
        }
        // Two old roads that the grid took to meet. They may only pass near each other.
        let near = from.at.distance(to.at) * 1.5 + 3.0 * land.survey.cell();
        self.apart(from, to, near, |p| length(&p.line)).is_some()
    }

    /// Draws a road between two ends and adds it.
    pub fn connect(&mut self, land: &mut Land, from: &End, stops: &[Stop], to: &End) {
        if let Some(course) = draw(self, land, from, stops, to) {
            let loose = [from, to].map(|e| matches!(e, End::Slide(_)));
            self.add(land, course, loose);
        }
    }

    /// Adds a new line, joining it to every road it touches or crosses. `loose` says
    /// which of its ends lie on roads that it may be cut back to.
    fn add(&mut self, land: &mut Land, course: Course, loose: [bool; 2]) {
        let line = course.line;
        let mut marks = Vec::new();
        for found in course.found {
            let id = found.id.unwrap_or_else(|| self.take_crossing());
            let Passage { kind, shut, hours, toll } = found.passage;
            self.crossings.insert(
                id,
                CrossingPlace {
                    id,
                    at: found.water.at,
                    kind,
                    shut,
                    hours,
                    width: found.water.width,
                    depth: found.water.depth,
                    banks: found.banks,
                    stretch: 0,
                    traffic: 0.0,
                    toll,
                },
            );
            marks.push(Mark { crossing: id, point: found.point as u32 });
        }
        let whole = length(&line);
        let mut meets: Vec<(f64, DVec2)> = Vec::new();
        let mut along = 0.0;
        for w in line.windows(2) {
            let way = w[1] - w[0];
            for (id, i) in self.near(w[0], w[1], TOUCH) {
                let old = &self.piece(id).line;
                let (a, bank) = (old[i as usize], old[i as usize + 1] - old[i as usize]);
                let turn = way.perp_dot(bank);
                let t = (a - w[0]).perp_dot(bank) / turn;
                let u = (a - w[0]).perp_dot(way) / turn;
                if turn != 0.0 && (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
                    meets.push((along + t * way.length(), w[0] + way * t));
                }
                // Two roads on one line of a survey: where the old one starts and stops.
                let whole = way.length();
                for end in [a, a + bank] {
                    let far = (end - w[0]).dot(way) / whole.max(1e-9);
                    let off = (end - w[0]).perp_dot(way).abs() / whole.max(1e-9);
                    if off <= TOUCH && (0.0..=whole).contains(&far) && turn.abs() < 1e-3 * whole * bank.length() {
                        meets.push((along + far, end));
                    }
                }
            }
            along += way.length();
        }
        meets.sort_by(|a, b| a.0.total_cmp(&b.0));
        // A line that crosses back over the road it has just left might as well have left
        // it there.
        let close = 1500.0_f64.min(whole / 3.0);
        let (mut from, mut to) = ((0.0, line[0]), (whole, line[line.len() - 1]));
        if loose[0] && let Some(meet) = meets.iter().rfind(|m| m.0 <= close) {
            from = *meet;
        }
        if loose[1] && let Some(meet) = meets.iter().find(|m| m.0 >= whole - close) {
            to = *meet;
        }
        let mut cuts = vec![from];
        for meet in meets {
            if meet.0 > cuts[cuts.len() - 1].0 + 5.0 && meet.0 < to.0 - 5.0 {
                cuts.push(meet);
            }
        }
        cuts.push(to);
        let joints: Vec<u32> = cuts.iter().map(|c| self.joint_at_or_place(land, c.1)).collect();
        for n in 1..cuts.len() {
            if joints[n - 1] != joints[n] {
                let (from, to) = (cuts[n - 1].0, cuts[n].0);
                let there = |t: f64| self.nearest(point_at(&line, from + (to - from) * t), TOUCH).is_some();
                if [0.23, 0.5, 0.71].into_iter().all(there) {
                    continue;
                }
                let (line, marks) = part(&line, &marks, from, to);
                self.lay(land, [joints[n - 1], joints[n]], line, marks, None);
            }
        }
    }

    /// The same as [`Web::joint_at`], but finds the joint of a place that has no road yet.
    fn joint_at_or_place(&mut self, land: &mut Land, at: DVec2) -> u32 {
        if self.nearest(at, TOUCH).is_none() {
            let bare = self.joint_of.iter().flatten().copied().find(|&j| {
                let joint = &self.joints[j as usize];
                joint.pieces.is_empty() && joint.at.distance(at) <= TOUCH
            });
            if let Some(joint) = bare {
                return joint;
            }
        }
        self.joint_at(land, at)
    }

    /// Turns a crossing into a bridge.
    pub fn bridge_over(&mut self, id: CrossingId, rules: &Rules) {
        let crossing = self.crossings.get_mut(&id).expect("a crossing that is there");
        let before = crossing.passage().laying_hours(rules);
        let Passage { kind, shut, hours, toll } = Passage::bridge(rules);
        (crossing.kind, crossing.shut, crossing.hours, crossing.toll) = (kind, shut, hours, toll);
        let saved = before - crossing.passage().laying_hours(rules);
        for piece in self.pieces.iter_mut().flatten() {
            if piece.marks.iter().any(|m| m.crossing == id) {
                piece.cost -= saved;
            }
        }
    }

    /// The crossing nearest a point that is not a bridge.
    pub fn crossing_near(&self, at: DVec2, within: f64) -> Option<CrossingId> {
        self.crossings
            .values()
            .filter(|c| c.kind != CrossingKind::Bridge && c.at.distance(at) <= within)
            .min_by(|a, b| a.at.distance(at).total_cmp(&b.at.distance(at)))
            .map(|c| c.id)
    }

    /// Makes one piece of two wherever nothing else meets them any more, without the kink
    /// that the road now gone had left.
    pub fn heal(&mut self, land: &mut Land) {
        for i in 0..self.joints.len() {
            let joint = &self.joints[i];
            let &[one, two] = joint.pieces.as_slice() else { continue };
            if joint.place.is_some() || one == two || self.piece(one).hard != self.piece(two).hard {
                continue;
            }
            let at = joint.at;
            let (first, second) = (self.piece(one).clone(), self.piece(two).clone());
            let turned = |piece: &Piece, back: bool| {
                let (mut line, mut marks) = (piece.line.clone(), piece.marks.clone());
                if back {
                    line.reverse();
                    marks.iter_mut().for_each(|m| m.point = line.len() as u32 - 1 - m.point);
                    marks.reverse();
                }
                (line, marks)
            };
            let there = i as u32;
            let (start, back) = if first.ends[1] == there { (first.ends[0], false) } else { (first.ends[1], true) };
            let (end, on) = if second.ends[0] == there { (second.ends[1], false) } else { (second.ends[0], true) };
            let ((mut line, mut marks), (rest, more)) = (turned(&first, back), turned(&second, on));
            let kink = line.len() - 1;
            line.extend(rest.into_iter().skip(1));
            marks.extend(more.into_iter().map(|m| Mark { point: m.point + kink as u32, ..m }));
            // A corner between two of a survey's lines is no kink.
            if land.lines(at).is_none() {
                ease(land, &mut line, &mut marks, kink);
            }
            self.remove(land, one);
            self.remove(land, two);
            self.lay(land, [start, end], line, marks, Some(first.hard));
        }
    }

    /// Drops what no road uses any more and numbers the rest afresh, in the same order.
    /// The survey must be told afterwards where the roads run.
    pub fn close_up(&mut self) {
        let mut number = vec![u32::MAX; self.joints.len()];
        let mut joints = Vec::new();
        for (i, joint) in std::mem::take(&mut self.joints).into_iter().enumerate() {
            if joint.place.is_some() || !joint.pieces.is_empty() {
                number[i] = joints.len() as u32;
                joints.push(Joint { pieces: Vec::new(), ..joint });
            }
        }
        self.joints = joints;
        for joint in self.joint_of.iter_mut().flatten() {
            *joint = number[*joint as usize];
        }
        self.squares.clear();
        let pieces: Vec<Piece> = std::mem::take(&mut self.pieces).into_iter().flatten().collect();
        for (i, mut piece) in pieces.into_iter().enumerate() {
            piece.ends = piece.ends.map(|e| number[e as usize]);
            self.joints[piece.ends[0] as usize].pieces.push(i as u32);
            if piece.ends[1] != piece.ends[0] {
                self.joints[piece.ends[1] as usize].pieces.push(i as u32);
            }
            self.pieces.push(Some(piece));
            self.index(i as u32);
        }
        let used: BTreeSet<CrossingId> =
            self.pieces.iter().flatten().flat_map(|p| p.marks.iter().map(|m| m.crossing)).collect();
        self.crossings.retain(|id, _| used.contains(id));
    }
}

/// A part of a way found over the grid.
enum Part {
    /// Along a road that is there: its line, where the way comes on to it and leaves it,
    /// and hours a metre.
    Old { line: Vec<DVec2>, first: f64, last: f64, rate: f64, crossings: Vec<f64> },
    /// Over new ground.
    New { stops: Vec<Stop>, cost: f64 },
}

/// Takes a way found over the grid apart into old roads and new.
fn parts(web: &Web, land: &mut Land, start: u32, found: &[Step]) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    let mut on: Option<u32> = None;
    let mut cell = start;
    for &step in found {
        let (a, b) = land.survey.ends(step);
        let next = if a == cell { b } else { a };
        if let Some(road) = land.survey.road(step) {
            match parts.last_mut() {
                Some(Part::Old { last, .. }) if on == Some(road.piece) => *last = road.along,
                _ => {
                    let piece = web.piece(road.piece);
                    let along = |point: u32| length(&piece.line[..=point as usize]);
                    parts.push(Part::Old {
                        line: piece.line.clone(),
                        first: road.along,
                        last: road.along,
                        rate: piece.cost / length(&piece.line).max(1.0) * land.rules.reuse,
                        crossings: piece.marks.iter().map(|m| along(m.point)).collect(),
                    });
                    on = Some(road.piece);
                }
            }
        } else {
            on = None;
            if !matches!(parts.last(), Some(Part::New { .. })) {
                parts.push(Part::New { stops: vec![Stop::at(land.survey.at(cell))], cost: 0.0 });
            }
            let hours = land.cost(step);
            let bridge = land.survey.bridges.iter().find(|b| b.step == step).copied();
            let Some(Part::New { stops, cost }) = parts.last_mut() else { unreachable!("it was just added") };
            *cost += hours;
            stops.extend(bridge.map(|b| Stop { at: b.at, bridge: Some(b.id) }));
            stops.push(Stop::at(land.survey.at(next)));
        }
        cell = next;
    }
    parts
}

/// The part of a line between two distances along it, with its marks.
fn part(line: &[DVec2], marks: &[Mark], from: f64, to: f64) -> (Vec<DVec2>, Vec<Mark>) {
    let (mut out, mut kept) = (vec![point_at(line, from)], Vec::new());
    let mut along = 0.0;
    for (i, &at) in line.iter().enumerate() {
        if i > 0 {
            along += line[i - 1].distance(at);
        }
        let marked = marks.iter().find(|m| m.point as usize == i);
        // A mark at the very cut goes with the part before it.
        let inside = along > from + 1e-6 && along < to - 1e-6;
        if inside || (marked.is_some() && along > from + 1e-6 && along <= to + 1e-6) {
            out.push(at);
            if let Some(mark) = marked {
                kept.push(Mark { point: out.len() as u32 - 1, ..*mark });
            }
        }
    }
    let end = point_at(line, to);
    if out.len() < 2 || kept.last().is_none_or(|m| m.point as usize + 1 != out.len()) || out[out.len() - 1] != end {
        out.push(end);
    }
    (out, kept)
}

/// The going along a line, about a cell at a time, whatever its corners.
fn over(
    land: &mut Land,
    line: &[DVec2],
    mut each: impl FnMut(f64, (f64, f64), Option<crate::roads::survey::Going>),
) {
    let whole = length(line);
    let pieces = (whole / land.survey.cell()).round().max(1.0) as usize;
    let mut spots = vec![line[0]];
    let mut along = 0.0;
    for w in line.windows(2) {
        let far = w[0].distance(w[1]);
        while spots.len() < pieces && spots.len() as f64 * whole / pieces as f64 <= along + far {
            let into = spots.len() as f64 * whole / pieces as f64 - along;
            spots.push(w[0].lerp(w[1], if far > 0.0 { into / far } else { 0.0 }));
        }
        along += far;
    }
    spots.push(line[line.len() - 1]);
    let far = whole / (spots.len() - 1) as f64;
    for w in spots.windows(2) {
        // The ground is measured between the ends of the piece and the way along the line.
        land.along(w[0], w[1], |straight, rise, going| {
            let longer = far / w[0].distance(w[1]).max(1.0);
            let going = going.map(|g| crate::roads::survey::Going { cost: g.cost * longer, ..g });
            each(straight * longer, rise, going);
        });
    }
}

/// The grid steps a line runs along: each with the distance along the line half way
/// through it, and how much of the line it stands for.
fn steps(land: &Land, line: &[DVec2]) -> Vec<(Step, f64, f64)> {
    let whole = length(line);
    let count = (whole / (land.survey.cell() * 0.3)).ceil().max(1.0) as usize;
    let mut out = Vec::new();
    let (mut cell, mut since) = (land.survey.cell_at(line[0]), 0.0);
    let (mut w, mut along) = (0, 0.0);
    for n in 1..=count {
        let to = whole * n as f64 / count as f64;
        while w + 2 < line.len() && along + line[w].distance(line[w + 1]) < to {
            along += line[w].distance(line[w + 1]);
            w += 1;
        }
        let far = line[w].distance(line[w + 1]).max(1e-9);
        let next = land.survey.cell_at(line[w].lerp(line[w + 1], ((to - along) / far).clamp(0.0, 1.0)));
        if let (Some(a), Some(b)) = (cell, next)
            && a != b
        {
            if let Some(step) = land.survey.between(a, b) {
                out.push((step, (since + to) / 2.0, to - since));
            }
            since = to;
        }
        cell = next;
    }
    out
}

/// The search over the grid for a way between two places, and the road made along it.
pub fn make_road(web: &mut Web, land: &mut Land, desk: &mut Desk, places: [u32; 2], cells: [u32; 2]) {
    if let Some((_, found)) = land.way(desk, cells[0], cells[1]) {
        web.make_way(land, places, cells[0], &found);
    }
}
