//! The economy as a whole: the businesses, public bodies and railways, the proposals
//! between them, the deals they have signed, and the ledger. The game feeds it plain
//! data (site reports, deliveries, line arrivals, track built) and calls
//! [`Economy::advance`]; it reads back offers, proposals, deals, ledger entries and
//! [`Event`]s.
//!
//! Month-end settlement lives in `settle.rs`; this file holds the inputs, proposals,
//! signing and ownership.
use crate::{EconomyError, shapes, tuning};
use crate::business::{Business, BusinessId, BusinessSpec, Direction, Policy, SiteStatus, Stage};
use crate::deal::{
    Clause, Condition, Counterparty, Deal, DealId, DealStatus, Flow, Proposal, ProposalId,
    ProposalStatus, PublicBody, Side, Terms,
};
use crate::judge::{self, Verdict, View};
use crate::ledger::{Category, Ledger};
use crate::pricing::{self, AltTransport, Offer};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use logistically_core::{Calendar, CommodityId, GameTime, Money, PartyId, SiteId, Span};

/// Whether businesses and public bodies haggle. The owner has left this open; with
/// `TakeItOrLeaveIt` every proposal is simply accepted or refused, and objections are
/// still reported so the player knows why.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Negotiation {
    Negotiable,
    TakeItOrLeaveIt,
}

/// Cargo that arrived. Wired from the trains and handling crates.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Delivery {
    pub time: GameTime,
    pub from: SiteId,
    pub to: SiteId,
    pub commodity: CommodityId,
    pub quantity: f64,
    /// Who carried it: a railway, or anyone else (a teamster) the game names.
    pub carrier: PartyId,
}

/// Something that happened, for the game to show or act on.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Event {
    BusinessFounded(BusinessId),
    BusinessStruggling(BusinessId),
    BusinessRecovered(BusinessId),
    BusinessFailed(BusinessId),
    BusinessSold {
        business: BusinessId,
        buyer: PartyId,
        price: Money,
    },
    /// A counterparty posted or countered a proposal.
    ProposalPosted(ProposalId),
    ProposalWithdrawn(ProposalId),
    DealSigned(DealId),
    DealCompleted(DealId),
    DealBreached {
        deal: DealId,
        by: PartyId,
    },
    DealTerminated {
        deal: DealId,
        by: PartyId,
    },
    ServiceMissed {
        deal: DealId,
        clause: usize,
        strikes: u32,
    },
    ConditionMet {
        deal: DealId,
        clause: usize,
    },
    ConditionLapsed {
        deal: DealId,
        clause: usize,
    },
    LandGranted {
        deal: DealId,
        to: PartyId,
        hectares: f64,
    },
}

#[derive(Serialize, Deserialize)]
pub struct Economy {
    pub(crate) calendar: Calendar,
    pub(crate) negotiation: Negotiation,
    pub(crate) now: GameTime,
    pub(crate) next_close: GameTime,
    pub(crate) businesses: Vec<Business>,
    #[serde(serialize_with = "logistically_core::saved::sorted_map")]
    pub(crate) by_site: HashMap<SiteId, BusinessId>,
    #[serde(serialize_with = "logistically_core::saved::sorted_map")]
    pub(crate) by_party: HashMap<PartyId, BusinessId>,
    pub(crate) bodies: Vec<PublicBody>,
    pub(crate) railways: Vec<PartyId>,
    pub(crate) proposals: Vec<Proposal>,
    pub(crate) deals: Vec<Deal>,
    /// Active deals with clauses counting a railway's traffic, by (railway, commodity,
    /// origin), so a delivery finds its clauses without scanning every deal. Flows open
    /// at the origin are filed under `None`.
    #[serde(serialize_with = "logistically_core::saved::sorted_map")]
    pub(crate) by_carriage: HashMap<(PartyId, CommodityId, Option<SiteId>), Vec<usize>>,
    /// Active deals by counterparty party.
    #[serde(serialize_with = "logistically_core::saved::sorted_map")]
    pub(crate) by_counterparty: HashMap<PartyId, Vec<usize>>,
    pub(crate) ledger: Ledger,
    pub(crate) offers: Vec<Offer>,
    /// Per business, per need: the alternative cost last seen.
    pub(crate) alternatives: Vec<Vec<Option<Money>>>,
    #[serde(serialize_with = "logistically_core::saved::sorted_map")]
    pub(crate) market_prices: HashMap<(SiteId, CommodityId), Money>,
    /// The share of its price a commodity fetches in each market whose dealers have more
    /// than they can sell. Those not listed fetch all of it.
    pub(crate) price_shares: BTreeMap<(SiteId, CommodityId), f64>,
    pub(crate) arrivals: Vec<(PartyId, SiteId, GameTime)>,
    pub(crate) events: Vec<Event>,
}

impl Economy {
    pub fn new(calendar: Calendar, start: GameTime, negotiation: Negotiation) -> Economy {
        Economy {
            calendar,
            negotiation,
            now: start,
            next_close: next_month_start(&calendar, start),
            businesses: Vec::new(),
            by_site: HashMap::new(),
            by_party: HashMap::new(),
            bodies: Vec::new(),
            railways: Vec::new(),
            proposals: Vec::new(),
            deals: Vec::new(),
            by_carriage: HashMap::new(),
            by_counterparty: HashMap::new(),
            ledger: Ledger::new(start),
            offers: Vec::new(),
            alternatives: Vec::new(),
            market_prices: HashMap::new(),
            price_shares: BTreeMap::new(),
            arrivals: Vec::new(),
            events: Vec::new(),
        }
    }

