//! The company's money beyond trading: what it has spent on property and what the bank
//! will lend on it, whether it can pay its way, what its trains and track cost to run,
//! and the accounts that say where its money came from and went.
//!
//! A company whose cash is below nothing when a month closes is overdrawn. It may
//! borrow, sell land or cut its costs to put that right; if it is still overdrawn at
//! the end of `months_overdrawn_to_receivership` months in a row, its creditors put it
//! into receivership. That is the end of the game: the receiver runs the line for the
//! creditors and every order the player gives is refused.
use crate::trains::Phase;
use crate::{Outcome, PLAYER, Refusal, Simulation};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use logistically_core::{GameTime, Money, PartyId, SiteId, Span, TrainId};
use logistically_economy::{Category, LoanId, Totals};

/// What a sum of money was spent on or earned by, for the accounts of trains, sites and
/// the line.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(crate) enum About {
    Train(TrainId),
    Site(SiteId),
    /// The railway as a whole: track, rolling stock not in a train, the bank.
    Line,
}

/// One sum booked against a train, a site or the line. Income is positive.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct Record {
    pub time: GameTime,
    pub about: About,
    pub category: Category,
    pub amount: Money,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Finance {
    /// The bank, as a party.
    pub bank: Option<PartyId>,
    pub overdrawn_months: u32,
    pub receivership: Option<GameTime>,
    /// Kilometres each train has run since its running costs were last charged, and in
    /// all.
    pub km_month: BTreeMap<TrainId, f64>,
    pub km_total: BTreeMap<TrainId, f64>,
    /// When the trains' running was last metered, in game seconds.
    pub metered_to: f64,
    pub records: Vec<Record>,
}

/// Whether the company can pay its way.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Standing {
    Sound,
    /// It closed the last `months` month ends overdrawn; at `limit` it goes into
    /// receivership.
    Overdrawn { months: u32, limit: u32 },
    /// Its creditors took it over on this date: the game is over.
    Receivership { since: String },
}

#[derive(Clone, PartialEq, Debug)]
pub struct LoanView {
    pub id: LoanId,
    pub lender: String,
    pub balance: Money,
    /// Principal and interest paid at each month's end.
    pub instalment: Money,
    pub annual_rate: f64,
    pub months_left: u32,
}

#[derive(Clone, PartialEq, Debug)]
pub struct BondView {
    pub holder: String,
    pub face: Money,
    pub annual_coupon: f64,
    pub months_left: u32,
}

/// What the company owns and owes, and what more it could borrow.
#[derive(Clone, PartialEq, Debug)]
pub struct CreditView {
    pub cash: Money,
    /// Spent on track, terminals, rolling stock and housing: what the bank lends on.
    pub property: Money,
    pub loans: Vec<LoanView>,
    pub bonds: Vec<BondView>,
    /// All it owes: loan balances and the face of its bonds.
    pub debt: Money,
    /// The most the bank would lend now, and on what terms.
    pub can_borrow: Money,
    /// What the line earned before interest over the last twelve months, once the bank
    /// lends on earnings as well as cost; `None` while the line is still building.
    pub earned_before_interest: Option<Money>,
    pub loan_rate: f64,
    pub loan_months: u32,
    /// Interest and principal due at the next month's end.
    pub due_next_month: Money,
    pub standing: Standing,
}

/// One line of a statement.
#[derive(Clone, PartialEq, Debug)]
pub struct StatementLine {
    pub label: String,
    pub category: Category,
    /// Money in is positive, out negative.
    pub amount: Money,
}

/// Money in and out over a month or a year, by category.
#[derive(Clone, PartialEq, Debug)]
pub struct StatementView {
    /// "Mar 1870", or "1870" for a year.
    pub period: String,
    pub opening_cash: Money,
    pub closing_cash: Money,
    /// What the railway earned by its trade: freight, fares, the mails, shares of
    /// profit, rents.
    pub earnings: Vec<StatementLine>,
    /// What running it cost: wages, fuel, upkeep, handling, interest. Negative.
    pub costs: Vec<StatementLine>,
    /// Earnings less costs.
    pub trading_profit: Money,
    /// Money that built or financed the railway rather than came from its trade:
    /// capital, construction, aid, land, loans and their repayment.
    pub capital: Vec<StatementLine>,
    /// Closing cash less opening cash.
    pub net_change: Money,
}

