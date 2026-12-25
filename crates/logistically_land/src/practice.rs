//! What engineers and contractors of the time did, in numbers: the ways of carrying a line
//! over, through and along the ground, when each came in and how far each will go, what
//! each takes to build, and what each costs to keep. Every tunable number behind the
//! appraisal of a line is here; what plain earthwork, trestles and tunnels take is in
//! [`crate::rules`], as before.
//!
//! Sources, by the short names used below:
//!
//! - *Wellington*: A. M. Wellington, "The Economic Theory of the Location of Railways", the
//!   edition of 1887. His costs of working suppose a train-mile costs a dollar.
//! - *Foster*: W. C. Foster, "A Treatise on Wooden Trestle Bridges", 1891.
//!
//! Whatever is marked "judgement" is not from either. Prices are dollars of about 1870 and
//! do not follow the years.
use crate::{
    cover::Equipment,
    gangs::ManHours,
    linework::WorkKind,
    materials::Materials,
    structure::Design,
};
use serde::{Deserialize, Serialize};

/// How large a design may be from a year on, until a later entry replaces it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Limit {
    pub year: i32,
    /// Metres from the ground to the formation, and from end to end.
    pub height: f32,
    pub length: f64,
    /// Metres of clear water that one span may cross.
    pub span: f64,
}

/// What something permanent is made of, by the metre, and a metre more for each metre of
/// height.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Quantity {
    pub flat: f64,
    pub per_height: f64,
}

impl Quantity {
    pub fn at(&self, height: f64) -> f64 {
        self.flat + self.per_height * height
    }
}

/// A material worked into place: dollars a unit for it delivered, dollars a unit for the
/// labour and plant, and man-hours a unit with the hand tools of 1870.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Placed {
    pub price: f64,
    pub labour: f64,
    pub man_hours: f64,
}

impl Placed {
    pub fn dollars(&self) -> f64 {
        self.price + self.labour
    }
}

