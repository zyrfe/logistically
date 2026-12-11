//! Fitting the ground to an alignment: the formation is levelled to the track's height,
//! and beyond its edges the ground may rise no faster than the cutting slope and fall no
//! faster than the embankment slope. Whatever lies outside those bounds is dug or filled,
//! and the volumes are measured.
//!
//! The work is done for a window of the alignment at a time, so that a railhead can
//! advance: the part built so far ends in a working face with the same slopes.
use crate::{
    alignment::{Beyond, Segment},
    terrain::{CELL, SampleRect, Terrain},
};
use glam::DVec2;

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
}

/// Solid cubic metres dug out and filled in.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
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
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Survey {
    pub volumes: Volumes,
    /// The deepest the centreline sits below the ground, and the highest above it.
    pub max_cut: f32,
    pub max_fill: f32,
}

/// Which ends of an alignment finish in open ground. An end that joins existing track
/// gets no end slope of its own: the ground there already belongs to its neighbour.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Caps {
    pub start: bool,
    pub end: bool,
}

/// How far the ground at the centreline stands above (positive) or below (negative) the
/// formation, sampled along a stretch.
fn depths(terrain: &Terrain, segment: &Segment, from: f64, to: f64) -> (f32, f32) {
    let steps = ((to - from) / 4.0).ceil().max(1.0) as usize;
    let (mut cut, mut fill) = (0.0f32, 0.0f32);
    for i in 0..=steps {
        let s = from + (to - from) * i as f64 / steps as f64;
        let p = segment.point(s);
        let over = terrain.height_at(p.x, p.y) - segment.height_at(s);
        cut = cut.max(over);
        fill = fill.max(-over);
    }
    (cut, fill)
}

/// Visits every ground sample whose nearest built point of the alignment lies in
/// `window`, giving its indices, the formation height there, and its distance from the
/// centreline.
fn sweep(
    terrain: &Terrain,
    segment: &Segment,
    formation: &Formation,
    built: (f64, f64),
    window: (f64, f64),
    caps: Caps,
    stride: i32,
    mut visit: impl FnMut(i32, i32, f32, f32),
) -> SampleRect {
    let (cut, fill) = depths(terrain, segment, window.0, window.1);
    // Enough room for the slopes to run out, with slack for ground that rises to the side.
    let reach = (formation.half_width
        + (cut.max(fill) + 12.0) * formation.cut_run.max(formation.fill_run))
    .min(formation.max_reach);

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

    let mut iz = rect.min.1;
    while iz <= rect.max.1 {
        let mut ix = rect.min.0;
        while ix <= rect.max.0 {
            let p = DVec2::new(f64::from(ix) * cell, f64::from(iz) * cell);
            let (raw, beyond) = segment.project(p);
            let skip = match beyond {
                Beyond::Start => !caps.start,
                Beyond::End => !caps.end,
                Beyond::Within => false,
            };
            let s = raw.clamp(built.0, built.1);
            if !skip && s >= window.0 && s <= window.1 {
                let distance = (p - segment.point(s)).length() as f32;
                if distance <= reach {
                    visit(ix, iz, segment.height_at(s), distance);
                }
            }
            ix += stride;
        }
        iz += stride;
    }
    rect
}

/// The height a sample must end up at, given what it is now.
fn fitted(current: f32, level: f32, distance: f32, formation: &Formation) -> f32 {
    if distance <= formation.half_width {
        return level;
    }
    let out = distance - formation.half_width;
    current.clamp(level - out / formation.fill_run, level + out / formation.cut_run)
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
    let mut edits = Vec::new();
    let mut volumes = Volumes::default();
    let area = f64::from(CELL * CELL);
    let rect = {
        let mut reader = terrain.sampler();
        sweep(terrain, segment, formation, built, window, caps, 1, |ix, iz, level, distance| {
            let current = reader.height(ix, iz);
            let target = fitted(current, level, distance, formation);
            let change = target - current;
            if change.abs() > 1e-4 {
                if change < 0.0 {
                    volumes.cut += f64::from(-change) * area;
                } else {
                    volumes.fill += f64::from(change) * area;
                }
                edits.push((ix, iz, target));
            } else if distance <= formation.half_width && !reader.is_disturbed(ix, iz) {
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
    volumes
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
    let mut volumes = Volumes::default();
    let area = f64::from(CELL * CELL) * f64::from(stride * stride);
    let mut reader = terrain.sampler();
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
            caps,
            stride,
            |ix, iz, level, distance| {
                let current = reader.height(ix, iz);
                let change = fitted(current, level, distance, formation) - current;
                if change < 0.0 {
                    volumes.cut += f64::from(-change) * area;
                } else {
                    volumes.fill += f64::from(change) * area;
                }
            },
        );
    }
    let (max_cut, max_fill) = depths(terrain, segment, 0.0, segment.length);
    Survey {
        volumes,
        max_cut,
        max_fill,
    }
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
    // A cone on flat ground gives the radius to search; uneven ground needs more.
    let flat_radius = (3.0 * volume * f64::from(run) / std::f64::consts::PI).cbrt();
    let span = ((flat_radius * 2.0 + 20.0) / cell).ceil() as i32;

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
    fn tipping_places_the_volume_asked_for() {
        let mut terrain = flat(100.0);
        let placed = tip(&mut terrain, DVec2::new(300.0, 0.0), 5000.0, 3.0);
        assert!((placed - 5000.0).abs() < 50.0, "placed {placed}");
        assert!(terrain.height_at(300.0, 0.0) > 105.0);
        assert_eq!(terrain.height_at(300.0, 120.0), 100.0);
    }
}
