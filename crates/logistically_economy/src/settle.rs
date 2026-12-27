//! Settlement: money that moves when cargo arrives (sales, purchases, freight, advance
//! credit, drawbacks and bounties, exclusivity breaches), and money that moves at each
//! month's end (running costs, debt service, guarantees and service levels, rebates,
//! revenue shares, subsidies, lapsed conditions, dividends), together with the month's
//! judgement of each business: founded, struggling, recovered or failed.
use crate::business::{BusinessId, Direction, Requirement, Stage};
use crate::deal::{Clause, Condition, Counterparty, DealStatus, Flow, ShareBase, Side};
use crate::economy::{Delivery, Economy, Event};
use crate::ledger::Category;
use crate::pricing::{self, AltTransport};
use crate::{EconomyError, shapes, tuning};
use std::collections::HashMap;
use logistically_core::{CommodityId, GameTime, Money, PartyId, SiteId, Span};

/// Needs of open businesses that match a delivery, as (business, need) pairs.
fn find_need(
    e: &Economy,
    site: SiteId,
    commodity: CommodityId,
    other_end: SiteId,
    direction: Direction,
) -> Option<(BusinessId, usize)> {
    let id = *e.by_site.get(&site)?;
    let b = &e.businesses[id.index()];
    let mut best = None;
    for (i, n) in b.needs.iter().enumerate() {
        if n.commodity == commodity && n.direction == direction {
            if n.counterpart == other_end {
                return Some((id, i));
            }
            best.get_or_insert((id, i));
        }
    }
    best
}

