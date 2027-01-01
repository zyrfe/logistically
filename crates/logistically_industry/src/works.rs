//! Works: a developed industrial site running recipes at one tier of its kind.
//!
//! A [`Works`] belongs to a [`SiteId`], keeps its inputs and outputs in the shared
//! [`Stocks`] book, and is advanced to a new time with a staffing fraction. Production
//! is continuous: each recipe in the works' mix runs at a steady rate, and the works
//! works out exactly when each input runs dry or each output fills, so one call for a
//! month gives the same result as a thousand calls for the same month.
//!
//! Recipes in one works do not feed each other (validation forbids a commodity being
//! both an input and an output of a tier), so a recipe that stops for want of an input
//! stays stopped until something outside the works refills that stock. That is what
//! keeps the solution exact: within a call the set of running recipes only shrinks,
//! except that a forest cut down to nothing goes on yielding at its regrowth rate.
use std::fmt;

use serde::{Deserialize, Serialize};
use logistically_core::{CommodityId, GameTime, SiteId, StockId, Stocks};

use crate::data::{Cost, IndustryData, RecipeId, WorksKindId};
use crate::deposit::{Deposit, Reserve};
use crate::tuning;

/// Quantities this close to zero (or to a stock's capacity) count as empty (or full).
const QUANTITY_EPSILON: f64 = 1e-9;
/// Rates of change smaller than this are treated as zero when looking for events.
const RATE_EPSILON: f64 = 1e-12;

/// Why a works operation was refused.
#[derive(Clone, PartialEq, Debug)]
pub enum WorksError {
    UnknownKind,
    NoSuchTier(usize),
    /// The tier cannot be built (or upgraded to) before this year.
    NotYetAvailable(i32),
    /// Already at the top tier.
    NoHigherTier,
    /// An extraction works was offered no deposit.
    NeedsDeposit,
    /// A processing works was offered a deposit.
    NoDepositNeeded,
    /// No recipe at this tier works the deposit offered.
    CannotWorkDeposit,
    /// The recipe is not one this works can run now.
    NotRunHere(RecipeId),
    /// Shares must be zero or more and add up to no more than one.
    BadShares,
    /// The new time is earlier than the works' clock.
    TimeWentBackwards,
    /// Staffing must be a number, zero or more.
    BadStaffing,
    /// A stock id is not in the book.
    MissingStock(StockId),
    /// A stock holds a different commodity from the one it is bound to.
    WrongCommodity {
        stock: StockId,
        expected: CommodityId,
    },
    /// The works does not use this commodity.
    NotUsedHere(CommodityId),
}

impl fmt::Display for WorksError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WorksError::UnknownKind => write!(f, "no such kind of works"),
            WorksError::NoSuchTier(t) => write!(f, "no tier {t}"),
            WorksError::NotYetAvailable(y) => write!(f, "not available before {y}"),
            WorksError::NoHigherTier => write!(f, "already at the top tier"),
            WorksError::NeedsDeposit => write!(f, "needs a deposit to work"),
            WorksError::NoDepositNeeded => write!(f, "does not work a deposit"),
            WorksError::CannotWorkDeposit => write!(f, "no recipe at this tier works that deposit"),
            WorksError::NotRunHere(r) => write!(f, "recipe {} is not run here", r.0),
            WorksError::BadShares => {
                write!(f, "shares must be non-negative and sum to at most one")
            }
            WorksError::TimeWentBackwards => write!(f, "time went backwards"),
            WorksError::BadStaffing => write!(f, "staffing must be a non-negative number"),
            WorksError::MissingStock(s) => write!(f, "stock {} is not in the book", s.0),
            WorksError::WrongCommodity { stock, expected } => {
                write!(
                    f,
                    "stock {} does not hold commodity {}",
                    stock.0, expected.0
                )
            }
            WorksError::NotUsedHere(c) => write!(f, "commodity {} is not used here", c.0),
        }
    }
}

impl std::error::Error for WorksError {}

/// A refused [`Works::build`], handing back the deposit that was offered.
#[derive(Clone, PartialEq, Debug)]
pub struct Refused {
    pub reason: WorksError,
    pub deposit: Option<Deposit>,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.reason.fmt(f)
    }
}

