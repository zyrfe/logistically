//! Plan geometry: points in world metres and the oriented rectangles plots occupy, plus
//! the local frame a townsite is surveyed in (along and across the track).
use serde::{Deserialize, Serialize};
use std::ops::{Add, Sub};

/// A point or vector in plan, metres: `x` east, `z` south.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct P2 {
    pub x: f64,
    pub z: f64,
}

impl P2 {
    pub const fn new(x: f64, z: f64) -> Self {
        P2 { x, z }
    }

    pub fn scale(self, k: f64) -> P2 {
        P2::new(self.x * k, self.z * k)
    }

    pub fn dot(self, o: P2) -> f64 {
        self.x * o.x + self.z * o.z
    }

    pub fn length(self) -> f64 {
        self.dot(self).sqrt()
    }

    pub fn distance(self, o: P2) -> f64 {
        (self - o).length()
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.z.is_finite()
    }
}

impl Add for P2 {
    type Output = P2;
    fn add(self, o: P2) -> P2 {
        P2::new(self.x + o.x, self.z + o.z)
    }
}

impl Sub for P2 {
    type Output = P2;
    fn sub(self, o: P2) -> P2 {
        P2::new(self.x - o.x, self.z - o.z)
    }
}

/// A plot's footprint: a rectangle with one side on its street.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Footprint {
    pub centre: P2,
    /// Unit vector from the plot's centre toward the street it fronts.
    pub facing: P2,
    /// Width along the street, metres.
    pub frontage: f64,
    /// Depth back from the street, metres.
    pub depth: f64,
}

impl Footprint {
    pub fn area(&self) -> f64 {
        self.frontage * self.depth
    }

    /// The middle of the front edge, where the plot meets its street.
    pub fn front_point(&self) -> P2 {
        self.centre + self.facing.scale(self.depth / 2.0)
    }

    /// Corners, front-left first, going round.
    pub fn corners(&self) -> [P2; 4] {
        let f = self.facing.scale(self.depth / 2.0);
        let side = P2::new(-self.facing.z, self.facing.x).scale(self.frontage / 2.0);
        let c = self.centre;
        [
            c + f + side,
            c + f - side,
            c - f - side,
            c - f + side,
        ]
    }
}

/// The surveyor's frame at a station: `u` along the track, `v` across it, origin at
/// the station.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct SiteFrame {
    pub origin: P2,
    /// Unit vector along the track.
    pub along: P2,
    /// Unit vector across the track (the along vector turned a quarter right).
    pub across: P2,
}

impl SiteFrame {
    /// `heading` is the track's direction in radians, measured from east toward south.
    pub fn new(origin: P2, heading: f64) -> Self {
        let along = P2::new(heading.cos(), heading.sin());
        SiteFrame {
            origin,
            along,
            across: P2::new(-along.z, along.x),
        }
    }

    pub fn to_world(&self, u: f64, v: f64) -> P2 {
        self.origin + self.along.scale(u) + self.across.scale(v)
    }

    pub fn dir_to_world(&self, du: f64, dv: f64) -> P2 {
        self.along.scale(du) + self.across.scale(dv)
    }

    pub fn to_local(&self, p: P2) -> (f64, f64) {
        let d = p - self.origin;
        (d.dot(self.along), d.dot(self.across))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_site_frame_round_trips() {
        let frame = SiteFrame::new(P2::new(100.0, -50.0), 0.7);
        let p = frame.to_world(30.0, -12.0);
        let (u, v) = frame.to_local(p);
        assert!((u - 30.0).abs() < 1e-9 && (v + 12.0).abs() < 1e-9);
    }

    #[test]
    fn a_footprint_front_point_lies_on_its_street_side() {
        let fp = Footprint {
            centre: P2::new(0.0, 0.0),
            facing: P2::new(0.0, -1.0),
            frontage: 8.0,
            depth: 40.0,
        };
        assert_eq!(fp.front_point(), P2::new(0.0, -20.0));
        assert!((fp.area() - 320.0).abs() < 1e-9);
        let c = fp.corners();
        assert!((c[0].distance(c[1]) - 8.0).abs() < 1e-9);
        assert!((c[1].distance(c[2]) - 40.0).abs() < 1e-9);
    }
}
