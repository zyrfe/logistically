//! Trees and rocks as they are drawn from far off, by the ten thousand, melted together into
//! one mesh for a whole piece of country.
//!
//! Each has two shapes. The nearer is made from the species' own `_far` model, with vertices
//! shared between its faces and nothing under it that could only be seen from below. The
//! farther is a [`Speck`]: a peak over a ring of four points, as tall, as wide and of the same
//! colours, six vertices in all. A species with no far model has a speck by the figures the
//! simulation has for it, and is drawn as that at any distance.
use super::models::species_key;
use crate::planting::{Shape, Stock};
use bevy::{platform::collections::HashMap, prelude::*};
use logistically_land::cover::Species;

/// Faces that look down more steeply than this (the upward part of their direction) are left
/// out: the camera is never under a tree this far off.
const UNDERSIDE: f32 = -0.35;
/// Vertices of a tree nearer together than this and of one colour are made one, in metres.
const WELD: f32 = 0.02;
/// Rocks, stumps and piles are drawn together to this many places along each side.
const LUMPS: f32 = 3.0;
/// A square covers less than the circle its corners are on: the ring of a speck is made this
/// much wider than the crown it stands for.
const RING: f32 = 1.12;

/// A tree in the fewest vertices that still have its outline. Lengths are for a tree of size 1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Speck {
    radius: f32,
    /// Heights of the lowest leaves, of where it is widest, and of the top.
    low: f32,
    wide: f32,
    top: f32,
    /// Colours at the widest part and at the top.
    side: [f32; 4],
    peak: [f32; 4],
}

impl Speck {
    /// The speck that comes nearest to a shape.
    fn like(shape: &Shape) -> Option<Speck> {
        let out = |p: &Vec3| p.x.hypot(p.z);
        let radius = shape.positions.iter().map(out).fold(0.0, f32::max);
        let top = shape.positions.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        if radius <= 0.0 || top <= 0.0 {
            return None;
        }
        let points = || shape.positions.iter().zip(&shape.colours);
        let average = |wanted: &dyn Fn(&Vec3) -> bool| {
            let (mut sum, mut height, mut n) = (Vec4::ZERO, 0.0, 0.0f32);
            for (p, c) in points().filter(|(p, _)| wanted(p)) {
                (sum, height, n) = (sum + Vec4::from_array(*c), height + p.y, n + 1.0);
            }
            (n > 0.0).then(|| (height / n, (sum / n).to_array()))
        };
        let (wide, side) = average(&|p| out(p) > 0.6 * radius)?;
        let (_, peak) = average(&|p| p.y > wide + 0.4 * (top - wide)).unwrap_or((top, side));
        let low = points().filter(|(p, _)| out(p) > 0.4 * radius).map(|(p, _)| p.y).fold(wide, f32::min);
        Some(Speck { radius: radius * RING, low, wide, top, side, peak })
    }

    /// What a species is drawn as without a model, by what the simulation knows of it.
    fn of(species: Species) -> Speck {
        let (height, radius) = (species.height(), 0.5 * species.crown());
        let (low, wide) = if species.is_brush() || species.is_conifer() { (0.05, 0.15) } else { (0.25, 0.55) };
        // As the ground worker's forest: dark needles, paler leaves.
        let side = if species.is_conifer() { [0.035, 0.085, 0.045, 1.0] } else { [0.075, 0.135, 0.035, 1.0] };
        let peak = [side[0] * 1.5, side[1] * 1.5, side[2] * 1.4, 1.0];
        Speck { radius: radius * RING, low: low * height, wide: wide * height, top: height, side, peak }
    }

    /// The same with its colours gone so far over to another, from 0 to 1. The top stays as much
    /// lighter than the sides as it was, about that colour.
    pub fn blended(mut self, to: Vec3, by: f32) -> Speck {
        let [side, peak] = [self.side, self.peak].map(|c| Vec4::from_array(c).truncate());
        let middle = (0.5 * (side + peak)).max(Vec3::splat(1e-4));
        let [side, peak] = [side, peak].map(|c| c.lerp(to * (c / middle), by).extend(1.0).to_array());
        (self.side, self.peak) = (side, peak);
        self
    }

