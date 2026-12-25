//! How a counterparty answers a proposal: accept, counter, or reject.
//!
//! A business values the proposal by projecting what its owners would be worth with the
//! deal and without it, over the deal's term, discounted for time and risk. "Without" is
//! its alternative: the wagon teams, another carrier's contract, or for a prospect not
//! opening at all. "With" counts each need it moves by rail at the proposed rate, shrunk
//! by its experience of the railway's reliability (the rest goes by the alternative, or
//! is lost if it signed exclusivity), plus every other clause's cash in and out, less any
//! share of itself it gives away.
//!
//! If the surplus clears a margin it accepts. If not, and negotiation is on, it builds a
//! counter that says which clauses it objects to and what it would take instead: a
//! smaller guarantee, a service level to go with exclusivity, the capital it lacks, and
//! last of all a lower rate. If even a zero rate would not do, it rejects.
use crate::business::{Business, Stage};
use crate::deal::{Clause, Condition, Flow, PublicBody, ShareBase, Side, Terms};
use crate::pricing::headroom;
use crate::tuning;
use serde::{Deserialize, Serialize};
use logistically_core::{GameTime, Money, PartyId, Span};

/// Why a clause or a whole proposal is not acceptable.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Reason {
    /// The owner's policy is to ship only with another carrier.
    PolicyForbids {
        carrier: PartyId,
    },
    RateTooHigh {
        asked: Money,
        will_pay: Money,
    },
    GuaranteeTooHigh {
        asked: f64,
        can_give: f64,
    },
    /// It will not tie itself to one carrier without a service guarantee.
    ExclusiveNeedsService,
    /// It cannot open without this much more capital.
    NeedsCapital {
        short: Money,
    },
    /// No rate would make the deal worth more than its alternative.
    NotWorthIt,
    OverBudget {
        budget: Money,
        asked: Money,
    },
    /// Public money is paid on arrival of the line, not on a promise.
    PaysOnArrivalOnly,
}

/// One objection: the clause it concerns (or `None` for the deal as a whole or a clause
/// it wants added), why, and the clause it would accept instead.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Objection {
    pub clause: Option<usize>,
    pub reason: Reason,
    pub wants: Option<Clause>,
}

