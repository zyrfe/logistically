//! Every tunable number in the rail simulation, in one place.
//!
//! Two sets are kept. [`Rules::default`] is the running the rest of the game was first
//! built on: rough modern figures. [`Rules::period`] is an American railway of about
//! 1870, and says where each figure comes from. The sources quoted most:
//!
//! - *Baldwin 1881*: Baldwin Locomotive Works, Illustrated Catalogue of Locomotives,
//!   class 27 1/2 C, a 4-4-0 with 16 x 24 in cylinders: 42,000 lb on the drivers of
//!   65,000 lb, hauling besides engine and tender 1,000 gross tons on the level, 290 up
//!   40 ft to the mile, 205 up 60 ft and 120 up 100 ft.
//! - *Wellington 1887*: A. M. Wellington, The Economic Theory of the Location of
//!   Railways, by paragraph (par.) or appendix.
//! - *Adams 1879*: C. F. Adams, Notes on Railroad Accidents, ch. XX.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rules {
    /// m/s².
    pub gravity: f64,
    /// Rolling resistance as a fraction of weight. (0.0015 is roller bearings on heavy
    /// steel rail; plain bearings were more than twice that.)
    pub rolling_coefficient: f64,
    /// Extra rolling resistance of a train just starting, as a fraction of weight. It
    /// fades to nothing at `starting_speed`.
    pub starting_extra: f64,
    /// Where a train is properly under way: its journals have an oil film and the driver
    /// shuts off the sand, m/s.
    pub starting_speed: f64,
    /// Resistance that grows with speed and with the weight of the train (oscillation,
    /// flanges, wind along the cars), as a fraction of weight per (m/s)².
    pub speed_coefficient: f64,
    /// Air drag on the whole train whatever its weight, N per (m/s)².
    pub air_drag: f64,
    /// Curve resistance as a fraction of weight is this many metres divided by the
    /// curve radius in metres (a simplified Röckl formula).
    pub curve_coefficient: f64,
    /// Extra effective mass for wheels and gears that must be spun up.
    pub rotating_mass_factor: f64,
    /// The pull a locomotive can put on a dry rail, as a fraction of the weight on its
    /// driving wheels. Only for locomotives that say what that weight is
    /// (`Traction::drivers_tonnes`); others pull their full effort.
    pub adhesion: f64,
    /// The same at a stand, with sand under the wheels. It falls to `adhesion` by
    /// `starting_speed`.
    pub adhesion_sanded: f64,
    /// Service braking deceleration on level track, m/s², of a train none of whose
    /// vehicles say what brakes they have.
    pub braking: f64,
    /// Retarding force of a hand brake over a whole ordinary stop, the time to wind it
    /// on included, as a fraction of the weight its shoes are set for
    /// (`Brakes::braked_tonnes`).
    pub hand_brake: f64,
    /// The same for a brake worked by air from the engine.
    pub air_brake: f64,
    /// Hand brakes the crew can get to and wind on in the course of one stop. (Going
    /// down a grade they have time to set as many more as it takes to hold the train.)
    pub hand_brakes_worked: usize,
    /// Braking never plans for less than this, even on a steep downgrade, m/s².
    pub braking_floor: f64,
    /// No train runs faster than it could stop in this distance, m. This is what makes
    /// a heavy train with few brakes creep down a hill.
    pub stopping_sight: f64,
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
    /// Follow each train closely: end a phase wherever the grade under the train has
    /// changed enough to matter, look out for slower track as far as the phase could
    /// reach, and plan each stop by the steepest fall on the way to it. Without this a
    /// train may run up to `cruise_step` on to a hill or a slower stretch before it is
    /// noticed. Any `EdgeCondition` in force turns it on as well.
    pub close_running: bool,
    /// Largest change in the mean grade and curve resistance under a train in one phase,
    /// when followed closely, as a fraction of weight.
    pub grade_step: f64,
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
            starting_extra: 0.0,
            starting_speed: 2.0,
            speed_coefficient: 0.0,
            air_drag: 8.0,
            curve_coefficient: 0.5,
            rotating_mass_factor: 1.06,
            adhesion: PERIOD_ADHESION,
            adhesion_sanded: PERIOD_ADHESION_SANDED,
            braking: 0.4,
            hand_brake: PERIOD_HAND_BRAKE,
            air_brake: PERIOD_AIR_BRAKE,
            hand_brakes_worked: PERIOD_HAND_BRAKES_WORKED,
            braking_floor: 0.1,
            stopping_sight: f64::INFINITY,
            standstill: 0.05,
            sighting: 300.0,
            couple_gap: 1.0,
            couple_reach: 5.0,
            cruise_step: 120.0,
            speed_step: 5.0,
            close_running: false,
            grade_step: 0.002,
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

