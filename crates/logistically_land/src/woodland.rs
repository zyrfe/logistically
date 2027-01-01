//! The forest as it is now: what nature grew, less what people keep open and what has been
//! cut, with what has come back.
//!
//! Forest is cut in blocks 60 m across, sixteen to a square of ground, and only the year each
//! block was cut is kept. From that follows how it looks: stumps, then saplings, then young
//! trees that go on growing for most of a century. A block cut to be kept open loses its
//! stumps and stays open.
//!
//! A [`Woodland`] is cheap to copy, so that a map can be painted from one on another thread.
use crate::{
    cover::{GrowthRules, Species, TreeStage, steepness, woods},
    forest::{Biome, Footing, Forest, Stand},
    openings::Openings,
    squares::{SQUARE, Square, SquareMap, square_of},
};
use glam::DVec2;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

/// Blocks along one side of a square.
pub(crate) const BLOCKS_ACROSS: i32 = 4;
pub(crate) const BLOCKS: usize = (BLOCKS_ACROSS * BLOCKS_ACROSS) as usize;
/// Side of a block of forest, in metres.
pub const BLOCK: f64 = SQUARE / BLOCKS_ACROSS as f64;
/// Hectares in a block.
pub const BLOCK_HECTARES: f64 = BLOCK * BLOCK / 10_000.0;

/// How forest is cut and how it comes back. Years are counted from the year a block was cut.
/// All are judgements.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct RegrowthRules {
    /// Until this year there are stumps, and until this one saplings among what is left of
    /// them.
    pub stumps: i32,
    pub saplings: i32,
    /// The year by which trees are their old size again.
    pub grown: i32,
    /// The size of a tree just past being a sapling against its full size.
    pub young: f32,
    /// How many years pass between one change in the look of a growing block and the next.
    pub step: i32,
    /// The years stumps last where ground is kept open.
    pub grubbed: i32,
    /// A block with less timber than this, in cubic metres to the hectare, is not worth
    /// cutting for it.
    pub least_timber: f32,
    /// The least canopy that ground must have to be wooded.
    pub wooded: f32,
    /// The share of trees left standing alone in ground that people keep open.
    pub lone: f32,
}

impl Default for RegrowthRules {
    fn default() -> Self {
        Self {
            stumps: 8,
            saplings: 20,
            grown: 100,
            young: 0.32,
            step: 4,
            grubbed: 4,
            least_timber: 10.0,
            wooded: 0.10,
            lone: 0.02,
        }
    }
}

/// When a block of forest was cut.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(crate) struct Felled {
    pub year: i32,
    /// Whether it was cut to be kept open.
    pub kept_open: bool,
}

/// What has become of a cut block.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Look {
    Stumps,
    /// How far along, from 0 to 1.
    Saplings(f32),
    /// The size of its trees against what they were.
    Young(f32),
    Bare,
}

impl RegrowthRules {
    pub(crate) fn look(&self, felled: Felled, now: i32) -> Look {
        let age = now.saturating_sub(felled.year).max(0);
        if felled.kept_open {
            return if age < self.grubbed { Look::Stumps } else { Look::Bare };
        }
        if age < self.stumps {
            return Look::Stumps;
        }
        let along = |from: i32, to: i32| {
            let step = self.step.max(1);
            let years = (age - from) / step * step;
            (years as f32 / (to - from).max(1) as f32).min(1.0)
        };
        if age < self.saplings {
            Look::Saplings(along(self.stumps, self.saplings))
        } else {
            Look::Young(self.young + (1.0 - self.young) * along(self.saplings, self.grown).powf(0.8))
        }
    }
}

impl Look {
    /// What a tree of the old forest is now: its kind, size and stage. None where nothing of
    /// it is left.
    pub fn of(self, species: Species, size: f32) -> Option<(Species, f32, TreeStage)> {
        let timber = species.has_timber();
        match self {
            Look::Bare => None,
            Look::Stumps => timber.then_some((species, size, TreeStage::Stump)),
            // Brush is soon back.
            Look::Saplings(_) if species == Species::Snag => None,
            Look::Saplings(along) if !timber => Some((species, size * (0.4 + 0.6 * along), TreeStage::Standing)),
            Look::Saplings(along) => Some((species.sapling(), 0.5 + along, TreeStage::Standing)),
            Look::Young(share) if timber => Some((species, size * share, TreeStage::Standing)),
            Look::Young(_) => Some((species, size, TreeStage::Standing)),
        }
    }

