//! Views for the company's reports: its statements by month, quarter and fiscal year, its
//! balance sheet, what each month carried and earned, where its traffic goes, how towns
//! have grown, its contracts and offers with their dates, and its news sorted by kind.
//!
//! Nearly all of it is worked out from what the simulation already keeps. Two things were
//! kept nowhere and are recorded here, in [`Books`]: what the railway delivered each
//! month between each two places, and how many people each town had at each month's end.
use crate::finance::{StatementLine, StatementView};
use crate::map::SiteKind;
use crate::money::describe;
use crate::trains::unit_name;
use crate::{LogLine, PLAYER, Simulation, TerminalId};
use logistically_core::{CommodityId, GameTime, Money, SiteId, Span, TownId, TrainId, Unit};
use logistically_economy::{Category, Counterparty, DealId, DealStatus, ProposalId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Month ends for which the towns' people are kept: enough to compare with a year ago.
const PEOPLE_KEPT: usize = 13;

// ---- What is recorded ------------------------------------------------------------------

/// Goods or people delivered from one place to another in a month.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
struct Flow {
    from: SiteId,
    to: SiteId,
    commodity: CommodityId,
    quantity: f64,
    /// Freight and fares paid for them.
    paid: Money,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
struct Month {
    /// The month's end, which is when its accounts close.
    ends: GameTime,
    flows: Vec<Flow>,
}

/// What the reports need that nothing else keeps.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Books {
    /// Only the months in which something was delivered, oldest first.
    traffic: Vec<Month>,
    /// People in each town at the last month ends, oldest first.
    people: Vec<(GameTime, Vec<(TownId, f64)>)>,
}

impl Books {
    fn deliver(&mut self, ends: GameTime, flow: Flow) {
        if self.traffic.last().is_none_or(|month| month.ends != ends) {
            self.traffic.push(Month { ends, flows: Vec::new() });
        }
        let Some(month) = self.traffic.last_mut() else { return };
        match month.flows.iter_mut().find(|f| (f.from, f.to, f.commodity) == (flow.from, flow.to, flow.commodity)) {
            Some(same) => {
                same.quantity += flow.quantity;
                same.paid += flow.paid;
            }
            None => month.flows.push(flow),
        }
    }

    fn month(&self, ends: GameTime) -> &[Flow] {
        self.traffic.iter().rev().find(|month| month.ends == ends).map_or(&[], |month| &month.flows)
    }
}

// ---- The views -------------------------------------------------------------------------

/// How long each column of a statement covers. The fiscal year is the calendar year.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Reckoning {
    #[default]
    Month,
    Quarter,
    Year,
}

/// The company's statement for one period.
#[derive(Clone, PartialEq, Debug)]
pub struct PeriodView {
    pub start: GameTime,
    /// Whether every month of it is closed. One that is not covers what there is so far.
    pub closed: bool,
    pub statement: StatementView,
}

/// What the company owns, what it owes, and where the difference came from. The two sides
/// always agree.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct BalanceView {
    pub cash: Money,
    /// Track, terminals, housing and their works, at what they cost.
    pub track_and_works: Money,
    /// Locomotives, tenders and wagons bought, at what they cost.
    pub rolling_stock: Money,
    /// Lots the company could sell, at the towns' assessment, and land it has been granted,
    /// at the price of public land.
    pub land: Money,
    /// Put into businesses: shares bought and capital paid in.
    pub businesses: Money,
    pub assets: Money,
    pub loans: Money,
    pub bonds: Money,
    /// Assets less debts: what the company is worth.
    pub worth: Money,
    /// What its worth is made of.
    pub paid_in: Money,
    pub aid: Money,
    /// Trading profits, less losses, since the start.
    pub profits: Money,
    /// Land sold, less land bought, and what is still held.
    pub from_land: Money,
    /// Dividends, advances and anything else.
    pub other: Money,
}

/// One month of the company's history. The last may still be running.
#[derive(Clone, PartialEq, Debug)]
pub struct MonthView {
    pub start: GameTime,
    pub closed: bool,
    /// "Aug 1870".
    pub name: String,
    pub cash: Money,
    pub earned: Money,
    /// Positive.
    pub spent: Money,
    pub profit: Money,
    pub debt: Money,
    /// Cash, and property and shares at cost, less debt. Land is left out: what it was
    /// assessed at in past months is not known.
    pub worth: Money,
    /// Freight and mail delivered, in tonnes.
    pub tonnes: f64,
    pub passengers: f64,
}