    pub fn now(&self) -> GameTime {
        self.now
    }

    /// When the next month-end settlement falls.
    pub fn next_settlement(&self) -> GameTime {
        self.next_close
    }

    pub fn set_negotiation(&mut self, negotiation: Negotiation) {
        self.negotiation = negotiation;
    }

    /// Registers a railway company (the player's or a rival's) with starting cash.
    pub fn add_railway(&mut self, party: PartyId, cash: Money) -> Result<(), EconomyError> {
        if !self.railways.contains(&party) {
            self.railways.push(party);
        }
        self.ledger
            .deposit(self.now, party, cash, Category::Capital)
    }

    pub fn is_railway(&self, party: PartyId) -> bool {
        self.railways.contains(&party)
    }

    /// Books a payment made outside any deal, at the economy's current time: track
    /// built, wagons bought, a company town put up, wages of the railway's own crews.
    /// `None` on either side is the world outside the simulation.
    pub fn book(
        &mut self,
        from: Option<PartyId>,
        to: Option<PartyId>,
        amount: Money,
        category: Category,
    ) -> Result<(), EconomyError> {
        self.ledger
            .transfer(self.now, from, to, amount, category, None)
    }

    /// Lends money outside any deal: a bank's mortgage loan to a railway, repaid in
    /// equal monthly instalments from the next month's end.
    pub fn lend(
        &mut self,
        lender: PartyId,
        borrower: PartyId,
        principal: Money,
        annual_rate: f64,
        months: u32,
    ) -> Result<crate::ledger::LoanId, EconomyError> {
        self.ledger
            .lend(self.now, lender, borrower, principal, annual_rate, months, None)
    }

    /// A railway's creditors take it over: its loans and bonds are settled out of its
    /// property and nothing more is paid on them. Returns the debt taken over.
    pub fn foreclose(&mut self, borrower: PartyId) -> Money {
        self.ledger.foreclose(borrower)
    }

    /// Pays off a loan ahead of its term.
    pub fn repay_loan(&mut self, loan: crate::ledger::LoanId) -> Result<Money, EconomyError> {
        self.ledger.repay(self.now, loan)
    }

    /// Adds a business whose starting cash comes from outside the simulation.
    pub fn add_business(&mut self, spec: BusinessSpec) -> Result<BusinessId, EconomyError> {
        if spec.cash < Money::ZERO
            || spec.fixed_per_month < Money::ZERO
            || spec.capital_required < Money::ZERO
        {
            return Err(EconomyError::NegativeAmount);
        }
        if spec.needs.iter().any(|n| !crate::is_quantity(n.per_month)) {
            return Err(EconomyError::BadTerms(
                "a need's monthly quantity must be a non-negative number",
            ));
        }
        if self.by_party.contains_key(&spec.party) || self.by_site.contains_key(&spec.site) {
            return Err(EconomyError::BadTerms(
                "a business needs its own party and its own site",
            ));
        }
        let id = BusinessId(self.businesses.len() as u32);
        let cash = spec.cash;
        let business = Business::new(id, spec);
        self.ledger
            .deposit(self.now, business.party, cash, Category::Capital)?;
        self.by_site.insert(business.site, id);
        self.by_party.insert(business.party, id);
        self.alternatives.push(vec![None; business.needs.len()]);
        self.businesses.push(business);
        Ok(id)
    }

    /// Sets how much of a prospect's capital it keeps in hand as working capital when it
    /// opens, rather than sinking into its works.
    pub fn set_working_capital(&mut self, business: BusinessId, amount: Money) -> Result<(), EconomyError> {
        let b = self.businesses.get_mut(business.index()).ok_or(EconomyError::UnknownBusiness)?;
        if amount < Money::ZERO || amount > b.capital_required {
            return Err(EconomyError::BadTerms("working capital must be part of the capital required"));
        }
        b.working_capital = amount;
        Ok(())
    }

    /// A party founds a business with its own money: `paid_in` moves from the founder's
    /// account into the new business, and the founder holds every share.
    pub fn found_business(
        &mut self,
        mut spec: BusinessSpec,
        paid_in: Money,
    ) -> Result<BusinessId, EconomyError> {
        if paid_in < Money::ZERO {
            return Err(EconomyError::NegativeAmount);
        }
        spec.cash = Money::ZERO;
        let founder = spec.founder;
        let id = self.add_business(spec)?;
        let party = self.businesses[id.index()].party;
        self.ledger.transfer(
            self.now,
            Some(founder),
            Some(party),
            paid_in,
            Category::Equity,
            None,
        )?;
        self.businesses[id.index()].invested += paid_in;
        Ok(id)
    }

    pub fn add_public_body(&mut self, body: PublicBody) -> Result<(), EconomyError> {
        if body.budget < Money::ZERO {
            return Err(EconomyError::NegativeAmount);
        }
        self.bodies.retain(|b| b.party != body.party);
        self.bodies.push(body);
        Ok(())
    }

    pub fn business(&self, id: BusinessId) -> Option<&Business> {
        self.businesses.get(id.index())
    }

    pub fn business_at(&self, site: SiteId) -> Option<&Business> {
        self.by_site.get(&site).and_then(|id| self.business(*id))
    }

    pub fn businesses(&self) -> &[Business] {
        &self.businesses
    }

    pub fn public_body(&self, party: PartyId) -> Option<&PublicBody> {
        self.bodies.iter().find(|b| b.party == party)
    }

