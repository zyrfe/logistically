//! What stands on the land: trees and rocks, and the stages they go through when they
//! are cleared for the railway.
//!
//! What grows where is worked out from the seed and the untouched ground, a square at a
//! time, so it is the same whenever it is asked for and does not move when the ground is
//! dug. Nothing is stored for things nobody has touched; a [`Cover`] holds only the
//! stage of each thing that has been worked on, the ground kept clear for towns and
//! works, and the blocks of forest that have been cut and when.
//!
//! Trees grow by one of two rules. Given a [`Forest`] they stand as the climate and the
//! ground have them ([`crate::forest`]), thick enough where the canopy is full to be closed
//! forest. With none they stand in the small scattered woods of [`woods`], the same on every
//! map, which is what a bare game has.
//!
//! A tree is standing, then felled (lying where it grew), then a stump (trunk and limbs
//! taken away), then gone (grubbed out). A rock is whole, then drilled (and charged),
//! then blasted (rubble lying), then gone (mucked out). Things only ever move forward.
//! Every change answers with the [`Work`] it took, stage by stage, and
//! [`Work::toil`] turns that into man-hours, dollars and powder.
use crate::{
    alignment::{Beyond, Segment},
    forest::{Footing, Forest},
    geology::{Geology, GeologyRules, STEP, Sheet, Site},
    noise,
    openings::{Opening, Openings, SettledGrid},
    squares::{Kept, SQUARE, Square, SquareMap, smoothstep, square_middle, square_of, squares_between},
    terrain::Terrain,
    woodland::{
        BLOCK, BLOCK_HECTARES, BLOCKS, BLOCKS_ACROSS, Felled, Look, RegrowthRules, Woodland, block_middle,
        block_of,
    },
};
use glam::DVec2;
use logistically_core::SEA_LEVEL;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    f32::consts::TAU,
    sync::{Arc, Mutex, PoisonError},
};

/// Trees are tried on a grid of this many each way in a square: every 16 m.
const TREES_ACROSS: i32 = 15;
/// Rocks are tried on a grid of this many each way in a square: every 20 m.
const ROCKS_ACROSS: i32 = 12;
/// Slots below this are trees of the scattered woods, and those from it to [`SLOTS`] rocks.
const TREE_SLOTS: u16 = (TREES_ACROSS * TREES_ACROSS) as u16;
const SLOTS: u16 = TREE_SLOTS + (ROCKS_ACROSS * ROCKS_ACROSS) as u16;
/// Trees of a forest are tried on a grid of this many each way in a square: every 10 m. Each
/// cell has a slot for its tree and two more for what grows under it, all from [`SLOTS`] on,
/// so that rocks have the same slots with a forest as without.
const FOREST_ACROSS: i32 = 24;
const FOREST_LAYERS: i32 = 3;
/// Squares along one side of a [`Region`].
const REGION_SQUARES: i32 = 16;
/// Side of a [`Region`], in metres.
pub const REGION: f64 = SQUARE * REGION_SQUARES as f64;
/// Metres above the shore from which the sea cannot be nearer than the ground's own grid
/// would show.
const WELL_ABOVE: f32 = 4.0;
/// No rock reaches further than this from its middle, in metres: an outcrop at the largest
/// size there is. Checked by a test.
const WIDEST: f64 = 6.0;

/// The kinds of tree.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Species {
    Conifer,
    TallConifer,
    Pine,
    Birch,
    Broadleaf,
    SmallBroadleaf,
    WideBroadleaf,
    /// A dead trunk, still standing.
    Snag,
    SaplingConifer,
    SaplingBroadleaf,
    /// The narrow spire of the north.
    Spruce,
    /// Redwood or old Douglas fir.
    GiantConifer,
    /// Stands in water on a buttressed foot, and drops its needles in winter.
    Cypress,
    /// A long bare trunk with its crown at the top.
    TallPine,
    /// Twice as wide as it is tall.
    LiveOak,
    ScrubOak,
    /// A chaparral shrub.
    Brush,
    Palmetto,
    Juniper,
}

impl Species {
    pub const ALL: [Species; 19] = [
        Species::Conifer,
        Species::TallConifer,
        Species::Pine,
        Species::Birch,
        Species::Broadleaf,
        Species::SmallBroadleaf,
        Species::WideBroadleaf,
        Species::Snag,
        Species::SaplingConifer,
        Species::SaplingBroadleaf,
        Species::Spruce,
        Species::GiantConifer,
        Species::Cypress,
        Species::TallPine,
        Species::LiveOak,
        Species::ScrubOak,
        Species::Brush,
        Species::Palmetto,
        Species::Juniper,
    ];

    /// Metres through the trunk at breast height, for a tree of size 1.
    pub fn trunk(self) -> f32 {
        match self {
            Species::Conifer => 0.38,
            Species::TallConifer => 0.55,
            Species::Pine => 0.42,
            Species::Birch => 0.22,
            Species::Broadleaf => 0.50,
            Species::SmallBroadleaf => 0.25,
            Species::WideBroadleaf => 0.75,
            Species::Snag => 0.35,
            Species::SaplingConifer | Species::SaplingBroadleaf => 0.07,
            Species::Spruce => 0.36,
            Species::GiantConifer => 2.5,
            Species::Cypress => 0.90,
            Species::TallPine => 0.55,
            Species::LiveOak => 1.0,
            Species::ScrubOak => 0.14,
            Species::Brush => 0.05,
            Species::Palmetto => 0.28,
            Species::Juniper => 0.25,
        }
    }

    /// Metres from the ground to the top of a tree of size 1: its model's height.
    pub fn height(self) -> f32 {
        match self {
            Species::Conifer => 13.0,
            Species::TallConifer => 21.0,
            Species::Pine => 16.0,
            Species::Birch => 11.0,
            Species::Broadleaf => 14.0,
            Species::SmallBroadleaf => 8.0,
            Species::WideBroadleaf => 13.0,
            Species::Snag => 9.0,
            Species::SaplingConifer | Species::SaplingBroadleaf => 2.5,
            Species::Spruce => 18.0,
            Species::GiantConifer => 60.0,
            Species::Cypress => 28.0,
            Species::TallPine => 30.0,
            Species::LiveOak => 15.0,
            Species::ScrubOak => 4.0,
            Species::Brush => 2.0,
            Species::Palmetto => 8.0,
            Species::Juniper => 5.0,
        }
    }

    /// Metres across the crown of a tree of size 1.
    pub fn crown(self) -> f32 {
        match self {
            Species::Conifer | Species::Birch | Species::SmallBroadleaf => 5.0,
            Species::TallConifer => 6.5,
            Species::Pine => 6.0,
            Species::Broadleaf => 8.0,
            Species::WideBroadleaf => 13.0,
            Species::Snag | Species::SaplingConifer | Species::SaplingBroadleaf => 1.5,
            Species::Spruce => 4.5,
            Species::GiantConifer => 14.0,
            Species::Cypress => 10.0,
            Species::TallPine => 8.0,
            Species::LiveOak => 28.0,
            Species::ScrubOak | Species::Palmetto => 4.0,
            Species::Brush => 2.0,
            Species::Juniper => 3.5,
        }
    }

    /// Whether it bears cones, or is the sapling of one that does.
    pub fn is_conifer(self) -> bool {
        matches!(
            self,
            Species::Conifer
                | Species::TallConifer
                | Species::Pine
                | Species::SaplingConifer
                | Species::Spruce
                | Species::GiantConifer
                | Species::Cypress
                | Species::TallPine
                | Species::Juniper
        )
    }

    /// Whether it is green all winter. Cypress is a conifer and is not.
    pub fn is_evergreen(self) -> bool {
        (self.is_conifer() && self != Species::Cypress)
            || matches!(self, Species::LiveOak | Species::ScrubOak | Species::Brush | Species::Palmetto)
    }

    /// Whether it is a shrub or little better than one.
    pub fn is_brush(self) -> bool {
        matches!(self, Species::ScrubOak | Species::Brush)
    }

    /// Whether its trunk is worth cutting.
    pub fn has_timber(self) -> bool {
        !(self.is_sapling() || self.is_brush() || matches!(self, Species::Snag | Species::Palmetto))
    }

    /// Cubic metres of timber in the trunk of a tree of a size. A trunk is taken to fill 0.45
    /// of the cylinder as thick as it is at breast height and as tall as the tree, the usual
    /// figure for forest trees.
    pub fn timber(self, size: f32) -> f64 {
        if !self.has_timber() {
            return 0.0;
        }
        let trunk = f64::from(self.trunk());
        0.45 * std::f64::consts::FRAC_PI_4 * trunk * trunk * f64::from(self.height()) * f64::from(size).powi(3)
    }

    /// What comes up where it has been cut.
    pub(crate) fn sapling(self) -> Species {
        if self.is_conifer() { Species::SaplingConifer } else { Species::SaplingBroadleaf }
    }

    pub fn is_sapling(self) -> bool {
        matches!(self, Species::SaplingConifer | Species::SaplingBroadleaf)
    }
}

/// The forms of rock.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Form {
    /// About 2 m across.
    Boulder,
    /// About 6 m across.
    LargeBoulder,
    /// A flat slab about 4 m long.
    Slab,
    /// A ledge of bedrock about 9 m long, on steep ground.
    Outcrop,
}

impl Form {
    pub const ALL: [Form; 4] = [Form::Boulder, Form::LargeBoulder, Form::Slab, Form::Outcrop];

    /// Metres across at its longest, for a rock of size 1.
    pub fn across(self) -> f32 {
        match self {
            Form::Boulder => 2.0,
            Form::LargeBoulder => 6.0,
            Form::Slab => 4.0,
            Form::Outcrop => 9.0,
        }
    }

    /// Solid cubic metres in a rock of size 1: ellipsoids 2 x 2 x 1.5 m and 6 x 5 x 4 m
    /// for the boulders, a slab of 4 x 3 x 0.8 m with its corners gone, and a wedge of
    /// ledge 9 x 5 x 3 m, half of it hidden in the hill and not counted.
    pub fn solid(self) -> f64 {
        match self {
            Form::Boulder => 3.0,
            Form::LargeBoulder => 63.0,
            Form::Slab => 8.0,
            Form::Outcrop => 68.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Kind {
    Tree(Species),
    Rock(Form),
}

/// How far along a tree is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default, Serialize, Deserialize)]
pub enum TreeStage {
    #[default]
    Standing,
    /// Cut down and lying where it grew, beside its stump.
    Felled,
    /// Trunk and limbs taken away.
    Stump,
    /// Grubbed out.
    Gone,
}

/// How far along a rock is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default, Serialize, Deserialize)]
pub enum RockStage {
    #[default]
    Whole,
    /// Holes drilled and charged with powder.
    Drilled,
    /// Blown up, and lying as rubble.
    Blasted,
    /// Mucked out.
    Gone,
}

/// How far along a thing is, whichever kind it is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Stage {
    Tree(TreeStage),
    Rock(RockStage),
}

impl Stage {
    pub const FELLED: Stage = Stage::Tree(TreeStage::Felled);
    pub const STUMP: Stage = Stage::Tree(TreeStage::Stump);
    pub const TREE_GONE: Stage = Stage::Tree(TreeStage::Gone);
    pub const DRILLED: Stage = Stage::Rock(RockStage::Drilled);
    pub const BLASTED: Stage = Stage::Rock(RockStage::Blasted);
    pub const ROCK_GONE: Stage = Stage::Rock(RockStage::Gone);

    /// How many stages have been done, 0 to 3. Both kinds have the same number.
    pub fn step(self) -> u8 {
        match self {
            Stage::Tree(stage) => stage as u8,
            Stage::Rock(stage) => stage as u8,
        }
    }

    pub fn is_untouched(self) -> bool {
        self.step() == 0
    }

    pub fn is_gone(self) -> bool {
        self.step() == 3
    }

    /// The stage after this one, for the same kind of thing.
    pub fn next(self) -> Option<Stage> {
        (!self.is_gone()).then(|| self.at_step(self.step() + 1))
    }

    /// The stage of the same kind of thing with this many stages done.
    pub(crate) fn at_step(self, step: u8) -> Stage {
        match self {
            Stage::Tree(_) => Stage::Tree(match step {
                0 => TreeStage::Standing,
                1 => TreeStage::Felled,
                2 => TreeStage::Stump,
                _ => TreeStage::Gone,
            }),
            Stage::Rock(_) => Stage::Rock(match step {
                0 => RockStage::Whole,
                1 => RockStage::Drilled,
                2 => RockStage::Blasted,
                _ => RockStage::Gone,
            }),
        }
    }

    fn same_kind(self, other: Stage) -> bool {
        matches!((self, other), (Stage::Tree(_), Stage::Tree(_)) | (Stage::Rock(_), Stage::Rock(_)))
    }
}

/// A thing's name: the square it stands in and its place on that square's grid. The same
/// thing has the same id every time it is worked out.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub struct ThingId {
    pub square: Square,
    pub slot: u16,
}

impl ThingId {
    pub fn is_tree(self) -> bool {
        self.slot < TREE_SLOTS || self.slot >= SLOTS
    }
}

/// Trees by rough size: the thickness of the trunk at breast height.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum SizeClass {
    /// Under 15 cm: slashed down with an axe or a bush hook.
    Sapling,
    /// Under 30 cm.
    Small,
    /// Under 50 cm.
    Medium,
    /// Under a metre.
    Large,
    /// Under 1.8 m: old growth, too thick for one saw cut from one side.
    Great,
    /// The redwoods and firs of the wet mountains: days of work for a pair of men.
    Giant,
}

