//! A survey party at work on the picture of a country nobody has charted yet: something to
//! watch while its rivers, towns and provinces are found, which takes a minute or more
//! (`launcher.rs`).
//!
//! The party measures a baseline with the chain and carries a net of triangles out from
//! it, a station at a time: the observer sets the instrument up at one end of a side that
//! is known, the flagman plants a signal at the point to be fixed, and the sight is taken.
//! Stations are on high ground, as they would be. None of it is the work really being
//! done, nor says how far that has got: when the net is whole it is rubbed out and begun
//! again.
//!
//! A [`Party`] is worked out once for a country, with a time for every movement, so that
//! the picture is a function of the seconds gone by. An [`Easel`] keeps what no longer
//! changes from one frame to the next.
use super::{INK, country::fill, portrait};
use crate::diagram::Canvas;
use bevy::{
    asset::RenderAssetUsages,
    math::DVec2,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use logistically_core::Rng;
use std::{collections::HashSet, sync::Arc, time::Instant};

// ---- How it goes, and what it looks like ------------------------------------------------

/// Stations are at least this far apart, as a share of the picture's side.
const APART: f32 = 0.15;
/// Heights are looked at this many points of the relief apart, and no nearer the sides of
/// the picture than this share of it, nor its top than this: a figure stands above its
/// station. A station has land this many points every way from it, or it would seem to be
/// at sea.
const EVERY: usize = 4;
const MARGIN: f32 = 0.04;
const HEADROOM: f32 = 0.095;
const ASHORE: usize = 2;
/// A side this many times longer than stations are apart is left out of the net: it would
/// cross a sea.
const LONGEST: f32 = 2.3;
/// Shares of the picture's side walked in a second, and chained.
const WALK: f32 = 0.3;
const CHAIN: f32 = 0.16;
/// Seconds a sight takes, the share of them the line takes to reach the signal, and the
/// seconds between one sight and setting out for the next.
const SIGHT: f32 = 0.6;
const REACH: f32 = 0.65;
const PAUSE: f32 = 0.12;
/// Seconds a triangle just closed stays bright, the whole net is left to be looked at, and
/// it takes to fade.
const FLASH: f32 = 0.5;
const HELD: f32 = 1.5;
const FADE: f32 = 1.2;
/// How far the ground of a closed triangle is brought toward paper, and of one just closed.
const TINT: f32 = 0.08;
const BRIGHT: f32 = 0.30;
/// Strides in a second, as an angle, and how far a foot swings, in points.
const STRIDE: f32 = 16.0;
const SWING: f32 = 2.6;
/// Points of pale edge round a figure, to keep it apart from the ground, and how many
/// times larger the figures are than the points they are drawn in.
const EDGE: f32 = 1.1;
const LARGER: f32 = 1.3;

const PAPER: [f32; 3] = [1.0, 0.97, 0.90];
const SIGHTED: [f32; 3] = [1.0, 0.85, 0.2];
const BRASS: [f32; 3] = [0.93, 0.72, 0.25];
const WOOD: [f32; 3] = [0.62, 0.42, 0.22];
const FLAG: [f32; 3] = [0.85, 0.10, 0.08];

// ---- The plan ---------------------------------------------------------------------------

/// One side of the net being measured.
#[derive(Clone, Copy, Debug)]
struct Leg {
    /// The stations at its ends: the observer's, and the signal's.
    from: usize,
    to: usize,
    /// Where the observer and the flagman come from, in pixels.
    observer: Vec2,
    flagman: Vec2,
    /// The seconds at which they set out, are in place, and have the side measured.
    begins: f32,
    ready: f32,
    ends: f32,
    /// Measured along the ground with the chain, not sighted: a baseline.
    chained: bool,
}

/// Something that stays as it is once it has happened.
#[derive(Clone, Copy, Debug)]
enum Settled {
    Side(usize),
    Triangle(usize),
}

/// A survey party and all it will do on one country's picture.
pub struct Party {
    /// Pixels along a side of the picture, and to a point of the interface.
    side: usize,
    scale: f32,
    /// The relief it works over.
    ground: Vec<u8>,
    /// Where each station is, in pixels.
    stations: Vec<Vec2>,
    legs: Vec<Leg>,
    /// The triangles of the net, and the second each is closed.
    triangles: Vec<([usize; 3], f32)>,
    /// What settles and when, in that order.
    settles: Vec<(f32, Settled)>,
    /// Seconds from the first movement to the last.
    round: f32,
}

/// The part of a picture that will not change again before the net is rubbed out.
#[derive(Default)]
pub struct Easel {
    picture: Vec<u8>,
    /// How many things have settled into it, and in which round.
    settled: usize,
    round: u32,
}

impl Party {
    /// The party for a country, from the height of every point of a square picture of its
    /// relief, to be shown so many points across.
    pub fn of(heights: &[f32], relief: &[u8], points: f32) -> Party {
        let ground = portrait::enlarged(relief);
        let (side, scale) = (ground.width, ground.width as f32 / points);
        let stations: Vec<Vec2> = stations(heights).into_iter().map(|at| at * side as f32).collect();
        let (legs, triangles, round) = plan(&stations, side as f32);
        let sides = legs.iter().enumerate().map(|(i, leg)| (leg.ends, Settled::Side(i)));
        let closed = triangles.iter().enumerate().map(|(i, (_, closed))| (closed + FLASH, Settled::Triangle(i)));
        let mut settles: Vec<(f32, Settled)> = sides.chain(closed).collect();
        settles.sort_by(|a, b| a.0.total_cmp(&b.0));
        Party { side, scale, ground: ground.pixels, stations, legs, triangles, settles, round }
    }

    /// A party with nothing to do, for a country that has no map.
    pub fn idle() -> Party {
        Party::of(&[], &[], 1.0)
    }

    /// Whether there is anything for it to do: a country all sea has no stations.
    pub fn has_work(&self) -> bool {
        !self.legs.is_empty()
    }

    /// The picture so many seconds after the party set out, as sRGB with alpha.
    pub fn paint(&self, seconds: f32, easel: &mut Easel) -> Vec<u8> {
        if !self.has_work() {
            return self.ground.clone();
        }
        let whole = self.round + HELD + FADE;
        let round = (seconds.max(0.0) / whole) as u32;
        let now = seconds.max(0.0) - round as f32 * whole;
        let due = self.settles.partition_point(|(at, _)| *at <= now);
        if easel.picture.len() != self.ground.len() || easel.round != round || easel.settled > due {
            *easel = Easel { picture: self.ground.clone(), settled: 0, round };
        }
        let mut canvas =
            Canvas { width: self.side, height: self.side, pixels: std::mem::take(&mut easel.picture), scale: self.scale };
        for (_, settled) in &self.settles[easel.settled..due] {
            match settled {
                Settled::Side(leg) => self.side(&mut canvas, &self.legs[*leg]),
                Settled::Triangle(triangle) => self.tint(&mut canvas, &self.triangles[*triangle].0, TINT),
            }
        }
        easel.settled = due;
        easel.picture.clone_from(&canvas.pixels);

        // What is still changing: triangles just closed, and the side in hand.
        for (triangle, closed) in &self.triangles {
            if (*closed..closed + FLASH).contains(&now) {
                self.tint(&mut canvas, triangle, BRIGHT + (TINT - BRIGHT) * (now - closed) / FLASH);
                for side in sides(triangle) {
                    let measured = self.legs.iter().find(|leg| (leg.from.min(leg.to), leg.from.max(leg.to)) == side);
                    measured.into_iter().for_each(|leg| self.side(&mut canvas, leg));
                }
            }
        }
        if let Some(leg) = self.legs.iter().rev().find(|leg| leg.begins <= now) {
            self.at_work(&mut canvas, leg, now);
        }
        let faded = (now - self.round - HELD) / FADE;
        if faded > 0.0 {
            for (pixel, ground) in canvas.pixels.iter_mut().zip(&self.ground) {
                *pixel = f32::from(*pixel).lerp(f32::from(*ground), faded.min(1.0)).round() as u8;
            }
        }
        canvas.pixels
    }

    /// A side that has been measured, with the stations at its ends.
    fn side(&self, canvas: &mut Canvas, leg: &Leg) {
        let ends = [self.stations[leg.from], self.stations[leg.to]];
        line(canvas, &ends, leg.chained);
        ends.into_iter().for_each(|at| mark(canvas, at));
    }

    fn tint(&self, canvas: &mut Canvas, triangle: &[usize; 3], strength: f32) {
        fill(canvas, &[triangle.map(|v| self.stations[v]).to_vec()], PAPER, strength);
    }

    /// The two of the party as they are at a moment of a leg, or after it.
    fn at_work(&self, canvas: &mut Canvas, leg: &Leg, now: f32) {
        let (from, to) = (self.stations[leg.from], self.stations[leg.to]);
        let signal = if leg.chained { from } else { to };
        let stride = now * STRIDE;
        let mut strokes = Strokes::default();
        if now < leg.ready {
            // On their way, each as far as they have to go.
            let gone = (now - leg.begins) * WALK * self.side as f32;
            let other = if leg.chained { to } else { from };
            for (was, goes, faces, carries) in
                [(leg.flagman, signal, other, Carries::Flag), (leg.observer, from, to, Carries::Instrument)]
            {
                let far = was.distance(goes);
                if far <= gone {
                    standing(&mut strokes, goes, faces - goes, carries, now, canvas.scale);
                } else {
                    walking(&mut strokes, was.lerp(goes, gone / far), goes.x - was.x, carries, stride, canvas.scale);
                }
            }
        } else if leg.chained {
            // The chain is carried out from the signal, along the ground.
            let along = ((now - leg.ready) / (leg.ends - leg.ready)).clamp(0.0, 1.0);
            let head = from.lerp(to, along);
            line(canvas, &[from, head], true);
            standing(&mut strokes, from, to - from, Carries::Flag, now, canvas.scale);
            if along < 1.0 {
                walking(&mut strokes, head, to.x - from.x, Carries::Instrument, stride, canvas.scale);
            } else {
                standing(&mut strokes, to, from - to, Carries::Instrument, now, canvas.scale);
            }
        } else {
            if now < leg.ends {
                let reach = ((now - leg.ready) / (SIGHT * REACH)).clamp(0.0, 1.0);
                let sight = [from, from.lerp(to, reach)];
                canvas.path(&sight, 3.2 * canvas.scale, INK, Some((5.0, 4.0)));
                canvas.path(&sight, 1.5 * canvas.scale, SIGHTED, Some((5.0, 4.0)));
            }
            standing(&mut strokes, to, from - to, Carries::Flag, now, canvas.scale);
            standing(&mut strokes, from, to - from, Carries::Instrument, now, canvas.scale);
        }
        strokes.paint(canvas);
    }
}

/// Where the stations of a survey go, as shares of the picture's side: on land, the
/// highest ground first, and none near another.
fn stations(heights: &[f32]) -> Vec<Vec2> {
    let side = heights.len().isqrt();
    let mut land: Vec<(f32, Vec2)> = Vec::new();
    for row in (0..side).step_by(EVERY) {
        for col in (0..side).step_by(EVERY) {
            let at = Vec2::new(col as f32 + 0.5, row as f32 + 0.5) / side as f32;
            let within = at.x > MARGIN && at.x < 1.0 - MARGIN && at.y > HEADROOM && at.y < 1.0 - MARGIN;
            let ashore = || {
                let round = |middle: usize| middle.saturating_sub(ASHORE)..(middle + ASHORE + 1).min(side);
                round(row).all(|row| round(col).all(|col| heights[row * side + col] > 0.0))
            };
            if within && ashore() {
                land.push((heights[row * side + col], at));
            }
        }
    }
    land.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut rng = Rng::new(0x7472_6967);
    let mut stations: Vec<Vec2> = Vec::new();
    for (_, at) in land {
        if stations.iter().all(|other| other.distance(at) >= APART) {
            // A little off the rows they were found in: points in lines and rings have no
            // one net of triangles between them.
            let nudge = Vec2::new(rng.range(-1.0, 1.0) as f32, rng.range(-1.0, 1.0) as f32);
            stations.push(at + nudge * 0.3 / side as f32);
        }
    }
    stations
}

/// The triangles between points, none with another point inside the circle through its
/// corners (Bowyer and Watson's way).
fn triangles(points: &[DVec2]) -> Vec<[usize; 3]> {
    let count = points.len();
    // Three points far outside them all, and whatever is joined to them taken away at the end.
    let mut all = points.to_vec();
    all.extend([DVec2::new(-20.0, -20.0), DVec2::new(40.0, -20.0), DVec2::new(0.5, 40.0)]);
    let mut net = vec![[count, count + 1, count + 2]];
    for (i, point) in points.iter().enumerate() {
        let (broken, kept): (Vec<[usize; 3]>, Vec<[usize; 3]>) =
            net.into_iter().partition(|triangle| ringed(&all, triangle, *point));
        net = kept;
        for (n, triangle) in broken.iter().enumerate() {
            for side in sides(triangle) {
                // A side no other broken triangle has is on the rim of the hole they leave.
                if broken.iter().enumerate().all(|(m, other)| m == n || !sides(other).contains(&side)) {
                    net.push([side.0, side.1, i]);
                }
            }
        }
    }
    net.retain(|triangle| triangle.iter().all(|corner| *corner < count));
    net
}

/// The sides of a triangle, each with its lower end first.
fn sides(triangle: &[usize; 3]) -> [(usize, usize); 3] {
    let [a, b, c] = *triangle;
    [(a, b), (b, c), (c, a)].map(|(a, b)| (a.min(b), a.max(b)))
}

/// Whether a point is inside the circle through a triangle's corners.
fn ringed(points: &[DVec2], triangle: &[usize; 3], point: DVec2) -> bool {
    let [a, b, c] = triangle.map(|corner| points[corner]);
    let twice = 2.0 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y));
    if twice.abs() < 1e-12 {
        return false;
    }
    let (la, lb, lc) = (a.length_squared(), b.length_squared(), c.length_squared());
    let centre = DVec2::new(
        la * (b.y - c.y) + lb * (c.y - a.y) + lc * (a.y - b.y),
        la * (c.x - b.x) + lb * (a.x - c.x) + lc * (b.x - a.x),
    ) / twice;
    centre.distance_squared(point) < centre.distance_squared(a)
}

