//! Terminals: loading spots along a track, each with some wagon positions, the stores it
//! can reach and the equipment standing at it, plus a yard for container work. Also the
//! vocabulary for working vehicles: the [`Order`] a caller gives for each vehicle, the
//! [`Berth`] that says where a vehicle stands, and the [`BerthReport`] that says what
//! happened and, if nothing did, exactly why.
use crate::container::{ContainerId, ContainerJob, Pick};
use crate::equipment::{Fittings, Machine};
use crate::store::StoreId;
use serde::{Deserialize, Serialize};
use logistically_core::{CargoHold, CommodityId, GameTime, Handling, SiteId, VehicleId};

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub struct TerminalId(pub u32);

impl TerminalId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// A loading spot, numbered within its terminal.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub struct SpotId(pub u16);

impl SpotId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// A place along the track where vehicles are worked.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Spot {
    /// How many vehicles can stand here to be worked at once.
    pub positions: u16,
    pub(crate) stores: Vec<StoreId>,
    pub(crate) machines: Vec<Machine>,
}

impl Spot {
    pub fn stores(&self) -> &[StoreId] {
        &self.stores
    }

    pub fn machines(&self) -> &[Machine] {
        &self.machines
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Terminal {
    pub site: SiteId,
    pub(crate) spots: Vec<Spot>,
    /// Every store attached to this terminal, whether or not a spot reaches it.
    pub(crate) stores: Vec<StoreId>,
    /// Equipment for stuffing and stripping containers.
    pub(crate) yard: Vec<Machine>,
    pub(crate) staffing: f64,
    pub(crate) jobs: Vec<ContainerJob>,
    pub(crate) pool_target: Option<u32>,
}

impl Terminal {
    pub(crate) fn new(site: SiteId) -> Self {
        Terminal {
            site,
            spots: Vec::new(),
            stores: Vec::new(),
            yard: Vec::new(),
            staffing: 1.0,
            jobs: Vec::new(),
            pool_target: None,
        }
    }

    pub fn spots(&self) -> &[Spot] {
        &self.spots
    }

    pub fn stores(&self) -> &[StoreId] {
        &self.stores
    }

    pub fn yard(&self) -> &[Machine] {
        &self.yard
    }

    /// Fraction of the full crew at work, from zero to one.
    pub fn staffing(&self) -> f64 {
        self.staffing
    }

    pub fn container_jobs(&self) -> &[ContainerJob] {
        &self.jobs
    }

    /// Crew for every machine here at full staffing.
    pub fn workers_needed(&self) -> u32 {
        self.spots
            .iter()
            .flat_map(|s| s.machines.iter())
            .chain(self.yard.iter())
            .map(|m| m.spec().workers)
            .sum()
    }
}

/// What to do with one vehicle. Orders are stateless targets ("until the hold has this
/// much"), so the caller can hand the same order every call and time slicing cannot
/// change the outcome.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Order {
    /// Load until the hold has `until` units of the commodity or is full.
    Load { commodity: CommodityId, until: f64 },
    /// Unload everything, or only one commodity. Container boxes are left alone: they
    /// come off with [`Order::LiftOff`].
    Unload { commodity: Option<CommodityId> },
    /// Lift boxes on until the vehicle carries `until` of them or is full.
    LiftOn { pick: Pick, until: u32 },
    /// Lift off every box that matches.
    LiftOff { pick: Pick },
    /// Nothing to do: the vehicle is only standing here.
    Hold,
}

impl Order {
    /// Load the commodity until the hold is full.
    pub fn fill(commodity: CommodityId) -> Order {
        Order::Load {
            commodity,
            until: f64::INFINITY,
        }
    }

    /// Unload everything loose.
    pub fn empty() -> Order {
        Order::Unload { commodity: None }
    }
}

/// A vehicle standing at a spot, handed over by the caller for one call to
/// [`crate::HandlingWorld::advance`]. The hold stays the caller's; this crate only
/// changes its load.
#[derive(Debug)]
pub struct Berth<'a> {
    pub terminal: TerminalId,
    pub spot: SpotId,
    /// From zero, less than the spot's `positions`.
    pub position: u16,
    pub vehicle: VehicleId,
    pub hold: &'a mut CargoHold,
    pub fittings: Fittings,
    pub order: Order,
}

/// Why a vehicle is not being worked.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Blocked {
    /// The vehicle cannot take this cargo at all (a hopper offered oil).
    HoldRefuses { commodity: CommodityId },
    /// No store at this spot holds this commodity.
    NoStore { commodity: CommodityId },
    /// No equipment at this spot can do this job for this handling class.
    NoEquipment { handling: Handling },
    /// Equipment is here but needs fittings the vehicle lacks (a trestle needs bottom
    /// doors).
    WagonNotFitted,
    /// Equipment is here but none of it can work the store that holds the cargo
    /// (a shovel gang cannot dig out a silo).
    NoEquipmentForStore { store: StoreId },
    StoreEmpty { store: StoreId },
    StoreFull { store: StoreId },
    NoStaff,
    /// Containers are not yet a technology, or no container commodity is set.
    ContainersLocked,
    /// No box here matches the lift order.
    NoContainer,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum BerthStatus {
    /// The order is satisfied (or the hold is full, for loading).
    Done,
    /// Equipment worked it during the last step.
    Working,
    /// Workable, but every suitable machine is busy with another vehicle.
    Waiting,
    Blocked(Blocked),
}

/// What happened to one berth during a call, in the order the berths were given.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct BerthReport {
    pub vehicle: VehicleId,
    pub status: BerthStatus,
    /// Units of cargo (or boxes) moved in or out during this call.
    pub moved: f64,
    /// When the order was completed, if during this call.
    pub finished_at: Option<GameTime>,
}

/// What one call to [`crate::HandlingWorld::advance`] did.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Report {
    pub berths: Vec<BerthReport>,
    /// Container jobs finished during this call.
    pub finished_jobs: Vec<(TerminalId, ContainerId)>,
    /// Simulation steps run.
    pub ticks: u32,
}