/// One line of an account: the last twelve months, and since the start.
#[derive(Clone, PartialEq, Debug)]
pub struct AccountLine {
    pub label: String,
    pub last_year: Money,
    pub total: Money,
}

/// What a train, a site or the whole line earns and costs.
#[derive(Clone, PartialEq, Debug)]
pub struct AccountView {
    pub name: String,
    pub earns: Vec<AccountLine>,
    /// Amounts are positive here; they are costs.
    pub costs: Vec<AccountLine>,
    /// Earnings less running costs over the last twelve months, and since the start.
    /// Money spent building it is not a running cost.
    pub net_last_year: Money,
    pub net_total: Money,
    /// What it cost to build or buy, since the start.
    pub built_for: Money,
    /// Plain notes: kilometres run, lots held, what is not counted.
    pub notes: Vec<String>,
}

/// The player's words for a category, and whether money in or out of it is trade.
pub fn category_label(category: Category, income: bool) -> &'static str {
    use Category::*;
    match (category, income) {
        (Freight, _) => "Freight",
        (Fares, _) => "Passenger fares",
        (Subsidy, _) => "Mail and subsidies",
        (RevenueShare, true) => "Shares of business profit",
        (RevenueShare, false) => "Shares of profit paid",
        (Penalty, true) => "Penalties received",
        (Penalty, false) => "Penalties paid",
        (Bounty, _) => "Bounties",
        (Operating, true) => "Rents and company stores",
        (Operating, false) => "Handling and other running costs",
        (Sales, _) => "Sales",
        (Purchases, _) => "Purchases",
        (Rebate, _) => "Rebates",
        (Drawback, _) => "Drawbacks",
        (Wages, _) => "Wages",
        (Fuel, _) => "Fuel",
        (Maintenance, _) => "Track upkeep and repairs",
        (Interest, _) => "Interest",
        (Tax, _) => "Taxes",
        (Coupon, _) => "Bond coupons",
        (Capital, true) => "Capital paid in",
        (Capital, false) => "Construction and equipment",
        (Aid, _) => "Aid from towns",
        (Land, true) => "Land sold",
        (Land, false) => "Land bought",
        (Equity, true) => "Shares sold",
        (Equity, false) => "Businesses bought into",
        (Advance, _) => "Advances",
        (LoanPrincipal, true) => "Borrowed",
        (LoanPrincipal, false) => "Loans repaid",
        (BondPrincipal, true) => "Bonds sold",
        (BondPrincipal, false) => "Bonds redeemed",
        (Dividend, true) => "Dividends received",
        (Dividend, false) => "Dividends paid",
    }
}

impl Simulation {
    // ---- Standing and credit ------------------------------------------------------

    pub fn standing(&self) -> Standing {
        if let Some(t) = self.finance.receivership {
            return Standing::Receivership { since: self.calendar().date(t).to_string() };
        }
        if self.finance.overdrawn_months > 0 {
            return Standing::Overdrawn {
                months: self.finance.overdrawn_months,
                limit: self.rules.months_overdrawn_to_receivership,
            };
        }
        Standing::Sound
    }

    /// Refuses any order once the company is in receivership.
    pub(crate) fn refuse_if_bankrupt(&self) -> Outcome<()> {
        match self.finance.receivership {
            Some(t) => Err(Refusal::new(format!(
                "The company has been in receivership since {}; the receiver runs the line for its creditors and takes no orders.",
                self.calendar().date(t)
            ))),
            None => Ok(()),
        }
    }

    /// What the company has spent on property the bank will lend on: track,
    /// terminals, rolling stock and housing, all paid out of the company to the world
    /// outside as capital.
    pub fn property(&self) -> Money {
        self.economy
            .ledger()
            .entries()
            .iter()
            .filter(|e| e.category == Category::Capital && e.from == Some(PLAYER) && e.to.is_none())
            .map(|e| e.amount)
            .sum()
    }

    fn bank_debt(&self) -> Money {
        self.economy.ledger().loans().iter().filter(|l| l.borrower == PLAYER).map(|l| l.balance).sum()
    }

    /// The most the bank would lend now: on the cost of the property, and once the
    /// line has had time to open, on what it earns.
    pub fn can_borrow(&self) -> Money {
        if self.finance.receivership.is_some() {
            return Money::ZERO;
        }
        let mut limit = self.property().scaled(self.rules.loan_to_value);
        if let Some(earnings) = self.earnings_for_credit() {
            limit = limit.min(earnings.max(Money::ZERO).scaled(self.rules.loan_earnings_multiple));
        }
        (limit - self.bank_debt()).max(Money::ZERO)
    }