/// The order the net is measured in: its legs, its triangles with the second each is
/// closed, and the seconds it all takes. Stations are in pixels of a picture so many along
/// a side.
fn plan(stations: &[Vec2], side: f32) -> (Vec<Leg>, Vec<([usize; 3], f32)>, f32) {
    let shares: Vec<DVec2> = stations.iter().map(|at| (*at / side).as_dvec2()).collect();
    let far = |a: usize, b: usize| stations[a].distance(stations[b]);
    let reached = |triangle: &[usize; 3]| sides(triangle).iter().all(|(a, b)| far(*a, *b) <= LONGEST * APART * side);
    let mut left: Vec<[usize; 3]> = triangles(&shares).into_iter().filter(reached).collect();
    let mut known: HashSet<(usize, usize)> = HashSet::new();
    let mut fixed = vec![false; stations.len()];
    // The stations the observer and the flagman stand at.
    let mut stood: Option<(usize, usize)> = None;
    let (mut legs, mut closed, mut clock) = (Vec::new(), Vec::new(), 0.0);
    loop {
        let near = stood.map_or(Vec2::splat(side / 2.0), |(observer, _)| stations[observer]);
        // One that shares a side with the net if any does, and of those the nearest.
        let rank = |triangle: &[usize; 3]| {
            let middle = triangle.iter().map(|corner| stations[*corner]).sum::<Vec2>() / 3.0;
            (!sides(triangle).iter().any(|side| known.contains(side)), middle.distance(near))
        };
        let next = (0..left.len()).min_by(|a, b| {
            let (a, b) = (rank(&left[*a]), rank(&left[*b]));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        });
        let Some(next) = next else { break };
        let triangle = left.swap_remove(next);
        let mut unknown: Vec<(usize, usize)> = sides(&triangle).into_iter().filter(|side| !known.contains(side)).collect();
        let mut last = clock;
        while !unknown.is_empty() {
            // Either way along each side that has a fixed station to be sighted from, and
            // of those the one the party has least far to walk to.
            let walk = |from: usize, to: usize| stood.map_or(0.0, |(observer, flagman)| far(observer, from).max(far(flagman, to)));
            let ways = unknown.iter().enumerate().flat_map(|(i, (a, b))| [(i, *a, *b), (i, *b, *a)]);
            let best = ways.filter(|(_, from, _)| fixed[*from]).min_by(|a, b| walk(a.1, a.2).total_cmp(&walk(b.1, b.2)));
            // With nothing here fixed yet, a baseline is measured.
            let (i, from, to) = best.unwrap_or((0, unknown[0].0, unknown[0].1));
            let chained = best.is_none();
            unknown.swap_remove(i);
            let signal = if chained { from } else { to };
            let (observer, flagman) = stood.unwrap_or((from, signal));
            let ready = clock + far(observer, from).max(far(flagman, signal)) / (WALK * side);
            let ends = ready + if chained { far(from, to) / (CHAIN * side) } else { SIGHT };
            legs.push(Leg { from, to, observer: stations[observer], flagman: stations[flagman], begins: clock, ready, ends, chained });
            stood = Some(if chained { (to, from) } else { (from, to) });
            (fixed[from], fixed[to]) = (true, true);
            known.insert((from.min(to), from.max(to)));
            (last, clock) = (ends, ends + PAUSE);
        }
        closed.push((triangle, last));
    }
    (legs, closed, clock)
}

