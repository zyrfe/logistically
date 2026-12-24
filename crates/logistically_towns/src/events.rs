//! What the towns subsystem tells the rest of the game: events (including every sum of
//! money, for the ledger to book) and errors.
use crate::migration::Origin;
use crate::plot::{BuildingKind, PlotId};
use crate::geom::P2;
use serde::{Deserialize, Serialize};
use std::fmt;
use logistically_core::{Money, PartyId, SiteId, TownId};

/// How a plot changed hands.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum SaleMethod {
    /// At the seller's posted price.
    PriceList,
    /// At auction, to the highest bidder.
    Auction,
    /// A private offer the seller accepted.
    Offer,
    /// Given, not sold: lots deeded to a railway for bringing the depot.
    Gift,
}

/// Something that happened in a town. Money is never moved here: amounts are reported
/// for the ledger to book, payer and payee named.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum TownEvent {
    TownFounded {
        town: TownId,
        at: P2,
        plots: u32,
        rejected_water: u32,
        rejected_slope: u32,
    },
    AdditionPlatted {
        town: TownId,
        ring: u32,
        plots: u32,
        rejected_water: u32,
        rejected_slope: u32,
    },
    /// The townsite company bought the land under a new plat. `seller` is `None` when
    /// it was bought from the government.
    LandAcquired {
        town: TownId,
        buyer: PartyId,
        seller: Option<PartyId>,
        hectares: f64,
        price: Money,
    },
    PlotSold {
        town: TownId,
        plot: PlotId,
        seller: PartyId,
        buyer: PartyId,
        price: Money,
        method: SaleMethod,
    },
    Built {
        town: TownId,
        plot: PlotId,
        kind: BuildingKind,
        owner: PartyId,
    },
    BuildingAbandoned {
        town: TownId,
        plot: PlotId,
        kind: BuildingKind,
    },
    TownAbandoned {
        town: TownId,
    },
    /// An employer paid for housing and services at a company town or camp.
    CompanyHousingBuilt {
        town: TownId,
        owner: PartyId,
        houses: u32,
        store: bool,
        cost: Money,
    },
    /// A month's rent and store profit from a company town, payable by its residents
    /// to its owner.
    CompanyIncome {
        town: TownId,
        owner: PartyId,
        rent: Money,
        store: Money,
    },
    Strike {
        town: TownId,
        employer: SiteId,
    },
    CampMoved {
        camp: TownId,
        owner: PartyId,
        from: P2,
        to: P2,
        cost: Money,
    },
    /// A camp moved on and some of its followers stayed to make a town.
    TownLeftBehind {
        camp: TownId,
        town: TownId,
        households: f64,
    },
    MigrantsArrived {
        town: TownId,
        from: Origin,
        people: u32,
    },
    /// People who left a town by their own means (road, wagon, on foot), not by any
    /// transport the game runs.
    MigrantsLeft {
        town: TownId,
        people: f64,
    },
}

/// Why a request was refused.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum TownError {
    UnknownTown(TownId),
    UnknownPlot(PlotId),
    /// A number was not finite, negative where it must not be, or otherwise unusable.
    BadInput(&'static str),
    /// The station or site is in water.
    InWater,
    /// The survey found no buildable lot.
    NothingBuildable,
    /// The plot is not owned by a townsite company or railway offering it.
    NotForSale(PlotId),
    NotVacant(PlotId),
    NoBids,
    ReserveNotMet {
        best: Money,
    },
    OfferTooLow {
        asking: Money,
    },
    NotACamp(TownId),
    NotACompanyTown(TownId),
    TownAbandoned(TownId),
    TimeWentBackwards,
}

impl fmt::Display for TownError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TownError::UnknownTown(t) => write!(f, "no town {}", t.0),
            TownError::UnknownPlot(p) => write!(f, "no plot {}", p.0),
            TownError::BadInput(what) => write!(f, "bad input: {what}"),
            TownError::InWater => write!(f, "the site is in water"),
            TownError::NothingBuildable => write!(f, "no buildable land at the site"),
            TownError::NotForSale(p) => write!(f, "plot {} is not for sale", p.0),
            TownError::NotVacant(p) => write!(f, "plot {} is built on", p.0),
            TownError::NoBids => write!(f, "no bids"),
            TownError::ReserveNotMet { best } => write!(f, "best bid {best} below reserve"),
            TownError::OfferTooLow { asking } => write!(f, "offer below asking price {asking}"),
            TownError::NotACamp(t) => write!(f, "town {} is not a camp", t.0),
            TownError::NotACompanyTown(t) => write!(f, "town {} is not a company town", t.0),
            TownError::TownAbandoned(t) => write!(f, "town {} is abandoned", t.0),
            TownError::TimeWentBackwards => write!(f, "time went backwards"),
        }
    }
}

impl std::error::Error for TownError {}