impl Economy {
    /// Settles one delivery: the goods are bought and sold, the carrier is paid, and
    /// every deal clause that counts this traffic is credited.
    pub fn record_delivery(&mut self, d: Delivery) -> Result<(), EconomyError> {
        if !crate::is_quantity(d.quantity) {
            return Err(EconomyError::BadTerms(
                "a delivered quantity must be a non-negative number",
            ));
        }
        if d.quantity == 0.0 {
            return Ok(());
        }
        let t = d.time;
        let q = d.quantity;
        let shipper = find_need(self, d.from, d.commodity, d.to, Direction::Out);
        let receiver = find_need(self, d.to, d.commodity, d.from, Direction::In);

        // The goods.
        if let Some((id, i)) = receiver.filter(|(id, _)| self.businesses[id.index()].is_open()) {
            let b = &self.businesses[id.index()];
            let cost = b.needs[i].counterpart_price.scaled(q);
            self.ledger
                .transfer(t, Some(b.party), None, cost, Category::Purchases, None)?;
        }
        if let Some((id, i)) = shipper.filter(|(id, _)| self.businesses[id.index()].is_open()) {
            let b = &self.businesses[id.index()];
            let proceeds = self.proceeds_at(b, i, d.to).scaled(q);
            let making = b.unit_cost(&b.needs[i]).scaled(q);
            let party = b.party;
            self.ledger
                .transfer(t, None, Some(party), proceeds, Category::Sales, None)?;
            self.ledger
                .transfer(t, Some(party), None, making, Category::Operating, None)?;
        }

        // The freight: whoever wants the movement pays for it.
        if let Some((id, i)) = receiver.or(shipper) {
            let payer = self.businesses[id.index()].party;
            let contract = self
                .by_counterparty
                .get(&payer)
                .into_iter()
                .flatten()
                .copied()
                .find_map(|k| {
                    let deal = &self.deals[k];
                    (deal.railway == d.carrier)
                        .then(|| deal.terms.rate_for(d.commodity, d.from, d.to))
                        .flatten()
                        .map(|rate| (k, rate))
                });
            let (deal_index, rate) = match contract {
                Some((k, rate)) => (Some(k), rate),
                None if self.is_railway(d.carrier) => (
                    None,
                    self.offers
                        .iter()
                        .find(|o| o.business == id && o.need == i)
                        .map_or(Money::ZERO, |o| o.per_unit),
                ),
                None => (
                    None,
                    self.alternatives[id.index()]
                        .get(i)
                        .copied()
                        .flatten()
                        .unwrap_or_default(),
                ),
            };
            let bill = rate.scaled(q);
            let deal_id = deal_index.map(|k| self.deals[k].id);
            self.ledger.transfer(
                t,
                Some(payer),
                Some(d.carrier),
                bill,
                Category::Freight,
                deal_id,
            )?;
            if let Some(k) = deal_index {
                self.deals[k].freight_this_month += bill;
                let mut credits = Vec::new();
                let deal = &mut self.deals[k];
                for (ci, clause) in deal.terms.clauses.iter().enumerate() {
                    if let Clause::Advance {
                        lender,
                        borrower,
                        credit_share,
                        ..
                    } = *clause
                    {
                        let repay = bill.scaled(credit_share).min(deal.outstanding[ci]);
                        deal.outstanding[ci] -= repay;
                        credits.push((deal.party(borrower), deal.party(lender), repay));
                    }
                }
                for (from, to, amount) in credits {
                    self.ledger.transfer(
                        t,
                        Some(from),
                        Some(to),
                        amount,
                        Category::Advance,
                        deal_id,
                    )?;
                }
            }
        }

        // Clauses that count the railway's traffic.
        let mut payments = Vec::new();
        let mut candidates: Vec<usize> = [Some(d.from), None]
            .iter()
            .filter_map(|from| self.by_carriage.get(&(d.carrier, d.commodity, *from)))
            .flatten()
            .copied()
            .collect();
        candidates.sort_unstable();
        candidates.dedup();
        let own_site: HashMap<PartyId, SiteId> =
            shipper.iter().map(|(id, _)| (self.businesses[id.index()].party, d.from)).collect();
        for k in candidates {
            let deal = &mut self.deals[k];
            for (ci, clause) in deal.terms.clauses.iter().enumerate() {
                let Some(flow) = crate::economy::clause_flow(clause) else {
                    continue;
                };
                // A shipper that guarantees traffic, or agrees a rate, answers for what it
                // gives the railway to carry, wherever the goods are then sent.
                let shipped = matches!(clause, Clause::TrafficGuarantee { .. } | Clause::Rate { .. })
                    && own_site.get(&deal.counterparty_party) == Some(&d.from)
                    && flow.from == Some(d.from)
                    && flow.commodity == d.commodity;
                if !shipped && !flow.matches(d.commodity, d.from, d.to) {
                    continue;
                }
                deal.volume[ci] += q;
                if let Clause::PerUnit {
                    payer,
                    payee,
                    per_unit,
                    ..
                } = *clause
                {
                    let category = if payer == Side::Railway && payee == Side::Counterparty {
                        Category::Drawback
                    } else {
                        Category::Bounty
                    };
                    payments.push((
                        deal.party(payer),
                        deal.party(payee),
                        per_unit.scaled(q),
                        category,
                        deal.id,
                    ));
                }
            }
        }
        for (from, to, amount, category, deal) in payments {
            self.ledger
                .transfer(t, Some(from), Some(to), amount, category, Some(deal))?;
        }

        // A shipper bound to one railway that used another has broken its word.
        let mut breaches = Vec::new();
        for (id, _) in [shipper, receiver].into_iter().flatten() {
            let party = self.businesses[id.index()].party;
            for &k in self.by_counterparty.get(&party).into_iter().flatten() {
                let deal = &self.deals[k];
                let bound = deal
                    .terms
                    .clauses
                    .iter()
                    .any(|c| matches!(c, Clause::Exclusive { flow } if flow.matches(d.commodity, d.from, d.to)));
                if bound && deal.railway != d.carrier && !breaches.contains(&(k, party)) {
                    breaches.push((k, party));
                }
            }
        }
        for (k, party) in breaches {
            if self.deals[k].is_active() {
                self.end_deal(k, DealStatus::Breached { by: party }, Some(party));
                self.events.push(Event::DealBreached {
                    deal: self.deals[k].id,
                    by: party,
                });
            }
        }
        Ok(())
    }

    /// Stock of a commodity waiting at a counterparty business's own site or standing at
    /// the station for a train: traffic it offered that was not carried.
    fn waiting(&self, counterparty: Counterparty, commodity: CommodityId) -> Option<f64> {
        match counterparty {
            Counterparty::Business(id) => {
                let b = &self.businesses[id.index()];
                Some(if b.is_open() {
                    b.status.waiting(commodity)
                } else {
                    0.0
                })
            }
            Counterparty::Public(_) => None,
        }
    }

    /// Whether a counterparty business has no room for more of a commodity: it stopped
    /// making it for want of trains, and offered all it could.
    fn is_full(&self, counterparty: Counterparty, commodity: CommodityId) -> bool {
        matches!(counterparty, Counterparty::Business(id) if self.businesses[id.index()].status.is_full_of(commodity))
    }