impl std::error::Error for Refused {}

/// Why a recipe, or the whole works, is not running.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Stall {
    /// Staffed below [`tuning::MIN_STAFFING_TO_RUN`].
    Understaffed,
    /// Nothing is in the mix.
    NoRecipe,
    /// An input stock is empty.
    Starved {
        recipe: RecipeId,
        commodity: CommodityId,
    },
    /// An output stock is full.
    OutputFull {
        recipe: RecipeId,
        commodity: CommodityId,
    },
    /// The deposit is worked out.
    Depleted { recipe: RecipeId },
    /// The deposit is cut down to nothing and yields only what grows back: running, but
    /// slowly.
    RegrowthLimited { recipe: RecipeId },
    /// There is less water than it could use ([`Works::set_water`]), or none.
    ShortOfWater,
}

/// What held a works back, for counting the time it lost.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum Cause {
    /// Too few hands, or too few to run at all.
    Hands,
    /// Nothing left of this to work with.
    Input(CommodityId),
    /// No room left to put this.
    StoreFull(CommodityId),
    /// Its owners kept it to less than its plant could do, because its customers would
    /// take no more ([`Works::set_orders`]).
    Orders,
    /// The deposit is worked out, or yields only what grows back.
    Deposit,
    /// Some of its plant has been given nothing to make.
    NoRecipe,
    /// It had less water than it could use ([`Works::set_water`]).
    Water,
}

/// Adds time to a cause in a list of them.
pub fn add_lost(list: &mut Vec<(Cause, f64)>, cause: Cause, days: f64) {
    if days <= 0.0 {
        return;
    }
    match list.iter_mut().find(|(c, _)| *c == cause) {
        Some((_, d)) => *d += days,
        None => list.push((cause, days)),
    }
}

/// What happened during one call to [`Works::advance`].
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Report {
    /// Length of the call, in days.
    pub days: f64,
    /// Days during which at least one recipe was running.
    pub working_days: f64,
    /// Days of the whole plant's work done: a works running at half for two days ran one.
    /// This and everything in `lost` add up to `days`.
    pub ran: f64,
    /// Days of the whole plant's work lost, by what held it back.
    pub lost: Vec<(Cause, f64)>,
    /// Runs completed per recipe (fractional).
    pub runs: Vec<(RecipeId, f64)>,
    pub consumed: Vec<(CommodityId, f64)>,
    pub produced: Vec<(CommodityId, f64)>,
    /// Taken out of the deposit, in the deposit's unit.
    pub drawn: f64,
    /// Why recipes in the mix are not running (or are throttled) at the end of the call.
    pub stalls: Vec<Stall>,
    /// Nothing at all is running at the end of the call.
    pub idle: bool,
}

impl Report {
    pub fn produced_of(&self, commodity: CommodityId) -> f64 {
        amount_of(&self.produced, commodity)
    }

    pub fn consumed_of(&self, commodity: CommodityId) -> f64 {
        amount_of(&self.consumed, commodity)
    }
}

fn amount_of(list: &[(CommodityId, f64)], commodity: CommodityId) -> f64 {
    list.iter()
        .filter(|(c, _)| *c == commodity)
        .map(|(_, q)| q)
        .sum()
}

/// One commodity the works handles and the stock it is kept in.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
struct Slot {
    commodity: CommodityId,
    stock: StockId,
    /// The works created this stock (and may resize it on upgrade).
    owned: bool,
}

/// A recipe as this works runs it: amounts per run against slot indices, with the
/// tier's supplies folded into the inputs.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
struct Flow {
    recipe: RecipeId,
    /// Runs per day with full staff and the whole mix.
    full_rate: f64,
    inputs: Vec<(usize, f64)>,
    outputs: Vec<(usize, f64)>,
    /// Deposit used per run; zero for processing.
    draws: f64,
}

/// A developed works.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Works {
    kind: WorksKindId,
    tier: usize,
    site: SiteId,
    slots: Vec<Slot>,
    flows: Vec<Flow>,
    /// Share of capacity given to each flow; sums to at most one.
    mix: Vec<f64>,
    deposit: Option<Deposit>,
    clock: GameTime,
    workers: u32,
    /// How much plant it has, against one works of its tier as first built.
    size: f64,
    /// The share of its plant its owners will run, going by what customers take.
    orders: f64,
    /// The share of its plant there is water for.
    water: f64,
}

