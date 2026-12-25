//! One piece of track centreline: a straight or a circular arc in plan, on a steady grade.
//!
//! Headings are radians; a heading of zero points along `+x`, and the direction of a
//! heading is `(cos, sin)` in `(x, z)`. Positive curvature turns toward increasing
//! heading.
use glam::DVec2;
use serde::{Deserialize, Serialize};
use std::f64::consts::{PI, TAU};

/// Below this curvature a segment is treated as straight (a radius of 1000 km).
const STRAIGHT: f64 = 1e-6;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Segment {
    pub start: DVec2,
    pub heading: f64,
    /// One over the radius, signed. Zero for a straight.
    pub curvature: f64,
    pub length: f64,
    /// Formation height at the start and at the end.
    pub h0: f32,
    pub h1: f32,
}

/// Where a point falls relative to a segment's ends.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Beyond {
    Start,
    Within,
    End,
}

pub fn direction(heading: f64) -> DVec2 {
    DVec2::new(heading.cos(), heading.sin())
}

/// The smallest turn from heading `a` to heading `b`, in `[-PI, PI]`.
pub fn turn(a: f64, b: f64) -> f64 {
    let d = (b - a).rem_euclid(TAU);
    if d > PI { d - TAU } else { d }
}

/// Ways of getting from one pose to another, each one or two segments that leave
/// `start` along `heading` and arrive at `end` travelling along `arrive`, with no kink
/// where they meet. A single arc is offered if one fits; otherwise a family of biarcs
/// (two arcs, either of which may be straight) that differ in where they meet. Heights
/// are left at zero.
pub fn joins(start: DVec2, heading: f64, end: DVec2, arrive: f64) -> Vec<Vec<Segment>> {
    let mut found = Vec::new();
    if let Some(one) = Segment::tangent_to(start, heading, end)
        && turn(one.heading_at(one.length), arrive).abs() < 1e-6
    {
        found.push(vec![one]);
    }
    // The ratio of the two tangent lengths picks the member of the family.
    for i in -12..=12 {
        let ratio = 2f64.powf(f64::from(i) / 4.0);
        if let Some(pair) = biarc(start, heading, end, arrive, ratio) {
            found.push(pair.to_vec());
        }
    }
    found
}

/// The biarc from one pose to another whose tangent lengths are in the ratio `ratio`
/// (first over second). None if it would run backwards or turn through more than a half
/// circle in either part.
pub fn biarc(start: DVec2, heading: f64, end: DVec2, arrive: f64, ratio: f64) -> Option<[Segment; 2]> {
    let (t0, t1) = (direction(heading), direction(arrive));
    let v = end - start;
    let vv = v.length_squared();
    if vv < 1e-6 || ratio <= 0.0 {
        return None;
    }
    // Tangent lengths d1 = ratio * d2 such that the two control points are d1 + d2 apart.
    let k = 1.0 - t0.dot(t1);
    let w = v.dot(t0 * ratio + t1);
    let d2 = if k < 1e-12 {
        if w <= 0.0 {
            return None;
        }
        vv / (2.0 * w)
    } else {
        ((w * w + 2.0 * ratio * k * vv).sqrt() - w) / (2.0 * ratio * k)
    };
    let d1 = ratio * d2;
    if !(d1 > 1e-9 && d2 > 1e-9) {
        return None;
    }
    let (q0, q1) = (start + t0 * d1, end - t1 * d2);
    let meet = q0 + (q1 - q0) * (d1 / (d1 + d2));
    let first = Segment::tangent_to(start, heading, meet)?;
    let second = Segment::tangent_to(meet, first.heading_at(first.length), end)?;
    if turn(second.heading_at(second.length), arrive).abs() > 1e-6 || (second.end() - end).length() > 1e-6 {
        return None;
    }
    Some([first, second])
}

impl Segment {
    /// The one segment that leaves `start` along `heading` and passes through `target`:
    /// a straight if the target is dead ahead, otherwise the arc tangent to the heading.
    /// None if the target is at the start or the arc would turn through more than a
    /// half circle. Heights are left at zero.
    pub fn tangent_to(start: DVec2, heading: f64, target: DVec2) -> Option<Segment> {
        let forward = direction(heading);
        let left = DVec2::new(-forward.y, forward.x);
        let offset = target - start;
        let (along, across) = (offset.dot(forward), offset.dot(left));
        let reach = offset.length_squared();
        if reach < 1e-6 {
            return None;
        }
        let curvature = 2.0 * across / reach;
        let (curvature, length) = if curvature.abs() < STRAIGHT {
            if along <= 0.0 {
                return None;
            }
            (0.0, along)
        } else {
            let sweep = 2.0 * across.atan2(along);
            if sweep.abs() > PI {
                return None;
            }
            (curvature, sweep / curvature)
        };
        Some(Segment {
            start,
            heading,
            curvature,
            length,
            h0: 0.0,
            h1: 0.0,
        })
    }