    /// Operating profit before interest over the last twelve closed months, once the
    /// bank's period of grace is over; `None` while it still lends on cost alone.
    fn earnings_for_credit(&self) -> Option<Money> {
        let months: Vec<&logistically_economy::Statement> = self.economy.ledger().statements_for(PLAYER).collect();
        if months.len() < self.rules.loan_grace_months as usize {
            return None;
        }
        let year = &months[months.len().saturating_sub(12)..];
        Some(
            year.iter()
                .map(|s| s.profit() + s.totals.cost(Category::Interest) + s.totals.cost(Category::Coupon))
                .sum(),
        )
    }

    pub fn credit(&self) -> CreditView {
        let ledger = self.economy.ledger();
        let loans: Vec<LoanView> = ledger
            .loans()
            .iter()
            .filter(|l| l.borrower == PLAYER)
            .map(|l| LoanView {
                id: l.id,
                lender: self.party_name(l.lender),
                balance: l.balance,
                instalment: l.instalment,
                annual_rate: l.annual_rate,
                months_left: l.months_left,
            })
            .collect();
        let bonds: Vec<BondView> = ledger
            .bonds()
            .iter()
            .filter(|b| b.issuer == PLAYER)
            .map(|b| BondView {
                holder: self.party_name(b.holder),
                face: b.face,
                annual_coupon: b.annual_coupon,
                months_left: b.months_left,
            })
            .collect();
        let debt = loans.iter().map(|l| l.balance).sum::<Money>() + bonds.iter().map(|b| b.face).sum::<Money>();
        let due = loans.iter().map(|l| if l.months_left <= 1 { l.balance } else { l.instalment }).sum::<Money>()
            + ledger
                .bonds()
                .iter()
                .filter(|b| b.issuer == PLAYER)
                .map(|b| b.face.scaled(b.annual_coupon / 12.0) + if b.months_left <= 1 { b.face } else { Money::ZERO })
                .sum::<Money>();
        CreditView {
            cash: self.cash(),
            property: self.property(),
            loans,
            bonds,
            debt,
            can_borrow: self.can_borrow(),
            earned_before_interest: self.earnings_for_credit(),
            loan_rate: self.rules.loan_rate,
            loan_months: self.rules.loan_months,
            due_next_month: due,
            standing: self.standing(),
        }
    }

    /// Borrows from the bank on mortgage of the line, repaid with interest in equal
    /// instalments at each month's end.
    pub fn borrow(&mut self, amount: Money) -> Outcome<LoanId> {
        self.refuse_if_bankrupt()?;
        let smallest = Money::dollars(self.rules.smallest_loan);
        if amount < smallest {
            return Err(Refusal::new(format!("The bank writes no loan smaller than {smallest}.")));
        }
        let limit = self.can_borrow();
        if amount > limit {
            let earnings = match self.earnings_for_credit() {
                Some(e) => format!(
                    ", nor more than {:.0} times what the line earned before interest in the last year ({e})",
                    self.rules.loan_earnings_multiple
                ),
                None => String::new(),
            };
            return Err(Refusal::new(format!(
                "The bank lends up to {:.0}% of what the line and its equipment cost ({}){earnings}, less what is owed it: {limit} more at most.",
                self.rules.loan_to_value * 100.0,
                self.property()
            )));
        }
        let bank = self.bank();
        let (rate, months) = (self.rules.loan_rate, self.rules.loan_months);
        let loan = self
            .economy
            .lend(bank, PLAYER, amount, rate, months)
            .map_err(|e| Refusal::new(format!("The loan could not be written: {e}")))?;
        self.sync_land_funds();
        self.note(format!(
            "Borrowed {amount} from the bank at {:.0}% a year, to be repaid over {} years.",
            rate * 100.0,
            months / 12
        ));
        Ok(loan)
    }

    /// Pays off a bank loan ahead of its term.
    pub fn repay_loan(&mut self, loan: LoanId) -> Outcome<Money> {
        self.refuse_if_bankrupt()?;
        let owed = self
            .economy
            .ledger()
            .loans()
            .iter()
            .find(|l| l.id == loan && l.borrower == PLAYER)
            .map(|l| l.balance)
            .ok_or_else(|| Refusal::new("The company owes nothing on that loan."))?;
        self.can_pay(owed)?;
        let paid = self.economy.repay_loan(loan).map_err(|e| Refusal::new(format!("{e}")))?;
        self.sync_land_funds();
        self.note(format!("Repaid a bank loan: {paid}."));
        Ok(paid)
    }