impl SizeClass {
    pub const COUNT: usize = 6;
    pub const ALL: [SizeClass; SizeClass::COUNT] = [
        SizeClass::Sapling,
        SizeClass::Small,
        SizeClass::Medium,
        SizeClass::Large,
        SizeClass::Great,
        SizeClass::Giant,
    ];
}

/// One tree or rock on the land.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Thing {
    pub id: ThingId,
    pub kind: Kind,
    pub at: DVec2,
    /// What to scale its model by.
    pub size: f32,
    /// Which way it is turned, in radians, measured as headings are: from `+x` toward `+z`.
    /// The face of an outcrop, its `-z` side before turning, looks downhill.
    pub turn: f32,
    pub stage: Stage,
}

impl Thing {
    pub fn is_tree(&self) -> bool {
        matches!(self.kind, Kind::Tree(_))
    }

    /// Solid cubic metres of rock; none for a tree.
    pub fn volume(&self) -> f64 {
        match self.kind {
            Kind::Tree(_) => 0.0,
            Kind::Rock(form) => form.solid() * f64::from(self.size).powi(3),
        }
    }

    /// How far it reaches from its middle over the ground, in metres: half its length for a
    /// rock, nothing for a tree, which stands where its trunk does.
    pub fn radius(&self) -> f64 {
        match self.kind {
            Kind::Tree(_) => 0.0,
            Kind::Rock(form) => f64::from(0.5 * form.across() * self.size),
        }
    }

    /// Whether any part of it stands where `test` holds: the foot of a tree, the middle or
    /// the rim of a rock.
    pub(crate) fn stands_on(&self, mut test: impl FnMut(DVec2) -> bool) -> bool {
        let radius = self.radius();
        test(self.at)
            || (radius > 0.0
                && (0..8).any(|i| test(self.at + DVec2::from_angle(f64::from(TAU) * f64::from(i) / 8.0) * radius)))
    }

    /// A tree's rough size; None for a rock.
    pub fn size_class(&self) -> Option<SizeClass> {
        let Kind::Tree(species) = self.kind else {
            return None;
        };
        let trunk = species.trunk() * self.size;
        Some(if trunk < 0.15 {
            SizeClass::Sapling
        } else if trunk < 0.30 {
            SizeClass::Small
        } else if trunk < 0.50 {
            SizeClass::Medium
        } else if trunk < 1.0 {
            SizeClass::Large
        } else if trunk < 1.8 {
            SizeClass::Great
        } else {
            SizeClass::Giant
        })
    }

    /// Cubic metres of timber standing in it: none in a rock, or in a tree already cut.
    pub fn timber(&self) -> f64 {
        match (self.kind, self.stage) {
            (Kind::Tree(species), Stage::Tree(TreeStage::Standing)) => species.timber(self.size),
            _ => 0.0,
        }
    }
}

/// An oriented rectangle of ground: a town plot, a works' yard.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Patch {
    pub middle: DVec2,
    /// The heading of its long axis, or whichever axis `half.x` is measured along.
    pub heading: f64,
    /// Half its size along the heading and across it, in metres.
    pub half: DVec2,
}

impl Patch {
    /// Whether anything within `margin` metres of a point is in the rectangle.
    pub fn touches(&self, at: DVec2, margin: f64) -> bool {
        let along = DVec2::from_angle(self.heading);
        let offset = at - self.middle;
        let outside = DVec2::new(offset.dot(along).abs(), offset.dot(along.perp()).abs()) - self.half;
        outside.max(DVec2::ZERO).length_squared() <= margin * margin
    }

    /// The squares that things touching it may stand in.
    fn squares(&self) -> Vec<Square> {
        let along = DVec2::from_angle(self.heading).abs();
        let reach = DVec2::new(
            along.x * self.half.x + along.y * self.half.y,
            along.y * self.half.x + along.x * self.half.y,
        ) + DVec2::splat(WIDEST);
        squares_between(self.middle - reach, self.middle + reach)
    }
}

/// Where trees grow, and how thickly, in a land with no [`Forest`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct GrowthRules {
    /// The share of candidates (one to 256 square metres) that grow a tree in a clump in
    /// the heart of a wood, and the share of that which still do in the gaps between.
    pub thickest: f32,
    pub gap: f32,
    /// Metres across the clumps and gaps in a wood.
    pub clump_scale: f64,
    /// How far clumps push the edge of a wood in and out, as a share of its thickness.
    pub ragged: f32,
    /// The share of candidates in open country that are lone trees, and the share that
    /// are trees within a copse.
    pub lone: f32,
    pub copse: f32,
    /// Metres across the pattern that copses are cut from, and the noise between which a
    /// copse begins and is full.
    pub copse_scale: f64,
    pub copse_at: (f32, f32),
    /// No tree stands lower than this above the sea, in metres.
    pub shore: f32,
    /// The share of woodland trees that are saplings, in a clump in the heart of a wood, and
    /// how much more at its edge and in its gaps.
    pub saplings: f32,
    pub edge_saplings: f32,
    /// The share of trees that are dead, low down, and how much more on high ground.
    pub snags: f32,
    pub high_snags: f32,
    /// The least and greatest size of a tree.
    pub size: (f32, f32),
    /// Cubic metres of timber to the hectare in the heart of a wood: what the trees these
    /// rules grow come to. Checked by a test.
    pub timber: f32,
}

impl Default for GrowthRules {
    fn default() -> Self {
        Self {
            thickest: 0.88,
            gap: 0.30,
            clump_scale: 85.0,
            ragged: 0.35,
            lone: 0.012,
            copse: 0.45,
            copse_scale: 210.0,
            copse_at: (0.42, 0.60),
            shore: 1.5,
            saplings: 0.06,
            edge_saplings: 0.35,
            snags: 0.012,
            high_snags: 0.04,
            size: (0.75, 1.30),
            timber: 23.0,
        }
    }
}

/// Where rocks lie, and how thickly. Shares are of candidates, one to 400 square metres.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ScatterRules {
    /// The share on gentle ground low down.
    pub meadow: f32,
    /// The share everywhere on steep ground, outside boulder fields.
    pub steep: f32,
    /// More within a boulder field: on steep ground, below a steep slope, and high up.
    pub steep_field: f32,
    pub foot_field: f32,
    pub high_field: f32,
    /// Rise over run at which ground starts to count as steep, and at which it is wholly so.
    pub steep_at: (f32, f32),
    /// Heights in metres between which ground comes to count as high.
    pub high_at: (f32, f32),
    /// Metres across boulder fields, and the noise between which one begins and is full.
    pub field_scale: f64,
    pub field_at: (f32, f32),
    /// Where the earth is thinner than this many metres, on ground steeper than
    /// `outcrop_slope`, this share of the rocks are outcrops.
    pub outcrop_soil: f32,
    pub outcrop_slope: f32,
    pub outcrops: f32,
    /// The shares of the rest that are large boulders and slabs.
    pub large: f32,
    pub slabs: f32,
    /// No rock lies lower than this above the sea, in metres.
    pub shore: f32,
    /// The least and greatest size of a rock.
    pub size: (f32, f32),
}

impl Default for ScatterRules {
    fn default() -> Self {
        Self {
            meadow: 0.003,
            steep: 0.05,
            steep_field: 0.30,
            foot_field: 0.22,
            high_field: 0.12,
            steep_at: (0.18, 0.50),
            high_at: (300.0, 650.0),
            field_scale: 110.0,
            field_at: (0.05, 0.40),
            outcrop_soil: 0.35,
            outcrop_slope: 0.25,
            outcrops: 0.45,
            large: 0.14,
            slabs: 0.26,
            shore: 0.5,
            size: (0.70, 1.30),
        }
    }
}

/// How much faster than with basic tools each kind of work goes, for clearing and for the
/// rest of construction: man-hours are divided by it. 1 is axes and crosscut saws, hand
/// drills and black powder, picks, shovels, barrows and one-horse carts. Each gang has its
/// own: see [`crate::rules::Outfit`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Equipment {
    /// Felling, clearing away and grubbing.
    pub felling: f64,
    /// Drilling rock and charging it.
    pub drilling: f64,
    /// Breaking up and loading blasted rock.
    pub mucking: f64,
    /// Digging earth and placing fill.
    pub earth: f64,
    /// Laying track and turnouts.
    pub track: f64,
    /// Putting up trestles, bridges, masonry and sheds.
    pub building: f64,
}

impl Equipment {
    /// Hand tools: every kind of work at its ordinary pace.
    pub const BASIC: Equipment =
        Equipment { felling: 1.0, drilling: 1.0, mucking: 1.0, earth: 1.0, track: 1.0, building: 1.0 };
}

impl Default for Equipment {
    fn default() -> Self {
        Self::BASIC
    }
}

/// What clearing takes. Labour is in man-hours and is not in the dollars, which are for
/// what is used up; wages are the caller's affair. The figures are judgements of what
/// men did with the hand tools of about 1870, not taken from any one source.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ClearingRules {
    /// Man-hours to fell a tree and cut it into lengths, by [`SizeClass`]. Two men with
    /// a crosscut saw put down a half-metre tree within the hour; trimming and bucking it
    /// takes longer than felling it. The time grows with the wood to be sawn through: a trunk
    /// of 2 m kept two fallers at it for a day or two, and sawing it up took longer.
    pub fell: [f64; SizeClass::COUNT],
    /// Man-hours to drag the lengths clear and pile and burn the tops, with a team.
    pub haul: [f64; SizeClass::COUNT],
    /// Man-hours to grub out the stump with mattock, axe and lever: commonly more work
    /// than the tree was. The greatest were burnt and blown as much as dug.
    pub grub: [f64; SizeClass::COUNT],
    /// Metres of hole per solid cubic metre of rock. Hand-drilled holes were small and had
    /// to be close.
    pub hole_per_metre3: f64,
    /// Metres of hole one man drills in an hour, striking and turning by hand, with time
    /// for changing steels.
    pub hole_per_man_hour: f64,
    /// Man-hours per cubic metre to clear the ground, fire, and make safe afterwards.
    pub fire: f64,
    /// Man-hours per solid cubic metre to break up what is too big to lift, load it and
    /// wheel it away: about three times as long as earth, which needs no breaking.
    pub muck: f64,
    /// Kilograms of black powder per solid cubic metre, within the usual third to half.
    pub powder: f64,
    /// Dollars a kilogram of powder: a 25 lb keg at about $2.80.
    pub powder_price: f64,
    /// Dollars per cubic metre drilled for fuse and for steel worn and sharpened.
    pub steel: f64,
    /// The tools supposed where nobody says whose they are, as in [`Work::toil`]. A gang's
    /// own are used when it does the work.
    pub equipment: Equipment,
}

