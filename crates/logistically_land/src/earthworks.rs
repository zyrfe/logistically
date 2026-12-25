//! Fitting the ground to an alignment: the formation is levelled to the track's height,
//! and beyond its edges the ground may rise no faster than the cutting slope and fall no
//! faster than the embankment slope. Whatever lies outside those bounds is dug or filled,
//! and the volumes are measured.
//!
//! The work is done for a window of the alignment at a time, so that a railhead can
//! advance: the part built so far ends in a working face with the same slopes.
//!
//! Where new track runs close to track already built (at a junction, or alongside it),
//! the formation of the existing track is left as it is: new work neither digs into it
//! nor tips over it.
//!
//! Under a trestle and above a tunnel the ground is left alone too. An embankment that
//! hands over to a trestle ends in a slope like the end of a bank in open ground, running
//! out under the first bents; a cutting that hands over to a tunnel ends in a face where
//! the portal stands. Nothing is ever tipped into water.
use crate::{
    alignment::{Beyond, Segment},
    geology::Geology,
    linework::{LineWork, section},
    structure::{Structure, StructureKind},
    terrain::{CELL, SampleRect, Sampler, Terrain},
    track::End,
};
use glam::DVec2;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// The cross-section the ground is cut and filled to.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Formation {
    /// From the centreline to the edge of the level formation, in metres.
    pub half_width: f32,
    /// Metres across for each metre up the side of a cutting.
    pub cut_run: f32,
    /// Metres across for each metre down the side of an embankment.
    pub fill_run: f32,
    /// The furthest from the centreline that any ground is touched.
    pub max_reach: f32,
    /// Where a bank hands over to a trestle, its end slope runs out under the trestle no
    /// further than this many metres along the line; a timber bulkhead holds it there.
    pub abutment_run: f32,
}

/// Solid cubic metres dug out and filled in.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Volumes {
    pub cut: f64,
    pub fill: f64,
}

impl Volumes {
    pub fn total(&self) -> f64 {
        self.cut + self.fill
    }

    pub fn add(&mut self, other: Volumes) {
        self.cut += other.cut;
        self.fill += other.fill;
    }
}

/// What building an alignment would take.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Survey {
    pub volumes: Volumes,
    /// The deepest the centreline sits below the ground, and the highest above it.
    pub max_cut: f32,
    pub max_fill: f32,
}

/// Solid cubic metres that one stretch of an alignment moves, the cut parted into earth
/// and rock.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Strip {
    pub earth: f64,
    pub rock: f64,
    pub fill: f64,
}

impl Strip {
    pub fn cut(&self) -> f64 {
        self.earth + self.rock
    }

    pub fn volumes(&self) -> Volumes {
        Volumes { cut: self.cut(), fill: self.fill }
    }

    pub fn add(&mut self, other: Strip) {
        self.earth += other.earth;
        self.rock += other.rock;
        self.fill += other.fill;
    }

    pub fn scaled(&self, factor: f64) -> Strip {
        Strip { earth: self.earth * factor, rock: self.rock * factor, fill: self.fill * factor }
    }

    /// Takes away what of `ready` there is of each sort here, and leaves the rest in it.
    pub(crate) fn less(&mut self, ready: &mut Strip) {
        for (mine, theirs) in [
            (&mut self.earth, &mut ready.earth),
            (&mut self.rock, &mut ready.rock),
            (&mut self.fill, &mut ready.fill),
        ] {
            let both = mine.min(*theirs);
            *mine -= both;
            *theirs -= both;
        }
    }
}

/// Metres along the line that each [`Strip`] of a [`Profile`] stands for, about.
const STRIP: f64 = 10.0;

/// What a survey expects to move, stretch by stretch along an alignment: how the cut and
/// the fill lie along it decides how much of one can serve for the other. Copies share
/// the figures.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Profile {
    strips: Arc<[Strip]>,
    /// Metres to a strip.
    step: f64,
    /// The part of the surveyed alignment this is of, in metres along it.
    from: f64,
    to: f64,
    /// The slopes beyond each end, dug or tipped only where the end is in open ground.
    ends: [Strip; 2],
}

