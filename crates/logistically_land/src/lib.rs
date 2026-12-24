//! The land and the line: procedural terrain that can be dug and filled, free-form track
//! alignments, the earthworks that fit one to the other, the track graph, and the
//! construction that turns a plan into open track.
//!
//! Plan coordinates are metres, `x` east and `z` south; in a [`glam::DVec2`] the `y`
//! field holds `z`. Heights are metres above the sea.
//!
//! - [`noise`] and [`terrain`]: the ground. A deterministic generator gives the untouched
//!   land anywhere; only tiles that have been dug or filled are stored.
//! - [`alignment`]: one piece of track centreline, a straight or a circular arc on a
//!   steady grade.
//! - [`earthworks`]: fitting the ground to an alignment, and measuring what that moves.
//! - [`track`]: nodes and edges, and what state each edge is in.
//! - [`world`]: the company, its crews and spoil, and the clock that drives construction.
//! - [`structure`]: trestles and tunnels, where the track leaves the ground.
//! - [`materials`]: the supplies construction draws on at the railhead.
//! - [`rules`]: every tunable number.
pub mod alignment;
pub mod earthworks;
pub mod materials;
pub mod noise;
pub mod rules;
pub mod structure;
pub mod terrain;
pub mod track;
pub mod world;

pub use alignment::Segment;
pub use earthworks::{Existing, Formation, Survey, Volumes};
pub use materials::{Material, Materials};
pub use rules::{Rules, StructureRates};
pub use structure::{Bent, Portal, Structure, StructureKind};
pub use terrain::{CELL, Mark, SampleRect, Sampler, StoredTile, TILE, Terrain, WORLD_HALF};
pub use track::{Edge, EdgeId, EdgeState, End, Node, NodeId, Side, TrackGraph};
pub use world::{
    Anchor, Attach, Built, Company, Event, Job, JobStatus, Piece, Pose, Problem, Proposal,
    Quote, Railhead, TrackPoint, World,
};