impl Works {
    /// Builds a works of `kind` at `tier`, in `year`, with its clock set to `now`.
    /// Extraction works take the deposit they will work; processing works take `None`.
    /// Stocks for every input and output are created in `stocks`, sized to
    /// [`tuning::STOCK_BUFFER_DAYS`] of full-rate flow. The first recipe that can run
    /// is given the whole capacity.
    ///
    /// The money and materials are the caller's business: see
    /// [`crate::WorksKind::build_cost`].
    pub fn build(
        data: &IndustryData,
        kind: WorksKindId,
        tier: usize,
        site: SiteId,
        year: i32,
        now: GameTime,
        deposit: Option<Deposit>,
        stocks: &mut Stocks,
    ) -> Result<Works, Refused> {
        if let Err(reason) = Self::check_build(data, kind, tier, year, deposit.as_ref()) {
            return Err(Refused { reason, deposit });
        }
        let workers = data.works[kind.index()].tiers[tier].workers;
        let mut works = Works {
            kind,
            tier,
            site,
            slots: Vec::new(),
            flows: Vec::new(),
            mix: Vec::new(),
            deposit,
            clock: now,
            workers,
            size: 1.0,
            orders: 1.0,
            water: 1.0,
        };
        works.retool(data, stocks);
        if let Some(first) = works.mix.first_mut() {
            *first = 1.0;
        }
        Ok(works)
    }

    fn check_build(
        data: &IndustryData,
        kind: WorksKindId,
        tier: usize,
        year: i32,
        deposit: Option<&Deposit>,
    ) -> Result<(), WorksError> {
        let k = data.works_kind(kind).ok_or(WorksError::UnknownKind)?;
        let t = k.tiers.get(tier).ok_or(WorksError::NoSuchTier(tier))?;
        if t.year > year {
            return Err(WorksError::NotYetAvailable(t.year));
        }
        let workable = data.deposits_for(kind);
        match deposit {
            None if !workable.is_empty() => return Err(WorksError::NeedsDeposit),
            Some(_) if workable.is_empty() => return Err(WorksError::NoDepositNeeded),
            _ => {}
        }
        let runnable = t.recipes.iter().any(|r| Self::can_run(data, *r, deposit));
        if !runnable {
            return Err(WorksError::CannotWorkDeposit);
        }
        Ok(())
    }

    fn can_run(data: &IndustryData, recipe: RecipeId, deposit: Option<&Deposit>) -> bool {
        match (data.recipes[recipe.index()].extracts, deposit) {
            (Some((kind, _)), Some(d)) => kind == d.kind,
            (None, _) => true,
            (Some(_), None) => false,
        }
    }

