//! Typed handles. Each is an index its owning subsystem hands out; nothing here says
//! what it indexes into.
use serde::{Deserialize, Serialize};

macro_rules! id {
    ($(#[$doc:meta])* $name:ident, $inner:ty) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
        pub struct $name(pub $inner);

        impl $name {
            pub fn index(self) -> usize {
                self.0 as usize
            }
        }
    };
}

id!(
    /// A kind of cargo, as listed in a [`crate::Catalog`].
    CommodityId,
    u16
);
id!(
    /// Anyone who can own, owe or sign: the player's company, a business, a town.
    PartyId,
    u32
);
id!(
    /// A place where things are made, used, stored or handled: a mine, a mill, a depot.
    SiteId,
    u32
);
id!(
    /// One [`crate::Stock`] in a [`crate::Stocks`] book.
    StockId,
    u32
);
id!(
    /// A settlement.
    TownId,
    u32
);
id!(
    /// A train: an ordered set of vehicles moving as one.
    TrainId,
    u32
);
id!(
    /// One locomotive, wagon or coach. It exists somewhere on the network for as long as
    /// it exists at all.
    VehicleId,
    u32
);