/// One quarter: Wellington 1887 par. 530, "working limit of adhesion in ordinary summer
/// weather", for wheels under 10,000 lb. (Baldwin 1881 rated its engines at one fifth,
/// the winter figure: reached here with an `EdgeCondition::adhesion` of 0.8.)
const PERIOD_ADHESION: f64 = 0.25;

/// One third: Wellington 1887 par. 530, "when sand is used".
const PERIOD_ADHESION_SANDED: f64 = 0.33;

/// From Adams 1879: in the Newark trials (England, 1875) trains with the hand brake alone
/// took 1,120 yards to stop from 47 mph, five times as far as with continuous brakes.
/// That is 0.022 of the train's weight, of which about 0.007 was its own resistance; the
/// 0.015 left came from a tender and brake vans taken as a fifth to a quarter of the
/// train, so 0.07 of what they weighed. The share is an estimate, not in the source.
const PERIOD_HAND_BRAKE: f64 = 0.07;

/// About half of what Wellington 1887 (par. 614) gives for the most a power brake did
/// over a whole stop, lost time included: one eighth to one ninth of the load on the
/// braked wheels. Half, because an ordinary stop is not made with everything on.
const PERIOD_AIR_BRAKE: f64 = 0.07;

/// The fireman on the tender's brake and two brakemen on two cars each: a judgement from
/// the usual freight crew, not a recorded figure.
const PERIOD_HAND_BRAKES_WORKED: usize = 5;

impl Rules {
    /// Running true to an American railway of about 1870. The stock must say what it has
    /// in the way of driving weight and brakes for all of this to tell.
    pub fn period() -> Self {
        Self {
            // 8 lb per gross ton. D. K. Clark's formula for a whole train is
            // 8 + V²/171 lb per gross ton, V in mph; Baldwin 1881's loads for the level
            // and for 40 and 100 ft to the mile agree with each other at 8.3 lb. Good
            // cars in summer did better (Wellington 1887 par. 623: 4 lb per short ton,
            // rising to 6 to 8 in winter, in wind or in bad order).
            rolling_coefficient: 0.0036,
            // Wellington 1887 App. A: a car takes at least 18 lb per short ton (0.009) at
            // the instant of starting, but only for an instant, and then 2 lb per ton
            // more than usual for the first few car-lengths. Slack in link couplings
            // starts the cars one after another, so the train as a whole never meets
            // the first figure: twice the second is taken.
            starting_extra: 0.002,
            // The other part of Clark's formula: 1/171 lb per gross ton per mph².
            speed_coefficient: 1.3e-5,
            // Clark's formula is for the whole train, engine and wind included.
            air_drag: 0.0,
            // 0.8 lb per short ton per degree of curve, the middle of the 0.6 to 1.0
            // Wellington 1887 gives as the usual allowance (par. 875 and after). A one
            // degree curve has a radius of 1,746 m.
            curve_coefficient: 0.7,
            // Not a brake at all: what a driver gets by reversing the engine when the
            // train has none to spare. A guess.
            braking_floor: 0.03,
            // A guess, chosen so that it does not slow trains of up to about 30 loaded
            // cars on the level.
            stopping_sight: 600.0,
            speed_step: 1.0,
            close_running: true,
            ..Self::default()
        }
    }
}