/// Deliveries over some length of time.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Carried {
    pub quantity: f64,
    pub paid: Money,
}

/// What the railway has carried of one commodity from one place to another.
#[derive(Clone, PartialEq, Debug)]
pub struct FlowView {
    pub from: SiteId,
    pub to: SiteId,
    pub from_name: String,
    pub to_name: String,
    pub commodity: CommodityId,
    pub name: String,
    /// " t", " m³" or the like, for printing after a quantity of it.
    pub unit: &'static str,
    pub this_month: Carried,
    pub last_month: Carried,
    /// The fiscal year so far, and since the start.
    pub this_year: Carried,
    pub ever: Carried,
}

/// How a town's numbers have changed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct GrowthView {
    /// People more than at the last month's end, and than a year before that or as far
    /// back as is known.
    pub since_last_month: f64,
    pub over_year: f64,
    /// Months `over_year` covers, 12 at most.
    pub months: usize,
}

/// A contract the railway has signed.
#[derive(Clone, PartialEq, Debug)]
pub struct ContractView {
    pub id: DealId,
    pub with: String,
    /// Where the other party is, if it is a business.
    pub site: Option<SiteId>,
    pub terms: String,
    pub signed: GameTime,
    /// When it runs out; `None` once it has ended.
    pub ends: Option<GameTime>,
    /// "In force", "Ran its term", "Broken by the railway".
    pub state: &'static str,
}

/// Terms waiting for the railway's answer.
#[derive(Clone, PartialEq, Debug)]
pub struct AskView {
    pub id: ProposalId,
    pub from: String,
    pub site: Option<SiteId>,
    pub terms: String,
    pub reasons: Vec<String>,
    pub made: GameTime,
    /// When it lapses, if it names a day; otherwise it stands for a few months.
    pub expires: Option<GameTime>,
}

/// What a line of news is about.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum NewsKind {
    /// Deliveries and first loads.
    Traffic,
    Trains,
    /// Track, terminals, projects and gangs.
    Building,
    /// Businesses, contracts and offers.
    Business,
    Money,
    /// Towns, land and aid.
    Towns,
    Weather,
}

impl NewsKind {
    pub const ALL: [NewsKind; 7] = [
        NewsKind::Traffic,
        NewsKind::Trains,
        NewsKind::Building,
        NewsKind::Business,
        NewsKind::Money,
        NewsKind::Towns,
        NewsKind::Weather,
    ];

    pub fn name(self) -> &'static str {
        match self {
            NewsKind::Traffic => "Traffic",
            NewsKind::Trains => "Trains",
            NewsKind::Building => "Building",
            NewsKind::Business => "Business",
            NewsKind::Money => "Money",
            NewsKind::Towns => "Towns",
            NewsKind::Weather => "Weather",
        }
    }
}

