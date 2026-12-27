//! The player's money and dealings. There is one account, the player's in the economy's
//! ledger; the land crate keeps a purse of its own for construction, which is squared
//! with the ledger every step. Deals with businesses and the post office are struck
//! through the economy's proposal model.
use crate::ventures::OurRails;
use crate::{Outcome, PLAYER, Refusal, Simulation};
use logistically_core::{GameTime, Money, SiteId};
use logistically_economy::{
    BusinessId, Category, Counterparty, DealId, Event, Flow, ProposalId, ProposalStatus, Stage, Terms, Verdict, shapes,
};

/// How a counterparty answered a proposal.
#[derive(Clone, PartialEq, Debug)]
pub enum Answer {
    /// Signed.
    Accepted(DealId),
    /// It wants something else: these terms, for these reasons. Accept them with
    /// [`Simulation::accept`].
    Countered { proposal: ProposalId, terms: Terms, reasons: Vec<String> },
    Rejected { reasons: Vec<String> },
}

impl Simulation {
    /// The player's cash.
    pub fn cash(&self) -> Money {
        self.economy.cash(PLAYER)
    }

    /// Refuses if the player cannot pay `cost` now, or gives no orders at all.
    pub(crate) fn can_pay(&self, cost: Money) -> Outcome<()> {
        self.refuse_if_bankrupt()?;
        let cash = self.cash();
        if cost > cash {
            return Err(Refusal::new(format!("That costs {cost}; the company has {cash}.")));
        }
        Ok(())
    }

    /// Pays out of the player's account to the world outside.
    pub(crate) fn charge(&mut self, cost: Money, category: Category) {
        if cost > Money::ZERO {
            let _ = self.economy.book(Some(PLAYER), None, cost, category);
        }
        self.sync_land_funds();
    }

    /// Hands the land crate the ledger's balance as its purse.
    pub(crate) fn sync_land_funds(&mut self) {
        let cash = self.cash();
        // A company in receivership builds nothing more.
        let funds = if self.finance.receivership.is_some() { cash.min(Money::ZERO) } else { cash };
        self.land.company.funds = funds;
        self.land_funds = funds;
    }

    /// Books whatever the land crate has spent since it was last squared (earthworks,
    /// track, tipping spoil, hiring) as capital spending from the player's account.
    pub(crate) fn square_land_funds(&mut self) {
        self.square_land_funds_as(Category::Capital);
    }

    /// Books what the gangs' board cost while no track was on order. It built nothing, so
    /// it is wages and not property. Tells the player when it begins.
    pub(crate) fn feed_idle_gangs(&mut self) {
        let spent = self.land_funds - self.land.company.funds;
        self.square_land_funds_as(Category::Wages);
        if spent > Money::ZERO && !self.told_gangs_idle {
            self.told_gangs_idle = true;
            let gangs = self.land.gangs().len();
            let men: u32 = self.land.gangs().iter().map(|g| g.men()).sum();
            let board = self.land.rules.labour.as_ref().map_or(0.0, |l| l.board);
            let a_day = Money::dollars(f64::from(men) * board);
            let who = if gangs == 1 { "The company's gang has".into() } else { format!("The company's {gangs} gangs have") };
            self.note(format!(
                "{who} no track to build. Their board costs {a_day} each working day until they are given work or paid off."
            ));
        }
    }

    fn square_land_funds_as(&mut self, category: Category) {
        let spent = self.land_funds - self.land.company.funds;
        if spent > Money::ZERO {
            let _ = self.economy.book(Some(PLAYER), None, spent, category);
        } else if spent < Money::ZERO {
            let _ = self.economy.book(None, Some(PLAYER), -spent, category);
        }
        self.record(crate::finance::About::Line, category, -spent);
        self.sync_land_funds();
    }

    /// The railway's own running costs that fall due by the hour: fuel and upkeep of
    /// terminal equipment.
    pub(crate) fn charge_hourly_costs(&mut self) {
        let cost = self.split_handling_costs();
        if self.finance.receivership.is_some() {
            return;
        }
        self.charge(cost, Category::Operating);
    }