    pub(crate) fn bank(&mut self) -> PartyId {
        if let Some(bank) = self.finance.bank {
            return bank;
        }
        let bank = self.new_party();
        self.finance.bank = Some(bank);
        bank
    }

    /// At a month's end, once its debts have been serviced: an overdrawn company is
    /// warned, and one overdrawn too long goes into receivership.
    pub(crate) fn check_solvency(&mut self, month: GameTime) {
        if self.finance.receivership.is_some() {
            return;
        }
        let cash = self.cash();
        if cash >= Money::ZERO {
            if self.finance.overdrawn_months > 0 {
                self.note("The company is out of debt to its creditors again.");
            }
            self.finance.overdrawn_months = 0;
            return;
        }
        self.finance.overdrawn_months += 1;
        let limit = self.rules.months_overdrawn_to_receivership;
        if self.finance.overdrawn_months >= limit {
            self.finance.receivership = Some(month);
            let debt = self.economy.foreclose(PLAYER);
            // The receiver stops the trains and takes the line, its trains and its debts.
            let trains: Vec<TrainId> = self.line.railway.trains().collect();
            for t in trains {
                let _ = self.end_service(t);
            }
            if let Some(works) = self.line.works_train {
                self.line.shuttle = false;
                let _ = self.line.order(works, Vec::new(), false);
            }
            // Its gangs are paid off, or it would owe them their board for ever.
            let gangs: Vec<_> = self.land.gangs().iter().map(|g| g.id).collect();
            for gang in gangs {
                self.land.disband_gang(gang);
            }
            self.note(format!(
                "The company cannot pay its bills: overdrawn {} at {} month ends running. Its creditors have put it into receivership: the receiver takes the line, its trains and its debts of {debt}, and the company gives no more orders. The game is over.",
                -cash, limit
            ));
            self.sync_land_funds();
        } else {
            let left = limit - self.finance.overdrawn_months;
            self.note(format!(
                "The company closed the month overdrawn by {}. Unless it is put right, its creditors put it into receivership in {left} month{}.",
                -cash,
                if left == 1 { "" } else { "s" }
            ));
        }
    }

    // ---- Running costs ---------------------------------------------------------------

    /// Pays out of the player's account to the world outside, and books it against a
    /// train, a site or the line.
    pub(crate) fn charge_for(&mut self, cost: Money, category: Category, about: About) {
        if cost > Money::ZERO {
            self.charge(cost, category);
            self.record(about, category, -cost);
        }
    }

    pub(crate) fn record(&mut self, about: About, category: Category, amount: Money) {
        if amount != Money::ZERO {
            let time = self.now();
            self.finance.records.push(Record { time, about, category, amount });
        }
    }

    /// How far each train has run, from its speed, since the last call.
    pub(crate) fn meter_trains(&mut self, to: f64) {
        let dt = (to - self.finance.metered_to).max(0.0);
        self.finance.metered_to = to;
        if dt <= 0.0 {
            return;
        }
        // A train with no service is the works train shuttling to new track: its running
        // is part of construction.
        let trains: Vec<TrainId> = self.line.railway.trains().filter(|t| self.services.contains_key(t)).collect();
        for t in trains {
            let speed = self.line.railway.train_speed(t).unwrap_or(0.0).abs();
            if speed > 0.0 {
                let km = speed * dt / 1000.0;
                *self.finance.km_month.entry(t).or_default() += km;
                *self.finance.km_total.entry(t).or_default() += km;
                self.burn_water(t, km);
            }
        }
    }

    /// Kilometres of open track.
    pub fn open_track_km(&self) -> f64 {
        self.land.track.lengths().2 / 1000.0
    }

    /// Locomotives and other vehicles in a train.
    pub(crate) fn consist(&self, train: TrainId) -> (f64, f64) {
        let railway = &self.line.railway;
        let mut locos = 0.0;
        let mut others = 0.0;
        for &v in railway.train_vehicles(train).unwrap_or(&[]) {
            let traction = railway.vehicle(v).and_then(|v| railway.kind(v.kind)).is_some_and(|k| k.traction.is_some());
            if traction {
                locos += 1.0;
            } else {
                others += 1.0;
            }
        }
        (locos, others)
    }

