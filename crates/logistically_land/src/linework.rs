//! What is built along a line besides the ground it lies on and its bridges and tunnels:
//! culverts, slopes laid back or held by walls, benches, drains, and shelter from snow and
//! falling rock. Each [`LineWork`] covers a stretch of one edge and is built by the gangs as
//! they come to it: most with the grading, sheds and galleries over the finished rails.
use crate::{
    earthworks::Formation,
    gangs::ManHours,
    practice::Bill,
    rules::{Labour, Rules},
};
use logistically_core::GameTime;
use serde::{Deserialize, Serialize};

/// A kind of work beside, under or over the track.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum WorkKind {
    /// A box of timber, or a barrel of stone, for a small stream under a bank.
    TimberCulvert,
    StoneCulvert,
    /// A cutting in weak ground laid back flatter than usual. What it takes is digging.
    FlatterSlopes,
    /// Walls holding both sides of a cutting nearly upright.
    RetainingWall,
    /// A wall at the foot of a bank on ground too steep for its slope to meet.
    ToeWall,
    /// Steps cut into a hillside for a bank to stand on.
    Benching,
    /// Stone-filled drains down both sides of a wet cutting.
    Drain,
    /// A timber roof over the track, for snow to lie on or slide over.
    SnowShed,
    /// A masonry roof strong enough for falling rock.
    RockGallery,
    /// Stone tipped along the foot of a bank beside a river.
    Riprap,
    /// A second barrel under a bank, twice as wide as the stream asks, for floods.
    LargerWaterway,
    /// Fences set back from the line for the wind to drop its snow behind.
    SnowFence,
    /// A ditch and a stout fence at the foot of a rock face.
    RockCatch,
    /// A bank of earth and stone above the line that turns slides aside.
    DeflectingWall,
    /// Brushwood laid under a bank on soft ground, and drains beside it.
    Mattress,
}

/// What something is for, in the totals of an appraisal.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum Category {
    Clearing,
    /// Digging earth and placing fill, wherever it comes from.
    Earth,
    Rock,
    /// Bridges, viaducts, tunnels, culverts and turnouts.
    Structures,
    /// Walls, benches and drains.
    Shoring,
    Track,
    Protection,
}

impl Category {
    pub const ALL: [Category; 7] = [
        Category::Clearing,
        Category::Earth,
        Category::Rock,
        Category::Structures,
        Category::Shoring,
        Category::Track,
        Category::Protection,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Category::Clearing => "Clearing",
            Category::Earth => "Earthwork",
            Category::Rock => "Rock",
            Category::Structures => "Structures",
            Category::Shoring => "Shoring and drainage",
            Category::Track => "Track",
            Category::Protection => "Protection",
        }
    }
}

/// A danger that works can guard against. The land does not look for these: whoever does
/// matches what it finds to the works with [`WorkKind::good_against`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Danger {
    Avalanche,
    /// A hillside sliding down on the line, or away under it.
    Slide,
    Rockfall,
    /// The sides of the line's own cutting coming down.
    CuttingSlip,
    CuttingRockfall,
    Flood,
    /// A river cutting away the foot of a bank or a pier.
    Scour,
    /// A bank carried off by water that its culvert could not pass.
    Washout,
    Drift,
    /// Ground too soft to hold a bank up.
    SoftGround,
}

impl WorkKind {
    /// Those a player can add to any stretch, to guard it.
    pub const PROTECTION: [WorkKind; 10] = [
        WorkKind::SnowFence,
        WorkKind::SnowShed,
        WorkKind::RockGallery,
        WorkKind::RetainingWall,
        WorkKind::Drain,
        WorkKind::Riprap,
        WorkKind::LargerWaterway,
        WorkKind::RockCatch,
        WorkKind::DeflectingWall,
        WorkKind::Mattress,
    ];