    pub fn ledger(&self) -> &Ledger {
        &self.ledger
    }

    pub fn cash(&self, party: PartyId) -> Money {
        self.ledger.balance(party)
    }

    /// Standing offers as of the last refresh.
    pub fn offers(&self) -> &[Offer] {
        &self.offers
    }

    /// Offers open to a carrier: those not restricted to another by an owner's policy.
    pub fn offers_for(&self, carrier: PartyId) -> impl Iterator<Item = &Offer> {
        self.offers
            .iter()
            .filter(move |o| o.only_carrier.is_none_or(|c| c == carrier))
    }

    pub fn proposal(&self, id: ProposalId) -> Option<&Proposal> {
        self.proposals.get(id.0 as usize)
    }

    pub fn open_proposals(&self) -> impl Iterator<Item = &Proposal> {
        self.proposals
            .iter()
            .filter(|p| p.status == ProposalStatus::Open)
    }

    pub fn deal(&self, id: DealId) -> Option<&Deal> {
        self.deals.get(id.0 as usize)
    }

    pub fn deals(&self) -> &[Deal] {
        &self.deals
    }

    pub fn active_deals(&self) -> impl Iterator<Item = &Deal> {
        self.deals.iter().filter(|d| d.is_active())
    }

    /// The market price in force at a site for a commodity, after competition.
    pub fn market_price(&self, site: SiteId, commodity: CommodityId) -> Option<Money> {
        self.market_prices.get(&(site, commodity)).copied()
    }

    /// The dealers of a market will now give this share (0 to 1) of the price for a
    /// commodity: less than all of it when they have more in hand than they can sell.
    pub fn set_price_share(&mut self, site: SiteId, commodity: CommodityId, share: f64) {
        if share >= 1.0 || !share.is_finite() {
            self.price_shares.remove(&(site, commodity));
        } else {
            self.price_shares.insert((site, commodity), share.max(0.0));
        }
    }

    pub fn price_share(&self, site: SiteId, commodity: CommodityId) -> f64 {
        self.price_shares.get(&(site, commodity)).copied().unwrap_or(1.0)
    }

    /// An open business has paid `cost` out of its own till to change its plant: from now
    /// on every need of it is `by` times what it was, and its costs by the month are
    /// `fixed_per_month`.
    pub fn resize_business(&mut self, id: BusinessId, by: f64, fixed_per_month: Money, cost: Money) -> Result<(), EconomyError> {
        if !(by.is_finite() && by > 0.0) || fixed_per_month < Money::ZERO || cost < Money::ZERO {
            return Err(EconomyError::NegativeAmount);
        }
        let b = self.businesses.get_mut(id.index()).ok_or(EconomyError::UnknownBusiness)?;
        for need in &mut b.needs {
            need.per_month *= by;
        }
        b.fixed_per_month = fixed_per_month;
        b.invested += cost;
        let party = b.party;
        self.ledger.transfer(self.now, Some(party), None, cost, Category::Capital, None)
    }

    /// An open business asks any railway to put up `amount` toward more plant, for the
    /// share of profit a prospect would give, at the rate it pays now. False if it is
    /// asking already, or has nothing it would ship.
    pub fn ask_for_capital(&mut self, id: BusinessId, amount: Money) -> bool {
        let asking = self
            .proposals
            .iter()
            .any(|p| p.status == ProposalStatus::Open && p.from_counterparty && p.counterparty == Counterparty::Business(id));
        let Some(b) = self.businesses.get(id.index()).filter(|b| b.is_open() && !asking) else {
            return false;
        };
        let Some((i, n)) = b.needs.iter().enumerate().find(|(_, n)| n.direction == Direction::Out) else {
            return false;
        };
        let (from, to) = b.ends(n);
        let agreed = self.active_deals().filter(|d| d.counterparty_party == b.party).find_map(|d| d.terms.rate_for(n.commodity, from, to));
        let Some(rate) = agreed.or_else(|| self.offers.iter().find(|o| o.business == id && o.need == i).map(|o| o.per_unit)) else {
            return false;
        };
        let flow = Flow::new(n.commodity, Some(from), Some(to));
        let terms = shapes::revenue_share_venture(flow, rate, amount, tuning::ASK_PROFIT_SHARE, tuning::ASK_MONTHS);
        self.post_ask(id, terms);
        true
    }

    /// Events since the last call.
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    // ---- Inputs ------------------------------------------------------------------

    /// The latest status of a business's site.
    pub fn report_site(&mut self, status: SiteStatus) -> Result<(), EconomyError> {
        let id = *self
            .by_site
            .get(&status.site)
            .ok_or(EconomyError::UnknownBusiness)?;
        if !(0.0..=1.0).contains(&status.staffing) {
            return Err(EconomyError::BadTerms("staffing is a fraction from 0 to 1"));
        }
        self.businesses[id.index()].status = status;
        Ok(())
    }

    /// The railway's line has reached a site. Conditional payments waiting on it fall
    /// due if it is in time.
    pub fn report_line_arrival(
        &mut self,
        railway: PartyId,
        site: SiteId,
        at: GameTime,
    ) -> Result<(), EconomyError> {
        if !self.is_railway(railway) {
            return Err(EconomyError::UnknownParty);
        }
        self.arrivals.push((railway, site, at));
        for i in 0..self.deals.len() {
            if self.deals[i].is_active() && self.deals[i].railway == railway {
                self.settle_arrival(i, site, at)?;
            }
        }
        Ok(())
    }

