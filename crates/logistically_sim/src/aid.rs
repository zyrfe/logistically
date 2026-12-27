//! Aid from places that want the railway. Every town on the map but the company's home
//! puts an offer on the table at the start: a gift of money, bonds it will buy, and
//! town lots its proprietors will deed to the railway, all if the line reaches it by a
//! deadline. The player sees, weighs and accepts it; once accepted, a terminal at the
//! town in time pays it, and a late one gets nothing.
//!
//! This follows what American and Canadian towns did from the 1850s to the 1880s:
//! cash bonuses voted by town meetings, county and municipal bonds subscribed for
//! railway securities, and proprietors deeding alternate lots of a new plat to the
//! company that brought the depot. The terms are struck through the economy's deal
//! model: `Capital`, `Bond` and `TownLots` clauses, each on `LineArrives` by the
//! deadline.
use serde::{Deserialize, Serialize};
use crate::{Outcome, PLAYER, Refusal, Simulation};
use glam::DVec2;
use logistically_core::{GameTime, Money, PartyId, SiteId, Span, TownId};
use logistically_economy::{Clause, Condition, Counterparty, DealId, ProposalId, ProposalStatus, PublicBody, Side, Terms};
use logistically_towns::PlotId;

/// Where an offer of aid stands.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum AidState {
    /// On the table: the company may accept it.
    Open,
    /// Accepted: paid if the line reaches the town by the deadline.
    Promised,
    /// The line arrived in time and the aid was paid.
    Kept,
    /// Accepted, but the line was late: nothing was paid.
    Withheld,
    /// Never accepted, and the deadline passed.
    Expired,
    /// The line reached the town before the company accepted: the town keeps its money.
    Withdrawn,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct AidOffer {
    pub town: TownId,
    pub body: PartyId,
    pub market: SiteId,
    pub proposal: ProposalId,
    pub deal: Option<DealId>,
    pub by: GameTime,
    pub gift: Money,
    pub bonds: Money,
    pub lots: u32,
    pub state: AidState,
    pub granted: Vec<PlotId>,
}

/// An offer of aid, for the panel that weighs it.
#[derive(Clone, PartialEq, Debug)]
pub struct AidView {
    pub town: TownId,
    pub town_name: String,
    /// Who makes it: "Ashmoor and its county".
    pub giver: String,
    /// The town's market, which the line must reach.
    pub site: SiteId,
    pub state: AidState,
    /// Paid as aid when the line arrives in time.
    pub gift: Money,
    /// Bonds of the company the town will buy at face when the line arrives: money now,
    /// owed back with interest.
    pub bonds: Money,
    pub bond_coupon: f64,
    pub bond_years: u32,
    /// Town lots deeded to the company when the line arrives, and roughly what they
    /// are worth at today's assessment.
    pub lots: u32,
    pub lots_value: Money,
    /// The deadline, as a date and a game time.
    pub deadline: String,
    pub by: GameTime,
    /// Straight-line distance from the company's home station, kilometres.
    pub distance_km: f64,
    /// What the town expects, and what happens if the company fails, in words.
    pub expects: String,
    pub if_late: String,
    /// The proposal behind it, for [`Simulation::accept`].
    pub proposal: ProposalId,
}

impl Simulation {
    /// What the line to a town's market would cost: the estimate of the largest project
    /// planned to it with the way still open between that and the nearest track in use, or
    /// all that way at the rules' figure for a kilometre if none is planned.
    fn cost_of_line_to(&self, market: SiteId) -> f64 {
        let at = self.site_at(market);
        let ends = |e: &logistically_land::Edge| [e.segment.start, e.segment.end()];
        let open: Vec<DVec2> = self.land.track.edges().filter(|(_, e)| e.is_open()).flat_map(|(_, e)| ends(e)).collect();
        let from_open = |p: DVec2| open.iter().map(|o| o.distance(p)).fold(f64::MAX, f64::min).min(p.distance(self.land.home));
        let a_metre = self.rules.aid_line_cost_per_km / 1_000.0;
        let planned = self.land.projects.iter().filter_map(|p| {
            let points: Vec<DVec2> =
                p.pieces().iter().filter_map(|e| self.land.track.edge(*e)).filter(|e| !e.is_open()).flat_map(ends).collect();
            if !points.iter().any(|p| p.distance(at) <= self.rules.serve_reach) {
                return None;
            }
            let gap = points.iter().map(|p| from_open(*p)).fold(f64::MAX, f64::min);
            Some(self.estimate_project(p.id())?.cost().as_dollars() + gap * a_metre)
        });
        planned.fold(None, |most: Option<f64>, cost| Some(most.map_or(cost, |m| m.max(cost)))).unwrap_or(from_open(at) * a_metre)
    }