// ---- What is painted --------------------------------------------------------------------

/// A side of the net: pale with a dark edge, and a baseline broader and yellow.
fn line(canvas: &mut Canvas, points: &[Vec2], chained: bool) {
    let (edge, middle, colour) = if chained { (5.0, 2.6, SIGHTED) } else { (3.2, 1.5, PAPER) };
    canvas.path(points, edge * canvas.scale, INK, None);
    canvas.path(points, middle * canvas.scale, colour, None);
}

/// A station, as a map marks one: a triangle with a dot in it.
fn mark(canvas: &mut Canvas, at: Vec2) {
    let out = 5.0 * canvas.scale;
    let ring = [0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0].map(|turn| at + Vec2::from_angle((turn - 0.25) * std::f32::consts::TAU) * out);
    canvas.path(&ring, 2.6 * canvas.scale, INK, None);
    fill(canvas, &[ring[..3].to_vec()], PAPER, 1.0);
    canvas.path(&[at - Vec2::X * 0.01, at + Vec2::X * 0.01], 2.0 * canvas.scale, INK, None);
}

/// Lines of the figures, in pixels, each with its width in points and its colour. They
/// are painted together, with a pale edge round the lot.
#[derive(Default)]
struct Strokes(Vec<(Vec<Vec2>, f32, [f32; 3])>);