    /// The economy's hour: site reports are in; months close; prospects are judged.
    pub(crate) fn run_economy(&mut self, now: GameTime) {
        // Prospects are judged at the month's end, and only they ask.
        let rails = if self.next_month <= now { self.our_rails() } else { OurRails::default() };
        let events = self.economy.advance(now, &rails);
        self.sync_land_funds();
        for event in events {
            let text = match event {
                Event::BusinessFounded(b) => Some(format!("{} has the capital, hands and transport it needs.", self.business_name(b))),
                Event::BusinessFailed(b) => Some(format!("{} has failed.", self.business_name(b))),
                Event::BusinessStruggling(b) => {
                    let name = self.business_name(b);
                    let v = self.ventures.iter().position(|v| v.business == b);
                    let hands = v.filter(|v| self.ventures[*v].staffing < 1.0).and_then(|v| {
                        let short = f64::from(self.workers_wanted(v)) * (1.0 - self.ventures[v].staffing);
                        Some(format!("{name} is struggling, short of {short:.0} workers: {}.", self.remedy_for_hands(v)?))
                    });
                    Some(hands.unwrap_or_else(|| format!("{name} is struggling.")))
                }
                Event::BusinessRecovered(b) => Some(format!("{} has recovered.", self.business_name(b))),
                Event::ProposalPosted(p) => self.economy.proposal(p).and_then(|p| match p.counterparty {
                    Counterparty::Business(b) if p.from_counterparty && p.railway.is_none() => {
                        Some(format!("{} is asking for a railway: {}", self.business_name(b), describe(&p.terms, self)))
                    }
                    _ => None,
                }),
                Event::ConditionMet { deal, clause } => {
                    self.aid_condition_met(deal, clause);
                    None
                }
                Event::ConditionLapsed { deal, .. } => {
                    self.aid_condition_lapsed(deal);
                    None
                }
                Event::DealBreached { deal, .. } => Some(format!("{} was broken.", self.deal_name(deal))),
                Event::DealCompleted(deal) => Some(format!("{} has run its term.", self.deal_name(deal))),
                _ => None,
            };
            if let Some(text) = text {
                self.note(text);
            }
        }
    }

    /// "The deal with Iverbridge Timber Company", to begin a sentence.
    fn deal_name(&self, deal: logistically_economy::DealId) -> String {
        match self.economy.deal(deal).map(|d| d.counterparty) {
            Some(Counterparty::Business(b)) => format!("The deal with {}", self.business_name(b)),
            Some(Counterparty::Public(p)) => {
                let body = self.economy.public_body(p);
                body.map_or_else(|| "A deal".into(), |b| format!("The deal with the {}", b.name))
            }
            _ => format!("Deal {}", deal.0 + 1),
        }
    }

    pub(crate) fn business_name(&self, b: BusinessId) -> String {
        self.economy.business(b).map_or_else(|| "A business".into(), |b| b.name.clone())
    }

    /// The business at a site.
    fn business_at(&self, site: SiteId) -> Outcome<BusinessId> {
        self.economy
            .business_at(site)
            .map(|b| b.id)
            .ok_or_else(|| Refusal::new("There is no business there."))
    }

    /// Puts terms to the business at a site. It answers at once.
    pub fn propose(&mut self, business: SiteId, terms: Terms) -> Outcome<Answer> {
        self.refuse_if_bankrupt()?;
        let id = self.business_at(business)?;
        self.put(Counterparty::Business(id), terms)
    }

    /// Offers the business at a site a plain rate for moving one of its needs (by index
    /// into its needs) for some months.
    pub fn offer_rate(&mut self, business: SiteId, need: usize, per_unit: Money, months: u32) -> Outcome<Answer> {
        self.refuse_if_bankrupt()?;
        let id = self.business_at(business)?;
        let b = self.economy.business(id).expect("found above");
        let n = b.needs.get(need).ok_or_else(|| Refusal::new("The business has no such need."))?;
        let (from, to) = b.ends(n);
        let terms = shapes::rate_contract(Flow::new(n.commodity, Some(from), Some(to)), per_unit, months);
        self.put(Counterparty::Business(id), terms)
    }

