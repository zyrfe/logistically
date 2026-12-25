//! What a piece of construction takes: earth, labour, supplies and money. The same count
//! is kept while the work is done and while an estimate works it out on a sketch, so the
//! two can be laid side by side.
use crate::{cover::Work, gangs::ManHours, materials::Materials};
use logistically_core::Money;

/// Dollars, by what they are for.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Costs {
    /// Felling, grubbing and breaking up what stands on the ground.
    pub clearing: Money,
    /// Digging earth, and placing fill wherever it comes from.
    pub earth: Money,
    /// Digging rock out of cuttings.
    pub rock: Money,
    /// Digging fill from beside the line, on top of placing it.
    pub fill_brought: Money,
    pub track: Money,
    /// Trestles and tunnels.
    pub structures: Money,
    pub turnouts: Money,
    /// Pay beyond an ordinary day's: lamps, late shifts, time lost to weather, and what a
    /// contract gang costs over the company's own.
    pub premiums: Money,
    /// Feeding gangs on days they could do nothing.
    pub board: Money,
}

impl Costs {
    fn parts(&self) -> [Money; 9] {
        let c = self;
        [c.clearing, c.earth, c.rock, c.fill_brought, c.track, c.structures, c.turnouts, c.premiums, c.board]
    }

    pub fn total(&self) -> Money {
        self.parts().into_iter().sum()
    }

    pub fn add(&mut self, other: &Costs) {
        self.clearing += other.clearing;
        self.earth += other.earth;
        self.rock += other.rock;
        self.fill_brought += other.fill_brought;
        self.track += other.track;
        self.structures += other.structures;
        self.turnouts += other.turnouts;
        self.premiums += other.premiums;
        self.board += other.board;
    }
}

/// Everything one or more pieces of line have taken, or would take. Volumes are solid
/// cubic metres.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Tally {
    /// Cut, parted into earth and rock. With bare crews it is all counted as earth.
    pub earth: f64,
    pub rock: f64,
    /// Rock bored out of tunnels.
    pub bored: f64,
    /// Fill placed; and how much of it was the project's own spoil, and how much was dug
    /// from beside the line for want of any. The rest was other spoil on hand. Track
    /// ordered without a project has none of its own.
    pub fill: f64,
    pub fill_own: f64,
    pub fill_brought: f64,
    /// Trees and rocks cleared.
    pub clearing: Work,
    /// Kilograms of blasting powder, for clearing and for cuttings.
    pub powder: f64,
    pub materials: Materials,
    pub turnouts: u32,
    /// Man-hours of work done, as with the tools it was done with, by day and in fair
    /// weather. None are counted for bare crews.
    pub hours: ManHours,
    pub costs: Costs,
}

impl Tally {
    /// Fill met by spoil that was on hand already, from other work.
    pub fn fill_on_hand(&self) -> f64 {
        (self.fill - self.fill_own - self.fill_brought).max(0.0)
    }

    /// Spoil it yields and does not use itself.
    pub fn spoil_left(&self) -> f64 {
        (self.earth + self.rock + self.bored - self.fill_own).max(0.0)
    }

    pub fn add(&mut self, other: &Tally) {
        self.earth += other.earth;
        self.rock += other.rock;
        self.bored += other.bored;
        self.fill += other.fill;
        self.fill_own += other.fill_own;
        self.fill_brought += other.fill_brought;
        self.clearing.add(&other.clearing);
        self.powder += other.powder;
        self.materials.add(other.materials);
        self.turnouts += other.turnouts;
        self.hours.add(&other.hours);
        self.costs.add(&other.costs);
    }
}