    /// The railway has built `km` of line. Land grants in force pay out for it.
    pub fn report_track_built(
        &mut self,
        railway: PartyId,
        km: f64,
        at: GameTime,
    ) -> Result<(), EconomyError> {
        if !crate::is_quantity(km) {
            return Err(EconomyError::BadTerms(
                "kilometres built must be a non-negative number",
            ));
        }
        for deal in self
            .deals
            .iter_mut()
            .filter(|d| d.is_active() && d.railway == railway)
        {
            for (i, clause) in deal.terms.clauses.iter().enumerate() {
                if let Clause::LandGrant {
                    grantee,
                    hectares_per_km,
                    max_km,
                    by,
                    ..
                } = *clause
                {
                    let room = (max_km - deal.km_granted[i]).max(0.0);
                    let counted = km.min(room);
                    if at <= by && counted > 0.0 {
                        deal.km_granted[i] += counted;
                        let to = match grantee {
                            Side::Railway => deal.railway,
                            Side::Counterparty => deal.counterparty_party,
                            Side::Other(p) => p,
                        };
                        self.events.push(Event::LandGranted {
                            deal: deal.id,
                            to,
                            hectares: counted * hectares_per_km,
                        });
                    }
                }
            }
        }
        Ok(())
    }

    // ---- Proposals and signing -------------------------------------------------------

    /// A railway puts terms to a business or public body, which answers at once.
    pub fn propose(
        &mut self,
        railway: PartyId,
        counterparty: Counterparty,
        terms: Terms,
    ) -> Result<(ProposalId, Verdict), EconomyError> {
        if !self.is_railway(railway) {
            return Err(EconomyError::UnknownParty);
        }
        terms.validate()?;
        let verdict = match counterparty {
            Counterparty::Business(id) => {
                let b = self.business(id).ok_or(EconomyError::UnknownBusiness)?;
                if b.stage == Stage::Failed {
                    return Err(EconomyError::BadTerms(
                        "a failed business signs nothing until someone buys it",
                    ));
                }
                self.judge_for(id, railway, &terms)
            }
            Counterparty::Public(party) => {
                let body = self.public_body(party).ok_or(EconomyError::UnknownParty)?;
                judge::judge_public(
                    body,
                    &terms,
                    self.negotiation == Negotiation::Negotiable,
                    self.now,
                )
            }
        };
        let id = self.push_proposal(
            Some(railway),
            counterparty,
            false,
            terms.clone(),
            Vec::new(),
        );
        match &verdict {
            Verdict::Accept => {
                let deal = self.sign(railway, counterparty, terms)?;
                self.proposals[id.0 as usize].status = ProposalStatus::Accepted(deal);
            }
            Verdict::Counter { terms, objections } => {
                let counter = self.push_proposal(
                    Some(railway),
                    counterparty,
                    true,
                    terms.clone(),
                    objections.clone(),
                );
                self.proposals[id.0 as usize].status = ProposalStatus::Countered(counter);
                self.events.push(Event::ProposalPosted(counter));
            }
            Verdict::Reject { .. } => {
                self.proposals[id.0 as usize].status = ProposalStatus::Rejected
            }
        }
        Ok((id, verdict))
    }

    /// A railway accepts a counterparty's ask or counter-proposal.
    pub fn accept(
        &mut self,
        railway: PartyId,
        proposal: ProposalId,
    ) -> Result<DealId, EconomyError> {
        if !self.is_railway(railway) {
            return Err(EconomyError::UnknownParty);
        }
        let p = self
            .proposal(proposal)
            .ok_or(EconomyError::UnknownProposal)?;
        if p.status != ProposalStatus::Open
            || !p.from_counterparty
            || p.railway.is_some_and(|r| r != railway)
            || p.expires.is_some_and(|t| t <= self.now)
        {
            return Err(EconomyError::ProposalClosed);
        }
        let (counterparty, terms) = (p.counterparty, p.terms.clone());
        let deal = self.sign(railway, counterparty, terms)?;
        self.proposals[proposal.0 as usize].status = ProposalStatus::Accepted(deal);
        Ok(deal)
    }

    /// Withdraws an open proposal.
    pub fn withdraw(&mut self, proposal: ProposalId) -> Result<(), EconomyError> {
        let p = self
            .proposals
            .get_mut(proposal.0 as usize)
            .ok_or(EconomyError::UnknownProposal)?;
        if p.status != ProposalStatus::Open {
            return Err(EconomyError::ProposalClosed);
        }
        p.status = ProposalStatus::Withdrawn;
        Ok(())
    }

    /// Ends a deal early. The party ending it pays the other the exit fee.
    pub fn terminate(&mut self, deal: DealId, by: PartyId) -> Result<(), EconomyError> {
        let index = deal.0 as usize;
        let d = self.deals.get(index).ok_or(EconomyError::UnknownDeal)?;
        if !d.is_active() {
            return Err(EconomyError::BadTerms("the deal has already ended"));
        }
        if by != d.railway && by != d.counterparty_party {
            return Err(EconomyError::UnknownParty);
        }
        self.end_deal(index, DealStatus::Terminated { by }, Some(by));
        self.events.push(Event::DealTerminated { deal, by });
        Ok(())
    }

