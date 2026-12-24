//! The terms model. A deal is a duration and a list of [`Clause`]s; every arrangement,
//! from a plain freight rate to a railway-financed mine, is some combination of them.
//! Clauses name their parties by [`Side`], so the same terms can be offered to any
//! railway and read the same way whoever signs.
//!
//! A [`Proposal`] is terms on the table; a [`Deal`] is terms signed, with the running
//! state settlement needs (volumes this month, strikes, outstanding advances).
use crate::EconomyError;
use crate::business::BusinessId;
use serde::{Deserialize, Serialize};
use logistically_core::{CommodityId, GameTime, Money, PartyId, SiteId};

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub struct DealId(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub struct ProposalId(pub u32);

/// A party to a clause, by role.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Side {
    /// The railway that signs.
    Railway,
    /// The business or public body on the other side.
    Counterparty,
    /// Anyone else: a favoured shipper receiving a drawback, a colonisation agency.
    Other(PartyId),
}

/// A stream of cargo a clause applies to. `None` ends match anywhere.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Flow {
    pub commodity: CommodityId,
    pub from: Option<SiteId>,
    pub to: Option<SiteId>,
}

impl Flow {
    pub fn new(commodity: CommodityId, from: Option<SiteId>, to: Option<SiteId>) -> Flow {
        Flow {
            commodity,
            from,
            to,
        }
    }

    pub fn matches(&self, commodity: CommodityId, from: SiteId, to: SiteId) -> bool {
        self.commodity == commodity
            && self.from.is_none_or(|f| f == from)
            && self.to.is_none_or(|t| t == to)
    }
}

/// When a conditional payment falls due.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Condition {
    AtSigning,
    /// When the railway's line reaches `site`, if it does so by `by`. If not, the
    /// clause lapses and nothing is paid.
    LineArrives {
        site: SiteId,
        by: GameTime,
    },
}

/// What a revenue share is a share of.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ShareBase {
    /// The payer's trading profit for the month, when positive.
    Profit,
    /// Freight paid under this deal in the month.
    Freight,
}

/// One term of a deal.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Clause {
    /// Money put up front. `to: None` means it is spent on works (a siding, a shaft).
    Capital {
        from: Side,
        to: Option<Side>,
        amount: Money,
        on: Condition,
    },
    /// The counterparty business issues new shares.
    Equity { to: Side, shares: u32 },
    /// The counterparty pays the railway this much per unit the railway carries.
    Rate { flow: Flow, per_unit: Money },
    /// Any per-unit payment triggered by the railway carrying a flow: drawbacks on a
    /// rival's traffic, bounties on settlers brought in.
    PerUnit {
        payer: Side,
        payee: Side,
        flow: Flow,
        per_unit: Money,
    },
    /// The counterparty commits this much traffic a month and pays per unit short.
    TrafficGuarantee {
        flow: Flow,
        per_month: f64,
        shortfall_per_unit: Money,
    },
    /// The railway commits to move this much a month, paying a penalty for each month
    /// it fails; this many failures in a row is a breach.
    ServiceLevel {
        flow: Flow,
        per_month: f64,
        penalty: Money,
        strikes_to_breach: u32,
    },
    /// The counterparty ships this flow only with the railway. Using another carrier is a breach.
    Exclusive { flow: Flow },
    /// In a month the railway carries more than the threshold, it hands back this share
    /// of the freight on the flow.
    VolumeRebate {
        flow: Flow,
        threshold_per_month: f64,
        share: f64,
    },
    RevenueShare {
        payer: Side,
        payee: Side,
        share: f64,
        base: ShareBase,
    },
    /// Lent at signing and repaid as `credit_share` of each freight bill under the deal:
    /// a shipper's advance repaid in freight credit, or a railway's advance repaid by a
    /// freight surcharge.
    Advance {
        lender: Side,
        borrower: Side,
        amount: Money,
        credit_share: f64,
    },
    Loan {
        lender: Side,
        borrower: Side,
        principal: Money,
        annual_rate: f64,
        months: u32,
    },
    /// The holder buys the issuer's bonds when the condition is met.
    Bond {
        issuer: Side,
        holder: Side,
        face: Money,
        annual_coupon: f64,
        months: u32,
        on: Condition,
    },
    /// Land granted per kilometre of line built before `by`.
    LandGrant {
        grantor: Side,
        grantee: Side,
        hectares_per_km: f64,
        max_km: f64,
        by: GameTime,
    },
    /// A monthly payment for a service, withheld in months the flow (if any) falls short.
    Subsidy {
        payer: Side,
        payee: Side,
        per_month: Money,
        flow: Option<Flow>,
        min_per_month: f64,
    },
    /// What a party pays to walk away early, or owes when it is in breach.
    Termination { exit_fee: Money },
    /// Town lots deeded to the grantee when the condition is met: the townsite
    /// proprietors' share of their plat given to the railway that brings the depot.
    /// The game chooses the lots; the economy only says when they fall due.
    TownLots {
        grantor: Side,
        grantee: Side,
        lots: u32,
        on: Condition,
    },
}