/// What keeping something costs.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Upkeep {
    /// A year, as a share of what it cost to build.
    pub a_year: f64,
    /// Years it lasts before it is renewed, and the share of its first cost that takes.
    /// Nothing to renew if there are none.
    pub lasts: f64,
    pub renewal: f64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Practice {
    /// The experienced crew-day, the owner's unit of time: the work of this many
    /// experienced men in one working day of so many hours, with the hand tools of 1870.
    pub crew_men: f64,
    pub crew_hours: f64,
    /// How many times as much a man gets done as in 1870 by the methods of the year, apart
    /// from whatever outfit his gang has: from each year, at moving earth and rock and
    /// laying track, and at building structures. Between two entries it runs straight from
    /// one to the other. All judgement but the shape: hand methods until steam plant became
    /// common, then tractors and lorries. At the last entry ten men with an outfit that
    /// digs 2.5 times as fast do twenty crew-days a day.
    pub progress: Vec<(i32, f64, f64)>,

    /// How large each design may be, oldest entry first; before the first it cannot be had.
    /// How large a timber trestle may be is in [`crate::Rules`], as before.
    pub masonry: Vec<Limit>,
    pub iron: Vec<Limit>,
    pub steel: Vec<Limit>,
    pub concrete: Vec<Limit>,

    /// Cubic metres of masonry in a metre of single-track viaduct, arches and piers.
    /// Judgement, after the bulk of stone viaducts of the 1840s and 50s.
    pub viaduct_stone: Quantity,
    /// The same in reinforced concrete. Judgement.
    pub viaduct_concrete: Quantity,
    /// Tonnes of iron in a metre of bridge or viaduct on iron piers, and cubic metres of
    /// masonry under it. The masonry is Wellington's for the Cincinnati Southern, 1.6 cubic
    /// yards a foot; the iron is judgement.
    pub bridge_iron: Quantity,
    pub bridge_steel: Quantity,
    pub bridge_footings: f64,

    /// Squared masonry in cubic metres; walling and pitching laid dry; concrete; iron and
    /// steel in tonnes, bought as shapes and riveted up; timber framed into culverts and
    /// sheds in cubic metres (trestles have their own rates). Judgement.
    pub ashlar: Placed,
    pub rubble: Placed,
    pub mixed: Placed,
    pub wrought: Placed,
    pub rolled: Placed,
    pub framed: Placed,

    /// Masonry in one tunnel portal with its wing walls, in cubic metres. Judgement.
    pub portal_stone: f64,
    /// Where a tunnel is in earth and not in rock, what each metre takes beyond the
    /// ordinary price, which supposes rock: masonry in cubic metres, and man-hours and
    /// dollars of timbering. Judgement.
    pub soft_stone: f64,
    pub soft_hours: f64,
    pub soft_dollars: f64,
    /// A working shaft: square metres of rock taken out, and dollars and man-hours for each
    /// metre of depth. Judgement.
    pub shaft_area: f64,
    pub shaft_dollars: f64,
    pub shaft_hours: f64,
    /// A tunnel this long in metres is worth offering with shafts, one to each so many
    /// metres, up to so many, if it is no deeper than so many metres. Judgement.
    pub shafts_from: f64,
    pub shaft_every: f64,
    pub shafts_most: u8,
    pub shaft_deepest: f32,
    /// How the man-hours of driving a tunnel divide: drilling, and mucking out. The rest is
    /// timbering, lining and carrying. Judgement.
    pub bore_drilling: f64,
    pub bore_mucking: f64,

    /// A bank higher than this in metres, over at least this many metres of line, is weighed
    /// against a bridge; a cutting deeper than the next against a tunnel. Judgement, near
    /// where the cheaper changes over.
    pub weigh_bank: f32,
    pub weigh_cutting: f32,
    pub weigh_length: f64,

    /// A stream no wider than this in metres goes through a culvert; anything wider is
    /// bridged. Judgement.
    pub culvert_widest: f64,
    /// Where nobody has said where the streams are: a hollow this many metres lower than
    /// the ground to each side within so many metres is taken to carry water when it rains,
    /// and is given a culvert so many metres wide. Judgement.
    pub gully_depth: f32,
    pub gully_reach: f64,
    pub gully_width: f64,
    /// Cubic metres of timber, and of masonry, in each metre of barrel for each metre of
    /// width. Wellington allows wooden boxes on a new line, to be replaced as they rot.
    pub box_timber: f64,
    pub box_stone: f64,
    /// Piers and bents are founded in water no deeper than this many metres; where it is
    /// deeper one span must cross it all. And the widest that timber will span. Judgement.
    pub pier_depth: f32,
    pub timber_span: f64,
    /// Least metres that should be left between a flood and the deck of a bridge.
    pub flood_clearance: f64,

    /// Ground rising across the line faster than this makes a cutting in earth need
    /// holding, if the face of earth would be higher than so many metres. In wet ground the
    /// height alone is enough. Judgement.
    pub steep_cutting: f64,
    pub weak_face: f32,
    /// Ground falling across the line faster than this must be benched before it is banked
    /// on; faster than the second, and the slope of the bank would never meet it, so that
    /// it needs a wall at the toe. The first is old practice at about one in five.
    pub bench_from: f64,
    pub toe_wall_from: f64,
    /// Metres across for each metre up of a slope laid back in weak ground, and of the face
    /// of a wall. Two and a half to one for wet clay is usual; the wall's batter is one in five.
    pub flat_run: f32,
    pub wall_run: f32,
    /// Cubic metres of walling to a metre of wall, for a height h: the first times h and the
    /// second times h squared, which is a wall about four tenths as thick as it is high.
    pub wall_stone: (f64, f64),
    /// Cubic metres of ground cut into steps for each square metre banked on. Judgement.
    pub bench_depth: f64,

    /// Drains down a wet cutting, both sides: cubic metres of stone in each metre, and of
    /// trench. Judgement.
    pub drain_stone: f64,
    pub drain_trench: f64,
    /// A snow shed: cubic metres of timber and tonnes of iron in each metre. The Central
    /// Pacific's of 1869 are usually put at 65 million feet of timber and 900 tons of iron
    /// in 37 miles, recalled and not looked up.
    pub shed_timber: f64,
    pub shed_iron: f64,
    /// Masonry in a metre of gallery that will stand falling rock. Judgement.
    pub gallery_stone: f64,
    /// Stone tipped on a metre of bank beside a river. Judgement.
    pub riprap_stone: f64,
    pub riprap: Placed,
    /// Timber in a metre of line fenced against drifts. Judgement.
    pub fence_timber: f64,
    /// A rock catch, by the metre: timber in its fence and ground dug for its ditch. A
    /// deflecting wall: stone and earth. A mattress: brushwood, as cubic metres of framed
    /// timber, with the drains above. Judgement.
    pub catch_timber: f64,
    pub catch_ditch: f64,
    pub deflect_stone: f64,
    pub deflect_earth: f64,
    pub mattress_brush: f64,

    /// Keeping each kind of thing. A timber trestle lasts eight years, "perhaps a little too
    /// long", in Foster. The rest is judgement.
    pub keep_timber: Upkeep,
    pub keep_masonry: Upkeep,
    pub keep_iron: Upkeep,
    pub keep_steel: Upkeep,
    pub keep_concrete: Upkeep,
    pub keep_tunnel: Upkeep,
    pub keep_wall: Upkeep,
    pub keep_box: Upkeep,
    pub keep_drain: Upkeep,
    pub keep_shed: Upkeep,
    pub keep_riprap: Upkeep,
    pub keep_fence: Upkeep,
    /// A new bank settles for so many years, and each year this share of its volume has to
    /// be made up; then it costs so many dollars a metre a year, more by the metre of height.
    pub settles: f64,
    pub settling: f64,
    pub keep_bank: Quantity,
    /// The share of a cutting's volume that slips into it in a year and is cleared: in sound
    /// ground, and in ground that needs holding, held and drained; and dollars a metre a
    /// year for its ditches.
    pub slips: f64,
    pub slips_weak: f64,
    pub slips_drained: f64,
    pub keep_ditches: f64,

    /// What the shape of a line costs the trains on it, in dollars a year for one train
    /// each way a day, from Wellington: a kilometre of distance where it alters wages
    /// ($290 a mile); a degree of curvature; and a metre of rise with its fall, on grades
    /// that only make the speed vary, on those run down with steam shut off, on those that
    /// need brakes, and on the last when they are the ruling grade (his classes A, B and C).
    pub train_km: f64,
    pub train_degree: f64,
    pub train_rise: [f64; 4],
    /// The grades at which his classes B and C begin. He goes by the length of the grade as
    /// well; judgement.
    pub rise_classes: [f64; 2],
    /// Resistance on level track as a share of weight (8 lb a ton), and what each degree of
    /// curve adds as a grade: Wellington gives 0.025 to 0.10 per cent.
    pub rolling: f64,
    pub curve_grade: f64,
}

