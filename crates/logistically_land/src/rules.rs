//! Every tunable number for the land and the line, in one place. These are first
//! guesses, loosely after nineteenth-century practice; expect them to move.
use crate::{
    earthworks::Formation,
    materials::Materials,
    structure::{Structure, StructureKind},
};

/// What one metre of a bridge or tunnel takes beyond the track on it.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct StructureRates {
    /// Dollars paid at the railhead: labour, and timber when supplies are taken as
    /// delivered.
    pub dollars: f64,
    pub hours: f64,
    /// Cubic metres of timber.
    pub timber: f64,
    /// Cubic metres of spoil bored out.
    pub bore: f64,
}

#[derive(Clone, Debug)]
pub struct Rules {
    pub formation: Formation,
    /// The tightest curve that may be laid, in metres.
    pub min_radius: f64,
    /// The steepest grade that may be laid, as rise over run.
    pub max_grade: f64,
    /// The deepest cutting and highest embankment that may be dug or raised. The survey
    /// turns deeper cuttings into tunnels and higher banks into trestles before this
    /// (see `tunnel_below` and `trestle_above`), so these only bite if those are raised.
    pub max_cut: f32,
    pub max_fill: f32,
    pub min_length: f64,
    pub max_length: f64,
    /// The most one segment may turn through, in radians.
    pub max_sweep: f64,
    /// Formation must stay this far above the sea.
    pub freeboard: f32,

    /// The most edges one side of a node may have: two makes a plain switch.
    pub edges_per_side: usize,
    /// No piece of a split edge may be shorter than this, in metres: track that would
    /// branch nearer the end of an edge than this leaves from the node there instead.
    pub min_split: f64,
    /// Centrelines of separate tracks closer than this, in metres, foul each other.
    pub clearance: f64,
    /// A branch must draw clear of the track it leaves, and a join must stay clear of
    /// the track it meets until, this many metres from the turnout.
    pub turnout_length: f64,
    /// Dollars for the switch and crossing of one turnout.
    pub turnout_cost: f64,
    /// Crew hours to lay one turnout.
    pub turnout_hours: f64,

    /// What one crew moves in an hour, in solid cubic metres.
    pub earth_per_hour: f64,
    /// What one crew lays in an hour on finished formation, in metres.
    pub track_per_hour: f64,
    /// The railhead advances in steps of this many metres.
    pub stride: f64,
    /// Dollars per cubic metre dug or placed.
    pub earth_cost: f64,
    /// Dollars per metre of track laid, rails and sleepers included. With
    /// `supply_materials` on, the rails and sleepers come by train and only the labour,
    /// [`Rules::track_labour`], is paid here.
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

    /// Where the formation would stand higher than this above the ground, in metres, the
    /// survey puts the line on a timber trestle instead of an embankment. Anything over
    /// water goes on a trestle whatever its height.
    pub trestle_above: f32,
    /// Where the formation would lie deeper than this below the ground, in metres, the
    /// survey puts the line in a tunnel instead of a cutting.
    pub tunnel_below: f32,
    /// Ground between two trestles, or between two tunnels, shorter than this many metres
    /// is decked over or bored through rather than graded.
    pub structure_gap: f64,
    /// A dry stretch that would need a structure but is shorter than this is left to the
    /// earthworks, if it is within `max_cut` or `max_fill`. Water is always bridged.
    pub min_structure: f64,
    /// A trestle over water runs this many metres onto dry ground each side.
    pub water_margin: f64,
    /// The highest trestle, in metres from the ground or bed to the formation. Timber
    /// trestles of 40 m stood in the 1870s; the tallest were near 60 m.
    pub max_trestle_height: f32,
    /// The longest trestle, in metres. Many ran to a few hundred metres.
    pub max_trestle_length: f64,
    /// The longest tunnel, in metres. Hand drilling and black powder made a kilometre a
    /// great work of several years.
    pub max_tunnel_length: f64,
    /// Metres between trestle bents, to match the 10 m `trestle_deck` model. Real bents
    /// stood about 4.5 m apart under a heavier deck.
    pub bent_spacing: f64,
    /// Dollars of labour per metre of trestle, and more per metre of its height. Timber
    /// is priced separately.
    pub trestle_cost: f64,
    pub trestle_cost_per_height: f64,
    /// Crew hours per metre of trestle, and more per metre of its height: a gang put up
    /// about ten metres of a 20 m trestle in a day.
    pub trestle_hours: f64,
    pub trestle_hours_per_height: f64,
    /// Dollars per metre of tunnel, bored and lined, track not included. Single-track rock
    /// tunnels cost roughly $60 to $100 a foot around 1870.
    pub tunnel_cost: f64,
    /// Crew hours per metre of tunnel: about a metre and a half a day from one face.
    pub tunnel_hours: f64,
    /// Square metres of rock taken out per metre of tunnel, all of it spoil. A single-track
    /// bore is about 5 m wide and 6.5 m high.
    pub bore_area: f64,