    pub fn straight(from: DVec2, to: DVec2) -> Segment {
        let offset = to - from;
        Segment {
            start: from,
            heading: offset.y.atan2(offset.x),
            curvature: 0.0,
            length: offset.length(),
            h0: 0.0,
            h1: 0.0,
        }
    }

    pub fn with_heights(mut self, h0: f32, h1: f32) -> Segment {
        self.h0 = h0;
        self.h1 = h1;
        self
    }

    pub fn is_straight(&self) -> bool {
        self.curvature.abs() < STRAIGHT
    }

    pub fn radius(&self) -> Option<f64> {
        (!self.is_straight()).then(|| 1.0 / self.curvature.abs())
    }

    /// The angle turned through from one end to the other.
    pub fn sweep(&self) -> f64 {
        (self.curvature * self.length).abs()
    }

    /// Rise over run: positive climbs from start to end.
    pub fn grade(&self) -> f64 {
        if self.length > 0.0 {
            f64::from(self.h1 - self.h0) / self.length
        } else {
            0.0
        }
    }

    pub fn heading_at(&self, s: f64) -> f64 {
        self.heading + self.curvature * s
    }

    pub fn point(&self, s: f64) -> DVec2 {
        if self.is_straight() {
            return self.start + direction(self.heading) * s;
        }
        let (a, b) = (self.heading, self.heading + self.curvature * s);
        self.start + DVec2::new(b.sin() - a.sin(), a.cos() - b.cos()) / self.curvature
    }

    pub fn end(&self) -> DVec2 {
        self.point(self.length)
    }

    pub fn height_at(&self, s: f64) -> f32 {
        if self.length <= 0.0 {
            return self.h0;
        }
        let t = (s / self.length).clamp(0.0, 1.0) as f32;
        self.h0 + (self.h1 - self.h0) * t
    }

    /// The distance along the segment of the point on it nearest to `p`, and whether `p`
    /// lies off either end (in which case the distance is that end's).
    pub fn project(&self, p: DVec2) -> (f64, Beyond) {
        let s = if self.is_straight() {
            (p - self.start).dot(direction(self.heading))
        } else {
            let radius = 1.0 / self.curvature;
            let forward = direction(self.heading);
            let centre = self.start + DVec2::new(-forward.y, forward.x) * radius;
            let (from, to) = (self.start - centre, p - centre);
            if to.length_squared() < 1e-12 {
                return (0.0, Beyond::Within);
            }
            // The angle from the start round to the point, in the direction of travel.
            let turn = from.perp_dot(to).atan2(from.dot(to)) * self.curvature.signum();
            let turn = if turn < 0.0 { turn + TAU } else { turn };
            let s = turn * radius.abs();
            // Past the end: whichever end is nearer round the rest of the circle.
            if s > self.length && s - self.length > 0.5 * (TAU * radius.abs() - self.length) {
                return (0.0, Beyond::Start);
            }
            s
        };
        if s < 0.0 {
            (0.0, Beyond::Start)
        } else if s > self.length {
            (self.length, Beyond::End)
        } else {
            (s, Beyond::Within)
        }
    }

    /// The part of this segment between two distances along it.
    pub fn slice(&self, from: f64, to: f64) -> Segment {
        Segment {
            start: self.point(from),
            heading: self.heading_at(from),
            curvature: self.curvature,
            length: to - from,
            h0: self.height_at(from),
            h1: self.height_at(to),
        }
    }

    /// Distances along the segment at which to place cross-sections so that a drawn
    /// track follows the curve closely: no further apart than `spacing`, and no more
    /// than a couple of degrees of turn between them.
    pub fn stations(&self, from: f64, to: f64, spacing: f64) -> Vec<f64> {
        let span = (to - from).max(0.0);
        let by_turn = if self.is_straight() {
            f64::INFINITY
        } else {
            0.035 / self.curvature.abs()
        };
        let count = (span / spacing.min(by_turn)).ceil().max(1.0) as usize;
        (0..=count)
            .map(|i| from + span * i as f64 / count as f64)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: DVec2, b: DVec2) -> bool {
        (a - b).length() < 1e-6
    }