impl Profile {
    /// Whether there was no survey.
    pub fn is_empty(&self) -> bool {
        self.strips.is_empty()
    }

    /// What lies between two distances from the A end, not counting the ends' own slopes.
    pub fn between(&self, a: f64, b: f64) -> Strip {
        let mut sum = Strip::default();
        if self.is_empty() {
            return sum;
        }
        let (a, b) = ((a + self.from).max(self.from), (b + self.from).min(self.to));
        let first = (a / self.step).max(0.0) as usize;
        for (i, strip) in self.strips.iter().enumerate().skip(first) {
            let start = i as f64 * self.step;
            if start >= b {
                break;
            }
            let share = (b.min(start + self.step) - a.max(start)) / self.step;
            if share > 0.0 {
                sum.add(strip.scaled(share));
            }
        }
        sum
    }

    /// The slope beyond an end.
    pub fn end(&self, end: End) -> Strip {
        self.ends[end as usize]
    }

    /// The profile of a part of the alignment. An end that is not one of the whole's has no
    /// slope.
    pub fn slice(&self, from: f64, to: f64) -> Profile {
        let keep = |at_end: bool, end: End| if at_end { self.end(end) } else { Strip::default() };
        let whole = self.to - self.from;
        Profile {
            strips: self.strips.clone(),
            step: self.step,
            from: self.from + from,
            to: self.from + to,
            ends: [keep(from <= 1e-6, End::A), keep(to >= whole - 1e-6, End::B)],
        }
    }
}

/// Which ends of an alignment finish in open ground. An end that joins existing track
/// gets no end slope of its own: the ground there already belongs to its neighbour.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Caps {
    pub start: bool,
    pub end: bool,
}

/// Track already on the ground, whose formation new work must leave alone.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Existing {
    pub segment: Segment,
    /// The stretch of it that is built, as distances along it.
    pub built: (f64, f64),
    /// A box round the built stretch, in plan, for a quick test before the exact one.
    min: DVec2,
    max: DVec2,
}

impl Existing {
    pub fn new(segment: Segment, built: (f64, f64), formation: &Formation) -> Self {
        let (mut min, mut max) = (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY));
        for s in segment.stations(built.0, built.1, 20.0) {
            let p = segment.point(s);
            min = min.min(p);
            max = max.max(p);
        }
        let margin = DVec2::splat(f64::from(formation.half_width) + 1.0);
        Self { segment, built, min: min - margin, max: max + margin }
    }

    /// Whether a point lies on this track's level formation: within the half width of
    /// the centreline, alongside the built stretch rather than beyond its ends.
    pub fn holds(&self, p: DVec2, half_width: f32) -> bool {
        if p.x < self.min.x || p.y < self.min.y || p.x > self.max.x || p.y > self.max.y {
            return false;
        }
        let (s, beyond) = self.segment.project(p);
        beyond == Beyond::Within
            && s >= self.built.0 - 1e-6
            && s <= self.built.1 + 1e-6
            && (p - self.segment.point(s)).length() <= f64::from(half_width)
    }

    /// A box round the built stretch and its formation, in plan: lowest and highest
    /// corners.
    pub fn bounds(&self) -> (DVec2, DVec2) {
        (self.min, self.max)
    }

    /// Whether its box overlaps the box from `low` to `high`.
    fn near(&self, low: DVec2, high: DVec2) -> bool {
        self.min.x <= high.x && self.max.x >= low.x && self.min.y <= high.y && self.max.y >= low.y
    }
}

/// How far the ground at the centreline stands above (positive) or below (negative) the
/// formation, sampled along a stretch, leaving out what lies on a bridge or in a tunnel
/// but taking in the ends of those that the stretch reaches.
fn depths(terrain: &Terrain, segment: &Segment, from: f64, to: f64, structures: &[Structure]) -> (f32, f32) {
    let steps = ((to - from) / 4.0).ceil().max(1.0) as usize;
    let (mut cut, mut fill) = (0.0f32, 0.0f32);
    let mut look = |s: f64| {
        let p = segment.point(s);
        let over = terrain.height_at(p.x, p.y) - segment.height_at(s);
        cut = cut.max(over);
        fill = fill.max(-over);
    };
    for i in 0..=steps {
        let s = from + (to - from) * i as f64 / steps as f64;
        if !structures.iter().any(|st| st.covers(s, segment.length)) {
            look(s);
        }
    }
    for st in structures.iter().filter(|st| st.overlap(from, to) > 0.0) {
        look(st.from);
        look(st.to);
    }
    (cut, fill)
}