    fn push_proposal(
        &mut self,
        railway: Option<PartyId>,
        counterparty: Counterparty,
        from_counterparty: bool,
        terms: Terms,
        objections: Vec<judge::Objection>,
    ) -> ProposalId {
        let id = ProposalId(self.proposals.len() as u32);
        self.proposals.push(Proposal {
            id,
            railway,
            counterparty,
            from_counterparty,
            terms,
            made: self.now,
            status: ProposalStatus::Open,
            objections,
            expires: None,
        });
        id
    }

    /// A public body puts standing terms of its own on the table: a town's offer of
    /// aid to whichever railway (or to `railway` alone) takes it up. It stands until
    /// `expires` rather than the usual few months.
    pub fn post_offer(
        &mut self,
        body: PartyId,
        railway: Option<PartyId>,
        terms: Terms,
        expires: GameTime,
    ) -> Result<ProposalId, EconomyError> {
        if self.public_body(body).is_none() {
            return Err(EconomyError::UnknownParty);
        }
        terms.validate()?;
        let id = self.push_proposal(railway, Counterparty::Public(body), true, terms, Vec::new());
        self.proposals[id.0 as usize].expires = Some(expires);
        self.events.push(Event::ProposalPosted(id));
        Ok(id)
    }

    /// The category money paid under a capital clause is booked as: a gift from a
    /// public body is aid; anything else is capital.
    fn capital_category(&self, deal: &Deal, from: Side) -> Category {
        match (deal.counterparty, from) {
            (Counterparty::Public(_), Side::Counterparty) => Category::Aid,
            _ => Category::Capital,
        }
    }

    /// A business posts terms of its own, open to any railway.
    pub(crate) fn post_ask(&mut self, business: BusinessId, terms: Terms) -> ProposalId {
        let id = self.push_proposal(
            None,
            Counterparty::Business(business),
            true,
            terms,
            Vec::new(),
        );
        self.events.push(Event::ProposalPosted(id));
        id
    }

    /// Per need of a business: the price at the other end, and its best alternative to
    /// this railway (wagon teams, or a contract it holds with another carrier).
    pub(crate) fn view_inputs(
        &self,
        id: BusinessId,
        railway: PartyId,
    ) -> (Vec<Money>, Vec<Option<Money>>) {
        let b = &self.businesses[id.index()];
        let mut prices = Vec::with_capacity(b.needs.len());
        let mut alts = Vec::with_capacity(b.needs.len());
        for (i, need) in b.needs.iter().enumerate() {
            prices.push(self.counterpart_price(b, i));
            let (from, to) = b.ends(need);
            let mut best = self.alternatives[id.index()].get(i).copied().flatten();
            for &di in self.by_counterparty.get(&b.party).into_iter().flatten() {
                let deal = &self.deals[di];
                if deal.railway != railway
                    && let Some(rate) = deal.terms.rate_for(need.commodity, from, to)
                {
                    best = Some(best.map_or(rate, |b| b.min(rate)));
                }
            }
            alts.push(best);
        }
        (prices, alts)
    }

    /// Price at the other end of a need: the contested market price for an output.
    pub(crate) fn counterpart_price(&self, b: &Business, need: usize) -> Money {
        let n = &b.needs[need];
        match n.direction {
            Direction::In => n.counterpart_price,
            Direction::Out => self
                .market_prices
                .get(&(n.counterpart, n.commodity))
                .copied()
                .unwrap_or(n.counterpart_price)
                .scaled(self.price_share(n.counterpart, n.commodity)),
        }
    }

    /// What a business gets for a unit of an output sold at a place: the price it reckons
    /// on, as far as the dealers there will give it.
    pub(crate) fn proceeds_at(&self, b: &Business, need: usize, to: SiteId) -> Money {
        let n = &b.needs[need];
        let price = self.market_prices.get(&(n.counterpart, n.commodity)).copied().unwrap_or(n.counterpart_price);
        price.scaled(self.price_share(to, n.commodity))
    }

    /// Units a month that businesses other than `except` ship on a flow.
    fn volume_of_others(&self, except: BusinessId, flow: &Flow) -> f64 {
        self.businesses
            .iter()
            .filter(|b| b.id != except && b.is_open())
            .flat_map(|b| {
                b.needs.iter().filter_map(move |n| {
                    let (from, to) = b.ends(n);
                    flow.matches(n.commodity, from, to)
                        .then_some(n.per_month * b.staffing())
                })
            })
            .sum()
    }

    pub(crate) fn judge_for(&self, id: BusinessId, railway: PartyId, terms: &Terms) -> Verdict {
        let b = &self.businesses[id.index()];
        let (prices, alts) = self.view_inputs(id, railway);
        let others = |f: &Flow| self.volume_of_others(id, f);
        let view = View {
            business: b,
            railway,
            cash: self.ledger.balance(b.party),
            prices: &prices,
            alternatives: &alts,
            other_volume: &others,
        };
        judge::judge_business(&view, terms, self.negotiation == Negotiation::Negotiable)
    }

