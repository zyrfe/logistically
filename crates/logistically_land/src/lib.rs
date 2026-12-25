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
//! - [`cover`]: the trees and rocks standing on the land, and the stages they go through
//!   as they are cleared.
//! - [`geology`]: earth over rock, and how a cut parts into the two.
//! - [`squares`]: the squares of ground that both are worked out in.
//! - [`clearing`]: which trees and rocks stand in the way of a line, and what becomes of
//!   each.
//! - [`track`]: nodes and edges, and what state each edge is in.
//! - [`world`]: the company, its crews and spoil, and the clock that drives construction.
//! - [`gangs`]: gangs of men, the hours they work, what the weather does to them, which
//!   job each works, and the forecast of when it will all be done.
//! - [`project`]: construction projects, planned and priced before they are started.
//! - [`tally`]: what construction takes, counted alike in estimates and in the work.
//! - [`structure`]: trestles and tunnels, where the track leaves the ground.
//! - [`materials`]: the supplies construction draws on at the railhead.
//! - [`rules`]: every tunable number.
pub mod alignment;
pub mod clearing;
pub mod cover;
pub mod earthworks;
pub mod gangs;
pub mod geology;
pub mod materials;
pub mod noise;
pub mod project;
pub mod rules;
pub mod squares;
pub mod structure;
pub mod tally;
pub mod terrain;
pub mod track;
pub mod world;

pub use alignment::Segment;
pub use clearing::Clearing;
pub use cover::{
    ClearingRules, Cover, CoverRules, Equipment, Form, Kind, Patch, RockStage, SizeClass, Species, Stage, Thing, ThingId,
    Toil, TreeStage, Work,
};
pub use earthworks::{Existing, Formation, Profile, Strip, Survey, Volumes};
pub use gangs::{Forecast, Gang, GangId, GangStatus, HeldUp, JobForecast, ManHours, Stint, WorkPattern};
pub use geology::{Dug, Geology, GeologyRules, Strata};
pub use materials::{Material, Materials};
pub use project::{
    Estimate, MassBalance, OtherWork, PieceEstimate, Planned, Project, ProjectId, ProjectNews, ProjectState, Refusal,
    Warning,
};
pub use rules::{Labour, Outfit, OutfitId, Rules, StructureRates};
pub use squares::{SQUARE, Square, square_middle, square_of, squares_near};
pub use structure::{Bent, Portal, Structure, StructureKind};
pub use tally::{Costs, Tally};
pub use terrain::{CELL, Mark, SampleRect, Sampler, StoredTile, TILE, Terrain, WORLD_HALF};
pub use track::{Edge, EdgeId, EdgeState, End, Node, NodeId, Side, TrackGraph};
pub use world::{
    Anchor, Attach, Built, Company, Event, Job, JobStatus, Piece, Pose, Problem, Proposal,
    Quote, Railhead, TrackPoint, World,
};
