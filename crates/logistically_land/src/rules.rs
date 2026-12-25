//! Every tunable number for the land and the line, in one place. These are first
//! guesses, loosely after nineteenth-century practice; expect them to move.
use crate::{
    cover::{Equipment, Toil},
    earthworks::Formation,
    gangs::{ManHours, WorkPattern},
    materials::Materials,
    practice::{Limit, Practice},
    structure::{Design, Structure, StructureKind},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// What one metre of a bridge or tunnel takes beyond the track on it.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct StructureRates {
    /// Dollars paid at the railhead: labour, and timber when supplies are taken as
    /// delivered.
    pub dollars: f64,
    pub hours: f64,
    /// Cubic metres of timber and of stone, and tonnes of iron.
    pub timber: f64,
    pub stone: f64,
    pub iron: f64,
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
    /// A proposal is surveyed at every this many samples of the ground each way, which is
    /// quick enough to follow the mouse and within a few per cent.
    pub survey_step: i32,
    /// Track planned in a project is surveyed again at every this many: slower, but the
    /// estimate is of just what will be dug. Judgements, both.
    pub plan_survey_step: i32,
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

    /// How far each side of the centreline, in metres, trees are felled for the line even
    /// where no ground is moved: a strip 26 m wide, a little less than the 100 feet that
    /// charters commonly gave. The game has kept trees this far off since before they were
    /// part of the land.
    pub right_of_way: f64,
    /// How far ahead an estimate looks for the end of a project, in days. One that is not
    /// finished by then is priced as if nothing else were to be done first. A judgement.
    pub estimate_days: i64,

    /// The fastest a train may run on straight track, in metres per second.
    pub line_speed: f64,
    /// Sideways acceleration allowed on a curve, in metres per second squared; it sets
    /// the speed limit round a curve of a given radius.
    pub curve_accel: f64,

    pub starting_funds: f64,
    pub starting_crews: u32,
    /// Length of the stretch of open track the company starts with.
    pub starting_track: f64,

    /// The numbers behind the appraisal of a line and the works it chooses between: see
    /// [`crate::practice`]. They come into force with `labour`.
    pub practice: Arc<Practice>,

    /// How construction is worked by gangs of men, by the clock and in the weather. With
    /// none, a crew is a bare unit that works one job every hour of every day at the
    /// crew rates above, whatever the weather. See [`Rules::realistic`].
    pub labour: Option<Labour>,
}

/// What men can do, what they are paid, and what stops them.
///
/// The prices above (`earth_cost`, `track_cost` and the rest) are contract prices: they
/// take in an ordinary day's wages for the work along with teams, carts, tools, powder,
/// ballast, foremen and the contractor's profit. So wages are not charged again. What is
/// charged on top is only what the men are paid beyond the ordinary: premiums for lamps
/// and late shifts, and the hours that rain or snow makes the same work take. The
/// exceptions are clearing trees and rocks, and rock in a cutting, which no contract price
/// takes in: for those the ordinary wages, powder and steel are charged as well.
///
/// Sources: McDaniel, *Excavation: Machinery, Methods and Costs* (1919), which gives
/// Gillette's figures for hand and team work; Camp, *Notes on Track* (1903). The methods
/// in both, for work without steam, are those of the 1870s. Where no source is named the
/// figure is a judgement.
#[derive(Clone, PartialEq, Debug)]
pub struct Labour {
    /// Men in a gang, unless it is hired larger or smaller; and the least and most a gang
    /// may have. Forty men at the hours below move earth as fast as the crew of
    /// `earth_per_hour`.
    pub gang_men: u32,
    pub min_gang_men: u32,
    pub max_gang_men: u32,

    /// Man-hours to dig or to place a solid cubic metre. Earth cut and then banked counts
    /// twice, so this is 1.3 man-hours a cubic metre from cutting to bank. McDaniel's
    /// Brighton Division job, with wheeled scrapers, took 0.7 (68,300 cubic yards in 62
    /// ten-hour days by 24 men and 37 teams with drivers); shovels alone load 1 to 2
    /// cubic yards a man-hour, and with loosening, wheeling and spreading come nearer 2.
    pub earth_man_hours: f64,
    /// Man-hours to clear brush from a metre of the way and trim the formation. Trees and
    /// rocks are counted one by one on top of this: see [`crate::cover::ClearingRules`]. A
    /// judgement: ten men dress about 700 m in ten hours.
    pub clearing_man_hours: f64,
    /// How far ahead of the grading face, in metres, trees are felled and rocks drilled;
    /// and how far ahead trunks are hauled off and rocks blasted. Judgements: far enough
    /// that falling trees and flying rock are clear of the men digging, near enough
    /// that one foreman sees both.
    pub clear_ahead: f64,
    pub haul_ahead: f64,
    /// Man-hours to lay, ballast and line a metre of track. Camp: 56 to 64 labourers lay
    /// a mile in ten hours, which is 0.4 of a man-hour a metre; spreading and tamping
    /// 1.3 cubic metres of ballast a metre is put at 1.1 more.
    pub track_man_hours: f64,
    /// Man-hours to lay a turnout: ten men for four days. A judgement.
    pub turnout_man_hours: f64,
    /// Man-hours per metre of trestle, and more per metre of its height: the crew rates
    /// above for a gang of forty. A 20 m trestle comes to 63 man-hours a thousand board
    /// feet, framed and raised.
    pub trestle_man_hours: f64,
    pub trestle_man_hours_per_height: f64,
    /// Man-hours per metre of tunnel: the crew rate above for a gang of forty, 20 a cubic
    /// metre of rock drilled by hand, blasted, mucked out and lined.
    pub tunnel_man_hours: f64,