/// Quantities, money and work for a piece of construction.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Bill {
    pub dollars: f64,
    /// Man-hours with the hand tools of 1870.
    pub work: ManHours,
    pub materials: Materials,
}

impl Bill {
    pub fn add(&mut self, other: &Bill) {
        self.dollars += other.dollars;
        self.work.add(&other.work);
        self.materials.add(other.materials);
    }

    pub fn scaled(&self, by: f64) -> Bill {
        Bill { dollars: self.dollars * by, work: self.work.scaled(by), materials: self.materials.scaled(by) }
    }
}

impl Default for Practice {
    fn default() -> Self {
        let limit = |year, height, length, span| Limit { year, height, length, span };
        Self {
            crew_men: 100.0,
            crew_hours: 10.0,
            progress: vec![
                (1885, 1.0, 1.0),
                (1900, 1.3, 1.2),
                (1920, 2.5, 1.6),
                (1940, 12.0, 3.0),
                (1960, 40.0, 6.0),
                (1990, 80.0, 10.0),
            ],
            masonry: vec![limit(0, 50.0, 700.0, 25.0)],
            // Trusses of cast and wrought iron were being built by the 1850s; the highest
            // viaducts and longest spans came after 1870.
            iron: vec![limit(1850, 40.0, 500.0, 75.0), limit(1873, 75.0, 700.0, 125.0), limit(1882, 95.0, 900.0, 155.0)],
            steel: vec![limit(1885, 95.0, 1_200.0, 160.0), limit(1900, 100.0, 2_500.0, 250.0)],
            concrete: vec![limit(1905, 60.0, 800.0, 35.0), limit(1925, 90.0, 1_500.0, 90.0)],
            viaduct_stone: Quantity { flat: 8.0, per_height: 1.2 },
            viaduct_concrete: Quantity { flat: 6.0, per_height: 0.9 },
            bridge_iron: Quantity { flat: 1.0, per_height: 0.03 },
            bridge_steel: Quantity { flat: 0.85, per_height: 0.025 },
            bridge_footings: 4.0,
            ashlar: Placed { price: 5.0, labour: 10.0, man_hours: 20.0 },
            rubble: Placed { price: 3.0, labour: 4.0, man_hours: 10.0 },
            mixed: Placed { price: 6.0, labour: 5.0, man_hours: 12.0 },
            wrought: Placed { price: 110.0, labour: 50.0, man_hours: 60.0 },
            rolled: Placed { price: 75.0, labour: 40.0, man_hours: 50.0 },
            framed: Placed { price: 7.6, labour: 8.0, man_hours: 25.0 },
            portal_stone: 90.0,
            soft_stone: 5.0,
            soft_hours: 150.0,
            soft_dollars: 45.0,
            shaft_area: 8.0,
            shaft_dollars: 75.0,
            shaft_hours: 180.0,
            shafts_from: 400.0,
            shaft_every: 300.0,
            shafts_most: 3,
            shaft_deepest: 90.0,
            bore_drilling: 0.45,
            bore_mucking: 0.30,
            weigh_bank: 8.0,
            weigh_cutting: 12.0,
            weigh_length: 25.0,
            culvert_widest: 4.0,
            gully_depth: 2.0,
            gully_reach: 120.0,
            gully_width: 1.0,
            box_timber: 0.35,
            box_stone: 2.0,
            pier_depth: 6.0,
            timber_span: 25.0,
            flood_clearance: 1.5,
            steep_cutting: 0.30,
            weak_face: 3.0,
            bench_from: 0.20,
            toe_wall_from: 0.42,
            flat_run: 2.5,
            wall_run: 0.2,
            wall_stone: (0.4, 0.25),
            bench_depth: 0.3,
            drain_stone: 0.8,
            drain_trench: 1.6,
            shed_timber: 2.6,
            shed_iron: 0.015,
            gallery_stone: 14.0,
            riprap_stone: 4.0,
            riprap: Placed { price: 2.0, labour: 1.5, man_hours: 4.0 },
            fence_timber: 0.06,
            catch_timber: 0.15,
            catch_ditch: 2.0,
            deflect_stone: 5.0,
            deflect_earth: 12.0,
            mattress_brush: 0.8,
            keep_timber: Upkeep { a_year: 0.03, lasts: 8.0, renewal: 0.85 },
            keep_masonry: Upkeep { a_year: 0.003, lasts: 0.0, renewal: 0.0 },
            keep_iron: Upkeep { a_year: 0.012, lasts: 40.0, renewal: 0.9 },
            keep_steel: Upkeep { a_year: 0.010, lasts: 60.0, renewal: 0.9 },
            keep_concrete: Upkeep { a_year: 0.003, lasts: 0.0, renewal: 0.0 },
            keep_tunnel: Upkeep { a_year: 0.005, lasts: 30.0, renewal: 0.15 },
            keep_wall: Upkeep { a_year: 0.005, lasts: 0.0, renewal: 0.0 },
            keep_box: Upkeep { a_year: 0.02, lasts: 10.0, renewal: 1.5 },
            keep_drain: Upkeep { a_year: 0.04, lasts: 0.0, renewal: 0.0 },
            keep_shed: Upkeep { a_year: 0.04, lasts: 12.0, renewal: 0.85 },
            keep_riprap: Upkeep { a_year: 0.02, lasts: 0.0, renewal: 0.0 },
            keep_fence: Upkeep { a_year: 0.08, lasts: 8.0, renewal: 0.9 },
            settles: 4.0,
            settling: 0.02,
            keep_bank: Quantity { flat: 0.03, per_height: 0.01 },
            slips: 0.001,
            slips_weak: 0.010,
            slips_drained: 0.003,
            keep_ditches: 0.05,
            train_km: 180.0,
            train_degree: 0.433,
            train_rise: [0.92, 2.76, 8.76, 11.48],
            rise_classes: [0.005, 0.010],
            rolling: 0.004,
            curve_grade: 0.0005,
        }
    }
}

