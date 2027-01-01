//! The land and the line: procedural terrain that can be dug and filled, free-form track
//! alignments, the earthworks that fit one to the other, the track graph, and the
//! construction that turns a plan into open track.
//!
//! Plan coordinates are metres, `x` east and `z` south; in a [`glam::DVec2`] the `y`
//! field holds `z`. Heights are metres above the sea.
//!
//! - [`noise`] and [`terrain`]: the ground. A deterministic generator gives the untouched
//!   land anywhere; only tiles that have been dug or filled are stored.
//! - [`relief`]: the shape of the country at large: coasts, mountain belts, plains.
//! - [`watercourses`]: rivers and lakes fitted to the ground and cut into it.
//! - [`alignment`]: one piece of track centreline, a straight or a circular arc on a
//!   steady grade.
//! - [`earthworks`]: fitting the ground to an alignment, and measuring what that moves.
//! - [`cover`]: the trees and rocks standing on the land, and the stages they go through
//!   as they are cleared.
//! - [`forest`]: what grows where by nature, from the climate and the lie of the ground.
//! - [`openings`]: ground that towns and farms keep open.
//! - [`woodland`]: the forest as it is now, with what is open, cut and growing back.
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
//! - [`linework`]: culverts, walls, drains, sheds and the rest that is built along a line.
//! - [`practice`]: the engineering practice of the time in numbers: what can be built when,
//!   what it takes and what it costs to keep.
//! - [`appraisal`]: a planned line laid out for a decision: works, other ways of building
//!   them, upkeep, time, and what its shape costs the trains.
//! - [`choices`]: the different ways of carrying a line over, through and along the ground,
//!   and which was chosen.
//! - [`rules`]: every other tunable number.
pub mod alignment;
pub mod appraisal;
pub mod choices;
pub mod clearing;
pub mod cover;
pub mod earthworks;
pub mod forest;
pub mod gangs;
pub mod geology;
pub mod lie;
pub mod linework;
pub mod materials;
pub mod noise;
pub mod openings;
pub mod practice;
pub mod project;
pub mod relief;
pub mod rules;
pub mod squares;
pub mod structure;
pub mod tally;
pub mod terrain;
pub mod track;
pub mod watercourses;
pub mod woodland;
pub mod world;

pub use alignment::Segment;
pub use appraisal::{
    Appraisal, Critical, Keeping, Kept, OverYears, Shape, Stretch, Terms, Way, Weighed, by_category,
};
pub use choices::{Build, CannotChoose, Country, Crossing, Offer, Site, SiteKind, WhyNot};
pub use clearing::Clearing;
pub use cover::{
    Changed, ClearingRules, Cover, CoverRules, Cut, Equipment, Form, Kind, Patch, REGION, Region, RockStage, SizeClass,
    Species, Stage, Thing, ThingId, Toil, TreeStage, Want, Work, region_of,
};
pub use earthworks::{Existing, Formation, Profile, Strip, Survey, Volumes};
pub use forest::{Biome, Footing, Forest, ForestRules, Stand};
pub use gangs::{Forecast, Gang, GangId, GangStatus, HeldUp, JobForecast, ManHours, Stint, WorkPattern};
pub use geology::{Dug, Geology, GeologyRules, Strata};
pub use lie::{Earth, Section};
pub use linework::{Category, Danger, LineWork, WorkKind};
pub use materials::{Material, Materials};
pub use openings::{Opening, SettledGrid};
pub use practice::{Bill, Limit, Placed, Practice, Quantity, Upkeep};
pub use project::{
    Brought, Estimate, MassBalance, OtherWork, PieceEstimate, Planned, Project, ProjectId, ProjectNews, ProjectState, Refusal,
    Warning,
};
pub use rules::{Labour, Outfit, OutfitId, Rules, StructureRates};
pub use squares::{SQUARE, Square, square_middle, square_of, squares_near};
pub use structure::{Bent, Design, Portal, Structure, StructureKind};
pub use tally::{Costs, Tally};
pub use terrain::{CELL, Mark, SampleRect, Sampler, StoredTile, TILE, Terrain, WORLD_HALF};
pub use track::{Edge, EdgeId, EdgeState, End, Node, NodeId, Side, TrackGraph};
pub use watercourses::{Water, WaterKind, Watercourses};
pub use woodland::{BLOCK, BLOCK_HECTARES, RegrowthRules, StandState, Standing, Woodland};
pub use world::{
    Anchor, Attach, Built, Company, Event, Job, JobStatus, Piece, Pose, Problem, Proposal,
    Quote, Railhead, TrackPoint, World,
};