impl Strokes {
    fn add(&mut self, points: &[Vec2], width: f32, colour: [f32; 3]) {
        self.0.push((points.to_vec(), width, colour));
    }

    fn dot(&mut self, at: Vec2, width: f32, colour: [f32; 3]) {
        self.add(&[at - Vec2::X * 0.01, at + Vec2::X * 0.01], width, colour);
    }

    fn paint(&self, canvas: &mut Canvas) {
        for (points, width, _) in &self.0 {
            canvas.path(points, (width * LARGER + 2.0 * EDGE) * canvas.scale, PAPER, None);
        }
        for (points, width, colour) in &self.0 {
            canvas.path(points, width * LARGER * canvas.scale, *colour, None);
        }
    }
}

/// What one of the party has with them.
#[derive(Clone, Copy, PartialEq)]
enum Carries {
    /// The instrument on its three legs.
    Instrument,
    /// The pole with a flag on it that is sighted on.
    Flag,
}

/// Points on a figure: so many points of the interface ahead of where it stands and above
/// the ground, whichever way it faces.
struct Stance {
    feet: Vec2,
    /// One if it faces east, less one if west.
    face: f32,
    scale: f32,
}

impl Stance {
    fn of(feet: Vec2, toward: f32, scale: f32) -> Stance {
        Stance { feet, face: if toward < 0.0 { -1.0 } else { 1.0 }, scale: scale * LARGER }
    }

