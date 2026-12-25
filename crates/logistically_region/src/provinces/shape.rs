//! Plane geometry for borders and holdings: closed rings of points, the last joining the
//! first, that do not cross themselves.
use glam::DVec2;

/// Pieces smaller than this many square metres are rounding and are thrown away.
pub(crate) const NOTHING: f64 = 1.0;

/// Square metres enclosed, positive when the ring turns from `x` toward `y`.
pub(crate) fn signed_area(ring: &[DVec2]) -> f64 {
    let Some(&base) = ring.first() else { return 0.0 };
    ring.windows(2).map(|p| (p[0] - base).perp_dot(p[1] - base)).sum::<f64>() / 2.0
}

pub(crate) fn area(ring: &[DVec2]) -> f64 {
    signed_area(ring).abs()
}

pub(crate) fn centroid(ring: &[DVec2]) -> DVec2 {
    let Some(&base) = ring.first() else { return DVec2::ZERO };
    let (mut sum, mut all) = (DVec2::ZERO, 0.0);
    for pair in ring.windows(2) {
        let (a, b) = (pair[0] - base, pair[1] - base);
        let turn = a.perp_dot(b);
        sum += (a + b) * turn;
        all += turn;
    }
    if all.abs() < 1e-9 { base } else { base + sum / (3.0 * all) }
}

/// The corners of the box round some points, least and greatest.
pub(crate) fn bounds(points: &[DVec2]) -> (DVec2, DVec2) {
    points.iter().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(low, high), p| (low.min(*p), high.max(*p)))
}

pub(crate) fn boxes_meet(a: (DVec2, DVec2), b: (DVec2, DVec2)) -> bool {
    a.0.x <= b.1.x && b.0.x <= a.1.x && a.0.y <= b.1.y && b.0.y <= a.1.y
}

/// Whether an edge is met by the line running east from a point. The rule at the ends is
/// such that rings sharing an edge never both hold a point near it, nor both leave it out.
fn met_eastward(a: DVec2, b: DVec2, at: DVec2) -> bool {
    if (a.y > at.y) == (b.y > at.y) {
        return false;
    }
    // Always worked out from the lower end, so that both sides of an edge agree.
    let (a, b) = if a.y < b.y { (a, b) } else { (b, a) };
    at.x < a.x + (b.x - a.x) * (at.y - a.y) / (b.y - a.y)
}

pub(crate) fn edges(ring: &[DVec2]) -> impl Iterator<Item = (DVec2, DVec2)> + '_ {
    (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()]))
}

pub(crate) fn contains(ring: &[DVec2], at: DVec2) -> bool {
    edges(ring).filter(|(a, b)| met_eastward(*a, *b, at)).count() % 2 == 1
}

/// The nearest point to a place on the piece of line from `a` to `b`, and how far along it
/// lies, 0 to 1.
pub(crate) fn nearest_on(a: DVec2, b: DVec2, at: DVec2) -> (DVec2, f64) {
    let run = b - a;
    let t = ((at - a).dot(run) / run.length_squared().max(1e-12)).clamp(0.0, 1.0);
    (a + run * t, t)
}

/// Metres from a place to a line of points.
pub(crate) fn distance_to(line: &[DVec2], at: DVec2) -> f64 {
    line.windows(2).map(|p| nearest_on(p[0], p[1], at).0.distance(at)).fold(f64::INFINITY, f64::min)
}

/// Where two pieces of line cross, as shares of the way along each.
pub(crate) fn crossing(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> Option<(f64, f64)> {
    let (r, s) = (b - a, d - c);
    let turn = r.perp_dot(s);
    if turn == 0.0 {
        return None;
    }
    let t = (c - a).perp_dot(s) / turn;
    let u = (c - a).perp_dot(r) / turn;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some((t, u))
}

/// A point well inside a ring, even one whose middle lies outside it.
pub(crate) fn inner_point(ring: &[DVec2]) -> DVec2 {
    let middle = centroid(ring);
    if contains(ring, middle) {
        return middle;
    }
    let (low, high) = bounds(ring);
    let mut best = (0.0, middle);
    for k in 1..8 {
        let y = low.y + (high.y - low.y) * k as f64 / 8.0;
        let mut cuts: Vec<f64> = edges(ring)
            .filter(|(a, b)| (a.y > y) != (b.y > y))
            .map(|(a, b)| a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y))
            .collect();
        cuts.sort_by(f64::total_cmp);
        for pair in cuts.chunks_exact(2) {
            if pair[1] - pair[0] > best.0 {
                best = (pair[1] - pair[0], DVec2::new((pair[0] + pair[1]) / 2.0, y));
            }
        }
    }
    best.1
}