impl Default for ClearingRules {
    fn default() -> Self {
        Self {
            fell: [0.1, 0.6, 1.8, 4.0, 12.0, 45.0],
            haul: [0.05, 0.5, 1.5, 3.5, 12.0, 50.0],
            grub: [0.15, 1.5, 4.0, 9.0, 28.0, 90.0],
            hole_per_metre3: 1.0,
            hole_per_man_hour: 0.5,
            fire: 0.2,
            muck: 1.8,
            powder: 0.4,
            powder_price: 0.25,
            steel: 0.08,
            equipment: Equipment::default(),
        }
    }
}

/// Every tunable number for what stands on the land.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct CoverRules {
    pub growth: GrowthRules,
    pub scatter: ScatterRules,
    pub clearing: ClearingRules,
    pub regrowth: RegrowthRules,
}

/// An amount of rock: how many separate rocks, and their solid cubic metres.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct RockWork {
    pub count: u32,
    pub volume: f64,
}

impl RockWork {
    fn add(&mut self, other: RockWork) {
        self.count += other.count;
        self.volume += other.volume;
    }
}

/// Clearing to be done, or that has been done, one figure for each stage of it. A tree
/// taken from standing to gone counts once under each of `fell`, `haul` and `grub`.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Work {
    /// Trees felled, by [`SizeClass`].
    pub fell: [u32; SizeClass::COUNT],
    /// Felled trees whose trunk and limbs are taken away, by the size of the tree.
    pub haul: [u32; SizeClass::COUNT],
    /// Stumps grubbed out, by the size of the tree.
    pub grub: [u32; SizeClass::COUNT],
    /// Rocks drilled and charged, blasted, and mucked out.
    pub drill: RockWork,
    pub blast: RockWork,
    pub muck: RockWork,
}

/// What some work takes.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Toil {
    pub man_hours: f64,
    /// Dollars for powder, fuse and steel. Wages are not in it.
    pub dollars: f64,
    /// Kilograms of blasting powder, used when the holes are charged. Paid for in `dollars`.
    pub powder: f64,
}

impl Toil {
    pub fn add(&mut self, other: Toil) {
        self.man_hours += other.man_hours;
        self.dollars += other.dollars;
        self.powder += other.powder;
    }
}

impl Work {
    /// What it takes to bring everything in a set to a stage. Things of the other kind,
    /// and those already that far or further, take nothing.
    pub fn to_bring<'a>(things: impl IntoIterator<Item = &'a Thing>, to: Stage) -> Work {
        let mut work = Work::default();
        for thing in things {
            if thing.stage.same_kind(to) {
                for step in thing.stage.step()..to.step() {
                    work.note(thing, step);
                }
            }
        }
        work
    }

    /// Solid rock in the ground, such as [`crate::geology`] finds in a cutting, drilled,
    /// blasted and mucked out. Counted by volume only.
    pub fn in_rock(volume: f64) -> Work {
        let rock = RockWork { count: 0, volume };
        Work { drill: rock, blast: rock, muck: rock, ..Work::default() }
    }

    /// Counts the work that takes a thing on from having `step` stages done.
    fn note(&mut self, thing: &Thing, step: u8) {
        if let Some(class) = thing.size_class() {
            let trees = match step {
                0 => &mut self.fell,
                1 => &mut self.haul,
                _ => &mut self.grub,
            };
            trees[class as usize] += 1;
        } else {
            let rocks = match step {
                0 => &mut self.drill,
                1 => &mut self.blast,
                _ => &mut self.muck,
            };
            rocks.add(RockWork { count: 1, volume: thing.volume() });
        }
    }

    pub fn add(&mut self, other: &Work) {
        for i in 0..SizeClass::ALL.len() {
            self.fell[i] += other.fell[i];
            self.haul[i] += other.haul[i];
            self.grub[i] += other.grub[i];
        }
        self.drill.add(other.drill);
        self.blast.add(other.blast);
        self.muck.add(other.muck);
    }

    /// Counts the work that takes a thing from having `from` stages done to `to`.
    pub(crate) fn note_thing(&mut self, thing: &Thing, from: u8, to: u8) {
        for step in from..to {
            self.note(thing, step);
        }
    }

    pub fn is_nothing(&self) -> bool {
        *self == Work::default()
    }

    /// Trees to fell, of every size.
    pub fn trees(&self) -> u32 {
        self.fell.iter().sum()
    }

    /// Stumps to grub, of every size.
    pub fn stumps(&self) -> u32 {
        self.grub.iter().sum()
    }

    /// The labour, money and powder it takes with the tools in the rules.
    pub fn toil(&self, rules: &ClearingRules) -> Toil {
        self.toil_with(rules, &rules.equipment)
    }

    /// As [`Work::toil`], with other tools.
    pub fn toil_with(&self, rules: &ClearingRules, gear: &Equipment) -> Toil {
        let each = |counts: &[u32; SizeClass::COUNT], hours: &[f64; SizeClass::COUNT]| -> f64 {
            counts.iter().zip(hours).map(|(n, hours)| f64::from(*n) * hours).sum()
        };
        let axes = each(&self.fell, &rules.fell) + each(&self.haul, &rules.haul) + each(&self.grub, &rules.grub);
        let drilling = self.drill.volume * rules.hole_per_metre3 / rules.hole_per_man_hour;
        let powder = self.drill.volume * rules.powder;
        Toil {
            man_hours: axes / gear.felling
                + drilling / gear.drilling
                + self.blast.volume * rules.fire
                + self.muck.volume * rules.muck / gear.mucking,
            dollars: powder * rules.powder_price + self.drill.volume * rules.steel,
            powder,
        }
    }
}

/// How much height and steepness leave of a wood, 0 to 1: trees thin out high up and
/// keep off steep ground. `steepness` is one less the upward part of the ground's normal.
fn room(height: f32, steepness: f32) -> f32 {
    (1.0 - smoothstep(350.0, 600.0, height)) * (1.0 - smoothstep(0.05, 0.15, steepness))
}

/// How thickly wooded the ground is at a point, 0 to 1: woods lie in broad patches, thin
/// out with height and keep off steep ground. `steepness` is one less the upward part
/// of the ground's normal. This is the one rule for where woods are: trees grow by it, and
/// whoever colours the ground should colour it by the same. (The game's
/// `terrain_view::woods` is a copy from before trees were part of the land, and should
/// call this instead.)
///
/// The patches do not depend on the seed: they are where they were on every map so far.
pub fn woods(x: f64, z: f64, height: f32, steepness: f32) -> f32 {
    smoothstep(0.08, 0.3, noise::fbm(x / 2600.0, z / 2600.0, 3, 55)) * room(height, steepness)
}

/// Whether a place as nature left it is out of all water, and so far above the sea.
fn dry(terrain: &Terrain, at: DVec2, shore: f32) -> bool {
    let ground = terrain.untouched_height_at(at.x, at.y);
    ground >= SEA_LEVEL + shore && terrain.water_over(at.x, at.y, ground).is_none()
}

/// One less the upward part of the normal of ground with this rise over run.
pub(crate) fn steepness(slope: f32) -> f32 {
    1.0 - 1.0 / (1.0 + slope * slope).sqrt()
}

/// The numbers one place on a grid draws: each from 0 to 1, always the same for the same
/// seed, place and `salt`.
#[derive(Clone, Copy)]
struct Draw {
    seed: u32,
    gx: i32,
    gz: i32,
}

impl Draw {
    fn chance(self, salt: u32) -> f32 {
        let mut h = (self.gx as u32).wrapping_mul(0x9E37_79B1)
            ^ (self.gz as u32).wrapping_mul(0x85EB_CA77)
            ^ salt.wrapping_mul(0xC2B2_AE3D)
            ^ self.seed.wrapping_mul(0x1656_67B1);
        h ^= h >> 15;
        h = h.wrapping_mul(0x2C1B_3C6D);
        h ^= h >> 12;
        h = h.wrapping_mul(0x297A_2D39);
        h ^= h >> 15;
        (h >> 8) as f32 / (1u32 << 24) as f32
    }

    fn between(self, salt: u32, (low, high): (f32, f32)) -> f32 {
        low + (high - low) * self.chance(salt)
    }
}

/// How much forest to cut.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Want {
    /// So many cubic metres of timber. Only blocks worth cutting for it are taken:
    /// [`RegrowthRules::least_timber`].
    Timber(f64),
    /// So many hectares of wooded ground, whatever stands on it.
    Hectares(f64),
}

/// What was cut.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Cut {
    /// Cubic metres.
    pub timber: f64,
    pub hectares: f64,
}

/// A large square of country, [`REGION`] metres a side and counted from the origin, by which
/// changes to the forest are told to whoever paints it from afar.
pub type Region = (i32, i32);

/// The region a square is in.
pub fn region_of(square: Square) -> Region {
    (square.0.div_euclid(REGION_SQUARES), square.1.div_euclid(REGION_SQUARES))
}

/// Where the forest looks other than it did.
#[derive(Clone, PartialEq, Debug)]
pub enum Changed {
    Everywhere,
    /// In these regions, in order; none if nothing has changed.
    Regions(Vec<Region>),
}

/// The canopy and the timber (cubic metres to the hectare) that nature grew in each block of
/// a square.
type Blocks = [(f32, f32); BLOCKS];

/// Squares whose trees somebody has asked for, and so may have drawn. Copies of a cover
/// share the list.
#[derive(Clone, Default)]
struct Asked(Arc<Mutex<HashSet<Square>>>);

impl Asked {
    fn note(&self, square: Square) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).insert(square);
    }

    fn list(&self) -> Vec<Square> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).iter().copied().collect()
    }
}

/// How many squares' trees, and how many squares' blocks, are kept once worked out. The first
/// is enough for all the game draws at once and a few long surveys: at most about 10 kB a
/// square in scattered woods, 30 in thick forest and 60 in thick brush. The second holds the
/// country 20 km round a few camps, at some 200 bytes a square.
const TREES_KEPT: usize = 2048;
const BLOCKS_KEPT: usize = 65_536;

/// The trees and rocks of one land, and what has been done to them.
#[derive(Clone, Serialize, Deserialize)]
#[serde(from = "SavedCover", into = "SavedCover")]
pub struct Cover {
    seed: u32,
    rules: CoverRules,
    geology: Geology,
    /// What grew in each square, before anything was touched.
    grown: Kept<Vec<Thing>>,
    /// How many stages have been done to each thing that has been touched, by slot.
    touched: SquareMap<BTreeMap<u16, u8>>,
    /// Ground kept clear, under every square it reaches into.
    reserved: SquareMap<Vec<Patch>>,
    /// Squares changed since [`Cover::take_changes`] was last called.
    changes: BTreeSet<Square>,
    /// The forest, what people keep open and what they have cut.
    woodland: Woodland,
    /// What timber nature grew in the blocks of each square.
    blocks: Kept<Blocks>,
    asked: Asked,
    /// Counts up with every change to the forest at large; the count at which each region
    /// last changed, and at which all of it did.
    revision: u64,
    revised: BTreeMap<Region, u64>,
    remade: u64,
}

/// What of a [`Cover`] is in a saved game: only what has been done to it. What grew comes
/// from the seed again, and whoever draws it has it all to draw afresh, so changes not yet
/// taken are left out. The forest and the openings are not in it: whoever loads a game sets
/// them again.
#[derive(Serialize, Deserialize)]
struct SavedCover {
    seed: u32,
    #[serde(serialize_with = "logistically_core::saved::sorted_map")]
    touched: SquareMap<BTreeMap<u16, u8>>,
    #[serde(serialize_with = "logistically_core::saved::sorted_map")]
    reserved: SquareMap<Vec<Patch>>,
    /// The blocks of forest cut in each square, and when.
    #[serde(serialize_with = "logistically_core::saved::sorted_map")]
    fellings: SquareMap<BTreeMap<u8, Felled>>,
    year: i32,
}

