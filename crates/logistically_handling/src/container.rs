//! Containers as persistent things. A box is first a commodity (manufactured elsewhere,
//! counted in pieces, handled as [`Handling::Container`]); the first time it is handled
//! in a container stack it is given an id and becomes a [`Container`] with its own
//! [`CargoHold`]. From then on it is always somewhere: in a stack, or on a vehicle.
//!
//! The box itself is always counted as one unit of the container commodity in whatever
//! stock or vehicle hold it sits in; the registry only adds identity and contents. That
//! keeps the conservation books simple: a stack's stock says how many boxes are there,
//! a flat wagon's hold says how many it carries, and the registry says which ones.
//! Boxes that arrive without an id ("anonymous": new from the works) are the difference
//! between the count in a stock or hold and the ids the registry has placed there.
use crate::store::StoreId;
use crate::tuning::{CONTAINER_ACCEPTS, CONTAINER_MAX_CUBIC_METRES, CONTAINER_MAX_TONNES};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use logistically_core::{CargoHold, CommodityId, HandlingSet, VehicleId};

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub struct ContainerId(pub u32);

impl ContainerId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum ContainerLocation {
    /// Standing in a container stack.
    Stack(StoreId),
    /// On a vehicle (or any carrier with a vehicle id).
    Vehicle(VehicleId),
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Container {
    pub id: ContainerId,
    pub hold: CargoHold,
    pub location: ContainerLocation,
    /// A stuffing or stripping job is queued for it; it will not be lifted meanwhile.
    pub(crate) job_pending: bool,
}

/// Which boxes a lift order wants.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Pick {
    Empty,
    Loaded,
    Any,
    /// Boxes holding some of this commodity.
    Holding(CommodityId),
}

impl Pick {
    pub fn matches(self, hold: &CargoHold) -> bool {
        match self {
            Pick::Empty => hold.is_empty(),
            Pick::Loaded => !hold.is_empty(),
            Pick::Any => true,
            Pick::Holding(c) => hold.amount(c) > 0.0,
        }
    }

    /// Anonymous boxes are always empty.
    pub fn takes_anonymous(self) -> bool {
        matches!(self, Pick::Empty | Pick::Any)
    }
}

/// Work for yard equipment at a terminal.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum ContainerJob {
    /// Fill the box from a store until it holds `until` units (or is full).
    Stuff {
        container: ContainerId,
        store: StoreId,
        commodity: CommodityId,
        until: f64,
    },
    /// Empty the box into a store.
    Strip {
        container: ContainerId,
        store: StoreId,
    },
}

impl ContainerJob {
    pub fn container(&self) -> ContainerId {
        match *self {
            ContainerJob::Stuff { container, .. } | ContainerJob::Strip { container, .. } => {
                container
            }
        }
    }

    pub fn store(&self) -> StoreId {
        match *self {
            ContainerJob::Stuff { store, .. } | ContainerJob::Strip { store, .. } => store,
        }
    }
}

/// Boxes at a terminal's stacks.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct PoolCount {
    pub empty: u32,
    pub loaded: u32,
}

/// Every container with an id, and indexes by place.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Containers {
    items: Vec<Container>,
    at_stack: BTreeMap<StoreId, Vec<ContainerId>>,
    on_vehicle: BTreeMap<VehicleId, Vec<ContainerId>>,
}

impl Containers {
    pub fn get(&self, id: ContainerId) -> Option<&Container> {
        self.items.get(id.index())
    }

    pub(crate) fn get_mut(&mut self, id: ContainerId) -> Option<&mut Container> {
        self.items.get_mut(id.index())
    }

    pub fn iter(&self) -> impl Iterator<Item = &Container> {
        self.items.iter()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn at_stack(&self, store: StoreId) -> &[ContainerId] {
        self.at_stack.get(&store).map_or(&[], Vec::as_slice)
    }

    pub fn on_vehicle(&self, vehicle: VehicleId) -> &[ContainerId] {
        self.on_vehicle.get(&vehicle).map_or(&[], Vec::as_slice)
    }

    /// Gives an id to a box already counted in a stack's stock.
    pub(crate) fn commission(&mut self, store: StoreId) -> ContainerId {
        let id = ContainerId(self.items.len() as u32);
        self.items.push(Container {
            id,
            hold: CargoHold::new(
                HandlingSet::of(CONTAINER_ACCEPTS),
                CONTAINER_MAX_TONNES,
                CONTAINER_MAX_CUBIC_METRES,
            ),
            location: ContainerLocation::Stack(store),
            job_pending: false,
        });
        self.at_stack.entry(store).or_default().push(id);
        id
    }

    pub(crate) fn place(&mut self, id: ContainerId, to: ContainerLocation) {
        let from = self.items[id.index()].location;
        let list = match from {
            ContainerLocation::Stack(s) => self.at_stack.get_mut(&s),
            ContainerLocation::Vehicle(v) => self.on_vehicle.get_mut(&v),
        };
        if let Some(list) = list
            && let Some(at) = list.iter().position(|&c| c == id)
        {
            list.remove(at);
        }
        match to {
            ContainerLocation::Stack(s) => self.at_stack.entry(s).or_default().push(id),
            ContainerLocation::Vehicle(v) => self.on_vehicle.entry(v).or_default().push(id),
        }
        self.items[id.index()].location = to;
    }

    /// A box with an id at `store` that `pick` wants and that is free to lift.
    pub(crate) fn find_at_stack(&self, store: StoreId, pick: Pick) -> Option<ContainerId> {
        self.at_stack(store).iter().copied().find(|&id| {
            let c = &self.items[id.index()];
            !c.job_pending && pick.matches(&c.hold)
        })
    }

    pub(crate) fn find_on_vehicle(&self, vehicle: VehicleId, pick: Pick) -> Option<ContainerId> {
        self.on_vehicle(vehicle)
            .iter()
            .copied()
            .find(|&id| pick.matches(&self.items[id.index()].hold))
    }
}

/// Whole boxes counted in a stock or hold quantity. Lifts move whole boxes; rounding
/// only absorbs floating-point dust.
pub(crate) fn whole_boxes(quantity: f64) -> u32 {
    quantity.round().max(0.0) as u32
}