    /// Offers the post office to carry the mail between the towns the railway serves.
    pub fn offer_mail_contract(&mut self) -> Outcome<Answer> {
        self.refuse_if_bankrupt()?;
        let terms = shapes::mail_contract(
            Flow::new(self.mail, None, None),
            Money::dollars(self.rules.mail_subsidy),
            self.rules.mail_minimum,
            3,
            self.rules.mail_months,
        );
        let office = self.people.post_office.ok_or_else(|| Refusal::new("There is no post office."))?;
        let answer = self.put(Counterparty::Public(office), terms)?;
        if matches!(answer, Answer::Accepted(_)) {
            self.start_mail()?;
        }
        Ok(answer)
    }

    /// Mail bags appear at every town station, with a shed to keep them in.
    fn start_mail(&mut self) -> Outcome<()> {
        self.people.carries_mail = true;
        let now = self.now();
        self.people.mail_since.get_or_insert(now);
        for i in 0..self.stations.len() {
            if self.stations[i].town.is_some() {
                self.ensure_store(crate::TerminalId(i as u32), self.mail)?;
            }
        }
        Ok(())
    }

    fn put(&mut self, counterparty: Counterparty, terms: Terms) -> Outcome<Answer> {
        let (proposal, verdict) = self
            .economy
            .propose(PLAYER, counterparty, terms)
            .map_err(|e| Refusal::new(format!("Those terms cannot be put: {e:?}")))?;
        self.sync_land_funds();
        let who = self.counterparty_name(counterparty);
        Ok(match verdict {
            Verdict::Accept => {
                let deal = match self.economy.proposal(proposal).map(|p| p.status) {
                    Some(ProposalStatus::Accepted(deal)) => deal,
                    _ => return Err(Refusal::new("The deal was agreed but could not be signed.")),
                };
                let text = describe(&self.economy.deal(deal).expect("just signed").terms, self);
                self.note(format!("Deal struck with {who}: {text}"));
                Answer::Accepted(deal)
            }
            Verdict::Counter { terms, objections } => {
                let counter = match self.economy.proposal(proposal).map(|p| p.status) {
                    Some(ProposalStatus::Countered(c)) => c,
                    _ => proposal,
                };
                Answer::Countered { proposal: counter, terms, reasons: objections.iter().map(|o| o.describe()).collect() }
            }
            Verdict::Reject { objections } => Answer::Rejected { reasons: objections.iter().map(|o| o.describe()).collect() },
        })
    }

    /// Accepts a counter-proposal, an ask a business posted for any railway, or a
    /// town's offer of aid.
    pub fn accept(&mut self, proposal: ProposalId) -> Outcome<DealId> {
        self.refuse_if_bankrupt()?;
        self.check_aid_open(proposal)?;
        let deal = self
            .economy
            .accept(PLAYER, proposal)
            .map_err(|e| Refusal::new(format!("That proposal cannot be accepted: {e:?}")))?;
        self.sync_land_funds();
        let d = self.economy.deal(deal).expect("just signed");
        let who = self.counterparty_name(d.counterparty);
        let text = describe(&d.terms, self);
        let mail = matches!(d.counterparty, Counterparty::Public(p) if Some(p) == self.people.post_office);
        self.aid_accepted(proposal, deal);
        if mail {
            self.start_mail()?;
        }
        self.note(format!("Deal struck with {who}: {text}"));
        Ok(deal)
    }

    /// Buys the business at a site outright from its owners, at what has been put into
    /// it, and pays in whatever capital it still lacks to open. A failed business is
    /// bought at its liquidation price.
    pub fn buy_business(&mut self, business: SiteId) -> Outcome<Money> {
        self.refuse_if_bankrupt()?;
        let id = self.business_at(business)?;
        let b = self.economy.business(id).expect("found above").clone();
        if b.controller() == Some(PLAYER) {
            return Err(Refusal::new("The company already owns it."));
        }
        if b.stage == Stage::Failed {
            let price = self.economy.liquidation_price(id).unwrap_or_default();
            self.can_pay(price)?;
            let paid = self.economy.buy_failed(PLAYER, id).map_err(|e| Refusal::new(format!("{e:?}")))?;
            self.sync_land_funds();
            self.note(format!("Bought {} out of failure for {paid}.", b.name));
            return Ok(paid);
        }
        let own_cash = self.economy.cash(b.party).max(Money::ZERO);
        let price = b.invested.max(own_cash);
        let short = if b.stage == Stage::Prospect { (b.capital_required - own_cash).max(Money::ZERO) } else { Money::ZERO };
        self.can_pay(price + short)?;
        for holding in b.owners.iter().filter(|h| h.party != PLAYER) {
            let share = price.scaled(f64::from(holding.shares) / f64::from(b.total_shares().max(1)));
            self.economy
                .buy_shares(PLAYER, id, holding.party, holding.shares, share)
                .map_err(|e| Refusal::new(format!("The owners would not sell: {e:?}")))?;
        }
        if short > Money::ZERO {
            let _ = self.economy.book(Some(PLAYER), Some(b.party), short, Category::Equity);
        }
        let _ = self.economy.set_policy(PLAYER, id, logistically_economy::Policy { carrier: Some(PLAYER), rate_factor: 1.0 });
        self.sync_land_funds();
        let total = price + short;
        self.note(format!("Bought {} outright for {total}.", b.name));
        Ok(total)
    }

