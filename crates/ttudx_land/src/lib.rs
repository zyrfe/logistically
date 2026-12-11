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
//! - [`rules`]: every tunable number.
pub mod alignment;
pub mod earthworks;
pub mod noise;
pub mod rules;
pub mod terrain;
pub mod track;
pub mod world;

pub use alignment::Segment;
pub use earthworks::{Formation, Survey, Volumes};
pub use rules::Rules;
pub use terrain::{CELL, Mark, SampleRect, Sampler, StoredTile, TILE, Terrain, WORLD_HALF};
pub use track::{Edge, EdgeId, EdgeState, End, Node, NodeId, Side, TrackGraph};
pub use world::{Anchor, Company, Event, Job, JobStatus, Problem, Proposal, World};