    fn at(&self, ahead: f32, up: f32) -> Vec2 {
        self.feet + Vec2::new(ahead * self.face, -up) * self.scale
    }
}

/// A figure in a tall hat, leaning so far forward, with its feet so far apart in their
/// stride. Gives back where its shoulder is.
fn person(strokes: &mut Strokes, stance: &Stance, lean: f32, swing: f32) -> Vec2 {
    let (hip, shoulder) = (stance.at(0.0, 6.5), stance.at(lean, 12.0));
    strokes.add(&[hip, stance.at(1.2 + swing, 0.0)], 1.5, INK);
    strokes.add(&[hip, stance.at(-1.2 - swing, 0.0)], 1.5, INK);
    strokes.add(&[hip, shoulder], 2.4, INK);
    strokes.dot(stance.at(lean * 1.3, 14.6), 3.4, INK);
    strokes.add(&[stance.at(lean * 1.3 - 2.3, 16.0), stance.at(lean * 1.3 + 2.3, 16.0)], 1.0, INK);
    strokes.add(&[stance.at(lean * 1.3, 16.6), stance.at(lean * 1.3, 18.4)], 3.0, INK);
    shoulder
}

/// The flag on a pole, flying back from its top.
fn pennant(strokes: &mut Strokes, top: Vec2, back: f32, now: f32, scale: f32) {
    let (flutter, scale) = ((now * 9.0).sin() * 0.8, scale * LARGER);
    strokes.add(&[top + Vec2::new(back * 1.2, 1.6) * scale, top + Vec2::new(back * 6.0, 2.2 + flutter) * scale], 3.2, FLAG);
}

