//! A town: its people in households, its plat, its market for land, its workforce,
//! and what kind of settlement it is (an open townsite, a company town, or a moving
//! construction camp).
use crate::geom::{P2, SiteFrame};
use crate::plat::PlatPlan;
use crate::plot::{PlotId, Tenure};
use crate::tuning as t;
use crate::value::{Market, Nuisance};
use serde::{Deserialize, Serialize};
use logistically_core::{GameTime, Money, PartyId, SiteId, TownId};

/// The terms an employer sets in its company town.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct CompanyTerms {
    /// Rent per company house a month, deducted from wages.
    pub rent: Money,
    /// Whether the company runs the store. It guarantees goods however poor the line's
    /// service, and earns the markup, but a dear store breeds unrest.
    pub store: bool,
    /// Store prices over fair prices: 0.25 means a quarter dearer.
    pub store_markup: f64,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum TownKind {
    /// A townsite surveyed and sold by a townsite company; anyone may buy and build.
    Open,
    /// Housing and services an employer built at its works; the employer owns every
    /// plot.
    Company {
        employer: SiteId,
        owner: PartyId,
        terms: CompanyTerms,
    },
    /// A construction camp of single men in bunkhouses, with followers, that moves
    /// with the railhead.
    Camp {
        employer: SiteId,
        owner: PartyId,
        /// When it arrived at its present site.
        arrived: GameTime,
    },
}

/// How a townsite company sells its unsold lots.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum SalePolicy {
    /// Lots sell to settlers at a posted price as they are wanted.
    PriceList,
    /// Lots are only sold at auctions the owner holds.
    AuctionOnly,
    /// Nothing is for sale.
    Withheld,
}

/// A town's workforce this month. Arrays are indexed by [`crate::Skill::index`].
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct LabourStats {
    pub workforce: [f64; 2],
    /// In basic jobs posted by employers.
    pub employed: [f64; 2],
    /// In the town's own shops and trades.
    pub service_employed: f64,
    pub unemployment: f64,
    /// Mean monthly earnings of those in work, dollars.
    pub mean_wage: f64,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Town {
    pub id: TownId,
    pub name: String,
    pub kind: TownKind,
    /// The survey frame: origin at the station (or the works, or the camp), `along`
    /// the track.
    pub frame: SiteFrame,
    pub plan: Option<PlatPlan>,
    /// Whether a line runs through, so plots near it feel the trains.
    pub on_line: bool,
    pub townsite_company: PartyId,
    pub railway: PartyId,
    /// The town's people as a party: buyers of lots and builders of houses.
    pub residents: PartyId,
    pub founded: GameTime,
    /// Who held the land before the plat; additions are bought on the same terms.
    pub tenure: Tenure,
    /// Households. In a camp, a household is one worker.
    pub households: f64,
    /// The most households the town has had.
    pub peak_households: f64,
    pub skilled_share: f64,
    /// Camp followers, in people.
    pub followers: f64,
    pub plots: Vec<PlotId>,
    pub rings: u32,
    pub sale_policy: SalePolicy,
    pub nuisances: Vec<Nuisance>,
    pub market: Market,
    pub labour: LabourStats,
    /// Transport service at the station this month, 0 to 1.
    pub service: f64,
    /// Basic goods available this month, 0 to 1.
    pub goods: f64,
    /// Company towns and camps: 0 calm, 1 on the edge of a strike.
    pub unrest: f64,
    /// People who want to come, as of the last month.
    pub wanted: f64,
    /// Skilled share of those who want to come.
    pub wanted_skilled_share: f64,
    pub abandoned: bool,
}

impl Town {
    pub fn centre(&self) -> P2 {
        self.frame.origin
    }

    pub fn is_camp(&self) -> bool {
        matches!(self.kind, TownKind::Camp { .. })
    }

    /// The employer this settlement houses workers for.
    pub fn housed_for(&self) -> Option<SiteId> {
        match self.kind {
            TownKind::Open => None,
            TownKind::Company { employer, .. } | TownKind::Camp { employer, .. } => Some(employer),
        }
    }

    pub fn people_per_household(&self) -> f64 {
        if self.is_camp() { 1.0 } else { t::HOUSEHOLD_SIZE }
    }

    pub fn workers_per_household(&self) -> f64 {
        if self.is_camp() { 1.0 } else { t::WORKERS_PER_HOUSEHOLD }
    }

    pub fn population(&self) -> f64 {
        self.households * self.people_per_household() + self.followers
    }

    pub fn workforce(&self) -> [f64; 2] {
        let w = self.households * self.workers_per_household();
        [w * (1.0 - self.skilled_share), w * self.skilled_share]
    }
}