    /// Every town but the home town makes its offer. Called when the map is laid out, and
    /// again when more of a country's settlements have become towns: each offers once.
    pub(crate) fn post_aid_offers(&mut self) {
        let r = self.rules.clone();
        let now = self.now();
        let home = self.market_of(self.home_town);
        let home_at = self.site_at(home);
        let towns: Vec<(TownId, String, f64, PartyId)> = self
            .towns
            .towns()
            .filter(|t| t.id != self.home_town && t.housed_for().is_none() && !self.aid.iter().any(|o| o.town == t.id))
            .map(|t| (t.id, t.name.clone(), t.households, t.townsite_company))
            .collect();
        for (town, name, households, proprietors) in towns {
            let market = self.market_of(town);
            let km = self.site_at(market).distance(home_at) / 1000.0;
            let months = r.aid_deadline_months + r.aid_deadline_months_per_km * km;
            let by = now + Span::days((months * r.days_per_month).round() as i64);
            let by = self.calendar().next_month_start(by);
            let cost = self.cost_of_line_to(market);
            let most = |share: f64, sum: f64| {
                let most = cost * share;
                // A sum cut down is a round one: nobody votes odd dollars.
                Money::dollars(if sum > most { (most / 100.0).floor() * 100.0 } else { sum })
            };
            let gift = most(r.aid_gift_cost_share, r.aid_gift_base + r.aid_gift_per_household * households);
            let bonds = if households >= r.aid_bonds_from_households {
                most(r.aid_bonds_cost_share, r.aid_bonds_per_household * households)
            } else {
                Money::ZERO
            };
            let unsold = self.towns.plots_of(town).filter(|p| p.owner == proprietors && p.building.is_none()).count();
            let lots = ((unsold as f64 * r.aid_lot_share).floor() as u32).min(r.aid_lots_most);
            let body = self.new_party();
            let giver = format!("{name} and its county");
            if self
                .economy
                .add_public_body(PublicBody {
                    party: body,
                    name: giver.clone(),
                    site: Some(market),
                    budget: gift + bonds,
                    pays_on_arrival_only: true,
                })
                .is_err()
            {
                continue;
            }
            // The town raises the money it offers by tax and subscription.
            let _ = self.economy.book(None, Some(body), gift + bonds, logistically_economy::Category::Aid);
            let on = Condition::LineArrives { site: market, by };
            let mut terms = Terms::new(months.ceil() as u32 + 2).with(Clause::Capital {
                from: Side::Counterparty,
                to: Some(Side::Railway),
                amount: gift,
                on,
            });
            if bonds > Money::ZERO {
                terms = terms.with(Clause::Bond {
                    issuer: Side::Railway,
                    holder: Side::Counterparty,
                    face: bonds,
                    annual_coupon: r.aid_bond_coupon,
                    months: r.aid_bond_years * 12,
                    on,
                });
            }
            if lots > 0 {
                terms = terms.with(Clause::TownLots { grantor: Side::Counterparty, grantee: Side::Railway, lots, on });
            }
            let Ok(proposal) = self.economy.post_offer(body, Some(PLAYER), terms, by) else {
                continue;
            };
            self.aid.push(AidOffer {
                town,
                body,
                market,
                proposal,
                deal: None,
                by,
                gift,
                bonds,
                lots,
                state: AidState::Open,
                granted: Vec::new(),
            });
            let view = self.aid_view(self.aid.len() - 1);
            self.note(format!("{} offers the railway aid: {} {}", view.giver, offer_words(&view), view.expects));
        }
        let _ = self.economy.take_events();
    }

    /// Every offer of aid, open or settled.
    pub fn aid_offers(&self) -> Vec<AidView> {
        (0..self.aid.len()).map(|i| self.aid_view(i)).collect()
    }

