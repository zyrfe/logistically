//! The train dynamics: tractive effort against rolling, grade, curve and air
//! resistance, and braking. Cheap closed forms; no per-vehicle forces.
use serde::{Deserialize, Serialize};
use crate::Rules;
use crate::vehicle::{BrakeKind, Brakes, VehicleKind};

/// What a consist can do, summed over its vehicles.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Consist {
    /// Including loads, kg.
    pub mass: f64,
    /// W.
    pub power: f64,
    /// What the cylinders can pull, N.
    pub max_effort: f64,
    /// m/s, the slowest vehicle's limit.
    pub max_speed: f64,
    /// Metres.
    pub length: f64,
    /// Weight on driving wheels, kg, of the locomotives that say what it is.
    pub drivers: f64,
    /// The part of `max_effort` that comes from those locomotives, N.
    pub drivers_effort: f64,
    /// Whether any vehicle says what brakes it has. If none does, the train brakes at
    /// `Rules::braking`.
    pub has_brakes: bool,
    /// Retarding force the crew can get in the course of one stop, N.
    pub stop_brakes: f64,
    /// Retarding force with every brake on the train set, N.
    pub all_brakes: f64,
}

impl Consist {
    /// Sums up vehicles, given in order as (kind, tonnes of load).
    pub fn of<'a>(vehicles: impl IntoIterator<Item = (&'a VehicleKind, f64)>, rules: &Rules) -> Consist {
        let mut c = Consist { max_speed: f64::INFINITY, ..Consist::default() };
        let mut air = 0.0;
        let mut by_hand: Vec<f64> = Vec::new();
        // The run of neighbouring vehicles with air brakes being gathered: their braked
        // weights, and whether there is an engine among them to work them.
        let mut run: Vec<f64> = Vec::new();
        let mut pump = false;
        let mut end_run = |run: &mut Vec<f64>, pump: &mut bool, by_hand: &mut Vec<f64>| {
            if *pump {
                air += run.drain(..).sum::<f64>();
            } else {
                by_hand.append(run);
            }
            *pump = false;
        };
        for (kind, load) in vehicles {
            c.mass += (kind.tare_tonnes + load) * 1000.0;
            c.length += kind.length;
            c.max_speed = c.max_speed.min(kind.max_speed);
            if let Some(t) = kind.traction {
                c.power += t.power_kw * 1000.0;
                c.max_effort += t.max_tractive_effort_kn * 1000.0;
                if let Some(d) = t.drivers_tonnes {
                    c.drivers += d * 1000.0;
                    c.drivers_effort += t.max_tractive_effort_kn * 1000.0;
                }
            }
            c.has_brakes |= kind.brakes.is_some();
            match kind.brakes {
                Some(Brakes { kind: BrakeKind::Air, braked_tonnes }) => {
                    run.push(braked_tonnes);
                    pump |= kind.traction.is_some();
                }
                other => {
                    end_run(&mut run, &mut pump, &mut by_hand);
                    by_hand.extend(other.map(|b| b.braked_tonnes));
                }
            }
        }
        end_run(&mut run, &mut pump, &mut by_hand);
        let force = |tonnes: f64, share: f64| tonnes * 1000.0 * rules.gravity * share;
        by_hand.sort_by(|a, b| b.total_cmp(a));
        let worked: f64 = by_hand.iter().take(rules.hand_brakes_worked).sum();
        let air = force(air, rules.air_brake);
        c.stop_brakes = air + force(worked, rules.hand_brake);
        c.all_brakes = air + force(by_hand.iter().sum(), rules.hand_brake);
        c
    }
}

/// Where the train is, as far as the physics cares.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Track {
    /// Rise over run, averaged over the train's length; positive is uphill.
    pub grade: f64,
    /// Curve resistance as a fraction of weight, averaged over the train.
    pub curve: f64,
    /// m/s: the lowest limit under any part of the train.
    pub speed_limit: f64,
    /// Grip on the rail as a share of what it is dry: the worst under any part of the
    /// train.
    pub adhesion: f64,
    /// Rolling resistance as a multiple of the usual, averaged over the train.
    pub resistance: f64,
}