    /// Rebuilds the flows for the current tier, adding stocks for new commodities.
    /// Shares are kept for recipes that are still run; others are dropped.
    fn retool(&mut self, data: &IndustryData, stocks: &mut Stocks) {
        let tier = &data.works[self.kind.index()].tiers[self.tier];
        let grade = self.deposit.as_ref().map_or(1.0, |d| d.grade);
        let old: Vec<(RecipeId, f64)> = self
            .flows
            .iter()
            .zip(&self.mix)
            .map(|(f, s)| (f.recipe, *s))
            .collect();

        // Amounts per run, supplies included, before slots are known.
        let mut plans: Vec<(
            RecipeId,
            f64,
            Vec<(CommodityId, f64)>,
            Vec<(CommodityId, f64)>,
            f64,
        )> = Vec::new();
        for &rid in &tier.recipes {
            if !Self::can_run(data, rid, self.deposit.as_ref()) {
                continue;
            }
            let recipe = &data.recipes[rid.index()];
            let mut inputs = recipe.inputs.clone();
            for (c, per_work) in &tier.supplies {
                let amount = per_work * recipe.work;
                match inputs.iter_mut().find(|(i, _)| i == c) {
                    Some((_, q)) => *q += amount,
                    None => inputs.push((*c, amount)),
                }
            }
            let (draws, rate_grade) = match recipe.extracts {
                Some((_, draws)) => (draws, grade),
                None => (0.0, 1.0),
            };
            let full_rate = tier.capacity * self.size / recipe.work * rate_grade;
            plans.push((rid, full_rate, inputs, recipe.outputs.clone(), draws));
        }

        // Stock sizes: the biggest single-recipe daily flow, times the buffer.
        let mut needed: Vec<(CommodityId, f64)> = Vec::new();
        for (_, rate, inputs, outputs, _) in &plans {
            for (c, q) in inputs.iter().chain(outputs) {
                let size = (q * rate * tuning::STOCK_BUFFER_DAYS).max(tuning::MIN_STOCK_CAPACITY);
                match needed.iter_mut().find(|(n, _)| n == c) {
                    Some((_, s)) => *s = s.max(size),
                    None => needed.push((*c, size)),
                }
            }
        }
        for (c, size) in needed {
            match self.slots.iter().find(|s| s.commodity == c) {
                Some(slot) if slot.owned => {
                    let stock = stocks.get_mut(slot.stock);
                    stock.capacity = stock.capacity.max(size);
                }
                Some(_) => {}
                None => {
                    let stock = stocks.add(c, size);
                    self.slots.push(Slot {
                        commodity: c,
                        stock,
                        owned: true,
                    });
                }
            }
        }

        let slot_of = |slots: &[Slot], c: CommodityId| {
            slots.iter().position(|s| s.commodity == c).unwrap_or(0)
        };
        self.flows = plans
            .into_iter()
            .map(|(recipe, full_rate, inputs, outputs, draws)| Flow {
                recipe,
                full_rate,
                inputs: inputs
                    .iter()
                    .map(|(c, q)| (slot_of(&self.slots, *c), *q))
                    .collect(),
                outputs: outputs
                    .iter()
                    .map(|(c, q)| (slot_of(&self.slots, *c), *q))
                    .collect(),
                draws,
            })
            .collect();
        self.mix = self
            .flows
            .iter()
            .map(|f| {
                old.iter()
                    .find(|(r, _)| *r == f.recipe)
                    .map_or(0.0, |(_, s)| *s)
            })
            .collect();
        if self.mix.iter().all(|s| *s <= 0.0)
            && let Some(first) = self.mix.first_mut()
        {
            *first = 1.0;
        }
    }

    pub fn kind(&self) -> WorksKindId {
        self.kind
    }

    pub fn tier(&self) -> usize {
        self.tier
    }

    pub fn site(&self) -> SiteId {
        self.site
    }

    /// How much plant it has, against one works of its tier as first built.
    pub fn size(&self) -> f64 {
        self.size
    }

    /// Adds plant of the same kind, or takes some out of use: rates, hands and the room
    /// for goods follow. Room already built is kept. Production is not advanced: call
    /// [`Works::advance`] up to the present first.
    pub fn resize(&mut self, data: &IndustryData, size: f64, stocks: &mut Stocks) -> Result<(), WorksError> {
        if !(size.is_finite() && size > 0.0) {
            return Err(WorksError::BadShares);
        }
        self.size = size;
        self.workers = Self::workers_for(data, self.kind, self.tier, size);
        self.retool(data, stocks);
        Ok(())
    }

    /// The hands wanted by a works of this kind, tier and size.
    pub fn workers_for(data: &IndustryData, kind: WorksKindId, tier: usize, size: f64) -> u32 {
        (f64::from(data.works[kind.index()].tiers[tier].workers) * size).round() as u32
    }

    /// The share of its plant its owners run from now on, 0 to 1: they do not make what
    /// nobody will take.
    pub fn set_orders(&mut self, share: f64) {
        self.orders = if share.is_finite() { share.clamp(0.0, 1.0) } else { 1.0 };
    }

    pub fn orders(&self) -> f64 {
        self.orders
    }

    /// The share of its plant there is water for from now on, 0 to 1. All of it unless told
    /// otherwise.
    pub fn set_water(&mut self, share: f64) {
        self.water = if share.is_finite() { share.clamp(0.0, 1.0) } else { 1.0 };
    }

    pub fn water(&self) -> f64 {
        self.water
    }

