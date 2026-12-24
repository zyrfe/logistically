//! Every tunable number in the rail simulation, in one place.
//!
//! Physics constants are rough real-world figures for steam-to-diesel era freight and
//! passenger trains; they are meant to be plausible, not exact.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rules {
    /// m/s².
    pub gravity: f64,
    /// Rolling resistance as a fraction of weight (about 1.5 N per kN on steel rails
    /// with plain bearings).
    pub rolling_coefficient: f64,
    /// Air drag on the whole train, N per (m/s)².
    pub air_drag: f64,
    /// Curve resistance as a fraction of weight is this many metres divided by the
    /// curve radius in metres (a simplified Röckl formula).
    pub curve_coefficient: f64,
    /// Extra effective mass for wheels and gears that must be spun up.
    pub rotating_mass_factor: f64,
    /// Service braking deceleration on level track, m/s².
    pub braking: f64,
    /// Braking never plans for less than this, even on a steep downgrade, m/s².
    pub braking_floor: f64,
    /// Below this speed a locomotive is treated as standing, m/s.
    pub standstill: f64,
    /// How far beyond its braking distance a driver looks for the next signal, m.
    pub sighting: f64,
    /// How far short of a standing cut a train stops when told to couple to it, m.
    pub couple_gap: f64,
    /// Ends closer than this along the track can be coupled, m.
    pub couple_reach: f64,
    /// Longest phase of steady running before a train is looked at again, s.
    pub cruise_step: f64,
    /// Largest change of speed in one phase under power, since tractive effort and
    /// resistance change with speed, m/s. (Braking is at a constant rate and needs no
    /// such limit.)
    pub speed_step: f64,
    /// Shortest phase, so a train never schedules itself in a zero-time loop, s.
    pub min_step: f64,
    /// A train held at a signal looks again at least this often, s.
    pub signal_retry: f64,
    /// A train held this long at a signal searches for another route, s.
    pub replan_after: f64,
    /// A stalled train tries again this often, in case it was lightened, s.
    pub stall_retry: f64,
    /// Routing cost of turning a train round, s.
    pub reversal_cost: f64,
    /// Routing cost multiplier for running against the signals on a line that is
    /// signalled only for the other direction.
    pub against_signals_factor: f64,
    /// Routing cost added for an edge that someone else holds, when looking for a way
    /// round a blockage, s.
    pub blocked_cost: f64,
    /// How far short of a switch the railway puts the signals it places itself, m.
    pub junction_signal_inset: f64,
    /// A train held this long has the dispatcher look for a jam it is part of, s.
    pub gridlock_after: f64,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            gravity: 9.81,
            rolling_coefficient: 0.0015,
            air_drag: 8.0,
            curve_coefficient: 0.5,
            rotating_mass_factor: 1.06,
            braking: 0.4,
            braking_floor: 0.1,
            standstill: 0.05,
            sighting: 300.0,
            couple_gap: 1.0,
            couple_reach: 5.0,
            cruise_step: 120.0,
            speed_step: 5.0,
            min_step: 0.05,
            signal_retry: 60.0,
            replan_after: 120.0,
            stall_retry: 600.0,
            reversal_cost: 300.0,
            against_signals_factor: 8.0,
            blocked_cost: 1800.0,
            junction_signal_inset: 15.0,
            gridlock_after: 600.0,
        }
    }
}