impl Practice {
    /// Man-hours to one experienced crew-day.
    pub fn crew_day(&self) -> f64 {
        self.crew_men * self.crew_hours
    }

    /// How many times as much a man does in a year as in 1870: moving ground and laying
    /// track, and building.
    pub fn progress(&self, year: i32) -> (f64, f64) {
        let table = &self.progress;
        let after = table.partition_point(|p| p.0 <= year);
        match (after.checked_sub(1).map(|i| table[i]), table.get(after)) {
            (None, _) => (1.0, 1.0),
            (Some(a), None) => (a.1, a.2),
            (Some(a), Some(b)) => {
                let t = f64::from(year - a.0) / f64::from((b.0 - a.0).max(1));
                (a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t)
            }
        }
    }

    /// What a year's methods and an outfit make of work reckoned with the hand tools of
    /// 1870: the man-hours it then takes. Rock and clearing are left as they are but for the
    /// year: [`crate::cover::Work::toil_with`] has allowed for the outfit.
    pub fn as_worked(&self, work: &ManHours, gear: &Equipment, year: i32) -> ManHours {
        let (ground, building) = self.progress(year);
        let bore = self.bore_drilling / gear.drilling
            + self.bore_mucking / gear.mucking
            + (1.0 - self.bore_drilling - self.bore_mucking) / gear.building;
        ManHours {
            clearing: work.clearing / ground,
            earth: work.earth / gear.earth / ground,
            rock: work.rock / ground,
            tunnels: work.tunnels * bore / ground,
            track: work.track / gear.track / ground,
            trestles: work.trestles / gear.building / building,
            masonry: work.masonry / gear.building / building,
            iron: work.iron / gear.building / building,
            turnouts: work.turnouts / gear.track / ground,
        }
    }