    /// The railway's monthly costs: train crews, fuel and repairs by the kilometre run,
    /// upkeep of every vehicle and every kilometre of track, and the wages of its depot
    /// and terminal staff.
    pub(crate) fn charge_monthly_costs(&mut self) {
        if self.finance.receivership.is_some() {
            return;
        }
        let r = self.rules.clone();
        let trains: Vec<TrainId> = self.line.railway.trains().collect();
        let mut in_trains = 0.0;
        for &t in &trains {
            let km = self.finance.km_month.remove(&t).unwrap_or(0.0);
            let (locos, others) = self.consist(t);
            in_trains += locos + others;
            let about = About::Train(t);
            self.charge_for(Money::dollars(r.crew_wages_per_train), Category::Wages, about);
            self.charge_for(Money::dollars(km * r.fuel_per_train_km * locos.max(1.0)), Category::Fuel, about);
            let repairs = km * (r.repairs_per_locomotive_km * locos + r.repairs_per_wagon_km * others);
            let upkeep = (locos + others) * r.upkeep_per_vehicle;
            self.charge_for(Money::dollars(repairs + upkeep), Category::Maintenance, about);
        }
        self.finance.km_month.clear();
        let vehicles = self.line.vehicles(&self.land).len() as f64;
        let standing = (vehicles - in_trains).max(0.0);
        let track = self.open_track_km() * r.track_upkeep_per_km;
        self.charge_for(Money::dollars(track + standing * r.upkeep_per_vehicle), Category::Maintenance, About::Line);
        self.charge_structures();
        self.charge_tanks();
        let sites: Vec<SiteId> = std::iter::once(self.depot).chain(self.stations.iter().map(|s| s.site)).collect();
        for site in sites {
            if let Some(st) = self.towns.staffing(site) {
                let men = st.filled[0] + st.filled[1];
                self.charge_for(Money::dollars(men * r.railway_wage), Category::Wages, About::Site(site));
            }
        }
    }

    /// Freight and fares booked while trains were worked this step, credited to the
    /// trains that earned them: those that left a stop (their deliveries are settled as
    /// they leave), else those standing being unloaded. Shared equally if several.
    pub(crate) fn credit_trains(&mut self, entries_before: usize, before: &[(TrainId, usize)]) {
        let earned: Vec<(Category, Money)> = self
            .economy
            .ledger()
            .entries_since(entries_before)
            .iter()
            .filter(|e| e.to == Some(PLAYER) && matches!(e.category, Category::Freight | Category::Fares))
            .map(|e| (e.category, e.amount))
            .collect();
        if earned.is_empty() {
            return;
        }
        let mut earners: Vec<TrainId> = before
            .iter()
            .filter(|(t, next)| self.services.get(t).is_some_and(|s| s.next != *next))
            .map(|(t, _)| *t)
            .collect();
        if earners.is_empty() {
            // A train with a timetable settles as soon as it is empty, and then stands.
            let settling = |s: &crate::trains::Service| s.phase == Phase::Unloading || (s.booked.is_some() && s.phase == Phase::Loading);
            earners = self.services.iter().filter(|(_, s)| settling(s)).map(|(t, _)| *t).collect();
        }
        if earners.is_empty() {
            return;
        }
        let share = 1.0 / earners.len() as f64;
        for (category, amount) in earned {
            for &t in &earners {
                self.record(About::Train(t), category, amount.scaled(share));
            }
        }
    }

    // ---- Statements ------------------------------------------------------------------

    /// The company's statement for each month closed so far, oldest first.
    pub fn statements(&self) -> Vec<StatementView> {
        self.economy
            .ledger()
            .statements_for(PLAYER)
            .map(|s| {
                let d = self.calendar().date(s.start);
                statement(format!("{} {}", d.month_name(), d.year), s.opening_cash, s.closing_cash, |c, i| {
                    if i { s.totals.income(c) } else { s.totals.cost(c) }
                })
            })
            .collect()
    }

    /// The month so far.
    pub fn statement_this_month(&self) -> StatementView {
        let ledger = self.economy.ledger();
        let totals: Totals = ledger.current(PLAYER);
        let opening = ledger.last_statement(PLAYER).map_or(Money::ZERO, |s| s.closing_cash);
        let d = self.calendar().date(self.now());
        statement(format!("{} {} so far", d.month_name(), d.year), opening, self.cash(), |c, i| {
            if i { totals.income(c) } else { totals.cost(c) }
        })
    }

