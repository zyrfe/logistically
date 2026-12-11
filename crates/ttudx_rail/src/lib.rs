//! Trains on the network: vehicles, consists, blocks, signals, routing, movement.
//!
//! - [`network`]: nodes, edges, signals and named locations, filled in by the game as
//!   track opens.
//! - [`vehicle`]: vehicle kinds as plain data, and vehicles, which are always in a train
//!   or a standing cut.
//! - [`extent`]: the stretch of track a train or cut stands on.
//! - [`route`]: path finding by travel time over directed edges.
//! - [`physics`]: tractive effort, resistance and braking.
//! - [`railway`]: the [`Railway`] itself: its public API, orders, events and queries.
//! - `interlock`: reservation of track units, blocks and signal aspects; the safety core.
//! - `movement`: the event-driven stepping of trains through time.
//! - [`rules`]: every tunable number.
pub mod extent;
mod interlock;
mod movement;
pub mod network;
pub mod physics;
pub mod railway;
pub mod route;
pub mod rules;
pub mod vehicle;

pub use extent::{Extent, Piece};
pub use network::{
    Dir, DirEdge, Edge, EdgeId, EdgeSpec, End, Location, LocationId, Network, NetworkError, Node,
    NodeId, Side, Signal, SignalId, SignalKind, TrackPos,
};
pub use railway::{
    Aspect, Cut, CutId, Destination, Event, Holder, Keep, Order, RailError, Railway, Timed,
    TrainStatus, VehiclePlace,
};
pub use route::{Route, Step};
pub use rules::Rules;
pub use vehicle::{HoldSpec, KindId, Traction, Vehicle, VehicleKind, Whereabouts};