    #[test]
    fn a_target_dead_ahead_gives_a_straight() {
        let s = Segment::tangent_to(DVec2::ZERO, 0.0, DVec2::new(100.0, 0.0)).unwrap();
        assert!(s.is_straight());
        assert!((s.length - 100.0).abs() < 1e-9);
        assert!(Segment::tangent_to(DVec2::ZERO, 0.0, DVec2::new(-100.0, 0.0)).is_none());
    }

    #[test]
    fn an_arc_leaves_along_the_heading_and_ends_at_the_target() {
        for target in [
            DVec2::new(300.0, 120.0),
            DVec2::new(300.0, -120.0),
            DVec2::new(50.0, 400.0),
            DVec2::new(-60.0, 300.0),
        ] {
            let s = Segment::tangent_to(DVec2::new(10.0, 20.0), 0.4, target).unwrap();
            assert!(close(s.end(), target), "{target:?} ended at {:?}", s.end());
            assert!(s.length > 0.0);
            let step = s.point(0.01) - s.start;
            assert!((step.normalize() - direction(0.4)).length() < 1e-3);
        }
    }

    #[test]
    fn a_quarter_circle_has_the_expected_length_and_radius() {
        let s = Segment::tangent_to(DVec2::ZERO, 0.0, DVec2::new(200.0, 200.0)).unwrap();
        assert!((s.radius().unwrap() - 200.0).abs() < 1e-9);
        assert!((s.length - 100.0 * PI).abs() < 1e-9);
        assert!((s.sweep() - PI / 2.0).abs() < 1e-9);
    }

    #[test]
    fn projection_finds_the_distance_along_and_the_ends() {
        for target in [DVec2::new(500.0, 0.0), DVec2::new(400.0, 250.0), DVec2::new(400.0, -250.0)] {
            let s = Segment::tangent_to(DVec2::new(5.0, -7.0), -0.2, target).unwrap();
            for t in [0.1, 0.5, 0.9] {
                let along = s.length * t;
                let on = s.point(along);
                let side = direction(s.heading_at(along) + PI / 2.0);
                for offset in [-30.0, 0.0, 30.0] {
                    let (found, beyond) = s.project(on + side * offset);
                    assert!((found - along).abs() < 1e-6);
                    assert_eq!(beyond, Beyond::Within);
                }
            }
            let behind = s.start - direction(s.heading) * 40.0;
            assert_eq!(s.project(behind), (0.0, Beyond::Start));
            let ahead = s.end() + direction(s.heading_at(s.length)) * 40.0;
            assert_eq!(s.project(ahead), (s.length, Beyond::End));
        }
    }

    #[test]
    fn a_biarc_joins_two_poses_without_a_kink() {
        let cases = [
            (DVec2::ZERO, 0.0, DVec2::new(400.0, 30.0), 0.0),
            (DVec2::ZERO, 0.3, DVec2::new(500.0, -80.0), -0.4),
            (DVec2::new(5.0, 5.0), 1.0, DVec2::new(-300.0, 600.0), 2.5),
            (DVec2::ZERO, 0.0, DVec2::new(300.0, 300.0), PI / 2.0),
        ];
        for (start, heading, end, arrive) in cases {
            let all = joins(start, heading, end, arrive);
            assert!(!all.is_empty(), "{end:?}");
            for pieces in all {
                let first = pieces[0];
                assert!(close(first.start, start));
                assert!(turn(first.heading, heading).abs() < 1e-9);
                for pair in pieces.windows(2) {
                    assert!(close(pair[0].end(), pair[1].start));
                    assert!(turn(pair[0].heading_at(pair[0].length), pair[1].heading).abs() < 1e-9);
                }
                let last = pieces.last().unwrap();
                assert!(close(last.end(), end));
                assert!(turn(last.heading_at(last.length), arrive).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn a_single_arc_is_offered_when_it_fits() {
        let all = joins(DVec2::ZERO, 0.0, DVec2::new(200.0, 200.0), PI / 2.0);
        assert_eq!(all[0].len(), 1);
        assert!((all[0][0].radius().unwrap() - 200.0).abs() < 1e-6);
    }

    #[test]
    fn a_slice_follows_the_same_curve() {
        let s = Segment::tangent_to(DVec2::ZERO, 1.0, DVec2::new(-100.0, 600.0))
            .unwrap()
            .with_heights(10.0, 20.0);
        let part = s.slice(100.0, 300.0);
        assert!(close(part.point(50.0), s.point(150.0)));
        assert!((part.height_at(50.0) - s.height_at(150.0)).abs() < 1e-5);
        assert!((part.grade() - s.grade()).abs() < 1e-6);
    }
}
