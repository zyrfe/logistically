//! Countries made up for trying the survey and the towns: skies, grounds, and water that
//! is simply said to be there.
#![allow(dead_code)]
use glam::DVec2;
use logistically_core::{Conditions, GameTime, Ground, Normals, Sky};
use logistically_region::{ByMonth, Crossing, Field, Source, WaterKind, Waters};

/// A sky given by its normals alone.
pub struct Climate<F: Fn(f64, f64, f64) -> Normals>(pub F);

impl<F: Fn(f64, f64, f64) -> Normals> Sky for Climate<F> {
    fn conditions(&self, _time: GameTime, _x: f64, _z: f64, _elevation: f64) -> Conditions {
        Conditions::FAIR
    }

    fn normals(&self, x: f64, z: f64, elevation: f64) -> Normals {
        (self.0)(x, z, elevation)
    }
}

/// A year with this mean, this much colder in January and warmer in July, and the same
/// rain every month.
pub fn year(mean: f64, swing: f64, yearly_rain: f64) -> Normals {
    Normals {
        temperature: std::array::from_fn(|m| mean - swing * (std::f64::consts::TAU * m as f64 / 12.0).cos()),
        precipitation: [yearly_rain / 12.0; 12],
    }
}

pub fn desert() -> Normals {
    year(20.0, 11.0, 80.0)
}

pub fn temperate() -> Normals {
    year(10.0, 10.0, 800.0)
}

pub fn cold_upland() -> Normals {
    year(-2.0, 15.0, 500.0)
}

pub struct River {
    pub course: Vec<DVec2>,
    pub flow: ByMonth,
}

impl River {
    /// The nearest point of the course.
    pub fn nearest(&self, at: DVec2) -> DVec2 {
        let mut best = self.course[0];
        for leg in self.course.windows(2) {
            let along = leg[1] - leg[0];
            let t = ((at - leg[0]).dot(along) / along.length_squared()).clamp(0.0, 1.0);
            let point = leg[0] + along * t;
            if point.distance_squared(at) < best.distance_squared(at) {
                best = point;
            }
        }
        best
    }

    fn width(&self, month: usize) -> f32 {
        4.8 * self.flow.0[month].sqrt()
    }
}

/// Rivers, round lakes, and the nearest sea to each square of a coarse grid.
#[derive(Default)]
pub struct Drawn {
    pub rivers: Vec<River>,
    pub lakes: Vec<(DVec2, f64, ByMonth)>,
    /// Salt lakes, which the contract has answered as sea.
    pub salt: Vec<(DVec2, f64)>,
    pub sea: Option<Field<Option<DVec2>>>,
}

impl Drawn {
    /// Finds the sea wherever the ground is below it.
    pub fn with_sea(mut self, ground: &dyn Ground, half: f64) -> Drawn {
        let mut sea = Field::from_fn(half, 2048.0, |at| (ground.height(at.x, at.y) < 0.0).then_some(at));
        // Each cell takes the nearest that a neighbour knows of, until nothing changes.
        let mut waiting: Vec<(usize, usize)> =
            (0..sea.side()).flat_map(|z| (0..sea.side()).map(move |x| (x, z))).filter(|c| sea.get(c.0, c.1).is_some()).collect();
        while !waiting.is_empty() {
            let mut next = Vec::new();
            for (x, z) in waiting {
                let shore = sea.get(x, z).expect("only cells that know a shore wait");
                let round: Vec<_> = sea.neighbours(x, z).collect();
                for (nx, nz, _) in round {
                    let here = sea.centre(nx, nz);
                    if here.distance(shore) < sea.get(nx, nz).map_or(30_000.0, |s| s.distance(here) - 1.0) {
                        *sea.get_mut(nx, nz) = Some(shore);
                        next.push((nx, nz));
                    }
                }
            }
            waiting = next;
        }
        self.sea = Some(sea);
        self
    }
}