impl From<SavedCover> for Cover {
    fn from(saved: SavedCover) -> Self {
        let SavedCover { seed, touched, reserved, fellings, year } = saved;
        let mut cover = Self { touched, reserved, ..Self::new(seed) };
        cover.woodland.fellings = Arc::new(fellings);
        cover.woodland.year = year;
        cover
    }
}

impl From<Cover> for SavedCover {
    fn from(cover: Cover) -> Self {
        let Cover { seed, touched, reserved, woodland, .. } = cover;
        let Woodland { fellings, year, .. } = woodland;
        Self { seed, touched, reserved, fellings: Arc::unwrap_or_clone(fellings), year }
    }
}

impl Cover {
    /// What stands on the land made from the same seed. Every call that takes a terrain
    /// must be given that land; whether it has been dug makes no difference.
    pub fn new(seed: u32) -> Self {
        Self::with_rules(seed, CoverRules::default(), GeologyRules::default())
    }

    pub fn with_rules(seed: u32, rules: CoverRules, geology: GeologyRules) -> Self {
        Self {
            seed,
            rules,
            geology: Geology::with_rules(seed, geology),
            grown: Kept::new(TREES_KEPT),
            touched: SquareMap::default(),
            reserved: SquareMap::default(),
            changes: BTreeSet::new(),
            woodland: Woodland {
                seed,
                growth: rules.growth,
                regrowth: rules.regrowth,
                forest: None,
                openings: Arc::default(),
                fellings: Arc::default(),
                year: 0,
            },
            blocks: Kept::new(BLOCKS_KEPT),
            asked: Asked::default(),
            revision: 0,
            revised: BTreeMap::new(),
            remade: 0,
        }
    }

    /// The same cover with trees growing by a forest: see [`Cover::set_forest`].
    pub fn with_forest(mut self, forest: Arc<Forest>) -> Self {
        self.set_forest(Some(forest));
        self
    }

    /// Has trees grow by a forest, or with none in the old scattered woods. It should be made
    /// from the land's own seed. It is not saved, and must be set again when a game is
    /// loaded. Set it before anything is cleared: the trees of a forest have ids of their
    /// own, and those that were there before are forgotten. Every tree is worked out afresh.
    pub fn set_forest(&mut self, forest: Option<Arc<Forest>>) {
        self.woodland.forest = forest;
        self.grown = Kept::new(TREES_KEPT);
        self.blocks = Kept::new(BLOCKS_KEPT);
        self.changes.extend(self.asked.list());
        self.revision += 1;
        self.remade = self.revision;
        self.revised.clear();
    }

    /// The same cover as it is at this moment, for somebody on another thread to read while
    /// this one goes on being worked. Cheaper than a clone: it brings nothing of what has been
    /// worked out along the way, which can always be worked out again.
    pub fn snapshot(&self) -> Self {
        Self {
            touched: self.touched.clone(),
            reserved: self.reserved.clone(),
            woodland: self.woodland.clone(),
            asked: self.asked.clone(),
            revision: self.revision,
            remade: self.remade,
            revised: self.revised.clone(),
            ..Self::with_rules(self.seed, self.rules, *self.geology.rules())
        }
    }

    /// The natural forest, if there is one.
    pub fn forest(&self) -> Option<&Arc<Forest>> {
        self.woodland.forest()
    }

    /// The forest as it is now, to be asked about any place: cheap to copy and to send to
    /// another thread.
    pub fn woodland(&self) -> &Woodland {
        &self.woodland
    }

    pub fn rules(&self) -> &CoverRules {
        &self.rules
    }

    /// Changes what clearing takes, as when better equipment is bought. What stands where
    /// is not affected.
    pub fn set_clearing(&mut self, clearing: ClearingRules) {
        self.rules.clearing = clearing;
    }

    /// What lies under the same land. Outcrops stand where it has bedrock at the surface.
    pub fn geology(&self) -> &Geology {
        &self.geology
    }

    // What grows where.

    fn square(&self, terrain: &Terrain, square: Square) -> Arc<Vec<Thing>> {
        self.asked.note(square);
        self.grown.get(terrain.ground_key(), square, || self.grow(terrain, square))
    }

    fn grow(&self, terrain: &Terrain, square: Square) -> Vec<Thing> {
        let sheet = self.geology.sheet(terrain, square);
        let mut things = Vec::new();
        for i in 0..ROCKS_ACROSS {
            for j in 0..ROCKS_ACROSS {
                let draw =
                    Draw { seed: self.seed ^ 0x0C0C, gx: square.0 * ROCKS_ACROSS + i, gz: square.1 * ROCKS_ACROSS + j };
                let spacing = SQUARE / f64::from(ROCKS_ACROSS);
                // Kept off the edges of its cell, so big rocks seldom run into each other.
                let place = |g: i32, salt: u32| (f64::from(g) + f64::from(draw.between(salt, (0.15, 0.85)))) * spacing;
                let at = DVec2::new(place(draw.gx, 1), place(draw.gz, 2));
                if let Some((form, size, turn)) = self.rock_at(draw, at, &sheet.at(at.x, at.y))
                    && dry(terrain, at, self.rules.scatter.shore)
                {
                    let slot = TREE_SLOTS + (i * ROCKS_ACROSS + j) as u16;
                    let (id, stage) = (ThingId { square, slot }, Stage::Rock(RockStage::Whole));
                    things.push(Thing { id, kind: Kind::Rock(form), at, size, turn, stage });
                }
            }
        }
        if let Some(forest) = &self.woodland.forest {
            self.grow_forest(terrain, square, &sheet, forest, &mut things);
            things.sort_unstable_by_key(|thing| thing.id);
            return things;
        }
        let rocks = things.len();
        for i in 0..TREES_ACROSS {
            for j in 0..TREES_ACROSS {
                let draw = Draw { seed: self.seed, gx: square.0 * TREES_ACROSS + i, gz: square.1 * TREES_ACROSS + j };
                let spacing = SQUARE / f64::from(TREES_ACROSS);
                let place = |g: i32, salt: u32| (f64::from(g) + f64::from(draw.chance(salt))) * spacing;
                let at = DVec2::new(place(draw.gx, 1), place(draw.gz, 2));
                if let Some(species) = self.tree_at(draw, at, &sheet.at(at.x, at.y))
                    && dry(terrain, at, self.rules.growth.shore)
                    && !things[..rocks].iter().any(|rock| rock.at.distance(at) < rock.radius() + 0.5)
                {
                    let id = ThingId { square, slot: (i * TREES_ACROSS + j) as u16 };
                    let size = draw.between(7, self.rules.growth.size);
                    let turn = draw.chance(6) * TAU;
                    let stage = Stage::Tree(TreeStage::Standing);
                    things.push(Thing { id, kind: Kind::Tree(species), at, size, turn, stage });
                }
            }
        }
        things.sort_unstable_by_key(|thing| thing.id);
        things
    }

    /// Adds the trees of a forest to a square that has its rocks.
    fn grow_forest(&self, terrain: &Terrain, square: Square, sheet: &Sheet, forest: &Forest, things: &mut Vec<Thing>) {
        let rocks = things.len();
        let cell = SQUARE / f64::from(FOREST_ACROSS);
        let to_corner = 0.71 * SQUARE;
        let river_reach = f64::from(forest.rules().river.1) + RIVER_HALF;
        let touches = |reach: f64| {
            terrain.watercourses().is_some_and(|waters| waters.touches(square_middle(square), to_corner + reach))
        };
        let by_river = touches(river_reach);
        let by_water = by_river && touches(1.0);
        let shore = self.rules.growth.shore;
        for i in 0..FOREST_ACROSS {
            for j in 0..FOREST_ACROSS {
                let draw =
                    Draw { seed: self.seed ^ 0xF0E5, gx: square.0 * FOREST_ACROSS + i, gz: square.1 * FOREST_ACROSS + j };
                let place = |salt: u32| {
                    DVec2::new(
                        (f64::from(draw.gx) + f64::from(draw.chance(salt))) * cell,
                        (f64::from(draw.gz) + f64::from(draw.chance(salt + 1))) * cell,
                    )
                };
                let at = place(1);
                let site = sheet.at(at.x, at.y);
                if site.height < shore - WELL_ABOVE {
                    continue;
                }
                let mut ground = Footing::from(&site);
                if by_river {
                    ground.river = river_near(terrain, at, river_reach);
                }
                let stand = forest.stand(at.x, at.y, &ground);
                let free = |at: DVec2| {
                    ((!by_water && site.height > shore + WELL_ABOVE) || dry(terrain, at, shore))
                        && !things[..rocks].iter().any(|rock| rock.at.distance(at) < rock.radius() + 0.5)
                };
                let mut found: [Option<(DVec2, Species, f32)>; FOREST_LAYERS as usize] = [None; _];
                if draw.chance(3) < forest.chance(at.x, at.y, &stand) && free(at) {
                    // Neighbours tend to be of a kind.
                    let r = forest.rules();
                    let like = if draw.chance(4) < r.alike {
                        let patch = |v: f64| (v / r.alike_scale).floor() as i32;
                        Draw { seed: self.seed ^ 0xF0E6, gx: patch(at.x), gz: patch(at.y) }.chance(1)
                    } else {
                        draw.chance(5)
                    };
                    let (species, size) = forest.pick(&stand, like, draw.chance(8), draw.chance(9), draw.chance(7));
                    found[0] = Some((at, species, size));
                }
                for (layer, found) in found.iter_mut().enumerate().skip(1) {
                    let salt = 10 * layer as u32;
                    if let Some((species, size)) = forest.under(&stand, draw.chance(salt), draw.chance(salt + 1)) {
                        let at = place(salt + 2);
                        if free(at) {
                            *found = Some((at, species, size));
                        }
                    }
                }
                for (layer, (at, species, size)) in found.into_iter().enumerate().filter_map(|(n, f)| Some((n, f?))) {
                    let slot = SLOTS + ((i * FOREST_ACROSS + j) * FOREST_LAYERS) as u16 + layer as u16;
                    let turn = draw.chance(6 + 10 * layer as u32) * TAU;
                    let stage = Stage::Tree(TreeStage::Standing);
                    things.push(Thing { id: ThingId { square, slot }, kind: Kind::Tree(species), at, size, turn, stage });
                }
            }
        }
    }

