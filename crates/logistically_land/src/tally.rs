//! What a piece of construction takes: earth, labour, supplies and money. The same count
//! is kept while the work is done and while an estimate works it out on a sketch, so the
//! two can be laid side by side.
use serde::{Deserialize, Serialize};
use crate::{cover::Work, gangs::ManHours, materials::Materials};
use logistically_core::Money;

/// Dollars, by what they are for.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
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
    /// Bridges, viaducts, tunnels and culverts.
    pub structures: Money,
    /// Walls, benches and drains that hold the ground.
    pub shoring: Money,
    /// Sheds, galleries, riprap and the like, against snow, rock and water.
    pub protection: Money,
    pub turnouts: Money,
    /// Pay beyond an ordinary day's: lamps, late shifts, time lost to weather, and what a
    /// contract gang costs over the company's own.
    pub premiums: Money,
    /// Feeding gangs on days they could do nothing.
    pub board: Money,
}

impl Costs {
    fn parts(&self) -> [Money; 11] {
        let c = self;
        [
            c.clearing, c.earth, c.rock, c.fill_brought, c.track, c.structures, c.shoring, c.protection, c.turnouts,
            c.premiums, c.board,
        ]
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
        self.shoring += other.shoring;
        self.protection += other.protection;
        self.turnouts += other.turnouts;
        self.premiums += other.premiums;
        self.board += other.board;
    }

    pub fn scaled(&self, by: f64) -> Costs {
        Costs {
            clearing: self.clearing.scaled(by),
            earth: self.earth.scaled(by),
            rock: self.rock.scaled(by),
            fill_brought: self.fill_brought.scaled(by),
            track: self.track.scaled(by),
            structures: self.structures.scaled(by),
            shoring: self.shoring.scaled(by),
            protection: self.protection.scaled(by),
            turnouts: self.turnouts.scaled(by),
            premiums: self.premiums.scaled(by),
            board: self.board.scaled(by),
        }
    }
}

/// Everything one or more pieces of line have taken, or would take. Volumes are solid
/// cubic metres.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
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
    /// Kilograms of blasting powder, for clearing, cuttings and tunnels.
    pub powder: f64,
    pub materials: Materials,
    pub turnouts: u32,
    /// Man-hours of work done, as with the tools it was done with, by day and in fair
    /// weather. None are counted for bare crews.
    pub hours: ManHours,
    /// The same work in the man-hours it would take with the hand tools of 1870, whatever it
    /// was done with: what crew-days are counted in. See [`crate::Practice::crew_day`].
    pub work: ManHours,
    pub costs: Costs,
}

impl Tally {
    /// A share of it, but for what is counted one by one: turnouts, trees and rocks.
    pub fn scaled(&self, by: f64) -> Tally {
        Tally {
            earth: self.earth * by,
            rock: self.rock * by,
            bored: self.bored * by,
            fill: self.fill * by,
            fill_own: self.fill_own * by,
            fill_brought: self.fill_brought * by,
            clearing: self.clearing,
            powder: self.powder * by,
            materials: self.materials.scaled(by),
            turnouts: self.turnouts,
            hours: self.hours.scaled(by),
            work: self.work.scaled(by),
            costs: self.costs.scaled(by),
        }
    }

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
        self.work.add(&other.work);
        self.costs.add(&other.costs);
    }
}