/// Where a sample whose nearest point on the alignment is `s` stands relative to the
/// structures on it: graded as usual, left alone, or within the end slope of an
/// embankment that runs out under a trestle from the formation at the given distance
/// along.
enum Under {
    Ground,
    Alone,
    Spill(f64),
}

fn under(structures: &[Structure], s: f64, length: f64, formation: &Formation) -> Under {
    const EPS: f64 = 1e-6;
    let Some(st) = structures.iter().find(|st| st.covers(s, length)) else {
        return Under::Ground;
    };
    if st.kind == StructureKind::Tunnel {
        return Under::Alone;
    }
    // An end of a trestle hands over to an embankment unless it is the end of the
    // segment or another structure carries straight on.
    let ground_at = |b: f64| {
        b > EPS
            && b < length - EPS
            && !structures
                .iter()
                .any(|o| !std::ptr::eq(o, st) && ((o.to - b).abs() < EPS || (o.from - b).abs() < EPS))
    };
    let ends = [st.from, st.to];
    let nearest = ends
        .into_iter()
        .filter(|&b| ground_at(b))
        .min_by(|a, b| (a - s).abs().total_cmp(&(b - s).abs()));
    match nearest {
        Some(b) if (s - b).abs() <= f64::from(formation.abutment_run) => Under::Spill(b),
        _ => Under::Alone,
    }
}

/// A ground sample beside an alignment.
struct Spot {
    ix: i32,
    iz: i32,
    /// How far along the alignment it is, and whether it lies beyond an end.
    s: f64,
    beyond: Beyond,
    /// The formation height there, and the distance from the centreline.
    level: f32,
    distance: f32,
    /// Whether it may only be filled: it is under the end of a trestle.
    fill_only: bool,
    /// The cross-section there.
    shape: Formation,
}

/// Visits every ground sample whose nearest built point of the alignment lies in
/// `window`. Samples
/// on the formation of `keep`, under a trestle or above a tunnel are passed over.
#[allow(clippy::too_many_arguments)]
fn sweep(
    terrain: &Terrain,
    segment: &Segment,
    formation: &Formation,
    built: (f64, f64),
    window: (f64, f64),
    caps: Caps,
    stride: i32,
    keep: &[Existing],
    structures: &[Structure],
    works: &[LineWork],
    mut visit: impl FnMut(Spot),
) -> SampleRect {
    let (cut, fill) = depths(terrain, segment, window.0, window.1, structures);
    // Enough room for the slopes to run out, with slack for ground that rises to the side.
    let flattest = works
        .iter()
        .filter(|w| w.share(window.0, window.1) > 0.0)
        .fold(formation.cut_run.max(formation.fill_run), |run, w| run.max(w.run));
    let reach = (formation.half_width + (cut.max(fill) + 12.0) * flattest).min(formation.max_reach);

    let (mut low, mut high) = (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY));
    let steps = ((window.1 - window.0) / 8.0).ceil().max(1.0) as usize;
    for i in 0..=steps {
        let p = segment.point(window.0 + (window.1 - window.0) * i as f64 / steps as f64);
        low = low.min(p);
        high = high.max(p);
    }
    // A little extra for the bulge of a curve between the points just taken.
    let margin = f64::from(reach) + 1.0;
    let cell = f64::from(CELL);
    let snap_down = |v: f64| ((v / cell).floor() as i32).div_euclid(stride) * stride;
    let snap_up = |v: f64| ((v / cell).ceil() as i32 + stride - 1).div_euclid(stride) * stride;
    let rect = SampleRect {
        min: (snap_down(low.x - margin), snap_down(low.y - margin)),
        max: (snap_up(high.x + margin), snap_up(high.y + margin)),
    };
    let near: Vec<&Existing> = keep
        .iter()
        .filter(|k| k.near(low - DVec2::splat(margin), high + DVec2::splat(margin)))
        .collect();

    let mut iz = rect.min.1;
    while iz <= rect.max.1 {
        let mut ix = rect.min.0;
        while ix <= rect.max.0 {
            let p = DVec2::new(f64::from(ix) * cell, f64::from(iz) * cell);
            let (raw, beyond) = segment.project(p);
            // An end on a trestle or in a tunnel has no end slope of its own.
            let skip = match beyond {
                Beyond::Start => !caps.start || structures.iter().any(|st| st.from <= 1e-6),
                Beyond::End => !caps.end || structures.iter().any(|st| st.to >= segment.length - 1e-6),
                Beyond::Within => false,
            };
            let s = raw.clamp(built.0, built.1);
            let kept = || near.iter().any(|k| k.holds(p, formation.half_width));
            if !skip && s >= window.0 && s <= window.1 && !kept() {
                // Ground over a tunnel or under a trestle is left alone even by the
                // working face that stops short of it.
                let probe = if beyond == Beyond::Within { raw } else { s };
                let (at, fill_only) = match under(structures, probe, segment.length, formation) {
                    Under::Ground => (Some(s), false),
                    Under::Alone => (None, false),
                    Under::Spill(end) => (Some(end), true),
                };
                if let Some(at) = at {
                    let distance = (p - segment.point(at)).length() as f32;
                    if distance <= reach {
                        let shape = section(formation, works, s);
                        visit(Spot { ix, iz, s, beyond, level: segment.height_at(at), distance, fill_only, shape });
                    }
                }
            }
            ix += stride;
        }
        iz += stride;
    }
    rect
}