impl Default for Track {
    fn default() -> Self {
        Self { grade: 0.0, curve: 0.0, speed_limit: 0.0, adhesion: 1.0, resistance: 1.0 }
    }
}

/// What the cylinders can pull at a speed, whatever the rail will take.
pub fn effort(c: &Consist, v: f64) -> f64 {
    if v < 0.5 {
        c.max_effort
    } else {
        c.max_effort.min(c.power / v)
    }
}

/// What the train can pull at a speed on this track: the cylinders' effort, or what the
/// rail will take from the driving wheels if that is less.
pub fn tractive_effort(c: &Consist, t: &Track, v: f64, rules: &Rules) -> f64 {
    let grip = rules.adhesion + (rules.adhesion_sanded - rules.adhesion) * starting(v, rules);
    // Locomotives that do not say what weight they have on their drivers can just use
    // all their effort on a dry rail.
    let unstated = (c.max_effort - c.drivers_effort) * t.adhesion.min(1.0);
    effort(c, v).min(unstated + c.drivers * rules.gravity * grip * t.adhesion)
}

/// How far a train is from being properly under way: one at a stand, none from
/// `Rules::starting_speed`.
fn starting(v: f64, rules: &Rules) -> f64 {
    (1.0 - v / rules.starting_speed).clamp(0.0, 1.0)
}

pub fn resistance(c: &Consist, t: &Track, v: f64, rules: &Rules) -> f64 {
    let rolling = rules.rolling_coefficient * t.resistance
        + rules.starting_extra * starting(v, rules)
        + rules.speed_coefficient * v * v;
    c.mass * rules.gravity * (rolling + t.grade + t.curve) + rules.air_drag * v * v
}

/// Net acceleration under full power, m/s². May be negative.
pub fn acceleration(c: &Consist, t: &Track, v: f64, rules: &Rules) -> f64 {
    if c.mass <= 0.0 {
        return 0.0;
    }
    (tractive_effort(c, t, v, rules) - resistance(c, t, v, rules)) / (c.mass * rules.rotating_mass_factor)
}

/// Whether the train cannot start from rest here at all.
pub fn cannot_start(c: &Consist, t: &Track, rules: &Rules) -> bool {
    tractive_effort(c, t, 0.0, rules) <= resistance(c, t, 0.0, rules)
}

/// Deceleration a driver plans with for a train that says nothing of its brakes: service
/// braking, helped by an upgrade and hindered by a downgrade.
pub fn braking(t: &Track, rules: &Rules) -> f64 {
    (rules.braking + rules.gravity * t.grade).max(rules.braking_floor)
}

/// Deceleration a driver plans with, from the brakes the train has. On a downgrade the
/// crew have set enough of them beforehand to hold the train, if it has enough, and the
/// stop is made with those they can add; the train's own resistance helps.
pub fn train_braking(c: &Consist, t: &Track, rules: &Rules) -> f64 {
    if !c.has_brakes || c.mass <= 0.0 {
        return braking(t, rules);
    }
    let weight = c.mass * rules.gravity;
    let slope = rules.rolling_coefficient * t.resistance + t.grade;
    let holding = (-slope).max(0.0) * weight;
    let force = (c.stop_brakes + holding).min(c.all_brakes);
    let rate = (force / weight + slope) * rules.gravity / rules.rotating_mass_factor;
    rate.max(rules.braking_floor)
}

/// The fastest a train may go on this track: the track's limit, its slowest vehicle's,
/// or what it can stop from within `Rules::stopping_sight`.
pub fn line_speed(c: &Consist, t: &Track, rules: &Rules) -> f64 {
    let safe = (2.0 * train_braking(c, t, rules) * rules.stopping_sight).sqrt();
    t.speed_limit.min(c.max_speed).min(safe)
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
            ..Consist::default()
        }
    }

    #[test]
    fn a_heavy_train_cannot_start_on_a_steep_grade() {
        let rules = Rules::default();
        let flat = Track { speed_limit: 30.0, ..Track::default() };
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