    /// The contested price in each market: where two or more open businesses sell the
    /// same thing, the cheapest delivered cost plus a margin sets the price for all.
    fn set_market_prices(&mut self) {
        let mut markets: HashMap<(SiteId, CommodityId), (Money, Option<Money>, u32)> =
            HashMap::new();
        for b in self.businesses.iter().filter(|b| b.is_open()) {
            for (i, n) in b.needs.iter().enumerate() {
                if n.direction != Direction::Out {
                    continue;
                }
                let (from, to) = b.ends(n);
                let volume = n.per_month * b.staffing();
                let contract = self
                    .by_counterparty
                    .get(&b.party)
                    .into_iter()
                    .flatten()
                    .find_map(|&k| {
                        let terms = &self.deals[k].terms;
                        let rate = terms.rate_for(n.commodity, from, to)?;
                        let rebate = terms
                            .clauses
                            .iter()
                            .find_map(|c| match c {
                                Clause::VolumeRebate {
                                    flow,
                                    threshold_per_month,
                                    share,
                                } if flow.matches(n.commodity, from, to)
                                    && volume >= *threshold_per_month =>
                                {
                                    Some(*share)
                                }
                                _ => None,
                            })
                            .unwrap_or(0.0);
                        Some(rate.scaled(1.0 - rebate))
                    });
                let freight = contract
                    .or_else(|| {
                        self.offers
                            .iter()
                            .find(|o| o.business == b.id && o.need == i)
                            .map(|o| o.per_unit)
                    })
                    .or(self.alternatives[b.id.index()][i])
                    .unwrap_or_default();
                let cost = b.unit_cost(n) + freight;
                let entry = markets.entry((n.counterpart, n.commodity)).or_insert((
                    n.counterpart_price,
                    None,
                    0,
                ));
                entry.0 = entry.0.min(n.counterpart_price);
                entry.1 = Some(entry.1.map_or(cost, |c| c.min(cost)));
                entry.2 += 1;
            }
        }
        self.market_prices.clear();
        for (key, (base, cheapest, sellers)) in markets {
            let price = match cheapest {
                Some(c) if sellers >= 2 => base.min(c.scaled(1.0 + tuning::COMPETITIVE_MARKUP)),
                _ => base,
            };
            self.market_prices.insert(key, price);
        }
    }

    /// Everything that happens at a month's end, in order.
    pub(crate) fn close_month(&mut self, end: GameTime, alt: &dyn AltTransport) {
        self.set_market_prices();
        self.charge_running_costs(end);
        self.ledger.service_debt(end);
        self.settle_deals(end);
        self.judge_businesses(end, alt);
        self.lapse_proposals(end);
        self.ledger.close_period(end);
    }

    fn charge_running_costs(&mut self, end: GameTime) {
        for b in self.businesses.iter().filter(|b| b.is_open()) {
            let w = tuning::FIXED_WAGE_SHARE;
            let cost = b.fixed_per_month.scaled(1.0 - w + w * b.staffing());
            let _ = self
                .ledger
                .transfer(end, Some(b.party), None, cost, Category::Operating, None);
        }
    }