    /// Dollars a man-hour: $1.50 for a ten-hour day, the wage in Gillette's tables and
    /// usual for a labourer around 1870.
    pub wage: f64,
    /// Output by lamplight, as a share of output by day, and the extra paid for it, oil
    /// included, as a share of the wage. Judgements.
    pub lamp_output: f64,
    pub lamp_premium: f64,
    /// Extra paid on a second and a third shift, as shares of the wage. Judgements.
    pub second_shift_premium: f64,
    pub third_shift_premium: f64,
    /// Dollars a man for each working day on which his gang did nothing. Men paid by the
    /// hour get nothing when idle, but must be fed or they leave: board at $3.50 a week.
    pub board: f64,
    /// Dollars a man to bring a new gang to the work with its tools. A judgement.
    pub hire_cost: f64,
    /// What a contract gang is paid over the company's own for each man-hour it works, as
    /// a share of the wage: its contractor's profit. A judgement.
    pub contract_premium: f64,
    /// The outfits a gang can have. The first is what every gang comes with. The others
    /// are provisional: see [`Outfit`].
    pub outfits: Arc<[Outfit]>,

    /// Metres of line each man digging needs to himself: a gang joins a job that others
    /// are digging only where there is this much ground for it and for them.
    pub ground_per_man: f64,
    /// The most men who can work at the railhead at once: Camp's 64 laying a mile a day
    /// and the men ballasting behind them.
    pub railhead_men: u32,
    /// The most men who can work at one tunnel heading, and how many headings a tunnel
    /// has: one from each end.
    pub heading_men: u32,
    pub headings: usize,
    /// How far beyond open track, in metres along the planned line, gangs may grade:
    /// their camps are fed by wagon. The Union Pacific's graders in the 1860s worked
    /// further ahead of the rails than this.
    pub grade_ahead: f64,
    /// A tunnel is driven in steps of this many metres.
    pub tunnel_stride: f64,

    /// Rain lighter than the first figure, in millimetres an hour, does not slow the
    /// work; at the second it has slowed it as far as it will, to these shares of its
    /// pace. Wet earth is heavy and sticks; rails can be laid in the rain.
    pub rain_slows: f64,
    pub rain_worst: f64,
    pub earth_in_rain: f64,
    pub track_in_rain: f64,
    /// Snow lying deeper than this, in metres, slows the work, and stops earthwork and
    /// tracklaying at these depths.
    pub snow_slows: f64,
    pub snow_stops_earth: f64,
    pub snow_stops_track: f64,
    /// Pace of tracklaying on frozen ground.
    pub track_on_frost: f64,
    /// The largest share of what a step of cutting moves that may be earth, dug or placed,
    /// for it to be worked in frost: so much is broken up by the blast with the rock under
    /// it. No other earth is moved. Judgement.
    pub earth_in_frost: f64,
}

/// Which of [`Labour::outfits`]: its place in the list.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Default, Serialize, Deserialize)]
pub struct OutfitId(pub usize);

impl OutfitId {
    /// Hand tools: what every gang starts with.
    pub const BASIC: OutfitId = OutfitId(0);
}

/// The tools and machines a gang works with.
///
/// The owner has decided only that the company starts with basic equipment. Every outfit
/// but the first is provisional, there to be changed or taken out of
/// [`Labour::outfits`]; nothing else refers to them.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Outfit {
    pub name: &'static str,
    pub description: &'static str,
    /// Dollars to buy it for one gang, whatever its size.
    pub price: f64,
    /// How much faster than by hand each kind of work goes with it.
    pub equipment: Equipment,
}