/// The height a sample must end up at, given what it is now. Under the end of a trestle
/// it may only be filled; and water is never filled.
fn fitted(
    current: f32,
    level: f32,
    distance: f32,
    formation: &Formation,
    fill_only: bool,
    under_water: impl Fn(f32) -> bool,
) -> f32 {
    let target = if distance <= formation.half_width {
        level
    } else {
        let out = distance - formation.half_width;
        current.clamp(level - out / formation.fill_run, level + out / formation.cut_run)
    };
    let target = if fill_only { target.max(current) } else { target };
    if target > current && under_water(current) { current } else { target }
}

/// Cuts and fills the ground for the part of `segment` in `window`, where `built` is the
/// whole stretch that will exist once this is done. Returns what was moved. Doing the
/// same window twice moves nothing the second time.
pub fn grade(
    terrain: &mut Terrain,
    segment: &Segment,
    formation: &Formation,
    built: (f64, f64),
    window: (f64, f64),
    caps: Caps,
) -> Volumes {
    grade_keeping(terrain, segment, formation, built, window, caps, &[])
}

/// As [`grade`], leaving the formation of existing track alone.
pub fn grade_keeping(
    terrain: &mut Terrain,
    segment: &Segment,
    formation: &Formation,
    built: (f64, f64),
    window: (f64, f64),
    caps: Caps,
    keep: &[Existing],
) -> Volumes {
    grade_around(terrain, segment, formation, built, window, caps, keep, &[])
}

/// As [`grade_keeping`], leaving the ground alone under the trestles and above the
/// tunnels in `structures`.
#[allow(clippy::too_many_arguments)]
pub fn grade_around(
    terrain: &mut Terrain,
    segment: &Segment,
    formation: &Formation,
    built: (f64, f64),
    window: (f64, f64),
    caps: Caps,
    keep: &[Existing],
    structures: &[Structure],
) -> Volumes {
    grade_parted(terrain, segment, formation, built, window, caps, keep, structures, &[], None).0
}