    fn settle_deals(&mut self, end: GameTime) {
        let period_start = self.ledger.period_start();
        for k in 0..self.deals.len() {
            if !self.deals[k].is_active() {
                continue;
            }
            let first_month = self.deals[k].signed > period_start;
            let mut moves: Vec<(PartyId, Option<PartyId>, Money, Category)> = Vec::new();
            let mut breach_by_railway = false;
            let mut notes: Vec<f64> = Vec::new();
            let counterparty = self.deals[k].counterparty;
            for ci in 0..self.deals[k].terms.clauses.len() {
                let deal = &self.deals[k];
                let volume = deal.volume[ci];
                match deal.terms.clauses[ci] {
                    Clause::TrafficGuarantee {
                        flow,
                        per_month,
                        shortfall_per_unit,
                    } if !first_month => {
                        let waiting = self.waiting(counterparty, flow.commodity).unwrap_or(0.0);
                        let open = !matches!(counterparty, Counterparty::Business(b) if !self.businesses[b.index()].is_open());
                        let short = (per_month - volume - waiting).max(0.0);
                        if open && short > 0.0 && !self.is_full(counterparty, flow.commodity) {
                            moves.push((
                                deal.counterparty_party,
                                Some(deal.railway),
                                shortfall_per_unit.scaled(short),
                                Category::Penalty,
                            ));
                        }
                    }
                    Clause::ServiceLevel {
                        flow,
                        per_month,
                        penalty,
                        strikes_to_breach,
                    } if !first_month => {
                        let short = per_month - volume;
                        // Not the railway's fault if the traffic was never there.
                        let excused = self
                            .waiting(counterparty, flow.commodity)
                            .is_some_and(|w| w < short * 0.5);
                        if short > 1e-9 && !excused {
                            let strikes = self.deals[k].strikes[ci] + 1;
                            self.deals[k].strikes[ci] = strikes;
                            let deal = &self.deals[k];
                            moves.push((
                                deal.railway,
                                Some(deal.counterparty_party),
                                penalty,
                                Category::Penalty,
                            ));
                            self.events.push(Event::ServiceMissed {
                                deal: deal.id,
                                clause: ci,
                                strikes,
                            });
                            if strikes >= strikes_to_breach.max(1) {
                                breach_by_railway = true;
                            }
                        } else {
                            self.deals[k].strikes[ci] = 0;
                        }
                    }
                    Clause::VolumeRebate {
                        flow,
                        threshold_per_month,
                        share,
                    } if volume >= threshold_per_month && volume > 0.0 => {
                        let rate = rate_on(&deal.terms.clauses, &flow);
                        moves.push((
                            deal.railway,
                            Some(deal.counterparty_party),
                            rate.scaled(volume * share),
                            Category::Rebate,
                        ));
                    }
                    Clause::RevenueShare {
                        payer,
                        payee,
                        share,
                        base,
                    } => {
                        let from = deal.party(payer);
                        let amount = match base {
                            ShareBase::Profit => self
                                .ledger
                                .current(from)
                                .profit()
                                .max(Money::ZERO)
                                .scaled(share),
                            ShareBase::Freight => deal.freight_this_month.scaled(share),
                        };
                        moves.push((
                            from,
                            Some(deal.party(payee)),
                            amount,
                            Category::RevenueShare,
                        ));
                    }
                    Clause::Subsidy {
                        payer,
                        payee,
                        per_month,
                        flow,
                        min_per_month,
                    } => {
                        if flow.is_none() || volume >= min_per_month {
                            moves.push((
                                deal.party(payer),
                                Some(deal.party(payee)),
                                per_month,
                                Category::Subsidy,
                            ));
                        }
                    }
                    Clause::Capital {
                        on: Condition::LineArrives { by, .. },
                        ..
                    }
                    | Clause::Bond {
                        on: Condition::LineArrives { by, .. },
                        ..
                    }
                    | Clause::TownLots {
                        on: Condition::LineArrives { by, .. },
                        ..
                    } if !deal.settled[ci] && end > by => {
                        self.deals[k].settled[ci] = true;
                        self.events.push(Event::ConditionLapsed {
                            deal: self.deals[k].id,
                            clause: ci,
                        });
                    }
                    Clause::Rate { flow, .. } if !first_month => {
                        if let Counterparty::Business(b) = counterparty {
                            let business = &self.businesses[b.index()];
                            let promised = deal.terms.clauses.iter().find_map(|c| match c {
                                Clause::ServiceLevel {
                                    flow: f, per_month, ..
                                } if *f == flow => Some(*per_month),
                                _ => None,
                            });
                            let expected = promised.unwrap_or_else(|| {
                                business
                                    .needs
                                    .iter()
                                    .filter(|n| {
                                        let (from, to) = business.ends(n);
                                        flow.matches(n.commodity, from, to)
                                    })
                                    .map(|n| n.per_month * business.staffing())
                                    .sum()
                            });
                            if business.is_open() && expected > 0.0 {
                                let waiting =
                                    self.waiting(counterparty, flow.commodity).unwrap_or(0.0);
                                let short = (expected - volume).max(0.0);
                                notes.push(if waiting < short * 0.5 {
                                    1.0
                                } else {
                                    volume / expected
                                });
                            }
                        }
                    }
                    _ => {}
                }
            }
            let id = self.deals[k].id;
            let railway = self.deals[k].railway;
            for (from, to, amount, category) in moves {
                let _ = self
                    .ledger
                    .transfer(end, Some(from), to, amount, category, Some(id));
            }
            if let Counterparty::Business(b) = counterparty {
                for fulfilment in notes {
                    self.businesses[b.index()].note_service(railway, fulfilment);
                }
            }
            let deal = &mut self.deals[k];
            deal.volume.iter_mut().for_each(|v| *v = 0.0);
            deal.freight_this_month = Money::ZERO;
            deal.months_left = deal.months_left.saturating_sub(1);
            if breach_by_railway {
                self.end_deal(k, DealStatus::Breached { by: railway }, Some(railway));
                self.events.push(Event::DealBreached {
                    deal: id,
                    by: railway,
                });
            } else if self.deals[k].months_left == 0 {
                self.end_deal(k, DealStatus::Completed, None);
                self.events.push(Event::DealCompleted(id));
            }
        }
    }