    /// The tree that grows at a candidate's place in the scattered woods, if one does.
    fn tree_at(&self, draw: Draw, at: DVec2, site: &Site) -> Option<Species> {
        let g = &self.rules.growth;
        let pattern = |scale: f64, salt: u32| noise::perlin(at.x / scale, at.y / scale, self.seed ^ salt);
        let steep = steepness(site.slope());
        let thick = woods(at.x, at.y, site.height, steep);

        // Woods: thick clumps with gaps between, and an edge the clumps push in and out.
        // The push dies away where there is no wood at all, and in the heart of one.
        let lumps = pattern(g.clump_scale, 0x7E01);
        let edge = 4.0 * thick * (1.0 - thick);
        let clump = smoothstep(-0.30, 0.20, lumps);
        let inside = (thick + g.ragged * 1.6 * lumps * edge).clamp(0.0, 1.0);
        let wooded = inside * g.thickest * (g.gap + (1.0 - g.gap) * clump);
        // Open country: a tree by itself here and there, and small copses.
        let copse = smoothstep(g.copse_at.0, g.copse_at.1, pattern(g.copse_scale, 0x7E02));
        let open = (1.0 - thick) * room(site.height, steep) * (g.lone + g.copse * copse);
        let roll = draw.chance(3);
        if roll >= wooded + open {
            return None;
        }
        let in_wood = roll < wooded;
        let alone = !in_wood && copse < 0.05;

        let wet = {
            let shore = 1.0 - smoothstep(4.0, 30.0, site.height);
            let bottom = smoothstep(1.0, 7.0, site.hollow) * (1.0 - smoothstep(150.0, 320.0, site.height));
            shore.max(bottom)
        };
        let high = smoothstep(200.0, 500.0, site.height);
        if draw.chance(8) < g.snags + g.high_snags * high {
            return Some(Species::Snag);
        }
        // Conifers take over as the ground rises, and keep out of the wet. Neighbours
        // tend to be of a kind.
        let stand = pattern(260.0, 0x7E03);
        let conifers = 0.15 + 0.75 * ((site.height - 120.0) / 260.0).clamp(0.0, 1.0);
        let conifer = draw.chance(4) < (conifers + 0.25 * stand) * (1.0 - 0.6 * wet);
        let young = if in_wood { g.saplings + g.edge_saplings * edge.max(1.0 - clump) } else { g.saplings };
        if draw.chance(9) < young {
            return Some(if conifer { Species::SaplingConifer } else { Species::SaplingBroadleaf });
        }
        let pick = draw.chance(5);
        Some(if conifer {
            // Pines on thin dry earth, tall firs where it is deep and sheltered.
            let pines = 0.12 + 0.45 * (1.0 - smoothstep(0.5, 2.5, site.soil)) + if alone { 0.25 } else { 0.0 };
            let tall = 0.30 * (1.0 - high);
            if pick < pines {
                Species::Pine
            } else if pick < pines + tall {
                Species::TallConifer
            } else {
                Species::Conifer
            }
        } else if alone {
            // With light all round, a tree spreads.
            match pick {
                p if p < 0.55 => Species::WideBroadleaf,
                p if p < 0.80 => Species::Broadleaf,
                p if p < 0.90 => Species::Birch,
                _ => Species::SmallBroadleaf,
            }
        } else {
            // Birches come first at the edges and stand in the wet, with alder and willow.
            let birch = 0.10 + 0.20 * wet + 0.15 * edge + 0.15 * high;
            let small = 0.18 + 0.25 * wet;
            let wide = 0.10 * (1.0 - wet);
            if pick < birch {
                Species::Birch
            } else if pick < birch + small {
                Species::SmallBroadleaf
            } else if pick < birch + small + wide {
                Species::WideBroadleaf
            } else {
                Species::Broadleaf
            }
        })
    }

    /// The form, size and turn of the rock at a candidate's place, if there is one.
    fn rock_at(&self, draw: Draw, at: DVec2, site: &Site) -> Option<(Form, f32, f32)> {
        let r = &self.rules.scatter;
        let slope = site.slope();
        let steep = smoothstep(r.steep_at.0, r.steep_at.1, slope);
        let high = smoothstep(r.high_at.0, r.high_at.1, site.height);
        let foot = smoothstep(r.steep_at.0, r.steep_at.1, site.overhead) * (1.0 - steep);
        // Fields are patches; strings are the thin lines where another noise crosses zero.
        let scale = r.field_scale;
        let patch = smoothstep(r.field_at.0, r.field_at.1, noise::perlin(at.x / scale, at.y / scale, self.seed ^ 0x7E11));
        let line = noise::perlin(at.x / (1.5 * scale), at.y / (1.5 * scale), self.seed ^ 0x7E12);
        let field = patch.max(1.0 - smoothstep(0.02, 0.10, line.abs()));
        let share = r.meadow
            + r.steep * steep
            + field * (r.steep_field * steep + r.foot_field * foot + r.high_field * high * (1.0 - steep));
        if draw.chance(3) >= share {
            return None;
        }
        let size = draw.between(7, r.size);
        if site.soil <= r.outcrop_soil && slope >= r.outcrop_slope && draw.chance(4) < r.outcrops {
            // The ledge lies along the hillside with its face downhill.
            let turn = (-site.rise.0).atan2(site.rise.1) + draw.between(6, (-0.25, 0.25));
            return Some((Form::Outcrop, size, turn.rem_euclid(TAU)));
        }
        let form = match draw.chance(5) {
            p if p < r.large => Form::LargeBoulder,
            p if p < r.large + r.slabs => Form::Slab,
            _ => Form::Boulder,
        };
        Some((form, size, draw.chance(6) * TAU))
    }

    // What is there now.

    /// How far along a thing is. An id that names nothing is said to be untouched.
    pub fn stage_of(&self, id: ThingId) -> Stage {
        let step = self.touched.get(&id.square).and_then(|slots| slots.get(&id.slot)).copied().unwrap_or(0);
        let kind = if id.is_tree() { Stage::Tree(TreeStage::Standing) } else { Stage::Rock(RockStage::Whole) };
        kind.at_step(step)
    }

    /// A thing that nature put there, as it is now: None if it is gone or stands on ground
    /// kept clear. In a block of forest that was cut and has come back it is what grew in
    /// its place.
    fn as_it_is(&self, thing: &Thing) -> Option<Thing> {
        let stage = self.stage_of(thing.id);
        if stage.is_gone() || self.is_reserved(thing.id.square, thing.at, thing.radius()) {
            return None;
        }
        let Kind::Tree(species) = thing.kind else { return Some(Thing { stage, ..*thing }) };
        if self.is_cleared(thing) {
            return None;
        }
        let Some(look) = self.look_at(thing) else { return Some(Thing { stage, ..*thing }) };
        let (species, size, cut) = look.of(species, thing.size)?;
        let stage = stage.at_step(stage.step().max(cut as u8));
        Some(Thing { kind: Kind::Tree(species), size, stage, ..*thing })
    }

    /// Whether a tree stood on ground that people now keep open, and is not one of the few
    /// left there.
    fn is_cleared(&self, tree: &Thing) -> bool {
        self.woodland.is_open(tree.at) && {
            let (square, slot) = (tree.id.square, i32::from(tree.id.slot));
            let draw = Draw { seed: self.seed ^ 0xF0E7, gx: square.0 * 64 + slot / 64, gz: square.1 * 64 + slot % 64 };
            draw.chance(1) >= self.rules.regrowth.lone
        }
    }

    /// What has become of the block of forest a tree is in, if it was ever cut.
    fn look_at(&self, tree: &Thing) -> Option<Look> {
        let felled = self.woodland.felled(tree.id.square, block_of(tree.at))?;
        Some(self.rules.regrowth.look(felled, self.woodland.year))
    }

    /// The stages done by now to a thing as somebody found it earlier: none if it is gone.
    fn step_now(&self, thing: &Thing) -> Option<u8> {
        let step = self.stage_of(thing.id).step().max(thing.stage.step());
        if step >= 3 || self.is_reserved(thing.id.square, thing.at, thing.radius()) {
            return None;
        }
        let Kind::Tree(species) = thing.kind else { return Some(step) };
        if self.is_cleared(thing) {
            return None;
        }
        match self.look_at(thing) {
            Some(Look::Bare) => None,
            Some(Look::Stumps) => species.has_timber().then_some(step.max(TreeStage::Stump as u8)),
            _ => Some(step),
        }
    }

    fn is_reserved(&self, square: Square, at: DVec2, margin: f64) -> bool {
        self.reserved.get(&square).is_some_and(|patches| patches.iter().any(|patch| patch.touches(at, margin)))
    }

    fn collect(&self, terrain: &Terrain, squares: &[Square], test: impl Fn(&Thing) -> bool) -> Vec<Thing> {
        let mut found = Vec::new();
        for &square in squares {
            let things = self.square(terrain, square);
            found.extend(things.iter().filter(|thing| test(thing)).filter_map(|thing| self.as_it_is(thing)));
        }
        found
    }

    /// Everything in a square that is not gone, in order of id. For the squares near a
    /// point see [`crate::squares::squares_near`].
    pub fn things_in(&self, terrain: &Terrain, square: Square) -> Vec<Thing> {
        self.collect(terrain, &[square], |_| true)
    }

    /// One thing, unless there is no such thing or it is gone.
    pub fn get(&self, terrain: &Terrain, id: ThingId) -> Option<Thing> {
        let things = self.square(terrain, id.square);
        let at = things.binary_search_by_key(&id, |thing| thing.id).ok()?;
        self.as_it_is(&things[at])
    }

    /// Everything alongside a stretch of `segment`, from one distance along it to another,
    /// that comes within `half_width` metres of the centreline: a tree by its trunk, a rock
    /// by any part of it. What lies beyond either end of the segment is not alongside it.
    /// In order of id.
    pub fn along(&self, terrain: &Terrain, segment: &Segment, stretch: (f64, f64), half_width: f64) -> Vec<Thing> {
        let squares = squares_along(segment, stretch, half_width + WIDEST);
        self.collect(terrain, &squares, |thing| {
            let (s, beyond) = segment.project(thing.at);
            beyond == Beyond::Within
                && s >= stretch.0
                && s <= stretch.1
                && thing.at.distance(segment.point(s)) <= half_width + thing.radius()
        })
    }

    /// Everything that touches a rectangle of ground. In order of id.
    pub fn within(&self, terrain: &Terrain, patch: &Patch) -> Vec<Thing> {
        self.collect(terrain, &patch.squares(), |thing| patch.touches(thing.at, thing.radius()))
    }

    /// How many things have been touched and are held in memory.
    pub fn touched(&self) -> usize {
        self.touched.values().map(BTreeMap::len).sum()
    }

    // Changing it.

    /// Brings one thing to a stage, through every stage between, and answers with the
    /// work that took. Nothing happens if it is that far already, if the stage belongs
    /// to the other kind of thing, or if there is no such thing.
    pub fn advance(&mut self, terrain: &Terrain, id: ThingId, to: Stage) -> Work {
        match self.get(terrain, id) {
            Some(thing) => self.advance_all(&[thing], to),
            None => Work::default(),
        }
    }

    /// Brings everything that [`Cover::along`] finds to a stage: trees or rocks, as the
    /// stage is one of a tree or of a rock.
    pub fn advance_along(
        &mut self,
        terrain: &Terrain,
        segment: &Segment,
        stretch: (f64, f64),
        half_width: f64,
        to: Stage,
    ) -> Work {
        let things = self.along(terrain, segment, stretch, half_width);
        self.advance_all(&things, to)
    }

    /// Brings everything that [`Cover::within`] finds to a stage.
    pub fn advance_within(&mut self, terrain: &Terrain, patch: &Patch, to: Stage) -> Work {
        let things = self.within(terrain, patch);
        self.advance_all(&things, to)
    }

    /// Brings a thing found earlier on to having `step` stages done, if it is still there
    /// and not that far already, and adds what that took to `work`. Quicker than
    /// [`Cover::advance`], which has to find it.
    pub(crate) fn bring(&mut self, thing: &Thing, step: u8, work: &mut Work) {
        if let Some(now) = self.step_now(thing)
            && now < step
        {
            self.touched.entry(thing.id.square).or_default().insert(thing.id.slot, step);
            self.changes.insert(thing.id.square);
            work.note_thing(thing, now, step);
        }
    }

    fn advance_all(&mut self, things: &[Thing], to: Stage) -> Work {
        for thing in things {
            if thing.stage.same_kind(to) && thing.stage.step() < to.step() {
                self.touched.entry(thing.id.square).or_default().insert(thing.id.slot, to.step());
                self.changes.insert(thing.id.square);
            }
        }
        Work::to_bring(things, to)
    }

    /// Marks ground as a town's or a works': nothing stands on it, and nothing need be
    /// cleared from it. Reserving the same ground again changes nothing.
    pub fn reserve(&mut self, patch: Patch) {
        for square in patch.squares() {
            let patches = self.reserved.entry(square).or_default();
            if !patches.contains(&patch) {
                patches.push(patch);
                self.changes.insert(square);
            }
        }
    }

    // The forest at large.

