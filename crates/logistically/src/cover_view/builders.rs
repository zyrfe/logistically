//! Working out what to draw of the woods, on threads of its own.
//!
//! The land is cut into pieces of five sizes ([`Piece`]). The smallest is one of the
//! simulation's squares and is answered with a list of models to stand in it; each of the
//! others is answered with one mesh of everything that stands there. Both are made from a
//! copy of the land as it stood ([`Copied`]), so that the game never waits for one.
use super::{
    PLAN,
    models::{Patterns, Placed, ground_look, own_chance},
    simple::Speck,
};
use crate::{
    ground::land::look,
    origin::{Pose, spot},
    planting::{Shape, Yards},
};
use bevy::{
    asset::RenderAssetUsages,
    camera::primitives::Aabb,
    math::{DVec2, DVec3},
    mesh::{AttributeQuantization, MeshAttributeCompressionFlags, MeshCompressionArgs},
    platform::collections::HashSet,
    prelude::*,
};
use logistically_land::{
    Cover, Square, Terrain,
    cover::{Form, Kind, Species, Stage, Thing, TreeStage},
    square_middle,
    squares::SQUARE,
};
use std::{
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, mpsc},
    time::Duration,
};

/// Threads that work on this: all the machine has but this many, and never fewer or more
/// than these.
const THREADS_SPARED: usize = 4;
const BUILDERS: (usize, usize) = (2, 4);

/// A piece of the land, `side` squares each way, counted from the middle of the map. Those of
/// size 0 hold models, the rest one mesh; those of size 1 cover the same ground as those of
/// size 0, and each size after that four of the size before.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Piece {
    pub size: u8,
    pub x: i32,
    pub z: i32,
}

impl Piece {
    /// The largest size there is.
    pub const LARGEST: u8 = 4;

    /// The piece of a size that a square is in.
    pub fn of(size: u8, square: Square) -> Piece {
        let side = Piece { size, x: 0, z: 0 }.side();
        Piece { size, x: square.0.div_euclid(side), z: square.1.div_euclid(side) }
    }

    /// Squares along one side of it.
    pub fn side(self) -> i32 {
        1 << self.size.saturating_sub(1)
    }

    /// Metres along one side of it.
    pub fn across(self) -> f64 {
        f64::from(self.side()) * SQUARE
    }

    /// Its north-west corner.
    pub fn corner(self) -> DVec2 {
        DVec2::new(self.x.into(), self.z.into()) * self.across()
    }

    pub fn middle(self) -> DVec2 {
        self.corner() + 0.5 * self.across()
    }

    /// The four pieces of the next size down that make it up.
    pub fn quarters(self) -> [Piece; 4] {
        let (size, x, z) = (self.size - 1, self.x * 2, self.z * 2);
        [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dz)| Piece { size, x: x + dx, z: z + dz })
    }

    pub fn squares(self) -> impl Iterator<Item = Square> {
        let side = self.side();
        let (x, z) = (self.x * side, self.z * side);
        (0..side).flat_map(move |i| (0..side).map(move |j| (x + i, z + j)))
    }

    pub fn holds(self, square: Square) -> bool {
        Piece::of(self.size, square) == self
    }

    /// How far the nearest part of it is from a point, in metres, if its ground lies at about
    /// this height.
    pub fn distance(self, eye: DVec3, ground: f32) -> f32 {
        let near = eye.xz().clamp(self.corner(), self.corner() + self.across());
        spot(near, ground).distance(eye) as f32
    }
}

/// The land as it stood when it was copied, with everything needed to draw what is on it.
#[derive(Clone)]
pub struct Copied {
    pub terrain: Arc<Terrain>,
    pub cover: Arc<Cover>,
    pub yards: Yards,
    pub patterns: Arc<Patterns>,
    /// Which copy this is, counted up by one with each; and of which world.
    pub stamp: u64,
    pub world: u32,
}

/// What the threads are to do: the piece wanted most last.
#[derive(Default)]
struct Orders {
    land: Option<Copied>,
    wanted: Vec<Piece>,
    /// Pieces being built, or built and not yet collected.
    taken: HashSet<Piece>,
    /// Copies done with. Letting go of all that was worked out from one takes a while, so
    /// that too is done here.
    done_with: Vec<Copied>,
}

/// A piece as it was built, and from which copy of the land.
pub struct Made {
    pub piece: Piece,
    pub stamp: u64,
    pub world: u32,
    /// The state of the forest that copy had: see [`Cover::revision`].
    pub revision: u64,
    pub built: Built,
}