    fn aid_view(&self, i: usize) -> AidView {
        let o = &self.aid[i];
        let town = self.towns.town(o.town);
        let town_name = town.map_or_else(String::new, |t| t.name.clone());
        let proprietors = town.map(|t| t.townsite_company);
        let mut lots: Vec<Money> = self
            .towns
            .plots_of(o.town)
            .filter(|p| Some(p.owner) == proprietors && p.building.is_none())
            .filter(|p| matches!(p.zone, logistically_towns::Zone::Residential | logistically_towns::Zone::Commercial))
            .map(|p| p.assessed)
            .collect();
        let lots_value = if o.granted.is_empty() {
            // Alternate lots in survey order: about the average lot.
            let mean = if lots.is_empty() { Money::ZERO } else { lots.iter().copied().sum::<Money>().scaled(1.0 / lots.len() as f64) };
            mean.scaled(f64::from(o.lots))
        } else {
            lots.clear();
            o.granted.iter().filter_map(|p| self.towns.plot(*p)).map(|p| p.assessed).sum()
        };
        let home = self.site_at(self.market_of(self.home_town));
        let deadline = self.calendar().date(o.by).to_string();
        let reach = self.rules.serve_reach;
        AidView {
            town: o.town,
            town_name: town_name.clone(),
            giver: format!("{town_name} and its county"),
            site: o.market,
            state: o.state,
            gift: o.gift,
            bonds: o.bonds,
            bond_coupon: self.rules.aid_bond_coupon,
            bond_years: self.rules.aid_bond_years,
            lots: o.lots,
            lots_value,
            deadline: deadline.clone(),
            by: o.by,
            distance_km: self.site_at(o.market).distance(home) / 1000.0,
            expects: format!(
                "It asks that the line reach {town_name}, with a terminal within {reach:.0} m of the town, before {deadline}."
            ),
            if_late: format!(
                "If the line is late, nothing is paid and no lots are deeded. If the line reaches {town_name} before the offer is accepted, the town keeps its money."
            ),
            proposal: o.proposal,
        }
    }

    /// Accepts a town's offer of aid.
    pub fn accept_aid(&mut self, town: TownId) -> Outcome<DealId> {
        let proposal = self
            .aid
            .iter()
            .find(|o| o.town == town)
            .ok_or_else(|| Refusal::new("That town has made no offer of aid."))?
            .proposal;
        self.accept(proposal)
    }

    /// After any accepted proposal: if it was an offer of aid, it is now promised.
    pub(crate) fn aid_accepted(&mut self, proposal: ProposalId, deal: DealId) {
        if let Some(o) = self.aid.iter_mut().find(|o| o.proposal == proposal) {
            o.deal = Some(deal);
            o.state = AidState::Promised;
        }
    }

    /// Refuses to accept an offer of aid that is no longer open, with the reason.
    pub(crate) fn check_aid_open(&self, proposal: ProposalId) -> Outcome<()> {
        let Some(o) = self.aid.iter().find(|o| o.proposal == proposal) else {
            return Ok(());
        };
        let town = self.towns.town(o.town).map_or_else(String::new, |t| t.name.clone());
        match o.state {
            AidState::Open if self.now() < o.by => Ok(()),
            AidState::Open | AidState::Expired => Err(Refusal::new(format!(
                "{town}'s offer stood until {}; it has lapsed.",
                self.calendar().date(o.by)
            ))),
            AidState::Withdrawn => Err(Refusal::new(format!(
                "The line reached {town} before the offer was taken up; the town has withdrawn it."
            ))),
            _ => Err(Refusal::new(format!("{town}'s offer has already been accepted."))),
        }
    }

    /// The line has just reached a town: an offer not yet accepted is withdrawn.
    pub(crate) fn aid_line_arrived(&mut self, town: TownId) {
        let Some(i) = self.aid.iter().position(|o| o.town == town && o.state == AidState::Open) else {
            return;
        };
        let _ = self.economy.withdraw(self.aid[i].proposal);
        self.aid[i].state = AidState::Withdrawn;
        let name = self.towns.town(town).map_or_else(String::new, |t| t.name.clone());
        self.note(format!(
            "The line has reached {name} without its offer of aid being taken up; the town keeps its money."
        ));
    }