    /// Signs terms into a deal and carries out everything due at signing.
    fn sign(
        &mut self,
        railway: PartyId,
        counterparty: Counterparty,
        terms: Terms,
    ) -> Result<DealId, EconomyError> {
        let cp_party = match counterparty {
            Counterparty::Business(id) => {
                self.business(id)
                    .ok_or(EconomyError::UnknownBusiness)?
                    .party
            }
            Counterparty::Public(p) => p,
        };
        let id = DealId(self.deals.len() as u32);
        let index = self.deals.len();
        let mut deal = Deal::new(id, railway, counterparty, cp_party, terms, self.now);
        let now = self.now;
        for (i, clause) in deal.terms.clauses.clone().iter().enumerate() {
            match *clause {
                Clause::Capital {
                    from,
                    to,
                    amount,
                    on: Condition::AtSigning,
                } => {
                    let to_party = to.map(|s| deal.party(s));
                    let category = self.capital_category(&deal, from);
                    self.ledger.transfer(
                        now,
                        Some(deal.party(from)),
                        to_party,
                        amount,
                        category,
                        Some(id),
                    )?;
                    deal.settled[i] = true;
                    if let (Counterparty::Business(b), Some(Side::Counterparty)) =
                        (counterparty, to)
                    {
                        self.businesses[b.index()].invested += amount;
                    }
                }
                Clause::Equity { to, shares } => {
                    if let Counterparty::Business(b) = counterparty {
                        let holder = deal.party(to);
                        self.businesses[b.index()].issue_shares(holder, shares);
                    }
                }
                Clause::Advance {
                    lender,
                    borrower,
                    amount,
                    ..
                } => {
                    self.ledger.transfer(
                        now,
                        Some(deal.party(lender)),
                        Some(deal.party(borrower)),
                        amount,
                        Category::Advance,
                        Some(id),
                    )?;
                    deal.outstanding[i] = amount;
                }
                Clause::Loan {
                    lender,
                    borrower,
                    principal,
                    annual_rate,
                    months,
                } => {
                    self.ledger.lend(
                        now,
                        deal.party(lender),
                        deal.party(borrower),
                        principal,
                        annual_rate,
                        months,
                        Some(id),
                    )?;
                }
                Clause::Bond {
                    issuer,
                    holder,
                    face,
                    annual_coupon,
                    months,
                    on: Condition::AtSigning,
                } => {
                    self.ledger.issue_bond(
                        now,
                        deal.party(issuer),
                        deal.party(holder),
                        face,
                        annual_coupon,
                        months,
                        Some(id),
                    )?;
                    deal.settled[i] = true;
                }
                Clause::TownLots {
                    on: Condition::AtSigning,
                    ..
                } => {
                    deal.settled[i] = true;
                    self.events.push(Event::ConditionMet { deal: id, clause: i });
                }
                _ => {}
            }
        }
        for c in &deal.terms.clauses {
            if let Some(flow) = clause_flow(c) {
                let list = self
                    .by_carriage
                    .entry((railway, flow.commodity, flow.from))
                    .or_default();
                if !list.contains(&index) {
                    list.push(index);
                }
            }
        }
        self.by_counterparty
            .entry(cp_party)
            .or_default()
            .push(index);
        self.deals.push(deal);
        // A line that already arrived satisfies conditions at once.
        let arrivals: Vec<_> = self
            .arrivals
            .iter()
            .filter(|a| a.0 == railway)
            .map(|a| (a.1, a.2))
            .collect();
        for (site, at) in arrivals {
            self.settle_arrival(index, site, at)?;
        }
        self.events.push(Event::DealSigned(id));
        Ok(id)
    }

    /// Pays out conditional clauses of one deal that wait on the line reaching `site`.
    fn settle_arrival(
        &mut self,
        index: usize,
        site: SiteId,
        at: GameTime,
    ) -> Result<(), EconomyError> {
        let now = self.now;
        for i in 0..self.deals[index].terms.clauses.len() {
            let deal = &self.deals[index];
            if deal.settled[i] {
                continue;
            }
            let id = deal.id;
            match deal.terms.clauses[i] {
                Clause::Capital {
                    from,
                    to,
                    amount,
                    on: Condition::LineArrives { site: s, by },
                } if s == site && at <= by => {
                    let category = self.capital_category(deal, from);
                    let (from, to) = (deal.party(from), to.map(|t| deal.party(t)));
                    self.ledger.transfer(now, Some(from), to, amount, category, Some(id))?;
                }
                Clause::TownLots {
                    on: Condition::LineArrives { site: s, by },
                    ..
                } if s == site && at <= by => {}
                Clause::Bond {
                    issuer,
                    holder,
                    face,
                    annual_coupon,
                    months,
                    on: Condition::LineArrives { site: s, by },
                } if s == site && at <= by => {
                    let (issuer, holder) = (deal.party(issuer), deal.party(holder));
                    self.ledger.issue_bond(
                        now,
                        issuer,
                        holder,
                        face,
                        annual_coupon,
                        months,
                        Some(id),
                    )?;
                }
                _ => continue,
            }
            self.deals[index].settled[i] = true;
            self.events.push(Event::ConditionMet {
                deal: id,
                clause: i,
            });
        }
        Ok(())
    }

    /// Ends a deal: the party at fault (if any) pays the exit fee, and advances still
    /// outstanding are repaid in cash.
    pub(crate) fn end_deal(
        &mut self,
        index: usize,
        status: DealStatus,
        fee_payer: Option<PartyId>,
    ) {
        let now = self.now;
        let deal = &mut self.deals[index];
        deal.status = status;
        let id = deal.id;
        let fee = deal.terms.exit_fee();
        let mut moves = Vec::new();
        if let Some(payer) = fee_payer {
            let payee = if payer == deal.railway {
                deal.counterparty_party
            } else {
                deal.railway
            };
            moves.push((payer, payee, fee, Category::Penalty));
        }
        for (i, clause) in deal.terms.clauses.iter().enumerate() {
            if let Clause::Advance {
                lender, borrower, ..
            } = *clause
            {
                let owed = std::mem::take(&mut deal.outstanding[i]);
                moves.push((
                    deal.party(borrower),
                    deal.party(lender),
                    owed,
                    Category::Advance,
                ));
            }
        }
        for (from, to, amount, category) in moves {
            // Amounts are never negative here.
            let _ = self
                .ledger
                .transfer(now, Some(from), Some(to), amount, category, Some(id));
        }
        for list in self.by_carriage.values_mut() {
            list.retain(|&d| d != index);
        }
        for list in self.by_counterparty.values_mut() {
            list.retain(|&d| d != index);
        }
    }