/// One of the party at a station, turned toward the other end of the side: the observer
/// at the instrument, or the flagman holding the pole upright.
fn standing(strokes: &mut Strokes, station: Vec2, toward: Vec2, carries: Carries, now: f32, scale: f32) {
    let post = Stance::of(station, toward.x, scale);
    match carries {
        Carries::Instrument => {
            let aim = toward.normalize_or(Vec2::X) * 3.8 * post.scale;
            let head = post.at(0.0, 11.0);
            let shoulder = person(strokes, &Stance { feet: post.at(-6.0, -0.6), ..post }, 1.2, 0.0);
            strokes.add(&[shoulder, head - aim], 1.4, INK);
            for (ahead, up) in [(-3.6, 0.0), (0.5, -0.8), (3.6, 0.0)] {
                strokes.add(&[head, post.at(ahead, up)], 1.2, WOOD);
            }
            strokes.add(&[head - aim, head + aim], 1.8, BRASS);
            strokes.dot(head, 3.2, BRASS);
        }
        Carries::Flag => {
            let top = post.at(0.0, 21.0);
            let shoulder = person(strokes, &Stance { feet: post.at(-4.4, -0.6), ..post }, 0.0, 0.0);
            strokes.add(&[shoulder, post.at(0.0, 10.0)], 1.4, INK);
            strokes.add(&[station, top], 1.3, INK);
            pennant(strokes, top, 1.0, now, scale);
        }
    }
}