    /// The company's statement for each calendar year with a closed month, oldest
    /// first. A year still running covers the months closed so far.
    pub fn yearly_statements(&self) -> Vec<StatementView> {
        let mut years: Vec<(i32, Vec<&logistically_economy::Statement>)> = Vec::new();
        for s in self.economy.ledger().statements_for(PLAYER) {
            let year = self.calendar().date(s.start).year;
            match years.last_mut() {
                Some((y, list)) if *y == year => list.push(s),
                _ => years.push((year, vec![s])),
            }
        }
        years
            .into_iter()
            .map(|(year, list)| {
                let opening = list[0].opening_cash;
                let closing = list[list.len() - 1].closing_cash;
                statement(year.to_string(), opening, closing, |c, i| {
                    list.iter().map(|s| if i { s.totals.income(c) } else { s.totals.cost(c) }).sum()
                })
            })
            .collect()
    }

    // ---- Accounts --------------------------------------------------------------------

    /// What a train has earned and cost: the freight and fares settled as it was worked,
    /// and its crew, fuel, repairs and upkeep.
    pub fn train_account(&self, train: TrainId) -> Option<AccountView> {
        self.line.railway.train_vehicles(train)?;
        let mut account = self.account_of(format!("Train {}", train.0 + 1), |r| r.about == About::Train(train));
        let km = self.finance.km_total.get(&train).copied().unwrap_or(0.0);
        account.notes.push(format!("{km:.0} km run."));
        account.notes.push(
            "Freight is credited to the train that carried it as it is settled; terminal staff and track are in the line's account."
                .into(),
        );
        Some(account)
    }