    // ---- Ownership -------------------------------------------------------------------

    /// `buyer` buys `shares` from `seller` for `price` in all.
    pub fn buy_shares(
        &mut self,
        buyer: PartyId,
        business: BusinessId,
        seller: PartyId,
        shares: u32,
        price: Money,
    ) -> Result<(), EconomyError> {
        if price < Money::ZERO {
            return Err(EconomyError::NegativeAmount);
        }
        let b = self
            .businesses
            .get_mut(business.index())
            .ok_or(EconomyError::UnknownBusiness)?;
        b.move_shares(seller, buyer, shares)?;
        self.ledger.transfer(
            self.now,
            Some(buyer),
            Some(seller),
            price,
            Category::Equity,
            None,
        )
    }

    /// What a failed business would sell for, whole.
    pub fn liquidation_price(&self, business: BusinessId) -> Option<Money> {
        let b = self.business(business)?;
        (b.stage == Stage::Failed).then(|| b.invested.scaled(crate::tuning::LIQUIDATION_SHARE))
    }

    /// Buys a failed business outright. Its debts are discharged, the old owners share
    /// the price, and it becomes a prospect again that reopens once it has transport,
    /// workers and a market.
    pub fn buy_failed(
        &mut self,
        buyer: PartyId,
        business: BusinessId,
    ) -> Result<Money, EconomyError> {
        let price = self
            .liquidation_price(business)
            .ok_or(EconomyError::NotForSale)?;
        let now = self.now;
        let b = &self.businesses[business.index()];
        let party = b.party;
        let total = f64::from(b.total_shares().max(1));
        let payouts: Vec<(PartyId, Money)> = b
            .owners
            .iter()
            .map(|h| (h.party, price.scaled(f64::from(h.shares) / total)))
            .collect();
        for (owner, amount) in payouts {
            self.ledger.transfer(
                now,
                Some(buyer),
                Some(owner),
                amount,
                Category::Equity,
                None,
            )?;
        }
        let debt = -self.ledger.balance(party);
        if debt > Money::ZERO {
            self.ledger
                .transfer(now, None, Some(party), debt, Category::Capital, None)?;
        }
        let b = &mut self.businesses[business.index()];
        let shares = b.total_shares().max(crate::tuning::SHARES_AT_FOUNDING);
        b.owners = vec![crate::business::Holding {
            party: buyer,
            shares,
        }];
        b.stage = Stage::Prospect;
        b.capital_required = Money::ZERO;
        b.policy = Policy::default();
        b.months_in_debt = 0;
        b.months_struggling = 0;
        b.months_waiting = 0;
        self.events.push(Event::BusinessSold {
            business,
            buyer,
            price,
        });
        Ok(price)
    }

    /// The controlling owner sets the business's policy.
    pub fn set_policy(
        &mut self,
        by: PartyId,
        business: BusinessId,
        policy: Policy,
    ) -> Result<(), EconomyError> {
        if !crate::is_quantity(policy.rate_factor) {
            return Err(EconomyError::BadTerms(
                "the rate factor must be a non-negative number",
            ));
        }
        let b = self
            .businesses
            .get_mut(business.index())
            .ok_or(EconomyError::UnknownBusiness)?;
        if b.controller() != Some(by) {
            return Err(EconomyError::NotInControl);
        }
        b.policy = policy;
        Ok(())
    }

    // ---- Time --------------------------------------------------------------------------

    /// Brings the economy up to `now`: every month-end passed is settled in turn, then
    /// offers are refreshed. Returns the events since the last call.
    pub fn advance(&mut self, now: GameTime, alt: &dyn AltTransport) -> Vec<Event> {
        while self.next_close <= now {
            let end = self.next_close;
            self.now = end;
            self.refresh_offers(alt);
            self.close_month(end, alt);
            self.next_close = next_month_start(&self.calendar, end);
        }
        if now > self.now {
            self.now = now;
        }
        self.refresh_offers(alt);
        self.take_events()
    }

    /// Recomputes every standing offer and the alternatives behind them.
    pub fn refresh_offers(&mut self, alt: &dyn AltTransport) {
        self.offers.clear();
        for bi in 0..self.businesses.len() {
            let b = &self.businesses[bi];
            if b.stage == Stage::Failed {
                continue;
            }
            for i in 0..b.needs.len() {
                let (from, to) = b.ends(&b.needs[i]);
                self.alternatives[bi][i] = alt.cost_per_unit(from, to, b.needs[i].commodity);
                let price = self.counterpart_price(b, i);
                if let Some(offer) = pricing::price_offer(b, i, price, alt) {
                    self.offers.push(offer);
                }
            }
        }
    }
}

/// The flow a clause counts deliveries on, if any.
pub(crate) fn clause_flow(c: &Clause) -> Option<Flow> {
    match c {
        Clause::Rate { flow, .. }
        | Clause::PerUnit { flow, .. }
        | Clause::TrafficGuarantee { flow, .. }
        | Clause::ServiceLevel { flow, .. }
        | Clause::Exclusive { flow }
        | Clause::VolumeRebate { flow, .. } => Some(*flow),
        Clause::Subsidy { flow, .. } => *flow,
        _ => None,
    }
}

