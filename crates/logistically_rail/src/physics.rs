//! The train dynamics: tractive effort against rolling, grade, curve and air
//! resistance, and braking. Cheap closed forms; no per-vehicle forces.
use crate::Rules;

/// What a consist can do, summed over its vehicles.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Consist {
    /// Including loads, kg.
    pub mass: f64,
    /// W.
    pub power: f64,
    /// N.
    pub max_effort: f64,
    /// m/s, the slowest vehicle's limit.
    pub max_speed: f64,
    /// Metres.
    pub length: f64,
}

/// Where the train is, as far as the physics cares.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Track {
    /// Rise over run, averaged over the train's length; positive is uphill.
    pub grade: f64,
    /// Curve resistance as a fraction of weight, averaged over the train.
    pub curve: f64,
    /// m/s: the lowest limit under any part of the train.
    pub speed_limit: f64,
}

pub fn effort(c: &Consist, v: f64) -> f64 {
    if v < 0.5 {
        c.max_effort
    } else {
        c.max_effort.min(c.power / v)
    }
}

pub fn resistance(c: &Consist, t: &Track, v: f64, rules: &Rules) -> f64 {
    c.mass * rules.gravity * (rules.rolling_coefficient + t.grade + t.curve) + rules.air_drag * v * v
}

/// Net acceleration under full power, m/s². May be negative.
pub fn acceleration(c: &Consist, t: &Track, v: f64, rules: &Rules) -> f64 {
    if c.mass <= 0.0 {
        return 0.0;
    }
    (effort(c, v) - resistance(c, t, v, rules)) / (c.mass * rules.rotating_mass_factor)
}

/// Whether the train cannot start from rest here at all.
pub fn cannot_start(c: &Consist, t: &Track, rules: &Rules) -> bool {
    effort(c, 0.0) <= resistance(c, t, 0.0, rules)
}

/// Deceleration a driver plans with: service braking, helped by an upgrade and hindered
/// by a downgrade.
pub fn braking(t: &Track, rules: &Rules) -> f64 {
    (rules.braking + rules.gravity * t.grade).max(rules.braking_floor)
}

pub fn braking_distance(v: f64, b: f64) -> f64 {
    v * v / (2.0 * b)
}

/// Time to cover `s` metres from speed `v` at constant acceleration `a`, or infinity if
/// the train stops first.
pub fn time_to_cover(s: f64, v: f64, a: f64) -> f64 {
    if s <= 0.0 {
        return 0.0;
    }
    if a.abs() < 1e-9 {
        return if v > 1e-9 { s / v } else { f64::INFINITY };
    }
    let disc = v * v + 2.0 * a * s;
    if disc < 0.0 {
        return f64::INFINITY;
    }
    (-v + disc.sqrt()) / a
}

#[cfg(test)]
mod tests {
    use super::*;

    fn freight() -> Consist {
        Consist {
            mass: 1_000_000.0,
            power: 1_500_000.0,
            max_effort: 250_000.0,
            max_speed: 25.0,
            length: 400.0,
        }
    }

    #[test]
    fn a_heavy_train_cannot_start_on_a_steep_grade() {
        let rules = Rules::default();
        let flat = Track { grade: 0.0, curve: 0.0, speed_limit: 30.0 };
        let steep = Track { grade: 0.04, ..flat };
        assert!(!cannot_start(&freight(), &flat, &rules));
        assert!(cannot_start(&freight(), &steep, &rules));
    }

    #[test]
    fn time_to_cover_matches_constant_acceleration() {
        let t = time_to_cover(100.0, 0.0, 2.0);
        assert!((t - 10.0).abs() < 1e-9);
        assert!(time_to_cover(100.0, 10.0, -1.0).is_infinite());
    }
}