    /// What the railway as a whole earns and costs: every train, terminal and the
    /// track, with what building it cost.
    pub fn line_account(&self) -> AccountView {
        let year_ago = GameTime(self.now().0 - Span::days(365).0);
        let mut lines: BTreeMap<(bool, &'static str), (Money, Money)> = BTreeMap::new();
        for e in self.economy.ledger().entries() {
            let income = e.to == Some(PLAYER);
            if e.category == Category::Capital || (!income && e.from != Some(PLAYER)) || e.from == e.to {
                continue;
            }
            let amount = if income { e.amount } else { -e.amount };
            let entry = lines.entry((income, category_label(e.category, income))).or_default();
            entry.1 += amount;
            if e.time >= year_ago {
                entry.0 += amount;
            }
        }
        let mut account = AccountView {
            name: "The railway".into(),
            earns: Vec::new(),
            costs: Vec::new(),
            net_last_year: Money::ZERO,
            net_total: Money::ZERO,
            built_for: self.property(),
            notes: Vec::new(),
        };
        for ((income, label), (last_year, total)) in lines {
            add_line(&mut account, income, label, last_year, total);
        }
        account.notes.push(format!("{:.1} km of open track.", self.open_track_km()));
        account
    }

    /// What a site earns the railway and costs it. For a works: what its business has
    /// paid the railway and been paid by it. For a terminal: what it cost to build,
    /// its staff, and the fares taken there. For a town: its aid, the lots the company
    /// holds and has sold there, and its station's account.
    pub fn site_account(&self, site: SiteId) -> Option<AccountView> {
        let view = self.site_view(site)?;
        let mut account = match view.role {
            crate::SiteRole::Market(town) => {
                let station = self.station_of(town).map(|t| self.stations[t.0 as usize].site);
                let mut a = self.account_of(view.name.clone(), |r| {
                    r.about == About::Site(site) || station.is_some_and(|s| r.about == About::Site(s))
                });
                if let Some(body) = self.aid.iter().find(|o| o.town == town).map(|o| o.body) {
                    self.add_party_lines(&mut a, body);
                }
                let (count, value) = self.lots_held(town);
                a.notes.push(format!("The company holds {count} lots here, assessed at {value}."));
                a
            }
            _ => {
                let mut a = self.account_of(view.name.clone(), |r| r.about == About::Site(site));
                if let Some(b) = view.business.and_then(|b| self.economy.business(b)) {
                    let party = b.party;
                    self.add_party_lines(&mut a, party);
                }
                a
            }
        };
        if account.earns.is_empty() && account.costs.is_empty() && account.built_for == Money::ZERO {
            account.notes.push("Nothing has passed between it and the railway yet.".into());
        }
        Some(account)
    }

    /// An account from the records that pass `keep`.
    fn account_of(&self, name: String, keep: impl Fn(&Record) -> bool) -> AccountView {
        let year_ago = GameTime(self.now().0 - Span::days(365).0);
        let mut lines: BTreeMap<(bool, &'static str), (Money, Money)> = BTreeMap::new();
        let mut built_for = Money::ZERO;
        for r in self.finance.records.iter().filter(|r| keep(r)) {
            if r.category == Category::Capital {
                built_for -= r.amount;
                continue;
            }
            let income = r.amount > Money::ZERO;
            let entry = lines.entry((income, category_label(r.category, income))).or_default();
            entry.1 += r.amount;
            if r.time >= year_ago {
                entry.0 += r.amount;
            }
        }
        let mut account = AccountView {
            name,
            earns: Vec::new(),
            costs: Vec::new(),
            net_last_year: Money::ZERO,
            net_total: Money::ZERO,
            built_for,
            notes: Vec::new(),
        };
        for ((income, label), (last_year, total)) in lines {
            add_line(&mut account, income, label, last_year, total);
        }
        account
    }

    /// Adds what passed between the company and another party, from the ledger.
    fn add_party_lines(&self, account: &mut AccountView, party: PartyId) {
        let year_ago = GameTime(self.now().0 - Span::days(365).0);
        let mut lines: BTreeMap<(bool, &'static str), (Money, Money)> = BTreeMap::new();
        for e in self.economy.ledger().entries() {
            let (income, amount) = if e.from == Some(party) && e.to == Some(PLAYER) {
                (true, e.amount)
            } else if e.from == Some(PLAYER) && e.to == Some(party) {
                (false, -e.amount)
            } else {
                continue;
            };
            if matches!(e.category, Category::Capital | Category::Equity) && !income {
                account.built_for -= amount;
                continue;
            }
            let entry = lines.entry((income, category_label(e.category, income))).or_default();
            entry.1 += amount;
            if e.time >= year_ago {
                entry.0 += amount;
            }
        }
        for ((income, label), (last_year, total)) in lines {
            add_line(account, income, label, last_year, total);
        }
    }
}

fn add_line(account: &mut AccountView, income: bool, label: &str, last_year: Money, total: Money) {
    let running = !matches!(
        label,
        "Aid from towns"
            | "Land sold"
            | "Land bought"
            | "Bonds sold"
            | "Bonds redeemed"
            | "Borrowed"
            | "Loans repaid"
            | "Shares sold"
            | "Businesses bought into"
    );
    if running {
        account.net_last_year += last_year;
        account.net_total += total;
    }
    let list = if income { &mut account.earns } else { &mut account.costs };
    match list.iter_mut().find(|l| l.label == label) {
        Some(l) => {
            l.last_year += if income { last_year } else { -last_year };
            l.total += if income { total } else { -total };
        }
        None => list.push(AccountLine {
            label: label.to_string(),
            last_year: if income { last_year } else { -last_year },
            total: if income { total } else { -total },
        }),
    }
}

/// A statement from money in and out by category.
fn statement(period: String, opening: Money, closing: Money, totals: impl Fn(Category, bool) -> Money) -> StatementView {
    let mut view = StatementView {
        period,
        opening_cash: opening,
        closing_cash: closing,
        earnings: Vec::new(),
        costs: Vec::new(),
        trading_profit: Money::ZERO,
        capital: Vec::new(),
        net_change: closing - opening,
    };
    for &c in Category::ALL.iter() {
        for income in [true, false] {
            let amount = totals(c, income);
            if amount == Money::ZERO {
                continue;
            }
            let signed = if income { amount } else { -amount };
            let line = StatementLine { label: category_label(c, income).to_string(), category: c, amount: signed };
            if !c.is_trading() {
                view.capital.push(line);
            } else if income {
                view.trading_profit += signed;
                view.earnings.push(line);
            } else {
                view.trading_profit += signed;
                view.costs.push(line);
            }
        }
    }
    view
}

impl StatementView {
    /// The amount on a line by category and direction, or zero.
    pub fn amount(&self, category: Category, income: bool) -> Money {
        self.earnings
            .iter()
            .chain(&self.costs)
            .chain(&self.capital)
            .filter(|l| l.category == category && (l.amount > Money::ZERO) == income)
            .map(|l| l.amount)
            .sum()
    }
}