    /// Notes the month's end: the balance, and how the towns stand.
    pub(crate) fn month_report(&mut self, month: GameTime) {
        let last = self.calendar().date(GameTime(month.0 - 1));
        let profit = self.economy.ledger().last_statement(PLAYER).map(|s| s.profit()).unwrap_or_default();
        let cash = self.cash();
        let towns: Vec<String> = self
            .stations
            .iter()
            .filter_map(|s| s.town)
            .filter_map(|t| self.towns.town(t))
            .map(|t| format!("{} {:.0}", t.name, t.population()))
            .collect();
        let people = if towns.is_empty() { String::new() } else { format!("; station towns: {}", towns.join(", ")) };
        self.note(format!("End of {} {}: balance {cash}, month's trading {profit}{people}.", last.month_name(), last.year));
    }
}

/// Terms in words.
pub(crate) fn describe(terms: &Terms, sim: &Simulation) -> String {
    use logistically_economy::Clause;
    let mut parts = Vec::new();
    for clause in &terms.clauses {
        let text = match clause {
            Clause::Rate { flow, per_unit } => {
                let goods = sim.catalog.get(flow.commodity);
                let to = flow.to.map(|s| format!(" to {}", sim.site(s).name)).unwrap_or_default();
                format!("{}{} for {}{to}", per_unit.with_cents(), per_unit_name(goods.unit), goods.name.to_lowercase())
            }
            Clause::TrafficGuarantee { per_month, .. } => format!("at least {per_month:.0} a month guaranteed"),
            Clause::Capital { amount, from: logistically_economy::Side::Counterparty, on, .. } => {
                format!("{amount} paid to the railway{}", condition_words(on, sim))
            }
            Clause::Capital { amount, .. } => format!("{amount} of capital"),
            Clause::Bond { face, annual_coupon, months, on, .. } => format!(
                "{face} of the railway's {:.0}% bonds bought, redeemable in {} years{}",
                annual_coupon * 100.0,
                months / 12,
                condition_words(on, sim)
            ),
            Clause::TownLots { lots, on, .. } => format!("{lots} town lots deeded to the railway{}", condition_words(on, sim)),
            Clause::RevenueShare { share, .. } => format!("{:.0}% of profit to the railway", share * 100.0),
            Clause::Subsidy { per_month, .. } => format!("{per_month} a month"),
            Clause::ServiceLevel { flow, per_month, .. } => {
                let goods = sim.catalog.get(flow.commodity);
                format!("at least {} carried a month", crate::trains::quantity_words(*per_month, goods))
            }
            other => format!("{other:?}"),
        };
        parts.push(text);
    }
    format!("{} for {} months.", parts.join(", "), terms.months)
}

/// When a clause falls due, in words.
fn condition_words(on: &logistically_economy::Condition, sim: &Simulation) -> String {
    match *on {
        logistically_economy::Condition::AtSigning => " on signing".into(),
        logistically_economy::Condition::LineArrives { site, by } => {
            format!(" when the line reaches {} before {}", sim.site(site).name, sim.calendar().date(by))
        }
    }
}

pub(crate) fn per_unit_name(unit: logistically_core::Unit) -> &'static str {
    use logistically_core::Unit;
    match unit {
        Unit::Tonne => " a tonne",
        Unit::CubicMetre => " a cubic metre",
        Unit::Passenger => " a passenger",
        Unit::Head => " a head",
        Unit::Piece => " a piece",
    }
}