    /// Workers needed for full output at the current tier.
    pub fn workers(&self) -> u32 {
        self.workers
    }

    /// The time production has been worked out to.
    pub fn clock(&self) -> GameTime {
        self.clock
    }

    pub fn deposit(&self) -> Option<&Deposit> {
        self.deposit.as_ref()
    }

    /// Sets what is left in its deposit: see [`Deposit::measure`]. Production is not
    /// advanced: call [`Works::advance`] up to the present first.
    pub fn measure_deposit(&mut self, left: f64) {
        if let Some(deposit) = &mut self.deposit {
            deposit.measure(left);
        }
    }

    /// The stock a commodity is kept in here.
    pub fn stock(&self, commodity: CommodityId) -> Option<StockId> {
        self.slots
            .iter()
            .find(|s| s.commodity == commodity)
            .map(|s| s.stock)
    }

    /// Commodities the current recipes (and supplies) consume, with their stocks.
    pub fn inputs(&self) -> Vec<(CommodityId, StockId)> {
        self.slots_used(|f| &f.inputs)
    }

    /// Commodities the current recipes make, with their stocks.
    pub fn outputs(&self) -> Vec<(CommodityId, StockId)> {
        self.slots_used(|f| &f.outputs)
    }

    fn slots_used(
        &self,
        side: impl Fn(&Flow) -> &Vec<(usize, f64)>,
    ) -> Vec<(CommodityId, StockId)> {
        let mut out = Vec::new();
        for flow in &self.flows {
            for (slot, _) in side(flow) {
                let s = self.slots[*slot];
                if !out.iter().any(|(c, _)| *c == s.commodity) {
                    out.push((s.commodity, s.stock));
                }
            }
        }
        out
    }

    /// The recipes this works can run now, with their shares of capacity.
    pub fn mix(&self) -> Vec<(RecipeId, f64)> {
        self.flows
            .iter()
            .zip(&self.mix)
            .map(|(f, s)| (f.recipe, *s))
            .collect()
    }

    /// Sets the share of capacity each recipe gets. Recipes not named get none.
    pub fn set_mix(&mut self, shares: &[(RecipeId, f64)]) -> Result<(), WorksError> {
        let mut mix = vec![0.0; self.flows.len()];
        for (recipe, share) in shares {
            if !(share.is_finite() && *share >= 0.0) {
                return Err(WorksError::BadShares);
            }
            let at = self
                .flows
                .iter()
                .position(|f| f.recipe == *recipe)
                .ok_or(WorksError::NotRunHere(*recipe))?;
            mix[at] += share;
        }
        if mix.iter().sum::<f64>() > 1.0 + 1e-9 {
            return Err(WorksError::BadShares);
        }
        self.mix = mix;
        Ok(())
    }

    /// Gives the whole capacity to one recipe.
    pub fn run_only(&mut self, recipe: RecipeId) -> Result<(), WorksError> {
        self.set_mix(&[(recipe, 1.0)])
    }

    /// Keeps `commodity` in a different stock from now on (a shared yard, a silo the
    /// handling subsystem owns). The old stock is left in the book as it is.
    pub fn bind_stock(
        &mut self,
        commodity: CommodityId,
        stock: StockId,
        stocks: &Stocks,
    ) -> Result<(), WorksError> {
        if stock.index() >= stocks.len() {
            return Err(WorksError::MissingStock(stock));
        }
        if stocks.get(stock).commodity != commodity {
            return Err(WorksError::WrongCommodity {
                stock,
                expected: commodity,
            });
        }
        let slot = self
            .slots
            .iter_mut()
            .find(|s| s.commodity == commodity)
            .ok_or(WorksError::NotUsedHere(commodity))?;
        slot.stock = stock;
        slot.owned = false;
        Ok(())
    }