    /// What is left of a stand's canopy, timber and stature.
    fn left(self) -> (f32, f32, f32) {
        match self {
            Look::Bare | Look::Stumps => (0.0, 0.0, 0.0),
            Look::Saplings(along) => (0.25 + 0.35 * along, 0.0, 0.15),
            Look::Young(share) => (0.6 + 0.4 * share, share.powi(3), share),
        }
    }

    fn state(self, felled: Felled) -> StandState {
        match self {
            _ if felled.kept_open => StandState::Open,
            Look::Stumps | Look::Bare => StandState::Stumps { cut: felled.year },
            Look::Saplings(_) => StandState::Saplings { cut: felled.year },
            Look::Young(_) => StandState::SecondGrowth { cut: felled.year },
        }
    }
}

/// What people have made of the forest at a place.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StandState {
    /// As nature left it, forest or not.
    Wild,
    /// Kept open: a town, a works, a farm's fields.
    Open,
    /// Cut in the year given, and still stumps.
    Stumps { cut: i32 },
    Saplings { cut: i32 },
    /// Trees again, smaller than they were.
    SecondGrowth { cut: i32 },
}

/// What stands at a place now.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Standing {
    /// As [`Stand::canopy`], [`Stand::stature`] and [`Stand::timber`], as they are now.
    pub canopy: f32,
    pub stature: f32,
    pub timber: f32,
    pub state: StandState,
    /// What nature grew there.
    pub natural: Stand,
}

/// The forest of one land with all that has been done to it in the large: see the module's
/// own words. Trees taken out one by one for the railway are not in it.
#[derive(Clone)]
pub struct Woodland {
    pub(crate) seed: u32,
    pub(crate) growth: GrowthRules,
    pub(crate) regrowth: RegrowthRules,
    pub(crate) forest: Option<Arc<Forest>>,
    pub(crate) openings: Arc<Openings>,
    /// The blocks cut in each square, by [`block_of`].
    pub(crate) fellings: Arc<SquareMap<BTreeMap<u8, Felled>>>,
    pub(crate) year: i32,
}

/// Which block of its square a place is in.
pub(crate) fn block_of(at: DVec2) -> u8 {
    let along = |v: f64| ((v.rem_euclid(SQUARE) / BLOCK) as u8).min(BLOCKS_ACROSS as u8 - 1);
    along(at.x) * BLOCKS_ACROSS as u8 + along(at.y)
}

/// The middle of a block.
pub(crate) fn block_middle(square: Square, block: u8) -> DVec2 {
    let across = BLOCKS_ACROSS as u8;
    DVec2::new(f64::from(square.0), f64::from(square.1)) * SQUARE
        + (DVec2::new(f64::from(block / across), f64::from(block % across)) + 0.5) * BLOCK
}

impl Woodland {
    /// The natural forest it is of; none in a land whose woods are the old scattered ones.
    pub fn forest(&self) -> Option<&Arc<Forest>> {
        self.forest.as_ref()
    }

    /// The year it is seen in.
    pub fn year(&self) -> i32 {
        self.year
    }

    /// What nature grew at a place. With no forest set the answer is made from
    /// [`woods`], the rule those trees grow by.
    pub fn natural(&self, x: f64, z: f64, ground: &Footing) -> Stand {
        match &self.forest {
            Some(forest) => forest.stand(x, z, ground),
            None => self.scattered(x, z, ground.height, steepness(ground.slope)),
        }
    }

    /// As [`Woodland::natural`], knowing only the height of the ground and its steepness:
    /// see [`Forest::stand_on`].
    pub fn natural_on(&self, x: f64, z: f64, height: f32, steepness: f32) -> Stand {
        match &self.forest {
            Some(forest) => forest.stand_on(x, z, height, steepness),
            None => self.scattered(x, z, height, steepness),
        }
    }

    fn scattered(&self, x: f64, z: f64, height: f32, steepness: f32) -> Stand {
        let canopy = woods(x, z, height, steepness);
        // Conifers are the greater part from about here up.
        let biome = if height > 300.0 { Biome::Boreal } else { Biome::Northern };
        let mut mix = [0.0; Biome::COUNT];
        mix[biome as usize] = 1.0;
        let (stature, timber) = (Species::Broadleaf.height(), canopy * self.growth.timber);
        Stand { canopy, stature, timber, biome, mix, vigour: 1.0, gap: 0.0 }
    }