    fn limits(&self, design: Design) -> &[Limit] {
        match design {
            Design::Timber => &[],
            Design::Masonry => &self.masonry,
            Design::Iron => &self.iron,
            Design::Steel => &self.steel,
            Design::Concrete => &self.concrete,
        }
    }

    /// How large a design may be in a year. None if it was not yet to be had, or for timber:
    /// see [`crate::Rules::bridge_limit`].
    pub fn limit(&self, design: Design, year: i32) -> Option<Limit> {
        self.limits(design).iter().rev().find(|l| l.year <= year).copied()
    }

    /// The first year a design can be had. None if it always could.
    pub fn first_year(&self, design: Design) -> Option<i32> {
        self.limits(design).first().map(|l| l.year).filter(|y| *y > 0)
    }

    pub fn upkeep_of(&self, design: Design) -> Upkeep {
        match design {
            Design::Timber => self.keep_timber,
            Design::Masonry => self.keep_masonry,
            Design::Iron => self.keep_iron,
            Design::Steel => self.keep_steel,
            Design::Concrete => self.keep_concrete,
        }
    }

    pub fn upkeep_of_work(&self, kind: WorkKind) -> Upkeep {
        match kind {
            WorkKind::TimberCulvert => self.keep_box,
            WorkKind::StoneCulvert | WorkKind::LargerWaterway | WorkKind::RockGallery => self.keep_masonry,
            WorkKind::FlatterSlopes | WorkKind::Benching => Upkeep::default(),
            WorkKind::RetainingWall | WorkKind::ToeWall => self.keep_wall,
            WorkKind::Drain => self.keep_drain,
            WorkKind::SnowShed => self.keep_shed,
            WorkKind::Riprap => self.keep_riprap,
            WorkKind::SnowFence | WorkKind::RockCatch => self.keep_fence,
            WorkKind::DeflectingWall => self.keep_riprap,
            WorkKind::Mattress => self.keep_drain,
        }
    }