/// As [`grade_around`], and says how much of the cut was rock, if told what lies under
/// the ground.
#[allow(clippy::too_many_arguments)]
pub(crate) fn grade_parted(
    terrain: &mut Terrain,
    segment: &Segment,
    formation: &Formation,
    built: (f64, f64),
    window: (f64, f64),
    caps: Caps,
    keep: &[Existing],
    structures: &[Structure],
    works: &[LineWork],
    geology: Option<&Geology>,
) -> (Volumes, f64) {
    let mut edits = Vec::new();
    let mut volumes = Volumes::default();
    let mut rock = 0.0;
    let area = f64::from(CELL * CELL);
    let rect = {
        let mut reader = terrain.sampler();
        let mut strata = geology.map(|g| g.reader(terrain));
        sweep(terrain, segment, formation, built, window, caps, 1, keep, structures, works, |spot| {
            let Spot { ix, iz, level, distance, fill_only, shape, .. } = spot;
            let current = reader.height(ix, iz);
            let target = fitted(current, level, distance, &shape, fill_only, |h| reader.is_under_water(ix, iz, h));
            let change = target - current;
            if change.abs() > 1e-4 {
                if change < 0.0 {
                    volumes.cut += f64::from(-change) * area;
                    if let Some(strata) = &mut strata {
                        rock += strata.cut(ix, iz, current, target).rock * area;
                    }
                } else {
                    volumes.fill += f64::from(change) * area;
                }
                edits.push((ix, iz, target));
            } else if distance <= formation.half_width && !fill_only && !reader.is_disturbed(ix, iz) {
                // Formation that needed no digging is still worked ground: marking it
                // lets it be drawn as a strip of bare earth, and seen from far off.
                edits.push((ix, iz, current));
            }
        })
    };
    if !edits.is_empty() {
        for (ix, iz, height) in edits {
            terrain.set_sample(ix, iz, height);
        }
        terrain.note_change(rect);
    }
    (volumes, rock)
}

/// Whether building the whole of an alignment would work the ground at a point, digging
/// it, filling it or levelling it as formation, with a slope beyond either end. Answered
/// for the nearest sample, as [`Terrain::is_disturbed`] is once it is done.
pub(crate) fn works(
    ground: &mut Sampler<'_>,
    segment: &Segment,
    formation: &Formation,
    keep: &[Existing],
    structures: &[Structure],
    works: &[LineWork],
    at: DVec2,
) -> bool {
    let cell = f64::from(CELL);
    let (ix, iz) = ((at.x / cell).round() as i32, (at.y / cell).round() as i32);
    let p = DVec2::new(f64::from(ix), f64::from(iz)) * cell;
    let (s, beyond) = segment.project(p);
    let in_air = match beyond {
        Beyond::Start => structures.iter().any(|st| st.from <= 1e-6),
        Beyond::End => structures.iter().any(|st| st.to >= segment.length - 1e-6),
        Beyond::Within => false,
    };
    let (at, fill_only) = match under(structures, s, segment.length, formation) {
        _ if in_air => return false,
        Under::Ground => (s, false),
        Under::Alone => return false,
        Under::Spill(end) => (end, true),
    };
    let distance = (p - segment.point(at)).length() as f32;
    if distance > formation.max_reach || keep.iter().any(|k| k.holds(p, formation.half_width)) {
        return false;
    }
    let current = ground.height(ix, iz);
    let shape = section(formation, works, s);
    let target = fitted(current, segment.height_at(at), distance, &shape, fill_only, |h| ground.is_under_water(ix, iz, h));
    (target - current).abs() > 1e-4 || (distance <= formation.half_width && !fill_only)
}

/// Measures what building the whole of `segment` would move, without touching the
/// ground. `stride` trades accuracy for speed: 2 looks at every other sample each way.
pub fn survey(
    terrain: &Terrain,
    segment: &Segment,
    formation: &Formation,
    caps: Caps,
    stride: i32,
) -> Survey {
    survey_keeping(terrain, segment, formation, caps, stride, &[])
}

/// As [`survey`], leaving the formation of existing track alone.
pub fn survey_keeping(
    terrain: &Terrain,
    segment: &Segment,
    formation: &Formation,
    caps: Caps,
    stride: i32,
    keep: &[Existing],
) -> Survey {
    survey_around(terrain, segment, formation, caps, stride, keep, &[])
}