impl Waters for Drawn {
    fn sources(&self, at: DVec2, reach: f64) -> Vec<Source> {
        let mut found: Vec<Source> = Vec::new();
        let mut add = |kind, point: DVec2, flow| {
            let distance = point.distance(at);
            if distance <= reach {
                found.push(Source { kind, at: point, distance, flow });
            }
        };
        for river in &self.rivers {
            add(WaterKind::River, river.nearest(at), river.flow);
        }
        for &(middle, radius, flow) in &self.lakes {
            let off = at - middle;
            add(WaterKind::Lake, middle + off.clamp_length_max(radius), flow);
        }
        for &(middle, radius) in &self.salt {
            add(WaterKind::Sea, middle + (at - middle).clamp_length_max(radius), ByMonth::ZERO);
        }
        if let Some(shore) = self.sea.as_ref().and_then(|s| *s.at(at)?) {
            add(WaterKind::Sea, shore, ByMonth::ZERO);
        }
        found.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        found
    }

    fn crossings(&self, from: DVec2, to: DVec2) -> Vec<Crossing> {
        let mut met = Vec::new();
        let line = to - from;
        for river in &self.rivers {
            for leg in river.course.windows(2) {
                let along = leg[1] - leg[0];
                let turn = line.perp_dot(along);
                if turn == 0.0 {
                    continue;
                }
                let t = (leg[0] - from).perp_dot(along) / turn;
                let u = (leg[0] - from).perp_dot(line) / turn;
                if (0.0..=1.0).contains(&t) && (0.0..1.0).contains(&u) {
                    met.push(Crossing {
                        kind: WaterKind::River,
                        at: from + line * t,
                        along: line.length() * t,
                        width: ByMonth(std::array::from_fn(|m| river.width(m))),
                        depth: ByMonth(std::array::from_fn(|m| 0.3 * river.flow.0[m].powf(0.4))),
                        flow: river.flow,
                    });
                }
            }
        }
        met.sort_by(|a, b| a.along.total_cmp(&b.along));
        met
    }

    fn is_water(&self, at: DVec2) -> bool {
        self.lakes.iter().any(|(middle, radius, _)| middle.distance(at) < *radius)
            || self.salt.iter().any(|(middle, radius)| middle.distance(at) < *radius)
            || self.rivers.iter().any(|r| r.nearest(at).distance(at) < f64::from(r.flow.most()).sqrt() * 2.4)
    }
}