/// A ring without points that repeat the one before.
pub(crate) fn tidy(mut ring: Vec<DVec2>) -> Vec<DVec2> {
    ring.dedup_by(|a, b| a.distance_squared(*b) < 1e-8);
    while ring.len() > 1 && ring[0].distance_squared(ring[ring.len() - 1]) < 1e-8 {
        ring.pop();
    }
    ring
}

/// The part of a ring on the side of a line that `keep` points to. The line passes through
/// `on` at right angles to `keep`.
pub(crate) fn clip(ring: &[DVec2], on: DVec2, keep: DVec2) -> Vec<DVec2> {
    let side = |p: DVec2| (p - on).dot(keep);
    let mut out = Vec::with_capacity(ring.len() + 2);
    for (a, b) in edges(ring) {
        let (sa, sb) = (side(a), side(b));
        if sa >= 0.0 {
            out.push(a);
        }
        if (sa > 0.0 && sb < 0.0) || (sa < 0.0 && sb > 0.0) {
            out.push(a + (b - a) * (sa / (sa - sb)));
        }
    }
    let out = tidy(out);
    if out.len() < 3 { Vec::new() } else { out }
}

/// Unit normals of a convex ring's edges, each pointing out, with a point on the edge.
pub(crate) fn faces(convex: &[DVec2]) -> impl Iterator<Item = (DVec2, DVec2)> + '_ {
    let turn = signed_area(convex).signum();
    edges(convex).filter(|(a, b)| a.distance_squared(*b) > 1e-6).map(move |(a, b)| (a, -(b - a).perp().normalize() * turn))
}

/// What two rings share, the second of them convex.
pub(crate) fn shared(ring: &[DVec2], convex: &[DVec2]) -> Vec<DVec2> {
    let mut left = ring.to_vec();
    for (on, out) in faces(convex) {
        left = clip(&left, on, -out);
        if left.is_empty() {
            break;
        }
    }
    left
}

/// What is left of a ring outside a convex one, in as many pieces as it takes.
pub(crate) fn outside(ring: &[DVec2], convex: &[DVec2]) -> Vec<Vec<DVec2>> {
    if !boxes_meet(bounds(ring), bounds(convex)) || area(&shared(ring, convex)) < NOTHING {
        return vec![ring.to_vec()];
    }
    let mut pieces = Vec::new();
    let mut left = ring.to_vec();
    // The edges that cut off most go first, which makes the fewest pieces.
    let mut faces: Vec<(f64, DVec2, DVec2)> = faces(convex).map(|(on, out)| (area(&clip(ring, on, out)), on, out)).collect();
    faces.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, on, out) in faces {
        let beyond = clip(&left, on, out);
        if area(&beyond) >= NOTHING {
            pieces.push(beyond);
        }
        left = clip(&left, on, -out);
        if left.is_empty() {
            break;
        }
    }
    pieces
}

/// Where on a ring a point of it lies: the edge's number and the share of the way along,
/// added together, and how far off the ring the point is.
fn place_on(ring: &[DVec2], at: DVec2) -> (f64, f64) {
    let mut best = (0.0, f64::INFINITY);
    for (i, (a, b)) in edges(ring).enumerate() {
        let (near, t) = nearest_on(a, b, at);
        let away = near.distance(at);
        if away < best.1 {
            best = ((i as f64 + t) % ring.len() as f64, away);
        }
    }
    best
}

/// Points of a ring met going forward from one place on it to another, the ends left out.
fn walk(ring: &[DVec2], from: f64, to: f64, out: &mut Vec<DVec2>) {
    let n = ring.len();
    let to = if to < from { to + n as f64 } else { to };
    let mut k = from.floor() as usize + 1;
    while (k as f64) < to {
        out.push(ring[k % n]);
        k += 1;
    }
}

/// A ring cut in two along a line that runs inside it from one point of it to another.
/// `None` if the ends are not within `slack` metres of the ring.
pub(crate) fn cut(ring: &[DVec2], line: &[DVec2], slack: f64) -> Option<[Vec<DVec2>; 2]> {
    let (from, off) = place_on(ring, *line.first()?);
    let (to, off_too) = place_on(ring, *line.last()?);
    if off > slack || off_too > slack || from == to {
        return None;
    }
    let mut one = line.to_vec();
    walk(ring, to, from, &mut one);
    let mut two: Vec<DVec2> = line.iter().rev().copied().collect();
    walk(ring, from, to, &mut two);
    Some([tidy(one), tidy(two)])
}

/// A ring cut up by lines that pass through it. A line that ends inside does not cut,
/// unless it ends on one that has cut already.
pub(crate) fn split(ring: Vec<DVec2>, lines: &[Vec<DVec2>]) -> Vec<Vec<DVec2>> {
    const SLACK: f64 = 0.5;
    let mut pieces = vec![ring];
    for line in lines {
        let mut next = Vec::new();
        for piece in pieces {
            next.extend(split_once(piece, line, SLACK));
        }
        pieces = next;
    }
    pieces.retain(|p| area(p) >= NOTHING);
    pieces
}