    /// Whether its widest part is about on the ground, so that nothing is seen beneath it.
    fn is_peak(&self) -> bool {
        self.wide < 0.3 * self.top
    }

    /// Adds one to a shape: where its foot is, which way it is turned, its size, how much
    /// wider than it should be it is drawn, and what its colours are multiplied by.
    pub fn add_to(&self, shape: &mut Shape, foot: Vec3, turn: f32, size: f32, wider: f32, tint: [f32; 3]) {
        let first = shape.positions.len() as u32;
        let coloured = |c: [f32; 4]| [c[0] * tint[0], c[1] * tint[1], c[2] * tint[2], 1.0];
        let mut put = |at: Vec3, normal: Vec3, colour: [f32; 4]| {
            shape.positions.push(foot + at * size);
            shape.normals.push(normal);
            shape.colours.push(coloured(colour));
        };
        put(Vec3::Y * self.top, Vec3::Y, self.peak);
        for corner in 0..4 {
            let (sin, cos) = (turn + corner as f32 * std::f32::consts::FRAC_PI_2).sin_cos();
            let out = Vec3::new(cos, 0.0, sin);
            put(out * self.radius * wider + Vec3::Y * self.wide, out * 0.6 + Vec3::Y * 0.8, self.side);
        }
        let ring = |corner: u32| first + 1 + corner % 4;
        for corner in 0..4 {
            shape.indices.extend([first, ring(corner + 1), ring(corner)]);
        }
        if !self.is_peak() {
            put(Vec3::Y * self.low, Vec3::Y, self.side);
            for corner in 0..4 {
                shape.indices.extend([first + 5, ring(corner), ring(corner + 1)]);
            }
        }
    }

    fn shape(&self) -> Shape {
        let mut shape = Shape::default();
        self.add_to(&mut shape, Vec3::ZERO, 0.0, 1.0, 1.0, [1.0; 3]);
        shape
    }
}

/// One tree, rock or the like as it is drawn from far off.
pub struct Simple {
    pub shape: Shape,
    pub speck: Option<Speck>,
}

/// All of them.
pub struct Simples {
    trees: Vec<Simple>,
    solids: HashMap<String, Simple>,
}

impl Simples {
    pub fn new(stock: &Stock, solids: impl Iterator<Item = String>) -> Simples {
        let tree = |species: Species| {
            let model = stock.shape(&format!("{}_far", species_key(species))).map(|shape| shared(shape, Join::Near(WELD)));
            let speck = model.as_ref().and_then(Speck::like).unwrap_or_else(|| Speck::of(species));
            let shape = model.filter(|shape| !shape.indices.is_empty()).unwrap_or_else(|| speck.shape());
            Simple { shape, speck: Some(speck) }
        };
        let solids = solids
            .filter_map(|key| {
                let shape = shared(stock.shape(&key)?, Join::Lumps(LUMPS));
                Some((key, Simple { speck: Speck::like(&shape), shape }))
            })
            .collect();
        Simples { trees: Species::ALL.into_iter().map(tree).collect(), solids }
    }

    pub fn tree(&self, species: Species) -> &Simple {
        // `Species::ALL` holds every species, in the order they are declared in.
        &self.trees[species as usize]
    }

    pub fn solid(&self, key: &str) -> Option<&Simple> {
        self.solids.get(key)
    }
}

/// Which vertices of a shape are made one.
#[derive(Clone, Copy)]
enum Join {
    /// Those of one colour within so many metres.
    Near(f32),
    /// All within one of so many parts of its length, breadth and height, of whatever colour.
    Lumps(f32),
}

