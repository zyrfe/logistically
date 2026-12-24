//! Plots of land: their footprint, frontage, owner, zoning, use, what stands on them,
//! and the tenure land is held under before a town exists.
use crate::geom::Footprint;
use crate::tuning;
use serde::{Deserialize, Serialize};
use logistically_core::{GameTime, Money, PartyId, TownId};

/// A plot, as handed out by [`crate::Towns`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub struct PlotId(pub u32);

impl PlotId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// Who held land before a townsite was surveyed on it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Tenure {
    /// Government land, bought at the statutory price per acre.
    PublicDomain,
    /// Land granted to a railway in aid of construction.
    RailwayGrant { holder: PartyId },
    /// A settler's or speculator's claim, bought out at a premium.
    PrivateClaim { claimant: PartyId },
}

/// What the plat intends a plot for.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Zone {
    Residential,
    Commercial,
    Industrial,
    Civic,
    Railway,
}

/// What a plot is used for now.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum PlotUse {
    Vacant,
    Residential,
    Commercial,
    Industrial,
    Civic,
    Railway,
}

/// Which street or track a plot faces.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Frontage {
    MainStreet,
    SideStreet,
    /// On the right-of-way with room for a siding.
    Track,
}

/// The kinds of building towns put up. All small: towns here are small.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum BuildingKind {
    House,
    /// A store or office with the keeper's family above.
    Shop,
    Church,
    School,
    Hall,
    /// Warehouse, elevator, workshop: built by a business, not by the town.
    Works,
    Depot,
    /// A camp bunkhouse, tent row or bunk cars.
    Bunkhouse,
    CompanyHouse,
    CompanyStore,
}

impl BuildingKind {
    pub fn use_of(self) -> PlotUse {
        match self {
            BuildingKind::House | BuildingKind::CompanyHouse | BuildingKind::Bunkhouse => {
                PlotUse::Residential
            }
            BuildingKind::Shop | BuildingKind::CompanyStore => PlotUse::Commercial,
            BuildingKind::Church | BuildingKind::School | BuildingKind::Hall => PlotUse::Civic,
            BuildingKind::Works => PlotUse::Industrial,
            BuildingKind::Depot => PlotUse::Railway,
        }
    }

    /// Family households it houses (bunkhouses count workers instead; see
    /// [`BuildingKind::workers_housed`]).
    pub fn households(self) -> f64 {
        match self {
            BuildingKind::House | BuildingKind::CompanyHouse | BuildingKind::Shop => 1.0,
            _ => 0.0,
        }
    }

    pub fn workers_housed(self) -> f64 {
        match self {
            BuildingKind::Bunkhouse => f64::from(tuning::BUNKHOUSE_WORKERS),
            _ => 0.0,
        }
    }

    /// What the building adds to the plot's assessed value, in dollars.
    pub fn value(self) -> f64 {
        match self {
            BuildingKind::House | BuildingKind::CompanyHouse => tuning::HOUSE_VALUE,
            BuildingKind::Shop | BuildingKind::CompanyStore => tuning::SHOP_VALUE,
            BuildingKind::Church | BuildingKind::School | BuildingKind::Hall => {
                tuning::CIVIC_VALUE
            }
            BuildingKind::Works => tuning::WORKS_VALUE,
            BuildingKind::Depot => tuning::DEPOT_VALUE,
            BuildingKind::Bunkhouse => tuning::BUNKHOUSE_VALUE,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Building {
    pub kind: BuildingKind,
    pub built: GameTime,
    /// Whether anyone lives or works in it this month.
    pub occupied: bool,
    /// Consecutive months it has stood empty.
    pub months_empty: u32,
}

/// One plot of land in a town.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Plot {
    pub id: PlotId,
    pub town: TownId,
    pub footprint: Footprint,
    pub frontage: Frontage,
    pub zone: Zone,
    pub owner: PartyId,
    pub building: Option<Building>,
    /// Steepest slope measured on the plot when it was surveyed.
    pub slope: f64,
    /// Walking distance to the station along the street grid, metres.
    pub walk_to_station: f64,
    pub siding_access: bool,
    /// Assessed value (land and improvements) at the last monthly assessment.
    pub assessed: Money,
    /// Location premiums that only change with the ground or nuisances: cached so the
    /// monthly assessment is cheap. See [`crate::value`].
    pub(crate) location_premium: f64,
}

impl Plot {
    pub fn current_use(&self) -> PlotUse {
        self.building.map_or(PlotUse::Vacant, |b| b.kind.use_of())
    }

    pub fn is_vacant(&self) -> bool {
        self.building.is_none()
    }
}
