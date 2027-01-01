//! Deposits: natural resources in the ground or on the land, before and apart from any
//! works on them.
//!
//! Nothing is pre-built in the wilderness. A deposit is found by prospecting, claimed by
//! a party, and only then developed: [`crate::Works::build`] takes the deposit into the
//! works that exploits it, and [`crate::Works::close`] gives back what is left. A
//! deposit has a size (what is left to take, in the kind's own unit), a grade (how much
//! a worker-day yields, relative to an average deposit of the kind) and, for forests, a
//! rate at which it grows back once cut over. Land and water are inexhaustible.
use std::fmt;

use serde::{Deserialize, Serialize};
use logistically_core::{PartyId, Rng, Span};

use crate::data::{DepositKind, DepositKindId};
use crate::tuning;

/// What is left in a deposit.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Reserve {
    Finite {
        remaining: f64,
        /// The full, untouched size; regrowth never goes past it.
        capacity: f64,
        /// Growth per day while below capacity.
        regrowth_per_day: f64,
    },
    Inexhaustible,
}

/// One deposit on the map.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Deposit {
    pub kind: DepositKindId,
    pub reserve: Reserve,
    /// Output multiplier: 1.0 is an ordinary deposit of its kind.
    pub grade: f64,
    pub claimed_by: Option<PartyId>,
}

/// Why a deposit operation was refused.
#[derive(Clone, PartialEq, Debug)]
pub enum DepositError {
    /// Size or grade not a positive number.
    BadNumbers,
    AlreadyClaimed(PartyId),
    BadEffort,
}

impl fmt::Display for DepositError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DepositError::BadNumbers => write!(f, "size and grade must be positive numbers"),
            DepositError::AlreadyClaimed(p) => write!(f, "already claimed by party {}", p.0),
            DepositError::BadEffort => write!(f, "prospecting effort must be zero or more days"),
        }
    }
}

impl std::error::Error for DepositError {}

/// What prospecting found: ranges the true values lie within.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Survey {
    /// `None` for an inexhaustible deposit.
    pub remaining: Option<(f64, f64)>,
    pub grade: (f64, f64),
}

impl Deposit {
    /// A deposit of `kind` with a given size and grade. The size is ignored for an
    /// inexhaustible kind.
    pub fn new(kind: &DepositKind, size: f64, grade: f64) -> Result<Deposit, DepositError> {
        if !(size.is_finite() && size > 0.0 && grade.is_finite() && grade > 0.0) {
            return Err(DepositError::BadNumbers);
        }
        let reserve = if kind.inexhaustible {
            Reserve::Inexhaustible
        } else {
            Reserve::Finite {
                remaining: size,
                capacity: size,
                regrowth_per_day: size * kind.regrowth / tuning::DAYS_PER_YEAR,
            }
        };
        Ok(Deposit {
            kind: kind.id,
            reserve,
            grade,
            claimed_by: None,
        })
    }

    /// A deposit of `kind` with size and grade drawn from the kind's ranges.
    pub fn generate(kind: &DepositKind, rng: &mut Rng) -> Deposit {
        let size = rng.range(kind.size.0, kind.size.1).max(kind.size.0);
        let grade = rng.range(kind.grade.0, kind.grade.1).max(kind.grade.0);
        // The kind's ranges were checked positive when loaded.
        Deposit::new(kind, size, grade).unwrap_or(Deposit {
            kind: kind.id,
            reserve: Reserve::Inexhaustible,
            grade: 1.0,
            claimed_by: None,
        })
    }

    /// A deposit whose reserve somebody else keeps count of, such as timber that really
    /// stands in a forest: it does not grow back by itself, and [`Deposit::measure`] says
    /// what is there now.
    pub fn measured(kind: &DepositKind, size: f64, grade: f64) -> Result<Deposit, DepositError> {
        let mut deposit = Deposit::new(kind, size, grade)?;
        if let Reserve::Finite { regrowth_per_day, .. } = &mut deposit.reserve {
            *regrowth_per_day = 0.0;
        }
        Ok(deposit)
    }

    /// Sets what is left to what has been found to be there, more or less than before.
    /// Changes nothing if the deposit is inexhaustible.
    pub fn measure(&mut self, left: f64) {
        if let Reserve::Finite { remaining, capacity, .. } = &mut self.reserve
            && left.is_finite()
        {
            *remaining = left.max(0.0);
            *capacity = capacity.max(*remaining);
        }
    }

    /// What is left; `None` if inexhaustible.
    pub fn remaining(&self) -> Option<f64> {
        match self.reserve {
            Reserve::Finite { remaining, .. } => Some(remaining),
            Reserve::Inexhaustible => None,
        }
    }

    pub fn is_exhausted(&self) -> bool {
        matches!(self.reserve, Reserve::Finite { remaining, regrowth_per_day, .. }
            if remaining <= 0.0 && regrowth_per_day <= 0.0)
    }

    pub fn claim(&mut self, party: PartyId) -> Result<(), DepositError> {
        match self.claimed_by {
            Some(other) if other != party => Err(DepositError::AlreadyClaimed(other)),
            _ => {
                self.claimed_by = Some(party);
                Ok(())
            }
        }
    }

    pub fn release(&mut self) {
        self.claimed_by = None;
    }

