//! The ledger: one cash account per party, every movement of money as a categorised
//! entry, periodic statements, and loans and bonds at a basic level.
//!
//! A transfer always has a payer and a payee; either may be `None`, meaning the world
//! outside the simulation (the market a mine sells into, the contractor who builds a
//! siding). Balances may go negative: that is a debt, and it is how a business shows it
//! is in trouble.
use crate::EconomyError;
use crate::deal::DealId;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use logistically_core::{GameTime, Money, PartyId};

/// What a movement of money was for.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Category {
    /// Freight charges paid to a carrier.
    Freight,
    /// Goods sold.
    Sales,
    /// Goods bought.
    Purchases,
    /// Running costs: wages, upkeep, materials other than bought-in cargo.
    Operating,
    /// Freight money handed back for volume.
    Rebate,
    /// A share of the freight paid by someone else, handed to a favoured shipper.
    Drawback,
    /// Shortfall or service penalties, and exit fees.
    Penalty,
    RevenueShare,
    Dividend,
    /// Money put into works or a business: sidings, plant, a line.
    Capital,
    /// Shares bought and sold.
    Equity,
    /// Advances paid out and paid back, including freight credit.
    Advance,
    LoanPrincipal,
    Interest,
    /// Bond principal, paid in at issue and back at maturity.
    BondPrincipal,
    Coupon,
    /// Regular payment for a service: a mail contract, an operating subsidy.
    Subsidy,
    /// A per-unit payment that is not freight: a bounty per settler brought in.
    Bounty,
    /// Passenger fares.
    Fares,
    /// A carrier's own wages: train crews, station and depot staff.
    Wages,
    /// Fuel burned by locomotives.
    Fuel,
    /// Upkeep of track and repairs to rolling stock.
    Maintenance,
    /// Money a town, county or state gives outright to get a line built: a bonus or
    /// donation. Capital, not trading income.
    Aid,
    /// Land bought and sold: town lots, grant land.
    Land,
    /// What a government takes from a railway each year.
    Tax,
}

impl Category {
    pub const ALL: [Category; 25] = [
        Category::Freight,
        Category::Sales,
        Category::Purchases,
        Category::Operating,
        Category::Rebate,
        Category::Drawback,
        Category::Penalty,
        Category::RevenueShare,
        Category::Dividend,
        Category::Capital,
        Category::Equity,
        Category::Advance,
        Category::LoanPrincipal,
        Category::Interest,
        Category::BondPrincipal,
        Category::Coupon,
        Category::Subsidy,
        Category::Bounty,
        Category::Fares,
        Category::Wages,
        Category::Fuel,
        Category::Maintenance,
        Category::Aid,
        Category::Land,
        Category::Tax,
    ];

    /// Whether money in this category counts towards trading profit. Capital, share
    /// dealings, principal and dividends move cash without making or losing it.
    pub fn is_trading(self) -> bool {
        !matches!(
            self,
            Category::Capital
                | Category::Equity
                | Category::Advance
                | Category::LoanPrincipal
                | Category::BondPrincipal
                | Category::Dividend
                | Category::Aid
                | Category::Land
        )
    }
}

const CATEGORIES: usize = Category::ALL.len();

/// One movement of money.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub time: GameTime,
    pub from: Option<PartyId>,
    pub to: Option<PartyId>,
    /// Never negative.
    pub amount: Money,
    pub category: Category,
    pub deal: Option<DealId>,
}

/// Money in and out of one party over one period, by category.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Totals {
    income: [Money; CATEGORIES],
    costs: [Money; CATEGORIES],
}

impl Totals {
    pub fn income(&self, category: Category) -> Money {
        self.income[category as usize]
    }

    pub fn cost(&self, category: Category) -> Money {
        self.costs[category as usize]
    }

    /// Trading income less trading costs.
    pub fn profit(&self) -> Money {
        Category::ALL
            .iter()
            .filter(|c| c.is_trading())
            .map(|&c| self.income(c) - self.cost(c))
            .sum()
    }
}