    /// Whether construction draws on supplies delivered to the railhead. Off, supplies
    /// are taken as delivered and paid for in the costs below, and a job never waits
    /// for them.
    pub supply_materials: bool,
    /// Tonnes of rail per metre of track: two rails of 56 lb/yd (27.8 kg/m each), the
    /// common iron rail of 1870, with fishplates and spikes.
    pub rail_per_metre: f64,
    /// Sleepers per metre of track: 2,640 to the mile, one every two feet. The ties on a
    /// trestle deck count as sleepers.
    pub sleepers_per_metre: f64,
    /// Cubic metres of timber per metre of trestle, and more per metre of its height:
    /// stringers, caps and guard timbers come to about 230 board feet a metre; bents of
    /// 12-inch posts with sway bracing, about 55 board feet a metre for each metre up.
    pub trestle_timber: f64,
    pub trestle_timber_per_height: f64,
    /// What each material costs, in dollars per unit, when it is taken as delivered:
    /// iron rail at about $70 a long ton, a sleeper at about 50 cents, sawn timber at
    /// about $18 a thousand board feet. Only used with `supply_materials` off.
    pub rail_price: f64,
    pub sleeper_price: f64,
    pub timber_price: f64,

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
                abutment_run: 12.0,
            },
            min_radius: 150.0,
            max_grade: 0.03,
            max_cut: 30.0,
            max_fill: 25.0,
            min_length: 20.0,
            max_length: 2500.0,
            max_sweep: 2.6,
            freeboard: 1.5,
            edges_per_side: 2,
            min_split: 5.0,
            clearance: 3.5,
            turnout_length: 200.0,
            turnout_cost: 1800.0,
            turnout_hours: 48.0,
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
            trestle_above: 15.0,
            tunnel_below: 24.0,
            structure_gap: 40.0,
            min_structure: 10.0,
            water_margin: 6.0,
            max_trestle_height: 40.0,
            max_trestle_length: 450.0,
            max_tunnel_length: 1200.0,
            bent_spacing: 10.0,
            trestle_cost: 25.0,
            trestle_cost_per_height: 2.0,
            trestle_hours: 0.5,
            trestle_hours_per_height: 0.08,
            tunnel_cost: 250.0,
            tunnel_hours: 16.0,
            bore_area: 32.0,
            supply_materials: false,
            rail_per_metre: 0.060,
            sleepers_per_metre: 1.64,
            trestle_timber: 0.55,
            trestle_timber_per_height: 0.13,
            rail_price: 69.0,
            sleeper_price: 0.5,
            timber_price: 7.6,
            line_speed: 20.0,
            curve_accel: 0.65,
            starting_funds: 500_000.0,
            starting_crews: 2,
            starting_track: 400.0,
        }
    }
}

impl Rules {
    /// Dollars of labour per metre of track: the track cost less the rails and sleepers.
    pub fn track_labour(&self) -> f64 {
        (self.track_cost - self.rail_per_metre * self.rail_price - self.sleepers_per_metre * self.sleeper_price)
            .max(0.0)
    }

    /// What one metre of track uses, on the ground or on a trestle.
    pub fn track_materials(&self) -> Materials {
        Materials {
            rail: self.rail_per_metre,
            sleepers: self.sleepers_per_metre,
            timber: 0.0,
        }
    }

    /// Dollars per metre of track paid at the railhead: all of it with supplies taken as
    /// delivered, the labour only when they come by train.
    pub fn track_cost_here(&self) -> f64 {
        if self.supply_materials { self.track_labour() } else { self.track_cost }
    }

    /// What one metre of a structure takes, beyond the track on it: dollars paid at the
    /// railhead, crew hours, timber, and spoil bored out.
    pub fn structure_rates(&self, structure: &Structure) -> StructureRates {
        let height = f64::from(structure.mean_height);
        match structure.kind {
            StructureKind::Trestle => {
                let timber = self.trestle_timber + self.trestle_timber_per_height * height;
                let labour = self.trestle_cost + self.trestle_cost_per_height * height;
                StructureRates {
                    dollars: labour + if self.supply_materials { 0.0 } else { timber * self.timber_price },
                    hours: self.trestle_hours + self.trestle_hours_per_height * height,
                    timber,
                    bore: 0.0,
                }
            }
            StructureKind::Tunnel => StructureRates {
                dollars: self.tunnel_cost,
                hours: self.tunnel_hours,
                timber: 0.0,
                bore: self.bore_area,
            },
        }
    }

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
