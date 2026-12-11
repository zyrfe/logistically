//! Every tunable number for the land and the line, in one place. These are first
//! guesses, loosely after nineteenth-century practice; expect them to move.
use crate::earthworks::Formation;

#[derive(Clone, Debug)]
pub struct Rules {
    pub formation: Formation,
    /// The tightest curve that may be laid, in metres.
    pub min_radius: f64,
    /// The steepest grade that may be laid, as rise over run.
    pub max_grade: f64,
    /// Deeper than this needs a tunnel, higher than this a bridge: neither exists yet.
    pub max_cut: f32,
    pub max_fill: f32,
    pub min_length: f64,
    pub max_length: f64,
    /// The most one segment may turn through, in radians.
    pub max_sweep: f64,
    /// Formation must stay this far above the sea.
    pub freeboard: f32,

    /// What one crew moves in an hour, in solid cubic metres.
    pub earth_per_hour: f64,
    /// What one crew lays in an hour on finished formation, in metres.
    pub track_per_hour: f64,
    /// The railhead advances in steps of this many metres.
    pub stride: f64,
    /// Dollars per cubic metre dug or placed.
    pub earth_cost: f64,
    /// Dollars per metre of track laid, rails and sleepers included.
    pub track_cost: f64,
    /// Extra dollars per cubic metre of fill that had to be dug from beside the line
    /// because there was no spoil on hand.
    pub borrow_cost: f64,
    /// Dollars per cubic metre to haul and tip spoil.
    pub tip_cost: f64,
    /// Spoil on hand beyond this stops the digging until some is tipped.
    pub spoil_limit: f64,
    /// A tipped heap spreads this many metres across for each metre up.
    pub tip_run: f32,
    /// The most that one order to tip will place.
    pub tip_load: f64,

    /// The fastest a train may run on straight track, in metres per second.
    pub line_speed: f64,
    /// Sideways acceleration allowed on a curve, in metres per second squared; it sets
    /// the speed limit round a curve of a given radius.
    pub curve_accel: f64,

    pub starting_funds: f64,
    pub starting_crews: u32,
    /// Length of the stretch of open track the company starts with.
    pub starting_track: f64,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            formation: Formation {
                half_width: 5.0,
                cut_run: 1.5,
                fill_run: 2.0,
                max_reach: 70.0,
            },
            min_radius: 150.0,
            max_grade: 0.03,
            max_cut: 30.0,
            max_fill: 25.0,
            min_length: 20.0,
            max_length: 2500.0,
            max_sweep: 2.6,
            freeboard: 1.5,
            earth_per_hour: 65.0,
            track_per_hour: 60.0,
            stride: 10.0,
            earth_cost: 0.30,
            track_cost: 12.0,
            borrow_cost: 0.20,
            tip_cost: 0.15,
            spoil_limit: 40_000.0,
            tip_run: 3.0,
            tip_load: 10_000.0,
            line_speed: 20.0,
            curve_accel: 0.65,
            starting_funds: 500_000.0,
            starting_crews: 2,
            starting_track: 400.0,
        }
    }
}

impl Rules {
    /// The speed limit, in metres per second, on track curved to `radius` metres, or
    /// on straight track if there is none.
    pub fn speed_limit(&self, radius: Option<f64>) -> f64 {
        match radius {
            Some(radius) => (self.curve_accel * radius).sqrt().min(self.line_speed),
            None => self.line_speed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_are_slower_than_straight_track() {
        let rules = Rules::default();
        assert_eq!(rules.speed_limit(None), rules.line_speed);
        assert!(rules.speed_limit(Some(rules.min_radius)) < rules.line_speed);
        assert_eq!(rules.speed_limit(Some(1e6)), rules.line_speed);
    }
}