/// How much a line of news matters.
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Weight {
    /// Kept in the history and not pressed on anybody.
    Quiet,
    /// Worth a notice.
    Notable,
    /// Something is wrong, or will be.
    Trouble,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NewsPlace {
    Train(TrainId),
    Site(SiteId),
}

/// A line of the log, with what it is about.
#[derive(Clone, PartialEq, Debug)]
pub struct NewsView {
    pub time: GameTime,
    pub text: String,
    pub kind: NewsKind,
    pub weight: Weight,
    pub about: Option<NewsPlace>,
}

/// How the log words each thing it tells of: a phrase found in the line, the kind of news
/// it is and how much it matters. The first that fits is taken. A line that fits none is
/// quiet news of a business, so new wording is never lost, only filed plainly.
const PHRASES: &[(&str, NewsKind, Weight)] = {
    use NewsKind::*;
    use Weight::*;
    &[
        ("receivership", Money, Trouble),
        ("is short of water", Towns, Trouble),
        ("water mains", Towns, Notable),
        ("held back for want of water", Business, Trouble),
        ("The tank at", Trains, Trouble),
        ("has run out of water", Trains, Trouble),
        ("No land is to be had from", Towns, Trouble),
        ("who will not deal.", Towns, Trouble),
        ("and is bound no longer", Towns, Trouble),
        ("that would settle for the land", Money, Trouble),
        ("no gang may", Building, Trouble),
        ("been asked for land", Towns, Quiet),
        (" has been asked, ", Towns, Quiet),
        ("asked for the land of", Towns, Quiet),
        ("asks for the land of", Towns, Quiet),
        ("for the company's right", Towns, Notable),
        ("has its right over the land", Towns, Notable),
        ("asked for a charter", Towns, Quiet),
        ("granted the company", Towns, Notable),
        ("land granted to the company", Towns, Quiet),
        ("km of line.", Towns, Quiet),
        ("in tax for", Money, Notable),
        ("may run on a Sunday", Trains, Notable),
        ("overdrawn", Money, Trouble),
        ("End of ", Money, Quiet),
        ("Borrowed ", Money, Quiet),
        ("Repaid a bank loan", Money, Quiet),
        ("out of debt", Money, Notable),
        ("has shut the line", Weather, Trouble),
        ("has drifted", Weather, Notable),
        ("held off", Weather, Notable),
        ("The line is clear again", Weather, Notable),
        ("past use", Building, Trouble),
        ("due for renewal", Building, Notable),
        ("to be renewed from", Building, Notable),
        (": renewed", Building, Quiet),
        ("Renewing ", Building, Quiet),
        ("ordered along", Building, Quiet),
        ("the line is guarded there", Building, Notable),
        ("could not all be built", Building, Trouble),
        ("The line is open again", Weather, Notable),
        ("The weather", Weather, Quiet),
        ("has stalled", Trains, Trouble),
        ("stuck waiting", Trains, Trouble),
        ("has no way", Trains, Trouble),
        ("now conflict", Trains, Trouble),
        ("has stood at", Trains, Trouble),
        ("did not run", Trains, Notable),
        ("setting back", Trains, Quiet),
        ("First load", Traffic, Notable),
        ("has made its first", Traffic, Notable),
        ("Delivered ", Traffic, Quiet),
        ("could not be settled", Traffic, Quiet),
        ("Terminal opened", Building, Notable),
        ("Track opened", Building, Quiet),
        ("Finished ", Building, Notable),
        ("Work ordered on", Building, Quiet),
        ("no track to build", Building, Notable),
        ("Built a ", Building, Quiet),
        ("could be installed", Building, Quiet),
        ("on strike", Towns, Trouble),
        ("abandoned", Towns, Notable),
        ("aid", Towns, Notable),
        ("company's bonds", Towns, Notable),
        ("town lots", Towns, Notable),
        ("more lots", Towns, Quiet),
        ("lot ", Towns, Quiet),
        ("company houses", Towns, Quiet),
        ("asking for a railway", Business, Notable),
        ("has failed", Business, Trouble),
        ("is struggling", Business, Trouble),
        ("has recovered", Business, Notable),
        ("is founded", Business, Notable),
        ("is finished and hiring", Business, Notable),
        ("was broken", Business, Trouble),
        ("has run its term", Business, Notable),
        ("Deal struck", Business, Quiet),
        ("exchange siding", Trains, Quiet),
        ("picked up", Trains, Quiet),
        ("works train", Trains, Quiet),
        ("Train ", Trains, Quiet),
    ]
};

fn filed(text: &str) -> (NewsKind, Weight) {
    PHRASES
        .iter()
        .find(|(phrase, ..)| text.contains(phrase))
        .map_or((NewsKind::Business, Weight::Quiet), |(_, kind, weight)| (*kind, *weight))
}

/// The number in the first "Train 3" or "train 3" of a line.
fn train_named(text: &str) -> Option<TrainId> {
    let after = text.split_once("rain ")?.1;
    let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
    digits.parse::<u32>().ok()?.checked_sub(1).map(TrainId)
}

/// Whether a line has this name in it as whole words.
fn names(text: &str, name: &str) -> bool {
    let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    !name.is_empty()
        && text.match_indices(name).any(|(at, _)| {
            !letter(text[..at].chars().next_back()) && !letter(text[at + name.len()..].chars().next())
        })
}

fn add_lines(into: &mut Vec<StatementLine>, from: &[StatementLine]) {
    for line in from {
        match into.iter_mut().find(|l| l.label == line.label) {
            Some(same) => same.amount += line.amount,
            None => into.push(line.clone()),
        }
    }
    into.sort_by_key(|line| line.category as usize);
}

/// Puts a later statement on the end of an earlier one.
fn join(into: &mut StatementView, next: &StatementView) {
    add_lines(&mut into.earnings, &next.earnings);
    add_lines(&mut into.costs, &next.costs);
    add_lines(&mut into.capital, &next.capital);
    into.trading_profit += next.trading_profit;
    into.closing_cash = next.closing_cash;
    into.net_change += next.net_change;
}

impl Simulation {
    // ---- Keeping the books -------------------------------------------------------------

    /// Records a delivery the railway has just been paid for.
    pub(crate) fn book_delivery(&mut self, d: &logistically_economy::Delivery, paid: Money) {
        let flow = Flow { from: d.from, to: d.to, commodity: d.commodity, quantity: d.quantity, paid };
        self.books.deliver(self.next_month, flow);
    }

    /// Counts the towns' people at a month's end.
    pub(crate) fn book_people(&mut self, month: GameTime) {
        let people = self.towns.towns().map(|t| (t.id, t.population())).collect();
        self.books.people.push((month, people));
        let over = self.books.people.len().saturating_sub(PEOPLE_KEPT);
        self.books.people.drain(..over);
    }

    // ---- Money -------------------------------------------------------------------------

    /// The company's statements by month, quarter or fiscal year since it began, oldest
    /// first. The last is the period now running.
    pub fn statements_by(&self, by: Reckoning) -> Vec<PeriodView> {
        let calendar = self.calendar();
        let starts = self.economy.ledger().statements_for(PLAYER).map(|s| s.start);
        let closed = starts.zip(self.statements()).map(|(start, view)| (start, true, view));
        let running = (self.economy.ledger().period_start(), false, self.statement_this_month());
        let mut periods: Vec<((i32, u32), PeriodView)> = Vec::new();
        for (start, closed, mut statement) in closed.chain([running]) {
            let date = calendar.date(start);
            let quarter = (date.month - 1) / 3 + 1;
            let (key, name) = match by {
                Reckoning::Month => ((date.year, date.month), format!("{} {}", date.month_name(), date.year)),
                Reckoning::Quarter => ((date.year, quarter), format!("Q{quarter} {}", date.year)),
                Reckoning::Year => ((date.year, 0), date.year.to_string()),
            };
            match periods.last_mut() {
                Some((same, period)) if *same == key => {
                    join(&mut period.statement, &statement);
                    period.closed &= closed;
                }
                _ => {
                    statement.period = name;
                    periods.push((key, PeriodView { start, closed, statement }));
                }
            }
        }
        // A quarter or a year is over when its last month is, not when its first closes.
        let now = calendar.date(self.now());
        if let Some((key, last)) = periods.last_mut() {
            let current = match by {
                Reckoning::Month => (now.year, now.month),
                Reckoning::Quarter => (now.year, (now.month - 1) / 3 + 1),
                Reckoning::Year => (now.year, 0),
            };
            last.closed &= *key != current;
        }
        periods.into_iter().map(|(_, period)| period).collect()
    }

    /// Everything since the company began, on one statement.
    pub fn statement_since_start(&self) -> StatementView {
        let mut months = self.statements_by(Reckoning::Month).into_iter().map(|period| period.statement);
        let mut whole = months.next().unwrap_or_else(|| self.statement_this_month());
        for month in months {
            join(&mut whole, &month);
        }
        whole.period = "Since the start".into();
        whole
    }

    pub fn balance_sheet(&self) -> BalanceView {
        let whole = self.statement_since_start();
        let amount = |category, income| whole.amount(category, income);
        let property = self.property();
        let bought = self.rolling_stock_cost().min(property);
        let credit = self.credit();
        let land = self.company_land().saleable_value + self.land_grants().worth;
        let sum = |money: &[Money]| money.iter().copied().sum::<Money>();
        // Capital paid to a business rather than to builders and makers, and its shares.
        let businesses =
            -amount(Category::Capital, false) - property - amount(Category::Equity, false) - amount(Category::Equity, true);
        let loans: Money = credit.loans.iter().map(|l| l.balance).sum();
        let bonds: Money = credit.bonds.iter().map(|b| b.face).sum();
        let assets = sum(&[self.cash(), property, land, businesses]);
        let worth = assets - loans - bonds;
        let paid_in = amount(Category::Capital, true);
        let aid = amount(Category::Aid, true) + amount(Category::Aid, false);
        let from_land = amount(Category::Land, true) + amount(Category::Land, false) + land;
        BalanceView {
            cash: self.cash(),
            track_and_works: property - bought,
            rolling_stock: bought,
            land,
            businesses,
            assets,
            loans,
            bonds,
            worth,
            paid_in,
            aid,
            profits: whole.trading_profit,
            from_land,
            other: worth - sum(&[paid_in, aid, whole.trading_profit, from_land]),
        }
    }

    /// What track, stations and works have cost.
    pub(crate) fn track_and_works(&self) -> Money {
        let property = self.property();
        property - self.rolling_stock_cost().min(property)
    }

    /// What the rolling stock on the railway cost to buy. The first train came with the
    /// line, and was not bought.
    fn rolling_stock_cost(&self) -> Money {
        let price = |key: &str| self.rules.stock_kind(key).map_or(0.0, |kind| kind.price);
        let railway = &self.line.railway;
        let in_trains = railway.trains().filter_map(|t| railway.train_vehicles(t)).flatten();
        let standing = railway.cuts().flat_map(|(_, cut)| &cut.vehicles);
        let all: f64 = in_trains
            .chain(standing)
            .filter_map(|v| railway.kind(railway.vehicle(*v)?.kind))
            .map(|kind| price(&kind.key))
            .sum();
        let given: f64 = self.rules.first_train.iter().map(|key| price(key)).sum();
        logistically_core::Money::dollars((all - given).max(0.0))
    }

    /// Every month since the company began, oldest first. The last is still running.
    pub fn history(&self) -> Vec<MonthView> {
        let calendar = self.calendar();
        let (mut owned, mut debt) = (Money::ZERO, Money::ZERO);
        self.statements_by(Reckoning::Month)
            .into_iter()
            .map(|PeriodView { start, closed, statement }| {
                let net = |category| statement.amount(category, true) + statement.amount(category, false);
                owned -= statement.amount(Category::Capital, false) + net(Category::Equity);
                debt += net(Category::LoanPrincipal) + net(Category::BondPrincipal);
                let (mut tonnes, mut passengers) = (0.0, 0.0);
                for flow in self.books.month(calendar.next_month_start(start)) {
                    let goods = self.catalog.get(flow.commodity);
                    match goods.unit {
                        Unit::Passenger => passengers += flow.quantity,
                        _ => tonnes += flow.quantity * goods.tonnes_per_unit,
                    }
                }
                MonthView {
                    start,
                    closed,
                    name: statement.period.clone(),
                    cash: statement.closing_cash,
                    earned: statement.earnings.iter().map(|l| l.amount).sum(),
                    spent: -statement.costs.iter().map(|l| l.amount).sum::<Money>(),
                    profit: statement.trading_profit,
                    debt,
                    worth: statement.closing_cash + owned - debt,
                    tonnes,
                    passengers,
                }
            })
            .collect()
    }

    // ---- Traffic -----------------------------------------------------------------------

    /// Everything the railway has carried, by where from, where to and what, the best
    /// paid this fiscal year first.
    pub fn traffic(&self) -> Vec<FlowView> {
        let calendar = self.calendar();
        let year = calendar.date(self.now()).year;
        let last_month = self.economy.ledger().period_start();
        let mut flows: BTreeMap<(SiteId, SiteId, CommodityId), FlowView> = BTreeMap::new();
        for month in &self.books.traffic {
            for f in &month.flows {
                let view = flows.entry((f.from, f.to, f.commodity)).or_insert_with(|| {
                    let goods = self.catalog.get(f.commodity);
                    FlowView {
                        from: f.from,
                        to: f.to,
                        from_name: self.site(f.from).name.clone(),
                        to_name: self.site(f.to).name.clone(),
                        commodity: f.commodity,
                        name: goods.name.clone(),
                        unit: unit_name(goods.unit),
                        this_month: Carried::default(),
                        last_month: Carried::default(),
                        this_year: Carried::default(),
                        ever: Carried::default(),
                    }
                });
                // A month ends as the next begins, so the day before says which it was.
                let ended = calendar.date(GameTime(month.ends.0 - Span::DAY.0));
                let add = |to: &mut Carried| {
                    to.quantity += f.quantity;
                    to.paid += f.paid;
                };
                add(&mut view.ever);
                if ended.year == year {
                    add(&mut view.this_year);
                }
                if month.ends == self.next_month {
                    add(&mut view.this_month);
                }
                if month.ends == last_month {
                    add(&mut view.last_month);
                }
            }
        }
        let mut flows: Vec<FlowView> = flows.into_values().collect();
        flows.sort_by_key(|f| (-f.this_year.paid.0, -f.ever.paid.0));
        flows
    }

    /// The share of what a business wants moved that the railway moved last month, from 0
    /// to 1; `None` if it wants nothing moved.
    pub fn share_carried(&self, site: SiteId) -> Option<f64> {
        let business = self.economy.business_at(site)?;
        let last = self.books.month(self.economy.ledger().period_start());
        let (mut wanted, mut carried) = (0.0, 0.0);
        for need in business.needs.iter().filter(|need| need.per_month > 0.0) {
            let (from, to) = business.ends(need);
            let tonnes = self.catalog.get(need.commodity).tonnes_per_unit;
            let moved: f64 = last
                .iter()
                .filter(|f| (f.from, f.to, f.commodity) == (from, to, need.commodity))
                .map(|f| f.quantity)
                .sum();
            wanted += need.per_month * tonnes;
            carried += moved.min(need.per_month) * tonnes;
        }
        (wanted > 0.0).then(|| carried / wanted)
    }

    /// Trains that came into a terminal since a time, as far back as their turns are kept.
    pub fn calls_since(&self, terminal: TerminalId, since: GameTime) -> usize {
        self.services
            .values()
            .flat_map(|service| &service.turns)
            // The last call of a turn is the first of the next: count arrivals only.
            .flat_map(|turn| &turn.calls)
            .filter(|call| call.terminal == terminal && call.arrived.is_some_and(|at| at >= since))
            .count()
    }

    // ---- Towns, contracts and offers ---------------------------------------------------

    /// How a town has grown; `None` until a month has closed.
    pub fn town_growth(&self, town: TownId) -> Option<GrowthView> {
        let now = self.towns.town(town)?.population();
        let at = |(_, people): &(GameTime, Vec<(TownId, f64)>)| people.iter().find(|(t, _)| *t == town).map(|(_, n)| *n);
        let known: Vec<f64> = self.books.people.iter().filter_map(at).collect();
        let (first, last) = (known.first()?, known.last()?);
        Some(GrowthView { since_last_month: now - last, over_year: now - first, months: known.len().min(12) })
    }

    /// Every contract the railway has signed, the newest first.
    pub fn contracts(&self) -> Vec<ContractView> {
        let calendar = self.calendar();
        self.economy
            .deals()
            .iter()
            .rev()
            .filter(|d| d.railway == PLAYER)
            .map(|d| {
                let mut ends = self.next_month;
                for _ in 1..d.months_left {
                    ends = calendar.next_month_start(ends);
                }
                ContractView {
                    id: d.id,
                    with: self.party_name(d.counterparty_party),
                    site: self.site_of(d.counterparty),
                    terms: describe(&d.terms, self),
                    signed: d.signed,
                    ends: d.is_active().then_some(ends),
                    state: match d.status {
                        DealStatus::Active => "In force",
                        DealStatus::Completed => "Ran its term",
                        DealStatus::Breached { by } if by == PLAYER => "Broken by the railway",
                        DealStatus::Breached { .. } => "Broken by them",
                        _ => "Ended",
                    },
                }
            })
            .collect()
    }

    /// Terms waiting for the railway's answer, the newest first. Towns' offers of aid are
    /// told by [`Simulation::aid_offers`] and left out here.
    pub fn asks(&self) -> Vec<AskView> {
        let aid: Vec<ProposalId> = self.aid_offers().iter().map(|offer| offer.proposal).collect();
        let mut asks: Vec<AskView> = self
            .proposals()
            .into_iter()
            .filter(|p| !aid.contains(&p.id))
            .filter_map(|p| {
                let proposal = self.economy.proposal(p.id)?;
                Some(AskView {
                    id: p.id,
                    from: p.from,
                    site: p.business,
                    terms: p.terms,
                    reasons: p.reasons,
                    made: proposal.made,
                    expires: proposal.expires,
                })
            })
            .collect();
        asks.sort_by_key(|ask| std::cmp::Reverse(ask.made));
        asks
    }

    fn site_of(&self, counterparty: Counterparty) -> Option<SiteId> {
        match counterparty {
            Counterparty::Business(b) => self.economy.business(b).map(|b| b.site),
            Counterparty::Public(_) => None,
        }
    }

    // ---- News --------------------------------------------------------------------------

    /// The log from its line `seen` on, each line filed by kind and tied to the train or
    /// the place it tells of.
    pub fn news_since(&self, seen: usize) -> Vec<NewsView> {
        self.log_since(seen).iter().map(|line| self.news_of(line)).collect()
    }

    fn news_of(&self, line: &LogLine) -> NewsView {
        let (kind, weight) = filed(&line.text);
        let train = train_named(&line.text)
            .filter(|train| self.line.railway.train_vehicles(*train).is_some())
            .map(NewsPlace::Train);
        let about = if kind == NewsKind::Trains { train.or_else(|| self.place_in(&line.text)) } else { self.place_in(&line.text).or(train) };
        NewsView { time: line.time, text: line.text.clone(), kind, weight, about }
    }

    /// The place named first in a line; of two that begin together, the longer. A works
    /// or a town is meant before the terminal that shares its name.
    fn place_in(&self, text: &str) -> Option<NewsPlace> {
        (0..self.sites.len())
            .map(|i| SiteId(i as u32))
            .filter(|id| names(text, &self.site(*id).name))
            .min_by_key(|id| {
                let site = self.site(*id);
                let terminal = matches!(site.kind, SiteKind::Terminal(_) | SiteKind::Depot);
                (text.find(&site.name), std::cmp::Reverse(site.name.len()), terminal)
            })
            .map(NewsPlace::Site)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn news_is_filed_by_what_it_says() {
        let said = [
            ("Train 2 has stalled at 3.1 km: ice on the rails.", NewsKind::Trains, Weight::Trouble),
            ("Snow has shut the line: 1,240 m of it.", NewsKind::Weather, Weight::Trouble),
            ("Delivered 40 m3 of logs from A to B; paid $52 freight.", NewsKind::Traffic, Weight::Quiet),
            ("Ashmoor pays the railway $20,320 in aid for bringing the line.", NewsKind::Towns, Weight::Notable),
            ("The company closed the month overdrawn by $12.", NewsKind::Money, Weight::Trouble),
            ("End of Aug 1870: balance $1.", NewsKind::Money, Weight::Quiet),
            ("Something nobody thought of.", NewsKind::Business, Weight::Quiet),
        ];
        for (text, kind, weight) in said {
            assert_eq!(filed(text), (kind, weight), "{text}");
        }
    }

    /// What owners and governments say, one line of each sort there is.
    #[test]
    fn dealings_are_filed_with_the_land_and_taxes_with_the_money() {
        use NewsKind::*;
        let said = [
            ("23 owners have been asked for land, for $3,042 in all and $575 to the lawyers: 236 days for the slowest.", Towns, Weight::Quiet),
            ("No land is to be had from Ada Moss.", Towns, Weight::Trouble),
            ("Ada Moss has been asked, buy the strip: $74, in about 36 days.", Towns, Weight::Quiet),
            ("The company has asked for the land of Ada Moss to be taken: about $300 to pay, in some 210 days.", Towns, Weight::Quiet),
            ("The land of Ada Moss is now that of Silas Stone, who will not deal.", Towns, Weight::Trouble),
            ("Ada Moss has died before signing. The executors ask $90 for the company's right, in about 80 days.", Towns, Weight::Notable),
            ("The company has its right over the land of Ada Moss, for $109.", Towns, Weight::Notable),
            ("The company cannot pay Ada Moss the $99 that would settle for the land.", Money, Weight::Trouble),
            ("The new line: no gang may work past 1.2 km. Waiting for Ada Moss, who has been asked: 9 days more.", Building, Weight::Trouble),
            ("The Province of X has been asked for a charter, for $1,000. It should be granted in 60 days.", Towns, Weight::Quiet),
            ("The Province of X has granted the company its charter.", Towns, Weight::Notable),
            ("The Province of X has granted the company 900 hectares beside its line, in 14 lots.", Towns, Weight::Notable),
            ("The Province of X has paid $623 for 0.4 km of line.", Towns, Weight::Quiet),
            ("The Province of X has charged $798 in tax for 1870.", Money, Weight::Notable),
            ("Train 1 stands until Monday: no train may run on a Sunday in the Province of X.", Trains, Weight::Notable),
        ];
        for (text, kind, weight) in said {
            assert_eq!(filed(text), (kind, weight), "{text}");
        }
    }

    #[test]
    fn a_line_of_news_finds_its_train_and_its_place() {
        assert_eq!(train_named("Train 3 has stalled"), Some(TrainId(2)));
        assert_eq!(train_named("40 m3 of logs left home on train 12."), Some(TrainId(11)));
        assert_eq!(train_named("The works train will stand"), None);
        assert!(names("Delivered logs from Coldby to Ashmoor.", "Ashmoor"));
        assert!(!names("Ashmoorland is far off.", "Ashmoor") && !names("anything", ""));
        let sim = Simulation::new(1870, 1870);
        let home = sim.towns.town(sim.home_town()).unwrap().name.clone();
        let line = LogLine { time: GameTime(0), text: format!("{home} has grown enough to plat 3 more lots.") };
        assert_eq!(sim.news_of(&line).about, Some(NewsPlace::Site(sim.market(sim.home_town()))));
    }

    #[test]
    fn deliveries_of_a_month_between_two_places_are_added_up() {
        let mut books = Books::default();
        let flow = |to, quantity| Flow { from: SiteId(0), to: SiteId(to), commodity: CommodityId(0), quantity, paid: Money(100) };
        let (may, june) = (GameTime(10), GameTime(20));
        for (ends, f) in [(may, flow(1, 2.0)), (may, flow(1, 3.0)), (may, flow(2, 1.0)), (june, flow(1, 7.0))] {
            books.deliver(ends, f);
        }
        assert_eq!(books.month(may).len(), 2);
        assert_eq!((books.month(may)[0].quantity, books.month(may)[0].paid), (5.0, Money(200)));
        assert_eq!(books.month(june)[0].quantity, 7.0);
        assert!(books.month(GameTime(30)).is_empty());
    }

    /// Half a year in which the company only spends, which is enough for every sum here.
    #[test]
    fn quarters_and_years_add_up_to_the_months_and_the_balance_sheet_balances() {
        let mut sim = Simulation::new(1870, 1870);
        sim.borrow(Money::dollars(5000.0)).ok();
        sim.run_for(Span::days(200));
        let months = sim.statements_by(Reckoning::Month);
        assert_eq!(months.iter().filter(|m| !m.closed).count(), 1, "only the last is running");
        let profit = |list: &[PeriodView]| list.iter().map(|p| p.statement.trading_profit).sum::<Money>();
        let change = |list: &[PeriodView]| list.iter().map(|p| p.statement.net_change).sum::<Money>();
        for by in [Reckoning::Quarter, Reckoning::Year] {
            let periods = sim.statements_by(by);
            assert!(periods.len() < months.len());
            assert_eq!(profit(&periods), profit(&months), "{by:?}");
            assert_eq!(change(&periods), change(&months), "{by:?}");
            for pair in periods.windows(2) {
                assert_eq!(pair[0].statement.closing_cash, pair[1].statement.opening_cash);
            }
            assert_eq!(periods.last().unwrap().statement.closing_cash, sim.cash());
        }

        let sheet = sim.balance_sheet();
        assert_eq!(sheet.assets - sheet.loans - sheet.bonds, sheet.worth);
        assert_eq!(sheet.paid_in + sheet.aid + sheet.profits + sheet.from_land + sheet.other, sheet.worth);
        assert_eq!(sheet.other, Money::ZERO, "nothing is left unexplained: {sheet:?}");
        let history = sim.history();
        assert_eq!(history.len(), months.len());
        assert_eq!(history.last().unwrap().worth, sheet.worth - sheet.land);
        let growth = sim.town_growth(sim.home_town()).unwrap();
        assert!(growth.months >= 5, "{growth:?}");
    }
}