    /// Whether a rate is agreed with a railway for one of a business's needs.
    fn contracted(&self, id: BusinessId, need: usize) -> bool {
        let b = &self.businesses[id.index()];
        let n = &b.needs[need];
        let (from, to) = b.ends(n);
        let deals = self.by_counterparty.get(&b.party).into_iter().flatten();
        deals.into_iter().any(|&k| self.deals[k].terms.rate_for(n.commodity, from, to).is_some())
    }

    /// What a prospect still lacks.
    fn requirements(&self, id: BusinessId, alt: &dyn AltTransport) -> Vec<Requirement> {
        let b = &self.businesses[id.index()];
        let mut missing = Vec::new();
        let cash = self.ledger.balance(b.party);
        if cash < b.capital_required {
            missing.push(Requirement::Capital(b.capital_required - cash));
        }
        if b.staffing() < tuning::MIN_STAFFING_TO_OPERATE {
            missing.push(Requirement::Labour(b.staffing()));
        }
        if b.status.water < tuning::MIN_WATER_TO_OPEN {
            missing.push(Requirement::Water(b.status.water));
        }
        for (i, n) in b.needs.iter().enumerate() {
            let Some(headroom) = pricing::headroom(b, i, self.counterpart_price(b, i)) else {
                continue;
            };
            if headroom <= Money::ZERO {
                missing.push(Requirement::Market(i));
                continue;
            }
            let (from, to) = b.ends(n);
            let by_alternative = self.alternatives[id.index()][i].is_some_and(|a| a < headroom);
            if !(self.contracted(id, i) && alt.joined_by_rail(from, to)) && !by_alternative {
                missing.push(Requirement::Transport(i));
            }
        }
        missing
    }

    fn judge_businesses(&mut self, end: GameTime, alt: &dyn AltTransport) {
        for bi in 0..self.businesses.len() {
            let id = BusinessId(bi as u32);
            match self.businesses[bi].stage {
                Stage::Failed => {}
                Stage::Prospect => self.judge_prospect(id, end, alt),
                Stage::Operating | Stage::Struggling => self.judge_open(id, end),
            }
        }
    }

    fn judge_prospect(&mut self, id: BusinessId, end: GameTime, alt: &dyn AltTransport) {
        let missing = self.requirements(id, alt);
        let b = &mut self.businesses[id.index()];
        if missing.is_empty() {
            let (party, capital) = (b.party, b.capital_required - b.working_capital.min(b.capital_required));
            b.stage = Stage::Operating;
            b.invested += capital;
            b.months_waiting = 0;
            b.missing.clear();
            let _ = self
                .ledger
                .transfer(end, Some(party), None, capital, Category::Capital, None);
            self.events.push(Event::BusinessFounded(id));
            return;
        }
        b.months_waiting += 1;
        b.missing = missing.clone();
        if b.months_waiting >= tuning::PROSPECT_PATIENCE_MONTHS {
            b.stage = Stage::Failed;
            self.events.push(Event::BusinessFailed(id));
            return;
        }
        // Lacking transport or money, it goes looking for a railway, unless one has
        // promised to come.
        let wants_partner = missing.iter().any(|m| match m {
            Requirement::Transport(i) => !self.contracted(id, *i),
            Requirement::Capital(_) => true,
            _ => false,
        });
        let asking = self.proposals.iter().any(|p| {
            p.status == crate::deal::ProposalStatus::Open
                && p.counterparty == Counterparty::Business(id)
        });
        if wants_partner
            && !asking
            && let Some(terms) = self.venture_ask(id, &missing)
        {
            self.post_ask(id, terms);
        }
    }

