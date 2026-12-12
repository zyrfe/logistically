//! Businesses, their needs and rates, proposals and contracts, ownership, the ledger.
//!
//! - [`business`]: a business, what it needs moved, who owns it, what it takes to get a
//!   prospect going, and the site status the game reports for it.
//! - [`pricing`]: how a business prices what it offers a carrier, from its own
//!   economics and its alternatives, never from distance hauled.
//! - [`deal`]: the composable terms model: clauses, terms, proposals and deals.
//! - [`shapes`]: ready-made deals drawn from historical practice.
//! - [`judge`]: how a counterparty accepts, counters or rejects a proposal.
//! - [`economy`]: the whole economy: inputs, `advance`, settlement and outputs.
//! - [`ledger`]: accounts, categorised entries, statements, loans and bonds.
//! - [`tuning`]: every tunable number.
pub mod business;
pub mod deal;
pub mod economy;
pub mod judge;
pub mod ledger;
pub mod pricing;
mod settle;
pub mod shapes;
pub mod tuning;

pub use business::{
    Business, BusinessId, BusinessSpec, Direction, Holding, Need, Policy, Requirement, SiteStatus,
    Stage, StockLevel,
};
pub use deal::{
    Clause, Condition, Counterparty, Deal, DealId, DealStatus, Flow, Proposal, ProposalId,
    ProposalStatus, PublicBody, ShareBase, Side, Terms,
};
pub use economy::{Delivery, Economy, Event, Negotiation};
pub use judge::{Objection, Reason, Verdict};
pub use ledger::{Bond, BondId, Category, Entry, Ledger, Loan, LoanId, Statement, Totals};
pub use pricing::{AltTable, AltTransport, Offer};

/// A finite, non-negative number: a quantity, a length, a factor.
pub(crate) fn is_quantity(x: f64) -> bool {
    x.is_finite() && x >= 0.0
}

/// What can go wrong when asking the economy to do something.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EconomyError {
    NegativeAmount,
    UnknownBusiness,
    UnknownParty,
    UnknownDeal,
    UnknownProposal,
    /// The proposal is no longer open.
    ProposalClosed,
    /// The party does not control the business.
    NotInControl,
    /// The seller does not hold that many shares.
    NotEnoughShares,
    /// The business is not for sale in its present state.
    NotForSale,
    /// Terms that make no sense on their face, with the reason.
    BadTerms(&'static str),
}

impl std::fmt::Display for EconomyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EconomyError::BadTerms(why) => write!(f, "bad terms: {why}"),
            other => write!(f, "{other:?}"),
        }
    }
}

impl std::error::Error for EconomyError {}