/// A deal's terms.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Terms {
    /// Length in settlement periods (months).
    pub months: u32,
    pub clauses: Vec<Clause>,
}

impl Terms {
    pub fn new(months: u32) -> Terms {
        Terms {
            months,
            clauses: Vec::new(),
        }
    }

    pub fn with(mut self, clause: Clause) -> Terms {
        self.clauses.push(clause);
        self
    }

    /// The freight rate for a movement, if the terms set one.
    pub fn rate_for(&self, commodity: CommodityId, from: SiteId, to: SiteId) -> Option<Money> {
        self.clauses.iter().find_map(|c| match c {
            Clause::Rate { flow, per_unit } if flow.matches(commodity, from, to) => Some(*per_unit),
            _ => None,
        })
    }

    pub fn exit_fee(&self) -> Money {
        self.clauses
            .iter()
            .find_map(|c| match c {
                Clause::Termination { exit_fee } => Some(*exit_fee),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// Rejects terms that are wrong on their face: negative money, shares outside 0..1,
    /// a zero-length deal.
    pub fn validate(&self) -> Result<(), EconomyError> {
        if self.months == 0 {
            return Err(EconomyError::BadTerms("a deal must run at least one month"));
        }
        let share_ok = |s: f64| (0.0..=1.0).contains(&s);
        let money_ok = |m: Money| m >= Money::ZERO;
        for clause in &self.clauses {
            let ok = match *clause {
                Clause::Capital { amount, .. } => money_ok(amount),
                Clause::Equity { .. } | Clause::Exclusive { .. } => true,
                Clause::Rate { per_unit, .. } | Clause::PerUnit { per_unit, .. } => {
                    money_ok(per_unit)
                }
                Clause::TrafficGuarantee {
                    per_month,
                    shortfall_per_unit,
                    ..
                } => per_month >= 0.0 && money_ok(shortfall_per_unit),
                Clause::ServiceLevel {
                    per_month, penalty, ..
                } => per_month >= 0.0 && money_ok(penalty),
                Clause::VolumeRebate {
                    threshold_per_month,
                    share,
                    ..
                } => threshold_per_month >= 0.0 && share_ok(share),
                Clause::RevenueShare { share, .. } => share_ok(share),
                Clause::Advance {
                    amount,
                    credit_share,
                    ..
                } => money_ok(amount) && share_ok(credit_share) && credit_share > 0.0,
                Clause::Loan {
                    principal,
                    annual_rate,
                    months,
                    ..
                } => principal > Money::ZERO && (0.0..1.0).contains(&annual_rate) && months > 0,
                Clause::Bond {
                    face,
                    annual_coupon,
                    months,
                    ..
                } => face > Money::ZERO && (0.0..1.0).contains(&annual_coupon) && months > 0,
                Clause::LandGrant {
                    hectares_per_km,
                    max_km,
                    ..
                } => hectares_per_km >= 0.0 && max_km >= 0.0,
                Clause::Subsidy {
                    per_month,
                    min_per_month,
                    ..
                } => money_ok(per_month) && min_per_month >= 0.0,
                Clause::Termination { exit_fee } => money_ok(exit_fee),
                Clause::TownLots { .. } => true,
            };
            if !ok {
                return Err(EconomyError::BadTerms(
                    "a clause has a negative amount or a share outside 0 to 1",
                ));
            }
        }
        Ok(())
    }
}

/// Who the railway deals with.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Counterparty {
    Business(BusinessId),
    /// A town, county, state or government department.
    Public(PartyId),
}

/// A town, county, state or post office: it does not trade, but it pays for what it
/// wants and is careful with public money.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct PublicBody {
    pub party: PartyId,
    pub name: String,
    /// The place it wants the line to reach, if any.
    pub site: Option<SiteId>,
    /// The most it will commit across one deal.
    pub budget: Money,
    /// Pays capital and buys bonds only on the line's arrival, never on a promise.
    pub pays_on_arrival_only: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ProposalStatus {
    Open,
    Accepted(DealId),
    /// Answered with a counter-proposal.
    Countered(ProposalId),
    Rejected,
    Withdrawn,
}

/// Terms on the table.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Proposal {
    pub id: ProposalId,
    /// The railway, or `None` for a business's ask open to any railway.
    pub railway: Option<PartyId>,
    pub counterparty: Counterparty,
    /// Made by the counterparty (an ask or a counter) rather than the railway.
    pub from_counterparty: bool,
    pub terms: Terms,
    pub made: GameTime,
    pub status: ProposalStatus,
    /// For a counter: what the counterparty objected to.
    pub objections: Vec<crate::judge::Objection>,
    /// When it is withdrawn if nobody has taken it up. `None` for the usual few months.
    pub expires: Option<GameTime>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum DealStatus {
    Active,
    /// Ran its full term.
    Completed,
    /// Ended because this party broke it.
    Breached {
        by: PartyId,
    },
    /// Ended early by this party, who paid the exit fee.
    Terminated {
        by: PartyId,
    },
}

/// Signed terms and their running state.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Deal {
    pub id: DealId,
    pub railway: PartyId,
    pub counterparty: Counterparty,
    /// The counterparty's own party, for its account.
    pub counterparty_party: PartyId,
    pub terms: Terms,
    pub signed: GameTime,
    pub months_left: u32,
    pub status: DealStatus,
    /// Per clause: units of its flow the railway carried this month.
    pub(crate) volume: Vec<f64>,
    /// Per clause: consecutive months a service level was missed.
    pub(crate) strikes: Vec<u32>,
    /// Per clause: a conditional clause has been paid out or has lapsed.
    pub(crate) settled: Vec<bool>,
    /// Per clause: advance still to be repaid.
    pub(crate) outstanding: Vec<Money>,
    /// Per clause: kilometres of line already rewarded with land.
    pub(crate) km_granted: Vec<f64>,
    /// Freight billed under the deal this month.
    pub(crate) freight_this_month: Money,
}

impl Deal {
    pub(crate) fn new(
        id: DealId,
        railway: PartyId,
        counterparty: Counterparty,
        counterparty_party: PartyId,
        terms: Terms,
        now: GameTime,
    ) -> Deal {
        let n = terms.clauses.len();
        Deal {
            id,
            railway,
            counterparty,
            counterparty_party,
            months_left: terms.months,
            terms,
            signed: now,
            status: DealStatus::Active,
            volume: vec![0.0; n],
            strikes: vec![0; n],
            settled: vec![false; n],
            outstanding: vec![Money::ZERO; n],
            km_granted: vec![0.0; n],
            freight_this_month: Money::ZERO,
        }
    }