pub struct Built {
    /// About how high its ground lies.
    pub ground: f32,
    /// How the worked ground in each of its squares looked: only those with any.
    pub looks: Vec<(Square, u64)>,
    /// The models, for a piece of size 0.
    pub placed: Vec<Placed>,
    /// The mesh, for any other, unless nothing stands there; and its vertices.
    pub mesh: Option<(Mesh, Aabb)>,
    pub vertices: usize,
}

pub struct Builders {
    orders: Arc<(Mutex<Orders>, Condvar)>,
    made: Mutex<mpsc::Receiver<Made>>,
}

impl Default for Builders {
    fn default() -> Builders {
        let orders: Arc<(Mutex<Orders>, Condvar)> = Arc::default();
        let (send, made) = mpsc::channel();
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
        for n in 0..threads.saturating_sub(THREADS_SPARED).clamp(BUILDERS.0, BUILDERS.1) {
            let (orders, send) = (orders.clone(), send.clone());
            let work = move || {
                loop {
                    let (land, piece) = next(&orders);
                    let made = Made {
                        piece,
                        stamp: land.stamp,
                        world: land.world,
                        revision: land.cover.revision(),
                        built: build(&land, piece),
                    };
                    if send.send(made).is_err() {
                        return;
                    }
                }
            };
            if let Err(why) = std::thread::Builder::new().name(format!("Woods {n}")).spawn(work) {
                warn!("No thread to work out the woods on: {why}");
            }
        }
        Builders { orders, made: Mutex::new(made) }
    }
}

/// Waits until there is something to do, and takes it.
fn next((shared, woken): &(Mutex<Orders>, Condvar)) -> (Copied, Piece) {
    let mut orders = shared.lock().unwrap_or_else(PoisonError::into_inner);
    loop {
        let old = std::mem::take(&mut orders.done_with);
        if !old.is_empty() {
            drop(orders);
            drop(old);
            orders = shared.lock().unwrap_or_else(PoisonError::into_inner);
            continue;
        }
        if let (Some(land), Some(piece)) = (orders.land.clone(), orders.wanted.pop()) {
            orders.taken.insert(piece);
            return (land, piece);
        }
        orders = woken.wait(orders).unwrap_or_else(PoisonError::into_inner);
    }
}

impl Builders {
    fn orders(&self) -> MutexGuard<'_, Orders> {
        self.orders.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Puts these in place of whatever was ordered before and has not been begun, the most
    /// wanted first. Answers with how many are on order or being built.
    pub fn order(&self, land: Option<Copied>, wanted: impl DoubleEndedIterator<Item = Piece>) -> usize {
        let mut orders = self.orders();
        orders.wanted = wanted.rev().filter(|piece| !orders.taken.contains(piece)).collect();
        let other = land.as_ref().map(|land| (land.world, land.stamp));
        if orders.land.as_ref().map(|land| (land.world, land.stamp)) != other {
            let old = std::mem::replace(&mut orders.land, land);
            orders.done_with.extend(old);
        }
        let count = orders.wanted.len() + orders.taken.len();
        drop(orders);
        if count > 0 || other.is_none() {
            self.orders.1.notify_all();
        }
        count
    }

    /// The next piece that is built, waiting for it no longer than so long.
    pub fn collect(&self, patience: Duration) -> Option<Made> {
        let made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        let made = if patience.is_zero() { made.try_recv().ok() } else { made.recv_timeout(patience).ok() }?;
        self.orders().taken.remove(&made.piece);
        Some(made)
    }
}

/// Whether a thing is drawn at all: one that has been worked on always is.
fn shows(thing: &Thing, land: &Copied) -> bool {
    !thing.stage.is_untouched() || land.yards.may_stand(&land.terrain, thing.at, thing.radius() * 0.8)
}

/// Whether something is drawn in the pieces of a size that show only part of what is there.
/// A thing drawn in one size is drawn in every smaller.
fn is_drawn(thing: &Thing, size: u8) -> bool {
    let share = PLAN[usize::from(size)].share;
    match (thing.kind, thing.stage) {
        (Kind::Tree(Species::Snag), _) => false,
        (Kind::Tree(species), Stage::Tree(TreeStage::Standing)) => {
            // What is low is lost against the ground sooner.
            let low = species.is_brush() || species.is_sapling();
            (!low || size <= 2) && own_chance(thing, 24) < share
        }
        (Kind::Tree(_), _) => false,
        (Kind::Rock(form), stage) => size <= 2 && stage.is_untouched() && matches!(form, Form::LargeBoulder | Form::Outcrop),
    }
}