    /// Moves to the next tier in `year`, adding stocks for any new commodities, and
    /// returns what the upgrade costs for the caller to charge. It starts again at the
    /// new tier's ordinary size. Production is not advanced: call [`Works::advance`] up to the present first.
    pub fn upgrade(
        &mut self,
        data: &IndustryData,
        year: i32,
        stocks: &mut Stocks,
    ) -> Result<Cost, WorksError> {
        let kind = data.works_kind(self.kind).ok_or(WorksError::UnknownKind)?;
        let next = self.tier + 1;
        let tier = kind.tiers.get(next).ok_or(WorksError::NoHigherTier)?;
        if tier.year > year {
            return Err(WorksError::NotYetAvailable(tier.year));
        }
        if !tier
            .recipes
            .iter()
            .any(|r| Self::can_run(data, *r, self.deposit.as_ref()))
        {
            return Err(WorksError::CannotWorkDeposit);
        }
        let cost = kind
            .upgrade_cost(next)
            .ok_or(WorksError::NoSuchTier(next))?;
        self.tier = next;
        self.size = 1.0;
        self.workers = tier.workers;
        self.retool(data, stocks);
        Ok(cost)
    }

    /// Shuts the works and hands back its deposit, if it had one. Its stocks stay in
    /// the book with whatever is in them.
    pub fn close(self) -> Option<Deposit> {
        self.deposit
    }

    /// Runs production from the works' clock up to `now` with the given fraction of
    /// the tier's workforce present (above one counts as one). Inputs are taken from
    /// and outputs put into `stocks`. The result does not depend on how time is split
    /// between calls, as long as nothing else touches the works' stocks in between.
    pub fn advance(
        &mut self,
        now: GameTime,
        staffing: f64,
        stocks: &mut Stocks,
    ) -> Result<Report, WorksError> {
        if now < self.clock {
            return Err(WorksError::TimeWentBackwards);
        }
        if !(staffing.is_finite() && staffing >= 0.0) {
            return Err(WorksError::BadStaffing);
        }
        for slot in &self.slots {
            if slot.stock.index() >= stocks.len() {
                return Err(WorksError::MissingStock(slot.stock));
            }
            if stocks.get(slot.stock).commodity != slot.commodity {
                return Err(WorksError::WrongCommodity {
                    stock: slot.stock,
                    expected: slot.commodity,
                });
            }
        }
        let staff = if staffing >= tuning::MIN_STAFFING_TO_RUN {
            staffing.min(1.0)
        } else {
            0.0
        };
        let days = (now - self.clock).as_days();
        self.clock = now;

        let mut state = self.state(stocks);
        let base: Vec<f64> = self
            .flows
            .iter()
            .zip(&self.mix)
            .map(|(f, share)| (f.full_rate * share * staff * self.orders).min(f.full_rate * share * self.water))
            .collect();
        let mut runs = vec![0.0; self.flows.len()];
        let mut working_days = 0.0;
        let mut ran = 0.0;
        let mut lost: Vec<(Cause, f64)> = Vec::new();
        let mut remaining = days;

        // Each event either stops a recipe for the rest of the call, throttles the
        // deposit, or fills the deposit back to capacity, so the count is bounded.
        let max_events = 4 * (self.flows.len() + state.qty.len()) + 8;
        for _ in 0..max_events {
            if remaining <= 0.0 {
                break;
            }
            let (rate, throttled) = self.rates(&base, &state);
            let net = self.net(&rate, &state, throttled);

            let mut step = remaining;
            for (node, &n) in net.iter().enumerate() {
                if let Some(t) = time_to_bound(state.qty[node], state.cap[node], n) {
                    step = step.min(t);
                }
            }
            ran += self.count_lost(&rate, staff, &state, step, &mut lost);
            for (node, &n) in net.iter().enumerate() {
                let hits =
                    time_to_bound(state.qty[node], state.cap[node], n).is_some_and(|t| t <= step);
                if hits {
                    state.qty[node] = if n < 0.0 { 0.0 } else { state.cap[node] };
                } else {
                    state.qty[node] = (state.qty[node] + n * step).clamp(0.0, state.cap[node]);
                }
            }
            for (total, r) in runs.iter_mut().zip(&rate) {
                *total += r * step;
            }
            if rate.iter().any(|r| *r > 0.0) {
                working_days += step;
            }
            remaining -= step;
        }

        // Write back.
        for (slot, q) in self.slots.iter().zip(&state.qty) {
            stocks.get_mut(slot.stock).quantity = *q;
        }
        if let (Some(node), Some(deposit)) = (state.deposit, self.deposit.as_mut())
            && let Reserve::Finite { remaining, .. } = &mut deposit.reserve
        {
            *remaining = state.qty[node];
        }

        let mut report = Report {
            days,
            working_days,
            ran,
            lost,
            ..Report::default()
        };
        for (flow, &n) in self.flows.iter().zip(&runs) {
            if n <= 0.0 {
                continue;
            }
            report.runs.push((flow.recipe, n));
            for (slot, q) in &flow.inputs {
                add_to(&mut report.consumed, self.slots[*slot].commodity, q * n);
            }
            for (slot, q) in &flow.outputs {
                add_to(&mut report.produced, self.slots[*slot].commodity, q * n);
            }
            report.drawn += flow.draws * n;
        }
        let (rate, throttled) = self.rates(&base, &state);
        report.idle = rate.iter().all(|r| *r <= 0.0);
        report.stalls = self.stalls(staffing, &state, throttled);
        Ok(report)
    }