/// A shape with vertices shared between faces and its underside left off.
fn shared(shape: &Shape, join: Join) -> Shape {
    let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
    for p in &shape.positions {
        (low, high) = (low.min(*p), high.max(*p));
    }
    let key = |i: u32| {
        let (p, c) = (shape.positions[i as usize], shape.colours[i as usize]);
        match join {
            Join::Near(apart) => {
                // Colours are darker toward the foot, which is no reason to keep two apart.
                let hue = if c[1] > 0.0 { ((c[0] / c[1] * 50.0) as i32, (c[2] / c[1] * 50.0) as i32) } else { (0, 0) };
                ((p / apart).round().as_ivec3(), hue)
            }
            Join::Lumps(parts) => {
                (((p - low) / (high - low).max(Vec3::splat(1e-3)) * parts).round().as_ivec3(), (0, 0))
            }
        }
    };
    let mut found = Shape::default();
    let mut counts: Vec<f32> = Vec::new();
    let mut known: HashMap<(IVec3, (i32, i32)), u32> = HashMap::default();
    for face in shape.indices.chunks_exact(3) {
        let corners = [face[0], face[1], face[2]];
        let [a, b, c] = corners.map(|i| shape.positions[i as usize]);
        let across = (b - a).cross(c - a);
        if across.normalize_or(Vec3::Y).y < UNDERSIDE {
            continue;
        }
        let joined = corners.map(|i| {
            *known.entry(key(i)).or_insert_with(|| {
                found.positions.push(Vec3::ZERO);
                found.normals.push(Vec3::ZERO);
                found.colours.push([0.0; 4]);
                counts.push(0.0);
                counts.len() as u32 - 1
            })
        });
        for (n, i) in joined.into_iter().zip(corners) {
            let (n, i) = (n as usize, i as usize);
            found.positions[n] += shape.positions[i];
            // Broad faces count for more.
            found.normals[n] += shape.normals[i] * across.length();
            for (sum, own) in found.colours[n].iter_mut().zip(shape.colours[i]) {
                *sum += own;
            }
            counts[n] += 1.0;
        }
        if joined[0] != joined[1] && joined[1] != joined[2] && joined[2] != joined[0] {
            found.indices.extend(joined);
        }
    }
    for (n, count) in counts.into_iter().enumerate() {
        found.positions[n] /= count;
        found.normals[n] = found.normals[n].normalize_or(Vec3::Y);
        found.colours[n] = found.colours[n].map(|sum| sum / count);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_species_with_no_model_still_has_its_height_and_crown() {
        let simples = Simples::new(&Stock::default(), std::iter::empty());
        for species in Species::ALL {
            let shape = &simples.tree(species).shape;
            let top = shape.positions.iter().map(|p| p.y).fold(0.0, f32::max);
            let out = shape.positions.iter().map(|p| p.x.hypot(p.z)).fold(0.0, f32::max);
            assert_eq!(top, species.height(), "{species:?}");
            assert!((out / species.crown() - 0.5).abs() < 0.1, "{species:?}");
            assert!(shape.indices.iter().all(|i| (*i as usize) < shape.positions.len()));
        }
    }

    #[test]
    fn species_are_found_by_their_place_in_the_list() {
        assert!(Species::ALL.iter().enumerate().all(|(n, species)| *species as usize == n));
    }

    #[test]
    fn a_shape_made_simple_keeps_its_outline_and_loses_its_underside() {
        // A box, each face with corners of its own.
        let corner = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
        let mut shape = Shape::default();
        let faces = [
            [corner(-1., 2., -1.), corner(-1., 2., 1.), corner(1., 2., 1.), corner(1., 2., -1.)],
            [corner(-1., 0., -1.), corner(1., 0., -1.), corner(1., 0., 1.), corner(-1., 0., 1.)],
            [corner(-1., 0., 1.), corner(1., 0., 1.), corner(1., 2., 1.), corner(-1., 2., 1.)],
        ];
        for face in faces {
            let first = shape.positions.len() as u32;
            let normal = (face[1] - face[0]).cross(face[2] - face[0]).normalize();
            shape.positions.extend(face);
            shape.normals.extend([normal; 4]);
            shape.colours.extend([[0.2, 0.4, 0.1, 1.0]; 4]);
            shape.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
        }
        let simple = shared(&shape, Join::Near(0.02));
        assert_eq!((simple.positions.len(), simple.indices.len()), (6, 12), "the top and one side, sharing an edge");
        let speck = Speck::like(&simple).unwrap();
        assert_eq!(speck.top, 2.0);
        assert!((speck.radius - 2f32.sqrt() * RING).abs() < 1e-5);
    }
}
