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
    /// Weight on the driving wheels, tonnes, which limits the pull to what the rail will
    /// take. Not given: the rail is taken to be able to bear the full effort when dry.
    #[serde(default)]
    pub drivers_tonnes: Option<f64>,
}

/// What works a vehicle's brakes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum BrakeKind {
    /// Wound on by hand, by a brakeman who has to get to it.
    Hand,
    /// Worked from the engine by air. It needs a locomotive that also has it (for the
    /// pump) and nothing but vehicles that have it in between; otherwise it is wound on
    /// by hand. Westinghouse's straight air brake reached passenger trains from 1869;
    /// freight trains waited for the automatic brake, mostly until the 1890s.
    Air,
}

/// A vehicle's brakes.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Brakes {
    pub kind: BrakeKind,
    /// The weight the shoes are set for, tonnes: no more than the vehicle's empty weight,
    /// or the wheels would slide when it is empty. Zero on an engine with a pump but no
    /// brakes on its own wheels, as was usual in 1870.
    pub braked_tonnes: f64,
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
    /// Not given: the vehicle says nothing about brakes. A train in which no vehicle does
    /// brakes at `Rules::braking`.
    #[serde(default)]
    pub brakes: Option<Brakes>,
}

impl VehicleKind {
    pub(crate) fn is_valid(&self) -> bool {
        let good = |x: f64| x.is_finite() && x > 0.0;
        let weight = |x: f64| x.is_finite() && x >= 0.0;
        good(self.length)
            && self.tare_tonnes.is_finite()
            && self.tare_tonnes >= 0.0
            && good(self.max_speed)
            && self
                .traction
                .is_none_or(|t| t.power_kw >= 0.0 && t.max_tractive_effort_kn >= 0.0 && t.drivers_tonnes.is_none_or(weight))
            && self.brakes.is_none_or(|b| weight(b.braked_tonnes))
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