    /// The deal a prospect proposes to any railway: finance for a share of profit if it
    /// lacks capital, otherwise a traffic guarantee for a rate.
    fn venture_ask(&self, id: BusinessId, missing: &[Requirement]) -> Option<crate::deal::Terms> {
        let b = &self.businesses[id.index()];
        let i = b
            .needs
            .iter()
            .position(|n| n.direction == Direction::Out)
            .or((!b.needs.is_empty()).then_some(0))?;
        let n = &b.needs[i];
        let (from, to) = b.ends(n);
        let flow = Flow::new(n.commodity, Some(from), Some(to));
        let rate = self
            .offers
            .iter()
            .find(|o| o.business == id && o.need == i)?
            .per_unit;
        let short = missing.iter().find_map(|m| match m {
            Requirement::Capital(short) => Some(*short),
            _ => None,
        });
        Some(match short {
            Some(short) => shapes::revenue_share_venture(
                flow,
                rate,
                short,
                tuning::ASK_PROFIT_SHARE,
                tuning::ASK_MONTHS,
            ),
            None => shapes::traffic_guarantee(
                flow,
                rate,
                n.per_month * b.planned_staffing() * tuning::ASK_GUARANTEE_SHARE,
                rate.scaled(0.5),
                tuning::ASK_MONTHS,
            ),
        })
    }

    fn judge_open(&mut self, id: BusinessId, end: GameTime) {
        let party = self.businesses[id.index()].party;
        let cash = self.ledger.balance(party);
        let profit = self.ledger.current(party).profit();
        let b = &mut self.businesses[id.index()];
        b.months_in_debt = if cash < Money::ZERO {
            b.months_in_debt + 1
        } else {
            0
        };
        let short_of_hands = b.staffing() < tuning::MIN_STAFFING_TO_OPERATE;
        let trouble = b.months_in_debt >= tuning::MONTHS_IN_DEBT_TO_STRUGGLE || short_of_hands;
        b.missing = if short_of_hands {
            vec![Requirement::Labour(b.staffing())]
        } else {
            Vec::new()
        };
        match (b.stage, trouble) {
            (Stage::Operating, true) => {
                b.stage = Stage::Struggling;
                b.months_struggling = 1;
                self.events.push(Event::BusinessStruggling(id));
            }
            (Stage::Struggling, false) => {
                b.stage = Stage::Operating;
                b.months_struggling = 0;
                self.events.push(Event::BusinessRecovered(id));
            }
            (Stage::Struggling, true) => {
                b.months_struggling += 1;
                if b.months_struggling > tuning::MONTHS_STRUGGLING_TO_FAIL {
                    b.stage = Stage::Failed;
                    self.events.push(Event::BusinessFailed(id));
                    // A bankrupt cannot pay exit fees; its contracts simply end.
                    let deals: Vec<usize> = self
                        .by_counterparty
                        .get(&party)
                        .cloned()
                        .unwrap_or_default();
                    for k in deals {
                        self.end_deal(k, DealStatus::Breached { by: party }, None);
                        self.events.push(Event::DealBreached {
                            deal: self.deals[k].id,
                            by: party,
                        });
                    }
                    return;
                }
            }
            _ => {}
        }
        self.pay_dividends(id, end, cash, profit);
    }

    fn pay_dividends(&mut self, id: BusinessId, end: GameTime, cash: Money, profit: Money) {
        let b = &self.businesses[id.index()];
        let reserve = b.fixed_per_month.scaled(tuning::CASH_RESERVE_MONTHS);
        let payable = profit.scaled(tuning::DIVIDEND_PAYOUT).min(cash - reserve);
        if payable <= Money::ZERO {
            return;
        }
        let total = f64::from(b.total_shares().max(1));
        let party = b.party;
        let payouts: Vec<(PartyId, Money)> = b
            .owners
            .iter()
            .filter(|h| h.party != party)
            .map(|h| (h.party, payable.scaled(f64::from(h.shares) / total)))
            .collect();
        for (owner, amount) in payouts {
            let _ = self.ledger.transfer(
                end,
                Some(party),
                Some(owner),
                amount,
                Category::Dividend,
                None,
            );
        }
    }

    fn lapse_proposals(&mut self, end: GameTime) {
        let life = Span::days(30 * tuning::PROPOSAL_LIFETIME_MONTHS);
        for p in &mut self.proposals {
            let due = p.expires.unwrap_or(p.made + life);
            if p.status == crate::deal::ProposalStatus::Open && due <= end {
                p.status = crate::deal::ProposalStatus::Withdrawn;
                self.events.push(Event::ProposalWithdrawn(p.id));
            }
        }
    }
}

/// The freight rate a deal sets on a flow, for computing rebates.
fn rate_on(clauses: &[Clause], flow: &Flow) -> Money {
    clauses
        .iter()
        .find_map(|c| match c {
            Clause::Rate { flow: f, per_unit } if f == flow || f.commodity == flow.commodity => {
                Some(*per_unit)
            }
            _ => None,
        })
        .unwrap_or_default()
}
