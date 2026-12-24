//! Fixed links: conveyors, aerial ropeways, pipelines, barrow runs and cart or lorry
//! hauls. Each joins two stocks of the same commodity and moves cargo from one to the
//! other at a capacity, over a distance, with a transit delay. Cargo in transit is held
//! in the link (one slot per simulation step of travel) and counted; it does not jump.
//! When the far end is full the link stops, as a belt or a ropeway would, and what is
//! on it waits.
use crate::store::Measure;
use crate::tuning::{EPS, LINK_SPECS, TICK_SECONDS};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use logistically_core::{Handling, Money, StockId, Stocks};

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub struct LinkId(pub u32);

impl LinkId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum LinkKind {
    BarrowRun,
    CartRoad,
    LorryRoad,
    Conveyor,
    CargoRopeway,
    PassengerRopeway,
    Pipeline,
}

impl LinkKind {
    pub const COUNT: usize = 7;
    pub const ALL: [LinkKind; LinkKind::COUNT] = [
        LinkKind::BarrowRun,
        LinkKind::CartRoad,
        LinkKind::LorryRoad,
        LinkKind::Conveyor,
        LinkKind::CargoRopeway,
        LinkKind::PassengerRopeway,
        LinkKind::Pipeline,
    ];

    pub fn spec(self) -> &'static LinkSpec {
        &LINK_SPECS[self as usize]
    }
}

/// One row of the link table.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LinkSpec {
    pub kind: LinkKind,
    pub name: &'static str,
    pub handles: &'static [Handling],
    /// At full staffing, in `measure` per hour.
    pub capacity_per_hour: f64,
    pub measure: Measure,
    pub speed_m_per_s: f64,
    pub max_distance_m: f64,
    pub cost_per_m: Money,
    /// Fuel, fodder and upkeep while moving, excluding wages.
    pub operating_cost_per_hour: Money,
    pub workers: u32,
    pub year: i32,
}

impl LinkSpec {
    pub fn suits(&self, class: Handling) -> bool {
        self.handles.contains(&class)
    }
}

/// What a link did in its last step.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub enum LinkStatus {
    /// Not stepped yet, or empty with nothing to take in.
    #[default]
    Idle,
    Running,
    /// Moving, but the source had less than the link could take.
    SourceShort,
    /// Stopped because the far end has no room.
    DestinationFull,
    /// Stopped because nobody is working it.
    NoStaff,
}

/// A built link.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Link {
    pub kind: LinkKind,
    pub from: StockId,
    pub to: StockId,
    pub distance_m: f64,
    /// In the commodity's units, per step, at full staffing.
    pub(crate) per_tick: f64,
    /// Cargo on the way, oldest first: the front arrives next step.
    pub(crate) slots: VecDeque<f64>,
    pub(crate) staffing: f64,
    pub(crate) status: LinkStatus,
}

impl Link {
    /// Units of the commodity on the way.
    pub fn in_transit(&self) -> f64 {
        self.slots.iter().sum()
    }

    /// How long cargo takes from end to end, rounded to whole simulation steps.
    pub fn transit_seconds(&self) -> i64 {
        self.slots.len() as i64 * TICK_SECONDS
    }

    /// Capacity in the commodity's units per hour at full staffing.
    pub fn capacity_per_hour(&self) -> f64 {
        self.per_tick * 3600.0 / TICK_SECONDS as f64
    }

    pub fn staffing(&self) -> f64 {
        self.staffing
    }

    pub fn status(&self) -> LinkStatus {
        self.status
    }

    pub fn workers_needed(&self) -> u32 {
        self.kind.spec().workers
    }

    /// One step: deliver the front slot, then if it all went in, move everything along
    /// and take in the next load. Returns the fraction of the step it ran, for costing.
    pub(crate) fn tick(&mut self, stocks: &mut Stocks) -> f64 {
        if self.staffing <= 0.0 && self.kind.spec().workers > 0 {
            self.status = LinkStatus::NoStaff;
            return 0.0;
        }
        let front = self.slots.front().copied().unwrap_or(0.0);
        if front > 0.0 {
            let put = stocks.put(self.to, front);
            if put < front {
                self.slots[0] = front - put;
                self.status = LinkStatus::DestinationFull;
                return 0.0;
            }
        }
        self.slots.pop_front();
        let want = self.per_tick * self.staffing;
        let taken = stocks.take(self.from, want);
        self.slots.push_back(taken);
        let moving = taken > 0.0 || self.slots.iter().any(|&q| q > 0.0);
        self.status = if !moving {
            LinkStatus::Idle
        } else if taken + EPS < want {
            LinkStatus::SourceShort
        } else {
            LinkStatus::Running
        };
        if moving { 1.0 } else { 0.0 }
    }
}