    /// Lets an unworked deposit grow back for `span` (a cut-over forest left alone).
    pub fn regrow(&mut self, span: Span) {
        if let Reserve::Finite {
            remaining,
            capacity,
            regrowth_per_day,
        } = &mut self.reserve
            && span.0 > 0
        {
            *remaining = (*remaining + *regrowth_per_day * span.as_days()).min(*capacity);
        }
    }

    /// Estimates size and grade after `effort_days` of prospecting. More effort gives
    /// narrower ranges; the true values always lie inside them.
    pub fn prospect(&self, effort_days: f64, rng: &mut Rng) -> Result<Survey, DepositError> {
        if !(effort_days.is_finite() && effort_days >= 0.0) {
            return Err(DepositError::BadEffort);
        }
        let error =
            tuning::PROSPECT_BASE_ERROR / (1.0 + effort_days / tuning::PROSPECT_EFFORT_DAYS).sqrt();
        // The estimate is off by up to `error`, and the reported range is the estimate
        // plus or minus `error`, so it always contains the truth.
        let mut estimate = |truth: f64| {
            let centre = truth * (1.0 + rng.range(-error, error));
            ((centre - truth * error).max(0.0), centre + truth * error)
        };
        let remaining = self.remaining().map(&mut estimate);
        let grade = estimate(self.grade);
        Ok(Survey { remaining, grade })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(regrowth: f64, inexhaustible: bool) -> DepositKind {
        DepositKind {
            id: DepositKindId(0),
            key: "lode".into(),
            name: "Lode".into(),
            unit: "t".into(),
            size: (1000.0, 2000.0),
            grade: (0.5, 1.5),
            regrowth,
            inexhaustible,
            note: String::new(),
            chain: "test".into(),
        }
    }

    #[test]
    fn a_generated_deposit_falls_within_its_kinds_ranges() {
        let k = kind(0.0, false);
        let mut rng = Rng::new(3);
        for _ in 0..50 {
            let d = Deposit::generate(&k, &mut rng);
            let size = d.remaining().unwrap();
            assert!((1000.0..=2000.0).contains(&size));
            assert!((0.5..=1.5).contains(&d.grade));
        }
    }

    #[test]
    fn prospecting_brackets_the_truth_and_narrows_with_effort() {
        let d = Deposit::new(&kind(0.0, false), 1500.0, 1.2).unwrap();
        let mut rng = Rng::new(9);
        let quick = d.prospect(0.0, &mut rng).unwrap();
        let careful = d.prospect(300.0, &mut rng).unwrap();
        for s in [quick, careful] {
            let (lo, hi) = s.remaining.unwrap();
            assert!(lo <= 1500.0 && 1500.0 <= hi);
            assert!(s.grade.0 <= 1.2 && 1.2 <= s.grade.1);
        }
        let width = |s: Survey| s.remaining.unwrap().1 - s.remaining.unwrap().0;
        assert!(width(careful) < width(quick));
        assert_eq!(d.prospect(-1.0, &mut rng), Err(DepositError::BadEffort));
    }

    #[test]
    fn a_claimed_deposit_cannot_be_claimed_by_someone_else() {
        let mut d = Deposit::new(&kind(0.0, false), 1500.0, 1.0).unwrap();
        d.claim(PartyId(1)).unwrap();
        assert_eq!(
            d.claim(PartyId(2)),
            Err(DepositError::AlreadyClaimed(PartyId(1)))
        );
        d.release();
        assert!(d.claim(PartyId(2)).is_ok());
    }

    #[test]
    fn a_cut_forest_grows_back_but_not_past_its_full_stand() {
        let mut d = Deposit::new(&kind(0.1, false), 1000.0, 1.0).unwrap();
        d.reserve = Reserve::Finite {
            remaining: 500.0,
            capacity: 1000.0,
            regrowth_per_day: 100.0 / 365.25,
        };
        d.regrow(Span::days(365));
        let after_a_year = d.remaining().unwrap();
        assert!((after_a_year - 600.0).abs() < 1.0, "{after_a_year}");
        d.regrow(Span::days(365 * 20));
        assert_eq!(d.remaining(), Some(1000.0));
    }

    #[test]
    fn a_measured_deposit_holds_what_it_is_found_to_hold() {
        let mut d = Deposit::measured(&kind(0.1, false), 1000.0, 1.0).unwrap();
        d.measure(400.0);
        d.regrow(Span::days(3650));
        assert_eq!(d.remaining(), Some(400.0));
        d.measure(-5.0);
        assert!(d.is_exhausted());
        d.measure(1200.0);
        assert_eq!(d.remaining(), Some(1200.0));
        assert!(!d.is_exhausted());
    }

    #[test]
    fn land_is_never_used_up() {
        let d = Deposit::new(&kind(0.0, true), 100.0, 1.0).unwrap();
        assert_eq!(d.remaining(), None);
        assert!(!d.is_exhausted());
    }

    #[test]
    fn nonsense_sizes_are_refused() {
        assert_eq!(
            Deposit::new(&kind(0.0, false), -5.0, 1.0),
            Err(DepositError::BadNumbers)
        );
        assert_eq!(
            Deposit::new(&kind(0.0, false), 5.0, f64::NAN),
            Err(DepositError::BadNumbers)
        );
    }
}