    /// What stands at a place now, given what nature grew there.
    pub fn now(&self, x: f64, z: f64, natural: Stand) -> Standing {
        let at = DVec2::new(x, z);
        let ((canopy, timber, stature), state) = self.left_at(at);
        Standing {
            canopy: natural.canopy * canopy,
            stature: natural.stature * stature,
            timber: natural.timber * timber,
            state,
            natural,
        }
    }

    /// What stands at a point now, knowing only the height of the ground and its steepness.
    /// Whether it is under water is for the caller to know.
    pub fn stand_at(&self, x: f64, z: f64, height: f32, steepness: f32) -> Standing {
        self.now(x, z, self.natural_on(x, z, height, steepness))
    }

    /// The same taken over a square of ground `across` metres wide about a point, for a
    /// picture whose dots are wider than a field or a block of forest: canopy and timber are
    /// what is left on average, and `state` is whatever most of the wild forest has become.
    pub fn stand_about(&self, x: f64, z: f64, height: f32, steepness: f32, across: f64) -> Standing {
        let natural = self.natural_on(x, z, height, steepness);
        let at = DVec2::new(x, z);
        let open = self.openings.share(at, self.seed);
        let mut state = if open >= 0.5 { StandState::Open } else { StandState::Wild };
        // By the block: how much of canopy and timber is lost, and the latest cut.
        let (mut canopy, mut timber, mut cut) = (0.0f32, 0.0f32, 0.0f32);
        let mut last: Option<(i32, StandState)> = None;
        let mut blocks = 1.0;
        if !self.fellings.is_empty() {
            let half = DVec2::splat(0.5 * across.max(BLOCK));
            let (low, high) = (square_of(at - half), square_of(at + half));
            blocks = (f64::from(high.0 - low.0 + 1) * f64::from(high.1 - low.1 + 1)) as f32 * BLOCKS as f32;
            for square in (low.0..=high.0).flat_map(|x| (low.1..=high.1).map(move |z| (x, z))) {
                for felled in self.fellings.get(&square).into_iter().flat_map(BTreeMap::values) {
                    let look = self.regrowth.look(*felled, self.year);
                    let left = look.left();
                    canopy += 1.0 - left.0;
                    timber += 1.0 - left.1;
                    cut += 1.0;
                    if last.is_none_or(|last| felled.year > last.0) {
                        last = Some((felled.year, look.state(*felled)));
                    }
                }
            }
        }
        if let Some((_, latest)) = last
            && open < 0.5
            && cut >= 0.5 * blocks
        {
            state = latest;
        }
        let kept = 1.0 - open * (1.0 - self.regrowth.lone);
        Standing {
            canopy: natural.canopy * kept * (1.0 - canopy / blocks),
            stature: natural.stature,
            timber: natural.timber * kept * (1.0 - timber / blocks),
            state,
            natural,
        }
    }

    /// The share of the land about a place that people keep open, 0 to 1.
    pub fn share_open(&self, x: f64, z: f64) -> f32 {
        self.openings.share(DVec2::new(x, z), self.seed)
    }

    pub(crate) fn is_open(&self, at: DVec2) -> bool {
        !self.openings.is_empty() && self.openings.is_open(at, self.seed)
    }

    pub(crate) fn felled(&self, square: Square, block: u8) -> Option<Felled> {
        self.fellings.get(&square)?.get(&block).copied()
    }

    /// What is left at a place of a stand's canopy, timber and stature, and why.
    pub(crate) fn left_at(&self, at: DVec2) -> ((f32, f32, f32), StandState) {
        if self.is_open(at) {
            return ((self.regrowth.lone, self.regrowth.lone, 1.0), StandState::Open);
        }
        match self.felled(square_of(at), block_of(at)) {
            Some(felled) => {
                let look = self.regrowth.look(felled, self.year);
                (look.left(), look.state(felled))
            }
            None => ((1.0, 1.0, 1.0), StandState::Wild),
        }
    }

    /// Whether the look of a cut block differs between two years.
    pub(crate) fn looks_other(&self, felled: Felled, then: i32, now: i32) -> bool {
        self.regrowth.look(felled, then) != self.regrowth.look(felled, now)
    }
}