    pub fn is_active(&self) -> bool {
        self.status == DealStatus::Active
    }

    /// The party a side stands for in this deal.
    pub fn party(&self, side: Side) -> PartyId {
        match side {
            Side::Railway => self.railway,
            Side::Counterparty => self.counterparty_party,
            Side::Other(p) => p,
        }
    }

    /// Units carried this month under the clause at `index`.
    pub fn volume_this_month(&self, index: usize) -> f64 {
        self.volume.get(index).copied().unwrap_or(0.0)
    }

    /// Consecutive missed months on the clause at `index`.
    pub fn strikes(&self, index: usize) -> u32 {
        self.strikes.get(index).copied().unwrap_or(0)
    }

    /// Advance still owed on the clause at `index`.
    pub fn outstanding(&self, index: usize) -> Money {
        self.outstanding.get(index).copied().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flow_with_open_ends_matches_any_site() {
        let flow = Flow::new(CommodityId(1), Some(SiteId(3)), None);
        assert!(flow.matches(CommodityId(1), SiteId(3), SiteId(9)));
        assert!(!flow.matches(CommodityId(1), SiteId(4), SiteId(9)));
        assert!(!flow.matches(CommodityId(2), SiteId(3), SiteId(9)));
    }

    #[test]
    fn terms_with_a_share_over_one_are_refused() {
        let terms = Terms::new(12).with(Clause::RevenueShare {
            payer: Side::Counterparty,
            payee: Side::Railway,
            share: 1.5,
            base: ShareBase::Profit,
        });
        assert!(terms.validate().is_err());
        assert!(Terms::new(0).validate().is_err());
        assert!(Terms::new(1).validate().is_ok());
    }

    #[test]
    fn the_rate_for_a_movement_is_found_by_its_flow() {
        let terms = Terms::new(12).with(Clause::Rate {
            flow: Flow::new(CommodityId(0), Some(SiteId(1)), None),
            per_unit: Money::dollars(2.0),
        });
        assert_eq!(
            terms.rate_for(CommodityId(0), SiteId(1), SiteId(2)),
            Some(Money::dollars(2.0))
        );
        assert_eq!(terms.rate_for(CommodityId(0), SiteId(2), SiteId(1)), None);
    }
}