    /// Counts a stretch of `step` days at these run rates: returns the days of the whole
    /// plant's work done, and adds what was lost to its causes. For each recipe the first
    /// thing that would have stopped it has the blame.
    fn count_lost(&self, rate: &[f64], staff: f64, state: &State, step: f64, lost: &mut Vec<(Cause, f64)>) -> f64 {
        let mut ran = 0.0;
        let mut given = 0.0;
        for ((flow, &share), &r) in self.flows.iter().zip(&self.mix).zip(rate) {
            if share <= 0.0 || flow.full_rate <= 0.0 {
                continue;
            }
            given += share;
            let whole = share * step;
            let done = r / flow.full_rate * step;
            ran += done;
            if staff <= 0.0 {
                add_lost(lost, Cause::Hands, whole);
                continue;
            }
            let blocked = self.blocked(flow, state).map(|stall| match stall {
                Stall::Starved { commodity, .. } => Cause::Input(commodity),
                Stall::OutputFull { commodity, .. } => Cause::StoreFull(commodity),
                _ => Cause::Deposit,
            });
            if let Some(cause) = blocked {
                add_lost(lost, cause, whole);
                continue;
            }
            let manned = whole * staff;
            let ordered = manned * self.orders;
            add_lost(lost, Cause::Hands, whole - manned);
            add_lost(lost, Cause::Orders, manned - ordered);
            // Half the hands need only half the water.
            let watered = ordered.min(whole * self.water);
            add_lost(lost, Cause::Water, ordered - watered);
            // What rounding leaves over is not a loss.
            if watered - done > 1e-9 * whole {
                add_lost(lost, Cause::Deposit, watered - done);
            }
        }
        add_lost(lost, Cause::NoRecipe, (1.0 - given).max(0.0) * step);
        ran
    }

    fn state(&self, stocks: &Stocks) -> State {
        let mut state = State {
            qty: self
                .slots
                .iter()
                .map(|s| stocks.get(s.stock).quantity)
                .collect(),
            cap: self
                .slots
                .iter()
                .map(|s| stocks.get(s.stock).capacity)
                .collect(),
            inflow: vec![0.0; self.slots.len()],
            deposit: None,
        };
        if let Some(Deposit {
            reserve:
                Reserve::Finite {
                    remaining,
                    capacity,
                    regrowth_per_day,
                },
            ..
        }) = self.deposit
        {
            state.deposit = Some(state.qty.len());
            state.qty.push(remaining);
            state.cap.push(capacity);
            state.inflow.push(regrowth_per_day);
        }
        state
    }

    /// Run rates (runs per day) for each flow in the current state, and whether the
    /// deposit is throttling extraction to its regrowth.
    fn rates(&self, base: &[f64], state: &State) -> (Vec<f64>, bool) {
        let mut rate: Vec<f64> = self
            .flows
            .iter()
            .zip(base)
            .map(|(flow, &b)| {
                if b <= 0.0 || self.blocked(flow, state).is_some() {
                    0.0
                } else {
                    b
                }
            })
            .collect();
        let mut throttled = false;
        if let Some(d) = state.deposit
            && state.qty[d] <= QUANTITY_EPSILON
            && state.inflow[d] > 0.0
        {
            let demand: f64 = self.flows.iter().zip(&rate).map(|(f, r)| f.draws * r).sum();
            if demand > state.inflow[d] {
                let factor = state.inflow[d] / demand;
                for (f, r) in self.flows.iter().zip(rate.iter_mut()) {
                    if f.draws > 0.0 {
                        *r *= factor;
                    }
                }
                throttled = true;
            }
        }
        (rate, throttled)
    }