    /// A clause of a deal has been met: aid paid, bonds bought, lots deeded.
    pub(crate) fn aid_condition_met(&mut self, deal: DealId, clause: usize) {
        let Some(i) = self.aid.iter().position(|o| o.deal == Some(deal)) else {
            return;
        };
        let terms = match self.economy.deal(deal) {
            Some(d) => d.terms.clone(),
            None => return,
        };
        let town = self.aid[i].town;
        let name = self.towns.town(town).map_or_else(String::new, |t| t.name.clone());
        self.aid[i].state = AidState::Kept;
        match terms.clauses.get(clause) {
            Some(Clause::Capital { amount, .. }) => {
                self.note(format!("{name} pays the railway {amount} in aid for bringing the line."));
            }
            Some(Clause::Bond { face, annual_coupon, months, .. }) => {
                self.note(format!(
                    "{name} buys {face} of the company's bonds at {:.0}%, redeemable in {} years.",
                    annual_coupon * 100.0,
                    months / 12
                ));
            }
            Some(Clause::TownLots { lots, .. }) => {
                let proprietors = self.towns.town(town).map(|t| t.townsite_company);
                if let Some(from) = proprietors {
                    // Alternate lots of those still unsold; and if so many were sold while
                    // the line was building that these are too few, the lots between them.
                    let mut granted = Vec::new();
                    while (granted.len() as u32) < *lots {
                        let short = *lots - granted.len() as u32;
                        match self.towns.deed_lots(town, from, PLAYER, short) {
                            Ok(more) if !more.is_empty() => granted.extend(more),
                            _ => break,
                        }
                    }
                    let value: Money = granted.iter().filter_map(|p| self.towns.plot(*p)).map(|p| p.assessed).sum();
                    self.note(format!(
                        "{name}'s proprietors deed the railway {} town lots, assessed at {value}.",
                        granted.len()
                    ));
                    self.aid[i].granted = granted;
                }
            }
            _ => {}
        }
        self.sync_land_funds();
    }

    /// A clause of a deal lapsed: the line was late.
    pub(crate) fn aid_condition_lapsed(&mut self, deal: DealId) {
        let Some(i) = self.aid.iter().position(|o| o.deal == Some(deal)) else {
            return;
        };
        if self.aid[i].state != AidState::Promised {
            return;
        }
        self.aid[i].state = AidState::Withheld;
        let name = self.towns.town(self.aid[i].town).map_or_else(String::new, |t| t.name.clone());
        let by = self.calendar().date(self.aid[i].by);
        self.note(format!("The line did not reach {name} by {by}: the town withholds its aid."));
    }

    /// At each month's end: offers nobody took up before their deadline have expired.
    pub(crate) fn expire_aid(&mut self) {
        let now = self.now();
        for i in 0..self.aid.len() {
            let o = &self.aid[i];
            if o.state == AidState::Open && now >= o.by {
                let still = self.economy.proposal(o.proposal).is_some_and(|p| p.status == ProposalStatus::Open);
                if still {
                    let _ = self.economy.withdraw(o.proposal);
                }
                self.aid[i].state = AidState::Expired;
            }
        }
    }

    /// The name of a party the company deals with, for statements and notes.
    pub(crate) fn party_name(&self, party: PartyId) -> String {
        if Some(party) == self.people.post_office {
            return "Post Office".into();
        }
        if Some(party) == self.finance.bank {
            return "The bank".into();
        }
        if let Some(body) = self.economy.public_body(party) {
            return body.name.clone();
        }
        if let Some(t) = self.towns.towns().find(|t| t.residents == party) {
            return format!("Settlers at {}", t.name);
        }
        self.economy
            .businesses()
            .iter()
            .find(|b| b.party == party)
            .map_or_else(|| format!("party {}", party.0), |b| b.name.clone())
    }

    /// Who is on the other side of a deal, in words.
    pub(crate) fn counterparty_name(&self, counterparty: Counterparty) -> String {
        match counterparty {
            Counterparty::Business(b) => self.business_name(b),
            Counterparty::Public(p) => self.party_name(p),
        }
    }
}

/// What an offer gives, in words.
pub(crate) fn offer_words(v: &AidView) -> String {
    let mut parts = vec![format!("{} as a gift", v.gift)];
    if v.bonds > Money::ZERO {
        parts.push(format!(
            "{} for the company's {:.0}% bonds over {} years",
            v.bonds,
            v.bond_coupon * 100.0,
            v.bond_years
        ));
    }
    if v.lots > 0 {
        parts.push(format!("{} town lots worth about {}", v.lots, v.lots_value));
    }
    format!("{}.", parts.join(", "))
}