/// One of the party on the way to a station to the east or the west, with what they carry
/// over the shoulder.
fn walking(strokes: &mut Strokes, feet: Vec2, toward: f32, carries: Carries, stride: f32, scale: f32) {
    let stance = Stance::of(feet - Vec2::Y * stride.sin().abs() * 0.6 * scale * LARGER, toward, scale);
    let shoulder = person(strokes, &stance, 0.8, stride.sin() * SWING);
    let hand = stance.at(3.0, 9.5);
    strokes.add(&[shoulder, hand], 1.4, INK);
    match carries {
        Carries::Instrument => {
            // Folded, its head behind and above.
            let head = stance.at(-5.0, 19.0);
            strokes.add(&[hand, head], 1.8, WOOD);
            strokes.dot(head, 3.2, BRASS);
        }
        Carries::Flag => {
            let top = stance.at(4.6, 25.0);
            strokes.add(&[stance.at(2.6, 5.0), top], 1.3, INK);
            pennant(strokes, top, -stance.face, stride / STRIDE, scale);
        }
    }
}

// ---- On the page ------------------------------------------------------------------------

/// A party, and when it set out: what a page needs to show it at work.
#[derive(Clone)]
pub struct Outing {
    pub party: Arc<Party>,
    pub since: Instant,
}

impl PartialEq for Outing {
    fn eq(&self, other: &Outing) -> bool {
        Arc::ptr_eq(&self.party, &other.party) && self.since == other.since
    }
}

impl std::fmt::Debug for Outing {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "a party of {} stations, out since {:?}", self.party.stations.len(), self.since)
    }
}

/// On a picture that a party is at work on: [`work`] paints it afresh every frame.
#[derive(Component)]
pub struct AtWork {
    outing: Outing,
    easel: Easel,
    begun: bool,
}

impl AtWork {
    pub fn new(outing: Outing) -> AtWork {
        AtWork { outing, easel: Easel::default(), begun: false }
    }
}