fn split_once(ring: Vec<DVec2>, line: &[DVec2], slack: f64) -> Vec<Vec<DVec2>> {
    // The runs of the line between one meeting with the ring and the next.
    let on_ring = |p: DVec2| edges(&ring).any(|(a, b)| nearest_on(a, b, p).0.distance(p) < slack);
    let mut runs: Vec<Vec<DVec2>> = Vec::new();
    let mut run: Vec<DVec2> = Vec::new();
    if line.first().is_some_and(|p| on_ring(*p)) {
        run.push(line[0]);
    }
    for pair in line.windows(2) {
        let mut met: Vec<f64> = edges(&ring).filter_map(|(a, b)| crossing(pair[0], pair[1], a, b)).map(|(t, _)| t).collect();
        met.sort_by(f64::total_cmp);
        for t in met {
            let at = pair[0].lerp(pair[1], t);
            if !run.is_empty() {
                run.push(at);
                runs.push(std::mem::take(&mut run));
            }
            run.push(at);
        }
        if !run.is_empty() {
            run.push(pair[1]);
        }
    }
    if run.len() > 1 && on_ring(run[run.len() - 1]) {
        runs.push(run);
    }
    let mut pieces = vec![ring];
    for mut run in runs {
        run.dedup_by(|a, b| a.distance_squared(*b) < 1e-8);
        if run.len() < 2 || run.windows(2).map(|p| p[0].distance(p[1])).sum::<f64>() < slack {
            continue;
        }
        let middle = run[0].lerp(run[1], 0.5);
        let Some(i) = pieces.iter().position(|p| contains(p, middle)) else { continue };
        if let Some([a, b]) = cut(&pieces[i], &run, slack)
            && area(&a) >= NOTHING
            && area(&b) >= NOTHING
        {
            pieces[i] = a;
            pieces.push(b);
        }
    }
    pieces
}

/// A line of points with any loop it makes across itself cut out. With each point comes the
/// number of the point of the old line that its piece was leading to.
pub(crate) fn without_loops(line: &[DVec2]) -> Vec<(DVec2, usize)> {
    let mut out = vec![(line[0], 0)];
    let mut i = 0;
    let mut from = line[0];
    while i + 1 < line.len() {
        let to = line[i + 1];
        let toward = i + 1;
        let again = (i + 2..line.len() - 1).rev().find_map(|j| crossing(from, to, line[j], line[j + 1]).map(|(t, _)| (j, t)));
        match again {
            Some((j, t)) => {
                from = from.lerp(to, t);
                i = j;
            }
            None => {
                from = to;
                i += 1;
            }
        }
        out.push((from, toward));
    }
    out.dedup_by(|a, b| a.0.distance_squared(b.0) < 1e-8);
    out
}

/// A large ring with its edges sorted into rows, to answer quickly about places and lots.
#[derive(Clone, Debug)]
pub(crate) struct Outline {
    pub ring: Vec<DVec2>,
    pub low: DVec2,
    pub high: DVec2,
    row: f64,
    rows: Vec<Vec<u32>>,
}

impl Outline {
    pub fn new(ring: Vec<DVec2>) -> Outline {
        const ROWS: usize = 256;
        let (low, high) = bounds(&ring);
        let row = ((high.y - low.y) / ROWS as f64).max(1e-6);
        let mut rows = vec![Vec::new(); ROWS];
        for (i, (a, b)) in edges(&ring).enumerate() {
            let index = |y: f64| (((y - low.y) / row) as usize).min(ROWS - 1);
            for held in &mut rows[index(a.y.min(b.y))..=index(a.y.max(b.y))] {
                held.push(i as u32);
            }
        }
        Outline { ring, low, high, row, rows }
    }

    fn edge(&self, i: u32) -> (DVec2, DVec2) {
        (self.ring[i as usize], self.ring[(i as usize + 1) % self.ring.len()])
    }

    pub fn contains(&self, at: DVec2) -> bool {
        if at.y < self.low.y || at.y > self.high.y {
            return false;
        }
        let row = (((at.y - self.low.y) / self.row) as usize).min(self.rows.len() - 1);
        self.rows[row].iter().map(|i| self.edge(*i)).filter(|(a, b)| met_eastward(*a, *b, at)).count() % 2 == 1
    }