/// As [`survey_keeping`], leaving the ground alone under the trestles and above the
/// tunnels in `structures`. The deepest cut and highest fill are those of the
/// earthworks, not of the structures.
pub fn survey_around(
    terrain: &Terrain,
    segment: &Segment,
    formation: &Formation,
    caps: Caps,
    stride: i32,
    keep: &[Existing],
    structures: &[Structure],
) -> Survey {
    survey_parted(terrain, segment, formation, caps, stride, keep, structures, &[], None).0
}

/// As [`survey_around`], and says how what is moved lies along the alignment, the cut
/// parted into earth and rock if told what lies under the ground.
#[allow(clippy::too_many_arguments)]
pub(crate) fn survey_parted(
    terrain: &Terrain,
    segment: &Segment,
    formation: &Formation,
    caps: Caps,
    stride: i32,
    keep: &[Existing],
    structures: &[Structure],
    works: &[LineWork],
    geology: Option<&Geology>,
) -> (Survey, Profile) {
    let mut volumes = Volumes::default();
    let area = f64::from(CELL * CELL) * f64::from(stride * stride);
    let mut reader = terrain.sampler();
    let mut strata = geology.map(|g| g.reader(terrain));
    let count = (segment.length / STRIP).ceil().max(1.0) as usize;
    let step = segment.length / count as f64;
    let mut strips = vec![Strip::default(); count];
    let mut ends = [Strip::default(); 2];
    // In stretches, so each uses only as wide a corridor as its own depth needs.
    let pieces = (segment.length / 60.0).ceil().max(1.0) as usize;
    for i in 0..pieces {
        let from = segment.length * i as f64 / pieces as f64;
        // Each sample belongs to one stretch: nudge all but the last short of the next.
        let to = if i + 1 == pieces {
            segment.length
        } else {
            segment.length * (i + 1) as f64 / pieces as f64 - 1e-6
        };
        sweep(
            terrain,
            segment,
            formation,
            (0.0, segment.length),
            (from, to),
            // Both ends' slopes are measured, for the profile, and counted if they are wanted.
            Caps { start: true, end: true },
            stride,
            keep,
            structures,
            works,
            |spot| {
                let Spot { ix, iz, level, distance, fill_only, shape, .. } = spot;
                let current = reader.height(ix, iz);
                let target = fitted(current, level, distance, &shape, fill_only, |h| reader.is_under_water(ix, iz, h));
                let change = target - current;
                let (strip, counted) = match spot.beyond {
                    Beyond::Start => (&mut ends[0], caps.start),
                    Beyond::End => (&mut ends[1], caps.end),
                    Beyond::Within => (&mut strips[((spot.s / step) as usize).min(count - 1)], true),
                };
                if change < 0.0 {
                    let cut = f64::from(-change) * area;
                    let rock = strata.as_mut().map_or(0.0, |s| s.cut(ix, iz, current, target).rock * area).min(cut);
                    strip.earth += cut - rock;
                    strip.rock += rock;
                    if counted {
                        volumes.cut += cut;
                    }
                } else {
                    let fill = f64::from(change) * area;
                    strip.fill += fill;
                    if counted {
                        volumes.fill += fill;
                    }
                }
            },
        );
    }
    let (max_cut, max_fill) = depths(terrain, segment, 0.0, segment.length, structures);
    let profile = Profile { strips: strips.into(), step, from: 0.0, to: segment.length, ends };
    (Survey { volumes, max_cut, max_fill }, profile)
}

/// How far from its middle a heap of loose material may reach, in metres: a cone on flat
/// ground gives the radius, and uneven ground needs more.
pub(crate) fn heap_reach(volume: f64, run: f32) -> f64 {
    (3.0 * volume * f64::from(run) / std::f64::consts::PI).cbrt() * 2.0 + 20.0
}