    /// The ground at the middle of each block of a square, and what nature grew there. Read
    /// from heights 60 m apart, which is far quicker than growing the trees.
    fn blocks_of(&self, terrain: &Terrain, square: Square) -> Arc<Blocks> {
        self.blocks.get(terrain.ground_key(), square, || {
            // Two more each way than there are blocks, to tell hollows by.
            const MORE: i32 = 2;
            const WIDE: i32 = BLOCKS_ACROSS + 2 * MORE;
            let cell = f64::from(crate::terrain::CELL);
            let sample = |square: i32, i: i32| {
                ((f64::from(square) * SQUARE + (f64::from(i - MORE) + 0.5) * BLOCK) / cell).round() as i32
            };
            let mut heights = [0.0f32; (WIDE * WIDE) as usize];
            for x in 0..WIDE {
                for z in 0..WIDE {
                    heights[(x * WIDE + z) as usize] = terrain.untouched_sample(sample(square.0, x), sample(square.1, z));
                }
            }
            let river_reach = self.forest().map_or(0.0, |forest| f64::from(forest.rules().river.1) + RIVER_HALF);
            let by_river = terrain
                .watercourses()
                .is_some_and(|waters| waters.touches(square_middle(square), 0.71 * SQUARE + river_reach));
            std::array::from_fn(|n| {
                let at = block_middle(square, n as u8);
                let (x, z) = (n as i32 / BLOCKS_ACROSS + MORE, n as i32 % BLOCKS_ACROSS + MORE);
                let height = |dx: i32, dz: i32| heights[((x + dx) * WIDE + z + dz) as usize];
                let own = height(0, 0);
                if own < SEA_LEVEL + self.rules.growth.shore
                    || (by_river && terrain.water_over(at.x, at.y, own).is_some())
                {
                    return (0.0, 0.0);
                }
                let run = 2.0 * BLOCK as f32;
                let rise = ((height(1, 0) - height(-1, 0)) / run, (height(0, 1) - height(0, -1)) / run);
                let around = 0.25 * (height(2, 0) + height(-2, 0) + height(0, 2) + height(0, -2));
                // The usual look round is 100 m and this is 120; a bowl's depth goes by the
                // square of its width.
                let hollow = (around - own) * (100.0f32 / 120.0).powi(2);
                let mut site = Site { height: own, rise, hollow, overhead: 0.0, soil: 0.0 };
                site.soil = self.geology.soil(&site, at.x, at.y);
                let mut ground = Footing::from(&site);
                if by_river {
                    ground.river = river_near(terrain, at, river_reach);
                }
                let stand = self.woodland.natural(at.x, at.y, &ground);
                (stand.canopy, stand.timber)
            })
        })
    }

    /// The canopy and the timber, in cubic metres, that stand in a block now.
    fn block_now(&self, terrain: &Terrain, square: Square, block: u8) -> (f32, f64) {
        let at = block_middle(square, block);
        // Asked first, since it is quick and spares working out ground long since cut.
        let ((canopy, timber, _), _) = self.woodland.left_at(at);
        if canopy <= 0.0 || self.is_reserved(square, at, 0.0) {
            return (0.0, 0.0);
        }
        let grew = self.blocks_of(terrain, square)[usize::from(block)];
        (grew.0 * canopy, f64::from(grew.1 * timber) * BLOCK_HECTARES)
    }

    /// Whether a block's timber is worth cutting it for.
    fn worth_cutting(&self, timber: f64) -> bool {
        timber > 0.0 && timber >= f64::from(self.rules.regrowth.least_timber) * BLOCK_HECTARES
    }

    /// Cubic metres of timber standing now within so many metres of a place, in blocks worth
    /// cutting: just what [`Cover::fell`] could take there. It goes by what grows in each
    /// 60 m block and counts no single trees, so those the railway has felled still count.
    pub fn timber_within(&self, terrain: &Terrain, around: DVec2, radius: f64) -> f64 {
        let reach = DVec2::splat(radius);
        let mut timber = 0.0;
        for square in squares_between(around - reach, around + reach) {
            if square_middle(square).distance(around) > radius + 0.71 * SQUARE {
                continue;
            }
            for block in 0..BLOCKS as u8 {
                if block_middle(square, block).distance(around) <= radius {
                    let here = self.block_now(terrain, square, block).1;
                    if self.worth_cutting(here) {
                        timber += here;
                    }
                }
            }
        }
        timber
    }

    /// Cuts forest round a place, the nearest first, until there is as much as was wanted or
    /// no more within `reach` metres, and answers with what was cut. Whole blocks of 60 m are
    /// cut, so it may be up to a block more than was asked for: whoever keeps count should
    /// carry the difference over. `year` is when it is done; if it is later than the cover's
    /// own ([`Cover::set_year`]) that moves on to it. A block cut to be `kept_open`, for a
    /// town's new ground or a farm's, never comes back.
    pub fn fell(
        &mut self,
        terrain: &Terrain,
        around: DVec2,
        reach: f64,
        want: Want,
        year: i32,
        kept_open: bool,
    ) -> Cut {
        if year > self.woodland.year {
            self.set_year(year);
        }
        let mut cut = Cut::default();
        let enough = |cut: &Cut| match want {
            Want::Timber(timber) => cut.timber >= timber,
            Want::Hectares(hectares) => cut.hectares >= hectares,
        };
        let home = square_of(around);
        // Ring by ring of squares, holding back blocks that something in the next ring might
        // be nearer than.
        let mut waiting: Vec<(f64, Square, u8)> = Vec::new();
        let mut ring = 0;
        while !enough(&cut) && (f64::from(ring - 1) * SQUARE <= reach || !waiting.is_empty()) {
            for square in ring_round(home, ring) {
                for block in 0..BLOCKS as u8 {
                    let away = block_middle(square, block).distance(around);
                    if away <= reach {
                        waiting.push((away, square, block));
                    }
                }
            }
            let near = f64::from(ring) * SQUARE;
            ring += 1;
            waiting.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then_with(|| (b.1, b.2).cmp(&(a.1, a.2))));
            while waiting.last().is_some_and(|next| next.0 <= near) && !enough(&cut) {
                let Some((_, square, block)) = waiting.pop() else { break };
                let (canopy, timber) = self.block_now(terrain, square, block);
                let take = match want {
                    Want::Timber(_) => self.worth_cutting(timber),
                    Want::Hectares(_) => canopy >= self.rules.regrowth.wooded,
                };
                if !take {
                    continue;
                }
                let fellings = Arc::make_mut(&mut self.woodland.fellings);
                fellings.entry(square).or_default().insert(block, Felled { year, kept_open });
                cut.timber += timber;
                cut.hectares += BLOCK_HECTARES;
                self.changes.insert(square);
                self.revision += 1;
                self.revised.insert(region_of(square), self.revision);
            }
        }
        cut
    }

    /// Tells the cover what year it is, by which cut forest comes back. The squares where that
    /// changes anything are logged. Saved with the game.
    pub fn set_year(&mut self, year: i32) {
        let before = std::mem::replace(&mut self.woodland.year, year);
        if before == year {
            return;
        }
        let other: Vec<Square> = (self.woodland.fellings.iter())
            .filter(|(_, blocks)| blocks.values().any(|felled| self.woodland.looks_other(*felled, before, year)))
            .map(|(square, _)| *square)
            .collect();
        self.revision += 1;
        self.revised.extend(other.iter().map(|square| (region_of(*square), self.revision)));
        self.changes.extend(other);
    }

    /// The year it was last told.
    pub fn year(&self) -> i32 {
        self.woodland.year
    }

    /// Hands over the towns and works that keep ground open, in place of those before. Not
    /// saved: hand them over again when a game is loaded, and whenever they have grown.
    pub fn set_openings(&mut self, discs: Vec<Opening>) {
        let mut openings = Openings::clone(&self.woodland.openings);
        openings.set_discs(discs);
        self.reopen(openings);
    }

    /// Hands over how much of the country has been taken up for farms, in place of what was
    /// said before. Not saved, as [`Cover::set_openings`]. Only ground in and next to cells
    /// whose share has moved is logged as changed.
    pub fn set_settled(&mut self, grid: Option<SettledGrid>) {
        let mut openings = Openings::clone(&self.woodland.openings);
        openings.set_grid(grid);
        self.reopen(openings);
    }

    /// The towns and works that keep ground open, as they were handed over.
    pub fn openings(&self) -> &[Opening] {
        self.woodland.openings.discs()
    }

    /// The share of the country taken up for farms, as it was handed over.
    pub fn settled(&self) -> Option<&SettledGrid> {
        self.woodland.openings.grid()
    }

    fn reopen(&mut self, openings: Openings) {
        let before = std::mem::replace(&mut self.woodland.openings, Arc::new(openings));
        let now = &self.woodland.openings;
        let mut regions = HashSet::new();
        for (low, high) in before.differences(now) {
            let (low, high) = (region_of(square_of(low)), region_of(square_of(high)));
            regions.extend((low.0..=high.0).flat_map(|x| (low.1..=high.1).map(move |z| (x, z))));
        }
        if regions.is_empty() {
            return;
        }
        self.revision += 1;
        // Squares nobody has asked for have never been drawn, and need not be drawn again.
        let asked = self.asked.list().into_iter().filter(|square| regions.contains(&region_of(*square)));
        self.changes.extend(asked.filter(|square| before.differ_in(now, *square, self.seed)));
        self.revised.extend(regions.into_iter().map(|region| (region, self.revision)));
    }

    /// Counts up with every change to the forest at large: cutting, regrowth, new openings
    /// or a new forest. Trees taken out for the railway do not count.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Where the forest at large has changed since [`Cover::revision`] was `seen`. Any number
    /// of readers may ask, each with its own count.
    pub fn changed_since(&self, seen: u64) -> Changed {
        if seen < self.remade {
            return Changed::Everywhere;
        }
        Changed::Regions(self.revised.iter().filter(|(_, at)| **at > seen).map(|(region, _)| *region).collect())
    }

    /// The squares changed since the last call, for whoever draws them. Of those where only
    /// the forest at large has changed, it names the ones whose trees have been asked for.
    pub fn take_changes(&mut self) -> Vec<Square> {
        std::mem::take(&mut self.changes).into_iter().collect()
    }
}

/// Half the width, in metres, of the widest river whose damp banks are looked for.
const RIVER_HALF: f64 = 300.0;

/// Metres from a place to the edge of the nearest river, or infinity if there is none in reach.
fn river_near(terrain: &Terrain, at: DVec2, reach: f64) -> f32 {
    let nearest = terrain.watercourses().and_then(|waters| waters.nearest_river(at, reach));
    nearest.map_or(f32::INFINITY, |(_, river)| (river.at.distance(at) as f32 - 0.5 * river.width).max(0.0))
}

/// The squares `ring` steps out from one, corners included.
fn ring_round(home: Square, ring: i32) -> impl Iterator<Item = Square> {
    (-ring..=ring).flat_map(move |x| {
        // Whole columns at the two sides, and only the ends of those between.
        let step = if x.abs() == ring { 1 } else { (2 * ring).max(1) };
        (-ring..=ring).step_by(step as usize).map(move |z| (home.0 + x, home.1 + z))
    })
}

/// The squares that anything within `reach` metres of a stretch of `segment` may be in, in
/// order and each once.
fn squares_along(segment: &Segment, stretch: (f64, f64), reach: f64) -> Vec<Square> {
    let stretch = (stretch.0.max(0.0), stretch.1.min(segment.length));
    let length = stretch.1 - stretch.0;
    if length < 0.0 {
        return Vec::new();
    }
    let pieces = (length / 60.0).ceil().max(1.0);
    let step = length / pieces;
    // How far the curve swings out between the ends of a piece.
    let margin = DVec2::splat(reach + step * step * segment.curvature.abs() / 8.0 + 0.01);
    let mut found = Vec::new();
    let mut from = segment.point(stretch.0);
    for i in 1..=pieces as usize {
        let to = segment.point(stretch.0 + step * i as f64);
        found.extend(squares_between(from.min(to) - margin, from.max(to) + margin));
        from = to;
    }
    found.sort_unstable();
    found.dedup();
    found
}