    pub fn name(self) -> &'static str {
        match self {
            WorkKind::TimberCulvert => "Timber culvert",
            WorkKind::StoneCulvert => "Stone culvert",
            WorkKind::FlatterSlopes => "Slopes laid back",
            WorkKind::RetainingWall => "Retaining walls",
            WorkKind::ToeWall => "Toe wall",
            WorkKind::Benching => "Benching",
            WorkKind::Drain => "Drains",
            WorkKind::SnowShed => "Snow shed",
            WorkKind::RockGallery => "Rock and avalanche gallery",
            WorkKind::Riprap => "Riprap",
            WorkKind::LargerWaterway => "Larger waterway",
            WorkKind::SnowFence => "Snow fences",
            WorkKind::RockCatch => "Rock catch",
            WorkKind::DeflectingWall => "Deflecting wall",
            WorkKind::Mattress => "Mattress and drains",
        }
    }

    pub fn good_against(self) -> &'static [Danger] {
        match self {
            WorkKind::SnowFence => &[Danger::Drift],
            WorkKind::SnowShed => &[Danger::Drift, Danger::Avalanche],
            WorkKind::RockGallery => &[Danger::Avalanche, Danger::Rockfall, Danger::CuttingRockfall],
            WorkKind::RetainingWall => &[Danger::Slide, Danger::CuttingSlip],
            WorkKind::FlatterSlopes => &[Danger::CuttingSlip],
            WorkKind::ToeWall => &[Danger::Slide],
            WorkKind::Drain => &[Danger::Slide, Danger::CuttingSlip],
            WorkKind::Riprap => &[Danger::Scour, Danger::Flood],
            WorkKind::LargerWaterway => &[Danger::Washout, Danger::Flood],
            WorkKind::RockCatch => &[Danger::Rockfall, Danger::CuttingRockfall],
            WorkKind::DeflectingWall => &[Danger::Avalanche, Danger::Slide],
            WorkKind::Mattress => &[Danger::SoftGround],
            WorkKind::TimberCulvert | WorkKind::StoneCulvert | WorkKind::Benching => &[],
        }
    }

    pub fn category(self) -> Category {
        match self {
            WorkKind::TimberCulvert | WorkKind::StoneCulvert => Category::Structures,
            WorkKind::FlatterSlopes => Category::Earth,
            WorkKind::RetainingWall | WorkKind::ToeWall | WorkKind::Benching | WorkKind::Drain => Category::Shoring,
            WorkKind::SnowShed
            | WorkKind::RockGallery
            | WorkKind::Riprap
            | WorkKind::LargerWaterway
            | WorkKind::SnowFence
            | WorkKind::RockCatch
            | WorkKind::DeflectingWall
            | WorkKind::Mattress => Category::Protection,
        }
    }

    /// Whether it can be added once the line is open. What lies under the bank, or holds a
    /// cutting to another slope than it was dug to, has to be built with it.
    pub fn fits_open_track(self) -> bool {
        !matches!(self, WorkKind::Mattress | WorkKind::RetainingWall | WorkKind::FlatterSlopes | WorkKind::Benching)
    }

    /// Whether it is one thing at one place, and not so much a metre.
    pub fn is_single(self) -> bool {
        matches!(self, WorkKind::TimberCulvert | WorkKind::StoneCulvert | WorkKind::LargerWaterway)
    }

    /// Whether it goes up over the rails, once they are there to bring what it is made of.
    pub(crate) fn after_rails(self) -> bool {
        matches!(self, WorkKind::SnowShed | WorkKind::RockGallery | WorkKind::SnowFence)
    }
}

/// One such work on an edge.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct LineWork {
    pub kind: WorkKind,
    /// Where it starts and ends, in metres from the A end of the segment.
    pub from: f64,
    pub to: f64,
    /// Metres: the face a wall holds, or the bank over a culvert or beside a river.
    pub height: f32,
    /// Metres of waterway through a culvert.
    pub width: f32,
    /// Metres across for each metre up of the slopes it gives the ground, where it
    /// changes them.
    pub run: f32,
    /// Whether the player asked for it to guard the line; otherwise the ground requires it.
    pub asked: bool,
    /// When the line it is on opened, and when it was last renewed.
    pub built: Option<GameTime>,
    pub renewed: Option<GameTime>,
}

impl LineWork {
    pub(crate) fn new(kind: WorkKind, (from, to): (f64, f64)) -> Self {
        Self { kind, from, to, height: 0.0, width: 0.0, run: 0.0, asked: false, built: None, renewed: None }
    }

    pub fn length(&self) -> f64 {
        self.to - self.from
    }

    /// The share of it that lies in a stretch.
    pub fn share(&self, a: f64, b: f64) -> f64 {
        ((b.min(self.to) - a.max(self.from)) / self.length().max(1e-9)).clamp(0.0, 1.0)
    }

    /// What of it lies in a stretch, if anything, measured from the start of the stretch.
    /// One thing at one place goes whole to the stretch its middle is in.
    pub(crate) fn clipped(&self, a: f64, b: f64) -> Option<LineWork> {
        if self.kind.is_single() {
            let middle = 0.5 * (self.from + self.to);
            return (middle >= a && middle < b).then_some(LineWork { from: self.from - a, to: self.to - a, ..*self });
        }
        let (from, to) = (self.from.max(a), self.to.min(b));
        (to - from > 1e-6).then_some(LineWork { from: from - a, to: to - a, ..*self })
    }
}