/// The colour the ground has for the tops of a square's trees when they are too far off to be
/// drawn themselves.
fn forest_colour(land: &Copied, square: Square) -> Vec3 {
    let at = square_middle(square);
    look(land.cover.woodland(), at.x, at.y, land.terrain.height_at(at.x, at.y), 0.0, SQUARE as f32).crowns
}

fn build(land: &Copied, piece: Piece) -> Built {
    let terrain = &*land.terrain;
    let mut looks = Vec::new();
    let mut placed = Vec::new();
    let mut shape = Shape::default();
    let middle = piece.middle();
    let plan = &PLAN[usize::from(piece.size)];
    let local = |at: DVec3| (at - spot(middle, 0.0)).as_vec3();
    for square in piece.squares() {
        let look = ground_look(terrain, square);
        if look != 0 {
            looks.push((square, look));
        }
        let mut things = land.cover.things_in(terrain, square);
        things.retain(|thing| (piece.size <= 1 || is_drawn(thing, piece.size)) && shows(thing, land));
        match piece.size {
            0 => placed.extend(land.patterns.near(&things, terrain)),
            1 => {
                for (simple, pose, tint) in land.patterns.simple(&things, terrain) {
                    let Pose { at, turn, scale } = pose;
                    shape.add(&simple.shape, Transform { translation: local(at), rotation: turn, scale }, tint);
                }
            }
            _ => {
                let forest = forest_colour(land, square);
                for thing in &things {
                    let speck: Option<Speck> = match thing.kind {
                        Kind::Tree(species) => land.patterns.tree(species).speck,
                        Kind::Rock(_) => land.patterns.rock(thing).and_then(|rock| rock.speck),
                    };
                    let Some(speck) = speck else { continue };
                    let foot = local(spot(thing.at, terrain.height_at(thing.at.x, thing.at.y) - plan.sunk));
                    let wider = if thing.is_tree() { plan.wider } else { 1.0 };
                    let speck = if thing.is_tree() { speck.blended(forest, plan.blended) } else { speck };
                    speck.add_to(&mut shape, foot, thing.turn, thing.size, wider, land.patterns.tint(thing));
                }
            }
        }
    }
    let ground = terrain.height_at(middle.x, middle.y).max(0.0);
    let vertices = shape.positions.len();
    let mesh = shape.into_mesh(RenderAssetUsages::RENDER_WORLD).map(|(mesh, bounds)| (packed(mesh), bounds));
    Built { ground, looks, placed, mesh, vertices }
}

/// The mesh in little more than half the room: 24 bytes a vertex and not 40.
fn packed(mesh: Mesh) -> Mesh {
    let args = MeshCompressionArgs {
        compress_indices: true,
        // Eight bits would do for the eye, but not for dark greens in linear light.
        quantize_attributes: (&[(Mesh::ATTRIBUTE_COLOR.id, AttributeQuantization::Unorm16)]).into(),
        // Not the positions: in this version of the engine a mesh kept only by the renderer
        // loses the bounds they would have to be unpacked by, and is drawn as nothing.
        compress_attributes: MeshAttributeCompressionFlags::COMPRESS_NORMAL,
    };
    mesh.compressed_mesh(&args).unwrap_or_else(|(mesh, _)| mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_fit_together() {
        let square = (-7, 12);
        for size in 0..=Piece::LARGEST {
            let piece = Piece::of(size, square);
            assert!(piece.holds(square) && piece.squares().any(|s| s == square), "{piece:?}");
            assert_eq!(piece.squares().count() as i32, piece.side() * piece.side());
            let middle = square_middle(square);
            assert!(piece.corner().cmplt(middle).all() && (piece.corner() + piece.across()).cmpgt(middle).all());
            if size > 1 {
                let mut parts: Vec<Square> = piece.quarters().into_iter().flat_map(Piece::squares).collect();
                let mut whole: Vec<Square> = piece.squares().collect();
                parts.sort_unstable();
                whole.sort_unstable();
                assert_eq!(parts, whole);
            }
        }
        assert_eq!(Piece::of(0, square).across(), Piece::of(1, square).across());
    }

    #[test]
    fn a_piece_overhead_is_as_far_as_it_is_high() {
        let piece = Piece { size: 2, x: 0, z: 0 };
        assert_eq!(piece.distance(DVec3::new(100.0, 700.0, 100.0), 200.0), 500.0);
        assert_eq!(piece.distance(DVec3::new(-300.0, 600.0, 100.0), 200.0), 500.0);
    }
}