/// Smooth hills and hollows from -1 to 1, `size` metres from one to the next.
pub fn hills(x: f64, z: f64, size: f64, seed: u64) -> f64 {
    let (x, z) = (x / size, z / size);
    let (x0, z0) = (x.floor(), z.floor());
    let post = |dx: f64, dz: f64| {
        let mut h = seed ^ ((x0 + dx) as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        h = (h ^ (h >> 29)).wrapping_mul(0xBF58_476D_1CE4_E5B9) ^ ((z0 + dz) as i64 as u64).wrapping_mul(0x94D0_49BB_1331_11EB);
        h = (h ^ (h >> 31)).wrapping_mul(0xD6E8_FEB8_6659_FD93);
        (h >> 11) as f64 / (1u64 << 52) as f64 - 1.0
    };
    let ease = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (tx, tz) = (ease(x - x0), ease(z - z0));
    let north = post(0.0, 0.0) * (1.0 - tx) + post(1.0, 0.0) * tx;
    let south = post(0.0, 1.0) * (1.0 - tx) + post(1.0, 1.0) * tx;
    north * (1.0 - tz) + south * tz
}

/// Hills on hills, each half as large and `rough` as high as the last.
pub fn fractal(x: f64, z: f64, size: f64, octaves: u32, rough: f64, seed: u64) -> f64 {
    (0..octaves).map(|k| rough.powi(k as i32) * hills(x, z, size / f64::from(1 << k), seed + u64::from(k))).sum()
}

/// A country with something of everything, 1,048 km across at full size: a sea to the west,
/// mountains toward the east, wet in the north-west and desert in the south-east, colder to
/// the north, two rivers that cross it and one that fails in summer.
pub struct Country {
    pub half: f64,
    pub waters: Drawn,
}

impl Country {
    pub fn new(half: f64) -> Country {
        let at = |x: f64, z: f64| DVec2::new(x, z) * half;
        // A course from one end to the other by way of the points between, with bends.
        let course = |ends: &[(f64, f64)], seed: u64| {
            let mut points = Vec::new();
            for leg in ends.windows(2) {
                let (from, to) = (at(leg[0].0, leg[0].1), at(leg[1].0, leg[1].1));
                let across = (to - from).perp().normalize();
                for k in 0..16 {
                    let t = f64::from(k) / 16.0;
                    let p = from.lerp(to, t);
                    let bend = 0.035 * half * hills(p.x, p.y, 0.07 * half, seed) * (4.0 * t * (1.0 - t)).min(1.0);
                    points.push(p + across * bend);
                }
            }
            points.push(at(ends[ends.len() - 1].0, ends[ends.len() - 1].1));
            points
        };
        let snowmelt = |mean: f32| ByMonth([0.5, 0.5, 0.7, 1.2, 2.0, 2.2, 1.4, 0.9, 0.7, 0.6, 0.6, 0.6].map(|m| m * mean));
        let fails = ByMonth([6.0, 8.0, 12.0, 9.0, 3.0, 0.5, 0.0, 0.0, 0.0, 0.0, 1.0, 4.0]);
        let mut waters = Drawn {
            rivers: vec![
                River { course: course(&[(0.75, 0.75), (0.45, 0.6), (0.1, 0.5), (-0.3, 0.3), (-0.85, 0.2)], 5), flow: snowmelt(350.0) },
                River { course: course(&[(0.7, -0.4), (0.2, -0.3), (-0.2, -0.45), (-0.85, -0.35)], 6), flow: snowmelt(500.0) },
                River { course: course(&[(0.3, 0.95), (0.15, 0.75), (0.1, 0.5)], 7), flow: fails },
                River { course: course(&[(0.1, 0.05), (-0.1, 0.15), (-0.3, 0.3)], 8), flow: snowmelt(60.0) },
            ],
            ..Drawn::default()
        };
        let country = Country { half, waters: Drawn::default() };
        waters = waters.with_sea(&|x: f64, z: f64| country.bare(x, z) as f32, half);
        Country { half, waters }
    }

    /// The ground before the rivers have cut into it.
    fn bare(&self, x: f64, z: f64) -> f64 {
        let (u, v) = (x / self.half, z / self.half);
        let coast = 0.82 + 0.14 * fractal(x, z, 0.25 * self.half, 4, 0.55, 21);
        let rise = 500.0 * (u + coast);
        let up = ((u - 0.35 - 0.15 * v) / 0.4).clamp(0.0, 1.0);
        rise.min(900.0) + (30.0 * (u + coast).clamp(0.0, 1.0) + 900.0 * up) * fractal(x, z, 0.06 * self.half, 6, 0.5, 3)
            + 1100.0 * up * up
    }

    pub fn sky(&self) -> Climate<impl Fn(f64, f64, f64) -> Normals + '_> {
        Climate(move |x, z, elevation| {
            let (u, v) = (x / self.half, z / self.half);
            let dry = (0.5 + 0.35 * u + 0.45 * v + 0.12 * fractal(x, z, 0.4 * self.half, 2, 0.5, 40)).clamp(0.0, 1.0);
            let rain = 60.0 + 1000.0 * (1.0 - dry).powf(1.4);
            year(9.0 + 9.0 * v - 0.0065 * elevation, 11.0 + 3.0 * u, rain + 0.08 * elevation)
        })
    }
}

impl Ground for Country {
    fn height(&self, x: f64, z: f64) -> f32 {
        let bare = self.bare(x, z);
        let at = DVec2::new(x, z);
        let mut height = bare;
        for river in &self.waters.rivers {
            let near = river.nearest(at);
            let off = near.distance(at);
            if off < 30_000.0 && bare > 0.0 {
                let bed = (0.35 * 500.0 * (near.x / self.half + 0.8)).max(1.0);
                let t = ((off - 1000.0) / 29_000.0).clamp(0.0, 1.0).powf(0.8);
                height = height.min(bed + 5.0 * (off / 1000.0).min(1.0) + (bare - bed).max(0.0) * t);
            }
        }
        height as f32
    }
}