/// Paints every party as it is now.
pub fn work(mut images: ResMut<Assets<Image>>, mut pictures: Query<(&mut AtWork, &mut ImageNode)>) {
    for (mut at_work, mut picture) in &mut pictures {
        let at_work = &mut *at_work;
        let party = &at_work.outing.party;
        let pixels = party.paint(at_work.outing.since.elapsed().as_secs_f32(), &mut at_work.easel);
        let fresh = Image::new(
            Extent3d { width: party.side as u32, height: party.side as u32, depth_or_array_layers: 1 },
            TextureDimension::D2,
            pixels,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
        );
        if !std::mem::replace(&mut at_work.begun, true) {
            picture.image = images.add(fresh);
        } else if let Some(mut old) = images.get_mut(&picture.image) {
            *old = fresh;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMALL: usize = 64;

    /// An island that rises to its middle, with sea all round, and a grey picture of it.
    fn island() -> (Vec<f32>, Vec<u8>) {
        let height = |i: usize| {
            let at = Vec2::new((i % SMALL) as f32, (i / SMALL) as f32) / SMALL as f32;
            300.0 - 800.0 * at.distance(Vec2::splat(0.5))
        };
        ((0..SMALL * SMALL).map(height).collect(), [90, 100, 80, 255].repeat(SMALL * SMALL))
    }

    fn party() -> Party {
        let (heights, relief) = island();
        Party::of(&heights, &relief, 64.0)
    }

    #[test]
    fn stations_are_on_land_and_keep_apart() {
        let (heights, _) = island();
        let stations = stations(&heights);
        assert!(stations.len() >= 6, "{}", stations.len());
        for (i, at) in stations.iter().enumerate() {
            let point = (at.y * SMALL as f32) as usize * SMALL + (at.x * SMALL as f32) as usize;
            assert!(heights[point] > 0.0, "{at} is at sea");
            assert!(stations[..i].iter().all(|other| other.distance(*at) > APART - 0.02), "{at} is too near another");
        }
        // The highest ground of all is the first to have one.
        assert!(stations[0].distance(Vec2::splat(0.5)) < 0.05, "{}", stations[0]);
    }

    #[test]
    fn no_triangle_has_a_point_inside_its_circle() {
        let points = [(0.0, 0.0), (1.0, 0.05), (1.1, 1.0), (-0.1, 0.9), (0.45, 0.5), (0.5, -0.6)].map(DVec2::from);
        let net = triangles(&points);
        assert_eq!(net.len(), 5, "{net:?}");
        for triangle in &net {
            let others = (0..points.len()).filter(|i| !triangle.contains(i));
            assert!(others.into_iter().all(|i| !ringed(&points, triangle, points[i])), "{triangle:?}");
        }
    }

    #[test]
    fn every_side_is_measured_from_what_is_already_fixed() {
        let party = party();
        assert!(party.has_work());
        let mut fixed = vec![false; party.stations.len()];
        let mut clock = 0.0;
        for (i, leg) in party.legs.iter().enumerate() {
            assert_eq!(leg.chained, i == 0, "only the first side of one island is a baseline");
            assert!(leg.chained || fixed[leg.from], "leg {i} is sighted from a station nobody has fixed");
            assert!(clock <= leg.begins && leg.begins <= leg.ready && leg.ready < leg.ends, "{leg:?}");
            (fixed[leg.from], fixed[leg.to], clock) = (true, true, leg.ends);
        }
        // A triangle is closed when the last of its sides is measured, and not before.
        for (triangle, closed) in &party.triangles {
            for side in sides(triangle) {
                let leg = party.legs.iter().find(|leg| (leg.from.min(leg.to), leg.from.max(leg.to)) == side);
                assert!(leg.is_some_and(|leg| leg.ends <= *closed), "{triangle:?} at {closed}");
            }
        }
        assert!(party.round >= clock);
    }

    #[test]
    fn a_picture_painted_a_frame_at_a_time_is_the_one_painted_at_once() {
        let party = party();
        let mut easel = Easel::default();
        let mut seconds = 0.0;
        while seconds < party.round {
            let piecemeal = party.paint(seconds, &mut easel);
            assert_eq!(piecemeal.len(), party.ground.len());
            assert!(piecemeal == party.paint(seconds, &mut Easel::default()), "at {seconds} s");
            assert!(piecemeal != party.ground, "the party is to be seen at {seconds} s");
            seconds += 0.37;
        }
        // The net fades to nothing, and is begun again where it was first begun.
        let whole = party.round + HELD + FADE;
        let ended = party.paint(whole - 0.001, &mut easel);
        let off = ended.iter().zip(&party.ground).filter(|(a, b)| a.abs_diff(**b) > 1).count();
        assert_eq!(off, 0);
        let (again, first) = (party.paint(whole + 0.2, &mut easel), party.paint(0.2, &mut Easel::default()));
        let off = again.iter().zip(&first).filter(|(a, b)| a.abs_diff(**b) > 1).count();
        assert!(off < again.len() / 1000, "{off} of {}", again.len());
    }

    #[test]
    fn a_country_with_no_land_has_no_party() {
        let party = Party::of(&vec![-40.0; SMALL * SMALL], &[20, 40, 60, 255].repeat(SMALL * SMALL), 64.0);
        assert!(!party.has_work());
        assert_eq!(party.paint(3.0, &mut Easel::default()), party.ground);
        assert!(!Party::idle().has_work());
    }
}