impl Outfit {
    pub const BASIC: Outfit = Outfit {
        name: "Basic",
        description: "Picks, shovels, barrows and one-horse carts, axes and crosscut saws, hand drills and black powder.",
        price: 0.0,
        equipment: Equipment::BASIC,
    };

    /// PROVISIONAL. The pace is McDaniel's Brighton Division job (see
    /// [`Labour::earth_man_hours`]): 0.7 man-hours a cubic metre from cutting to bank
    /// against 1.3 here. The price is a dozen scrapers at $45 with a dozen teams at $300.
    pub const SCRAPERS: Outfit = Outfit {
        name: "Horse scrapers",
        description: "A dozen wheeled scrapers with their teams, for moving earth. No help in rock.",
        price: 4_000.0,
        equipment: Equipment { earth: 1.8, ..Equipment::BASIC },
    };

    /// PROVISIONAL. A shovel digs many times faster than men, but its cars, track and
    /// dump keep most of the gang busy. Pace and price are judgements.
    pub const STEAM_SHOVEL: Outfit = Outfit {
        name: "Steam shovel",
        description: "An excavator on rails with its dump cars: quick in earth and in loading blasted rock.",
        price: 9_000.0,
        equipment: Equipment { earth: 2.5, mucking: 3.0, ..Equipment::BASIC },
    };

    /// PROVISIONAL. Pace and price are judgements.
    pub const STEAM_DRILLS: Outfit = Outfit {
        name: "Steam drills and dynamite",
        description: "Rock drills with a portable boiler, and dynamite, which breaks rock smaller than powder does.",
        price: 5_000.0,
        equipment: Equipment { drilling: 4.0, mucking: 1.3, ..Equipment::BASIC },
    };
}

impl Default for Labour {
    fn default() -> Self {
        Self {
            gang_men: 40,
            min_gang_men: 5,
            max_gang_men: 100,
            earth_man_hours: 0.65,
            clearing_man_hours: 0.15,
            clear_ahead: 120.0,
            haul_ahead: 40.0,
            track_man_hours: 1.5,
            turnout_man_hours: 400.0,
            trestle_man_hours: 20.0,
            trestle_man_hours_per_height: 3.2,
            tunnel_man_hours: 640.0,
            wage: 0.15,
            lamp_output: 0.8,
            lamp_premium: 0.25,
            second_shift_premium: 0.10,
            third_shift_premium: 0.20,
            board: 0.50,
            hire_cost: 5.0,
            contract_premium: 0.25,
            outfits: [Outfit::BASIC, Outfit::SCRAPERS, Outfit::STEAM_SHOVEL, Outfit::STEAM_DRILLS].into(),
            ground_per_man: 3.0,
            railhead_men: 160,
            heading_men: 40,
            headings: 2,
            grade_ahead: 30_000.0,
            tunnel_stride: 1.0,
            rain_slows: 1.0,
            rain_worst: 6.0,
            earth_in_rain: 0.4,
            track_in_rain: 0.75,
            snow_slows: 0.10,
            snow_stops_earth: 0.40,
            snow_stops_track: 0.60,
            track_on_frost: 0.8,
            earth_in_frost: 0.5,
        }
    }
}

impl Labour {
    /// Man-hours to build one metre of a bridge or tunnel, beyond the track on it.
    pub fn structure_man_hours(&self, structure: &Structure) -> f64 {
        match structure.kind {
            StructureKind::Trestle => {
                self.trestle_man_hours + self.trestle_man_hours_per_height * f64::from(structure.mean_height)
            }
            StructureKind::Tunnel => self.tunnel_man_hours,
        }
    }

    /// The same by trade, for a bridge of any design.
    pub(crate) fn structure_work(&self, rules: &Rules, structure: &Structure) -> ManHours {
        match structure.kind {
            StructureKind::Tunnel => ManHours { tunnels: self.tunnel_man_hours, ..ManHours::default() },
            StructureKind::Trestle => match rules.practice.bridge(structure.design, f64::from(structure.mean_height)) {
                Some(bill) => bill.work,
                None => ManHours { trestles: self.structure_man_hours(structure), ..ManHours::default() },
            },
        }
    }

    /// An outfit, if there is one by that number.
    pub fn outfit(&self, id: OutfitId) -> Option<&Outfit> {
        self.outfits.get(id.0)
    }

    /// How fast a gang with an outfit works; as with basic tools if there is no such outfit.
    pub fn equipment(&self, id: OutfitId) -> Equipment {
        self.outfit(id).map_or(Equipment::BASIC, |o| o.equipment)
    }

    /// Dollars for clearing trees and rocks: wages and what is used up. No contract price
    /// takes this in, so the wages are charged.
    pub fn clearing_cost(&self, toil: &Toil) -> f64 {
        toil.man_hours * self.wage + toil.dollars
    }

