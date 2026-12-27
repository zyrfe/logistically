//! Towns: plots, land value, growth around stations, population and labour.
//!
//! The landscape is vast and towns are small. A town begins when a station is sited
//! and a townsite is platted around it ([`plat`]); its lots are valued with a
//! breakdown the player can read ([`value`]) and sold by the townsite company
//! ([`sale`]); people come for jobs and build on the lots ([`growth`]); workers take
//! the jobs they can reach and employers learn how well they are staffed ([`labour`]);
//! employers at remote sites can build company towns, and railway construction lives
//! in moving camps ([`company`]). People do not teleport: migration is demand the
//! game satisfies with transport ([`migration`]).
//!
//! - [`world`]: [`Towns`], the store of every town and plot, founding and queries.
//! - [`growth`]: the monthly step and [`Towns::advance`].
//! - [`town`], [`plot`]: the data.
//! - [`geom`]: plan points, footprints and the survey frame.
//! - [`events`]: events (every sum of money among them) and errors.
//! - [`tuning`]: every tunable number.
pub mod company;
pub mod events;
pub mod geom;
pub mod growth;
pub mod labour;
pub mod migration;
pub mod plat;
pub mod plot;
pub mod sale;
pub mod standing;
pub mod town;
pub mod tuning;
pub mod value;
pub mod world;

pub use company::{CampSpec, CompanyTownSpec};
pub use events::{SaleMethod, TownError, TownEvent};
pub use geom::{Footprint, P2, SiteFrame};
pub use growth::{AdvanceReport, Inputs, TownConditions};
pub use labour::{Commute, JobPosting, Shortfall, Skill, Staffing};
pub use migration::{MigrationDemand, MigrationMode, Origin};
pub use plat::PlatPlan;
pub use plot::{Building, BuildingKind, Frontage, Plot, PlotId, PlotUse, Tenure, Zone};
pub use sale::{Bid, Sale};
pub use town::{CompanyTerms, LabourStats, SalePolicy, Town, TownKind};
pub use value::{Market, Nuisance, Valuation, ValueFactor, ValueLine};
pub use world::{TownSite, Towns};