fn days_in_month(year: i32, month: u32) -> i64 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        _ => 31,
    }
}

/// Midnight on the first day of the month after the one `t` falls in.
pub(crate) fn next_month_start(calendar: &Calendar, t: GameTime) -> GameTime {
    let date = calendar.date(t);
    let midnight = GameTime(t.0 - t.0.rem_euclid(86_400));
    midnight + Span::days(days_in_month(date.year, date.month) - i64::from(date.day) + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_payment_outside_any_deal_is_booked_against_the_payer() {
        let mut economy = Economy::new(Calendar::new(1870), GameTime(0), Negotiation::Negotiable);
        let railway = PartyId(1);
        economy.add_railway(railway, Money::dollars(1000.0)).unwrap();
        economy
            .book(Some(railway), None, Money::dollars(250.0), Category::Capital)
            .unwrap();
        assert_eq!(economy.cash(railway), Money::dollars(750.0));
        assert_eq!(
            economy.ledger().current(railway).cost(Category::Capital),
            Money::dollars(250.0)
        );
        assert!(economy
            .book(Some(railway), None, Money::dollars(-1.0), Category::Capital)
            .is_err());
    }

    fn town_offer(economy: &mut Economy, town: PartyId, site: SiteId, by: GameTime) -> ProposalId {
        let terms = Terms::new(12)
            .with(Clause::Capital {
                from: Side::Counterparty,
                to: Some(Side::Railway),
                amount: Money::dollars(5_000.0),
                on: Condition::LineArrives { site, by },
            })
            .with(Clause::TownLots {
                grantor: Side::Counterparty,
                grantee: Side::Railway,
                lots: 20,
                on: Condition::LineArrives { site, by },
            });
        economy.post_offer(town, None, terms, by).unwrap()
    }

    fn town(economy: &mut Economy, party: PartyId, site: SiteId) {
        economy
            .add_public_body(PublicBody {
                party,
                name: "Hope".into(),
                site: Some(site),
                budget: Money::dollars(10_000.0),
                pays_on_arrival_only: true,
            })
            .unwrap();
    }

    #[test]
    fn a_towns_aid_is_paid_as_aid_when_the_line_arrives_in_time() {
        let mut economy = Economy::new(Calendar::new(1870), GameTime(0), Negotiation::Negotiable);
        let (railway, hope, site) = (PartyId(1), PartyId(5), SiteId(3));
        economy.add_railway(railway, Money::ZERO).unwrap();
        town(&mut economy, hope, site);
        let by = GameTime(0) + Span::days(200);
        let offer = town_offer(&mut economy, hope, site, by);
        // It stands past the usual few months.
        economy.advance(GameTime(0) + Span::days(150), &|_: SiteId, _: SiteId, _: CommodityId| None);
        assert!(economy.proposal(offer).unwrap().status == ProposalStatus::Open);
        let deal = economy.accept(railway, offer).unwrap();
        assert_eq!(economy.cash(railway), Money::ZERO, "nothing is paid on a promise");
        economy.take_events();
        economy.report_line_arrival(railway, site, GameTime(0) + Span::days(160)).unwrap();
        assert_eq!(economy.cash(railway), Money::dollars(5_000.0));
        assert_eq!(economy.ledger().current(railway).income(Category::Aid), Money::dollars(5_000.0));
        let met: Vec<usize> = economy
            .take_events()
            .into_iter()
            .filter_map(|e| match e {
                Event::ConditionMet { deal: d, clause } if d == deal => Some(clause),
                _ => None,
            })
            .collect();
        assert_eq!(met, vec![0, 1], "the money and the lots both fall due");
    }

    #[test]
    fn a_towns_aid_lapses_when_the_line_is_late_and_its_offer_expires() {
        let alt = |_: SiteId, _: SiteId, _: CommodityId| None;
        let mut economy = Economy::new(Calendar::new(1870), GameTime(0), Negotiation::Negotiable);
        let (railway, hope, site) = (PartyId(1), PartyId(5), SiteId(3));
        economy.add_railway(railway, Money::ZERO).unwrap();
        town(&mut economy, hope, site);
        let by = GameTime(0) + Span::days(60);
        let offer = town_offer(&mut economy, hope, site, by);
        economy.accept(railway, offer).unwrap();
        let events = economy.advance(GameTime(0) + Span::days(100), &alt);
        assert_eq!(events.iter().filter(|e| matches!(e, Event::ConditionLapsed { .. })).count(), 2);
        economy.report_line_arrival(railway, site, GameTime(0) + Span::days(100)).unwrap();
        assert_eq!(economy.cash(railway), Money::ZERO, "late is too late");

        let unanswered = town_offer(&mut economy, hope, site, GameTime(0) + Span::days(120));
        economy.advance(GameTime(0) + Span::days(130), &alt);
        assert!(economy.accept(railway, unanswered).is_err(), "an expired offer cannot be taken");
    }

    #[test]
    fn months_close_on_the_first_of_each_month() {
        let calendar = Calendar::new(1872);
        let jan = GameTime(0) + Span::hours(5);
        let feb = next_month_start(&calendar, jan);
        assert_eq!(feb, GameTime(0) + Span::days(31));
        let mar = next_month_start(&calendar, feb);
        // 1872 was a leap year.
        assert_eq!(mar, feb + Span::days(29));
    }
}