    /// Why a flow cannot run at all in this state, if it cannot.
    fn blocked(&self, flow: &Flow, state: &State) -> Option<Stall> {
        for (slot, _) in &flow.inputs {
            if state.qty[*slot] <= QUANTITY_EPSILON {
                return Some(Stall::Starved {
                    recipe: flow.recipe,
                    commodity: self.slots[*slot].commodity,
                });
            }
        }
        for (slot, _) in &flow.outputs {
            if state.cap[*slot] - state.qty[*slot] <= QUANTITY_EPSILON {
                return Some(Stall::OutputFull {
                    recipe: flow.recipe,
                    commodity: self.slots[*slot].commodity,
                });
            }
        }
        if flow.draws > 0.0
            && let Some(d) = state.deposit
            && state.qty[d] <= QUANTITY_EPSILON
            && state.inflow[d] <= 0.0
        {
            return Some(Stall::Depleted {
                recipe: flow.recipe,
            });
        }
        None
    }

    /// Net rate of change of every node (stocks, then the deposit) at these run rates.
    fn net(&self, rate: &[f64], state: &State, throttled: bool) -> Vec<f64> {
        let mut net = state.inflow.clone();
        for (flow, &r) in self.flows.iter().zip(rate) {
            if r <= 0.0 {
                continue;
            }
            for (slot, q) in &flow.inputs {
                net[*slot] -= q * r;
            }
            for (slot, q) in &flow.outputs {
                net[*slot] += q * r;
            }
            if let Some(d) = state.deposit {
                net[d] -= flow.draws * r;
            }
        }
        if let Some(d) = state.deposit {
            let full = state.qty[d] >= state.cap[d] - QUANTITY_EPSILON && net[d] > 0.0;
            // Throttled extraction takes exactly the regrowth: the stand stays at zero.
            if full || throttled {
                net[d] = 0.0;
            }
        }
        for n in &mut net {
            if n.abs() < RATE_EPSILON {
                *n = 0.0;
            }
        }
        net
    }

    fn stalls(&self, staffing: f64, state: &State, throttled: bool) -> Vec<Stall> {
        if self.mix.iter().all(|s| *s <= 0.0) {
            return vec![Stall::NoRecipe];
        }
        if staffing < tuning::MIN_STAFFING_TO_RUN {
            return vec![Stall::Understaffed];
        }
        let mut out = Vec::new();
        if self.water < staffing.min(1.0) * self.orders {
            out.push(Stall::ShortOfWater);
        }
        for (flow, share) in self.flows.iter().zip(&self.mix) {
            if *share <= 0.0 {
                continue;
            }
            if let Some(stall) = self.blocked(flow, state) {
                out.push(stall);
            } else if throttled && flow.draws > 0.0 {
                out.push(Stall::RegrowthLimited {
                    recipe: flow.recipe,
                });
            }
        }
        out
    }
}

/// Quantities, limits and outside inflows for the solver. Slots first, then the
/// deposit when it is finite.
struct State {
    qty: Vec<f64>,
    cap: Vec<f64>,
    inflow: Vec<f64>,
    deposit: Option<usize>,
}

/// Days until a node changing at `net` per day reaches zero or its capacity.
fn time_to_bound(qty: f64, cap: f64, net: f64) -> Option<f64> {
    if net < 0.0 {
        Some((qty / -net).max(0.0))
    } else if net > 0.0 {
        Some(((cap - qty) / net).max(0.0))
    } else {
        None
    }
}

fn add_to(list: &mut Vec<(CommodityId, f64)>, commodity: CommodityId, amount: f64) {
    match list.iter_mut().find(|(c, _)| *c == commodity) {
        Some((_, q)) => *q += amount,
        None => list.push((commodity, amount)),
    }
}