    /// Masonry, in cubic metres worked into place.
    pub fn in_stone(&self, how: &Placed, volume: f64) -> Bill {
        Bill {
            dollars: volume * how.dollars(),
            work: ManHours { masonry: volume * how.man_hours, ..ManHours::default() },
            materials: Materials { stone: volume, ..Materials::default() },
        }
    }

    /// Iron or steel, in tonnes put up.
    pub fn in_iron(&self, how: &Placed, tonnes: f64) -> Bill {
        Bill {
            dollars: tonnes * how.dollars(),
            work: ManHours { iron: tonnes * how.man_hours, ..ManHours::default() },
            materials: Materials { iron: tonnes, ..Materials::default() },
        }
    }

    /// Timber framed and put up, in cubic metres, other than in a trestle.
    pub fn in_timber(&self, volume: f64) -> Bill {
        Bill {
            dollars: volume * self.framed.dollars(),
            work: ManHours { trestles: volume * self.framed.man_hours, ..ManHours::default() },
            materials: Materials { timber: volume, ..Materials::default() },
        }
    }

    /// Dollars of the supplies in a bridge: a cubic metre of its stone, and a tonne of its iron.
    pub fn stone_price(&self, design: Design) -> f64 {
        if design == Design::Concrete { self.mixed.price } else { self.ashlar.price }
    }

    pub fn iron_price(&self, design: Design) -> f64 {
        if design == Design::Steel { self.rolled.price } else { self.wrought.price }
    }

    /// One metre of a bridge or viaduct of mean height `height`, taken as delivered and paid
    /// for, beyond the track on it. None for a timber trestle, whose rates are in
    /// [`crate::Rules`].
    pub fn bridge(&self, design: Design, height: f64) -> Option<Bill> {
        let mut bill;
        match design {
            Design::Timber => return None,
            Design::Masonry => bill = self.in_stone(&self.ashlar, self.viaduct_stone.at(height)),
            Design::Concrete => bill = self.in_stone(&self.mixed, self.viaduct_concrete.at(height)),
            Design::Iron => {
                bill = self.in_iron(&self.wrought, self.bridge_iron.at(height));
                bill.add(&self.in_stone(&self.ashlar, self.bridge_footings));
            }
            Design::Steel => {
                bill = self.in_iron(&self.rolled, self.bridge_steel.at(height));
                bill.add(&self.in_stone(&self.ashlar, self.bridge_footings));
            }
        }
        Some(bill)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ten_men_of_a_later_day_do_twenty_crew_days_in_one() {
        let practice = Practice::default();
        // Twenty crew-days of digging, for ten men with a machine that digs 2.5 times as fast.
        let work = ManHours { earth: 20.0 * practice.crew_day(), ..ManHours::default() };
        let gear = Equipment { earth: 2.5, ..Equipment::BASIC };
        let days = |year: i32, men: f64| practice.as_worked(&work, &gear, year).total() / (men * practice.crew_hours);
        assert!((days(1990, 10.0) - 1.0).abs() < 1e-9);
        // The same work took ten men with the same outfit eighty days in 1870.
        assert!((days(1870, 10.0) - 80.0).abs() < 1e-9);
    }

    #[test]
    fn a_design_has_no_limits_before_it_exists_and_wider_ones_later() {
        let practice = Practice::default();
        assert!(practice.limit(Design::Steel, 1870).is_none());
        assert!(practice.limit(Design::Concrete, 1900).is_none());
        let (then, later) = (practice.limit(Design::Iron, 1870).unwrap(), practice.limit(Design::Iron, 1883).unwrap());
        assert!(later.height > then.height && later.span > then.span);
    }

    #[test]
    fn wages_are_a_part_of_what_putting_things_in_place_costs() {
        let p = Practice::default();
        for placed in [p.ashlar, p.rubble, p.mixed, p.wrought, p.rolled, p.framed, p.riprap] {
            assert!(placed.man_hours * 0.15 < placed.labour, "{placed:?}");
        }
    }
}
