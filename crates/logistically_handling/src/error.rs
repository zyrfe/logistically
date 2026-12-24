//! What can be wrong with a request to this crate. Every public function that takes ids
//! or numbers from outside checks them and answers with one of these instead of
//! panicking.
use crate::container::ContainerId;
use crate::store::StoreId;
use crate::terminal::{SpotId, TerminalId};
use std::fmt;
use logistically_core::{CommodityId, Handling, StockId, VehicleId};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum HandlingError {
    NoSuchStore(StoreId),
    NoSuchTerminal(TerminalId),
    NoSuchSpot(TerminalId, SpotId),
    NoSuchLink(u32),
    NoSuchContainer(ContainerId),
    /// A stock id is not in the book handed over (or the book is not the one used to
    /// build this world).
    NoSuchStock(StockId),
    NoSuchCommodity(CommodityId),
    /// Not invented yet in the current technology year.
    NotYetAvailable { year: i32 },
    ContainersLocked,
    /// The kind cannot handle this class of cargo.
    Unsuitable(Handling),
    /// Footprint outside the kind's limits, or not a number.
    BadFootprint { min_m2: f64, max_m2: f64 },
    BadDistance { max_m: f64 },
    /// A fraction outside zero to one.
    BadFraction(f64),
    /// A quantity that is not a number.
    BadQuantity(f64),
    /// A store needs at least one commodity, and each only once.
    BadCommodityList,
    /// The two ends of a link hold different commodities, or are the same stock.
    MismatchedEnds,
    PositionOutOfRange { terminal: TerminalId, spot: SpotId, position: u16 },
    PositionTaken { terminal: TerminalId, spot: SpotId, position: u16 },
    VehicleTwice(VehicleId),
    TimeWentBackwards,
    StoreNotAtTerminal(StoreId),
    /// The store has no compartment for this commodity.
    StoreLacksCommodity(StoreId, CommodityId),
    ContainerNotHere(ContainerId),
    JobPending(ContainerId),
    NoSuchJob(ContainerId),
    /// Boxes move with lift orders, not load and unload orders.
    UseLiftOrders,
    /// This equipment works vehicles, or only containers, and cannot stand there.
    WrongPlace,
}

impl fmt::Display for HandlingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for HandlingError {}
