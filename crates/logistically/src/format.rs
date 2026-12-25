//! Figures as the player reads them, written the same way everywhere.
use logistically_core::{Calendar, GameTime, Money};

pub use crate::tool::thousands as count;

/// A sum in whole dollars: "$1,234", "-$52".
pub fn money(dollars: f64) -> String {
    Money::dollars(dollars).to_string()
}

/// A sum in a column of figures, with a dash where there is nothing.
pub fn sum(amount: Money) -> String {
    if amount == Money::ZERO { "-".into() } else { amount.to_string() }
}

/// "3 Aug 1870".
pub fn day(calendar: &Calendar, at: GameTime) -> String {
    calendar.date(at).to_string()
}

/// "1.2 km", "340 m", "120 km".
pub fn distance(metres: f64) -> String {
    if metres < 1000.0 {
        format!("{metres:.0} m")
    } else if metres < 100_000.0 {
        format!("{:.1} km", metres / 1000.0)
    } else {
        format!("{} km", count(metres / 1000.0))
    }
}

/// A quantity with its unit: "1,240 t", "3.5 t".
pub fn quantity(quantity: f64, unit: &str) -> String {
    // Letters are light.
    if unit.trim() == "t" && quantity > 0.0 && quantity < 0.95 {
        return format!("{} kg", count((quantity * 1000.0).max(1.0)));
    }
    if quantity.abs() < 10.0 && (quantity - quantity.round()).abs() > 0.05 {
        format!("{quantity:.1}{unit}")
    } else {
        format!("{}{unit}", count(quantity))
    }
}

/// Whether there is enough of it to be told of: the simulation carries parts of a person,
/// and "0 passengers" is no load.
pub fn worth_telling(much: f64, unit: &str) -> bool {
    much > 0.0 && (unit.trim() != "passengers" || much >= 0.5)
}

/// What of what: "18 m3 logs", "51 passengers".
pub fn load(much: f64, unit: &str, name: &str) -> String {
    // Nobody travels in part.
    let much = if unit.trim() == "passengers" { much.round() } else { much };
    let (figure, name) = (quantity(much, unit), name.to_lowercase());
    if unit.trim() != name {
        return format!("{figure} {name}");
    }
    if figure.starts_with("1 ") { figure.trim_end_matches('s').into() } else { figure }
}

/// "72%".
pub fn share(share: f64) -> String {
    format!("{:.0}%", share * 100.0)
}

/// "+12", "-3", "0".
pub fn change(by: f64) -> String {
    if by.round() > 0.0 { format!("+{}", count(by)) } else { count(by) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_are_written_one_way() {
        assert_eq!((money(1234.4).as_str(), sum(Money::ZERO).as_str()), ("$1,234", "-"));
        assert_eq!((distance(340.0), distance(1_240.0), distance(1_048_000.0)), ("340 m".into(), "1.2 km".into(), "1,048 km".into()));
        assert_eq!((quantity(3.52, " t"), quantity(4.0, " t"), quantity(1240.0, " t")), ("3.5 t".into(), "4 t".into(), "1,240 t".into()));
        assert_eq!((change(12.0), change(-3.0), change(0.2)), ("+12".into(), "-3".into(), "0".into()));
        assert_eq!(share(0.724), "72%");
        assert_eq!((load(18.0, " m3", "Logs"), load(51.0, " passengers", "Passengers")), ("18 m3 logs".into(), "51 passengers".into()));
        assert_eq!((quantity(0.02, " t"), quantity(2.3, " t"), quantity(0.0, " t")), ("20 kg".into(), "2.3 t".into(), "0 t".into()));
        assert!(!worth_telling(0.3, " passengers") && worth_telling(0.6, " passengers") && worth_telling(0.02, " t"));
        assert_eq!(load(1.0, " passengers", "Passengers"), "1 passenger");
        assert_eq!((load(3.3, " passengers", "Passengers"), load(0.02, " t", "Mail")), ("3 passengers".into(), "20 kg mail".into()));
    }
}
