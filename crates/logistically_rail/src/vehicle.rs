//! Vehicle kinds as plain data, and the vehicles themselves.
//!
//! A vehicle is always somewhere: in a train, or in a standing cut. There is no other
//! state, so no vehicle can be lost or conjured.
use crate::CutId;
use serde::{Deserialize, Serialize};
use logistically_core::{CargoHold, HandlingSet, TrainId};

/// Index into the list of vehicle kinds a railway was given.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub struct KindId(pub u32);

impl KindId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// What makes a locomotive go.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Traction {
    /// Power at the rail, kW.
    pub power_kw: f64,
    /// Starting tractive effort, kN. At speed the effort falls to power / speed.
    pub max_tractive_effort_kn: f64,
}

/// Cargo space a kind of wagon or coach is built with.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct HoldSpec {
    pub accepts: HandlingSet,
    pub max_tonnes: f64,
    pub max_cubic_metres: f64,
}

/// A kind of vehicle. Plain data, meant to be loaded from a data file.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct VehicleKind {
    /// Stable name for data files and saves.
    pub key: String,
    pub name: String,
    /// Over buffers, metres.
    pub length: f64,
    /// Empty mass, tonnes.
    pub tare_tonnes: f64,
    /// m/s.
    pub max_speed: f64,
    /// Present on locomotives and powered cars.
    pub traction: Option<Traction>,
    /// Present on wagons and coaches.
    pub hold: Option<HoldSpec>,
}

impl VehicleKind {
    pub(crate) fn is_valid(&self) -> bool {
        let good = |x: f64| x.is_finite() && x > 0.0;
        good(self.length)
            && self.tare_tonnes.is_finite()
            && self.tare_tonnes >= 0.0
            && good(self.max_speed)
            && self
                .traction
                .is_none_or(|t| t.power_kw >= 0.0 && t.max_tractive_effort_kn >= 0.0)
    }
}

/// Where a vehicle is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Whereabouts {
    Train(TrainId),
    Cut(CutId),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Vehicle {
    pub kind: KindId,
    pub hold: CargoHold,
    pub whereabouts: Whereabouts,
}