/// The works on a part of an edge, measured from where the part starts.
pub(crate) fn sliced(works: &[LineWork], a: f64, b: f64) -> Vec<LineWork> {
    works.iter().filter_map(|w| w.clipped(a, b)).collect()
}

/// The slopes the ground is given at a distance along a line: the usual ones, unless some
/// work there makes them flatter or holds them steeper.
pub(crate) fn section(usual: &Formation, works: &[LineWork], s: f64) -> Formation {
    let mut formation = *usual;
    for work in works.iter().filter(|w| w.run > 0.0 && s >= w.from && s <= w.to) {
        match work.kind {
            WorkKind::ToeWall => formation.fill_run = work.run,
            _ => formation.cut_run = work.run,
        }
    }
    formation
}

impl Rules {
    /// Metres across the foot of a bank of this height: the length of a culvert under it.
    fn barrel(&self, height: f32) -> f64 {
        f64::from(2.0 * (self.formation.half_width + self.formation.fill_run * height.max(0.0)))
    }

    /// Everything one work takes, supplies paid for, beyond any digging that its slopes
    /// add to the earthwork.
    pub fn work_bill(&self, labour: &Labour, work: &LineWork) -> Bill {
        let p = &self.practice;
        let (length, height) = (work.length(), f64::from(work.height));
        let through = self.barrel(work.height) * f64::from(work.width);
        // Ground dug in small quantities, at the price and pace of ordinary earth.
        let dug = |volume: f64| Bill {
            dollars: volume * self.earth_cost,
            work: ManHours { earth: volume * labour.earth_man_hours, ..ManHours::default() },
            ..Bill::default()
        };
        match work.kind {
            WorkKind::TimberCulvert => p.in_timber(p.box_timber * through),
            WorkKind::StoneCulvert => p.in_stone(&p.rubble, p.box_stone * through),
            WorkKind::LargerWaterway => p.in_stone(&p.rubble, 2.0 * p.box_stone * through),
            WorkKind::FlatterSlopes => Bill::default(),
            WorkKind::RetainingWall => {
                // One on each side, but on a hillside the lower has little to hold.
                let (a, b) = p.wall_stone;
                p.in_stone(&p.rubble, 1.5 * length * (a * height + b * height * height))
            }
            WorkKind::ToeWall => {
                let (a, b) = p.wall_stone;
                p.in_stone(&p.rubble, length * (a * height + b * height * height))
            }
            WorkKind::Benching => dug(p.bench_depth * length * self.barrel(work.height)),
            WorkKind::Drain => {
                let mut bill = p.in_stone(&p.rubble, p.drain_stone * length);
                bill.add(&dug(p.drain_trench * length));
                bill
            }
            WorkKind::SnowShed => {
                let mut bill = p.in_timber(p.shed_timber * length);
                bill.add(&p.in_iron(&p.wrought, p.shed_iron * length));
                bill
            }
            WorkKind::RockGallery => p.in_stone(&p.ashlar, p.gallery_stone * length),
            WorkKind::Riprap => p.in_stone(&p.riprap, p.riprap_stone * length),
            WorkKind::SnowFence => p.in_timber(p.fence_timber * length),
            WorkKind::RockCatch => {
                let mut bill = p.in_timber(p.catch_timber * length);
                bill.add(&dug(p.catch_ditch * length));
                bill
            }
            WorkKind::DeflectingWall => {
                let mut bill = p.in_stone(&p.riprap, p.deflect_stone * length);
                bill.add(&dug(p.deflect_earth * length));
                bill
            }
            WorkKind::Mattress => {
                let mut bill = p.in_timber(p.mattress_brush * length);
                bill.add(&p.in_stone(&p.rubble, p.drain_stone * length));
                bill.add(&dug(p.drain_trench * length));
                bill
            }
        }
    }

    /// What of the works that go in with the grading, or of those that go up over the rails,
    /// lies in a stretch of an edge: each with its share of its bill.
    pub(crate) fn works_in(
        &self,
        labour: &Labour,
        works: &[LineWork],
        (a, b): (f64, f64),
        after_rails: bool,
    ) -> Vec<(WorkKind, Bill)> {
        works
            .iter()
            .filter(|w| w.kind.after_rails() == after_rails && w.share(a, b) > 0.0)
            .map(|w| (w.kind, self.work_bill(labour, w).scaled(w.share(a, b))))
            .collect()
    }
}