/// Tips loose material in a heap centred on a point: a cone no steeper than `run` metres
/// across for each metre up, sitting on whatever ground is there. Returns the volume
/// placed, which is the volume asked for unless the heap would be absurdly tall.
pub fn tip(terrain: &mut Terrain, at: DVec2, volume: f64, run: f32) -> f64 {
    if volume <= 0.0 {
        return 0.0;
    }
    let cell = f64::from(CELL);
    let area = cell * cell;
    let (cx, cz) = ((at.x / cell).round() as i32, (at.y / cell).round() as i32);
    let base = terrain.height_at(at.x, at.y);
    let span = (heap_reach(volume, run) / cell).ceil() as i32;

    let mut ground = Vec::with_capacity(((2 * span + 1) * (2 * span + 1)) as usize);
    {
        let mut reader = terrain.sampler();
        for iz in -span..=span {
            for ix in -span..=span {
                let distance = (f64::from(ix * ix + iz * iz)).sqrt() * cell;
                ground.push((reader.height(cx + ix, cz + iz), distance as f32));
            }
        }
    }
    let placed = |apex: f32| -> f64 {
        ground
            .iter()
            .map(|(height, distance)| f64::from((apex - distance / run - height).max(0.0)) * area)
            .sum()
    };
    let (mut low, mut high) = (base, base + span as f32 * CELL / run);
    for _ in 0..40 {
        let mid = 0.5 * (low + high);
        if placed(mid) < volume {
            low = mid;
        } else {
            high = mid;
        }
    }
    let apex = 0.5 * (low + high);
    let mut index = 0;
    for iz in -span..=span {
        for ix in -span..=span {
            let (height, distance) = ground[index];
            index += 1;
            let top = apex - distance / run;
            if top > height + 1e-4 {
                terrain.set_sample(cx + ix, cz + iz, top);
            }
        }
    }
    terrain.note_change(SampleRect {
        min: (cx - span, cz - span),
        max: (cx + span, cz + span),
    });
    placed(apex)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORMATION: Formation = Formation {
        half_width: 5.0,
        cut_run: 1.5,
        fill_run: 2.0,
        max_reach: 65.0,
        abutment_run: 12.0,
    };
    const OPEN: Caps = Caps {
        start: true,
        end: true,
    };

    /// A terrain flattened to one height over a wide area, so volumes can be checked
    /// against arithmetic.
    fn flat(height: f32) -> Terrain {
        let mut terrain = Terrain::new(1);
        for iz in -150..=150 {
            for ix in -150..=450 {
                terrain.set_sample(ix, iz, height);
            }
        }
        terrain.take_changes();
        terrain
    }

    fn line(level: f32) -> Segment {
        Segment::straight(DVec2::new(0.0, 0.0), DVec2::new(600.0, 0.0)).with_heights(level, level)
    }

    #[test]
    fn a_cutting_through_flat_ground_moves_the_volume_of_its_cross_section() {
        let mut terrain = flat(100.0);
        let segment = line(96.0);
        let moved = grade(&mut terrain, &segment, &FORMATION, (0.0, 600.0), (0.0, 600.0), OPEN);
        // Four metres deep: a 10 m floor plus two 6 m slopes, 64 m2, over 600 m, plus ends.
        let body = 64.0 * 600.0;
        assert!(moved.fill == 0.0);
        assert!(moved.cut > body && moved.cut < body * 1.12, "cut {}", moved.cut);
        assert!((terrain.height_at(300.0, 0.0) - 96.0).abs() < 1e-4);
        assert!((terrain.height_at(300.0, 4.0) - 96.0).abs() < 1e-4);
        // Half way up the slope, and untouched beyond its top.
        assert!((terrain.height_at(300.0, 8.0) - 98.0).abs() < 1e-3);
        assert_eq!(terrain.height_at(300.0, 14.0), 100.0);
    }

    #[test]
    fn an_embankment_is_filled_and_slopes_away() {
        let mut terrain = flat(100.0);
        let moved = grade(&mut terrain, &line(103.0), &FORMATION, (0.0, 600.0), (0.0, 600.0), OPEN);
        assert!(moved.cut == 0.0 && moved.fill > 0.0);
        assert!((terrain.height_at(300.0, 0.0) - 103.0).abs() < 1e-4);
        assert!((terrain.height_at(300.0, 8.0) - 101.5).abs() < 1e-3);
    }

    #[test]
    fn grading_twice_moves_nothing_more() {
        let mut terrain = flat(100.0);
        let segment = line(97.0);
        grade(&mut terrain, &segment, &FORMATION, (0.0, 600.0), (0.0, 600.0), OPEN);
        let again = grade(&mut terrain, &segment, &FORMATION, (0.0, 600.0), (0.0, 600.0), OPEN);
        assert_eq!(again.total(), 0.0);
    }

    #[test]
    fn advancing_a_railhead_in_steps_moves_the_same_as_doing_it_at_once() {
        let segment = line(96.0);
        let mut at_once = flat(100.0);
        let whole = grade(&mut at_once, &segment, &FORMATION, (0.0, 600.0), (0.0, 600.0), OPEN);

        let mut stepped = flat(100.0);
        let mut total = Volumes::default();
        let mut done = 0.0;
        while done < 600.0 {
            let next = (done + 10.0_f64).min(600.0);
            total.add(grade(&mut stepped, &segment, &FORMATION, (0.0, next), (done, next), OPEN));
            done = next;
        }
        assert!((total.cut - whole.cut).abs() < 1e-3 * whole.cut);
        // Part way along, the ground ahead of the face was still untouched.
        let mut partial = flat(100.0);
        grade(&mut partial, &segment, &FORMATION, (0.0, 200.0), (0.0, 200.0), OPEN);
        assert_eq!(partial.height_at(260.0, 0.0), 100.0);
        assert!((partial.height_at(150.0, 0.0) - 96.0).abs() < 1e-4);
    }

    #[test]
    fn a_survey_agrees_with_the_work() {
        let mut terrain = Terrain::new(3);
        let from = DVec2::new(100.0, 100.0);
        let to = DVec2::new(900.0, 500.0);
        let h = terrain.height_at(from.x, from.y);
        let segment = Segment::straight(from, to).with_heights(h, h);
        let fine = survey(&terrain, &segment, &FORMATION, OPEN, 1);
        let coarse = survey(&terrain, &segment, &FORMATION, OPEN, 2);
        let moved = grade(
            &mut terrain,
            &segment,
            &FORMATION,
            (0.0, segment.length),
            (0.0, segment.length),
            OPEN,
        );
        assert!((fine.volumes.total() - moved.total()).abs() < 0.01 * moved.total());
        assert!((coarse.volumes.total() - moved.total()).abs() < 0.10 * moved.total());
    }

    #[test]
    fn grading_beside_existing_track_leaves_its_formation_alone() {
        let mut terrain = flat(100.0);
        let old = line(100.0);
        grade(&mut terrain, &old, &FORMATION, (0.0, 600.0), (0.0, 600.0), OPEN);
        // New track alongside, six metres higher: its embankment would bury the old line.
        let new = Segment::straight(DVec2::new(0.0, 8.0), DVec2::new(600.0, 8.0)).with_heights(106.0, 106.0);
        let keep = [Existing::new(old, (0.0, 600.0), &FORMATION)];
        let moved = grade_keeping(&mut terrain, &new, &FORMATION, (0.0, 600.0), (0.0, 600.0), OPEN, &keep);
        assert!(moved.fill > 0.0);
        for z in [-4.0, -2.0, 0.0, 2.0, 4.0] {
            assert!((terrain.height_at(300.0, z) - 100.0).abs() < 1e-4, "{z}");
        }
        assert!((terrain.height_at(300.0, 8.0) - 106.0).abs() < 1e-4);
        // A survey that knows about the old line agrees with the work.
        let mut fresh = flat(100.0);
        grade(&mut fresh, &old, &FORMATION, (0.0, 600.0), (0.0, 600.0), OPEN);
        let surveyed = survey_keeping(&fresh, &new, &FORMATION, OPEN, 1, &keep);
        assert!((surveyed.volumes.total() - moved.total()).abs() < 0.01 * moved.total());
    }

    #[test]
    fn tipping_places_the_volume_asked_for() {
        let mut terrain = flat(100.0);
        let placed = tip(&mut terrain, DVec2::new(300.0, 0.0), 5000.0, 3.0);
        assert!((placed - 5000.0).abs() < 50.0, "placed {placed}");
        assert!(terrain.height_at(300.0, 0.0) > 105.0);
        assert_eq!(terrain.height_at(300.0, 120.0), 100.0);
    }
}