impl Objection {
    /// A sentence for the player.
    pub fn describe(&self) -> String {
        match self.reason {
            Reason::PolicyForbids { .. } => "Our owners have us ship with another carrier.".into(),
            Reason::RateTooHigh { asked, will_pay } => {
                format!(
                    "A rate of {} a unit is more than the traffic will bear; we can pay {}.",
                    asked.with_cents(),
                    will_pay.with_cents()
                )
            }
            Reason::GuaranteeTooHigh { asked, can_give } => {
                format!(
                    "We cannot promise {asked:.0} units a month; we can guarantee {can_give:.0}."
                )
            }
            Reason::ExclusiveNeedsService => {
                "If we ship only with you, you must guarantee the service and pay when you fail."
                    .into()
            }
            Reason::NeedsCapital { short } => {
                format!("We cannot open without another {short} of capital.")
            }
            Reason::NotWorthIt => "We are better off as we are.".into(),
            Reason::OverBudget { budget, asked } => {
                format!("We cannot commit {asked}; the most we can find is {budget}.")
            }
            Reason::PaysOnArrivalOnly => "We pay when the line arrives, not before.".into(),
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Verdict {
    Accept,
    Counter {
        terms: Terms,
        objections: Vec<Objection>,
    },
    Reject {
        objections: Vec<Objection>,
    },
}

/// What a business knows when it judges a proposal from one railway.
pub struct View<'a> {
    pub business: &'a Business,
    pub railway: PartyId,
    pub cash: Money,
    /// Per need: the price at the other end (the contested market price for outputs).
    pub prices: &'a [Money],
    /// Per need: the best other way to move a unit, if any: wagon teams, or a contract
    /// it already holds with another carrier.
    pub alternatives: &'a [Option<Money>],
    /// Units a month others ship on a flow, for valuing drawbacks.
    pub other_volume: &'a dyn Fn(&Flow) -> f64,
}

fn d(m: Money) -> f64 {
    m.as_dollars()
}

/// Present value of one dollar a month for `months`.
fn annuity(months: u32) -> f64 {
    let r = tuning::DISCOUNT_PER_YEAR / 12.0;
    if months == 0 {
        0.0
    } else {
        (1.0 - (1.0 + r).powi(-(months as i32))) / r
    }
}

fn discount_at(months: u32) -> f64 {
    (1.0 + tuning::DISCOUNT_PER_YEAR / 12.0).powi(-(months as i32))
}

/// Expected units a month of the business's own traffic on a flow.
fn own_volume(business: &Business, flow: &Flow) -> f64 {
    let staffing = business.planned_staffing();
    business
        .needs
        .iter()
        .filter(|n| {
            let (from, to) = business.ends(n);
            flow.matches(n.commodity, from, to)
        })
        .map(|n| n.per_month * staffing)
        .sum()
}

fn has_service_level(terms: &Terms, flow: &Flow) -> bool {
    terms
        .clauses
        .iter()
        .any(|c| matches!(c, Clause::ServiceLevel { flow: f, .. } if f == flow))
}

struct Appraisal {
    /// Owners' value with the deal less without, in dollars.
    surplus: f64,
    /// Size of what the deal touches, for judging the surplus.
    scale: f64,
    capital_short: Money,
    /// Expected trading profit a month with the deal, before shares given away.
    profit_with: f64,
}

fn appraise(view: &View, terms: &Terms) -> Appraisal {
    let b = view.business;
    let staffing = b.planned_staffing();
    let months = terms.months;
    let ann = annuity(months);
    let base_rel = b.reliability_of(view.railway);

    let mut with = 0.0;
    let mut without = 0.0;
    let mut scale_monthly = 0.0;
    let mut freight = 0.0;
    let mut expected_rel = base_rel;
    for (i, need) in b.needs.iter().enumerate() {
        let v = need.per_month * staffing;
        let price = view
            .prices
            .get(i)
            .copied()
            .unwrap_or(need.counterpart_price);
        let h = headroom(b, i, price).map_or(0.0, d);
        let alt_margin = view
            .alternatives
            .get(i)
            .copied()
            .flatten()
            .map_or(0.0, |a| (h - d(a)).max(0.0));
        without += v * alt_margin;
        let (from, to) = b.ends(need);
        let Some(rate) = terms.rate_for(need.commodity, from, to).map(d) else {
            with += v * alt_margin;
            continue;
        };
        let mut rebate = 0.0;
        let mut exclusive = false;
        let mut serviced = false;
        for c in &terms.clauses {
            match c {
                Clause::VolumeRebate {
                    flow,
                    threshold_per_month,
                    share,
                } if flow.matches(need.commodity, from, to) && v >= *threshold_per_month => {
                    rebate = *share
                }
                Clause::Exclusive { flow } if flow.matches(need.commodity, from, to) => {
                    exclusive = true
                }
                Clause::ServiceLevel { flow, .. } if flow.matches(need.commodity, from, to) => {
                    serviced = true
                }
                _ => {}
            }
        }
        let rel = if serviced {
            base_rel + (1.0 - base_rel) * tuning::SERVICE_LEVEL_TRUST
        } else {
            base_rel
        };
        expected_rel = rel;
        let rail_margin = h - rate * (1.0 - rebate);
        // Unless tied, the business sends each unit whichever way pays better.
        let (by_rail, otherwise) = if exclusive {
            (rail_margin, 0.0)
        } else {
            (rail_margin.max(alt_margin), alt_margin)
        };
        with += v * (rel * by_rail + (1.0 - rel) * otherwise);
        freight += v * rel * rate;
        scale_monthly += v * h.abs().max(rate);
    }
    let fixed = d(b.fixed_per_month);
    let profit_with = with - fixed;
    let profit_without = without - fixed;

    let is_cp = |s: &Side| *s == Side::Counterparty;
    let mut upfront = 0.0;
    let mut monthly = 0.0;
    let mut lump = 0.0;
    let mut kept = 1.0;
    let mut profit_share = 0.0;
    for clause in &terms.clauses {
        match clause {
            Clause::Capital {
                from, to, amount, ..
            } => {
                if to.as_ref().is_some_and(is_cp) {
                    upfront += d(*amount);
                }
                if is_cp(from) {
                    upfront -= d(*amount);
                }
            }
            Clause::Equity { to, shares } if !is_cp(to) => {
                let total = f64::from(b.total_shares());
                kept *= total / (total + f64::from(*shares));
            }
            Clause::PerUnit {
                payer,
                payee,
                flow,
                per_unit,
            } => {
                let value = (view.other_volume)(flow) * d(*per_unit);
                if is_cp(payee) {
                    monthly += value;
                }
                if is_cp(payer) {
                    monthly -= value;
                }
            }
            Clause::TrafficGuarantee {
                flow,
                per_month,
                shortfall_per_unit,
            } => monthly -= (per_month - own_volume(b, flow)).max(0.0) * d(*shortfall_per_unit),
            Clause::ServiceLevel { penalty, .. } => monthly += (1.0 - expected_rel) * d(*penalty),
            Clause::RevenueShare {
                payer,
                payee,
                share,
                base,
            } => match base {
                ShareBase::Profit if is_cp(payer) => profit_share += share,
                ShareBase::Freight if is_cp(payer) => monthly -= share * freight,
                ShareBase::Freight if is_cp(payee) => monthly += share * freight,
                _ => {}
            },
            Clause::Advance {
                lender,
                borrower,
                amount,
                credit_share,
            } => {
                let repaid = d(*amount).min(credit_share * freight * f64::from(months));
                let spread = if months > 0 {
                    repaid / f64::from(months) * ann
                } else {
                    0.0
                };
                if is_cp(lender) {
                    upfront -= d(*amount);
                    lump += spread;
                }
                if is_cp(borrower) {
                    upfront += d(*amount);
                    lump -= spread;
                }
            }
            Clause::Loan {
                lender,
                borrower,
                principal,
                annual_rate,
                months: term,
            } => {
                let r = annual_rate / 12.0;
                let p = d(*principal);
                let instalment = if r == 0.0 {
                    p / f64::from(*term)
                } else {
                    p * r / (1.0 - (1.0 + r).powi(-(*term as i32)))
                };
                let repay = instalment * annuity(*term);
                if is_cp(borrower) {
                    upfront += p;
                    lump -= repay;
                }
                if is_cp(lender) {
                    upfront -= p;
                    lump += repay;
                }
            }
            Clause::Bond {
                issuer,
                holder,
                face,
                annual_coupon,
                months: term,
                ..
            } => {
                let f = d(*face);
                let back = f * annual_coupon / 12.0 * annuity(*term) + f * discount_at(*term);
                if is_cp(holder) {
                    upfront -= f;
                    lump += back;
                }
                if is_cp(issuer) {
                    upfront += f;
                    lump -= back;
                }
            }
            Clause::Subsidy {
                payer,
                payee,
                per_month,
                ..
            } => {
                if is_cp(payee) {
                    monthly += d(*per_month);
                }
                if is_cp(payer) {
                    monthly -= d(*per_month);
                }
            }
            _ => {}
        }
    }

    let cash = d(view.cash);
    let capital = d(b.capital_required);
    let prospect = b.stage == Stage::Prospect;
    let capital_short = if prospect {
        Money::dollars((capital - (cash + upfront)).max(0.0))
    } else {
        Money::ZERO
    };
    let net_profit = profit_with - profit_with.max(0.0) * profit_share.min(1.0);
    let future = (net_profit + monthly) * ann + lump;
    let value_with = if capital_short > Money::ZERO || (prospect && profit_with <= 0.0) {
        // It cannot open: it keeps its cash and whatever the deal pays it regardless.
        cash + upfront.min(0.0)
    } else if prospect {
        kept * (cash + upfront - capital + future)
    } else {
        kept * (cash + upfront + future)
    };
    let opens_alone = profit_without > 0.0 && cash >= capital;
    let value_without = match (prospect, opens_alone) {
        (true, false) => cash,
        (true, true) => cash - capital + profit_without * ann,
        (false, _) => cash + profit_without * ann,
    };
    Appraisal {
        surplus: value_with - value_without,
        scale: (scale_monthly * ann + upfront.abs() + if prospect { capital } else { 0.0 })
            .max(1.0),
        capital_short,
        profit_with,
    }
}

fn acceptable(a: &Appraisal) -> bool {
    a.surplus >= tuning::ACCEPT_MARGIN * a.scale
}

/// A business's answer to `terms` from `view.railway`.
pub fn judge_business(view: &View, terms: &Terms, negotiable: bool) -> Verdict {
    let b = view.business;
    if b.controller() == Some(view.railway) {
        // The railway owns it: what it proposes is policy.
        return Verdict::Accept;
    }
    if let Some(carrier) = b.policy.carrier.filter(|c| *c != view.railway) {
        return Verdict::Reject {
            objections: vec![Objection {
                clause: None,
                reason: Reason::PolicyForbids { carrier },
                wants: None,
            }],
        };
    }
    let first = appraise(view, terms);
    if acceptable(&first) {
        return Verdict::Accept;
    }

    let mut counter = terms.clone();
    let mut objections = Vec::new();
    let reliability = b.reliability_of(view.railway);
    for (i, clause) in terms.clauses.iter().enumerate() {
        match clause {
            Clause::TrafficGuarantee {
                flow,
                per_month,
                shortfall_per_unit,
            } => {
                let can_give = own_volume(b, flow) * tuning::COUNTER_GUARANTEE_SHARE;
                if *per_month > can_give + 1e-6 {
                    let wants = Clause::TrafficGuarantee {
                        flow: *flow,
                        per_month: can_give,
                        shortfall_per_unit: *shortfall_per_unit,
                    };
                    counter.clauses[i] = wants.clone();
                    objections.push(Objection {
                        clause: Some(i),
                        reason: Reason::GuaranteeTooHigh {
                            asked: *per_month,
                            can_give,
                        },
                        wants: Some(wants),
                    });
                }
            }
            Clause::Exclusive { flow } if !has_service_level(terms, flow) && reliability < 0.95 => {
                let v = own_volume(b, flow);
                let rate = terms
                    .clauses
                    .iter()
                    .find_map(|c| match c {
                        Clause::Rate { flow: f, per_unit } if f == flow => Some(*per_unit),
                        _ => None,
                    })
                    .unwrap_or_default();
                let wants = Clause::ServiceLevel {
                    flow: *flow,
                    per_month: v * tuning::COUNTER_GUARANTEE_SHARE,
                    penalty: rate.scaled(v * 0.5),
                    strikes_to_breach: tuning::DEFAULT_STRIKES_TO_BREACH,
                };
                counter.clauses.push(wants.clone());
                objections.push(Objection {
                    clause: Some(i),
                    reason: Reason::ExclusiveNeedsService,
                    wants: Some(wants),
                });
            }
            _ => {}
        }
    }
    let after = appraise(view, &counter);
    if after.capital_short > Money::ZERO && after.profit_with > 0.0 {
        let wants = Clause::Capital {
            from: Side::Railway,
            to: Some(Side::Counterparty),
            amount: after.capital_short,
            on: Condition::AtSigning,
        };
        counter.clauses.push(wants.clone());
        objections.push(Objection {
            clause: None,
            reason: Reason::NeedsCapital {
                short: after.capital_short,
            },
            wants: Some(wants),
        });
    }

    if !acceptable(&appraise(view, &counter)) {
        let rates: Vec<usize> = counter
            .clauses
            .iter()
            .enumerate()
            .filter(|(_, c)| matches!(c, Clause::Rate { .. }))
            .map(|(i, _)| i)
            .collect();
        let scaled = |s: f64| {
            let mut t = counter.clone();
            for &i in &rates {
                if let Clause::Rate { per_unit, .. } = &mut t.clauses[i] {
                    *per_unit = per_unit.scaled(s);
                }
            }
            t
        };
        if rates.is_empty() || !acceptable(&appraise(view, &scaled(0.0))) {
            objections.push(Objection {
                clause: None,
                reason: Reason::NotWorthIt,
                wants: None,
            });
            return Verdict::Reject { objections };
        }
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..20 {
            let mid = (low + high) / 2.0;
            if acceptable(&appraise(view, &scaled(mid))) {
                low = mid;
            } else {
                high = mid;
            }
        }
        let better = scaled(low);
        for &i in &rates {
            if let (
                Clause::Rate {
                    per_unit: asked, ..
                },
                Clause::Rate {
                    per_unit: will_pay, ..
                },
            ) = (&counter.clauses[i], &better.clauses[i])
            {
                objections.push(Objection {
                    clause: (i < terms.clauses.len()).then_some(i),
                    reason: Reason::RateTooHigh {
                        asked: *asked,
                        will_pay: *will_pay,
                    },
                    wants: Some(better.clauses[i].clone()),
                });
            }
        }
        counter = better;
    }

    if !negotiable || first.surplus < -tuning::REJECT_BELOW * first.scale {
        Verdict::Reject { objections }
    } else {
        Verdict::Counter {
            terms: counter,
            objections,
        }
    }
}

/// Money a public body would pay out under the terms.
fn public_commitment(terms: &Terms) -> Money {
    let mut total = Money::ZERO;
    for c in &terms.clauses {
        total += match *c {
            Clause::Capital {
                from: Side::Counterparty,
                amount,
                ..
            } => amount,
            Clause::Bond {
                holder: Side::Counterparty,
                face,
                ..
            } => face,
            Clause::Subsidy {
                payer: Side::Counterparty,
                per_month,
                ..
            } => per_month.scaled(f64::from(terms.months)),
            Clause::Loan {
                lender: Side::Counterparty,
                principal,
                ..
            } => principal,
            _ => Money::ZERO,
        };
    }
    total
}

/// How long a public body gives a railway to arrive when it insists on a date.
const PUBLIC_DEFAULT_DEADLINE: Span = Span::days(730);

/// A public body's answer: it stays within its budget and, if it is careful, pays only
/// on the line's arrival.
pub fn judge_public(body: &PublicBody, terms: &Terms, negotiable: bool, now: GameTime) -> Verdict {
    let mut counter = terms.clone();
    let mut objections = Vec::new();
    if body.pays_on_arrival_only {
        for (i, c) in terms.clauses.iter().enumerate() {
            let unconditional = matches!(
                c,
                Clause::Capital {
                    from: Side::Counterparty,
                    on: Condition::AtSigning,
                    ..
                } | Clause::Bond {
                    holder: Side::Counterparty,
                    on: Condition::AtSigning,
                    ..
                }
            );
            if !unconditional {
                continue;
            }
            let Some(site) = body.site else {
                return Verdict::Reject {
                    objections: vec![Objection {
                        clause: Some(i),
                        reason: Reason::PaysOnArrivalOnly,
                        wants: None,
                    }],
                };
            };
            let mut wants = c.clone();
            let arrival = Condition::LineArrives {
                site,
                by: now + PUBLIC_DEFAULT_DEADLINE,
            };
            if let Clause::Capital { on, .. } | Clause::Bond { on, .. } = &mut wants {
                *on = arrival;
            }
            counter.clauses[i] = wants.clone();
            objections.push(Objection {
                clause: Some(i),
                reason: Reason::PaysOnArrivalOnly,
                wants: Some(wants),
            });
        }
    }
    let asked = public_commitment(&counter);
    if asked > body.budget {
        let factor = body.budget.as_dollars() / asked.as_dollars();
        for (i, c) in counter.clauses.iter_mut().enumerate() {
            let scaled = match c {
                Clause::Capital {
                    from: Side::Counterparty,
                    amount,
                    ..
                } => Some(amount),
                Clause::Bond {
                    holder: Side::Counterparty,
                    face,
                    ..
                } => Some(face),
                Clause::Subsidy {
                    payer: Side::Counterparty,
                    per_month,
                    ..
                } => Some(per_month),
                Clause::Loan {
                    lender: Side::Counterparty,
                    principal,
                    ..
                } => Some(principal),
                _ => None,
            };
            if let Some(m) = scaled {
                // Round down so the counter never exceeds the budget by a cent.
                *m = Money((m.0 as f64 * factor).floor() as i64);
                objections.push(Objection {
                    clause: Some(i),
                    reason: Reason::OverBudget {
                        budget: body.budget,
                        asked,
                    },
                    wants: Some(c.clone()),
                });
            }
        }
    }
    if objections.is_empty() {
        Verdict::Accept
    } else if negotiable {
        Verdict::Counter {
            terms: counter,
            objections,
        }
    } else {
        Verdict::Reject { objections }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::business::{BusinessId, BusinessSpec, Need};
    use crate::shapes;
    use logistically_core::{CommodityId, SiteId};

    const COAL: CommodityId = CommodityId(0);
    const RAILWAY: PartyId = PartyId(1);
    const MINE: SiteId = SiteId(10);
    const CITY: SiteId = SiteId(20);

    fn mine(operating: bool) -> Business {
        Business::new(
            BusinessId(0),
            BusinessSpec {
                party: PartyId(100),
                name: "Mine".into(),
                site: MINE,
                // 1000 t a month; sells at $6, costs $2 to dig.
                needs: vec![Need::output(
                    COAL,
                    CITY,
                    1000.0,
                    Money::dollars(6.0),
                    Money::dollars(2.0),
                )],
                fixed_per_month: Money::dollars(1000.0),
                capital_required: if operating {
                    Money::ZERO
                } else {
                    Money::dollars(20_000.0)
                },
                cash: Money::ZERO,
                founder: PartyId(200),
                operating,
            },
        )
    }

    fn verdict(b: &Business, cash: Money, alt: Option<Money>, terms: &Terms) -> Verdict {
        let prices = [Money::dollars(6.0)];
        let alts = [alt];
        let none = |_: &Flow| 0.0;
        let view = View {
            business: b,
            railway: RAILWAY,
            cash,
            prices: &prices,
            alternatives: &alts,
            other_volume: &none,
        };
        judge_business(&view, terms, true)
    }

    fn coal_flow() -> Flow {
        Flow::new(COAL, Some(MINE), Some(CITY))
    }

    #[test]
    fn a_fair_rate_below_the_wagon_teams_is_accepted() {
        let b = mine(true);
        let terms = shapes::rate_contract(coal_flow(), Money::dollars(1.5), 12);
        assert_eq!(
            verdict(&b, Money::ZERO, Some(Money::dollars(3.0)), &terms),
            Verdict::Accept
        );
    }

    #[test]
    fn a_rate_above_the_alternative_is_countered_with_a_lower_rate() {
        let b = mine(true);
        let terms = shapes::rate_contract(coal_flow(), Money::dollars(3.5), 12);
        match verdict(&b, Money::ZERO, Some(Money::dollars(3.0)), &terms) {
            Verdict::Counter { terms, objections } => {
                let rate = terms.rate_for(COAL, MINE, CITY).unwrap();
                assert!(rate < Money::dollars(3.0), "{rate:?}");
                assert!(matches!(objections[0].reason, Reason::RateTooHigh { .. }));
                assert!(objections[0].describe().contains("can pay"));
            }
            other => panic!("expected a counter, got {other:?}"),
        }
    }

    #[test]
    fn a_guarantee_beyond_what_the_mine_can_dig_is_cut_down() {
        let b = mine(true);
        let terms = shapes::traffic_guarantee(
            coal_flow(),
            Money::dollars(1.5),
            2000.0,
            Money::dollars(1.0),
            60,
        );
        match verdict(&b, Money::ZERO, Some(Money::dollars(3.0)), &terms) {
            Verdict::Counter { objections, .. } => {
                assert!(objections
                    .iter()
                    .any(|o| matches!(o.reason, Reason::GuaranteeTooHigh { can_give, .. } if can_give < 1000.0)));
            }
            other => panic!("expected a counter, got {other:?}"),
        }
    }

    #[test]
    fn a_prospect_without_capital_asks_for_it() {
        let b = mine(false);
        let terms = shapes::rate_contract(coal_flow(), Money::dollars(1.5), 60);
        match verdict(&b, Money::ZERO, None, &terms) {
            Verdict::Counter { terms, objections } => {
                assert!(objections
                    .iter()
                    .any(|o| matches!(o.reason, Reason::NeedsCapital { short } if short == Money::dollars(20_000.0))));
                assert!(terms.clauses.iter().any(|c| matches!(
                    c,
                    Clause::Capital {
                        from: Side::Railway,
                        ..
                    }
                )));
            }
            other => panic!("expected a counter, got {other:?}"),
        }
    }

    #[test]
    fn exclusivity_without_a_service_guarantee_draws_a_demand_for_one() {
        let b = mine(true);
        let terms = shapes::rate_contract(coal_flow(), Money::dollars(2.0), 36)
            .with(Clause::Exclusive { flow: coal_flow() });
        match verdict(&b, Money::ZERO, Some(Money::dollars(2.5)), &terms) {
            Verdict::Counter { objections, .. } => {
                assert!(
                    objections
                        .iter()
                        .any(|o| o.reason == Reason::ExclusiveNeedsService)
                );
            }
            other => panic!("expected a counter, got {other:?}"),
        }
    }

    #[test]
    fn with_negotiation_off_a_bad_offer_is_simply_refused() {
        let b = mine(true);
        let terms = shapes::rate_contract(coal_flow(), Money::dollars(3.5), 12);
        let prices = [Money::dollars(6.0)];
        let alts = [Some(Money::dollars(3.0))];
        let none = |_: &Flow| 0.0;
        let view = View {
            business: &b,
            railway: RAILWAY,
            cash: Money::ZERO,
            prices: &prices,
            alternatives: &alts,
            other_volume: &none,
        };
        assert!(matches!(
            judge_business(&view, &terms, false),
            Verdict::Reject { .. }
        ));
    }

    #[test]
    fn a_careful_town_insists_on_paying_only_when_the_line_arrives() {
        let town = PublicBody {
            party: PartyId(300),
            name: "Hope".into(),
            site: Some(SiteId(30)),
            budget: Money::dollars(50_000.0),
            pays_on_arrival_only: true,
        };
        let terms = Terms::new(120).with(Clause::Capital {
            from: Side::Counterparty,
            to: Some(Side::Railway),
            amount: Money::dollars(80_000.0),
            on: Condition::AtSigning,
        });
        match judge_public(&town, &terms, true, GameTime(0)) {
            Verdict::Counter { terms, objections } => {
                assert!(
                    objections
                        .iter()
                        .any(|o| o.reason == Reason::PaysOnArrivalOnly)
                );
                assert!(public_commitment(&terms) <= Money::dollars(50_000.0));
            }
            other => panic!("expected a counter, got {other:?}"),
        }
        let fine = shapes::town_bond_subscription(
            SiteId(30),
            GameTime(1000),
            Money::dollars(40_000.0),
            0.06,
            120,
        );
        assert_eq!(
            judge_public(&town, &fine, true, GameTime(0)),
            Verdict::Accept
        );
    }
}
