//! Money, held exactly.
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    iter::Sum,
    ops::{Add, AddAssign, Neg, Sub, SubAssign},
};

/// An amount in cents. Negative is a debt or a cost.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Default, Serialize, Deserialize)]
pub struct Money(pub i64);

impl Money {
    pub const ZERO: Money = Money(0);

    pub fn dollars(amount: f64) -> Money {
        Money((amount * 100.0).round() as i64)
    }

    pub fn as_dollars(self) -> f64 {
        self.0 as f64 / 100.0
    }

    /// This amount times a factor, rounded to the cent.
    pub fn scaled(self, factor: f64) -> Money {
        Money((self.0 as f64 * factor).round() as i64)
    }

    /// Dollars and cents, for rates and prices too small for whole dollars: `$1.42`,
    /// `-$0.05`, `$1,234.50`.
    pub fn with_cents(self) -> String {
        let cents = self.0.unsigned_abs();
        let whole = Money::dollars((cents / 100) as f64).to_string();
        format!("{}{whole}.{:02}", if self.0 < 0 { "-" } else { "" }, cents % 100)
    }
}

impl Add for Money {
    type Output = Money;
    fn add(self, rhs: Money) -> Money {
        Money(self.0 + rhs.0)
    }
}

impl AddAssign for Money {
    fn add_assign(&mut self, rhs: Money) {
        self.0 += rhs.0;
    }
}

impl Sub for Money {
    type Output = Money;
    fn sub(self, rhs: Money) -> Money {
        Money(self.0 - rhs.0)
    }
}

impl SubAssign for Money {
    fn sub_assign(&mut self, rhs: Money) {
        self.0 -= rhs.0;
    }
}

impl Neg for Money {
    type Output = Money;
    fn neg(self) -> Money {
        Money(-self.0)
    }
}

impl Sum for Money {
    fn sum<I: Iterator<Item = Money>>(iter: I) -> Money {
        Money(iter.map(|m| m.0).sum())
    }
}

/// Whole dollars with thousands separators: `$1,234,567` or `-$52`.
impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let dollars = (self.0 as f64 / 100.0).round() as i64;
        let digits = dollars.unsigned_abs().to_string();
        let mut out = String::new();
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                out.push(',');
            }
            out.push(c);
        }
        write!(f, "{}${out}", if dollars < 0 { "-" } else { "" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_prints_with_separators() {
        assert_eq!(Money::dollars(1_234_567.4).to_string(), "$1,234,567");
        assert_eq!(Money::dollars(-52.0).to_string(), "-$52");
        assert_eq!(Money::ZERO.to_string(), "$0");
    }

    #[test]
    fn money_prints_with_cents_when_asked() {
        assert_eq!(Money::dollars(1.42).with_cents(), "$1.42");
        assert_eq!(Money::dollars(0.05).with_cents(), "$0.05");
        assert_eq!(Money::dollars(-0.3).with_cents(), "-$0.30");
        assert_eq!(Money::dollars(1234.5).with_cents(), "$1,234.50");
    }
}
