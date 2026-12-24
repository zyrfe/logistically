//! Transfer equipment: the gangs, chutes, trestles, elevators, cranes, pumps and dumpers
//! that move cargo between a store and a vehicle (or a container). Each kind's rate,
//! handling classes, crew, costs and year are data in [`crate::tuning`]. An installed
//! piece of equipment is a [`Machine`]; it works one vehicle or container at a time.
use crate::store::{Measure, StoreKind};
use crate::tuning::EQUIPMENT_SPECS;
use serde::{Deserialize, Serialize};
use logistically_core::{Handling, Money};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum EquipmentKind {
    ShovelGang,
    PorterGang,
    HandCrane,
    CattleRamp,
    PlatformEdge,
    Chute,
    Tipple,
    Trestle,
    GrainElevator,
    SteamCrane,
    SteamPump,
    GantryCrane,
    RotaryDumper,
    Forklift,
    FloodLoader,
    ContainerCrane,
    ReachStacker,
}

impl EquipmentKind {
    pub const COUNT: usize = 17;
    pub const ALL: [EquipmentKind; EquipmentKind::COUNT] = [
        EquipmentKind::ShovelGang,
        EquipmentKind::PorterGang,
        EquipmentKind::HandCrane,
        EquipmentKind::CattleRamp,
        EquipmentKind::PlatformEdge,
        EquipmentKind::Chute,
        EquipmentKind::Tipple,
        EquipmentKind::Trestle,
        EquipmentKind::GrainElevator,
        EquipmentKind::SteamCrane,
        EquipmentKind::SteamPump,
        EquipmentKind::GantryCrane,
        EquipmentKind::RotaryDumper,
        EquipmentKind::Forklift,
        EquipmentKind::FloodLoader,
        EquipmentKind::ContainerCrane,
        EquipmentKind::ReachStacker,
    ];

    pub fn spec(self) -> &'static EquipmentSpec {
        &EQUIPMENT_SPECS[self as usize]
    }
}

/// One row of the equipment table.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct EquipmentSpec {
    pub kind: EquipmentKind,
    pub name: &'static str,
    /// Classes it can work. `Container` here means it can lift boxes (`lifts_per_hour`).
    pub handles: &'static [Handling],
    /// Can put cargo into a vehicle or container.
    pub loads: bool,
    /// Can take cargo out of one.
    pub unloads: bool,
    /// Rate for loose cargo at full staffing, in `measure` per hour.
    pub rate_per_hour: f64,
    pub measure: Measure,
    /// Container boxes lifted per hour at full staffing; zero if it cannot lift them.
    pub lifts_per_hour: f64,
    /// Crew at full staffing.
    pub workers: u32,
    pub build_cost: Money,
    /// Fuel and upkeep while working, excluding wages (labour is paid elsewhere).
    pub operating_cost_per_hour: Money,
    pub year: i32,
    /// Store kinds it can draw from or deliver into.
    pub stores: &'static [StoreKind],
    /// Only works vehicles that empty through doors in the floor.
    pub needs_bottom_doors: bool,
    pub needs_containerisation: bool,
}

impl EquipmentSpec {
    pub fn handles(&self, class: Handling) -> bool {
        self.handles.contains(&class)
    }

    pub fn works_store(&self, kind: StoreKind) -> bool {
        self.stores.contains(&kind)
    }

    pub fn lifts(&self) -> bool {
        self.lifts_per_hour > 0.0
    }
}

/// What a vehicle offers to equipment beyond its hold. The caller knows the wagon type;
/// this crate does not depend on the trains crate.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub struct Fittings {
    /// Hopper doors in the floor, so it can be dropped over a trestle or pit.
    pub bottom_doors: bool,
}

impl Fittings {
    pub const NONE: Fittings = Fittings {
        bottom_doors: false,
    };
    pub const BOTTOM_DUMP: Fittings = Fittings { bottom_doors: true };
}

/// Where equipment stands in a terminal.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Place {
    /// At a loading spot, working vehicles.
    Spot(crate::terminal::SpotId),
    /// In the yard, stuffing and stripping containers.
    Yard,
}

/// An installed piece of equipment and what it is working on.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Machine {
    pub kind: EquipmentKind,
    /// The vehicle (at a spot) or container (in the yard) it is working, by raw id.
    /// Sticky across steps, so a machine does not hop between part-done wagons.
    pub(crate) current: Option<u32>,
    /// Part of a box lift done, in lifts.
    pub(crate) lift_progress: f64,
}

impl Machine {
    pub(crate) fn new(kind: EquipmentKind) -> Self {
        Machine {
            kind,
            current: None,
            lift_progress: 0.0,
        }
    }

    pub fn spec(&self) -> &'static EquipmentSpec {
        self.kind.spec()
    }
}