    /// Dollars that a volume of rock in a cutting costs beyond the contract price of as
    /// much earth: the wages for the longer time it takes, and powder and steel.
    pub fn rock_extra(&self, volume: f64, toil: &Toil) -> f64 {
        (toil.man_hours - volume * self.earth_man_hours).max(0.0) * self.wage + toil.dollars
    }

    /// Working days for one gang of the usual size on one shift of `pattern`, in
    /// daylight and fair weather.
    pub fn gang_days(&self, man_hours: f64, pattern: &WorkPattern) -> f64 {
        man_hours / (f64::from(self.gang_men) * pattern.shift.as_hours()).max(1.0)
    }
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
            survey_step: 2,
            plan_survey_step: 1,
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
            right_of_way: 13.0,
            estimate_days: 2_000,
            line_speed: 20.0,
            curve_accel: 0.65,
            starting_funds: 500_000.0,
            starting_crews: 1,
            starting_track: 400.0,
            practice: Arc::default(),
            labour: None,
        }
    }
}

impl Rules {
    /// The usual rules with construction worked by gangs of men in shifts, by daylight,
    /// and at the mercy of the weather.
    pub fn realistic() -> Self {
        Self { labour: Some(Labour::default()), ..Self::default() }
    }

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
            ..Materials::default()
        }
    }

    /// Dollars per metre of track paid at the railhead: all of it with supplies taken as
    /// delivered, the labour only when they come by train.
    pub fn track_cost_here(&self) -> f64 {
        if self.supply_materials { self.track_labour() } else { self.track_cost }
    }

    /// How large a bridge of a design may be in a year. None if it was not yet to be had.
    pub fn bridge_limit(&self, design: Design, year: i32) -> Option<Limit> {
        match design {
            Design::Timber => Some(Limit {
                year: 0,
                height: self.max_trestle_height,
                length: self.max_trestle_length,
                span: self.practice.timber_span,
            }),
            _ => self.practice.limit(design, year),
        }
    }

    /// What one metre of a structure takes, beyond the track on it: dollars paid at the
    /// railhead, crew hours, timber, and spoil bored out.
    pub fn structure_rates(&self, structure: &Structure) -> StructureRates {
        let height = f64::from(structure.mean_height);
        match structure.kind {
            StructureKind::Trestle if structure.design != Design::Timber => {
                let bill = self.practice.bridge(structure.design, height).unwrap_or_default();
                let supplies = bill.materials.stone * self.practice.stone_price(structure.design)
                    + bill.materials.iron * self.practice.iron_price(structure.design);
                StructureRates {
                    dollars: bill.dollars - if self.supply_materials { supplies } else { 0.0 },
                    // Bare crews are never given one to build; a gang's hours are in the bill.
                    hours: bill.work.total() / 40.0,
                    stone: bill.materials.stone,
                    iron: bill.materials.iron,
                    ..StructureRates::default()
                }
            }
            StructureKind::Trestle => {
                let timber = self.trestle_timber + self.trestle_timber_per_height * height;
                let labour = self.trestle_cost + self.trestle_cost_per_height * height;
                StructureRates {
                    dollars: labour + if self.supply_materials { 0.0 } else { timber * self.timber_price },
                    hours: self.trestle_hours + self.trestle_hours_per_height * height,
                    timber,
                    ..StructureRates::default()
                }
            }
            StructureKind::Tunnel => StructureRates {
                dollars: self.tunnel_cost,
                hours: self.tunnel_hours,
                bore: self.bore_area,
                ..StructureRates::default()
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

    #[test]
    fn wages_are_a_part_of_every_contract_price() {
        let rules = Rules::realistic();
        let labour = rules.labour.clone().unwrap();
        assert!(labour.earth_man_hours * labour.wage < rules.earth_cost);
        assert!((labour.track_man_hours + labour.clearing_man_hours) * labour.wage < rules.track_labour());
        assert!(labour.turnout_man_hours * labour.wage < rules.turnout_cost);
        assert!(labour.tunnel_man_hours * labour.wage < rules.tunnel_cost);
        assert!(labour.trestle_man_hours * labour.wage < rules.trestle_cost);
        assert!(labour.trestle_man_hours_per_height * labour.wage < rules.trestle_cost_per_height);
    }

    #[test]
    fn the_old_crew_moved_earth_as_a_gang_of_the_usual_size_does() {
        let rules = Rules::realistic();
        let labour = rules.labour.clone().unwrap();
        let gang = f64::from(labour.gang_men) / labour.earth_man_hours;
        assert!((gang / rules.earth_per_hour - 1.0).abs() < 0.1, "{gang} m3 an hour");
    }
}