// The grid the ground is read from fits the squares, and slots fit their number.
const _: () = assert!(SQUARE % STEP == 0.0 && SLOTS > TREE_SLOTS);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::squares::{square_middle, square_of, squares_near};

    const SEED: u32 = 1870;

    fn land() -> (Terrain, Cover) {
        (Terrain::new(SEED), Cover::new(SEED))
    }

    #[test]
    fn a_snapshot_stays_as_the_cover_was() {
        let (terrain, mut cover) = land();
        let square = (-40..40)
            .flat_map(|x| (-40..40).map(move |z| (x, z)))
            .find(|s| cover.things_in(&terrain, *s).iter().filter(|t| t.is_tree()).count() > 50)
            .expect("there is a wood somewhere");
        let tree = *cover.things_in(&terrain, square).iter().find(|t| t.is_tree()).unwrap();
        cover.advance(&terrain, tree.id, Stage::STUMP);
        let (then, copy) = (cover.things_in(&terrain, square), cover.snapshot());
        cover.advance(&terrain, tree.id, Stage::TREE_GONE);
        assert_eq!(copy.things_in(&terrain, square), then);
        assert_ne!(cover.things_in(&terrain, square), then);
    }

    /// Squares spread over the land whose middles lie between two heights, and where every
    /// one of a grid of places passes a test.
    fn squares_where(
        terrain: &Terrain,
        cover: &Cover,
        heights: (f32, f32),
        test: impl Fn(DVec2, &Site) -> bool,
    ) -> Vec<Square> {
        let mut found = Vec::new();
        // High ground is rare enough to be looked for more closely.
        let stride = if heights.0 >= 200.0 { 2 } else { 6 };
        for x in (-130..130).step_by(stride) {
            for z in (-130..130).step_by(stride) {
                let square = (x, z);
                let middle = square_middle(square);
                let height = terrain.untouched_height_at(middle.x, middle.y);
                if height < heights.0 || height > heights.1 {
                    continue;
                }
                let sheet = cover.geology.sheet(terrain, square);
                let all = (0..25).all(|i| {
                    let at = square_middle(square)
                        + DVec2::new(f64::from(i % 5) - 2.0, f64::from(i / 5) - 2.0) * (SQUARE / 4.0 - 1.0);
                    test(at, &sheet.at(at.x, at.y))
                });
                if all {
                    found.push(square);
                }
            }
        }
        // Spread the choice over the whole map.
        let stride = (found.len() / 60).max(1);
        found.into_iter().step_by(stride).take(60).collect()
    }

    /// Trees and rocks to a square, on average.
    fn density(terrain: &Terrain, cover: &Cover, squares: &[Square]) -> (f64, f64) {
        assert!(squares.len() >= 8, "only {} squares to judge by", squares.len());
        let (mut trees, mut rocks) = (0, 0);
        for &square in squares {
            for thing in cover.things_in(terrain, square) {
                if thing.is_tree() { trees += 1 } else { rocks += 1 }
            }
        }
        (f64::from(trees) / squares.len() as f64, f64::from(rocks) / squares.len() as f64)
    }

    fn wooded(at: DVec2, site: &Site) -> f32 {
        woods(at.x, at.y, site.height, steepness(site.slope()))
    }

    /// A curve and a straight, both through places with trees and rocks.
    fn lines() -> [Segment; 3] {
        [
            Segment::straight(DVec2::new(-1200.0, 300.0), DVec2::new(900.0, 1700.0)),
            Segment::tangent_to(DVec2::new(400.0, -900.0), 0.7, DVec2::new(1500.0, 1100.0)).unwrap(),
            Segment::tangent_to(DVec2::new(-300.0, -200.0), 3.0, DVec2::new(-700.0, -1500.0)).unwrap(),
        ]
    }

    #[test]
    fn the_same_things_stand_there_in_any_order_and_after_digging() {
        let (mut terrain, a) = land();
        let b = Cover::new(SEED);
        let squares = squares_near(DVec2::new(3000.0, -2000.0), 1200.0);
        let first: Vec<Vec<Thing>> = squares.iter().map(|s| a.things_in(&terrain, *s)).collect();
        assert!(first.iter().map(Vec::len).sum::<usize>() > 100);
        for ix in 1300..1700 {
            terrain.set_sample(ix, -1000, 900.0);
        }
        let mut second: Vec<Vec<Thing>> = squares.iter().rev().map(|s| b.things_in(&terrain, *s)).collect();
        second.reverse();
        assert_eq!(first, second);
        let other = Cover::new(SEED + 1);
        assert!(squares.iter().zip(&first).any(|(s, things)| other.things_in(&terrain, *s) != *things));
    }

    #[test]
    fn ids_are_in_order_and_find_their_things() {
        let (terrain, cover) = land();
        for square in squares_near(DVec2::ZERO, 900.0) {
            let things = cover.things_in(&terrain, square);
            assert!(things.windows(2).all(|w| w[0].id < w[1].id));
            for thing in things {
                assert_eq!(cover.get(&terrain, thing.id), Some(thing));
                assert_eq!(thing.id.is_tree(), thing.is_tree());
                assert!(thing.stage.is_untouched());
                assert_eq!(square_of(thing.at), square);
                assert!(thing.radius() <= WIDEST);
            }
        }
        let nothing = ThingId { square: (0, 0), slot: SLOTS + 5 };
        assert_eq!(cover.get(&terrain, nothing), None);
    }

    #[test]
    fn nothing_stands_in_the_sea() {
        let (terrain, cover) = land();
        let shore = squares_where(&terrain, &cover, (-50.0, 12.0), |_, site| site.height < 12.0);
        let mut things = 0;
        for square in shore {
            for thing in cover.things_in(&terrain, square) {
                things += 1;
                let least = if thing.is_tree() { 1.5 } else { 0.5 };
                assert!(terrain.height_at(thing.at.x, thing.at.y) >= least, "{thing:?}");
            }
        }
        assert!(things > 0);
    }

    #[test]
    fn trees_are_thick_in_woods_few_in_the_open_and_none_high_up() {
        let (terrain, cover) = land();
        let of = |heights: (f32, f32), test: &dyn Fn(DVec2, &Site) -> bool| {
            density(&terrain, &cover, &squares_where(&terrain, &cover, heights, test)).0
        };
        let thick = of((0.0, 400.0), &|at, site| wooded(at, site) > 0.95);
        let edge = of((0.0, 400.0), &|at, site| wooded(at, site) > 0.05 && wooded(at, site) < 0.8);
        let open = of((5.0, 300.0), &|at, site| wooded(at, site) == 0.0 && site.slope() < 0.2);
        let high = of((550.0, 1000.0), &|_, site| site.height > 550.0);
        println!("trees a square: thick {thick:.1} edge {edge:.1} open {open:.1} high {high:.1}");
        // Before, a thick wood had 0.85 trees to every 400 square metres: 122 a square.
        assert!(thick > 0.9 * 122.4 && thick < 1.5 * 122.4);
        assert!(edge < 0.8 * thick && edge > open);
        assert!(open > 0.5 && open < 0.12 * thick);
        assert!(high < 0.05 * thick);
    }

    #[test]
    fn a_wood_has_clumps_and_gaps() {
        let (terrain, cover) = land();
        let squares = squares_where(&terrain, &cover, (0.0, 400.0), |at, site| wooded(at, site) > 0.95);
        // Trees in each 40 m block, against what an even scatter would give.
        let mut counts = Vec::new();
        for square in squares {
            let mut blocks = [0.0f64; 36];
            for thing in cover.things_in(&terrain, square).iter().filter(|thing| thing.is_tree()) {
                let within = (thing.at - DVec2::new(f64::from(square.0), f64::from(square.1)) * SQUARE) / 40.0;
                blocks[(within.x as usize).min(5) * 6 + (within.y as usize).min(5)] += 1.0;
            }
            counts.extend(blocks);
        }
        let mean = counts.iter().sum::<f64>() / counts.len() as f64;
        let variance = counts.iter().map(|n| (n - mean).powi(2)).sum::<f64>() / counts.len() as f64;
        // If each of a block's 6.25 candidates had the same chance of being a tree.
        let even = mean * (1.0 - mean / 6.25);
        println!("trees a 40 m block: mean {mean:.2}, variance {variance:.2} against {even:.2}");
        assert!(variance > 1.8 * even);
    }

    #[test]
    fn rocks_lie_on_steep_and_high_ground_and_seldom_in_meadows() {
        let (terrain, cover) = land();
        let of = |heights: (f32, f32), test: &dyn Fn(DVec2, &Site) -> bool| {
            density(&terrain, &cover, &squares_where(&terrain, &cover, heights, test)).1
        };
        let steep = of((200.0, 1000.0), &|_, site| site.slope() > 0.35);
        let high = of((500.0, 1000.0), &|_, site| site.height > 450.0);
        let meadow = of((2.0, 150.0), &|_, site| site.slope() < 0.12 && site.overhead == 0.0 && site.height > 2.0);
        println!("rocks a square: steep {steep:.1} high {high:.1} meadow {meadow:.2}");
        assert!(steep > 8.0 && steep < 60.0);
        assert!(high > 4.0 * meadow);
        assert!(meadow > 0.05 && meadow < 1.5);
    }

    #[test]
    fn every_species_and_form_is_met_and_outcrops_stand_on_bedrock() {
        let (terrain, cover) = land();
        let (mut species, mut forms) = (BTreeMap::new(), BTreeMap::new());
        for x in (-130..130).step_by(5) {
            for z in (-130..130).step_by(5) {
                for thing in cover.things_in(&terrain, (x, z)) {
                    match thing.kind {
                        Kind::Tree(kind) => *species.entry(format!("{kind:?}")).or_insert(0) += 1,
                        Kind::Rock(form) => {
                            *forms.entry(format!("{form:?}")).or_insert(0) += 1;
                            assert!(thing.volume() > 0.0);
                            if form == Form::Outcrop {
                                let soil = cover.geology().soil_depth(&terrain, thing.at.x, thing.at.y);
                                assert!(soil <= 0.35, "{soil} m of earth under an outcrop");
                                // Its face looks downhill.
                                let face = thing.at + DVec2::from_angle(f64::from(thing.turn)).perp() * -20.0;
                                let back = thing.at * 2.0 - face;
                                assert!(terrain.height_at(face.x, face.y) < terrain.height_at(back.x, back.y));
                            }
                        }
                    }
                }
            }
        }
        println!("{species:?} {forms:?}");
        // The ten kinds of the scattered woods; a forest has the rest.
        assert_eq!(species.len(), 10);
        assert_eq!(forms.len(), Form::ALL.len());
        let widest = Form::ALL.iter().map(|form| form.across() * 0.5 * cover.rules().scatter.size.1);
        assert!(widest.fold(0.0, f32::max) <= WIDEST as f32);
    }

    #[test]
    fn conifers_take_over_with_height() {
        let (terrain, cover) = land();
        let share = |low: f32, high: f32| {
            let squares = squares_where(&terrain, &cover, (low, high), |at, s| wooded(at, s) > 0.2);
            let (mut conifers, mut all) = (0.0, 0.0);
            for thing in squares.iter().flat_map(|square| cover.things_in(&terrain, *square)) {
                match thing.kind {
                    Kind::Tree(Species::Conifer | Species::TallConifer | Species::Pine | Species::SaplingConifer) => {
                        conifers += 1.0;
                        all += 1.0;
                    }
                    Kind::Tree(_) => all += 1.0,
                    Kind::Rock(_) => {}
                }
            }
            assert!(all > 100.0, "only {all} trees between {low} and {high} m");
            conifers / all
        };
        let (low, high) = (share(5.0, 120.0), share(300.0, 480.0));
        println!("conifers: {low:.2} low down, {high:.2} high up");
        assert!(low < 0.3 && high > 0.55);
    }

    #[test]
    fn what_is_along_a_line_agrees_with_looking_at_everything() {
        let (terrain, cover) = land();
        let everything: Vec<Thing> = {
            let mut squares = squares_near(DVec2::new(100.0, 100.0), 2500.0);
            squares.sort_unstable();
            squares.iter().flat_map(|square| cover.things_in(&terrain, *square)).collect()
        };
        for segment in lines() {
            for (stretch, half_width) in
                [((0.0, segment.length), 13.0), ((200.0, 230.0), 13.0), ((333.0, 1200.0), 60.0), ((0.0, 5.0), 5.0)]
            {
                let mut expected = Vec::new();
                for thing in &everything {
                    // The nearest of many points along the whole segment, found without `project`.
                    let near = |from: f64, to: f64, n: i32| {
                        (0..=n)
                            .map(|i| from + (to - from) * f64::from(i) / f64::from(n))
                            .min_by(|a, b| {
                                segment.point(*a).distance(thing.at).total_cmp(&segment.point(*b).distance(thing.at))
                            })
                            .unwrap()
                    };
                    let rough = near(0.0, segment.length, 300);
                    let step = segment.length / 300.0;
                    if segment.point(rough).distance(thing.at) > half_width + WIDEST + step {
                        continue;
                    }
                    let s = near((rough - step).max(0.0), (rough + step).min(segment.length), 4000);
                    let inside = s > 0.0 && s < segment.length && s >= stretch.0 && s <= stretch.1;
                    if inside && segment.point(s).distance(thing.at) <= half_width + thing.radius() {
                        expected.push(thing.id);
                    }
                }
                let found: Vec<ThingId> =
                    cover.along(&terrain, &segment, stretch, half_width).iter().map(|thing| thing.id).collect();
                assert_eq!(found, expected);
            }
        }
    }

    #[test]
    fn stages_only_move_forward_and_are_remembered() {
        let (terrain, mut cover) = land();
        let near = squares_near(DVec2::ZERO, 2000.0);
        let find = |cover: &Cover, tree: bool| {
            near.iter().flat_map(|s| cover.things_in(&terrain, *s)).find(|thing| thing.is_tree() == tree).unwrap()
        };
        let (tree, rock) = (find(&cover, true), find(&cover, false));

        let work = cover.advance(&terrain, tree.id, Stage::STUMP);
        assert_eq!((work.trees(), work.haul.iter().sum::<u32>(), work.stumps()), (1, 1, 0));
        assert_eq!(cover.stage_of(tree.id), Stage::STUMP);
        // Not back, not twice, and not to a rock's stage.
        for to in [Stage::Tree(TreeStage::Standing), Stage::FELLED, Stage::STUMP, Stage::ROCK_GONE] {
            assert!(cover.advance(&terrain, tree.id, to).is_nothing());
            assert_eq!(cover.stage_of(tree.id), Stage::STUMP);
        }
        assert_eq!(cover.get(&terrain, tree.id).unwrap().stage, Stage::STUMP);
        assert_eq!(cover.advance(&terrain, tree.id, Stage::TREE_GONE).stumps(), 1);
        assert_eq!(cover.get(&terrain, tree.id), None);
        assert!(cover.stage_of(tree.id).is_gone());

        assert_eq!(rock.stage.next(), Some(Stage::DRILLED));
        assert_eq!(cover.advance(&terrain, rock.id, Stage::DRILLED).drill.volume, rock.volume());
        assert_eq!(cover.advance(&terrain, rock.id, Stage::BLASTED).blast.count, 1);
        assert_eq!(cover.stage_of(rock.id).next(), Some(Stage::ROCK_GONE));
        assert_eq!(cover.touched(), 2);

        // Remembered when the squares have been worked out afresh, and by a copy.
        let copy = cover.clone();
        cover.grown = Kept::new(4);
        assert_eq!(cover.get(&terrain, tree.id), None);
        assert_eq!(cover.get(&terrain, rock.id).unwrap().stage, Stage::BLASTED);
        assert_eq!(copy.get(&terrain, rock.id).unwrap().stage, Stage::BLASTED);
    }

    #[test]
    fn clearing_a_line_leaves_stumps_and_rubble_beside_it() {
        let (terrain, mut cover) = land();
        // A line with as many rocks in its way as trees.
        let segment = Segment::straight(DVec2::new(5000.0, -2500.0), DVec2::new(6200.0, -2500.0));
        let whole = (0.0, segment.length);
        let before = cover.along(&terrain, &segment, whole, 13.0);
        let quoted = {
            let mut work = Work::to_bring(&before, Stage::STUMP);
            work.add(&Work::to_bring(&before, Stage::BLASTED));
            work
        };
        let mut done = Work::default();
        // In strides, as a railhead goes, each stage on its own.
        let mut at = 0.0;
        while at < segment.length {
            let next = (at + 10.0f64).min(segment.length);
            for to in [Stage::FELLED, Stage::STUMP, Stage::DRILLED, Stage::BLASTED] {
                done.add(&cover.advance_along(&terrain, &segment, (at, next), 13.0, to));
            }
            at = next;
        }
        assert_eq!((done.fell, done.haul, done.grub), (quoted.fell, quoted.haul, quoted.grub));
        assert_eq!((done.drill.count, done.blast.count), (quoted.drill.count, quoted.blast.count));
        assert!((done.drill.volume - quoted.drill.volume).abs() < 1e-6);
        assert!(done.trees() >= 10 && done.drill.count >= 10, "{done:?}");

        for to in [Stage::TREE_GONE, Stage::ROCK_GONE] {
            cover.advance_along(&terrain, &segment, whole, 5.0, to);
        }
        assert!(cover.along(&terrain, &segment, whole, 5.0).is_empty());
        let margin = cover.along(&terrain, &segment, whole, 13.0);
        assert!(!margin.is_empty());
        assert!(margin.iter().all(|thing| thing.stage == Stage::STUMP || thing.stage == Stage::BLASTED));
    }

    #[test]
    fn work_adds_up_and_is_priced_by_the_rules() {
        let (terrain, cover) = land();
        let things: Vec<Thing> =
            squares_near(DVec2::ZERO, 1500.0).iter().flat_map(|s| cover.things_in(&terrain, *s)).collect();
        let (left, right) = things.split_at(things.len() / 3);
        for to in [Stage::TREE_GONE, Stage::ROCK_GONE] {
            let whole = Work::to_bring(&things, to);
            let mut parts = Work::to_bring(left, to);
            parts.add(&Work::to_bring(right, to));
            assert_eq!((whole.fell, whole.grub), (parts.fell, parts.grub));
            assert!((whole.muck.volume - parts.muck.volume).abs() < 1e-6);
        }
        let trees = Work::to_bring(&things, Stage::TREE_GONE);
        assert_eq!(trees.trees() as usize, things.iter().filter(|thing| thing.is_tree()).count());
        let rocks = Work::to_bring(&things, Stage::ROCK_GONE);
        let volume: f64 = things.iter().map(Thing::volume).sum();
        assert!((rocks.drill.volume - volume).abs() < 1e-6);

        let rules = ClearingRules::default();
        let rock = Work::in_rock(100.0).toil(&rules);
        // Two hours to drill, a fifth to fire and 1.8 to muck out each cubic metre.
        assert!((rock.man_hours - 400.0).abs() < 1e-9);
        assert!((rock.powder - 40.0).abs() < 1e-9 && (rock.dollars - 18.0).abs() < 1e-9);
        let big = Work { fell: [0, 0, 0, 2, 0, 0], ..Work::default() }.toil(&rules);
        assert_eq!(big, Toil { man_hours: 8.0, dollars: 0.0, powder: 0.0 });

        // Better drills cut the drilling and nothing else.
        let better = ClearingRules { equipment: Equipment { drilling: 4.0, ..Equipment::default() }, ..rules };
        let faster = Work::in_rock(100.0).toil(&better);
        assert!((faster.man_hours - 250.0).abs() < 1e-9);
        assert_eq!(faster.powder, rock.powder);
    }

    #[test]
    fn nothing_stands_on_reserved_ground() {
        let (terrain, mut cover) = land();
        let yard = Patch { middle: DVec2::new(230.0, -470.0), heading: 0.6, half: DVec2::new(180.0, 70.0) };
        let there = cover.within(&terrain, &yard);
        assert!(!there.is_empty());
        let near = squares_near(yard.middle, 800.0);
        let all = |cover: &Cover| near.iter().flat_map(|s| cover.things_in(&terrain, *s)).collect::<Vec<Thing>>();
        let before = all(&cover);
        cover.reserve(yard);
        // What touches the yard is gone; the rest is as it was, under the same ids.
        assert!(cover.within(&terrain, &yard).is_empty());
        let expected: Vec<Thing> = before.iter().filter(|thing| !there.contains(thing)).copied().collect();
        assert_eq!(all(&cover), expected);
        assert_eq!(before.len() - expected.len(), there.len());
        assert_eq!(cover.get(&terrain, there[0].id), None);
        assert!(cover.advance(&terrain, there[0].id, there[0].stage.next().unwrap()).is_nothing());

        let changed = cover.take_changes();
        assert!(there.iter().all(|thing| changed.contains(&thing.id.square)));
        cover.reserve(yard);
        assert!(cover.take_changes().is_empty());
    }

    #[test]
    fn a_saved_cover_keeps_its_fellings_and_is_given_its_forest_again() {
        let terrain = Terrain::open(SEED);
        let forest = Arc::new(Forest::new(SEED, &logistically_core::Steady::default()));
        let mut cover = Cover::new(SEED).with_forest(forest.clone());
        let at = DVec2::new(3000.0, -2000.0);
        assert!(cover.fell(&terrain, at, 3000.0, Want::Timber(3000.0), 1871, false).timber >= 3000.0);
        assert!(cover.fell(&terrain, at, 3000.0, Want::Hectares(8.0), 1873, true).hectares >= 8.0);
        cover.set_year(1884);
        let saved = SavedCover::from(cover.clone());
        assert_eq!(saved.fellings, *cover.woodland.fellings);
        let back = Cover::from(saved);
        assert!(back.forest().is_none());
        assert_eq!(back.year(), 1884);
        let back = back.with_forest(forest);
        for square in squares_near(at, 2000.0) {
            assert_eq!(back.things_in(&terrain, square), cover.things_in(&terrain, square));
        }
    }

    #[test]
    fn a_patch_reaches_as_far_as_its_sides() {
        let patch = Patch { middle: DVec2::ZERO, heading: std::f64::consts::FRAC_PI_2, half: DVec2::new(20.0, 5.0) };
        assert!(patch.touches(DVec2::new(4.9, 19.9), 0.0));
        assert!(!patch.touches(DVec2::new(19.9, 4.9), 0.0));
        assert!(patch.touches(DVec2::new(7.9, 0.0), 3.0));
        // Corners are rounded off.
        assert!(!patch.touches(DVec2::new(7.9, 22.9), 3.0));
    }

    #[test]
    fn the_change_log_names_the_squares_that_changed() {
        let (terrain, mut cover) = land();
        let segment = lines()[1];
        assert!(cover.take_changes().is_empty());
        let stretch = (100.0, 900.0);
        let mut expected: Vec<Square> =
            cover.along(&terrain, &segment, stretch, 13.0).iter().filter(|t| t.is_tree()).map(|t| t.id.square).collect();
        expected.dedup();
        assert!(!expected.is_empty());
        cover.advance_along(&terrain, &segment, stretch, 13.0, Stage::FELLED);
        assert_eq!(cover.take_changes(), expected);
        // Felling what is already felled changes nothing.
        cover.advance_along(&terrain, &segment, stretch, 13.0, Stage::FELLED);
        assert!(cover.take_changes().is_empty());
    }

    /// Prints what the queries cost. The bounds are loose, so that a busy machine passes.
    #[test]
    fn a_long_line_is_quick_to_survey() {
        use std::time::Instant;
        let (terrain, cover) = land();
        let segment = Segment::tangent_to(DVec2::new(-1000.0, -900.0), 0.5, DVec2::new(1200.0, 700.0)).unwrap();
        let segment = Segment { length: 2500.0, ..segment };
        let ask = || {
            let start = Instant::now();
            let things = cover.along(&terrain, &segment, (0.0, segment.length), 13.0);
            let toil = Work::to_bring(&things, Stage::TREE_GONE).toil(&cover.rules().clearing);
            (start.elapsed().as_secs_f64() * 1e3, things.len(), toil)
        };
        let (cold, count, _) = ask();
        let warm = (0..50).map(|_| ask().0).fold(f64::INFINITY, f64::min);
        let squares = squares_along(&segment, (0.0, segment.length), 13.0 + WIDEST).len();
        println!("2.5 km: {count} things in {squares} squares; {cold:.2} ms the first time, {warm:.3} ms after");
        assert!(warm < 5.0);
        assert!(cold < 250.0);
    }
}