/// A closed period's account for one party.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Statement {
    pub party: PartyId,
    pub start: GameTime,
    pub end: GameTime,
    pub opening_cash: Money,
    pub closing_cash: Money,
    pub totals: Totals,
}

impl Statement {
    pub fn profit(&self) -> Money {
        self.totals.profit()
    }

    /// Non-zero income lines, for display.
    pub fn income_lines(&self) -> Vec<(Category, Money)> {
        Category::ALL
            .iter()
            .map(|&c| (c, self.totals.income(c)))
            .filter(|(_, m)| *m != Money::ZERO)
            .collect()
    }

    /// Non-zero cost lines, for display.
    pub fn cost_lines(&self) -> Vec<(Category, Money)> {
        Category::ALL
            .iter()
            .map(|&c| (c, self.totals.cost(c)))
            .filter(|(_, m)| *m != Money::ZERO)
            .collect()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct LoanId(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct BondId(pub u32);

/// A loan repaid in equal monthly instalments of principal and interest.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Loan {
    pub id: LoanId,
    pub lender: PartyId,
    pub borrower: PartyId,
    pub balance: Money,
    pub annual_rate: f64,
    pub instalment: Money,
    pub months_left: u32,
    pub deal: Option<DealId>,
}

/// A bond: the holder paid the face value in; the issuer pays a monthly coupon and the
/// face value back when it matures.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Bond {
    pub id: BondId,
    pub issuer: PartyId,
    pub holder: PartyId,
    pub face: Money,
    pub annual_coupon: f64,
    pub months_left: u32,
    pub deal: Option<DealId>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Ledger {
    entries: Vec<Entry>,
    #[serde(serialize_with = "logistically_core::saved::sorted_map")]
    balances: HashMap<PartyId, Money>,
    period_start: GameTime,
    #[serde(serialize_with = "logistically_core::saved::sorted_map")]
    opening: HashMap<PartyId, Money>,
    #[serde(serialize_with = "logistically_core::saved::sorted_map")]
    current: HashMap<PartyId, Totals>,
    statements: Vec<Statement>,
    loans: Vec<Loan>,
    bonds: Vec<Bond>,
    next_loan: u32,
    next_bond: u32,
}

impl Ledger {
    pub fn new(start: GameTime) -> Self {
        Ledger {
            period_start: start,
            ..Default::default()
        }
    }

    pub fn balance(&self, party: PartyId) -> Money {
        self.balances.get(&party).copied().unwrap_or_default()
    }

    /// Money that arrives from outside the simulation: a founder's own savings, a
    /// government's appropriation.
    pub fn deposit(
        &mut self,
        time: GameTime,
        party: PartyId,
        amount: Money,
        category: Category,
    ) -> Result<(), EconomyError> {
        self.transfer(time, None, Some(party), amount, category, None)
    }

    /// Moves `amount` from one party to another. A zero amount records nothing.
    pub fn transfer(
        &mut self,
        time: GameTime,
        from: Option<PartyId>,
        to: Option<PartyId>,
        amount: Money,
        category: Category,
        deal: Option<DealId>,
    ) -> Result<(), EconomyError> {
        if amount < Money::ZERO {
            return Err(EconomyError::NegativeAmount);
        }
        if amount == Money::ZERO || from == to {
            return Ok(());
        }
        if let Some(p) = from {
            *self.balances.entry(p).or_default() -= amount;
            self.current.entry(p).or_default().costs[category as usize] += amount;
        }
        if let Some(p) = to {
            *self.balances.entry(p).or_default() += amount;
            self.current.entry(p).or_default().income[category as usize] += amount;
        }
        self.entries.push(Entry {
            time,
            from,
            to,
            amount,
            category,
            deal,
        });
        Ok(())
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Entries after the first `seen`, for a caller that keeps its own cursor.
    pub fn entries_since(&self, seen: usize) -> &[Entry] {
        &self.entries[seen.min(self.entries.len())..]
    }

    /// The running totals of the period not yet closed.
    pub fn current(&self, party: PartyId) -> Totals {
        self.current.get(&party).cloned().unwrap_or_default()
    }

    pub fn period_start(&self) -> GameTime {
        self.period_start
    }

    /// Closes the running period at `end`: one statement for every party that had cash
    /// or movements, and a fresh period begins.
    pub fn close_period(&mut self, end: GameTime) {
        let mut parties: Vec<PartyId> = self.balances.keys().copied().collect();
        parties.sort();
        for party in parties {
            let totals = self.current.remove(&party).unwrap_or_default();
            let closing = self.balance(party);
            let opening = self.opening.get(&party).copied().unwrap_or_default();
            self.statements.push(Statement {
                party,
                start: self.period_start,
                end,
                opening_cash: opening,
                closing_cash: closing,
                totals,
            });
            self.opening.insert(party, closing);
        }
        self.current.clear();
        self.period_start = end;
    }

    pub fn statements(&self) -> &[Statement] {
        &self.statements
    }

    /// A party's statements, oldest first.
    pub fn statements_for(&self, party: PartyId) -> impl Iterator<Item = &Statement> {
        self.statements.iter().filter(move |s| s.party == party)
    }

    pub fn last_statement(&self, party: PartyId) -> Option<&Statement> {
        self.statements.iter().rev().find(|s| s.party == party)
    }

    /// Lends `principal` now, to be repaid in `months` equal instalments.
    pub fn lend(
        &mut self,
        time: GameTime,
        lender: PartyId,
        borrower: PartyId,
        principal: Money,
        annual_rate: f64,
        months: u32,
        deal: Option<DealId>,
    ) -> Result<LoanId, EconomyError> {
        if months == 0 || principal <= Money::ZERO || !(0.0..1.0).contains(&annual_rate) {
            return Err(EconomyError::BadTerms(
                "a loan needs a positive principal, a term and a sane rate",
            ));
        }
        let r = annual_rate / 12.0;
        let instalment = if r == 0.0 {
            principal.scaled(1.0 / f64::from(months))
        } else {
            principal.scaled(r / (1.0 - (1.0 + r).powi(-(months as i32))))
        };
        self.transfer(
            time,
            Some(lender),
            Some(borrower),
            principal,
            Category::LoanPrincipal,
            deal,
        )?;
        let id = LoanId(self.next_loan);
        self.next_loan += 1;
        self.loans.push(Loan {
            id,
            lender,
            borrower,
            balance: principal,
            annual_rate,
            instalment,
            months_left: months,
            deal,
        });
        Ok(id)
    }

    /// The holder pays `face` to the issuer now; coupons and redemption follow monthly.
    pub fn issue_bond(
        &mut self,
        time: GameTime,
        issuer: PartyId,
        holder: PartyId,
        face: Money,
        annual_coupon: f64,
        months: u32,
        deal: Option<DealId>,
    ) -> Result<BondId, EconomyError> {
        if months == 0 || face <= Money::ZERO || !(0.0..1.0).contains(&annual_coupon) {
            return Err(EconomyError::BadTerms(
                "a bond needs a positive face value, a term and a sane coupon",
            ));
        }
        self.transfer(
            time,
            Some(holder),
            Some(issuer),
            face,
            Category::BondPrincipal,
            deal,
        )?;
        let id = BondId(self.next_bond);
        self.next_bond += 1;
        self.bonds.push(Bond {
            id,
            issuer,
            holder,
            face,
            annual_coupon,
            months_left: months,
            deal,
        });
        Ok(id)
    }

    /// Pays off what is left of a loan now, ahead of its term, with no penalty.
    /// Returns what was paid.
    pub fn repay(&mut self, time: GameTime, id: LoanId) -> Result<Money, EconomyError> {
        let i = self
            .loans
            .iter()
            .position(|l| l.id == id)
            .ok_or(EconomyError::BadTerms("there is no such loan"))?;
        let loan = self.loans.remove(i);
        self.transfer(
            time,
            Some(loan.borrower),
            Some(loan.lender),
            loan.balance,
            Category::LoanPrincipal,
            loan.deal,
        )?;
        Ok(loan.balance)
    }

    /// A borrower that cannot pay is taken over by its creditors: every loan it owes and
    /// every bond it issued is settled out of what it owns, outside the ledger, and no
    /// more is paid on them. Returns the debt so taken over.
    pub fn foreclose(&mut self, borrower: PartyId) -> Money {
        let loans: Money = self.loans.iter().filter(|l| l.borrower == borrower).map(|l| l.balance).sum();
        let bonds: Money = self.bonds.iter().filter(|b| b.issuer == borrower).map(|b| b.face).sum();
        self.loans.retain(|l| l.borrower != borrower);
        self.bonds.retain(|b| b.issuer != borrower);
        loans + bonds
    }

    pub fn loans(&self) -> &[Loan] {
        &self.loans
    }

    pub fn bonds(&self) -> &[Bond] {
        &self.bonds
    }

    /// Pays one month of every loan instalment and bond coupon, and redeems what
    /// matures. Paid loans and redeemed bonds are dropped.
    pub fn service_debt(&mut self, time: GameTime) {
        let mut moves = Vec::new();
        for loan in &mut self.loans {
            let interest = loan.balance.scaled(loan.annual_rate / 12.0);
            let principal = if loan.months_left <= 1 {
                loan.balance
            } else {
                (loan.instalment - interest)
                    .min(loan.balance)
                    .max(Money::ZERO)
            };
            loan.balance -= principal;
            loan.months_left = loan.months_left.saturating_sub(1);
            moves.push((
                loan.borrower,
                loan.lender,
                interest,
                Category::Interest,
                loan.deal,
            ));
            moves.push((
                loan.borrower,
                loan.lender,
                principal,
                Category::LoanPrincipal,
                loan.deal,
            ));
        }
        for bond in &mut self.bonds {
            let coupon = bond.face.scaled(bond.annual_coupon / 12.0);
            moves.push((
                bond.issuer,
                bond.holder,
                coupon,
                Category::Coupon,
                bond.deal,
            ));
            bond.months_left = bond.months_left.saturating_sub(1);
            if bond.months_left == 0 {
                moves.push((
                    bond.issuer,
                    bond.holder,
                    bond.face,
                    Category::BondPrincipal,
                    bond.deal,
                ));
            }
        }
        self.loans
            .retain(|l| l.months_left > 0 && l.balance > Money::ZERO);
        self.bonds.retain(|b| b.months_left > 0);
        for (from, to, amount, category, deal) in moves {
            // Amounts here are never negative, so this cannot fail.
            let _ = self.transfer(time, Some(from), Some(to), amount, category, deal);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: PartyId = PartyId(1);
    const B: PartyId = PartyId(2);

    #[test]
    fn a_transfer_moves_cash_and_is_categorised_on_both_sides() {
        let mut ledger = Ledger::new(GameTime(0));
        ledger
            .deposit(GameTime(0), A, Money::dollars(100.0), Category::Capital)
            .unwrap();
        ledger
            .transfer(
                GameTime(5),
                Some(A),
                Some(B),
                Money::dollars(30.0),
                Category::Freight,
                None,
            )
            .unwrap();
        assert_eq!(ledger.balance(A), Money::dollars(70.0));
        assert_eq!(ledger.balance(B), Money::dollars(30.0));
        assert_eq!(
            ledger.current(A).cost(Category::Freight),
            Money::dollars(30.0)
        );
        assert_eq!(
            ledger.current(B).income(Category::Freight),
            Money::dollars(30.0)
        );
    }

    #[test]
    fn every_category_is_listed_once_in_order() {
        for (i, c) in Category::ALL.iter().enumerate() {
            assert_eq!(*c as usize, i, "{c:?}");
        }
        assert!(Category::Fuel.is_trading());
        assert!(!Category::Aid.is_trading() && !Category::Land.is_trading());
    }

    #[test]
    fn a_negative_transfer_is_refused() {
        let mut ledger = Ledger::new(GameTime(0));
        let refused = ledger.transfer(
            GameTime(0),
            Some(A),
            Some(B),
            Money(-1),
            Category::Sales,
            None,
        );
        assert_eq!(refused, Err(EconomyError::NegativeAmount));
    }

    #[test]
    fn closing_a_period_writes_statements_that_ignore_capital_in_profit() {
        let mut ledger = Ledger::new(GameTime(0));
        ledger
            .deposit(GameTime(0), A, Money::dollars(1000.0), Category::Capital)
            .unwrap();
        ledger
            .deposit(GameTime(1), A, Money::dollars(50.0), Category::Sales)
            .unwrap();
        ledger
            .transfer(
                GameTime(2),
                Some(A),
                None,
                Money::dollars(20.0),
                Category::Operating,
                None,
            )
            .unwrap();
        ledger.close_period(GameTime(10));
        let s = ledger.last_statement(A).unwrap();
        assert_eq!(s.profit(), Money::dollars(30.0));
        assert_eq!(s.opening_cash, Money::ZERO);
        assert_eq!(s.closing_cash, Money::dollars(1030.0));
        ledger.close_period(GameTime(20));
        assert_eq!(
            ledger.last_statement(A).unwrap().opening_cash,
            Money::dollars(1030.0)
        );
    }

    #[test]
    fn a_loan_is_repaid_in_full_with_interest_over_its_term() {
        let mut ledger = Ledger::new(GameTime(0));
        ledger
            .lend(GameTime(0), A, B, Money::dollars(1200.0), 0.06, 12, None)
            .unwrap();
        for m in 0..12 {
            ledger.service_debt(GameTime(m));
        }
        assert!(ledger.loans().is_empty());
        // The lender started with nothing, so what it holds now is the interest: a little
        // over half a year's interest on the whole sum.
        let interest = ledger.balance(A);
        assert!(
            interest > Money::dollars(35.0) && interest < Money::dollars(45.0),
            "{interest:?}"
        );
        assert_eq!(ledger.balance(B), -interest);
    }

    #[test]
    fn a_loan_repaid_early_costs_only_what_is_left_of_it() {
        let mut ledger = Ledger::new(GameTime(0));
        let id = ledger
            .lend(GameTime(0), A, B, Money::dollars(1200.0), 0.06, 12, None)
            .unwrap();
        ledger.service_debt(GameTime(1));
        let left = ledger.loans()[0].balance;
        assert!(left < Money::dollars(1200.0));
        assert_eq!(ledger.repay(GameTime(2), id), Ok(left));
        assert!(ledger.loans().is_empty());
        assert!(ledger.repay(GameTime(3), id).is_err());
    }

    #[test]
    fn a_foreclosed_borrower_pays_no_more_on_its_debts() {
        let mut ledger = Ledger::new(GameTime(0));
        ledger.lend(GameTime(0), A, B, Money::dollars(1200.0), 0.06, 12, None).unwrap();
        ledger.issue_bond(GameTime(0), B, A, Money::dollars(500.0), 0.05, 24, None).unwrap();
        ledger.lend(GameTime(0), B, A, Money::dollars(300.0), 0.06, 12, None).unwrap();
        assert_eq!(ledger.foreclose(B), Money::dollars(1700.0));
        let cash = ledger.balance(B);
        ledger.service_debt(GameTime(1));
        assert!(ledger.balance(B) > cash, "it pays nothing more, and is still paid what it is owed");
        assert_eq!(ledger.loans().len(), 1, "what others owe it stands");
        assert!(ledger.bonds().is_empty());
    }

    #[test]
    fn a_bond_pays_coupons_then_returns_its_face_value() {
        let mut ledger = Ledger::new(GameTime(0));
        ledger
            .issue_bond(GameTime(0), A, B, Money::dollars(10_000.0), 0.06, 24, None)
            .unwrap();
        assert_eq!(ledger.balance(A), Money::dollars(10_000.0));
        for m in 0..24 {
            ledger.service_debt(GameTime(m));
        }
        assert!(ledger.bonds().is_empty());
        assert_eq!(ledger.balance(B), Money::dollars(1_200.0));
    }
}
