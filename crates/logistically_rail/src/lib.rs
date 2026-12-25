//! Trains on the network: vehicles, consists, blocks, signals, routing, movement.
//!
//! - [`network`]: nodes, edges, signals and named locations, filled in by the game as
//!   track opens.
//! - [`vehicle`]: vehicle kinds as plain data, and vehicles, which are always in a train
//!   or a standing cut.
//! - [`extent`]: the stretch of track a train or cut stands on.
//! - [`route`]: path finding by travel time over directed edges.
//! - [`physics`]: tractive effort, resistance and braking.
//! - [`conditions`]: snow, ice and closures, set on edges from outside.
//! - [`plan`]: when a train would be where, worked out without running it.
//! - `phase`: how a train runs next, shared by the movement and the planner.
//! - [`railway`]: the [`Railway`] itself: its public API, orders, events and queries.
//! - `interlock`: reservation of track units, blocks and signal aspects; the safety core.
//! - `dispatch`: who waits where on single track, so trains do not wedge each other.
//! - `movement`: the event-driven stepping of trains through time.
//! - `split`: splitting an edge in two, and putting signals in, under running trains.
//! - [`signalling`]: the signals the railway places itself at junctions.
//! - [`rules`]: every tunable number.
pub mod conditions;
mod dispatch;
pub mod extent;
mod interlock;
mod movement;
pub mod network;
mod phase;
pub mod physics;
pub mod plan;
pub mod railway;
pub mod route;
pub mod rules;
pub mod signalling;
mod split;
pub mod vehicle;

pub use conditions::EdgeCondition;
pub use extent::{Extent, Piece};
pub use network::{
    Dir, DirEdge, Edge, EdgeId, EdgeSpec, End, Location, LocationId, Network, NetworkError, Node,
    NodeId, Side, Signal, SignalId, SignalKind, TrackPos,
};
pub use physics::Consist;
pub use plan::{Call, CallTimes, EdgePass, PlanError, RunPlan};
pub use railway::{
    Aspect, Cut, CutId, Destination, Event, Holder, Keep, Order, RailError, Railway, Timed,
    TrainStatus, VehiclePlace,
};
pub use route::{Route, Step};
pub use rules::Rules;
pub use signalling::SignalState;
pub use vehicle::{BrakeKind, Brakes, HoldSpec, KindId, Traction, Vehicle, VehicleKind, Whereabouts};