    /// The runs of the ring that come into a box.
    pub fn runs_in(&self, low: DVec2, high: DVec2) -> Vec<Vec<DVec2>> {
        if !boxes_meet((low, high), (self.low, self.high)) {
            return Vec::new();
        }
        let index = |y: f64| ((((y - self.low.y) / self.row).max(0.0)) as usize).min(self.rows.len() - 1);
        let mut found: Vec<u32> = Vec::new();
        for row in &self.rows[index(low.y)..=index(high.y)] {
            for &i in row {
                let (a, b) = self.edge(i);
                if boxes_meet((a.min(b), a.max(b)), (low, high)) {
                    found.push(i);
                }
            }
        }
        found.sort_unstable();
        found.dedup();
        let mut runs: Vec<(u32, u32)> = Vec::new();
        for i in found {
            match runs.last_mut() {
                Some(run) if run.1 + 1 == i => run.1 = i,
                _ => runs.push((i, i)),
            }
        }
        // A run over the ring's own start is one run and not two.
        let last = self.ring.len() as u32 - 1;
        if runs.len() > 1 && runs[0].0 == 0 && runs[runs.len() - 1].1 == last {
            let (from, _) = runs.pop().expect("there are two at least");
            runs[0].0 = from;
        }
        runs.into_iter()
            .map(|(from, to)| {
                let count = if to >= from { to - from } else { to + last + 1 - from } + 2;
                (0..count).map(|k| self.ring[((from + k) % (last + 1)) as usize]).collect()
            })
            .collect()
    }

    /// The parts of a small ring that lie inside this one.
    pub fn inside(&self, lot: Vec<DVec2>) -> Vec<Vec<DVec2>> {
        let (low, high) = bounds(&lot);
        let runs = self.runs_in(low, high);
        if runs.is_empty() {
            return if self.contains(lot[0]) { vec![lot] } else { Vec::new() };
        }
        let mut pieces = split(lot, &runs);
        pieces.retain(|p| self.contains(inner_point(p)));
        pieces
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(size: f64) -> Vec<DVec2> {
        vec![DVec2::ZERO, DVec2::new(size, 0.0), DVec2::new(size, size), DVec2::new(0.0, size)]
    }

    #[test]
    fn what_is_shared_and_what_is_outside_make_up_the_whole() {
        let lot = square(100.0);
        let other: Vec<DVec2> = square(80.0).iter().map(|p| *p * 0.9 + DVec2::new(50.0, 10.0)).collect();
        let pieces = outside(&lot, &other);
        let sum: f64 = pieces.iter().map(|p| area(p)).sum::<f64>() + area(&shared(&lot, &other));
        assert!((sum - 10_000.0).abs() < 1e-6);
        assert_eq!(pieces.len(), 3);
    }

    #[test]
    fn a_ring_is_cut_by_a_bent_line_into_two_that_make_it_up() {
        let line = [DVec2::new(3.0, 0.0), DVec2::new(4.0, 5.0), DVec2::new(10.0, 6.0)];
        let [a, b] = cut(&square(10.0), &line, 1e-9).unwrap();
        assert!((area(&a) + area(&b) - 100.0).abs() < 1e-9);
        assert!(contains(&a, DVec2::new(8.0, 2.0)) != contains(&b, DVec2::new(8.0, 2.0)));
    }

    #[test]
    fn a_line_through_twice_makes_three_pieces_and_one_that_stops_inside_none() {
        let line = vec![DVec2::new(-5.0, 2.0), DVec2::new(15.0, 2.0), DVec2::new(15.0, 7.0), DVec2::new(-5.0, 7.0)];
        let pieces = split(square(10.0), &[line]);
        assert_eq!(pieces.len(), 3);
        assert!((pieces.iter().map(|p| area(p)).sum::<f64>() - 100.0).abs() < 1e-9);
        assert_eq!(split(square(10.0), &[vec![DVec2::new(-5.0, 2.0), DVec2::new(5.0, 2.0)]]).len(), 1);
    }

    #[test]
    fn an_outline_agrees_with_its_ring() {
        let ring: Vec<DVec2> = (0..60).map(|k| DVec2::from_angle(k as f64 * 0.104) * (50.0 + 20.0 * (k % 7) as f64)).collect();
        let outline = Outline::new(ring.clone());
        for k in 0..4000 {
            let at = DVec2::new((k * 37 % 400) as f64 - 200.0, (k * 91 % 391) as f64 - 195.0) + 0.123;
            assert_eq!(outline.contains(at), contains(&ring, at));
        }
    }

    #[test]
    fn a_line_that_crosses_itself_loses_the_loop() {
        let line = [DVec2::ZERO, DVec2::new(10.0, 0.0), DVec2::new(10.0, 5.0), DVec2::new(5.0, 5.0), DVec2::new(5.0, -5.0)];
        let points: Vec<DVec2> = without_loops(&line).iter().map(|p| p.0).collect();
        assert_eq!(points, vec![DVec2::ZERO, DVec2::new(5.0, 0.0), DVec2::new(5.0, -5.0)]);
    }
}
