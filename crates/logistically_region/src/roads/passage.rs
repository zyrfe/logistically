//! What a river lets a wagon do, month by month: whether it can be forded, ferried or
//! neither, and how long that takes.
use crate::roads::Rules;
use crate::waters::{Crossing, WaterKind, Waters};
use serde::{Deserialize, Serialize};

/// How a road gets over a piece of water.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum CrossingKind {
    /// Wagons drive through the bed, or over the ice. Shut when the river is deep or
    /// fast.
    Ford,
    /// A flatboat takes a wagon and its team over, and wagons wait for it. When the river
    /// is low enough, or frozen, they drive over instead.
    Ferry,
    /// Open all year.
    Bridge,
}

/// How one piece of water is passed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Passage {
    pub kind: CrossingKind,
    /// Months, January first, in which nothing can cross.
    pub shut: [bool; 12],
    /// Hours to get over, the wait included, in the months that are open.
    pub hours: [f32; 12],
    /// Months in which a toll is taken.
    pub toll: [bool; 12],
}

/// What a piece of water across the way means for a road.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Obstacle {
    /// A brook that a wagon splashes through at any time of year.
    Nothing,
    Passed(Passage),
    /// The sea, a lake, a gorge or a torrent: no way over.
    Barred,
}

impl Passage {
    pub fn bridge(rules: &Rules) -> Passage {
        Passage {
            kind: CrossingKind::Bridge,
            shut: [false; 12],
            hours: [rules.bridge_hours as f32; 12],
            toll: [false; 12],
        }
    }

    /// What a crossing counts for when a road is being chosen, in hours: the usual time
    /// over it with its toll, and a charge for every month it is shut.
    pub fn laying_hours(&self, rules: &Rules) -> f64 {
        let mut total = 0.0;
        for m in 0..12 {
            total += if self.shut[m] {
                rules.shut_hours
            } else {
                self.hours[m] as f64 + if self.toll[m] { rules.ferry_toll_hours } else { 0.0 }
            };
        }
        total / 12.0
    }
}

/// Decides what stands at a piece of water: a ford where the river is low for enough of
/// the year, else a ferry if that opens it for longer, else a ford for the few months
/// there are, else nothing. A wagon looks for the shallows near by, and a boat for the
/// river as it is. Where there is a ford or a ferry, the ice opens it in the months it
/// bears; ice alone does not make a crossing.
pub fn judge(waters: &dyn Waters, water: &Crossing, rules: &Rules) -> Obstacle {
    if water.kind != WaterKind::River {
        return Obstacle::Barred;
    }
    let (mut brook, mut fords, mut boats) = (true, [false; 12], [false; 12]);
    let shallows = waters.ford_depth(water);
    for m in 0..12 {
        let (width, depth) = (water.width.0[m] as f64, water.depth.0[m] as f64);
        if width <= 0.0 || depth <= 0.0 {
            fords[m] = true;
            continue;
        }
        // The mean depth of a channel with a rounded bed is two thirds of the greatest.
        let speed = water.flow.0[m] as f64 / (width * depth * 2.0 / 3.0);
        brook &= width <= rules.brook_width && depth <= rules.brook_depth && speed <= rules.ford_speed;
        fords[m] = shallows.0[m] as f64 <= rules.ford_depth && width <= rules.ford_width && speed <= rules.ford_speed;
        boats[m] = depth >= rules.ferry_depth && width <= rules.ferry_width && speed <= rules.ferry_speed;
    }
    if brook {
        return Obstacle::Nothing;
    }
    let fordable = fords.iter().filter(|f| **f).count();
    let either = (0..12).filter(|&m| fords[m] || boats[m]).count();
    if either == 0 {
        return Obstacle::Barred;
    }
    let ferry = fordable < rules.ford_months && either > fordable;
    let mut passage = Passage {
        kind: if ferry { CrossingKind::Ferry } else { CrossingKind::Ford },
        shut: [false; 12],
        hours: [0.0; 12],
        toll: [false; 12],
    };
    let ice = waters.ice(water.at);
    for m in 0..12 {
        if ice[m] {
            passage.hours[m] = rules.ice_hours as f32;
        } else if fords[m] {
            passage.hours[m] = rules.ford_hours as f32;
        } else if ferry && boats[m] {
            passage.hours[m] = (rules.ferry_hours + water.width.0[m] as f64 * rules.ferry_hours_a_metre) as f32;
            passage.toll[m] = true;
        } else {
            passage.shut[m] = true;
        }
    }
    Obstacle::Passed(passage)
}
